"""Control-only admission of a prior run's retained payload record.

The prior run must be the exact protected ``desktop-release.yml@main`` root,
first attempt, by the same protected actor, with a successful
``payload_record`` job.  Its record is located once in the trusted reuse job
by exact unique artifact name, downloaded by ID/digest, and pinned by ID,
outer upload digest and member digest.  Every later consumer verifies that
exact record pin by ID and digest (never by payload/receipt artifact name)
and independently re-measures the prior payloads, receipts, binary formats,
architectures and GUI build-info against the new run's fresh admission.

Reused identity must equal the new admission: source commit/tree,
``Cargo.lock``, Engine revision, exact commit epoch, ``release_env()`` /
``release_evidence()`` digests and the Rust/target build toolchain
(including the Windows static CRT flag).  The packaging tool lock may differ
between the two control revisions and is recorded separately by the new run.
New pins and the new payload record carry ``reuse`` provenance: the source run
ID, its workflow SHA, its packaging tool lock, the exact record pin and all
original artifact pins.
"""

import argparse
from copy import deepcopy
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import re
import sys

import linux_build_payload as payload
import linux_build_payload_github as transport
import linux_tarball_workflow as intake
import package_inputs


Refused = intake.Refused

ARTIFACT_NAME = "intcad-payload-record"
RECORD_MEMBER = "payload-record.json"
KIND = "intcad-client-payload-record"
LANES = ("linux", "msi", "dmg")
MAX_RECORD_BYTES = 256 * 1024
MAX_RECORD_ARCHIVE_BYTES = 2 * 1024 * 1024
REQUEST_ENV = "INTCAD_REUSE_REQUESTED_RUN_ID"
REUSE_CHAIN_REFUSED = "chained reuse payload record is not allowed"

_DECIMAL = package_inputs._DECIMAL
_SHA = intake.SHA
_COMMIT = intake.COMMIT
_PIN_KEYS = {"name", "artifactId", "digest", "size"}
_RECORD_PIN_KEYS = {"artifactName", "artifactId", "digest", "recordSha256"}
_REUSE_KEYS = {
    "sourceRunId", "workflowSha", "sourceToolLockSha256", "record",
    "originalPins",
}
_ORIGINAL_PIN_KEYS = {"admission", "lanes", "packageInputs"}


def _require(condition, message):
    intake._require(condition, message)


def parse_reuse_run_id(value):
    """Return a strict positive decimal reuse run ID, or None for empty.

    Only an actual string matching ``[1-9][0-9]{0,19}`` (or empty/None) is
    accepted: zero, leading zeros, signs, whitespace, floats, booleans, ints
    and over-long values are refused.
    """
    if value is None or value == "":
        _require(type(value) in (str, type(None)),
                 "invalid reuse run ID")
        return None
    _require(type(value) is str and _DECIMAL.fullmatch(value) is not None,
             "invalid reuse run ID")
    result = int(value)
    _require(0 < result < 10**20, "invalid reuse run ID")
    return result


def reader_allows_route(path, *, run_ids=()):
    """Return whether one fixed Actions read route is in the scoped allowlist.

    Artifact metadata and ZIP by-ID routes are always fixed by-ID routes.
    Run metadata, attempt-1 jobs and artifact-listing routes are default
    closed: they are allowed only when the route's run ID is in the exact
    validated ``run_ids`` allowlist (current run and/or exact reuse run).
    """
    _require(isinstance(run_ids, (tuple, list)),
             "invalid allowed release run IDs")
    allowed = set()
    for value in run_ids:
        _require(type(value) is int and 0 < value < 10**20,
                 "invalid allowed release run ID")
        allowed.add(value)
    if type(path) is not str or package_inputs._ROUTE.fullmatch(path) is None:
        return False
    run_route = re.fullmatch(
        rf"repos/{re.escape(payload.REPOSITORY)}/actions/runs/"
        rf"({package_inputs._ID})(?:/.*)?", path,
    )
    if run_route is None:
        return True
    return int(run_route.group(1)) in allowed


def _validate_pin(pin, *, label, name=None):
    _require(type(pin) is dict and set(pin) == _PIN_KEYS
             and type(pin["name"]) is str and bool(pin["name"])
             and (name is None or pin["name"] == name)
             and type(pin["artifactId"]) is int
             and 0 < pin["artifactId"] < 10**20
             and intake._matches(_SHA, pin["digest"])
             and type(pin["size"]) is int and 0 < pin["size"] < 10**20,
             f"invalid {label}")
    return pin


def _payload_names(lane):
    if lane == "linux":
        return payload.ARTIFACT_NAME, transport.RECEIPT_ARTIFACT_NAME
    label = package_inputs.NATIVE_LABELS[lane]
    return (f"intcad-native-package-payload-{label}",
            f"intcad-desktop-native-{label}")


