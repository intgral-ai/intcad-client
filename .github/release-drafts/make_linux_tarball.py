"""Private Linux tarball staging and producer. The protected caller supplies authority.

``produce`` is the low-level deterministic producer. The real staging entrypoint
is ``produce_from_verified_payload``: it requires the same-run verified payload
ZIP and facts, the protected release binding, an independently pinned
format-specific approval, and a separately trusted auxiliary snapshot. It stages
only the two pinned ELF members read back from the approved ZIP and the exact
owner-approved auxiliary files, then calls ``produce`` for the official layout,
deterministic tar and atomic publication.

The approval SHA-256 pin, the verified facts and the current binding must not be
taken from the offered ZIP, handoff or auxiliary snapshot, and this module never
synthesizes an approval from payload or another format. The caller must
authenticate every pin, supply an isolated auxiliary snapshot with no other
writers, and keep the snapshot and payload independent of the expected pins.
The approval has exactly ``schemaVersion``, ``kind``, ``scope``, ``format``,
``target``, ``binding``, ``evidence``, ``tools`` and ``files``. Its ``evidence``
digests cover releasePlatform, clientValidation, noticeDisposition,
agentDisposition and toolchain; the ``files`` map is the exact staged inventory.
The verified facts are the small JSON object printed by the same-run Linux
payload verifier. This tool neither authorizes the payload nor certifies
install, upgrade, signing, or publication.
"""

import argparse
from contextlib import contextmanager
import ctypes
import errno
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import tarfile
import tempfile
import zipfile
import zlib

import linux_build_payload as payload
from verify_release_bytes import Blocked, check_zip_members

JAMMY_TOOLS = {
    "tar": "sha256:4ae43159f582756bfee65b6aca1c57ebdce51e49a72382d5402e18186a613dbe",
    "gzip": "sha256:cc789a57a20d5d48bc5eecb914dff03ccfa1f35962112093a85fb67d29812d5b",
}
# Exact measured patches accepted from a trusted tool lock.  The previous
# tar patch remains accepted so a replay bound to an earlier runner lock can
# still verify its own tool lock; new approvals always carry JAMMY_TOOLS.
JAMMY_TOOL_PINS = {
    "tar": frozenset({
        JAMMY_TOOLS["tar"],
        "sha256:fd0d62eed19efd3e115aa1be44160f89d777cd1e6d6d8eb0ce7c8bdc879f59e2",
    }),
    "gzip": frozenset({JAMMY_TOOLS["gzip"]}),
}
ENV = {"LC_ALL": "C", "TZ": "UTC"}
SHA = r"sha256:[0-9a-f]{64}"
COMMIT = r"[0-9a-f]{40}"
NUMBER = r"(?:0|[1-9][0-9]*)"
BINDING_DIGESTS = ("lockSha256", "qualificationSha256", "contractSha256")
BINDING_COMMITS = ("workflowSha", "sourceRevision", "sourceTree")
BINDING_INTS = ("repositoryId", "runId", "runAttempt")
EVIDENCE = {"releasePlatform", "clientValidation", "noticeDisposition", "agentDisposition", "toolchain"}
BINARIES = {"bin/intcad", "bin/intcad-cli"}
TARBALL_FORMAT = "tar.gz"
APPROVAL_FIELDS = (
    "schemaVersion", "kind", "scope", "format", "target", "binding", "evidence",
    "tools", "files",
)
FACTS_FIELDS = {
    "schemaVersion", "kind", "repositoryId", "runId", "runAttempt", "workflowSha",
    "engineRevision", "artifactId", "artifactName", "archiveSha256", "archiveBytes",
    "inventorySha256", "inventoryBytes", "sourceRevision", "sourceTree", "lockSha256",
    "target", "binaries",
}
FACTS_LIMIT = 64 * 1024
ELF_MAGIC = b"\x7fELF"
AGENT = "lib/intcad/mastra-agent/"
# The packaged Agent minimum comes from the frozen
# desktop/packaging/linux/package.sh preflight and
# desktop/crates/ui-egui/src/agent_chat/acp_client.rs::packaged_agent. Within
# the Agent bundle the Node runtime is the only executable; the two product
# ELFs are also 0755. The Agent entry, manifests and licences are text
# metadata. desktop/SOURCES.md also requires the product attribution and
# vendor-notice bundle in usr/share/doc/intcad; the prior licence, notice and
# Agent notice set is unchanged.
AGENT_REQUIRED = {
    f"{AGENT}node": "0755",
    f"{AGENT}agent.json": "0644",
    f"{AGENT}agent/main.mjs": "0644",
    f"{AGENT}node_modules/@mastra/code-sdk/package.json": "0644",
    f"{AGENT}node_modules/@agentclientprotocol/sdk/package.json": "0644",
    f"{AGENT}licenses/THIRD-PARTY-LICENSES.txt": "0644",
    f"{AGENT}licenses/NODE-LICENSE.txt": "0644",
}
DOC_REQUIRED = {
    "share/doc/intcad/ATTRIBUTION.md": "0644",
    "share/doc/intcad/NOTICE-BUNDLE.md": "0644",
}
REQUIRED_MODES = {
    **{name: "0755" for name in BINARIES},
    **{f"share/doc/intcad/{name}": "0644" for name in (
        "LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "THIRD-PARTY-LICENSES.txt",
        "ASSISTANT-THIRD-PARTY-NOTICES.txt", "WEB-VIEW-PLATFORM-NOTICES.txt",
        "MASTRA-AGENT-THIRD-PARTY-LICENSES.txt", "MASTRA-AGENT-NODE-LICENSE.txt",
    )},
    **DOC_REQUIRED,
    **AGENT_REQUIRED,
    "share/applications/ai.intgral.intcad.desktop": "0644",
    "share/mime/packages/ai.intgral.intcad.xml": "0644",
    "share/metainfo/ai.intgral.intcad.metainfo.xml": "0644",
    **{f"share/icons/hicolor/{size}x{size}/apps/ai.intgral.intcad.png": "0644"
       for size in (16, 24, 32, 48, 64, 128, 256, 512)},
}
REQUIRED = set(REQUIRED_MODES)


