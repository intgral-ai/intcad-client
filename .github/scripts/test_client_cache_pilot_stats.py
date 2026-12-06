import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).with_name("client_cache_pilot_stats.py")


def native_stats() -> dict[str, object]:
    # Synthetic ServerInfo/ServerStats from mozilla/sccache v0.18.0 src/server.rs.
    return {
        "stats": {
            "compile_requests": 27,
            "requests_unsupported_compiler": 0,
            "requests_not_compile": 1,
            "requests_not_cacheable": 0,
            "requests_executed": 26,
            "cache_hits": {
                "counts": {"Rust": 13, "C/C++": 5},
                "adv_counts": {"rust": 13, "c [clang]": 2, "c++ [gcc]": 3},
            },
            "cache_misses": {
                "counts": {"Rust": 6, "C/C++": 2},
                "adv_counts": {"rust": 6, "c++ [gcc]": 2},
            },
            "cache_errors": {
                "counts": {"Rust": 2},
                "adv_counts": {"rust": 2},
            },
            "cache_timeouts": 1,
            "cache_read_errors": 0,
            "non_cacheable_compilations": 0,
            "forced_recaches": 0,
            "cache_write_errors": 4,
            "cache_writes": 4,
            "cache_write_duration": {"secs": 1, "nanos": 0},
            "cache_read_hit_duration": {"secs": 2, "nanos": 0},
            "compilations": 8,
            "compiler_write_duration": {"secs": 21, "nanos": 0},
            "compile_fails": 0,
            "not_cached": {"-E": 1},
            "dist_compiles": {},
            "dist_errors": 0,
            "multi_level": None,
        },
        "cache_location": "s3, name: sanitized-bucket, prefix: sanitized-prefix/",
        "cache_size": None,
        "max_cache_size": None,
        "use_preprocessor_cache_mode": False,
        "version": "0.18.0",
        "basedirs": ["/sanitized/workspace"],
    }


class ClientCachePilotStatsTest(unittest.TestCase):
    def run_cli(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(SCRIPT), *args], capture_output=True, text=True, check=False
        )

    def run_stats(self, data: bytes) -> subprocess.CompletedProcess[str]:
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "native-private.json"
            source.write_bytes(data)
            return self.run_cli(str(source))

    def assert_rejected(self, result: subprocess.CompletedProcess[str]) -> None:
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertEqual(result.stderr, "Invalid or unreadable sccache 0.18.0 stats.\n")

    def assert_summary(self, source: dict[str, object], expected: dict[str, int]) -> None:
        result = self.run_stats(json.dumps(source).encode())
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        self.assertEqual(len(result.stdout.splitlines()), 1)
        self.assertEqual(json.loads(result.stdout), expected)

    def test_uses_language_totals_once_and_keeps_writes_separate(self) -> None:
        self.assert_summary(native_stats(), {
            "cache_hits": 18,
            "cache_misses": 8,
            "cache_errors": 2,
            "cache_read_errors": 0,
            "cache_timeouts": 1,
            "cache_write_errors": 4,
        })

    def test_generic_cache_error_is_not_reported_as_a_read_error(self) -> None:
        source = native_stats()
        stats = source["stats"]
        assert isinstance(stats, dict)
        stats["cache_timeouts"] = 0
        stats["cache_write_errors"] = 0
        self.assert_summary(source, {
            "cache_hits": 18,
            "cache_misses": 8,
            "cache_errors": 2,
            "cache_read_errors": 0,
            "cache_timeouts": 0,
            "cache_write_errors": 0,
        })

    def test_accepts_native_zero_stats(self) -> None:
        source = native_stats()
        stats = source["stats"]
        assert isinstance(stats, dict)
        for name, value in stats.items():
            if type(value) is int:
                stats[name] = 0
            elif isinstance(value, dict):
                stats[name] = {"secs": 0, "nanos": 0} if name.endswith("_duration") else {}
        for name in ("cache_hits", "cache_misses", "cache_errors"):
            stats[name] = {"counts": {}, "adv_counts": {}}
        self.assert_summary(source, {
            "cache_hits": 0,
            "cache_misses": 0,
            "cache_errors": 0,
            "cache_read_errors": 0,
            "cache_timeouts": 0,
            "cache_write_errors": 0,
        })

    def test_rejects_invalid_or_disagreeing_breakdowns(self) -> None:
        for bad in (
            18,
            {"counts": {"Rust": 18}},
            {"counts": {"Rust": 18}, "adv_counts": []},
            {"counts": {"Rust": 18}, "adv_counts": {"rust": 17}},
            {"counts": {"Rust": 18}, "adv_counts": {"rust": 18}, "total": 18},
            {"counts": {"Rust": True}, "adv_counts": {"rust": 1}},
            {"counts": {"Rust": 1}, "adv_counts": {"rust": 1.0}},
            {"counts": {"Rust": 2**64 - 1, "C/C++": 1},
             "adv_counts": {"rust": 2**64 - 1, "c [clang]": 1}},
        ):
            with self.subTest(bad=bad):
                source = native_stats()
                stats = source["stats"]
                assert isinstance(stats, dict)
                stats["cache_hits"] = bad
                self.assert_rejected(self.run_stats(json.dumps(source).encode()))

    def test_rejects_missing_or_invalid_error_counters(self) -> None:
        for name in ("cache_read_errors", "cache_timeouts", "cache_write_errors"):
            for bad in (None, True, -1, 1.0, "1", 2**64):
                with self.subTest(name=name, bad=bad):
                    source = native_stats()
                    stats = source["stats"]
                    assert isinstance(stats, dict)
                    if bad is None:
                        del stats[name]
                    else:
                        stats[name] = bad
                    self.assert_rejected(self.run_stats(json.dumps(source).encode()))

    def test_rejects_wrong_version_or_missing_stats(self) -> None:
        for source in ({}, {**native_stats(), "version": "0.17.0"}, {"version": "0.18.0"}):
            with self.subTest(source_keys=list(source)):
                self.assert_rejected(self.run_stats(json.dumps(source).encode()))

    def test_rejects_bad_json_without_echoing_input(self) -> None:
        valid = json.dumps(native_stats()).encode()
        for data in (
            b'{"private-path": "/sanitized/',
            b"\xff",
            b"[]",
            valid + valid,
            valid.replace(
                b'"cache_write_errors": 4', b'"cache_write_errors": 1, "cache_write_errors": 4'
            ),
            valid.replace(b'"Rust": 13', b'"Rust": 1, "Rust": 13'),
            valid.replace(b'"cache_size": null', b'"cache_size": NaN'),
        ):
            with self.subTest(data=data[:32]):
                self.assert_rejected(self.run_stats(data))

    def test_unreadable_input_does_not_echo_path(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            self.assert_rejected(self.run_cli(str(Path(directory) / "missing-private.json")))

    def test_wrong_argument_count_does_not_echo_paths(self) -> None:
        result = self.run_cli("/sanitized/private-file", "/sanitized/unexpected")
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertNotIn("/sanitized/", result.stderr)


if __name__ == "__main__":
    unittest.main()
