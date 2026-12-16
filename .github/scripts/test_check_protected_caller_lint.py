"""Fail-closed tests for the repeatable protected-caller lint compatibility check."""

import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


SCRIPT = Path(__file__).resolve().parent / "check-protected-caller-lint.py"
SPEC = importlib.util.spec_from_file_location("check_protected_caller_lint", SCRIPT)
CHECK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CHECK)
_DEFAULT = object()

BUILD = ".github/workflows/desktop-build.yml"
CALLER = ".github/workflows/desktop-release.yml"
REHEARSAL = ".github/workflows/desktop-rehearsal.yml"
QUEUE_LINE = 4
QUEUE = (
    "concurrency:\n"
    "  # queue\n"
    "  group: example\n"
    "  queue: max\n"
    "  cancel-in-progress: false\n"
    "\n"
    "jobs:\n"
    "  build:\n"
    "    runs-on: ubuntu-22.04\n"
)
SHELLCHECK_VERSION = "ShellCheck - shell script analysis tool\nversion: 0.11.0\n"


def completed(args, returncode=0, stdout="", stderr=""):
    return subprocess.CompletedProcess(args, returncode, stdout=stdout, stderr=stderr)


class ProtectedCallerLintTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        (self.root / ".github/workflows").mkdir(parents=True)
        self.write_build()
        self.write(CALLER, "name: Protected Client release qualification\n")
        self.write(REHEARSAL, "name: Protected Client single-platform rehearsal\n")
        self.shellcheck = self.root / "shellcheck"
        self.shellcheck.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        self.shellcheck.chmod(0o755)
        self.check = CHECK
        self.check.ROOT = self.root
        self.lint_calls = []
        self.shellcheck_calls = []

    def write(self, relative, text):
        (self.root / relative).write_text(text, encoding="utf-8")

    def write_build(self, text=QUEUE):
        self.write(BUILD, text)

    def run_check(
        self, *, tests_returncode=0, lint=None, version="1.7.12\nbuilt from source\n",
        shellcheck_path=_DEFAULT, shellcheck_env="", shellcheck_version_rc=0,
        shellcheck_stdout=SHELLCHECK_VERSION, shellcheck_raises=None,
    ):
        if shellcheck_path is _DEFAULT:
            shellcheck_path = self.shellcheck
        if shellcheck_env:
            resolved = str(Path(shellcheck_env).resolve(strict=False))
        elif shellcheck_path:
            resolved = str(Path(shellcheck_path).resolve(strict=False))
        else:
            resolved = None

        def run(args, **kwargs):
            if args[0] == sys.executable:
                return completed(args, tests_returncode)
            if resolved is not None and str(Path(args[0]).resolve(strict=False)) == resolved \
                    and list(args[1:]) == ["--version"]:
                self.shellcheck_calls.append((args, kwargs))
                if isinstance(shellcheck_raises, BaseException):
                    raise shellcheck_raises
                return completed(args, shellcheck_version_rc, stdout=shellcheck_stdout)
            self.lint_calls.append((args, kwargs))
            if isinstance(lint, BaseException):
                raise lint
            return lint if lint is not None else completed(args)

        with patch.object(self.check.subprocess, "run", side_effect=run), \
                patch.object(self.check.subprocess, "check_output", return_value=version), \
                patch.object(self.check.shutil, "which", return_value=resolved), \
                patch.dict(self.check.os.environ, {"SHELLCHECK": shellcheck_env}, clear=False):
            return self.check.main()

    def known_lint(self, **changes):
        item = {
            "filepath": BUILD, "line": QUEUE_LINE, "column": 3,
            "kind": "syntax-check", "message": self.check.MESSAGE,
        }
        item.update(changes)
        return completed(["actionlint"], 1, stdout=json.dumps([item]))

    def lint_command(self):
        self.assertTrue(self.lint_calls, "actionlint was not called")
        return self.lint_calls[-1][0]

    def test_accepts_the_exact_known_queue_diagnostic(self):
        self.assertEqual(self.run_check(lint=self.known_lint()), 0)
        args = self.lint_command()
        self.assertIn("-shellcheck", args)
        index = args.index("-shellcheck")
        self.assertEqual(args[index + 1], str(self.shellcheck.resolve()))
        self.assertNotEqual(args[index + 1], "")
        self.assertEqual(len(self.shellcheck_calls), 1)

    def test_accepts_plain_success_without_reading_an_actionlint_version(self):
        self.assertEqual(self.run_check(lint=completed(["actionlint"])), 0)
        self.assertEqual(len(self.shellcheck_calls), 1)

    def test_accepts_shellcheck_from_the_environment_override(self):
        self.assertEqual(
            self.run_check(
                lint=completed(["actionlint"]), shellcheck_path=None,
                shellcheck_env=str(self.shellcheck),
            ),
            0,
        )
        args = self.lint_command()
        self.assertEqual(args[args.index("-shellcheck") + 1], str(self.shellcheck.resolve()))

    def test_missing_shellcheck_fails_before_actionlint(self):
        self.assertEqual(
            self.run_check(lint=completed(["actionlint"]), shellcheck_path=None),
            1,
        )
        self.assertEqual(self.shellcheck_calls, [])
        self.assertEqual(self.lint_calls, [])

    def test_nonworking_shellcheck_fails_before_actionlint(self):
        for label, changes in {
            "nonzero exit": {"shellcheck_version_rc": 1},
            "missing version output": {"shellcheck_stdout": ""},
            "cannot execute": {"shellcheck_raises": FileNotFoundError("shellcheck")},
            "missing path": {"shellcheck_path": str(self.root / "missing-shellcheck")},
        }.items():
            with self.subTest(label=label):
                self.assertEqual(self.run_check(lint=completed(["actionlint"]), **changes), 1)
                self.assertEqual(self.lint_calls, [])

    def test_refuses_unexpected_stderr_even_when_actionlint_succeeds(self):
        self.assertEqual(
            self.run_check(lint=completed(["actionlint"], 0, stderr="unexpected warning")),
            1,
        )

    def test_missing_actionlint_is_refused(self):
        self.assertEqual(self.run_check(lint=FileNotFoundError("actionlint")), 1)

    def test_missing_workflow_file_is_refused(self):
        for relative in (CALLER, REHEARSAL):
            with self.subTest(relative=relative):
                self.write(CALLER, "name: Protected Client release qualification\n")
                self.write(REHEARSAL, "name: Protected Client single-platform rehearsal\n")
                (self.root / relative).unlink()
                self.assertEqual(self.run_check(lint=self.known_lint()), 1)

    def test_failed_guard_tests_are_refused_before_linting(self):
        self.assertEqual(self.run_check(tests_returncode=1, lint=self.known_lint()), 1)
        self.assertEqual(self.lint_calls, [])

    def test_queue_policy_mutations_fail_closed_before_linting(self):
        for label, text in {
            "missing queue": QUEUE.replace("  queue: max\n", ""),
            "duplicate queue": QUEUE.replace("  queue: max\n", "  queue: max\n  queue: max\n"),
            "replacing runs": QUEUE.replace("  cancel-in-progress: false\n", "  cancel-in-progress: true\n"),
            "missing concurrency": "name: build\njobs:\n  build:\n    runs-on: ubuntu-22.04\n",
        }.items():
            with self.subTest(label=label):
                self.write_build(text)
                self.assertEqual(self.run_check(lint=self.known_lint()), 1)
                self.assertEqual(self.lint_calls, [])

    def test_refuses_any_other_diagnostic_or_actionlint_version(self):
        for label, lint, version in (
            ("wrong line", self.known_lint(line=QUEUE_LINE + 1), "1.7.12\n"),
            ("wrong file", self.known_lint(filepath=CALLER), "1.7.12\n"),
            ("wrong kind", self.known_lint(kind="expression"), "1.7.12\n"),
            ("wrong column", self.known_lint(column=1), "1.7.12\n"),
            ("wrong message", self.known_lint(message="something else"), "1.7.12\n"),
            ("multiple diagnostics", completed(
                ["actionlint"], 1,
                stdout=json.dumps([{**json.loads(self.known_lint().stdout)[0]}, {"line": 9}]),
            ), "1.7.12\n"),
            ("older version", self.known_lint(), "1.7.11\n"),
            ("empty version", self.known_lint(), ""),
            ("empty stdout", completed(["actionlint"], 1), "1.7.12\n"),
        ):
            with self.subTest(label=label):
                self.assertEqual(self.run_check(lint=lint, version=version), 1)

    def test_non_diagnostic_actionlint_failure_is_refused(self):
        self.assertEqual(
            self.run_check(lint=completed(["actionlint"], 2, stdout="unknown failure")),
            1,
        )
        self.assertEqual(
            self.run_check(lint=completed(["actionlint"], 1, stderr="parse error")),
            1,
        )


if __name__ == "__main__":
    unittest.main(verbosity=2)
