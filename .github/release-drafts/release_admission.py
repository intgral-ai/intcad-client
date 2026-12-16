"""Protected, default-closed release admission of reusable Platform evidence.

The owner-approved control file lists exact Client source pins, release
identity and Platform evidence pins. It starts empty. An approval is not
inferred from the uploaded record, a provider response or a candidate file.
This release-only adapter accepts only the exact protected
``desktop-release.yml@main`` root; a direct ``desktop-build.yml@main`` dispatch
remains an ordinary build. It reads one by-ID record through the bounded
transport in ``release_qualification_readback``, resolves the exact Engine from
the admitted checkout's raw manifest and lock, and emits a per-run release
binding whose ``qualificationSha256`` is the verified raw record digest.

The control file schema (all fields required, no extras)::

    {
      "schemaVersion": 1,
      "kind": "intcad-client-platform-eligibility-approvals",
      "approvals": [{
        "source": {"ref", "revision", "tree", "lockSha256"},
        "release": {"version", "contractSha256"},
        "platform": {
          "workflowId", "gateJobId", "artifactId", "archiveSha256",
          "record": {"controlSha", "runId", "policySha256", "sourceRevision",
                     "sourceTree", "sourceLockSha256", "recordSha256"}
        }
      }]
    }

Digests in the Client source/release and Platform archive/record pins use the
Client contract's ``sha256:`` prefix. Platform ``policySha256`` and
``sourceLockSha256`` keep the Platform producer's bare hex form.

The historical narrowed record is evidence, not an active approval. Adding an
entry requires a protected owner review. This tool does not grant packaging,
signing or publication authority.
"""

import argparse
from dataclasses import dataclass
from datetime import datetime, timezone
from functools import partial
from hashlib import sha256
import http.client
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import time
from urllib.error import HTTPError, URLError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener

import release_rehearsal as rehearsal
from platform_eligibility_artifact import PlatformEligibilityArtifactPins
from platform_release_eligibility import (
    PlatformEligibilityError,
    PlatformEligibilityPins,
)
from release_candidate_qualification import (
    CandidateQualificationError,
    ClientAdmission,
    ClientLockFacts,
    ClientSourcePins,
    admit_release,
)
from release_qualification_readback import admit_from_provider


KIND = "intcad-client-platform-eligibility-approvals"
ADMISSION_KIND = "intcad-client-release-admission"
SCHEMA_VERSION = 1
REPOSITORY_ID = 1472230509
RELEASE_CALLER_REF = rehearsal.RELEASE_CALLER_REF
REHEARSAL_CALLER_REF = rehearsal.REHEARSAL_CALLER_REF
_PROVIDER_DEADLINE_SECONDS = 30
MAX_APPROVAL_BYTES = 64 * 1024
MAX_SOURCE_BYTES = 8 * 1024 * 1024
_GIT_SHA = re.compile(r"[0-9a-f]{40}")
_BARE_SHA256 = re.compile(r"[0-9a-f]{64}")
_PREFIXED_SHA256 = re.compile(r"sha256:[0-9a-f]{64}")
_REF = re.compile(r"refs/(?:heads|tags)/[A-Za-z0-9][A-Za-z0-9._/-]*")
_VERSION = re.compile(
    r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"
    r"(?:-(?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*)"
    r"(?:\.(?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*))*)?"
)
_ENGINE_URL = "git+https://github.com/intgral-ai/intcad-platform"
_ENGINE_ATTRIBUTE = re.compile(
    r"(?:^|[,{]\s*)(git|rev)\s*=\s*\"([^\"]*)\""
)
_ENGINE_SOURCE = re.compile(
    r"git\+https://github\.com/intgral-ai/intcad-platform\?rev=([0-9a-f]{40})#\1"
)
_API = "repos/intgral-ai/intcad-platform/actions/"
# Exact GitHub signed-download hosts. pipelines is the documented download
# host. GitHub now redirects eligibility ZIPs and gate-job logs to the bounded
# productionresultssaN regional family, so only a hostname that fully matches
# one to three decimal digits is accepted. No wildcard blob, suffix or
# substring match is allowed.
_REDIRECT_HOSTS = frozenset({"pipelines.actions.githubusercontent.com"})
_PRODUCTION_RESULTS_HOST = re.compile(
    r"productionresultssa[0-9]{1,3}\.blob\.core\.windows\.net"
)
_ACCEPT = "application/vnd.github+json"
_USER_AGENT = "intcad-client-release-admission"


