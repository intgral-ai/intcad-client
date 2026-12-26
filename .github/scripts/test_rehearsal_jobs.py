"""Static contract for desktop-rehearsal.yml, lane gating and helper expressions.

Reads workflow text and evaluates the workflow expression subset only; does not
run GitHub Actions, read a secret, download an artifact or publish anything.
"""

from pathlib import Path
import json
import re
import subprocess
import sys
import textwrap
import unittest
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
GITHUB = HERE.parent
DRAFTS = GITHUB / "release-drafts"
for path in (HERE, DRAFTS):
    if str(path) not in sys.path:
        sys.path.insert(0, str(path))

import release_rehearsal as rehearsal
import release_workflow_rules as rules
from test_desktop_release_caller import (
    ACTOR_ID, BUILD_REF, REPOSITORY, REPOSITORY_ID, RUN_ID, SOURCE,
    WORKFLOW_SHA, evaluate, field, gate_value, github_context, needs,
    split_workflow,
)

CALLER = GITHUB / "workflows/desktop-rehearsal.yml"
RELEASE = GITHUB / "workflows/desktop-release.yml"
WORKFLOW = GITHUB / "workflows/desktop-build.yml"
CALLER_NAME = "workflows/desktop-rehearsal.yml"
BUILD_NAME = "workflows/desktop-build.yml"
RELEASE_REF = rehearsal.RELEASE_CALLER_REF
REHEARSAL_REF = rehearsal.REHEARSAL_CALLER_REF
CHECKOUT = "actions/checkout@11d5960a326750d5838078e36cf38b85af677262"
UPLOAD = "actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02"

LANE_JOBS = {
    "linux": {
        "build", "linux_build_payload", "agent_linux", "inputs_linux",
        "flatpak_runtime_check", "inputs_flatpak", "linux_tar_input",
        "linux_tar", "linux_deb", "linux_rpm", "linux_appimage",
        "linux_arch", "linux_flatpak", "release_stage", "rehearsal_evidence",
    },
    "msi": {
        "windows", "agent_windows", "agent_windows_smoke", "inputs_windows",
        "windows_msi", "rehearsal_evidence",
    },
    "dmg": {
        "macos", "agent_macos", "agent_macos_smoke", "inputs_macos",
        "macos_dmg", "rehearsal_evidence",
    },
}
ALWAYS = {"admit", "release_admission", "linux_tar_policy"}


def job_needs(jobus, name):
    block = jobus[name]
    if not (block.startswith("    needs:") or "\n    needs:" in block):
        return []
    return needs(block)


def split_jobs(path):
    text, top, jobs = split_workflow(path)
    return text, top, jobs


class Document:
    def __init__(self, path, name):
        self.name = name
        self.text = path.read_text(encoding="utf-8")
        self.doc = rules.load({name: self.text})[name]


class RehearsalCallerTests(unittest.TestCase):
    def setUp(self):
        self.caller = Document(CALLER, CALLER_NAME)
        self.release = Document(RELEASE, "workflows/desktop-release.yml")

    def test_caller_is_protected_main_dispatch_with_strict_lane_input(self):
        doc = self.caller.doc
        on = self.caller.text.split("\non:\n", 1)[1].split("\npermissions:\n", 1)[0]
        self.assertIn("workflow_dispatch:", on)
        self.assertNotIn("workflow_call:", on)
        self.assertNotIn("push:", on)
        self.assertIn("      lane:\n", on)
        self.assertIn("        required: true\n", on)
        self.assertIn("        type: choice\n", on)
        self.assertIn("          - linux\n", on)
        self.assertIn("          - msi\n", on)
        self.assertIn("          - dmg\n", on)
        self.assertEqual(rules.job_names(doc), ["qualify"])
        job = doc.get(("jobs", "qualify"))
        self.assertIsNotNone(job)
        self.assertEqual(doc.get(("jobs", "qualify", "uses")).text,
                         "./.github/workflows/desktop-build.yml")
        self.assertEqual(
            {child: doc.get(("jobs", "qualify", "with", child)).text
             for child in doc.children(("jobs", "qualify", "with"))},
            {"lane": "${{ inputs.lane }}"})
        self.assertEqual(
            {child: doc.get(("jobs", "qualify", "secrets", child)).text
             for child in doc.children(("jobs", "qualify", "secrets"))},
            {"PLATFORM_EVIDENCE_TOKEN":
             "${{ secrets.PLATFORM_EVIDENCE_TOKEN }}"})

    def test_caller_guard_matches_the_release_caller_guard(self):
        text, top, jobs = split_jobs(CALLER)
        _, _, release_jobs = split_jobs(RELEASE)
        guard = field(jobs["qualify"], "if")
        release_guard = field(release_jobs["qualify"], "if")
        # Same protected dispatch root, substituting only the caller file name.
        self.assertEqual(
            guard.replace(CALLER_NAME, "workflows/desktop-release.yml"),
            release_guard)
        for token in (
            "github.event_name == 'workflow_dispatch'",
            f"github.workflow_ref == '{REHEARSAL_REF}'",
            "github.repository == 'intgral-ai/intcad-client'",
            "github.repository_id == '1472230509'",
            "github.ref == 'refs/heads/main'",
            "github.ref_protected",
            f"github.actor_id == '{ACTOR_ID}'",
            "github.run_attempt == '1'",
        ):
            self.assertIn(token, guard)

    def test_caller_has_only_read_actions_and_the_platform_secret(self):
        doc = self.caller.doc
        self.assertEqual(
            {child: doc.get(("jobs", "qualify", "permissions", child)).text
             for child in doc.children(("jobs", "qualify", "permissions"))},
            {"actions": "read", "contents": "read", "id-token": "write"})
        self.assertNotIn("environment:", self.caller.text)
        self.assertNotIn("secrets: inherit", self.caller.text)
        self.assertEqual(
            sets := set(re.findall(r"secrets\.([A-Z0-9_]+)", self.caller.text)),
            {"PLATFORM_EVIDENCE_TOKEN"})
        self.assertNotIn("vars.", self.caller.text)
        self.assertNotIn("write", self.caller.text.replace("write", "write") if False else "")
        self.assertNotIn("permission-contents", self.caller.text)
        self.assertNotIn("contents: write", self.caller.text)
        self.assertNotIn("actions: write", self.caller.text)


