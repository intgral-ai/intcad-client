"""Static contract for the T11b reuse_run_id workflow wiring.

These checks read the workflow text through the strict workflow reader and
evaluate the job gates with the existing expression helper.  They do not run
GitHub Actions, read a secret, download an artifact, build or publish.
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
import desktop_build_policy  # noqa: E402
import package_inputs  # noqa: E402
import package_inputs_workflow  # noqa: E402
import payload_reuse  # noqa: E402
import payload_record_workflow  # noqa: E402
import release_workflow_rules as rules  # noqa: E402
from test_desktop_release_caller import (  # noqa: E402
    ACTOR_ID, BUILD_REF, CALLER, CALLER_REF, REPOSITORY, REPOSITORY_ID,
    RUN_ID, SOURCE, WORKFLOW_SHA, evaluate, gate_value, github_context,
    needs, split_workflow,
)

NAME = "workflows/desktop-build.yml"
WORKFLOW = HERE.parent / "workflows/desktop-build.yml"
CALLER_WORKFLOW = HERE.parent / "workflows/desktop-release.yml"
CHECKOUT = "actions/checkout@11d5960a326750d5838078e36cf38b85af677262"

REUSE_OUTPUT_KEYS = (
    ["reuse_run_id", "reuse_workflow_sha", "record_artifact_id",
     "record_digest", "record_sha256"]
    + [f"build_{key}" for key in sorted(package_inputs.BUILD_OUTPUT_NAMES)]
    + [f"linux_{key}" for key in sorted(package_inputs.LINUX_OUTPUT_NAMES)]
    + [f"{prefix}_{key}" for prefix in ("windows", "macos")
       for key in sorted(package_inputs.NATIVE_OUTPUT_NAMES)]
)


class Outputs:
    def __init__(self, **values):
        self.__dict__.update(values)

    def __getattr__(self, _name):
        return ""


def arm(result="success", **values):
    return SimpleNamespace(result=result, outputs=Outputs(**values))


def reuse_outputs_values():
    sha = "sha256:" + "a" * 64
    values = {
        "reuse_run_id": "18",
        "reuse_workflow_sha": "b" * 40,
        "record_artifact_id": "950001",
        "record_digest": sha,
        "record_sha256": "sha256:" + "b" * 64,
    }
    for key in REUSE_OUTPUT_KEYS:
        if key in values:
            continue
        value = "value"
        if key in ("linux_binding_sha256",):
            value = "sha256:" + "c" * 64
        elif key in ("linux_qualification_sha256",):
            value = "sha256:" + "e" * 64
        elif key in ("linux_engine_revision",):
            value = "f" * 40
        elif key in ("linux_source_revision",):
            value = SOURCE
        elif key in ("linux_source_tree",):
            value = "1" * 40
        elif key in ("linux_lock_sha256",):
            value = "sha256:" + "2" * 64
        elif key.endswith("_verified"):
            value = "true"
        elif key.endswith("_run_id"):
            value = RUN_ID
        elif key.endswith("_run_attempt"):
            value = "1"
        elif key.endswith("_workflow_sha"):
            value = WORKFLOW_SHA
        elif key.endswith("_package_binary_pins"):
            value = '{"intcad":{}}'
        elif "artifact_id" in key or key.endswith("_payload_id"):
            value = "11"
        elif key.endswith(("_sha256", "_digest")):
            value = sha
        elif key.endswith("_bytes") or key.endswith("_inventory_bytes"):
            value = "100"
        elif key.endswith("_cache_handoff"):
            value = ""
        values[key] = value
    return values


def base_contexts():
    binding = "sha256:" + "c" * 64
    return {
        "admit": arm(source_commit=SOURCE),
        "release_admission": arm(
            approved="true", artifact_id="11", artifact_digest="d" * 64,
            binding_sha256=binding, qualification_sha256="sha256:" + "e" * 64,
            engine_revision="f" * 40, source_revision=SOURCE,
            source_tree="1" * 40, lock_sha256="sha256:" + "2" * 64,
            workflow_sha=WORKFLOW_SHA, run_id=RUN_ID, run_attempt="1",
            version="0.1.4", source_date_epoch="1797316305"),
        "linux_tar_policy": arm(enabled="true"),
        "reuse_payloads": arm(result="skipped", outputs=Outputs()),
    }


SELECTED_PAIR_JOBS = {
    "inputs_linux": ["build", "linux_build_payload"],
    "inputs_windows": ["windows"],
    "inputs_macos": ["macos"],
    "payload_record": ["build", "windows", "macos", "linux_build_payload"],
    "flatpak_runtime_check": ["build", "linux_build_payload"],
    "inputs_flatpak": ["build", "linux_build_payload"],
    "linux_tar_input": ["linux_build_payload"],
    "linux_deb": ["linux_build_payload"],
    "linux_rpm": ["linux_build_payload"],
    "linux_appimage": ["linux_build_payload"],
    "windows_msi": ["windows"],
    "macos_dmg": ["macos"],
}

AUDIT_JOBS = ("linux_tar", "linux_arch", "linux_flatpak", "release_stage")


def job_outputs(*, result="success", **values):
    return SimpleNamespace(result=result, outputs=Outputs(**values))


def eval_job(jobs, name, contexts, *, cancelled=False, inputs_value=""):
    needed = tuple(needs(jobs[name]))
    return evaluate(
        gate_value(jobs, name), github_context(), contexts,
        cancelled=cancelled, inputs={"reuse_run_id": inputs_value},
        needs_names=needed,
    )


def complete_contexts(*, fresh=True):
    sha = "sha256:" + "a" * 64
    binding = "sha256:" + "c" * 64
    qualification = "sha256:" + "e" * 64
    common = {
        "engine_revision": "f" * 40,
        "source_revision": SOURCE,
        "source_tree": "1" * 40,
        "lock_sha256": "sha256:" + "2" * 64,
        "workflow_sha": WORKFLOW_SHA,
        "run_id": RUN_ID,
        "run_attempt": "1",
    }
    values = reuse_outputs_values()
    contexts = {
        "admit": job_outputs(source_commit=SOURCE),
        "release_admission": job_outputs(
            approved="true", artifact_id="11",
            artifact_digest="d" * 64, binding_sha256=binding,
            qualification_sha256=qualification,
            engine_revision=common["engine_revision"],
            source_revision=SOURCE, source_tree=common["source_tree"],
            lock_sha256=common["lock_sha256"], workflow_sha=WORKFLOW_SHA,
            run_id=RUN_ID, run_attempt="1", version="0.1.4",
            source_date_epoch="1797316305"),
        "linux_tar_policy": job_outputs(enabled="true"),
        "agent_linux": job_outputs(
            artifact_id="31", artifact_digest=sha, tree_sha256=sha,
            record_sha256=sha),
        "agent_windows": job_outputs(
            artifact_id="32", artifact_digest=sha, tree_sha256=sha,
            record_sha256=sha),
        "agent_windows_smoke": job_outputs(
            artifact_id="33", artifact_digest=sha, tree_sha256=sha,
            smoke_sha256=sha),
        "agent_macos": job_outputs(
            artifact_id="34", artifact_digest=sha, tree_sha256=sha,
            record_sha256=sha),
        "agent_macos_smoke": job_outputs(
            artifact_id="35", artifact_digest=sha, tree_sha256=sha,
            smoke_sha256=sha),
        "inputs_linux": job_outputs(pins='{"x":1}'),
        "inputs_windows": job_outputs(pins='{"x":1}'),
        "inputs_macos": job_outputs(pins='{"x":1}'),
        "inputs_flatpak": job_outputs(pins='{"x":1}'),
        "flatpak_runtime_check": job_outputs(
            artifact_id="41", artifact_digest=sha),
        "linux_tar_input": job_outputs(
            verified="true", artifact_id="101", archive_sha256=sha,
            archive_bytes="100",
            tarball_name="intcad-0.1.4-linux-x86_64.tar.gz",
            tarball_sha256=sha, tarball_bytes="1024",
            handoff_sha256=sha, handoff_bytes="64",
            binding_sha256=binding, **common),
        "linux_tar": job_outputs(
            smoke_verified="true", smoke_evidence_id="61",
            smoke_evidence_archive_sha256=sha),
    }
    for lane in ("linux_deb", "linux_rpm", "linux_appimage", "linux_arch",
                 "linux_flatpak", "windows_msi", "macos_dmg"):
        lane_values = {
            "verified": "true", "artifact_id": "201",
            "archive_sha256": sha, "package_sha256": sha,
            "package_bytes": "512", "binding_sha256": binding,
        }
        if lane == "linux_appimage":
            lane_values.update({
                "zsync_artifact_id": "301",
                "zsync_archive_sha256": sha, "zsync_sha256": sha})
        contexts[lane] = job_outputs(**lane_values)
    if fresh:
        contexts.update({
            "build": job_outputs(
                run_id=RUN_ID, run_attempt="1",
                workflow_sha=WORKFLOW_SHA, artifact_id="11",
                archive_sha256=sha, receipt_artifact_id="12",
                receipt_artifact_digest=sha, inventory_sha256=sha,
                inventory_bytes="20", intcad_sha256=sha, intcad_bytes="21",
                intcad_cli_sha256=sha, intcad_cli_bytes="22",
                cache_handoff=""),
            "linux_build_payload": job_outputs(
                verified="true", artifact_id="11", archive_sha256=sha,
                archive_bytes="100", inventory_sha256=sha,
                inventory_bytes="20", intcad_sha256=sha, intcad_bytes="21",
                intcad_cli_sha256=sha, intcad_cli_bytes="22",
                binding_sha256=binding, qualification_sha256=qualification,
                **common),
            "windows": job_outputs(
                package_payload_id="51", package_payload_sha256=sha,
                package_binary_pins='{"intcad.exe":{}}',
                receipt_artifact_id="52", receipt_artifact_digest=sha,
                cache_handoff=""),
            "macos": job_outputs(
                package_payload_id="53", package_payload_sha256=sha,
                package_binary_pins='{"intcad":{}}',
                receipt_artifact_id="54", receipt_artifact_digest=sha,
                cache_handoff=""),
            "reuse_payloads": job_outputs(result="skipped"),
        })
    else:
        contexts.update({
            "build": job_outputs(result="skipped"),
            "linux_build_payload": job_outputs(result="skipped"),
            "windows": job_outputs(result="skipped"),
            "macos": job_outputs(result="skipped"),
            "reuse_payloads": job_outputs(result="success", **values),
        })
    return contexts


class ReuseWorkflowJobTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.text, cls.top, cls.jobs = split_workflow(WORKFLOW)
        cls.doc = rules.load({NAME: cls.text})[NAME]
        _, cls.caller_top, cls.caller_jobs = split_workflow(CALLER_WORKFLOW)

    def scalar(self, *path):
        node = self.doc.get(("jobs", *path))
        self.assertIsNotNone(node, path)
        return node.text

    def sequence(self, *path):
        node = self.doc.get(("jobs", *path))
        if node.kind == "scalar":
            return [node.text]
        return [self.doc.get(("jobs", *path, index)).text
                for index in self.doc.children(("jobs", *path))]

    def mapping(self, job, key):
        path = ("jobs", job, key)
        return {child: self.doc.get(path + (child,)).text
                for child in self.doc.children(path)}

    def test_release_caller_forward_input_and_reusable_contract(self):
        self.assertIn(
            "    with:\n"
            "      reuse_run_id: ${{ inputs.reuse_run_id }}\n",
            self.caller_jobs["qualify"])
        self.assertEqual(self.caller_top.count("      reuse_run_id:\n"), 1)
        self.assertNotIn("reuse_run_id", self.caller_jobs["publish"])
        self.assertIn(
            "    inputs:\n"
            "      reuse_run_id:\n", self.top)
        self.assertEqual(self.top.count("      reuse_run_id:\n"), 1)

    def test_build_and_cache_producers_skip_on_reuse(self):
        for job in ("build", "windows", "macos", "linux_build_payload"):
            gate = " ".join(self.scalar(job, "if").split())
            self.assertIn("inputs.reuse_run_id == ''", gate, job)
        for job in ("cache_restore_linux_x64", "cache_restore_windows_x64",
                    "cache_restore_macos_arm64", "cache_save_linux_x64",
                    "cache_save_windows_x64", "cache_save_macos_arm64"):
            gate = " ".join(self.scalar(job, "if").split())
            self.assertIn("inputs.reuse_run_id == ''", gate, job)
        contexts = base_contexts() | {
            "build": arm(
                run_id=RUN_ID, run_attempt="1", workflow_sha=WORKFLOW_SHA,
                artifact_id="11", archive_sha256="sha256:" + "a" * 64,
                receipt_artifact_id="12",
                receipt_artifact_digest="sha256:" + "b" * 64,
                inventory_sha256="sha256:" + "c" * 64, inventory_bytes="20",
                intcad_sha256="sha256:" + "d" * 64, intcad_bytes="21",
                intcad_cli_sha256="sha256:" + "e" * 64,
                intcad_cli_bytes="22", cache_handoff=""),
            "windows": arm(cache_handoff=""),
            "macos": arm(cache_handoff=""),
            "linux_build_payload": arm(verified="true"),
        }
        for job in ("build", "windows", "macos", "linux_build_payload"):
            with self.subTest(job=job):
                self.assertTrue(eval_job(
                    self.jobs, job, contexts, inputs_value=""))
                self.assertFalse(eval_job(
                    self.jobs, job, contexts, inputs_value="17"))

    def test_reuse_job_is_isolated_control_only_with_exact_outputs(self):
        job = "reuse_payloads"
        self.assertIn(job, set(rules.job_names(self.doc)))
        self.assertEqual(needs(self.jobs[job]),
                         ["admit", "release_admission", "linux_tar_policy"])
        self.assertEqual(self.scalar(job, "runs-on"), "ubuntu-22.04")
        self.assertIsNone(self.doc.get(("jobs", job, "environment")))
        for key in ("secrets", "uses", "container", "services", "strategy",
                    "continue-on-error", "concurrency"):
            self.assertIsNone(self.doc.get(("jobs", job, key)), key)
        self.assertEqual(set(self.mapping(job, "permissions")),
                         {"actions", "contents"})
        for scope in ("actions", "contents"):
            self.assertEqual(self.scalar(job, "permissions", scope), "read")
        self.assertEqual(set(self.mapping(job, "outputs")),
                         set(REUSE_OUTPUT_KEYS))
        self.assertNotIn("secrets.", self.jobs[job])
        self.assertNotIn("id-token:", self.jobs[job])
        self.assertEqual(self.jobs[job].count("${{ github.token }}"), 1)
        self.assertIn(
            "          INTCAD_PACKAGE_INPUTS_TOKEN: ${{ github.token }}\n",
            self.jobs[job])
        runs = [line.strip() for line in self.jobs[job].splitlines()
                if line.strip().startswith("run:")]
        self.assertEqual(runs, [
            "run: python3 -B control/.github/release-drafts/"
            "payload_reuse.py"])
        self.assertNotIn("packaging policy", self.jobs[job])
        self.assertIn("path: candidate", self.jobs[job])
        self.assertIn("persist-credentials: false", self.jobs[job])
        gate = " ".join(self.scalar(job, "if").split())
        contexts = base_contexts()
        self.assertTrue(evaluate(gate, github_context(), contexts,
                                 inputs={"reuse_run_id": "17"}))
        self.assertFalse(evaluate(gate, github_context(), contexts,
                                  inputs={"reuse_run_id": ""}))
        self.assertFalse(evaluate(
            gate, github_context(workflow_ref=BUILD_REF), contexts,
            inputs={"reuse_run_id": "17"}))
        self.assertFalse(evaluate(
            gate, github_context(run_attempt="2"), contexts,
            inputs={"reuse_run_id": "17"}))
        self.assertFalse(evaluate(
            gate, github_context(), contexts | {
                "release_admission": arm(
                    approved="false", run_id=RUN_ID, run_attempt="1",
                    workflow_sha=WORKFLOW_SHA, source_revision=SOURCE,
                    source_date_epoch="1797316305")},
            inputs={"reuse_run_id": "17"}))

    def test_every_referenced_reuse_output_is_declared(self):
        declared = set(self.mapping("reuse_payloads", "outputs"))
        referenced = set(re.findall(
            r"needs\.reuse_payloads\.outputs\.([a-z0-9_]+)", self.text))
        self.assertEqual(referenced, declared)
        env = self.mapping("reuse_payloads", "env")
        for key, value in env.items():
            self.assertNotIn("github.token", value)
            self.assertNotIn("secrets.", value)
            self.assertNotIn("vars.", value)
        self.assertEqual(env["INTCAD_REUSE_REQUESTED_RUN_ID"],
                         "${{ inputs.reuse_run_id }}")
        for key, name in package_inputs_workflow.ADMISSION_ENV.items():
            self.assertEqual(
                env[name],
                f"${{{{ needs.release_admission.outputs.{key} }}}}")

    def test_reuse_env_is_fixed_needs_outputs_on_load_jobs(self):
        for job in ("inputs_linux", "inputs_windows", "inputs_macos",
                    "payload_record", "flatpak_runtime_check",
                    "inputs_flatpak"):
            with self.subTest(job=job):
                env = self.mapping(job, "env")
                self.assertEqual(env["INTCAD_REUSE_RUN_ID"],
                                 "${{ needs.reuse_payloads.outputs.reuse_run_id }}")
                self.assertEqual(
                    env["INTCAD_REUSE_WORKFLOW_SHA"],
                    "${{ needs.reuse_payloads.outputs.reuse_workflow_sha }}")
                self.assertEqual(
                    env["INTCAD_REUSE_RECORD_ARTIFACT_ID"],
                    "${{ needs.reuse_payloads.outputs.record_artifact_id }}")
                self.assertEqual(
                    env["INTCAD_REUSE_RECORD_DIGEST"],
                    "${{ needs.reuse_payloads.outputs.record_digest }}")
                self.assertEqual(
                    env["INTCAD_REUSE_RECORD_SHA256"],
                    "${{ needs.reuse_payloads.outputs.record_sha256 }}")
                self.assertIn("reuse_payloads", needs(self.jobs[job]))

    def test_reuse_gate_paths_for_inputs_and_payload_record(self):
        values = reuse_outputs_values()
        contexts = base_contexts() | {
            "reuse_payloads": arm(result="success", **values),
            "build": arm(result="skipped", outputs=Outputs()),
            "windows": arm(result="skipped", outputs=Outputs()),
            "macos": arm(result="skipped", outputs=Outputs()),
            "linux_build_payload": arm(result="skipped", outputs=Outputs()),
            "agent_linux": arm(
                artifact_id="31", artifact_digest="sha256:" + "1" * 64,
                tree_sha256="sha256:" + "2" * 64,
                record_sha256="sha256:" + "3" * 64),
            "agent_windows": arm(
                artifact_id="32", artifact_digest="sha256:" + "1" * 64,
                tree_sha256="sha256:" + "2" * 64,
                record_sha256="sha256:" + "3" * 64),
            "agent_windows_smoke": arm(
                artifact_id="33", artifact_digest="sha256:" + "1" * 64,
                tree_sha256="sha256:" + "2" * 64,
                smoke_sha256="sha256:" + "4" * 64),
            "agent_macos": arm(
                artifact_id="34", artifact_digest="sha256:" + "1" * 64,
                tree_sha256="sha256:" + "2" * 64,
                record_sha256="sha256:" + "3" * 64),
            "agent_macos_smoke": arm(
                artifact_id="35", artifact_digest="sha256:" + "1" * 64,
                tree_sha256="sha256:" + "2" * 64,
                smoke_sha256="sha256:" + "4" * 64),
            "inputs_linux": arm(pins='{"x":1}'),
            "inputs_windows": arm(pins='{"x":1}'),
            "inputs_macos": arm(pins='{"x":1}'),
        }
        github = github_context()
        for job in ("inputs_linux", "inputs_windows", "inputs_macos",
                    "payload_record"):
            with self.subTest(reuse=job):
                self.assertIn("reuse_payloads", needs(self.jobs[job]))
                gate = " ".join(self.scalar(job, "if").split())
                self.assertTrue(evaluate(
                    gate, github, contexts, inputs={"reuse_run_id": "17"}))
        # With no reuse the fresh success path still evaluates the same gates.
        fresh = base_contexts() | {
            "build": arm(
                run_id=RUN_ID, run_attempt="1", workflow_sha=WORKFLOW_SHA,
                artifact_id="11", archive_sha256="sha256:" + "a" * 64,
                receipt_artifact_id="12",
                receipt_artifact_digest="sha256:" + "b" * 64,
                inventory_sha256="sha256:" + "c" * 64, inventory_bytes="20",
                intcad_sha256="sha256:" + "d" * 64, intcad_bytes="21",
                intcad_cli_sha256="sha256:" + "e" * 64,
                intcad_cli_bytes="22", cache_handoff=""),
            "linux_build_payload": arm(
                verified="true", artifact_id="11",
                archive_sha256="sha256:" + "a" * 64,
                inventory_sha256="sha256:" + "c" * 64,
                inventory_bytes="20", intcad_sha256="sha256:" + "d" * 64,
                intcad_cli_sha256="sha256:" + "e" * 64),
            "windows": arm(
                package_payload_id="51",
                package_payload_sha256="sha256:" + "4" * 64,
                package_binary_pins='{"intcad":{}}',
                receipt_artifact_id="52",
                receipt_artifact_digest="sha256:" + "5" * 64),
            "macos": arm(
                package_payload_id="53",
                package_payload_sha256="sha256:" + "6" * 64,
                package_binary_pins='{"intcad":{}}',
                receipt_artifact_id="54",
                receipt_artifact_digest="sha256:" + "7" * 64),
            "agent_linux": contexts["agent_linux"],
            "agent_windows": contexts["agent_windows"],
            "agent_windows_smoke": contexts["agent_windows_smoke"],
            "agent_macos": contexts["agent_macos"],
            "agent_macos_smoke": contexts["agent_macos_smoke"],
            "inputs_windows": arm(pins='{"x":1}'),
            "inputs_macos": arm(pins='{"x":1}'),
        }
        for job in ("inputs_linux", "inputs_windows", "inputs_macos"):
            gate = " ".join(self.scalar(job, "if").split())
            with self.subTest(fresh=job):
                self.assertTrue(evaluate(
                    gate, github, fresh, inputs={"reuse_run_id": ""}))

    def test_package_lane_gates_accept_reuse_and_fresh_paths(self):
        values = reuse_outputs_values()
        contexts = base_contexts() | {
            "reuse_payloads": arm(result="success", **values),
            "build": arm(result="skipped", outputs=Outputs()),
            "windows": arm(result="skipped", outputs=Outputs()),
            "macos": arm(result="skipped", outputs=Outputs()),
            "linux_build_payload": arm(result="skipped", outputs=Outputs()),
            "inputs_linux": arm(pins='{"x":1}'),
            "inputs_windows": arm(pins='{"x":1}'),
            "inputs_macos": arm(pins='{"x":1}'),
            "agent_linux": arm(
                artifact_id="31", artifact_digest="sha256:" + "1" * 64,
                tree_sha256="sha256:" + "2" * 64,
                record_sha256="sha256:" + "3" * 64),
            "agent_macos": arm(
                artifact_id="34", artifact_digest="sha256:" + "1" * 64,
                tree_sha256="sha256:" + "2" * 64,
                record_sha256="sha256:" + "3" * 64),
            "agent_macos_smoke": arm(
                artifact_id="35", artifact_digest="sha256:" + "1" * 64,
                tree_sha256="sha256:" + "2" * 64,
                smoke_sha256="sha256:" + "4" * 64),
            "flatpak_runtime_check": arm(
                artifact_id="41", artifact_digest="sha256:" + "4" * 64),
            "inputs_flatpak": arm(pins='{"x":1}'),
            "linux_tar_input": arm(
                verified="true", artifact_id="101",
                archive_sha256="sha256:" + "a" * 64, archive_bytes="100",
                tarball_name="intcad-0.1.4-linux-x86_64.tar.gz",
                tarball_sha256="sha256:" + "a" * 64, tarball_bytes="1024",
                handoff_sha256="sha256:" + "b" * 64, handoff_bytes="64",
                binding_sha256="sha256:" + "c" * 64,
                workflow_sha=WORKFLOW_SHA, run_id=RUN_ID,
                run_attempt="1"),
        }
        for job in ("flatpak_runtime_check", "inputs_flatpak",
                    "linux_tar_input", "linux_deb", "linux_rpm",
                    "linux_appimage", "windows_msi", "macos_dmg"):
            with self.subTest(job=job):
                self.assertIn("reuse_payloads", needs(self.jobs[job]))
                gate = " ".join(self.scalar(job, "if").split())
                self.assertTrue(evaluate(
                    gate, github_context(), contexts,
                    inputs={"reuse_run_id": "17"}), gate)
        for job in ("linux_arch", "linux_flatpak"):
            with self.subTest(job=job):
                self.assertNotIn("reuse_payloads", needs(self.jobs[job]))

    def test_workflow_rules_have_no_new_secret_or_environment(self):
        loaded = rules.load({NAME: self.text})
        self.assertEqual(rules.environment_jobs(loaded), set())
        reads = rules.secret_reads(loaded)
        self.assertEqual(reads, {
            (NAME, "release_admission"): {"secrets.PLATFORM_EVIDENCE_TOKEN"}})
        self.assertEqual(rules.cache_jobs(loaded), set())
        self.assertNotIn("environment:", self.text)
        self.assertNotIn("secrets[", self.text)
        self.assertEqual(self.text.count("id-token:"), 6)

    def test_skippable_path_jobs_need_status_and_selected_path_when_both_exist(self):
        for job in SELECTED_PAIR_JOBS:
            gate = gate_value(self.jobs, job)
            with self.subTest(job=job):
                self.assertIn("!cancelled()", gate)
                self.assertIn("needs.reuse_payloads.result == 'skipped'", gate)
        self.assertIn("needs.admit.result == 'success'",
                      gate_value(self.jobs, "macos_dmg"))

    def test_implicit_success_and_cancellation_for_fresh_and_reuse_paths(self):
        fresh = complete_contexts(fresh=True)
        reuse = complete_contexts(fresh=False)
        for job in SELECTED_PAIR_JOBS:
            with self.subTest(path="fresh", job=job):
                self.assertTrue(eval_job(
                    self.jobs, job, fresh, inputs_value=""))
            with self.subTest(path="reuse", job=job):
                self.assertTrue(eval_job(
                    self.jobs, job, reuse, inputs_value="17"))
            with self.subTest(path="cancelled-fresh", job=job):
                self.assertFalse(eval_job(
                    self.jobs, job, fresh, cancelled=True,
                    inputs_value=""))
            with self.subTest(path="cancelled-reuse", job=job):
                self.assertFalse(eval_job(
                    self.jobs, job, reuse, cancelled=True,
                    inputs_value="17"))
        for job in AUDIT_JOBS:
            with self.subTest(path="audit-fresh", job=job):
                self.assertTrue(eval_job(
                    self.jobs, job, fresh, inputs_value=""))
            with self.subTest(path="audit-reuse", job=job):
                self.assertTrue(eval_job(
                    self.jobs, job, reuse, inputs_value="17"))
            with self.subTest(path="audit-cancelled", job=job):
                self.assertFalse(eval_job(
                    self.jobs, job, fresh, cancelled=True,
                    inputs_value=""))

    def test_upstream_failure_skipped_and_dual_success_are_refused(self):
        fresh = complete_contexts(fresh=True)
        reuse = complete_contexts(fresh=False)
        for job, producers in SELECTED_PAIR_JOBS.items():
            for producer in producers:
                with self.subTest(path="fresh-producer-failure",
                                  job=job, producer=producer):
                    changed = dict(fresh)
                    original = fresh[producer].outputs
                    changed[producer] = job_outputs(
                        result="failure", **original.__dict__)
                    self.assertFalse(eval_job(
                        self.jobs, job, changed, inputs_value=""))
                with self.subTest(path="reuse-producer-not-skipped",
                                  job=job, producer=producer):
                    changed = dict(reuse)
                    changed[producer] = fresh[producer]
                    self.assertFalse(eval_job(
                        self.jobs, job, changed, inputs_value="17"))
                with self.subTest(path="fresh-reuse-not-skipped",
                                  job=job, producer=producer):
                    changed = dict(fresh)
                    changed["reuse_payloads"] = reuse["reuse_payloads"]
                    self.assertFalse(eval_job(
                        self.jobs, job, changed, inputs_value=""))
                with self.subTest(path="fresh-producer-skipped",
                                  job=job, producer=producer):
                    changed = dict(fresh)
                    changed[producer] = job_outputs(result="skipped")
                    self.assertFalse(eval_job(
                        self.jobs, job, changed, inputs_value=""))
            with self.subTest(path="reuse-failure", job=job):
                changed = dict(reuse)
                original = reuse["reuse_payloads"].outputs
                changed["reuse_payloads"] = job_outputs(
                    result="failure", **original.__dict__)
                self.assertFalse(eval_job(
                    self.jobs, job, changed, inputs_value="17"))
            with self.subTest(path="reuse-skipped", job=job):
                changed = dict(reuse)
                changed["reuse_payloads"] = job_outputs(result="skipped")
                self.assertFalse(eval_job(
                    self.jobs, job, changed, inputs_value="17"))
        # Audit consumers must be skipped when their direct upstream fails or
        # is unexpectedly skipped, and cancelled runs never execute them.
        for job, upstream in (
            ("linux_tar", "linux_tar_input"),
            ("linux_arch", "linux_tar_input"),
            ("linux_flatpak", "linux_tar_input"),
            ("release_stage", "linux_deb"),
        ):
            for result in ("failure", "skipped"):
                with self.subTest(audit=job, result=result):
                    changed = dict(fresh)
                    changed[upstream] = job_outputs(result=result)
                    self.assertFalse(eval_job(
                        self.jobs, job, changed, inputs_value=""))

    def test_policy_admits_only_the_optional_strict_reuse_input(self):
        control = "a" * 40
        env = {
            "GITHUB_EVENT_NAME": "workflow_call",
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_REPOSITORY": REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(REPOSITORY_ID),
            "GITHUB_ACTOR_ID": str(ACTOR_ID),
            "GITHUB_RUN_ID": "12345",
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_SHA": control,
            "GITHUB_WORKFLOW_SHA": control,
            "GITHUB_WORKFLOW_REF": CALLER_REF,
            "CONTROL_WORKFLOW_REF": desktop_build_policy.WORKFLOW_REF,
            "CONTROL_WORKFLOW_SHA": control,
        }
        event = {
            "inputs": {},
            "repository": {
                "id": int(REPOSITORY_ID), "full_name": REPOSITORY,
                "private": False, "default_branch": "main",
            },
            "sender": {"id": int(ACTOR_ID)},
        }
        policy = desktop_build_policy
        for value in ("", "1", "1234567890"):
            with self.subTest(value=value):
                result = policy.admit_run(
                    env, event | {"inputs": {"reuse_run_id": value}})
                self.assertEqual(result["run_id"], 12345)
        for inputs in (
            {"reuse_run_id": "0"}, {"reuse_run_id": "01"},
            {"reuse_run_id": " 1"}, {"reuse_run_id": "-1"},
            {"reuse_run_id": 123}, {"reuse_run_id": True},
            {"reuse_run_id": "1" * 21}, {"reuse_run_id": "12345"},
            {"reuse_run_id": "1", "source": SOURCE},
            {"source": SOURCE},
        ):
            with self.subTest(inputs=inputs), self.assertRaises(
                    policy.PolicyError):
                policy.admit_run(env, event | {"inputs": inputs})
        direct_env = {key: value for key, value in env.items()
                      if not key.startswith("CONTROL_")}
        direct_env["GITHUB_WORKFLOW_REF"] = policy.WORKFLOW_REF
        self.assertEqual(policy.admit_run(
            direct_env, event | {"inputs": {"reuse_run_id": ""}})["run_id"],
            12345)
        with self.assertRaises(policy.PolicyError):
            policy.admit_run(
                direct_env, event | {"inputs": {"reuse_run_id": "1"}})

    def test_reuse_document_builder_matches_runtime_schema(self):
        self.assertEqual(payload_reuse.ARTIFACT_NAME, "intcad-payload-record")
        self.assertEqual(payload_record_workflow.KIND,
                         "intcad-client-payload-record")
        self.assertEqual(payload_reuse.parse_reuse_run_id("17"), 17)
        self.assertEqual(
            payload_reuse.reader_allows_route(
                "repos/intgral-ai/intcad-client/actions/artifacts/1",
                run_ids=()), True)
        self.assertEqual(
            payload_reuse.reader_allows_route(
                "repos/intgral-ai/intcad-client/actions/runs/18",
                run_ids=(17,)), False)


if __name__ == "__main__":
    unittest.main()
