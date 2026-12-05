"""Draft private Linux tarball producer. The protected caller supplies authority.

Neither the approval SHA-256 nor the current binding may be taken from the
offered stage or its download. The caller must authenticate both and supply
an isolated stage with no other writers. This tool neither authorizes the
payload nor certifies install, upgrade, signing, or publication.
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

JAMMY_TOOLS = {
    "tar": "sha256:fd0d62eed19efd3e115aa1be44160f89d777cd1e6d6d8eb0ce7c8bdc879f59e2",
    "gzip": "sha256:cc789a57a20d5d48bc5eecb914dff03ccfa1f35962112093a85fb67d29812d5b",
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
AGENT = "lib/intcad/mastra-agent/"
REQUIRED = BINARIES | {
    "share/applications/ai.intgral.intcad.desktop",
    "share/mime/packages/ai.intgral.intcad.xml",
    "share/metainfo/ai.intgral.intcad.metainfo.xml",
} | {
    f"share/doc/intcad/{name}" for name in (
        "LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "THIRD-PARTY-LICENSES.txt",
        "ASSISTANT-THIRD-PARTY-NOTICES.txt", "WEB-VIEW-PLATFORM-NOTICES.txt",
        "MASTRA-AGENT-THIRD-PARTY-LICENSES.txt", "MASTRA-AGENT-NODE-LICENSE.txt",
    )
} | {
    f"share/icons/hicolor/{size}x{size}/apps/ai.intgral.intcad.png"
    for size in (16, 24, 32, 48, 64, 128, 256, 512)
}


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
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        _require(stat.S_ISREG(os.fstat(stream.fileno()).st_mode), "non-regular input")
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
    _require(_fields(binding, (*BINDING_INTS, *BINDING_COMMITS, *BINDING_DIGESTS, "version", "sourceRef")),
             "invalid binding fields")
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
    _require(REQUIRED <= files.keys() and any(name.startswith(AGENT) for name in files), "missing required members")
    for name, info in files.items():
        _require(_matches(r"(bin|lib|share)/[^\\\x00-\x1f\x7f]+", name)
                 and all(part not in ("", ".", "..") for part in name.split("/")), "invalid member path")
        _require(_fields(info, ("size", "mode", "sha256")) and type(info["size"]) is int and info["size"] >= 0
                 and info["mode"] in ("0644", "0755") and _matches(SHA, info["sha256"]), "invalid member metadata")
        if name in REQUIRED:
            _require(info["size"] > 0 and info["mode"] == ("0755" if name in BINARIES else "0644"),
                     "invalid required member size or mode")
    directories = {str(parent) for name in files for parent in PurePosixPath(name).parents} - {"."}
    _require(not directories.intersection(files), "member is also a directory")
    return directories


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
        _require(_fields(approval, ("schemaVersion", "kind", "scope", "binding", "evidence", "tools", "files"))
                 and type(approval["schemaVersion"]) is int and approval["schemaVersion"] == 1
                 and approval["kind"] == "intcad-client-linux-tarball-approval"
                 and approval["scope"] == "private-linux-tarball", "invalid private tarball approval")
        _validate_binding(approval["binding"])
        _require(approval["binding"] == expected, "binding mismatch")
        evidence = approval["evidence"]
        _require(_fields(evidence, EVIDENCE) and all(_matches(SHA, value) for value in evidence.values()),
                 "incomplete approval evidence")
        _require(approval["tools"] == JAMMY_TOOLS, "tool approval differs from verified Jammy recipe")
        files = approval["files"]
        directories = _validate_files(files)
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("stage", "expected-binding", "approval", "output"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    parser.add_argument("--approval-sha256", required=True)
    args = parser.parse_args()
    try:
        produce(args.stage, args.expected_binding, args.approval, args.approval_sha256, args.output)
    except Refused as error:
        parser.exit(1, f"Linux tarball production refused: {error}\n")
    print("PASS: approved tarball bytes and local handoff verified; no release authorization.")


if __name__ == "__main__":
    main()
