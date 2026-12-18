"""Default-closed Linux tarball policy, same-run pins selection and producer.

The registered ``desktop-build.yml`` path uses these narrow modes:

``policy``
    Reads schema version 2 of the versioned ``linux_tarball_policy.json`` with
    no token and no artifact I/O. It emits ``enabled=true|false``. The
    checked-in policy is disabled. Only a protected owner change can enable it.
``authorize``
    Runs after the versioned policy is enabled and ``inputs_linux`` succeeded.
    It parses and strictly validates ``needs.inputs_linux.outputs.pins`` through
    ``package_inputs_workflow.parse_input_pins`` for lane ``linux``, binds it to
    the current run, attempt, workflow SHA, control tool lock and release
    binding, selects this format's ``formats[<kind>]`` record and the shared
    auxiliary member, and writes a private selection carrying the policy digest.
    It reads no artifact and uses no artifact token.
``acquire``
    The token-bearing read step. It revalidates the private selection, then
    downloads only the fixed Client admission, outer
    ``intcad-package-inputs-linux`` upload and payload artifacts by
    authoritative ID through the pinned bounded reader. The outer upload is
    measured by ID with ``package_inputs_workflow.verify_input_upload`` and
    shared member/upload limits; its exact original ``approval-<kind>.zip`` and
    ``auxiliary.zip`` member bytes are compared with the pinned inner digests
    and approval JSON digest before the existing readers unpack them. No
    recompression or outer-ZIP mode is used. It writes an acquisition manifest
    and does not run the tar producer.
``stage``
    Token-free. It revalidates the private selection and manifest, re-hashes the
    staged inputs, invokes the existing strict
    ``make_linux_tarball.produce_from_verified_payload`` and reads back the local
    result.

``readback``
    The separate scoped post-upload read step. It downloads the uploaded tar
    artifact by ID through the same bounded reader, verifies the exact upload
    identity, archive digest/size, strict ZIP members, uploaded handoff and the
    tar member digest before emitting ``verified=true``.
``intake``
    One consumer's token-bearing read step. It re-reads the verified tar
    artifact and the separate protected release admission by ID, verifies the
    readback facts, exact ZIP members, handoff, binding and tar bytes through
    ``verify_linux_fanout``, and stages them in the consumer's private
    workspace. It writes an intake receipt whose ``inputVerified`` result is
    explicitly not ``qualified`` and has no lifecycle or package acceptance.
``track``
    Token-free. It re-verifies the intake receipt against the digest that
    ``intake`` emitted, the trusted environment release binding and the staged
    bytes, writes a ``BLOCKED`` acceptance record and exits 78. The tar
    lifecycle, Arch and Flatpak recipes, pinned tooling/runtime, rights and
    evidence do not exist; no diagnostic, older package or provisional
    artifact is substituted.
``smoke``
    Token-free local subset for the tar consumer only. It reloads the exact
    receipt, binding and staged bytes through ``_load_intake``, installs only
    the canonical regular files and directories into a fresh disposable prefix
    under ``RUNNER_TEMP`` with a bounded audited extractor, and runs the
    installed ``intcad``/``intcad-cli`` versions plus the existing offline CLI
    save/reopen check through a separately pinned trusted runner. The tracked
    protocol-1 implementation is the self-contained
    ``linux_tar_smoke_runner.py``; its control pins the exact launcher bytes.
    The control is the fixed ``linux_tar_smoke_control.json`` of the trusted
    control checkout this controller runs from. It is accepted only when that
    checkout is at the workflow revision and the bytes match the digest the
    workflow pins; the launcher it names is read from the same checkout. No
    candidate, artifact or host-mounted path can supply either. Before
    installing or running anything, the controller measures the GitHub-hosted
    Jammy runner through ``linux_tar_smoke_host.facts`` and records the runner
    image, sandbox and library versions in the evidence.
    It writes partial smoke evidence only after every check passes. GUI, login,
    Agent, update, recovery and formal acceptance remain NOT_RUN, and
    version/CLI evidence is never complete package qualification. No package or
    third-party build hook runs.

The versioned policy never carries a run-bound digest, approval or artifact ID.
The same-run ``inputs_linux`` pins output supplies those exact values after the
current attempt binding exists; no environment, environment pin secret or
runtime-pin document is read by these consumers. The module does not create an
environment, secret or approval and does not grant signing or publication
authority.
"""

import argparse
import contextlib
import gzip
import hashlib
import json
import os
from pathlib import Path
from pathlib import PurePosixPath
import re
import select
import signal
import stat
import subprocess
import tempfile
import sys
import tarfile
import time
import zipfile
import zlib

import linux_build_payload as payload
import linux_build_payload_github as transport
import make_linux_tarball as producer
from verify_release_bytes import (
    ZIP_DESCRIPTOR, Blocked, check_zip_members, measure_payload,
    read_local_header,
)

# The strict fan-out intake lives with the other registered workflow scripts.
_SCRIPTS = Path(__file__).resolve().parent.parent / "scripts"
if str(_SCRIPTS) not in sys.path:
    sys.path.insert(0, str(_SCRIPTS))
import desktop_build_policy as build_policy
import release_rehearsal as rehearsal
import linux_tar_smoke_host as smoke_host
import verify_linux_fanout as fanout


POLICY_KIND = "intcad-client-linux-tarball-policy"
POLICY_SCHEMA_VERSION = 2
SELECTION_KIND = "intcad-client-linux-tarball-selection"
ACQUISITION_KIND = "intcad-client-linux-tarball-acquisition"
INTAKE_KIND = "intcad-client-linux-tarball-intake"
ACCEPTANCE_KIND = "intcad-client-linux-tarball-acceptance"
APPROVAL_ARTIFACT_NAME = "intcad-client-linux-tarball-approval"
AUXILIARY_ARTIFACT_NAME = "intcad-client-linux-tarball-auxiliary"
ADMISSION_ARTIFACT_NAME = "intcad-release-admission"
TARBALL_ARTIFACT_NAME = "intcad-client-linux-tarball-x86_64"
WORK_NAME = "intcad-linux-tarball"
FANOUT_WORK_PREFIX = "intcad-linux-fanout"
STAGING_NAME = "staging"
PUBLISHED_NAME = "published"
READBACK_NAME = "readback"
SELECTION_NAME = "selection.json"
MANIFEST_NAME = "acquisition.json"
INTAKE_NAME = "intake.json"
ACCEPTANCE_NAME = "acceptance.json"
FANOUT_CONSUMERS = ("tar", "arch", "flatpak")
TARBALL_FORMAT = producer.TARBALL_FORMAT
TARGET = payload.TARGET
REPOSITORY = payload.REPOSITORY
REPOSITORY_ID = payload.REPOSITORY_ID

MAX_POLICY_BYTES = 64 * 1024
MAX_SELECTION_BYTES = 64 * 1024
MAX_MANIFEST_BYTES = 64 * 1024
MAX_INTAKE_BYTES = 16 * 1024
MAX_ACCEPTANCE_BYTES = 16 * 1024
MAX_BINDING_BYTES = 16 * 1024
MAX_ADMISSION_BYTES = 64 * 1024
MAX_APPROVAL_BYTES = 16 * 1024 * 1024
MAX_APPROVAL_ARCHIVE_BYTES = transport.MAX_PAYLOAD_BYTES
MAX_ADMISSION_ARCHIVE_BYTES = transport.MAX_PAYLOAD_BYTES
# The shared reader caps every artifact ZIP at 256 MiB. Do not declare a larger
# auxiliary bound without a separately proven transport limit.
MAX_AUXILIARY_ARCHIVE_BYTES = transport.MAX_PAYLOAD_BYTES
MAX_PAYLOAD_ARCHIVE_BYTES = transport.MAX_PAYLOAD_BYTES
# Measured tarball and package artifacts are close to 256 MiB; the 1 GiB
# per-binary payload bound and the 2 GiB release-asset limit leave ample
# headroom for the uploaded outer archive (which adds ZIP overhead).
MAX_UPLOAD_ARCHIVE_BYTES = payload.MAX_ARCHIVE_BYTES
MAX_SMOKE_CONTROL_BYTES = 64 * 1024
MAX_SMOKE_RUNNER_BYTES = 64 * 1024 * 1024
MAX_INSTALL_MEMBERS = 50_000
MAX_INSTALL_BYTES = payload.MAX_ARCHIVE_BYTES
MAX_INSTALL_FILE_BYTES = payload.MAX_ARCHIVE_BYTES
MAX_INSTALL_STREAM_BYTES = MAX_INSTALL_BYTES + 64 * 1024 * 1024
MAX_INSTALL_PATH = 1024
MAX_INSTALL_DEPTH = 32
MAX_VERSION_OUTPUT = 1024
MAX_CLI_OUTPUT = 16 * 1024
MAX_CLI_JSON_BYTES = 64 * 1024
MAX_CLI_MODEL_BYTES = 64 * 1024 * 1024
SMOKE_TIMEOUT = 60
SMOKE_RUNNER_PROTOCOL = 1
INSTALL_NAME = "intcad-linux-tar-install"
SMOKE_NAME = "intcad-linux-tar-smoke"
SMOKE_EVIDENCE_NAME = "smoke-evidence.json"
# The trusted control checkout is the checkout this controller runs from. The
# smoke control and the launcher it pins are read from nowhere else.
CONTROL_ROOT = Path(__file__).resolve().parents[2]
SMOKE_CONTROL_RELATIVE = ".github/release-drafts/linux_tar_smoke_control.json"
SMOKE_CONTROL_SCHEMA = 2
CONTROL_MEMBER = re.compile(r"[A-Za-z0-9._-]+(?:/[A-Za-z0-9._-]+)*")
MAX_HEAD_BYTES = 128

SHA = re.compile(r"sha256:[0-9a-f]{64}")
BARE_SHA = re.compile(r"[0-9a-f]{64}")
COMMIT = re.compile(r"[0-9a-f]{40}")
POSITIVE = re.compile(r"[1-9][0-9]{0,19}")
MEMBER = re.compile(r"(?:lib|share)/[^\\\x00-\x1f\x7f]+")
TARBALL_NAME = re.compile(
    r"intcad-[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?-linux-x86_64\.tar\.gz"
)
POLICY_FIELDS = {"schemaVersion", "kind", "enabled"}
SELECTION_FIELDS = {
    "schemaVersion", "kind", "policySha256", "bindingSha256",
    "pinsSha256", "pin",
}
SELECTION_PIN_FIELDS = {
    "lane", "bindingSha256", "run", "version", "source",
    "sourceDateEpoch", "toolLockSha256", "upload", "members", "format",
    "approval", "auxiliary",
}
SELECTION_APPROVAL_FIELDS = {
    "approvalMember", "approvalArchiveSha256", "approvalSha256",
    "approvalArtifact", "evidence", "inventory",
}
SELECTION_AUXILIARY_FIELDS = {"member", "sha256"}
APPROVAL_ARTIFACT_NAMES = {
    "tar": "intcad-client-linux-tarball-approval",
    "deb": "intcad-linux-deb-approval",
    "rpm": "intcad-linux-rpm-approval",
    "appimage": "intcad-linux-appimage-approval",
}
INPUT_PINS_ENV = "INTCAD_LINUX_TAR_INPUT_PINS"
TOOL_LOCK_NAME = "package_tools.lock.json"
ACQUISITION_FIELDS = {
    "schemaVersion", "kind", "policySha256", "bindingSha256", "pin",
    "binding", "approval", "auxiliary", "payload", "facts",
}
INTAKE_FIELDS = {
    "schemaVersion", "kind", "consumer", "inputVerified", "qualified",
    "lifecycle", "productAcceptance", "repositoryId", "runId", "runAttempt",
    "workflowSha", "bindingSha256", "artifact", "tarball", "handoff",
}
INTAKE_ARTIFACT_FIELDS = {"id", "archiveSha256", "archiveBytes"}
INTAKE_TARBALL_FIELDS = {"name", "sha256", "bytes"}
INTAKE_HANDOFF_FIELDS = {"sha256", "bytes"}
ACCEPTANCE_FIELDS = {
    "schemaVersion", "kind", "consumer", "status", "inputVerified", "qualified",
    "lifecycle", "package", "notAccepted", "bindingSha256", "blocked",
}
FILE_FIELDS = {"path", "sha256", "bytes"}
AUXILIARY_FIELDS = {"path"}
ADMISSION_FIELDS = {
    "schemaVersion", "kind", "repositoryId", "runId", "runAttempt",
    "workflowSha", "bindingSha256", "qualificationSha256", "engineRevision",
    "source", "platform",
}
ADMISSION_SOURCE_FIELDS = {"ref", "revision", "tree", "lockSha256"}
ADMISSION_PLATFORM_FIELDS = {
    "workflowId", "runId", "gateJobId", "artifactId", "archiveSha256",
}
SMOKE_CONTROL_KIND = "intcad-client-linux-tarball-smoke-control"
SMOKE_EVIDENCE_KIND = "intcad-client-linux-tarball-smoke-evidence"
SMOKE_CONTROL_FIELDS = {
    "schemaVersion", "kind", "target", "runnerProtocol", "runner",
}
SMOKE_RUNNER_FIELDS = {"path", "sha256", "bytes"}
SMOKE_NOT_RUN = ("gui", "login", "agent", "update", "recovery", "formal-acceptance")
REMOTE_CREDENTIALS = (
    "INTCAD_LINUX_TAR_GH_TOKEN", "INTCAD_LINUX_TAR_GH_PATH",
    "GH_TOKEN", "GITHUB_TOKEN", "ACTIONS_RUNTIME_TOKEN",
    "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN",
)

REFUSED = "Linux tarball staging refused."
FAILED_MESSAGE = "Linux tarball failed: unexpected control error."
HELD_MESSAGE = "Linux tarball held: policy or inputs unavailable."
POLICY_HELD = "Linux tarball policy is disabled."
ACQUIRED = "PASS: exact approved inputs acquired and measured privately; no tar produced."
STAGED = "PASS: private tarball produced and local readback complete; no upload verification."
PUBLISHED = "PASS: uploaded tar bytes, handoff and binding were read back; no release authorization."
INTAKE = (
    "PASS: exact remote tar bytes staged for one consumer; "
    "input verification only, not qualified and no package acceptance."
)
SMOKE = (
    "PASS: exact installed tar bytes staged and offline version/save-reopen "
    "checks passed; not qualified; GUI, login, Agent, update, recovery and "
    "formal acceptance remain NOT_RUN."
)

# The recipes below do not exist in this repository. A consumer may stage the
# exact verified tar input, but it must not substitute a diagnostic, an older
# package or a provisional artifact for a real lifecycle or format build.
FANOUT_BLOCKS = {
    "tar": (
        "tar lifecycle acceptance recipe, install/run/update/login/Agent "
        "permissions and lifecycle evidence are not provisioned",
    ),
    "arch": (
        "Arch packaging recipe, independently pinned tooling/runtime and "
        "format approval are not provisioned",
    ),
    "flatpak": (
        "Flatpak packaging recipe, independently pinned SDK/runtime, ABI "
        "compatibility evidence and format approval are not provisioned",
    ),
}


class Held(RuntimeError):
    """No usable owner authorization exists for this release binding."""


class Refused(RuntimeError):
    """The admitted inputs do not satisfy the private tarball contract."""


def _require(condition, message):
    if not condition:
        raise Refused(message)


def _matches(pattern, value):
    return type(value) is str and pattern.fullmatch(value) is not None