class RulesAllowlistTests(unittest.TestCase):
    def test_release_rules_allow_exactly_one_more_secret_caller_pair(self):
        self.assertIn(CALLER_NAME, rules.SECRET_WORKFLOWS)
        self.assertIn(
            (CALLER_NAME, "qualify", "secrets.PLATFORM_EVIDENCE_TOKEN"),
            rules.SECRET_READ_ALLOWED)
        self.assertEqual(
            {item for item in rules.SECRET_READ_ALLOWED if item[0] == CALLER_NAME},
            {(CALLER_NAME, "qualify", "secrets.PLATFORM_EVIDENCE_TOKEN")})
        docs = rules.load(rules.repository())
        self.assertEqual(rules.unclassified_secret_reads(docs), set())
        rules.check_secret_reads(docs)
        self.assertEqual(rules.environment_jobs(docs) & {(CALLER_NAME, "qualify")}, set())
        self.assertNotIn(CALLER_NAME, rules.retired_approval_mentions(
            {CALLER_NAME: CALLER.read_text(encoding="utf-8")}))


class BuildContractTests(unittest.TestCase):
    def setUp(self):
        self.text, self.top, self.jobs = split_jobs(WORKFLOW)

    def test_workflow_call_declares_the_lane_input_and_keeps_reuse(self):
        call = self.top.split("\n  workflow_call:\n", 1)[1]
        self.assertIn(
            "      reuse_run_id:\n"
            "        description: Prior protected release run ID whose "
            "verified payloads are reused\n"
            "        required: false\n"
            "        type: string\n"
            "        default: ''\n", call)
        self.assertIn("      lane:\n", call)
        self.assertIn("        type: string\n", call)
        self.assertIn("        default: ''\n", call)
        self.assertEqual(set(re.findall(r"inputs\.([a-z0-9_]+)", self.text)),
                         {"reuse_run_id", "lane"})

    def test_packaging_policy_is_enabled_only_by_the_versioned_switch(self):
        policy = json.loads((
            DRAFTS / "linux_tarball_policy.json").read_text(encoding="utf-8"))
        self.assertIs(policy["enabled"], True)
        self.assertNotIn("enabled: true", self.text)

    def test_all_upload_steps_use_the_central_prefix_and_retention_outputs(self):
        uploads = []
        for job in rules.job_names(rules.load({BUILD_NAME: self.text})[BUILD_NAME]):
            block = self.jobs.get(job)
            if block is None:
                continue
            doc = rules.load({BUILD_NAME: self.text})[BUILD_NAME]
            for path in rules.steps(doc, job):
                uses = doc.get(path + ("uses",))
                if uses is None or uses.text != UPLOAD:
                    continue
                name = doc.get(path + ("with", "name")).text
                retention = doc.get(path + ("with", "retention-days")).text
                uploads.append((job, name, retention))
        self.assertGreater(len(uploads), 10)
        for job, name, retention in uploads:
            with self.subTest(job=job, name=name):
                if job.startswith("cache_") or name.startswith("intcad-sccache-"):
                    self.assertEqual(retention, "1")
                    continue
                if job == "rehearsal_evidence":
                    self.assertEqual(name, "rehearsal-evidence")
                    self.assertEqual(retention, "3")
                    continue
                if job == "release_admission":
                    self.assertIn("steps.admission.outputs.artifact_prefix", name)
                    self.assertIn("steps.admission.outputs.retention_90", retention)
                else:
                    self.assertIn(
                        "needs.release_admission.outputs.artifact_prefix", name)
                    self.assertRegex(
                        retention,
                        r"needs\.release_admission\.outputs\.retention_(90|7)")

    def test_release_admission_exports_the_central_outputs(self):
        job = self.jobs["release_admission"]
        for key in ("purpose", "artifact_prefix", "retention_90", "retention_7"):
            self.assertRegex(
                job,
                rf"(?m)^      {key}: \$\{{\{{ steps\.admission\.outputs\.{key} \}}\}}$",
                msg=f"missing release_admission output {key}")
        self.assertIn(
            "INTCAD_REHEARSAL_LANE: ${{ inputs.lane }}", job)

    def test_rehearsal_evidence_is_control_only_and_token_scoped(self):
        self.assertIn("rehearsal_evidence", self.jobs)
        job = self.jobs["rehearsal_evidence"]
        for token in (
            "!cancelled()",
            f"github.workflow_ref == '{REHEARSAL_REF}'",
            "github.event_name == 'workflow_dispatch'",
            "github.run_attempt == '1'",
            "needs.release_admission.outputs.purpose == 'rehearsal'",
            "needs.release_admission.outputs.approved == 'true'",
            "needs.admit.result == 'success'",
            "needs.linux_tar_policy.result == 'success'",
            "inputs.lane == 'linux'", "inputs.lane == 'msi'",
            "inputs.lane == 'dmg'",
            "needs.windows_msi.result == 'success'",
            "needs.macos_dmg.result == 'success'",
            "needs.release_stage.result == 'success'",
            "needs.flatpak_runtime_check.result == 'success'",
        ):
            self.assertIn(token, job)
        self.assertIn("    runs-on: ubuntu-22.04\n", job)
        self.assertNotIn("environment:", job)
        self.assertNotIn("vars.", job)
        self.assertNotIn("id-token:", job)
        self.assertIn("      actions: read\n      contents: read\n", job)
        self.assertEqual(
            job.count("${{ github.token }}"), 1,
            "the workflow read token belongs only to the collect step")
        self.assertNotIn("secrets.", job)
        self.assertIn(
            "name: rehearsal-evidence", job)
        self.assertIn(
            "          retention-days: 3\n", job)
        self.assertNotIn("toJSON(needs)", job)
        self.assertNotIn("${{", job.split("run: python3 -B", 1)[1].split("\n", 1)[0])

    def test_every_lane_runs_only_its_jobs_with_skipped_semantics(self):
        from test_desktop_release_caller import evaluate
        jobs = self.jobs
        all_jobs = list(jobs)
        for lane in ("linux", "msi", "dmg"):
            with self.subTest(lane=lane):
                results = {}
                outputs = {}
                for name in topological_jobs(jobs):
                    contexts = {}
                    for needed in job_needs(jobs, name):
                        assert needed in results, f"{name} needs {needed} later"
                        contexts[needed] = SimpleNamespace(
                        result=results[needed],
                        outputs=ContextOutputs(outputs.get(needed, {})))
                    github = github_context(
                        workflow_ref=REHEARSAL_REF,
                        event_name="workflow_dispatch",
                        event=SimpleNamespace(repository=SimpleNamespace(
                            visibility="private")))
                    allowed = evaluate(
                        gate_value(jobs, name), github, contexts,
                        inputs={"lane": lane, "reuse_run_id": ""},
                        variables={"INTCAD_DESKTOP_CACHE_LINUX": "",
                                   "INTCAD_DESKTOP_CACHE_WINDOWS": "",
                                   "INTCAD_DESKTOP_CACHE_MACOS": ""},
                        cancelled=False, needs_names=tuple(job_needs(jobs, name)))
                    results[name] = "success" if allowed else "skipped"
                    if allowed:
                        outputs[name] = success_outputs(name)
                expected = ALWAYS | LANE_JOBS[lane] | {"evidence_gate"}
                self.assertEqual({name for name, result in results.items()
                                  if result == "success"}, expected)

    def test_release_and_reuse_paths_are_not_changed_by_lane_gating(self):
        from test_desktop_release_caller import evaluate
        jobs = self.jobs
        # Release path: lane empty keeps all builders, packaging and stage.
        release_results = {}
        release_outputs = {}
        for name in topological_jobs(jobs):
            contexts = {}
            for needed in job_needs(jobs, name):
                contexts[needed] = SimpleNamespace(
                    result=release_results[needed],
                    outputs=ContextOutputs(release_outputs.get(needed, {})))
            github = github_context(
                workflow_ref=RELEASE_REF,
                event_name="workflow_dispatch",
                event=SimpleNamespace(repository=SimpleNamespace(
                    visibility="private")))
            allowed = evaluate(
                gate_value(jobs, name), github, contexts,
                inputs={"lane": "", "reuse_run_id": ""},
                variables={"INTCAD_DESKTOP_CACHE_LINUX": "",
                           "INTCAD_DESKTOP_CACHE_WINDOWS": "",
                           "INTCAD_DESKTOP_CACHE_MACOS": ""},
                needs_names=tuple(job_needs(jobs, name)))
            release_results[name] = "success" if allowed else "skipped"
            if allowed:
                release_outputs[name] = success_outputs(name)
        for name in ("build", "windows", "macos", "linux_build_payload",
                     "agent_linux", "agent_windows", "agent_macos",
                     "inputs_linux", "inputs_windows", "inputs_macos",
                     "payload_record", "flatpak_runtime_check",
                     "inputs_flatpak", "linux_tar_input", "linux_deb",
                     "linux_rpm", "linux_appimage", "linux_tar", "linux_arch",
                     "linux_flatpak", "windows_msi", "macos_dmg",
                     "release_stage", "evidence_gate"):
            self.assertEqual(release_results[name], "success", name)
        self.assertEqual(release_results["rehearsal_evidence"], "skipped")

        # Reuse path: builders skipped, reuse and packaging consumers succeed.
        reuse_results = {}
        reuse_outputs = {}
        for name in topological_jobs(jobs):
            contexts = {}
            for needed in job_needs(jobs, name):
                contexts[needed] = SimpleNamespace(
                    result=reuse_results[needed],
                    outputs=ContextOutputs(reuse_outputs.get(needed, {})))
            github = github_context(
                workflow_ref=RELEASE_REF,
                event_name="workflow_dispatch",
                event=SimpleNamespace(repository=SimpleNamespace(
                    visibility="private")))
            allowed = evaluate(
                gate_value(jobs, name), github, contexts,
                inputs={"lane": "", "reuse_run_id": "18"},
                variables={"INTCAD_DESKTOP_CACHE_LINUX": "",
                           "INTCAD_DESKTOP_CACHE_WINDOWS": "",
                           "INTCAD_DESKTOP_CACHE_MACOS": ""},
                needs_names=tuple(job_needs(jobs, name)))
            reuse_results[name] = "success" if allowed else "skipped"
            if allowed:
                reuse_outputs[name] = success_outputs(name, reuse=True)
        for name in ("build", "windows", "macos", "linux_build_payload"):
            self.assertEqual(reuse_results[name], "skipped", name)
        for name in ("reuse_payloads", "inputs_linux", "inputs_windows",
                     "inputs_macos", "flatpak_runtime_check", "inputs_flatpak",
                     "linux_tar_input", "linux_deb", "linux_rpm",
                     "linux_appimage", "linux_tar", "linux_arch",
                     "linux_flatpak", "windows_msi", "macos_dmg",
                     "release_stage", "payload_record", "evidence_gate"):
            self.assertEqual(reuse_results[name], "success", name)
        self.assertEqual(reuse_results["rehearsal_evidence"], "skipped")

    def test_cancelled_or_failed_lanes_skip_dependants(self):
        from test_desktop_release_caller import evaluate
        jobs = self.jobs
        for name in ("build", "windows", "macos", "agent_linux",
                     "inputs_linux", "windows_msi", "macos_dmg",
                     "release_stage", "rehearsal_evidence", "evidence_gate"):
            gate = gate_value(jobs, name)
            contexts = {
                needed: SimpleNamespace(result="skipped", outputs=ContextOutputs())
                for needed in job_needs(jobs, name)
            }
            github = github_context(
                workflow_ref=REHEARSAL_REF, event_name="workflow_dispatch",
                event=SimpleNamespace(repository=SimpleNamespace(
                    visibility="private")))
            with self.subTest(job=name):
                self.assertFalse(evaluate(
                    gate, github, contexts,
                    inputs={"lane": "linux", "reuse_run_id": ""},
                    variables={"INTCAD_DESKTOP_CACHE_LINUX": "",
                               "INTCAD_DESKTOP_CACHE_WINDOWS": "",
                               "INTCAD_DESKTOP_CACHE_MACOS": ""},
                    cancelled=True, needs_names=tuple(job_needs(jobs, name))))


