import json
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

from client_cache_pilot_execute import PilotExecutionError, _run, execute
from test_client_cache_pilot_stats import S3_LOCATION, native_stats


def enter(case, manager):
    """TestCase.enterContext, which is Python 3.11+: the jobs run Jammy's 3.10."""
    value = manager.__enter__()
    case.addCleanup(manager.__exit__, None, None, None)
    return value


class PilotExecutionTest(unittest.TestCase):
    def setUp(self):
        scratch = enter(self, tempfile.TemporaryDirectory())
        self.root = Path(scratch) / "run"
        self.root.mkdir(mode=0o700)
        self.workspace = Path(scratch) / "src"
        self.workspace.mkdir()
        self.sccache = Path(scratch) / "sccache"
        self.sccache.touch(mode=0o700)
        self.base = {
            "PATH": "/usr/bin:/bin", "HOME": scratch,
            "AWS_PROFILE": "stale", "RUSTC_WRAPPER": "ambient-wrapper",
            "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "ambient-token", "SCCACHE_ENDPOINT": "stale",
        }
        self.session = {
            "AWS_ACCESS_KEY_ID": "private-key", "AWS_SECRET_ACCESS_KEY": "private-secret",
            "AWS_SESSION_TOKEN": "private-token",
        }
        self.native = native_stats()
        self.native["cache_location"] = S3_LOCATION
        empty = {"counts": {}, "adv_counts": {}}
        self.native["stats"].update(cache_misses=empty, cache_errors=empty,
                                    cache_timeouts=0, cache_write_errors=0, cache_writes=0)
        self.calls = []
        self.failing = set()
        self.bad_smoke = False
        self.stop_attempted = False
        self.daemon_exits = True
        self.daemon_exit_code = 0
        self.daemon_killed = False
        self.daemon_returncode = None
        self.unreapable = False
        self.oversized_stats = False
        self.daemon = Mock(spec=subprocess.Popen)
        self.daemon.poll.side_effect = lambda: self.daemon_returncode
        self.daemon.wait.side_effect = self.wait
        self.daemon.kill.side_effect = self.kill
        enter(self, patch("client_cache_pilot_execute.subprocess.Popen", side_effect=self.launch))
        enter(self, patch("client_cache_pilot_execute._owned_socket", side_effect=self.owned_socket))
        enter(self, patch("client_cache_pilot_execute._run", side_effect=self.run_fixture))

    def launch(self, argv, *, cwd, env, **_):
        self.assertEqual(cwd, self.workspace)
        self.calls.append((argv, env, None))
        if "launch" in self.failing:
            raise OSError("private-startup-error")
        return self.daemon

    def owned_socket(self, daemon, address, timeout):
        self.assertIs(daemon, self.daemon)
        self.assertEqual(address, Path(self.calls[0][1]["SCCACHE_SERVER_UDS"]))
        self.assertGreater(timeout, 0)
        if "socket-replaced-during-build" in self.failing and any(
            argv[0] == "cargo" for argv, _, _ in self.calls
        ):
            raise PilotExecutionError("Pilot cache socket is not owned.")
        return self.daemon_returncode is None and "socket" not in self.failing

    def kill(self):
        self.daemon_killed = True

    def wait(self, *, timeout):
        self.assertGreater(timeout, 0)
        if self.unreapable or not (self.daemon_killed or (self.stop_attempted and self.daemon_exits)):
            raise subprocess.TimeoutExpired("sccache", timeout)
        self.daemon_returncode = -9 if self.daemon_killed else self.daemon_exit_code
        return self.daemon_returncode

    def run_fixture(self, argv, *, cwd, env, timeout, output_limit=None):
        self.assertEqual(cwd, self.workspace)
        self.assertGreater(timeout, 0)
        self.calls.append((argv, env, output_limit))
        operation = argv[1] if len(argv) > 1 else "smoke"
        if operation == "--stop-server":
            self.stop_attempted = True
        if operation in self.failing:
            raise subprocess.CalledProcessError(1, argv, output=b"private-stdout",
                                                stderr=b"private-stderr")
        if argv[0] == "cargo":
            self.assertEqual(argv[:-1], ("cargo", "+1.99.1", "build", "--release", "--locked", "--target-dir"))
            target = Path(argv[-1])
            self.assertTrue(target.is_dir())
            self.assertEqual(list(target.iterdir()), [])
            binary = target / "release/intcad-client-diagnostic"
            binary.parent.mkdir()
            binary.touch(mode=0o700)
            if "daemon-died-during-build" in self.failing:
                self.daemon_returncode = 0
        if operation == "--show-stats":
            if self.oversized_stats:
                return b" " * (output_limit + 1) + json.dumps(self.native).encode()
            return json.dumps(self.native).encode()
        if operation == "--self-test-save-reopen":
            if self.bad_smoke:
                return b"private-stdout"
            return b"PASS design_save_formats_reopen_and_preserve_atomic_backups\n"
        return b""

    def execute(self, **kwargs):
        return execute(**({
            "workspace": self.workspace, "sccache": self.sccache, "runtime": self.root,
            "base": self.base, "mode": "reader", "session": self.session,
        } | kwargs))

    def test_qualified_result_only_after_stop_and_exact_binary_checks(self):
        result = self.execute()
        start, build, stats, stop, first, second = self.calls
        self.assertEqual(start[0], (str(self.sccache),))
        daemon_only = {"SCCACHE_START_SERVER": "1", "SCCACHE_NO_DAEMON": "1"}
        self.assertEqual({name: start[1].get(name) for name in daemon_only}, daemon_only)
        self.assertEqual(stats[0], (str(self.sccache), "--show-stats", "--stats-format=json"))
        self.assertEqual(stop[0], (str(self.sccache), "--stop-server"))
        self.assertTrue(0 < stats[2] <= 1024 * 1024)
        binary = str(Path(build[0][-1]) / "release/intcad-client-diagnostic")
        self.assertEqual(first[0], (binary,))
        self.assertEqual(second[0], (binary, "--self-test-save-reopen"))
        self.assertEqual(start[1]["SCCACHE_S3_RW_MODE"], "READ_ONLY")
        self.assertEqual(build[1]["RUSTC_WRAPPER"], str(self.sccache))
        self.assertEqual(stats[1]["SCCACHE_SERVER_UDS"], start[1]["SCCACHE_SERVER_UDS"])
        self.assertEqual(stop[1]["SCCACHE_SERVER_UDS"], start[1]["SCCACHE_SERVER_UDS"])
        for _, env, _ in (build, stats, stop, first, second):
            self.assertFalse((self.session.keys() | daemon_only.keys()) & env.keys())
        for _, env, _ in self.calls:
            self.assertFalse(env.keys() & {"AWS_PROFILE", "ACTIONS_ID_TOKEN_REQUEST_TOKEN", "SCCACHE_ENDPOINT"})
        for _, env, _ in (first, second):
            self.assertFalse(any(key.startswith("SCCACHE_") for key in env))
            self.assertNotIn("RUSTC_WRAPPER", env)
        self.assertEqual({k: start[1][k] for k in self.session}, self.session)
        self.assertGreaterEqual(result.pop("build_seconds"), 0)
        self.assertEqual(result, {
            "schema": 1, "status": "qualified", "arm": "reader",
            "cache_hits": 18, "cache_misses": 0, "cache_errors": 0, "cache_read_errors": 0,
            "cache_timeouts": 0, "cache_write_errors": 0, "cache_writes": 0,
        })
        self.assertEqual(list(self.root.rglob("*.json")), [])
        self.assertEqual(self.daemon_returncode, 0)
        self.assertFalse(self.daemon_killed)

    def test_wrong_backend_falls_back_without_hit_claim_or_writer_retry(self):
        self.native["cache_location"] = "Local disk: private-location"
        self.native["stats"].update(
            cache_misses={"counts": {"Rust": 3}, "adv_counts": {"rust": 3}},
            cache_writes=3,
        )
        result = self.execute(mode="writer", allow_fallback=True)
        start, cached, _, stop, fallback, first, second = self.calls
        self.assertEqual(start[1]["SCCACHE_S3_RW_MODE"], "READ_WRITE")
        self.assertEqual(stop[0][1], "--stop-server")
        self.assertNotEqual(cached[0][-1], fallback[0][-1])
        self.assertFalse(any(key.startswith("SCCACHE_") for key in fallback[1]))
        self.assertFalse(self.session.keys() & fallback[1].keys())
        self.assertFalse(fallback[1].get("RUSTC_WRAPPER"))
        binary = str(Path(fallback[0][-1]) / "release/intcad-client-diagnostic")
        self.assertEqual(first[0], (binary,))
        self.assertEqual(second[0], (binary, "--self-test-save-reopen"))
        self.assertGreaterEqual(result.pop("build_seconds"), 0)
        self.assertEqual(result, {"schema": 1, "status": "fallback", "arm": "writer"})

    def test_fallback_is_not_success_when_save_reopen_output_is_wrong(self):
        self.failing.add("--show-stats")
        self.bad_smoke = True
        with self.assertRaisesRegex(PilotExecutionError, "diagnostic") as error:
            self.execute(allow_fallback=True)
        self.assertNotIn("private-stdout", str(error.exception))
        self.assertEqual(self.calls[-1][0][-1], "--self-test-save-reopen")

    def test_bad_qualified_smoke_does_not_trigger_fallback(self):
        self.bad_smoke = True
        with self.assertRaisesRegex(PilotExecutionError, "diagnostic"):
            self.execute(allow_fallback=True)
        self.assertEqual(sum(argv[0] == "cargo" for argv, _, _ in self.calls), 1)

    def test_failed_stop_disallows_success_or_fallback(self):
        self.failing.add("--stop-server")
        with self.assertRaisesRegex(PilotExecutionError, "shutdown") as error:
            self.execute(allow_fallback=True)
        self.assertNotIn("private-stderr", str(error.exception))
        self.assertEqual(self.calls[-1][0][-1], "--stop-server")
        self.assertEqual(self.daemon_returncode, -9)

    def test_stop_acknowledgement_alone_does_not_prove_shutdown(self):
        self.daemon_exits = False
        with self.assertRaisesRegex(PilotExecutionError, "shutdown"):
            self.execute(allow_fallback=True)
        self.assertEqual(self.calls[-1][0][-1], "--stop-server")
        self.assertEqual(self.daemon_returncode, -9)

    def test_failed_launch_does_not_send_stop_to_a_socket(self):
        self.failing.add("launch")
        with self.assertRaises(PilotExecutionError) as error:
            self.execute(mode="writer")
        self.assertNotIn("private-startup-error", str(error.exception))
        self.assertEqual([argv for argv, _, _ in self.calls], [(str(self.sccache),)])

    def test_unexpected_exit_during_build_never_earns_receipt(self):
        self.failing.add("daemon-died-during-build")
        with self.assertRaisesRegex(PilotExecutionError, "shutdown"):
            self.execute(allow_fallback=True)
        self.assertEqual([argv[0] for argv, _, _ in self.calls], [str(self.sccache), "cargo"])

    def test_replacement_socket_does_not_get_stats_stop_or_fallback(self):
        self.failing.add("socket-replaced-during-build")
        with self.assertRaisesRegex(PilotExecutionError, "shutdown"):
            self.execute(mode="writer", allow_fallback=True)
        (_, _, _), (cargo, compiler_env, _) = self.calls
        self.assertEqual(cargo[0], "cargo")
        self.assertFalse(self.session.keys() & compiler_env.keys())
        self.assertTrue(self.daemon_killed)  # Only the originally owned process.
        self.assertFalse(self.stop_attempted)

    def test_nonzero_daemon_exit_after_native_stop_never_earns_receipt(self):
        self.daemon_exit_code = 1
        with self.assertRaisesRegex(PilotExecutionError, "shutdown"):
            self.execute(allow_fallback=True)
        self.assertEqual(self.calls[-1][0][-1], "--stop-server")
        self.assertFalse(self.daemon_killed)

    def test_invalid_mode_or_session_never_reaches_fallback_or_subprocess(self):
        for options in ({"mode": "Writer"}, {"session": {"AWS_ACCESS_KEY_ID": "private-key"}}):
            with self.subTest(options=options.keys()):
                with self.assertRaises(ValueError) as error:
                    self.execute(allow_fallback=True, **options)
                self.assertNotIn("private-key", str(error.exception))
        self.assertEqual(self.calls, [])

    def test_missing_or_whitespace_session_never_reaches_subprocess(self):
        for session in (None, self.session | {"AWS_SESSION_TOKEN": "private-token "}):
            with self.subTest(missing=session is None):
                with self.assertRaises(ValueError) as error:
                    self.execute(allow_fallback=True, session=session)
                self.assertNotIn("private-token", str(error.exception))
        self.assertEqual(self.calls, [])

    def test_unconfirmed_teardown_prevents_fallback_after_startup_timeout(self):
        self.failing.add("socket")
        self.unreapable = True
        with patch("client_cache_pilot_execute._START_SECONDS", 0.01):
            with self.assertRaisesRegex(PilotExecutionError, "teardown"):
                self.execute(allow_fallback=True)
        self.assertTrue(self.daemon_killed)
        self.assertEqual([argv for argv, _, _ in self.calls], [(str(self.sccache),)])

    def test_rejects_nonprivate_or_nonfresh_runtime_before_launch(self):
        self.root.chmod(0o755)
        with self.assertRaises(ValueError):
            self.execute(allow_fallback=True)
        self.root.chmod(0o700)
        (self.root / "unrelated").touch()
        with self.assertRaises(ValueError):
            self.execute(allow_fallback=True)
        self.assertEqual(self.calls, [])

    def test_rejects_renamed_executable_and_alias_to_renamed_executable(self):
        renamed = self.sccache.with_name("renamed")
        self.sccache.rename(renamed)
        self.sccache.symlink_to(renamed)
        for binary in (renamed, self.sccache):
            with self.subTest(binary=binary.name):
                with self.assertRaises(ValueError):
                    self.execute(sccache=binary, allow_fallback=True)
        self.assertEqual(self.calls, [])

    def test_both_service_and_stock_notification_socket_paths_are_bounded(self):
        for length in (90, 96):
            with self.subTest(runtime_bytes=length):
                prefix_bytes = len(os.fsencode(self.root.parent)) + 1
                runtime = self.root.with_name("x" * (length - prefix_bytes))
                runtime.mkdir(mode=0o700)
                with self.assertRaises(ValueError):
                    self.execute(runtime=runtime, allow_fallback=True)
                self.assertEqual(list(runtime.iterdir()), [])
        self.assertEqual(self.calls, [])

    def test_stock_notification_path_can_use_the_full_unix_socket_bound(self):
        prefix_bytes = len(os.fsencode(self.root.parent)) + 1
        runtime = self.root.with_name("x" * (84 - prefix_bytes))
        runtime.mkdir(mode=0o700)
        self.assertEqual(self.execute(runtime=runtime)["status"], "qualified")
        notify = Path(self.calls[0][1]["TMPDIR"]) / "sccache123456" / "sock"
        self.assertEqual(len(os.fsencode(notify)), 107)

    def test_oversized_stats_do_not_qualify(self):
        self.oversized_stats = True
        with self.assertRaises(PilotExecutionError):
            self.execute()
        self.assertEqual(self.calls[-1][0][-1], "--stop-server")


