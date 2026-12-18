"""Control-only release staging: verify the exact 15 release files.

The job runs after every packaging lane, the Linux tar smoke, the Flatpak
inputs (including the Git corresponding-source archive) and the release
admission succeeded, on the protected release caller's first attempt while the
versioned packaging switch is enabled. It is control code only: no candidate
program is executed.

The step downloads each package, the AppImage ``.zsync`` and
``intcad-git-source`` by the exact upstream artifact ID and outer digest
through the bounded GitHub reader. Every outer upload is measured as a streamed
ZIP, its exact package member must match the lane's read-back size and SHA-256,
and the eight package names and formats are checked through
``client_release_contract.check_inventory``. The staged AppImage is re-read for
its ELF ``.upd_info`` section, its actual length and SHA-1 re-verify the
``.zsync`` against the admitted ``SOURCE_DATE_EPOCH``. The Git archive's member
name, size and SHA-256 must equal the tool lock's ``git-source`` entry.

Five byte-copy aliases, the two identical checksum lists and the release notes
read as a Git blob of the admitted commit are written to the private publish
directory; ``manifest.json`` is canonical JSON naming every staged release file
with its role and source artifact identity. The single upload artifact
``intcad-release-manifest`` carries only ``manifest.json``, both checksum lists
and the notes; package bytes are never re-uploaded. No signing or publication
occurs here.
"""

import hashlib
import json
import math
import os
from pathlib import Path
import re
import stat
import sys
import tempfile
from zipfile import BadZipFile, ZipFile

SCRIPTS = Path(__file__).resolve().parent.parent / "scripts"
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import build_info_record  # noqa: E402
import client_release_contract as contract_module  # noqa: E402
import control_git  # noqa: E402
import flatpak_git  # noqa: E402
import linux_appimage_producer as appimage_producer  # noqa: E402
import linux_appimage_zsync as appimage_zsync  # noqa: E402
import linux_build_payload as payload  # noqa: E402
import linux_tar_smoke_host as smoke_host  # noqa: E402
import linux_tarball_workflow as intake  # noqa: E402
import package_inputs  # noqa: E402
import package_inputs_workflow as inputs_flow  # noqa: E402
import package_tools  # noqa: E402
import release_rehearsal as rehearsal  # noqa: E402


Refused = intake.Refused
_require = intake._require
SHA = intake.SHA
COMMIT = intake.COMMIT
POSITIVE = intake.POSITIVE

TOKEN_ENV = "INTCAD_RELEASE_STAGE_TOKEN"
REFUSED_MESSAGE = "Release staging refused."
FAILED_MESSAGE = "Release staging failed: unexpected control error."
PASS_MESSAGE = (
    "PASS: exact release files staged, verified and measured; "
    "no signing or publication.")

CALLER_WORKFLOW_REF = (
    f"{payload.REPOSITORY}/.github/workflows/"
    "desktop-release.yml@refs/heads/main")
CONTROL_ENV = "INTCAD_RELEASE_STAGE_CONTROL"
REPOSITORY_ENV = "INTCAD_RELEASE_STAGE_REPOSITORY"
POLICY_ENV = "INTCAD_RELEASE_STAGE_POLICY_ENABLED"
CONTRACT_RELATIVE = ".github/release-drafts/client_release_formats.v1.json"
TOOL_LOCK_RELATIVE = ".github/release-drafts/package_tools.lock.json"
SMOKE_CONTROL_RELATIVE = ".github/release-drafts/linux_tar_smoke_control.json"
SMOKE_ARTIFACT_NAME = "intcad-linux-tar-smoke"

WORK_NAME = "intcad-release-stage"
DOWNLOAD_NAME = "downloads"
PUBLISH_NAME = "publish"
MANIFEST_NAME = "manifest.json"
MANIFEST_KIND = "intcad-client-release-manifest"
REHEARSAL_MANIFEST_KIND = "intcad-client-release-rehearsal-manifest"
MANIFEST_SCHEMA_VERSION = 1
SUMS_NAME = "SHA256SUMS"
SUMS_TXT_NAME = "SHA256SUMS.txt"
NOTES_DIRECTORY = "docs"
TAR_HANDOFF_NAME = "tar-handoff.json"
ROLES = ("package", "alias", "zsync", "source")

MAX_NOTES_BYTES = 64 * 1024
MAX_MANIFEST_BYTES = 256 * 1024
MAX_SUMS_BYTES = 64 * 1024
MAX_SMOKE_EVIDENCE_BYTES = 64 * 1024
MAX_SMOKE_ARCHIVE_BYTES = MAX_SMOKE_EVIDENCE_BYTES + 1024 * 1024
MAX_TAR_HANDOFF_BYTES = 16 * 1024
MAX_PACKAGE_BYTES = payload.MAX_ARCHIVE_BYTES
MAX_OVERHEAD = 64 * 1024 * 1024
MAX_OUTER_ARCHIVE_BYTES = MAX_PACKAGE_BYTES + MAX_OVERHEAD
MAX_CONTRACT_BYTES = 64 * 1024

VERSION = re.compile(
    r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"
    r"(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?")
PLAIN_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+-]{0,254}")
_CHECKSUM_LINE = re.compile(
    r"([0-9a-f]{64})  ([A-Za-z0-9][A-Za-z0-9._+-]{0,254})")
# An @ mention is an @ at a word start (start of text or after a non-word
# character), followed by a GitHub login character (ASCII letter, digit or
# hyphen). An email address such as user@example.com is not a mention.
_MENTION = re.compile(r"(?<![A-Za-z0-9_])@[A-Za-z0-9-]")
_REPOSITORY_NAME = "intgral-ai/intcad-client"

# The exact eight package lanes and their upstream job output prefixes.
PACKAGE_LANES = (
    {
        "prefix": "LINUX_TAR_INPUT", "key": "tar", "format": "tar.gz",
        "artifact": "intcad-client-linux-tarball-x86_64", "tar": True,
    },
    {
        "prefix": "LINUX_DEB", "key": "deb", "format": "deb",
        "artifact": "intcad-client-linux-deb-x86_64", "tar": False,
    },
    {
        "prefix": "LINUX_RPM", "key": "rpm", "format": "rpm",
        "artifact": "intcad-client-linux-rpm-x86_64", "tar": False,
    },
    {
        "prefix": "LINUX_APPIMAGE", "key": "appimage",
        "format": "appimage",
        "artifact": "intcad-client-linux-appimage-x86_64", "tar": False,
    },
    {
        "prefix": "LINUX_ARCH", "key": "arch", "format": "arch",
        "artifact": "intcad-private-arch", "tar": False,
    },
    {
        "prefix": "LINUX_FLATPAK", "key": "flatpak", "format": "flatpak",
        "artifact": "intcad-private-flatpak", "tar": False,
    },
    {
        "prefix": "WINDOWS_MSI", "key": "msi", "format": "msi",
        "artifact": "intcad-private-msi", "tar": False,
    },
    {
        "prefix": "MACOS_DMG", "key": "dmg", "format": "dmg",
        "artifact": "intcad-private-dmg", "tar": False,
    },
)

CANONICAL_ALIASES = {
    "intcad-linux-x86_64.AppImage": "appimage",
    "intcad-linux-x86_64.deb": "deb",
    "intcad-linux-x86_64.rpm": "rpm",
    "intcad-linux-x86_64.flatpak": "flatpak",
    "intcad-windows-x64.msi": "msi",
}
ALIASES = (
    ("intcad-linux-x86_64.AppImage", "appimage"),
    ("intcad-linux-x86_64.deb", "deb"),
    ("intcad-linux-x86_64.rpm", "rpm"),
    ("intcad-linux-x86_64.flatpak", "flatpak"),
    ("intcad-windows-x64.msi", "msi"),
)


def sha256_bytes(raw):
    _require(type(raw) is bytes, "invalid bytes for digest")
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def _env_text(environ, name, pattern=None):
    value = environ.get(name)
    _require(type(value) is str and bool(value), f"missing {name}")
    if pattern is not None:
        _require(intake._matches(pattern, value), f"invalid {name}")
    return value


def _env_number(environ, name):
    return int(_env_text(environ, name, POSITIVE))


