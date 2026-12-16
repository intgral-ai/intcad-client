"""Offline contract for the hardened control Git environment."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import control_git


class ControlGitEnvironmentTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.control = self.root / "control"
        self.control.mkdir()
        git = ["git", "-C", str(self.control)]
        subprocess.run([*git, "init", "-q"], check=True)
        subprocess.run([*git, "config", "user.name", "Test"], check=True)
        subprocess.run([*git, "config", "user.email", "test@example.com"], check=True)
        self.relative = "desktop/Cargo.lock"
        path = self.control / self.relative
        path.parent.mkdir(parents=True)
        path.write_bytes(b"fixture lock\n")
        subprocess.run([*git, "add", "-A"], check=True)
        subprocess.run([*git, "commit", "-qm", "fixture"], check=True)
        self.sha = subprocess.check_output(
            [*git, "rev-parse", "HEAD"], text=True).strip()

    def test_git_environment_is_a_minimal_whitelist_without_tokens(self):
        home = self.root / "home"
        with patch.dict(os.environ, {
            "PATH": os.environ.get("PATH", "/usr/bin"),
            "SYSTEMROOT": r"C:\Windows", "WINDIR": r"C:\Windows",
            "COMSPEC": r"C:\Windows\System32\cmd.exe",
            "PATHEXT": ".COM;.EXE;.BAT;.CMD",
            "TEMP": r"C:\Temp", "TMP": r"C:\Temp",
            "TMPDIR": "/tmp", "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8",
            "INTCAD_AGENT_ARTIFACT_TOKEN": "virtual-token",
            "GH_TOKEN": "gh-token", "GITHUB_TOKEN": "github-token",
            "MY_API_TOKEN": "other-token", "AWS_SECRET_ACCESS_KEY": "secret",
            "LD_PRELOAD": "/tmp/injected.so",
        }, clear=True):
            environment = control_git._git_environment(home)
        self.assertEqual(environment, {
            "PATH": os.environ.get("PATH", "/usr/bin"),
            "SYSTEMROOT": r"C:\Windows", "WINDIR": r"C:\Windows",
            "COMSPEC": r"C:\Windows\System32\cmd.exe",
            "PATHEXT": ".COM;.EXE;.BAT;.CMD",
            "TEMP": r"C:\Temp", "TMP": r"C:\Temp",
            "TMPDIR": "/tmp", "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8",
            "GIT_NO_REPLACE_OBJECTS": "1", "GIT_TERMINAL_PROMPT": "0",
            "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_ATTR_NOSYSTEM": "1", "HOME": str(home),
            "XDG_CONFIG_HOME": str(home),
        })

    def test_control_blob_git_child_never_receives_host_tokens(self):
        captured = []
        real_run = control_git.subprocess.run

        def spy(argv, *args, **kwargs):
            captured.append(dict(kwargs.get("env") or {}))
            return real_run(argv, *args, **kwargs)

        path_value = os.environ.get("PATH", "/usr/bin:/bin")
        secrets = {
            "PATH": path_value,
            "INTCAD_AGENT_ARTIFACT_TOKEN": "virtual-token",
            "GH_TOKEN": "gh-token", "GITHUB_TOKEN": "github-token",
            "MY_API_TOKEN": "other-token", "AWS_SECRET_ACCESS_KEY": "secret",
            "LD_PRELOAD": "/tmp/injected.so",
        }
        with patch.dict(os.environ, secrets, clear=True), \
                patch.object(control_git.subprocess, "run", side_effect=spy):
            raw = control_git.control_blob(self.control, self.sha, self.relative)
        self.assertEqual(raw, b"fixture lock\n")
        self.assertTrue(captured)
        for environment in captured:
            self.assertEqual(environment.get("PATH"), path_value)
            self.assertEqual(environment["GIT_NO_REPLACE_OBJECTS"], "1")
            self.assertNotIn("LD_PRELOAD", environment)
            for key, value in environment.items():
                self.assertFalse(key.endswith("_TOKEN"), key)
                self.assertFalse(key.startswith("GH_"), key)
                self.assertFalse(key.startswith("GITHUB_"), key)
                self.assertNotIn(value, {"virtual-token", "gh-token",
                                         "github-token", "other-token", "secret"})


if __name__ == "__main__":
    unittest.main()
