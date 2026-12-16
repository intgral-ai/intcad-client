"""INTCAD_REQUIRE_REAL_TOOLS turns a real-tool skip into a failure.

A test that needs a real pinned program skips on a host without it. A job that
installs the locked tools sets ``INTCAD_REQUIRE_REAL_TOOLS=1``; there the same
missing program must fail the test, so a broken install cannot pass as a run of
skipped tests. These checks run the real-tool tests against a host made to
lack the program; they never run a packaging program.
"""

import ast
import os
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import test_linux_format_readback
import test_linux_real_tools

FLAG = "INTCAD_REQUIRE_REAL_TOOLS"
HERE = Path(__file__).resolve().parent
VALIDATOR = "/usr/libexec/flatpak-validate-icon"
# The only skips in this suite that are not about a missing pinned program
# (file -> reason prefix): opt-in inputs that a run provides on purpose, and a
# host capability that no tool install provides. Hosted ext4 runners take user
# extended attributes, so the attribute tests run in CI.
OTHER_SKIPS = {
    "test_linux_tar_smoke_runner.py": "set INTCAD_TEST_BWRAP=/usr/bin/bwrap",
    "test_package_assemble_fanout.py": "needs INTCAD_REAL_AGENT and INTCAD_FLATPAK_RUNTIME_HOME",
    "test_flatpak_git.py": "needs INTCAD_FLATPAK_RUNTIME_HOME",
    "test_native_package_readback.py": "this file system takes no user extended attributes",
    "test_linux_appimage_zsync.py": "optional real AppImage test requires ",
}


def outcome(test, flag):
    """Run one test with the flag set to ``flag`` (None: unset)."""
    saved = os.environ.pop(FLAG, None)
    try:
        if flag is not None:
            os.environ[FLAG] = flag
        result = unittest.TestResult()
        test.run(result)
    finally:
        os.environ.pop(FLAG, None)
        if saved is not None:
            os.environ[FLAG] = saved
    return result


