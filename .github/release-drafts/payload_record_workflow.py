"""Control-only retained payload record for reuse and repackaging.

The ``payload_record`` job runs on Jammy after the same-run admission, build,
native payload/receipt, Linux payload verifier and native input jobs have
succeeded and the packaging policy is enabled.  It does not wait for any
packaging lane, publication or the Flatpak runtime, so a later packaging
failure cannot remove the retained record.  The candidate checkout is read
only as Git data (its admitted commit object for ``release_env``); no
candidate program, script, smoke or package is executed.

Three independent calls to the same-run desktop intake
(``package_inputs.load_inputs``) load the Linux, MSI and DMG lanes.  Every lane
must share one verified admission and binding, and all admission, payload,
receipt and native package-input outer upload artifacts must have distinct exact
live IDs, names and digests.  The ``inputs_windows`` and ``inputs_macos`` pins
are parsed strictly, checked against their successful jobs, the measured lane
and binding, and the committed control tool lock; their outer upload artifacts
are then downloaded, measured and matched member-for-member to the pinned
member digests before being recorded by digest and upload identity.

The record keeps provenance identity (repository, actor, run, attempt,
workflow SHA, binding and admission pins) separate from reusable identity
(version, source revision/tree/Cargo.lock, Engine, exact commit epoch,
``desktop_build_policy.release_env``/``release_evidence`` digests, Rust
toolchain and per-lane target build settings including the Windows static C
runtime flag, and the packaging tool lock digest).  The release environment is
derived from the admitted Git commit in the candidate checkout and compared
with the admission's exact ``source_date_epoch``; the GUI build-info records
independently prove only the same environment (including UTC date), never the
exact second.  No raw environment or account values are written.

One bounded canonical JSON member ``payload-record.json`` is published under
``publish`` and uploaded as ``intcad-payload-record`` with
``compression-level: 0`` for 90 days.  The following ``pins`` step re-reads its
measured digest, validates the exact member, record schema, run, tool lock and
outer upload ID/digest, and emits the outer upload ID, outer upload digest and
member digest as separate outputs.  No reuse admission is decided here: T11
must validate an earlier run and create a fresh binding.
"""

import argparse
import json
import os
from pathlib import Path
import re
import stat
import sys
from types import MappingProxyType

import agent_inputs
import build_info_record
import linux_build_payload as payload
import linux_build_payload_github as transport
import linux_tarball_workflow as intake
import native_package_readback as native
import package_assemble
import package_assemble_native as native_assemble
import package_inputs
import package_inputs_workflow as inputs_workflow
import desktop_build_policy
import desktop_build_native
import desktop_build_run


Refused = intake.Refused

# Display names of the jobs in .github/workflows/desktop-build.yml, as the
# protected release run reports them.
RECORD_JOB_NAME = package_inputs.CALLER_PREFIX + (
    "Record the verified release payloads for reuse")
INPUTS_JOB_NAMES = MappingProxyType({
    "msi": package_inputs.CALLER_PREFIX + (
        "Assemble the same-run MSI package inputs"),
    "dmg": package_inputs.CALLER_PREFIX + (
        "Assemble the same-run DMG package inputs"),
})

ARTIFACT_NAME = "intcad-payload-record"
RECORD_MEMBER = "payload-record.json"
KIND = "intcad-client-payload-record"
LANES = ("linux", "msi", "dmg")
MAX_RECORD_BYTES = 256 * 1024
MAX_BINARY_BYTES = 2 * 1024 * 1024 * 1024
MAX_INPUTS_ARTIFACT_BYTES = 1024 * 1024 * 1024

TOKEN_ENV = inputs_workflow.TOKEN_ENV
CONTROL_ENV = inputs_workflow.CONTROL_ENV
REPOSITORY_ENV = inputs_workflow.REPOSITORY_ENV
POLICY_ENV = inputs_workflow.POLICY_ENV
ADMIT_SOURCE_ENV = inputs_workflow.ADMIT_SOURCE_ENV
ADMISSION_ENV = inputs_workflow.ADMISSION_ENV
BUILD_ENV = inputs_workflow.BUILD_ENV
LINUX_ENV = inputs_workflow.LINUX_ENV
WINDOWS_ENV = MappingProxyType({
    key: f"WINDOWS_{key.upper()}"
    for key in package_inputs.NATIVE_OUTPUT_NAMES
})
MACOS_ENV = MappingProxyType({
    key: f"MACOS_{key.upper()}"
    for key in package_inputs.NATIVE_OUTPUT_NAMES
})
INPUTS_MSI_PINS_ENV = "INPUTS_WINDOWS_PINS"
INPUTS_DMG_PINS_ENV = "INPUTS_MACOS_PINS"
UPLOAD_ID_ENV = inputs_workflow.UPLOAD_ID_ENV
UPLOAD_DIGEST_ENV = inputs_workflow.UPLOAD_DIGEST_ENV
RECORD_SHA_ENV = "INTCAD_PAYLOAD_RECORD_SHA256"

REFUSED_MESSAGE = (
    "Payload record refused: invalid or mismatched release inputs.")
FAILED_MESSAGE = "Payload record failed: unexpected control error."

_STABLE = inputs_workflow.STABLE
_DECIMAL = inputs_workflow.DECIMAL
_SHA = intake.SHA
_COMMIT = intake.COMMIT
_ACCOUNT = re.compile(r"sha256:[0-9a-f]{64}")
_REF = re.compile(r"refs/(?:heads|tags)/[A-Za-z0-9][A-Za-z0-9._/-]*")


