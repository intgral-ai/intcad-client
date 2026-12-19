import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import desktop_build_native as native


def sha(path):
    return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()


class NativePayloadTest(unittest.TestCase):
    def test_windows_and_macos_payloads_keep_the_exact_smoked_binary_bytes(self):
        for label in ("windows-2025", "macos-15"):
            with self.subTest(label=label), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                _, _, _, target, suffix = native.NATIVE[label]
                files = native.release_binaries(root / "target", target, suffix)
                for path in files:
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(path.name.encode())
                out = root / "sealed"
                with patch.object(native.subprocess, "run", side_effect=AssertionError("no compile")):
                    pins = native.stage_packaging_binaries(files, out)
                self.assertEqual(pins, {
                    path.name: {"sha256": sha(path), "bytes": path.stat().st_size}
                    for path in files
                })
                archive = root / "transport.zip"
                with ZipFile(archive, "w") as payload:
                    for path in out.iterdir():
                        payload.write(path, path.name)
                with archive.open("rb") as stream:
                    native.verify_packaging_zip(stream, target, pins)

                # A substituted binary of the same size must not reach an installer.
                with ZipFile(archive, "w") as payload:
                    for path in out.iterdir():
                        data = path.read_bytes()
                        payload.writestr(path.name, bytes([data[0] ^ 1]) + data[1:])
                with archive.open("rb") as stream, self.assertRaisesRegex(
                        native.policy.PolicyError, "native package payload digest mismatch"):
                    native.verify_packaging_zip(stream, target, pins)
