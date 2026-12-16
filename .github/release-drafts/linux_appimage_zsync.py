"""Control-only AppImage .upd_info reader and pinned .zsync production.

The ``.zsync`` step runs after the uploaded AppImage bytes were read back by
ID. It executes nothing from the AppImage: the ELF ``.upd_info`` section is
parsed from the read-back bytes, the pinned ``zsyncmake`` from the tool lock is
fetched and digest-checked, and it is run in a new private work directory with
a minimal environment, ``-u`` set to the release file name, and the file time
fixed to the admitted ``SOURCE_DATE_EPOCH``. The generated ``.zsync`` header
is then parsed strictly and its checksum payload is bounded by the exact
``Length``, ``Blocksize`` and ``Hash-Lengths`` formula. No token is read or
passed to the tool.
"""

import datetime
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import zipfile

import linux_appimage_producer as appimage
from linux_build_payload import MAX_ARCHIVE_BYTES
from linux_format_readback import copy_pinned_tool
from make_linux_tarball import Refused, _publish, _regular, _require
import package_tools
from verify_release_bytes import Blocked, check_zip_members


ZSYNCMAEK_TOOL = "zsyncmake"
MAX_APPIMAGE_BYTES = MAX_ARCHIVE_BYTES
MAX_ZSYNC_HEADER_BYTES = 4096
MAX_ZSYNC_BYTES = 16 * 1024 * 1024
MAX_EPOCH = 253402300799  # 9999-12-31T23:59:59Z
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+")
RELEASE_NAME = re.compile(
    r"intcad-[0-9]+\.[0-9]+\.[0-9]+-linux-x86_64\.AppImage")
SHA1 = re.compile(r"[0-9a-f]{40}")
SHA256 = re.compile(r"sha256:[0-9a-f]{64}")
DECIMAL = re.compile(r"(?:0|[1-9][0-9]*)")
# The locked zsyncmake 0.6.2 writes these keys in this exact order.
HEADER_KEYS = (
    "zsync", "Filename", "MTime", "Blocksize", "Length", "Hash-Lengths",
    "URL", "SHA-1",
)
HEADER_KEY_SET = frozenset(HEADER_KEYS)
MIN_ZSYNC_BLOCKSIZE = 1024
MAX_ZSYNC_BLOCKSIZE = 1048576
_WEEKDAYS = ("Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun")
_MONTHS = ("Jan", "Feb", "Mar", "Apr", "May", "Jun",
           "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")


def release_name(version):
    """Return the canonical release AppImage file name for one version."""
    _require(type(version) is str and VERSION.fullmatch(version) is not None,
             "invalid AppImage release version")
    return f"intcad-{version}-linux-x86_64.AppImage"


def _rfc2822(epoch):
    if type(epoch) is not int or not 0 <= epoch <= MAX_EPOCH:
        raise Refused("expected AppImage epoch as an integer")
    stamp = datetime.datetime(1970, 1, 1, tzinfo=datetime.timezone.utc) + \
        datetime.timedelta(seconds=epoch)
    return (f"{_WEEKDAYS[stamp.weekday()]}, {stamp.day:02d} "
            f"{_MONTHS[stamp.month - 1]} {stamp.year:04d} "
            f"{stamp.hour:02d}:{stamp.minute:02d}:{stamp.second:02d} +0000")


def _decimal(text, field):
    _require(DECIMAL.fullmatch(text) is not None,
             f"AppImage zsync {field} is not a decimal integer")
    return int(text)