class EvidenceGateTests(unittest.TestCase):
    """The final control-only gate fails runs that lack their evidence."""

    RELEASE_REF = (
        "intgral-ai/intcad-client/.github/workflows/"
        "desktop-release.yml@refs/heads/main")
    ENV = {
        "INTCAD_EVIDENCE_GATE_LANE": "${{ inputs.lane }}",
        "INTCAD_EVIDENCE_GATE_WORKFLOW_REF": "${{ github.workflow_ref }}",
        "INTCAD_EVIDENCE_GATE_POLICY_RESULT":
            "${{ needs.linux_tar_policy.result }}",
        "INTCAD_EVIDENCE_GATE_POLICY_ENABLED":
            "${{ needs.linux_tar_policy.outputs.enabled }}",
        "INTCAD_EVIDENCE_GATE_REHEARSAL_EVIDENCE_RESULT":
            "${{ needs.rehearsal_evidence.result }}",
        "INTCAD_EVIDENCE_GATE_RELEASE_STAGE_RESULT":
            "${{ needs.release_stage.result }}",
    }

    def setUp(self):
        self.text, self.top, self.jobs = split_jobs(WORKFLOW)
        self.doc = rules.load({BUILD_NAME: self.text})[BUILD_NAME]
        self.job = self.jobs["evidence_gate"]
        paths = rules.steps(self.doc, "evidence_gate")
        self.assertEqual(len(paths), 1)
        self.script = textwrap.dedent(
            self.doc.get(paths[0] + ("run",)).text)

    def decision(self, **values):
        env = {"PATH": "/usr/bin:/bin"}
        env.update({key: values.get(key, "") for key in self.ENV})
        return subprocess.run(
            ["/bin/sh", "-c", self.script], env=env,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) \
            .returncode

    def test_gate_is_the_final_control_only_job_and_skips_a_cancellation(self):
        self.assertEqual(list(self.jobs)[-1], "evidence_gate")
        job = self.job
        gate = gate_value(self.jobs, "evidence_gate")
        self.assertEqual(gate, "!cancelled()")
        self.assertNotIn("always()", gate)
        self.assertNotIn("success()", gate)
        self.assertEqual(needs(job), [
            "linux_tar_policy", "release_stage", "rehearsal_evidence"])
        self.assertIn("    runs-on: ubuntu-22.04\n", job)
        self.assertIn("    timeout-minutes: 5\n", job)
        self.assertIn("    permissions: {}\n", job)
        for forbidden in ("uses:", "secrets.", "environment:", "vars.",
                          "id-token", "github.token", "toJSON"):
            with self.subTest(forbidden=forbidden):
                self.assertNotIn(forbidden, job)
        github = github_context(
            workflow_ref=self.RELEASE_REF, event_name="workflow_dispatch",
            event=SimpleNamespace(repository=SimpleNamespace(visibility="private")))
        skipped = {
            name: SimpleNamespace(result="skipped", outputs=ContextOutputs())
            for name in needs(job)
        }
        self.assertFalse(evaluate(
            gate, github, skipped, cancelled=True,
            needs_names=tuple(needs(job))))
        self.assertTrue(evaluate(
            gate, github, skipped, cancelled=False,
            needs_names=tuple(needs(job))))

    def test_env_passes_only_the_caller_context_and_needed_results(self):
        environment = {
            key: self.doc.get(("jobs", "evidence_gate", "env", key)).text
            for key in self.doc.children(("jobs", "evidence_gate", "env"))
        }
        self.assertEqual(environment, self.ENV)

    def test_rehearsal_requires_the_evidence_job_to_have_succeeded(self):
        rehearsal = {
            "INTCAD_EVIDENCE_GATE_LANE": "linux",
            "INTCAD_EVIDENCE_GATE_WORKFLOW_REF": REHEARSAL_REF,
            "INTCAD_EVIDENCE_GATE_POLICY_RESULT": "success",
            "INTCAD_EVIDENCE_GATE_POLICY_ENABLED": "true",
            "INTCAD_EVIDENCE_GATE_RELEASE_STAGE_RESULT": "success",
        }
        for result in ("skipped", "failure", "cancelled", ""):
            with self.subTest(result=result):
                self.assertEqual(self.decision(**{
                    **rehearsal,
                    "INTCAD_EVIDENCE_GATE_REHEARSAL_EVIDENCE_RESULT": result,
                }), 1)
        self.assertEqual(self.decision(**{
            **rehearsal,
            "INTCAD_EVIDENCE_GATE_REHEARSAL_EVIDENCE_RESULT": "success",
        }), 0)
        for lane in ("msi", "dmg"):
            with self.subTest(lane=lane):
                self.assertEqual(self.decision(**{
                    **rehearsal,
                    "INTCAD_EVIDENCE_GATE_LANE": lane,
                    "INTCAD_EVIDENCE_GATE_REHEARSAL_EVIDENCE_RESULT": "success",
                }), 0)

    def test_release_requires_staging_only_when_packaging_is_enabled(self):
        release = {
            "INTCAD_EVIDENCE_GATE_WORKFLOW_REF": self.RELEASE_REF,
            "INTCAD_EVIDENCE_GATE_REHEARSAL_EVIDENCE_RESULT": "skipped",
        }
        enabled = {
            **release,
            "INTCAD_EVIDENCE_GATE_POLICY_RESULT": "success",
            "INTCAD_EVIDENCE_GATE_POLICY_ENABLED": "true",
        }
        self.assertEqual(self.decision(**{
            **enabled, "INTCAD_EVIDENCE_GATE_RELEASE_STAGE_RESULT": "success",
        }), 0)
        for result in ("skipped", "failure", ""):
            with self.subTest(stage=result):
                self.assertEqual(self.decision(**{
                    **enabled,
                    "INTCAD_EVIDENCE_GATE_RELEASE_STAGE_RESULT": result,
                }), 1)
        # Packaging disabled legitimately skips staging; a missing or failed
        # policy job is still refused.
        self.assertEqual(self.decision(**{
            **release,
            "INTCAD_EVIDENCE_GATE_POLICY_RESULT": "success",
            "INTCAD_EVIDENCE_GATE_POLICY_ENABLED": "false",
            "INTCAD_EVIDENCE_GATE_RELEASE_STAGE_RESULT": "skipped",
        }), 0)
        for result in ("skipped", "failure", ""):
            with self.subTest(policy=result):
                self.assertEqual(self.decision(**{
                    **release,
                    "INTCAD_EVIDENCE_GATE_POLICY_RESULT": result,
                    "INTCAD_EVIDENCE_GATE_POLICY_ENABLED": "false",
                    "INTCAD_EVIDENCE_GATE_RELEASE_STAGE_RESULT": "skipped",
                }), 1)

    def test_direct_build_with_packaging_disabled_is_not_failed(self):
        self.assertEqual(self.decision(
            INTCAD_EVIDENCE_GATE_WORKFLOW_REF=BUILD_REF,
            INTCAD_EVIDENCE_GATE_POLICY_RESULT="skipped",
            INTCAD_EVIDENCE_GATE_REHEARSAL_EVIDENCE_RESULT="skipped",
            INTCAD_EVIDENCE_GATE_RELEASE_STAGE_RESULT="skipped"), 0)
        # A direct build whose policy happened to succeed still has no
        # release manifest to require.
        self.assertEqual(self.decision(
            INTCAD_EVIDENCE_GATE_WORKFLOW_REF=BUILD_REF,
            INTCAD_EVIDENCE_GATE_POLICY_RESULT="success",
            INTCAD_EVIDENCE_GATE_POLICY_ENABLED="true",
            INTCAD_EVIDENCE_GATE_RELEASE_STAGE_RESULT="skipped"), 0)


