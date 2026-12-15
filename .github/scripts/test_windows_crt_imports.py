import io
import struct
import tempfile
import unittest
from pathlib import Path

import windows_crt_imports as crt
from windows_pe_fixture import (OPTIONAL_OFFSET, PE_OFFSET, SECTION_RVA, SECTION_TABLE,
                                STATIC_CRT_IMPORTS, pe_image)


# What the dynamic C runtime (/MD) adds to a Rust MSVC executable.
DYNAMIC_CRT_IMPORTS = ("VCRUNTIME140.dll", "api-ms-win-crt-runtime-l1-1-0.dll",
                       "api-ms-win-crt-heap-l1-1-0.dll", "api-ms-win-crt-string-l1-1-0.dll")


def patched(image, offset, fmt, *values):
    data = bytearray(image)
    struct.pack_into(fmt, data, offset, *values)
    return bytes(data)


class CountingReader(io.BytesIO):
    def __init__(self, raw):
        super().__init__(raw)
        self.consumed = 0

    def read(self, size=-1):
        data = super().read(size)
        self.consumed += len(data)
        return data


class DllImportsTest(unittest.TestCase):
    def imports(self, raw):
        return crt.dll_imports(io.BytesIO(raw))

    def test_static_crt_image_names_only_windows_dlls(self):
        self.assertEqual(self.imports(pe_image()), (STATIC_CRT_IMPORTS, ()))
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "intcad.exe"
            path.write_bytes(pe_image())
            self.assertEqual(crt.vc_runtime_imports(path), ())

    def test_dynamic_crt_image_is_named_by_every_runtime_import(self):
        raw = pe_image(STATIC_CRT_IMPORTS[:1] + DYNAMIC_CRT_IMPORTS)
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "intcad.exe"
            path.write_bytes(raw)
            self.assertEqual(crt.vc_runtime_imports(path), DYNAMIC_CRT_IMPORTS)

    def test_delay_loaded_runtime_is_refused_like_a_static_import(self):
        raw = pe_image(STATIC_CRT_IMPORTS, ("VCRUNTIME140.dll", "USER32.dll"))
        self.assertEqual(self.imports(raw), (STATIC_CRT_IMPORTS, ("VCRUNTIME140.dll", "USER32.dll")))
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "intcad.exe"
            path.write_bytes(raw)
            self.assertEqual(crt.vc_runtime_imports(path), ("VCRUNTIME140.dll",))

    def test_refusal_list_is_the_dynamic_runtime_families_in_any_case(self):
        for name in ("VCRUNTIME140.dll", "vcruntime140_1.dll", "VCRUNTIME140D.DLL",
                     "MSVCP140.dll", "msvcp140_2.dll", "msvcp140_atomic_wait.dll",
                     "msvcp70.dll", "MSVCP120D.DLL",
                     "ucrtbase.dll", "UCRTBASED.DLL", "api-ms-win-crt-heap-l1-1-0.dll",
                     "API-MS-WIN-CRT-RUNTIME-L1-1-0.DLL", "vcruntime140"):
            with self.subTest(name=name):
                self.assertTrue(crt.is_vc_runtime(name))
        for name in ("KERNEL32.dll", "ntdll.dll", "api-ms-win-core-synch-l1-2-0.dll",
                     "api-ms-win-core-heap-l1-1-0.dll", "bcryptprimitives.dll", "USER32.dll",
                     "WS2_32.dll"):
            with self.subTest(name=name):
                self.assertFalse(crt.is_vc_runtime(name))

    def test_refusal_list_covers_every_vc_redistributable_family(self):
        for family, names in {
            "OpenMP": ("vcomp140.dll", "VCOMP140D.DLL", "vcomp120.dll"),
            "Concurrency Runtime": ("concrt140.dll", "CONCRT140D.dll"),
            "C++/CX runtime": ("vccorlib140.dll", "VCCORLIB140D.DLL"),
            "pre-2015 C runtime": ("msvcr120.dll", "MSVCR100.dll", "msvcr80.dll", "msvcr70.dll"),
            "MFC": ("mfc140.dll", "mfc140u.dll", "MFC140CHS.DLL", "mfc120ud.dll", "mfcm140u.dll"),
            "C++ AMP": ("vcamp140.dll", "VCAMP140D.dll"),
        }.items():
            for name in names:
                with self.subTest(family=family, name=name):
                    self.assertTrue(crt.is_vc_runtime(name))

    def test_dlls_that_ship_with_windows_stay_allowed(self):
        # Windows' own C and C++ runtimes and its legacy VC 6 copies are in
        # System32 on every supported release, so they are not refused.
        for name in ("msvcp_win.dll", "msvcp60.dll", "msvcrt.dll", "MSVCRT.DLL",
                     "mfc42.dll", "mfc42u.dll"):
            with self.subTest(name=name):
                self.assertFalse(crt.is_vc_runtime(name))

    def test_section_data_is_read_where_the_loader_maps_it(self):
        # The loader rounds PointerToRawData down to a 0x200 boundary, so a
        # section declared at 0x201 or 0x3FF is still read from 0x200.
        for pointer in (0x201, 0x3FF):
            with self.subTest(pointer=hex(pointer)):
                image = patched(pe_image(delay_imports=("USER32.dll",)), SECTION_TABLE + 20, "<I", pointer)
                self.assertEqual(self.imports(image), (STATIC_CRT_IMPORTS, ("USER32.dll",)))

    def test_refuses_an_arm64ec_image(self):
        self.assertEqual(self.imports(pe_image(chpe_metadata=0)), (STATIC_CRT_IMPORTS, ()))
        hybrid = pe_image(chpe_metadata=0x140003000)
        with self.assertRaisesRegex(crt.MalformedImage, "ARM64EC"):
            self.imports(hybrid)
        # A load configuration too short to hold the pointer has no CHPE metadata.
        directory = OPTIONAL_OFFSET + 112 + 8 * 10
        config = 0x200 + struct.unpack_from("<I", hybrid, directory)[0] - SECTION_RVA
        self.assertEqual(self.imports(patched(hybrid, config, "<I", 0x40)), (STATIC_CRT_IMPORTS, ()))
        with self.assertRaises(crt.MalformedImage):
            self.imports(patched(hybrid, directory, "<I", 0x9000))

    def test_reads_only_headers_and_import_tables(self):
        stream = CountingReader(pe_image(marker=bytes(8 * 1024 * 1024)))
        crt.dll_imports(stream)
        self.assertLess(stream.consumed, 64 * 1024)

    def test_refuses_images_it_cannot_account_for(self):
        image = pe_image(delay_imports=("USER32.dll",))
        directories = OPTIONAL_OFFSET + 112
        import_rva = struct.unpack_from("<I", image, directories + 8)[0]
        delay_rva = struct.unpack_from("<I", image, directories + 8 * 13)[0]
        name_rva = struct.unpack_from("<I", image, 0x200 + import_rva - SECTION_RVA + 12)[0]
        name_offset = 0x200 + name_rva - SECTION_RVA
        section_size = struct.unpack_from("<I", image, SECTION_TABLE + 8)[0]
        cases = {
            "empty": b"",
            "not MZ": b"ZM" + image[2:],
            "no PE signature": patched(image, PE_OFFSET, "<4s", b"PX\0\0"),
            "PE header outside the file": patched(image, 0x3C, "<I", len(image)),
            "ARM64 machine": patched(image, PE_OFFSET + 4, "<H", 0xAA64),
            "PE32 magic": patched(image, OPTIONAL_OFFSET, "<H", 0x10B),
            "no sections": patched(image, PE_OFFSET + 6, "<H", 0),
            "97 sections": patched(image, PE_OFFSET + 6, "<H", 97),
            "17 data directories": patched(image, OPTIONAL_OFFSET + 108, "<I", 17),
            "optional header too small": patched(image, PE_OFFSET + 20, "<H", 112),
            "truncated section data": image[:-0x200],
            "import table outside every section": patched(image, directories + 8, "<I", 0x9000),
            "import table in the zero-filled tail": patched(
                image, directories + 8, "<I", SECTION_RVA + section_size - 4),
            "unterminated DLL name": image[:name_offset] + b"A" * 300 + image[name_offset + 300:],
            "empty DLL name": patched(image, name_offset, "<B", 0),
            "non-ASCII DLL name": patched(image, name_offset, "<B", 0xC3),
            "non-empty import terminator": patched(
                image, 0x200 + import_rva - SECTION_RVA + 20 * len(STATIC_CRT_IMPORTS), "<I", 1),
            "pointer-based delay descriptor": patched(image, 0x200 + delay_rva - SECTION_RVA, "<I", 0),
            "reserved delay attribute": patched(image, 0x200 + delay_rva - SECTION_RVA, "<I", 3),
        }
        for label, raw in cases.items():
            with self.subTest(label=label):
                with self.assertRaises(crt.MalformedImage):
                    self.imports(raw)

    def test_refuses_more_import_descriptors_than_the_bound(self):
        image = pe_image(tuple(f"lib{index}.dll" for index in range(crt.MAX_DESCRIPTORS + 1)))
        with self.assertRaises(crt.MalformedImage):
            self.imports(image)

    def test_refuses_overlapping_sections(self):
        image = bytearray(pe_image())
        struct.pack_into("<H", image, PE_OFFSET + 6, 2)
        image[SECTION_TABLE + 40:SECTION_TABLE + 80] = image[SECTION_TABLE:SECTION_TABLE + 40]
        with self.assertRaises(crt.MalformedImage):
            self.imports(bytes(image))


if __name__ == "__main__":
    unittest.main()
