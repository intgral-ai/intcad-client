from pathlib import Path
import struct
import tempfile
import unittest

import linux_appimage_producer as appimage
from test_linux_format_readback import pin


def synthetic_appimage(*, update_name=".upd_info", update_count=1,
                       update_content=None, update_size=None,
                       update_offset=None, extra_tail=1024,
                       machine=62, elf_class=2, update_type=1):
    """Build a small ELF64 x86_64 executable carrying .upd_info sections.

    The program header and entry point satisfy the production executable
    checks; the section header table is complete and bounds-checked.
    """
    if update_content is None:
        encoded = appimage.UPDATE_INFO.encode("ascii")
        update_content = encoded + b"\0" * (appimage.MAX_UPDATE_INFO_BYTES - len(encoded))
    update_offset = 0x200 if update_offset is None else update_offset
    update_size = len(update_content) if update_size is None else update_size
    names = b"\0" + update_name.encode("ascii") + b"\0.shstrtab\0"
    name_offset = 1
    strtab_offset = (update_offset + len(update_content) + 7) & ~7
    strtab_name_offset = 1 + len(update_name) + 1
    shoff = (strtab_offset + len(names) + 7) & ~7
    shnum = 2 + update_count
    size = max(shoff + shnum * 64, update_offset + len(update_content) + extra_tail)
    raw = bytearray(size)
    raw[:16] = b"\x7fELF" + bytes([elf_class, 1, 1]) + bytes(9)
    struct.pack_into("<HHIQQQIHHHHHH", raw, 16,
                     2, machine, 1, 0x400000 + 64, 64, shoff, 0,
                     64, 56, 1, 64, shnum, shnum - 1)
    # One executable PT_LOAD covering the whole image.
    struct.pack_into("<IIQQQQQQ", raw, 64,
                     1, 5, 0, 0x400000, 0x400000, size, size, 0x1000)
    raw[update_offset:update_offset + len(update_content)] = update_content
    raw[strtab_offset:strtab_offset + len(names)] = names

    def header(index, name, kind, offset, length):
        struct.pack_into("<IIQQQQIIQQ", raw, shoff + index * 64,
                         name, kind, 3 if kind == 1 else 0, 0,
                         offset, length, 0, 0, 1, 0)

    for index in range(1, 1 + update_count):
        header(index, name_offset, update_type, update_offset, update_size)
    header(shnum - 1, strtab_name_offset, 3, strtab_offset, len(names))
    return bytes(raw)


def update_header_offset(raw, index=1, field=24):
    shoff = struct.unpack_from("<Q", raw, 40)[0]
    return shoff + index * 64 + field


