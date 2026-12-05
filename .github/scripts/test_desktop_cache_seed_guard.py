import hashlib
from pathlib import Path
import tempfile
import unittest

import desktop_cache_seed_guard as guard


class SeedGuardTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.cache = self.root / "cache"
        self.key = "ab2" + "3" * 61
        self.item = self.cache / "a/b" / self.key
        self.item.parent.mkdir(parents=True)
        self.content = b"seed fixture"
        self.item.write_bytes(self.content)
        self.sha = hashlib.sha256(self.content).hexdigest()

    def test_guard_keeps_bytes_but_allows_times_and_separate_new_file(self):
        try:
            mounts = guard.protect_seed(self.cache, {self.key: self.sha})
        except guard.VerityUnsupported as error:
            self.skipTest(str(error))
        self.assertEqual(list(mounts.values()), ["/cache", "/cache/a", "/cache/a/b", f"/cache/a/b/{self.key}"])
        self.assertEqual(self.item.read_bytes(), self.content)
        with self.assertRaises(PermissionError):
            self.item.open("r+b")
        import os
        os.utime(self.item, ns=(1000000000, 1000000000))
        self.assertEqual(self.item.stat().st_mtime_ns, 1000000000)
        (self.cache / "unrelated").write_bytes(b"new file")

    def test_wrong_digest_or_unlisted_item_prevents_guard(self):
        with self.assertRaisesRegex(ValueError, "seed bytes"):
            guard.protect_seed(self.cache, {self.key: "0" * 64})
        (self.cache / "extra").write_bytes(b"unlisted")
        with self.assertRaisesRegex(ValueError, "seed set"):
            guard.protect_seed(self.cache, {self.key: self.sha})

    def test_seed_layout_never_accepts_symlinks(self):
        alternate = self.root / "outside"
        self.item.rename(alternate)
        self.item.symlink_to(alternate)
        with self.assertRaisesRegex(ValueError, "seed entry"):
            guard.protect_seed(self.cache, {self.key: self.sha})
