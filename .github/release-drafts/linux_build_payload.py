"""Offline admission of the one pinned Linux desktop build artifact.

The trusted caller supplies the authenticated by-ID GitHub artifact metadata,
the producer receipt facts, the bounded archive bytes, the exact
``inventory.json`` bytes read from that artifact, and independent pins.
``artifact`` must be the REST response for the exact approved artifact ID;
``producer`` must come from the successful upload step in the same protected
Client run and must be authenticated by the caller. GitHub artifact metadata
links the artifact to its run, repository, branch and controller revision, but
it does not expose the run attempt or the uploading job. Those receipt facts are
therefore caller-trusted: this verifier checks them against the approved pins
and does not claim to prove them from provider metadata. The inventory bytes are
checked against their own pin and against the archive member; its JSON is never
the authority for run, candidate or Engine facts.

Future protected producer wiring must give the evidence upload step an ``id``,
then emit the receipt in that same successful job from
``steps.upload.outputs.artifact-id``, ``steps.upload.outputs.artifact-digest``,
and the actual ``GITHUB_REPOSITORY_ID``, ``GITHUB_RUN_ID``,
``GITHUB_RUN_ATTEMPT`` and ``GITHUB_WORKFLOW_SHA``. Do not emit it later, reuse
older outputs, use best-effort upload, or derive the attempt from the artifact
name. Until that receipt exists, no production caller can admit this payload.

The archive must contain exactly ``intcad``, ``intcad-cli`` and
``inventory.json`` as regular root members. Provider-created ZIPs may use normal
mode 0644 entries and streamed data descriptors; other modes, symlinks,
directories, encryption, unsupported compression, extra or missing members are
refused. The authenticated by-ID metadata, bound to the job-output archive
digest, is the only archive length authority; the offered ZIP never supplies or
overrides that length. The metadata size is bounded before ZIP parsing, and
every member is decompressed and checked against its independent digest with
``verify_release_bytes.check_zip_members``.

The inventory's ``build.release`` object records the release variables the
controller merged into the sandbox and the digest of the reviewed production
account file; it must be exactly ``desktop_build_policy.release_evidence`` of
the pinned candidate's values. It is producer evidence: the shipped program's
build-info record, checked by ``verify_linux_build_info``, is what proves which
values the compiler saw.

The inventory's ``build.cache`` names the compiler cache the controller offered
the build (``desktop_build_cache.compiler_cache``). A release payload must
record ``none``: a release run restores no snapshot and builds cold, and its
controller refuses a cache before any candidate code runs.

``verify_linux_build_info`` reads the pinned ``intcad`` member and requires
exactly one build-info record (``build_info_record``), equal to the release
record the caller expects from control data: ``release=1``, the binding's
version, the pinned candidate commit, the UTC date of the admitted commit's
committer time and the production account digest. It runs in the
``linux_build_payload`` job, which runs no candidate code. The pinned candidate
(``release-candidate/0.1.4`` at ``ff380df``) includes develop #232, so a
release build carries this record.

The inventory's ``qualification`` object is only the persistence-only Platform
record written by the producer. It is producer provenance, never formal release
eligibility, rights, or an accepted package, and it does not authorize packaging
or publication; release admission must verify Platform eligibility separately.
The returned dictionary contains only small independently pinned facts. It does
not extract members or write files, and the same facts can feed DEB, RPM and
AppImage staging and the Linux tar fan-out.
"""

from dataclasses import dataclass
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
from io import BytesIO
import json
from pathlib import Path
import re
import struct
import sys
from zipfile import BadZipFile, ZipFile
import zlib

from verify_release_bytes import Blocked, check_zip_members

# The build-info reader is shared with the native lanes. Append the scripts
# directory so none of its modules can shadow a release-drafts one.
_SCRIPTS = str(Path(__file__).resolve().parent.parent / "scripts")
if _SCRIPTS not in sys.path:
    sys.path.append(_SCRIPTS)
import build_info_record  # noqa: E402