def _positive(value):
    return type(value) is int and 0 < value < 10**20


def _sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def _read_regular(path, limit, label):
    try:
        with producer._regular(path) as stream:
            info = os.fstat(stream.fileno())
            _require(info.st_nlink == 1, f"{label} must be a regular single-link file")
            _require(0 < info.st_size <= limit, f"{label} exceeds its size limit")
            raw = stream.read(limit + 1)
    except FileNotFoundError:
        raise
    except (OSError, producer.Refused):
        raise Refused(f"{label} is not readable") from None
    _require(len(raw) == info.st_size, f"{label} changed while reading")
    return raw


def _unique(pairs):
    result = dict(pairs)
    _require(len(result) == len(pairs), "duplicate JSON field")
    return result


def _constant(_):
    raise Refused("invalid JSON constant")


def _json(raw, label):
    try:
        return json.loads(
            raw.decode("utf-8"), object_pairs_hook=_unique, parse_constant=_constant,
        )
    except Refused:
        raise
    except (UnicodeDecodeError, ValueError, RecursionError):
        raise Refused(f"{label} is not valid JSON") from None


def _write_private(path, raw):
    """Create ``path`` exclusively and write ``raw`` to it, owner-only on POSIX.

    ``O_CREAT | O_EXCL`` refuses an existing file or link at ``path`` on every
    platform. POSIX runners set the owner-only mode again with ``fchmod``
    against the umask. The MSI lane runs on Windows, where ``os.fchmod`` may
    not exist and POSIX mode bits do not apply, so it is not called there;
    ``O_BINARY`` keeps Windows from translating the bytes written.
    """
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_BINARY", 0)
    descriptor = os.open(path, flags, 0o600)
    try:
        fchmod = getattr(os, "fchmod", None)
        if os.name == "posix" and fchmod is not None:
            fchmod(descriptor, 0o600)
        output = os.fdopen(descriptor, "wb")
    except BaseException:
        os.close(descriptor)
        raise
    with output:
        output.write(raw)
        output.flush()
        os.fsync(output.fileno())


def _write_output(environ, values):
    path = environ.get("INTCAD_LINUX_TAR_OUTPUT")
    _require(type(path) is str and os.path.isabs(path), "missing private step output path")
    lines = []
    for key, value in values.items():
        text = str(value)
        _require("\n" not in text and "\r" not in text, "invalid step output")
        lines.append(f"{key}={text}\n")
    with open(path, "a", encoding="utf-8") as output:
        output.writelines(lines)


def _environment_text(environ, name, pattern=None):
    value = environ.get(name)
    _require(type(value) is str and bool(value), f"missing {name}")
    if pattern is not None:
        _require(_matches(pattern, value), f"invalid {name}")
    return value


def _environment_number(environ, name):
    return int(_environment_text(environ, name, POSITIVE))


REUSE_RUN_ID_ENV = "INTCAD_REUSE_RUN_ID"
REUSE_WORKFLOW_SHA_ENV = "INTCAD_REUSE_WORKFLOW_SHA"
REUSE_RECORD_ID_ENV = "INTCAD_REUSE_RECORD_ARTIFACT_ID"
REUSE_RECORD_DIGEST_ENV = "INTCAD_REUSE_RECORD_DIGEST"
REUSE_RECORD_SHA_ENV = "INTCAD_REUSE_RECORD_SHA256"
REUSE_RECORD_ARTIFACT_NAME = "intcad-payload-record"


def reuse_download_context(environ):
    """Return the exact prior run allowed for artifact metadata, if any.

    The couple is optional and must be either both present (strict positive
    decimal run ID and commit SHA) or both absent.  It only admits an artifact
    whose metadata names this exact prior run; current-run artifacts remain
    admitted by the caller's ``same_run`` context.
    """
    run_raw = environ.get(REUSE_RUN_ID_ENV, "")
    sha_raw = environ.get(REUSE_WORKFLOW_SHA_ENV, "")
    if run_raw in (None, "") and sha_raw in (None, ""):
        return None
    _require(type(run_raw) is str
             and re.fullmatch(r"[1-9][0-9]{0,19}", run_raw) is not None,
             "invalid reuse source run ID")
    _require(_matches(COMMIT, sha_raw),
             "invalid reuse source workflow SHA")
    run_id = int(run_raw)
    _require(0 < run_id < 10**20, "invalid reuse source run ID")
    return {"run_id": run_id, "workflow_sha": sha_raw}


def reuse_environment(environ):
    """Read the full verified reuse locator from environment variables.

    All five variables are required together when any is present.  The result
    is the compact provenance structure carried by new-run pins and records.
    """
    context = reuse_download_context(environ)
    raw_id = environ.get(REUSE_RECORD_ID_ENV, "")
    digest = environ.get(REUSE_RECORD_DIGEST_ENV)
    record_sha = environ.get(REUSE_RECORD_SHA_ENV)
    present = any(value not in (None, "")
                  for value in (raw_id, digest, record_sha))
    if context is None:
        _require(not present,
                 "incomplete reuse source locator")
        return None
    _require(type(raw_id) is str
             and re.fullmatch(r"[1-9][0-9]{0,19}", raw_id) is not None,
             "invalid reuse record artifact ID")
    artifact_id = int(raw_id)
    _require(0 < artifact_id < 10**20,
             "invalid reuse record artifact ID")
    _require(_matches(SHA, digest),
             "invalid reuse record artifact digest")
    _require(_matches(SHA, record_sha),
             "invalid reuse record member digest")
    _require(record_sha != digest,
             "reuse record upload and member digests must differ")
    return {
        "sourceRunId": context["run_id"],
        "workflowSha": context["workflow_sha"],
        "record": {
            "artifactName": REUSE_RECORD_ARTIFACT_NAME,
            "artifactId": artifact_id,
            "digest": digest,
            "recordSha256": record_sha,
        },
    }


def _current_context(environ):
    run_id = _environment_number(environ, "GITHUB_RUN_ID")
    attempt = _environment_number(environ, "GITHUB_RUN_ATTEMPT")
    workflow_sha = _environment_text(environ, "GITHUB_WORKFLOW_SHA", COMMIT)
    repository_id = _environment_number(environ, "GITHUB_REPOSITORY_ID")
    _require(environ.get("GITHUB_REPOSITORY") == REPOSITORY, "wrong repository")
    _require(repository_id == REPOSITORY_ID, "wrong repository ID")
    _require(attempt == 1, "tarball staging requires the first attempt")
    try:
        caller = rehearsal.purpose_from_environ(environ)
    except ValueError as error:
        raise Refused(str(error)) from None
    # ``lane`` is the strictly validated rehearsal dispatch input (None for a
    # release); the lanes compare it with the package they produce.
    context = {"run_id": run_id, "attempt": attempt,
               "workflow_sha": workflow_sha,
               "purpose": caller["purpose"], "lane": caller["lane"]}
    reuse = reuse_download_context(environ)
    if reuse is not None:
        _require(caller["purpose"] == "release",
                 "rehearsal runs do not reuse payload records")
        context["reuse"] = reuse
    return context


def _load_policy(environ, *, require_enabled):
    path = environ.get("INTCAD_LINUX_TAR_POLICY")
    _require(type(path) is str and bool(path), "missing tarball policy path")
    try:
        raw = _read_regular(path, MAX_POLICY_BYTES, "tarball policy")
    except FileNotFoundError:
        raise Refused("tarball policy is missing") from None
    document = _json(raw, "tarball policy")
    _require(type(document) is dict and set(document) == POLICY_FIELDS,
             "invalid tarball policy fields")
    _require(type(document["schemaVersion"]) is int
             and document["schemaVersion"] == POLICY_SCHEMA_VERSION
             and document["kind"] == POLICY_KIND,
             "invalid tarball policy header")
    _require(type(document["enabled"]) is bool, "invalid tarball policy switch")
    caller_purpose, admitted = _caller_and_admitted_purpose(environ)
    if require_enabled:
        if caller_purpose == "rehearsal":
            # The rehearsal enables packaging for itself, never the switch.
            _require(admitted == "rehearsal",
                     "rehearsal packaging requires the admitted rehearsal purpose")
        elif not document["enabled"]:
            raise Held(POLICY_HELD)
    return raw, document


ADMITTED_PURPOSE_ENV = "RELEASE_PURPOSE"


def _caller_and_admitted_purpose(environ):
    """Return the caller's purpose and the protected admission's, if given.

    The caller purpose comes from the protected workflow ref and dispatch
    input. ``RELEASE_PURPOSE`` is ``needs.release_admission.outputs.purpose``,
    derived from the admitted binding. When present it must equal the
    caller's; a rehearsal enables packaging for itself only when it is
    present and says ``rehearsal``.
    """
    try:
        caller = rehearsal.purpose_from_environ(environ)
    except ValueError as error:
        raise Refused(str(error)) from None
    admitted = environ.get(ADMITTED_PURPOSE_ENV)
    if admitted is not None:
        _require(type(admitted) is str and admitted in rehearsal.PURPOSES
                 and admitted == caller["purpose"],
                 "release admission purpose differs from the caller")
    return caller["purpose"], admitted


def _format_kind(format_name):
    if format_name == TARBALL_FORMAT:
        return "tar"
    _require(format_name in producer.FORMAT_TOOLS, "unsupported acquisition format")
    return format_name


def _validate_pin(pin, *, context, binding_sha256, format_name):
    import package_inputs_workflow as input_workflow

    kind = _format_kind(format_name)
    _require(type(pin) is dict and set(pin) == SELECTION_PIN_FIELDS,
             "invalid tarball selection pin fields")
    _require(pin["lane"] == "linux"
             and _matches(SHA, pin["bindingSha256"])
             and pin["bindingSha256"] == binding_sha256,
             "invalid tarball selection pin binding")
    run = pin["run"]
    _require(type(run) is dict
             and set(run) == {"id", "attempt", "workflowSha"}
             and type(run["id"]) is int and type(run["attempt"]) is int
             and type(run["workflowSha"]) is str
             and _matches(COMMIT, run["workflowSha"])
             and run["id"] == context["run_id"]
             and run["attempt"] == context["attempt"]
             and run["workflowSha"] == context["workflow_sha"],
             "tarball selection pin does not name this protected attempt")
    _require(type(pin["version"]) is str
             and input_workflow.STABLE.fullmatch(pin["version"]) is not None
             and type(pin["sourceDateEpoch"]) is str
             and input_workflow.DECIMAL.fullmatch(pin["sourceDateEpoch"])
             is not None
             and _matches(SHA, pin["toolLockSha256"]),
             "invalid tarball selection pin version or date")
    source = pin["source"]
    _require(type(source) is dict
             and set(source) == {"revision", "tree", "lockSha256"}
             and _matches(COMMIT, source["revision"])
             and _matches(COMMIT, source["tree"])
             and _matches(SHA, source["lockSha256"]),
             "invalid tarball selection pin source")
    upload = pin["upload"]
    _require(type(upload) is dict
             and set(upload) == {"artifactName", "artifactId", "digest"}
             and upload["artifactName"]
             == input_workflow.ARTIFACT_NAMES["linux"]
             and type(upload["artifactId"]) is int
             and 0 < upload["artifactId"] < 10**20
             and _matches(SHA, upload["digest"]),
             "invalid tarball selection pin upload identity")
    members = pin["members"]
    _require(type(members) is dict
             and set(members) == input_workflow.member_set("linux")
             and all(type(name) is str and _matches(SHA, digest)
                     for name, digest in members.items()),
             "invalid tarball selection pin members")
    _require(pin["format"] == kind, "tarball selection names another format")
    approval = pin["approval"]
    _require(type(approval) is dict
             and set(approval) == SELECTION_APPROVAL_FIELDS,
             "invalid tarball selection approval record")
    member = input_workflow.approval_member(kind)
    _require(approval["approvalMember"] == member
             and approval["approvalArchiveSha256"] == members.get(member)
             and _matches(SHA, approval["approvalSha256"])
             and approval["approvalArtifact"] == APPROVAL_ARTIFACT_NAMES[kind],
             "invalid tarball selection approval record")
    evidence = approval["evidence"]
    _require(type(evidence) is dict
             and set(evidence) == set(input_workflow.LINUX_EVIDENCE_KEYS),
             "invalid tarball selection evidence record")
    for key, row in evidence.items():
        _require(type(row) is dict and set(row) == {"member", "sha256"}
                 and row["member"]
                 == input_workflow.evidence_member(kind, key)
                 and row["sha256"] == members.get(row["member"]),
                 "invalid tarball selection evidence member")
    inventory = approval["inventory"]
    _require(type(inventory) is dict
             and set(inventory) == {"member", "sha256"}
             and inventory["member"]
             == input_workflow.inventory_member(kind)
             and inventory["sha256"] == members.get(inventory["member"]),
             "invalid tarball selection inventory member")
    auxiliary = pin["auxiliary"]
    _require(type(auxiliary) is dict
             and set(auxiliary) == SELECTION_AUXILIARY_FIELDS
             and auxiliary["member"] == input_workflow.AUXILIARY_MEMBER
             and auxiliary["sha256"] == members.get(auxiliary["member"]),
             "invalid tarball selection auxiliary member")
    return pin


def _load_selection(environ, *, context, binding_sha256, format_name):
    path = environ.get("INTCAD_LINUX_TAR_GUARD")
    _require(type(path) is str and os.path.isabs(path),
             "missing private authorization selection")
    raw = _read_regular(path, MAX_SELECTION_BYTES, "authorization selection")
    selection = _json(raw, "authorization selection")
    keys = set(SELECTION_FIELDS)
    if type(selection) is dict and "reuse" in selection:
        import payload_reuse
        payload_reuse.validate_reuse_document(selection["reuse"])
        keys.add("reuse")
    _require(type(selection) is dict and set(selection) == keys
             and type(selection["schemaVersion"]) is int
             and selection["schemaVersion"] == 1
             and selection["kind"] == SELECTION_KIND
             and _matches(SHA, selection["policySha256"])
             and _matches(SHA, selection["pinsSha256"])
             and selection["bindingSha256"] == binding_sha256,
             "invalid authorization selection")
    _validate_pin(selection["pin"], context=context,
                  binding_sha256=binding_sha256, format_name=format_name)
    return selection


