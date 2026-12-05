import json
from pathlib import Path
from subprocess import CompletedProcess, CalledProcessError
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch


class SeedVolumeTests(unittest.TestCase):
    def test_volume_uses_only_verified_verity_mount_and_cleans_up(self):
        try:
            import desktop_cache_seed_volume as volume
        except ModuleNotFoundError:
            self.fail("missing bounded verity seed volume")
        for case in ("success", "wrong-file", "wrong-flags", "mount-failed", "mount-ambiguous",
                     "ambiguous-foreign", "probe-failed"):
            with self.subTest(case=case), TemporaryDirectory() as root:
                scratch = Path(root)
                seen = []
                mounted = False

                def run(argv, **kwargs):
                    nonlocal mounted
                    seen.append(tuple(argv))
                    if any(tool in argv for tool in ("/usr/bin/mount", "/usr/bin/install", "/usr/bin/umount")):
                        self.assertIsNone(kwargs["timeout"], "sudo must not be killed ahead of its mutating child")
                    if argv[0] == "/usr/sbin/mkfs.ext4":
                        image = Path(argv[-1])
                        self.assertEqual(image.stat().st_size, 64 * 1024 * 1024)
                        self.assertIn("verity", argv)
                    elif "/usr/bin/mount" in argv:
                        if case == "mount-failed":
                            raise CalledProcessError(32, argv)
                        mounted = True
                        if case in ("mount-ambiguous", "ambiguous-foreign"):
                            raise CalledProcessError(32, argv)
                    elif argv[0] == "/usr/bin/findmnt":
                        if not mounted:
                            raise CalledProcessError(1, argv, output=b"", stderr=b"")
                        flags = "rw,nosuid,nodev,noexec" if case != "wrong-flags" else "rw"
                        return CompletedProcess(argv, 0, json.dumps({"filesystems": [{
                            "target": str(scratch / "volume"), "source": "/dev/loop5", "fstype": "ext4",
                            "options": flags,
                        }]}).encode())
                    elif "/usr/sbin/losetup" in argv:
                        backing = scratch / ("other.ext4" if case in ("wrong-file", "ambiguous-foreign") else "seed.ext4")
                        return CompletedProcess(argv, 0, json.dumps({"loopdevices": [{
                            "name": "/dev/loop5", "back-file": str(backing),
                        }]}).encode())
                    elif "/usr/bin/umount" in argv:
                        mounted = False
                    return CompletedProcess(argv, 0, b"")

                def use():
                    with volume.seed_volume(scratch) as seeds:
                        self.assertTrue(mounted)
                        self.assertEqual(seeds, scratch / "volume" / "seeds")
                        if case == "probe-failed":
                            raise ValueError("probe failed")
                        self.assertEqual(case, "success")

                with patch.object(volume.subprocess, "run", side_effect=run):
                    if case == "success":
                        use()
                    else:
                        with self.assertRaises((ValueError, CalledProcessError)):
                            use()
                unmount = [argv for argv in seen if "/usr/bin/umount" in argv]
                foreign = case in ("wrong-file", "ambiguous-foreign")
                self.assertEqual(len(unmount), 0 if foreign or case == "mount-failed" else 1)
                if unmount:
                    self.assertEqual(unmount[0][-1], str(scratch / "volume"))
                    self.assertNotIn("-l", unmount[0])
                self.assertEqual(mounted, foreign)
                self.assertEqual((scratch / "seed.ext4").exists(), foreign)
