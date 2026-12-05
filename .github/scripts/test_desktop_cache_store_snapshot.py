import unittest

import desktop_cache_store_snapshot as snapshot
from desktop_cache_transfer import TransferError


KEY = "bcd" + "0" * 61
ROOT = "/cache-new"
TEMP = ROOT + "/.sccachetmpProbe"
FINAL = f"{ROOT}/b/c/{KEY}"
WRITE = rf'write(14<{TEMP}>, "PK\3\4\377", 5) = 5'
RENAME = f'renameat(AT_FDCWD</>, "{TEMP}", AT_FDCWD</>, "{FINAL}") = 0'
CLOSE = f'close(14<{FINAL}>) = 0'


class StoreSnapshotTests(unittest.TestCase):
    def detach(self, rows, size=5):
        observed = snapshot.StoreSnapshot(ROOT, KEY)
        for step, pid, text in rows:
            observed.observe(step, pid, text)
        return observed.detach(expected_bytes=size, opened_after=10, sealed_before=20,
                               is_daemon_thread=lambda pid: pid == 12)

    def test_only_full_daemon_bytes_after_commit_become_detached_snapshot(self):
        self.assertEqual(self.detach([(12, 12, WRITE), (13, 12, RENAME), (14, 12, CLOSE)]), b"PK\x03\x04\xff")

    def test_capture_bound_accepts_full_escaped_object_and_rejects_one_more_byte(self):
        for size in (65536, 65537):
            encoded = r"\377" * size
            rows = [(12, 12, f'write(14<{TEMP}>, "{encoded}", {size}) = {size}'),
                    (13, 12, RENAME), (14, 12, CLOSE)]
            if size == 65536:
                self.assertEqual(self.detach(rows, size), b"\xff" * size)
            else:
                with self.assertRaises(TransferError):
                    self.detach(rows, size)

    def test_truncation_partial_write_other_process_and_uncertain_close_fail_closed(self):
        normal = [(12, 12, WRITE), (13, 12, RENAME), (14, 12, CLOSE)]
        for rows in (
            [(12, 12, WRITE.replace('",', '"...,')), *normal[1:]],
            [(12, 12, WRITE.replace(" = 5", " = 4")), *normal[1:]],
            [(12, 99, WRITE), *normal[1:]],
            [*normal[:2], (14, 12, CLOSE.replace("14<", "15<"))],
            normal[:2],
            [*normal, (15, 99, WRITE)],
            [*normal[:1], (13, 12, RENAME.replace(" = 0", " = -1 EEXIST (File exists)")), normal[2]],
        ):
            with self.subTest(rows=rows), self.assertRaises(TransferError):
                self.detach(rows)