class ProcessTest(unittest.TestCase):
    def test_slow_foreground_child_without_socket_is_reaped_before_fallback(self):
        with tempfile.TemporaryDirectory() as directory:
            workspace = Path(directory)
            sccache = workspace / "sccache"
            sccache.write_text(
                f"#!{sys.executable}\n"
                "import os, pathlib, sys, time\n"
                "if sys.argv[1:] == ['--stop-server']: sys.exit(1)\n"
                "pathlib.Path('started').write_text(str(os.getpid()))\n"
                "time.sleep(30)\n"
            )
            sccache.chmod(0o700)
            runtime = workspace / "private"
            runtime.mkdir(mode=0o700)
            source = workspace / "src"
            source.mkdir()
            session = {"AWS_ACCESS_KEY_ID": "fake", "AWS_SECRET_ACCESS_KEY": "fake",
                       "AWS_SESSION_TOKEN": "fake"}
            children = []
            original_popen = subprocess.Popen

            def launch(argv, **kwargs):
                child = original_popen(argv, **kwargs)
                children.append((argv, child))
                self.addCleanup(child.wait, timeout=5)
                self.addCleanup(child.kill)
                return child

            def command(argv, **kwargs):
                if argv[0] == str(sccache):
                    return _run(argv, **kwargs)
                if argv[0] == "cargo":
                    self.assertEqual(len(children), 1)
                    (args, child), = children
                    self.assertEqual(args, (str(sccache),))
                    self.assertEqual(int((source / "started").read_text()), child.pid)
                    self.assertEqual(child.returncode, -signal.SIGKILL)
                    with self.assertRaises(ChildProcessError):
                        os.waitpid(child.pid, os.WNOHANG)
                    binary = Path(argv[-1]) / "release/intcad-client-diagnostic"
                    binary.parent.mkdir()
                    binary.touch(mode=0o700)
                return b"PASS design_save_formats_reopen_and_preserve_atomic_backups\n"

            with (patch("client_cache_pilot_execute.subprocess.Popen", side_effect=launch),
                  patch("client_cache_pilot_execute._START_SECONDS", 0.75),
                  patch("client_cache_pilot_execute._run", side_effect=command)):
                result = execute(workspace=source, sccache=sccache, runtime=runtime, mode="writer",
                                 allow_fallback=True, session=session,
                                 base={"PATH": "/usr/bin:/bin", "HOME": directory})
            self.assertEqual(result["status"], "fallback")
            self.assertNotIn("cache_hits", result)

    def test_real_child_uses_bounded_private_output(self):
        with tempfile.TemporaryDirectory() as directory:
            for program, timeout, output_limit in (
                ("print('private-stdout' * 300_000)", 10, 1024),
                ("import time; time.sleep(30)", 0.1, None),
                ("print('private-stdout'); raise SystemExit(1)", 10, 1024),
            ):
                with self.subTest(program=program):
                    with self.assertRaises(PilotExecutionError) as error:
                        _run((sys.executable, "-c", program), cwd=Path(directory), env={},
                             timeout=timeout, output_limit=output_limit)
                    self.assertNotIn("private-stdout", str(error.exception))
            self.assertEqual(_run((sys.executable, "-c", "print('ok')"), cwd=Path(directory),
                                  env={}, timeout=10, output_limit=32), b"ok\n")

    def test_unix_peer_must_be_the_owned_live_child(self):
        from client_cache_pilot_execute import _owned_socket

        with tempfile.TemporaryDirectory() as directory:
            address = str(Path(directory) / "daemon.sock")
            program = (
                "import socket, sys\n"
                "with socket.socket(socket.AF_UNIX) as server:\n"
                "    server.bind(sys.argv[1]); server.listen()\n"
                "    print('ready', flush=True)\n"
                "    sys.stdin.read()\n"
            )
            with subprocess.Popen((sys.executable, "-c", program, address),
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
                try:
                    self.assertTrue(select.select([child.stdout], [], [], 5)[0])
                    self.assertEqual(child.stdout.readline(), b"ready\n")
                    self.assertTrue(_owned_socket(child, Path(address), 1))
                    foreign = Mock(pid=os.getpid(), poll=Mock(return_value=None))
                    with self.assertRaisesRegex(PilotExecutionError, "not owned"):
                        _owned_socket(foreign, Path(address), 1)
                    child.stdin.close()
                    child.wait(timeout=5)
                    self.assertFalse(_owned_socket(child, Path(address), 1))
                finally:
                    if child.poll() is None:
                        child.kill()
