"""Controller build timing tests; no product build or provider calls."""
import errno
import hashlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import contextmanager, nullcontext, redirect_stdout
from pathlib import Path
from unittest.mock import patch

import desktop_build_run as build

PREFIX = "INTCAD_BUILD_TIMING "
PHASES = (
    "native-dependencies",
    "toolchain",
    "platform-verification",
    "dependency-fetch",
    "cargo-metadata",
    "cargo-release-build",
    "binary-evidence",
    "cli-smoke",
    "staged-publish",
)


@contextmanager
def real_stdout():
    """Give telemetry a real fileno-backed stream; return its readable file."""
    with tempfile.TemporaryFile(mode="w+", encoding="utf-8") as output:
        with redirect_stdout(output):
            yield output


def read_text(output):
    output.seek(0)
    return output.read()


class BuildTimingTests(unittest.TestCase):
    def timing_event(self, output):
        lines = output.splitlines()
        self.assertEqual(len(lines), 1)
        self.assertTrue(lines[0].startswith(PREFIX), lines[0])
        return json.loads(lines[0][len(PREFIX):])

    def test_success_reports_integer_elapsed_milliseconds_and_status(self):
        with real_stdout() as output:
            with patch.object(build.time, "monotonic_ns", side_effect=[10**9, 3_500_999_999]):
                with build.timed_phase("dependency-fetch"):
                    pass
            event = self.timing_event(read_text(output))
        self.assertEqual(event, {"phase": "dependency-fetch", "elapsed_ms": 2500, "status": "passed"})
        self.assertIs(type(event["elapsed_ms"]), int)

    def test_stage_exception_is_preserved_and_reported_failed(self):
        failure = subprocess.CalledProcessError(37, ["cargo", "build"])
        with real_stdout() as output:
            with patch.object(build.time, "monotonic_ns", side_effect=[7_000_000_000, 10_000_000_999]), \
                    self.assertRaises(subprocess.CalledProcessError) as caught:
                with build.timed_phase("cargo-release-build"):
                    raise failure
            event = self.timing_event(read_text(output))
        self.assertIs(caught.exception, failure)
        self.assertEqual(event, {"phase": "cargo-release-build", "elapsed_ms": 3000, "status": "failed"})
        self.assertIs(type(event["elapsed_ms"]), int)

    def test_only_the_fixed_phase_ids_are_accepted(self):
        self.assertEqual(tuple(build.PHASES), PHASES)
        for name in PHASES:
            with self.subTest(name=name):
                with real_stdout() as output:
                    with patch.object(build.time, "monotonic_ns", return_value=0):
                        with build.timed_phase(name):
                            pass
                    event = self.timing_event(read_text(output))
                self.assertEqual(event["phase"], name)
        for name in ("", "native_dependencies", "cargo", "cargo-release-build ", "cli-smoke\nforged"):
            with self.subTest(name=name):
                with real_stdout() as output:
                    with self.assertRaises(ValueError):
                        build.timed_phase(name)
                    text = read_text(output)
                self.assertEqual(text, "")

    def test_build_stages_are_bracketed_without_changing_their_results(self):
        class FakeSandbox:
            def __init__(self, release):
                self.release = release
                self.phases = []

            def run(self, phase, argv, **kwargs):
                self.phases.append(phase)
                if phase == "desktop build":
                    self.release.mkdir(parents=True)
                    for name in build.policy.BINARIES:
                        (self.release / name).write_bytes(b"trusted fixture")
                return b"{}" if phase == "cargo metadata" else b""

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            candidate = root / "candidate"
            candidate.mkdir()
            scratch = root / "scratch"
            scratch.mkdir()
            out = root / "out"
            sandbox = FakeSandbox(scratch / f"target/{build.TARGET}/release")
            with real_stdout() as output:
                with patch.object(build.policy, "resolved_engine", return_value="test-engine"), \
                        patch.object(build, "dependency_proxy", return_value=nullcontext()), \
                        patch.object(build, "binary_evidence", return_value={}), \
                        patch.object(build, "test_native_save", return_value=[]):
                    engine, metadata_hash, binaries, tests = build.build_and_test(
                        sandbox, candidate, root / "toolchain", scratch, out,
                    )
                text = read_text(output)
            self.assertEqual((engine, tests), ("test-engine", []))
            self.assertEqual(metadata_hash, hashlib.sha256(b"{}").hexdigest())
            self.assertEqual(set(binaries), set(build.policy.BINARIES))
            self.assertEqual({path.name for path in out.iterdir()}, set(build.policy.BINARIES))
            phases = [json.loads(line[len(PREFIX):]) for line in text.splitlines()]
            self.assertEqual([event["phase"] for event in phases], [
                "dependency-fetch", "cargo-metadata", "cargo-release-build",
                "binary-evidence", "cli-smoke", "staged-publish",
            ])
            self.assertEqual({event["status"] for event in phases}, {"passed"})
            self.assertTrue(all(type(event["elapsed_ms"]) is int for event in phases))
            self.assertEqual(sandbox.phases, ["dependency fetch", "cargo metadata", "desktop build"])

    def test_release_values_reach_the_offline_cargo_steps_without_overriding_the_sandbox_allowlist(self):
        from test_desktop_build_native import release_values

        class RecordingSandbox:
            def __init__(self, release):
                self.release = release
                self.env = {}

            def run(self, phase, argv, **kwargs):
                self.env[phase] = kwargs["env"]
                if phase == "desktop build":
                    self.release.mkdir(parents=True)
                    for name in build.policy.BINARIES:
                        (self.release / name).write_bytes(b"trusted fixture")
                return b"{}" if phase == "cargo metadata" else b""

        def run_build(release_env):
            with tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                (root / "candidate").mkdir()
                scratch = root / "scratch"
                scratch.mkdir()
                sandbox = RecordingSandbox(scratch / f"target/{build.TARGET}/release")
                with real_stdout(), \
                        patch.object(build.policy, "resolved_engine", return_value="test-engine"), \
                        patch.object(build, "dependency_proxy", return_value=nullcontext()), \
                        patch.object(build, "binary_evidence", return_value={}), \
                        patch.object(build, "test_native_save", return_value=[]):
                    build.build_and_test(sandbox, root / "candidate", root / "toolchain", scratch,
                                         root / "out", release_env=release_env)
                return sandbox.env

        release = release_values()
        env = run_build(release)
        offline = build.CARGO_ENV | {"CARGO_NET_OFFLINE": "true"}
        self.assertEqual(env["desktop build"], offline | release)
        self.assertEqual(env["cargo metadata"], offline | release)
        self.assertEqual(env["dependency fetch"], build.CARGO_ENV | {"CARGO_TARGET_DIR": "/tmp/target"})
        for label, broken in (("overrides PATH", release | {"PATH": "/candidate/bin"}),
                              ("overrides CARGO_HOME", release | {"CARGO_HOME": "/candidate"}),
                              ("overrides offline", release | {"CARGO_NET_OFFLINE": "false"}),
                              ("not a release", release | {"SOLIDCRAFT_RELEASE": "0"})):
            with self.subTest(label=label), self.assertRaises(build.policy.PolicyError):
                run_build(broken)

    def test_sandbox_cache_values_may_not_override_the_offline_or_release_values(self):
        from test_desktop_build_native import release_values

        class RecordingSandbox:
            def __init__(self):
                self.phases = []

            def run(self, phase, argv, **kwargs):
                self.phases.append(phase)
                return b"{}" if phase == "cargo metadata" else b""

        for label, cache_env in (("CARGO_HOME", {"CARGO_HOME": "/sccache-data"}),
                                 ("PATH", {"PATH": "/sccache-bin"}),
                                 ("SOURCE_DATE_EPOCH", {"SOURCE_DATE_EPOCH": "315532800"}),
                                 ("case-folded", {"cargo_net_offline": "false"})):
            with self.subTest(label=label), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                (root / "candidate").mkdir()
                scratch = root / "scratch"
                scratch.mkdir()
                sandbox = RecordingSandbox()
                cache = {"env": {"RUSTC_WRAPPER": build.CACHE_BINARY_MOUNT} | cache_env,
                         "readonly": {}, "writable": {root / "cache": build.CACHE_DIRECTORY_MOUNT}}
                with real_stdout(), \
                        patch.object(build.policy, "resolved_engine", return_value="test-engine"), \
                        patch.object(build, "dependency_proxy", return_value=nullcontext()), \
                        patch.object(build, "prepare_sandbox_cache", return_value=cache), \
                        self.assertRaisesRegex(build.policy.PolicyError, "override"):
                    build.build_and_test(sandbox, root / "candidate", root / "toolchain", scratch,
                                         root / "out", release_env=release_values())
                self.assertNotIn("sccache wrapper probe", sandbox.phases)
                self.assertNotIn("desktop build", sandbox.phases)

    def test_a_candidate_cargo_env_table_is_refused_before_any_sandbox_step(self):
        class RecordingSandbox:
            def __init__(self):
                self.phases = []

            def run(self, phase, argv, **kwargs):
                self.phases.append(phase)
                return b""

        for place in ("desktop/.cargo/config.toml", ".cargo/config"):
            with self.subTest(place=place), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                config = root / "candidate" / place
                config.parent.mkdir(parents=True)
                config.write_text('[env]\nSOLIDCRAFT_RELEASE = { value = "0", force = true }\n')
                (root / "candidate/desktop").mkdir(exist_ok=True)
                scratch = root / "scratch"
                scratch.mkdir()
                sandbox = RecordingSandbox()
                with real_stdout(), patch.object(build, "dependency_proxy", return_value=nullcontext()), \
                        self.assertRaisesRegex(build.policy.PolicyError, "Cargo config"):
                    build.build_and_test(sandbox, root / "candidate", root / "toolchain", scratch, root / "out")
                self.assertEqual(sandbox.phases, [])

    def test_trusted_release_runner_retains_cargo_argv_and_native_checks(self):
        from unittest.mock import Mock

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            candidate = root / "candidate"
            candidate.mkdir()
            scratch = root / "scratch"
            scratch.mkdir()
            out = root / "out"
            sandbox = Mock()
            sandbox.run.return_value = b"{}"
            invoked = []

            def release_runner(actual_sandbox, argv, offline):
                self.assertIs(actual_sandbox, sandbox)
                self.assertEqual(offline["env"]["CARGO_NET_OFFLINE"], "true")
                self.assertEqual(offline["cwd"], "/src/desktop")
                self.assertNotIn("/fetch.sock", offline["readonly"].values())
                self.assertEqual(argv, ("/tools/bin/cargo", "build", "--release", "--target", build.TARGET,
                                        "--locked", "--offline", "-p", "solidcraft", "-p", "solidcraft-cli",
                                        "--bin", "intcad", "--bin", "intcad-cli"))
                release = scratch / f"target/{build.TARGET}/release"
                release.mkdir(parents=True)
                for name in build.policy.BINARIES:
                    (release / name).write_bytes(b"controller-tested fixture")
                invoked.append("release")

            with (real_stdout(), patch.object(build.policy, "resolved_engine", return_value="test-engine"),
                  patch.object(build, "dependency_proxy", return_value=nullcontext()),
                  patch.object(build, "binary_evidence", return_value={}) as binary,
                  patch.object(build, "test_native_save", return_value=[]) as cli):
                build.build_and_test(sandbox, candidate, root / "toolchain", scratch, out,
                                     release_runner=release_runner)
            self.assertEqual(invoked, ["release"])
            self.assertEqual(binary.call_count, 2)
            cli.assert_called_once()
            self.assertEqual({path.name for path in out.iterdir()}, set(build.policy.BINARIES))


