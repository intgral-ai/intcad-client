"""Intake of pinned Linux packaging tools and byte-level package readback."""

from pathlib import PurePosixPath
import hashlib
import re
import stat
import tarfile
import tempfile

from make_linux_tarball import Refused, SHA, _matches, _measure, _regular, _require


MAX_TOOL_BYTES = 512 * 1024 * 1024
MAX_MEMBERS = 100_000


def copy_pinned_tool(source, destination, digest, *, executable):
    """Copy exact approved bytes into a private tool directory before use."""
    _require(_matches(SHA, digest), "invalid tool digest")
    with _regular(source) as incoming, tempfile.TemporaryFile(dir=destination.parent) as spool:
        size, actual = _measure(incoming, spool, MAX_TOOL_BYTES)
        _require(size > 0 and actual == digest, "tool digest mismatch")
        spool.seek(0)
        with destination.open("xb") as output:
            _measure(spool, output, size)
        destination.chmod(0o500 if executable else 0o400)
    return destination


def verify_deb_data(stream, approved_files):
    """Verify the complete dpkg-deb data tar, without extracting or running it."""
    verify_tar_members(stream, {"usr/" + name: facts for name, facts in approved_files.items()})


def verify_tar_members(stream, expected):
    """Validate a streamed package tar against a canonical installed layout."""
    directories = {str(parent) for name in expected for parent in PurePosixPath(name).parents}
    seen, files = set(), set()
    try:
        with tarfile.open(fileobj=stream, mode="r|") as data:
            for index, member in enumerate(data):
                _require(index < MAX_MEMBERS, "too many package members")
                name = member.name.removeprefix("./")
                _require(name not in seen, "duplicate package member")
                seen.add(name)
                if member.isdir():
                    _require(name in directories and member.size == 0,
                             "unexpected package directory")
                    continue
                _require(member.isreg() and not member.issparse() and name in expected,
                         "unexpected package member")
                facts = expected[name]
                _require(member.size == facts["size"] and
                         stat.S_IMODE(member.mode) == int(facts["mode"], 8),
                         "package member size or mode mismatch")
                source = data.extractfile(member)
                _require(source is not None, "package member unreadable")
                with source:
                    size, digest = _measure(source, byte_limit=member.size)
                _require(size == facts["size"] and digest == facts["sha256"],
                         "package member digest mismatch")
                files.add(name)
    except (tarfile.TarError, OSError, EOFError) as error:
        raise Refused("invalid DEB data archive") from error
    _require(files == set(expected), "missing package members")


def verify_rpm_data(stream, approved_files):
    """Verify the rpm2cpio newc stream without extracting or running a package.

    A member is named by its install path in one of three spellings, and one
    archive uses one spelling throughout: ``/usr/...`` (the pinned nfpm 2.47,
    whose rpmpack 0.7.1 writes the absolute install path), ``./usr/...``
    (rpmbuild) or ``usr/...``. Only that prefix is taken off; what remains must
    already be a clean relative path, so an empty, ``.`` or ``..`` component is
    refused, and one file under two names is a duplicate.
    """
    expected = {"usr/" + name: facts for name, facts in approved_files.items()}
    directories = {str(parent) for name in expected for parent in PurePosixPath(name).parents}
    seen, files, spelling = set(), set(), None

    def exact(size):
        data = stream.read(size)
        _require(len(data) == size, "truncated RPM data archive")
        return data

    for _ in range(MAX_MEMBERS + 1):
        header = exact(110)
        _require(header[:6] == b"070701" and re.fullmatch(rb"[0-9A-Fa-f]{104}", header[6:]),
                 "invalid RPM newc header")
        fields = [int(header[i:i + 8], 16) for i in range(6, 110, 8)]
        _, mode, _, _, links, _, size, _, _, _, _, namesize, checksum = fields
        _require(1 < namesize <= 4096 and checksum == 0, "invalid RPM member header")
        path = exact(namesize)
        _require(path.endswith(b"\0") and b"\0" not in path[:-1], "invalid RPM member path")
        exact(-(110 + namesize) % 4)
        try:
            name = path[:-1].decode("utf-8")
        except UnicodeError as error:
            raise Refused("invalid RPM member path") from error
        if name == "TRAILER!!!":
            _require(size == 0 and files == set(expected), "missing package members")
            tail = stream.read(512)
            _require(len(tail) < 512 and not any(tail), "unexpected RPM trailing bytes")
            return
        prefix = next((item for item in ("/", "./") if name.startswith(item)), "")
        _require(spelling in (None, prefix), "invalid RPM member path")
        spelling = prefix
        name = name[len(prefix):]
        _require(all(part not in ("", ".", "..") for part in name.split("/")),
                 "invalid RPM member path")
        _require(name not in seen, "duplicate package member")
        seen.add(name)
        if stat.S_ISDIR(mode):
            _require(name in directories and size == 0, "unexpected package directory")
            continue
        _require(stat.S_ISREG(mode) and links == 1 and name in expected, "unexpected package member")
        facts = expected[name]
        _require(size == facts["size"] and stat.S_IMODE(mode) == int(facts["mode"], 8),
                 "package member size or mode mismatch")
        remaining, digest = size, hashlib.sha256()
        while remaining:
            block = exact(min(remaining, 1024 * 1024))
            digest.update(block)
            remaining -= len(block)
        _require("sha256:" + digest.hexdigest() == facts["sha256"], "package member digest mismatch")
        exact(-size % 4)
        files.add(name)
    raise Refused("too many package members")
