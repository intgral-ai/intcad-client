"""Static contract for the control-only inputs_linux/windows/macos jobs.

These checks read the workflow text through the strict workflow reader and
evaluate the job gates with the existing expression helper. They do not run
GitHub Actions, read a secret, download an artifact, build or package.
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

import package_inputs_workflow as inputs  # noqa: E402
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
SCRIPT = "control/.github/release-drafts/package_inputs_workflow.py"
TOKEN = "${{ github.token }}"

LANES = {
    "inputs_linux": {
        "lane": "linux",
        "needs": ["admit", "release_admission", "linux_tar_policy", "build",
                  "linux_build_payload", "agent_linux", "reuse_payloads"],
    },
    "inputs_windows": {
        "lane": "msi",
        "needs": ["admit", "release_admission", "linux_tar_policy", "windows",
                  "agent_windows", "agent_windows_smoke", "reuse_payloads"],
    },
    "inputs_macos": {
        "lane": "dmg",
        "needs": ["admit", "release_admission", "linux_tar_policy", "macos",
                  "agent_macos", "agent_macos_smoke", "reuse_payloads"],
    },
}


class Outputs:
    def __init__(self, **values):
        self.__dict__.update(values)

    def __getattr__(self, _name):
        return ""


def dependencies(name):
    lane = LANES[name]
    if lane["lane"] == "linux":
        return {
            "admission": "release_admission",
            "build": "build",
            "linux": "linux_build_payload",
            "agent": "agent_linux",
        }
    producer = "windows" if lane["lane"] == "msi" else "macos"
    agent_job = "agent_windows" if lane["lane"] == "msi" else "agent_macos"
    smoke_job = (agent_job + "_smoke")
    return {
        "admission": "release_admission",
        "native": producer,
        "agent": agent_job,
        "smoke": smoke_job,
    }


REUSE_ENV = {
    "INTCAD_REUSE_RUN_ID": "${{ needs.reuse_payloads.outputs.reuse_run_id }}",
    "INTCAD_REUSE_WORKFLOW_SHA":
        "${{ needs.reuse_payloads.outputs.reuse_workflow_sha }}",
    "INTCAD_REUSE_RECORD_ARTIFACT_ID":
        "${{ needs.reuse_payloads.outputs.record_artifact_id }}",
    "INTCAD_REUSE_RECORD_DIGEST":
        "${{ needs.reuse_payloads.outputs.record_digest }}",
    "INTCAD_REUSE_RECORD_SHA256":
        "${{ needs.reuse_payloads.outputs.record_sha256 }}",
}


def expected_environment(name):
    lane = LANES[name]["lane"]
    deps = dependencies(name)
    env = dict(REUSE_ENV)
    env.update({
        "INTCAD_PACKAGE_INPUTS_LANE": lane,
        "INTCAD_PACKAGE_INPUTS_CONTROL": "${{ github.workspace }}/control",
        "INTCAD_PACKAGE_INPUTS_REPOSITORY":
            "${{ github.workspace }}/candidate",
        "INTCAD_PACKAGE_INPUTS_POLICY_ENABLED":
            "${{ needs.linux_tar_policy.outputs.enabled }}",
        "INTCAD_PACKAGE_INPUTS_ADMIT_SOURCE_COMMIT":
            "${{ needs.admit.outputs.source_commit }}",
    })
    for key, env_name in inputs.ADMISSION_ENV.items():
        env[env_name] = (
            f"${{{{ needs.{deps['admission']}.outputs.{key} }}}}")
    for key, env_name in inputs.AGENT_ENV.items():
        env[env_name] = f"${{{{ needs.{deps['agent']}.outputs.{key} }}}}"
    if lane == "linux":
        for key, env_name in inputs.BUILD_ENV.items():
            env[env_name] = (
                "${{ (needs.build.outputs.%s || "
                "needs.reuse_payloads.outputs.build_%s) }}" % (key, key))
        for key, env_name in inputs.LINUX_ENV.items():
            env[env_name] = (
                "${{ (needs.linux_build_payload.outputs.%s || "
                "needs.reuse_payloads.outputs.linux_%s) }}" % (key, key))
    else:
        dep = deps["native"]
        for key, env_name in inputs.NATIVE_ENV.items():
            env[env_name] = (
                "${{ (needs.%s.outputs.%s || "
                "needs.reuse_payloads.outputs.%s_%s) }}"
                % (dep, key, "windows" if dep == "windows" else "macos", key))
        for key, env_name in inputs.SMOKE_ENV.items():
            env[env_name] = f"${{{{ needs.{deps['smoke']}.outputs.{key} }}}}"
    return env


def success_contexts(name):
    lane = LANES[name]["lane"]
    deps = dependencies(name)
    admission_outputs = {
        "approved": "true", "run_id": RUN_ID, "run_attempt": "1",
        "workflow_sha": WORKFLOW_SHA, "source_revision": SOURCE,
        "source_date_epoch": "1797316305",
    }
    contexts = {
        "admit": SimpleNamespace(
            result="success", outputs=Outputs(source_commit=SOURCE)),
        deps["admission"]: SimpleNamespace(
            result="success", outputs=Outputs(**admission_outputs)),
        "linux_tar_policy": SimpleNamespace(
            result="success", outputs=Outputs(enabled="true")),
        "reuse_payloads": SimpleNamespace(
            result="skipped", outputs=Outputs()),
    }
    if lane == "linux":
        contexts[deps["build"]] = SimpleNamespace(
            result="success", outputs=Outputs(
                run_id=RUN_ID, run_attempt="1", workflow_sha=WORKFLOW_SHA,
                artifact_id="11", archive_sha256="sha256:" + "a" * 64,
                receipt_artifact_id="12",
                receipt_artifact_digest="sha256:" + "b" * 64,
                inventory_sha256="sha256:" + "c" * 64, inventory_bytes="20",
                intcad_sha256="sha256:" + "d" * 64, intcad_bytes="21",
                intcad_cli_sha256="sha256:" + "e" * 64, intcad_cli_bytes="22",
            ))
        contexts[deps["linux"]] = SimpleNamespace(
            result="success", outputs=Outputs(
                verified="true", artifact_id="11",
                archive_sha256="sha256:" + "a" * 64,
                archive_bytes="100", inventory_sha256="sha256:" + "c" * 64,
                inventory_bytes="20", intcad_sha256="sha256:" + "d" * 64,
                intcad_bytes="21", intcad_cli_sha256="sha256:" + "e" * 64,
                intcad_cli_bytes="22",
            ))
        agent_job = deps["agent"]
        contexts[agent_job] = SimpleNamespace(
            result="success", outputs=Outputs(
                artifact_id="31", artifact_digest="sha256:" + "1" * 64,
                tree_sha256="sha256:" + "2" * 64,
                record_sha256="sha256:" + "3" * 64))
    else:
        contexts[deps["native"]] = SimpleNamespace(
            result="success", outputs=Outputs(
                package_payload_id="51",
                package_payload_sha256="sha256:" + "4" * 64,
                package_binary_pins='{"intcad":{}}',
                receipt_artifact_id="52",
                receipt_artifact_digest="sha256:" + "5" * 64,
            ))
        contexts[deps["agent"]] = SimpleNamespace(
            result="success", outputs=Outputs(
                artifact_id="61", artifact_digest="sha256:" + "6" * 64,
                tree_sha256="sha256:" + "7" * 64,
                record_sha256="sha256:" + "8" * 64))
        contexts[deps["smoke"]] = SimpleNamespace(
            result="success", outputs=Outputs(
                artifact_id="71", artifact_digest="sha256:" + "9" * 64,
                tree_sha256="sha256:" + "7" * 64,
                smoke_sha256="sha256:" + "0" * 64))
    return contexts


class InputJobTests(unittest.TestCase):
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
        for index, path in enumerate(rules.steps(self.doc, job)):
            result.append({
                key: self.doc.get(path + (key,))
                for key in self.doc.children(path)
            })
        return result

    def gate(self, job):
        return " ".join(self.scalar(job, "if").split())

    def test_three_input_jobs_exist_on_jammy_with_direct_needs_only(self):
        names = set(rules.job_names(self.doc))
        for job, spec in LANES.items():
            with self.subTest(job=job):
                self.assertIn(job, names)
                self.assertEqual(self.scalar(job, "runs-on"), "ubuntu-22.04")
                self.assertEqual(self.sequence(job, "needs"), spec["needs"])
                self.assertIsNone(self.doc.get(("jobs", job, "environment")))
                for key in ("secrets", "uses", "container", "services",
                            "strategy", "continue-on-error", "concurrency"):
                    self.assertIsNone(
                        self.doc.get(("jobs", job, key)), key)
                self.assertEqual(set(self.mapping(job, "permissions")), {"actions", "contents"})
                for scope in ("actions", "contents"):
                    self.assertEqual(
                        self.scalar(job, "permissions", scope), "read")
                timeout = int(self.scalar(job, "timeout-minutes"))
                self.assertTrue(10 <= timeout <= 60, timeout)
                self.assertEqual(
                    {name for _, name in rules.cache_jobs({NAME: self.doc})}
                    & set(LANES), set())
                self.assertEqual(
                    self.mapping(job, "outputs"),
                    {"pins": "${{ steps.pins.outputs.pins }}"})
        policy = (POLICY).read_text(encoding="utf-8")
        self.assertIn('"enabled": false', policy)

    def test_job_env_passes_only_fixed_choice_and_exact_needs_outputs(self):
        for job, spec in LANES.items():
            with self.subTest(job=job):
                environment = self.mapping(job, "env")
                self.assertEqual(environment, expected_environment(job))
                self.assertEqual(
                    environment["INTCAD_PACKAGE_INPUTS_LANE"],
                    spec["lane"])
                for key, value in environment.items():
                    self.assertNotIn("github.token", value)
                    self.assertNotIn("secrets.", value)
                    self.assertNotIn("vars.", value)

    def test_steps_pin_actions_scope_token_and_upload_only_the_publish_dir(self):
        for job, spec in LANES.items():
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
                self.assertEqual(
                    [step["run"].text for step in runs],
                    [f"python3 -B {SCRIPT} assemble",
                     f"python3 -B {SCRIPT} pins"])
                for step in runs:
                    self.assertNotIn("${{", step["run"].text)
                    self.assertNotIn("candidate", step["run"].text)
                uploads = [step for step in steps
                           if "uses" in step and step["uses"].text == UPLOAD]
                self.assertEqual(len(uploads), 1)
                options = {key: self.doc.get(uploads[0]["with"].path + (key,)).text
                           for key in self.doc.children(uploads[0]["with"].path)}
                expected_paths = [
                    f"${{{{ steps.assemble.outputs.publish }}}}/{member}"
                    for member in sorted(inputs.member_set(spec["lane"]))]
                actual_paths = [line.strip()
                                for line in options["path"].splitlines()
                                if line.strip()]
                self.assertEqual(actual_paths, expected_paths)
                self.assertEqual(
                    set(options) - {"path"},
                    {"name", "retention-days", "compression-level",
                     "if-no-files-found"})
                self.assertEqual(
                    options["name"],
                    "${{ format('{0}{1}', needs.release_admission.outputs.artifact_prefix, "
                    + repr(inputs.ARTIFACT_NAMES[spec["lane"]]) + ") }}")
                self.assertEqual(
                    options["retention-days"],
                    "${{ needs.release_admission.outputs.retention_90 }}")
                self.assertEqual(options["compression-level"], "0")
                self.assertEqual(options["if-no-files-found"], "error")
                assemble_index = next(
                    index for index, step in enumerate(steps)
                    if "run" in step and step["run"].text.endswith(" assemble"))
                upload_index = steps.index(uploads[0])
                pins_index = next(
                    index for index, step in enumerate(steps)
                    if "run" in step and step["run"].text.endswith(" pins"))
                self.assertLess(assemble_index, upload_index)
                self.assertLess(upload_index, pins_index)
                assemble_env = {
                    key: self.doc.get(
                        steps[assemble_index]["env"].path + (key,)).text
                    for key in self.doc.children(
                        steps[assemble_index]["env"].path)
                }
                self.assertEqual(assemble_env,
                                 {"INTCAD_PACKAGE_INPUTS_TOKEN": TOKEN})
                pins_env = {
                    key: self.doc.get(steps[pins_index]["env"].path + (key,)).text
                    for key in self.doc.children(steps[pins_index]["env"].path)
                }
                self.assertEqual(pins_env, {
                    "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID":
                        "${{ steps.upload.outputs.artifact-id }}",
                    "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST":
                        "${{ format('sha256:{0}', steps.upload.outputs.artifact-digest) }}",
                    "INTCAD_PACKAGE_INPUTS_HANDOFF_SHA256":
                        "${{ steps.assemble.outputs.handoff_sha256 }}",
                })
                for step in steps:
                    if "env" not in step:
                        continue
                    tokens = [self.doc.get(step["env"].path + (key,)).text
                              for key in self.doc.children(step["env"].path)]
                    if step in (steps[assemble_index],):
                        self.assertEqual(tokens.count(TOKEN), 1)
                    else:
                        self.assertNotIn(TOKEN, tokens)
                self.assertEqual(self.blocks[job].count("github.token"), 1)
                self.assertNotIn("sha256:sha256:", self.text)

    def test_gates_require_protected_release_successful_prerequisites_and_policy(self):
        github = github_context(event_name="workflow_dispatch")
        for job in LANES:
            with self.subTest(job=job):
                gate = self.gate(job)
                self.assertIn("!cancelled()", gate)
                self.assertIn(CALLER_REF, gate)
                self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", gate)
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
                    "admission other attempt": ({}, {"release_admission": SimpleNamespace(
                        result="success", outputs=Outputs(
                            approved="true", run_id=RUN_ID, run_attempt="2",
                            workflow_sha=WORKFLOW_SHA,
                            source_revision=SOURCE))}, False),
                    "admission other workflow": ({}, {"release_admission": SimpleNamespace(
                        result="success", outputs=Outputs(
                            approved="true", run_id=RUN_ID, run_attempt="1",
                            workflow_sha="b" * 40,
                            source_revision=SOURCE))}, False),
                    "admission other source": ({}, {"release_admission": SimpleNamespace(
                        result="success", outputs=Outputs(
                            approved="true", run_id=RUN_ID, run_attempt="1",
                            workflow_sha=WORKFLOW_SHA,
                            source_revision="d" * 40))}, False),
                }
                deps = dependencies(job)
                for label, dep in (("producer", None),
                                   ("verifier" if LANES[job]["lane"] == "linux"
                                    else "native", "native"),
                                   ("agent", "agent"),
                                   ("smoke", "smoke")):
                    if label == "producer":
                        key = deps.get("build") or deps.get("native")
                    else:
                        key = deps.get("linux") if label == "verifier" \
                            else deps.get(dep)
                    if key is None or key not in success_contexts(job):
                        continue
                    refusals[f"{label} failed"] = (
                        {}, {key: SimpleNamespace(
                            result="failure",
                            outputs=success_contexts(job)[key].outputs)}, False)
                    refusals[f"{label} skipped"] = (
                        {}, {key: SimpleNamespace(
                            result="skipped",
                            outputs=Outputs())}, False)
                if LANES[job]["lane"] == "linux":
                    refusals["linux not verified"] = (
                        {}, {deps["linux"]: SimpleNamespace(
                            result="success",
                            outputs=Outputs(**{
                                **success_contexts(job)[deps["linux"]].outputs.__dict__,
                                "verified": "false"}))}, False)
                    refusals["build empty artifact"] = (
                        {}, {deps["build"]: SimpleNamespace(
                            result="success",
                            outputs=Outputs(**{
                                **success_contexts(job)[deps["build"]].outputs.__dict__,
                                "artifact_id": ""}))}, False)
                else:
                    refusals["native empty payload id"] = (
                        {}, {deps["native"]: SimpleNamespace(
                            result="success",
                            outputs=Outputs(**{
                                **success_contexts(job)[deps["native"]].outputs.__dict__,
                                "package_payload_id": ""}))}, False)
                    refusals["agent empty tree"] = (
                        {}, {deps["agent"]: SimpleNamespace(
                            result="success",
                            outputs=Outputs(**{
                                **success_contexts(job)[deps["agent"]].outputs.__dict__,
                                "tree_sha256": ""}))}, False)
                    refusals["smoke empty digest"] = (
                        {}, {deps["smoke"]: SimpleNamespace(
                            result="success",
                            outputs=Outputs(**{
                                **success_contexts(job)[deps["smoke"]].outputs.__dict__,
                                "artifact_digest": ""}))}, False)
                for label, (gh, changes, cancelled) in refusals.items():
                    contexts = success_contexts(job) | changes
                    with self.subTest(job=job, refusal=label):
                        self.assertFalse(evaluate(
                            gate, github | gh, contexts, cancelled=cancelled))
                # No lane waits for an unrelated platform job.
                other = {"build", "windows", "macos", "agent_linux",
                         "agent_windows", "agent_macos"} - set(
                    LANES[job]["needs"])
                for sibling in other:
                    self.assertNotIn(sibling, self.sequence(job, "needs"))


if __name__ == "__main__":
    unittest.main()