class Refused(ValueError):
    """A local packaging prerequisite was not met."""


def _require(condition, message):
    if not condition:
        raise Refused(message)


def _matches(pattern, value):
    return type(value) is str and re.fullmatch(pattern, value) is not None


def _fields(value, names):
    return type(value) is dict and set(value) == set(names)


def _unique(pairs):
    result = dict(pairs)
    _require(len(result) == len(pairs), "duplicate JSON field")
    return result


@contextmanager
def _regular(path):
    before = os.lstat(path)
    _require(stat.S_ISREG(before.st_mode)
             and not (getattr(before, "st_file_attributes", 0) &
                      getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0)), "non-regular input")
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    fd = os.open(path, flags | getattr(os, "O_BINARY", 0))
    with os.fdopen(fd, "rb") as stream:
        opened = os.fstat(stream.fileno())
        _require(stat.S_ISREG(opened.st_mode) and os.path.samestat(before, opened),
                 "non-regular input or file changed while opening")
        yield stream


def _json(path, limit, expected_sha=None):
    with _regular(path) as stream:
        data = stream.read(limit + 1)
    _require(len(data) <= limit, "metadata exceeds size limit")
    if expected_sha is not None:
        _require("sha256:" + hashlib.sha256(data).hexdigest() == expected_sha, "approval digest mismatch")
    try:
        return json.loads(data, object_pairs_hook=_unique)
    except (ValueError, RecursionError):
        raise Refused("invalid or duplicate metadata") from None


def _validate_binding(binding):
    fields = (*BINDING_INTS, *BINDING_COMMITS, *BINDING_DIGESTS, "version", "sourceRef")
    if type(binding) is dict and "purpose" in binding:
        _require(binding["purpose"] == "rehearsal" and type(binding["purpose"]) is str,
                 "invalid binding purpose")
        fields = (*fields, "purpose")
    _require(_fields(binding, fields), "invalid binding fields")
    _require(all(type(binding[key]) is int and binding[key] > 0 for key in BINDING_INTS)
             and binding["repositoryId"] == 1472230509, "invalid binding run or repository")
    _require(all(_matches(COMMIT, binding[key]) for key in BINDING_COMMITS)
             and all(_matches(SHA, binding[key]) for key in BINDING_DIGESTS), "invalid binding digest")
    _require(_matches(rf"{NUMBER}\.{NUMBER}\.{NUMBER}", binding["version"]), "invalid stable release version")
    ref = binding["sourceRef"]
    _require(_matches(r"refs/(heads|tags)/[A-Za-z0-9][A-Za-z0-9._/-]*", ref)
             and ".." not in ref and "//" not in ref and not ref.endswith(("/", ".", ".lock")), "invalid source ref")