class TimingOutputSinkTests(unittest.TestCase):
    def test_stream_without_fileno_gets_no_buffered_fallback(self):
        output = io.StringIO()
        with patch.object(build.time, "monotonic_ns", return_value=0), redirect_stdout(output):
            with build.timed_phase("cli-smoke"):
                pass
        self.assertEqual(output.getvalue(), "")

    def test_stage_errors_of_sink_error_types_are_never_suppressed(self):
        for failure in (
            ValueError("stage failed"),
            BrokenPipeError(errno.EPIPE, "stage failed"),
            OSError(errno.EIO, "stage failed"),
        ):
            with self.subTest(error=type(failure).__name__):
                with real_stdout() as output:
                    with patch.object(build.time, "monotonic_ns", return_value=0), \
                            self.assertRaises(type(failure)) as caught:
                        with build.timed_phase("cli-smoke"):
                            raise failure
                    text = read_text(output)
                self.assertIs(caught.exception, failure)
                self.assertIn('"status": "failed"', text)


SCRIPTS = Path(__file__).resolve().parent


def run_child(source, *, keep_reader=False):
    # Keep the child block-buffered; the regression is telemetry left in the
    # stdio buffer at interpreter shutdown.
    env = {key: value for key, value in os.environ.items() if key != "PYTHONUNBUFFERED"}
    read_fd, write_fd = os.pipe()
    if not keep_reader:
        os.close(read_fd)
    try:
        process = subprocess.run(
            [sys.executable, "-B", "-c", source], cwd=SCRIPTS, stdout=write_fd,
            stderr=subprocess.PIPE, text=True, timeout=30, env=env,
        )
    finally:
        os.close(write_fd)
    if not keep_reader:
        return process, ""
    with os.fdopen(read_fd, "r", encoding="utf-8") as reader:
        return process, reader.read()


