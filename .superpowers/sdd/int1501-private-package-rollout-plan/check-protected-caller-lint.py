"""Temporary local compatibility check for the documented GitHub queue key."""
import json
from pathlib import Path
import subprocess
import sys


BUILD = ".github/workflows/desktop-build.yml"
CALLER = ".github/workflows/desktop-release.yml"
MESSAGE = ('unexpected key "queue" for "concurrency" section. '
           'expected one of "cancel-in-progress", "group"')


def main():
    lines = Path(BUILD).read_text(encoding="utf-8").splitlines()
    start = lines.index("concurrency:")
    end = lines.index("jobs:", start + 1)
    queue_lines = [i + 1 for i in range(start + 1, end) if lines[i] == "  queue: max"]
    if len(queue_lines) != 1 or lines[start:end].count("  cancel-in-progress: false") != 1:
        print("FAIL: expected the exact serialized, non-replacing concurrency settings.", file=sys.stderr)
        return 1

    subprocess.run([
        sys.executable, "-B", "-m", "unittest", "test_desktop_release_caller",
    ], cwd=".github/scripts", check=True)
    lint = subprocess.run(
        ["actionlint", "-format", "{{json .}}", BUILD, CALLER],
        text=True, capture_output=True, check=False,
    )
    if lint.stderr:
        print(lint.stderr, file=sys.stderr, end="")
        print(lint.stdout, file=sys.stderr, end="")
        return 1
    if lint.returncode == 0:
        print("PASS: actionlint accepts both workflows without an exception.")
        return 0

    print(lint.stdout, file=sys.stderr, end="")
    version = subprocess.check_output(["actionlint", "-version"], text=True)
    if lint.returncode != 1 or version.splitlines()[0] != "1.7.12":
        return 1
    try:
        diagnostics = json.loads(lint.stdout)
        [item] = diagnostics
        if not (
            queue_lines == [item["line"]]
            and item["filepath"] == BUILD and item["kind"] == "syntax-check"
            and item["column"] == 3 and item["message"] == MESSAGE
        ):
            return 1
    except (KeyError, TypeError, ValueError):
        return 1
    print("PASS: both workflows checked; only the known actionlint 1.7.12 queue diagnostic was accepted.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
