"""Contract for the manual release caller and the shared build gate.

These checks read and evaluate workflow text only. They do not run GitHub
Actions, enforce hosted permissions or the hosted scheduler, dispatch, upload,
package, or read a credential. Concurrency configuration is inspected only;
its live queueing behavior is a hosted property.
"""

from pathlib import Path
import re
from types import SimpleNamespace
import unittest


HERE = Path(__file__).resolve().parent
CALLER = HERE.parent / "workflows/desktop-release.yml"
BUILD = HERE.parent / "workflows/desktop-build.yml"
REPOSITORY = "intgral-ai/intcad-client"
REPOSITORY_ID = "1472230509"
ACTOR_ID = "61653609"
BUILD_REF = f"{REPOSITORY}/.github/workflows/desktop-build.yml@refs/heads/main"
CALLER_REF = f"{REPOSITORY}/.github/workflows/desktop-release.yml@refs/heads/main"
SOURCE = "c" * 40
WORKFLOW_SHA = "a" * 40
RUN_ID = "17"
SHARED_GROUP = "int1501-protected-desktop-build"
BUILDERS = ("build", "windows", "macos")
LANES = {"build": ("linux_x64", "LINUX"), "windows": ("windows_x64", "WINDOWS"),
         "macos": ("macos_arm64", "MACOS")}
PLATFORMS = {"linux_x64": "linux-x64", "windows_x64": "windows-x64", "macos_arm64": "macos-arm64"}
INVALID_FACT = {
    "event_name": "push",
    "workflow_ref": BUILD_REF,
    "repository": "fork/intcad-client",
    "repository_id": "42",
    "ref": "refs/tags/main",
    "ref_protected": False,
    "actor_id": "99",
    "run_attempt": "2",
}


def split_workflow(path):
    text = path.read_text(encoding="utf-8")
    top, body = text.split("\njobs:\n", 1)
    parts = re.split(r"^  ([a-z][a-z0-9_-]*):\n", body, flags=re.M)
    return text, top, dict(zip(parts[1::2], parts[2::2]))


def _field_parts(block, name):
    lines = block.splitlines()
    for index, line in enumerate(lines):
        match = re.fullmatch(rf"    {name}: ?(.*)", line)
        if match is None:
            continue
        value = match.group(1).strip()
        anchor = None
        anchored = re.fullmatch(r"&([A-Za-z0-9_-]+)(?: +(.*))?", value)
        if anchored:
            anchor = anchored.group(1)
            value = (anchored.group(2) or "").strip()
        if value in (">", ">-", "|", "|-"):
            parts = []
            for follow in lines[index + 1:]:
                if not follow.strip():
                    continue
                if re.fullmatch(r"    [A-Za-z_][A-Za-z0-9_]*:.*", follow):
                    break
                if not follow.startswith("      "):
                    break
                parts.append(follow.strip())
            value = " ".join(parts)
        return anchor, value
    raise AssertionError(f"missing field {name}")


def field(block, name):
    return _field_parts(block, name)[1]


def needs(job):
    value = field(job, "needs")
    if value.startswith("[") and value.endswith("]"):
        return [item.strip() for item in value[1:-1].split(",") if item.strip()]
    return [value]


def gate_value(jobs, name):
    anchor, value = _field_parts(jobs[name], "if")
    if anchor is not None:
        return value
    if not value.startswith("*"):
        return value
    target = value[1:].strip()
    for candidate in jobs.values():
        candidate_anchor, candidate_value = _field_parts(candidate, "if")
        if candidate_anchor == target:
            return candidate_value
    raise AssertionError(f"undefined if anchor {target}")


def translate(expression):
    """Translate the GitHub expression subset used by these gates."""
    chunks = re.split(r"('(?:[^']*)')", expression)
    translated = []
    for chunk in chunks:
        if chunk.startswith("'"):
            translated.append(chunk)
            continue
        chunk = chunk.replace("&&", " and ").replace("||", " or ")
        chunk = re.sub(r"!(?!=)", " not ", chunk)
        chunk = re.sub(r"\btrue\b", "True", chunk)
        chunk = re.sub(r"\bfalse\b", "False", chunk)
        translated.append(chunk)
    return "".join(translated)


_STATUS_FUNCTION = re.compile(r"\b(?:success|failure|always|cancelled)\s*\(")


def evaluate(condition, github, contexts=None, *, cancelled=False, variables=None,
             inputs=None, needs_names=None):
    facts = contexts or {}
    names = tuple(facts) if needs_names is None else tuple(needs_names)

    def success():
        if cancelled:
            return False
        return all(getattr(facts.get(name), "result", None) == "success"
                   for name in names)

    def failure():
        return any(getattr(facts.get(name), "result", None) == "failure"
                   for name in names)

    def always():
        return True

    def cancelled_fn():
        return cancelled

    namespace = {
        "github": SimpleNamespace(**github),
        "needs": SimpleNamespace(**facts),
        "success": success,
        "failure": failure,
        "always": always,
        "cancelled": cancelled_fn,
        "vars": SimpleNamespace(**(variables or {})),
        "inputs": SimpleNamespace(**({"reuse_run_id": "", "lane": ""} | (inputs or {}))),
        "format": gh_format,
        "__builtins__": {},
    }
    expression = translate(condition)
    if _STATUS_FUNCTION.search(condition) is None:
        # GitHub applies success() implicitly when the if expression contains
        # no status check function; every needed job must have succeeded.
        expression = f"success() and ({expression})"
    return bool(eval(expression, namespace))


def gh_format(template, *args):
    return template.format(*args)


def resolve(expression, github):
    namespace = {
        "github": SimpleNamespace(**github),
        "format": gh_format,
        "__builtins__": {},
    }
    return eval(translate(expression), namespace)


def concurrency_group(top):
    section = top.split("\nconcurrency:\n", 1)[1]
    lines = section.splitlines()
    for index, line in enumerate(lines):
        if line != "  group: >-":
            continue
        parts = []
        for follow in lines[index + 1:]:
            if not follow.strip():
                continue
            if not follow.startswith("    "):
                break
            parts.append(follow.strip())
        value = " ".join(parts)
        if not (value.startswith("${{") and value.endswith("}}")):
            raise AssertionError("concurrency group is not an expression")
        return value[3:-2].strip()
    raise AssertionError("concurrency group is missing")


def github_context(**overrides):
    values = {
        "event_name": "workflow_dispatch",
        "workflow_ref": CALLER_REF,
        "repository": REPOSITORY,
        "repository_id": REPOSITORY_ID,
        "ref": "refs/heads/main",
        "ref_protected": True,
        "actor_id": ACTOR_ID,
        "run_attempt": "1",
        "run_id": RUN_ID,
        "workflow_sha": WORKFLOW_SHA,
    }
    values.update(overrides)
    return values