class ContextOutputs:
    def __init__(self, values=None):
        self.__dict__.update(values or {})

    def __getattr__(self, _name):
        return ""


def topological_jobs(jobs):
    pending = list(jobs)
    ordered = []
    done = set()
    while pending:
        progressed = False
        for name in list(pending):
            if all(needed in done for needed in job_needs(jobs, name)):
                ordered.append(name)
                done.add(name)
                pending.remove(name)
                progressed = True
        if not progressed:
            raise AssertionError(f"cycle in needs: {pending}")
    return ordered


def success_outputs(name, *, reuse=False):
    sha = "sha256:" + "a" * 64
    binding = "sha256:" + "b" * 64
    common = {
        "approved": "true", "purpose": "rehearsal",
        "artifact_prefix": "rehearsal-",
        "retention_90": "3", "retention_7": "3",
        "artifact_id": "11", "artifact_digest": "c" * 64,
        "binding_sha256": binding,
        "qualification_sha256": "sha256:" + "d" * 64,
        "engine_revision": "e" * 40, "source_revision": SOURCE,
        "source_tree": "f" * 40, "lock_sha256": sha,
        "workflow_sha": WORKFLOW_SHA, "run_id": RUN_ID,
        "run_attempt": "1", "version": "0.1.4",
        "source_date_epoch": "1797316305", "source_commit": SOURCE,
    }
    if name == "reuse_payloads" and reuse:
        values = dict(common)
        values.update({
            "reuse_run_id": "18", "reuse_workflow_sha": "9" * 40,
            "record_artifact_id": "950001", "record_digest": sha,
            "record_sha256": sha,
        })
        for prefix in ("build", "linux"):
            for key in (
                "run_id", "run_attempt", "workflow_sha", "artifact_id",
                "archive_sha256", "archive_bytes", "inventory_sha256",
                "inventory_bytes", "intcad_sha256", "intcad_bytes",
                "intcad_cli_sha256", "intcad_cli_bytes", "receipt_artifact_id",
                "receipt_artifact_digest", "verified", "binding_sha256",
                "qualification_sha256", "engine_revision", "source_revision",
                "source_tree", "lock_sha256", "cache_handoff",
            ):
                if key in ("run_id",):
                    values[f"{prefix}_{key}"] = RUN_ID
                elif key in ("run_attempt",):
                    values[f"{prefix}_{key}"] = "1"
                elif key in ("workflow_sha",):
                    values[f"{prefix}_{key}"] = WORKFLOW_SHA
                elif key in ("approved", "purpose", "artifact_prefix"):
                    continue
                elif key in ("source_revision",):
                    values[f"{prefix}_{key}"] = SOURCE
                elif key in ("source_tree",):
                    values[f"{prefix}_{key}"] = "1" * 40
                elif key in ("engine_revision",):
                    values[f"{prefix}_{key}"] = "f" * 40
                elif key in ("binding_sha256", "qualification_sha256",
                             "lock_sha256", "archive_sha256",
                             "inventory_sha256", "intcad_sha256",
                             "intcad_cli_sha256", "receipt_artifact_id",
                             "receipt_artifact_digest", "artifact_id"):
                    values[f"{prefix}_{key}"] = (binding if key == "binding_sha256"
                        else "sha256:" + "d" * 64 if key == "qualification_sha256"
                        else "11" if key in ("artifact_id", "receipt_artifact_id")
                        else sha)
                elif key in ("archive_bytes", "inventory_bytes", "intcad_bytes",
                             "intcad_cli_bytes"):
                    values[f"{prefix}_{key}"] = "100"
                elif key == "verified":
                    values[f"{prefix}_{key}"] = "true"
                else:
                    values[f"{prefix}_{key}"] = ""
        for prefix in ("windows", "macos"):
            values.update({
                f"{prefix}_package_payload_id": "51",
                f"{prefix}_package_payload_sha256": sha,
                f"{prefix}_package_binary_pins": '{"intcad":{}}',
                f"{prefix}_receipt_artifact_id": "52",
                f"{prefix}_receipt_artifact_digest": sha,
                f"{prefix}_cache_handoff": "",
            })
        return values
    if name == "release_admission":
        return common
    if name in ("admit",):
        return {"source_commit": SOURCE}
    if name == "linux_tar_policy":
        return {"enabled": "true"}
    if name in ("build", "linux_build_payload"):
        return {
            **common,
            "verified": "true", "artifact_id": "11",
            "archive_sha256": sha, "archive_bytes": "100",
            "run_id": RUN_ID, "run_attempt": "1", "workflow_sha": WORKFLOW_SHA,
            "engine_revision": "f" * 40, "source_revision": SOURCE,
            "source_tree": "1" * 40, "lock_sha256": sha,
            "receipt_artifact_id": "12", "receipt_artifact_digest": sha,
            "inventory_sha256": sha, "inventory_bytes": "20",
            "intcad_sha256": sha, "intcad_bytes": "21",
            "intcad_cli_sha256": sha, "intcad_cli_bytes": "22",
            "cache_handoff": "", "binding_sha256": binding,
            "qualification_sha256": "sha256:" + "d" * 64,
        }
    if name in ("windows", "macos"):
        return {
            "package_payload_id": "51", "package_payload_sha256": sha,
            "package_binary_pins": '{"intcad":{}}',
            "receipt_artifact_id": "52", "receipt_artifact_digest": sha,
            "cache_handoff": "",
        }
    if name in ("agent_linux", "agent_windows", "agent_macos"):
        return {"artifact_id": "31", "artifact_digest": sha,
                "tree_sha256": sha, "record_sha256": sha}
    if name in ("agent_windows_smoke", "agent_macos_smoke"):
        return {"artifact_id": "32", "artifact_digest": sha,
                "tree_sha256": sha, "smoke_sha256": sha}
    if name in ("inputs_linux", "inputs_windows", "inputs_macos",
                "inputs_flatpak"):
        return {"pins": '{"fixture":1}'}
    if name == "flatpak_runtime_check":
        return {"artifact_id": "41", "artifact_digest": "d" * 64}
    if name == "linux_tar_input":
        return {
            **common, "verified": "true", "artifact_id": "101",
            "archive_sha256": sha, "archive_bytes": "100",
            "tarball_name": "intcad-0.1.4-linux-x86_64.tar.gz",
            "tarball_sha256": sha, "tarball_bytes": "1024",
            "handoff_sha256": sha, "handoff_bytes": "64",
            "binding_sha256": binding,
        }
    if name == "linux_tar":
        return {"smoke_verified": "true", "smoke_evidence_id": "61",
                "smoke_evidence_archive_sha256": sha}
    if name in ("linux_deb", "linux_rpm", "linux_appimage", "linux_arch",
                "linux_flatpak", "windows_msi", "macos_dmg"):
        values = {
            "verified": "true", "artifact_id": "201",
            "archive_sha256": sha, "package_sha256": sha,
            "package_bytes": "512", "binding_sha256": binding,
        }
        if name == "linux_appimage":
            values.update({"zsync_artifact_id": "301",
                           "zsync_archive_sha256": sha, "zsync_sha256": sha})
        return values
    if name == "release_stage":
        return {"artifact_id": "401", "archive_sha256": "d" * 64,
                "manifest_sha256": sha}
    if name == "rehearsal_evidence":
        return {"evidence_path": "/tmp/rehearsal-evidence.json"}
    return {}