# Reuse the real one-Linux-build contract from the trusted controller checkout.
_POLICY_PATH = Path(__file__).resolve().parent.parent / "scripts" / "desktop_build_policy.py"
_POLICY_SPEC = spec_from_file_location("_intcad_linux_build_payload_policy", _POLICY_PATH)
if _POLICY_SPEC is None or _POLICY_SPEC.loader is None:
    raise RuntimeError("cannot load the trusted desktop build policy")
_POLICY = module_from_spec(_POLICY_SPEC)
_POLICY_SPEC.loader.exec_module(_POLICY)

REPOSITORY = _POLICY.REPOSITORY
REPOSITORY_ID = _POLICY.REPOSITORY_ID
ACTOR_ID = _POLICY.ACTOR_ID
WORKFLOW_REF = _POLICY.WORKFLOW_REF
ARTIFACT_NAME = _POLICY.ARTIFACT_NAME
BINARIES = tuple(_POLICY.BINARIES)
MEMBERS = tuple(_POLICY.MEMBERS)
TARGET = _POLICY.DESKTOP_TARGET
PRODUCT_VERSION = _POLICY.PRODUCT_VERSION
INTERPRETER = _POLICY.INTERPRETER
PLATFORM = _POLICY.PLATFORM
ENGINE_REVISION = _POLICY.ENGINE_REV
CLI_VOLUMES = dict(_POLICY.CLI_VOLUMES)
REHEARSAL_LANES = tuple(_POLICY.REHEARSAL_LANES)
PURPOSES = ("release", "rehearsal")

SCHEMA = "intcad-desktop-build/1"
PAYLOAD_KIND = "intcad-client-linux-build-payload"
PRODUCER_KIND = "intcad-client-linux-build-upload"
# Bound the transport before opening it. The pinned binaries are measured
# against their own exact sizes, so this only limits the compressed container.
MAX_ARCHIVE_BYTES = 1024 * 1024 * 1024
MAX_INVENTORY_BYTES = 256 * 1024

SHA256 = re.compile(r"sha256:[0-9a-f]{64}")
HEX64 = re.compile(r"[0-9a-f]{64}")
COMMIT = re.compile(r"[0-9a-f]{40}")
REF = re.compile(r"refs/(?:heads|tags)/[A-Za-z0-9][A-Za-z0-9._/-]*")
ENGINE_SOURCE = re.compile(
    r"git\+https://github\.com/intgral-ai/intcad-platform\?rev=([0-9a-f]{40})#\1"
)
RECEIPT_FIELDS = {
    "schemaVersion", "kind", "repositoryId", "runId", "runAttempt",
    "workflowSha", "artifactId", "archiveSha256",
}
INVENTORY_FIELDS = {
    "schema", "run", "candidate", "qualification", "build", "binaries",
    "tests", "artifact",
}


class LinuxBuildPayloadError(ValueError):
    """The one Linux build payload cannot be admitted."""


@dataclass(frozen=True, kw_only=True)
class LinuxBinaryPin:
    """Independent approval for one exact binary member."""

    name: str
    sha256: str
    bytes: int


@dataclass(frozen=True, kw_only=True)
class LinuxBuildPayloadPins:
    """Independent approval for the run, artifact and payload bytes.

    All digest pins use the lowercase ``sha256:`` form. ``run_attempt`` is
    explicit because GitHub artifact metadata does not carry it. The caller
    must obtain the attempt from the authenticated producer receipt; this
    verifier only accepts the approved first attempt. ``engine_revision`` is
    independent of the archive and must name the trusted producer's one
    Platform revision; inventory text never supplies it. The archive length is
    deliberately not a pin: it comes only from the authenticated by-ID metadata
    and is bound to the job-output ``archive_sha256``.
    """

    artifact_id: int
    run_id: int
    run_attempt: int
    workflow_sha: str
    engine_revision: str
    source_revision: str
    source_tree: str
    lock_sha256: str
    archive_sha256: str
    inventory_sha256: str
    inventory_bytes: int
    binaries: tuple[LinuxBinaryPin, ...]