class _EmptyOutputs:
    def __getattr__(self, _name):
        return ""


def admission(*, result="success", approved="true", run_id=RUN_ID,
              run_attempt="1", workflow_sha=WORKFLOW_SHA,
              source_revision=SOURCE):
    return SimpleNamespace(result=result, outputs=SimpleNamespace(
        approved=approved,
        run_id=run_id,
        run_attempt=run_attempt,
        workflow_sha=workflow_sha,
        source_revision=source_revision,
    ))


def build_contexts(*, release, result="success", approved="true", run_id=RUN_ID,
                   run_attempt="1", workflow_sha=WORKFLOW_SHA,
                   source_revision=SOURCE):
    admitted = SimpleNamespace(
        result="success", outputs=SimpleNamespace(source_commit=SOURCE),
    )
    gate = admission(
        result=result, approved=approved, run_id=run_id,
        run_attempt=run_attempt, workflow_sha=workflow_sha,
        source_revision=source_revision,
    ) if release else SimpleNamespace(result="skipped", outputs=_EmptyOutputs())
    policy = SimpleNamespace(
        result="success" if release else "skipped",
        outputs=SimpleNamespace(enabled="true" if release else ""),
    )
    return {"admit": admitted, "release_admission": gate,
            "linux_tar_policy": policy}


def step_block(job, step_id):
    """Return the text of the one step of ``job`` whose id is ``step_id``."""
    blocks = [block for block in re.split(r"^      - ", job, flags=re.M)[1:]
              if re.search(rf"^(?:        )?id: {re.escape(step_id)}$", block, flags=re.M)]
    if len(blocks) != 1:
        raise AssertionError(f"expected one step with id {step_id}, found {len(blocks)}")
    return blocks[0]


def step_if(job, name):
    block = job.split(f"      - name: {name}\n", 1)[1].split("\n      - ", 1)[0]
    return re.search(r"^        if: (.+)$", block, flags=re.M).group(1)


PRIVATE = SimpleNamespace(repository=SimpleNamespace(visibility="private"))


class ProtectedReleaseCallerTests(unittest.TestCase):
    def setUp(self):
        self.text, self.top, self.jobs = split_workflow(CALLER)

    def test_caller_is_manual_only_with_only_the_optional_reuse_input(self):
        self.assertIn("\non:\n  workflow_dispatch:\n", self.text)
        for forbidden in ("workflow_call:", "workflow_run:", "push:",
                          "pull_request:", "schedule:", "repository_dispatch:"):
            with self.subTest(trigger=forbidden):
                self.assertNotIn(forbidden, self.top)
        self.assertIn(
            "\non:\n"
            "  workflow_dispatch:\n"
            "    inputs:\n"
            "      reuse_run_id:\n"
            "        description: Prior protected release run ID whose "
            "verified payloads are reused\n"
            "        required: false\n"
            "        type: string\n"
            "        default: ''\n"
            "\npermissions:\n",
            self.top)
        self.assertEqual(self.top.count("    inputs:\n"), 1)
        self.assertEqual(self.top.count("      reuse_run_id:\n"), 1)
        self.assertEqual(self.text.count("${{ inputs."), 1)
        self.assertIn(
            "    with:\n"
            "      reuse_run_id: ${{ inputs.reuse_run_id }}\n",
            self.jobs["qualify"])
        self.assertNotIn("reuse_run_id", self.jobs["publish"])

    def test_caller_makes_same_revision_calls_and_pinned_preflight(self):
        uses = re.findall(r"^\s+uses: (.+)$", self.text, flags=re.M)
        self.assertEqual(uses, [
            "actions/checkout@11d5960a326750d5838078e36cf38b85af677262",
            "./.github/workflows/desktop-build.yml",
            "./.github/workflows/release-publish.yml",
        ])
        for job in ("qualify", "publish"):
            with self.subTest(job=job):
                self.assertNotIn("steps:", self.jobs[job])
                self.assertNotIn("runs-on:", self.jobs[job])
        self.assertIn("uses: ./.github/workflows/desktop-build.yml",
                      self.jobs["qualify"])
        self.assertIn("uses: ./.github/workflows/release-publish.yml",
                      self.jobs["publish"])
        self.assertIn("needs: publish_preflight", self.jobs["qualify"])

    def test_caller_passes_only_named_secrets_without_inheritance(self):
        secrets = re.findall(r"secrets\.([A-Za-z_][A-Za-z0-9_]*)", self.text)
        self.assertEqual(secrets, [
            "PLATFORM_EVIDENCE_TOKEN",
            "MINISIGN_SECRET_KEY",
            "MINISIGN_PASSWORD",
            "RELEASE_APP_PRIVATE_KEY",
        ])
        self.assertIn(
            "    secrets:\n"
            "      PLATFORM_EVIDENCE_TOKEN: ${{ secrets.PLATFORM_EVIDENCE_TOKEN }}\n",
            self.jobs["qualify"],
        )
        self.assertNotIn("secrets.", self.jobs["publish_preflight"])
        self.assertNotIn("RELEASE_APP_PRIVATE_KEY",
                         self.jobs["publish_preflight"])
        self.assertNotIn("create-github-app-token",
                         self.jobs["publish_preflight"])
        self.assertIn(
            "          INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN: ${{ github.token }}\n",
            self.jobs["publish_preflight"],
        )
        self.assertIn(
            "    secrets:\n"
            "      MINISIGN_SECRET_KEY: ${{ secrets.MINISIGN_SECRET_KEY }}\n"
            "      MINISIGN_PASSWORD: ${{ secrets.MINISIGN_PASSWORD }}\n"
            "      RELEASE_APP_PRIVATE_KEY: ${{ secrets.RELEASE_APP_PRIVATE_KEY }}\n",
            self.jobs["publish"],
        )
        self.assertNotIn("secrets: inherit", self.text)
        self.assertIsNone(re.search(r"gh[pousr]_[A-Za-z0-9]{20,}|github_pat_", self.text))

    def test_only_qualify_delegates_oidc_and_all_jobs_are_read_only(self):
        self.assertIn("permissions:\n  contents: read\n", self.top)
        self.assertIn("permissions:\n      actions: read\n      contents: read\n      id-token: write\n", self.jobs["qualify"])
        for job in ("publish_preflight", "publish"):
            self.assertIn(
                "    permissions:\n      actions: read\n      contents: read\n",
                self.jobs[job],
            )
        self.assertNotIn("id-token:", self.jobs["publish_preflight"])
        self.assertNotIn("id-token:", self.jobs["publish"])
        self.assertEqual(self.text.count("actions: read"), 3)
        self.assertEqual(self.text.count("id-token:"), 1)
        self.assertNotIn("environment:", self.text)
        self.assertIsNone(re.search(
            r"\b(?:contents|actions|checks|packages|pull-requests|security-events|"
            r"statuses|deployments|issues|discussions|attestations):\s*write\b",
            self.text,
        ))

    def test_caller_has_no_package_release_or_publish_operation(self):
        for forbidden in (
            "cargo package", "cargo publish", "npm publish", "gh release",
            "softprops/action-gh-release", "upload-artifact", "dpkg-deb",
            "rpmbuild", "appimagetool", "makepkg", "flatpak-builder",
            ".msi", ".dmg", ".deb", ".rpm", ".AppImage",
        ):
            with self.subTest(forbidden=forbidden):
                self.assertNotIn(forbidden, self.text)


