#!/usr/bin/env python3
"""Local policy checks for the fixed Client repair batch (no Actions dispatch)."""
from __future__ import annotations

import itertools
import os
import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github/workflows"
BATCH = WORKFLOWS / "release-fix-batch.yml"
LANES = {
    "linux": ("ubuntu-22.04", "x86_64-unknown-linux-gnu", "Linux", "X64"),
    "windows": ("windows-2025", "x86_64-pc-windows-msvc", "Windows", "X64"),
    "macos": ("macos-15", "aarch64-apple-darwin", "macOS", "ARM64"),
}


class ReleaseFixBatchTests(unittest.TestCase):
    def setUp(self) -> None:
        self.assertTrue(BATCH.is_file(), f"missing {BATCH.relative_to(ROOT)}")
        self.source = BATCH.read_text(encoding="utf-8")
        # Select top-level job blocks without a third-party YAML dependency in L1.
        parts = re.split(r"(?m)^  ([a-z][a-z0-9-]*):\n", self.source.split("\njobs:\n", 1)[1])
        self.jobs = dict(zip(parts[1::2], parts[2::2]))

    def test_required_l1_does_not_skip_mergify_drafts(self) -> None:
        l1 = (WORKFLOWS / "change-l1.yml").read_text(encoding="utf-8")
        self.assertIn("    name: Client change L1\n", l1)
        self.assertNotRegex(l1, r"(?m)^    if:", "required L1 must not be skipped on a queue draft")

    def test_only_release_fix_pull_requests_and_trusted_bot_drafts_are_eligible(self) -> None:
        trigger = self.source.split("\non:\n", 1)[1].split("\n\n", 1)[0]
        self.assertEqual(
            trigger.splitlines(),
            [
                "  pull_request:",
                "    branches: ['release-fix/[0-9]+.[0-9]+.[0-9]+']",
                "    types: [opened, synchronize, reopened]",
            ],
        )
        header = self.source.split("\njobs:\n", 1)[0]
        self.assertIn("\npermissions:\n  contents: read\n", header)
        self.assertNotIn("\n    permissions:", self.source)
        trusted = {
            "github.repository_id == '1472230509'",
            "github.event.pull_request.draft",
            "github.event.pull_request.user.login == 'mergify[bot]'",
            "github.event.pull_request.head.repo.id == github.event.repository.id",
            "startsWith(github.head_ref, 'mergify/merge-queue/')",
        }
        for job_id in (*LANES, "batch"):
            job = self.jobs[job_id]
            guard = re.search(r"(?m)^    if: (.+)((?:\n      .+)*)", job)
            self.assertIsNotNone(guard, job_id)
            conditions = set(" ".join(guard[2].split()).split(" && "))
            self.assertEqual(conditions, trusted | ({"always()"} if job_id == "batch" else set()), job_id)

    def test_each_native_lane_checks_out_and_verifies_the_pr_head(self) -> None:
        linux = self.jobs["linux"]
        self.assertRegex(linux, r"(?m)^      - &checkout\n        uses: actions/checkout@[a-f0-9]{40}$")
        self.assertRegex(linux, r"(?m)^          ref: \$\{\{ github.event.pull_request.head.sha \}\}$")
        self.assertRegex(linux, r"(?m)^          persist-credentials: false$")
        self.assertNotIn("github.sha", self.source)
        for job_id in ("windows", "macos"):
            self.assertIn("      - *checkout\n", self.jobs[job_id])
        verify = re.search(r"(?m)^      - &verify-source\n((?:        .*\n)+)", linux)[1]
        self.assertIn("PR_HEAD_SHA: ${{ github.event.pull_request.head.sha }}", verify)
        self.assertIn("PR_HEAD_REF: ${{ github.head_ref }}", verify)
        for job_id in ("windows", "macos"):
            self.assertIn("      - *verify-source\n", self.jobs[job_id])
        script = re.search(r"(?m)^        run: \|\n((?:          .+\n)+)", verify)[1]
        head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
        for ref, sha, success in (
            ("mergify/merge-queue/batch", head, True),
            ("mergify/merge-queue/batch", "0" * 40, False),
            ("mergify/merge-queue/batch", "", False),
            ("Mergify/merge-queue/batch", head, False),
        ):
            with self.subTest(ref=ref, sha=sha):
                result = self.run_step(script, PR_HEAD_REF=ref, PR_HEAD_SHA=sha)
                self.assertEqual(result.returncode == 0, success, result.stderr)

    def test_three_distinct_parallel_lanes_link_and_smoke_both_product_binaries(self) -> None:
        self.assertEqual(set(self.jobs), {*LANES, "batch"})
        self.assertIn("\n  RUST_VERSION: '1.99.1'\n", self.source)
        self.assertIn('rustc +"$RUST_VERSION" -vV | tr -d \'\\r\' | grep -Fx "host: $RUST_TARGET"', self.source)
        self.assertIn(
            'cargo +"$RUST_VERSION" build --locked --target "$RUST_TARGET" --target-dir target '
            '-p solidcraft -p solidcraft-cli --bin intcad --bin intcad-cli',
            self.jobs["linux"],
        )
        for job_id, (runner, target, os_name, arch) in LANES.items():
            with self.subTest(job=job_id):
                job = self.jobs[job_id]
                self.assertIn(f"    runs-on: {runner}\n", job)
                self.assertIn(f"      RUST_TARGET: {target}\n", job)
                self.assertIn(f'[[ "$RUNNER_OS" == {os_name} && "$RUNNER_ARCH" == {arch} ]]', job)
                self.assertNotIn("\n    needs:", job)
                self.assertNotIn("\n    strategy:", job)
                self.assertNotIn("continue-on-error:", job)
        names = {re.search(r"(?m)^    name: (.+)$", self.jobs[job_id])[1] for job_id in self.jobs}
        self.assertEqual(len(names), 4)
        for job_id in ("windows", "macos"):
            self.assertIn("      - *rust\n", self.jobs[job_id])
            self.assertIn("      - *build\n", self.jobs[job_id])
        self.assertIn('./target/"$RUST_TARGET"/debug/intcad --version', self.jobs["linux"])
        self.assertIn('./target/"$RUST_TARGET"/debug/intcad-cli --version', self.jobs["linux"])
        self.assertIn("      - *smoke-unix\n", self.jobs["macos"])
        self.assertRegex(self.jobs["windows"], r"(?m)intcad\.exe.*--version$")
        self.assertRegex(self.jobs["windows"], r"(?m)intcad-cli\.exe.*--version$")

    def test_aggregate_fails_unless_each_required_lane_reports_success(self) -> None:
        batch = self.jobs["batch"]
        self.assertIn("    name: Client release fix batch\n", batch)
        self.assertIn("    needs: [linux, windows, macos]\n", batch)
        self.assertNotIn("continue-on-error:", batch)
        for job_id in LANES:
            self.assertIn(f"          {job_id.upper()}_RESULT: ${{{{ needs.{job_id}.result }}}}\n", batch)
        script = re.search(r"(?m)^        run: \|\n((?:          .+\n)+)", batch)[1]
        keys = ("LINUX_RESULT", "WINDOWS_RESULT", "MACOS_RESULT")
        outcomes = ("success", "failure", "cancelled", "skipped", None)
        for results in itertools.product(outcomes, repeat=len(keys)):
            with self.subTest(linux=results[0], windows=results[1], macos=results[2]):
                status = self.run_step(script, **{key: value for key, value in zip(keys, results) if value is not None})
                self.assertEqual(status.returncode == 0, results == ("success",) * 3, status.stderr)

    @staticmethod
    def run_step(script: str, **env: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", script],
            cwd=ROOT,
            env={"PATH": os.environ["PATH"], **env},
            capture_output=True,
            text=True,
            timeout=10,
        )


if __name__ == "__main__":
    unittest.main()
