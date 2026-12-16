"""Read and check the build-info record in a shipped ``intcad`` program.

The desktop app's build script writes one ASCII record that names the release
inputs it was compiled with (develop #232, ``8b59a269``;
``desktop/crates/ui-egui/src/build_info.rs``, layout version 1)::

    INTCAD_BUILD_INFO_V1 NUL release=<0|1> NUL version=<v> NUL commit=<40 hex or empty> NUL
    date=<YYYY-MM-DD> NUL account=<none|sha256:64 hex> NUL RS

NUL is 0x00 and RS 0x1e. The five fields come once each, in that order, and no
value holds NUL or RS. ``account`` is ``none`` when no account value was set,
else ``sha256:`` and the SHA-256 of the bytes of macOS's account record,
``INTCAD_ACCOUNT_CONFIG_V1 NUL <client id> NUL <AuthKit origin> NUL
<product origin> NUL RS`` (an unset value empty), exactly as develop's
``build_stamps::account_digest`` computes it.

``check`` requires exactly one record in each architecture slice: the whole
file for an ELF, PE or thin Mach-O image, and each slice of a universal
(fat) Mach-O, with no record outside every slice. Each record is parsed
strictly and must be the release record the control plane expects:
``release=1``, the binding's version, the admitted 40-hex commit, the UTC date
of the admitted commit's committer time (``SOURCE_DATE_EPOCH``) and the
digest of the reviewed production account file.

Trust: run this only in a job that has run no candidate code (design W,
section 3, rule R). The reader never executes the program; it maps its bytes.

The candidate pin on ``main`` (``acfca171``) predates #232 and carries no
record, so a protected build at that pin now fails this check by design. The
check passes only after the owner moves the pin to a ``develop`` commit that
contains #232.
"""
from __future__ import annotations

from dataclasses import dataclass
import hashlib
import mmap
import os
import re
import stat
import struct

MARKER = b"INTCAD_BUILD_INFO_V1\0"
KEYS = ("release", "version", "commit", "date", "account")
ACCOUNT_KEYS = ("INTCAD_WORKOS_PUBLIC_CLIENT_ID", "INTCAD_AUTHKIT_VERIFICATION_ORIGIN",
                "INTCAD_PRODUCT_HTTPS_ORIGIN")
# A record of real values is under 200 bytes; anything this long is malformed.
MAX_RECORD_BYTES = 1024
# More markers than this in one file is malformed; it also bounds the scan.
MAX_MARKERS = 16
MAX_FAT_SLICES = 8
# develop's build_stamps: the last second whose UTC date has a four-digit year.
LAST_FOUR_DIGIT_YEAR = 253_402_300_799
KINDS = ("elf", "pe", "macho")

_COMMIT = re.compile(r"[0-9a-f]{40}")
_VERSION = re.compile(r"[0-9A-Za-z.+-]{1,64}")
_ACCOUNT = re.compile(r"none|sha256:[0-9a-f]{64}")
_THIN_MACHO = {
    b"\xcf\xfa\xed\xfe": "<", b"\xce\xfa\xed\xfe": "<",
    b"\xfe\xed\xfa\xcf": ">", b"\xfe\xed\xfa\xce": ">",
}
_THIN_MACHO_64 = frozenset({b"\xcf\xfa\xed\xfe", b"\xfe\xed\xfa\xcf"})
_CPU_NAMES = {0x01000007: "x86_64", 0x0100000C: "arm64", 7: "i386", 12: "arm",
              0x0200000C: "arm64_32"}


class BuildInfoError(ValueError):
    """The program does not carry the expected build-info record."""


def _require(condition, message):
    if not condition:
        raise BuildInfoError(message)


def account_digest(values):
    """develop's ``account_digest`` for a mapping of the three account keys."""
    _require(isinstance(values, dict) and set(values) <= set(ACCOUNT_KEYS),
             "invalid account values for the build-info digest")
    if not values:
        return "none"
    record = b"INTCAD_ACCOUNT_CONFIG_V1\0"
    for key in ACCOUNT_KEYS:
        value = values.get(key, "")
        _require(type(value) is str and "\0" not in value and "\x1e" not in value,
                 "invalid account value for the build-info digest")
        record += value.encode("utf-8") + b"\0"
    return "sha256:" + hashlib.sha256(record + b"\x1e").hexdigest()