def _payload_contract(environ):
    _require(environ.get("LINUX_PAYLOAD_VERIFIED") == "true",
             "the same-run payload is not verified")
    document = {
        "artifact_id": _environment_number(environ, "LINUX_PAYLOAD_ARTIFACT_ID"),
        "run_id": _environment_number(environ, "LINUX_PAYLOAD_RUN_ID"),
        "run_attempt": _environment_number(environ, "LINUX_PAYLOAD_RUN_ATTEMPT"),
        "workflow_sha": _environment_text(environ, "LINUX_PAYLOAD_WORKFLOW_SHA", COMMIT),
        "engine_revision": _environment_text(
            environ, "LINUX_PAYLOAD_ENGINE_REVISION", COMMIT,
        ),
        "source_revision": _environment_text(
            environ, "LINUX_PAYLOAD_SOURCE_REVISION", COMMIT,
        ),
        "source_tree": _environment_text(environ, "LINUX_PAYLOAD_SOURCE_TREE", COMMIT),
        "lock_sha256": _environment_text(environ, "LINUX_PAYLOAD_LOCK_SHA256", SHA),
        "archive_sha256": _environment_text(
            environ, "LINUX_PAYLOAD_ARCHIVE_SHA256", SHA,
        ),
        "inventory_sha256": _environment_text(
            environ, "LINUX_PAYLOAD_INVENTORY_SHA256", SHA,
        ),
        "inventory_bytes": _environment_number(environ, "LINUX_PAYLOAD_INVENTORY_BYTES"),
        "binaries": [
            {
                "name": name,
                "sha256": _environment_text(
                    environ, f"LINUX_PAYLOAD_{suffix}_SHA256", SHA,
                ),
                "bytes": _environment_number(environ, f"LINUX_PAYLOAD_{suffix}_BYTES"),
            }
            for name, suffix in (("intcad", "INTCAD"), ("intcad-cli", "INTCAD_CLI"))
        ],
    }
    try:
        pins = transport._pins_from_document(document)
    except Exception:
        raise Refused("invalid payload verification facts") from None
    archive_bytes = _environment_number(environ, "LINUX_PAYLOAD_ARCHIVE_BYTES")
    _require(0 < archive_bytes <= MAX_PAYLOAD_ARCHIVE_BYTES,
             "verified payload archive is out of bounds")
    facts = {
        "schemaVersion": 1,
        "kind": payload.PAYLOAD_KIND,
        "repositoryId": REPOSITORY_ID,
        "runId": pins.run_id,
        "runAttempt": pins.run_attempt,
        "workflowSha": pins.workflow_sha,
        "engineRevision": pins.engine_revision,
        "artifactId": pins.artifact_id,
        "artifactName": payload.ARTIFACT_NAME,
        "archiveSha256": pins.archive_sha256,
        "archiveBytes": archive_bytes,
        "inventorySha256": pins.inventory_sha256,
        "inventoryBytes": pins.inventory_bytes,
        "sourceRevision": pins.source_revision,
        "sourceTree": pins.source_tree,
        "lockSha256": pins.lock_sha256,
        "target": payload.TARGET,
        "binaries": {
            pin.name: {"sha256": pin.sha256, "bytes": pin.bytes}
            for pin in pins.binaries
        },
    }
    try:
        producer._validate_facts(facts)
    except producer.Refused as error:
        raise Refused(str(error)) from None
    return pins, facts, archive_bytes


def _release_context(environ):
    _require(environ.get("RELEASE_APPROVED") == "true",
             "release admission is not approved")
    return {
        "binding_sha256": _environment_text(environ, "RELEASE_BINDING_SHA256", SHA),
        "qualification_sha256": _environment_text(
            environ, "RELEASE_QUALIFICATION_SHA256", SHA,
        ),
        "engine_revision": _environment_text(environ, "RELEASE_ENGINE_REVISION", COMMIT),
        "source_revision": _environment_text(environ, "RELEASE_SOURCE_REVISION", COMMIT),
        "source_tree": _environment_text(environ, "RELEASE_SOURCE_TREE", COMMIT),
        "lock_sha256": _environment_text(environ, "RELEASE_LOCK_SHA256", SHA),
        "run_id": _environment_number(environ, "RELEASE_RUN_ID"),
        "attempt": _environment_number(environ, "RELEASE_RUN_ATTEMPT"),
        "workflow_sha": _environment_text(environ, "RELEASE_WORKFLOW_SHA", COMMIT),
    }


def _expected_release(environ, pins):
    values = _release_context(environ)
    _require(values["attempt"] == 1
             and values["run_id"] == pins.run_id
             and values["attempt"] == pins.run_attempt
             and values["workflow_sha"] == pins.workflow_sha
             and values["engine_revision"] == pins.engine_revision
             and values["source_revision"] == pins.source_revision
             and values["source_tree"] == pins.source_tree
             and values["lock_sha256"] == pins.lock_sha256
             and values["binding_sha256"] == _environment_text(
                 environ, "LINUX_PAYLOAD_BINDING_SHA256", SHA,
             )
             and values["qualification_sha256"] == _environment_text(
                 environ, "LINUX_PAYLOAD_QUALIFICATION_SHA256", SHA,
             ),
             "release and payload verification context mismatch")
    return values


def _hash_stream(stream):
    digest = hashlib.sha256()
    size = 0
    for block in iter(lambda: stream.read(1024 * 1024), b""):
        size += len(block)
        digest.update(block)
    return size, "sha256:" + digest.hexdigest()


def _hash_path(path):
    try:
        with producer._regular(path) as stream:
            info = os.fstat(stream.fileno())
            _require(info.st_nlink == 1,
                     "tarball byte source must be a regular single-link file")
            measured, digest = _hash_stream(stream)
    except Refused:
        raise
    except (OSError, producer.Refused):
        raise Refused(
            "tarball byte source must be a regular single-link file") from None
    _require(measured == info.st_size, "tarball bytes changed while reading")
    return measured, digest


def _metadata(reader, artifact_id):
    try:
        raw = reader.fetch(transport._metadata_path(artifact_id), transport.MAX_METADATA_BYTES)
        document = transport._parse_json(raw)
    except Exception:
        raise Refused("artifact metadata is unavailable") from None
    _require(type(document) is dict, "invalid artifact metadata")
    return document


def _artifact_record(reader, artifact_id, expected_name, expected_digest, limit, *,
                     same_run=None, expected_size=None):
    record = _metadata(reader, artifact_id)
    purpose = "release" if same_run is None else same_run.get("purpose", "release")
    try:
        actual_name = rehearsal.artifact_name(expected_name, purpose)
    except ValueError as error:
        raise Refused(str(error)) from None
    _require(type(record.get("id")) is int and record["id"] == artifact_id,
             "artifact identity mismatch")
    _require(record.get("name") == actual_name, "artifact name mismatch")
    _require(record.get("expired") is False, "artifact is expired")
    size = record.get("size_in_bytes")
    _require(type(size) is int and 0 < size <= limit, "artifact size is out of bounds")
    if expected_size is not None:
        _require(size == expected_size, "artifact metadata size differs from the trusted length")
    _require(record.get("digest") == expected_digest, "artifact digest mismatch")
    run = record.get("workflow_run")
    _require(type(run) is dict, "artifact run metadata is missing")
    _require(_positive(run.get("id"))
             and run.get("repository_id") == REPOSITORY_ID
             and run.get("head_repository_id") == REPOSITORY_ID
             and run.get("head_branch") == "main"
             and _matches(COMMIT, run.get("head_sha")),
             "artifact run metadata is invalid")
    if same_run is not None:
        allowed = {(same_run["run_id"], same_run["workflow_sha"])}
        reuse = same_run.get("reuse")
        if reuse is not None:
            # Cross-run reads are limited to the exact prior run admitted by
            # the verified reuse record; no other run metadata is accepted.
            _require(type(reuse) is dict
                     and set(reuse) == {"run_id", "workflow_sha"}
                     and _positive(reuse["run_id"])
                     and _matches(COMMIT, reuse["workflow_sha"]),
                     "invalid reuse artifact context")
            allowed.add((reuse["run_id"], reuse["workflow_sha"]))
        _require((run["id"], run["head_sha"]) in allowed,
                 "artifact is not from this protected run")
    return record


def _download(reader, artifact_id, record, destination):
    size = record["size_in_bytes"]
    try:
        with open(destination, "xb") as stream:
            reader.download(transport._zip_path(artifact_id), size, stream)
    except FileExistsError:
        raise Refused("duplicate artifact download") from None
    except Exception:
        raise Refused("artifact archive is unavailable") from None
    destination.chmod(0o600)
    info = destination.lstat()
    _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
             "artifact archive is not a regular file")
    _require(info.st_size == size, "artifact archive size mismatch")
    measured, digest = _hash_path(destination)
    _require(measured == size and digest == record["digest"],
             "artifact archive digest mismatch")
    return destination


def _download_artifact(reader, artifact_id, expected_name, expected_digest, limit,
                       destination, *, same_run=None, expected_size=None):
    record = _artifact_record(
        reader, artifact_id, expected_name, expected_digest, limit,
        same_run=same_run, expected_size=expected_size,
    )
    return record, _download(reader, artifact_id, record, destination)


def _read_zip_entries(path, limits):
    try:
        with open(path, "rb") as stream:
            with zipfile.ZipFile(stream) as archive:
                entries = archive.infolist()
                _require(len(entries) == len(limits)
                         and {entry.filename for entry in entries} == limits.keys(),
                         "artifact ZIP member set mismatch")
                raw = {}
                for entry in entries:
                    name = entry.filename
                    _require(entry.orig_filename == name and not entry.is_dir()
                             and not (entry.external_attr & 0x18)
                             and stat.S_IFMT(entry.external_attr >> 16)
                             in (0, stat.S_IFREG),
                             "artifact member is not a regular file")
                    _require(0 < entry.file_size <= limits[name],
                             "artifact member exceeds its size limit")
                    with archive.open(entry) as member:
                        data = member.read(limits[name] + 1)
                    _require(0 < len(data) <= limits[name]
                             and len(data) == entry.file_size,
                             "artifact member size mismatch")
                    raw[name] = data
    except Refused:
        raise
    except Exception:
        raise Refused("artifact ZIP is invalid") from None
    with open(path, "rb") as stream:
        try:
            check_zip_members(
                stream, {name: (_sha(data), len(data)) for name, data in raw.items()},
            )
        except Blocked:
            raise Refused("artifact ZIP is invalid") from None
    return raw


def _measure_zip_entries(path, limits, label="ZIP archive"):
    """Stream the exact regular members of one bounded ZIP and hash them.

    The member allowlist and per-member size limits are explicit. Declared
    central/local headers, descriptors, CRC and the real decompressed byte
    length must agree with the declared size; duplicate, missing, extra,
    directory, symlink and oversized members are refused without holding the
    member contents in memory.
    """
    _require(isinstance(limits, dict) and bool(limits)
             and all(type(name) is str and bool(name)
                     and type(limit) is int and limit > 0
                     for name, limit in limits.items()),
             f"invalid {label} member limits")
    measured = {}
    try:
        with open(path, "rb") as stream:
            with zipfile.ZipFile(stream) as archive:
                entries = archive.infolist()
                names = [entry.filename for entry in entries]
                _require(len(entries) == len(limits)
                         and len(set(names)) == len(names)
                         and set(names) == set(limits),
                         f"{label} member set mismatch")
                for row in entries:
                    name = row.filename
                    _require(row.orig_filename == name and not row.is_dir()
                             and not (row.external_attr & 0x18)
                             and stat.S_IFMT(row.external_attr >> 16)
                             in (0, stat.S_IFREG),
                             f"{label} member is not a regular file")
                    _require(row.compress_type in (
                        zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED)
                        and not row.flag_bits & 1,
                        f"{label} member uses unsupported ZIP options")
                    limit = limits[name]
                    _require(type(row.file_size) is int
                             and 0 < row.file_size <= limit,
                             f"{label} member exceeds its size limit")
                    # ZipExtFile stops at the declared size; verify the local
                    # and central records, then measure the real streamed bytes.
                    with archive.open(row):
                        pass
                    has_descriptor = read_local_header(stream, row)
                    digest, crc = measure_payload(
                        stream, row.compress_size, row.compress_type,
                        row.file_size)
                    if has_descriptor:
                        descriptor = ZIP_DESCRIPTOR.pack(
                            b"PK\x07\x08", row.CRC, row.compress_size,
                            row.file_size)
                        _require(stream.read(len(descriptor)) == descriptor,
                                 f"{label} member descriptor is inconsistent")
                    _require(crc == row.CRC, f"{label} member CRC mismatch")
                    measured[name] = digest
    except Refused:
        raise
    except Blocked:
        raise Refused(f"{label} is invalid") from None
    except (OSError, EOFError, RuntimeError, ValueError,
            NotImplementedError, zipfile.BadZipFile, zlib.error):
        raise Refused(f"{label} is invalid") from None
    return measured


def _extract_outer_member(archive_path, member, digest, limit, destination):
    """Extract one original inner upload member without recompression/modes."""
    _require(type(member) is str and bool(member)
             and _matches(SHA, digest) and _positive(limit),
             "invalid outer upload member pin")
    try:
        with open(archive_path, "rb") as stream:
            with zipfile.ZipFile(stream) as archive:
                entries = [entry for entry in archive.infolist()
                           if entry.filename == member]
                _require(len(entries) == 1
                         and entries[0].orig_filename == member
                         and not entries[0].is_dir()
                         and not (entries[0].external_attr & 0x18)
                         and stat.S_IFMT(entries[0].external_attr >> 16)
                         in (0, stat.S_IFREG)
                         and entries[0].compress_type in (
                             zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED)
                         and not entries[0].flag_bits & 1
                         and 0 < entries[0].file_size <= limit,
                         "outer upload member is not a regular file")
                measured = hashlib.sha256()
                size = 0
                with archive.open(entries[0]) as source, \
                        open(destination, "xb") as target:
                    for block in iter(lambda: source.read(1024 * 1024), b""):
                        size += len(block)
                        _require(size <= limit,
                                 "outer upload member exceeds its size limit")
                        measured.update(block)
                        target.write(block)
        destination.chmod(0o600)
        _require(0 < size and "sha256:" + measured.hexdigest() == digest,
                 "outer upload member differs from its pinned digest")
    except Refused:
        raise
    except FileExistsError:
        raise Refused("duplicate outer upload member") from None
    except Exception:
        raise Refused("outer upload member cannot be extracted") from None
    return destination


def _read_zip_member(path, name, limit):
    try:
        with open(path, "rb") as stream:
            with zipfile.ZipFile(stream) as archive:
                entries = [entry for entry in archive.infolist()
                           if entry.filename == name]
                _require(len(entries) == 1 and not entries[0].is_dir()
                         and entries[0].file_size <= limit,
                         "artifact member is missing or invalid")
                with archive.open(entries[0]) as member:
                    raw = member.read(limit + 1)
    except Refused:
        raise
    except Exception:
        raise Refused("artifact ZIP is invalid") from None
    _require(0 < len(raw) <= limit, "artifact member is too large")
    return raw


def _write_input(root, name, raw):
    path = root / name
    _write_private(path, raw)
    return path


def _file_record(path):
    measured, digest = _hash_path(path)
    return {"path": str(path), "sha256": digest, "bytes": measured}


def _validate_file_record(record, *, root, label, expected_sha=None, expected_bytes=None):
    _require(type(record) is dict and set(record) == FILE_FIELDS,
             f"invalid {label} manifest record")
    _require(type(record["path"]) is str and os.path.isabs(record["path"])
             and _matches(SHA, record["sha256"])
             and _positive(record["bytes"]),
             f"invalid {label} manifest record")
    path = Path(record["path"])
    _require(path.parent == root, f"{label} is outside the private staging directory")
    measured, digest = _hash_path(path)
    _require(measured == record["bytes"] and digest == record["sha256"],
             f"{label} staged bytes changed")
    if expected_sha is not None:
        _require(digest == expected_sha, f"{label} digest differs from the owner pin")
    if expected_bytes is not None:
        _require(measured == expected_bytes, f"{label} size differs from the trusted value")
    return path