class TimingShutdownTests(unittest.TestCase):
    SUCCESS = 'from desktop_build_run import timed_phase\nwith timed_phase("toolchain"):\n    pass\n'
    EXIT = 'from desktop_build_run import timed_phase\nwith timed_phase("toolchain"):\n    raise SystemExit(37)\n'
    ERROR = (
        'from desktop_build_run import timed_phase\n'
        'with timed_phase("toolchain"):\n'
        '    raise RuntimeError("stage-boom")\n'
    )

    def test_closed_pipe_keeps_success_exit_zero(self):
        process, _ = run_child(self.SUCCESS)
        self.assertEqual(process.returncode, 0, process.stderr)

    def test_closed_pipe_keeps_chosen_failure_exit(self):
        process, _ = run_child(self.EXIT)
        self.assertEqual(process.returncode, 37, process.stderr)

    def test_closed_pipe_keeps_the_original_stage_error(self):
        process, _ = run_child(self.ERROR)
        self.assertEqual(process.returncode, 1, process.stderr)
        self.assertIn("RuntimeError: stage-boom", process.stderr)
        self.assertNotIn("Exception ignored", process.stderr)

    def test_healthy_pipe_receives_one_timing_event(self):
        process, output = run_child(self.SUCCESS, keep_reader=True)
        self.assertEqual(process.returncode, 0, process.stderr)
        lines = output.splitlines()
        self.assertEqual(len(lines), 1)
        self.assertTrue(lines[0].startswith(PREFIX))
        event = json.loads(lines[0][len(PREFIX):])
        self.assertEqual(event["phase"], "toolchain")
        self.assertEqual(event["status"], "passed")
        self.assertIs(type(event["elapsed_ms"]), int)


if __name__ == "__main__":
    unittest.main()