def verify_zsync(raw, *, name, length, sha1, epoch):
    """Strictly parse one generated .zsync file for the read-back AppImage.

    Returns the parsed header and payload facts. Only the exact eight header
    keys in the locked zsyncmake 0.6.2 order are accepted. ``Length`` and
    ``SHA-1`` must equal the read-back image, ``Filename`` and ``URL`` must
    equal the release file name, and ``MTime`` must be the epoch in RFC 2822
    UTC. ``Blocksize`` must be a power of two in the allowed range and
    ``Hash-Lengths`` must name 1 or 2 sequence matches, 1-4 weak and 3-16
    strong bytes. The header and checksum payload are bounded and the payload
    length must equal
    ``ceil(Length / Blocksize) * (weak_bytes + strong_bytes)`` exactly.
    """
    _require(type(raw) is bytes, "expected AppImage zsync bytes")
    _require(type(name) is str and bool(name) and "\n" not in name and "\r" not in name,
             "expected AppImage release file name")
    _require(type(length) is int and 0 < length <= MAX_APPIMAGE_BYTES,
             "expected positive AppImage length")
    _require(type(sha1) is str and SHA1.fullmatch(sha1) is not None,
             "expected lowercase AppImage SHA-1")
    if type(epoch) is not int or not 0 <= epoch <= MAX_EPOCH:
        raise Refused("expected AppImage epoch as an integer")

    terminator = raw.find(b"\n\n", 0, MAX_ZSYNC_HEADER_BYTES + 1)
    if terminator < 0:
        if len(raw) > MAX_ZSYNC_HEADER_BYTES:
            raise Refused("AppImage zsync header exceeds the size limit")
        raise Refused("AppImage zsync header is not terminated")
    header_end = terminator + 2
    _require(header_end <= MAX_ZSYNC_HEADER_BYTES,
             "AppImage zsync header exceeds the size limit")
    try:
        text = raw[:terminator].decode("ascii")
    except UnicodeError:
        raise Refused("AppImage zsync header is not ASCII") from None
    lines = text.split("\n")
    _require(bool(lines) and all(
        line and all(0x20 <= ord(char) <= 0x7E for char in line)
        for line in lines), "AppImage zsync header line syntax is invalid")
    fields = {}
    order = []
    for line in lines:
        key, separator, value = line.partition(": ")
        _require(bool(separator) and bool(key) and bool(value)
                 and value == value.strip()
                 and re.fullmatch(r"[A-Za-z][A-Za-z0-9-]*", key) is not None,
                 "AppImage zsync header line syntax is invalid")
        _require(key not in fields, "AppImage zsync header has a duplicate key")
        _require(key in HEADER_KEY_SET, "AppImage zsync header keys are unexpected")
        fields[key] = value
        order.append(key)
    _require(set(fields) == HEADER_KEY_SET, "AppImage zsync header keys are incomplete")
    _require(tuple(order) == HEADER_KEYS,
             "AppImage zsync header keys are out of order")

    _require(fields["zsync"] == "0.6.2",
             "AppImage zsync header version is unsupported")
    _require(fields["Filename"] == name,
             "AppImage zsync Filename differs from the release file name")
    _require(fields["URL"] == name,
             "AppImage zsync URL differs from the release file name")
    _require(fields["MTime"] == _rfc2822(epoch),
             "AppImage zsync MTime differs from the release epoch")
    blocksize = _decimal(fields["Blocksize"], "Blocksize")
    _require(MIN_ZSYNC_BLOCKSIZE <= blocksize <= MAX_ZSYNC_BLOCKSIZE
             and (blocksize & (blocksize - 1)) == 0,
             "AppImage zsync Blocksize must be a power of two in range")
    header_length = _decimal(fields["Length"], "Length")
    _require(header_length == length,
             "AppImage zsync Length differs from the read-back AppImage")
    hash_lengths = fields["Hash-Lengths"]
    _require(re.fullmatch(
        r"(?:0|[1-9][0-9]*),(?:0|[1-9][0-9]*),(?:0|[1-9][0-9]*)",
        hash_lengths) is not None,
        "AppImage zsync Hash-Lengths is malformed")
    seq_matches, weak_bytes, strong_bytes = (
        int(part) for part in hash_lengths.split(","))
    _require(seq_matches in (1, 2),
             "AppImage zsync Hash-Lengths sequence count is out of range")
    _require(1 <= weak_bytes <= 4,
             "AppImage zsync Hash-Lengths weak length is out of range")
    _require(3 <= strong_bytes <= 16,
             "AppImage zsync Hash-Lengths strong length is out of range")
    header_sha1 = fields["SHA-1"]
    _require(SHA1.fullmatch(header_sha1) is not None and header_sha1 == sha1,
             "AppImage zsync SHA-1 differs from the read-back AppImage")

    blocks = (length + blocksize - 1) // blocksize
    payload_bytes = blocks * (weak_bytes + strong_bytes)
    _require(payload_bytes <= MAX_ZSYNC_BYTES,
             "AppImage zsync checksum payload exceeds the size limit")
    expected_total = header_end + payload_bytes
    if len(raw) < expected_total:
        raise Refused("AppImage zsync checksum payload is truncated")
    if len(raw) > expected_total:
        raise Refused("AppImage zsync checksum payload has unexpected bytes")
    return {
        "name": name,
        "length": length,
        "sha1": sha1,
        "epoch": epoch,
        "blocksize": blocksize,
        "hash_lengths": (seq_matches, weak_bytes, strong_bytes),
        "blocks": blocks,
        "payload_bytes": payload_bytes,
    }


def extract_readback(archive_path, *, name, digest, size, directory):
    """Store the one uploaded member as private read-back bytes after checks."""
    _require(type(name) is str and RELEASE_NAME.fullmatch(name) is not None,
             "invalid AppImage readback member name")
    _require(type(digest) is str and SHA256.fullmatch(digest) is not None,
             "invalid AppImage readback member digest")
    _require(type(size) is int and 0 < size <= MAX_APPIMAGE_BYTES,
             "invalid AppImage readback member size")
    archive_path = Path(archive_path)
    directory = Path(directory)
    _require(directory.is_absolute() and not os.path.lexists(directory),
             "AppImage readback directory must not exist")
    try:
        directory.mkdir(mode=0o700)
    except OSError as error:
        raise Refused("AppImage readback directory cannot be created") from error
    try:
        directory.chmod(0o700)
        with open(archive_path, "rb") as stream:
            check_zip_members(stream, {name: (digest, size)})
        destination = directory / name
        with zipfile.ZipFile(archive_path) as archive:
            entries = archive.infolist()
            _require(len(entries) == 1 and entries[0].filename == name,
                     "uploaded package member differs from staged bytes")
            measured = hashlib.sha256()
            total = 0
            with archive.open(entries[0]) as member, destination.open("xb") as output:
                for block in iter(lambda: member.read(1024 * 1024), b""):
                    total += len(block)
                    _require(total <= size,
                             "uploaded package member differs from staged bytes")
                    measured.update(block)
                    output.write(block)
            _require(total == size and "sha256:" + measured.hexdigest() == digest,
                     "uploaded package member differs from staged bytes")
        destination.chmod(0o600)
        return destination
    except BaseException:
        shutil.rmtree(directory, ignore_errors=True)
        raise


