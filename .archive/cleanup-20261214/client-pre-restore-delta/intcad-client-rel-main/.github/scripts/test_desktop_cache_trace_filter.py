from io import BytesIO
import unittest

import desktop_cache_live_trace as live
import test_desktop_cache_live_trace as fixture


class TraceFilterTests(unittest.TestCase):
    def module(self):
        try:
            import desktop_cache_trace_filter as filtering
        except ModuleNotFoundError:
            self.fail("missing bounded host trace collector")
        return filtering

    def test_drop_only_proven_unrelated_write_pairs(self):
        filtering = self.module()
        data = (
            b'9 write(1</target/noise>, "bulk", 4 <unfinished ...>\n'
            b'8 write(2</evidence/novel.log>, "record", 6 <unfinished ...>\n'
            b'9 <... write resumed>) = 4\n'
            b'8 <... write resumed>) = 6\n'
            b'9 write(4</cache-new/.sccachetmpWitness>, "bytes", 5) = 5\n'
            b'9 pwrite64(4</cache-new/.sccachetmpWitness>, "bytes", 5, 0) = 5\n'
            b'9 write(1, "unknown", 7) = 7\n'
            b'7 renameat(AT_FDCWD, "/cache-new/.sccachetmpWitness", AT_FDCWD, "/cache-new/4/2/key") = 0\n'
            b'7 +++ exited with 0 +++\n'
        )
        out = BytesIO()
        report = filtering.collect(BytesIO(data), out, line_limit=4096, file_limit=8192)
        expected = b"".join(line for i, line in enumerate(data.splitlines(keepends=True)) if i not in (0, 2))
        self.assertEqual(out.getvalue(), expected)
        self.assertEqual(report, {"observed_bytes": len(data), "retained_bytes": len(expected)})

    def test_paired_filter_fails_closed_on_ambiguous_or_unbounded_input(self):
        filtering = self.module()
        part = b'9 write(1</target/noise>, "bulk", 4 <unfinished ...>\n'
        watched = b'9 connect(4, {sa_family=AF_UNIX, sun_path="/tmp/novel.sock"}, 20 <unfinished ...>\n'
        for data, limit in ((part, 200), (part + b'9 <... pwrite64 resumed>) = 4\n', 200),
                            (b'9 write(1</target/noise>,\n7 +++ exited with 0 +++\n', 200),
                            (b'9 write(1</target/noise>, "payload ) = 4\n7 +++ exited with 0 +++\n', 200),
                            (b'9 write(1</target/noise>, "payload <unfinished ...>\n'
                             b'9 <... write resumed> ) = 4\n7 +++ exited with 0 +++\n', 4096),
                            (part + b'9 <... write resumed>\n7 +++ exited with 0 +++\n', 200),
                            (part + b'9 <... write resumed>"/cache-new/.sccachetmp"), 4) = 4\n'
                                    b'7 +++ exited with 0 +++\n', 4096),
                            (part + watched + b'9 <... write resumed>) = 4\n9 <... connect resumed>) = 0\n', 4096),
                            (watched + part + b'9 <... write resumed>) = 4\n9 <... connect resumed>) = 0\n', 4096),
                            (b'6 +++ exited with 0 +++\n', 4), (b'6 +++ exited with 0 +++', 200)):
            with self.subTest(data=data), self.assertRaises(ValueError):
                filtering.collect(BytesIO(data), BytesIO(), line_limit=4096, file_limit=limit)

    def test_strict_trace_outcomes_are_unchanged(self):
        filtering = self.module()
        from pathlib import Path
        from tempfile import TemporaryDirectory

        probe = fixture.LiveTraceTests()
        probe.setUp()
        novel = "bcd" + "0" * 61
        rows, argv = fixture.interleaved_store(probe.lines, novel, b"novel")
        raw = b'98 write(3</target/noise>, "noise", 5) = 5\n' + "".join(
            fixture.launcher_rows(rows, argv)).encode()
        lanes = (
            live.TraceLane("solidcraft_geom", fixture.KEY, tuple(fixture.RUSTC), "/tmp/cache.sock",
                           "/evidence/daemon.log", "/cache", "cache hit"),
            live.TraceLane("other", novel, tuple(argv), "/tmp/other.sock", "/evidence/other.log",
                           "/cache-other", "cache miss", tuple(argv)),
        )
        with TemporaryDirectory() as temp:
            unfiltered, trimmed = Path(temp) / "raw", Path(temp) / "filtered"
            unfiltered.write_bytes(raw)
            with trimmed.open("wb") as out:
                filtering.collect(BytesIO(raw), out, line_limit=4096, file_limit=65536)
            self.assertEqual(
                live.attribute_trace(unfiltered, tuple(fixture.CARGO), lanes, require_daemon_shutdown=True),
                live.attribute_trace(trimmed, tuple(fixture.CARGO), lanes, require_daemon_shutdown=True),
            )