def _require(condition, message):
    if not condition:
        raise LinuxBuildPayloadError(message)


def _number(value):
    return type(value) is int and 0 < value < 10**20


def _matches(pattern, value):
    return type(value) is str and pattern.fullmatch(value) is not None


def _matches_hex(value):
    return _matches(HEX64, value)


def _fields(value, names):
    return type(value) is dict and set(value) == set(names)


def _validated_binaries(pins):
    _require(type(pins) is LinuxBuildPayloadPins, "invalid Linux build payload pins")
    _require(_number(pins.artifact_id) and _number(pins.run_id),
             "invalid Linux build payload pins")
    _require(type(pins.run_attempt) is int and pins.run_attempt == 1,
             "pins must name the first attempt")
    _require(_matches(COMMIT, pins.workflow_sha), "invalid pinned controller SHA")
    _require(_matches(COMMIT, pins.engine_revision), "invalid pinned Engine revision")
    _require(pins.engine_revision == ENGINE_REVISION,
             "pinned Engine revision is not the trusted producer revision")
    _require(_matches(COMMIT, pins.source_revision), "invalid pinned candidate revision")
    _require(_matches(COMMIT, pins.source_tree), "invalid pinned candidate tree")
    _require(_matches(SHA256, pins.lock_sha256), "invalid pinned lock digest")
    _require(_matches(SHA256, pins.archive_sha256), "invalid pinned archive digest")
    _require(_matches(SHA256, pins.inventory_sha256), "invalid pinned inventory digest")
    _require(type(pins.inventory_bytes) is int
             and 0 < pins.inventory_bytes <= MAX_INVENTORY_BYTES,
             "invalid pinned inventory size")
    _require(type(pins.binaries) is tuple and len(pins.binaries) == len(BINARIES),
             "invalid pinned binary evidence")
    by_name = {}
    for pin in pins.binaries:
        _require(type(pin) is LinuxBinaryPin, "invalid pinned binary evidence")
        _require(type(pin.name) is str and pin.name in BINARIES
                 and pin.name not in by_name, "invalid pinned binary evidence")
        _require(_matches(SHA256, pin.sha256), "invalid pinned binary digest")
        _require(type(pin.bytes) is int and 0 < pin.bytes <= MAX_ARCHIVE_BYTES,
                 "invalid pinned binary size")
        by_name[pin.name] = pin
    _require(set(by_name) == set(BINARIES), "invalid pinned binary evidence")
    return by_name


def _validate_receipt(producer, pins):
    _require(_fields(producer, RECEIPT_FIELDS), "invalid producer receipt fields")
    _require(type(producer["schemaVersion"]) is int and producer["schemaVersion"] == 1
             and type(producer["kind"]) is str and producer["kind"] == PRODUCER_KIND,
             "invalid producer receipt")
    _require(all(_number(producer[key])
                 for key in ("repositoryId", "runId", "runAttempt", "artifactId")),
             "invalid producer receipt")
    _require(producer["repositoryId"] == REPOSITORY_ID, "producer receipt repository mismatch")
    _require(producer["runId"] == pins.run_id and producer["runAttempt"] == pins.run_attempt,
             "producer receipt run/attempt mismatch")
    _require(producer["runAttempt"] == 1, "producer receipt is not the first attempt")
    _require(type(producer["workflowSha"]) is str and producer["workflowSha"] == pins.workflow_sha,
             "producer receipt controller mismatch")
    _require(producer["artifactId"] == pins.artifact_id, "producer receipt artifact mismatch")
    _require(type(producer["archiveSha256"]) is str
             and producer["archiveSha256"] == pins.archive_sha256,
             "producer receipt digest mismatch")