def _require(condition, message):
    intake._require(condition, message)


def _pin_dict(pin, *, label, name=None):
    result = package_assemble._pin_dict(pin, label=label)
    if name is not None:
        _require(result["name"] == name, f"invalid {label} name")
    return result


def _artifact_pin(value, *, label, name):
    _require(type(value) is dict, f"invalid {label}")
    _require(set(value) == {"name", "artifactId", "digest", "size"}
             and type(value["name"]) is str and value["name"] == name
             and type(value["artifactId"]) is int
             and 0 < value["artifactId"] < 10**20
             and intake._matches(_SHA, value["digest"])
             and type(value["size"]) is int
             and 0 < value["size"] < 10**20,
             f"invalid {label}")
    return value


def _payload_names(lane):
    if lane == "linux":
        return payload.ARTIFACT_NAME, transport.RECEIPT_ARTIFACT_NAME
    label = package_inputs.NATIVE_LABELS[lane]
    return (f"intcad-native-package-payload-{label}",
            f"intcad-desktop-native-{label}")


def _record_root(env, *, create):
    runner_temp = inputs_workflow._path_env(
        env, "RUNNER_TEMP", "runner temporary")
    root = runner_temp / "intcad-payload-record"
    _require(not root.is_symlink(), "payload record work directory is a link")
    if create:
        try:
            root.mkdir(mode=0o700)
        except FileExistsError:
            raise Refused(
                "payload record work directory already exists") from None
        except OSError:
            raise Refused(
                "payload record work directory cannot be created") from None
        os.chmod(root, 0o700)
    else:
        _require(root.is_dir() and not root.is_symlink(),
                 "payload record work directory is missing")
        info = root.lstat()
        _require(stat.S_ISDIR(info.st_mode)
                 and not (stat.S_IMODE(info.st_mode) & 0o077),
                 "payload record work directory is not private")
    return root


def _locators(env):
    admission = inputs_workflow._collect_outputs(
        env, ADMISSION_ENV, "release admission")
    build = inputs_workflow._collect_outputs(
        env, BUILD_ENV, "Linux build",
        allow_empty_missing=("cache_handoff",))
    linux = inputs_workflow._collect_outputs(
        env, LINUX_ENV, "Linux payload")
    windows = inputs_workflow._collect_outputs(
        env, WINDOWS_ENV, "msi payload",
        allow_empty_missing=("cache_handoff",))
    macos = inputs_workflow._collect_outputs(
        env, MACOS_ENV, "dmg payload",
        allow_empty_missing=("cache_handoff",))
    return {
        "linux": {"admission": admission, "build": build, "linux": linux},
        "msi": {"admission": admission, "msi": windows},
        "dmg": {"admission": admission, "dmg": macos},
    }


def _validate_input_jobs(reader, context):
    document = package_inputs._document(
        reader, package_inputs.JOBS_ROUTE.format(run_id=context["run_id"]),
        package_inputs.MAX_JOBS_BYTES, "release jobs record")
    package_inputs._validate_selected_jobs(
        document, tuple(INPUTS_JOB_NAMES[lane] for lane in ("msi", "dmg")),
        run_id=context["run_id"], workflow_sha=context["workflow_sha"])


def _common_admission(lanes, context, admit_source):
    first = lanes["linux"]
    _require(type(first) is package_inputs.LinuxInputs,
             "invalid Linux same-run payload intake")
    shared = first.shared
    _require(type(shared) is package_inputs.SharedInputs
             and shared.run_id == context["run_id"]
             and shared.run_attempt == 1
             and shared.workflow_sha == context["workflow_sha"],
             "release lanes do not share this protected run")
    _require(shared.binding.get("sourceRevision") == admit_source
             and shared.admission["source"]["revision"] == admit_source,
             "admitted source differs from the release admission")
    for lane in ("msi", "dmg"):
        lane_input = lanes[lane]
        _require(type(lane_input) is package_inputs.NativeInputs
                 and lane_input.kind == lane,
                 f"invalid {lane} same-run payload intake")
        other = lane_input.shared
        _require(type(other) is package_inputs.SharedInputs
                 and other.run_id == shared.run_id
                 and other.run_attempt == shared.run_attempt
                 and other.workflow_sha == shared.workflow_sha
                 and other.created_at == shared.created_at
                 and other.binding == shared.binding
                 and other.binding_sha256 == shared.binding_sha256
                 and other.admission == shared.admission
                 and other.admission_artifact == shared.admission_artifact
                 and other.version == shared.version
                 and other.source_date_epoch == shared.source_date_epoch,
                 "release lanes do not share one verified admission")
    return shared


def _require_distinct_artifacts(lanes, shared, input_pins):
    pins = {
        "admission": _pin_dict(
            shared.admission_artifact, label="admission artifact"),
    }
    for lane in LANES:
        lane_input = lanes[lane]
        pins[f"{lane}.payload"] = _pin_dict(
            lane_input.payload_artifact, label=f"{lane} payload artifact")
        pins[f"{lane}.receipt"] = _pin_dict(
            lane_input.receipt, label=f"{lane} receipt artifact")
    for lane in ("msi", "dmg"):
        pins[f"{lane}.inputs"] = _pin_dict(
            input_pins[lane], label=f"{lane} inputs upload artifact")
    identifiers = [pin["artifactId"] for pin in pins.values()]
    names = [pin["name"] for pin in pins.values()]
    digests = [pin["digest"] for pin in pins.values()]
    _require(len(set(identifiers)) == len(identifiers)
             and len(set(names)) == len(names)
             and len(set(digests)) == len(digests),
             "payload, receipt, admission and input artifacts must be "
             "distinct")
    return pins