def _approved_host(hostname):
    if hostname in _REDIRECT_HOSTS:
        return True
    return (type(hostname) is str
            and _PRODUCTION_RESULTS_HOST.fullmatch(hostname) is not None)


def _approved_redirect(url):
    try:
        target = urlsplit(url)
        port = target.port
    except ValueError:
        return False
    return (target.scheme == "https" and port in (None, 443)
            and target.username is None and target.password is None
            and _approved_host(target.hostname))


class _BoundedGitHubRedirect(HTTPRedirectHandler):
    """Follow only GitHub's fixed signed-download redirect without a token."""

    def redirect_request(self, request, fp, code, msg, headers, newurl):
        _require(_approved_redirect(newurl), "unapproved Platform eligibility redirect")
        return Request(newurl, headers={"Accept": "*/*", "User-Agent": _USER_AGENT})


class AdmissionError(ValueError):
    """A release admission was refused; no binding or admission was issued."""


@dataclass(frozen=True, kw_only=True)
class ApprovedAdmission:
    """One owner-approved Client source and Platform evidence tuple."""

    source: ClientSourcePins
    version: str
    contract_sha256: str
    platform_pins: PlatformEligibilityArtifactPins


def _require(condition, message):
    if not condition:
        raise AdmissionError(message)


def require_release_caller(env, event, policy):
    """Require the exact protected release root, not a direct desktop build."""
    try:
        facts = policy.admit_run(env, event)
    except policy.PolicyError as error:
        raise AdmissionError(str(error)) from error
    caller = env.get("GITHUB_WORKFLOW_REF")
    _require(caller in (RELEASE_CALLER_REF, REHEARSAL_CALLER_REF),
             "release admission requires the protected release or rehearsal caller")
    _require(facts.get("purpose") == (
        "rehearsal" if caller == REHEARSAL_CALLER_REF else "release"),
        "release admission caller purpose differs")
    return facts


def _exact(value, fields, label):
    _require(type(value) is dict and set(value) == set(fields), f"invalid {label} fields")


def digest(raw):
    return "sha256:" + sha256(raw).hexdigest()


_digest = digest


def _unique_object(pairs):
    result = {}
    for key, value in pairs:
        _require(key not in result, "duplicate approval JSON key")
        result[key] = value
    return result


def _reject_constant(_):
    raise AdmissionError("non-finite approval JSON number")


def _regular_bytes(path, limit, label):
    try:
        descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except OSError as error:
        raise AdmissionError(f"cannot open {label}") from error
    try:
        with os.fdopen(descriptor, "rb") as stream:
            _require(stat.S_ISREG(os.fstat(stream.fileno()).st_mode), f"{label} must be a regular file")
            raw = stream.read(limit + 1)
    except OSError as error:
        raise AdmissionError(f"cannot read {label}") from error
    _require(0 < len(raw) <= limit, f"invalid {label} size")
    return raw


def _positive_int(value):
    return type(value) is int and 0 < value < 10**20


def _matches(pattern, value):
    return type(value) is str and pattern.fullmatch(value) is not None


def _record_pins(value):
    _exact(value, {
        "controlSha", "runId", "policySha256", "sourceRevision", "sourceTree",
        "sourceLockSha256", "recordSha256",
    }, "Platform record pins")
    _require(_matches(_GIT_SHA, value["controlSha"])
             and _positive_int(value["runId"])
             and _matches(_BARE_SHA256, value["policySha256"])
             and _matches(_GIT_SHA, value["sourceRevision"])
             and _matches(_GIT_SHA, value["sourceTree"])
             and _matches(_BARE_SHA256, value["sourceLockSha256"])
             and _matches(_PREFIXED_SHA256, value["recordSha256"]),
             "invalid Platform record pins")
    return PlatformEligibilityPins(
        control_sha=value["controlSha"], run_id=value["runId"],
        policy_sha256=value["policySha256"], source_revision=value["sourceRevision"],
        source_tree=value["sourceTree"], source_lock_sha256=value["sourceLockSha256"],
        record_sha256=value["recordSha256"],
    )


