"""Static contract for publication preflight and the reusable publisher.

These checks read workflow text only. They do not run GitHub Actions, read a
secret, download an artifact, sign or publish a release.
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
    ACTOR_ID, CALLER_REF, REPOSITORY, REPOSITORY_ID, RUN_ID, SOURCE,
    WORKFLOW_SHA, evaluate, github_context, split_workflow,
)

GITHUB = HERE.parent
CALLER = GITHUB / "workflows/desktop-release.yml"
PUBLISH = GITHUB / "workflows/release-publish.yml"
BUILD = GITHUB / "workflows/desktop-build.yml"
VERIFY = GITHUB / "workflows/verify-release-secrets.yml"
PUBLISH_NAME = "workflows/release-publish.yml"
CALLER_NAME = "workflows/desktop-release.yml"
VERIFY_NAME = "workflows/verify-release-secrets.yml"
CHECKOUT = "actions/checkout@11d5960a326750d5838078e36cf38b85af677262"
APP_TOKEN = (
    "actions/create-github-app-token@"
    "f418cff399f7aef4c2f0ad47e25ca7a6abbdd6fc")
UPLOAD = "actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02"
PINNED = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}")
SCRIPT = "control/.github/release-drafts/release_publish.py"


class Document:
    def __init__(self, path, name):
        self.name = name
        self.text = Path(path).read_text(encoding="utf-8")
        self.doc = rules.load({name: self.text})[name]

    def scalar(self, *path):
        node = self.doc.get(path)
        if node is None or node.kind not in ("scalar", "block"):
            raise AssertionError(f"missing scalar {path}")
        return " ".join(node.text.split())

    def mapping(self, *path):
        return {child: self.doc.get(tuple(path) + (child,)).text
                for child in self.doc.children(tuple(path))}

    def steps(self, job):
        result = []
        for path in rules.steps(self.doc, job):
            result.append({
                key: self.doc.get(path + (key,))
                for key in self.doc.children(path)
            })
        return result

    def step_env(self, step):
        if step.get("env") is None:
            return {}
        return {key: self.doc.get(step["env"].path + (key,)).text
                for key in self.doc.children(step["env"].path)}

    def step_with(self, step):
        if step.get("with") is None:
            return {}
        return {key: self.doc.get(step["with"].path + (key,)).text
                for key in self.doc.children(step["with"].path)}

    def gate(self, job):
        return " ".join(self.scalar("jobs", job, "if").split())


class PreflightJobTests(unittest.TestCase):
    def setUp(self):
        self.caller = Document(CALLER, CALLER_NAME)
        self.job = "publish_preflight"

    def test_preflight_is_at_release_root_before_qualify(self):
        text = self.caller.text
        self.assertLess(text.index("  publish_preflight:\n"),
                        text.index("  qualify:\n"))
        self.assertIsNone(self.caller.doc.get(("jobs", self.job, "needs")))
        self.assertEqual(self.caller.doc.get(
            ("jobs", "qualify", "needs")).text, "publish_preflight")
        self.assertEqual(self.caller.scalar("jobs", self.job, "runs-on"),
                         "ubuntu-22.04")
        self.assertEqual(self.caller.mapping("jobs", self.job, "permissions"), {
            "actions": "read", "contents": "read"})
        self.assertEqual(self.caller.mapping("jobs", self.job, "env"), {
            "INTCAD_RELEASE_PUBLISH_CONTROL":
                "${{ github.workspace }}/control"})
        for key in ("environment", "secrets", "uses", "container", "services",
                    "strategy", "continue-on-error", "concurrency"):
            self.assertIsNone(
                self.caller.doc.get(("jobs", self.job, key)), key)
        self.assertEqual(rules.environment_jobs({CALLER_NAME: self.caller.doc}),
                         set())
        self.assertEqual(
            rules.cache_jobs({CALLER_NAME: self.caller.doc}), set())

    def test_preflight_gate_checks_the_protected_manual_root(self):
        gate = self.caller.gate(self.job)
        for token in (
            "github.event_name == 'workflow_dispatch'",
            CALLER_REF,
            "github.repository == 'intgral-ai/intcad-client'",
            "github.repository_id == '1472230509'",
            "github.ref == 'refs/heads/main'",
            "github.ref_protected",
            f"github.actor_id == '{ACTOR_ID}'",
            "github.run_attempt == '1'",
        ):
            self.assertIn(token, gate)
        self.assertTrue(evaluate(gate, github_context()))
        for field, value in {
            "event_name": "push",
            "workflow_ref": "intgral-ai/intcad-client/.github/workflows/desktop-build.yml@refs/heads/main",
            "repository": "fork/intcad-client",
            "repository_id": "42",
            "ref": "refs/heads/other",
            "ref_protected": False,
            "actor_id": "99",
            "run_attempt": "2",
        }.items():
            with self.subTest(field=field):
                self.assertFalse(evaluate(gate, github_context(**{field: value})))

    def test_preflight_uses_github_token_and_never_the_app_key(self):
        steps = self.caller.steps(self.job)
        checkouts = [step for step in steps
                     if step.get("uses") is not None
                     and step["uses"].text == CHECKOUT]
        self.assertEqual(len(checkouts), 1)
        self.assertEqual(self.caller.step_with(checkouts[0]), {
            "ref": "${{ github.workflow_sha }}", "path": "control",
            "persist-credentials": "false"})
        self.assertEqual(
            [step["uses"].text for step in steps
             if step.get("uses") is not None], [CHECKOUT])
        runs = [step for step in steps if step.get("run") is not None]
        self.assertEqual(len(runs), 1)
        self.assertEqual(runs[0]["id"].text, "preflight")
        self.assertEqual(runs[0]["run"].text,
                         f"python3 -B {SCRIPT} preflight")
        self.assertNotIn("${{", runs[0]["run"].text)
        self.assertEqual(self.caller.step_env(runs[0]), {
            "INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN":
                "${{ github.token }}"})
        for step in steps:
            if "uses" in step:
                self.assertTrue(PINNED.fullmatch(step["uses"].text))
        preflight_text = self.caller.text.split("  qualify:\n", 1)[0]
        self.assertNotIn("create-github-app-token", preflight_text)
        self.assertNotIn("secrets.", preflight_text)
        self.assertNotIn("vars.", preflight_text)
        self.assertNotIn("RELEASE_APP_PRIVATE_KEY", preflight_text)
        self.assertEqual(preflight_text.count("${{ github.token }}"), 1)
        self.assertEqual(self.caller.mapping("jobs", self.job, "outputs"), {
            "passed": "${{ steps.preflight.outputs.passed }}",
            "version": "${{ steps.preflight.outputs.version }}",
            "latest_release_tag":
                "${{ steps.preflight.outputs.latest_release_tag }}",
            "immutable_releases":
                "${{ steps.preflight.outputs.immutable_releases }}",
        })
        self.assertNotIn("toJSON(", self.caller.text)
        self.assertNotIn("secrets[", self.caller.text)


class CallerPublishJobTests(unittest.TestCase):
    def setUp(self):
        self.caller = Document(CALLER, CALLER_NAME)
        self.job = "publish"

    def test_caller_publish_needs_qualify_and_preflight_and_only_reads(self):
        self.assertEqual(self.caller.doc.get(
            ("jobs", self.job, "needs")).raw, "[qualify, publish_preflight]")
        self.assertEqual(
            self.caller.scalar("jobs", self.job, "uses"),
            "./.github/workflows/release-publish.yml")
        self.assertEqual(self.caller.mapping("jobs", self.job, "permissions"), {
            "actions": "read", "contents": "read"})
        for key in ("environment", "runs-on", "steps", "container",
                    "services", "strategy", "continue-on-error"):
            self.assertIsNone(self.caller.doc.get(("jobs", self.job, key)), key)
        self.assertEqual(self.caller.mapping("jobs", self.job, "with"), {
            "version": "${{ needs.publish_preflight.outputs.version }}",
            "source_revision":
                "${{ needs.qualify.outputs.release_source_revision }}",
            "manifest_artifact_id":
                "${{ needs.qualify.outputs.release_manifest_artifact_id }}",
            "manifest_archive_sha256":
                "${{ needs.qualify.outputs.release_manifest_archive_sha256 }}",
            "manifest_sha256":
                "${{ needs.qualify.outputs.release_manifest_sha256 }}",
        })
        self.assertEqual(self.caller.mapping("jobs", self.job, "secrets"), {
            "MINISIGN_SECRET_KEY": "${{ secrets.MINISIGN_SECRET_KEY }}",
            "MINISIGN_PASSWORD": "${{ secrets.MINISIGN_PASSWORD }}",
            "RELEASE_APP_PRIVATE_KEY":
                "${{ secrets.RELEASE_APP_PRIVATE_KEY }}",
        })
        self.assertNotIn("environment:", self.caller.text)
        self.assertIsNone(re.search(
            r"\b(?:contents|actions|checks|packages|pull-requests|"
            r"security-events|statuses|deployments|issues|discussions|"
            r"attestations):\s*write\b", self.caller.text))

    def test_caller_publish_gate_requires_guard_preflight_and_qualify_outputs(self):
        gate = self.caller.gate(self.job)
        for token in (
            "!cancelled()",
            "github.event_name == 'workflow_dispatch'",
            CALLER_REF,
            "github.repository == 'intgral-ai/intcad-client'",
            "github.repository_id == '1472230509'",
            "github.ref == 'refs/heads/main'",
            "github.ref_protected",
            f"github.actor_id == '{ACTOR_ID}'",
            "github.run_attempt == '1'",
            "needs.publish_preflight.result == 'success'",
            "needs.publish_preflight.outputs.passed == 'true'",
            "needs.publish_preflight.outputs.version != ''",
            "needs.qualify.result == 'success'",
            "needs.qualify.outputs.release_source_revision != ''",
            "needs.qualify.outputs.release_manifest_artifact_id != ''",
            "needs.qualify.outputs.release_manifest_archive_sha256 != ''",
            "needs.qualify.outputs.release_manifest_sha256 != ''",
        ):
            self.assertIn(token, gate)

        def outputs(**values):
            return SimpleNamespace(**values)

        def contexts(**changes):
            values = {
                "publish_preflight": SimpleNamespace(
                    result="success", outputs=outputs(
                        passed="true", version="0.1.4")),
                "qualify": SimpleNamespace(
                    result="success", outputs=outputs(
                        release_source_revision=SOURCE,
                        release_manifest_artifact_id="9001",
                        release_manifest_archive_sha256="sha256:" + "a" * 64,
                        release_manifest_sha256="sha256:" + "b" * 64)),
            }
            for name, value in changes.items():
                if isinstance(value, dict):
                    current = values[name]
                    values[name] = SimpleNamespace(
                        result=current.result,
                        outputs=outputs(**{
                            **vars(current.outputs), **value}))
                else:
                    values[name] = value
            return values

        self.assertTrue(evaluate(gate, github_context(), contexts()))
        for name, change in {
            "preflight failed": {"publish_preflight": SimpleNamespace(
                result="failure", outputs=outputs(passed="", version=""))},
            "preflight not passed": {
                "publish_preflight": {"passed": "false"}},
            "preflight version empty": {
                "publish_preflight": {"version": ""}},
            "qualify failed": {"qualify": SimpleNamespace(
                result="failure", outputs=outputs(
                    release_source_revision="",
                    release_manifest_artifact_id="",
                    release_manifest_archive_sha256="",
                    release_manifest_sha256=""))},
            "source missing": {"qualify": {"release_source_revision": ""}},
            "artifact id missing": {
                "qualify": {"release_manifest_artifact_id": ""}},
            "archive digest missing": {
                "qualify": {"release_manifest_archive_sha256": ""}},
            "manifest digest missing": {
                "qualify": {"release_manifest_sha256": ""}},
        }.items():
            with self.subTest(case=name):
                self.assertFalse(evaluate(
                    gate, github_context(), contexts(**change)))


class ReusablePublisherTests(unittest.TestCase):
    def setUp(self):
        self.publish = Document(PUBLISH, PUBLISH_NAME)

    def test_reusable_workflow_is_callable_only_and_declares_exact_inputs(self):
        text = self.publish.text
        self.assertIn("\non:\n  workflow_call:\n", text)
        for forbidden in ("workflow_dispatch:", "push:", "pull_request:",
                          "schedule:", "workflow_run:"):
            self.assertNotIn(forbidden, text)
        inputs = {}
        for name in self.publish.doc.children(("on", "workflow_call", "inputs")):
            inputs[name] = self.publish.mapping(
                "on", "workflow_call", "inputs", name)
        self.assertEqual(inputs, {
            "version": {
                "description": "Admitted stable release version",
                "required": "true", "type": "string"},
            "source_revision": {
                "description": "Admitted Client source commit",
                "required": "true", "type": "string"},
            "manifest_artifact_id": {
                "description": "Staged release manifest artifact ID",
                "required": "true", "type": "string"},
            "manifest_archive_sha256": {
                "description":
                    "Normalized SHA-256 of the staged release manifest archive",
                "required": "true", "type": "string"},
            "manifest_sha256": {
                "description": "SHA-256 of the staged release manifest",
                "required": "true", "type": "string"},
        })
        secrets = {}
        for name in self.publish.doc.children(("on", "workflow_call", "secrets")):
            secrets[name] = self.publish.mapping(
                "on", "workflow_call", "secrets", name)
        self.assertEqual(secrets, {
            "MINISIGN_SECRET_KEY": {
                "description":
                    "Minisign secret key that signs the release checksums",
                "required": "true"},
            "MINISIGN_PASSWORD": {
                "description":
                    "Password that unlocks the minisign secret key",
                "required": "true"},
            "RELEASE_APP_PRIVATE_KEY": {
                "description":
                    "Private key of the intcad-releases publisher App",
                "required": "true"},
        })
        permissions = self.publish.doc.get(("permissions",))
        self.assertEqual((permissions.kind, permissions.raw), ("map", "{}"))

    def test_publish_job_environment_concurrency_permissions_and_guard(self):
        job = "publish"
        self.assertEqual(rules.job_names(self.publish.doc), ["publish"])
        self.assertEqual(
            self.publish.scalar("jobs", job, "environment"),
            "release-signing")
        self.assertEqual(
            self.publish.mapping("jobs", job, "concurrency"), {
                "group": "intcad-releases-publish",
                "cancel-in-progress": "false"})
        self.assertEqual(self.publish.scalar("jobs", job, "runs-on"),
                         "ubuntu-22.04")
        self.assertEqual(self.publish.mapping("jobs", job, "permissions"), {
            "actions": "read", "contents": "read"})
        for key in ("container", "services", "strategy",
                    "continue-on-error"):
            self.assertIsNone(self.publish.doc.get(("jobs", job, key)), key)
        self.assertEqual(
            rules.environment_jobs({PUBLISH_NAME: self.publish.doc}),
            {(PUBLISH_NAME, "publish")})
        self.assertEqual(
            rules.signing_jobs({PUBLISH_NAME: self.publish.doc}),
            {(PUBLISH_NAME, "publish")})
        self.assertEqual(
            rules.cache_jobs({PUBLISH_NAME: self.publish.doc}), set())
        gate = self.publish.gate(job)
        for token in (
            "!cancelled()",
            "github.event_name == 'workflow_dispatch'",
            CALLER_REF,
            "github.repository == 'intgral-ai/intcad-client'",
            "github.repository_id == '1472230509'",
            "github.ref == 'refs/heads/main'",
            "github.ref_protected",
            f"github.actor_id == '{ACTOR_ID}'",
            "github.run_attempt == '1'",
        ):
            self.assertIn(token, gate)
        self.assertTrue(evaluate(gate, github_context()))
        for field, value in {
            "event_name": "push",
            "workflow_ref": "intgral-ai/intcad-client/.github/workflows/desktop-build.yml@refs/heads/main",
            "repository": "fork/intcad-client",
            "repository_id": "42",
            "ref": "refs/heads/other",
            "ref_protected": False,
            "actor_id": "99",
            "run_attempt": "2",
        }.items():
            with self.subTest(field=field):
                self.assertFalse(evaluate(gate, github_context(**{field: value})))
        self.assertFalse(evaluate(gate, github_context(), cancelled=True))

    def test_steps_isolate_tokens_secrets_and_writes(self):
        steps = self.publish.steps("publish")
        checkouts = [step for step in steps
                     if step.get("uses") is not None
                     and step["uses"].text == CHECKOUT]
        self.assertEqual(len(checkouts), 2)
        self.assertEqual(self.publish.step_with(checkouts[0]), {
            "ref": "${{ github.workflow_sha }}", "path": "control",
            "persist-credentials": "false"})
        self.assertEqual(self.publish.step_with(checkouts[1]), {
            "ref": "${{ inputs.source_revision }}", "path": "candidate",
            "persist-credentials": "false"})
        app_tokens = [step for step in steps
                      if step.get("uses") is not None
                      and step["uses"].text == APP_TOKEN]
        self.assertEqual(len(app_tokens), 2)
        by_id = {step["id"].text: step for step in app_tokens}
        self.assertEqual(set(by_id), {"write", "installation"})
        self.assertEqual(self.publish.step_with(by_id["write"]), {
            "client-id": "${{ vars.RELEASE_APP_CLIENT_ID }}",
            "private-key": "${{ secrets.RELEASE_APP_PRIVATE_KEY }}",
            "owner": "intgral-ai",
            "repositories": "intcad-releases",
            "permission-contents": "write",
        })
        self.assertEqual(self.publish.step_with(by_id["installation"]), {
            "client-id": "${{ vars.RELEASE_APP_CLIENT_ID }}",
            "private-key": "${{ secrets.RELEASE_APP_PRIVATE_KEY }}",
            "owner": "intgral-ai",
            "permission-metadata": "read",
        })
        self.assertNotIn("permission-administration", self.publish.text)
        uploads = [step for step in steps
                   if step.get("uses") is not None
                   and step["uses"].text == UPLOAD]
        self.assertEqual(len(uploads), 1)
        self.assertEqual(self.publish.step_with(uploads[0]), {
            "name": "intcad-release-record",
            "path": "${{ steps.publish.outputs.record }}",
            "retention-days": "90",
            "compression-level": "0",
            "if-no-files-found": "error",
        })
        uses = [step["uses"].text for step in steps if step.get("uses") is not None]
        self.assertEqual(len(uses), 5)
        self.assertTrue(all(PINNED.fullmatch(item) for item in uses))
        self.assertEqual(set(uses), {CHECKOUT, APP_TOKEN, UPLOAD})
        runs = [step for step in steps if step.get("run") is not None]
        self.assertEqual(len(runs), 4)
        self.assertEqual([step["id"].text for step in runs[:3]],
                         ["prepare", "sign", "publish"])
        by_name = {step["name"].text: step for step in steps}
        prepare = by_name["Download and verify the staged release files"]
        sign = by_name["Sign the checksum list with the locked minisign"]
        publish = by_name["Publish the draft and write the release record"]
        cleanup = by_name[
            "Remove this job's unpublished draft after failure or cancellation"]
        record_upload = by_name["Upload the release record"]
        self.assertEqual(self.publish.step_env(prepare), {
            "INTCAD_RELEASE_PUBLISH_ARTIFACT_TOKEN": "${{ github.token }}"})
        self.assertEqual(self.publish.step_env(sign), {
            "MINISIGN_SECRET_KEY": "${{ secrets.MINISIGN_SECRET_KEY }}",
            "MINISIGN_PASSWORD": "${{ secrets.MINISIGN_PASSWORD }}"})
        self.assertEqual(self.publish.step_env(publish), {
            "INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN": "${{ github.token }}",
            "INTCAD_RELEASE_PUBLISH_INSTALLATION_TOKEN":
                "${{ steps.installation.outputs.token }}",
            "INTCAD_RELEASE_PUBLISH_WRITE_TOKEN":
                "${{ steps.write.outputs.token }}"})
        self.assertEqual(self.publish.step_env(cleanup), {
            "INTCAD_RELEASE_PUBLISH_WRITE_TOKEN":
                "${{ steps.write.outputs.token }}"})
        self.assertEqual(cleanup["if"].text, "failure() || cancelled()")
        for step, phase in (
                (prepare, "prepare"), (sign, "sign"),
                (publish, "publish"), (cleanup, "cleanup")):
            self.assertEqual(step["run"].text,
                             f"python3 -B {SCRIPT} {phase}")
            self.assertNotIn("${{", step["run"].text)
            self.assertNotIn("notes", step["run"].text)
            self.assertNotIn("body", step["run"].text)
        for step in steps:
            for key in self.publish.step_env(step):
                self.assertNotIn("notes", key.lower())
                self.assertNotIn("body", key.lower())
        self.assertEqual(self.publish.text.count("${{ github.token }}"), 2)
        self.assertEqual(
            self.publish.text.count("${{ steps.write.outputs.token }}"), 2)
        self.assertEqual(
            self.publish.text.count("${{ steps.installation.outputs.token }}"),
            1)
        self.assertEqual(
            self.publish.text.count("${{ steps.app.outputs.token }}"), 0)
        self.assertEqual(
            self.publish.text.count("RELEASE_APP_PRIVATE_KEY"), 3)
        self.assertEqual(
            self.publish.text.count(
                "${{ secrets.RELEASE_APP_PRIVATE_KEY }}"), 2)
        self.assertNotIn("RELEASE_APP_ID", self.publish.text)
        self.assertNotIn("RELEASE_APP_CLIENT_ID:", self.publish.text)
        self.assertNotIn("toJSON(", self.publish.text)
        self.assertNotIn("secrets[", self.publish.text)
        self.assertNotIn("body:", self.publish.text)
        self.assertNotIn("notes:", self.publish.text)
        self.assertNotIn("${{", cleanup["if"].text)
        self.assertEqual(
            record_upload["name"].text, "Upload the release record")
        for step in steps:
            if step.get("run") is not None:
                self.assertNotIn("${{", step["run"].text)
        # The upload step must follow publish and precede cleanup.
        order = [step for step in steps]
        self.assertLess(order.index(by_id["write"]), order.index(publish))
        self.assertLess(order.index(by_id["installation"]), order.index(publish))
        self.assertLess(order.index(publish), order.index(record_upload))
        self.assertLess(order.index(record_upload), order.index(cleanup))

    def test_release_record_upload_is_pinned_and_keeps_retention(self):
        steps = self.publish.steps("publish")
        upload = next(step for step in steps
                      if step.get("uses") is not None
                      and step["uses"].text == UPLOAD)
        self.assertEqual(self.publish.step_with(upload)["name"],
                         "intcad-release-record")
        self.assertEqual(self.publish.step_with(upload)["retention-days"], "90")
        self.assertEqual(self.publish.step_with(upload)["compression-level"], "0")
        self.assertEqual(
            self.publish.step_with(upload)["if-no-files-found"], "error")


class VerifyReleaseSecretsTests(unittest.TestCase):
    def setUp(self):
        self.verify = Document(VERIFY, VERIFY_NAME)
        self.job = "verify"

    def test_manual_only_with_explicit_rehearsal_input_default_false(self):
        text = self.verify.text
        self.assertIn(
            "\non:\n  workflow_dispatch:\n    inputs:\n      rehearsal:\n",
            text)
        self.assertEqual(
            self.verify.mapping(
                "on", "workflow_dispatch", "inputs", "rehearsal"),
            {"description": "Create, verify and delete a draft rehearsal release",
             "required": "false",
             "type": "boolean",
             "default": "false"})
        top = text.split("\npermissions:\n", 1)[0]
        for forbidden in ("workflow_call:", "workflow_run:", "push:",
                          "pull_request:", "schedule:", "repository_dispatch:"):
            with self.subTest(trigger=forbidden):
                self.assertNotIn(forbidden, top)
        self.assertEqual(top.count("workflow_dispatch:"), 1)

    def test_uses_the_publication_concurrency_group_and_cancel_false(self):
        self.assertEqual(
            self.verify.doc.get(("concurrency",)).kind, "open")
        self.assertEqual(
            self.verify.mapping("concurrency"), {
                "group": "intcad-releases-publish",
                "cancel-in-progress": "false"})

    def test_keeps_release_signing_guard_environment_and_read_permissions(self):
        permissions = self.verify.doc.get(("permissions",))
        self.assertEqual((permissions.kind, permissions.raw), ("map", "{}"))
        self.assertEqual(rules.job_names(self.verify.doc), ["verify"])
        self.assertEqual(
            self.verify.scalar("jobs", self.job, "environment"),
            "release-signing")
        self.assertEqual(
            self.verify.scalar("jobs", self.job, "runs-on"), "ubuntu-22.04")
        self.assertEqual(
            self.verify.scalar("jobs", self.job, "timeout-minutes"), "10")
        self.assertEqual(
            self.verify.mapping("jobs", self.job, "permissions"), {
                "actions": "read", "contents": "read"})
        for key in ("container", "services", "strategy",
                    "continue-on-error"):
            self.assertIsNone(
                self.verify.doc.get(("jobs", self.job, key)), key)
        self.assertEqual(
            rules.environment_jobs({VERIFY_NAME: self.verify.doc}),
            {(VERIFY_NAME, self.job)})
        self.assertEqual(
            rules.signing_jobs({VERIFY_NAME: self.verify.doc}),
            {(VERIFY_NAME, self.job)})
        self.assertEqual(
            rules.cache_jobs({VERIFY_NAME: self.verify.doc}), set())
        gate = self.verify.gate(self.job)
        for token in (
                "github.repository == 'intgral-ai/intcad-client'",
                "github.ref == 'refs/heads/main'",
                "github.ref_protected",
                f"github.actor_id == '{ACTOR_ID}'",
                "github.run_attempt == '1'",
        ):
            self.assertIn(token, gate)
        self.assertTrue(evaluate(gate, github_context()))
        for field, value in {
            "repository": "fork/intcad-client",
            "ref": "refs/heads/other",
            "ref_protected": False,
            "actor_id": "99",
            "run_attempt": "2",
        }.items():
            with self.subTest(field=field):
                self.assertFalse(
                    evaluate(gate, github_context(**{field: value})))

    def test_checkout_probe_and_default_key_check_use_pinned_actions_only(self):
        steps = self.verify.steps(self.job)
        uses = [step["uses"].text for step in steps
                if step.get("uses") is not None]
        self.assertEqual(
            uses, [CHECKOUT, APP_TOKEN, APP_TOKEN])
        self.assertTrue(all(PINNED.fullmatch(item) for item in uses))
        checkouts = [step for step in steps
                     if step.get("uses") is not None
                     and step["uses"].text == CHECKOUT]
        self.assertEqual(len(checkouts), 1)
        self.assertEqual(self.verify.step_with(checkouts[0]), {
            "ref": "${{ github.workflow_sha }}", "path": "control",
            "persist-credentials": "false"})
        self.assertNotIn("apt", self.verify.text.lower())
        self.assertNotIn("sudo", self.verify.text.lower())
        self.assertNotIn("install minisign", self.verify.text.lower())
        by_name = {step["name"].text: step for step in steps
                   if step.get("name") is not None}
        probe = by_name[
            "Sign a probe and verify it with the embedded release key"]
        self.assertEqual(
            probe["run"].text,
            "python3 -B " + SCRIPT + " probe")
        self.assertIsNone(probe.get("if"))
        self.assertEqual(self.verify.step_env(probe), {
            "MINISIGN_SECRET_KEY": "${{ secrets.MINISIGN_SECRET_KEY }}",
            "MINISIGN_PASSWORD": "${{ secrets.MINISIGN_PASSWORD }}"})
        self.assertEqual(self.verify.mapping("jobs", self.job, "env"), {
            "TRUSTED_RELEASE_KEY":
                "RWQgCNgtnFd/wqGPboYE79JNUH99+0nCFziK2klQhHlr+K5NRtzGubfs",
            "INTCAD_RELEASE_PUBLISH_CONTROL":
                "${{ github.workspace }}/control"})

    def test_app_tokens_use_client_id_with_default_read_and_gated_write(self):
        steps = self.verify.steps(self.job)
        app_tokens = [step for step in steps
                      if step.get("uses") is not None
                      and step["uses"].text == APP_TOKEN]
        self.assertEqual(len(app_tokens), 2)
        by_id = {step["id"].text: step for step in app_tokens}
        self.assertEqual(set(by_id), {"app", "write"})
        self.assertEqual(self.verify.step_with(by_id["app"]), {
            "client-id": "${{ vars.RELEASE_APP_CLIENT_ID }}",
            "private-key": "${{ secrets.RELEASE_APP_PRIVATE_KEY }}",
            "owner": "intgral-ai",
            "repositories": "intcad-releases",
            "permission-contents": "read",
        })
        self.assertIsNone(by_id["app"].get("if"))
        self.assertEqual(self.verify.step_with(by_id["write"]), {
            "client-id": "${{ vars.RELEASE_APP_CLIENT_ID }}",
            "private-key": "${{ secrets.RELEASE_APP_PRIVATE_KEY }}",
            "owner": "intgral-ai",
            "repositories": "intcad-releases",
            "permission-contents": "write",
        })
        self.assertEqual(
            by_id["write"]["if"].text.strip(),
            "inputs.rehearsal == true")
        self.assertNotIn("RELEASE_APP_ID", self.verify.text)
        self.assertNotIn("app-id", self.verify.text)
        self.assertNotIn("permission-administration", self.verify.text)
        self.assertEqual(
            self.verify.text.count("${{ vars.RELEASE_APP_CLIENT_ID }}"), 2)
        self.assertEqual(
            self.verify.text.count("${{ secrets.RELEASE_APP_PRIVATE_KEY }}"),
            2)
        confirm = next(step for step in steps
                       if step.get("name") is not None
                       and step["name"].text == (
                           "Confirm the App token reaches only the "
                           "distribution repository"))
        self.assertEqual(self.verify.step_env(confirm), {
            "GH_TOKEN": "${{ steps.app.outputs.token }}"})
        self.assertIsNone(confirm.get("if"))
        self.assertIn(
            'test "$repos" = "intgral-ai/intcad-releases"',
            confirm["run"].text)
        self.assertLess(
            steps.index(by_id["app"]), steps.index(confirm))
        self.assertLess(
            steps.index(confirm), steps.index(by_id["write"]))

    def test_rehearsal_steps_are_explicitly_gated_and_isolated(self):
        steps = self.verify.steps(self.job)
        by_id = {step["id"].text: step for step in steps
                 if step.get("id") is not None}
        rehearsal = by_id["rehearsal"]
        self.assertEqual(
            rehearsal["name"].text,
            "Create, verify and delete a draft rehearsal release")
        self.assertEqual(
            rehearsal["if"].text.strip(),
            "inputs.rehearsal == true")
        self.assertEqual(
            rehearsal["run"].text,
            "python3 -B " + SCRIPT + " draft-rehearsal")
        self.assertEqual(self.verify.step_env(rehearsal), {
            "INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN": "${{ github.token }}",
            "INTCAD_RELEASE_PUBLISH_WRITE_TOKEN":
                "${{ steps.write.outputs.token }}",
            "INTCAD_RELEASE_DRAFT_REHEARSAL": "${{ inputs.rehearsal }}",
            "MINISIGN_SECRET_KEY": "${{ secrets.MINISIGN_SECRET_KEY }}",
            "MINISIGN_PASSWORD": "${{ secrets.MINISIGN_PASSWORD }}"})
        cleanup = next(step for step in steps
                       if step.get("name") is not None
                       and step["name"].text == (
                           "Delete the draft rehearsal release after "
                           "failure or cancellation"))
        self.assertEqual(
            cleanup["if"].text,
            "(failure() || cancelled()) && inputs.rehearsal == true")
        self.assertEqual(cleanup["run"].text,
                         "python3 -B " + SCRIPT + " draft-cleanup")
        self.assertEqual(self.verify.step_env(cleanup), {
            "INTCAD_RELEASE_PUBLISH_WRITE_TOKEN":
                "${{ steps.write.outputs.token }}",
            "INTCAD_RELEASE_DRAFT_REHEARSAL": "${{ inputs.rehearsal }}"})
        self.assertLess(
            steps.index(by_id["write"]), steps.index(rehearsal))
        self.assertLess(steps.index(rehearsal), steps.index(cleanup))

    def test_rehearsal_path_has_no_publish_call(self):
        steps = self.verify.steps(self.job)
        python_runs = [
            step["run"].text for step in steps
            if step.get("run") is not None
            and step["run"].text.startswith("python3 -B " + SCRIPT)]
        self.assertEqual(python_runs, [
            "python3 -B " + SCRIPT + " probe",
            "python3 -B " + SCRIPT + " draft-rehearsal",
            "python3 -B " + SCRIPT + " draft-cleanup",
        ])
        self.assertNotIn(SCRIPT + " publish", self.verify.text)
        self.assertNotIn("release-publish.yml", self.verify.text)
        self.assertNotIn("uses: ./.github/workflows/", self.verify.text)
        self.assertNotIn("draft:false", self.verify.text)
        self.assertNotIn("draft: false", self.verify.text)
        for step in steps:
            if step.get("run") is not None:
                self.assertNotIn("${{", step["run"].text)
        self.assertNotIn("toJSON(", self.verify.text)
        self.assertNotIn("secrets[", self.verify.text)
        self.assertEqual(self.verify.text.count(
            "${{ secrets.MINISIGN_SECRET_KEY }}"), 2)
        self.assertEqual(self.verify.text.count(
            "${{ secrets.MINISIGN_PASSWORD }}"), 2)


class RepositoryRuleTests(unittest.TestCase):
    def setUp(self):
        self.texts = rules.repository()
        self.docs = rules.load(self.texts)

    def test_release_publish_is_registered_and_read_by_the_strict_reader(self):
        self.assertIn(PUBLISH_NAME, self.texts)
        self.assertEqual(rules.job_names(self.docs[PUBLISH_NAME]), ["publish"])
        self.assertEqual(
            rules.signing_jobs(self.docs),
            {("workflows/verify-release-secrets.yml", "verify"),
             (PUBLISH_NAME, "publish")})
        self.assertEqual(rules.SIGNING_JOBS, frozenset({
            ("workflows/verify-release-secrets.yml", "verify"),
            (PUBLISH_NAME, "publish")}))
        self.assertEqual(rules.SIGNING_CALLERS, frozenset({
            (CALLER_NAME, "publish", PUBLISH_NAME)}))
        self.assertEqual(rules.cache_jobs(self.docs), set())
        self.assertEqual(rules.retired_approval_mentions(self.texts), set())

    def test_only_desktop_release_publish_may_call_release_publish(self):
        allowed = rules.signing_jobs(self.docs)
        self.assertIn((PUBLISH_NAME, "publish"), allowed)
        # Another caller job or workflow is still refused.
        synthetic = (
            "name: probe\non:\n  workflow_dispatch:\npermissions: {}\n"
            "jobs:\n  publish:\n    runs-on: x\n"
            "    uses: ./.github/workflows/release-publish.yml\n"
        )
        with self.assertRaises(rules.Refused):
            rules.signing_jobs(rules.load({
                "workflows/other.yml": synthetic}))
        wrong_job = synthetic.replace("  publish:", "  qualify:")
        with self.assertRaises(rules.Refused):
            rules.signing_jobs(rules.load({
                "workflows/desktop-release.yml": wrong_job}))

    def test_release_notes_never_pass_through_workflow_expressions(self):
        for path in (CALLER, PUBLISH):
            with self.subTest(path=path.name):
                text = path.read_text(encoding="utf-8")
                self.assertNotIn("toJSON(needs)", text)
                for body in re.findall(r"\$\{\{(.*?)\}\}", text, flags=re.S):
                    lowered = body.lower()
                    self.assertNotIn("notes", lowered)
                    self.assertNotIn("body", lowered)
                    self.assertNotIn("read-file", lowered)
                for line in text.splitlines():
                    if line.strip().startswith("run:"):
                        self.assertNotIn("${{", line)

    def test_only_expect_release_secrets_are_read_by_allowed_jobs(self):
        rules.check_secret_reads(self.docs)
        reads = rules.secret_reads(self.docs)
        self.assertEqual(reads[(CALLER_NAME, "qualify")],
                         {"secrets.PLATFORM_EVIDENCE_TOKEN"})
        self.assertEqual(reads[(CALLER_NAME, "publish")], {
            "secrets.MINISIGN_SECRET_KEY",
            "secrets.MINISIGN_PASSWORD",
            "secrets.RELEASE_APP_PRIVATE_KEY",
        })
        self.assertNotIn((CALLER_NAME, "publish_preflight"), reads)
        self.assertEqual(reads[(PUBLISH_NAME, "publish")], {
            "secrets.MINISIGN_SECRET_KEY",
            "secrets.MINISIGN_PASSWORD",
            "secrets.RELEASE_APP_PRIVATE_KEY",
        })
        self.assertEqual(reads[(VERIFY_NAME, "verify")], {
            "secrets.MINISIGN_SECRET_KEY",
            "secrets.MINISIGN_PASSWORD",
            "secrets.RELEASE_APP_PRIVATE_KEY",
        })
        self.assertIn(VERIFY_NAME, rules.SECRET_WORKFLOWS)
        self.assertEqual(rules.unclassified_secret_reads(self.docs), set())
        self.assertEqual(
            {name for name, _ in reads
             if name in ("workflows/desktop-build.yml", CALLER_NAME,
                         PUBLISH_NAME, VERIFY_NAME)},
            {"workflows/desktop-build.yml", CALLER_NAME, PUBLISH_NAME,
             VERIFY_NAME})
        self.assertEqual(
            rules.environment_jobs(self.docs) - {
                ("workflows/verify-release-secrets.yml", "verify"),
                (PUBLISH_NAME, "publish")},
            set())
        self.assertNotIn("RELEASE_APP_ID", self.texts[VERIFY_NAME])

    def test_release_app_private_key_outside_signing_publish_is_refused(self):
        for workflow_name, job_name in (
                (CALLER_NAME, "publish_preflight"),
                (CALLER_NAME, "other"),
                (PUBLISH_NAME, "other")):
            with self.subTest(workflow=workflow_name, job=job_name):
                text = (
                    "name: probe\non:\n  workflow_dispatch:\n"
                    "permissions: {}\njobs:\n"
                    f"  {job_name}:\n    runs-on: x\n    env:\n"
                    "      KEY: ${{ secrets.RELEASE_APP_PRIVATE_KEY }}\n"
                )
                with self.assertRaises(rules.Refused):
                    rules.check_secret_reads(rules.load({
                        f"workflows/{'desktop-release' if workflow_name == CALLER_NAME else 'release-publish'}.yml": text,
                    }))


if __name__ == "__main__":
    unittest.main()