def original_pins(record):
    """Return the complete original artifact pin set from a verified record."""
    lanes = {}
    for lane in LANES:
        row = record["lanes"][lane]
        lanes[lane] = {
            "payload": deepcopy(row["payloadArtifact"]),
            "receipt": deepcopy(row["receiptArtifact"]),
        }
    return {
        "admission": deepcopy(record["provenance"]["admissionArtifact"]),
        "lanes": lanes,
        "packageInputs": deepcopy(record["packageInputs"]),
    }


_LOCATOR_KEYS = {"sourceRunId", "workflowSha", "record"}


def validate_reuse_locator(document):
    """Validate the compact locator carried in workflow job environments."""
    _require(type(document) is dict and set(document) == _LOCATOR_KEYS
             and type(document["sourceRunId"]) is int
             and 0 < document["sourceRunId"] < 10**20
             and intake._matches(_COMMIT, document["workflowSha"]),
             "invalid reuse locator identity")
    pin = document["record"]
    _require(type(pin) is dict and set(pin) == _RECORD_PIN_KEYS
             and type(pin["artifactName"]) is str
             and pin["artifactName"] == ARTIFACT_NAME
             and type(pin["artifactId"]) is int
             and 0 < pin["artifactId"] < 10**20
             and intake._matches(_SHA, pin["digest"])
             and intake._matches(_SHA, pin["recordSha256"])
             and pin["digest"] != pin["recordSha256"],
             "invalid reuse record pin")
    return document


def matches_locator(document, locator):
    """Return whether a full reuse document carries this exact locator."""
    validate_reuse_document(document)
    validate_reuse_locator(locator)
    return (document["sourceRunId"] == locator["sourceRunId"]
            and document["workflowSha"] == locator["workflowSha"]
            and document["record"] == locator["record"])


def validate_reuse_document(document):
    """Strictly validate compact reuse provenance carried by pins/records."""
    _require(type(document) is dict and set(document) == _REUSE_KEYS,
             "invalid reuse provenance fields")
    _require(type(document["sourceRunId"]) is int
             and 0 < document["sourceRunId"] < 10**20
             and intake._matches(_COMMIT, document["workflowSha"])
             and intake._matches(_SHA, document["sourceToolLockSha256"]),
             "invalid reuse provenance identity")
    pin = document["record"]
    _require(type(pin) is dict and set(pin) == _RECORD_PIN_KEYS
             and type(pin["artifactName"]) is str
             and pin["artifactName"] == ARTIFACT_NAME
             and type(pin["artifactId"]) is int
             and 0 < pin["artifactId"] < 10**20
             and intake._matches(_SHA, pin["digest"])
             and intake._matches(_SHA, pin["recordSha256"])
             and pin["digest"] != pin["recordSha256"],
             "invalid reuse record pin")
    original = document["originalPins"]
    _require(type(original) is dict and set(original) == _ORIGINAL_PIN_KEYS,
             "invalid reuse original pins fields")
    _validate_pin(original["admission"], label="original admission pin",
                  name="intcad-release-admission")
    lanes = original["lanes"]
    _require(type(lanes) is dict and set(lanes) == set(LANES),
             "invalid reuse original lane pins")
    identifiers = [original["admission"]["artifactId"],
                   pin["artifactId"]]
    names = [original["admission"]["name"]]
    digests = [original["admission"]["digest"], pin["digest"]]
    for lane in LANES:
        row = lanes[lane]
        _require(type(row) is dict and set(row) == {"payload", "receipt"},
                 f"invalid reuse original {lane} pins")
        payload_name, receipt_name = _payload_names(lane)
        payload_pin = _validate_pin(
            row["payload"], label=f"original {lane} payload pin",
            name=payload_name)
        receipt_pin = _validate_pin(
            row["receipt"], label=f"original {lane} receipt pin",
            name=receipt_name)
        identifiers += [payload_pin["artifactId"], receipt_pin["artifactId"]]
        names += [payload_pin["name"], receipt_pin["name"]]
        digests += [payload_pin["digest"], receipt_pin["digest"]]
    inputs = original["packageInputs"]
    _require(type(inputs) is dict and set(inputs) == {"msi", "dmg"},
             "invalid reuse original input pins")
    import package_inputs_workflow as inputs_workflow
    for lane in ("msi", "dmg"):
        row = inputs[lane]
        _require(type(row) is dict and set(row) == {"pinsSha256", "upload"}
                 and intake._matches(_SHA, row["pinsSha256"]),
                 f"invalid reuse original {lane} input pins")
        upload = row["upload"]
        _require(type(upload) is dict
                 and set(upload) == {"artifactName", "artifactId", "digest"}
                 and type(upload["artifactName"]) is str
                 and upload["artifactName"] == inputs_workflow.ARTIFACT_NAMES[lane]
                 and type(upload["artifactId"]) is int
                 and 0 < upload["artifactId"] < 10**20
                 and intake._matches(_SHA, upload["digest"]),
                 f"invalid reuse original {lane} input upload pin")
        identifiers.append(upload["artifactId"])
        names.append(upload["artifactName"])
        digests.append(upload["digest"])
    _require(len(identifiers) == len(set(identifiers))
             and len(names) == len(set(names))
             and len(digests) == len(set(digests)),
             "reuse original artifact pins are not distinct")
    return document


