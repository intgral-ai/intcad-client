"""Minimal PE32+ AMD64 images for the control test suites; no workflow loads this."""
from __future__ import annotations

import struct


FILE_ALIGNMENT = 0x200
SECTION_ALIGNMENT = 0x1000
SECTION_RVA = 0x1000
HEADERS = 0x200
PE_OFFSET = 0x40
OPTIONAL_OFFSET = PE_OFFSET + 24
OPTIONAL_SIZE = 240
SECTION_TABLE = OPTIONAL_OFFSET + OPTIONAL_SIZE
# What a Rust x86_64-pc-windows-msvc executable linked with +crt-static
# typically imports: Windows itself, and no C runtime DLL.
STATIC_CRT_IMPORTS = ("KERNEL32.dll", "ntdll.dll", "api-ms-win-core-synch-l1-2-0.dll",
                      "bcryptprimitives.dll")


LOAD_CONFIG_BYTES = 0x140
CHPE_METADATA_AT = 200


def pe_image(imports=STATIC_CRT_IMPORTS, delay_imports=(), *, marker=b"", chpe_metadata=None):
    """Return a structurally valid PE32+ AMD64 image with one .rdata section.

    Each DLL in ``imports`` gets an import descriptor with one by-name import;
    each in ``delay_imports`` gets an RVA-based delay-load descriptor. Both
    tables end with an empty entry, as a linker writes them. With
    ``chpe_metadata`` the image gets a 64-bit load configuration whose
    CHPEMetadataPointer is that value; a non-zero one marks an ARM64EC image.
    ``marker`` is appended to the section so two images can differ only in
    content. The image is not runnable: its entry point is not code.
    """
    body = bytearray()

    def reserve(size):
        body.extend(bytes(-len(body) % 8))
        offset = len(body)
        body.extend(bytes(size))
        return offset

    def put(raw):
        offset = reserve(len(raw))
        body[offset:offset + len(raw)] = raw
        return SECTION_RVA + offset

    import_table = reserve(20 * (len(imports) + 1)) if imports else None
    delay_table = reserve(32 * (len(delay_imports) + 1)) if delay_imports else None
    load_config = None
    if chpe_metadata is not None:
        load_config = reserve(LOAD_CONFIG_BYTES)
        struct.pack_into("<I", body, load_config, LOAD_CONFIG_BYTES)
        struct.pack_into("<Q", body, load_config + CHPE_METADATA_AT, chpe_metadata)
    hint_name = put(struct.pack("<H", 0) + b"Function\0")
    for index, name in enumerate(imports):
        lookup = put(struct.pack("<QQ", hint_name, 0))
        address = put(struct.pack("<QQ", hint_name, 0))
        struct.pack_into("<5I", body, import_table + 20 * index,
                         lookup, 0, 0, put(name.encode("ascii") + b"\0"), address)
    for index, name in enumerate(delay_imports):
        handle = put(bytes(8))
        address = put(bytes(16))
        lookup = put(struct.pack("<QQ", hint_name, 0))
        struct.pack_into("<8I", body, delay_table + 32 * index,
                         1, put(name.encode("ascii") + b"\0"), handle, address, lookup, 0, 0, 0)
    body.extend(marker)
    virtual_size = len(body)
    raw = bytes(body) + bytes(-len(body) % FILE_ALIGNMENT)

    optional = bytearray(OPTIONAL_SIZE)
    struct.pack_into("<HBBIIIII", optional, 0, 0x20B, 14, 0, 0, len(raw), 0, SECTION_RVA, SECTION_RVA)
    struct.pack_into("<QII", optional, 24, 0x140000000, SECTION_ALIGNMENT, FILE_ALIGNMENT)
    struct.pack_into("<6H", optional, 40, 6, 0, 0, 0, 6, 0)
    size_of_image = SECTION_RVA + -(-virtual_size // SECTION_ALIGNMENT) * SECTION_ALIGNMENT
    struct.pack_into("<III", optional, 56, size_of_image, HEADERS, 0)
    struct.pack_into("<HH", optional, 68, 3, 0x8160)
    struct.pack_into("<QQQQII", optional, 72, 0x100000, 0x1000, 0x100000, 0x1000, 0, 16)
    if imports:
        struct.pack_into("<II", optional, 112 + 8 * 1,
                         SECTION_RVA + import_table, 20 * (len(imports) + 1))
    if delay_imports:
        struct.pack_into("<II", optional, 112 + 8 * 13,
                         SECTION_RVA + delay_table, 32 * (len(delay_imports) + 1))
    if load_config is not None:
        struct.pack_into("<II", optional, 112 + 8 * 10, SECTION_RVA + load_config, LOAD_CONFIG_BYTES)
    headers = (b"MZ" + bytes(PE_OFFSET - 6) + struct.pack("<I", PE_OFFSET) + b"PE\0\0"
               + struct.pack("<HHIIIHH", 0x8664, 1, 0, 0, 0, OPTIONAL_SIZE, 0x22)
               + bytes(optional)
               + struct.pack("<8sIIIIIIHHI", b".rdata", virtual_size, SECTION_RVA, len(raw),
                             HEADERS, 0, 0, 0, 0, 0x40000040))
    return headers + bytes(HEADERS - len(headers)) + raw