def _validate_artifact(artifact, pins, expected_name=ARTIFACT_NAME):
    # The by-ID REST record links the artifact to its run, repository, branch
    # and controller revision. It cannot independently establish the attempt or
    # the uploading job; those remain the caller's authenticated receipt.
    _require(type(artifact) is dict, "invalid artifact metadata")
    _require(type(artifact.get("id")) is int and artifact["id"] == pins.artifact_id,
             "artifact metadata ID mismatch")
    _require(type(artifact.get("name")) is str and artifact["name"] == expected_name,
             "artifact metadata name mismatch")
    _require(artifact.get("expired") is False, "artifact metadata is expired")
    size = artifact.get("size_in_bytes")
    _require(type(size) is int and 0 < size <= MAX_ARCHIVE_BYTES,
             "artifact metadata size mismatch")
    _require(type(artifact.get("digest")) is str and artifact["digest"] == pins.archive_sha256,
             "artifact metadata digest mismatch")
    run = artifact.get("workflow_run")
    _require(type(run) is dict, "artifact metadata workflow link is missing")
    _require(type(run.get("id")) is int and run["id"] == pins.run_id,
             "artifact metadata run mismatch")
    _require(type(run.get("repository_id")) is int and run["repository_id"] == REPOSITORY_ID,
             "artifact metadata repository mismatch")
    _require(type(run.get("head_repository_id")) is int
             and run["head_repository_id"] == REPOSITORY_ID,
             "artifact metadata repository mismatch")
    _require(type(run.get("head_branch")) is str and run["head_branch"] == "main",
             "artifact metadata branch mismatch")
    _require(type(run.get("head_sha")) is str and run["head_sha"] == pins.workflow_sha,
             "artifact metadata controller mismatch")
    return size


def _validate_archive(raw_archive, pins, archive_bytes):
    _require(type(raw_archive) is bytes, "expected bounded Linux build archive bytes")
    _require(0 < len(raw_archive) <= MAX_ARCHIVE_BYTES,
             "Linux build archive exceeds the size bound")
    _require(len(raw_archive) == archive_bytes, "Linux build archive size mismatch")
    _require("sha256:" + sha256(raw_archive).hexdigest() == pins.archive_sha256,
             "Linux build archive digest mismatch")


def _validate_inventory_bytes(raw, pins):
    _require(type(raw) is bytes, "expected bounded Linux build inventory bytes")
    _require(0 < len(raw) <= MAX_INVENTORY_BYTES,
             "Linux build inventory exceeds the size bound")
    _require(len(raw) == pins.inventory_bytes,
             "Linux build inventory size mismatch")
    _require("sha256:" + sha256(raw).hexdigest() == pins.inventory_sha256,
             "Linux build inventory digest mismatch")


def _inspect_zip(raw_archive, pins, by_name, inventory_size):
    try:
        with ZipFile(BytesIO(raw_archive)) as archive:
            entries = archive.infolist()
    except (BadZipFile, EOFError, NotImplementedError, OSError, RuntimeError,
            ValueError, UnicodeError):
        raise LinuxBuildPayloadError("invalid Linux build archive") from None
    _require(len(entries) == len(MEMBERS)
             and {entry.filename for entry in entries} == set(MEMBERS),
             "Linux build archive member set mismatch")
    inventory = [entry for entry in entries if entry.filename == "inventory.json"]
    _require(len(inventory) == 1 and inventory[0].file_size == inventory_size,
             "Linux build inventory size mismatch")

    expected = {name: (by_name[name].sha256, by_name[name].bytes) for name in BINARIES}
    expected["inventory.json"] = (pins.inventory_sha256, inventory_size)
    try:
        check_zip_members(BytesIO(raw_archive), expected)
    except Blocked as error:
        raise LinuxBuildPayloadError(f"Linux build archive check failed: {error}") from None
    except (BadZipFile, EOFError, NotImplementedError, OSError, RuntimeError,
            ValueError, zlib.error, UnicodeError):
        raise LinuxBuildPayloadError("invalid Linux build archive") from None


def _unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate field")
    return result


def _constant(_):
    raise ValueError("non-JSON constant")