def build_reuse_document(record, record_pin):
    """Construct and validate the reuse provenance document for a record."""
    import payload_record_workflow as record_workflow
    record_workflow._validate_record(record)
    _require(type(record_pin) is dict
             and set(record_pin) == _RECORD_PIN_KEYS
             and type(record_pin["artifactName"]) is str
             and record_pin["artifactName"] == ARTIFACT_NAME
             and type(record_pin["artifactId"]) is int
             and 0 < record_pin["artifactId"] < 10**20
             and intake._matches(_SHA, record_pin["digest"])
             and intake._matches(_SHA, record_pin["recordSha256"])
             and record_pin["digest"] != record_pin["recordSha256"],
             "invalid reuse record pin")
    document = {
        "sourceRunId": record["provenance"]["run"]["id"],
        "workflowSha": record["provenance"]["run"]["workflowSha"],
        "sourceToolLockSha256":
            record["reusable"]["packagingTools"]["toolLockSha256"],
        "record": deepcopy(record_pin),
        "originalPins": original_pins(record),
    }
    validate_reuse_document(document)
    return document


def _strict_timestamp(value, label):
    _require(type(value) is str
             and package_inputs._TIMESTAMP.fullmatch(value) is not None,
             f"invalid {label} creation time")
    try:
        return datetime.fromisoformat(value[:-1] + "+00:00")
    except ValueError:
        raise Refused(f"invalid {label} creation time") from None


def _validate_prior_run(reader, reuse_run_id, *, current_created_at,
                        expected_workflow_sha=None):
    run = package_inputs._document(
        reader, package_inputs.RUN_ROUTE.format(run_id=reuse_run_id),
        package_inputs.MAX_RUN_BYTES, "prior release run record")
    state = package_inputs._validate_run_identity(run, reuse_run_id)
    _require(state["status"] == "completed",
             "prior release run is not completed")
    prior_created = _strict_timestamp(
        state["created_at"], "prior release run")
    current_created = _strict_timestamp(
        current_created_at, "current release run")
    _require(prior_created < current_created,
             "prior release run was not created before the current run")
    if expected_workflow_sha is not None:
        _require(state["workflow_sha"] == expected_workflow_sha,
                 "prior release run names another workflow SHA")
    jobs = package_inputs._document(
        reader, package_inputs.JOBS_ROUTE.format(run_id=reuse_run_id),
        package_inputs.MAX_JOBS_BYTES, "prior release jobs record")
    rows, counts = package_inputs._job_rows(jobs)
    import payload_record_workflow as record_workflow
    package_inputs._require_job(
        rows, counts, record_workflow.RECORD_JOB_NAME,
        run_id=reuse_run_id, workflow_sha=state["workflow_sha"])
    return state


def _prior_metadata(reader, *, name, artifact_id, digest, size,
                    prior_run_id, prior_workflow_sha, limit, label,
                    now, min_lifetime):
    metadata = package_inputs._document(
        reader,
        f"repos/{payload.REPOSITORY}/actions/artifacts/{artifact_id}",
        transport.MAX_METADATA_BYTES, f"{label} metadata")
    _require(type(metadata) is dict
             and type(metadata.get("id")) is int
             and type(artifact_id) is int
             and metadata["id"] == artifact_id
             and metadata.get("name") == name
             and metadata.get("digest") == digest
             and metadata.get("expired") is False
             and type(metadata.get("size_in_bytes")) is int
             and 0 < metadata["size_in_bytes"] <= limit
             and (size is None or metadata["size_in_bytes"] == size),
             f"invalid prior {label} artifact metadata")
    run = metadata.get("workflow_run")
    _require(type(run) is dict
             and type(run.get("id")) is int
             and type(prior_run_id) is int
             and run["id"] == prior_run_id
             and type(run.get("repository_id")) is int
             and run["repository_id"] == payload.REPOSITORY_ID
             and type(run.get("head_repository_id")) is int
             and run["head_repository_id"] == payload.REPOSITORY_ID
             and run.get("head_branch") == "main"
             and run.get("head_sha") == prior_workflow_sha,
             f"prior {label} artifact is not from the source run")
    package_inputs._remaining_lifetime(
        metadata, f"prior {label}", now, min_lifetime)
    return metadata