class RootCallerGuardTests(unittest.TestCase):
    def setUp(self):
        _, _, self.jobs = split_workflow(CALLER)
        self.gate = gate_value(self.jobs, "qualify")

    def test_accepts_the_inherited_workflow_dispatch_root_context(self):
        self.assertTrue(evaluate(self.gate, github_context(event_name="workflow_dispatch")))

    def test_rejects_each_single_failing_fact(self):
        for name, invalid in INVALID_FACT.items():
            with self.subTest(field=name):
                self.assertFalse(evaluate(self.gate, github_context(**{name: invalid})))

    def test_accidental_or_would_be_caught(self):
        invalid = github_context(actor_id="99")
        self.assertFalse(evaluate(self.gate, invalid))
        mutated = self.gate.replace(" && ", " || ")
        self.assertNotEqual(mutated, self.gate)
        self.assertTrue(
            evaluate(mutated, invalid),
            "the single-fact rejection would not catch an accidental OR gate",
        )


class NestedGuardTests(unittest.TestCase):
    def setUp(self):
        _, _, self.jobs = split_workflow(BUILD)
        self.gates = {
            "admit": gate_value(self.jobs, "admit"),
            "release_admission": gate_value(self.jobs, "release_admission"),
        }
        self.fields = {
            "admit": tuple(name for name in INVALID_FACT if name != "workflow_ref"),
            "release_admission": tuple(INVALID_FACT),
        }

    def test_accept_same_event_that_the_caller_root_inherits(self):
        # github.* in a called workflow follows the caller, so the inherited
        # event is workflow_dispatch and workflow_ref is the release root.
        context = github_context(event_name="workflow_dispatch")
        for name, gate in self.gates.items():
            with self.subTest(guard=name):
                self.assertTrue(evaluate(gate, context))

    def test_reject_each_single_failing_fact(self):
        for name, gate in self.gates.items():
            for field_name in self.fields[name]:
                with self.subTest(guard=name, field=field_name):
                    invalid = github_context(**{field_name: INVALID_FACT[field_name]})
                    self.assertFalse(evaluate(gate, invalid))

    def test_accidental_or_would_be_caught(self):
        for name, gate in self.gates.items():
            with self.subTest(guard=name):
                invalid = github_context(actor_id="99")
                self.assertFalse(evaluate(gate, invalid))
                mutated = gate.replace(" && ", " || ")
                self.assertNotEqual(mutated, gate)
                self.assertTrue(
                    evaluate(mutated, invalid),
                    "the single-fact rejection would not catch an accidental OR gate",
                )