def utc_date(seconds):
    """The UTC date ``seconds`` after 1970-01-01, ``YYYY-MM-DD``, as develop stamps it."""
    _require(type(seconds) is int and 0 <= seconds <= LAST_FOUR_DIGIT_YEAR,
             "SOURCE_DATE_EPOCH is not whole seconds in develop's range")
    days = seconds // 86_400
    # Howard Hinnant's civil_from_days, as develop's build_stamps::civil.
    z = days + 719_468
    era = z // 146_097
    doe = z - era * 146_097
    yoe = (doe - doe // 1460 + doe // 36_524 - doe // 146_096) // 365
    doy = doe - (365 * yoe + yoe // 4 - yoe // 100)
    mp = (5 * doy + 2) // 153
    day = doy - (153 * mp + 2) // 5 + 1
    month = mp + 3 if mp < 10 else mp - 9
    year = yoe + era * 400 + (month <= 2)
    return f"{year:04d}-{month:02d}-{day:02d}"


@dataclass(frozen=True)
class Expected:
    """The release record one admitted build must carry."""

    version: str
    commit: str
    date: str
    account: str

    def fields(self):
        return (("release", "1"), ("version", self.version), ("commit", self.commit),
                ("date", self.date), ("account", self.account))


def expected(*, version, commit, source_date_epoch, account_values):
    """The expected release record, from control data only."""
    _require(type(version) is str and _VERSION.fullmatch(version) is not None,
             "invalid expected release version")
    _require(type(commit) is str and _COMMIT.fullmatch(commit) is not None,
             "invalid expected source commit")
    account = account_digest(account_values)
    _require(account != "none", "a release build carries the production account values")
    return Expected(version=version, commit=commit, date=utc_date(source_date_epoch),
                    account=account)


def parse_record(data, offset, end):
    """Parse the record whose marker starts at ``offset``; it must end before ``end``.

    Returns the five ``(key, value)`` pairs and the offset after the record.
    """
    start = offset + len(MARKER)
    _require(bytes(data[offset:start]) == MARKER, "no build-info marker at this offset")
    limit = min(end, start + MAX_RECORD_BYTES)
    separator = data.find(b"\x1e", start, limit)
    if separator < 0:
        _require(limit == end, "build-info record exceeds its length bound")
        raise BuildInfoError("truncated build-info record")
    body = bytes(data[start:separator])
    _require(body.endswith(b"\0"), "malformed build-info record: no NUL before RS")
    pieces = body[:-1].split(b"\0")
    _require(len(pieces) == len(KEYS),
             f"malformed build-info record: {len(pieces)} fields, expected {len(KEYS)}")
    fields = []
    for key, piece in zip(KEYS, pieces):
        name, equals, value = piece.partition(b"=")
        _require(equals == b"=" and name == key.encode(),
                 f"malformed build-info record: expected field {key}")
        _require(all(0x20 <= byte <= 0x7e for byte in value),
                 f"malformed build-info record: field {key} is not printable ASCII")
        fields.append((key, value.decode("ascii")))
    return tuple(fields), separator + 1


def _markers(data):
    found, at = [], data.find(MARKER)
    while at >= 0:
        found.append(at)
        _require(len(found) <= MAX_MARKERS, "too many build-info markers")
        at = data.find(MARKER, at + 1)
    return found


def slices(data, kind):
    """The architecture slices of an image of ``kind``: ``(label, start, end)``."""
    _require(kind in KINDS, f"unknown executable kind {kind!r}")
    size = len(data)
    if kind == "elf":
        _require(size >= 64 and bytes(data[:4]) == b"\x7fELF", "not an ELF image")
        return [("elf", 0, size)]
    if kind == "pe":
        _require(size >= 0x40 and bytes(data[:2]) == b"MZ", "not a PE image")
        header = struct.unpack_from("<I", data, 0x3c)[0]
        _require(0x40 <= header <= size - 4 and bytes(data[header:header + 4]) == b"PE\0\0",
                 "not a PE image")
        return [("pe", 0, size)]
    magic = bytes(data[:4])
    if magic in _THIN_MACHO:
        minimum = 32 if magic in _THIN_MACHO_64 else 28
        _require(size >= minimum, "not a Mach-O image")
        return [("macho", 0, size)]
    _require(magic in (b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf"), "not a Mach-O image")
    _require(size >= 8, "truncated universal Mach-O header")
    wide = magic == b"\xca\xfe\xba\xbf"
    count = struct.unpack_from(">I", data, 4)[0]
    _require(1 <= count <= MAX_FAT_SLICES, "invalid universal Mach-O slice count")
    entry = 32 if wide else 20
    table_end = 8 + count * entry
    _require(table_end <= size, "truncated universal Mach-O header")
    found = []
    for index in range(count):
        if wide:
            cputype, _, offset, length, _, _ = struct.unpack_from(">iiQQII", data, 8 + index * entry)
        else:
            cputype, _, offset, length, _ = struct.unpack_from(">iiIII", data, 8 + index * entry)
        label = _CPU_NAMES.get(cputype & 0xFFFFFFFF, f"cpu-{cputype & 0xFFFFFFFF:#x}")
        _require(length >= 28 and table_end <= offset and offset + length <= size,
                 f"universal Mach-O slice {label} lies outside the file")
        inner_magic = bytes(data[offset:offset + 4])
        order = _THIN_MACHO.get(inner_magic)
        minimum = 32 if inner_magic in _THIN_MACHO_64 else 28
        _require(order is not None and length >= minimum,
                 f"universal Mach-O slice {label} is not a Mach-O image")
        inner = struct.unpack_from(order + "i", data, offset + 4)[0]
        _require(inner == cputype, f"universal Mach-O slice {label} names another CPU in its header")
        found.append((label, offset, offset + length))
    _require(len({label for label, _, _ in found}) == len(found),
             "universal Mach-O names one architecture twice")
    ordered = sorted(found, key=lambda item: item[1])
    _require(all(left[2] <= right[1] for left, right in zip(ordered, ordered[1:])),
             "universal Mach-O slices overlap")
    return found


def check(data, kind, want):
    """Require one record per slice of ``data`` and that each is ``want``.

    Returns ``[{"slice", "offset", "fields"}]`` in slice order.
    """
    _require(type(want) is Expected, "invalid build-info expectation")
    parts = slices(data, kind)
    markers = _markers(data)
    for offset in markers:
        _require(any(start <= offset < end for _, start, end in parts),
                 "build-info record outside every architecture slice")
    facts = []
    for label, start, end in parts:
        inside = [offset for offset in markers if start <= offset < end]
        _require(inside, f"{label}: no build-info record")
        _require(len(inside) == 1, f"{label}: {len(inside)} build-info records, expected one")
        try:
            fields, _ = parse_record(data, inside[0], end)
        except BuildInfoError as error:
            raise BuildInfoError(f"{label}: {error}") from None
        for (key, found), (_, value) in zip(fields, want.fields()):
            _require(found == value,
                     f"{label}: build-info record field {key} is {found[:80]!r}, expected {value!r}")
        facts.append({"slice": label, "offset": inside[0], "fields": fields})
    return facts


def check_file(path, kind, want):
    """``check`` the bytes of the regular file ``path`` without reading it whole."""
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0)
    try:
        # Windows has no O_NOFOLLOW: refuse a link before opening, as well.
        _require(stat.S_ISREG(os.lstat(path).st_mode), "the program is not a regular file")
        descriptor = os.open(path, flags)
    except OSError as error:
        raise BuildInfoError(f"cannot open {os.fspath(path)!r}: {error.strerror}") from None
    try:
        info = os.fstat(descriptor)
        _require(stat.S_ISREG(info.st_mode) and info.st_size > 0,
                 "the program is not a non-empty regular file")
        with mmap.mmap(descriptor, 0, access=mmap.ACCESS_READ) as view:
            return check(view, kind, want)
    finally:
        os.close(descriptor)