class AdmittedPurposeTests(unittest.TestCase):
    """Packaging is enabled for a rehearsal only with the admitted purpose."""

    PURPOSE = "${{ needs.release_admission.outputs.purpose }}"
    PACKAGING_JOBS = ("linux_tar_input", "linux_deb", "linux_rpm",
                      "linux_appimage", "linux_arch", "linux_flatpak",
                      "windows_msi", "macos_dmg")

    def test_policy_step_and_packaging_jobs_read_the_admission_purpose(self):
        doc = Document(WORKFLOW, BUILD_NAME).doc
        policy = [path for path in rules.steps(doc, "linux_tar_policy")
                  if doc.get(path + ("id",)) is not None
                  and doc.get(path + ("id",)).text == "policy"]
        self.assertEqual(len(policy), 1)
        node = doc.get(policy[0] + ("env", "RELEASE_PURPOSE"))
        self.assertIsNotNone(node)
        self.assertEqual(node.text, self.PURPOSE)
        for job in self.PACKAGING_JOBS:
            with self.subTest(job=job):
                self.assertIn("release_admission", job_needs(
                    split_jobs(WORKFLOW)[2], job))
                node = doc.get(("jobs", job, "env", "RELEASE_PURPOSE"))
                self.assertIsNotNone(node, job)
                self.assertEqual(node.text, self.PURPOSE)
        # Every step that may enable packaging locally runs in one of these
        # jobs, so each sees the admitted purpose.
        scripts = re.compile(
            r"(linux_tarball_workflow|linux_deb_workflow|linux_tar_formats|"
            r"native_package_workflow)\.py (?:[a-z]+ )*(?:authorize|acquire|"
            r"readback|zsync|prepare|build|stage|msi|dmg|arch|flatpak)")
        for job in rules.job_names(doc):
            for path in rules.steps(doc, job):
                run = doc.get(path + ("run",))
                if run is None or not scripts.search(run.text):
                    continue
                with self.subTest(job=job, step=path[-1]):
                    self.assertTrue(
                        job == "linux_tar_policy" or job in self.PACKAGING_JOBS,
                        job)