def _validate_files(files):
    _require(type(files) is dict and len(files) <= 50_000, "invalid approved member inventory")
    _require(REQUIRED <= files.keys(), "missing required members")
    _require({name for name in files if name.startswith("bin/")} == BINARIES,
             "unapproved binary member")
    for name, info in files.items():
        _require(_matches(r"(bin|lib|share)/[^\\\x00-\x1f\x7f]+", name)
                 and all(part not in ("", ".", "..") for part in name.split("/")), "invalid member path")
        _require(_fields(info, ("size", "mode", "sha256")) and type(info["size"]) is int and info["size"] >= 0
                 and info["mode"] in ("0644", "0755") and _matches(SHA, info["sha256"]), "invalid member metadata")
        if name in REQUIRED_MODES:
            _require(info["size"] > 0 and info["mode"] == REQUIRED_MODES[name],
                     "invalid required member size or mode")
    directories = {str(parent) for name in files for parent in PurePosixPath(name).parents} - {"."}
    _require(not directories.intersection(files), "member is also a directory")
    return directories


def _validate_approval(approval):
    """Validate one explicitly pinned format approval without synthesizing it."""
    _require(_fields(approval, APPROVAL_FIELDS)
             and type(approval["schemaVersion"]) is int
             and approval["schemaVersion"] == 1
             and approval["kind"] == "intcad-client-linux-tarball-approval"
             and approval["scope"] == "private-linux-tarball"
             and approval["format"] == TARBALL_FORMAT
             and approval["target"] == payload.TARGET,
             "invalid private tarball approval")
    _validate_binding(approval["binding"])
    evidence = approval["evidence"]
    _require(_fields(evidence, EVIDENCE)
             and all(_matches(SHA, value) for value in evidence.values()),
             "incomplete approval evidence")
    _require(approval["tools"] == JAMMY_TOOLS,
             "tool approval differs from verified Jammy recipe")
    return _validate_files(approval["files"])


def _validate_facts(facts):
    """Validate small facts emitted only by the same-run Linux payload verifier."""
    _require(_fields(facts, FACTS_FIELDS), "invalid verified payload facts")
    _require(type(facts["schemaVersion"]) is int and facts["schemaVersion"] == 1
             and facts["kind"] == payload.PAYLOAD_KIND,
             "invalid verified payload facts")
    _require(type(facts["repositoryId"]) is int
             and facts["repositoryId"] == payload.REPOSITORY_ID,
             "invalid verified payload repository")
    _require(type(facts["runId"]) is int and 0 < facts["runId"] < 10**20
             and type(facts["runAttempt"]) is int and facts["runAttempt"] == 1,
             "invalid verified payload run")
    _require(_matches(COMMIT, facts["workflowSha"]),
             "invalid verified payload workflow")
    _require(type(facts["engineRevision"]) is str
             and facts["engineRevision"] == payload.ENGINE_REVISION,
             "invalid verified payload Engine")
    _require(type(facts["artifactId"]) is int and 0 < facts["artifactId"] < 10**20
             and facts["artifactName"] == payload.ARTIFACT_NAME,
             "invalid verified payload artifact")
    _require(_matches(SHA, facts["archiveSha256"])
             and type(facts["archiveBytes"]) is int
             and 0 < facts["archiveBytes"] <= payload.MAX_ARCHIVE_BYTES,
             "invalid verified payload archive")
    _require(_matches(SHA, facts["inventorySha256"])
             and type(facts["inventoryBytes"]) is int
             and 0 < facts["inventoryBytes"] <= payload.MAX_INVENTORY_BYTES,
             "invalid verified payload inventory")
    _require(_matches(COMMIT, facts["sourceRevision"])
             and _matches(COMMIT, facts["sourceTree"])
             and _matches(SHA, facts["lockSha256"]),
             "invalid verified payload source")
    _require(facts["target"] == payload.TARGET, "invalid verified payload target")
    rows = facts["binaries"]
    _require(_fields(rows, payload.BINARIES), "invalid verified payload binaries")
    for name in payload.BINARIES:
        row = rows[name]
        _require(_fields(row, ("sha256", "bytes"))
                 and _matches(SHA, row["sha256"])
                 and type(row["bytes"]) is int
                 and 0 < row["bytes"] <= payload.MAX_ARCHIVE_BYTES,
                 "invalid verified payload binary")