def _validate_admission(raw_binding, raw_admission, *, binding_sha256, context,
                        expected):
    _require(_sha(raw_binding) == binding_sha256, "admission binding digest mismatch")
    admission = _json(raw_admission, "release admission")
    binding = _json(raw_binding, "release binding")
    try:
        producer._validate_binding(binding)
        purpose = rehearsal.binding_purpose(binding)
    except (producer.Refused, ValueError) as error:
        raise Refused(str(error)) from None
    _require(purpose == context.get("purpose", "release"),
             "release binding purpose differs from the caller")
    expected_fields = set(ADMISSION_FIELDS)
    if purpose == "rehearsal":
        expected_fields.add("purpose")
    _require(type(admission) is dict and set(admission) == expected_fields,
             "invalid release admission fields")
    _require(purpose != "rehearsal" or admission.get("purpose") == "rehearsal",
             "release admission purpose differs from its binding")
    _require(type(admission["schemaVersion"]) is int and admission["schemaVersion"] == 1
             and admission["kind"] == "intcad-client-release-admission",
             "invalid release admission header")
    _require(admission["repositoryId"] == REPOSITORY_ID
             and admission["runId"] == context["run_id"]
             and admission["runAttempt"] == context["attempt"]
             and admission["workflowSha"] == context["workflow_sha"],
             "release admission context mismatch")
    _require(admission["bindingSha256"] == binding_sha256,
             "release admission binding mismatch")
    _require(admission["qualificationSha256"] == expected["qualification_sha256"],
             "release admission qualification mismatch")
    _require(admission["engineRevision"] == expected["engine_revision"],
             "release admission Engine mismatch")
    source = admission["source"]
    _require(type(source) is dict and set(source) == ADMISSION_SOURCE_FIELDS
             and source["revision"] == expected["source_revision"]
             and source["tree"] == expected["source_tree"]
             and source["lockSha256"] == expected["lock_sha256"],
             "release admission source mismatch")
    platform = admission["platform"]
    _require(type(platform) is dict and set(platform) == ADMISSION_PLATFORM_FIELDS
             and _positive(platform["workflowId"])
             and _positive(platform["runId"])
             and _positive(platform["gateJobId"])
             and _positive(platform["artifactId"])
             and _matches(SHA, platform["archiveSha256"]),
             "release admission Platform record is invalid")

    binding = _json(raw_binding, "release binding")
    try:
        producer._validate_binding(binding)
    except producer.Refused as error:
        raise Refused(str(error)) from None
    _require(binding["runId"] == context["run_id"]
             and binding["runAttempt"] == context["attempt"]
             and binding["workflowSha"] == context["workflow_sha"]
             and binding["repositoryId"] == REPOSITORY_ID,
             "release binding context mismatch")
    _require(binding["sourceRevision"] == expected["source_revision"]
             and binding["sourceTree"] == expected["source_tree"]
             and binding["lockSha256"] == expected["lock_sha256"]
             and binding["qualificationSha256"] == expected["qualification_sha256"],
             "release binding source or qualification mismatch")
    _require(binding["sourceRef"] == source["ref"],
             "release binding source ref mismatch")
    return binding


def _validate_approval(raw, *, pin, binding, facts, format_name=TARBALL_FORMAT):
    _require(_sha(raw) == pin, "approval bytes do not match the owner pin")
    approval = _json(raw, "tarball approval")
    try:
        if format_name == TARBALL_FORMAT:
            producer._validate_approval(approval)
        else:
            producer.validate_format_approval(format_name, approval, binding, facts)
    except producer.Refused as error:
        raise Refused(str(error)) from None
    _require(approval["binding"] == binding, "approval binding mismatch")
    try:
        producer._approval_matches_facts(approval, facts)
    except producer.Refused as error:
        raise Refused(str(error)) from None
    return approval


def _safe_member(name):
    return (type(name) is str and MEMBER.fullmatch(name) is not None
            and all(part not in ("", ".", "..") for part in PurePosixPath(name).parts))


def _auxiliary_expectation(approval):
    files = approval["files"]
    auxiliary = {
        name: info for name, info in files.items()
        if name not in producer.BINARIES
    }
    _require(bool(auxiliary), "approval has no auxiliary members")
    for name in auxiliary:
        _require(_safe_member(name), "unsafe auxiliary member path")
    return auxiliary


def _check_auxiliary(path, approval):
    expected = {
        name: (info["sha256"], info["size"])
        for name, info in _auxiliary_expectation(approval).items()
    }
    try:
        with open(path, "rb") as stream:
            check_zip_members(stream, expected)
    except Blocked:
        raise Refused("auxiliary archive differs from the approval") from None
    return expected


def _extract_auxiliary(path, approval, root):
    files = _auxiliary_expectation(approval)
    root.mkdir(mode=0o700)
    try:
        with zipfile.ZipFile(path) as archive:
            for name in sorted(files):
                info = files[name]
                destination = root / name
                destination.parent.mkdir(parents=True, exist_ok=True, mode=0o755)
                digest = hashlib.sha256()
                measured = 0
                with archive.open(name) as source, destination.open("xb") as target:
                    for block in iter(lambda: source.read(1024 * 1024), b""):
                        measured += len(block)
                        _require(measured <= info["size"],
                                 "auxiliary member differs from the approval")
                        digest.update(block)
                        target.write(block)
                _require(measured == info["size"]
                         and "sha256:" + digest.hexdigest() == info["sha256"],
                         "auxiliary member differs from the approval")
                destination.chmod(int(info["mode"], 8))
    except Refused:
        raise
    except Exception:
        raise Refused("auxiliary archive cannot be extracted") from None
    seen = {
        candidate.relative_to(root).as_posix()
        for candidate in root.rglob("*") if candidate.is_file()
    }
    _require(seen == set(files), "auxiliary snapshot members differ from the approval")
    return root


def _readback(published, binding_path):
    try:
        info = published.lstat()
    except OSError:
        raise Refused("published tarball directory is missing") from None
    _require(stat.S_ISDIR(info.st_mode), "published result is not a directory")
    names = sorted(candidate.name for candidate in published.iterdir())
    _require(len(names) == 2 and "tar-handoff.json" in names,
             "published result members are incomplete")
    tarball_name = next(name for name in names if name.endswith(".tar.gz"))
    raw_handoff = _read_regular(
        published / "tar-handoff.json", 16 * 1024, "tar handoff",
    )
    handoff = _json(raw_handoff, "tar handoff")
    _require(type(handoff) is dict
             and set(handoff) == {"schemaVersion", "kind", "binding", "tarball"}
             and handoff["schemaVersion"] == 1
             and handoff["kind"] == "intcad-client-linux-tarball-handoff",
             "invalid tar handoff")
    raw_binding = _read_regular(binding_path, MAX_BINDING_BYTES, "release binding")
    binding = _json(raw_binding, "release binding")
    try:
        producer._validate_binding(binding)
    except producer.Refused as error:
        raise Refused(str(error)) from None
    _require(handoff["binding"] == binding, "tar handoff binding mismatch")
    tarball = handoff["tarball"]
    _require(type(tarball) is dict
             and set(tarball) == {"name", "sha256"}
             and tarball["name"] == tarball_name
             and tarball["name"] ==
             f"intcad-{binding['version']}-linux-x86_64.tar.gz"
             and _matches(SHA, tarball["sha256"]),
             "invalid tar handoff record")
    measured, digest = _hash_path(published / tarball_name)
    _require(measured > 0 and digest == tarball["sha256"],
             "tar bytes do not match the handoff")
    return tarball_name, digest, measured


def _work(environ, *, create):
    runner_temp = environ.get("RUNNER_TEMP")
    _require(type(runner_temp) is str and os.path.isabs(runner_temp),
             "invalid RUNNER_TEMP")
    root = Path(runner_temp)
    _require(root.is_dir(), "RUNNER_TEMP is not a directory")
    work = root / WORK_NAME
    if create:
        try:
            work.mkdir(mode=0o700)
        except FileExistsError:
            raise Refused("tarball work directory already exists") from None
        work.chmod(0o700)
    else:
        _require(work.is_dir() and not work.is_symlink(),
                 "tarball work directory is missing")
    return work


def policy_from_environment(environ=None):
    """Read the versioned default-closed policy without token or artifact I/O.

    A rehearsal binding enables packaging only for itself: the checked-in
    switch remains false and an ordinary release still reads it unchanged.
    """
    environ = os.environ if environ is None else environ
    try:
        _, document = _load_policy(environ, require_enabled=False)
        caller_purpose, admitted = _caller_and_admitted_purpose(environ)
        local = caller_purpose == "rehearsal"
        if local:
            _require(admitted == "rehearsal",
                     "rehearsal packaging requires the admitted rehearsal purpose")
        effective = document["enabled"] or local
        _write_output(environ, {"enabled": "true" if effective else "false"})
        return effective
    except (Held, Refused):
        raise
    except Exception:
        raise Refused(REFUSED) from None


def _load_tool_lock(environ):
    import package_tools

    path = environ.get("INTCAD_LINUX_TAR_POLICY")
    _require(type(path) is str and bool(path), "missing tarball policy path")
    return package_tools.load_tool_lock(Path(path).parent / TOOL_LOCK_NAME)


def authorize_from_environment(environ=None, *, format_name=TARBALL_FORMAT):
    """Select this format's same-run inputs pins without artifact I/O or token."""
    import package_inputs_workflow as input_workflow

    environ = os.environ if environ is None else environ
    try:
        context = _current_context(environ)
        policy_raw, _ = _load_policy(environ, require_enabled=True)
        _require(environ.get("RELEASE_APPROVED") == "true",
                 "release admission is not approved")
        binding_sha256 = _environment_text(environ, "RELEASE_BINDING_SHA256", SHA)
        _require(environ.get("LINUX_PAYLOAD_BINDING_SHA256") == binding_sha256,
                 "verified payload and release bindings differ")
        kind = _format_kind(format_name)
        tool_lock = _load_tool_lock(environ)
        pins, pins_raw, pins_sha = input_workflow.parse_input_pins(
            environ.get(INPUT_PINS_ENV), "linux", context, tool_lock,
        )
        _require(pins["bindingSha256"] == binding_sha256,
                 "Linux inputs pins binding differs from the release admission")
        pin = {
            "lane": "linux",
            "bindingSha256": pins["bindingSha256"],
            "run": pins["run"],
            "version": pins["version"],
            "source": pins["source"],
            "sourceDateEpoch": pins["sourceDateEpoch"],
            "toolLockSha256": pins["toolLockSha256"],
            "upload": pins["upload"],
            "members": pins["members"],
            "format": kind,
            "approval": pins["formats"][kind],
            "auxiliary": {
                "member": pins["stage"]["auxiliaryMember"],
                "sha256": pins["stage"]["auxiliarySha256"],
            },
        }
        _validate_pin(pin, context=context, binding_sha256=binding_sha256,
                      format_name=format_name)
        work = _work(environ, create=True)
        selection = {
            "schemaVersion": 1,
            "kind": SELECTION_KIND,
            "policySha256": _sha(policy_raw),
            "bindingSha256": binding_sha256,
            "pinsSha256": pins_sha,
            "pin": pin,
        }
        if "reuse" in pins:
            selection["reuse"] = pins["reuse"]
        raw = (json.dumps(selection, separators=(",", ":"),
                          sort_keys=True) + "\n").encode()
        _require(len(raw) <= MAX_SELECTION_BYTES,
                 "authorization selection exceeds its size limit")
        guard = work / SELECTION_NAME
        _write_private(guard, raw)
        _write_output(environ, {"authorized": "true", "guard": str(guard)})
        return guard
    except (Held, Refused):
        raise
    except Exception:
        raise Refused(REFUSED) from None


def _validate_policy_selection(environ, *, context, binding_sha256,
                               format_name=TARBALL_FORMAT):
    policy_raw, _ = _load_policy(environ, require_enabled=True)
    selection = _load_selection(
        environ, context=context, binding_sha256=binding_sha256,
        format_name=format_name,
    )
    _require(selection["policySha256"] == _sha(policy_raw),
             "authorization selection differs from the versioned policy")
    return selection


def acquire_from_environment(environ=None, *, format_name=TARBALL_FORMAT,
                             now=None):
    """Measure the pinned outer upload by ID and stage original inner bytes."""
    import package_inputs
    import package_inputs_workflow as input_workflow

    environ = os.environ if environ is None else environ
    try:
        context = _current_context(environ)
        binding_sha256 = _environment_text(environ, "RELEASE_BINDING_SHA256", SHA)
        selection = _validate_policy_selection(
            environ, context=context, binding_sha256=binding_sha256,
            format_name=format_name,
        )
        pin = selection["pin"]

        pins, facts, archive_bytes = _payload_contract(environ)
        expected = _expected_release(environ, pins)
        _require(pins.run_id == context["run_id"]
                 and pins.run_attempt == context["attempt"]
                 and pins.workflow_sha == context["workflow_sha"],
                 "verified payload is not from this protected run")
        _require(expected["run_id"] == context["run_id"]
                 and expected["attempt"] == context["attempt"]
                 and expected["workflow_sha"] == context["workflow_sha"]
                 and expected["binding_sha256"] == binding_sha256,
                 "release admission is not from this protected run")
        _require(pin["source"]["revision"] == expected["source_revision"]
                 and pin["source"]["tree"] == expected["source_tree"]
                 and pin["source"]["lockSha256"] == expected["lock_sha256"],
                 "Linux inputs pins source differs from the release admission")

        admission_id = _environment_number(environ, "ADMISSION_ARTIFACT_ID")
        admission_digest = _environment_text(environ, "ADMISSION_ARCHIVE_SHA256", SHA)
        identifiers = (
            admission_id, pin["upload"]["artifactId"], pins.artifact_id,
        )
        _require(len(set(identifiers)) == len(identifiers),
                 "artifact IDs must be independent")

        work = _work(environ, create=False)
        staging = work / STAGING_NAME
        try:
            staging.mkdir(mode=0o700)
        except FileExistsError:
            raise Refused("tarball staging directory already exists") from None
        staging.chmod(0o700)
        upload_limit = input_workflow.upload_limit("linux")
        reuse = context.get("reuse")
        reader = transport.make_reader(
            gh_path=environ.get("INTCAD_LINUX_TAR_GH_PATH"),
            token=environ.get("INTCAD_LINUX_TAR_GH_TOKEN"),
            allow_run_artifacts=True, max_zip_bytes=upload_limit,
            run_id=context["run_id"],
            reuse_run_id=None if reuse is None else reuse["run_id"],
        )

        admission_zip = staging / "admission.zip"
        _download_artifact(
            reader, admission_id, ADMISSION_ARTIFACT_NAME, admission_digest,
            MAX_ADMISSION_ARCHIVE_BYTES, admission_zip, same_run=context,
        )
        admission_members = _read_zip_entries(
            admission_zip,
            {"binding.json": MAX_BINDING_BYTES, "admission.json": MAX_ADMISSION_BYTES},
        )
        binding = _validate_admission(
            admission_members["binding.json"], admission_members["admission.json"],
            binding_sha256=binding_sha256, context=context, expected=expected,
        )
        _require(pin["version"] == binding["version"]
                 and pin["source"] == {
                     "revision": binding["sourceRevision"],
                     "tree": binding["sourceTree"],
                     "lockSha256": binding["lockSha256"],
                 },
                 "Linux inputs pins differ from the admitted release binding")
        binding_path = _write_input(staging, "binding.json", admission_members["binding.json"])

        outer_zip = staging / "intcad-package-inputs-linux.zip"
        upload_document = {
            "lane": "linux", "run": pin["run"], "upload": pin["upload"],
            "members": pin["members"],
        }
        sampled, min_lifetime = package_inputs._sampled_time_for_purpose(
            now, context.get("purpose", "release"))
        input_workflow.verify_input_upload(
            reader, context, upload_document, outer_zip,
            now=sampled, min_lifetime=min_lifetime,
        )
        member_limits = input_workflow.member_limits("linux")
        limits = {"nfpm": 128 * 1024 * 1024, "dpkg-deb": 16 * 1024 * 1024,
                  "rpm": 16 * 1024 * 1024, "rpm2cpio": 16 * 1024 * 1024,
                  "nfpm.yaml": 64 * 1024, "postinst.sh": 64 * 1024,
                  "appimagetool": 128 * 1024 * 1024, "runtime": 16 * 1024 * 1024,
                  "unsquashfs": 16 * 1024 * 1024, "AppRun": 64 * 1024}
        tool_limits = {name: limits[name] for name in producer.FORMAT_TOOLS.get(format_name, ())}
        approval_zip = staging / "approval.zip"
        approval_member = pin["approval"]["approvalMember"]
        _extract_outer_member(
            outer_zip, approval_member,
            pin["approval"]["approvalArchiveSha256"],
            member_limits[approval_member], approval_zip,
        )
        approval_members = _read_zip_entries(
            approval_zip, {"approval.json": MAX_APPROVAL_BYTES} | tool_limits,
        )
        _require(_sha(approval_members["approval.json"])
                 == pin["approval"]["approvalSha256"],
                 "approval JSON differs from its pinned digest")
        approval = _validate_approval(
            approval_members["approval.json"],
            pin=pin["approval"]["approvalSha256"],
            binding=binding, facts=facts, format_name=format_name,
        )
        for name in tool_limits:
            raw = approval_members[name]
            _require(bool(raw) and _sha(raw) == approval["tools"][name], "tool digest mismatch")
            _write_input(staging, name, raw)
        approval_path = _write_input(staging, "approval.json", approval_members["approval.json"])

        auxiliary_zip = staging / "auxiliary.zip"
        auxiliary_member = pin["auxiliary"]["member"]
        _extract_outer_member(
            outer_zip, auxiliary_member, pin["auxiliary"]["sha256"],
            member_limits[auxiliary_member], auxiliary_zip,
        )
        _check_auxiliary(auxiliary_zip, approval)
        auxiliary_root = _extract_auxiliary(
            auxiliary_zip, approval, staging / "auxiliary",
        )

        payload_zip = staging / "payload.zip"
        payload_context = dict(context)
        if "reuse" in selection:
            reuse = selection["reuse"]
            payload_context["reuse"] = {
                "run_id": reuse["sourceRunId"],
                "workflow_sha": reuse["workflowSha"],
            }
        _download_artifact(
            reader, pins.artifact_id, payload.ARTIFACT_NAME, pins.archive_sha256,
            MAX_PAYLOAD_ARCHIVE_BYTES, payload_zip, same_run=payload_context,
            expected_size=archive_bytes,
        )
        facts_path = _write_input(
            staging, "facts.json",
            (json.dumps(facts, separators=(",", ":"), sort_keys=True) + "\n").encode(),
        )

        manifest = {
            "schemaVersion": 1,
            "kind": ACQUISITION_KIND,
            "policySha256": selection["policySha256"],
            "bindingSha256": binding_sha256,
            "pin": pin,
            "binding": _file_record(binding_path),
            "approval": _file_record(approval_path),
            "auxiliary": {"path": str(auxiliary_root)},
            "payload": _file_record(payload_zip),
            "facts": _file_record(facts_path),
        }
        manifest_path = work / MANIFEST_NAME
        _write_private(
            manifest_path,
            (json.dumps(manifest, separators=(",", ":"), sort_keys=True) + "\n").encode(),
        )
        _write_output(environ, {"manifest": str(manifest_path)})
        return str(manifest_path)
    except (Held, Refused):
        raise
    except Exception:
        raise Refused(REFUSED) from None


