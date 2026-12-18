"""Static contract for the retained payload_record control job.

These checks read workflow text through the strict workflow reader and evaluate
the gate expression. They run no GitHub Actions, read no artifact or secret
and execute no candidate code.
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

import package_inputs  # noqa: E402
import package_inputs_workflow as inputs  # noqa: E402
import payload_record_workflow as record  # noqa: E402
import release_workflow_rules as rules  # noqa: E402
from test_desktop_release_caller import (  # noqa: E402
    CALLER_REF, RUN_ID, SOURCE, WORKFLOW_SHA, evaluate,
    github_context, split_workflow,
)

NAME = "workflows/desktop-build.yml"
WORKFLOW = HERE.parent / "workflows/desktop-build.yml"
POLICY_PATH = HERE.parent / "release-drafts/linux_tarball_policy.json"
CHECKOUT = "actions/checkout@11d5960a326750d5838078e36cf38b85af677262"
UPLOAD = "actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02"
PINNED = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}")
SCRIPT = "control/.github/release-drafts/payload_record_workflow.py"
TOKEN = "${{ github.token }}"
JOB = "payload_record"
NEEDS = [
    "admit", "release_admission", "linux_tar_policy", "build", "windows",
    "macos", "linux_build_payload", "inputs_windows", "inputs_macos",
    "reuse_payloads",
]


class Outputs:
    def __init__(self, **values):
        self.__dict__.update(values)

    def __getattr__(self, _name):
        return ""


def expected_environment():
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
        "INTCAD_PACKAGE_INPUTS_REPOSITORY":
            "${{ github.workspace }}/candidate",
        "INTCAD_PACKAGE_INPUTS_POLICY_ENABLED":
            "${{ needs.linux_tar_policy.outputs.enabled }}",
        "INTCAD_PACKAGE_INPUTS_ADMIT_SOURCE_COMMIT":
            "${{ needs.admit.outputs.source_commit }}",
    }
    for key, env_name in record.ADMISSION_ENV.items():
        env[env_name] = f"${{{{ needs.release_admission.outputs.{key} }}}}"
    for key, env_name in record.BUILD_ENV.items():
        env[env_name] = (
            "${{ (needs.build.outputs.%s || "
            "needs.reuse_payloads.outputs.build_%s) }}" % (key, key))
    for key, env_name in record.LINUX_ENV.items():
        env[env_name] = (
            "${{ (needs.linux_build_payload.outputs.%s || "
            "needs.reuse_payloads.outputs.linux_%s) }}" % (key, key))
    for key, env_name in record.WINDOWS_ENV.items():
        env[env_name] = (
            "${{ (needs.windows.outputs.%s || "
            "needs.reuse_payloads.outputs.windows_%s) }}" % (key, key))
    for key, env_name in record.MACOS_ENV.items():
        env[env_name] = (
            "${{ (needs.macos.outputs.%s || "
            "needs.reuse_payloads.outputs.macos_%s) }}" % (key, key))
    env[record.INPUTS_MSI_PINS_ENV] = (
        "${{ needs.inputs_windows.outputs.pins }}")
    env[record.INPUTS_DMG_PINS_ENV] = (
        "${{ needs.inputs_macos.outputs.pins }}")
    return env


def success_contexts():
    arm = lambda result="success", **values: SimpleNamespace(  # noqa: E731
        result=result, outputs=Outputs(**values))
    admission = {
        "approved": "true", "run_id": RUN_ID, "run_attempt": "1",
        "workflow_sha": WORKFLOW_SHA, "source_revision": SOURCE,
        "source_date_epoch": "1797316305",
    }
    return {
        "admit": arm(source_commit=SOURCE),
        "release_admission": arm(**admission),
        "linux_tar_policy": arm(enabled="true"),
        "reuse_payloads": SimpleNamespace(result="skipped", outputs=Outputs()),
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
            inventory_sha256="sha256:" + "c" * 64,
            inventory_bytes="20", intcad_sha256="sha256:" + "d" * 64,
            intcad_bytes="21", intcad_cli_sha256="sha256:" + "e" * 64,
            intcad_cli_bytes="22"),
        "windows": arm(
            package_payload_id="51",
            package_payload_sha256="sha256:" + "4" * 64,
            package_binary_pins='{"intcad.exe":{}}',
            receipt_artifact_id="52",
            receipt_artifact_digest="sha256:" + "5" * 64,
            cache_handoff=""),
        "macos": arm(
            package_payload_id="53",
            package_payload_sha256="sha256:" + "6" * 64,
            package_binary_pins='{"intcad":{}}',
            receipt_artifact_id="54",
            receipt_artifact_digest="sha256:" + "7" * 64,
            cache_handoff=""),
        "inputs_windows": arm(pins='{"fixture":"msi-pins"}'),
        "inputs_macos": arm(pins='{"fixture":"dmg-pins"}'),
    }


class PayloadRecordJobTests(unittest.TestCase):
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

    def test_job_is_isolated_jammy_with_exact_control_dependencies(self):
        self.assertIn(JOB, set(rules.job_names(self.doc)))
        self.assertEqual(self.scalar(JOB, "runs-on"), "ubuntu-22.04")
        self.assertEqual(self.sequence(JOB, "needs"), NEEDS)
        self.assertIsNone(self.doc.get(("jobs", JOB, "environment")))
        for key in ("secrets", "uses", "container", "services", "strategy",
                    "continue-on-error", "concurrency"):
            self.assertIsNone(self.doc.get(("jobs", JOB, key)), key)
        self.assertEqual(set(self.mapping(JOB, "permissions")),
                         {"actions", "contents"})
        for scope in ("actions", "contents"):
            self.assertEqual(
                self.scalar(JOB, "permissions", scope), "read")
        timeout = int(self.scalar(JOB, "timeout-minutes"))
        self.assertTrue(10 <= timeout <= 90, timeout)
        self.assertEqual(
            self.mapping(JOB, "outputs"),
            {"artifact_id": "${{ steps.pins.outputs.artifact_id }}",
             "artifact_digest": "${{ steps.pins.outputs.artifact_digest }}",
             "record_sha256": "${{ steps.pins.outputs.record_sha256 }}"})
        # No packaging lane, publication job or Flatpak runtime dependency.
        forbidden = {
            "linux_tar_input", "linux_deb", "linux_rpm", "linux_appimage",
            "linux_tar", "linux_arch", "linux_flatpak", "windows_msi",
            "macos_dmg", "release_readiness", "flatpak_runtime_check",
            "inputs_flatpak",
        }
        self.assertEqual(set(self.sequence(JOB, "needs")) & forbidden, set())
        self.assertEqual(
            {name for _, name in rules.cache_jobs({NAME: self.doc})}
            & {JOB}, set())
        self.assertIn('"enabled": false', POLICY_PATH.read_text(encoding="utf-8"))
        self.assertEqual(
            package_inputs.CALLER_PREFIX + self.scalar(JOB, "name"),
            record.RECORD_JOB_NAME)
        for job in ("inputs_windows", "inputs_macos"):
            self.assertEqual(
                package_inputs.CALLER_PREFIX + self.scalar(job, "name"),
                record.INPUTS_JOB_NAMES[
                    "msi" if job == "inputs_windows" else "dmg"])

    def test_env_passes_only_fixed_locators_and_trusted_needs_outputs(self):
        environment = self.mapping(JOB, "env")
        self.assertEqual(environment, expected_environment())
        for key, value in environment.items():
            self.assertNotIn("github.token", value)
            self.assertNotIn("secrets.", value)
            self.assertNotIn("vars.", value)

    def test_control_and_candidate_checkouts_are_separate_data_only(self):
        steps = self.steps(JOB)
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
        self.assertEqual(self.blocks[JOB].count("github.token"), 1)
        self.assertEqual(self.blocks[JOB].count("secrets."), 0)
        self.assertNotIn("sha256:sha256:", self.text)

    def test_single_member_upload_and_separate_identity_outputs(self):
        steps = self.steps(JOB)
        assemble = next(step for step in steps if step.get("id")
                        and step["id"].text == "assemble")
        self.assertEqual(self.step_env(assemble),
                         {"INTCAD_PACKAGE_INPUTS_TOKEN": TOKEN})
        upload = next(step for step in steps
                      if "uses" in step and step["uses"].text == UPLOAD)
        options = {key: self.doc.get(upload["with"].path + (key,)).text
                   for key in self.doc.children(upload["with"].path)}
        self.assertEqual(options, {
            "name": "${{ format('{0}{1}', needs.release_admission.outputs.artifact_prefix, "
                    + repr(record.ARTIFACT_NAME) + ") }}",
            "path": "${{ steps.assemble.outputs.publish }}/"
                    + record.RECORD_MEMBER,
            "retention-days": "${{ needs.release_admission.outputs.retention_90 }}",
            "compression-level": "0",
            "if-no-files-found": "error"})
        pins = next(step for step in steps if step.get("id")
                    and step["id"].text == "pins")
        self.assertEqual(self.step_env(pins), {
            record.UPLOAD_ID_ENV: "${{ steps.upload.outputs.artifact-id }}",
            record.UPLOAD_DIGEST_ENV:
                "${{ format('sha256:{0}', steps.upload.outputs.artifact-digest) }}",
            record.RECORD_SHA_ENV:
                "${{ steps.assemble.outputs.record_sha256 }}",
        })
        indexes = {step.get("id").text: index for index, step in enumerate(steps)
                   if step.get("id") is not None}
        self.assertLess(indexes["assemble"], indexes["upload"])
        self.assertLess(indexes["upload"], indexes["pins"])

    def test_gate_requires_protected_admission_policy_and_upstream_success(self):
        github = github_context(event_name="workflow_dispatch")
        gate = self.gate(JOB)
        self.assertIn("!cancelled()", gate)
        self.assertIn(CALLER_REF, gate)
        self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", gate)
        self.assertIn("needs.inputs_windows.result == 'success'", gate)
        self.assertIn("needs.inputs_windows.outputs.pins != ''", gate)
        self.assertIn("needs.inputs_macos.result == 'success'", gate)
        self.assertIn("needs.inputs_macos.outputs.pins != ''", gate)
        self.assertNotIn("always()", gate)
        self.assertNotIn("windows_msi", gate)
        self.assertNotIn("macos_dmg", gate)
        self.assertNotIn("flatpak_runtime_check", gate)
        self.assertTrue(evaluate(gate, github, success_contexts()))
        refusals = {
            "direct dispatch": (
                {"workflow_ref": (
                    "intgral-ai/intcad-client/.github/workflows/"
                    "desktop-build.yml@refs/heads/main")}, False),
            "cancelled": ({}, True),
            "event push": ({"event_name": "push"}, False),
            "second attempt": ({"run_attempt": "2"}, False),
            "other actor": ({"actor_id": "99"}, False),
            "unprotected": ({"ref_protected": False}, False),
            "other branch": ({"ref": "refs/heads/other"}, False),
            "fork": ({"repository": "fork/intcad-client"}, False),
            "other repo id": ({"repository_id": "42"}, False),
        }
        for label, (gh, cancelled) in refusals.items():
            with self.subTest(label=label):
                self.assertFalse(evaluate(
                    gate, github | gh, success_contexts(), cancelled=cancelled))
        simple = [
            ("admit failed", {"admit": SimpleNamespace(
                result="failure", outputs=Outputs(source_commit=SOURCE))}),
            ("admit empty source", {"admit": SimpleNamespace(
                result="success", outputs=Outputs(source_commit=""))}),
            ("admission failed", {"release_admission": SimpleNamespace(
                result="failure", outputs=Outputs(approved="true"))}),
            ("admission unapproved", {"release_admission": SimpleNamespace(
                result="success", outputs=Outputs(
                    approved="false", run_id=RUN_ID, run_attempt="1",
                    workflow_sha=WORKFLOW_SHA, source_revision=SOURCE,
                    source_date_epoch="1797316305"))}),
            ("admission other run", {"release_admission": SimpleNamespace(
                result="success", outputs=Outputs(
                    approved="true", run_id="18", run_attempt="1",
                    workflow_sha=WORKFLOW_SHA, source_revision=SOURCE,
                    source_date_epoch="1797316305"))}),
            ("admission other source", {"release_admission": SimpleNamespace(
                result="success", outputs=Outputs(
                    approved="true", run_id=RUN_ID, run_attempt="1",
                    workflow_sha=WORKFLOW_SHA, source_revision="d" * 40,
                    source_date_epoch="1797316305"))}),
            ("admission empty date", {"release_admission": SimpleNamespace(
                result="success", outputs=Outputs(
                    approved="true", run_id=RUN_ID, run_attempt="1",
                    workflow_sha=WORKFLOW_SHA, source_revision=SOURCE,
                    source_date_epoch=""))}),
            ("policy skipped", {"linux_tar_policy": SimpleNamespace(
                result="skipped", outputs=Outputs(enabled=""))}),
            ("policy failed", {"linux_tar_policy": SimpleNamespace(
                result="failure", outputs=Outputs(enabled="true"))}),
            ("policy disabled", {"linux_tar_policy": SimpleNamespace(
                result="success", outputs=Outputs(enabled="false"))}),
            ("build failed", {"build": SimpleNamespace(
                result="failure", outputs=success_contexts()["build"].outputs)}),
            ("linux verifier failed", {"linux_build_payload": SimpleNamespace(
                result="failure",
                outputs=success_contexts()["linux_build_payload"].outputs)}),
            ("linux not verified", {"linux_build_payload": SimpleNamespace(
                result="success", outputs=Outputs(
                    **{**success_contexts()["linux_build_payload"].outputs.__dict__,
                       "verified": "false"}))}),
            ("windows failed", {"windows": SimpleNamespace(
                result="failure", outputs=success_contexts()["windows"].outputs)}),
            ("windows empty payload", {"windows": SimpleNamespace(
                result="success", outputs=Outputs(
                    **{**success_contexts()["windows"].outputs.__dict__,
                       "package_payload_id": ""}))}),
            ("macos failed", {"macos": SimpleNamespace(
                result="failure", outputs=success_contexts()["macos"].outputs)}),
            ("macos empty receipt", {"macos": SimpleNamespace(
                result="success", outputs=Outputs(
                    **{**success_contexts()["macos"].outputs.__dict__,
                       "receipt_artifact_digest": ""}))}),
            ("inputs_windows failed", {"inputs_windows": SimpleNamespace(
                result="failure", outputs=Outputs(pins='{"x":1}'))}),
            ("inputs_windows skipped", {"inputs_windows": SimpleNamespace(
                result="skipped", outputs=Outputs())}),
            ("inputs_windows empty pins", {"inputs_windows": SimpleNamespace(
                result="success", outputs=Outputs(pins=""))}),
            ("inputs_macos failed", {"inputs_macos": SimpleNamespace(
                result="failure", outputs=Outputs(pins='{"x":1}'))}),
            ("inputs_macos empty pins", {"inputs_macos": SimpleNamespace(
                result="success", outputs=Outputs(pins=""))}),
        ]
        for label, changes in simple:
            with self.subTest(label=label):
                self.assertFalse(evaluate(
                    gate, github, success_contexts() | changes))
        # Packaging jobs are neither needs nor referenced by the gate, so a
        # subsequent packaging failure cannot remove the retained record.
        failing = success_contexts() | {
            "windows_msi": SimpleNamespace(
                result="failure", outputs=Outputs()),
            "macos_dmg": SimpleNamespace(
                result="failure", outputs=Outputs()),
            "linux_deb": SimpleNamespace(
                result="failure", outputs=Outputs()),
        }
        self.assertTrue(evaluate(gate, github, failing))


if __name__ == "__main__":
    unittest.main()