def _parse_approval(value):
    _exact(value, {"source", "release", "platform"}, "approval")
    source, release, platform = value["source"], value["release"], value["platform"]
    _exact(source, {"ref", "revision", "tree", "lockSha256"}, "approval source")
    _require(_matches(_REF, source["ref"])
             and _matches(_GIT_SHA, source["revision"])
             and _matches(_GIT_SHA, source["tree"])
             and _matches(_PREFIXED_SHA256, source["lockSha256"]),
             "invalid approval source pins")
    _exact(release, {"version", "contractSha256"}, "approval release")
    _require(_matches(_VERSION, release["version"])
             and _matches(_PREFIXED_SHA256, release["contractSha256"]),
             "invalid approval release identity")
    _exact(platform, {"workflowId", "gateJobId", "artifactId", "archiveSha256", "record"},
           "approval platform")
    _require(_positive_int(platform["workflowId"]) and _positive_int(platform["gateJobId"])
             and _positive_int(platform["artifactId"])
             and _matches(_PREFIXED_SHA256, platform["archiveSha256"]),
             "invalid approval platform identity")
    return ApprovedAdmission(
        source=ClientSourcePins(
            ref=source["ref"], revision=source["revision"], tree=source["tree"],
            lock_sha256=source["lockSha256"],
        ),
        version=release["version"],
        contract_sha256=release["contractSha256"],
        platform_pins=PlatformEligibilityArtifactPins(
            record=_record_pins(platform["record"]), workflow_id=platform["workflowId"],
            gate_job_id=platform["gateJobId"], artifact_id=platform["artifactId"],
            archive_sha256=platform["archiveSha256"],
        ),
    )


def load_approved_admission(path, *, source_revision):
    """Return the one owner approval for the admitted Client source revision."""
    raw = _regular_bytes(path, MAX_APPROVAL_BYTES, "release admission approvals")
    return approved_admission_from_bytes(raw, source_revision=source_revision)


def approved_admission_from_bytes(raw, *, source_revision):
    """Return the one owner approval for the source revision in these bytes."""
    _require(type(source_revision) is str and _GIT_SHA.fullmatch(source_revision) is not None,
             "invalid admitted source revision")
    _require(type(raw) is bytes and 0 < len(raw) <= MAX_APPROVAL_BYTES,
             "invalid release admission approvals")
    try:
        value = json.loads(
            raw.decode("utf-8"), object_pairs_hook=_unique_object, parse_constant=_reject_constant,
        )
    except AdmissionError:
        raise
    except (UnicodeDecodeError, ValueError, RecursionError) as error:
        raise AdmissionError("invalid release admission approvals JSON") from error
    _exact(value, {"schemaVersion", "kind", "approvals"}, "release admission approvals")
    _require(type(value["schemaVersion"]) is int and value["schemaVersion"] == SCHEMA_VERSION
             and value["kind"] == KIND and type(value["approvals"]) is list,
             "invalid release admission approvals header")
    matches = []
    for item in value["approvals"]:
        approved = _parse_approval(item)
        if approved.source.revision == source_revision:
            matches.append(approved)
    _require(len(matches) == 1,
             "no approved release admission for this source" if not matches
             else "expected exactly one approved release admission for this source")
    return matches[0]


def build_release_binding(approved, *, repository_id, run_id, run_attempt, workflow_sha,
                          purpose="release"):
    """Create the current run's binding from one owner approval.

    A rehearsal binding carries the explicit ``purpose`` field so it is part
    of the canonical binding digest; an ordinary release binding has no
    ``purpose`` field and keeps its existing bytes.
    """
    try:
        rehearsal.validate_purpose(purpose)
    except ValueError as error:
        raise AdmissionError(str(error)) from None
    _require(type(approved) is ApprovedAdmission, "invalid approved release admission")
    _require(type(repository_id) is int and repository_id == REPOSITORY_ID,
             "wrong release repository")
    _require(_positive_int(run_id) and _positive_int(run_attempt) and run_attempt == 1,
             "expected the first attempt of an admitted release")
    _require(type(workflow_sha) is str and _GIT_SHA.fullmatch(workflow_sha) is not None,
             "invalid release workflow revision")
    source = approved.source
    binding = {
        "repositoryId": repository_id,
        "runId": run_id,
        "runAttempt": run_attempt,
        "workflowSha": workflow_sha,
        "version": approved.version,
        "sourceRef": source.ref,
        "sourceRevision": source.revision,
        "sourceTree": source.tree,
        "lockSha256": source.lock_sha256,
        "qualificationSha256": approved.platform_pins.record.record_sha256,
        "contractSha256": approved.contract_sha256,
    }
    if purpose == "rehearsal":
        binding["purpose"] = "rehearsal"
    return binding


