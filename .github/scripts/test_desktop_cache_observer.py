import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import desktop_cache_observer as observer
import desktop_cache_replay as worker
from test_desktop_cache_transfer import DATA, KEY, PRIVATE, SHA, Store, SUFFIX


class ProofObserverTests(unittest.TestCase):
    def setUp(self):
        controller = tempfile.TemporaryDirectory()
        self.addCleanup(controller.cleanup)
        self.parent = Path(controller.name)
        self.store = Store()
        self.store.objects[PRIVATE + SUFFIX] = DATA
        self.ledger = json.dumps({"schema": 1, "client_run": 42, "private_prefix": PRIVATE,
                                  "objects": [{"suffix": SUFFIX, "sha256": SHA, "bytes": len(DATA)}]}).encode()
        self.request = json.dumps({
            "cwd": "/cargo/git/checkouts/intcad-platform-8294e6339660c5b2/bf8988d/crates/geom",
            "argv": ["/tools/bin/rustc", "--crate-name", "solidcraft_geom", "--target", "x86_64-unknown-linux-gnu",
                     "--out-dir", "/target/x86_64-unknown-linux-gnu/release/deps"],
            "env": {"CARGO_NET_OFFLINE": "true"},
        }).encode()
        self.trace = (f"[date TRACE sccache::cache::disk] DiskCache::get({KEY})\n"
                      "[date DEBUG sccache::server] [solidcraft_geom]: compile result: cache hit\n").encode()
        stats = {"compile_requests": 1, "cache_hits": {"counts": {"Rust": 1}}, "cache_errors": {"counts": {}},
                 "cache_misses": {"counts": {}}, "compilations": 0, "cache_writes": 0,
                 "cache_read_errors": 0, "cache_write_errors": 0, "cache_timeouts": 0, "compile_fails": 0}
        self.stats = json.dumps({"stats": stats}).encode()
        self.received = []

    def run_trusted(self, verified_request, cache):
        self.received.append(verified_request)
        self.assertEqual((cache / KEY[0] / KEY[1] / KEY).read_bytes(), DATA)
        return self.stats, self.trace

    def qualify(self, *, run=None, request_hash=None):
        h = lambda data: hashlib.sha256(data).hexdigest()
        return observer.observe_seeded(self.store, self.ledger, h(self.ledger), 42, PRIVATE, self.parent,
                                       self.request, request_hash or h(self.request), KEY, run or self.run_trusted)

    def test_import_and_observe_returns_one_bound_hit_record(self):
        result = self.qualify()
        self.assertEqual(self.received, [self.request])
        self.assertEqual(result["outcome"], "cache hit")
        self.assertEqual(result["scope"], "isolated rustc replay")
        self.assertEqual(result["key"], KEY)
        self.assertEqual(result["object_sha256"], SHA)
        self.assertEqual(result["invocation_sha256"], hashlib.sha256(self.request).hexdigest())

    def test_unpinned_recipe_not_launched_or_fetched(self):
        with self.assertRaises(ValueError):
            self.qualify(request_hash="0" * 64)
        self.assertFalse(self.received or self.store.calls)

    def test_missing_duplicate_or_conflicting_terminal_is_not_credited(self):
        good = self.trace
        for trace in (b"", good + good, good.replace(b"cache hit", b"cache miss"),
                      good.replace(KEY.encode(), b"0" * 64)):
            self.trace = trace
            with self.subTest(trace=trace), self.assertRaises(ValueError):
                self.qualify()

    def test_hit_reported_before_lookup_is_not_credited(self):
        self.trace = b"\n".join(reversed(self.trace.splitlines())) + b"\n"
        with self.assertRaises(ValueError):
            self.qualify()

    def test_duplicate_recipe_field_is_rejected_before_fetch(self):
        self.request = b'{"cwd":"conflicting",' + self.request[1:]
        with self.assertRaises(ValueError):
            self.qualify()
        self.assertFalse(self.received or self.store.calls)

    def test_duplicate_ledger_run_is_rejected_before_fetch_or_replay(self):
        self.ledger = b'{"client_run":99,' + self.ledger[1:]
        with self.assertRaises(ValueError):
            self.qualify()
        self.assertFalse(self.received or self.store.calls)

    def test_duplicate_stats_field_is_not_credited(self):
        self.stats = self.stats.replace(b'"compile_requests": 1', b'"compile_requests": 9, "compile_requests": 1')
        with self.assertRaises(ValueError):
            self.qualify()

    def test_worker_error_or_oversize_capture_is_not_credited(self):
        def failure(*_args):
            raise RuntimeError("worker exited nonzero")

        with self.assertRaises(RuntimeError):
            self.qualify(run=failure)
        with self.assertRaises(ValueError):
            self.qualify(run=lambda *_: (self.stats, b"x" * (1024 * 1024 + 1)))

    def test_seed_mutation_after_observation_is_not_credited(self):
        def corrupt(request, cache):
            stats, trace = self.run_trusted(request, cache)
            (cache / KEY[0] / KEY[1] / KEY).write_bytes(b"!" * len(DATA))
            return stats, trace

        with self.assertRaises(ValueError):
            self.qualify(run=corrupt)

    def test_adapter_mounts_dependencies_readonly_and_output_separately(self):
        deps = self.parent / "trusted-deps"
        deps.mkdir()
        (deps / "dependency.rmeta").write_bytes(b"fixture")
        output = self.parent / "output"
        request_file = self.parent / "request.json"
        request_file.write_bytes(self.request)
        case = self

        class Sandbox:
            def run(self, phase, argv, *, readonly, writable, limit, timeout):
                case.assertEqual(readonly[deps], "/target")
                case.assertEqual(writable[output], "/replay-output")
                case.assertNotIn("/target", writable.values())
                case.assertEqual(argv[-1], hashlib.sha256(case.request).hexdigest())
                case.assertGreater(limit, 0)
                case.assertGreater(timeout, 0)
                return json.dumps({"stats": case.stats.decode(), "trace": case.trace.decode()}).encode()

        run = observer.isolated_replay(
            Sandbox(), request_file=request_file, sccache=self.parent / "sccache", source=self.parent / "src",
            toolchain=self.parent / "tools", cargo=self.parent / "cargo", trusted_dependencies=deps,
            dependencies_sha256=observer.dependency_snapshot_sha256(deps), output=output,
        )
        self.assertEqual(self.qualify(run=run)["outcome"], "cache hit")
        (deps / "dependency.rmeta").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "dependency snapshot identity mismatch"):
            self.qualify(run=run)

    def test_worker_refuses_changed_mounted_request_before_starting_daemon(self):
        with patch("builtins.open", return_value=io.BytesIO(self.request)), \
                patch.object(worker.subprocess, "run") as launch:
            with self.assertRaisesRegex(ValueError, "request changed"):
                worker.run("0" * 64)
            launch.assert_not_called()