def _load_manifest(environ, *, context, binding_sha256, pin):
    path = environ.get("INTCAD_LINUX_TAR_ACQUISITION")
    _require(type(path) is str and os.path.isabs(path), "missing acquisition manifest")
    raw = _read_regular(path, MAX_MANIFEST_BYTES, "acquisition manifest")
    manifest = _json(raw, "acquisition manifest")
    _require(type(manifest) is dict and set(manifest) == ACQUISITION_FIELDS
             and type(manifest["schemaVersion"]) is int
             and manifest["schemaVersion"] == 1
             and type(manifest["kind"]) is str
             and manifest["kind"] == ACQUISITION_KIND
             and _matches(SHA, manifest["policySha256"])
             and manifest["bindingSha256"] == binding_sha256
             and manifest["pin"] == pin,
             "invalid acquisition manifest")
    work = _work(environ, create=False)
    staging = work / STAGING_NAME
    _require(staging.is_dir(), "private staging directory is missing")
    binding = _validate_file_record(
        manifest["binding"], root=staging, label="binding",
    )
    _require(manifest["binding"]["sha256"] == binding_sha256,
             "release binding file does not match the admitted binding digest")
    approval = _validate_file_record(
        manifest["approval"], root=staging, label="approval",
        expected_sha=pin["approval"]["approvalSha256"],
    )
    payload = _validate_file_record(
        manifest["payload"], root=staging, label="payload",
    )
    facts = _validate_file_record(
        manifest["facts"], root=staging, label="facts",
    )
    auxiliary = manifest["auxiliary"]
    _require(type(auxiliary) is dict and set(auxiliary) == AUXILIARY_FIELDS
             and type(auxiliary["path"]) is str and os.path.isabs(auxiliary["path"]),
             "invalid auxiliary manifest record")
    auxiliary_path = Path(auxiliary["path"])
    _require(auxiliary_path.parent == staging and auxiliary_path.is_dir()
             and not auxiliary_path.is_symlink(),
             "auxiliary path is outside the private staging directory")
    return manifest, staging, binding, approval, auxiliary_path, payload, facts


def stage_from_environment(environ=None, *, format_name=TARBALL_FORMAT):
    """Token-free: revalidate private staging and run the strict producer."""
    environ = os.environ if environ is None else environ
    try:
        context = _current_context(environ)
        binding_sha256 = _environment_text(environ, "RELEASE_BINDING_SHA256", SHA)
        selection = _validate_policy_selection(
            environ, context=context, binding_sha256=binding_sha256,
            format_name=format_name,
        )
        pin = selection["pin"]
        _require(environ.get("RELEASE_APPROVED") == "true",
                 "release admission is not approved")
        _require(_environment_number(environ, "RELEASE_RUN_ID") == context["run_id"]
                 and _environment_number(environ, "RELEASE_RUN_ATTEMPT")
                 == context["attempt"]
                 and _environment_text(environ, "RELEASE_WORKFLOW_SHA", COMMIT)
                 == context["workflow_sha"],
                 "release and staging context mismatch")
        manifest, staging, binding_path, approval_path, auxiliary, payload, facts = \
            _load_manifest(
                environ, context=context, binding_sha256=binding_sha256, pin=pin,
            )
        _require(manifest["policySha256"] == selection["policySha256"],
                 "acquisition manifest policy mismatch")

        raw_binding = _read_regular(binding_path, MAX_BINDING_BYTES, "release binding")
        binding = _json(raw_binding, "release binding")
        try:
            producer._validate_binding(binding)
        except producer.Refused as error:
            raise Refused(str(error)) from None
        _require(binding["runId"] == context["run_id"]
                 and binding["runAttempt"] == context["attempt"]
                 and binding["workflowSha"] == context["workflow_sha"]
                 and binding["repositoryId"] == REPOSITORY_ID,
                 "release binding context mismatch")
        _require(_environment_text(environ, "RELEASE_BINDING_SHA256", SHA)
                 == binding_sha256,
                 "release binding pin mismatch")
        raw_approval = _read_regular(approval_path, MAX_APPROVAL_BYTES, "tarball approval")
        _require(_sha(raw_approval) == pin["approval"]["approvalSha256"],
                 "approval bytes do not match the pins")
        approval = _json(raw_approval, "tarball approval")
        try:
            producer._validate_approval(approval)
        except producer.Refused as error:
            raise Refused(str(error)) from None
        _require(approval["binding"] == binding, "approval binding mismatch")

        published = _work(environ, create=False) / PUBLISHED_NAME
        _require(not os.path.lexists(published), "tarball output directory must not exist")
        tarball, handoff = producer.produce_from_verified_payload(
            payload_zip=payload,
            verified_facts=facts,
            expected_binding=binding_path,
            approval_path=approval_path,
            approval_sha256=pin["approval"]["approvalSha256"],
            auxiliary_snapshot=auxiliary,
            output=published,
        )
        name, digest, size = _readback(published, binding_path)
        _require(tarball.name == name and handoff == published / "tar-handoff.json",
                 "producer returned an unexpected result")
        handoff_size, handoff_digest = _hash_path(handoff)
        values = {
            "tarball": str(tarball),
            "tarball_name": name,
            "handoff": str(handoff),
            "binding": str(binding_path),
            "published": str(published),
            "tarball_sha256": digest,
            "tarball_bytes": str(size),
            "handoff_sha256": handoff_digest,
            "handoff_bytes": str(handoff_size),
        }
        _write_output(environ, values)
        return values
    except (Held, Refused):
        raise
    except Exception:
        raise Refused(REFUSED) from None


def _validate_upload_members(archive, *, name, expected_tar, expected_handoff, binding):
    expected = {
        name: (expected_tar["sha256"], expected_tar["bytes"]),
        "tar-handoff.json": (expected_handoff["sha256"], expected_handoff["bytes"]),
    }
    try:
        with open(archive, "rb") as stream:
            check_zip_members(stream, expected)
    except Blocked:
        raise Refused("uploaded tar artifact members differ from the produced result") from None
    raw_handoff = _read_zip_member(archive, "tar-handoff.json", 16 * 1024)
    handoff = _json(raw_handoff, "uploaded tar handoff")
    _require(type(handoff) is dict
             and set(handoff) == {"schemaVersion", "kind", "binding", "tarball"}
             and type(handoff["schemaVersion"]) is int
             and handoff["schemaVersion"] == 1
             and type(handoff["kind"]) is str
             and handoff["kind"] == "intcad-client-linux-tarball-handoff",
             "invalid uploaded tar handoff")
    _require(handoff["binding"] == binding, "uploaded tar handoff binding mismatch")
    tarball = handoff["tarball"]
    _require(type(tarball) is dict
             and set(tarball) == {"name", "sha256"}
             and tarball["name"] == name
             and tarball["sha256"] == expected_tar["sha256"],
             "uploaded tar handoff record mismatch")
    return tarball


def _fanout_work(environ, consumer_name, *, create):
    runner_temp = environ.get("RUNNER_TEMP")
    _require(type(runner_temp) is str and os.path.isabs(runner_temp),
             "invalid RUNNER_TEMP")
    root = Path(runner_temp)
    _require(root.is_dir(), "RUNNER_TEMP is not a directory")
    work = root / f"{FANOUT_WORK_PREFIX}-{consumer_name}"
    if create:
        try:
            work.mkdir(mode=0o700)
        except FileExistsError:
            raise Refused("fan-out work directory already exists") from None
        work.chmod(0o700)
    else:
        _require(work.is_dir() and not work.is_symlink(),
                 "fan-out work directory is missing")
    return work


def _fanout_consumer(environ, consumer_name):
    value = consumer_name if consumer_name is not None else environ.get(
        "INTCAD_LINUX_TAR_CONSUMER",
    )
    _require(value in FANOUT_CONSUMERS, "invalid fan-out consumer")
    return value


def _fanout_expected(environ, context, consumer_name):
    _require(environ.get("INTCAD_LINUX_TAR_VERIFIED") == "true",
             "the same-run tar input is not verified")
    binding_sha256 = _environment_text(environ, "RELEASE_BINDING_SHA256", SHA)
    _require(_environment_text(environ, "INTCAD_LINUX_TAR_BINDING_SHA256", SHA)
             == binding_sha256, "tar and release bindings differ")
    release = _release_context(environ)
    _require(release["run_id"] == context["run_id"]
             and release["attempt"] == context["attempt"]
             and release["workflow_sha"] == context["workflow_sha"],
             "release admission is not from this protected run")
    tar_run_id = _environment_number(environ, "INTCAD_LINUX_TAR_RUN_ID")
    tar_attempt = _environment_number(environ, "INTCAD_LINUX_TAR_RUN_ATTEMPT")
    tar_workflow = _environment_text(environ, "INTCAD_LINUX_TAR_WORKFLOW_SHA", COMMIT)
    _require(tar_run_id == context["run_id"]
             and tar_attempt == context["attempt"]
             and tar_workflow == context["workflow_sha"],
             "tar input is not from this protected run")
    artifact = {
        "id": _environment_number(environ, "INTCAD_LINUX_TAR_ARTIFACT_ID"),
        "archiveSha256": _environment_text(
            environ, "INTCAD_LINUX_TAR_ARCHIVE_SHA256", SHA,
        ),
        "archiveBytes": _environment_number(
            environ, "INTCAD_LINUX_TAR_ARCHIVE_BYTES",
        ),
    }
    _require(0 < artifact["archiveBytes"] <= MAX_UPLOAD_ARCHIVE_BYTES,
             "remote tar archive is out of bounds")
    tarball_name = _environment_text(
        environ, "INTCAD_LINUX_TAR_TARBALL_NAME", TARBALL_NAME,
    )
    tarball = {
        "name": tarball_name,
        "sha256": _environment_text(
            environ, "INTCAD_LINUX_TAR_TARBALL_SHA256", SHA,
        ),
        "bytes": _environment_number(environ, "INTCAD_LINUX_TAR_TARBALL_BYTES"),
    }
    _require(0 < tarball["bytes"] <= MAX_UPLOAD_ARCHIVE_BYTES,
             "remote tar member is out of bounds")
    handoff = {
        "sha256": _environment_text(
            environ, "INTCAD_LINUX_TAR_HANDOFF_SHA256", SHA,
        ),
        "bytes": _environment_number(environ, "INTCAD_LINUX_TAR_HANDOFF_BYTES"),
    }
    _require(0 < handoff["bytes"] <= MAX_INTAKE_BYTES,
             "remote tar handoff is out of bounds")
    admission_id = _environment_number(environ, "ADMISSION_ARTIFACT_ID")
    _require(artifact["id"] != admission_id, "artifact IDs must be independent")
    return {
        "consumer": consumer_name,
        "binding_sha256": binding_sha256,
        "release": release,
        "artifact": artifact,
        "tarball": tarball,
        "handoff": handoff,
        "admission_id": admission_id,
        "admission_digest": _environment_text(
            environ, "ADMISSION_ARCHIVE_SHA256", SHA,
        ),
    }


def _extract_upload_members(archive_path, expected, root):
    root.mkdir(mode=0o700)
    try:
        with zipfile.ZipFile(archive_path) as archive:
            for name in sorted(expected):
                _require("/" not in name and "\\" not in name and name not in (".", ".."),
                         "unsafe tar artifact member")
                digest, size = expected[name]
                destination = root / name
                measured = 0
                hasher = hashlib.sha256()
                with archive.open(name) as source, destination.open("xb") as target:
                    for block in iter(lambda: source.read(1024 * 1024), b""):
                        measured += len(block)
                        _require(measured <= size,
                                 "tar artifact member differs from the verified size")
                        hasher.update(block)
                        target.write(block)
                _require(measured == size
                         and "sha256:" + hasher.hexdigest() == digest,
                         "tar artifact member differs from the verified bytes")
                destination.chmod(0o600)
    except Refused:
        raise
    except Exception:
        raise Refused("tar artifact cannot be extracted") from None
    seen = {
        candidate.relative_to(root).as_posix()
        for candidate in root.rglob("*") if candidate.is_file()
    }
    _require(seen == set(expected), "tar artifact extraction is incomplete")
    return root


