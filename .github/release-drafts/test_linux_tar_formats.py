import hashlib
import io
from pathlib import Path
import shutil
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import linux_tar_formats as formats


def pin(raw, mode="0755"):
    return {"size": len(raw), "sha256": "sha256:" + hashlib.sha256(raw).hexdigest(), "mode": mode}


class ArchPackageReadbackTests(unittest.TestCase):
    def test_arch_tar_requires_exact_package_metadata_and_binary_bytes(self):
        expected = {".PKGINFO": pin(b"pkgname = intcad\n", "0644"),
                    "usr/bin/intcad": pin(b"release binary")}
        for content, success in ((b"release binary", True), (b"changed binary", False)):
            with self.subTest(success=success):
                archive = io.BytesIO()
                with tarfile.open(fileobj=archive, mode="w") as output:
                    for name, raw in ((".PKGINFO", b"pkgname = intcad\n"),
                                      ("usr/bin/intcad", content)):
                        entry = tarfile.TarInfo(name)
                        entry.size = len(raw)
                        entry.mode = int(expected[name]["mode"], 8)
                        output.addfile(entry, io.BytesIO(raw))
                archive.seek(0)
                if success:
                    formats.verify_arch_payload(archive, expected)
                else:
                    with self.assertRaisesRegex(formats.Refused, "digest mismatch"):
                        formats.verify_arch_payload(archive, expected)


class FlatpakProducerTests(unittest.TestCase):
    def test_export_import_and_exact_metadata_readback_return_a_bundle(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stage = root / "stage"
            binary = stage / "bin/intcad"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b"same tar bytes")
            binary.chmod(0o755)
            inventory = {"bin/intcad": pin(binary.read_bytes())}
            assets = {name: root / name for name in ("flatpak", "ostree", "metadata")}
            assets["flatpak"].write_bytes(b"tool fixture")
            assets["ostree"].write_bytes(b"tool fixture")
            assets["metadata"].write_text(
                "[Application]\nname=ai.intgral.intcad\nruntime=org.gnome.Platform/x86_64/51\n"
                "sdk=org.gnome.Sdk/x86_64/51\ncommand=intcad\n")
            pins = {name: pin(path.read_bytes())["sha256"] for name, path in assets.items()}
            output = root / "intcad-0.1.4-linux-x86_64.flatpak"
            calls = []

            def runner(argv, *, cwd, **_kwargs):
                calls.append(argv)
                if argv[1] == "build-bundle":
                    Path(argv[-3]).write_bytes(b"private fixture bundle")
                if "checkout" in argv:
                    shutil.copytree(cwd / "build", argv[-1])

            with patch.object(formats.subprocess, "run", side_effect=runner):
                result = formats.produce_flatpak(stage, inventory, assets=assets, pins=pins, output=output)
            self.assertEqual(result, output)
            self.assertEqual(result.read_bytes(), b"private fixture bundle")
            self.assertEqual([argv[1] for argv in calls if Path(argv[0]).name == "flatpak"],
                             ["build-finish", "build-export", "build-bundle", "build-import-bundle"])
            self.assertTrue(any("checkout" in argv for argv in calls))
