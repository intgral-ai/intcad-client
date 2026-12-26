"""Contract for the built-in agent jobs of the protected release run.

These checks read workflow text only, through the strict reader of
``release_workflow_rules``. They do not run GitHub Actions. The five jobs run
candidate code (design W, rule R): each may hold nothing but a read of the
repository, and what it reports is self-attested.
"""

from pathlib import Path
import json
import re
import unittest

import release_workflow_rules as rules
from test_desktop_release_caller import (
    ACTOR_ID, CALLER_REF, BUILD_REF, REPOSITORY, REPOSITORY_ID, RUN_ID, SOURCE,
    WORKFLOW_SHA, admission, evaluate, split_workflow)
from types import SimpleNamespace


GITHUB = Path(__file__).resolve().parents[1]
NAME = "workflows/desktop-build.yml"
BUILDS = {"agent_linux": "linux-x64", "agent_windows": "windows-x64",
          "agent_macos": "macos-arm64"}
SMOKES = {"agent_windows_smoke": ("agent_windows", "windows-2025", "windows-x64", "python"),
          "agent_macos_smoke": ("agent_macos", "macos-15", "macos-arm64", "python3")}
JOBS = (*BUILDS, *SMOKES)
CHECKOUT = "actions/checkout@11d5960a326750d5838078e36cf38b85af677262"
UPLOAD = "actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02"
PINNED = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}")
SCRIPT = "control/.github/release-drafts/agent_tree.py"
# The one alternative in a gate: a called run reports its caller's event name.
EVENTS = ("(github.event_name == 'workflow_dispatch' || "
          "github.event_name == 'workflow_call')")


class AgentJobTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.text, cls.top, cls.blocks = split_workflow(GITHUB / NAME)
        cls.doc = rules.load({NAME: cls.text})[NAME]

    def scalar(self, *path):
        node = self.doc.get(("jobs", *path))
        self.assertIsNotNone(node, path)
        return node.text

    def sequence(self, *path):
        node = self.doc.get(("jobs", *path))
        self.assertIsNotNone(node, path)
        if node.kind == "scalar":
            return [node.text]
        return [self.doc.get(("jobs", *path, index)).text
                for index in self.doc.children(("jobs", *path))]

    def steps(self, job):
        return [{key: self.doc.get(path + (key,)) for key in self.doc.children(path)}
                for path in rules.steps(self.doc, job)]

    def gate(self, job):
        return " ".join(self.scalar(job, "if").split())

    def test_the_five_jobs_exist_on_their_runners(self):
        for job in JOBS:
            self.assertIn(job, rules.job_names(self.doc))
        for job in BUILDS:
            # macOS and Windows are cross-built on Jammy (owner decision 2026-12-15).
            self.assertEqual(self.scalar(job, "runs-on"), "ubuntu-22.04")
        for job, (_, runner, _, _) in SMOKES.items():
            self.assertEqual(self.scalar(job, "runs-on"), runner)
        for removed in ("vc_runtime",):
            self.assertNotIn(removed, rules.job_names(self.doc))

    def test_each_job_holds_only_a_read_of_the_repository(self):
        for job in JOBS:
            with self.subTest(job=job):
                # The smoke jobs add the workflow's read token for the one
                # artifact route of this run; no job holds anything else.
                expected = (["actions", "contents"] if job in SMOKES else ["contents"])
                self.assertEqual(self.doc.children(("jobs", job, "permissions")), expected)
                for scope in expected:
                    self.assertEqual(self.scalar(job, "permissions", scope), "read")
                self.assertIsNone(self.doc.get(("jobs", job, "environment")))
                for key in ("secrets", "uses", "container", "services", "strategy",
                            "continue-on-error", "concurrency"):
                    self.assertIsNone(self.doc.get(("jobs", job, key)), key)
                block = self.blocks[job]
                for forbidden in ("secrets.", "GH_TOKEN", "GITHUB_TOKEN",
                                  "id-token", "vars.", "AWS_",
                                  "PLATFORM_EVIDENCE_TOKEN", "sccache", "desktop_build_cache",
                                  "continue-on-error", "ENVIRONMENT_PIN", "inputs.reuse_run_id"):
                    self.assertNotIn(forbidden, block, forbidden)
                self.assertLessEqual(
                    set(re.findall(r"inputs\.([a-z0-9_]+)", block)), {"lane"})
                timeout = int(self.scalar(job, "timeout-minutes"))
                self.assertTrue(10 <= timeout <= 60, timeout)

    def test_no_job_uses_a_cache_and_every_action_is_pinned(self):
        cached = rules.cache_jobs({NAME: self.doc})
        self.assertFalse({job for _, job in cached} & set(JOBS))
        allowed = {job: {CHECKOUT, UPLOAD} for job in BUILDS}
        allowed.update({job: {CHECKOUT, UPLOAD} for job in SMOKES})
        for job in JOBS:
            used = [step["uses"].text for step in self.steps(job) if "uses" in step]
            with self.subTest(job=job):
                self.assertTrue(all(PINNED.fullmatch(item) for item in used), used)
                self.assertEqual(set(used), allowed[job])
                self.assertNotIn("setup-", " ".join(used))

    def test_build_jobs_wait_for_the_admission_and_the_packaging_switch(self):
        for job in BUILDS:
            with self.subTest(job=job):
                self.assertEqual(self.sequence(job, "needs"),
                                 ["admit", "release_admission", "linux_tar_policy"])
        gates = [self.gate(job) for job in BUILDS]
        self.assertEqual(len(set(gates)), 3)
        for job, gate in zip(BUILDS, gates):
            lane = {"agent_linux": "linux", "agent_windows": "msi",
                    "agent_macos": "dmg"}[job]
            with self.subTest(job=job):
                self.assertNotIn("cancelled()", gate)
                self.assertNotIn("always()", gate)
                self.assertEqual(gate.count("||"), 3)
                self.assertTrue(gate.startswith(EVENTS + " && "))
                self.assertIn(f"(inputs.lane == '' || inputs.lane == '{lane}')", gate)

        def contexts(**change):
            github = {"event_name": "workflow_dispatch", "workflow_ref": CALLER_REF,
                      "repository": REPOSITORY, "repository_id": REPOSITORY_ID,
                      "ref": "refs/heads/main", "ref_protected": True,
                      "actor_id": ACTOR_ID, "run_attempt": "1", "run_id": RUN_ID,
                      "workflow_sha": WORKFLOW_SHA}
            needs = {
                "admit": SimpleNamespace(result="success",
                                         outputs=SimpleNamespace(source_commit=SOURCE)),
                "release_admission": admission(),
                "linux_tar_policy": SimpleNamespace(
                    result="success", outputs=SimpleNamespace(enabled="true")),
            }
            for key, value in change.items():
                if key in github:
                    github[key] = value
                else:
                    needs[key] = value
            return github, needs

        for gate in gates:
            self.assertTrue(evaluate(gate, *contexts()))
        refusals = {
            "direct build dispatch": {"workflow_ref": BUILD_REF},
            "second attempt": {"run_attempt": "2"},
            "another actor": {"actor_id": "99"},
            "unprotected ref": {"ref_protected": False},
            "another branch": {"ref": "refs/heads/other"},
            "a fork": {"repository": "fork/intcad-client"},
            "another repository id": {"repository_id": "42"},
            "a push": {"event_name": "push"},
            "packaging disabled": {"linux_tar_policy": SimpleNamespace(
                result="success", outputs=SimpleNamespace(enabled="false"))},
            "policy skipped": {"linux_tar_policy": SimpleNamespace(
                result="skipped", outputs=SimpleNamespace(enabled=""))},
            "admission failed": {"release_admission": admission(result="failure")},
            "not approved": {"release_admission": admission(approved="false")},
            "admission of another run": {"release_admission": admission(run_id="18")},
            "admission of another control": {"release_admission": admission(
                workflow_sha="b" * 40)},
            "admission of another source": {"release_admission": admission(
                source_revision="d" * 40)},
            "admit failed": {"admit": SimpleNamespace(
                result="failure", outputs=SimpleNamespace(source_commit=SOURCE))},
        }
        for label, change in refusals.items():
            with self.subTest(label):
                for gate in gates:
                    self.assertFalse(evaluate(gate, *contexts(**change)))

    def test_packaging_is_enabled_for_the_approved_release(self):
        policy = json.loads((GITHUB / "release-drafts/linux_tarball_policy.json").read_text())
        self.assertIs(policy["enabled"], True)

    def test_build_jobs_build_the_admitted_candidate_and_hand_over_one_artifact(self):
        for job, platform in BUILDS.items():
            with self.subTest(job=job):
                steps = self.steps(job)
                checkouts = [step for step in steps
                             if "uses" in step and step["uses"].text == CHECKOUT]
                self.assertEqual(len(checkouts), 2)
                for step in checkouts:
                    self.assertEqual(self.doc.get(step["with"].path + ("persist-credentials",)).text,
                                     "false")
                control, candidate = (
                    {key: self.doc.get(step["with"].path + (key,)).text
                     for key in ("ref", "path")} for step in checkouts)
                self.assertEqual(control, {"ref": "${{ github.workflow_sha }}", "path": "control"})
                self.assertEqual(candidate, {"ref": "${{ needs.admit.outputs.source_commit }}",
                                             "path": "candidate"})
                runs = [step for step in steps if "run" in step]
                self.assertEqual(len(runs), 1)
                self.assertEqual(
                    runs[0]["run"].text,
                    f'python3 -B {SCRIPT} build --platform "$INTCAD_AGENT_PLATFORM"')
                self.assertEqual(self.scalar(job, "env", "INTCAD_AGENT_PLATFORM"), platform)
                environment = {key: self.doc.get(runs[0]["env"].path + (key,)).text
                               for key in self.doc.children(runs[0]["env"].path)}
                self.assertEqual(environment, {
                    "INTCAD_AGENT_SOURCE_COMMIT": "${{ needs.admit.outputs.source_commit }}"})
                uploads = [step for step in steps
                           if "uses" in step and step["uses"].text == UPLOAD]
                self.assertEqual(len(uploads), 1)
                options = {key: self.doc.get(uploads[0]["with"].path + (key,)).text
                           for key in self.doc.children(uploads[0]["with"].path)}
                self.assertEqual(
                    options["name"],
                    "${{ format('{0}{1}{2}', needs.release_admission.outputs.artifact_prefix, "
                    "'intcad-agent-tree-', env.INTCAD_AGENT_PLATFORM) }}")
                self.assertEqual(options["if-no-files-found"], "error")
                self.assertEqual(
                    options["retention-days"],
                    "${{ needs.release_admission.outputs.retention_90 }}")
                self.assertEqual(options["compression-level"], "0")
                self.assertEqual(
                    sorted(line.strip() for line in options["path"].splitlines() if line.strip()),
                    ["${{ runner.temp }}/intcad-agent-tree/agent-record.json",
                     "${{ runner.temp }}/intcad-agent-tree/agent-tree.zip"])
                self.assertLess(steps.index(runs[0]), steps.index(uploads[0]))
                self.assertEqual(
                    {key: self.scalar(job, "outputs", key)
                     for key in self.doc.children(("jobs", job, "outputs"))},
                    {"artifact_id": "${{ steps.upload.outputs.artifact-id }}",
                     "artifact_digest":
                         "${{ format('sha256:{0}', steps.upload.outputs.artifact-digest) }}",
                     "tree_sha256": "${{ steps.agent.outputs.tree_sha256 }}",
                     "record_sha256": "${{ steps.agent.outputs.record_sha256 }}"})

    def test_smoke_jobs_take_the_exact_tree_by_id_and_check_its_digest_first(self):
        for job, (build, _, platform, python) in SMOKES.items():
            with self.subTest(job=job):
                self.assertEqual(self.sequence(job, "needs"),
                                 ["admit", "release_admission", build])
                gate = self.gate(job)
                for required in (
                        f"github.workflow_ref == '{CALLER_REF}'",
                        "github.run_attempt == '1'", "github.ref_protected",
                        f"github.actor_id == '{ACTOR_ID}'",
                        f"needs.{build}.result == 'success'",
                        f"needs.{build}.outputs.artifact_id != ''",
                        f"needs.{build}.outputs.tree_sha256 != ''",
                        f"needs.{build}.outputs.record_sha256 != ''",
                        "needs.release_admission.outputs.approved == 'true'"):
                    self.assertIn(required, gate)
                for forbidden in ("always()", "failure()"):
                    self.assertNotIn(forbidden, gate)
                self.assertIn("!cancelled()", gate)
                self.assertEqual(gate.count("||"), 3)
                self.assertTrue(
                    gate.startswith("!cancelled() && " + EVENTS + " && "))
                steps = self.steps(job)
                kinds = [step["uses"].text if "uses" in step else "run" for step in steps]
                self.assertEqual(kinds, [CHECKOUT, CHECKOUT, "run", "run", UPLOAD])
                # The tree arrives by ID and the upload's digest, through the
                # lanes' own artifact reader: the download action would extract
                # first and only warn on a mismatch.
                fetch = steps[2]
                self.assertNotIn("uses", fetch)
                # Each runner uses the same interpreter and shell as its smoke
                # step: Windows has python and needs bash for the quoting,
                # macOS has python3 under its default shell.
                self.assertEqual(
                    fetch["run"].text,
                    f'{python} -B control/.github/release-drafts/agent_tree.py fetch '
                    '--platform "$INTCAD_AGENT_PLATFORM"')
                shell = fetch.get("shell")
                if platform == "windows-x64":
                    self.assertIsNotNone(shell)
                    self.assertEqual(shell.text, "bash")
                    self.assertEqual(steps[3]["shell"].text, shell.text)
                else:
                    self.assertIsNone(shell)
                fetched = {key: self.doc.get(fetch["env"].path + (key,)).text
                           for key in self.doc.children(fetch["env"].path)}
                self.assertEqual(fetched, {
                    "INTCAD_AGENT_SOURCE_COMMIT": "${{ needs.admit.outputs.source_commit }}",
                    "INTCAD_AGENT_ARTIFACT_ID": f"${{{{ needs.{build}.outputs.artifact_id }}}}",
                    "INTCAD_AGENT_ARTIFACT_SHA256":
                        f"${{{{ needs.{build}.outputs.artifact_digest }}}}",
                    "INTCAD_AGENT_ARTIFACT_TOKEN": "${{ github.token }}"})
                run = steps[3]
                self.assertEqual(
                    run["run"].text,
                    f'{python} -B {SCRIPT} smoke --platform "$INTCAD_AGENT_PLATFORM"')
                self.assertEqual(self.scalar(job, "env", "INTCAD_AGENT_PLATFORM"), platform)
                environment = {key: self.doc.get(run["env"].path + (key,)).text
                               for key in self.doc.children(run["env"].path)}
                self.assertEqual(environment, {
                    "INTCAD_AGENT_SOURCE_COMMIT": "${{ needs.admit.outputs.source_commit }}",
                    "INTCAD_AGENT_TREE_SHA256": f"${{{{ needs.{build}.outputs.tree_sha256 }}}}",
                    "INTCAD_AGENT_RECORD_SHA256":
                        f"${{{{ needs.{build}.outputs.record_sha256 }}}}"})
                upload = {key: self.doc.get(steps[4]["with"].path + (key,)).text
                          for key in self.doc.children(steps[4]["with"].path)}
                self.assertEqual(upload, {
                    "name": "${{ format('{0}{1}{2}', needs.release_admission.outputs.artifact_prefix, "
                            "'intcad-agent-smoke-', env.INTCAD_AGENT_PLATFORM) }}",
                    "path": "${{ runner.temp }}/intcad-agent-smoke/agent-smoke.json",
                    "retention-days": "${{ needs.release_admission.outputs.retention_90 }}",
                    "if-no-files-found": "error"})
                self.assertEqual(
                    {key: self.scalar(job, "outputs", key)
                     for key in self.doc.children(("jobs", job, "outputs"))},
                    {"artifact_id": "${{ steps.upload.outputs.artifact-id }}",
                     "artifact_digest":
                         "${{ format('sha256:{0}', steps.upload.outputs.artifact-digest) }}",
                     "tree_sha256": "${{ steps.smoke.outputs.tree_sha256 }}",
                     "smoke_sha256": "${{ steps.smoke.outputs.smoke_sha256 }}"})

    def test_the_candidate_is_checked_out_without_line_end_conversion_on_windows(self):
        steps = self.steps("agent_windows_smoke")
        environment = {key: self.doc.get(steps[1]["env"].path + (key,)).text
                       for key in self.doc.children(steps[1]["env"].path)}
        self.assertEqual(environment, {"GIT_CONFIG_COUNT": "1",
                                       "GIT_CONFIG_KEY_0": "core.autocrlf",
                                       "GIT_CONFIG_VALUE_0": "false"})

    def test_only_the_same_run_input_jobs_consume_agent_jobs(self):
        # T7.4b/7.4c wire the control-only input and Flatpak runtime check
        # jobs; T8c.2's macos_dmg also consumes the macOS lane and smoke
        # directly for its same-run assembly.
        input_jobs = {"inputs_linux", "inputs_windows", "inputs_macos",
                      "flatpak_runtime_check", "inputs_flatpak",
                      "rehearsal_evidence"}
        for name, block in self.blocks.items():
            if name in set(JOBS) | input_jobs:
                continue
            with self.subTest(job=name):
                waits = [node.text for node in self.doc.nodes
                         if node.path[:3] == ("jobs", name, "needs") and node.kind == "scalar"]
                if name == "macos_dmg":
                    self.assertIn("agent_macos", waits)
                    self.assertIn("agent_macos_smoke", waits)
                    self.assertIn("needs.agent_macos.", block)
                    self.assertIn("needs.agent_macos_smoke.", block)
                    for job in JOBS:
                        if job not in ("agent_macos", "agent_macos_smoke"):
                            self.assertNotIn(f"needs.{job}.", block)
                    continue
                for job in JOBS:
                    self.assertNotIn(f"needs.{job}.", block)
                    self.assertNotIn(job, waits)
        for name in input_jobs:
            with self.subTest(job=name):
                self.assertIn("needs.agent_", self.blocks[name])
        self.assertNotIn("agent", (GITHUB / "workflows/desktop-release.yml").read_text())


if __name__ == "__main__":
    unittest.main()