def _download_prior(reader, metadata, destination, *, prior_run_id,
                    prior_workflow_sha, limit, label, now, min_lifetime):
    _remaining = package_inputs._remaining_lifetime
    _remaining(metadata, f"prior {label}", now, min_lifetime)
    destination = Path(destination)
    destination.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    context = {"run_id": prior_run_id,
               "workflow_sha": prior_workflow_sha}
    _, actual = package_inputs._download_checked(
        reader, metadata, metadata["name"], limit, destination, context,
        now=now, min_lifetime=min_lifetime)
    _require(type(actual) is dict
             and type(actual.get("id")) is int
             and actual["id"] == metadata["id"]
             and actual.get("name") == metadata["name"]
             and actual.get("digest") == metadata["digest"]
             and actual.get("expired") is False
             and type(actual.get("size_in_bytes")) is int
             and actual["size_in_bytes"] == metadata["size_in_bytes"],
             f"prior {label} artifact changed while downloading")
    _remaining(actual, f"prior {label}", now, min_lifetime)
    return actual


def download_prior_artifact(reader, pin, destination, *, prior_run_id,
                            prior_workflow_sha, limit, label, now,
                            min_lifetime):
    """Fetch a record-pinned prior artifact by exact ID/digest and measure it."""
    _validate_pin(pin, label=label)
    metadata = _prior_metadata(
        reader, name=pin["name"], artifact_id=pin["artifactId"],
        digest=pin["digest"], size=pin["size"],
        prior_run_id=prior_run_id, prior_workflow_sha=prior_workflow_sha,
        limit=limit, label=label, now=now, min_lifetime=min_lifetime)
    actual = _download_prior(
        reader, metadata, destination, prior_run_id=prior_run_id,
        prior_workflow_sha=prior_workflow_sha, limit=limit, label=label,
        now=now, min_lifetime=min_lifetime)
    return metadata, package_inputs._artifact_pin(actual)


def _read_record_archive(archive_path, record_pin=None):
    members = intake._read_zip_entries(
        archive_path, {RECORD_MEMBER: MAX_RECORD_BYTES})
    raw = members[RECORD_MEMBER]
    if record_pin is not None:
        _require(intake._sha(raw) == record_pin["recordSha256"],
                 "payload record member differs from its pin")
    record = intake._json(raw, "payload record")
    canonical = (json.dumps(record, sort_keys=True, separators=(",", ":"))
                 + "\n").encode("utf-8")
    _require(raw == canonical,
             "payload record is not canonical deterministic JSON")
    _require(not (type(record) is dict and "reuse" in record),
             REUSE_CHAIN_REFUSED)
    import payload_record_workflow as record_workflow
    record_workflow._validate_record(record)
    return record, raw


def _verify_record_identity(record, *, shared, binding, admission, candidate):
    import payload_record_workflow as record_workflow
    record_workflow._validate_record(record)
    _, evidence, epoch, _ = record_workflow._release_identity(
        shared, admission, candidate)
    reusable = record["reusable"]
    expected_source = {
        "revision": binding["sourceRevision"],
        "tree": binding["sourceTree"],
        "lockSha256": binding["lockSha256"],
    }
    _require(admission["source"]["revision"] == expected_source["revision"]
             and admission["source"]["tree"] == expected_source["tree"]
             and admission["source"]["lockSha256"] == expected_source["lockSha256"],
             "new admission source differs from the approved binding")
    _require(reusable["version"] == shared.version
             and reusable["source"] == expected_source
             and reusable["sourceDateEpoch"] == shared.source_date_epoch
             and reusable["engine"] == {
                 "repository": payload.PLATFORM,
                 "revision": admission["engineRevision"]},
             "prior payload record identity differs from the new admission")
    _require(reusable["releaseEnvironment"] == {
                 "environmentSha256": evidence["environmentSha256"],
                 "accountConfigSha256": evidence["accountConfigSha256"]},
             "prior payload record release environment differs")
    _require(reusable["buildToolchain"] == record_workflow._build_toolchain(),
             "prior payload record build toolchain differs")
    _require(epoch == int(shared.source_date_epoch),
             "release environment epoch differs from the release admission")
    provenance = record["provenance"]
    _require(provenance["run"]["id"] != shared.run_id,
             "reuse record names the current run")
    _require(provenance["bindingSha256"] != shared.binding_sha256,
             "reuse source uses the same binding as the new run")
    _require(provenance["admission"]["source"] == admission["source"],
             "prior admission source differs from the new admission")
    original_ids = {
        provenance["admissionArtifact"]["artifactId"],
    }
    for lane in LANES:
        original_ids.add(record["lanes"][lane]["payloadArtifact"]["artifactId"])
        original_ids.add(record["lanes"][lane]["receiptArtifact"]["artifactId"])
    for lane in ("msi", "dmg"):
        original_ids.add(record["packageInputs"][lane]["upload"]["artifactId"])
    _require(shared.admission_artifact.artifact_id not in original_ids,
             "new admission artifact is not independent of the reused pins")
    return record


