"""Offline CLI evidence for the draft's eight-format status gate."""

import json
from pathlib import Path
import subprocess
import sys
import unittest


GATE = Path(__file__).with_name("check_release_draft.py")
FORMATS = (
    "windows_msi", "macos_dmg", "linux_deb", "linux_rpm", "linux_appimage",
    "linux_tar", "linux_arch", "linux_flatpak",
)
RUN = "12345678901"
ATTEMPT = "2"
BINDING = "sha256:" + "a" * 64
SCOPE = {"run_id": RUN, "run_attempt": ATTEMPT, "binding_sha256": BINDING}


def qualified_needs():
    return {
        "admit": {"result": "success", "outputs": SCOPE | {"approved": "true"}},
        **{
            job: {"result": "success", "outputs": SCOPE | {
                "qualified": "true", "evidence_sha256": f"sha256:{i:064x}",
            }}
            for i, job in enumerate(FORMATS, start=1)
        },
    }


def check(needs=None, *, raw=None, run=RUN, attempt=ATTEMPT):
    return subprocess.run(
        [sys.executable, "-B", str(GATE)], env={
            "RELEASE_NEEDS": json.dumps(needs) if raw is None else raw,
            "RELEASE_RUN_ID": run, "RELEASE_RUN_ATTEMPT": attempt,
        }, capture_output=True, text=True, timeout=5, check=False,
    )


class ReleaseDraftCheck(unittest.TestCase):
    def assert_blocked(self, result, reason):
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertIn(reason, result.stderr)

    def test_only_qualified_eight_with_matching_admission_pass_the_status_gate(self):
        result = check(qualified_needs())
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("8/8", result.stdout)
        self.assertIn("no release authorization", result.stdout)

    def test_each_missing_row_or_unexpected_row_blocks(self):
        for job in ("admit", *FORMATS):
            with self.subTest(job=job):
                rows = qualified_needs()
                del rows[job]
                self.assert_blocked(check(rows), "incomplete or unexpected dependency set")
        rows = qualified_needs()
        rows["extra_format"] = rows["linux_tar"]
        self.assert_blocked(check(rows), "incomplete or unexpected dependency set")

    def test_failed_skipped_or_cancelled_status_blocks_even_with_outputs(self):
        for job in ("admit", "linux_arch", "linux_flatpak"):
            for status in ("failure", "skipped", "cancelled"):
                with self.subTest(job=job, status=status):
                    rows = qualified_needs()
                    rows[job]["result"] = status
                    self.assert_blocked(check(rows), f"{job} did not finish successfully")

    def test_success_is_not_approval_or_qualified_evidence(self):
        for job, key, value in (
            ("admit", "approved", ""),
            ("windows_msi", "qualified", "false"),
            ("linux_deb", "qualified", True),
            ("macos_dmg", "evidence_sha256", ""),
        ):
            with self.subTest(job=job, key=key):
                rows = qualified_needs()
                rows[job]["outputs"][key] = value
                self.assert_blocked(check(rows), job)

    def test_cached_or_different_run_attempt_and_binding_cannot_pass(self):
        for job, key, value in (
            ("admit", "run_attempt", "1"),
            ("linux_flatpak", "run_attempt", "1"),
            ("linux_arch", "run_id", "876543210"),
            ("linux_tar", "binding_sha256", "sha256:" + "b" * 64),
        ):
            with self.subTest(job=job, key=key):
                rows = qualified_needs()
                rows[job]["outputs"][key] = value
                self.assert_blocked(check(rows), f"{job} {key} mismatch")
        self.assert_blocked(check(qualified_needs(), attempt="3"), "admit run_attempt mismatch")

    def test_invalid_or_ambiguous_scheduler_metadata_fails_closed(self):
        self.assert_blocked(check(raw="not JSON"), "invalid scheduler metadata")
        ambiguous = json.dumps(qualified_needs()).replace('"approved": "true"', '"approved": "", "approved": "true"')
        self.assert_blocked(check(raw=ambiguous), "invalid scheduler metadata")
        self.assert_blocked(check(qualified_needs(), run=""), "invalid current run identity")
