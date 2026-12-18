"""Static contract for the isolated Flatpak runtime-check and inputs jobs.

These checks read the workflow text through the strict workflow reader and
evaluate the job gates with the existing expression helper. They do not run
GitHub Actions, read a secret, install a package, launch Flatpak or download
an artifact.
"""

from pathlib import Path
import re
import sys
import unittest
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
DRAFTS = HERE.parent / "release-drafts"
if str(DRAFTS) not in sys.path:
    sys.path.insert(0, str(DRAFTS))

import flatpak_inputs_workflow as flatpak  # noqa: E402
import package_inputs_workflow as inputs  # noqa: E402
import package_inputs  # noqa: E402
import release_workflow_rules as rules  # noqa: E402
from test_desktop_release_caller import (  # noqa: E402
    ACTOR_ID, BUILD_REF, CALLER_REF, REPOSITORY, REPOSITORY_ID, RUN_ID, SOURCE,
    WORKFLOW_SHA, evaluate, github_context, split_workflow,
)

NAME = "workflows/desktop-build.yml"
WORKFLOW = HERE.parent / "workflows/desktop-build.yml"
POLICY = HERE.parent / "release-drafts/linux_tarball_policy.json"
CHECKOUT = "actions/checkout@11d5960a326750d5838078e36cf38b85af677262"
UPLOAD = "actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02"
PINNED = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}")
SCRIPT = "control/.github/release-drafts/flatpak_inputs_workflow.py"
TOKEN = "${{ github.token }}"

JOBS_SPEC = {
    "flatpak_runtime_check": {
        "needs": ["admit", "release_admission", "linux_tar_policy", "build",
                  "linux_build_payload", "agent_linux", "inputs_linux",
                  "reuse_payloads"],
        "outputs": {
            "artifact_id": "${{ steps.upload.outputs.artifact-id }}",
            "artifact_digest":
                "${{ format('sha256:{0}', steps.upload.outputs.artifact-digest) }}",
        },
        "run": [
            f"python3 -B {SCRIPT} provision",
            f"python3 -B {SCRIPT} prepare",
            f"python3 -B {SCRIPT} runtime",
        ],
    },
    "inputs_flatpak": {
        "needs": ["admit", "release_admission", "linux_tar_policy", "build",
                  "linux_build_payload", "agent_linux", "inputs_linux",
                  "flatpak_runtime_check", "reuse_payloads"],
        "outputs": {"pins": "${{ steps.pins.outputs.pins }}"},
        "run": [
            f"python3 -B {SCRIPT} provision",
            f"python3 -B {SCRIPT} assemble",
            f"python3 -B {SCRIPT} pins",
        ],
    },
}


class Outputs:
    def __init__(self, **values):
        self.__dict__.update(values)

    def __getattr__(self, _name):
        return ""


def upstream_env():
    env = {
        "INTCAD_REUSE_RUN_ID":
            "${{ needs.reuse_payloads.outputs.reuse_run_id }}",
        "INTCAD_REUSE_WORKFLOW_SHA":
            "${{ needs.reuse_payloads.outputs.reuse_workflow_sha }}",
        "INTCAD_REUSE_RECORD_ARTIFACT_ID":
            "${{ needs.reuse_payloads.outputs.record_artifact_id }}",
        "INTCAD_REUSE_RECORD_DIGEST":
            "${{ needs.reuse_payloads.outputs.record_digest }}",
        "INTCAD_REUSE_RECORD_SHA256":
            "${{ needs.reuse_payloads.outputs.record_sha256 }}",
        "INTCAD_PACKAGE_INPUTS_CONTROL": "${{ github.workspace }}/control",
        "INTCAD_PACKAGE_INPUTS_REPOSITORY": "${{ github.workspace }}/candidate",
        "INTCAD_FLATPAK_LINUX_PINS": "${{ needs.inputs_linux.outputs.pins }}",
        "INTCAD_PACKAGE_INPUTS_POLICY_ENABLED":
            "${{ needs.linux_tar_policy.outputs.enabled }}",
        "INTCAD_PACKAGE_INPUTS_ADMIT_SOURCE_COMMIT":
            "${{ needs.admit.outputs.source_commit }}",
    }
    for key, env_name in inputs.ADMISSION_ENV.items():
        env[env_name] = f"${{{{ needs.release_admission.outputs.{key} }}}}"
    for key, env_name in inputs.BUILD_ENV.items():
        env[env_name] = (
            "${{ (needs.build.outputs.%s || "
            "needs.reuse_payloads.outputs.build_%s) }}" % (key, key))
    for key, env_name in inputs.LINUX_ENV.items():
        env[env_name] = (
            "${{ (needs.linux_build_payload.outputs.%s || "
            "needs.reuse_payloads.outputs.linux_%s) }}" % (key, key))
    for key, env_name in inputs.AGENT_ENV.items():
        env[env_name] = f"${{{{ needs.agent_linux.outputs.{key} }}}}"
    return env


