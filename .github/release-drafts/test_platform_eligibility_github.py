import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import MagicMock, patch

import platform_eligibility_github as provider


PREFIX = "repos/intgral-ai/intcad-platform/actions/"
TOKEN = "synthetic-test-token"
ROUTES = (
    ("runs/2001", 1048576),
    ("runs/2001/attempts/1/jobs?per_page=10", 1048576),
    ("artifacts/58", 1048576),
    ("jobs/56/logs", 2097152),
    ("artifacts/58/zip", 65536),
)


class GitHubEligibilityTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.cli = self.directory / "fixture-gh"

    def fixture(self, program):
        self.cli.write_text(f"#!{sys.executable}\n{program}\n", encoding="utf-8")
        self.cli.chmod(0o700)
        return provider.make_fetch(gh_path=self.cli, token=TOKEN)

    def test_fixed_command_for_the_five_routes_and_isolated_child_environment(self):
        fetch = self.fixture("import os; os.write(1, b'\\x1b\\x00\\xff')")
        with patch.dict("os.environ", {
            "GH_CONFIG_DIR": "/candidate", "GH_HOST": "candidate.invalid",
            "GH_TOKEN": "wrong-token", "GITHUB_TOKEN": "wrong-token",
            "HTTP_PROXY": "http://candidate.invalid", "GIT_ASKPASS": "/candidate/helper",
        }), patch.object(subprocess, "Popen", wraps=subprocess.Popen) as spawn:
            for route, limit in ROUTES:
                with self.subTest(route=route):
                    self.assertEqual(fetch(PREFIX + route, limit), b"\x1b\x00\xff")
                    args, options = spawn.call_args
                    self.assertEqual(args, ([
                        str(self.cli), "api", "--hostname", "github.com", "--method",
                        "GET", "--allow-escape-sequences", PREFIX + route,
                    ],))
                    self.assertEqual(options["env"], {
                        "HOME": options["cwd"], "GH_TOKEN": TOKEN, "GH_PROMPT_DISABLED": "1",
                        "GH_NO_UPDATE_NOTIFIER": "1", "GH_NO_EXTENSION_UPDATE_NOTIFIER": "1",
                    })
                    self.assertFalse(Path(options["cwd"]).exists())
            self.assertEqual(spawn.call_count, 5)

    def test_malformed_routes_or_mismatched_limits_do_not_spawn(self):
        fetch = self.fixture("raise AssertionError('must not run')")
        invalid = (
            ("https://api.github.com/" + PREFIX + "runs/1", 1048576),
            ("/" + PREFIX + "runs/1", 1048576),
            (PREFIX.replace("intcad-platform", "other") + "runs/1", 1048576),
            *((PREFIX + route, 1048576) for route in (
                "runs/0", "runs/01", "runs/-1", "runs/１", "runs/%31", "runs/{repo}",
                "runs/123456789012345678901", "runs/1\n", "runs/1/../2",
                "runs/1?per_page=10", "runs/1/attempts/2/jobs?per_page=10",
                "runs/1/attempts/1/jobs?per_page=10&x=1", "artifacts/1/zip",
            )),
            (PREFIX + "artifacts/1/zip", 65535),
            (PREFIX + "runs/1", 1048576.0),
        )
        with patch.object(subprocess, "Popen") as spawn:
            for path, limit in invalid:
                with self.subTest(path=path, limit=limit), self.assertRaises(RuntimeError):
                    fetch(path, limit)
            spawn.assert_not_called()

    def test_requires_explicit_existing_executable_and_nonempty_token(self):
        with patch.object(subprocess, "Popen") as spawn:
            for gh_path in ("gh", self.cli, self.directory):
                with self.subTest(gh_path=gh_path), self.assertRaises(RuntimeError):
                    provider.make_fetch(gh_path=gh_path, token=TOKEN)
            self.fixture("pass")
            for token in ("", " ", "bad\nvalue", None):
                with self.subTest(token=token), self.assertRaises(RuntimeError):
                    provider.make_fetch(gh_path=self.cli, token=token)
            spawn.assert_not_called()

    def test_returns_bytes_at_the_exact_route_limit(self):
        fetch = self.fixture("import sys; sys.stdout.buffer.write(b'z' * 65536)")
        self.assertEqual(fetch(PREFIX + "artifacts/58/zip", 65536), b"z" * 65536)

    def assert_stops_child(self, fetch, timeout):
        children = []
        start = time.monotonic()
        popen = subprocess.Popen

        def record(*args, **kwargs):
            children.append(popen(*args, **kwargs))
            return children[-1]

        with patch.object(provider, "_TIMEOUT_SECONDS", timeout), \
                patch.object(subprocess, "Popen", side_effect=record):
            with self.assertRaisesRegex(RuntimeError, r"^Platform eligibility GitHub read failed\.$"):
                fetch(PREFIX + "artifacts/58/zip", 65536)
        elapsed = time.monotonic() - start
        self.assertEqual(len(children), 1)
        self.assertEqual(children[0].returncode, -9)
        with self.assertRaises(ChildProcessError):
            os.waitpid(children[0].pid, os.WNOHANG)
        self.assertLess(elapsed, 2)
        return elapsed

    def test_overflow_stops_reading_without_waiting_for_child_to_finish(self):
        fetch = self.fixture("import sys, time\n"
                             "sys.stdout.buffer.write(b'z' * (65536 + 1)); sys.stdout.flush()\n"
                             "time.sleep(10)")
        self.assert_stops_child(fetch, timeout=5)

    def test_wall_clock_expires_even_as_stdout_keeps_arriving(self):
        fetch = self.fixture("import os, time\n"
                             "for _ in range(60):\n"
                             "    os.write(1, b'z'); time.sleep(0.05)")
        self.assertGreaterEqual(self.assert_stops_child(fetch, timeout=0.4), 0.4)

    def test_wall_clock_applies_even_after_stdout_closes(self):
        fetch = self.fixture("import os, time; os.write(1, b'z'); os.close(1); time.sleep(10)")
        self.assertGreaterEqual(self.assert_stops_child(fetch, timeout=0.4), 0.4)

    def test_cleanup_wait_is_bounded_even_when_the_child_cannot_be_reaped(self):
        fetch = self.fixture("pass")
        child = MagicMock(spec=subprocess.Popen)
        child.__enter__.return_value = child
        child.stdout = MagicMock()
        child.poll.return_value = None
        child.wait.side_effect = subprocess.TimeoutExpired("synthetic-secret", 5)
        with (patch.object(subprocess, "Popen", return_value=child),
              patch.object(provider.selectors, "DefaultSelector", side_effect=OSError("internal detail"))):
            with self.assertRaisesRegex(RuntimeError, r"^Platform eligibility GitHub read failed\.$") as error:
                fetch(PREFIX + "runs/2001", 1048576)
        child.kill.assert_called_once()
        child.wait.assert_called_once_with(timeout=5)
        child.stdout.close.assert_called_once()
        child.__exit__.assert_not_called()
        self.assertIsNone(error.exception.__context__)

    def test_failed_cli_does_not_print_or_attach_credentials_or_partial_output(self):
        fetch = self.fixture("import os\n"
                             "token = os.environ['GH_TOKEN'].encode()\n"
                             "os.write(1, token); os.write(2, token); raise SystemExit(4)")
        with patch.object(subprocess, "Popen", wraps=subprocess.Popen) as spawn:
            with self.assertRaisesRegex(RuntimeError, r"^Platform eligibility GitHub read failed\.$") as failure:
                fetch(PREFIX + "runs/2001", 1048576)
            self.assertIsNone(failure.exception.__cause__)
            self.assertIsNone(failure.exception.__context__)
            self.assertEqual(spawn.call_args.kwargs["stderr"], subprocess.DEVNULL)
            self.assertEqual(spawn.call_args.kwargs["stdin"], subprocess.DEVNULL)
            self.assertEqual(spawn.call_args.kwargs["stdout"], subprocess.PIPE)
            self.assertNotIn(TOKEN, repr(failure.exception))

    def test_empty_success_is_not_a_provider_response(self):
        fetch = self.fixture("pass")
        with self.assertRaisesRegex(RuntimeError, r"^Platform eligibility GitHub read failed\.$"):
            fetch(PREFIX + "runs/2001", 1048576)