def intake_from_environment(environ=None, *, consumer_name=None):
    """Token-bearing: authenticate and stage one consumer's verified tar input."""
    environ = os.environ if environ is None else environ
    try:
        context = _current_context(environ)
        consumer_name = _fanout_consumer(environ, consumer_name)
        expected = _fanout_expected(environ, context, consumer_name)
        work = _fanout_work(environ, consumer_name, create=True)
        staging = work / "input"
        staging.mkdir(mode=0o700)
        extraction = work / "tar"
        reader = transport.make_reader(
            gh_path=environ.get("INTCAD_LINUX_TAR_GH_PATH"),
            token=environ.get("INTCAD_LINUX_TAR_GH_TOKEN"),
        )

        admission_zip = work / "admission.zip"
        _download_artifact(
            reader, expected["admission_id"], ADMISSION_ARTIFACT_NAME,
            expected["admission_digest"], MAX_ADMISSION_ARCHIVE_BYTES,
            admission_zip, same_run=context,
        )
        admission_members = _read_zip_entries(
            admission_zip,
            {"binding.json": MAX_BINDING_BYTES, "admission.json": MAX_ADMISSION_BYTES},
        )
        binding = _validate_admission(
            admission_members["binding.json"], admission_members["admission.json"],
            binding_sha256=expected["binding_sha256"], context=context,
            expected=expected["release"],
        )
        binding_path = _write_input(
            staging, "binding.json", admission_members["binding.json"],
        )

        tar_zip = work / "tar.zip"
        _download_artifact(
            reader, expected["artifact"]["id"], TARBALL_ARTIFACT_NAME,
            expected["artifact"]["archiveSha256"], MAX_UPLOAD_ARCHIVE_BYTES,
            tar_zip, same_run=context,
            expected_size=expected["artifact"]["archiveBytes"],
        )
        _validate_upload_members(
            tar_zip, name=expected["tarball"]["name"],
            expected_tar=expected["tarball"], expected_handoff=expected["handoff"],
            binding=binding,
        )
        _extract_upload_members(
            tar_zip,
            {
                expected["tarball"]["name"]: (
                    expected["tarball"]["sha256"], expected["tarball"]["bytes"],
                ),
                "tar-handoff.json": (
                    expected["handoff"]["sha256"], expected["handoff"]["bytes"],
                ),
            },
            extraction,
        )
        tarball_path = extraction / expected["tarball"]["name"]
        handoff_path = extraction / "tar-handoff.json"
        try:
            fanout._verify_inputs(
                binding_path, expected["tarball"]["sha256"],
                handoff_path, tarball_path,
            )
        except fanout.IntakeError as error:
            raise Refused(f"fan-out intake refused: {error}") from None
        archive_bytes, archive_digest = _hash_path(tar_zip)
        _require(archive_digest == expected["artifact"]["archiveSha256"]
                 and archive_bytes == expected["artifact"]["archiveBytes"],
                 "remote tar archive changed after validation")

        receipt = {
            "schemaVersion": 1,
            "kind": INTAKE_KIND,
            "consumer": consumer_name,
            "inputVerified": True,
            "qualified": False,
            "lifecycle": "NOT_RUN",
            "productAcceptance": "NOT_RUN",
            "repositoryId": REPOSITORY_ID,
            "runId": context["run_id"],
            "runAttempt": context["attempt"],
            "workflowSha": context["workflow_sha"],
            "bindingSha256": expected["binding_sha256"],
            "artifact": {
                "id": expected["artifact"]["id"],
                "archiveSha256": archive_digest,
                "archiveBytes": archive_bytes,
            },
            "tarball": dict(expected["tarball"]),
            "handoff": dict(expected["handoff"]),
        }
        receipt_path = work / INTAKE_NAME
        receipt_raw = (
            json.dumps(receipt, separators=(",", ":"), sort_keys=True) + "\n"
        ).encode()
        _write_private(receipt_path, receipt_raw)
        values = {
            "intake_verified": "true",
            "consumer": consumer_name,
            "receipt": str(receipt_path),
            "receipt_sha256": _sha(receipt_raw),
            "binding": str(binding_path),
            "tarball": str(tarball_path),
            "handoff": str(handoff_path),
            "archive_sha256": archive_digest,
            "archive_bytes": str(archive_bytes),
            "tarball_name": expected["tarball"]["name"],
            "tarball_sha256": expected["tarball"]["sha256"],
            "tarball_bytes": str(expected["tarball"]["bytes"]),
            "handoff_sha256": expected["handoff"]["sha256"],
            "handoff_bytes": str(expected["handoff"]["bytes"]),
        }
        _write_output(environ, values)
        return values
    except (Held, Refused):
        raise
    except Exception:
        raise Refused(REFUSED) from None


def _load_intake(environ, consumer_name, context):
    path = environ.get("INTCAD_LINUX_TAR_INTAKE")
    _require(type(path) is str and os.path.isabs(path),
             "missing fan-out intake receipt")
    receipt_digest = _environment_text(
        environ, "INTCAD_LINUX_TAR_INTAKE_SHA256", SHA,
    )
    raw = _read_regular(path, MAX_INTAKE_BYTES, "fan-out intake receipt")
    _require(_sha(raw) == receipt_digest,
             "fan-out intake receipt digest does not match the intake output")
    receipt = _json(raw, "fan-out intake receipt")
    _require(type(receipt) is dict and set(receipt) == INTAKE_FIELDS,
             "invalid fan-out intake fields")
    _require(type(receipt["schemaVersion"]) is int and receipt["schemaVersion"] == 1
             and receipt["kind"] == INTAKE_KIND,
             "invalid fan-out intake header")
    _require(receipt["consumer"] == consumer_name,
             "intake receipt names another consumer")
    _require(receipt["inputVerified"] is True and receipt["qualified"] is False
             and receipt["lifecycle"] == "NOT_RUN"
             and receipt["productAcceptance"] == "NOT_RUN",
             "invalid fan-out intake result")
    _require(receipt["repositoryId"] == REPOSITORY_ID
             and receipt["runId"] == context["run_id"]
             and receipt["runAttempt"] == context["attempt"]
             and receipt["workflowSha"] == context["workflow_sha"],
             "intake receipt is not from this protected run")
    binding_sha256 = _environment_text(environ, "RELEASE_BINDING_SHA256", SHA)
    _require(_environment_text(environ, "INTCAD_LINUX_TAR_BINDING_SHA256", SHA)
             == binding_sha256, "tar and release bindings differ")
    _require(_matches(SHA, receipt["bindingSha256"])
             and receipt["bindingSha256"] == binding_sha256,
             "intake receipt binds another release")
    artifact = receipt["artifact"]
    _require(type(artifact) is dict and set(artifact) == INTAKE_ARTIFACT_FIELDS
             and _positive(artifact["id"])
             and _matches(SHA, artifact["archiveSha256"])
             and _positive(artifact["archiveBytes"]),
             "invalid intake artifact record")
    tarball = receipt["tarball"]
    _require(type(tarball) is dict and set(tarball) == INTAKE_TARBALL_FIELDS
             and _matches(TARBALL_NAME, tarball["name"])
             and _matches(SHA, tarball["sha256"])
             and _positive(tarball["bytes"]),
             "invalid intake tarball record")
    handoff = receipt["handoff"]
    _require(type(handoff) is dict and set(handoff) == INTAKE_HANDOFF_FIELDS
             and _matches(SHA, handoff["sha256"])
             and _positive(handoff["bytes"]),
             "invalid intake handoff record")

    receipt_path = Path(path)
    work = _fanout_work(environ, consumer_name, create=False)
    _require(receipt_path.parent == work,
             "intake receipt is outside the consumer workspace")
    staging = work / "input"
    extraction = work / "tar"
    _require(staging.is_dir() and not staging.is_symlink(),
             "fan-out input directory is missing")
    _require(extraction.is_dir() and not extraction.is_symlink(),
             "fan-out tar directory is missing")
    binding_path = staging / "binding.json"
    tarball_path = extraction / tarball["name"]
    handoff_path = extraction / "tar-handoff.json"
    _require(
        {candidate.name for candidate in staging.iterdir()} == {"binding.json"},
        "fan-out input directory contains unexpected members",
    )
    _require(
        {candidate.name for candidate in extraction.iterdir()}
        == {tarball["name"], "tar-handoff.json"},
        "fan-out tar directory contains unexpected members",
    )
    for candidate, record, label in (
        (binding_path, {"sha256": receipt["bindingSha256"]}, "binding"),
        (tarball_path, tarball, "tarball"),
        (handoff_path, handoff, "handoff"),
    ):
        measured, digest = _hash_path(candidate)
        _require(digest == record["sha256"]
                 and ("bytes" not in record or measured == record["bytes"]),
                 f"staged {label} changed after intake")
    try:
        fanout._verify_inputs(
            binding_path, tarball["sha256"], handoff_path, tarball_path,
        )
    except fanout.IntakeError as error:
        raise Refused(f"fan-out intake refused: {error}") from None
    return receipt, work


def _beneath(path, root):
    try:
        path.relative_to(root)
    except ValueError:
        return False
    return True


def _refuse_remote_credentials(environ):
    for name in REMOTE_CREDENTIALS:
        _require(not environ.get(name), f"smoke step must not receive {name}")


def _control_member(relative, label):
    """Resolve one tracked file of the trusted control checkout."""
    _require(type(relative) is str and _matches(CONTROL_MEMBER, relative)
             and not any(part in (".", "..") for part in relative.split("/")),
             f"{label} is not a path inside the control checkout")
    path = CONTROL_ROOT / relative
    try:
        resolved = path.resolve(strict=True)
    except OSError:
        raise Refused(f"{label} is missing from the control checkout") from None
    # Equality after resolution refuses a symlink at any component.
    _require(resolved == path and _beneath(resolved, CONTROL_ROOT),
             f"{label} is not a file of the control checkout")
    return path


def _require_control_revision(context):
    """The control checkout must be detached at this run's workflow revision."""
    # The revision must be this checkout's own: a linked .git directory, a
    # worktree-style .git file or a linked HEAD could name another repository.
    try:
        git = os.lstat(CONTROL_ROOT / ".git")
    except OSError:
        raise Refused("control checkout revision is missing") from None
    _require(stat.S_ISDIR(git.st_mode),
             "control checkout revision is not this checkout's own")
    try:
        head = _read_regular(
            CONTROL_ROOT / ".git" / "HEAD", MAX_HEAD_BYTES,
            "control checkout revision",
        )
    except FileNotFoundError:
        raise Refused("control checkout revision is missing") from None
    _require(head == (context["workflow_sha"] + "\n").encode("ascii"),
             "control checkout is not at the workflow revision")


def _smoke_control_document(raw):
    document = _json(raw, "smoke control")
    _require(type(document) is dict and set(document) == SMOKE_CONTROL_FIELDS,
             "invalid smoke control fields")
    # Schema 1 named an absolute launcher path on a self-hosted mount.
    _require(type(document["schemaVersion"]) is int
             and document["schemaVersion"] == SMOKE_CONTROL_SCHEMA
             and document["kind"] == SMOKE_CONTROL_KIND,
             "invalid smoke control header")
    _require(document["target"] == payload.TARGET,
             "smoke target differs from the pinned Linux ABI")
    _require(type(document["runnerProtocol"]) is int
             and document["runnerProtocol"] == SMOKE_RUNNER_PROTOCOL,
             "unsupported smoke runner protocol")
    runner = document["runner"]
    _require(type(runner) is dict and set(runner) == SMOKE_RUNNER_FIELDS
             and type(runner["bytes"]) is int
             and 0 < runner["bytes"] <= MAX_SMOKE_RUNNER_BYTES
             and _matches(SHA, runner["sha256"])
             and type(runner["path"]) is str,
             "invalid trusted runner record")
    return document


def _trusted_runner(document):
    runner = document["runner"]
    runner_path = _control_member(runner["path"], "trusted smoke runner")
    try:
        runner_raw = _read_regular(
            runner_path, MAX_SMOKE_RUNNER_BYTES, "trusted smoke runner",
        )
    except FileNotFoundError:
        raise Refused("trusted smoke runner is missing") from None
    _require(len(runner_raw) == runner["bytes"]
             and _sha(runner_raw) == runner["sha256"],
             "trusted runner bytes do not match the pinned control")
    return runner_path, runner_raw


def _load_smoke_control(environ, context):
    value = _environment_text(environ, "INTCAD_LINUX_TAR_SMOKE_CONTROL")
    _require(os.path.isabs(value), "invalid smoke control path")
    digest = _environment_text(
        environ, "INTCAD_LINUX_TAR_SMOKE_CONTROL_SHA256", SHA,
    )
    expected = _control_member(SMOKE_CONTROL_RELATIVE, "smoke control")
    # Only the one reviewed control file of this checkout is accepted. The
    # path is compared before any byte is read, so a candidate, artifact or
    # host-mounted copy with the same digest is still refused.
    _require(Path(os.path.normpath(value)) == Path(value)
             and Path(os.path.realpath(value)) == expected,
             "smoke control is not the control checkout file")
    _require_control_revision(context)
    try:
        raw = _read_regular(expected, MAX_SMOKE_CONTROL_BYTES, "smoke control")
    except FileNotFoundError:
        raise Refused("smoke control is missing from the control checkout") from None
    _require(_sha(raw) == digest, "smoke control digest mismatch")
    document = _smoke_control_document(raw)
    runner_path, runner_raw = _trusted_runner(document)
    return digest, document, runner_path, runner_raw


def _smoke_host(environ):
    try:
        return smoke_host.facts(environ)
    except smoke_host.Refused as error:
        raise Refused(f"smoke host refused: {error}") from None


def _smoke_output_path(environ):
    value = _environment_text(environ, "INTCAD_LINUX_TAR_OUTPUT")
    _require(os.path.isabs(value), "missing private step output path")
    path = Path(value)
    _require(path.name not in ("", ".", ".."), "invalid private step output path")
    parent = path.parent
    _require(parent.is_dir() and not parent.is_symlink(),
             "private step output directory is missing")
    _require(os.access(parent, os.W_OK),
             "private step output directory is not writable")
    _require(not os.path.lexists(path),
             "private step output path must not exist")
    return path


def _runner_temp(environ):
    runner_temp = environ.get("RUNNER_TEMP")
    _require(type(runner_temp) is str and os.path.isabs(runner_temp),
             "invalid RUNNER_TEMP")
    root = Path(runner_temp)
    _require(root.is_dir() and not root.is_symlink(),
             "RUNNER_TEMP is not a directory")
    return root.resolve(strict=True)


def _smoke_install_root(runner_temp, environ):
    value = _environment_text(environ, "INTCAD_LINUX_TAR_INSTALL_ROOT")
    _require(os.path.isabs(value), "install root must be absolute")
    install = Path(value)
    _require(install == runner_temp / INSTALL_NAME,
             "install root must be the canonical disposable prefix under RUNNER_TEMP")
    _require(not os.path.lexists(install), "install root must not exist")
    return install