def resolved_engine_from_sources(cargo_toml, cargo_lock):
    """Resolve one Engine revision from the raw Desktop manifest and lock."""
    _require(type(cargo_toml) is bytes and 0 < len(cargo_toml) <= MAX_SOURCE_BYTES
             and type(cargo_lock) is bytes and 0 < len(cargo_lock) <= MAX_SOURCE_BYTES,
             "invalid Desktop manifest or lock bytes")
    try:
        manifest = cargo_toml.decode("utf-8")
        lock = cargo_lock.decode("utf-8")
    except UnicodeDecodeError as error:
        raise AdmissionError("invalid Desktop manifest or lock encoding") from error

    declarations = [
        line.strip() for line in manifest.splitlines()
        if re.match(r"\s*solidcraft-engine\s*=", line)
    ]
    _require(len(declarations) == 1, "expected exactly one Engine manifest declaration")
    attributes = dict(_ENGINE_ATTRIBUTE.findall(declarations[0]))
    _require(len(attributes) == 2 and attributes.get("git") == _ENGINE_URL.removeprefix("git+")
             and _GIT_SHA.fullmatch(attributes.get("rev", "")) is not None,
             "Engine manifest does not pin the canonical Platform git revision")
    manifest_revision = attributes["rev"]

    engines = []
    for block in lock.split("[[package]]")[1:]:
        if re.search(r'^name = "solidcraft-engine"$', block, flags=re.M):
            engines.append(block)
    _require(len(engines) == 1, "expected exactly one resolved Engine package in the lock")
    sources = re.findall(r'^source = "([^"]+)"$', engines[0], flags=re.M)
    _require(len(sources) == 1, "expected exactly one resolved Engine source")
    match = _ENGINE_SOURCE.fullmatch(sources[0])
    _require(match is not None and match[1] == manifest_revision,
             "resolved Engine source does not match the approved manifest revision")
    return match[1]


def admission_record(approved, binding, raw_binding, *, run_id, run_attempt, workflow_sha):
    """Return a bounded private admission record for the emitted binding bytes."""
    _require(type(approved) is ApprovedAdmission and type(binding) is dict
             and type(raw_binding) is bytes and bool(raw_binding),
             "invalid release admission inputs")
    _require(_positive_int(run_id) and run_id == binding.get("runId")
             and run_attempt == 1 and binding.get("runAttempt") == run_attempt
             and workflow_sha == binding.get("workflowSha")
             and binding.get("repositoryId") == REPOSITORY_ID
             and binding.get("qualificationSha256") == approved.platform_pins.record.record_sha256,
             "release binding context or qualification differs")
    try:
        raw_value = json.loads(raw_binding.decode("utf-8"), object_pairs_hook=_unique_object,
                               parse_constant=_reject_constant)
    except (UnicodeDecodeError, ValueError, RecursionError) as error:
        raise AdmissionError("invalid release binding bytes") from error
    _require(type(raw_value) is dict and raw_value == binding,
             "release binding bytes differ from the binding")
    purpose = rehearsal.binding_purpose(binding)
    source = approved.source
    record = {
        "schemaVersion": 1,
        "kind": ADMISSION_KIND,
        "repositoryId": REPOSITORY_ID,
        "runId": run_id,
        "runAttempt": run_attempt,
        "workflowSha": workflow_sha,
        "bindingSha256": _digest(raw_binding),
        "qualificationSha256": approved.platform_pins.record.record_sha256,
        "engineRevision": approved.platform_pins.record.source_revision,
        "source": {
            "ref": source.ref, "revision": source.revision, "tree": source.tree,
            "lockSha256": source.lock_sha256,
        },
        "platform": {
            "workflowId": approved.platform_pins.workflow_id,
            "runId": approved.platform_pins.record.run_id,
            "gateJobId": approved.platform_pins.gate_job_id,
            "artifactId": approved.platform_pins.artifact_id,
            "archiveSha256": approved.platform_pins.archive_sha256,
        },
    }
    if purpose == "rehearsal":
        record["purpose"] = "rehearsal"
    return record


