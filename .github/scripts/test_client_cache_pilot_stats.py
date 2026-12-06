import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).with_name("client_cache_pilot_stats.py")
# Hand-derived from the policy pins and the locked OpenDAL S3 root format.
BUCKET = "intgral-intcad-ci-cache-568714296605-eu-west-2"
PREFIX = (
    "client-private/d2/sccache/diagnostic-v1/"
    "linux-x86_64-ubuntu2404-rust1.99.1-sccache0.18.0/"
)
S3_LOCATION = f"s3, name: {BUCKET}, prefix: /{PREFIX}"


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
        "cache_location": "s3, name: sanitized-bucket, prefix: /sanitized-prefix/",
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

    def run_stats(self, data: bytes, *options: str) -> subprocess.CompletedProcess[str]:
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "native-private.json"
            source.write_bytes(data)
            return self.run_cli(*options, str(source))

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

    def run_remote(
        self, source: dict[str, object], mode: str
    ) -> subprocess.CompletedProcess[str]:
        return self.run_stats(json.dumps(source).encode(), "--mode", mode)

    def remote_stats(
        self, *, misses: int, writes: int, write_errors: int = 0
    ) -> tuple[dict[str, object], dict[str, object]]:
        source = native_stats()
        stats = source["stats"]
        assert isinstance(stats, dict)
        source["cache_location"] = S3_LOCATION
        stats.update(
            cache_misses={"counts": {"Rust": misses}, "adv_counts": {"rust": misses}},
            cache_errors={"counts": {}, "adv_counts": {}},
            cache_timeouts=0,
            cache_writes=writes,
            cache_write_errors=write_errors,
            compilations=misses,
        )
        return source, stats

    def assert_remote_rejected(self, result: subprocess.CompletedProcess[str]) -> None:
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertNotIn(BUCKET, result.stderr)
        self.assertNotIn(PREFIX, result.stderr)
        self.assertNotIn("private-location", result.stderr)

    def test_writer_reports_real_successful_writes_from_pinned_s3(self) -> None:
        source, stats = self.remote_stats(misses=8, writes=4)
        stats["cache_hits"] = {"counts": {}, "adv_counts": {}}
        result = self.run_remote(source, "writer")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        self.assertEqual(json.loads(result.stdout), {
            "mode": "writer",
            "cache_hits": 0,
            "cache_misses": 8,
            "cache_errors": 0,
            "cache_read_errors": 0,
            "cache_timeouts": 0,
            "cache_write_errors": 0,
            "cache_writes": 4,
        })

    def test_reader_accepts_hits_without_misses_or_writes(self) -> None:
        source, _ = self.remote_stats(misses=0, writes=0)
        result = self.run_remote(source, "reader")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        self.assertEqual(json.loads(result.stdout), {
            "mode": "reader",
            "cache_hits": 18,
            "cache_misses": 0,
            "cache_errors": 0,
            "cache_read_errors": 0,
            "cache_timeouts": 0,
            "cache_write_errors": 0,
            "cache_writes": 0,
        })

    def test_remote_requires_exact_single_level_s3_location(self) -> None:
        for location in (
            None,
            [],
            "Local disk: /private-location",
            S3_LOCATION.replace(BUCKET, "private-location"),
            S3_LOCATION.replace(PREFIX, "private-location/"),
            S3_LOCATION.replace(f"/{PREFIX}", PREFIX),
            S3_LOCATION.rstrip("/"),
            f"{S3_LOCATION}private-location/",
            f"{S3_LOCATION}, Local disk: /private-location",
            "Multi-level (2 levels)",
        ):
            with self.subTest(location=location):
                source, _ = self.remote_stats(misses=8, writes=4)
                if location is None:
                    del source["cache_location"]
                else:
                    source["cache_location"] = location
                self.assert_remote_rejected(self.run_remote(source, "writer"))

        source, stats = self.remote_stats(misses=8, writes=4)
        stats["multi_level"] = [{"location": "/private-location"}]
        self.assert_remote_rejected(self.run_remote(source, "writer"))
        del stats["multi_level"]
        self.assert_remote_rejected(self.run_remote(source, "writer"))

    def test_remote_requires_native_successful_write_counter(self) -> None:
        for bad in (None, True, -1, 1.0, "1", 2**64):
            with self.subTest(bad=bad):
                source, stats = self.remote_stats(misses=8, writes=4)
                if bad is None:
                    del stats["cache_writes"]
                else:
                    stats["cache_writes"] = bad
                self.assert_remote_rejected(self.run_remote(source, "writer"))

    def test_writer_rejects_zero_successes_any_write_error_or_impossible_count(self) -> None:
        for writes, errors in ((0, 0), (0, 4), (4, 1), (9, 0)):
            with self.subTest(writes=writes, errors=errors):
                source, _ = self.remote_stats(misses=8, writes=writes, write_errors=errors)
                self.assert_remote_rejected(self.run_remote(source, "writer"))

    def test_reader_rejects_no_hit_and_successful_write(self) -> None:
        source, stats = self.remote_stats(misses=0, writes=0)
        stats["cache_hits"] = {"counts": {}, "adv_counts": {}}
        self.assert_remote_rejected(self.run_remote(source, "reader"))
        source, _ = self.remote_stats(misses=1, writes=1)
        self.assert_remote_rejected(self.run_remote(source, "reader"))

    def test_reader_rejects_lookup_errors_read_errors_and_timeouts(self) -> None:
        for name, value in (
            ("cache_errors", {"counts": {"Rust": 1}, "adv_counts": {"rust": 1}}),
            ("cache_read_errors", 1),
            ("cache_timeouts", 1),
        ):
            with self.subTest(name=name):
                source, stats = self.remote_stats(misses=0, writes=0)
                stats[name] = value
                self.assert_remote_rejected(self.run_remote(source, "reader"))

    def test_reader_cannot_qualify_misses_that_may_hide_lookup_failures(self) -> None:
        for errors in (0, 1):
            with self.subTest(errors=errors):
                source, _ = self.remote_stats(misses=1, writes=0, write_errors=errors)
                result = self.run_remote(source, "reader")
                self.assert_remote_rejected(result)
                self.assertIn("misses cannot rule out lookup failures", result.stderr)

    def test_reader_rejects_write_errors_above_the_native_miss_bound(self) -> None:
        source, _ = self.remote_stats(misses=1, writes=0, write_errors=2)
        result = self.run_remote(source, "reader")
        self.assert_remote_rejected(result)
        self.assertIn("write errors exceed native misses", result.stderr)

    def test_remote_mode_is_exact_and_has_no_fallback(self) -> None:
        source, _ = self.remote_stats(misses=8, writes=4)
        for mode in ("Writer", "writer ", "", "fallback", "cold", "private-location"):
            with self.subTest(mode=mode):
                self.assert_remote_rejected(self.run_remote(source, mode))


if __name__ == "__main__":
    unittest.main()