def _release_identity(shared, admission, candidate):
    binding = shared.binding
    _require(desktop_build_policy.SOURCE_COMMIT == binding["sourceRevision"]
             and desktop_build_policy.SOURCE_TREE == binding["sourceTree"]
             and "sha256:" + desktop_build_policy.LOCK_SHA256
             == binding["lockSha256"]
             and desktop_build_policy.ENGINE_REV
             == admission["engineRevision"]
             and desktop_build_policy.PRODUCT_VERSION == shared.version,
             "committed build policy differs from the admitted release binding")
    _require(desktop_build_policy.RUST_TOOLCHAIN == desktop_build_native.RUST
             == desktop_build_run.RUST,
             "committed build toolchain constants differ")
    try:
        release = desktop_build_policy.release_env(candidate)
        evidence = desktop_build_policy.release_evidence(
            release, commit=binding["sourceRevision"])
        epoch = desktop_build_policy.validate_release_evidence(
            evidence, commit=binding["sourceRevision"])
    except desktop_build_policy.PolicyError as error:
        raise Refused(str(error)) from None
    _require(release.get("SOLIDCRAFT_RELEASE") == "1"
             and release.get("SOLIDCRAFT_WITH_MASTRA") == "0"
             and release.get("SOLIDCRAFT_GIT_REVISION_OVERRIDE")
             == binding["sourceRevision"]
             and release.get("SOLIDCRAFT_VERSION") == shared.version
             and release.get("SOURCE_DATE_EPOCH")
             == shared.source_date_epoch,
             "derived release environment differs from the admitted release")
    _require(epoch == int(shared.source_date_epoch),
             "release environment epoch differs from the release admission")
    account = {key: release[key]
               for key in desktop_build_policy.ACCOUNT_KEYS}
    account_digest = build_info_record.account_digest(account)
    return release, evidence, epoch, account_digest


def _build_toolchain():
    targets = {}
    for lane in LANES:
        platform, target = package_assemble.LANE_PLATFORMS[lane]
        if lane == "linux":
            _require(target == package_assemble.TARGET,
                     "Linux target constants differ")
        else:
            _require(native_assemble.TARGETS[lane] == target,
                     "native target constants differ")
        raw = desktop_build_native.NATIVE_RUSTFLAGS.get(platform, {})
        rustflags = {key: raw[key] for key in sorted(raw)}
        _require(all(type(key) is str and type(value) is str
                     for key, value in rustflags.items()),
                 "invalid target rustflags")
        if lane == "msi":
            _require(rustflags.get(
                "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS")
                == "-C target-feature=+crt-static",
                "Windows static CRT build setting is missing")
        targets[lane] = {
            "platform": platform,
            "target": target,
            "rustflags": rustflags,
        }
    return {"rust": desktop_build_policy.RUST_TOOLCHAIN, "targets": targets}


def _binary_facts(raw, names, label):
    _require(type(raw) is dict and set(raw) == set(names),
             f"invalid {label} binary facts")
    result = {}
    for name in sorted(names):
        row = raw[name]
        _require(type(row) is dict and set(row) == {"sha256", "bytes"}
                 and intake._matches(_SHA, row["sha256"])
                 and type(row["bytes"]) is int
                 and 0 < row["bytes"] <= MAX_BINARY_BYTES,
                 f"invalid {label} binary facts")
        result[name] = {"sha256": row["sha256"], "bytes": row["bytes"]}
    return result


def _build_info_record(row):
    _require(type(row) is dict
             and set(row) == {"slice", "offset", "fields"}
             and type(row["slice"]) is str and bool(row["slice"])
             and type(row["offset"]) is int and row["offset"] >= 0
             and type(row["fields"]) in (tuple, list),
             "invalid GUI build-info record")
    fields = dict(row["fields"])
    _require(tuple(key for key, _ in row["fields"])
             == build_info_record.KEYS
             and all(type(value) is str for value in fields.values()),
             "invalid GUI build-info record fields")
    return {"slice": row["slice"], "offset": row["offset"], "fields": fields}


def _validate_gui_records(lanes, *, version, commit, epoch, account_digest):
    expected = {
        "release": "1",
        "version": version,
        "commit": commit,
        "date": build_info_record.utc_date(epoch),
        "account": account_digest,
    }
    for lane in LANES:
        rows = lanes[lane].build_info
        _require(type(rows) is tuple and bool(rows),
                 f"{lane} GUI build-info record is missing")
        for row in rows:
            record = _build_info_record(row)
            _require(record["fields"] == expected,
                     f"{lane} GUI build-info differs from the derived release "
                     "environment")