def _parse_inventory(raw):
    try:
        document = json.loads(
            raw.decode("utf-8"), object_pairs_hook=_unique, parse_constant=_constant,
        )
    except (UnicodeDecodeError, ValueError, RecursionError):
        raise LinuxBuildPayloadError("invalid Linux build inventory JSON") from None
    _require(type(document) is dict, "invalid Linux build inventory JSON")
    return document


def _validated_expectation(purpose, lane):
    _require(type(purpose) is str and purpose in PURPOSES,
             "invalid expected payload purpose")
    if purpose == "release":
        _require(lane is None, "invalid expected payload lane")
    else:
        _require(type(lane) is str and lane in REHEARSAL_LANES,
                 "invalid expected payload lane")
    return purpose, lane


def _validate_run(run, pins, *, expected_purpose, expected_lane):
    _require(_fields(run, {"repository_id", "actor_id", "run_id", "run_attempt",
                           "workflow_ref", "workflow_sha", "purpose", "lane"}),
             "invalid Linux build inventory run")
    _require(type(run["repository_id"]) is int and run["repository_id"] == REPOSITORY_ID,
             "inventory run repository mismatch")
    _require(type(run["actor_id"]) is int and run["actor_id"] == ACTOR_ID,
             "inventory run actor mismatch")
    _require(type(run["run_id"]) is int and run["run_id"] == pins.run_id,
             "inventory run mismatch")
    _require(type(run["run_attempt"]) is int and run["run_attempt"] == pins.run_attempt,
             "inventory run/attempt mismatch")
    _require(type(run["workflow_ref"]) is str and run["workflow_ref"] == WORKFLOW_REF,
             "inventory workflow reference mismatch")
    _require(type(run["workflow_sha"]) is str and run["workflow_sha"] == pins.workflow_sha,
             "inventory controller mismatch")
    _require(type(run["purpose"]) is str and run["purpose"] == expected_purpose,
             "inventory run purpose mismatch")
    if expected_purpose == "release":
        _require(run["lane"] is None, "inventory run lane mismatch")
    else:
        _require(type(run["lane"]) is str and run["lane"] == expected_lane,
                 "inventory run lane mismatch")


def _validate_candidate(candidate, pins):
    _require(_fields(candidate, {"ref", "commit", "tree", "lock_sha256"}),
             "invalid Linux build inventory candidate")
    ref = candidate["ref"]
    _require(_matches(REF, ref) and ".." not in ref and "//" not in ref
             and not ref.endswith(("/", ".", ".lock")), "invalid inventory candidate ref")
    _require(type(candidate["commit"]) is str and candidate["commit"] == pins.source_revision,
             "inventory candidate revision mismatch")
    _require(type(candidate["tree"]) is str and candidate["tree"] == pins.source_tree,
             "inventory candidate tree mismatch")
    _require(_matches_hex(candidate["lock_sha256"])
             and "sha256:" + candidate["lock_sha256"] == pins.lock_sha256,
             "inventory candidate lock mismatch")


def _validate_platform_record(record, pins):
    # Persistence-only producer provenance. Check its shape and that it records
    # the independently pinned Engine revision; this is deliberately not an
    # eligibility, rights, package-acceptance or publication check.
    _require(_fields(record, {"commit", "repository", "run_id", "run_attempt",
                              "artifact_id", "record_sha256"}),
             "invalid producer Platform record fields")
    _require(_matches(COMMIT, record["commit"])
             and record["commit"] == pins.engine_revision,
             "producer Platform record Engine mismatch")
    _require(type(record["repository"]) is str and record["repository"] == PLATFORM,
             "invalid producer Platform record repository")
    _require(_number(record["run_id"]) and _number(record["run_attempt"])
             and _number(record["artifact_id"]), "invalid producer Platform record IDs")
    _require(_matches_hex(record["record_sha256"]),
             "invalid producer Platform record digest")


