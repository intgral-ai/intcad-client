from dataclasses import replace
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import desktop_cache_capture_result as capture
import desktop_build_policy as policy
import desktop_cache_qualification as qualification
from desktop_cache_live_trace import TraceLane
from desktop_cache_transfer import TransferError, sha256
import test_desktop_cache_qualification as qualification_fixtures
import test_desktop_cache_live_trace as trace_fixtures
from test_desktop_cache_qualification import NEW, NEW_KEY
from test_desktop_cache_transfer import KEY, PRIVATE, SHA, SUFFIX


class CaptureResultTests(unittest.TestCase):
    def finished_cache(self, root):
        path = root / "cache-new" / "b" / "c" / NEW_KEY
        path.parent.mkdir(parents=True)
        path.write_bytes(NEW)
        return root / "cache-new"

    def fixture(self):
        fixture = qualification_fixtures.QualificationTests()
        fixture.setUp()
        self.addCleanup(fixture.doCleanups)
        hit = TraceLane("solidcraft_geom", KEY, ("/tools/bin/rustc",), "/tmp/cache.sock",
                        "/evidence/daemon.log", "/cache", "cache hit")
        store = TraceLane("other", NEW_KEY, ("/tools/bin/rustc",), "/tmp/cache-new.sock",
                          "/evidence/new.log", "/cache-new", "cache miss", ("/tools/bin/rustc",))
        traced = capture.TracedDesktop(Path("/controller/host.trace"), policy.DESKTOP_RELEASE_ARGV,
                                       hit, store, self.finished_cache(fixture.parent))
        observations = (
            {"terminal": "cache hit", "key": KEY, "request_id": "rustc-1",
             "invocation_sha256": "a" * 64, "compiler_runs": 0},
            {"terminal": "cache miss", "key": NEW_KEY, "request_id": "rustc-2",
             "invocation_sha256": "b" * 64, "compiler_runs": 1, "outcome": "stored",
             "bytes": len(NEW), "sha256": sha256(NEW), "detached_bytes": NEW},
        )
        return traced, fixture.ledger, json.dumps(fixture.build).encode(), observations

    def test_binds_strict_trace_to_copy_ledger_and_exact_inventory(self):
        traced, ledger, inventory, observations = self.fixture()
        with patch.object(capture, "attribute_trace", return_value=observations) as read_trace:
            result = capture.bind_traced_desktop(traced, inventory, ledger, sha256(ledger), 42, PRIVATE)
        read_trace.assert_called_once_with(traced.trace, traced.cargo_argv, (traced.hit, traced.novel),
                                           require_daemon_shutdown=True)
        record = json.loads(result.attribution)
        self.assertEqual((record["build_sha256"], record["ledger_sha256"]), (sha256(inventory), sha256(ledger)))
        self.assertEqual((record["hits"][0]["suffix"], record["hits"][0]["sha256"]), (SUFFIX, SHA))
        self.assertEqual(record["stores"][0]["sha256"], sha256(NEW))
        self.assertEqual(record["store_evidence"], "daemon-write-and-post-build-byte-equality")
        self.assertEqual(result.new_objects, {f"b/c/d/{NEW_KEY}": NEW})

    def test_mismatched_novel_bytes_never_yield_an_exportable_result(self):
        traced, ledger, inventory, observations = self.fixture()
        wrong = (observations[0], observations[1] | {"sha256": "0" * 64})
        with patch.object(capture, "attribute_trace", return_value=wrong), self.assertRaises(TransferError):
            capture.bind_traced_desktop(traced, inventory, ledger, sha256(ledger), 42, PRIVATE)

    def test_candidate_visible_file_changed_after_write_is_not_an_export_source(self):
        traced, ledger, inventory, observations = self.fixture()
        (traced.finished_novel_cache / "b" / "c" / NEW_KEY).write_bytes(b"!" * len(NEW))
        with (patch.object(capture, "attribute_trace", return_value=observations),
              self.assertRaisesRegex(TransferError, "post-build novel cache bytes disagree")):
            capture.bind_traced_desktop(traced, inventory, ledger, sha256(ledger), 42, PRIVATE)

    def test_trace_through_gate_exports_only_the_new_key_in_simulated_storage(self):
        copy = qualification_fixtures.QualificationTests()
        copy.setUp()
        self.addCleanup(copy.doCleanups)
        trace = trace_fixtures.LiveTraceTests()
        trace.setUp()
        lines, argv = trace_fixtures.interleaved_store(trace.lines, NEW_KEY, NEW)
        with TemporaryDirectory() as directory:
            path = Path(directory) / "controller.trace"
            fixture = "".join(trace_fixtures.launcher_rows(lines, argv)).replace(trace_fixtures.KEY, KEY).replace("/cache/3/2/",
                                                                            f"/cache/{KEY[0]}/{KEY[1]}/")
            path.write_text(fixture.replace(json.dumps(trace_fixtures.CARGO), json.dumps(policy.DESKTOP_RELEASE_ARGV)))
            traced = capture.TracedDesktop(
                path, policy.DESKTOP_RELEASE_ARGV,
                TraceLane("solidcraft_geom", KEY, tuple(trace_fixtures.RUSTC), "/tmp/cache.sock",
                          "/evidence/daemon.log", "/cache", "cache hit"),
                TraceLane("other", NEW_KEY, tuple(argv), "/tmp/other.sock", "/evidence/other.log",
                          "/cache-other", "cache miss", tuple(argv)),
                self.finished_cache(Path(directory)),
            )
            raw = json.dumps(copy.build).encode()

            def offline(seed, admitted=traced):
                self.assertTrue(seed.cache.is_dir())
                return capture.bind_traced_desktop(admitted, raw, copy.ledger, sha256(copy.ledger), 42, PRIVATE)

            with patch.object(qualification, "protect_seed", side_effect=lambda cache, _rows: {cache: "/cache"}):
                wrong = replace(traced, cargo_argv=tuple(trace_fixtures.CARGO))
                path.write_text(fixture)
                with self.assertRaisesRegex(TransferError, "pinned offline release"):
                    qualification.qualify_and_export(
                        copy.reader, copy.writer, copy.ledger, sha256(copy.ledger), 42, PRIVATE, copy.parent,
                        lambda seed: offline(seed, wrong),
                    )
                with self.assertRaisesRegex(TransferError, "unexpected dual-binary Cargo argv"):
                    qualification.qualify_and_export(
                        copy.reader, copy.writer, copy.ledger, sha256(copy.ledger), 42, PRIVATE, copy.parent, offline,
                    )
                self.assertEqual(copy.writers, [])
                self.assertNotIn("put", [op for op, _ in copy.store.calls])
                path.write_text(fixture.replace(json.dumps(trace_fixtures.CARGO),
                                                json.dumps(policy.DESKTOP_RELEASE_ARGV)))

            with patch.object(qualification, "protect_seed", side_effect=lambda cache, _rows: {cache: "/cache"}):
                result = qualification.qualify_and_export(
                    copy.reader, copy.writer, copy.ledger, sha256(copy.ledger), 42, PRIVATE, copy.parent, offline,
                )
        self.assertEqual(result["hit"]["suffix"], SUFFIX)
        self.assertEqual([params["Key"] for op, params in copy.store.calls if op == "put"],
                         [PRIVATE + f"b/c/d/{NEW_KEY}"])