def _lane_record(lane, lane_input):
    platform, target = package_assemble.LANE_PLATFORMS[lane]
    payload_name, receipt_name = _payload_names(lane)
    payload_pin = _pin_dict(
        lane_input.payload_artifact, label=f"{lane} payload artifact",
        name=payload_name)
    receipt_pin = _pin_dict(
        lane_input.receipt, label=f"{lane} receipt artifact",
        name=receipt_name)
    if lane == "linux":
        facts = lane_input.facts
        _require(type(facts) is dict and facts.get("target") == target
                 and facts.get("archiveSha256") == payload_pin["digest"]
                 and facts.get("archiveBytes") == payload_pin["size"]
                 and intake._matches(_SHA, facts.get("inventorySha256"))
                 and type(facts.get("inventoryBytes")) is int
                 and 0 < facts["inventoryBytes"] < 10**20,
                 "Linux payload facts differ from the measured lane")
        binaries = _binary_facts(
            facts.get("binaries"), payload.BINARIES, "Linux")
        lane_facts = {
            "binaries": binaries,
            "archiveSha256": facts["archiveSha256"],
            "archiveBytes": facts["archiveBytes"],
            "inventorySha256": facts["inventorySha256"],
            "inventoryBytes": facts["inventoryBytes"],
        }
    else:
        _require(lane_input.kind == lane
                 and native_assemble.TARGETS[lane] == target,
                 f"{lane} target differs from the admitted lane")
        binaries = _binary_facts(
            lane_input.facts, tuple(native.BINARY_LAYOUTS[lane]),
            f"{lane} payload")
        lane_facts = {"binaries": binaries}
    return {
        "platform": platform,
        "target": target,
        "payloadArtifact": payload_pin,
        "receiptArtifact": receipt_pin,
        "facts": lane_facts,
        "buildInfo": [_build_info_record(row)
                      for row in lane_input.build_info],
    }


def _input_member_limits(lane):
    limits = {}
    for name in inputs_workflow.member_set(lane):
        if name.startswith("approval-"):
            limits[name] = (
                inputs_workflow.MSI_APPROVAL_BYTES
                if lane == "msi" else intake.MAX_APPROVAL_BYTES)
        elif name == inputs_workflow.MANIFEST_MEMBER:
            limits[name] = native_assemble.MAX_STAGE_MANIFEST_BYTES
        else:
            limits[name] = inputs_workflow.EVIDENCE_LIMIT
    return limits


def _verify_input_upload(reader, context, upload, destination, *, now,
                         min_lifetime):
    records = package_inputs._artifact_listing(reader, context["run_id"])
    record = package_inputs._located_artifact(
        records, upload["artifactName"], artifact_id=upload["artifactId"],
        digest=upload["digest"], run_id=context["run_id"],
        workflow_sha=context["workflow_sha"])
    _, actual = package_inputs._download_checked(
        reader, record, upload["artifactName"], MAX_INPUTS_ARTIFACT_BYTES,
        destination, context, now=now, min_lifetime=min_lifetime)
    return package_inputs._artifact_pin(actual)


def _load_input_pins(raw_text, context, tools_lock, lane, lane_input, *,
                     reader, destination, now, min_lifetime):
    _require(type(raw_text) is str and bool(raw_text),
             f"missing trusted {lane} inputs pins")
    raw = raw_text.encode("utf-8")
    _require(0 < len(raw) <= inputs_workflow.MAX_HANDOFF_BYTES,
             f"trusted {lane} inputs pins exceed their size limit")
    document = intake._json(raw, f"trusted {lane} inputs pins")
    canonical = json.dumps(document, sort_keys=True, separators=(",", ":"))
    _require(raw_text == canonical,
             f"trusted {lane} inputs pins are not canonical compact JSON")
    _require(type(document) is dict
             and set(document) == {
                 "schemaVersion", "kind", "lane", "run", "version",
                 "bindingSha256", "source", "sourceDateEpoch",
                 "toolLockSha256", "artifacts", "agent", "members",
                 "formats", "upload"},
             f"invalid trusted {lane} inputs pins fields")
    upload = document["upload"]
    _require(type(upload) is dict
             and set(upload) == {"artifactName", "artifactId", "digest"}
             and upload.get("artifactName")
             == inputs_workflow.ARTIFACT_NAMES[lane]
             and type(upload.get("artifactId")) is int
             and 0 < upload["artifactId"] < 10**20
             and intake._matches(_SHA, upload.get("digest")),
             f"invalid trusted {lane} inputs upload identity")
    _require(type(document.get("kind")) is str
             and document["kind"] == inputs_workflow.PINS_KIND,
             f"invalid trusted {lane} inputs pins kind")
    handoff = {key: value for key, value in document.items()
               if key != "upload"}
    handoff["artifactName"] = upload["artifactName"]
    handoff["kind"] = inputs_workflow.PLACEHOLDER
    inputs_workflow._validate_handoff(handoff, lane)
    _require(document["run"] == {
        "id": context["run_id"], "attempt": context["attempt"],
        "workflowSha": context["workflow_sha"]},
        f"trusted {lane} inputs pins name another run")
    _require(document["toolLockSha256"] == tools_lock.sha256,
             f"trusted {lane} inputs pins name another tool lock")
    shared = lane_input.shared
    _require(document["version"] == shared.version
             and document["bindingSha256"] == shared.binding_sha256
             and document["source"] == {
                 "revision": shared.binding["sourceRevision"],
                 "tree": shared.binding["sourceTree"],
                 "lockSha256": shared.binding["lockSha256"],
             }
             and document["sourceDateEpoch"] == shared.source_date_epoch,
             f"trusted {lane} inputs pins differ from the loaded release lane")
    _require(document["artifacts"]["admission"] == _pin_dict(
                 shared.admission_artifact, label="admission artifact")
             and document["artifacts"]["payload"] == _pin_dict(
                 lane_input.payload_artifact, label=f"{lane} payload artifact")
             and document["artifacts"]["receipt"] == _pin_dict(
                 lane_input.receipt, label=f"{lane} receipt artifact"),
             f"trusted {lane} inputs pins differ from the measured payload "
             "or receipt")
    actual = _verify_input_upload(
        reader, context, upload, destination, now=now,
        min_lifetime=min_lifetime)
    limits = _input_member_limits(lane)
    _require(type(document["members"]) is dict
             and set(document["members"]) == set(limits),
             f"trusted {lane} inputs members differ from their pins")
    members = intake._read_zip_entries(destination, limits)
    measured = {name: intake._sha(data) for name, data in members.items()}
    _require(measured == document["members"],
             f"trusted {lane} inputs outer members differ from their pins")
    return raw, document, actual