def _validate_build(build, pins):
    _require(_fields(build, {"runner", "toolchain", "apt_packages", "profile", "features",
                             "engine_source", "cargo_metadata_sha256", "release", "cache"}),
             "invalid Linux build inventory build")
    _require(type(build["cache"]) is str and build["cache"] == "none",
             "inventory build used a compiler cache; a release payload is built cold")
    try:
        _POLICY.validate_release_evidence(build["release"], commit=pins.source_revision)
    except _POLICY.PolicyError as error:
        raise LinuxBuildPayloadError(f"inventory release evidence: {error}") from None
    _require(type(build["profile"]) is str and build["profile"] == "release"
             and type(build["features"]) is str and build["features"] == "default",
             "inventory build is not the fixed release profile")
    runner = build["runner"]
    _require(type(runner) is dict, "invalid inventory runner")
    for key, value in (("label", "ubuntu-22.04"), ("environment", "github-hosted"),
                       ("arch", "x86_64")):
        _require(type(runner.get(key)) is str and runner[key] == value,
                 "inventory runner mismatch")
    toolchain = build["toolchain"]
    _require(_fields(toolchain, {"rustc", "cargo", "target"}), "invalid inventory toolchain")
    _require(type(toolchain["rustc"]) is str and bool(toolchain["rustc"])
             and type(toolchain["cargo"]) is str and bool(toolchain["cargo"]),
             "invalid inventory toolchain")
    _require(type(toolchain["target"]) is str and toolchain["target"] == TARGET,
             "inventory target is not the fixed release target")
    _require(type(build["apt_packages"]) is dict and bool(build["apt_packages"]),
             "invalid inventory packages")
    _require(_matches_hex(build["cargo_metadata_sha256"]),
             "invalid inventory Cargo metadata digest")
    engine = (ENGINE_SOURCE.fullmatch(build["engine_source"])
              if type(build["engine_source"]) is str else None)
    # The inventory cannot select the Engine; its canonical source must name the
    # revision independently pinned for this run. This is not a Platform
    # eligibility decision and does not make the producer record authoritative.
    _require(engine is not None and engine.group(1) == pins.engine_revision,
             "inventory Engine source is not the pinned Platform revision")


def _validate_binaries(binaries, by_name):
    _require(_fields(binaries, BINARIES), "invalid inventory binary set")
    for name in BINARIES:
        row = binaries[name]
        _require(_fields(row, {"sha256", "bytes", "version", "interpreter", "loader"}),
                 f"invalid inventory binary {name}")
        _require(_matches_hex(row["sha256"])
                 and "sha256:" + row["sha256"] == by_name[name].sha256,
                 "inventory binary digest mismatch")
        _require(type(row["bytes"]) is int and row["bytes"] == by_name[name].bytes,
                 "inventory binary size mismatch")
        _require(type(row["version"]) is str
                 and row["version"] == f"{name} {PRODUCT_VERSION}",
                 "inventory binary version mismatch")
        _require(type(row["interpreter"]) is str and row["interpreter"] == INTERPRETER,
                 "inventory binary interpreter mismatch")
        _require(type(row["loader"]) is list and bool(row["loader"])
                 and all(type(line) is str and bool(line) for line in row["loader"]),
                 "invalid inventory binary loader")


def _validate_tests(tests):
    _require(type(tests) is list and len(tests) == len(CLI_VOLUMES),
             "invalid inventory test set")
    seen = set()
    for row in tests:
        _require(_fields(row, {"id", "status", "volumes_mm3", "sha256"}),
                 "invalid inventory test")
        test_id = row["id"]
        _require(type(test_id) is str and test_id in CLI_VOLUMES and test_id not in seen,
                 "invalid inventory test ID")
        _require(type(row["status"]) is str and row["status"] == "passed",
                 "inventory test did not pass")
        _require(type(row["volumes_mm3"]) is list
                 and len(row["volumes_mm3"]) == len(CLI_VOLUMES[test_id])
                 and all(type(value) in (int, float) for value in row["volumes_mm3"]),
                 "invalid inventory test volumes")
        _require(_matches_hex(row["sha256"]), "invalid inventory test digest")
        seen.add(test_id)
    _require(seen == set(CLI_VOLUMES), "invalid inventory test set")