def _prepare_environment(environ, token=None):
    """Copy the step environment and remove the token before any child."""
    source = os.environ if environ is None else environ
    env = dict(source)
    value = env.pop(TOKEN_ENV, None)
    if token is not None:
        value = token
    if value is None and environ is not None and environ is not os.environ:
        value = os.environ.get(TOKEN_ENV)
    if environ is not None and environ is not os.environ:
        environ.pop(TOKEN_ENV, None)
    os.environ.pop(TOKEN_ENV, None)
    return env, value


def _trusted_context(environ):
    run_id = _env_number(environ, "GITHUB_RUN_ID")
    attempt = _env_number(environ, "GITHUB_RUN_ATTEMPT")
    workflow_sha = _env_text(environ, "GITHUB_WORKFLOW_SHA", COMMIT)
    _require(attempt == 1, "release staging requires the first attempt")
    caller_ref = environ.get("GITHUB_WORKFLOW_REF")
    _require(caller_ref in (CALLER_WORKFLOW_REF, rehearsal.REHEARSAL_CALLER_REF),
             "release staging requires the protected release caller")
    try:
        caller = rehearsal.purpose_from_environ(environ)
    except ValueError as error:
        raise Refused(str(error)) from None
    if caller["purpose"] == "rehearsal":
        _require(caller["lane"] == "linux",
                 "release staging rehearsal requires the linux lane")
    _require(environ.get("GITHUB_EVENT_NAME") in (
        "workflow_dispatch", "workflow_call"),
        "release staging requires a protected dispatch or call")
    _require(environ.get("GITHUB_REPOSITORY") == payload.REPOSITORY
             and _env_number(environ, "GITHUB_REPOSITORY_ID")
             == payload.REPOSITORY_ID,
             "wrong release staging repository")
    _require(environ.get("GITHUB_REF") == "refs/heads/main"
             and environ.get("GITHUB_REF_PROTECTED") == "true",
             "release staging requires protected main")
    _require(_env_number(environ, "GITHUB_ACTOR_ID") == payload.ACTOR_ID,
             "wrong release staging actor")
    _require(environ.get(POLICY_ENV) == "true",
             "the versioned packaging policy is not enabled")
    return {
        "run_id": run_id, "attempt": attempt,
        "workflow_sha": workflow_sha,
        "purpose": caller["purpose"], "lane": caller["lane"],
    }


def _new_directory(path):
    try:
        path.mkdir(mode=0o700)
    except FileExistsError:
        raise Refused(f"release stage directory already exists: {path.name}") from None
    except OSError:
        raise Refused("release stage directory cannot be created") from None
    path.chmod(0o700)
    return path


def _work_root(environ, *, create=True):
    runner_temp = inputs_flow._path_env(
        environ, "RUNNER_TEMP", "runner temporary")
    root = runner_temp / WORK_NAME
    _require(not root.is_symlink(), "release stage work directory is a link")
    if create:
        try:
            root.mkdir(mode=0o700)
        except FileExistsError:
            raise Refused("release stage work directory already exists") from None
        except OSError:
            raise Refused("release stage work directory cannot be created") from None
        root.chmod(0o700)
    else:
        _require(root.is_dir() and not root.is_symlink(),
                 "release stage work directory is missing")
        info = root.lstat()
        _require(stat.S_ISDIR(info.st_mode)
                 and not (stat.S_IMODE(info.st_mode) & 0o077),
                 "release stage work directory is not private")
    return root


def _load_control(control, workflow_sha):
    _require(isinstance(control, Path) and control.is_absolute()
             and control.is_dir() and not control.is_symlink(),
             "control checkout is missing")
    try:
        contract_raw = control_git.control_blob(
            control, workflow_sha, CONTRACT_RELATIVE, MAX_CONTRACT_BYTES)
    except control_git.ControlFileError as error:
        raise Refused(str(error)) from None
    try:
        contract = contract_module.load_contract(contract_raw)
    except contract_module.ReleaseContractError as error:
        raise Refused(str(error)) from None
    lock_path = control / TOOL_LOCK_RELATIVE
    try:
        tools_lock = package_tools.load_tool_lock(
            lock_path, control=control, workflow_sha=workflow_sha,
            relative=TOOL_LOCK_RELATIVE)
    except control_git.ControlFileError as error:
        raise Refused(str(error)) from None
    try:
        smoke_control_raw = control_git.control_blob(
            control, workflow_sha, SMOKE_CONTROL_RELATIVE,
            MAX_CONTRACT_BYTES)
    except control_git.ControlFileError as error:
        raise Refused(str(error)) from None
    smoke_control = intake._smoke_control_document(smoke_control_raw)
    smoke_expectation = {
        "digest": sha256_bytes(smoke_control_raw),
        "protocol": smoke_control["runnerProtocol"],
        "path": smoke_control["runner"]["path"],
        "sha256": smoke_control["runner"]["sha256"],
    }
    return contract, tools_lock, smoke_expectation


def _collect_admission(environ, context):
    _require(environ.get("ADMISSION_APPROVED") == "true",
             "release admission is not approved")
    binding = _env_text(environ, "ADMISSION_BINDING_SHA256", SHA)
    qualification = _env_text(
        environ, "ADMISSION_QUALIFICATION_SHA256", SHA)
    source_revision = _env_text(
        environ, "ADMISSION_SOURCE_REVISION", COMMIT)
    source_tree = _env_text(environ, "ADMISSION_SOURCE_TREE", COMMIT)
    lock_sha256 = _env_text(environ, "ADMISSION_LOCK_SHA256", SHA)
    version = _env_text(environ, "ADMISSION_VERSION", VERSION)
    epoch = _env_number(environ, "ADMISSION_SOURCE_DATE_EPOCH")
    _require(0 < epoch <= build_info_record.LAST_FOUR_DIGIT_YEAR,
             "invalid ADMISSION_SOURCE_DATE_EPOCH")
    workflow_sha = _env_text(environ, "ADMISSION_WORKFLOW_SHA", COMMIT)
    run_id = _env_number(environ, "ADMISSION_RUN_ID")
    attempt = _env_number(environ, "ADMISSION_RUN_ATTEMPT")
    admit_source = _env_text(environ, "ADMIT_SOURCE_COMMIT", COMMIT)
    _require(workflow_sha == context["workflow_sha"]
             and run_id == context["run_id"] and attempt == 1,
             "release admission outputs name another run")
    _require(admit_source == source_revision,
             "release admission source differs from the admitted commit")
    return {
        "binding": binding,
        "qualification": qualification,
        "source_revision": source_revision,
        "source_tree": source_tree,
        "lock_sha256": lock_sha256,
        "version": version,
        "epoch": epoch,
        "workflow_sha": workflow_sha,
        "run_id": run_id,
    }


def _load_pins(environ, context, tools_lock, admission):
    raw = environ.get("INPUTS_FLATPAK_PINS")
    _require(type(raw) is str and bool(raw),
             "missing INPUTS_FLATPAK_PINS")
    pins, pins_raw, pins_sha = inputs_flow.parse_input_pins(
        raw, "flatpak", context, tools_lock)
    _require(pins["bindingSha256"] == admission["binding"],
             "Flatpak inputs pins binding differs from the release admission")
    _require(pins["version"] == admission["version"],
             "Flatpak inputs pins version differs from the release admission")
    _require(pins["source"] == {
        "revision": admission["source_revision"],
        "tree": admission["source_tree"],
        "lockSha256": admission["lock_sha256"],
    }, "Flatpak inputs pins source differs from the release admission")
    _require(pins["sourceDateEpoch"] == str(admission["epoch"]),
             "Flatpak inputs pins epoch differs from the release admission")
    _require(pins["toolLockSha256"] == tools_lock.sha256,
             "Flatpak inputs pins tool lock differs from the control tool lock")
    git_source = pins["gitSource"]
    tool = tools_lock.tool(flatpak_git.SOURCE_TOOL)
    _require(tool.name == flatpak_git.SOURCE_TOOL
             and tool.version == flatpak_git.GIT_VERSION
             and tool.version == "2.56.1"
             and git_source["tool"] == tool.name
             and git_source["version"] == tool.version
             and git_source["member"] == "git-2.56.1.tar.xz"
             and git_source["member"] == f"{flatpak_git.SOURCE_ROOT}.tar.xz"
             and git_source["memberSha256"] == tool.sha256
             and git_source["bytes"] == tool.bytes,
             "Git source pin differs from the control tool lock")
    _require(git_source["upload"]["artifactName"] == "intcad-git-source",
             "Git source upload artifact name is invalid")
    return pins, tool, pins_sha