def _smoke_workspace(runner_temp):
    # The intake workspace is private (0700) and must stay that way. Runtime
    # directories live beside it under RUNNER_TEMP so a trusted runner that
    # drops to a dedicated UID can traverse them without touching intake.
    # RUNNER_TEMP must itself be traversable by that UID, or the trusted runner
    # must stage/mount these directories before dropping privileges. This
    # controller never relaxes the private intake or staged tar permissions.
    smoke = runner_temp / SMOKE_NAME
    try:
        smoke.mkdir(mode=0o755)
    except FileExistsError:
        raise Refused("smoke workspace already exists") from None
    smoke.chmod(0o755)
    for name in ("work", "version-work"):
        child = smoke / name
        child.mkdir(mode=0o700)
        child.chmod(0o777)
        for scratch in ("home", "tmp"):
            (child / scratch).mkdir(mode=0o700)
            (child / scratch).chmod(0o777)
    return smoke


def _write_runner_copy(path, raw):
    descriptor = os.open(
        path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o700,
    )
    try:
        os.fchmod(descriptor, 0o700)
        with os.fdopen(descriptor, "wb", closefd=False) as output:
            output.write(raw)
            output.flush()
    finally:
        os.close(descriptor)
    measured, digest = _hash_path(path)
    _require(measured == len(raw) and digest == _sha(raw),
             "trusted runner copy changed")


def _open_install_dirs(root_fd, parts, created):
    descriptor = os.dup(root_fd)
    prefix = []
    try:
        for part in parts:
            prefix.append(part)
            try:
                child = os.open(
                    part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW,
                    dir_fd=descriptor,
                )
            except FileNotFoundError:
                try:
                    os.mkdir(part, 0o755, dir_fd=descriptor)
                except FileExistsError:
                    raise Refused(
                        "installed directory changed during extraction",
                    ) from None
                created.add("/".join(prefix))
                child = os.open(
                    part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW,
                    dir_fd=descriptor,
                )
            os.fchmod(child, 0o755)
            os.close(descriptor)
            descriptor = child
        return descriptor
    except Refused:
        os.close(descriptor)
        raise
    except OSError:
        os.close(descriptor)
        raise Refused("unsafe installed directory") from None


def _measure_installed(root):
    info = root.lstat()
    _require(stat.S_ISDIR(info.st_mode) and not stat.S_ISLNK(info.st_mode),
             "installed prefix is not a directory")
    _require(stat.S_IMODE(info.st_mode) == 0o755,
             "installed prefix has an unexpected mode")
    files, directories = {}, set()

    def fail(error):
        raise error

    for parent, names, filenames in os.walk(
            root, onerror=fail, followlinks=False,
    ):
        current = Path(parent)
        relative_parent = current.relative_to(root).as_posix()
        for name in names:
            path = current / name
            entry = path.lstat()
            _require(stat.S_ISDIR(entry.st_mode)
                     and not stat.S_ISLNK(entry.st_mode),
                     "non-directory installed directory")
            _require(stat.S_IMODE(entry.st_mode) == 0o755,
                     "unexpected installed directory mode")
            relative = name if relative_parent == "." else f"{relative_parent}/{name}"
            directories.add(relative)
        for name in filenames:
            path = current / name
            entry = path.lstat()
            _require(stat.S_ISREG(entry.st_mode) and entry.st_nlink == 1,
                     "non-regular installed file")
            _require(stat.S_IMODE(entry.st_mode) in (0o644, 0o755),
                     "unexpected installed file mode")
            relative = name if relative_parent == "." else f"{relative_parent}/{name}"
            size, digest = _hash_path(path)
            _require(size == entry.st_size,
                     "installed file changed while measuring")
            files[relative] = {
                "path": relative, "size": size,
                "mode": f"{stat.S_IMODE(entry.st_mode):04o}",
                "sha256": digest,
            }
    return files, directories


def _bounded_file_digest(path, limit, label):
    """Return (size, sha256) while rejecting links and enforcing the bound."""
    try:
        descriptor = os.open(
            path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK,
        )
    except FileNotFoundError:
        raise
    except OSError:
        raise Refused(f"{label} is not readable") from None
    try:
        info = os.fstat(descriptor)
        _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                 f"{label} must be a regular single-link file")
        _require(0 < info.st_size <= limit, f"{label} exceeds its size limit")
        measured = 0
        hasher = hashlib.sha256()
        with os.fdopen(descriptor, "rb", closefd=False) as stream:
            while True:
                block = stream.read(
                    min(1024 * 1024, limit - measured + 1),
                )
                if not block:
                    break
                measured += len(block)
                _require(measured <= limit, f"{label} exceeds its size limit")
                hasher.update(block)
        _require(measured == info.st_size, f"{label} changed while reading")
        return measured, "sha256:" + hasher.hexdigest()
    finally:
        os.close(descriptor)


def _inventory_hash(record):
    raw = json.dumps(
        {"files": record["files"], "directories": record["directories"]},
        separators=(",", ":"), sort_keys=True,
    ).encode()
    return _sha(raw)


class _HashedReader:
    """Hash and count every byte the streaming tar reader consumes."""

    def __init__(self, stream):
        self.stream = stream
        self.hasher = hashlib.sha256()
        self.size = 0

    def read(self, size=-1):
        block = self.stream.read(size)
        self.hasher.update(block)
        self.size += len(block)
        return block


class _BudgetReader:
    """Bound decompressed bytes before tarfile parses headers or metadata."""

    def __init__(self, stream, limit):
        self.stream = stream
        self.limit = limit
        self.size = 0

    def read(self, size=-1):
        remaining = self.limit - self.size
        if size < 0 or size > remaining + 1:
            size = min(remaining + 1, 1024 * 1024)
        block = self.stream.read(size)
        self.size += len(block)
        if self.size > self.limit:
            raise Refused("installed archive exceeds its decompression budget")
        return block


def _install_tarball(
        tarball, install_root, root_name, *, expected_sha256=None,
        expected_bytes=None,
):
    """Install only canonical regular files/directories from the verified tar."""
    try:
        os.mkdir(install_root, 0o755)
    except FileExistsError:
        raise Refused("install prefix already exists") from None
    except OSError:
        raise Refused("cannot create the install prefix") from None
    try:
        os.chmod(install_root, 0o755)
    except OSError:
        raise Refused("cannot secure the install prefix") from None
    files, directories, created = {}, set(), set()
    total = 0
    root_seen = False
    try:
        descriptor = os.open(
            tarball, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK,
        )
        with os.fdopen(descriptor, "rb") as stream:
            info = os.fstat(stream.fileno())
            _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                     "tarball is not a regular single-link file")
            reader = _HashedReader(stream)
            root_fd = os.open(
                install_root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW,
            )
            try:
                with contextlib.ExitStack() as stack:
                    budget = _BudgetReader(
                        stack.enter_context(
                            gzip.GzipFile(fileobj=reader, mode="rb"),
                        ),
                        MAX_INSTALL_STREAM_BYTES,
                    )
                    archive = stack.enter_context(
                        tarfile.open(fileobj=budget, mode="r|"),
                    )
                    for count, row in enumerate(archive, 1):
                        _require(count <= MAX_INSTALL_MEMBERS,
                                 "installed archive has too many members")
                        name = row.name
                        if row.isdir() and name.endswith("/"):
                            name = name[:-1]
                        _require(type(name) is str and bool(name),
                                 "invalid installed member path")
                        _require(len(name) <= MAX_INSTALL_PATH,
                                 "installed member path exceeds its byte limit")
                        try:
                            encoded_name = name.encode("utf-8")
                        except UnicodeEncodeError:
                            raise Refused(
                                "invalid installed member path",
                            ) from None
                        _require(len(encoded_name) <= MAX_INSTALL_PATH,
                                 "installed member path exceeds its byte limit")
                        _require(not name.startswith(("/", "\\")),
                                 "absolute installed member")
                        parts = name.split("/")
                        _require(all(part not in ("", ".", "..")
                                     for part in parts),
                                 "unsafe installed member path")
                        _require(
                            all("\\" not in part
                                and all(ord(char) >= 32 and ord(char) != 127
                                        for char in part)
                                for part in parts),
                            "unsafe installed member path",
                        )
                        _require(len(parts) <= MAX_INSTALL_DEPTH,
                                 "installed member path is too deep")
                        _require(parts[0] == root_name,
                                 "archive root differs from the verified tarball")
                        relative = parts[1:]
                        _require((row.uid, row.gid, row.mtime) == (0, 0, 0),
                                 "unexpected archive ownership or time")
                        if not relative:
                            _require(row.isdir() and not root_seen,
                                     "invalid archive root")
                            _require(row.mode == 0o755 and row.size == 0,
                                     "unexpected archive root")
                            root_seen = True
                            continue
                        text = "/".join(relative)
                        _require(text not in files and text not in directories,
                                 "duplicate archive member")
                        _require(relative[0] in {"bin", "lib", "share"},
                                 "unexpected installed member branch")
                        if row.isdir():
                            _require(row.mode == 0o755 and row.size == 0,
                                     "unexpected archive directory")
                            directories.add(text)
                            child = _open_install_dirs(
                                root_fd, relative, created,
                            )
                            os.close(child)
                            continue
                        _require(row.isreg(), "unsupported archive member type")
                        _require(row.mode in (0o644, 0o755),
                                 "unexpected archive file mode")
                        _require(0 <= row.size <= MAX_INSTALL_FILE_BYTES,
                                 "installed file exceeds its size limit")
                        total += row.size
                        _require(total <= MAX_INSTALL_BYTES,
                                 "installed archive exceeds its size limit")
                        parent = _open_install_dirs(
                            root_fd, relative[:-1], created,
                        )
                        try:
                            entry = os.open(
                                relative[-1],
                                os.O_WRONLY | os.O_CREAT | os.O_EXCL
                                | os.O_NOFOLLOW,
                                row.mode, dir_fd=parent,
                            )
                        except OSError:
                            os.close(parent)
                            raise Refused(
                                "cannot create an installed file",
                            ) from None
                        os.close(parent)
                        try:
                            os.fchmod(entry, row.mode)
                            source = archive.extractfile(row)
                            _require(source is not None,
                                     "installed file payload is missing")
                            measured = 0
                            hasher = hashlib.sha256()
                            with source, os.fdopen(
                                    entry, "wb", closefd=False,
                            ) as target:
                                for block in iter(
                                        lambda: source.read(1024 * 1024), b"",
                                ):
                                    measured += len(block)
                                    _require(
                                        measured <= row.size,
                                        "installed file differs from its archive size",
                                    )
                                    hasher.update(block)
                                    target.write(block)
                                target.flush()
                            _require(measured == row.size,
                                     "installed file differs from its archive size")
                        finally:
                            os.close(entry)
                        files[text] = {
                            "path": text, "size": row.size,
                            "mode": f"{row.mode:04o}",
                            "sha256": "sha256:" + hasher.hexdigest(),
                        }
                    for _ in iter(lambda: budget.read(1024 * 1024), b""):
                        pass
                for _ in iter(lambda: reader.read(1024 * 1024), b""):
                    pass
                if expected_bytes is not None:
                    _require(reader.size == expected_bytes,
                             "installed archive differs from the verified size")
                if expected_sha256 is not None:
                    _require(
                        "sha256:" + reader.hasher.hexdigest() == expected_sha256,
                        "installed archive differs from the verified digest",
                    )
            finally:
                os.close(root_fd)
        _require(root_seen, "archive root directory is missing")
        _require({"bin/intcad", "bin/intcad-cli"} <= files.keys(),
                 "required installed binaries are missing")
        _require(files["bin/intcad"]["mode"] == "0755"
                 and files["bin/intcad-cli"]["mode"] == "0755",
                 "installed product binaries are not executable")
        _require(created == directories,
                 "archive directories differ from installed files")
        _require(
            directories
            == {str(parent) for name in files
                for parent in PurePosixPath(name).parents} - {"."},
            "archive directories do not match the installed file set",
        )
        measured_files, measured_dirs = _measure_installed(install_root)
        _require(measured_files == files and measured_dirs == directories,
                 "installed bytes differ from the verified archive")
    except Refused:
        raise
    except (OSError, tarfile.TarError, EOFError, UnicodeError, ValueError):
        raise Refused("invalid installed tar archive") from None
    record = {
        "root": root_name,
        "files": [files[name] for name in sorted(files)],
        "directories": sorted(directories),
        "bytes": total,
    }
    record["inventorySha256"] = _inventory_hash(record)
    return record


def _bounded_runner(runner, install_root, work, binary, arguments, limit):
    """Run one installed check through the separately pinned trusted runner.

    Protocol 1 is exactly::

        RUNNER --protocol 1 --root INSTALL_ROOT --work WORK -- RELATIVE_BINARY ARG...

    The runner must execute ``RELATIVE_BINARY`` (relative to the install root)
    inside its own isolated Linux boundary with the install prefix read-only,
    the work directory writable, no network and no inherited credentials. It
    must stop all sandbox descendants before returning, including on success,
    so subsequent checks can rely on the work outputs no longer changing. It
    must create its work outputs readable by this controller with a normal
    umask. This controller verifies the runner bytes, passes only the fixed
    protocol arguments and a credential-free minimal environment, and bounds
    its stdout and wall-clock time. It never executes an installed binary
    directly.

    The controller deadline is the hard kill decision for this call. It is set
    immediately after the launcher process is started and covers launcher
    startup, the trusted runner's own isolation probe, the sandbox run and
    controller-side waiting. A trusted runner's inner sandbox deadline starts
    later and does not cover its probe or teardown, so it is only a backstop,
    not the end-to-end bound. On expiry the controller kills the launcher's
    process group and may spend a bounded time reaping it; the launcher must
    tear down its own sandbox descendants.
    """
    command = [
        str(runner), "--protocol", str(SMOKE_RUNNER_PROTOCOL),
        "--root", str(install_root), "--work", str(work),
        "--", binary, *arguments,
    ]
    environment = {
        "PATH": "/usr/bin:/bin",
        "HOME": str(work / "home"),
        "TMPDIR": str(work / "tmp"),
        "LANG": "C.UTF-8",
    }
    try:
        process = subprocess.Popen(
            command, cwd=str(work), env=environment,
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, start_new_session=True,
            close_fds=True,
        )
    except OSError:
        raise Refused("trusted runner cannot be started") from None
    deadline = time.monotonic() + SMOKE_TIMEOUT
    data = bytearray()
    success = False
    try:
        _require(process.stdout is not None,
                 "trusted runner has no output pipe")
        descriptor = process.stdout.fileno()
        while True:
            remaining = deadline - time.monotonic()
            _require(remaining > 0, "trusted runner timed out")
            ready, _, _ = select.select([descriptor], [], [], remaining)
            _require(bool(ready), "trusted runner timed out")
            block = os.read(
                descriptor, min(65536, limit + 1 - len(data)),
            )
            if not block:
                break
            data.extend(block)
            _require(len(data) <= limit,
                     f"installed check output exceeds its size limit for {binary}")
        remaining = max(0.0, deadline - time.monotonic())
        try:
            returncode = process.wait(timeout=remaining)
        except subprocess.TimeoutExpired:
            raise Refused("trusted runner timed out") from None
        success = returncode == 0
    finally:
        if not success:
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except OSError:
                pass
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                try:
                    process.kill()
                except OSError:
                    pass
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    pass
        if process.stdout is not None:
            process.stdout.close()
    _require(returncode == 0, f"installed check failed for {binary}")
    return bytes(data)


def _installed_version(runner, install_root, work, binary, expected):
    raw = _bounded_runner(
        runner, install_root, work, binary, ("--version",), MAX_VERSION_OUTPUT,
    )
    try:
        text = raw.decode("utf-8").strip()
    except UnicodeDecodeError:
        raise Refused(f"invalid version output from {binary}") from None
    _require("\n" not in text and text == expected,
             f"wrong version from {binary}")
    return expected