def assemble_from_environment(environ=None, *, reader=None, now=None,
                              token=None):
    """Load and measure all three lanes, then write the retained record."""
    given = os.environ if environ is None else environ
    env = dict(given)
    token_value = env.pop(TOKEN_ENV, None)
    if token is not None:
        token_value = token
    if token_value is not None and os.environ.get(TOKEN_ENV) == token_value:
        # Do not let Git child processes inherit the artifact read token.
        os.environ.pop(TOKEN_ENV, None)
    context = inputs_workflow._trusted_context(env)
    workflow_sha = context["workflow_sha"]
    admit_source = inputs_workflow._pattern_env(
        env, ADMIT_SOURCE_ENV, _COMMIT)
    control = inputs_workflow._path_env(
        env, CONTROL_ENV, "control checkout")
    repository = inputs_workflow._path_env(
        env, REPOSITORY_ENV, "candidate repository")
    _require(reader is not None or (
        type(token_value) is str and bool(token_value)),
        "missing artifact read token")
    if reader is None:
        reader = package_inputs.GitHubReader(token_value)
    root = _record_root(env, create=True)
    sampled, min_lifetime = package_inputs._sampled_time(
        now, package_inputs.MIN_LIFETIME)
    locators = _locators(env)
    lanes = {}
    for lane in LANES:
        lanes[lane] = package_inputs.load_inputs(
            context["run_id"], reader, root / f"lane-{lane}",
            control=control, trusted_control_sha=workflow_sha, lane=lane,
            locators=locators[lane], now=sampled, min_lifetime=min_lifetime)
    shared = _common_admission(lanes, context, admit_source)
    _validate_input_jobs(reader, context)
    tools_lock = agent_inputs._control_tool_lock(control, workflow_sha)
    upload_pins = {}
    package_inputs_record = {}
    for lane, env_name in (("msi", INPUTS_MSI_PINS_ENV),
                           ("dmg", INPUTS_DMG_PINS_ENV)):
        pins_raw, pins, actual = _load_input_pins(
            env.get(env_name), context, tools_lock, lane, lanes[lane],
            reader=reader, destination=root / f"inputs_{lane}_outer.zip",
            now=sampled, min_lifetime=min_lifetime)
        upload_pins[lane] = actual
        package_inputs_record[lane] = {
            "pinsSha256": intake._sha(pins_raw),
            "upload": {
                "artifactName": actual.name,
                "artifactId": actual.artifact_id,
                "digest": actual.digest,
            },
        }
    _require_distinct_artifacts(lanes, shared, upload_pins)
    release, evidence, epoch, account_digest = _release_identity(
        shared, shared.admission, repository)
    _validate_gui_records(
        lanes, version=shared.version,
        commit=shared.binding["sourceRevision"], epoch=epoch,
        account_digest=account_digest)
    record = {
        "schemaVersion": 1,
        "kind": KIND,
        "provenance": {
            "repository": {
                "name": payload.REPOSITORY,
                "id": payload.REPOSITORY_ID,
            },
            "actorId": payload.ACTOR_ID,
            "run": {
                "id": shared.run_id,
                "attempt": shared.run_attempt,
                "workflowSha": shared.workflow_sha,
            },
            "bindingSha256": shared.binding_sha256,
            "admission": shared.admission,
            "admissionArtifact": _pin_dict(
                shared.admission_artifact, label="admission artifact"),
        },
        "reusable": {
            "version": shared.version,
            "source": {
                "revision": shared.binding["sourceRevision"],
                "tree": shared.binding["sourceTree"],
                "lockSha256": shared.binding["lockSha256"],
            },
            "sourceDateEpoch": shared.source_date_epoch,
            "engine": {
                "repository": payload.PLATFORM,
                "revision": shared.admission["engineRevision"],
            },
            "releaseEnvironment": {
                "environmentSha256": evidence["environmentSha256"],
                "accountConfigSha256": evidence["accountConfigSha256"],
            },
            "buildToolchain": _build_toolchain(),
            "packagingTools": {
                "toolLockSha256": tools_lock.sha256,
            },
        },
        "lanes": {
            lane: _lane_record(lane, lanes[lane]) for lane in LANES
        },
        "packageInputs": package_inputs_record,
    }
    _validate_record(record)
    raw = (json.dumps(record, sort_keys=True, separators=(",", ":"))
           + "\n").encode("utf-8")
    _require(0 < len(raw) <= MAX_RECORD_BYTES,
             "payload record exceeds its size limit")
    publish = root / "publish"
    try:
        publish.mkdir(mode=0o700)
    except OSError:
        raise Refused("payload record publish directory cannot be created") from None
    os.chmod(publish, 0o700)
    intake._write_private(publish / RECORD_MEMBER, raw)
    digest = intake._sha(raw)
    inputs_workflow._write_outputs(env, {
        "publish": str(publish),
        "record_sha256": digest,
    })
    return record