def _facts_match_binding(facts, expected):
    _require(facts["runId"] == expected["runId"]
             and facts["runAttempt"] == expected["runAttempt"],
             "verified payload run mismatch")
    _require(facts["workflowSha"] == expected["workflowSha"],
             "verified payload workflow mismatch")
    _require(facts["sourceRevision"] == expected["sourceRevision"]
             and facts["sourceTree"] == expected["sourceTree"]
             and facts["lockSha256"] == expected["lockSha256"],
             "verified payload source mismatch")


def _approval_matches_facts(approval, facts):
    files = approval["files"]
    _require(approval["target"] == facts["target"],
             "approved target differs from verified payload")
    for name in payload.BINARIES:
        info = files[f"bin/{name}"]
        pin = facts["binaries"][name]
        _require(info["size"] == pin["bytes"] and info["sha256"] == pin["sha256"],
                 "approved ELF differs from verified payload")


def _measure(stream, copy_to=None, byte_limit=None):
    digest = hashlib.sha256()
    size = 0
    for block in iter(lambda: stream.read(1024 * 1024), b""):
        size += len(block)
        _require(byte_limit is None or size <= byte_limit, "member bytes exceed approved size")
        digest.update(block)
        if copy_to is not None:
            copy_to.write(block)
    return size, "sha256:" + digest.hexdigest()


def _walk_error(error):
    raise error


def _snapshot(stage, snapshot, files, directories):
    _require(stat.S_ISDIR(stage.lstat().st_mode), "stage must be a directory, not a link")
    seen_files, seen_dirs = set(), set()
    for root, dirs, names in os.walk(stage, onerror=_walk_error):
        root = Path(root)
        for name in dirs:
            path = root / name
            _require(stat.S_ISDIR(path.lstat().st_mode), "non-regular stage entry")
            seen_dirs.add(path.relative_to(stage).as_posix())
        for name in names:
            path = root / name
            info = path.lstat()
            _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "non-regular or linked stage file")
            seen_files.add(path.relative_to(stage).as_posix())
    _require(seen_files == files.keys() and seen_dirs == directories, "stage members differ from approval")

    snapshot.mkdir()
    snapshot.chmod(0o755)
    for name in sorted(directories):
        path = snapshot / name
        path.mkdir()
        path.chmod(0o755)
    for name, expected in files.items():
        destination = snapshot / name
        with _regular(stage / name) as src, destination.open("xb") as dst:
            info = os.fstat(src.fileno())
            _require(info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == int(expected["mode"], 8),
                     "member mode or link mismatch")
            _require(info.st_size == expected["size"] and
                     _measure(src, dst, expected["size"]) == (expected["size"], expected["sha256"]),
                     "member bytes differ from approval")
        destination.chmod(int(expected["mode"], 8))


def _zip_expected(facts):
    return {
        name: (facts["binaries"][name]["sha256"], facts["binaries"][name]["bytes"])
        for name in payload.BINARIES
    } | {"inventory.json": (facts["inventorySha256"], facts["inventoryBytes"])}