def _validate_artifact_document(artifact):
    _require(_fields(artifact, {"name", "members"}),
             "invalid Linux build inventory artifact")
    _require(type(artifact["name"]) is str and artifact["name"] == ARTIFACT_NAME,
             "inventory artifact name mismatch")
    _require(type(artifact["members"]) is list and tuple(artifact["members"]) == MEMBERS,
             "inventory artifact members mismatch")


def _validate_inventory(document, pins, by_name, *, expected_purpose, expected_lane):
    _require(_fields(document, INVENTORY_FIELDS), "invalid Linux build inventory fields")
    _require(type(document["schema"]) is str and document["schema"] == SCHEMA,
             "wrong Linux build inventory schema")
    _validate_run(document["run"], pins, expected_purpose=expected_purpose,
                  expected_lane=expected_lane)
    _validate_candidate(document["candidate"], pins)
    _validate_platform_record(document["qualification"], pins)
    _validate_build(document["build"], pins)
    _validate_binaries(document["binaries"], by_name)
    _validate_tests(document["tests"])
    _validate_artifact_document(document["artifact"])


def verify_linux_build_payload(*, artifact, producer, raw_archive, inventory_raw, pins,
                               expected_name=ARTIFACT_NAME, expected_purpose="release",
                               expected_lane=None):
    """Return small verified payload facts or raise on refusal.

    The caller must authenticate ``artifact`` and ``producer``, supply the exact
    ``inventory_raw`` bytes from that artifact, and supply independently
    approved ``pins``. ``expected_purpose`` and ``expected_lane`` are the
    admitted caller's purpose and rehearsal lane; the inventory run record must
    be the one the protected producer wrote for exactly that admission. The
    returned mapping contains no Platform eligibility, release rights, package
    acceptance or publication authorization and no archive bytes.
    """
    expected_purpose, expected_lane = _validated_expectation(
        expected_purpose, expected_lane)
    by_name = _validated_binaries(pins)
    _validate_receipt(producer, pins)
    archive_bytes = _validate_artifact(artifact, pins, expected_name)
    _validate_inventory_bytes(inventory_raw, pins)
    _validate_archive(raw_archive, pins, archive_bytes)
    _inspect_zip(raw_archive, pins, by_name, pins.inventory_bytes)
    document = _parse_inventory(inventory_raw)
    _validate_inventory(document, pins, by_name,
                        expected_purpose=expected_purpose,
                        expected_lane=expected_lane)
    return {
        "schemaVersion": 1,
        "kind": PAYLOAD_KIND,
        "repositoryId": REPOSITORY_ID,
        "runId": pins.run_id,
        "runAttempt": pins.run_attempt,
        "workflowSha": pins.workflow_sha,
        "engineRevision": pins.engine_revision,
        "artifactId": pins.artifact_id,
        "artifactName": ARTIFACT_NAME,
        "archiveSha256": pins.archive_sha256,
        "archiveBytes": archive_bytes,
        "inventorySha256": pins.inventory_sha256,
        "inventoryBytes": pins.inventory_bytes,
        "sourceRevision": pins.source_revision,
        "sourceTree": pins.source_tree,
        "lockSha256": pins.lock_sha256,
        "target": TARGET,
        "binaries": {
            name: {"sha256": by_name[name].sha256, "bytes": by_name[name].bytes}
            for name in BINARIES
        },
    }


DESKTOP_PROGRAM = "intcad"


def _require_bounded_archive(raw_archive, pins):
    _require(type(raw_archive) is bytes and 0 < len(raw_archive) <= MAX_ARCHIVE_BYTES,
             "expected bounded Linux build archive bytes")
    _require("sha256:" + sha256(raw_archive).hexdigest() == pins.archive_sha256,
             "Linux build archive digest mismatch")


