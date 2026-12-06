"""Controller emission checks with already approved, synthetic pins."""

import json
from pathlib import Path
import subprocess
import sys
import unittest


EMITTER = Path(__file__).with_name("release_controller.py").resolve()
PIN_ENV = ("RELEASE_BINDING_SHA256", "RELEASE_EXPECTED_SHA256", "RELEASE_DOWNLOADS_SHA256")


def emit_controller(env):
    return subprocess.run(
        [sys.executable, "-B", str(EMITTER)], env=env, capture_output=True, text=True, timeout=5,
    )


class ControllerEmitterTests(unittest.TestCase):
    def setUp(self):
        self.env = {
            "GITHUB_REPOSITORY_ID": "8765", "GITHUB_RUN_ID": "9101", "GITHUB_RUN_ATTEMPT": "2",
            "GITHUB_WORKFLOW_SHA": "b" * 40, "RELEASE_RUN_ATTEMPT": "9",
            **{name: f"sha256:{i:064x}" for i, name in enumerate(PIN_ENV, start=1)},
        }

    def test_emits_exact_three_supplied_pins_and_actual_job_context(self):
        result = emit_controller(self.env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), {
            "schemaVersion": 1, "kind": "intcad-client-release-controller",
            "repositoryId": 8765, "runId": 9101, "runAttempt": 2, "workflowSha": "b" * 40,
            "bindingSha256": self.env[PIN_ENV[0]],
            "expectedSha256": self.env[PIN_ENV[1]],
            "downloadsSha256": self.env[PIN_ENV[2]],
        })

    def test_each_missing_or_malformed_pin_refuses_to_emit(self):
        for name in PIN_ENV:
            for value in ("", "sha256:bad"):
                with self.subTest(pin=name, value=value):
                    result = emit_controller(self.env | {name: value})
                    self.assertEqual(result.returncode, 1, result.stderr)
                    self.assertIn(f"invalid {name}", result.stderr)
                    self.assertEqual(result.stdout, "")