def _verify_lane_metadata(reader, record, *, prior_run_id, prior_workflow_sha,
                          now, min_lifetime):
    for lane in LANES:
        row = record["lanes"][lane]
        for label in ("payload", "receipt"):
            pin = row[f"{label}Artifact"]
            limit = (package_inputs.intake.MAX_PAYLOAD_ARCHIVE_BYTES
                     if lane == "linux" and label == "payload"
                     else native_limit(lane, label))
            _prior_metadata(
                reader, name=pin["name"], artifact_id=pin["artifactId"],
                digest=pin["digest"], size=pin["size"],
                prior_run_id=prior_run_id,
                prior_workflow_sha=prior_workflow_sha,
                limit=limit, label=f"{lane} {label}", now=now,
                min_lifetime=min_lifetime)


def native_limit(lane, label):
    import native_package_readback as native
    if label == "payload":
        return native.MAX_NATIVE_ARCHIVE_BYTES
    return transport.MAX_RECEIPT_ZIP_BYTES


def verify_reuse(reader, reuse, *, current_run_id, shared, control,
                 trusted_control_sha, candidate, work, now=None,
                 min_lifetime=package_inputs.MIN_LIFETIME):
    """Verify one pinned reuse locator/document against the new admission."""
    _require(type(reuse) is dict, "invalid reuse provenance")
    full = "originalPins" in reuse
    if full:
        validate_reuse_document(reuse)
        locator = {key: reuse[key] for key in _LOCATOR_KEYS}
        validate_reuse_locator(locator)
    else:
        locator = validate_reuse_locator(reuse)
    _require(locator["sourceRunId"] != current_run_id,
             "reuse source run must be an earlier run")
    now, min_lifetime = package_inputs._sampled_time(now, min_lifetime)
    prior_run_id = locator["sourceRunId"]
    prior_workflow_sha = locator["workflowSha"]
    _validate_prior_run(
        reader, prior_run_id, current_created_at=shared.created_at,
        expected_workflow_sha=prior_workflow_sha)
    pin = locator["record"]
    metadata = _prior_metadata(
        reader, name=pin["artifactName"], artifact_id=pin["artifactId"],
        digest=pin["digest"], size=None, prior_run_id=prior_run_id,
        prior_workflow_sha=prior_workflow_sha,
        limit=MAX_RECORD_ARCHIVE_BYTES, label="payload record",
        now=now, min_lifetime=min_lifetime)
    archive = Path(work) / "payload-record.zip"
    _download_prior(
        reader, metadata, archive, prior_run_id=prior_run_id,
        prior_workflow_sha=prior_workflow_sha,
        limit=MAX_RECORD_ARCHIVE_BYTES, label="payload record",
        now=now, min_lifetime=min_lifetime)
    record, _ = _read_record_archive(archive, pin)
    _require(record["provenance"]["run"] == {
                 "id": prior_run_id, "attempt": 1,
                 "workflowSha": prior_workflow_sha},
             "payload record names another source run")
    _verify_record_identity(
        record, shared=shared, binding=shared.binding,
        admission=shared.admission, candidate=candidate)
    built = build_reuse_document(record, pin)
    if full:
        _require(reuse == built,
                 "reuse provenance differs from the verified payload record")
    _verify_lane_metadata(
        reader, record, prior_run_id=prior_run_id,
        prior_workflow_sha=prior_workflow_sha, now=now,
        min_lifetime=min_lifetime)
    return {"reuse": built, "record": record,
            "record_pin": deepcopy(built["record"])}