def _stage_payload(archive_path, stage, facts):
    """Read back the same-run ZIP and extract only its two pinned ELF members."""
    expected = _zip_expected(facts)
    try:
        with _regular(archive_path) as stream:
            info = os.fstat(stream.fileno())
            _require(info.st_size == facts["archiveBytes"],
                     "verified payload archive size mismatch")
            _require(_measure(stream)[1] == facts["archiveSha256"],
                     "verified payload archive digest mismatch")
            stream.seek(0)
            check_zip_members(stream, expected)
            stream.seek(0)
            with zipfile.ZipFile(stream) as archive:
                for name in payload.BINARIES:
                    pin = facts["binaries"][name]
                    target = stage / "bin" / name
                    with archive.open(name) as source, target.open("xb") as destination:
                        head = source.read(len(ELF_MAGIC))
                        _require(head == ELF_MAGIC, "verified payload binary is not ELF")
                        destination.write(head)
                        size = len(head)
                        digest = hashlib.sha256(head)
                        for block in iter(lambda: source.read(1024 * 1024), b""):
                            size += len(block)
                            _require(size <= pin["bytes"],
                                     "verified payload binary size mismatch")
                            digest.update(block)
                            destination.write(block)
                        _require(size == pin["bytes"]
                                 and "sha256:" + digest.hexdigest() == pin["sha256"],
                                 "verified payload binary differs from approval")
                    target.chmod(0o755)
    except Refused:
        raise
    except Blocked:
        raise Refused("invalid verified payload archive") from None
    except OSError:
        raise Refused("cannot read or write verified inputs") from None
    except (EOFError, NotImplementedError, RuntimeError, ValueError,
            zipfile.BadZipFile, zlib.error, UnicodeError, KeyError):
        raise Refused("invalid verified payload archive") from None


def _stage_auxiliary(snapshot, stage, files):
    """Copy exactly the approved non-binary files from the trusted snapshot."""
    auxiliary = {name: info for name, info in files.items() if name not in BINARIES}
    roots = {str(parent) for name in auxiliary for parent in PurePosixPath(name).parents} - {"."}
    _require(stat.S_ISDIR(snapshot.lstat().st_mode),
             "auxiliary snapshot must be a directory, not a link")
    seen_files, seen_dirs = set(), set()
    for root, dirs, names in os.walk(snapshot, onerror=_walk_error):
        root = Path(root)
        for name in dirs:
            path = root / name
            _require(stat.S_ISDIR(path.lstat().st_mode),
                     "non-regular or linked auxiliary snapshot entry")
            seen_dirs.add(path.relative_to(snapshot).as_posix())
        for name in names:
            path = root / name
            info = path.lstat()
            _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                     "non-regular or linked auxiliary snapshot file")
            seen_files.add(path.relative_to(snapshot).as_posix())
    _require(seen_files == auxiliary.keys() and seen_dirs == roots,
             "auxiliary snapshot members differ from approval")
    for name, expected in auxiliary.items():
        destination = stage / name
        with _regular(snapshot / name) as source, destination.open("xb") as target:
            info = os.fstat(source.fileno())
            _require(info.st_nlink == 1
                     and stat.S_IMODE(info.st_mode) == int(expected["mode"], 8),
                     "auxiliary mode or link mismatch")
            try:
                measured = _measure(source, target, expected["size"])
            except Refused:
                raise Refused("auxiliary bytes differ from approval") from None
            _require(measured == (expected["size"], expected["sha256"]),
                     "auxiliary bytes differ from approval")
        destination.chmod(int(expected["mode"], 8))


def _archive(snapshot, archive):
    tar_command = [
        "/usr/bin/tar", "--format=gnu", "--sort=name", "--mtime=@0", "--numeric-owner",
        "--owner=0", "--group=0", "-cf", "-", "-C", str(snapshot.parent), "--", snapshot.name,
    ]
    with archive.open("xb") as out, subprocess.Popen(
        tar_command, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=ENV,
    ) as tar:
        with tar.stdout, subprocess.Popen(
            ["/usr/bin/gzip", "-n"], stdin=tar.stdout, stdout=out, stderr=subprocess.DEVNULL, env=ENV,
        ) as gzip:
            tar.stdout.close()
            _require((gzip.wait(), tar.wait()) == (0, 0), "Jammy tar or gzip failed")


def _readback(archive, root, files, directories):
    dirs = {root, *(f"{root}/{path}" for path in directories)}
    members = {f"{root}/{path}": info for path, info in files.items()}
    seen = set()
    with tarfile.open(archive, "r|gz") as src:
        for row in src:
            name = row.name
            _require(name not in seen and (row.uid, row.gid, row.mtime) == (0, 0, 0), "invalid archive header")
            seen.add(name)
            if name in dirs:
                _require(row.isdir() and row.mode == 0o755, "invalid archive directory")
            else:
                info = members.get(name)
                _require(info and row.isreg() and row.mode == int(info["mode"], 8) and row.size == info["size"],
                         "unexpected archive member")
                with src.extractfile(row) as data:
                    _require(_measure(data) == (info["size"], info["sha256"]), "archive bytes differ from approval")
    _require(seen == dirs | members.keys(), "incomplete archive readback")
    with _regular(archive) as stream:
        return _measure(stream)[1]