def _selected_specs(purpose):
    if purpose == "release":
        return PACKAGE_LANES
    return tuple(spec for spec in PACKAGE_LANES
                 if spec["prefix"].startswith("LINUX_"))


def _collect_lanes(environ, admission, contract, purpose="release"):
    try:
        rehearsal.validate_purpose(purpose)
    except ValueError as error:
        raise Refused(str(error)) from None
    rows = {row.format: row for row in contract.rows}
    expected_formats = {spec["format"] for spec in PACKAGE_LANES}
    _require(len(contract.rows) == 8 and set(rows) == expected_formats,
             "release contract formats differ from the eight package lanes")
    lanes = {}
    for spec in _selected_specs(purpose):
        prefix = spec["prefix"]
        format_name = spec["format"]
        _require(environ.get(f"{prefix}_VERIFIED") == "true",
                 f"{prefix} package is not verified")
        binding = _env_text(environ, f"{prefix}_BINDING_SHA256", SHA)
        _require(binding == admission["binding"],
                 f"{prefix} binding differs from the release admission")
        artifact_id = _env_number(environ, f"{prefix}_ARTIFACT_ID")
        archive_sha = _env_text(
            environ, f"{prefix}_ARCHIVE_SHA256", SHA)
        row = rows[format_name]
        name = row.asset.replace("{version}", admission["version"])
        lane = {
            "spec": spec,
            "row": row,
            "name": name,
            "artifact_name": spec["artifact"],
            "artifact_id": artifact_id,
            "archive_sha256": archive_sha,
            "tar": spec["tar"],
        }
        if spec["tar"]:
            tarball_name = _env_text(
                environ, f"{prefix}_TARBALL_NAME", intake.TARBALL_NAME)
            _require(tarball_name == name,
                     f"{prefix} tarball name differs from the release contract")
            package_sha = _env_text(
                environ, f"{prefix}_TARBALL_SHA256", SHA)
            package_bytes = _env_number(
                environ, f"{prefix}_TARBALL_BYTES")
            handoff_sha = _env_text(
                environ, f"{prefix}_HANDOFF_SHA256", SHA)
            handoff_bytes = _env_number(
                environ, f"{prefix}_HANDOFF_BYTES")
            _require(0 < handoff_bytes <= MAX_TAR_HANDOFF_BYTES,
                     f"{prefix} handoff size is out of bounds")
            lane.update({
                "sha256": package_sha,
                "bytes": package_bytes,
                "handoff_sha256": handoff_sha,
                "handoff_bytes": handoff_bytes,
            })
        else:
            lane.update({
                "sha256": _env_text(
                    environ, f"{prefix}_PACKAGE_SHA256", SHA),
                "bytes": _env_number(
                    environ, f"{prefix}_PACKAGE_BYTES"),
            })
        _require(0 < lane["bytes"] <= MAX_PACKAGE_BYTES,
                 f"{prefix} package size is out of bounds")
        if format_name == "appimage":
            zsync_name = name + ".zsync"
            lane.update({
                "zsync_name": zsync_name,
                "zsync_artifact_id": _env_number(
                    environ, f"{prefix}_ZSYNC_ARTIFACT_ID"),
                "zsync_archive_sha256": _env_text(
                    environ, f"{prefix}_ZSYNC_ARCHIVE_SHA256", SHA),
                "zsync_sha256": _env_text(
                    environ, f"{prefix}_ZSYNC_SHA256", SHA),
            })
        lanes[format_name] = lane
    _require(environ.get("LINUX_TAR_SMOKE_VERIFIED") == "true",
             "linux_tar smoke is not verified")
    return lanes


def _collect_smoke_locator(environ):
    _require(environ.get("LINUX_TAR_SMOKE_VERIFIED") == "true",
             "linux_tar smoke is not verified")
    return {
        "artifact_id": _env_number(environ, "LINUX_TAR_SMOKE_ARTIFACT_ID"),
        "archive_sha256": _env_text(
            environ, "LINUX_TAR_SMOKE_ARCHIVE_SHA256", SHA),
    }


def _verify_candidate_repository(repository, revision, tree):
    _require(isinstance(repository, Path) and repository.is_absolute()
             and repository.is_dir() and not repository.is_symlink(),
             "candidate repository is missing")
    with tempfile.TemporaryDirectory(
            prefix="intcad-release-stage-git-") as home:
        try:
            refs = control_git._git_bytes(
                repository, home, "for-each-ref", "--format=%(refname)",
                "refs/replace/")
            _require(not refs.strip(), "candidate repository uses replace objects")
            resolved = control_git._git_bytes(
                repository, home, "rev-parse", "--verify",
                f"{revision}^{{commit}}").decode("ascii", "replace").strip()
            _require(resolved == revision,
                     "admitted candidate commit is unavailable")
            actual_tree = control_git._git_bytes(
                repository, home, "rev-parse", "--verify",
                f"{revision}^{{tree}}").decode("ascii", "replace").strip()
            _require(actual_tree == tree,
                     "admitted candidate tree differs from the release admission")
        except control_git.ControlFileError as error:
            raise Refused(str(error)) from None


def _outer_limit(expected_bytes):
    return min(MAX_OUTER_ARCHIVE_BYTES, expected_bytes + MAX_OVERHEAD)


def _located_artifact(records, name, artifact_id, digest, context):
    return package_inputs._located_artifact(
        records, name, artifact_id=artifact_id, digest=digest,
        run_id=context["run_id"], workflow_sha=context["workflow_sha"],
        purpose=context.get("purpose", "release"))


def _download_checked(reader, record, name, limit, destination, context, *,
                      now, min_lifetime):
    return package_inputs._download_checked(
        reader, record, name, limit, destination, context,
        now=now, min_lifetime=min_lifetime)


def _measure_zip(archive_path, members, label):
    """Stream the exact members and require their exact sizes and digests."""
    limits = {name: size for name, (_digest, size) in members.items()}
    measured = intake._measure_zip_entries(archive_path, limits, label=label)
    _require(measured == {name: digest for name, (digest, _size)
                          in members.items()},
             f"{label} member digest mismatch")
    try:
        with ZipFile(archive_path) as archive:
            sizes = {entry.filename: entry.file_size
                     for entry in archive.infolist()}
    except (OSError, BadZipFile, RuntimeError, ValueError):
        raise Refused(f"{label} is invalid") from None
    _require(sizes == {name: size for name, (_digest, size)
                       in members.items()},
             f"{label} member size mismatch")
    return measured


def _extract_and_hash(archive_path, member, digest, size, destination, label):
    intake._extract_outer_member(
        archive_path, member, digest, size, destination)
    actual_size, actual_digest = intake._hash_path(destination)
    _require(actual_size == size and actual_digest == digest,
             f"{label} staged bytes differ")
    return destination, actual_size, actual_digest


def _measure_single_unknown_size(archive_path, member, digest, limit, label):
    measured = intake._measure_zip_entries(
        archive_path, {member: limit}, label=label)
    _require(measured == {member: digest},
             f"{label} member digest mismatch")
    try:
        with ZipFile(archive_path) as archive:
            entries = archive.infolist()
    except (OSError, BadZipFile, RuntimeError, ValueError):
        raise Refused(f"{label} is invalid") from None
    _require(len(entries) == 1 and entries[0].filename == member,
             f"{label} member set mismatch")
    size = entries[0].file_size
    _require(0 < size <= limit, f"{label} member size is out of bounds")
    return size


def _discard_download(path):
    """Remove one downloaded outer archive as soon as its bytes are used."""
    path = Path(path)
    try:
        path.unlink()
    except FileNotFoundError:
        raise Refused("release download is missing") from None
    except OSError:
        raise Refused("release download cannot be removed") from None
    _require(not os.path.lexists(path),
             "release download was not removed")