def _pinned_program(raw_archive, name, pin, label):
    try:
        with ZipFile(BytesIO(raw_archive)) as archive:
            with archive.open(name) as member:
                program = member.read(pin.bytes + 1)
    except (BadZipFile, EOFError, KeyError, NotImplementedError, OSError, RuntimeError,
            ValueError, zlib.error, UnicodeError):
        raise LinuxBuildPayloadError("invalid Linux build archive") from None
    _require(len(program) == pin.bytes and "sha256:" + sha256(program).hexdigest() == pin.sha256,
             f"{label} digest mismatch")
    return program


def _require_elf_x86_64_executable(raw, name):
    _require(type(raw) is bytes and len(raw) >= 64 and bytes(raw[:4]) == b"\x7fELF",
             f"{name} is not an ELF image")
    _require(raw[4] == 2 and raw[5] == 1,
             f"{name} is not an ELF64 little-endian image")
    _require(raw[6] == 1, f"{name} has an invalid ELF version")
    (e_type, e_machine, e_version, e_entry, e_phoff, _e_shoff, _e_flags,
     e_ehsize, e_phentsize, e_phnum, _e_shentsize, _e_shnum,
     _e_shstrndx) = struct.unpack_from("<HHIQQQIHHHHHH", raw, 16)
    _require(e_type in (2, 3), f"{name} is not an executable ELF image")
    _require(e_machine == 62, f"{name} is not an x86_64 ELF image")
    _require(e_version == 1, f"{name} has an invalid ELF version")
    _require(e_entry != 0, f"{name} has no ELF entry point")
    _require(e_ehsize == 64, f"{name} has an invalid ELF header size")
    _require(e_phentsize == 56 and e_phnum > 0,
             f"{name} has no valid ELF program headers")
    end = e_phoff + e_phnum * e_phentsize
    _require(e_phoff >= 64 and end <= len(raw),
             f"{name} has truncated ELF program headers")
    executable_loads = []
    for index in range(e_phnum):
        p_type, p_flags, p_offset, p_vaddr, _paddr, p_filesz, p_memsz, _align = \
            struct.unpack_from("<IIQQQQQQ", raw, e_phoff + index * e_phentsize)
        if p_type != 1:
            continue
        _require(p_memsz >= p_filesz and p_offset <= len(raw)
                 and p_filesz <= len(raw) - p_offset,
                 f"{name} has a truncated ELF load segment")
        if (p_flags & 1) and p_filesz > 0:
            executable_loads.append((p_vaddr, p_filesz))
    _require(bool(executable_loads),
             f"{name} has no executable ELF program segment")
    _require(any(address <= e_entry < address + filesz
                 for address, filesz in executable_loads),
             f"{name} has an ELF entry point outside its executable load segment")


def verify_linux_binary_formats(*, raw_archive, pins):
    """Require both pinned Linux programs to be x86_64 ELF executables."""
    by_name = _validated_binaries(pins)
    _require_bounded_archive(raw_archive, pins)
    for name in BINARIES:
        program = _pinned_program(
            raw_archive, name, by_name[name], f"Linux {name} program")
        _require_elf_x86_64_executable(program, name)


def verify_linux_build_info(*, raw_archive, pins, expected):
    """Require the pinned ``intcad`` member to carry exactly the ``expected`` record.

    ``raw_archive`` is the archive ``verify_linux_build_payload`` admitted with
    the same ``pins``; ``expected`` is a ``build_info_record.Expected`` built
    from control data. Returns the per-slice record facts, or raises.
    """
    by_name = _validated_binaries(pins)
    _require(type(expected) is build_info_record.Expected, "invalid build-info expectation")
    _require(expected.commit == pins.source_revision,
             "build-info expectation names another candidate than the pins")
    _require_bounded_archive(raw_archive, pins)
    program = _pinned_program(
        raw_archive, DESKTOP_PROGRAM, by_name[DESKTOP_PROGRAM],
        "Linux desktop program",
    )
    try:
        return build_info_record.check(program, "elf", expected)
    except build_info_record.BuildInfoError as error:
        raise LinuxBuildPayloadError(f"Linux desktop program build-info: {error}") from None