def provider_fetch(path, limit, token=None):
    """Read one bounded fixed-host GitHub API route with only approved redirects.

    The 30-second value bounds individual socket operations and rejects a
    response whose read returns after that elapsed time. It is not an
    interruptible total wall-clock deadline; the job timeout remains the outer
    execution bound.
    """
    _require(type(path) is str and path.startswith(_API) and type(limit) is int and limit > 0,
             "invalid Platform eligibility provider route")
    if token is None:
        token = os.environ.get("PLATFORM_EVIDENCE_TOKEN", "")
    _require(type(token) is str and bool(token), "missing read-only Platform evidence credential")
    request = Request(f"https://api.github.com/{path}", headers={
        "Accept": _ACCEPT,
        "Authorization": f"Bearer {token}",
        "User-Agent": _USER_AGENT,
    })
    # A fixed empty ProxyHandler prevents ambient proxy state from choosing a
    # provider host. The redirect handler never forwards the bearer token.
    opener = build_opener(ProxyHandler({}), _BoundedGitHubRedirect())
    started = time.monotonic()
    try:
        with opener.open(request, timeout=_PROVIDER_DEADLINE_SECONDS) as response:
            try:
                final = urlsplit(response.geturl())
                final_port = final.port
            except ValueError:
                final, final_port = None, None
            _require(response.status == 200 and final is not None and final.scheme == "https"
                     and final_port in (None, 443) and final.username is None
                     and final.password is None
                     and (final.hostname == "api.github.com"
                          or _approved_host(final.hostname)),
                     "Platform eligibility provider read failed")
            raw = response.read(limit + 1)
    except (HTTPError, URLError, http.client.HTTPException, OSError) as error:
        raise OSError("Platform eligibility provider read failed") from error
    _require(time.monotonic() - started <= _PROVIDER_DEADLINE_SECONDS,
             "Platform eligibility provider deadline exceeded")
    _require(0 < len(raw) <= limit, "Expected a bounded Platform eligibility provider response.")
    return raw


def checkout_facts(candidate, approved, policy):
    """Measure the exact fixed candidate checkout and resolve its Engine."""
    _require(type(approved) is ApprovedAdmission, "invalid approved release admission")
    policy.verify_checkout(candidate)
    source = approved.source
    _require((source.ref, source.revision, source.tree, source.lock_sha256)
             == (policy.SOURCE_REF, policy.SOURCE_COMMIT, policy.SOURCE_TREE,
                 "sha256:" + policy.LOCK_SHA256),
             "approved Client source differs from the protected candidate")
    root = Path(candidate).resolve()
    desktop = root / "desktop"
    _require(desktop.is_dir() and not desktop.is_symlink(), "invalid Desktop workspace")
    lock = _regular_bytes(desktop / "Cargo.lock", MAX_SOURCE_BYTES, "Desktop lock")
    manifest = _regular_bytes(desktop / "Cargo.toml", MAX_SOURCE_BYTES, "Desktop manifest")
    _require(_digest(lock) == "sha256:" + policy.LOCK_SHA256,
             "Desktop lock digest differs from policy")
    return ClientLockFacts(
        root=root, revision=source.revision, tree=source.tree, desktop_lock=lock,
        engine_revision=resolved_engine_from_sources(manifest, lock),
    )


# develop's build_stamps accepts SOURCE_DATE_EPOCH up to 9999-12-31T23:59:59Z.
_LAST_FOUR_DIGIT_YEAR = 253_402_300_799


def admission_outputs(record, binding, *, source_date_epoch):
    """The job outputs of one admission.

    ``version`` and ``source_date_epoch`` are the expectations of the
    build-info record checks downstream (design W, section 4).
    ``source_date_epoch`` is the admitted commit's committer time, which
    control code read from its Git object in this job; it is not part of the
    binding.
    """
    _require(type(source_date_epoch) is int
             and 0 < source_date_epoch <= _LAST_FOUR_DIGIT_YEAR,
             "invalid admitted source date")
    _require(type(record) is dict and type(binding) is dict
             and (binding.get("runId"), binding.get("runAttempt"), binding.get("workflowSha"))
             == (record.get("runId"), record.get("runAttempt"), record.get("workflowSha")),
             "release admission outputs name another run")
    purpose = rehearsal.binding_purpose(binding)
    _require(record.get("purpose") == ("rehearsal" if purpose == "rehearsal" else None)
             if purpose == "rehearsal" else "purpose" not in record,
             "release admission purpose differs from its binding")
    return {
        "approved": "true",
        "purpose": purpose,
        "artifact_prefix": rehearsal.artifact_prefix(purpose),
        "retention_90": str(rehearsal.retention_days(90, purpose)),
        "retention_7": str(rehearsal.retention_days(7, purpose)),
        "binding_sha256": record["bindingSha256"],
        "qualification_sha256": record["qualificationSha256"],
        "engine_revision": record["engineRevision"],
        "source_revision": record["source"]["revision"],
        "source_tree": record["source"]["tree"],
        "lock_sha256": record["source"]["lockSha256"],
        "workflow_sha": record["workflowSha"],
        "run_id": record["runId"],
        "run_attempt": record["runAttempt"],
        "version": binding["version"],
        "source_date_epoch": str(source_date_epoch),
    }