def resolve_reuse(reader, *, current_run_id, shared, control,
                  trusted_control_sha, candidate, reuse_run_id, work,
                  now=None, min_lifetime=package_inputs.MIN_LIFETIME):
    """Locate the unique prior record, pin it, and verify it completely."""
    _require(type(reuse_run_id) is int and 0 < reuse_run_id < 10**20,
             "invalid reuse source run ID")
    _require(reuse_run_id != current_run_id,
             "reuse source run must be an earlier run")
    now, min_lifetime = package_inputs._sampled_time(now, min_lifetime)
    state = _validate_prior_run(
        reader, reuse_run_id, current_created_at=shared.created_at)
    prior_workflow_sha = state["workflow_sha"]
    records = package_inputs._artifact_listing(reader, reuse_run_id)
    found = [row for row in records if row.get("name") == ARTIFACT_NAME]
    _require(len(found) == 1,
             "prior payload record is missing or duplicated")
    row = found[0]
    _require(row.get("expired") is False
             and type(row.get("id")) is int and 0 < row["id"] < 10**20
             and intake._matches(_SHA, row.get("digest"))
             and type(row.get("size_in_bytes")) is int
             and 0 < row["size_in_bytes"] <= MAX_RECORD_ARCHIVE_BYTES,
             "prior payload record identity is invalid")
    prior_run = row.get("workflow_run")
    _require(type(prior_run) is dict
             and type(prior_run.get("id")) is int
             and prior_run["id"] == reuse_run_id
             and type(prior_run.get("repository_id")) is int
             and prior_run["repository_id"] == payload.REPOSITORY_ID
             and type(prior_run.get("head_repository_id")) is int
             and prior_run["head_repository_id"] == payload.REPOSITORY_ID
             and prior_run.get("head_branch") == "main"
             and prior_run.get("head_sha") == prior_workflow_sha,
             "prior payload record is not from the source run")
    pin_base = {
        "artifactName": ARTIFACT_NAME,
        "artifactId": row["id"],
        "digest": row["digest"],
    }
    metadata = _prior_metadata(
        reader, name=ARTIFACT_NAME, artifact_id=row["id"],
        digest=row["digest"], size=row["size_in_bytes"],
        prior_run_id=reuse_run_id, prior_workflow_sha=prior_workflow_sha,
        limit=MAX_RECORD_ARCHIVE_BYTES, label="payload record",
        now=now, min_lifetime=min_lifetime)
    archive = Path(work) / "payload-record.zip"
    _download_prior(
        reader, metadata, archive, prior_run_id=reuse_run_id,
        prior_workflow_sha=prior_workflow_sha,
        limit=MAX_RECORD_ARCHIVE_BYTES, label="payload record",
        now=now, min_lifetime=min_lifetime)
    record, raw = _read_record_archive(archive)
    _require(record["provenance"]["run"] == {
                 "id": reuse_run_id, "attempt": 1,
                 "workflowSha": prior_workflow_sha},
             "payload record names another source run")
    _verify_record_identity(
        record, shared=shared, binding=shared.binding,
        admission=shared.admission, candidate=candidate)
    _verify_lane_metadata(
        reader, record, prior_run_id=reuse_run_id,
        prior_workflow_sha=prior_workflow_sha, now=now,
        min_lifetime=min_lifetime)
    record_pin = dict(pin_base)
    record_pin["recordSha256"] = intake._sha(raw)
    reuse = build_reuse_document(record, record_pin)
    _expect_original_pins(reuse, record)
    return {"reuse": reuse, "record": record, "record_pin": deepcopy(record_pin)}


def _expect_original_pins(reuse, record):
    _require(reuse["originalPins"] == original_pins(record)
             and reuse["sourceToolLockSha256"]
             == record["reusable"]["packagingTools"]["toolLockSha256"],
             "reuse provenance differs from the verified payload record")


def match_record_lane(record, lane, *, facts, build_info):
    """Require independently measured lane bytes/facts match the record row."""
    import package_assemble
    row = record["lanes"][lane]
    _require(row["platform"] == package_assemble.LANE_PLATFORMS[lane][0]
             and row["target"] == package_assemble.LANE_PLATFORMS[lane][1],
             f"prior {lane} record platform differs")
    if lane == "linux":
        expected = {
            "binaries": {
                name: {"sha256": facts["binaries"][name]["sha256"],
                       "bytes": facts["binaries"][name]["bytes"]}
                for name in payload.BINARIES
            },
            "archiveSha256": facts["archiveSha256"],
            "archiveBytes": facts["archiveBytes"],
            "inventorySha256": facts["inventorySha256"],
            "inventoryBytes": facts["inventoryBytes"],
        }
        measured = row["facts"]
        _require(measured == expected,
                 f"prior {lane} record facts differ from measured payload")
    else:
        measured = row["facts"]["binaries"]
        _require(measured == {name: {"sha256": pin["sha256"],
                                     "bytes": pin["bytes"]}
                              for name, pin in facts.items()},
                 f"prior {lane} record facts differ from measured payload")
    normalized = []
    for entry in build_info:
        fields = entry["fields"]
        if type(fields) in (tuple, list):
            fields = dict(fields)
        normalized.append({
            "slice": entry["slice"], "offset": entry["offset"],
            "fields": {key: fields[key]
                       for key in package_inputs.build_info_record.KEYS},
        })
    _require(normalized == row["buildInfo"],
             f"prior {lane} GUI build-info differs from the record")
    return row