def emit_pins_from_environment(environ=None):
    """Validate the retained record and its outer upload identity."""
    given = os.environ if environ is None else environ
    env = dict(given)
    _require(TOKEN_ENV not in env,
             "credential-free pins step received a read token")
    context = inputs_workflow._trusted_context(env)
    control = inputs_workflow._path_env(
        env, CONTROL_ENV, "control checkout")
    root = _record_root(env, create=False)
    publish = root / "publish"
    _require(publish.is_dir() and not publish.is_symlink(),
             "payload record publish directory is missing")
    entries = list(publish.iterdir())
    _require({path.name for path in entries} == {RECORD_MEMBER},
             "payload record publish members differ from the allowlist")
    path = publish / RECORD_MEMBER
    info = path.lstat()
    _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
             "payload record member is not a regular file")
    expected = env.get(RECORD_SHA_ENV)
    _require(intake._matches(_SHA, expected),
             "missing or invalid payload record digest")
    raw = intake._read_regular(path, MAX_RECORD_BYTES, "payload record")
    _require(intake._sha(raw) == expected,
             "payload record differs from its measured digest")
    record = intake._json(raw, "payload record")
    canonical = (json.dumps(record, sort_keys=True, separators=(",", ":"))
                 + "\n").encode("utf-8")
    _require(raw == canonical,
             "payload record is not canonical deterministic JSON")
    _validate_record(record)
    _require(record["provenance"]["run"] == {
        "id": context["run_id"], "attempt": context["attempt"],
        "workflowSha": context["workflow_sha"]},
        "payload record names another run")
    tools_lock = agent_inputs._control_tool_lock(
        control, context["workflow_sha"])
    _require(record["reusable"]["packagingTools"]["toolLockSha256"]
             == tools_lock.sha256,
             "payload record names another packaging tool lock")
    raw_id = env.get(UPLOAD_ID_ENV)
    _require(type(raw_id) is str and _DECIMAL.fullmatch(raw_id) is not None,
             "invalid payload record upload artifact ID")
    raw_digest = env.get(UPLOAD_DIGEST_ENV)
    _require(intake._matches(_SHA, raw_digest),
             "invalid payload record upload artifact digest")
    _require(raw_digest != expected,
             "payload record upload digest must differ from its member digest")
    recorded_ids = {record["provenance"]["admissionArtifact"]["artifactId"]}
    for lane in LANES:
        recorded_ids.add(record["lanes"][lane]["payloadArtifact"]["artifactId"])
        recorded_ids.add(record["lanes"][lane]["receiptArtifact"]["artifactId"])
    for lane in ("msi", "dmg"):
        recorded_ids.add(
            record["packageInputs"][lane]["upload"]["artifactId"])
    _require(int(raw_id) not in recorded_ids,
             "payload record upload ID duplicates a recorded artifact")
    values = {
        "artifact_id": str(int(raw_id)),
        "artifact_digest": raw_digest,
        "record_sha256": expected,
    }
    inputs_workflow._write_outputs(env, values)
    return values


def _validate_admission(admission, provenance):
    _require(type(admission) is dict
             and set(admission) == {
                 "schemaVersion", "kind", "repositoryId", "runId",
                 "runAttempt", "workflowSha", "bindingSha256",
                 "qualificationSha256", "engineRevision", "source",
                 "platform"},
             "invalid payload record admission")
    _require(type(admission["schemaVersion"]) is int
             and admission["schemaVersion"] == 1
             and type(admission["kind"]) is str
             and admission["kind"] == "intcad-client-release-admission"
             and type(admission["repositoryId"]) is int
             and admission["repositoryId"] == payload.REPOSITORY_ID
             and type(admission["runId"]) is int
             and admission["runId"] == provenance["run"]["id"]
             and type(admission["runAttempt"]) is int
             and admission["runAttempt"] == provenance["run"]["attempt"]
             and type(admission["workflowSha"]) is str
             and admission["workflowSha"]
             == provenance["run"]["workflowSha"]
             and type(admission["bindingSha256"]) is str
             and admission["bindingSha256"]
             == provenance["bindingSha256"]
             and intake._matches(_SHA, admission["qualificationSha256"])
             and intake._matches(_COMMIT, admission["engineRevision"]),
             "invalid payload record admission identity")
    source = admission["source"]
    _require(type(source) is dict
             and set(source) == {"ref", "revision", "tree", "lockSha256"}
             and type(source["ref"]) is str
             and _REF.fullmatch(source["ref"]) is not None
             and intake._matches(_COMMIT, source["revision"])
             and intake._matches(_COMMIT, source["tree"])
             and intake._matches(_SHA, source["lockSha256"]),
             "invalid payload record admission source")
    platform = admission["platform"]
    _require(type(platform) is dict
             and set(platform) == {
                 "workflowId", "runId", "gateJobId", "artifactId",
                 "archiveSha256"}
             and all(type(platform[key]) is int and platform[key] > 0
                     for key in ("workflowId", "runId", "gateJobId",
                                 "artifactId"))
             and intake._matches(_SHA, platform["archiveSha256"]),
             "invalid payload record admission platform")
    return admission