def _outputs(path, values):
    with Path(path).open("a", encoding="utf-8") as output:
        for key, value in values.items():
            _require("\n" not in str(value) and "\r" not in str(value), "invalid release admission output")
            print(f"{key}={value}", file=output)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.parse_args()
    try:
        source_revision = os.environ.get("RELEASE_SOURCE_COMMIT", "")
        candidate_value = os.environ.get("RELEASE_CANDIDATE", "")
        approvals_value = os.environ.get("RELEASE_APPROVALS", "")
        _require(bool(candidate_value) and bool(approvals_value),
                 "missing release admission candidate or approvals path")
        candidate = Path(candidate_value)
        approvals = Path(approvals_value)
        runner_temp = Path(os.environ.get("RUNNER_TEMP", ""))
        _require(runner_temp.is_absolute(), "invalid RUNNER_TEMP")
        sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "scripts"))
        import desktop_build_policy as policy

        event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_bytes())
        caller = require_release_caller(os.environ, event, policy)
        purpose = caller["purpose"]
        expected_lane = caller["lane"] or ""
        _require(os.environ.get("INTCAD_REHEARSAL_LANE", "") == expected_lane,
                 "rehearsal lane input differs from the caller event")
        run_id, run_attempt = caller["run_id"], caller["run_attempt"]
        repository_id, workflow_sha = caller["repository_id"], caller["workflow_sha"]
        approved = load_approved_admission(approvals, source_revision=source_revision)
        # Remove the read credential before any candidate checkout measurement so
        # ambient child Git processes cannot inherit it.
        token = os.environ.pop("PLATFORM_EVIDENCE_TOKEN", "")
        _require(bool(token), "missing read-only Platform evidence credential")
        binding = build_release_binding(
            approved, repository_id=repository_id, run_id=run_id,
            run_attempt=run_attempt, workflow_sha=workflow_sha,
            purpose=purpose,
        )
        checkout = checkout_facts(candidate, approved, policy)
        # The committer time of the admitted commit, from its Git object.
        source_date_epoch = policy.source_date_epoch(candidate, policy.SOURCE_COMMIT)
        result = admit_from_provider(
            admissions=(ClientAdmission(
                binding=binding, source_pins=approved.source, checkout=checkout,
            ),),
            platform_pins=approved.platform_pins,
            now=lambda: datetime.now(timezone.utc),
            fetch=partial(provider_fetch, token=token),
        )
        _require(result.qualification_sha256 == binding["qualificationSha256"],
                 "verified Platform qualification digest differs from approval")
        _require(result.bindings[0] == binding,
                 "verified release binding differs from the admitted release")
        raw_binding = json.dumps(result.bindings[0], separators=(",", ":"), sort_keys=True).encode()
        record = admission_record(
            approved, result.bindings[0], raw_binding, run_id=run_id,
            run_attempt=run_attempt, workflow_sha=workflow_sha,
        )
        root = runner_temp / "intcad-release-admission"
        root.mkdir(mode=0o700)
        admission_raw = (json.dumps(record, separators=(",", ":"), sort_keys=True) + "\n").encode()
        for name, raw in (("binding.json", raw_binding), ("admission.json", admission_raw)):
            descriptor = os.open(root / name, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            os.fchmod(descriptor, 0o600)
            with os.fdopen(descriptor, "wb") as output:
                output.write(raw)
        _require((record["runId"], record["runAttempt"]) == (run_id, run_attempt),
                 "release admission record names another run")
        _outputs(os.environ["GITHUB_OUTPUT"], admission_outputs(
            record, result.bindings[0], source_date_epoch=source_date_epoch))
    except (AdmissionError, CandidateQualificationError, PlatformEligibilityError,
            KeyError, OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Release admission refused: {error}\n")


if __name__ == "__main__":
    main()
