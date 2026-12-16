"""Synthetic build-info records and executable shells for the control test suites.

No workflow loads this. The images are not runnable: they carry only the
headers ``build_info_record`` reads to find the architecture slices.
"""
from __future__ import annotations

import struct

from windows_pe_fixture import pe_image

# What develop's build stamps record for a release of this candidate, as the
# R3 Windows rehearsal binary carried it (develop #232, 8b59a269).
VERSION = "0.1.4"
COMMIT = "8d701baa23adb15c493980ba419121341726355a"
SOURCE_DATE_EPOCH = 1797316305
DATE = "2026-12-15"
PRODUCTION_ACCOUNT = {
    "INTCAD_WORKOS_PUBLIC_CLIENT_ID": "client_01M8205FBR6WS6BV934T7V0SSD",
    "INTCAD_AUTHKIT_VERIFICATION_ORIGIN": "https://cuddly-globe-52.authkit.app",
    "INTCAD_PRODUCT_HTTPS_ORIGIN": "https://api-production-02512b4a.up.railway.app",
}
PRODUCTION_ACCOUNT_DIGEST = "sha256:8d9ada33e83c384e253471c4d3fe94f429a8feccdc4ff36e34590c4176f9ef69"

MH_MAGIC_64 = b"\xcf\xfa\xed\xfe"
CPU_ARM64 = 0x0100000C
CPU_X86_64 = 0x01000007


def record(*, release="1", version=VERSION, commit=COMMIT, date=DATE,
           account=PRODUCTION_ACCOUNT_DIGEST, fields=None, end=b"\0\x1e"):
    """The V1 record bytes, laid out as develop's ``build_info::encode`` writes them."""
    if fields is None:
        fields = (("release", release), ("version", version), ("commit", commit),
                  ("date", date), ("account", account))
    body = b"\0".join(f"{key}={value}".encode() for key, value in fields)
    return b"INTCAD_BUILD_INFO_V1\0" + body + end


def elf(*records, filler=b"synthetic ELF section bytes\n"):
    """An ELF64 header followed by data that holds ``records``."""
    header = b"\x7fELF\x02\x01\x01" + bytes(57)
    return header + filler + b"".join(raw + filler for raw in records)


def elf_executable(*records, filler=b"synthetic ELF64 x86_64 section bytes\n"):
    """A loadable PIE ELF64 x86_64 executable holding ``records``.

    Its entry point maps into the file-backed executable PT_LOAD segment.
    """
    phoff, phentsize = 64, 56
    payload = filler + b"".join(raw + filler for raw in records)
    if not payload:
        payload = bytes(8)
    entry = phoff + phentsize
    total = entry + len(payload)
    header = bytearray(64)
    header[:4] = b"\x7fELF"
    header[4], header[5], header[6] = 2, 1, 1
    struct.pack_into(
        "<HHIQQQIHHHHHH", header, 16,
        3, 62, 1, entry, phoff, 0, 0, 64, phentsize, 1, 64, 0, 0,
    )
    program = struct.pack(
        "<IIQQQQQQ", 1, 5, 0, 0, 0, total, total, 0x1000,
    )
    return bytes(header) + program + payload


def pe(*records):
    """A PE32+ AMD64 image whose .rdata section holds ``records``."""
    return pe_image(marker=b"".join(records))


def macho(*records, cputype=CPU_ARM64, filler=b"synthetic __const bytes\n"):
    """A loadable thin 64-bit Mach-O executable holding ``records``.

    The image has a bounded __TEXT executable segment with one __text section
    and an LC_MAIN entry point inside the file-backed __TEXT payload.
    """
    payload = filler + b"".join(raw + filler for raw in records)
    if not payload:
        payload = bytes(8)
    segment_size = 72 + 80
    main_size = 24
    commands_size = segment_size + main_size
    entryoff = 32 + commands_size
    total = entryoff + len(payload)
    vmaddr = 0x100000000
    header = MH_MAGIC_64 + struct.pack(
        "<iiIIIII", cputype, 0, 2, 2, commands_size, 0, 0)
    segment = struct.pack(
        "<II16sQQQQiiII", 0x19, segment_size, b"__TEXT".ljust(16, b"\0"),
        vmaddr, total, 0, total, 5, 5, 1, 0)
    section = struct.pack(
        "<16s16sQQIIIIIIII", b"__text".ljust(16, b"\0"),
        b"__TEXT".ljust(16, b"\0"), vmaddr + entryoff, len(payload),
        entryoff, 2, 0, 0, 0x80000400, 0, 0, 0)
    main = struct.pack("<IIQQ", 0x80000028, main_size, entryoff, 0)
    return header + segment + section + main + payload


def fat(*slices, magic64=False, align=0x1000, gap=b""):
    """A universal Mach-O of ``slices``: ``(cputype, thin image bytes)`` pairs.

    Each slice starts on an ``align`` boundary; ``gap`` is written between the
    fat header and the first slice, outside every slice.
    """
    entry = 32 if magic64 else 20
    header_end = 8 + entry * len(slices)
    first = -(-(header_end + len(gap)) // align) * align
    out = bytearray(struct.pack(">II", 0xCAFEBABF if magic64 else 0xCAFEBABE, len(slices)))
    offsets, at = [], first
    for _, image in slices:
        offsets.append(at)
        at = -(-(at + len(image)) // align) * align
    for (cputype, image), offset in zip(slices, offsets):
        if magic64:
            out += struct.pack(">iiQQII", cputype, 0, offset, len(image), 12, 0)
        else:
            out += struct.pack(">iiIII", cputype, 0, offset, len(image), 12)
    out += gap
    for (_, image), offset in zip(slices, offsets):
        out += bytes(offset - len(out))
        out += image
    return bytes(out)