class AppImageProducerTests(unittest.TestCase):
    def test_readback_checks_exact_files_and_refuses_replaced_binary(self):
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            root = work / "readback"
            binary = root / "usr/bin/intcad"
            binary.parent.mkdir(parents=True)
            raw = b"original"
            binary.write_bytes(raw)
            binary.chmod(0o755)
            expected = {"usr/bin/intcad": {"size": len(raw), "mode": "0755", "sha256": pin(raw)}}
            appimage.verify_appdir(root, expected, work / "verified")
            binary.write_bytes(b"modified")
            with self.assertRaisesRegex(appimage.Refused, "member bytes"):
                appimage.verify_appdir(root, expected, work / "second")

    def test_readback_requires_type_two_image_at_the_approved_runtime_boundary(self):
        with tempfile.TemporaryDirectory() as temporary:
            candidate = Path(temporary) / "test.AppImage"
            runtime = b"\x7fELF" + bytes(4) + b"AI\x02" + bytes(53)
            candidate.write_bytes(runtime + b"hsqs")
            appimage.check_image(candidate, len(runtime))
            # The file system's own creation time is the release time.
            epoch = 1797206400
            candidate.write_bytes(runtime + b"hsqs" + bytes(4) + epoch.to_bytes(4, "little"))
            appimage.check_image(candidate, len(runtime), epoch)
            with self.assertRaisesRegex(appimage.Refused, "creation time"):
                appimage.check_image(candidate, len(runtime), epoch + 1)
            with self.assertRaisesRegex(appimage.Refused, "SquashFS"):
                appimage.check_image(candidate, len(runtime) - 1)

    def test_update_info_reader_accepts_nul_padded_section(self):
        raw = synthetic_appimage()
        self.assertEqual(appimage.read_update_info(raw), appimage.UPDATE_INFO)
        # The smallest accepted section carries the text and one NUL terminator.
        minimal = synthetic_appimage(
            update_content=appimage.UPDATE_INFO.encode("ascii") + b"\0")
        self.assertEqual(appimage.read_update_info(minimal), appimage.UPDATE_INFO)

    def test_update_info_reader_refuses_section_shape_differences(self):
        def expect(label, raw, pattern):
            with self.subTest(label=label), self.assertRaisesRegex(appimage.Refused, pattern):
                appimage.read_update_info(raw)

        expect("missing", synthetic_appimage(update_name=".other_info"),
               r"no \.upd_info section")
        expect("zero", synthetic_appimage(update_count=0),
               r"no \.upd_info section")
        expect("duplicate", synthetic_appimage(update_count=2),
               r"duplicate \.upd_info sections")
        expect("oversized", synthetic_appimage(update_size=1025),
               r"oversized")
        raw = bytearray(synthetic_appimage())
        struct.pack_into("<Q", raw, update_header_offset(raw, field=24), len(raw) - 8)
        struct.pack_into("<Q", raw, update_header_offset(raw, field=32), 64)
        expect("section beyond EOF", bytes(raw), r"truncated")
        expect("no NUL terminator",
               synthetic_appimage(update_content=appimage.UPDATE_INFO.encode("ascii")),
               r"truncated")
        expect("short content",
               synthetic_appimage(update_content=appimage.UPDATE_INFO.encode("ascii")[:-1]),
               r"truncated")
        expect("wrong prefix",
               synthetic_appimage(update_content=b"X" + appimage.UPDATE_INFO.encode("ascii")[1:] + b"\0" * 900),
               r"content")
        expect("non-NUL padding",
               synthetic_appimage(
                   update_content=appimage.UPDATE_INFO.encode("ascii") + b"\0" * 10 + b"X" + b"\0" * 889),
               r"content")

    def test_update_info_reader_requires_a_progbits_section(self):
        for label, kind in (("nobits", 8), ("null", 0), ("strtab", 3)):
            with self.subTest(label=label), self.assertRaisesRegex(
                    appimage.Refused, r"PROGBITS"):
                appimage.read_update_info(synthetic_appimage(update_type=kind))

    def test_update_info_reader_refuses_malformed_elf(self):
        def expect(label, raw, pattern):
            with self.subTest(label=label), self.assertRaisesRegex(appimage.Refused, pattern):
                appimage.read_update_info(raw)

        raw = bytearray(synthetic_appimage())
        raw[4] = 1
        expect("wrong class", bytes(raw), r"ELF64")
        raw = bytearray(synthetic_appimage())
        struct.pack_into("<H", raw, 18, 3)
        expect("wrong machine", bytes(raw), r"x86_64")
        raw = bytearray(synthetic_appimage())
        struct.pack_into("<Q", raw, 40, len(raw) + 64)
        expect("section table beyond EOF", bytes(raw), r"section headers")
        raw = bytearray(synthetic_appimage())
        struct.pack_into("<H", raw, 58, 48)
        expect("wrong section header size", bytes(raw), r"section headers")
        raw = bytearray(synthetic_appimage())
        struct.pack_into("<H", raw, 60, 0)
        expect("no section headers", bytes(raw), r"section headers")
        raw = bytearray(synthetic_appimage())
        struct.pack_into("<H", raw, 62, 0xffff)
        expect("extended shstrndx", bytes(raw), r"section headers")
        # A shstrtab header that points out of bounds.
        raw = bytearray(synthetic_appimage())
        shoff = struct.unpack_from("<Q", raw, 40)[0]
        shstrndx = struct.unpack_from("<H", raw, 62)[0]
        struct.pack_into("<Q", raw, shoff + shstrndx * 64 + 24, len(raw))
        expect("shstrtab beyond EOF", bytes(raw), r"section")
        expect("not ELF", b"not an ELF image" * 20, r"ELF")


if __name__ == "__main__":
    unittest.main()
