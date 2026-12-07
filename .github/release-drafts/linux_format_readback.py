"""Intake of pinned Linux packaging tools and byte-level package readback."""

from pathlib import PurePosixPath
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
    expected = {"usr/" + name: facts for name, facts in approved_files.items()}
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
