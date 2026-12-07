import hashlib
import io
import tarfile
import unittest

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
