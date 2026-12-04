"""Controller build timing tests; no product build or provider calls."""
import errno
import hashlib
import io
import json
import subprocess
import tempfile
import unittest
from contextlib import nullcontext, redirect_stdout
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


class BuildTimingTests(unittest.TestCase):
    def timing_event(self, output):
        lines = output.splitlines()
        self.assertEqual(len(lines), 1)
        self.assertTrue(lines[0].startswith(PREFIX), lines[0])
        return json.loads(lines[0][len(PREFIX):])

    def test_success_reports_integer_elapsed_milliseconds_and_status(self):
        output = io.StringIO()
        with patch.object(build.time, "monotonic_ns", side_effect=[10**9, 3_500_999_999]), \
                redirect_stdout(output):
            with build.timed_phase("dependency-fetch"):
                pass
        event = self.timing_event(output.getvalue())
        self.assertEqual(event, {"phase": "dependency-fetch", "elapsed_ms": 2500, "status": "passed"})
        self.assertIs(type(event["elapsed_ms"]), int)

    def test_stage_exception_is_preserved_and_reported_failed(self):
        failure = subprocess.CalledProcessError(37, ["cargo", "build"])
        output = io.StringIO()
        with patch.object(build.time, "monotonic_ns", side_effect=[7_000_000_000, 10_000_000_999]), \
                redirect_stdout(output), self.assertRaises(subprocess.CalledProcessError) as caught:
            with build.timed_phase("cargo-release-build"):
                raise failure
        self.assertIs(caught.exception, failure)
        event = self.timing_event(output.getvalue())
        self.assertEqual(event, {"phase": "cargo-release-build", "elapsed_ms": 3000, "status": "failed"})
        self.assertIs(type(event["elapsed_ms"]), int)

    def test_only_the_fixed_phase_ids_are_accepted(self):
        self.assertEqual(tuple(build.PHASES), PHASES)
        for name in PHASES:
            with self.subTest(name=name):
                output = io.StringIO()
                with patch.object(build.time, "monotonic_ns", return_value=0), redirect_stdout(output):
                    with build.timed_phase(name):
                        pass
                self.assertEqual(self.timing_event(output.getvalue())["phase"], name)
        for name in ("", "native_dependencies", "cargo", "cargo-release-build ", "cli-smoke\nforged"):
            with self.subTest(name=name):
                output = io.StringIO()
                with redirect_stdout(output), self.assertRaises(ValueError):
                    build.timed_phase(name)
                self.assertEqual(output.getvalue(), "")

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
            output = io.StringIO()
            with patch.object(build.policy, "resolved_engine", return_value="test-engine"), \
                    patch.object(build, "dependency_proxy", return_value=nullcontext()), \
                    patch.object(build, "binary_evidence", return_value={}), \
                    patch.object(build, "test_native_save", return_value=[]), \
                    redirect_stdout(output):
                engine, metadata_hash, binaries, tests = build.build_and_test(
                    sandbox, candidate, root / "toolchain", scratch, out,
                )
            self.assertEqual((engine, tests), ("test-engine", []))
            self.assertEqual(metadata_hash, hashlib.sha256(b"{}").hexdigest())
            self.assertEqual(set(binaries), set(build.policy.BINARIES))
            self.assertEqual({path.name for path in out.iterdir()}, set(build.policy.BINARIES))
            lines = output.getvalue().splitlines()
            phases = [json.loads(line[len(PREFIX):]) for line in lines]
            self.assertEqual([event["phase"] for event in phases], [
                "dependency-fetch", "cargo-metadata", "cargo-release-build",
                "binary-evidence", "cli-smoke", "staged-publish",
            ])
            self.assertEqual({event["status"] for event in phases}, {"passed"})
            self.assertTrue(all(type(event["elapsed_ms"]) is int for event in phases))
            self.assertEqual(sandbox.phases, ["dependency fetch", "cargo metadata", "desktop build"])


class FailingStream:
    def __init__(self, error, *, on_flush=False):
        self.error = error
        self.on_flush = on_flush

    def write(self, text):
        if not self.on_flush:
            raise self.error
        return len(text)

    def flush(self):
        if self.on_flush:
            raise self.error


def closed_stream():
    stream = io.StringIO()
    stream.close()
    return stream


class TimingOutputSinkTests(unittest.TestCase):
    SINKS = (
        ("closed", closed_stream),
        ("write-oserror", lambda: FailingStream(OSError(errno.EIO, "write failed"))),
        ("write-broken-pipe", lambda: FailingStream(BrokenPipeError(errno.EPIPE, "broken pipe"))),
        ("flush-broken-pipe", lambda: FailingStream(BrokenPipeError(errno.EPIPE, "broken pipe"), on_flush=True)),
    )

    def test_sink_failure_does_not_abort_a_successful_stage(self):
        for name, make_sink in self.SINKS:
            with self.subTest(sink=name):
                completed = []
                with patch.object(build.time, "monotonic_ns", return_value=0), redirect_stdout(make_sink()):
                    with build.timed_phase("cli-smoke"):
                        completed.append(True)
                self.assertEqual(completed, [True])

    def test_sink_failure_does_not_mask_the_original_stage_exception(self):
        for name, make_sink in self.SINKS:
            with self.subTest(sink=name):
                failure = subprocess.CalledProcessError(37, ["test-stage"])
                with patch.object(build.time, "monotonic_ns", return_value=0), redirect_stdout(make_sink()), \
                        self.assertRaises(subprocess.CalledProcessError) as caught:
                    with build.timed_phase("cli-smoke"):
                        raise failure
                self.assertIs(caught.exception, failure)

    def test_stage_errors_of_sink_error_types_are_never_suppressed(self):
        for failure in (
            ValueError("stage failed"),
            BrokenPipeError(errno.EPIPE, "stage failed"),
            OSError(errno.EIO, "stage failed"),
        ):
            with self.subTest(error=type(failure).__name__):
                with patch.object(build.time, "monotonic_ns", return_value=0), \
                        redirect_stdout(io.StringIO()), self.assertRaises(type(failure)) as caught:
                    with build.timed_phase("cli-smoke"):
                        raise failure
                self.assertIs(caught.exception, failure)


if __name__ == "__main__":
    unittest.main()
