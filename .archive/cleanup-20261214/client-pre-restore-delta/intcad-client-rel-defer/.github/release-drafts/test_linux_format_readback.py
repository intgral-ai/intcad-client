import hashlib
import io
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import unittest

import linux_format_readback as readback


def pin(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


class LinuxFormatReadbackTests(unittest.TestCase):
    def test_rpm_cpio_refuses_changed_binary_and_requires_exact_member_set(self):
        def newc(name, raw, mode):
            path = name.encode() + b"\0"
            fields = [1, mode, 0, 0, 1, 0, len(raw), 0, 0, 0, 0, len(path), 0]
            header = b"070701" + "".join(f"{value:08x}" for value in fields).encode()
            return header + path + b"\0" * (-(len(header) + len(path)) % 4) + raw + b"\0" * (-len(raw) % 4)

        expected = {"bin/intcad": {"sha256": pin(b"exact"), "size": 5, "mode": "0755"}}
        trailer = newc("TRAILER!!!", b"", 0)
        readback.verify_rpm_data(io.BytesIO(newc("./usr/bin/intcad", b"exact", 0o100755) + trailer),
                                 expected)
        for data, error in ((newc("./usr/bin/intcad", b"wrong", 0o100755), "digest"),
                            (newc("./usr/bin/extra", b"exact", 0o100755), "unexpected"),
                            (b"", "missing")):
            with self.subTest(error=error), self.assertRaisesRegex(readback.Refused, error):
                readback.verify_rpm_data(io.BytesIO(data + trailer), expected)

    @unittest.skipUnless(shutil.which("dpkg-deb"), "needs the offline Jammy dpkg-deb")
    def test_real_deb_data_roundtrip_without_installing(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            stage, package = root / "stage", root / "fixture.deb"
            (stage / "DEBIAN").mkdir(parents=True)
            (stage / "DEBIAN/control").write_text(
                "Package: intcad-readback-fixture\nVersion: 0.0.1\nArchitecture: amd64\n"
                "Maintainer: Offline test <test@example.invalid>\nDescription: Test only\n")
            binary = stage / "usr/bin/intcad"
            binary.parent.mkdir(parents=True)
            raw = b"not an executable; byte-only test"
            binary.write_bytes(raw)
            binary.chmod(0o755)
            subprocess.run(["dpkg-deb", "--root-owner-group", "--build", stage, package],
                           check=True, timeout=20, capture_output=True)
            archive = subprocess.check_output(["dpkg-deb", "--fsys-tarfile", package], timeout=20)
            readback.verify_deb_data(io.BytesIO(archive), {
                "bin/intcad": {"sha256": pin(raw), "size": len(raw), "mode": "0755"},
            })

    def test_bad_tool_digest_never_creates_an_executable_copy(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source, destination = root / "tool", root / "pinned"
            source.write_bytes(b"tool fixture")
            with self.assertRaisesRegex(readback.Refused, "tool digest"):
                readback.copy_pinned_tool(source, destination, pin(b"different"), executable=True)
            self.assertFalse(destination.exists())
            readback.copy_pinned_tool(source, destination, pin(b"tool fixture"), executable=True)
            self.assertEqual(destination.read_bytes(), b"tool fixture")
            self.assertEqual(destination.stat().st_mode & 0o777, 0o500)

    def test_deb_data_readback_rejects_substituted_binary(self):
        expected = {"bin/intcad": {"sha256": pin(b"ELF fixture"), "size": 11, "mode": "0755"}}
        for raw in (b"ELF fixture", b"ELF changed"):
            with self.subTest(raw=raw):
                archive = io.BytesIO()
                with tarfile.open(fileobj=archive, mode="w") as tar:
                    item = tarfile.TarInfo("./usr/bin/intcad")
                    item.size, item.mode = len(raw), 0o755
                    tar.addfile(item, io.BytesIO(raw))
                archive.seek(0)
                if raw == b"ELF fixture":
                    readback.verify_deb_data(archive, expected)
                else:
                    with self.assertRaisesRegex(readback.Refused, "digest mismatch"):
                        readback.verify_deb_data(archive, expected)