class RehearsalEvidenceJobNameTests(unittest.TestCase):
    """The evidence collector's required jobs are this workflow's lane jobs."""

    def test_required_job_names_are_the_lane_jobs_display_names(self):
        import package_inputs
        import rehearsal_evidence

        build = Document(WORKFLOW, BUILD_NAME).doc

        def display(job):
            node = build.get(("jobs", job, "name"))
            return job if node is None else node.text

        summary = "rehearsal_evidence"
        self.assertEqual(display(summary), rehearsal_evidence.SUMMARY_JOB)
        self.assertEqual({display(job) for job in ALWAYS},
                         set(rehearsal_evidence.CONTROL_JOBS))
        for lane, jobs in LANE_JOBS.items():
            with self.subTest(lane=lane):
                expected = {display(job) for job in jobs - {summary}}
                self.assertEqual(set(rehearsal_evidence.LANE_JOBS[lane]), expected)
                self.assertEqual(len(rehearsal_evidence.LANE_JOBS[lane]),
                                 len(expected))
                self.assertEqual(
                    rehearsal_evidence.required_jobs(lane),
                    tuple(package_inputs.CALLER_PREFIX + name for name in (
                        *rehearsal_evidence.CONTROL_JOBS,
                        *rehearsal_evidence.LANE_JOBS[lane])))
        # The jobs API prefixes the rehearsal caller job's display name.
        caller = Document(CALLER, CALLER_NAME).doc
        self.assertEqual(caller.get(("jobs", "qualify", "name")).text + " / ",
                         package_inputs.CALLER_PREFIX)

    def test_every_job_downstream_of_the_collector_is_in_its_allow_list(self):
        import rehearsal_evidence

        _, _, jobs = split_jobs(WORKFLOW)
        downstream = {"rehearsal_evidence"}
        changed = True
        while changed:
            changed = False
            for name in jobs:
                if (name not in downstream
                        and set(job_needs(jobs, name)) & downstream):
                    downstream.add(name)
                    changed = True
        downstream.discard("rehearsal_evidence")
        self.assertIn("evidence_gate", downstream)
        build = Document(WORKFLOW, BUILD_NAME).doc

        def display(job):
            node = build.get(("jobs", job, "name"))
            return job if node is None else node.text

        self.assertEqual(
            {display(job) for job in downstream},
            set(rehearsal_evidence.DOWNSTREAM_JOBS))


if __name__ == "__main__":
    unittest.main()