def _publish(prepared, output):
    # Jammy's no-replace rename publishes both files at once, even if another
    # writer creates an empty destination after the initial absence check.
    try:
        rename = ctypes.CDLL(None, use_errno=True).renameat2
    except AttributeError:
        raise Refused("atomic no-replace publication is not available") from None
    rename.argtypes = (ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint)
    rename.restype = ctypes.c_int
    at_fdcwd, rename_noreplace = -100, 1
    if rename(at_fdcwd, os.fsencode(prepared), at_fdcwd, os.fsencode(output), rename_noreplace) != 0:
        err = ctypes.get_errno()
        if err in (errno.EEXIST, errno.ENOTEMPTY):
            raise Refused("output directory must not exist")
        raise OSError(err, os.strerror(err))


def produce(stage, expected_binding, approval_path, approval_sha256, output):
    """Produce `(tarball, handoff)` into a new directory or refuse locally."""
    try:
        _require(not os.path.lexists(output), "output directory must not exist")
        _require(_matches(SHA, approval_sha256), "missing or invalid pinned approval digest")
        expected = _json(expected_binding, 16 * 1024)
        _validate_binding(expected)
        approval = _json(approval_path, 16 * 1024 * 1024, approval_sha256)
        directories = _validate_approval(approval)
        _require(approval["binding"] == expected, "binding mismatch")
        files = approval["files"]
        root = f'intcad-{expected["version"]}-linux-x86_64'
        for tool, digest in JAMMY_TOOLS.items():
            with _regular(Path("/usr/bin") / tool) as stream:
                _require(_measure(stream)[1] == digest, "local Jammy tool bytes do not match approval")

        # Prepare and measure both files before exposing any result directory.
        with tempfile.TemporaryDirectory(dir=output.parent) as work:
            work = Path(work)
            prepared = work / "result"
            prepared.mkdir(mode=0o700)
            snapshot, archive = work / root, prepared / f"{root}.tar.gz"
            _snapshot(stage, snapshot, files, directories)
            _archive(snapshot, archive)
            digest = _readback(archive, root, files, directories)
            handoff = prepared / "tar-handoff.json"
            handoff.write_text(json.dumps({
                "schemaVersion": 1, "kind": "intcad-client-linux-tarball-handoff", "binding": expected,
                "tarball": {"name": archive.name, "sha256": digest},
            }, sort_keys=True) + "\n", encoding="utf-8")
            _publish(prepared, output)
        return output / archive.name, output / handoff.name
    except (OSError, tarfile.TarError, EOFError):
        raise Refused("cannot read or write verified inputs") from None


def _verified_inputs(verified_facts, expected_binding):
    expected = _json(expected_binding, 16 * 1024)
    _validate_binding(expected)
    facts = _json(verified_facts, FACTS_LIMIT)
    _validate_facts(facts)
    _facts_match_binding(facts, expected)
    return facts, expected


@contextmanager
def verified_binary_handoff(payload_zip, verified_facts, expected_binding, *, workspace):
    """Expose only the two verified ELF files in a fresh, private staging tree.

    This binds binary bytes to the protected release, not to a format approval.
    Consumers still need their own approved layout, auxiliary files and tools.
    """
    facts, _ = _verified_inputs(verified_facts, expected_binding)
    with tempfile.TemporaryDirectory(dir=workspace) as work:
        stage = Path(work)
        binaries = stage / "bin"
        binaries.mkdir()
        _stage_payload(payload_zip, stage, facts)
        yield binaries


FORMAT_TOOLS = {
    "deb": {"nfpm", "dpkg-deb", "nfpm.yaml", "postinst.sh"},
    "rpm": {"nfpm", "rpm", "rpm2cpio", "nfpm.yaml", "postinst.sh"},
    "appimage": {"appimagetool", "runtime", "unsquashfs", "AppRun"},
}


