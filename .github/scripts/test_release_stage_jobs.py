"""Static contract for the control-only release_stage job.

These checks read the workflow text through the strict workflow reader and
evaluate the job gate with the existing expression helper. They do not run
GitHub Actions, read a secret, download an artifact, upload a release or
authorize publication.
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

import release_workflow_rules as rules  # noqa: E402
from test_desktop_release_caller import (  # noqa: E402
    ACTOR_ID, BUILD_REF, CALLER_REF, REPOSITORY, REPOSITORY_ID, RUN_ID, SOURCE,
    WORKFLOW_SHA, evaluate, github_context, split_workflow,
)

NAME = "workflows/desktop-build.yml"
WORKFLOW = HERE.parent / "workflows/desktop-build.yml"
CHECKOUT = "actions/checkout@11d5960a326750d5838078e36cf38b85af677262"
UPLOAD = "actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02"
PINNED = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}")
SCRIPT = "control/.github/release-drafts/release_stage.py"
TOKEN = "${{ github.token }}"

NEEDS = [
    "admit",
    "release_admission",
    "linux_tar_policy",
    "linux_tar_input",
    "linux_tar",
    "linux_deb",
    "linux_rpm",
    "linux_appimage",
    "linux_arch",
    "linux_flatpak",
    "windows_msi",
    "macos_dmg",
    "inputs_flatpak",
]

LANES = (
    ("LINUX_TAR_INPUT", "linux_tar_input", "tar"),
    ("LINUX_DEB", "linux_deb", "package"),
    ("LINUX_RPM", "linux_rpm", "package"),
    ("LINUX_APPIMAGE", "linux_appimage", "package"),
    ("LINUX_ARCH", "linux_arch", "package"),
    ("LINUX_FLATPAK", "linux_flatpak", "package"),
    ("WINDOWS_MSI", "windows_msi", "package"),
    ("MACOS_DMG", "macos_dmg", "package"),
)


def expected_environment():
    env = {
        "INTCAD_RELEASE_STAGE_POLICY_ENABLED":
            "${{ needs.linux_tar_policy.outputs.enabled }}",
        "INTCAD_RELEASE_STAGE_CONTROL":
            "${{ github.workspace }}/control",
        "INTCAD_RELEASE_STAGE_REPOSITORY":
            "${{ github.workspace }}/candidate",
        "ADMIT_SOURCE_COMMIT": "${{ needs.admit.outputs.source_commit }}",
        "ADMISSION_APPROVED":
            "${{ needs.release_admission.outputs.approved }}",
        "ADMISSION_BINDING_SHA256":
            "${{ needs.release_admission.outputs.binding_sha256 }}",
        "ADMISSION_QUALIFICATION_SHA256":
            "${{ needs.release_admission.outputs.qualification_sha256 }}",
        "ADMISSION_SOURCE_REVISION":
            "${{ needs.release_admission.outputs.source_revision }}",
        "ADMISSION_SOURCE_TREE":
            "${{ needs.release_admission.outputs.source_tree }}",
        "ADMISSION_LOCK_SHA256":
            "${{ needs.release_admission.outputs.lock_sha256 }}",
        "ADMISSION_VERSION":
            "${{ needs.release_admission.outputs.version }}",
        "ADMISSION_SOURCE_DATE_EPOCH":
            "${{ needs.release_admission.outputs.source_date_epoch }}",
        "ADMISSION_WORKFLOW_SHA":
            "${{ needs.release_admission.outputs.workflow_sha }}",
        "ADMISSION_RUN_ID":
            "${{ needs.release_admission.outputs.run_id }}",
        "ADMISSION_RUN_ATTEMPT":
            "${{ needs.release_admission.outputs.run_attempt }}",
        "LINUX_TAR_SMOKE_VERIFIED":
            "${{ needs.linux_tar.outputs.smoke_verified }}",
        "LINUX_TAR_SMOKE_ARTIFACT_ID":
            "${{ needs.linux_tar.outputs.smoke_evidence_id }}",
        "LINUX_TAR_SMOKE_ARCHIVE_SHA256":
            "${{ needs.linux_tar.outputs.smoke_evidence_archive_sha256 }}",
        "INPUTS_FLATPAK_PINS":
            "${{ needs.inputs_flatpak.outputs.pins }}",
    }
    for prefix, job, kind in LANES:
        env[f"{prefix}_VERIFIED"] = f"${{{{ needs.{job}.outputs.verified }}}}"
        env[f"{prefix}_ARTIFACT_ID"] = (
            f"${{{{ needs.{job}.outputs.artifact_id }}}}")
        env[f"{prefix}_ARCHIVE_SHA256"] = (
            f"${{{{ needs.{job}.outputs.archive_sha256 }}}}")
        env[f"{prefix}_BINDING_SHA256"] = (
            f"${{{{ needs.{job}.outputs.binding_sha256 }}}}")
        if kind == "tar":
            env[f"{prefix}_TARBALL_NAME"] = (
                f"${{{{ needs.{job}.outputs.tarball_name }}}}")
            env[f"{prefix}_TARBALL_SHA256"] = (
                f"${{{{ needs.{job}.outputs.tarball_sha256 }}}}")
            env[f"{prefix}_TARBALL_BYTES"] = (
                f"${{{{ needs.{job}.outputs.tarball_bytes }}}}")
            env[f"{prefix}_HANDOFF_SHA256"] = (
                f"${{{{ needs.{job}.outputs.handoff_sha256 }}}}")
            env[f"{prefix}_HANDOFF_BYTES"] = (
                f"${{{{ needs.{job}.outputs.handoff_bytes }}}}")
        else:
            env[f"{prefix}_PACKAGE_SHA256"] = (
                f"${{{{ needs.{job}.outputs.package_sha256 }}}}")
            env[f"{prefix}_PACKAGE_BYTES"] = (
                f"${{{{ needs.{job}.outputs.package_bytes }}}}")
    env["LINUX_APPIMAGE_ZSYNC_ARTIFACT_ID"] = (
        "${{ needs.linux_appimage.outputs.zsync_artifact_id }}")
    env["LINUX_APPIMAGE_ZSYNC_ARCHIVE_SHA256"] = (
        "${{ needs.linux_appimage.outputs.zsync_archive_sha256 }}")
    env["LINUX_APPIMAGE_ZSYNC_SHA256"] = (
        "${{ needs.linux_appimage.outputs.zsync_sha256 }}")
    return env


class Outputs:
    def __init__(self, **values):
        self.__dict__.update(values)

    def __getattr__(self, _name):
        return ""


def success_contexts():
    binding = "sha256:" + "a" * 64
    admission = SimpleNamespace(
        result="success",
        outputs=Outputs(
            approved="true", artifact_id="11",
            artifact_digest="b" * 64, binding_sha256=binding,
            qualification_sha256="sha256:" + "c" * 64,
            source_revision=SOURCE, source_tree="d" * 40,
            lock_sha256="sha256:" + "e" * 64, version="0.1.4",
            source_date_epoch="1797316305", workflow_sha=WORKFLOW_SHA,
            run_id=RUN_ID, run_attempt="1",
        ),
    )
    contexts = {
        "admit": SimpleNamespace(
            result="success", outputs=Outputs(source_commit=SOURCE)),
        "release_admission": admission,
        "linux_tar_policy": SimpleNamespace(
            result="success", outputs=Outputs(enabled="true")),
    }
    for prefix, job, kind in LANES:
        values = {
            "verified": "true",
            "artifact_id": "101",
            "archive_sha256": "sha256:" + "f" * 64,
            "binding_sha256": binding,
        }
        if kind == "tar":
            values.update({
                "tarball_name": "intcad-0.1.4-linux-x86_64.tar.gz",
                "tarball_sha256": "sha256:" + "1" * 64,
                "tarball_bytes": "1024",
                "handoff_sha256": "sha256:" + "2" * 64,
                "handoff_bytes": "64",
            })
        else:
            values.update({
                "package_sha256": "sha256:" + "3" * 64,
                "package_bytes": "2048",
            })
        if job == "linux_appimage":
            values.update({
                "zsync_artifact_id": "202",
                "zsync_archive_sha256": "sha256:" + "4" * 64,
                "zsync_sha256": "sha256:" + "5" * 64,
            })
        contexts[job] = SimpleNamespace(
            result="success", outputs=Outputs(**values))
    contexts["linux_tar"] = SimpleNamespace(
        result="success", outputs=Outputs(
            smoke_verified="true", smoke_evidence_id="303",
            smoke_evidence_archive_sha256="sha256:" + "6" * 64))
    contexts["inputs_flatpak"] = SimpleNamespace(
        result="success", outputs=Outputs(pins='{"fixture":"flatpak-pins"}'))
    return contexts


class ReleaseStageJobTests(unittest.TestCase):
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

    def test_release_stage_is_isolated_jammy_with_exact_needs_and_outputs(self):
        self.assertIn("release_stage", set(rules.job_names(self.doc)))
        job = "release_stage"
        self.assertEqual(self.scalar(job, "runs-on"), "ubuntu-22.04")
        self.assertEqual(self.sequence(job, "needs"), NEEDS)
        self.assertEqual(set(self.mapping(job, "permissions")),
                         {"actions", "contents"})
        for scope in ("actions", "contents"):
            self.assertEqual(self.scalar(job, "permissions", scope), "read")
        self.assertEqual(self.mapping(job, "outputs"), {
            "artifact_id": "${{ steps.upload.outputs.artifact-id }}",
            "archive_sha256":
                "${{ format('sha256:{0}', steps.upload.outputs.artifact-digest) }}",
            "manifest_sha256": "${{ steps.stage.outputs.manifest_sha256 }}",
        })
        for key in ("environment", "secrets", "uses", "container", "services",
                    "strategy", "continue-on-error", "concurrency"):
            self.assertIsNone(self.doc.get(("jobs", job, key)), key)
        timeout = int(self.scalar(job, "timeout-minutes"))
        self.assertTrue(10 <= timeout <= 60, timeout)
        self.assertEqual(
            {name for _, name in rules.cache_jobs({NAME: self.doc})}
            & {job}, set())
        self.assertEqual(rules.environment_jobs({NAME: self.doc}), set())
        secret_reads = rules.secret_reads({NAME: self.doc})
        self.assertNotIn((NAME, job), secret_reads)
        self.assertNotIn("secrets.", self.blocks[job])
        self.assertNotIn("toJSON(needs)", self.text)
        self.assertNotIn("secrets[", self.blocks[job])

    def test_job_env_passes_only_explicit_needs_outputs_and_workflow_paths(self):
        env = self.mapping("release_stage", "env")
        self.assertEqual(env, expected_environment())
        for key, value in env.items():
            self.assertNotIn("github.token", value)
            self.assertNotIn("secrets.", value)
            self.assertNotIn("vars.", value)
            if not key.startswith("INTCAD_RELEASE_STAGE_"):
                self.assertTrue(value.startswith("${{ needs."), (key, value))
            else:
                self.assertTrue(
                    value.startswith("${{ needs.") or
                    value.startswith("${{ github.workspace }}/"), (key, value))
        for value in env.values():
            self.assertNotIn("toJSON(", value)

    def test_steps_pin_actions_scope_token_and_upload_only_manifest_members(self):
        steps = self.steps("release_stage")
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
        self.assertEqual(len(runs), 1)
        self.assertEqual(runs[0]["run"].text,
                         f"python3 -B {SCRIPT} stage")
        self.assertEqual(runs[0]["id"].text, "stage")
        self.assertNotIn("${{", runs[0]["run"].text)
        self.assertNotIn("candidate", runs[0]["run"].text)
        self.assertEqual(self.step_env(runs[0]),
                         {"INTCAD_RELEASE_STAGE_TOKEN": TOKEN})
        uploads = [step for step in steps
                   if "uses" in step and step["uses"].text == UPLOAD]
        self.assertEqual(len(uploads), 1)
        self.assertEqual(uploads[0]["id"].text, "upload")
        options = {key: self.doc.get(uploads[0]["with"].path + (key,)).text
                   for key in self.doc.children(uploads[0]["with"].path)}
        expected_paths = [
            "${{ steps.stage.outputs.manifest }}",
            "${{ steps.stage.outputs.sums }}",
            "${{ steps.stage.outputs.sums_txt }}",
            "${{ steps.stage.outputs.notes }}",
        ]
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
            "'intcad-release-manifest') }}")
        self.assertEqual(
            options["retention-days"],
            "${{ needs.release_admission.outputs.retention_90 }}")
        self.assertEqual(options["compression-level"], "0")
        self.assertEqual(options["if-no-files-found"], "error")
        self.assertNotIn("intcad-client-linux", self.blocks["release_stage"])
        self.assertNotIn("intcad-private-", self.blocks["release_stage"])
        self.assertNotIn("intcad-0.1.4", self.blocks["release_stage"])
        for step in steps:
            if "env" not in step:
                continue
            values = [self.doc.get(step["env"].path + (key,)).text
                      for key in self.doc.children(step["env"].path)]
            if step is runs[0]:
                self.assertEqual(values.count(TOKEN), 1)
            else:
                self.assertNotIn(TOKEN, values)
        self.assertEqual(self.blocks["release_stage"].count("github.token"), 1)
        stage_index = steps.index(runs[0])
        upload_index = steps.index(uploads[0])
        self.assertLess(stage_index, upload_index)

    def test_linux_tar_exports_smoke_evidence_id_and_single_prefixed_digest(self):
        self.assertEqual(
            self.scalar("linux_tar", "outputs", "smoke_evidence_id"),
            "${{ steps.smoke_upload.outputs.artifact-id }}")
        self.assertEqual(
            self.scalar(
                "linux_tar", "outputs", "smoke_evidence_archive_sha256"),
            "${{ format('sha256:{0}', "
            "steps.smoke_upload.outputs.artifact-digest) }}")
        self.assertNotIn("sha256:sha256:", self.blocks["linux_tar"])
        self.assertNotIn("smoke_evidence_id:", self.blocks["release_stage"])

    def test_gate_requires_protected_caller_first_attempt_policy_and_all_lanes(self):
        github = github_context(event_name="workflow_dispatch")
        gate = self.gate("release_stage")
        self.assertIn("!cancelled()", gate)
        self.assertIn(CALLER_REF, gate)
        self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", gate)
        self.assertNotIn("always()", gate)
        self.assertIn("github.run_attempt == '1'", gate)
        self.assertIn(f"github.actor_id == '{ACTOR_ID}'", gate)
        self.assertTrue(evaluate(gate, github, success_contexts()))
        base = success_contexts()

        def context(**changes):
            result = dict(base)
            for name, value in changes.items():
                current = result[name]
                values = dict(vars(current.outputs))
                if value is None:
                    result[name] = SimpleNamespace(
                        result="failure", outputs=Outputs(**values))
                else:
                    values.update(value)
                    result[name] = SimpleNamespace(
                        result="success", outputs=Outputs(**values))
            return result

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
            "policy disabled": (
                {}, {"linux_tar_policy": {"enabled": "false"}}, False),
            "policy failed": ({}, {"linux_tar_policy": None}, False),
            "admission failed": ({}, {"release_admission": None}, False),
            "admission unapproved": (
                {}, {"release_admission": {"approved": "false"}}, False),
            "admission other run": (
                {}, {"release_admission": {"run_id": "18"}}, False),
            "admission other attempt": (
                {}, {"release_admission": {"run_attempt": "2"}}, False),
            "admission other workflow": (
                {}, {"release_admission": {"workflow_sha": "b" * 40}}, False),
            "admission other source": (
                {}, {"release_admission": {"source_revision": "d" * 40}}, False),
            "smoke failed": ({}, {"linux_tar": None}, False),
            "smoke unverified": (
                {}, {"linux_tar": {"smoke_verified": "false"}}, False),
            "smoke evidence id missing": (
                {}, {"linux_tar": {"smoke_evidence_id": ""}}, False),
            "smoke evidence digest missing": (
                {}, {"linux_tar": {
                    "smoke_evidence_archive_sha256": ""}}, False),
            "flatpak pins missing": (
                {}, {"inputs_flatpak": {"pins": ""}}, False),
            "flatpak failed": ({}, {"inputs_flatpak": None}, False),
        }
        # Every lane result failure/skip and every required lane output empty.
        for prefix, job, kind in LANES:
            refusals[f"{job} failed"] = ({}, {job: None}, False)
            refusals[f"{job} skipped"] = (
                {}, {job: {"verified": "false"}}, False)
            refusals[f"{job} empty artifact"] = (
                {}, {job: {"artifact_id": ""}}, False)
            refusals[f"{job} empty archive"] = (
                {}, {job: {"archive_sha256": ""}}, False)
            refusals[f"{job} wrong binding"] = (
                {}, {job: {"binding_sha256": "sha256:" + "9" * 64}}, False)
            if kind == "tar":
                for key in ("tarball_name", "tarball_sha256",
                            "tarball_bytes", "handoff_sha256",
                            "handoff_bytes"):
                    refusals[f"{job} empty {key}"] = (
                        {}, {job: {key: ""}}, False)
            else:
                for key in ("package_sha256", "package_bytes"):
                    refusals[f"{job} empty {key}"] = (
                        {}, {job: {key: ""}}, False)
        for key in ("zsync_artifact_id", "zsync_archive_sha256",
                    "zsync_sha256"):
            refusals[f"appimage empty {key}"] = (
                {}, {"linux_appimage": {key: ""}}, False)
        for key in ("binding_sha256", "qualification_sha256",
                    "source_revision", "source_tree", "lock_sha256",
                    "version", "source_date_epoch", "workflow_sha",
                    "run_id", "run_attempt", "approved"):
            refusals[f"admission empty {key}"] = (
                {}, {"release_admission": {key: ""}}, False)
        refusals["admit empty source"] = (
            {}, {"admit": {"source_commit": ""}}, False)
        for label, (gh, changes, cancelled) in refusals.items():
            contexts = context(**changes)
            with self.subTest(refusal=label):
                self.assertFalse(evaluate(
                    gate, github | gh, contexts, cancelled=cancelled))


if __name__ == "__main__":
    unittest.main()
