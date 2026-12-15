"""INTCAD_REQUIRE_PINNED_SDK turns a missing or other cache SDK into a failure.

Seven tests build their requests with the pinned botocore from
cache-copy-requirements.txt. A host without it skips them and says so. The
control-tests job installs the hash-locked SDK and sets
``INTCAD_REQUIRE_PINNED_SDK=1``; there they must run, so a failed install or
another version fails them instead of passing as skips. These checks hide or
replace the SDK in this process only; they send no request.
"""

import ast
import importlib.machinery
import os
from pathlib import Path
import re
import sys
import types
import unittest
from unittest.mock import patch

import test_client_cache_pilot_session as session
import test_desktop_cache_copy_runner as copy_runner

FLAG = "INTCAD_REQUIRE_PINNED_SDK"
HERE = Path(__file__).resolve().parent
PIN = re.search(r"^botocore==(\S+) ", (HERE / "cache-copy-requirements.txt").read_text(),
                re.MULTILINE).group(1)
SDK_TESTS = (
    session.PilotSessionTests("test_one_unsigned_regional_sts_request_with_closed_arm_policy"),
    session.PilotSessionTests("test_sts_errors_and_bad_credentials_are_fixed_failures_without_retry"),
    session.PilotSessionTests("test_ambient_credentials_endpoints_proxy_and_debug_do_not_leak"),
    session.BrokerWorkerTests("test_one_deadline_kills_and_reaps_worker_during_second_request"),
    copy_runner.CopyRunnerTests("test_bad_sts_endpoint_never_sends_web_identity"),
    copy_runner.CopyRunnerTests("test_private_writer_blocks_regional_redirect_before_second_http_put"),
    copy_runner.CopyRunnerTests("test_seed_reader_rejects_non_object_put_before_http_sender"),
)


def fake_sdk(version):
    module = types.ModuleType("botocore")
    module.__spec__ = importlib.machinery.ModuleSpec("botocore", None)
    module.__version__ = version
    return module


def outcome(test, flag, sdk):
    """Run one test with the flag (None: unset) and botocore as ``sdk`` (None: absent)."""
    saved = os.environ.pop(FLAG, None)
    try:
        if flag is not None:
            os.environ[FLAG] = flag
        with patch.dict(sys.modules, {"botocore": sdk}):
            result = unittest.TestResult()
            test.run(result)
    finally:
        os.environ.pop(FLAG, None)
        if saved is not None:
            os.environ[FLAG] = saved
    return result


class PinnedSdkFlagTests(unittest.TestCase):
    def test_a_missing_sdk_skips_without_the_flag(self):
        for test in SDK_TESTS:
            for flag in (None, "", "0"):
                with self.subTest(test=test.id(), flag=flag):
                    result = outcome(test, flag, None)
                    self.assertEqual((len(result.failures), len(result.errors)), (0, 0))
                    self.assertEqual(len(result.skipped), 1)
                    self.assertIn("requires pinned SDK", result.skipped[0][1])

    def test_a_missing_sdk_fails_with_the_flag(self):
        for test in SDK_TESTS:
            with self.subTest(test=test.id()):
                result = outcome(test, "1", None)
                self.assertEqual(result.skipped, [])
                self.assertEqual(len(result.failures), 1, "the flag did not turn the skip into a failure")
                self.assertIn(f"botocore {PIN}", result.failures[0][1])
                self.assertIn(f"{FLAG}=1", result.failures[0][1])

    def test_another_sdk_version_fails_with_the_flag(self):
        for test in SDK_TESTS:
            with self.subTest(test=test.id()):
                result = outcome(test, "1", fake_sdk("0.0.0"))
                self.assertEqual(result.skipped, [])
                self.assertEqual(len(result.failures), 1)
                self.assertIn("botocore 0.0.0", result.failures[0][1])

    def test_any_other_flag_value_fails_closed(self):
        for flag in ("true", "yes", "2", " 1"):
            with self.subTest(flag=flag):
                result = outcome(SDK_TESTS[0], flag, None)
                self.assertEqual(result.skipped, [])
                self.assertEqual(len(result.failures), 1)
                self.assertIn(f"{FLAG} must be 0 or 1", result.failures[0][1])


class EverySdkSkipFollowsTheFlagTests(unittest.TestCase):
    def test_no_test_skips_for_the_sdk_directly(self):
        direct = []
        for path in sorted(HERE.glob("test_*.py")):
            tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
            for node in ast.walk(tree):
                if not isinstance(node, ast.Call):
                    continue
                name = getattr(node.func, "attr", getattr(node.func, "id", None))
                if name not in ("skipTest", "SkipTest", "skip", "skipIf", "skipUnless"):
                    continue
                if any(isinstance(arg, ast.Constant) and isinstance(arg.value, str)
                       and "SDK" in arg.value for arg in node.args):
                    direct.append(f"{path.name}:{node.lineno}")
        self.assertEqual(direct, [], "skip through pinned_sdk.needs_sdk() instead")


if __name__ == "__main__":
    unittest.main()