class ProtectedBuildGateTests(unittest.TestCase):
    def setUp(self):
        self.text, self.top, self.jobs = split_workflow(BUILD)

    MSI_GATE = (
        "!cancelled()",
        "(github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main' || github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/desktop-rehearsal.yml@refs/heads/main')",
        "(inputs.lane == '' || inputs.lane == 'msi')",
        "needs.linux_tar_policy.result == 'success'",
        "needs.linux_tar_policy.outputs.enabled == 'true'",
        "needs.release_admission.result == 'success'",
        "needs.release_admission.outputs.approved == 'true'",
        "needs.release_admission.outputs.run_id == github.run_id",
        "needs.release_admission.outputs.run_attempt == github.run_attempt",
        "needs.release_admission.outputs.workflow_sha == github.workflow_sha",
        "needs.release_admission.outputs.source_date_epoch != ''",
        "((needs.windows.result == 'success' && needs.reuse_payloads.result == 'skipped') || (needs.reuse_payloads.result == 'success' && needs.windows.result == 'skipped'))",
        "(needs.windows.outputs.package_payload_id || needs.reuse_payloads.outputs.windows_package_payload_id) != ''",
        "(needs.windows.outputs.package_binary_pins || needs.reuse_payloads.outputs.windows_package_binary_pins) != ''",
        "needs.inputs_windows.result == 'success'",
        "needs.inputs_windows.outputs.pins != ''",
    )

    def test_windows_msi_consumes_inputs_windows_without_environment_or_secrets(self):
        job = self.jobs["windows_msi"]
        self.assertEqual(gate_value(self.jobs, "windows_msi"),
                         " && ".join(self.MSI_GATE))
        for forbidden in (
            "environment:", "NATIVE_PIN_NAME", "NATIVE_APPROVAL_PIN",
            "secrets.", "secrets[", "toJSON(needs)", "RUNTIME_PIN",
            "INTCAD_MSI_ENVIRONMENT_PIN",
        ):
            with self.subTest(forbidden=forbidden):
                self.assertNotIn(forbidden, job)
        self.assertEqual(job.count("needs.inputs_windows.outputs.pins"), 2)
        for line in job.splitlines():
            if "needs.inputs_windows.outputs.pins" in line:
                self.assertTrue(
                    re.fullmatch(
                        r"\s+NATIVE_INPUT_PINS: "
                        r"\$\{\{ needs\.inputs_windows\.outputs\.pins \}\}",
                        line)
                    or re.fullmatch(
                        r"\s+needs\.inputs_windows\.outputs\.pins != ''(?: &&)?",
                        line),
                    line,
                )
        prepare = step_block(job, "prepare")
        self.assertIn(
            "          NATIVE_INPUT_PINS: "
            "${{ needs.inputs_windows.outputs.pins }}", prepare)
        self.assertEqual(prepare.count("needs.inputs_windows.outputs.pins"), 1)
        self.assertNotIn(
            "needs.inputs_windows.outputs.pins",
            prepare.split("        run:", 1)[1])
        self.assertIn(
            "          NATIVE_ARTIFACT_TOKEN: ${{ github.token }}", prepare)
        self.assertNotIn("INTCAD_LINUX_TAR_INPUT_PINS", job)
        readback = step_block(job, "readback")
        self.assertIn(
            "          NATIVE_ARTIFACT_TOKEN: ${{ github.token }}", readback)
        for step_id in ("stage", "upload"):
            self.assertNotIn("github.token", step_block(job, step_id))
        self.assertEqual(job.count("github.token"), 2)
        self.assertIn("inputs_windows", needs(job))

    def test_every_windows_job_control_checkout_disables_line_end_conversion(self):
        import release_workflow_rules as rules

        doc = rules.load({
            "workflows/desktop-build.yml": BUILD.read_text(encoding="utf-8"),
        })["workflows/desktop-build.yml"]
        windows = []
        for job in rules.job_names(doc):
            runs_on = doc.get(("jobs", job, "runs-on"))
            if runs_on is None or not runs_on.text.startswith("windows-"):
                continue
            windows.append(job)
            control = [
                step for step in rules.steps(doc, job)
                if (doc.get(step + ("with", "path")) is not None
                    and doc.get(step + ("with", "path")).text == "control")
            ]
            self.assertEqual(len(control), 1, job)
            env = control[0] + ("env",)
            values = {key: doc.get(env + (key,)).text
                      for key in doc.children(env)}
            self.assertEqual(values, {
                "GIT_CONFIG_COUNT": "1",
                "GIT_CONFIG_KEY_0": "core.autocrlf",
                "GIT_CONFIG_VALUE_0": "false",
            }, job)
        self.assertEqual(set(windows),
                         {"windows", "agent_windows_smoke", "windows_msi"})

    DMG_GATE = (
        "!cancelled()",
        "(github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main' || github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/desktop-rehearsal.yml@refs/heads/main')",
        "(inputs.lane == '' || inputs.lane == 'dmg')",
        "needs.admit.result == 'success'",
        "needs.linux_tar_policy.result == 'success'",
        "needs.linux_tar_policy.outputs.enabled == 'true'",
        "needs.release_admission.result == 'success'",
        "needs.release_admission.outputs.approved == 'true'",
        "needs.release_admission.outputs.run_id == github.run_id",
        "needs.release_admission.outputs.run_attempt == github.run_attempt",
        "needs.release_admission.outputs.workflow_sha == github.workflow_sha",
        "needs.release_admission.outputs.source_date_epoch != ''",
        "((needs.macos.result == 'success' && needs.reuse_payloads.result == 'skipped') || (needs.reuse_payloads.result == 'success' && needs.macos.result == 'skipped'))",
        "(needs.macos.outputs.package_payload_id || needs.reuse_payloads.outputs.macos_package_payload_id) != ''",
        "(needs.macos.outputs.package_binary_pins || needs.reuse_payloads.outputs.macos_package_binary_pins) != ''",
        "needs.inputs_macos.result == 'success'",
        "needs.inputs_macos.outputs.pins != ''",
        "needs.agent_macos.result == 'success'",
        "needs.agent_macos_smoke.result == 'success'",
    )

    def test_macos_dmg_consumes_inputs_macos_agents_and_pins(self):
        job = self.jobs["macos_dmg"]
        self.assertEqual(needs(job), [
            "linux_tar_policy", "release_admission", "macos",
            "inputs_macos", "agent_macos", "agent_macos_smoke", "admit",
            "reuse_payloads",
        ])
        self.assertEqual(gate_value(self.jobs, "macos_dmg"),
                         " && ".join(self.DMG_GATE))
        for forbidden in (
            "environment:", "NATIVE_PIN_NAME", "NATIVE_APPROVAL_PIN",
            "secrets.", "secrets[", "toJSON(needs)", "RUNTIME_PIN",
            "INTCAD_DMG_ENVIRONMENT_PIN",
        ):
            with self.subTest(forbidden=forbidden):
                self.assertNotIn(forbidden, job)
        self.assertEqual(job.count("needs.inputs_macos.outputs.pins"), 2)
        for line in job.splitlines():
            if "needs.inputs_macos.outputs.pins" in line:
                self.assertTrue(
                    re.fullmatch(
                        r"\s+NATIVE_INPUT_PINS: "
                        r"\$\{\{ needs\.inputs_macos\.outputs\.pins \}\}",
                        line)
                    or re.fullmatch(
                        r"\s+needs\.inputs_macos\.outputs\.pins != ''(?: &&)?",
                        line),
                    line,
                )
        prepare = step_block(job, "prepare")
        self.assertIn(
            "          NATIVE_INPUT_PINS: "
            "${{ needs.inputs_macos.outputs.pins }}", prepare)
        self.assertEqual(prepare.count("needs.inputs_macos.outputs.pins"), 1)
        self.assertNotIn(
            "needs.inputs_macos.outputs.pins",
            prepare.split("        run:", 1)[1])
        self.assertIn("python3 -B control/.github/release-drafts/"
                      "native_package_workflow.py dmg prepare", prepare)
        self.assertIn(
            "          NATIVE_ARTIFACT_TOKEN: ${{ github.token }}", prepare)
        self.assertIn("      - *native-source\n", job)
        for line in (
            "          ADMISSION_APPROVED: ${{ needs.release_admission.outputs.approved }}",
            "          ADMISSION_ARTIFACT_ID: ${{ needs.release_admission.outputs.artifact_id }}",
            "          ADMISSION_SOURCE_DATE_EPOCH: ${{ needs.release_admission.outputs.source_date_epoch }}",
            "          NATIVE_PACKAGE_PAYLOAD_ID: ${{ (needs.macos.outputs.package_payload_id || needs.reuse_payloads.outputs.macos_package_payload_id) }}",
            "          NATIVE_RECEIPT_ARTIFACT_ID: ${{ (needs.macos.outputs.receipt_artifact_id || needs.reuse_payloads.outputs.macos_receipt_artifact_id) }}",
            "          AGENT_ARTIFACT_ID: ${{ needs.agent_macos.outputs.artifact_id }}",
            "          SMOKE_ARTIFACT_ID: ${{ needs.agent_macos_smoke.outputs.artifact_id }}",
        ):
            self.assertIn(line, prepare)
        readback = step_block(job, "readback")
        self.assertIn(
            "          NATIVE_ARTIFACT_TOKEN: ${{ github.token }}", readback)
        for step_id in ("stage", "upload"):
            self.assertNotIn("github.token", step_block(job, step_id))
        self.assertEqual(job.count("github.token"), 2)

    def test_no_job_declares_environment_or_uses_a_secret_index(self):
        import release_workflow_rules as rules

        doc = rules.load({
            "workflows/desktop-build.yml": BUILD.read_text(encoding="utf-8"),
        })["workflows/desktop-build.yml"]
        with_environment = [
            job for job in rules.job_names(doc)
            if doc.get(("jobs", job, "environment")) is not None
        ]
        self.assertEqual(with_environment, [])
        self.assertEqual(BUILD.read_text(encoding="utf-8").count("secrets["), 0)
        for job, body in self.jobs.items():
            with self.subTest(job=job):
                self.assertNotIn("secrets[", body)
                if job == "release_admission":
                    self.assertIn(
                        "PLATFORM_EVIDENCE_TOKEN: ${{ secrets.PLATFORM_EVIDENCE_TOKEN }}",
                        body)
                    self.assertEqual(body.count("secrets."), 1)
                else:
                    self.assertNotIn("secrets.", body)
        for retired in ("intcad-linux-tarball-approval",
                        "INTCAD_RELEASE_ACCEPTANCE_PIN",
                        "_ENVIRONMENT_PIN", "release_readiness"):
            with self.subTest(retired=retired):
                self.assertNotIn(retired, BUILD.read_text(encoding="utf-8"))

    def test_native_installer_jobs_only_wait_for_their_own_build(self):
        for name, build, kind, dependencies in (
                ("windows_msi", "windows", "msi",
                 ["linux_tar_policy", "release_admission", "windows",
                  "inputs_windows", "reuse_payloads"]),
                ("macos_dmg", "macos", "dmg",
                 ["linux_tar_policy", "release_admission", "macos",
                  "inputs_macos", "agent_macos", "agent_macos_smoke",
                  "admit", "reuse_payloads"])):
            job = self.jobs[name]
            self.assertEqual(needs(job), dependencies)
            self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", gate_value(self.jobs, name))
            self.assertIn(
                f"PAYLOAD_ID: ${{{{ (needs.{build}.outputs.package_payload_id || "
                f"needs.reuse_payloads.outputs."
                f"{'windows' if kind == 'msi' else 'macos'}_package_payload_id) }}}}",
                job)
            self.assertNotIn("NATIVE_PIN_NAME", job)
            self.assertNotIn("NATIVE_APPROVAL_PIN", job)
            self.assertNotIn("environment:", job)
            for forbidden in ("secrets.", "secrets["):
                self.assertNotIn(forbidden, job)
            self.assertIn(f"native_package_workflow.py {kind} readback", job)
            self.assertNotIn("github.token", step_block(job, "stage"))
            self.assertNotIn("cargo", job)
        # The DMG lane seals the bundle ad hoc; it reports the sealed inventory.
        self.assertIn("sealed_inventory_sha256: ${{ steps.stage.outputs.sealed_inventory_sha256 }}",
                      self.jobs["macos_dmg"])

    def test_native_packaging_payload_is_default_off_and_uses_build_step_pins(self):
        windows = self.jobs["windows"]
        self.assertIn("INTCAD_NATIVE_PACKAGE_PAYLOAD: ${{ needs.linux_tar_policy.result == 'success' && "
                      "needs.linux_tar_policy.outputs.enabled == 'true' }}", windows)
        self.assertIn("if: needs.linux_tar_policy.result == 'success' && "
                      "needs.linux_tar_policy.outputs.enabled == 'true' && "
                      "steps.build.outputs.package_binary_pins != ''", windows)
        self.assertIn("- *native-payload-upload", self.jobs["macos"])
        for name in ("windows", "macos"):
            self.assertIn("package_payload_id: ${{ steps.native_payload.outputs.artifact-id }}", self.jobs[name])
            self.assertIn("package_binary_pins: ${{ steps.build.outputs.package_binary_pins }}", self.jobs[name])
            self.assertNotIn("linux_build_payload", needs(self.jobs[name]))

    def test_cache_jobs_restore_and_save_only_in_a_direct_dispatch(self):
        direct = github_context(workflow_ref=BUILD_REF, event=PRIVATE)
        for builder, (suffix, switch) in LANES.items():
            restore = "cache_restore_" + suffix
            save = "cache_save_" + suffix
            self.assertIn(restore, self.jobs)
            self.assertEqual(needs(self.jobs[restore]), ["admit", "release_admission"])
            self.assertEqual(needs(self.jobs[save]), ["admit", builder, restore])
            flag = "INTCAD_DESKTOP_CACHE_" + switch

            def allowed(job, facts, value="true", **overrides):
                return evaluate(gate_value(self.jobs, job), direct | overrides, facts,
                                variables={flag: value})
            skipped = build_contexts(release=False)
            self.assertTrue(allowed(restore, skipped))
            self.assertFalse(allowed(restore, skipped, event=SimpleNamespace(
                repository=SimpleNamespace(visibility="public"))))
            for value in ("", "false"):
                self.assertFalse(allowed(restore, skipped, value))
            # A key is written once: only a build that restored it cold saves it.
            for result, upload, state, expected in (("success", "42", "cold", True),
                    ("success", "42", "true", False), ("failure", "42", "cold", False),
                    ("success", "", "cold", False), ("success", "42", "false", False)):
                facts = skipped | {
                    builder: SimpleNamespace(result=result, outputs=SimpleNamespace(cache_handoff=upload)),
                    restore: SimpleNamespace(result="success", outputs=SimpleNamespace(available=state))}
                self.assertEqual(allowed(save, facts), expected)
                for name, overrides in (("push", {"event_name": "push"}), ("second attempt", {"run_attempt": "2"}),
                                        ("other actor", {"actor_id": "99"}), ("unprotected", {"ref_protected": False}),
                                        ("other root", {"workflow_ref": f"{REPOSITORY}/.github/workflows/other.yml"
                                                                        "@refs/heads/main"})):
                    with self.subTest(lane=suffix, save=name):
                        self.assertFalse(allowed(save, facts, **overrides))
            self.assertIn("permissions:\n      contents: read\n", self.jobs[builder])
            for forbidden in ("id-token:", "AWS_", "secrets.", "desktop_build_cache.py save", "desktop_build_cache.py restore"):
                self.assertNotIn(forbidden, self.jobs[builder])

    def test_a_release_run_restores_and_saves_no_cache(self):
        # Design W, section 4: a publishing run builds cold on every platform.
        release = github_context(event=PRIVATE)
        for builder, (suffix, switch) in LANES.items():
            restore, save = "cache_restore_" + suffix, "cache_save_" + suffix
            flag = {"INTCAD_DESKTOP_CACHE_" + switch: "true"}
            for name, facts in (("approved", build_contexts(release=True)),
                                ("skipped admission", build_contexts(release=False))):
                with self.subTest(lane=suffix, admission=name):
                    self.assertFalse(evaluate(gate_value(self.jobs, restore), release, facts, variables=flag))
                    handed = facts | {
                        builder: SimpleNamespace(result="success", outputs=SimpleNamespace(cache_handoff="42")),
                        restore: SimpleNamespace(result="success", outputs=SimpleNamespace(available="true"))}
                    self.assertFalse(evaluate(gate_value(self.jobs, save), release, handed, variables=flag))
            # Each build step that brings a snapshot in or out also names the direct root first.
            for step in ("Download the verified sccache snapshot", "Materialize the local sccache cache",
                         "Package the local sccache snapshot"):
                with self.subTest(lane=suffix, step=step):
                    condition = step_if(self.jobs[builder], step)
                    self.assertTrue(condition.startswith(f"github.workflow_ref == '{BUILD_REF}' && "), condition)
            self.assertNotIn(CALLER_REF, self.jobs[restore])
            self.assertNotIn(CALLER_REF, self.jobs[save])

    def test_cold_build_timeouts(self):
        # Design W, section 4: estimated cold builds (Linux about 60, Windows
        # about 100, macOS about 70 minutes), to be measured by the rehearsal.
        for builder, minutes in (("build", "180"), ("windows", "180"), ("macos", "150")):
            with self.subTest(builder=builder):
                self.assertEqual(field(self.jobs[builder], "timeout-minutes"), minutes)

    def test_the_linux_job_outlasts_its_sandbox_phases(self):
        # The dependency fetch, cargo metadata and cargo build limits alone
        # take 138 minutes; setup, smoke tests and uploads need the rest.
        import desktop_build_run as run

        sandbox = run.FETCH_TIMEOUT_SECONDS + run.METADATA_TIMEOUT_SECONDS + run.BUILD_TIMEOUT_SECONDS
        job = int(field(self.jobs["build"], "timeout-minutes")) * 60
        self.assertGreaterEqual(job - sandbox, 30 * 60)

    def test_cache_helper_jobs_run_on_linux(self):
        for suffix, platform in PLATFORMS.items():
            for op in ("restore", "save"):
                job = self.jobs[f"cache_{op}_{suffix}"]
                with self.subTest(job=f"cache_{op}_{suffix}"):
                    self.assertIn("    runs-on: ubuntu-22.04\n", job)
                    self.assertNotRegex(job, r"runs-on: (windows|macos)")
                    self.assertIn(
                        f"run: python3 -B control/.github/scripts/desktop_build_cache.py {op} --platform {platform}\n",
                        job)
                    self.assertNotIn("python -B", job)

    def test_cache_gates_never_run_after_a_cancellation(self):
        for suffix, _ in LANES.values():
            for job in ("cache_restore_" + suffix, "cache_save_" + suffix):
                with self.subTest(job=job):
                    gate = gate_value(self.jobs, job)
                    self.assertIn("!cancelled()", gate)
                    self.assertNotIn("always()", gate)

    def _skippable_dependency_gate_problems(self):
        """Return (skippable-by-design jobs, gate problems) from workflow text.

        A job without a status function in its ``if:`` gets GitHub's implicit
        ``success()``, which is false when any job in its transitive ``needs``
        closure was skipped. Derive the by-design skippable set from valid
        release and rehearsal runs (all jobs that do run succeed) instead of
        naming jobs: a fresh release with packaging enabled, a reuse release,
        and each rehearsal lane. These include the cache restore/save jobs,
        reuse_payloads, lane-gated jobs of other lanes, rehearsal_evidence
        and failed-policy/reuse variants. Every job whose transitive closure
        contains one must carry an explicit ``!cancelled()`` or ``always()``
        status function, and every dependency that succeeds in such a run must
        be explicitly required to have succeeded: flipping it to failure must
        make the gate false, so adding a status function stays fail-closed.
        The final evidence_gate runs on !cancelled() and checks its
        dependencies in its own step, covered by test_rehearsal_jobs.
        """
        import test_rehearsal_jobs as rehearsal_tests

        jobs = self.jobs
        release_ref = f"{REPOSITORY}/.github/workflows/desktop-release.yml@refs/heads/main"
        rehearsal_ref = f"{REPOSITORY}/.github/workflows/desktop-rehearsal.yml@refs/heads/main"
        cache_vars = {f"INTCAD_DESKTOP_CACHE_{key}": "true"
                      for key in ("LINUX", "WINDOWS", "MACOS")}
        scenarios = {
            "release": {"workflow_ref": release_ref, "lane": "", "reuse": ""},
            "reuse": {"workflow_ref": release_ref, "lane": "", "reuse": "18"},
            "rehearsal-linux": {"workflow_ref": rehearsal_ref, "lane": "linux",
                                "reuse": ""},
            "rehearsal-msi": {"workflow_ref": rehearsal_ref, "lane": "msi",
                              "reuse": ""},
            "rehearsal-dmg": {"workflow_ref": rehearsal_ref, "lane": "dmg",
                              "reuse": ""},
        }

        def evaluate_gate(name, settings, results, outputs, *,
                          failed=None):
            needs_here = tuple(rehearsal_tests.job_needs(jobs, name))
            contexts = {
                needed: SimpleNamespace(
                    result="failure" if needed == failed else results[needed],
                    outputs=rehearsal_tests.ContextOutputs(
                        outputs.get(needed, {})))
                for needed in needs_here
            }
            github = github_context(
                workflow_ref=settings["workflow_ref"],
                event_name="workflow_dispatch", event=PRIVATE)
            return evaluate(
                gate_value(jobs, name), github, contexts,
                inputs={"lane": settings["lane"],
                        "reuse_run_id": settings["reuse"]},
                variables=cache_vars, cancelled=False,
                needs_names=needs_here)

        sims, skippable = {}, set()
        for label, settings in scenarios.items():
            results, outputs = {}, {}
            for name in rehearsal_tests.topological_jobs(jobs):
                allowed = evaluate_gate(name, settings, results, outputs)
                results[name] = "success" if allowed else "skipped"
                if allowed:
                    outputs[name] = rehearsal_tests.success_outputs(
                        name, reuse=bool(settings["reuse"]))
            sims[label] = (settings, results, outputs)
            skippable.update(name for name, result in results.items()
                             if result == "skipped")

        def transitive_needs(name):
            seen, pending = set(), list(rehearsal_tests.job_needs(jobs, name))
            while pending:
                item = pending.pop()
                if item not in seen:
                    seen.add(item)
                    pending.extend(rehearsal_tests.job_needs(jobs, item))
            return seen

        problems = []
        for name in jobs:
            if not transitive_needs(name) & skippable:
                continue
            gate = gate_value(jobs, name)
            if not re.search(r"!\s*cancelled\s*\(\)|\balways\s*\(\)", gate):
                problems.append(
                    f"{name}: lacks an explicit !cancelled() or always() gate")
            if name == "evidence_gate":
                continue
            for label, (settings, results, outputs) in sims.items():
                if results.get(name) != "success":
                    continue
                for dependency in rehearsal_tests.job_needs(jobs, name):
                    if results.get(dependency) != "success":
                        continue
                    if evaluate_gate(name, settings, results, outputs,
                                     failed=dependency):
                        problems.append(
                            f"{name}: runs when required dependency "
                            f"{dependency} failed in {label}")
        return skippable, problems

    def test_skippable_dependencies_need_explicit_fail_closed_gates(self):
        skippable, problems = self._skippable_dependency_gate_problems()
        # The derivation must see the by-design skipped jobs in the workflow.
        for expected in ("cache_restore_linux_x64", "cache_save_macos_arm64",
                         "reuse_payloads", "rehearsal_evidence",
                         "agent_windows", "windows_msi"):
            with self.subTest(expected=expected):
                self.assertIn(expected, skippable)
        self.assertEqual(
            problems, [],
            "jobs with a by-design skippable dependency need an explicit "
            "status function and fail-closed result checks:\n"
            + "\n".join(problems))

    def test_direct_dispatch_restore_fails_closed(self):
        # Each case must deny: (github overrides, facts mutation, variables, cancelled)
        # - admit result "failure"; admit source_commit ""
        # - release_admission result "success" and "failure" (not skipped)
        # - event_name "push"; workflow_ref ".../other.yml@refs/heads/main"
        # - ref "refs/heads/dev"; ref_protected False; actor_id "99"; run_attempt "2"
        # - repository "fork/intcad-client"; repository_id "42"
        # - visibility "public"; switch "" and "false"; cancelled=True
        direct = github_context(workflow_ref=BUILD_REF, event=PRIVATE)
        skipped = build_contexts(release=False)
        failed_admit = {"admit": SimpleNamespace(
            result="failure", outputs=SimpleNamespace(source_commit=SOURCE))}
        empty_source = {"admit": SimpleNamespace(
            result="success", outputs=SimpleNamespace(source_commit=""))}
        for suffix, switch in LANES.values():
            flag = "INTCAD_DESKTOP_CACHE_" + switch
            gate = gate_value(self.jobs, "cache_restore_" + suffix)
            cases = {
                "failed admit": (direct, skipped | failed_admit, {}, False),
                "empty source commit": (direct, skipped | empty_source, {}, False),
                "successful admission": (direct, build_contexts(release=True), {}, False),
                "failed admission": (direct, build_contexts(release=True, result="failure"), {}, False),
                "push event": (direct | {"event_name": "push"}, skipped, {}, False),
                "other workflow ref": (direct | {
                    "workflow_ref": f"{REPOSITORY}/.github/workflows/other.yml@refs/heads/main"}, skipped, {}, False),
                "unprotected dev ref": (direct | {"ref": "refs/heads/dev"}, skipped, {}, False),
                "unprotected main": (direct | {"ref_protected": False}, skipped, {}, False),
                "other actor": (direct | {"actor_id": "99"}, skipped, {}, False),
                "second attempt": (direct | {"run_attempt": "2"}, skipped, {}, False),
                "fork repository": (direct | {"repository": "fork/intcad-client"}, skipped, {}, False),
                "other repository id": (direct | {"repository_id": "42"}, skipped, {}, False),
                "public repository": (direct | {"event": SimpleNamespace(
                    repository=SimpleNamespace(visibility="public"))}, skipped, {}, False),
                "switch unset": (direct, skipped, {flag: ""}, False),
                "switch false": (direct, skipped, {flag: "false"}, False),
                "cancelled": (direct, skipped, {}, True),
            }
            for name, (context, facts, variables, cancelled) in cases.items():
                with self.subTest(lane=suffix, case=name):
                    self.assertFalse(evaluate(gate, context, facts,
                                              cancelled=cancelled,
                                              variables={flag: "true"} | variables))

    def test_only_a_successful_cold_direct_build_packages_a_snapshot(self):
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                condition = step_if(self.jobs[builder], "Package the local sccache snapshot")
                self.assertTrue(
                    condition.startswith(f"github.workflow_ref == '{BUILD_REF}' && "), condition)
                self.assertIn("steps.build.outcome == 'success'", condition)
                # After a hit the key already holds a snapshot; nothing is packaged.
                self.assertIn(f"needs.cache_restore_{LANES[builder][0]}.outputs.available == 'cold'",
                              condition)

    def test_only_verified_handoffs_reach_helpers(self):
        for builder, (suffix, switch) in LANES.items():
            restore, save = "cache_restore_" + suffix, "cache_save_" + suffix
            lane = self.jobs[builder]
            native = self.jobs["windows"] if builder == "macos" else lane
            if builder == "macos":
                self.assertIn("- *native-build", lane)
            self.assertIn("--materialized-cache", native)
            self.assertIn("INTCAD_CACHE_RECEIPT: ${{ steps.cache_materialize.outcome == 'success' && "
                          "steps.cache_materialize.outputs.enabled == 'true' && "
                          "steps.cache_materialize.outputs.materialization || '' }}", native)
            self.assertIn("steps.build.outcome == 'success'", lane)
            self.assertIn("if: steps.cache_package.outputs.packed == 'true'", lane)
            self.assertIn(f"artifact-ids: ${{{{ needs.{restore}.outputs.snapshot_id }}}}", lane)
            self.assertIn(f"artifact-ids: ${{{{ needs.{builder}.outputs.cache_handoff }}}}", self.jobs[save])
            self.assertIn("if: steps.cache_download.outcome == 'success'", self.jobs[save])
            flag = "INTCAD_DESKTOP_CACHE_" + switch
            passed = flag + ": ${{ vars." + flag + " }}"
            self.assertEqual([self.jobs[job].count(passed) for job in (restore, builder, save)], [1, 2, 1])
            # The snapshot key names the admitted commit; the candidate never picks it.
            commit = "INTCAD_CACHE_SOURCE_COMMIT: ${{ needs.admit.outputs.source_commit }}"
            self.assertEqual([self.jobs[job].count(commit) for job in (restore, builder, save)], [1, 0, 1])
            self.assertEqual(self.text.count("INTCAD_CACHE_SOURCE_COMMIT"), 2 * len(LANES))

    def test_all_three_builders_require_the_admission_but_stay_siblings(self):
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                expected = ["admit", "release_admission", "cache_restore_" + LANES[builder][0]]
                if builder != "build":
                    expected.append("linux_tar_policy")
                self.assertEqual(needs(self.jobs[builder]), expected)
        for builder in BUILDERS:
            for sibling in BUILDERS:
                if sibling != builder:
                    with self.subTest(builder=builder, sibling=sibling):
                        self.assertNotIn(f"needs: {sibling}", self.jobs[builder])

    def test_three_builder_gates_select_their_rehearsal_lane(self):
        lanes = {"build": "linux", "windows": "msi", "macos": "dmg"}
        for builder, lane in lanes.items():
            with self.subTest(builder=builder):
                anchor, value = _field_parts(self.jobs[builder], "if")
                self.assertIsNone(anchor)
                gate = gate_value(self.jobs, builder)
                self.assertIn("!cancelled()", gate)
                self.assertIn(f"(inputs.lane == '' || inputs.lane == '{lane}')", gate)
                self.assertIn("desktop-release.yml@refs/heads/main", gate)
                self.assertIn("desktop-rehearsal.yml@refs/heads/main", gate)

    def test_direct_dispatch_keeps_its_ordinary_build_without_admission(self):
        context = github_context(workflow_ref=BUILD_REF)
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                self.assertTrue(evaluate(
                    gate_value(self.jobs, builder), context, build_contexts(release=False),
                ))

    def test_release_builder_requires_the_same_run_approved_admission(self):
        context = github_context(event_name="workflow_dispatch")
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                self.assertTrue(evaluate(
                    gate_value(self.jobs, builder), context, build_contexts(release=True),
                ))

    def test_builders_fail_closed_on_missing_failed_or_mismatched_admission(self):
        context = github_context(event_name="workflow_dispatch")
        scenarios = {
            "skipped admission": build_contexts(release=False),
            "failed admission": build_contexts(release=True, result="failure"),
            "unapproved admission": build_contexts(release=True, approved="false"),
            "different run": build_contexts(release=True, run_id="18"),
            "different attempt": build_contexts(release=True, run_attempt="2"),
            "different workflow revision": build_contexts(release=True, workflow_sha="b" * 40),
            "different source revision": build_contexts(release=True, source_revision="b" * 40),
            "failed base admission": {
                "admit": SimpleNamespace(
                    result="failure", outputs=SimpleNamespace(source_commit=SOURCE),
                ),
                "release_admission": admission(),
            },
            "second attempt": build_contexts(release=True),
            "cancelled": build_contexts(release=True),
        }
        for builder in BUILDERS:
            gate = gate_value(self.jobs, builder)
            for name, gate_contexts in scenarios.items():
                with self.subTest(builder=builder, scenario=name):
                    self.assertFalse(evaluate(
                        gate,
                        context | ({"run_attempt": "2"} if name == "second attempt" else {}),
                        gate_contexts,
                        cancelled=name == "cancelled",
                    ))

    def test_accidental_or_would_be_caught_in_the_build_gate(self):
        context = github_context(event_name="workflow_dispatch")
        invalid = build_contexts(release=True, approved="false")
        for builder in BUILDERS:
            gate = gate_value(self.jobs, builder)
            with self.subTest(builder=builder):
                self.assertFalse(evaluate(gate, context, invalid))
                mutated = gate.replace(" && ", " || ")
                self.assertNotEqual(mutated, gate)
                self.assertTrue(
                    evaluate(mutated, context, invalid),
                    "the failing-admission case would not catch an accidental OR gate",
                )

    def test_direct_builds_never_reuse_a_successful_release_admission(self):
        context = github_context(workflow_ref=BUILD_REF)
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                self.assertFalse(evaluate(
                    gate_value(self.jobs, builder), context, build_contexts(release=True),
                ))

    def test_concurrency_keeps_pending_runs_in_one_serialized_group(self):
        # Configuration only: the hosted scheduler is not enforced locally.
        concurrency = self.top.split("\nconcurrency:\n", 1)[1]
        self.assertIn("queue: max", concurrency)
        self.assertIn("cancel-in-progress: false", concurrency)
        self.assertEqual(concurrency.count("'int1501-protected-desktop-build'"), 1)

    def test_concurrency_group_behavior_keeps_both_roots_in_one_shared_group(self):
        group = concurrency_group(self.top)
        context = github_context(event_name="workflow_dispatch")
        self.assertEqual(
            resolve(group, context | {"workflow_ref": BUILD_REF}), SHARED_GROUP,
        )
        self.assertEqual(
            resolve(group, context | {"workflow_ref": CALLER_REF}), SHARED_GROUP,
        )
        for field_name in (
            "event_name", "repository", "repository_id", "ref", "ref_protected",
            "actor_id", "run_attempt",
        ):
            with self.subTest(field=field_name):
                invalid = context | {field_name: INVALID_FACT[field_name]}
                self.assertEqual(
                    resolve(group, invalid),
                    f"int1501-ineligible-{RUN_ID}-{invalid['run_attempt']}",
                )

    def test_concurrency_group_regression_catches_split_with_same_literal_count(self):
        group = concurrency_group(self.top)
        literal = "'int1501-protected-desktop-build'"
        self.assertEqual(group.count(literal), 1)
        context = github_context(event_name="workflow_dispatch")
        direct = context | {"workflow_ref": BUILD_REF}
        release = context | {"workflow_ref": CALLER_REF}
        mutated = group.replace(
            literal,
            f"(github.workflow_ref == '{BUILD_REF}' && {literal} || "
            "'int1501-protected-desktop-build-release')",
        )
        # A literal-count check still passes for this split regression.
        self.assertEqual(mutated.count(literal), 1)
        self.assertEqual(resolve(mutated, direct), SHARED_GROUP)
        self.assertNotEqual(resolve(mutated, release), SHARED_GROUP)

    def test_only_default_off_tar_path_is_wired_into_the_shared_build(self):
        call = self.top.split("\n  workflow_call:\n", 1)[1]
        self.assertIn(
            "    inputs:\n"
            "      reuse_run_id:\n"
            "        description: Prior protected release run ID whose "
            "verified payloads are reused\n"
            "        required: false\n"
            "        type: string\n"
            "        default: ''\n"
            "      lane:\n",
            call)
        self.assertNotIn("package_linux_tarball", self.text)
        self.assertEqual(
            set(re.findall(r"inputs\.([a-z0-9_]+)", self.text)),
            {"reuse_run_id", "lane"})
        for job in ("linux_tar_policy", "linux_tar_input", "linux_build_payload",
                    "linux_tar", "linux_arch", "linux_flatpak"):
            with self.subTest(job=job):
                self.assertIn(job, self.jobs)
        for forbidden in (
            "package_linux_tarball", "cargo package", "cargo publish",
            "dpkg-deb", "rpmbuild", "appimagetool", "makepkg", "flatpak-builder",
            "upload release", "gh release", "softprops/action-gh-release",
            "aws-actions",
        ):
            with self.subTest(forbidden=forbidden):
                self.assertNotIn(forbidden, self.text)
        trusted = {f"cache_{phase}_{suffix}" for suffix, _ in LANES.values() for phase in ("restore", "save")}
        self.assertEqual({job for job, block in self.jobs.items() if "id-token:" in block}, trusted)
        self.assertEqual(set(re.findall(r"vars\.(\w+)", self.text)),
                         {"INTCAD_DESKTOP_CACHE_" + key for _, key in LANES.values()})
        for job in trusted:
            self.assertIn("permissions:\n      contents: read\n      id-token: write\n", self.jobs[job])
            self.assertNotIn("path: candidate", self.jobs[job])
        caller_text = CALLER.read_text(encoding="utf-8")
        self.assertNotIn("package_linux_tarball", caller_text)
        for forbidden in ("upload-artifact", "gh release", "cargo package", ".deb", ".rpm"):
            with self.subTest(caller=forbidden):
                self.assertNotIn(forbidden, caller_text)


if __name__ == "__main__":
    unittest.main(verbosity=2)