def lane_locators(shared, admission_outputs, record):
    """Build locator maps for a new run using the verified record's pins."""
    admission = deepcopy(dict(admission_outputs))
    admission.update({
        "run_id": str(shared.run_id),
        "workflow_sha": shared.workflow_sha,
    })
    common = {
        "engine_revision": shared.admission["engineRevision"],
        "source_revision": shared.binding["sourceRevision"],
        "source_tree": shared.binding["sourceTree"],
        "lock_sha256": shared.binding["lockSha256"],
        "workflow_sha": shared.workflow_sha,
        "run_id": str(shared.run_id),
        "run_attempt": "1",
    }
    row = record["lanes"]["linux"]
    facts = row["facts"]
    payload_pin = row["payloadArtifact"]
    receipt_pin = row["receiptArtifact"]
    linux = {
        "verified": "true",
        "artifact_id": str(payload_pin["artifactId"]),
        "archive_sha256": facts["archiveSha256"],
        "archive_bytes": str(facts["archiveBytes"]),
        "inventory_sha256": facts["inventorySha256"],
        "inventory_bytes": str(facts["inventoryBytes"]),
        "intcad_sha256": facts["binaries"]["intcad"]["sha256"],
        "intcad_bytes": str(facts["binaries"]["intcad"]["bytes"]),
        "intcad_cli_sha256": facts["binaries"]["intcad-cli"]["sha256"],
        "intcad_cli_bytes": str(facts["binaries"]["intcad-cli"]["bytes"]),
        "binding_sha256": shared.binding_sha256,
        "qualification_sha256": shared.admission["qualificationSha256"],
        **common,
    }
    build = {
        "artifact_id": str(payload_pin["artifactId"]),
        "archive_sha256": facts["archiveSha256"],
        "receipt_artifact_id": str(receipt_pin["artifactId"]),
        "receipt_artifact_digest": receipt_pin["digest"],
        "cache_handoff": "",
        "inventory_sha256": facts["inventorySha256"],
        "inventory_bytes": str(facts["inventoryBytes"]),
        "intcad_sha256": facts["binaries"]["intcad"]["sha256"],
        "intcad_bytes": str(facts["binaries"]["intcad"]["bytes"]),
        "intcad_cli_sha256": facts["binaries"]["intcad-cli"]["sha256"],
        "intcad_cli_bytes": str(facts["binaries"]["intcad-cli"]["bytes"]),
        **common,
    }
    result = {"admission": admission, "build": build, "linux": linux}
    for lane in ("msi", "dmg"):
        row = record["lanes"][lane]
        payload_pin = row["payloadArtifact"]
        receipt_pin = row["receiptArtifact"]
        result[lane] = {
            "package_payload_id": str(payload_pin["artifactId"]),
            "package_payload_sha256": payload_pin["digest"],
            "package_binary_pins": json.dumps(
                row["facts"]["binaries"], sort_keys=True,
                separators=(",", ":")),
            "receipt_artifact_id": str(receipt_pin["artifactId"]),
            "receipt_artifact_digest": receipt_pin["digest"],
            "cache_handoff": "",
        }
    return result


OUTPUT_PREFIXES = {"build", "linux", "windows", "macos"}


def _lane_output_prefix(lane):
    return {"linux": "linux", "msi": "windows", "dmg": "macos"}[lane]


def reuse_outputs(shared, admission_outputs, record, lanes, reuse):
    """Return all prefixed job outputs measured from the verified lanes."""
    locators = lane_locators(shared, admission_outputs, record)
    outputs = {
        "reuse_run_id": str(reuse["sourceRunId"]),
        "reuse_workflow_sha": reuse["workflowSha"],
        "record_artifact_id": str(reuse["record"]["artifactId"]),
        "record_digest": reuse["record"]["digest"],
        "record_sha256": reuse["record"]["recordSha256"],
    }
    for key, value in locators["build"].items():
        outputs[f"build_{key}"] = value
    for key, value in locators["linux"].items():
        outputs[f"linux_{key}"] = value
    for lane in ("msi", "dmg"):
        prefix = _lane_output_prefix(lane)
        row = locators[lane]
        native = lanes[lane]
        outputs.update({
            f"{prefix}_package_payload_id": row["package_payload_id"],
            f"{prefix}_package_payload_sha256": row["package_payload_sha256"],
            f"{prefix}_package_binary_pins": row["package_binary_pins"],
            f"{prefix}_receipt_artifact_id": row["receipt_artifact_id"],
            f"{prefix}_receipt_artifact_digest":
                row["receipt_artifact_digest"],
            f"{prefix}_cache_handoff": "",
        })
        _require(native.reuse == reuse,
                 f"{lane} lane did not verify against the reuse record")
        pins = json.dumps(native.facts, sort_keys=True, separators=(",", ":"))
        _require(pins == row["package_binary_pins"],
                 f"{lane} measured binary pins differ from the record")
    linux_lane = lanes["linux"]
    _require(linux_lane.reuse == reuse,
             "Linux lane did not verify against the reuse record")
    return outputs