class MissingPinnedToolTests(unittest.TestCase):
    def assert_skips_then_fails(self, test, reason):
        """Without the flag the test skips; with it, it fails naming the need."""
        for flag in (None, "", "0"):
            with self.subTest(flag=flag):
                result = outcome(test, flag)
                self.assertEqual((result.testsRun, len(result.failures), len(result.errors)),
                                 (1, 0, 0))
                self.assertEqual(len(result.skipped), 1)
                self.assertIn(reason, result.skipped[0][1])
        result = outcome(test, "1")
        self.assertEqual(result.skipped, [])
        self.assertEqual(result.errors, [])
        self.assertEqual(len(result.failures), 1, "the flag did not turn the skip into a failure")
        self.assertIn(reason, result.failures[0][1])
        self.assertIn(f"{FLAG}=1", result.failures[0][1])

    def test_pinned_program_absent(self):
        lock = SimpleNamespace(tool=lambda name: SimpleNamespace(
            name=name, version="0", executable_sha256="sha256:" + "0" * 64, sha256=None))
        empty = tempfile.TemporaryDirectory()
        self.addCleanup(empty.cleanup)
        with patch.object(test_linux_real_tools, "LOCK", lock), \
                patch.dict(os.environ, {"INTCAD_PINNED_TOOLS": empty.name}):
            self.assert_skips_then_fails(
                test_linux_real_tools.RealToolTests("test_arch_through_the_pinned_zstd"),
                "needs the pinned zstd")

    def flatpak(self, present):
        """The Flatpak test on a host whose only present paths are ``present``."""
        program = tempfile.NamedTemporaryFile()
        self.addCleanup(program.close)
        real_is_file = Path.is_file

        def is_file(path):
            if str(path) in (VALIDATOR, "/usr/bin/bwrap"):
                return str(path) in present
            return real_is_file(path)

        return (patch.object(test_linux_real_tools, "pinned", return_value=Path(program.name)),
                patch.object(Path, "is_file", autospec=True, side_effect=is_file))

    def test_flatpak_icon_validator_absent(self):
        pinned, is_file = self.flatpak(present=())
        with pinned, is_file:
            self.assert_skips_then_fails(
                test_linux_real_tools.RealToolTests("test_flatpak_through_the_pinned_flatpak_and_ostree"),
                "icon validator")

    def test_flatpak_user_namespace_absent(self):
        pinned, is_file = self.flatpak(present=(VALIDATOR,))
        with pinned, is_file:
            self.assert_skips_then_fails(
                test_linux_real_tools.RealToolTests("test_flatpak_through_the_pinned_flatpak_and_ostree"),
                "bwrap may create a user namespace")

    def test_flatpak_for_the_git_build_absent(self):
        import test_flatpak_git
        lock = SimpleNamespace(tool=lambda name: SimpleNamespace(
            name=name, version="0", executable_sha256="sha256:" + "0" * 64, sha256=None))
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        with patch.object(test_flatpak_git, "LOCK", lock), \
                patch.dict(os.environ, {"INTCAD_FLATPAK_RUNTIME_HOME": home.name}):
            self.assert_skips_then_fails(
                test_flatpak_git.RealGitTests(
                    "test_pinned_git_builds_twice_and_runs_work_items_commands_in_the_bundle"),
                "needs the pinned flatpak")

    def test_dpkg_deb_absent(self):
        with patch.object(test_linux_format_readback.shutil, "which", return_value=None):
            self.assert_skips_then_fails(
                test_linux_format_readback.LinuxFormatReadbackTests(
                    "test_real_deb_data_roundtrip_without_installing"),
                "needs the offline Jammy dpkg-deb")

    def test_measured_jammy_tools_absent(self):
        import make_linux_tarball
        import test_make_linux_tarball

        with patch.dict(make_linux_tarball.JAMMY_TOOLS, {"tar": "sha256:" + "0" * 64}):
            self.assert_skips_then_fails(
                test_make_linux_tarball.TarProducerTests(
                    "test_jammy_produces_deterministic_archive_for_both_consumers"),
                "requires the previously measured Jammy image")

    def test_any_other_flag_value_fails_closed(self):
        lock = SimpleNamespace(tool=lambda name: SimpleNamespace(
            name=name, version="0", executable_sha256="sha256:" + "0" * 64, sha256=None))
        for flag in ("true", "yes", "2", " 1"):
            with self.subTest(flag=flag), patch.object(test_linux_real_tools, "LOCK", lock):
                result = outcome(
                    test_linux_real_tools.RealToolTests("test_arch_through_the_pinned_zstd"), flag)
                self.assertEqual(result.skipped, [])
                self.assertEqual(len(result.failures) + len(result.errors), 1)
                self.assertIn(f"{FLAG} must be 0 or 1", (result.failures + result.errors)[0][1])


class EverySkipFollowsTheFlagTests(unittest.TestCase):
    """No test in this suite skips for a missing program except through the flag."""

    def test_only_listed_other_skips_bypass_the_flag(self):
        direct = []
        for path in sorted(HERE.glob("test_*.py")):
            if path.name == Path(__file__).name:
                continue
            tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
            for node in ast.walk(tree):
                if not isinstance(node, ast.Call):
                    continue
                name = getattr(node.func, "attr", getattr(node.func, "id", None))
                if name not in ("skipTest", "SkipTest", "skip", "skipIf", "skipUnless"):
                    continue
                reasons = [arg.value for arg in node.args
                           if isinstance(arg, ast.Constant) and isinstance(arg.value, str)]
                allowed = OTHER_SKIPS.get(path.name)
                if allowed is None or not any(reason.startswith(allowed) for reason in reasons):
                    direct.append(f"{path.name}:{node.lineno}")
        self.assertEqual(direct, [], "skip through real_tools.missing() instead")


if __name__ == "__main__":
    unittest.main()