def _validate_record(record):
    """Strictly validate the exact retained record schema and types."""
    _require(type(record) is dict
             and set(record) == {
                 "schemaVersion", "kind", "provenance", "reusable",
                 "lanes", "packageInputs"},
             "invalid payload record fields")
    _require(type(record["schemaVersion"]) is int
             and record["schemaVersion"] == 1
             and type(record["kind"]) is str and record["kind"] == KIND,
             "invalid payload record identity")
    provenance = record["provenance"]
    _require(type(provenance) is dict
             and set(provenance) == {
                 "repository", "actorId", "run", "bindingSha256",
                 "admission", "admissionArtifact"},
             "invalid payload record provenance fields")
    repository = provenance["repository"]
    _require(type(repository) is dict
             and set(repository) == {"name", "id"}
             and type(repository["name"]) is str
             and repository["name"] == payload.REPOSITORY
             and type(repository["id"]) is int
             and repository["id"] == payload.REPOSITORY_ID
             and type(provenance["actorId"]) is int
             and provenance["actorId"] == payload.ACTOR_ID,
             "invalid payload record repository or actor")
    run = provenance["run"]
    _require(type(run) is dict
             and set(run) == {"id", "attempt", "workflowSha"}
             and type(run["id"]) is int and 0 < run["id"] < 10**20
             and type(run["attempt"]) is int and run["attempt"] == 1
             and intake._matches(_COMMIT, run["workflowSha"]),
             "invalid payload record run")
    _require(intake._matches(_SHA, provenance["bindingSha256"]),
             "invalid payload record binding digest")
    _artifact_pin(provenance["admissionArtifact"],
                  label="admission artifact",
                  name="intcad-release-admission")
    admission = _validate_admission(provenance["admission"], provenance)

    reusable = record["reusable"]
    _require(type(reusable) is dict
             and set(reusable) == {
                 "version", "source", "sourceDateEpoch", "engine",
                 "releaseEnvironment", "buildToolchain", "packagingTools"},
             "invalid payload record reusable identity fields")
    _require(type(reusable["version"]) is str
             and _STABLE.fullmatch(reusable["version"]) is not None,
             "invalid payload record version")
    source = reusable["source"]
    _require(type(source) is dict
             and set(source) == {"revision", "tree", "lockSha256"}
             and intake._matches(_COMMIT, source["revision"])
             and intake._matches(_COMMIT, source["tree"])
             and intake._matches(_SHA, source["lockSha256"])
             and source["revision"] == admission["source"]["revision"]
             and source["tree"] == admission["source"]["tree"]
             and source["lockSha256"] == admission["source"]["lockSha256"],
             "invalid payload record reusable source")
    epoch = reusable["sourceDateEpoch"]
    _require(type(epoch) is str and _DECIMAL.fullmatch(epoch) is not None,
             "invalid payload record source date")
    try:
        epoch_value = int(epoch)
        _require(0 < epoch_value <= build_info_record.LAST_FOUR_DIGIT_YEAR,
                 "invalid payload record source date")
        date = build_info_record.utc_date(epoch_value)
    except build_info_record.BuildInfoError as error:
        raise Refused(str(error)) from None
    engine = reusable["engine"]
    _require(type(engine) is dict
             and set(engine) == {"repository", "revision"}
             and type(engine["repository"]) is str
             and engine["repository"] == payload.PLATFORM
             and intake._matches(_COMMIT, engine["revision"])
             and engine["revision"] == admission["engineRevision"],
             "invalid payload record Engine")
    environment = reusable["releaseEnvironment"]
    _require(type(environment) is dict
             and set(environment) == {
                 "environmentSha256", "accountConfigSha256"}
             and intake._matches(_SHA, environment["environmentSha256"])
             and intake._matches(_SHA,
                                 environment["accountConfigSha256"]),
             "invalid payload record release environment")
    toolchain = reusable["buildToolchain"]
    _require(type(toolchain) is dict
             and set(toolchain) == {"rust", "targets"}
             and type(toolchain["rust"]) is str
             and _STABLE.fullmatch(toolchain["rust"]) is not None
             and type(toolchain["targets"]) is dict
             and set(toolchain["targets"]) == set(LANES),
             "invalid payload record build toolchain")
    for lane in LANES:
        row = toolchain["targets"][lane]
        platform, target = package_assemble.LANE_PLATFORMS[lane]
        _require(type(row) is dict
                 and set(row) == {"platform", "target", "rustflags"}
                 and type(row["platform"]) is str
                 and row["platform"] == platform
                 and type(row["target"]) is str
                 and row["target"] == target
                 and type(row["rustflags"]) is dict
                 and all(type(key) is str and type(value) is str
                         for key, value in row["rustflags"].items()),
                 "invalid payload record target build settings")
        if lane == "msi":
            _require(row["rustflags"].get(
                "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS")
                == "-C target-feature=+crt-static",
                "payload record omits the Windows static CRT setting")
    packaging = reusable["packagingTools"]
    _require(type(packaging) is dict
             and set(packaging) == {"toolLockSha256"}
             and intake._matches(_SHA, packaging["toolLockSha256"]),
             "invalid payload record packaging tools")

    lanes = record["lanes"]
    _require(type(lanes) is dict and set(lanes) == set(LANES),
             "invalid payload record lanes")
    identifiers = [provenance["admissionArtifact"]["artifactId"]]
    names = [provenance["admissionArtifact"]["name"]]
    digests = [provenance["admissionArtifact"]["digest"]]
    accounts = set()
    for lane in LANES:
        row = lanes[lane]
        _require(type(row) is dict
                 and set(row) == {
                     "platform", "target", "payloadArtifact",
                     "receiptArtifact", "facts", "buildInfo"},
                 f"invalid payload record {lane} lane fields")
        platform, target = package_assemble.LANE_PLATFORMS[lane]
        _require(type(row["platform"]) is str and row["platform"] == platform
                 and type(row["target"]) is str and row["target"] == target,
                 f"invalid payload record {lane} target")
        payload_name, receipt_name = _payload_names(lane)
        payload_pin = _artifact_pin(
            row["payloadArtifact"], label=f"{lane} payload artifact",
            name=payload_name)
        receipt_pin = _artifact_pin(
            row["receiptArtifact"], label=f"{lane} receipt artifact",
            name=receipt_name)
        identifiers += [payload_pin["artifactId"], receipt_pin["artifactId"]]
        names += [payload_pin["name"], receipt_pin["name"]]
        digests += [payload_pin["digest"], receipt_pin["digest"]]
        facts = row["facts"]
        expected_fact_keys = (
            {"binaries", "archiveSha256", "archiveBytes",
             "inventorySha256", "inventoryBytes"} if lane == "linux"
            else {"binaries"})
        _require(type(facts) is dict
                 and set(facts) == expected_fact_keys,
                 f"invalid payload record {lane} facts fields")
        if lane == "linux":
            _require(facts["archiveSha256"] == payload_pin["digest"]
                     and facts["archiveBytes"] == payload_pin["size"]
                     and type(facts["archiveSha256"]) is str
                     and intake._matches(_SHA, facts["archiveSha256"])
                     and type(facts["archiveBytes"]) is int
                     and facts["archiveBytes"] == payload_pin["size"]
                     and intake._matches(_SHA, facts["inventorySha256"])
                     and type(facts["inventoryBytes"]) is int
                     and 0 < facts["inventoryBytes"] < 10**20,
                     "invalid payload record Linux payload facts")
            binary_names = payload.BINARIES
        else:
            binary_names = tuple(native.BINARY_LAYOUTS[lane])
        binaries = facts["binaries"]
        _require(type(binaries) is dict
                 and set(binaries) == set(binary_names),
                 f"invalid payload record {lane} binaries")
        for name in binary_names:
            binary = binaries[name]
            _require(type(binary) is dict
                     and set(binary) == {"sha256", "bytes"}
                     and intake._matches(_SHA, binary["sha256"])
                     and type(binary["bytes"]) is int
                     and 0 < binary["bytes"] <= MAX_BINARY_BYTES,
                     f"invalid payload record {lane} binary fact")
        build_info = row["buildInfo"]
        _require(type(build_info) is list and 1 <= len(build_info) <= 8,
                 f"invalid payload record {lane} GUI build-info")
        slices = set()
        for entry in build_info:
            _require(type(entry) is dict
                     and set(entry) == {"slice", "offset", "fields"}
                     and type(entry["slice"]) is str and bool(entry["slice"])
                     and type(entry["offset"]) is int
                     and entry["offset"] >= 0
                     and type(entry["fields"]) is dict
                     and set(entry["fields"]) == set(build_info_record.KEYS),
                     f"invalid payload record {lane} GUI build-info record")
            fields = entry["fields"]
            _require(all(type(fields[key]) is str
                         for key in build_info_record.KEYS)
                     and fields["release"] == "1"
                     and fields["version"] == reusable["version"]
                     and fields["commit"] == source["revision"]
                     and fields["date"] == date
                     and _ACCOUNT.fullmatch(fields["account"]) is not None,
                     f"payload record {lane} GUI build-info differs from "
                     "reusable identity")
            slices.add(entry["slice"])
            accounts.add(fields["account"])
        _require(len(slices) == len(build_info),
                 f"payload record {lane} GUI build-info repeats a slice")
    _require(len(accounts) == 1,
             "payload record GUI build-info accounts differ across lanes")

    package_inputs_record = record["packageInputs"]
    _require(type(package_inputs_record) is dict
             and set(package_inputs_record) == {"msi", "dmg"},
             "invalid payload record input pins fields")
    for lane in ("msi", "dmg"):
        row = package_inputs_record[lane]
        _require(type(row) is dict
                 and set(row) == {"pinsSha256", "upload"}
                 and intake._matches(_SHA, row["pinsSha256"]),
                 f"invalid payload record {lane} input pin")
        upload = row["upload"]
        _require(type(upload) is dict
                 and set(upload) == {
                     "artifactName", "artifactId", "digest"}
                 and type(upload["artifactName"]) is str
                 and upload["artifactName"]
                 == inputs_workflow.ARTIFACT_NAMES[lane]
                 and type(upload["artifactId"]) is int
                 and 0 < upload["artifactId"] < 10**20
                 and intake._matches(_SHA, upload["digest"]),
                 f"invalid payload record {lane} input upload identity")
        identifiers.append(upload["artifactId"])
        names.append(upload["artifactName"])
        digests.append(upload["digest"])
    _require(len(identifiers) == len(set(identifiers))
             and len(names) == len(set(names))
             and len(digests) == len(set(digests)),
             "payload record artifact pins are not distinct")
    return record


def main(argv=None, environ=None):
    parser = inputs_workflow._RefusingArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("assemble", "pins"))
    source = os.environ if environ is None else environ
    env = dict(source)
    token = env.pop(TOKEN_ENV, None)
    if token is not None and os.environ.get(TOKEN_ENV) == token:
        os.environ.pop(TOKEN_ENV, None)
    try:
        arguments = parser.parse_args(argv)
        if arguments.phase == "assemble":
            assemble_from_environment(env, token=token)
        else:
            if token is not None:
                raise Refused("credential-free pins step received a read token")
            emit_pins_from_environment(env)
    except (Refused, SystemExit):
        print(REFUSED_MESSAGE, file=sys.stderr)
        return 1
    except Exception:
        print(FAILED_MESSAGE, file=sys.stderr)
        return 1
    if arguments.phase == "assemble":
        print("PASS: retained payload record assembled and measured.")
    else:
        print("PASS: payload record identity validated; separate outputs emitted.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