def assemble_from_environment(environ=None, *, reader=None, now=None,
                              token=None):
    """Run the control reuse job: resolve, verify and measure all lanes."""
    given = os.environ if environ is None else environ
    env = dict(given)
    import package_inputs_workflow as inputs_workflow
    token_value = env.pop(inputs_workflow.TOKEN_ENV, None)
    if token is not None:
        token_value = token
    if token_value is not None and os.environ.get(inputs_workflow.TOKEN_ENV) == token_value:
        os.environ.pop(inputs_workflow.TOKEN_ENV, None)
    context = inputs_workflow._trusted_context(env)
    admit_source = inputs_workflow._pattern_env(
        env, inputs_workflow.ADMIT_SOURCE_ENV, re.compile(intake.COMMIT))
    control = inputs_workflow._path_env(
        env, inputs_workflow.CONTROL_ENV, "control checkout")
    repository = inputs_workflow._path_env(
        env, inputs_workflow.REPOSITORY_ENV, "candidate repository")
    requested = parse_reuse_run_id(env.get(REQUEST_ENV))
    _require(requested is not None and requested != context["run_id"],
             "invalid reuse source run ID")
    admission = inputs_workflow._collect_outputs(
        env, inputs_workflow.ADMISSION_ENV, "release admission")
    _require(reader is not None or (
        type(token_value) is str and bool(token_value)),
        "missing artifact read token")
    if reader is None:
        reader = package_inputs.GitHubReader(
            token_value, run_id=context["run_id"],
            reuse_run_id=requested)
    runner_temp = inputs_workflow._path_env(
        env, "RUNNER_TEMP", "runner temporary")
    root = runner_temp / "intcad-payload-reuse"
    _require(not root.is_symlink(), "reuse work directory is a link")
    try:
        root.mkdir(mode=0o700)
    except OSError:
        raise Refused("reuse work directory cannot be created") from None
    sampled, min_lifetime = package_inputs._sampled_time(
        now, package_inputs.MIN_LIFETIME)
    shared = package_inputs.load_shared_inputs(
        context["run_id"], reader, root / "admission", control=control,
        trusted_control_sha=context["workflow_sha"],
        locators={"admission": admission}, now=sampled,
        min_lifetime=min_lifetime, require_lane_jobs=False)
    _require(shared.binding["sourceRevision"] == admit_source,
             "admitted source differs from the release admission")
    resolved = resolve_reuse(
        reader, current_run_id=context["run_id"], shared=shared,
        control=control, trusted_control_sha=context["workflow_sha"],
        candidate=repository, reuse_run_id=requested,
        work=root / "resolve", now=sampled, min_lifetime=min_lifetime)
    reuse = resolved["reuse"]
    record = resolved["record"]
    locators = lane_locators(shared, admission, record)
    lanes = {}
    for lane in LANES:
        lane_locators_map = {
            "admission": locators["admission"],
            lane: locators[lane],
        }
        if lane == "linux":
            lane_locators_map["build"] = locators["build"]
        lanes[lane] = package_inputs.load_inputs(
            context["run_id"], reader, root / f"lane-{lane}",
            control=control, trusted_control_sha=context["workflow_sha"],
            lane=lane, locators=lane_locators_map, now=sampled,
            min_lifetime=min_lifetime, reuse=reuse, candidate=repository)
    outputs = reuse_outputs(shared, admission, record, lanes, reuse)
    inputs_workflow._write_outputs(env, outputs)
    return {"reuse": reuse, "record": record, "outputs": outputs}


REFUSED_MESSAGE = "Payload reuse refused: invalid or mismatched release inputs."
FAILED_MESSAGE = "Payload reuse failed: unexpected control error."


def main(argv=None, environ=None):
    import package_inputs_workflow as inputs_workflow
    parser = argparse.ArgumentParser(
        description=__doc__, add_help=False)
    parser.add_argument("--unused", nargs="*")
    source = os.environ if environ is None else environ
    env = dict(source)
    token = env.pop(inputs_workflow.TOKEN_ENV, None)
    if token is not None and os.environ.get(inputs_workflow.TOKEN_ENV) == token:
        os.environ.pop(inputs_workflow.TOKEN_ENV, None)
    try:
        if argv not in (None, []):
            raise Refused("invalid command line")
        assemble_from_environment(env, token=token)
    except (Refused, SystemExit):
        print(REFUSED_MESSAGE, file=sys.stderr)
        return 1
    except Exception:
        print(FAILED_MESSAGE, file=sys.stderr)
        return 1
    print("PASS: verified prior payloads reused with a new admission.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