def validate_format_approval(format_name, approval, binding, facts):
    """Validate format authority without trusting it as a source of input facts."""
    _require(format_name in FORMAT_TOOLS, "unknown Linux package format")
    _require(_fields(approval, APPROVAL_FIELDS)
             and type(approval["schemaVersion"]) is int and approval["schemaVersion"] == 1
             and approval["kind"] == f"intcad-client-linux-{format_name}-approval"
             and approval["scope"] == f"private-linux-{format_name}"
             and approval["format"] == format_name and approval["target"] == payload.TARGET,
             "invalid Linux format approval")
    _require(approval["binding"] == binding, "binding mismatch")
    _require(_fields(approval["evidence"], EVIDENCE)
             and all(_matches(SHA, value) for value in approval["evidence"].values()),
             "incomplete approval evidence")
    _require(_fields(approval["tools"], FORMAT_TOOLS[format_name])
             and all(_matches(SHA, value) for value in approval["tools"].values()),
             "missing or invalid tool approval")
    directories = _validate_files(approval["files"])
    _approval_matches_facts(approval, facts)
    return directories


@contextmanager
def verified_format_stage(format_name, *, payload_zip, verified_facts, expected_binding,
                          approval_path, approval_sha256, auxiliary_snapshot, workspace):
    """Stage the approved logical Linux layout without invoking the packager."""
    _require(_matches(SHA, approval_sha256), "missing or invalid pinned approval digest")
    facts, expected = _verified_inputs(verified_facts, expected_binding)
    approval = _json(approval_path, 16 * 1024 * 1024, approval_sha256)
    directories = validate_format_approval(format_name, approval, expected, facts)
    with tempfile.TemporaryDirectory(dir=workspace) as work:
        stage = Path(work)
        for name in sorted(directories):
            path = stage / name
            path.mkdir()
            path.chmod(0o755)
        _stage_payload(payload_zip, stage, facts)
        _stage_auxiliary(auxiliary_snapshot, stage, approval["files"])
        yield stage, approval


def produce_from_verified_payload(*, payload_zip, verified_facts, expected_binding,
                                  approval_path, approval_sha256, auxiliary_snapshot,
                                  output):
    """Stage only approved same-run content, then produce the private tarball.

    ``payload_zip`` must be the exact same-run verified Linux payload archive;
    its two ELF members are read back against ``verified_facts``. The caller must
    capture ``verified_facts`` from the authenticated Linux verifier step and
    ``expected_binding`` from the protected release admission, never from the ZIP
    or auxiliary snapshot. ``approval_path`` and ``approval_sha256`` must come
    from a separately owner-pinned format record. ``auxiliary_snapshot`` must be
    a separate, isolated tree containing exactly the approved non-binary files.
    No approval is synthesized or inferred anywhere in this function.
    """
    try:
        _require(not os.path.lexists(output), "output directory must not exist")
        _require(_matches(SHA, approval_sha256),
                 "missing or invalid pinned approval digest")
        facts, expected = _verified_inputs(verified_facts, expected_binding)
        approval = _json(approval_path, 16 * 1024 * 1024, approval_sha256)
        directories = _validate_approval(approval)
        _require(approval["binding"] == expected, "binding mismatch")
        _approval_matches_facts(approval, facts)

        with tempfile.TemporaryDirectory(dir=output.parent) as work:
            stage = Path(work) / "stage"
            stage.mkdir(mode=0o700)
            for name in sorted(directories):
                path = stage / name
                path.mkdir()
                path.chmod(0o755)
            _stage_payload(payload_zip, stage, facts)
            _stage_auxiliary(auxiliary_snapshot, stage, approval["files"])
            return produce(stage, expected_binding, approval_path, approval_sha256, output)
    except Refused:
        raise
    except (OSError, tarfile.TarError, EOFError, zipfile.BadZipFile, zlib.error):
        raise Refused("cannot read or write verified inputs") from None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("payload", "facts", "expected-binding", "approval",
                 "auxiliary-snapshot", "output"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    parser.add_argument("--approval-sha256", required=True)
    args = parser.parse_args()
    try:
        produce_from_verified_payload(
            payload_zip=args.payload,
            verified_facts=args.facts,
            expected_binding=args.expected_binding,
            approval_path=args.approval,
            approval_sha256=args.approval_sha256,
            auxiliary_snapshot=args.auxiliary_snapshot,
            output=args.output,
        )
    except Refused as error:
        parser.exit(1, f"Linux tarball production refused: {error}\n")
    print("PASS: approved tarball bytes and local handoff verified; no release authorization.")


if __name__ == "__main__":
    main()
