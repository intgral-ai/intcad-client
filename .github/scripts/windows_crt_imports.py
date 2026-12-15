"""Name the DLLs an x64 Windows executable loads, from its bytes alone.

This is control code. It reads the import and delay-load directories of a
PE32+ AMD64 image with bounded reads, never runs the image, and refuses any
image it cannot account for. A caller that holds pinned bytes can therefore
rely on the result even though a candidate build produced them.
"""
from __future__ import annotations

import re
import struct


# +crt-static (MSVC /MT) links libucrt, libvcruntime, libcmt and libcpmt into
# the image. The dynamic runtime (/MD) instead imports vcruntime<version>.dll
# (vcruntime.lib), msvcp<version>.dll (msvcprt.lib) and the Universal CRT,
# ucrtbase.dll, which ucrt.lib reaches through its api-ms-win-crt-* API set
# forwarders. Debug builds add a "d" (vcruntime140d.dll, ucrtbased.dll).
# https://learn.microsoft.com/en-us/cpp/c-runtime-library/crt-library-features
# https://learn.microsoft.com/en-us/cpp/windows/universal-crt-deployment
# Any of these in an executable means +crt-static did not take effect; the
# Rust reference says to inspect the binary for that reason
# (https://doc.rust-lang.org/reference/linkage.html#static-and-dynamic-c-runtimes).
# The rest of the VC++ redistributable is refused too, since a clean machine
# lacks it just the same: vccorlib, concrt, vcamp and vcomp, MFC (mfc, mfcm)
# and the pre-2015 CRT msvcr<version>
# (https://learn.microsoft.com/en-us/cpp/windows/determining-which-dlls-to-redistribute).
# Windows ships msvcrt.dll, msvcp_win.dll and the VC 6 msvcp60.dll and
# mfc42*.dll itself, so msvcp and mfc match only from version 70 (VS .NET).
# The api-ms-win-core-* sets are Windows itself; Rust std imports them either
# way. Names match by prefix, so a name without the .dll extension matches too.
VC_RUNTIME_PREFIXES = ("vcruntime", "ucrtbase", "api-ms-win-crt-",
                       "vccorlib", "concrt", "vcamp", "vcomp")
VC_RUNTIME_PATTERN = re.compile(r"msvcr[0-9]")
VERSIONED_PATTERN = re.compile(r"(?:msvcp|mfcm?)([0-9]+)")
FIRST_VERSIONED_RELEASE = 70

AMD64 = 0x8664
PE32_PLUS = 0x20B
IMPORT_DIRECTORY = 1
LOAD_CONFIG_DIRECTORY = 10
DELAY_IMPORT_DIRECTORY = 13
RAW_DATA_ALIGNMENT = 0x200
# IMAGE_LOAD_CONFIG_DIRECTORY64.CHPEMetadataPointer follows DynamicValueRelocTable,
# which follows GuardLongJumpTargetCount at 184 (PE format, Load Configuration
# Layout; https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-image_load_config_directory64).
CHPE_METADATA_AT = 200
MAX_PE_OFFSET = 64 * 1024
MAX_SECTIONS = 96  # The Windows loader's limit (PE format, COFF File Header).
MAX_DIRECTORIES = 16
MAX_DESCRIPTORS = 4096
MAX_NAME_BYTES = 256
IMPORT_DESCRIPTOR_BYTES, IMPORT_NAME_AT = 20, 12
DELAY_DESCRIPTOR_BYTES, DELAY_NAME_AT = 32, 4
DELAY_RVA_BASED = 1


class MalformedImage(ValueError):
    """The bytes are not a plain PE32+ AMD64 image whose imports can be read."""


def _require(condition, message):
    if not condition:
        raise MalformedImage(message)