def _read_single_zip_member(archive_path, member, limit, label):
    """Stream and return the one bounded member of an outer upload."""
    _require(type(member) is str and bool(member)
             and type(limit) is int and limit > 0,
             "invalid ZIP member request")
    measured = intake._measure_zip_entries(
        archive_path, {member: limit}, label=label)
    _require(set(measured) == {member},
             f"{label} member set mismatch")
    try:
        with ZipFile(archive_path) as archive:
            entries = archive.infolist()
    except (OSError, BadZipFile, RuntimeError, ValueError):
        raise Refused(f"{label} is invalid") from None
    _require(len(entries) == 1 and entries[0].filename == member,
             f"{label} member set mismatch")
    size = entries[0].file_size
    _require(0 < size <= limit,
             f"{label} member size is out of bounds")
    raw = intake._read_zip_member(archive_path, member, limit)
    _require(len(raw) == size and sha256_bytes(raw) == measured[member],
             f"{label} member changed while reading")
    return raw


def _exact_fields(value, fields, label):
    _require(type(value) is dict and set(value) == set(fields),
             f"invalid smoke evidence {label} fields")


def _validate_smoke_evidence(raw, *, context, admission, tarball,
                             smoke_control):
    """Bind the self-attested tar smoke record to this run and tarball.

    The record is still self-attested evidence: no candidate program is
    re-run. Only its canonical schema, exact fields, strict types, PASS check
    statuses and its run, admission, control and tarball bindings are checked.
    """
    _require(type(raw) is bytes
             and 0 < len(raw) <= MAX_SMOKE_EVIDENCE_BYTES,
             "smoke evidence exceeds its size limit")
    document = intake._json(raw, "smoke evidence")
    canonical = (json.dumps(
        document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode("utf-8")
    _require(raw == canonical,
             "smoke evidence is not canonical JSON")
    _exact_fields(document, {
        "schemaVersion", "kind", "consumer", "inputVerified", "qualified",
        "lifecycle", "productAcceptance", "repositoryId", "runId",
        "runAttempt", "workflowSha", "bindingSha256", "tarball", "target",
        "controlSha256", "runner", "host", "install", "checks", "notRun",
    }, "top level")
    _require(type(document["schemaVersion"]) is int
             and document["schemaVersion"] == 1
             and type(document["kind"]) is str
             and document["kind"] == intake.SMOKE_EVIDENCE_KIND,
             "invalid smoke evidence header")
    _require(type(document["consumer"]) is str
             and document["consumer"] == "tar",
             "smoke evidence names another consumer")
    _require(document["inputVerified"] is True
             and document["qualified"] is False
             and type(document["lifecycle"]) is str
             and document["lifecycle"] == "PARTIAL"
             and type(document["productAcceptance"]) is str
             and document["productAcceptance"] == "NOT_RUN",
             "invalid smoke evidence result")
    _require(type(document["repositoryId"]) is int
             and document["repositoryId"] == payload.REPOSITORY_ID,
             "smoke evidence repository mismatch")
    _require(type(document["runId"]) is int
             and document["runId"] == context["run_id"],
             "smoke evidence run mismatch")
    _require(type(document["runAttempt"]) is int
             and document["runAttempt"] == context["attempt"]
             and document["runAttempt"] == 1,
             "smoke evidence attempt mismatch")
    _require(type(document["workflowSha"]) is str
             and document["workflowSha"] == context["workflow_sha"],
             "smoke evidence workflow mismatch")
    _require(type(document["bindingSha256"]) is str
             and document["bindingSha256"] == admission["binding"],
             "smoke evidence binding mismatch")
    evidence_tarball = document["tarball"]
    _exact_fields(evidence_tarball, {"name", "sha256", "bytes"},
                  "tarball")
    _require(type(evidence_tarball["name"]) is str
             and type(evidence_tarball["sha256"]) is str
             and type(evidence_tarball["bytes"]) is int
             and evidence_tarball["name"] == tarball["name"]
             and evidence_tarball["sha256"] == tarball["sha256"]
             and evidence_tarball["bytes"] == tarball["size"],
             "smoke evidence tarball differs from the staged tarball")
    _require(type(document["target"]) is str
             and document["target"] == payload.TARGET,
             "smoke evidence target mismatch")
    _require(type(document["controlSha256"]) is str
             and document["controlSha256"] == smoke_control["digest"],
             "smoke evidence control mismatch")
    runner = document["runner"]
    _exact_fields(runner, {"protocol", "path", "sha256"}, "runner")
    _require(type(runner["protocol"]) is int
             and runner["protocol"] == smoke_control["protocol"]
             and type(runner["path"]) is str
             and runner["path"] == smoke_control["path"]
             and type(runner["sha256"]) is str
             and runner["sha256"] == smoke_control["sha256"],
             "smoke evidence runner mismatch")
    host = document["host"]
    _exact_fields(host, {
        "label", "environment", "arch", "imageOs", "imageVersion", "os",
        "kernel", "glibc", "python", "bubblewrap", "userNamespaces",
        "libraries",
    }, "host")
    _require(type(host["label"]) is str
             and host["label"] == smoke_host.LABEL
             and type(host["environment"]) is str
             and host["environment"] == "github-hosted"
             and type(host["arch"]) is str
             and host["arch"] == "x86_64"
             and type(host["imageOs"]) is str
             and host["imageOs"] == smoke_host.IMAGE_OS,
             "smoke evidence host mismatch")
    _require(type(host["imageVersion"]) is str
             and smoke_host.IMAGE_VERSION.fullmatch(
                 host["imageVersion"]) is not None,
             "smoke evidence image version mismatch")
    host_os = host["os"]
    _exact_fields(host_os, {"id", "versionId"}, "host.os")
    _require(type(host_os["id"]) is str and host_os["id"] == "ubuntu"
             and type(host_os["versionId"]) is str
             and host_os["versionId"] == "22.04",
             "smoke evidence host OS mismatch")
    _require(type(host["kernel"]) is str
             and 0 < len(host["kernel"]) <= 256
             and "\n" not in host["kernel"]
             and "\r" not in host["kernel"],
             "smoke evidence host kernel is invalid")
    _require(type(host["glibc"]) is str
             and host["glibc"] == smoke_host.GLIBC,
             "smoke evidence glibc mismatch")
    host_python = host["python"]
    _exact_fields(host_python, {"path", "sha256"}, "host.python")
    _require(type(host_python["path"]) is str
             and host_python["path"] == smoke_host.PYTHON
             and type(host_python["sha256"]) is str
             and SHA.fullmatch(host_python["sha256"]) is not None,
             "smoke evidence Python record is invalid")
    bubblewrap = host["bubblewrap"]
    _exact_fields(bubblewrap, {"path", "version", "sha256"},
                  "host.bubblewrap")
    _require(type(bubblewrap["path"]) is str
             and bubblewrap["path"] == smoke_host.BWRAP
             and type(bubblewrap["version"]) is str
             and bubblewrap["version"] == smoke_host.BWRAP_VERSION
             and type(bubblewrap["sha256"]) is str
             and bubblewrap["sha256"] == smoke_host.BWRAP_SHA256,
             "smoke evidence Bubblewrap record is invalid")
    _require(type(host["userNamespaces"]) is str
             and host["userNamespaces"] == "PASS",
             "smoke evidence user namespaces did not pass")
    libraries = host["libraries"]
    _exact_fields(libraries, smoke_host.RUNTIME_LIBRARIES,
                  "host.libraries")
    _require(all(type(version) is str and bool(version)
                 and len(version) <= 128
                 and "\n" not in version and "\r" not in version
                 for version in libraries.values()),
             "smoke evidence host library record is invalid")
    install = document["install"]
    _exact_fields(install, {
        "verified", "root", "files", "directories", "bytes",
        "inventorySha256",
    }, "install")
    expected_root = tarball["name"][:-len(".tar.gz")]
    _require(tarball["name"].endswith(".tar.gz")
             and install["verified"] is True
             and type(install["root"]) is str
             and install["root"] == expected_root
             and type(install["files"]) is int and install["files"] > 0
             and type(install["directories"]) is int
             and install["directories"] > 0
             and type(install["bytes"]) is int
             and 0 < install["bytes"] <= MAX_PACKAGE_BYTES
             and type(install["inventorySha256"]) is str
             and SHA.fullmatch(install["inventorySha256"]) is not None,
             "smoke evidence install record is invalid")
    checks = document["checks"]
    _require(type(checks) is list and len(checks) == 3,
             "smoke evidence checks are incomplete")
    desktop, cli, save_reopen = checks
    _exact_fields(desktop, {"id", "status", "value"}, "desktop check")
    _require(type(desktop["id"]) is str
             and desktop["id"] == "desktop-version"
             and type(desktop["status"]) is str
             and desktop["status"] == "PASS"
             and type(desktop["value"]) is str
             and desktop["value"] == f"intcad {admission['version']}",
             "smoke evidence desktop check did not pass")
    _exact_fields(cli, {"id", "status", "value"}, "cli check")
    _require(type(cli["id"]) is str and cli["id"] == "cli-version"
             and type(cli["status"]) is str and cli["status"] == "PASS"
             and type(cli["value"]) is str
             and cli["value"] == f"intcad-cli {admission['version']}",
             "smoke evidence CLI check did not pass")
    _exact_fields(save_reopen, {
        "id", "status", "saveVolumesMm3", "reopenVolumesMm3",
        "savedBytes", "savedSha256",
    }, "save/reopen check")
    _require(type(save_reopen["id"]) is str
             and save_reopen["id"] == "cli-save-reopen"
             and type(save_reopen["status"]) is str
             and save_reopen["status"] == "PASS",
             "smoke evidence save/reopen check did not pass")
    expected_volumes = len(
        payload.CLI_VOLUMES["cli-native-save-reopen"])
    for key in ("saveVolumesMm3", "reopenVolumesMm3"):
        values = save_reopen[key]
        _require(type(values) is list and len(values) == expected_volumes
                 and all(type(value) in (int, float)
                         and math.isfinite(value) and value > 0
                         for value in values),
                 "smoke evidence save/reopen volumes are invalid")
    _require(type(save_reopen["savedBytes"]) is int
             and save_reopen["savedBytes"] > 0
             and type(save_reopen["savedSha256"]) is str
             and SHA.fullmatch(save_reopen["savedSha256"]) is not None,
             "smoke evidence save/reopen record is invalid")
    not_run = document["notRun"]
    _require(type(not_run) is list
             and all(type(name) is str for name in not_run)
             and not_run == list(intake.SMOKE_NOT_RUN),
             "smoke evidence notRun differs from the fixed list")


def _manifest_entry(*, name, size, digest, role, artifact_name,
                    artifact_id, outer_digest, member):
    return {
        "name": name,
        "bytes": size,
        "sha256": digest,
        "role": role,
        "sourceArtifact": {
            "name": artifact_name,
            "artifactId": artifact_id,
            "outerDigest": outer_digest,
            "member": member,
        },
    }


def _alias_table():
    seen = {}
    for entry in ALIASES:
        _require(type(entry) is tuple and len(entry) == 2
                 and type(entry[0]) is str and type(entry[1]) is str,
                 "invalid alias table")
        alias, format_name = entry
        _require(PLAIN_NAME.fullmatch(alias) is not None,
                 "invalid alias name")
        _require(alias not in seen, f"duplicate alias {alias}")
        _require(format_name in {spec["format"] for spec in PACKAGE_LANES},
                 "invalid alias source format")
        seen[alias] = format_name
    _require(seen == CANONICAL_ALIASES,
             "alias table differs from the five release aliases")
    return seen


def _write_alias_copy(source, destination, expected_size, expected_sha, alias):
    _require(isinstance(source, Path) and isinstance(destination, Path),
             "invalid alias path")
    destination = Path(destination)
    _require(not os.path.lexists(destination), f"duplicate alias {alias}")
    try:
        with open(source, "rb") as reader, open(destination, "xb") as writer:
            for block in iter(lambda: reader.read(1024 * 1024), b""):
                writer.write(block)
    except FileExistsError:
        raise Refused(f"duplicate alias {alias}") from None
    except OSError:
        raise Refused(f"alias {alias} cannot be written") from None
    destination.chmod(0o600)
    size, digest = intake._hash_path(destination)
    _require(size == expected_size and digest == expected_sha,
             f"alias {alias} differs from its source package")
    return size, digest


def _verify_contract_inventory(contract, expected, observed_rows):
    document = {
        "schemaVersion": 1,
        "kind": "intcad-client-release-inventory",
        "contractSha256": expected.contract_sha256,
        "qualificationSha256": expected.qualification_sha256,
        "version": expected.version,
        "sourceRevision": expected.source_sha,
        "runId": expected.run_id,
        "runAttempt": expected.run_attempt,
        "rows": observed_rows,
    }
    raw = json.dumps(
        document, sort_keys=True, separators=(",", ":")).encode("utf-8")
    try:
        contract_module.check_inventory(contract, raw, expected)
    except contract_module.ReleaseContractError as error:
        raise Refused(str(error)) from None


def _contract_documents(contract, admission, lanes, measured):
    expected_assets = []
    observed_rows = []
    try:
        for row in contract.rows:
            lane = lanes[row.format]
            observed = measured[row.format]
            canonical = row.asset.replace("{version}", admission["version"])
            _require(lane["name"] == canonical
                     and observed["name"] == canonical,
                     f"package name for {row.format} differs from the release contract")
            expected_assets.append(contract_module.ExpectedAsset(
                target=row.target, format=row.format, name=canonical,
                sha256=lane["sha256"],
                archive_name=lane["artifact_name"],
                archive_sha256=lane["archive_sha256"],
                # release_stage only uses check_inventory to validate the
                # eight contract identities and package names/formats. It has
                # no separate source-binary pin, so this field repeats the
                # exact package digest only to satisfy the contract schema.
                # It never enters manifest.json and is not acceptance evidence.
                source_binary_sha256=lane["sha256"],
            ))
            observed_rows.append({
                "target": row.target,
                "format": row.format,
                "sourceBinarySha256": observed["sha256"],
                "transportArchive": {
                    "name": lane["artifact_name"],
                    "sha256": lane["archive_sha256"],
                },
                "asset": {
                    "name": observed["name"],
                    "sha256": observed["sha256"],
                },
                # These install/launch/upgrade entries are schema placeholders
                # for check_inventory's current contract shape, not observed
                # lifecycle evidence. They never enter manifest.json and do
                # not assert or constitute package acceptance.
                "evidence": [
                    {"kind": kind, "assetSha256": observed["sha256"]}
                    for kind in ("install", "launch", "upgrade")
                ],
            })
        expected = contract_module.ExpectedRelease(
            version=admission["version"],
            source_sha=admission["source_revision"],
            run_id=admission["run_id"],
            run_attempt=1,
            contract_sha256=contract.sha256,
            qualification_sha256=admission["qualification"],
            assets=tuple(expected_assets),
        )
    except contract_module.ReleaseContractError as error:
        raise Refused(str(error)) from None
    return expected, observed_rows


def updater_expected_sha256(sums, name):
    """Mirror install.rs ``expected_sha256`` over one checksum list.

    Each line is trimmed; the first whitespace separates the hash from the
    file name, which is left-trimmed and then stripped of every leading ``*``.
    The first line whose file name matches and whose hash is 64 ASCII hex
    digits wins, lowercased. This is the in-app updater's accepted grammar.
    """
    _require(type(sums) is str and type(name) is str,
             "invalid checksum list parse arguments")
    lines = sums.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    for line in lines:
        if line.endswith("\r"):
            line = line[:-1]
        trimmed = line.strip()
        split = -1
        for index, char in enumerate(trimmed):
            if char.isspace():
                split = index
                break
        if split < 0:
            continue
        hash_part = trimmed[:split]
        file_part = trimmed[split + 1:].lstrip().lstrip("*")
        if (file_part == name and len(hash_part) == 64
                and all(char in "0123456789abcdefABCDEF"
                        for char in hash_part)):
            return hash_part.lower()
    return None


def _build_checksum_list(entries, expected_count=15):
    _require(type(entries) is dict and len(entries) == expected_count,
             f"checksum list must cover exactly {expected_count} files")
    lines = []
    for name in sorted(entries):
        digest = entries[name]
        _require(type(name) is str and PLAIN_NAME.fullmatch(name) is not None,
                 "invalid checksum list file name")
        _require(type(digest) is str and SHA.fullmatch(digest) is not None,
                 "invalid checksum list digest")
        lines.append(f"{digest.removeprefix('sha256:')}  {name}\n")
    raw = "".join(lines).encode("ascii")
    _validate_checksum_lists(raw, entries, expected_count=expected_count)
    return raw


def _validate_checksum_lists(raw, expected, expected_count=15):
    _require(type(raw) is bytes, "checksum list must be bytes")
    _require(type(expected) is dict and len(expected) == expected_count
             and all(type(name) is str and PLAIN_NAME.fullmatch(name) is not None
                     and type(digest) is str and SHA.fullmatch(digest) is not None
                     for name, digest in expected.items()),
             "invalid expected checksum files")
    _require(0 < len(raw) <= MAX_SUMS_BYTES,
             "checksum list exceeds its size limit")
    _require(b"\r" not in raw, "checksum list must use LF line endings")
    _require(raw.endswith(b"\n"), "checksum list must end with LF")
    _require(raw.count(b"\n") == len(expected),
             f"checksum list line count differs from the {expected_count} files")
    try:
        text = raw.decode("ascii")
    except UnicodeDecodeError:
        raise Refused("checksum list is not ASCII") from None
    lines = text[:-1].split("\n")
    seen = []
    for line in lines:
        match = _CHECKSUM_LINE.fullmatch(line)
        _require(match is not None,
                 "checksum list line is not canonical")
        digest, name = match.group(1), match.group(2)
        _require(name in expected,
                 "checksum list names an unexpected file")
        _require(digest == expected[name].removeprefix("sha256:"),
                 "checksum list digest differs from the staged file")
        seen.append(name)
    _require(seen == sorted(seen) and len(set(seen)) == len(seen),
             "checksum list is not sorted uniquely by name")
    _require(set(seen) == set(expected),
             "checksum list does not cover exactly the staged files")
    for name, digest in expected.items():
        parsed = updater_expected_sha256(text, name)
        _require(parsed == digest.removeprefix("sha256:"),
                 "updater checksum parseback differs from the staged file")


def _write_checksum_lists(publish, raw, entries, expected_count=15):
    _validate_checksum_lists(raw, entries, expected_count=expected_count)
    intake._write_private(publish / SUMS_NAME, raw)
    intake._write_private(publish / SUMS_TXT_NAME, raw)
    sums = intake._read_regular(
        publish / SUMS_NAME, MAX_SUMS_BYTES, "SHA256SUMS")
    sums_txt = intake._read_regular(
        publish / SUMS_TXT_NAME, MAX_SUMS_BYTES, "SHA256SUMS.txt")
    _require(sums == sums_txt, "checksum lists are not byte-identical")
    _require(sums == raw, "checksum list bytes changed after writing")
    _validate_checksum_lists(sums, entries, expected_count=expected_count)


def _read_candidate_git(repository, home, *arguments):
    return control_git._git_bytes(repository, home, *arguments)


def read_release_notes(repository, revision, version):
    """Read docs/release-notes-<version>.md from the admitted Git blob."""
    _require(isinstance(repository, Path) and repository.is_absolute()
             and repository.is_dir() and not repository.is_symlink(),
             "candidate repository is missing")
    _require(type(revision) is str and COMMIT.fullmatch(revision) is not None,
             "invalid admitted source revision")
    _require(type(version) is str and VERSION.fullmatch(version) is not None,
             "invalid release version")
    relative = f"{NOTES_DIRECTORY}/release-notes-{version}.md"
    with tempfile.TemporaryDirectory(
            prefix="intcad-release-stage-git-") as home:
        try:
            refs = _read_candidate_git(
                repository, home, "for-each-ref", "--format=%(refname)",
                "refs/replace/")
        except control_git.ControlFileError:
            raise Refused("candidate repository is unavailable") from None
        _require(not refs.strip(), "candidate repository uses replace objects")
        try:
            resolved = _read_candidate_git(
                repository, home, "rev-parse", "--verify",
                f"{revision}^{{commit}}").decode("ascii", "replace").strip()
        except control_git.ControlFileError:
            raise Refused("release notes commit is missing") from None
        _require(resolved == revision,
                 "release notes commit is missing")
        try:
            listing = _read_candidate_git(
                repository, home, "ls-tree", "-z", revision, "--", relative)
        except control_git.ControlFileError:
            raise Refused("release notes are missing") from None
        entries = [entry for entry in listing.split(b"\0") if entry]
        _require(len(entries) == 1, "release notes are missing")
        meta, separator, raw_path = entries[0].partition(b"\t")
        _require(bool(separator)
                 and raw_path.decode("utf-8", "replace") == relative,
                 "release notes are missing")
        fields = meta.split(b" ")
        _require(len(fields) == 3, "release notes entry is malformed")
        mode = fields[0].decode("ascii", "replace")
        kind = fields[1]
        oid = fields[2].decode("ascii", "replace")
        _require(mode == "100644" and kind == b"blob"
                 and re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", oid)
                 is not None,
                 "release notes are not a regular tracked file")
        try:
            size_raw = _read_candidate_git(
                repository, home, "cat-file", "-s", oid)
        except control_git.ControlFileError:
            raise Refused("release notes blob is unavailable") from None
        text_size = size_raw.decode("ascii", "replace").strip()
        _require(text_size.isdigit(), "release notes blob size is invalid")
        size = int(text_size)
        if size == 0:
            raise Refused("release notes are empty")
        if size > MAX_NOTES_BYTES:
            raise Refused("release notes exceed 64 KiB")
        try:
            raw = _read_candidate_git(
                repository, home, "cat-file", "blob", oid)
        except control_git.ControlFileError:
            raise Refused("release notes blob is unavailable") from None
        _require(len(raw) == size, "release notes blob changed while reading")
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        raise Refused("release notes are not UTF-8") from None
    _require(_REPOSITORY_NAME not in text.casefold(),
             f"release notes name {_REPOSITORY_NAME}")
    _require(_MENTION.search(text) is None,
             "release notes contain an @mention")
    return raw


def _verify_zsync_and_update_info(appimage_path, zsync_path, lane, epoch):
    raw_image = intake._read_regular(
        appimage_path, appimage_zsync.MAX_APPIMAGE_BYTES, "staged AppImage")
    size = len(raw_image)
    digest = sha256_bytes(raw_image)
    _require(size == lane["bytes"] and digest == lane["sha256"],
             "staged AppImage differs from the release output")
    sha1 = hashlib.sha1(raw_image).hexdigest()  # noqa: S324 - zsync format
    raw_zsync = intake._read_regular(
        zsync_path, appimage_zsync.MAX_ZSYNC_BYTES,
        "staged AppImage zsync")
    try:
        appimage_producer.read_update_info(raw_image)
        appimage_zsync.verify_zsync(
            raw_zsync, name=lane["name"], length=size, sha1=sha1, epoch=epoch)
    except (appimage_producer.Refused, appimage_zsync.Refused) as error:
        raise Refused(str(error)) from None


def _validate_manifest(document, context, admission, expected_names,
                       *, purpose="release"):
    try:
        rehearsal.validate_purpose(purpose)
    except ValueError as error:
        raise Refused(str(error)) from None
    expected_kind = (MANIFEST_KIND if purpose == "release"
                     else REHEARSAL_MANIFEST_KIND)
    expected_count = 15 if purpose == "release" else 12
    _require(type(document) is dict and set(document) == {
        "schemaVersion", "kind", "run", "bindingSha256", "version",
        "source", "sourceDateEpoch", "files",
    }, "invalid release manifest fields")
    _require(type(document["schemaVersion"]) is int
             and document["schemaVersion"] == MANIFEST_SCHEMA_VERSION
             and document["kind"] == expected_kind,
             "invalid release manifest header")
    run = document["run"]
    _require(type(run) is dict and set(run) == {
        "id", "attempt", "workflowSha"},
        "invalid release manifest run")
    _require(type(run["id"]) is int and run["id"] == context["run_id"]
             and type(run["attempt"]) is int and run["attempt"] == 1
             and type(run["workflowSha"]) is str
             and run["workflowSha"] == context["workflow_sha"],
             "release manifest run differs from this attempt")
    _require(type(document["bindingSha256"]) is str
             and document["bindingSha256"] == admission["binding"],
             "release manifest binding differs from the release admission")
    _require(type(document["version"]) is str
             and document["version"] == admission["version"],
             "release manifest version differs from the release admission")
    source = document["source"]
    _require(type(source) is dict and set(source) == {
        "revision", "tree", "lockSha256"},
        "invalid release manifest source")
    _require(source == {
        "revision": admission["source_revision"],
        "tree": admission["source_tree"],
        "lockSha256": admission["lock_sha256"],
    }, "release manifest source differs from the release admission")
    _require(type(document["sourceDateEpoch"]) is int
             and document["sourceDateEpoch"] == admission["epoch"],
             "release manifest epoch differs from the release admission")
    files = document["files"]
    _require(type(files) is list and len(files) == expected_count
             and len(expected_names) == expected_count,
             f"release manifest must list exactly {expected_count} staged files")
    names = []
    roles = set()
    for row in files:
        _require(type(row) is dict and set(row) == {
            "name", "bytes", "sha256", "role", "sourceArtifact"},
            "invalid release manifest file entry")
        _require(type(row["name"]) is str
                 and PLAIN_NAME.fullmatch(row["name"]) is not None,
                 "invalid release manifest file name")
        _require(type(row["bytes"]) is int and row["bytes"] > 0
                 and type(row["sha256"]) is str
                 and SHA.fullmatch(row["sha256"]) is not None,
                 "invalid release manifest file size or digest")
        _require(row["role"] in ROLES, "invalid release manifest file role")
        roles.add(row["role"])
        source = row["sourceArtifact"]
        _require(type(source) is dict and set(source) == {
            "name", "artifactId", "outerDigest", "member"},
            "invalid release manifest source artifact")
        _require(type(source["name"]) is str
                 and PLAIN_NAME.fullmatch(source["name"]) is not None
                 and type(source["artifactId"]) is int
                 and 0 < source["artifactId"] < 10**20
                 and type(source["outerDigest"]) is str
                 and SHA.fullmatch(source["outerDigest"]) is not None
                 and type(source["member"]) is str
                 and PLAIN_NAME.fullmatch(source["member"]) is not None,
                 "invalid release manifest source artifact identity")
        names.append(row["name"])
    _require(len(set(names)) == len(names)
             and names == sorted(names)
             and set(names) == set(expected_names),
             "release manifest files differ from the exact staged set")
    _require(roles == set(ROLES), "release manifest roles are incomplete")


def _verify_rehearsal_contract(contract, admission, lanes, measured_packages):
    rows = {row.format: row for row in contract.rows}
    _require(len(contract.rows) == 8
             and set(lanes) <= set(rows),
             "rehearsal contract formats differ from the Linux lanes")
    for format_name, lane in lanes.items():
        row = rows[format_name]
        expected = row.asset.replace("{version}", admission["version"])
        _require(lane["name"] == expected,
                 "rehearsal package name differs from the release contract")
        observed = measured_packages[format_name]
        _require(observed["name"] == expected
                 and observed["size"] == lane["bytes"]
                 and observed["sha256"] == lane["sha256"],
                 "rehearsal package differs from the release contract")


def stage_from_environment(environ=None, *, reader=None, now=None, token=None):
    env, token_value = _prepare_environment(environ, token)
    context = _trusted_context(env)
    _require(reader is not None
             or (type(token_value) is str and bool(token_value)),
             "missing release read token")
    if reader is None:
        reader = package_inputs.GitHubReader(token_value, run_id=context["run_id"])
    control = inputs_flow._path_env(env, CONTROL_ENV, "control checkout")
    repository = inputs_flow._path_env(
        env, REPOSITORY_ENV, "candidate repository")
    contract, tools_lock, smoke_control = _load_control(
        control, context["workflow_sha"])
    purpose = context["purpose"]
    admission = _collect_admission(env, context)
    pins, git_tool, pins_sha = _load_pins(
        env, context, tools_lock, admission)
    lanes = _collect_lanes(env, admission, contract, purpose=purpose)
    smoke_locator = _collect_smoke_locator(env)
    _verify_candidate_repository(
        repository, admission["source_revision"], admission["source_tree"])
    notes = read_release_notes(
        repository, admission["source_revision"], admission["version"])
    root = _work_root(env, create=True)
    downloads = _new_directory(root / DOWNLOAD_NAME)
    publish = _new_directory(root / PUBLISH_NAME)
    now, min_lifetime = package_inputs._sampled_time_for_purpose(
        now, purpose)
    records = package_inputs._artifact_listing(reader, context["run_id"])
    selected_specs = _selected_specs(purpose)
    logical_names = {
        spec["artifact"] for spec in selected_specs
    } | {"intcad-linux-appimage-zsync", "intcad-git-source",
         SMOKE_ARTIFACT_NAME}
    try:
        expected_artifact_names = {
            rehearsal.artifact_name(name, purpose) for name in logical_names}
    except ValueError as error:
        raise Refused(str(error)) from None
    for record in records:
        name = record.get("name")
        logical = (name.removeprefix(rehearsal.REHEARSAL_PREFIX)
                   if purpose == "rehearsal" and type(name) is str
                   and name.startswith(rehearsal.REHEARSAL_PREFIX) else name)
        if type(logical) is str and logical.startswith(
                ("intcad-private-", "intcad-client-linux-")):
            _require(name in expected_artifact_names,
                     f"unexpected release package artifact {name!r}")

    lane_records = {}
    selected = []
    for spec in selected_specs:
        lane = lanes[spec["format"]]
        record = _located_artifact(
            records, lane["artifact_name"], lane["artifact_id"],
            lane["archive_sha256"], context)
        lane_records[spec["format"]] = record
        selected.append(record)
    appimage_lane = lanes["appimage"]
    zsync_record = _located_artifact(
        records, "intcad-linux-appimage-zsync",
        appimage_lane["zsync_artifact_id"],
        appimage_lane["zsync_archive_sha256"], context)
    selected.append(zsync_record)
    git_upload = pins["gitSource"]["upload"]
    git_record = _located_artifact(
        records, git_upload["artifactName"], git_upload["artifactId"],
        git_upload["digest"], context)
    selected.append(git_record)
    smoke_record = _located_artifact(
        records, SMOKE_ARTIFACT_NAME, smoke_locator["artifact_id"],
        smoke_locator["archive_sha256"], context)
    selected.append(smoke_record)
    _require(len({row["id"] for row in selected}) == len(selected)
             and len({row["name"] for row in selected}) == len(selected),
             "release source artifacts must be unique")

    manifest_files = {}
    measured_packages = {}
    for spec in selected_specs:
        format_name = spec["format"]
        lane = lanes[format_name]
        archive_path = downloads / f"{spec['key']}.zip"
        outer_size = lane["bytes"] + (
            lane["handoff_bytes"] if lane["tar"] else 0)
        _download_checked(
            reader, lane_records[format_name], lane["artifact_name"],
            _outer_limit(outer_size), archive_path, context,
            now=now, min_lifetime=min_lifetime)
        if lane["tar"]:
            _measure_zip(archive_path, {
                lane["name"]: (lane["sha256"], lane["bytes"]),
                TAR_HANDOFF_NAME: (
                    lane["handoff_sha256"], lane["handoff_bytes"]),
            }, f"{lane['artifact_name']} package archive")
        else:
            _measure_zip(archive_path, {
                lane["name"]: (lane["sha256"], lane["bytes"]),
            }, f"{lane['artifact_name']} package archive")
        staged, size, digest = _extract_and_hash(
            archive_path, lane["name"], lane["sha256"], lane["bytes"],
            publish / lane["name"], f"{lane['name']} package")
        _discard_download(archive_path)
        measured_packages[format_name] = {
            "name": lane["name"], "size": size, "sha256": digest,
        }
        manifest_files[lane["name"]] = _manifest_entry(
            name=lane["name"], size=size, digest=digest, role="package",
            artifact_name=lane["artifact_name"],
            artifact_id=lane["artifact_id"],
            outer_digest=lane["archive_sha256"], member=lane["name"])

    smoke_archive = downloads / "tar-smoke.zip"
    _download_checked(
        reader, smoke_record, SMOKE_ARTIFACT_NAME,
        MAX_SMOKE_ARCHIVE_BYTES, smoke_archive, context,
        now=now, min_lifetime=min_lifetime)
    smoke_raw = _read_single_zip_member(
        smoke_archive, intake.SMOKE_EVIDENCE_NAME,
        MAX_SMOKE_EVIDENCE_BYTES, "intcad-linux-tar-smoke")
    _discard_download(smoke_archive)
    _validate_smoke_evidence(
        smoke_raw, context=context, admission=admission,
        tarball=measured_packages["tar.gz"], smoke_control=smoke_control)

    if purpose == "release":
        expected_release, observed_rows = _contract_documents(
            contract, admission, lanes, measured_packages)
        _verify_contract_inventory(contract, expected_release, observed_rows)
    else:
        _verify_rehearsal_contract(
            contract, admission, lanes, measured_packages)

    zsync_archive = downloads / "appimage-zsync.zip"
    _download_checked(
        reader, zsync_record, "intcad-linux-appimage-zsync",
        _outer_limit(appimage_zsync.MAX_ZSYNC_BYTES), zsync_archive, context,
        now=now, min_lifetime=min_lifetime)
    zsync_size = _measure_single_unknown_size(
        zsync_archive, appimage_lane["zsync_name"],
        appimage_lane["zsync_sha256"],
        appimage_zsync.MAX_ZSYNC_BYTES, "intcad-linux-appimage-zsync")
    zsync_path, zsize, zdigest = _extract_and_hash(
        zsync_archive, appimage_lane["zsync_name"],
        appimage_lane["zsync_sha256"], zsync_size,
        publish / appimage_lane["zsync_name"], "AppImage zsync")
    _discard_download(zsync_archive)
    manifest_files[appimage_lane["zsync_name"]] = _manifest_entry(
        name=appimage_lane["zsync_name"], size=zsize, digest=zdigest,
        role="zsync", artifact_name="intcad-linux-appimage-zsync",
        artifact_id=appimage_lane["zsync_artifact_id"],
        outer_digest=appimage_lane["zsync_archive_sha256"],
        member=appimage_lane["zsync_name"])
    _verify_zsync_and_update_info(
        publish / appimage_lane["name"], zsync_path, appimage_lane,
        admission["epoch"])

    git_member = pins["gitSource"]["member"]
    git_sha = git_tool.sha256
    git_bytes = git_tool.bytes
    git_archive = downloads / "git-source.zip"
    _download_checked(
        reader, git_record, git_upload["artifactName"],
        _outer_limit(git_bytes), git_archive, context,
        now=now, min_lifetime=min_lifetime)
    _measure_zip(git_archive, {
        git_member: (git_sha, git_bytes),
    }, "intcad-git-source archive")
    _git_path, git_size, git_digest = _extract_and_hash(
        git_archive, git_member, git_sha, git_bytes,
        publish / git_member, "Git source archive")
    _discard_download(git_archive)
    manifest_files[git_member] = _manifest_entry(
        name=git_member, size=git_size, digest=git_digest, role="source",
        artifact_name=git_upload["artifactName"],
        artifact_id=git_upload["artifactId"],
        outer_digest=git_upload["digest"], member=git_member)

    alias_table = _alias_table()
    if purpose == "rehearsal":
        alias_table = {alias: format_name
                       for alias, format_name in alias_table.items()
                       if format_name in lanes}
    for alias in sorted(alias_table):
        format_name = alias_table[alias]
        lane = lanes[format_name]
        _write_alias_copy(
            publish / lane["name"], publish / alias, lane["bytes"],
            lane["sha256"], alias)
        manifest_files[alias] = _manifest_entry(
            name=alias, size=lane["bytes"], digest=lane["sha256"],
            role="alias", artifact_name=lane["artifact_name"],
            artifact_id=lane["artifact_id"],
            outer_digest=lane["archive_sha256"], member=lane["name"])

    expected_names = (
        {lane["name"] for lane in lanes.values()}
        | set(alias_table)
        | {appimage_lane["zsync_name"], git_member}
    )
    expected_count = 15 if purpose == "release" else 12
    _require(len(expected_names) == expected_count
             and set(manifest_files) == expected_names
             and len(manifest_files) == expected_count,
             f"release files differ from the exact {expected_count} files")
    _require({path.name for path in publish.iterdir()} == expected_names,
             "release publish directory differs from the exact 15 files")
    for name, entry in manifest_files.items():
        size, digest = intake._hash_path(publish / name)
        _require(size == entry["bytes"] and digest == entry["sha256"],
                 f"staged release file changed: {name}")

    entries = {name: entry["sha256"] for name, entry in manifest_files.items()}
    checksum_raw = _build_checksum_list(entries, expected_count=expected_count)
    _write_checksum_lists(
        publish, checksum_raw, entries, expected_count=expected_count)

    notes_name = f"release-notes-{admission['version']}.md"
    intake._write_private(publish / notes_name, notes)

    manifest = {
        "schemaVersion": MANIFEST_SCHEMA_VERSION,
        "kind": (MANIFEST_KIND if purpose == "release"
                 else REHEARSAL_MANIFEST_KIND),
        "run": {
            "id": context["run_id"],
            "attempt": context["attempt"],
            "workflowSha": context["workflow_sha"],
        },
        "bindingSha256": admission["binding"],
        "version": admission["version"],
        "source": {
            "revision": admission["source_revision"],
            "tree": admission["source_tree"],
            "lockSha256": admission["lock_sha256"],
        },
        "sourceDateEpoch": admission["epoch"],
        "files": [manifest_files[name] for name in sorted(manifest_files)],
    }
    _validate_manifest(
        manifest, context, admission, expected_names, purpose=purpose)
    manifest_raw = (json.dumps(
        manifest, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode("utf-8")
    _require(0 < len(manifest_raw) <= MAX_MANIFEST_BYTES,
             "release manifest exceeds its size limit")
    intake._write_private(publish / MANIFEST_NAME, manifest_raw)
    written_manifest = intake._read_regular(
        publish / MANIFEST_NAME, MAX_MANIFEST_BYTES, "release manifest")
    _require(written_manifest == manifest_raw,
             "release manifest changed after writing")
    manifest_sha256 = sha256_bytes(written_manifest)
    values = {
        "publish": str(publish),
        "manifest": str(publish / MANIFEST_NAME),
        "manifest_sha256": manifest_sha256,
        "sums": str(publish / SUMS_NAME),
        "sums_txt": str(publish / SUMS_TXT_NAME),
        "notes": str(publish / notes_name),
    }
    inputs_flow._write_outputs(env, values)
    return values


def main(argv=None, environ=None):
    source = os.environ if environ is None else environ
    env = dict(source)
    token = env.pop(TOKEN_ENV, None)
    if token is None and environ is not None and environ is not os.environ:
        token = os.environ.get(TOKEN_ENV)
    if environ is not None and environ is not os.environ:
        environ.pop(TOKEN_ENV, None)
    os.environ.pop(TOKEN_ENV, None)
    parser = inputs_flow._RefusingArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("stage",))
    try:
        arguments = parser.parse_args(argv)
        if arguments.phase != "stage":
            raise Refused("invalid release stage phase")
        stage_from_environment(env, token=token)
    except (Refused, appimage_producer.Refused, SystemExit):
        print(REFUSED_MESSAGE, file=sys.stderr)
        return 1
    except Exception:
        print(FAILED_MESSAGE, file=sys.stderr)
        return 1
    print(PASS_MESSAGE)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
