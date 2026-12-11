import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from desktop_cache_release_launch import pinned_release_inputs
from desktop_build_policy import PolicyError, DESKTOP_RELEASE_ARGV
from desktop_cache_transfer import TransferError, sha256


class ReadonlyRehearsalTests(unittest.TestCase):
    def module(self):
        try:
            import desktop_cache_readonly_rehearsal as rehearsal
        except ModuleNotFoundError:
            self.fail("missing read-only rehearsal")
        return rehearsal

    def test_trace_summary_reports_drift_and_file_limit_without_echoing_argv(self):
        rehearsal = self.module()
        pins = pinned_release_inputs(Path("/unused"))
        with TemporaryDirectory() as root:
            path = Path(root) / "trace"
            hit = json.dumps(["/inputs/wrapper", *pins.hit.rustc_argv])
            altered = json.dumps(["/inputs/wrapper", "/tools/bin/rustc", "--crate-name=profiling",
                                  "--sensitive-value"])
            path.write_text(f'1 execve("/inputs/wrapper", {hit}, 0x1) = 0\n'
                            f'2 execve("/inputs/wrapper", {altered}, 0x1 <unfinished ...>\n'
                            '2 <... execve resumed>)            = 0\n'
                            f'5 execve("/inputs/wrapper", {hit}, 0x1 <unfinished ...>\n'
                            '5 <... execve resumed>) = -1 ENOENT (No such file or directory)\n'
                            f'6 execve("/inputs/wrapper", {hit}, 0x1 <unfinished ...>\n'
                            '3 --- SIGXFSZ {si_signo=SIGXFSZ, si_code=SI_USER} ---\n'
                            '4 write(2, "+++ killed by SIGXFSZ +++", 27) = 27\n')
            expected = rehearsal.trace_summary(path, (pins.hit, pins.novel))
            self.assertEqual(expected["lane_requests"], [
                {"exact": 1, "different": 0}, {"exact": 0, "different": 1},
            ])
            self.assertTrue(expected["file_limit_signal"])
            self.assertNotIn("sensitive", json.dumps(expected))

    def test_reports_component_exits_and_only_verified_collector_completion(self):
        rehearsal = self.module()
        pins = pinned_release_inputs(Path("/unused"))
        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            cargo = json.dumps(list(DESKTOP_RELEASE_ARGV))
            supervisor = json.dumps(["/inputs/wrapper", "--supervise", *DESKTOP_RELEASE_ARGV])
            rows = [f'20 execve("/inputs/wrapper", {supervisor}, 0x1) = 0\n',
                    '20 clone(child_stack=NULL) = 21\n',
                    f'21 execve("/tools/bin/cargo", {cargo}, 0x1 <unfinished ...>\n',
                    '21 <... execve resumed>)            = 0\n', '21 +++ exited with 101 +++\n']
            for n, lane in enumerate((pins.hit, pins.novel)):
                starter, daemon, stop = (30 + n * 10, 31 + n * 10, 32 + n * 10)
                rows += [
                    f'{starter} execve("/inputs/sccache", ["/inputs/sccache", "--start-server"], 0x1) = 0\n',
                    f'{starter} clone(child_stack=NULL) = 3 /* {daemon} in strace\'s PID NS */\n',
                    f'{daemon} write(2<{lane.daemon_log}>, "sccache::server] start_server: {lane.socket}\\n", 99) = 99\n',
                    f'20 clone(child_stack=NULL) = {stop}\n',
                    f'{stop} execve("/inputs/sccache", ["/inputs/sccache", "--stop-server"], 0x1) = 0\n',
                    f'{stop} connect(7, {{sa_family=AF_UNIX, sun_path="{lane.socket}"}}, 32) = 0\n',
                    f'{stop} +++ exited with {n} +++\n',
                ]
                if n == 0:
                    rows.append(f'{daemon} +++ killed by SIGTERM +++\n')
            trace.write_text("".join(rows))
            receipt = trace.with_name("collector-complete.json")
            lanes = (pins.hit, pins.novel)
            self.assertEqual(rehearsal.trace_summary(trace, lanes)["collector"], "missing")
            receipt.write_text(json.dumps({"observed_bytes": 999999, "retained_bytes": 1}))
            self.assertEqual(rehearsal.trace_summary(trace, lanes)["collector"], "invalid")
            receipt.write_text(json.dumps({"observed_bytes": 999999, "retained_bytes": trace.stat().st_size}))
            receipt.chmod(0o600)
            trace.chmod(0o600)
            summary = rehearsal.trace_summary(trace, lanes)
            self.assertEqual(summary["collector"], "complete")
            self.assertEqual(summary["cargo_exit"], 101)
            self.assertEqual(summary["lane_exits"], [
                {"daemon_exit": -15, "stop_exit": 0}, {"daemon_exit": None, "stop_exit": 1},
            ])
            self.assertNotIn("/evidence", json.dumps(summary))
            self.assertNotIn("/tools/bin", json.dumps(summary))

    def test_cargo_exit_requires_one_ordered_unchanged_process(self):
        rehearsal = self.module()
        argv = json.dumps(list(DESKTOP_RELEASE_ARGV))
        start = f'21 execve("/tools/bin/cargo", {argv}, 0x1) = 0\n'
        end = '21 +++ exited with 0 +++\n'
        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            for case, rows in {
                "before exec": end + start,
                "re-exec": start + '21 execve("/usr/bin/other", ["other"], 0x1) = 0\n' + end,
                "unfinished exec": start + start.replace(') = 0', ' <unfinished ...>') + end,
                "unfinished second PID": start + end + start.replace('21 execve', '22 execve')
                .replace(') = 0', ' <unfinished ...>'),
                "truncated tail": start + end + '22 partial',
            }.items():
                with self.subTest(case=case):
                    trace.write_text(rows)
                    self.assertIsNone(rehearsal.trace_summary(trace, ())["cargo_exit"])

    def test_stop_exit_requires_supervisor_ownership_and_order(self):
        rehearsal = self.module()
        pins = pinned_release_inputs(Path("/unused"))
        lanes = (pins.hit, pins.novel)
        argv = json.dumps(list(DESKTOP_RELEASE_ARGV))
        supervisor = json.dumps(["/inputs/wrapper", "--supervise", *DESKTOP_RELEASE_ARGV])
        setup = (f'20 execve("/inputs/wrapper", {supervisor}, 0x1) = 0\n'
                 '20 clone(child_stack=NULL) = 21\n'
                 f'21 execve("/tools/bin/cargo", {argv}, 0x1) = 0\n')
        cargo_exit = '21 +++ exited with 0 +++\n'

        def stop(parent, pid, sockets):
            return (f'{parent} clone(child_stack=NULL) = {pid}\n'
                    f'{pid} execve("/inputs/sccache", ["/inputs/sccache", "--stop-server"], 0x1) = 0\n'
                    + "".join(f'{pid} connect(7, {{sa_family=AF_UNIX, sun_path="{lane.socket}"}}, 32) = 0\n'
                              for lane in sockets)
                    + f'{pid} +++ exited with 0 +++\n')

        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            for case, rows in {
                "Cargo child": stop(21, 22, lanes[:1]) + cargo_exit,
                "before Cargo exit": stop(20, 22, lanes[:1]) + cargo_exit,
                "additional cross-lane stop": cargo_exit + stop(20, 22, lanes[:1]) + stop(20, 23, lanes),
            }.items():
                with self.subTest(case=case):
                    trace.write_text(setup + rows)
                    self.assertIsNone(rehearsal.trace_summary(trace, lanes)["lane_exits"][0]["stop_exit"])

    def test_only_stock_sccache_reexec_preserves_daemon_lineage(self):
        rehearsal = self.module()
        lane = pinned_release_inputs(Path("/unused")).hit
        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            for path, expected in (("/inputs/sccache", 0), ("/bin/sh", None)):
                with self.subTest(path=path):
                    trace.write_text('21 execve("/inputs/sccache", ["/inputs/sccache", "--start-server"], 0x1) = 0\n'
                                     '21 clone(child_stack=NULL) = 22\n'
                                     f'22 execve("{path}", ["{path}"], 0x1) = 0\n'
                                     '22 clone(child_stack=NULL) = 23\n'
                                     f'23 write(2<{lane.daemon_log}>, "sccache::server] start_server: {lane.socket}\\n", 99)'
                                     ' = 99\n'
                                     '23 +++ exited with 0 +++\n')
                    self.assertEqual(rehearsal.trace_summary(trace, (lane,))["lane_exits"][0]["daemon_exit"], expected)

    def test_stop_client_touching_two_lane_sockets_is_ambiguous(self):
        rehearsal = self.module()
        pins = pinned_release_inputs(Path("/unused"))
        lanes = (pins.hit, pins.novel)
        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            trace.write_text('21 execve("/inputs/sccache", ["/inputs/sccache", "--stop-server"], 0x1) = 0\n'
                             + "".join(f'21 connect(7, {{sa_family=AF_UNIX, sun_path="{lane.socket}"}}, 32) = 0\n'
                                       for lane in lanes) + '21 +++ exited with 0 +++\n')
            self.assertEqual([lane["stop_exit"] for lane in rehearsal.trace_summary(trace, lanes)["lane_exits"]],
                             [None, None])

    def test_failed_startup_write_does_not_identify_daemon(self):
        rehearsal = self.module()
        lane = pinned_release_inputs(Path("/unused")).hit
        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            trace.write_text('21 execve("/inputs/sccache", ["/inputs/sccache", "--start-server"], 0x1) = 0\n'
                             '21 clone(child_stack=NULL) = 22\n'
                             f'22 write(2<{lane.daemon_log}>, "sccache::server] start_server: {lane.socket}\\n", 99)'
                             ' = -1 EIO (Input/output error)\n'
                             '22 +++ exited with 0 +++\n')
            self.assertIsNone(rehearsal.trace_summary(trace, (lane,))["lane_exits"][0]["daemon_exit"])

    def test_collector_rejects_unsafe_receipt_or_truncated_trace(self):
        rehearsal = self.module()
        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            receipt = trace.with_name("collector-complete.json")
            for case, contents, mode in [
                ("open permissions", b"1 +++ exited with 0 +++\n", 0o644),
                ("hard link", b"1 +++ exited with 0 +++\n", 0o600),
                ("truncated", b"1 +++ exited with 0 +++", 0o600),
            ]:
                with self.subTest(case=case):
                    trace.write_bytes(contents)
                    trace.chmod(0o600)
                    receipt.write_text(json.dumps({"observed_bytes": len(contents), "retained_bytes": len(contents)}))
                    receipt.chmod(mode)
                    linked = receipt.with_name("linked")
                    if case == "hard link":
                        linked.hardlink_to(receipt)
                    try:
                        self.assertEqual(rehearsal.trace_summary(trace, ())["collector"], "invalid")
                    finally:
                        linked.unlink(missing_ok=True)

    def test_rehearsal_uses_only_old_seed_and_reports_safe_failure(self):
        rehearsal = self.module()
        from contextlib import nullcontext

        def import_seed(reader, ledger, digest, run, prefix, parent):
            self.assertIs(reader, marker)
            self.assertEqual(run, 47512873154)
            self.assertTrue(prefix.endswith("/run-47512873154-1/"))
            self.assertEqual(len(json.loads(ledger)["objects"]), 1)
            return parent / "seed"

        marker = object()
        with TemporaryDirectory() as root:
            scratch = Path(root)
            context = SimpleNamespace(scratch=scratch, candidate=scratch / "src", toolchain=scratch / "tools",
                                      sandbox=object(), sccache=Path("/unused"))
            with (patch.object(rehearsal, "verify_release_sandbox"),
                  patch.object(rehearsal.build.policy, "verify_checkout"),
                  patch.object(rehearsal, "seed_volume", return_value=nullcontext(scratch / "volume")),
                  patch.object(rehearsal, "import_seed", side_effect=import_seed),
                  patch.object(rehearsal, "protect_seed", return_value={}),
                  patch.object(rehearsal.build, "build_and_test", side_effect=lambda *a, release_runner:
                               release_runner(None, None, None)),
                  patch.object(rehearsal, "launch_traced_release",
                               side_effect=PolicyError("traced desktop release: isolated command exited 153"))):
                result = rehearsal.rehearse(context, lambda: marker)
        self.assertEqual(result["stage"], "release")
        self.assertEqual(result["isolated_exit"], 153)
        self.assertEqual(result["status"], "failed")
        self.assertNotIn("/tmp", json.dumps(result))

    def test_diag_cannot_run_with_either_existing_gate(self):
        rehearsal = self.module()
        sha = "a" * 40
        env = {"GITHUB_REPOSITORY": "intgral-ai/intcad-client", "GITHUB_REPOSITORY_ID": "1472230509",
               "GITHUB_REF": "refs/heads/main", "GITHUB_REF_PROTECTED": "true", "GITHUB_EVENT_NAME": "workflow_dispatch",
               "GITHUB_WORKFLOW_REF": rehearsal.WORKFLOW_REF, "GITHUB_RUN_ATTEMPT": "1", "GITHUB_RUN_ID": "45",
               "GITHUB_SHA": sha, "GITHUB_WORKFLOW_SHA": sha, "GITHUB_ACTOR_ID": "7",
               "CACHE_COPY_DIAG_ENABLED": "true", "CACHE_COPY_DIAG_SHA": sha, "CACHE_COPY_DIAG_ACTOR_ID": "7"}
        self.assertEqual(rehearsal.authorize_rehearsal(env), 45)
        for patch_env in ({"CACHE_COPY_ENABLED": "true"}, {"CACHE_COPY_QUALIFY_ENABLED": "true"},
                          {"GITHUB_RUN_ATTEMPT": "2"}, {"GITHUB_WORKFLOW_SHA": "b" * 40}):
            with self.assertRaises(TransferError):
                rehearsal.authorize_rehearsal(env | patch_env)

    def test_successful_build_still_requires_strict_trace_and_unchanged_seed(self):
        rehearsal = self.module()
        from contextlib import contextmanager

        @contextmanager
        def volume(scratch, cleanup_fails):
            try:
                yield scratch / "volume"
            finally:
                if cleanup_fails:
                    raise RuntimeError("private path or payload in cleanup")

        errors = {
            "incomplete-trace": TransferError("controller trace ended inside a syscall"),
            "verify-and-cleanup": TransferError("controller trace ended inside a syscall"),
            "summary-failure": TransferError("controller trace ended inside a syscall"),
            "outcome-mismatch": TransferError("lookup or terminal result does not match lane"),
            "outcome-summary-failure": TransferError("lookup or terminal result does not match lane"),
            "unknown-trace": TransferError("private path or payload must not be copied"),
            "file-policy": rehearsal.PolicyError("cannot open private path or payload"),
        }
        for case, reason_code in (("exact", None), ("incomplete-trace", "unfinished-syscall"),
                                  ("verify-and-cleanup", "unfinished-syscall"), ("unknown-trace", "unknown"),
                                  ("summary-failure", "unfinished-syscall"),
                                  ("outcome-mismatch", "daemon-outcome-mismatch"),
                                  ("outcome-summary-failure", "daemon-outcome-mismatch"),
                                  ("file-policy", "evidence-file-policy"), ("changed-seed", None)):
            with self.subTest(case=case), TemporaryDirectory() as root:
                scratch = Path(root)
                context = SimpleNamespace(scratch=scratch, candidate=scratch / "src", toolchain=scratch / "tools",
                                          sandbox=object(), sccache=Path("/unused"))

                pins = pinned_release_inputs(Path("/unused"))

                def lane_log(lane, pid, message):
                    body = message + "\n"
                    return (f'{pid} write(2<{lane.daemon_log}>, {json.dumps(body)}, {len(body)}) = {len(body)}\n')

                def capture(*_, trace, **__):
                    if case == "outcome-summary-failure":
                        trace.write_text('4 <... write resumed>) = 0\n')
                    elif case == "outcome-mismatch":
                        trace.write_text(lane_log(pins.hit, 30, f"sccache::server] DiskCache::get({pins.hit.key})")
                                         + lane_log(pins.hit, 30, "sccache::server] [solidcraft_geom]: compile result: cache miss")
                                         + lane_log(pins.novel, 31, f"sccache::server] DiskCache::get({pins.novel.key})")
                                         + lane_log(pins.novel, 31, "sccache::server] [profiling]: compile result: cache miss"))
                    else:
                        trace.write_text('987654 ???( <unfinished ...>\n987654 +++ killed by SIGKILL +++\n'
                                         + ('4 <... write resumed>) = 0\n' if case == "summary-failure" else ""))

                with (patch.object(rehearsal, "verify_release_sandbox"),
                      patch.object(rehearsal.build.policy, "verify_checkout"),
                      patch.object(rehearsal, "seed_volume",
                                   return_value=volume(scratch, case == "verify-and-cleanup")),
                      patch.object(rehearsal, "import_seed", return_value=scratch / "volume/seed"),
                      patch.object(rehearsal, "protect_seed", return_value={}),
                      patch.object(rehearsal.build, "build_and_test", side_effect=lambda *a, release_runner:
                                   release_runner(None, DESKTOP_RELEASE_ARGV, {})),
                      patch.object(rehearsal, "launch_traced_release", side_effect=capture),
                      patch.object(rehearsal, "SEED_BYTES", 4),
                      patch.object(rehearsal, "SEED_SHA256", sha256(b"seed")),
                      patch.object(rehearsal, "read_regular",
                                   return_value=b"oops" if case == "changed-seed" else b"seed"),
                      patch.object(rehearsal, "verify_trace_outcomes",
                                    side_effect=errors.get(case))
                      as verify):
                    result = rehearsal.rehearse(context, lambda: object(), stage_report=scratch / "stage.json")
                progress = json.loads((scratch / "stage.json").read_text())
                self.assertEqual(set(progress), {"schema", "stage"})
                self.assertEqual(progress["stage"], result["stage"])
                self.assertNotIn("private", json.dumps(progress))
                self.assertEqual(result["status"], "diagnostic-only" if case == "exact" else "failed")
                self.assertEqual(result["strict_trace_verified"], case == "exact")
                self.assertEqual(result.get("strict_trace_reason"), reason_code)
                pending = [{"syscall_family": "undecoded", "terminal": "signaled",
                            "relationship": "unattributed", "count": 1}]
                self.assertEqual(result.get("strict_trace_pending"),
                                 pending if reason_code == "unfinished-syscall" and case != "summary-failure" else None)
                lane_outcomes = [{"lane": "seed", "lookup": "matching", "terminal": "other-outcome"},
                                 {"lane": "novel", "lookup": "matching", "terminal": "expected"}]
                self.assertEqual(result.get("strict_trace_lanes"),
                                 lane_outcomes if case == "outcome-mismatch" else None)
                self.assertNotIn("private path or payload", json.dumps(result))
                self.assertNotIn("987654", json.dumps(result))
                if case != "changed-seed":
                    verify.assert_called_once()

    def test_stage_progress_is_fixed_and_does_not_raise(self):
        rehearsal = self.module()
        with TemporaryDirectory() as root:
            path = Path(root) / "stage.json"
            mark = rehearsal._stage_progress(path)
            mark("seed-read")
            self.assertEqual(json.loads(path.read_text()), {"schema": 1, "stage": "seed-read"})
            with patch.object(rehearsal.os, "replace", side_effect=OSError("private")):
                mark("strict-trace")

    def test_pending_summary_uses_fixed_categories_for_build_and_daemon(self):
        rehearsal = self.module()
        pins = pinned_release_inputs(Path("/unused"))
        argv = json.dumps(list(DESKTOP_RELEASE_ARGV))
        startup = f"sccache::server] start_server: {pins.novel.socket}\n"
        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            trace.write_text(
                '11 clone(child_stack=NULL) = 21\n'
                '11 clone(child_stack=NULL) = 41\n'
                '21 execve("/inputs/sccache", ["/inputs/sccache", "--start-server"], 0x1) = 0\n'
                '21 clone(child_stack=NULL) = 22\n'
                f'22 write(2<{pins.novel.daemon_log}>, {json.dumps(startup)}, {len(startup)}) = {len(startup)}\n'
                '22 clone(child_stack=NULL, flags=CLONE_THREAD) = 23\n'
                '23 accept4(4, private-payload <unfinished ...>\n'
                '23 +++ exited with 0 +++\n'
                f'41 execve("/tools/bin/cargo", {argv}, 0x1) = 0\n'
                '41 clone(child_stack=NULL) = 42\n'
                '42 write(1, "private-payload", 15 <unfinished ...>\n'
                '11 ????( <unfinished ...>\n'
                '11 +++ exited with 1 +++\n'
            )
            summary = rehearsal.pending_trace_summary(trace, (pins.hit, pins.novel))
            self.assertEqual(summary, [
                {"syscall_family": "socket", "terminal": "exited-zero", "relationship": "cache-tree", "count": 1},
                {"syscall_family": "storage", "terminal": "no-direct-terminal", "relationship": "build-tree", "count": 1},
                {"syscall_family": "undecoded", "terminal": "exited-nonzero", "relationship": "supervisor", "count": 1},
            ])
            self.assertNotIn("private-payload", json.dumps(summary))

    def test_lane_outcome_summary_reports_fixed_lookup_and_terminal_states(self):
        rehearsal = self.module()
        pins = pinned_release_inputs(Path("/unused"))
        lanes = (pins.hit, pins.novel)

        def log(lane, pid, message):
            body = message + "\n"
            return f'{pid} write(2<{lane.daemon_log}>, {json.dumps(body)}, {len(body)}) = {len(body)}\n'

        def lines(seed_lookup=None, seed_terms=None):
            if seed_lookup is None:
                seed_lookup = [f"sccache::server] DiskCache::get({pins.hit.key})"]
            seed_terms = ["sccache::server] [solidcraft_geom]: compile result: cache hit"] if seed_terms is None else seed_terms
            return ("".join(log(pins.hit, 30, item) for item in seed_lookup + seed_terms)
                    + log(pins.hit, 30, "private path or payload must not be copied")
                    + log(pins.novel, 31, f"sccache::server] DiskCache::get({pins.novel.key})")
                    + log(pins.novel, 31, "sccache::server] [profiling]: compile result: cache miss"))

        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            for case, seed_lookup, seed_terms, expected in (
                ("expected", None, None, ("matching", "expected")),
                ("missing lookup", [], None, ("absent", "expected")),
                ("duplicate lookup", [f"sccache::server] DiskCache::get({pins.hit.key})"] * 2,
                 None, ("multiple", "expected")),
                ("missing terminal", None, [], ("matching", "absent")),
                ("duplicate terminal", None, ["sccache::server] [solidcraft_geom]: compile result: cache hit"] * 2,
                 ("matching", "multiple")),
                ("different key", [f"sccache::server] DiskCache::get({'a' * 64})"], None, ("different-key", "expected")),
                ("same outcome other crate", None,
                 ["sccache::server] [other]: compile result: cache hit"], ("matching", "different-crate")),
                ("partial terminal", None, ["sccache::server] [solidcraft_geom]: compile result: cache"],
                 ("matching", "unrecognized")),
            ):
                with self.subTest(case=case):
                    trace.write_text(lines(seed_lookup, seed_terms))
                    summary = rehearsal.lane_outcome_summary(trace, lanes)
                    self.assertEqual((summary[0]["lookup"], summary[0]["terminal"]), expected)
                    self.assertEqual(summary[1], {"lane": "novel", "lookup": "matching", "terminal": "expected"})
                    rendered = json.dumps(summary)
                    self.assertNotIn("private", rendered)
                    self.assertNotIn(pins.hit.key, rendered)
                    self.assertNotIn(pins.novel.key, rendered)
                    self.assertNotIn("30", rendered)
                    self.assertNotIn("31", rendered)

    def test_pending_terminal_does_not_belong_to_a_previous_task(self):
        rehearsal = self.module()
        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            trace.write_text('21 +++ exited with 0 +++\n'
                             '11 clone(child_stack=NULL) = 21\n'
                             '21 ???( <unfinished ...>\n')
            self.assertEqual(rehearsal.pending_trace_summary(trace, ()), [
                {"syscall_family": "undecoded", "terminal": "no-direct-terminal",
                 "relationship": "unattributed", "count": 1},
            ])

    def test_pending_child_can_run_before_its_fork_resume(self):
        rehearsal = self.module()
        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            trace.write_text('11 clone(child_stack=NULL <unfinished ...>\n'
                             '21 ???( <unfinished ...>\n'
                             '11 <... clone resumed>) = 21\n'
                             '21 +++ killed by SIGKILL +++\n')
            self.assertEqual(rehearsal.pending_trace_summary(trace, ()), [
                {"syscall_family": "undecoded", "terminal": "signaled",
                 "relationship": "unattributed", "count": 1},
            ])

    def test_pending_daemon_relationship_requires_order_and_unique_lane_ownership(self):
        rehearsal = self.module()
        pins = pinned_release_inputs(Path("/unused"))
        lanes = (pins.hit, pins.novel)

        def announce(lane):
            marker = f"sccache::server] start_server: {lane.socket}\n"
            return f'22 write(2<{lane.daemon_log}>, {json.dumps(marker)}, {len(marker)}) = {len(marker)}\n'

        start = '21 execve("/inputs/sccache", ["/inputs/sccache", "--start-server"], 0x1) = 0\n'
        fork = '21 clone(child_stack=NULL) = 22\n'
        partial = '22 accept4(4, 0x0 <unfinished ...>\n'
        with TemporaryDirectory() as root:
            trace = Path(root) / "trace"
            for case, body in {
                "starter after announcement": fork + announce(lanes[0]) + start,
                "starter after fork": fork + start + announce(lanes[0]),
                "same task claims both lanes": start + fork + "".join(map(announce, lanes)),
            }.items():
                with self.subTest(case=case):
                    trace.write_text(body + partial)
                    self.assertEqual(rehearsal.pending_trace_summary(trace, lanes), [
                        {"syscall_family": "socket", "terminal": "no-direct-terminal",
                         "relationship": "ambiguous", "count": 1},
                    ])

    def test_main_mints_one_reader_even_if_all_build_checks_pass(self):
        rehearsal = self.module()
        context = object()
        client = object()
        with (patch.object(sys, "argv", ["rehearsal"]),
              patch.dict("os.environ", {"GITHUB_WORKSPACE": "/controller", "GITHUB_SHA": "a" * 40}),
              patch.object(rehearsal, "authorize_rehearsal", return_value=45),
              patch.object(rehearsal, "prepare_desktop_context", return_value=context),
              patch.object(rehearsal, "_store_with_policy", return_value=client) as mint,
              patch.object(rehearsal, "rehearse", side_effect=lambda ctx, reader, **kwargs:
                           {"status": "diagnostic-only", "reader": reader() is client}),
              patch("builtins.print")):
            rehearsal.main()
        mint.assert_called_once()
        _, run, phase, policy = mint.call_args.args
        self.assertEqual((run, phase), (45, "seed-read"))
        actions = {statement["Action"] for statement in json.loads(policy)["Statement"]}
        self.assertEqual(actions, {"s3:ListBucket", "s3:GetObject"})

    def test_workflow_diagnose_never_uploads_or_activates_other_jobs(self):
        path = Path(__file__).resolve().parents[1] / "workflows/cache-private-copy.yml"
        write_jobs, diag = path.read_text().split("\n  diagnose:\n", 1)
        self.assertEqual(write_jobs.count("vars.CACHE_COPY_DIAG_ENABLED != 'true'"), 2)
        self.assertNotIn("upload-artifact", diag)
        self.assertIn("vars.CACHE_COPY_ENABLED != 'true'", diag)
        self.assertIn("vars.CACHE_COPY_QUALIFY_ENABLED != 'true'", diag)
        self.assertIn("inputs.producer_receipts_zip_b64 == ''", diag)
        self.assertIn("INTCAD_CACHE_REHEARSAL_WORKFLOW", diag)
        self.assertIn("if: ${{ failure() }}", diag)
        self.assertIn("--report \"$RUNNER_TEMP/cache-diag-report.json\"", diag)
        self.assertIn("    timeout-minutes: 80\n", diag.split("    steps:\n", 1)[0])
