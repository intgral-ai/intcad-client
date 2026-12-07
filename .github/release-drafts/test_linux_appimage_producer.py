from pathlib import Path
import tempfile
import unittest

import linux_appimage_producer as appimage
from test_linux_format_readback import pin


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
            with self.assertRaisesRegex(appimage.Refused, "SquashFS"):
                appimage.check_image(candidate, len(runtime) - 1)