def success_contexts(job):
    admission_outputs = {
        "approved": "true", "run_id": RUN_ID, "run_attempt": "1",
        "workflow_sha": WORKFLOW_SHA, "source_revision": SOURCE,
        "source_date_epoch": "1797316305",
    }
    arm = lambda result="success", **values: SimpleNamespace(  # noqa: E731
        result=result, outputs=Outputs(**values))
    contexts = {
        "admit": arm(source_commit=SOURCE),
        "release_admission": arm(**admission_outputs),
        "linux_tar_policy": arm(enabled="true"),
        "reuse_payloads": SimpleNamespace(
            result="skipped", outputs=Outputs()),
        "build": arm(
            run_id=RUN_ID, run_attempt="1", workflow_sha=WORKFLOW_SHA,
            artifact_id="11", archive_sha256="sha256:" + "a" * 64,
            receipt_artifact_id="12",
            receipt_artifact_digest="sha256:" + "b" * 64,
            inventory_sha256="sha256:" + "c" * 64, inventory_bytes="20",
            intcad_sha256="sha256:" + "d" * 64, intcad_bytes="21",
            intcad_cli_sha256="sha256:" + "e" * 64, intcad_cli_bytes="22",
            cache_handoff=""),
        "linux_build_payload": arm(
            verified="true", artifact_id="11",
            archive_sha256="sha256:" + "a" * 64,
            archive_bytes="100", inventory_sha256="sha256:" + "c" * 64,
            inventory_bytes="20", intcad_sha256="sha256:" + "d" * 64,
            intcad_bytes="21", intcad_cli_sha256="sha256:" + "e" * 64,
            intcad_cli_bytes="22"),
        "agent_linux": arm(
            artifact_id="31", artifact_digest="sha256:" + "1" * 64,
            tree_sha256="sha256:" + "2" * 64,
            record_sha256="sha256:" + "3" * 64),
        "inputs_linux": arm(pins='{"fixture":"linux-pins"}'),
    }
    if job == "inputs_flatpak":
        contexts["flatpak_runtime_check"] = arm(
            artifact_id="41", artifact_digest="sha256:" + "4" * 64)
    return contexts


class FlatpakInputJobTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.text, cls.top, cls.blocks = split_workflow(WORKFLOW)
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

    def mapping(self, job, key):
        path = ("jobs", job, key)
        return {child: self.doc.get(path + (child,)).text
                for child in self.doc.children(path)}

    def steps(self, job):
        result = []
        for path in rules.steps(self.doc, job):
            result.append({
                key: self.doc.get(path + (key,))
                for key in self.doc.children(path)
            })
        return result

    def step_env(self, step):
        return {key: self.doc.get(step["env"].path + (key,)).text
                for key in self.doc.children(step["env"].path)}

    def gate(self, job):
        return " ".join(self.scalar(job, "if").split())

    def test_two_jobs_are_isolated_jammy_and_publish_only_locators(self):
        names = set(rules.job_names(self.doc))
        for job, spec in JOBS_SPEC.items():
            with self.subTest(job=job):
                self.assertIn(job, names)
                self.assertEqual(self.scalar(job, "runs-on"), "ubuntu-22.04")
                self.assertEqual(self.sequence(job, "needs"), spec["needs"])
                self.assertEqual(self.mapping(job, "outputs"), spec["outputs"])
                self.assertIsNone(self.doc.get(("jobs", job, "environment")))
                for key in ("secrets", "uses", "container", "services",
                            "strategy", "continue-on-error", "concurrency"):
                    self.assertIsNone(self.doc.get(("jobs", job, key)), key)
                self.assertEqual(set(self.mapping(job, "permissions")),
                                 {"actions", "contents"})
                for scope in ("actions", "contents"):
                    self.assertEqual(
                        self.scalar(job, "permissions", scope), "read")
                timeout = int(self.scalar(job, "timeout-minutes"))
                self.assertTrue(10 <= timeout <= 90, timeout)
                self.assertEqual(
                    set(self.sequence(job, "needs"))
                    & {"windows", "macos", "agent_windows", "agent_macos",
                       "agent_windows_smoke", "agent_macos_smoke"}, set())
                self.assertEqual(
                    {name for _, name in rules.cache_jobs({NAME: self.doc})}
                    & set(JOBS_SPEC), set())
        policy = POLICY.read_text(encoding="utf-8")
        self.assertIn('"enabled": false', policy)
        # The runtime job is the candidate-executing job and exposes only
        # artifact locators, never trusted assertions after execution.
        self.assertEqual(set(self.mapping("flatpak_runtime_check", "outputs")),
                         {"artifact_id", "artifact_digest"})
        # The job display names match the constants checked by control code.
        self.assertEqual(
            package_inputs.CALLER_PREFIX + self.scalar("inputs_linux", "name"),
            flatpak.LINUX_INPUTS_JOB_NAME)
        self.assertEqual(
            package_inputs.CALLER_PREFIX
            + self.scalar("flatpak_runtime_check", "name"),
            flatpak.RUNTIME_JOB_NAME)
        self.assertEqual(
            package_inputs.CALLER_PREFIX + self.scalar("inputs_flatpak", "name"),
            flatpak.INPUTS_JOB_NAME)

    def test_env_passes_only_fixed_locators_and_trusted_needs_outputs(self):
        for job, spec in JOBS_SPEC.items():
            with self.subTest(job=job):
                expected = upstream_env()
                if job == "inputs_flatpak":
                    expected.update({
                        "INTCAD_FLATPAK_RUNTIME_ARTIFACT_ID":
                            "${{ needs.flatpak_runtime_check.outputs.artifact_id }}",
                        "INTCAD_FLATPAK_RUNTIME_ARTIFACT_DIGEST":
                            "${{ needs.flatpak_runtime_check.outputs.artifact_digest }}",
                    })
                environment = self.mapping(job, "env")
                self.assertEqual(environment, expected)
                for key, value in environment.items():
                    self.assertNotIn("github.token", value)
                    self.assertNotIn("secrets.", value)
                    self.assertNotIn("vars.", value)

    def test_provisioning_precedes_candidate_content_and_token_is_confined(self):
        for job, spec in JOBS_SPEC.items():
            with self.subTest(job=job):
                steps = self.steps(job)
                checkouts = [step for step in steps
                             if "uses" in step and step["uses"].text == CHECKOUT]
                self.assertEqual(len(checkouts), 2)
                for step in checkouts:
                    self.assertEqual(
                        self.doc.get(step["with"].path + ("persist-credentials",)).text,
                        "false")
                control, candidate = (
                    {key: self.doc.get(step["with"].path + (key,)).text
                     for key in ("ref", "path")} for step in checkouts)
                self.assertEqual(control, {
                    "ref": "${{ github.workflow_sha }}", "path": "control"})
                self.assertEqual(candidate, {
                    "ref": "${{ needs.admit.outputs.source_commit }}",
                    "path": "candidate"})
                uses = [step["uses"].text for step in steps if "uses" in step]
                self.assertTrue(all(PINNED.fullmatch(item) for item in uses))
                self.assertEqual(set(uses), {CHECKOUT, UPLOAD})
                runs = [step for step in steps if "run" in step]
                self.assertEqual([step["run"].text for step in runs], spec["run"])
                for step in runs:
                    self.assertNotIn("${{", step["run"].text)
                    self.assertNotIn("candidate", step["run"].text)
                # Provision runs after trusted control checkout and before the
                # candidate checkout or any artifact processing, with no token.
                provision_index = next(
                    index for index, step in enumerate(steps)
                    if "run" in step and step["run"].text.endswith(" provision"))
                candidate_index = next(
                    index for index, step in enumerate(steps)
                    if "with" in step
                    and self.doc.get(step["with"].path + ("path",)) is not None
                    and self.doc.get(
                        step["with"].path + ("path",)).text == "candidate")
                self.assertEqual(provision_index, 1)
                self.assertLess(provision_index, candidate_index)
                self.assertNotIn("github.token", self.blocks[job].split(
                    "      - name: Provision", 1)[1].split("- name:", 2)[0])
                # Exactly one token-bearing step, and no token in other steps.
                token_steps = []
                for index, step in enumerate(steps):
                    if "env" not in step:
                        continue
                    values = list(self.step_env(step).values())
                    if TOKEN in values:
                        token_steps.append(index)
                    else:
                        self.assertNotIn(TOKEN, values)
                self.assertEqual(len(token_steps), 1)
                self.assertEqual(self.blocks[job].count("github.token"), 1)
                self.assertEqual(self.blocks[job].count("secrets."), 0)
                self.assertNotIn("sha256:sha256:", self.text)

    def test_step_contracts_bind_runtime_and_pins_outputs(self):
        candidate = self.steps("flatpak_runtime_check")
        prepare = next(step for step in candidate if step.get("id")
                       and step["id"].text == "prepare")
        runtime = next(step for step in candidate if step.get("id")
                       and step["id"].text == "runtime")
        upload = next(step for step in candidate if step.get("id")
                      and step["id"].text == "upload")
        self.assertEqual(self.step_env(prepare),
                         {"INTCAD_PACKAGE_INPUTS_TOKEN": TOKEN})
        self.assertEqual(self.step_env(runtime), {
            "INTCAD_FLATPAK_PREPARE_SHA256":
                "${{ steps.prepare.outputs.handoff_sha256 }}"})
        self.assertNotIn("env", upload)
        options = {key: self.doc.get(upload["with"].path + (key,)).text
                   for key in self.doc.children(upload["with"].path)}
        upload_path = "\n".join(
            line.strip() for line in options["path"].splitlines()
            if line.strip())
        self.assertEqual({**options, "path": upload_path}, {
            "name": "${{ format('{0}{1}', needs.release_admission.outputs.artifact_prefix, 'intcad-flatpak-runtime-check') }}",
            "path": "\n".join([
                "${{ steps.runtime.outputs.publish }}/runtime.json",
                "${{ steps.runtime.outputs.publish }}/extra.tar"]),
            "retention-days": "${{ needs.release_admission.outputs.retention_90 }}",
            "compression-level": "0",
            "if-no-files-found": "error"})

        control = self.steps("inputs_flatpak")
        assemble = next(step for step in control if step.get("id")
                        and step["id"].text == "assemble")
        self.assertEqual(self.step_env(assemble),
                         {"INTCAD_PACKAGE_INPUTS_TOKEN": TOKEN})
        uploads = [step for step in control
                   if "uses" in step and step["uses"].text == UPLOAD]
        self.assertEqual(len(uploads), 2)
        def upload_name(value):
            return ("${{ format('{0}{1}', needs.release_admission.outputs.artifact_prefix, "
                    + repr(value) + ") }}")
        flatpak_upload = next(step for step in uploads
                              if self.doc.get(step["with"].path + ("name",)).text
                              == upload_name(flatpak.ARTIFACT_NAME))
        git_upload = next(step for step in uploads
                          if self.doc.get(step["with"].path + ("name",)).text
                          == upload_name(flatpak.GIT_SOURCE_ARTIFACT_NAME))
        options = {key: self.doc.get(flatpak_upload["with"].path + (key,)).text
                   for key in self.doc.children(flatpak_upload["with"].path)}
        upload_path = "\n".join(
            line.strip() for line in options["path"].splitlines()
            if line.strip())
        self.assertEqual({**options, "path": upload_path}, {
            "name": upload_name(flatpak.ARTIFACT_NAME),
            "path": "\n".join(
                f"${{{{ steps.assemble.outputs.publish }}}}/{member}"
                for member in sorted(flatpak.FLATPAK_MEMBERS)),
            "retention-days": "${{ needs.release_admission.outputs.retention_90 }}",
            "compression-level": "0",
            "if-no-files-found": "error"})
        options = {key: self.doc.get(git_upload["with"].path + (key,)).text
                   for key in self.doc.children(git_upload["with"].path)}
        self.assertEqual(options, {
            "name": upload_name(flatpak.GIT_SOURCE_ARTIFACT_NAME),
            "path": "${{ steps.assemble.outputs.publish_git_source }}/"
                    + flatpak.GIT_SOURCE_MEMBER,
            "retention-days": "${{ needs.release_admission.outputs.retention_90 }}",
            "compression-level": "0",
            "if-no-files-found": "error"})
        pins = next(step for step in control if step.get("id")
                    and step["id"].text == "pins")
        self.assertEqual(self.step_env(pins), {
            "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID":
                "${{ steps.upload.outputs.artifact-id }}",
            "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST":
                "${{ format('sha256:{0}', steps.upload.outputs.artifact-digest) }}",
            "INTCAD_FLATPAK_GIT_SOURCE_UPLOAD_ARTIFACT_ID":
                "${{ steps.upload_git_source.outputs.artifact-id }}",
            "INTCAD_FLATPAK_GIT_SOURCE_UPLOAD_ARTIFACT_DIGEST":
                "${{ format('sha256:{0}', steps.upload_git_source.outputs.artifact-digest) }}",
            "INTCAD_PACKAGE_INPUTS_HANDOFF_SHA256":
                "${{ steps.assemble.outputs.handoff_sha256 }}",
        })
        indexes = {step.get("id").text: index for index, step in enumerate(control)
                   if step.get("id") is not None}
        self.assertLess(indexes["assemble"], indexes["upload"])
        self.assertLess(indexes["upload"], indexes["upload_git_source"])
        self.assertLess(indexes["upload_git_source"], indexes["pins"])

    def test_gates_require_protected_admission_policy_and_linux_inputs_success(self):
        github = github_context(event_name="workflow_dispatch")
        for job in JOBS_SPEC:
            with self.subTest(job=job):
                gate = self.gate(job)
                self.assertIn("!cancelled()", gate)
                self.assertIn(CALLER_REF, gate)
                self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", gate)
                self.assertIn("needs.inputs_linux.result == 'success'", gate)
                self.assertIn("needs.inputs_linux.outputs.pins != ''", gate)
                self.assertNotIn("always()", gate)
                self.assertTrue(evaluate(gate, github, success_contexts(job)))
                refusals = {
                    "direct dispatch": ({"workflow_ref": BUILD_REF}, {}, False),
                    "cancelled": ({}, {}, True),
                    "event push": ({"event_name": "push"}, {}, False),
                    "second attempt": ({"run_attempt": "2"}, {}, False),
                    "other actor": ({"actor_id": "99"}, {}, False),
                    "unprotected": ({"ref_protected": False}, {}, False),
                    "other branch": ({"ref": "refs/heads/other"}, {}, False),
                    "fork": ({"repository": "fork/intcad-client"}, {}, False),
                    "other repo id": ({"repository_id": "42"}, {}, False),
                    "admit failed": ({}, {"admit": SimpleNamespace(
                        result="failure", outputs=Outputs(source_commit=SOURCE))}, False),
                    "admit empty source": ({}, {"admit": SimpleNamespace(
                        result="success", outputs=Outputs(source_commit=""))}, False),
                    "policy skipped": ({}, {"linux_tar_policy": SimpleNamespace(
                        result="skipped", outputs=Outputs(enabled=""))}, False),
                    "policy failed": ({}, {"linux_tar_policy": SimpleNamespace(
                        result="failure", outputs=Outputs(enabled="true"))}, False),
                    "packaging disabled": ({}, {"linux_tar_policy": SimpleNamespace(
                        result="success", outputs=Outputs(enabled="false"))}, False),
                    "admission failed": ({}, {"release_admission": SimpleNamespace(
                        result="failure", outputs=Outputs(approved="true"))}, False),
                    "admission unapproved": ({}, {"release_admission": SimpleNamespace(
                        result="success", outputs=Outputs(
                            approved="false", run_id=RUN_ID, run_attempt="1",
                            workflow_sha=WORKFLOW_SHA,
                            source_revision=SOURCE))}, False),
                    "admission other run": ({}, {"release_admission": SimpleNamespace(
                        result="success", outputs=Outputs(
                            approved="true", run_id="18", run_attempt="1",
                            workflow_sha=WORKFLOW_SHA,
                            source_revision=SOURCE))}, False),
                    "admission other source": ({}, {"release_admission": SimpleNamespace(
                        result="success", outputs=Outputs(
                            approved="true", run_id=RUN_ID, run_attempt="1",
                            workflow_sha=WORKFLOW_SHA,
                            source_revision="d" * 40))}, False),
                    "inputs_linux failed": ({}, {"inputs_linux": SimpleNamespace(
                        result="failure", outputs=Outputs(pins='{"x":1}'))}, False),
                    "inputs_linux skipped": ({}, {"inputs_linux": SimpleNamespace(
                        result="skipped", outputs=Outputs())}, False),
                    "inputs_linux empty pins": ({}, {"inputs_linux": SimpleNamespace(
                        result="success", outputs=Outputs(pins=""))}, False),
                    "build failed": ({}, {"build": SimpleNamespace(
                        result="failure",
                        outputs=success_contexts(job)["build"].outputs)}, False),
                    "linux verifier failed": ({}, {"linux_build_payload": SimpleNamespace(
                        result="failure",
                        outputs=success_contexts(job)["linux_build_payload"].outputs)}, False),
                    "linux not verified": ({}, {"linux_build_payload": SimpleNamespace(
                        result="success",
                        outputs=Outputs(**{
                            **success_contexts(job)["linux_build_payload"].outputs.__dict__,
                            "verified": "false"}))}, False),
                    "agent failed": ({}, {"agent_linux": SimpleNamespace(
                        result="failure",
                        outputs=success_contexts(job)["agent_linux"].outputs)}, False),
                    "agent empty tree": ({}, {"agent_linux": SimpleNamespace(
                        result="success",
                        outputs=Outputs(**{
                            **success_contexts(job)["agent_linux"].outputs.__dict__,
                            "tree_sha256": ""}))}, False),
                }
                if job == "inputs_flatpak":
                    refusals.update({
                        "runtime job failed": ({}, {"flatpak_runtime_check":
                            SimpleNamespace(result="failure", outputs=Outputs(
                                artifact_id="41",
                                artifact_digest="sha256:" + "4" * 64))}, False),
                        "runtime job skipped": ({}, {"flatpak_runtime_check":
                            SimpleNamespace(result="skipped", outputs=Outputs())}, False),
                        "runtime empty id": ({}, {"flatpak_runtime_check":
                            SimpleNamespace(result="success", outputs=Outputs(
                                artifact_id="", artifact_digest="sha256:" + "4" * 64))},
                            False),
                        "runtime empty digest": ({}, {"flatpak_runtime_check":
                            SimpleNamespace(result="success", outputs=Outputs(
                                artifact_id="41", artifact_digest=""))}, False),
                    })
                for label, (gh, changes, cancelled) in refusals.items():
                    contexts = success_contexts(job) | changes
                    with self.subTest(job=job, refusal=label):
                        self.assertFalse(evaluate(
                            gate, github | gh, contexts, cancelled=cancelled))
                # The candidate job needs inputs_linux; the control job also
                # needs only the same job tree and the runtime check.
                needs = self.sequence(job, "needs")
                if job == "flatpak_runtime_check":
                    self.assertNotIn("flatpak_runtime_check", needs)
                    self.assertNotIn("inputs_flatpak", needs)
                else:
                    self.assertIn("flatpak_runtime_check", needs)
                    self.assertNotIn("inputs_flatpak", needs)


if __name__ == "__main__":
    unittest.main()