def _cli_volumes(raw, label):
    document = _json(raw, label)
    try:
        return build_policy.measured_volumes(
            document, payload.CLI_VOLUMES["cli-native-save-reopen"],
        )
    except build_policy.PolicyError as error:
        raise Refused(str(error)) from None


def _cli_save_reopen(runner, install_root, work):
    model = work / "part.solidcraft"
    first = work / "first.json"
    reopened = work / "reopened.json"
    fixture = work / "box.json"
    _write_private(
        fixture,
        b'{"commands":[{"command":"solid.box","params":'
        b'{"length":10,"width":20,"height":30}}]}\n',
    )
    fixture.chmod(0o644)
    _require(not os.path.lexists(first) and not os.path.lexists(model),
             "CLI save outputs already exist")
    _bounded_runner(
        runner, install_root, work, "bin/intcad-cli",
        ("run", "box.json", "--save", "part.solidcraft",
         "--json-out", "first.json"),
        MAX_CLI_OUTPUT,
    )
    saved_measurement = _read_regular(
        first, MAX_CLI_JSON_BYTES, "CLI save measurement",
    )
    save_volumes = _cli_volumes(saved_measurement, "CLI save measurement")
    saved_size, saved_digest = _bounded_file_digest(
        model, MAX_CLI_MODEL_BYTES, "saved model",
    )
    _require(not os.path.lexists(reopened),
             "CLI reopen output already exists")
    before_eval_size, before_eval_digest = _bounded_file_digest(
        model, MAX_CLI_MODEL_BYTES, "saved model",
    )
    _require(before_eval_size == saved_size
             and before_eval_digest == saved_digest,
             "saved model changed before reopen")
    _bounded_runner(
        runner, install_root, work, "bin/intcad-cli",
        ("eval", "part.solidcraft", "--json-out", "reopened.json"),
        MAX_CLI_OUTPUT,
    )
    reopened_raw = _read_regular(
        reopened, MAX_CLI_JSON_BYTES, "CLI reopen measurement",
    )
    reopen_volumes = _cli_volumes(reopened_raw, "CLI reopen measurement")
    after_eval_size, after_eval_digest = _bounded_file_digest(
        model, MAX_CLI_MODEL_BYTES, "saved model",
    )
    _require(after_eval_size == saved_size
             and after_eval_digest == saved_digest,
             "saved model changed during reopen")
    return {
        "id": "cli-save-reopen", "status": "PASS",
        "saveVolumesMm3": save_volumes,
        "reopenVolumesMm3": reopen_volumes,
        "savedBytes": saved_size, "savedSha256": saved_digest,
    }


def smoke_from_environment(environ=None, *, consumer_name=None):
    """Run the token-free local smoke against the exact tar bytes.

    The output is a new local file, not the pre-created GitHub command file.
    A future workflow adapter must use a separate path for this result.
    """
    environ = os.environ if environ is None else environ
    try:
        context = _current_context(environ)
        consumer_name = _fanout_consumer(environ, consumer_name)
        _require(consumer_name == "tar",
                 "installed smoke is defined only for the tar consumer")
        _refuse_remote_credentials(environ)
        output_path = _smoke_output_path(environ)
        control_digest, control, runner_path, runner_raw = _load_smoke_control(
            environ, context,
        )
        # Measured here, in the step that runs the installed bytes, so no
        # earlier step or file vouches for the host.
        host = _smoke_host(environ)
        runner_temp = _runner_temp(environ)
        install_root = _smoke_install_root(runner_temp, environ)
        receipt, work = _load_intake(environ, consumer_name, context)
        _require(
            not _beneath(
                runner_path.resolve(strict=True), work.resolve(strict=True),
            ),
            "trusted runner is inside the consumer workspace",
        )
        name = receipt["tarball"]["name"]
        root_name = name[:-len(".tar.gz")]
        _require(
            root_name == f"intcad-{payload.PRODUCT_VERSION}-linux-x86_64",
            "tarball name does not match the pinned Linux ABI and version",
        )
        tarball = work / "tar" / name
        smoke = _smoke_workspace(runner_temp)
        runner = smoke / "runner"
        _write_runner_copy(runner, runner_raw)
        versionwork = smoke / "version-work"
        workdir = smoke / "work"
        installed = _install_tarball(
            tarball, install_root, root_name,
            expected_sha256=receipt["tarball"]["sha256"],
            expected_bytes=receipt["tarball"]["bytes"],
        )
        checks = []
        desktop = _installed_version(
            runner, install_root, versionwork, "bin/intcad",
            f"intcad {payload.PRODUCT_VERSION}",
        )
        checks.append({
            "id": "desktop-version", "status": "PASS", "value": desktop,
        })
        cli = _installed_version(
            runner, install_root, versionwork, "bin/intcad-cli",
            f"intcad-cli {payload.PRODUCT_VERSION}",
        )
        checks.append({
            "id": "cli-version", "status": "PASS", "value": cli,
        })
        checks.append(_cli_save_reopen(runner, install_root, workdir))
        measured_files, measured_dirs = _measure_installed(install_root)
        _require(
            measured_files == {row["path"]: row for row in installed["files"]}
            and measured_dirs == set(installed["directories"]),
            "installed bytes changed during the smoke checks",
        )
        evidence = {
            "schemaVersion": 1,
            "kind": SMOKE_EVIDENCE_KIND,
            "consumer": consumer_name,
            "inputVerified": True,
            "qualified": False,
            "lifecycle": "PARTIAL",
            "productAcceptance": "NOT_RUN",
            "repositoryId": receipt["repositoryId"],
            "runId": receipt["runId"],
            "runAttempt": receipt["runAttempt"],
            "workflowSha": receipt["workflowSha"],
            "bindingSha256": receipt["bindingSha256"],
            "tarball": dict(receipt["tarball"]),
            "target": payload.TARGET,
            "controlSha256": control_digest,
            "runner": {
                "protocol": SMOKE_RUNNER_PROTOCOL,
                "path": control["runner"]["path"],
                "sha256": control["runner"]["sha256"],
            },
            "host": host,
            "install": {
                "verified": True,
                "root": installed["root"],
                "files": len(installed["files"]),
                "directories": len(installed["directories"]),
                "bytes": installed["bytes"],
                "inventorySha256": installed["inventorySha256"],
            },
            "checks": checks,
            "notRun": list(SMOKE_NOT_RUN),
        }
        evidence_path = work / SMOKE_EVIDENCE_NAME
        _require(not os.path.lexists(evidence_path),
                 "smoke evidence was already recorded")
        evidence_raw = (
            json.dumps(evidence, separators=(",", ":"), sort_keys=True) + "\n"
        ).encode()
        try:
            _write_private(evidence_path, evidence_raw)
        except BaseException:
            try:
                evidence_path.unlink()
            except OSError:
                pass
            raise
        values = {
            "install_verified": "true",
            "smoke_verified": "true",
            "qualified": "false",
            "lifecycle": "PARTIAL",
            "product_acceptance": "NOT_RUN",
            "evidence": str(evidence_path),
            "evidence_sha256": _sha(evidence_raw),
            "installed_files": str(len(installed["files"])),
            "installed_bytes": str(installed["bytes"]),
        }
        try:
            with tempfile.TemporaryDirectory(
                dir=output_path.parent, ignore_cleanup_errors=True,
            ) as staged:
                staged_output = Path(staged) / "result"
                staged_output.touch(mode=0o600, exist_ok=False)
                _write_output(
                    {**environ, "INTCAD_LINUX_TAR_OUTPUT": str(staged_output)},
                    values,
                )
                # Publish the complete file without replacing any existing result.
                os.link(staged_output, output_path)
        except BaseException:
            try:
                evidence_path.unlink()
            except OSError:
                pass
            raise
        return values
    except (Held, Refused):
        raise
    except Exception:
        raise Refused(REFUSED) from None


def track_from_environment(environ=None, *, consumer_name=None):
    """Token-free: hold the consumer before any lifecycle or format build."""
    environ = os.environ if environ is None else environ
    try:
        context = _current_context(environ)
        consumer_name = _fanout_consumer(environ, consumer_name)
        receipt, work = _load_intake(environ, consumer_name, context)
        acceptance = {
            "schemaVersion": 1,
            "kind": ACCEPTANCE_KIND,
            "consumer": consumer_name,
            "status": "BLOCKED",
            "inputVerified": True,
            "qualified": False,
            "lifecycle": "NOT_RUN",
            "package": "NOT_RUN",
            "notAccepted": ["install", "run", "update", "login", "agent"],
            "bindingSha256": receipt["bindingSha256"],
            "blocked": list(FANOUT_BLOCKS[consumer_name]),
        }
        acceptance_path = work / ACCEPTANCE_NAME
        _require(not os.path.lexists(acceptance_path),
                 "fan-out acceptance was already recorded")
        acceptance_raw = (
            json.dumps(acceptance, separators=(",", ":"), sort_keys=True) + "\n"
        ).encode()
        _require(set(acceptance) == ACCEPTANCE_FIELDS,
                 "invalid fan-out acceptance fields")
        _require(len(acceptance_raw) <= MAX_ACCEPTANCE_BYTES,
                 "fan-out acceptance exceeds its size limit")
        _write_private(acceptance_path, acceptance_raw)
        raise Held("BLOCKED: " + "; ".join(FANOUT_BLOCKS[consumer_name]))
    except (Held, Refused):
        raise
    except Exception:
        raise Refused(REFUSED) from None


def readback_from_environment(environ=None):
    """Scoped token-bearing post-upload read of the actual uploaded bytes."""
    environ = os.environ if environ is None else environ
    try:
        context = _current_context(environ)
        _load_policy(environ, require_enabled=True)
        binding_sha256 = _environment_text(environ, "RELEASE_BINDING_SHA256", SHA)
        upload_id = _environment_number(environ, "INTCAD_LINUX_TAR_UPLOAD_ARTIFACT_ID")
        upload_digest = _environment_text(
            environ, "INTCAD_LINUX_TAR_UPLOAD_ARTIFACT_DIGEST", BARE_SHA,
        )
        upload_digest = "sha256:" + upload_digest
        tarball_name = _environment_text(
            environ, "INTCAD_LINUX_TAR_TARBALL_NAME", TARBALL_NAME,
        )
        expected_tar = {
            "sha256": _environment_text(environ, "INTCAD_LINUX_TAR_TARBALL_SHA256", SHA),
            "bytes": _environment_number(environ, "INTCAD_LINUX_TAR_TARBALL_BYTES"),
        }
        expected_handoff = {
            "sha256": _environment_text(environ, "INTCAD_LINUX_TAR_HANDOFF_SHA256", SHA),
            "bytes": _environment_number(environ, "INTCAD_LINUX_TAR_HANDOFF_BYTES"),
        }
        binding_path = Path(_environment_text(environ, "INTCAD_LINUX_TAR_BINDING"))
        work = _work(environ, create=False)
        readback = work / READBACK_NAME
        try:
            readback.mkdir(mode=0o700)
        except FileExistsError:
            raise Refused("tarball readback directory already exists") from None
        readback.chmod(0o700)
        reader = transport.make_reader(
            gh_path=environ.get("INTCAD_LINUX_TAR_GH_PATH"),
            token=environ.get("INTCAD_LINUX_TAR_GH_TOKEN"),
        )
        archive = readback / "uploaded.zip"
        record, _ = _download_artifact(
            reader, upload_id, TARBALL_ARTIFACT_NAME, upload_digest,
            MAX_UPLOAD_ARCHIVE_BYTES, archive, same_run=context,
        )
        raw_binding = _read_regular(binding_path, MAX_BINDING_BYTES, "release binding")
        _require(_sha(raw_binding) == binding_sha256, "release binding digest mismatch")
        binding = _json(raw_binding, "release binding")
        _validate_upload_members(
            archive, name=tarball_name, expected_tar=expected_tar,
            expected_handoff=expected_handoff, binding=binding,
        )
        archive_bytes, archive_digest = _hash_path(archive)
        _require(archive_bytes == record["size_in_bytes"]
                 and archive_digest == upload_digest,
                 "uploaded tar archive changed after validation")
        values = {
            "verified": "true",
            "artifact_id": str(upload_id),
            "archive_sha256": archive_digest,
            "archive_bytes": str(archive_bytes),
            "tarball_name": tarball_name,
            "tarball_sha256": expected_tar["sha256"],
            "tarball_bytes": str(expected_tar["bytes"]),
            "handoff_sha256": expected_handoff["sha256"],
            "handoff_bytes": str(expected_handoff["bytes"]),
        }
        _write_output(environ, values)
        return values
    except (Held, Refused):
        raise
    except Exception:
        raise Refused(REFUSED) from None


class _RefusingArgumentParser(argparse.ArgumentParser):
    """Argument errors become fixed refusals without usage or argv output."""

    def __init__(self, *args, **kwargs):
        kwargs["add_help"] = False
        super().__init__(*args, **kwargs)

    def error(self, message):
        raise Refused("invalid command line")

    def exit(self, status=0, message=None):
        raise Refused("invalid command line")


def main(argv=None):
    parser = _RefusingArgumentParser(description=__doc__)
    parser.add_argument(
        "mode",
        choices=(
            "policy", "authorize", "acquire", "stage", "readback", "intake",
            "track", "smoke",
        ),
    )
    parser.add_argument("consumer", nargs="?", choices=FANOUT_CONSUMERS)
    parser.add_argument(
        "--format", choices=(TARBALL_FORMAT, *producer.FORMAT_TOOLS),
        default=TARBALL_FORMAT,
    )
    try:
        arguments = parser.parse_args(argv)
    except (Refused, SystemExit):
        print(REFUSED, file=sys.stderr)
        return 1
    try:
        if arguments.mode == "policy":
            policy_from_environment()
        elif arguments.mode == "authorize":
            authorize_from_environment(format_name=arguments.format)
        elif arguments.mode == "acquire":
            acquire_from_environment(format_name=arguments.format)
        elif arguments.mode == "stage":
            stage_from_environment(format_name=arguments.format)
        elif arguments.mode == "readback":
            readback_from_environment()
        elif arguments.mode == "intake":
            intake_from_environment(consumer_name=arguments.consumer)
        elif arguments.mode == "track":
            track_from_environment(consumer_name=arguments.consumer)
        else:
            smoke_from_environment(consumer_name=arguments.consumer)
    except Held as error:
        if arguments.mode == "track":
            print(f"Linux tarball held: {error}", file=sys.stderr)
        else:
            print(HELD_MESSAGE, file=sys.stderr)
        return 78
    except producer.Refused:
        print(REFUSED, file=sys.stderr)
        return 1
    except Refused as error:
        if arguments.mode in ("smoke", "intake", "track"):
            print(f"Linux tarball staging refused: {error}", file=sys.stderr)
        else:
            print(REFUSED, file=sys.stderr)
        return 1
    except Exception:
        print(FAILED_MESSAGE, file=sys.stderr)
        return 1
    if arguments.mode == "policy":
        print("PASS: default-closed tarball policy read; no artifact or secret access.")
    elif arguments.mode == "authorize":
        print("PASS: same-run Linux inputs pins selected; no artifact or token access.")
    elif arguments.mode == "acquire":
        print(ACQUIRED)
    elif arguments.mode == "stage":
        print(STAGED)
    elif arguments.mode == "readback":
        print(PUBLISHED)
    elif arguments.mode == "intake":
        print(INTAKE)
    elif arguments.mode == "track":
        print(INTAKE)
    else:
        print(SMOKE)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
