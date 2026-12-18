"""Repeatable local compatibility check for the protected caller workflow.

This is a review check, not CI policy. The pinned actionlint 1.7.12 predates
GitHub's documented ``concurrency.queue`` key, so plain actionlint reports one
syntax diagnostic for that key. This check accepts only that exact diagnostic.
It also requires a working ShellCheck and passes its resolved path to
actionlint; ShellCheck may be supplied through ``SHELLCHECK`` or PATH, but a
missing or non-working tool is a failure, never a silent skip. The check never
suppresses the diagnostic globally and never treats an unexpected stderr line,
a missing tool, or a changed queue policy as success.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[2]
BUILD = ".github/workflows/desktop-build.yml"
CALLER = ".github/workflows/desktop-release.yml"
REHEARSAL = ".github/workflows/desktop-rehearsal.yml"
MESSAGE = ('unexpected key "queue" for "concurrency" section. '
           'expected one of "cancel-in-progress", "group"')
ACTIONLINT_VERSION = "1.7.12"
TEST_MODULE = "test_desktop_release_caller"
SHELLCHECK_ENV = "SHELLCHECK"


def _fail(message):
    print(f"FAIL: {message}", file=sys.stderr)
    return 1


def _queue_lines():
    for relative in (BUILD, CALLER, REHEARSAL):
        if not (ROOT / relative).is_file():
            raise ValueError(f"missing workflow {relative}")
    try:
        lines = (ROOT / BUILD).read_text(encoding="utf-8").splitlines()
    except OSError as error:
        raise ValueError(f"cannot read {BUILD}: {error}") from error
    try:
        start = lines.index("concurrency:")
        end = lines.index("jobs:", start + 1)
    except ValueError as error:
        raise ValueError("invalid concurrency block") from error
    block = lines[start + 1:end]
    queue_lines = [index + 1 for index in range(start + 1, end) if lines[index] == "  queue: max"]
    if len(queue_lines) != 1 or block.count("  cancel-in-progress: false") != 1:
        raise ValueError("expected the exact serialized, non-replacing concurrency settings")
    return queue_lines


def _shellcheck_path():
    value = os.environ.get(SHELLCHECK_ENV, "")
    if value:
        candidate = Path(value)
    else:
        found = shutil.which("shellcheck")
        if not found:
            raise ValueError(
                "ShellCheck is required but was not found; set SHELLCHECK to a working binary"
            )
        candidate = Path(found)
    try:
        path = candidate.resolve(strict=True)
    except OSError as error:
        raise ValueError(f"ShellCheck path is not usable: {candidate}") from error
    if not path.is_file() or not os.access(path, os.X_OK):
        raise ValueError(f"ShellCheck path is not an executable file: {path}")
    return path


def _require_shellcheck(path):
    try:
        result = subprocess.run(
            [str(path), "--version"], text=True, capture_output=True, check=False,
        )
    except OSError as error:
        raise ValueError(f"ShellCheck cannot run: {error}") from error
    if result.returncode != 0 or "ShellCheck" not in result.stdout:
        raise ValueError(f"ShellCheck is not working: {path}")
    return path


def _run_caller_tests():
    try:
        result = subprocess.run(
            [sys.executable, "-B", "-m", "unittest", TEST_MODULE],
            cwd=ROOT / ".github/scripts", check=False,
        )
    except OSError as error:
        return None, f"cannot run {TEST_MODULE}: {error}"
    return result, None


def main():
    try:
        queue_lines = _queue_lines()
        shellcheck = _require_shellcheck(_shellcheck_path())
    except ValueError as error:
        return _fail(str(error))

    tests, error = _run_caller_tests()
    if error is not None:
        return _fail(error)
    if tests.returncode != 0:
        return _fail("protected caller guard tests did not pass")

    try:
        lint = subprocess.run(
            ["actionlint", "-shellcheck", str(shellcheck), "-format", "{{json .}}",
             BUILD, CALLER, REHEARSAL],
            cwd=ROOT, text=True, capture_output=True, check=False,
        )
    except OSError as error:
        return _fail(f"actionlint unavailable: {error}")
    if lint.stderr:
        print(lint.stderr, file=sys.stderr, end="")
        print(lint.stdout, file=sys.stderr, end="")
        return _fail("actionlint wrote unexpected stderr")
    if lint.returncode == 0:
        print("PASS: actionlint accepts both workflows without an exception.")
        return 0
    if lint.returncode != 1:
        print(lint.stdout, file=sys.stderr, end="")
        return _fail("actionlint failed without a diagnosable result")

    print(lint.stdout, file=sys.stderr, end="")
    try:
        version = subprocess.check_output(["actionlint", "-version"], text=True)
    except OSError as error:
        return _fail(f"cannot read actionlint version: {error}")
    version_lines = version.splitlines()
    if not version_lines or version_lines[0] != ACTIONLINT_VERSION:
        found = version_lines[0] if version_lines else ""
        return _fail(f"expected actionlint {ACTIONLINT_VERSION}, got {found!r}")
    try:
        diagnostics = json.loads(lint.stdout)
        [item] = diagnostics
        if not (
            queue_lines == [item["line"]]
            and item["filepath"] == BUILD and item["kind"] == "syntax-check"
            and item["column"] == 3 and item["message"] == MESSAGE
        ):
            return _fail("actionlint diagnostic is not the known queue syntax error")
    except (KeyError, TypeError, ValueError):
        return _fail("actionlint diagnostic is not the known queue syntax error")
    print("PASS: protected caller workflows checked; only the known actionlint 1.7.12 queue diagnostic was accepted.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