class _Image:
    def __init__(self, stream):
        self.stream = stream
        stream.seek(0, 2)
        self.length = stream.tell()
        _require(self.read(0, 2) == b"MZ", "missing MZ header")
        pe = struct.unpack("<I", self.read(0x3C, 4))[0]
        _require(0x40 <= pe <= MAX_PE_OFFSET, "PE header offset out of range")
        _require(self.read(pe, 4) == b"PE\0\0", "missing PE signature")
        machine, sections, _, _, _, optional_size, _ = struct.unpack("<HHIIIHH", self.read(pe + 4, 20))
        _require(machine == AMD64, "not an AMD64 image")
        _require(1 <= sections <= MAX_SECTIONS, "section count out of range")
        _require(optional_size >= 112, "optional header too small")
        optional = self.read(pe + 24, optional_size)
        _require(struct.unpack_from("<H", optional)[0] == PE32_PLUS, "not a PE32+ image")
        count = struct.unpack_from("<I", optional, 108)[0]
        _require(count <= MAX_DIRECTORIES and 112 + 8 * count <= optional_size,
                 "data directories outside the optional header")
        self.directories = [struct.unpack_from("<II", optional, 112 + 8 * index)
                            for index in range(count)]
        table = self.read(pe + 24 + optional_size, 40 * sections)
        self.spans, end = [], 0
        for index in range(sections):
            virtual_size, address, raw_size, raw_at = struct.unpack_from("<IIII", table, 40 * index + 8)
            # The loader reads a section from PointerToRawData rounded down to
            # a 0x200 boundary (https://github.com/corkami/docs/blob/master/PE/PE.md#pointertorawdata).
            raw_at &= ~(RAW_DATA_ALIGNMENT - 1)
            extent = virtual_size or raw_size
            _require(address >= end, "sections overlap or are out of order")
            end = address + extent
            _require(raw_size == 0 or raw_at + raw_size <= self.length, "section data outside the file")
            # Only bytes that are both in the file and mapped by the loader.
            mapped = min(virtual_size, raw_size) if virtual_size else raw_size
            self.spans.append((address, mapped, raw_at))

    def read(self, offset, size):
        _require(0 <= offset and offset + size <= self.length, "PE structure outside the file")
        self.stream.seek(offset)
        data = self.stream.read(size)
        _require(len(data) == size, "short read")
        return data

    def span(self, rva):
        for address, mapped, raw_at in self.spans:
            if address <= rva < address + mapped:
                return address + mapped - rva, raw_at + rva - address
        raise MalformedImage("RVA outside the section data")

    def at(self, rva, size):
        available, offset = self.span(rva)
        _require(size <= available, "PE structure crosses a section end")
        return self.read(offset, size)

    def name(self, rva):
        available, offset = self.span(rva)
        data = self.read(offset, min(available, MAX_NAME_BYTES))
        end = data.find(b"\0")
        _require(end > 0, "empty or unterminated DLL name")
        _require(all(0x20 <= byte < 0x7F for byte in data[:end]), "DLL name is not printable ASCII")
        return data[:end].decode("ascii")

    def directory(self, index):
        """Return a data directory's RVA, or 0 where the image has none."""
        return self.directories[index][0] if index < len(self.directories) else 0

    def require_plain_x64(self):
        """Refuse an ARM64EC image, or any other with CHPE hybrid metadata.

        ARM64EC code links into an image whose Machine is AMD64; only a
        non-zero CHPEMetadataPointer in its load configuration tells it apart
        (https://lief.re/blog/2025-02-16-arm64ec-pe-support/). Its code is
        ARM64, which x64 Windows cannot run.
        """
        rva = self.directory(LOAD_CONFIG_DIRECTORY)
        if not rva:
            return
        size = struct.unpack("<I", self.at(rva, 4))[0]
        if size >= CHPE_METADATA_AT + 8:
            pointer = struct.unpack("<Q", self.at(rva + CHPE_METADATA_AT, 8))[0]
            _require(not pointer, "ARM64EC or other hybrid image")

    def table(self, directory, size, name_at):
        """Yield each descriptor up to the empty one that ends the table."""
        rva = self.directory(directory)
        if not rva:
            return
        for index in range(MAX_DESCRIPTORS):
            entry = self.at(rva + size * index, size)
            if not struct.unpack_from("<I", entry, name_at)[0]:
                _require(not any(entry), "descriptor table does not end with an empty entry")
                return
            yield entry
        raise MalformedImage("too many import descriptors")


def dll_imports(stream):
    """Return (imports, delay_imports): the DLL names an image loads, in table order."""
    image = _Image(stream)
    image.require_plain_x64()
    imports = tuple(image.name(struct.unpack_from("<I", entry, IMPORT_NAME_AT)[0])
                    for entry in image.table(IMPORT_DIRECTORY, IMPORT_DESCRIPTOR_BYTES,
                                             IMPORT_NAME_AT))
    delayed = []
    for entry in image.table(DELAY_IMPORT_DIRECTORY, DELAY_DESCRIPTOR_BYTES, DELAY_NAME_AT):
        # MSVC can delay-load the CRT DLL (/DELAYLOAD), which would fail on
        # first call instead of at start-up. Only the RVA-based form that
        # VC 7.0 and later emit is read; the older pointer form is refused.
        _require(struct.unpack_from("<I", entry)[0] == DELAY_RVA_BASED,
                 "delay-load descriptor is not RVA based")
        delayed.append(image.name(struct.unpack_from("<I", entry, DELAY_NAME_AT)[0]))
    return imports, tuple(delayed)


def is_vc_runtime(name):
    """Report whether a DLL name belongs to the VC++ redistributable."""
    base = name.replace("/", "\\").rsplit("\\", 1)[-1].lower()
    versioned = VERSIONED_PATTERN.match(base)
    return (base.startswith(VC_RUNTIME_PREFIXES) or bool(VC_RUNTIME_PATTERN.match(base))
            or bool(versioned and int(versioned.group(1)) >= FIRST_VERSIONED_RELEASE))


def vc_runtime_imports(path):
    """Return the runtime DLLs the image at path imports or delay-loads."""
    with open(path, "rb") as stream:
        imports, delayed = dll_imports(stream)
    return tuple(name for name in imports + delayed if is_vc_runtime(name))