def _prepare_tool(lock, work, opener, *, image=None, zstd=None):
    """Fetch, copy and digest-check the locked zsyncmake into private work."""
    tool = lock.tool(ZSYNCMAEK_TOOL)
    _require(tool.executable_path is not None and tool.executable_sha256 is not None,
             "zsyncmake lock entry has no executable pin")
    fetch_work = work / "fetch"
    fetch_work.mkdir(mode=0o700)
    root = package_tools.fetch_tool(
        lock, ZSYNCMAEK_TOOL, fetch_work, opener, image=image, zstd=zstd)
    program = package_tools.tool_executable(lock, ZSYNCMAEK_TOOL, root)
    private = work / "zsyncmake"
    return copy_pinned_tool(program, private, tool.executable_sha256, executable=True)


def _run_zsyncmake(program, *, work, name, epoch):
    input_path = work / name
    os.utime(input_path, (epoch, epoch), follow_symlinks=False)
    output_name = name + ".zsync"
    environment = {
        "HOME": str(work), "LC_ALL": "C", "TZ": "UTC", "PATH": "/usr/bin:/bin",
    }
    try:
        subprocess.run(
            [str(program), "-u", name, "-o", output_name, name],
            cwd=work, env=environment, stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            timeout=180, check=True, umask=0o022,
        )
    except (OSError, subprocess.SubprocessError) as error:
        raise Refused("AppImage zsyncmake failed") from error
    try:
        with _regular(work / output_name) as stream:
            info = os.fstat(stream.fileno())
            _require(info.st_nlink == 1,
                     "AppImage zsync output is not a regular single-link file")
            _require(0 < info.st_size <= MAX_ZSYNC_BYTES,
                     "AppImage zsync output exceeds the size limit")
            payload = stream.read(MAX_ZSYNC_BYTES + 1)
            _require(len(payload) == info.st_size,
                     "AppImage zsync output changed while reading")
    except OSError as error:
        raise Refused("AppImage zsync output is unreadable") from error
    return payload


def produce(*, source, output, version, epoch, lock, opener=None,
            image=None, zstd=None):
    """Generate and verify one .zsync from read-back AppImage bytes.

    The output directory must be new and is published atomically with one
    member; returns the published file path. The read-back bytes are parsed
    for ``.upd_info`` before any tool is fetched, copied into a private work
    directory at the release file name and given ``epoch`` as their mtime, and
    the pinned tool's verified private copy is run with a minimal environment.
    """
    source = Path(source)
    output = Path(output)
    _require(source.is_absolute() and output.is_absolute(),
             "need absolute AppImage source and output paths")
    _require(not os.path.lexists(output), "output directory must not exist")
    _rfc2822(epoch)
    name = release_name(version)
    zsync_name = name + ".zsync"
    try:
        with _regular(source) as stream:
            info = os.fstat(stream.fileno())
            _require(info.st_nlink == 1,
                     "AppImage readback must be a regular single-link file")
            _require(0 < info.st_size <= MAX_APPIMAGE_BYTES,
                     "AppImage readback exceeds the size limit")
            raw = stream.read(MAX_APPIMAGE_BYTES + 1)
            _require(len(raw) == info.st_size,
                     "AppImage readback changed while reading")
    except OSError as error:
        raise Refused("AppImage readback is unreadable") from error
    appimage.read_update_info(raw)
    sha1 = hashlib.sha1(raw).hexdigest()  # noqa: S324 - zsync header format
    try:
        with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
            work = Path(temporary)
            opener = package_tools.tool_opener() if opener is None else opener
            program = _prepare_tool(
                lock, work, opener, image=image, zstd=zstd)
            input_path = work / name
            with input_path.open("xb") as stream:
                stream.write(raw)
            input_path.chmod(0o600)
            payload = _run_zsyncmake(program, work=work, name=name, epoch=epoch)
            verify_zsync(payload, name=name, length=len(raw), sha1=sha1, epoch=epoch)
            prepared = work / "result"
            prepared.mkdir(mode=0o700)
            with (prepared / zsync_name).open("xb") as stream:
                stream.write(payload)
            (prepared / zsync_name).chmod(0o600)
            _publish(prepared, output)
            return output / zsync_name
    except Refused:
        raise
    except (OSError, UnicodeError, subprocess.SubprocessError) as error:
        raise Refused("AppImage zsync production failed") from error
