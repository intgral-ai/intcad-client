"""Source contracts for the Client queue checks, without a CI runner or YAML dependency."""

import re
import unittest
from pathlib import Path


WORKFLOWS = Path(__file__).resolve().parents[1] / "workflows"


class ClientQueueWorkflowTests(unittest.TestCase):
    def workflow(self, name: str) -> str:
        path = WORKFLOWS / name
        self.assertTrue(path.is_file(), f"{name} does not publish the required check")
        return "\n".join(
            line for line in path.read_text(encoding="utf-8").splitlines()
            if line.strip() and not line.lstrip().startswith("#")
        )

    def assert_read_only_checkout(self, workflow: str, ref: str, runner: str) -> None:
        self.assertRegex(workflow, r"(?m)^permissions:\n  contents: read\n(?=\S)")
        self.assertEqual(re.findall(r"(?m)^ *permissions:", workflow), ["permissions:"])
        self.assertIn(f"    runs-on: {runner}\n", workflow)
        self.assertNotRegex(workflow, r"(?i)\bsecrets\.")
        self.assertRegex(
            workflow,
            r"(?m)^      - uses: actions/checkout@[0-9a-f]{40}\n"
            r"        with:\n"
            rf"          ref: {re.escape(ref)}\n"
            r"          persist-credentials: false$",
        )

    def job(self, workflow: str, name: str) -> str:
        """The lines of one job, up to the next job key."""
        start = workflow.index(f"\n  {name}:\n") + 1
        end = re.search(r"(?m)^  \S", workflow[start + 1:])
        return workflow[start:start + 1 + end.start()] if end else workflow[start:]

    def test_l1_covers_develop_and_three_component_release_fix_prs(self) -> None:
        workflow = self.workflow("change-l1.yml")
        self.assertIn(
            "\non:\n  pull_request:\n"
            "    branches: [develop, 'release-fix/[0-9]+.[0-9]+.[0-9]+']\n"
            "    types: [opened, synchronize, reopened, ready_for_review, edited]\n"
            "permissions:\n",
            workflow,
        )
        self.assertIn("    name: Client change L1\n", workflow)

    def test_required_l1_runs_on_regular_and_mergify_pull_requests(self) -> None:
        workflow = self.workflow("change-l1.yml")
        self.assertNotRegex(workflow, r"(?m)^    if:", "required L1 must not be skipped on a queue draft")

    def test_l1_checks_the_pr_test_merge_without_a_native_build(self) -> None:
        workflow = self.workflow("change-l1.yml")
        self.assert_read_only_checkout(workflow, "${{ github.sha }}", "ubuntu-24.04")
        self.assertEqual(re.findall(r"(?m)^        run: (.*)$", workflow), [
            "python3 -B tests/test_product_attribution.py",
            "npm ci --ignore-scripts --no-audit --no-fund && node check.mjs",
            "python3 -B tests/test_third_party_licences.py",
            "python3 -B tests/test_agent_licences.py",
            "python3 -B tests/test_msi_licence_page.py",
            "python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'",
        ])
        self.assertNotRegex(workflow, r"(?m)^ +continue-on-error:|^        if:")

    def test_batch_checks_only_same_repository_mergify_draft_heads_on_develop(self) -> None:
        workflow = self.workflow("develop-batch.yml")
        self.assertIn(
            "\non:\n  pull_request:\n"
            "    branches: [develop]\n    types: [opened, synchronize, reopened]\n"
            "permissions:\n",
            workflow,
        )
        self.assertIn("    name: Client develop batch\n", workflow)
        self.assertIn(
            "    if: >-\n"
            "      github.repository_id == '1472230509' &&\n"
            "      github.event.pull_request.draft &&\n"
            "      startsWith(github.head_ref, 'mergify/merge-queue/') &&\n"
            "      github.event.pull_request.user.login == 'mergify[bot]' &&\n"
            "      github.event.pull_request.head.repo.id == github.event.repository.id\n",
            workflow,
        )
        self.assert_read_only_checkout(
            workflow, "${{ github.event.pull_request.head.sha }}", "ubuntu-22.04"
        )

    def test_batch_requires_notices_and_a_locked_check_of_both_desktop_binaries(self) -> None:
        workflow = self.workflow("develop-batch.yml")
        self.assertIn(
            "        run: python3 -B desktop/tools/verify_vendor_notices.py --check\n", workflow
        )
        self.assertRegex(
            workflow,
            r"(?m)^        working-directory: desktop\n"
            r"        run: cargo check --locked --target x86_64-unknown-linux-gnu "
            r"-p solidcraft -p solidcraft-cli --bin intcad --bin intcad-cli$",
        )
        self.assertNotRegex(workflow, r"(?m)^ +continue-on-error:|^        if:")

    def test_batch_runs_the_message_id_guard_after_the_check(self) -> None:
        """A raw message id in the account UI, the right rail or the Tickets view fails the batch."""
        workflow = self.workflow("develop-batch.yml")
        batch = self.job(workflow, "batch")
        check = re.search(
            r"(?m)^        run: cargo check --locked --target x86_64-unknown-linux-gnu "
            r"-p solidcraft -p solidcraft-cli --bin intcad --bin intcad-cli$",
            batch,
        )
        guards = list(re.finditer(
            r"(?m)^        env:\n"
            r'          CARGO_PROFILE_DEV_DEBUG: "0"\n'
            r'          CARGO_INCREMENTAL: "0"\n'
            r"        working-directory: desktop\n"
            r"        run: cargo test --locked --target x86_64-unknown-linux-gnu "
            r"-p solidcraft-ui-egui --test locale_ids$",
            batch,
        ))
        self.assertEqual(len(guards), 1, "the batch runs the message id guard exactly once, without debug info")
        self.assertIsNotNone(check)
        self.assertLess(check.start(), guards[0].start(), "the guard runs after the locked check")

    def test_batch_checks_the_build_info_record_after_the_guard(self) -> None:
        """The record's bytes and About's stamps (tests/build_info.rs) reuse the guard's build."""
        workflow = self.workflow("develop-batch.yml")
        batch = self.job(workflow, "batch")
        tests = [
            list(re.finditer(
                r"(?m)^        env:\n"
                r'          CARGO_PROFILE_DEV_DEBUG: "0"\n'
                r'          CARGO_INCREMENTAL: "0"\n'
                r"        working-directory: desktop\n"
                r"        run: cargo test --locked --target x86_64-unknown-linux-gnu "
                rf"-p solidcraft-ui-egui --test {name}$",
                batch,
            ))
            for name in ("locale_ids", "build_info", "update_installer")
        ]
        self.assertEqual([len(found) for found in tests], [1, 1, 1], "each test runs once, with the guard's settings")
        self.assertLess(tests[0][0].start(), tests[1][0].start(), "the record test reuses the guard's build")
        self.assertLess(tests[0][0].start(), tests[2][0].start(), "the installer test reuses the guard's build")

    def test_batch_stops_before_the_queue_gives_up(self) -> None:
        """Mergify's client-develop checks_timeout (.mergify.yml on main) is 30 minutes, no retry."""
        workflow = self.workflow("develop-batch.yml")
        batch = self.job(workflow, "batch")
        minutes = re.findall(r"(?m)^    timeout-minutes: (\d+)$", batch)
        self.assertEqual(len(minutes), 1)
        self.assertGreaterEqual(int(minutes[0]), 25, "the check and the guard need the time")
        self.assertLess(int(minutes[0]), 30, "the job must stop before the queue's 30 minutes")

if __name__ == "__main__":
    unittest.main()
