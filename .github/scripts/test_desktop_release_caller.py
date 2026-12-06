"""Static contract for the manual protected release caller and build gate.

These checks read workflow text only. They do not dispatch, call, package,
upload, or read a credential.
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
SOURCE = "628ad5cf3336213f5859f098e184078a6e1da869"
WORKFLOW_SHA = "a" * 40
BUILDERS = ("build", "windows", "macos")


def split_workflow(path):
    text = path.read_text(encoding="utf-8")
    top, body = text.split("\njobs:\n", 1)
    parts = re.split(r"^  ([a-z][a-z0-9_-]*):\n", body, flags=re.M)
    return text, top, dict(zip(parts[1::2], parts[2::2]))


def folded_field(block, name, indent="    "):
    lines = block.splitlines()
    pattern = re.compile(rf"{re.escape(indent)}{re.escape(name)}: ?(.*)")
    for index, line in enumerate(lines):
        match = pattern.fullmatch(line)
        if not match:
            continue
        value = match.group(1).strip()
        if value not in (">", ">-", "|", "|-"):
            return value
        parts = []
        for follow in lines[index + 1:]:
            if not follow.strip():
                continue
            if re.fullmatch(rf"{re.escape(indent)}[A-Za-z_][A-Za-z0-9_]*:.*", follow):
                break
            if not follow.startswith(indent + "  "):
                break
            parts.append(follow.strip())
        return " ".join(parts)
    raise AssertionError(f"missing field {name}")


def needs(job):
    value = folded_field(job, "needs")
    if value.startswith("[") and value.endswith("]"):
        return [item.strip() for item in value[1:-1].split(",") if item.strip()]
    return [value]


class _EmptyOutputs:
    def __getattr__(self, _name):
        return ""


def translate(expression):
    """Translate the GitHub expression subset used by the build gates."""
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


def evaluate(condition, github, contexts, *, cancelled=False):
    namespace = {
        "github": SimpleNamespace(**github),
        "needs": SimpleNamespace(**contexts),
        "cancelled": lambda: cancelled,
        "__builtins__": {},
    }
    return bool(eval(translate(condition), namespace))


def admission(*, result="success", approved="true", run_id="17",
              run_attempt="1", workflow_sha=WORKFLOW_SHA,
              source_revision=SOURCE):
    return SimpleNamespace(result=result, outputs=SimpleNamespace(
        approved=approved,
        run_id=run_id,
        run_attempt=run_attempt,
        workflow_sha=workflow_sha,
        source_revision=source_revision,
    ))


def contexts(*, release, result="success", approved="true", run_id="17",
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
    return {"admit": admitted, "release_admission": gate}


class ProtectedReleaseCallerTests(unittest.TestCase):
    def setUp(self):
        self.text, self.top, self.jobs = split_workflow(CALLER)

    def test_caller_is_manual_only_with_no_dispatch_inputs(self):
        self.assertIn("\non:\n  workflow_dispatch:\n", self.text)
        for forbidden in ("workflow_call:", "workflow_run:", "push:",
                          "pull_request:", "schedule:", "repository_dispatch:"):
            with self.subTest(trigger=forbidden):
                self.assertNotIn(forbidden, self.top)
        self.assertNotIn("inputs:", self.top)
        self.assertNotIn("${{ inputs.", self.text)
        self.assertNotIn("with:", self.text)

    def test_caller_is_the_exact_protected_main_identity(self):
        self.assertEqual(set(self.jobs), {"qualify"})
        gate = folded_field(self.jobs["qualify"], "if")
        for expected in (
            "github.event_name == 'workflow_dispatch'",
            f"github.workflow_ref == '{CALLER_REF}'",
            f"github.repository == '{REPOSITORY}'",
            f"github.repository_id == '{REPOSITORY_ID}'",
            "github.ref == 'refs/heads/main'",
            "github.ref_protected",
            f"github.actor_id == '{ACTOR_ID}'",
            "github.run_attempt == '1'",
        ):
            with self.subTest(guard=expected):
                self.assertIn(expected, gate)

    def test_caller_makes_one_same_revision_local_call(self):
        uses = re.findall(r"^\s+uses: (.+)$", self.text, flags=re.M)
        self.assertEqual(uses, ["./.github/workflows/desktop-build.yml"])
        self.assertNotIn("steps:", self.jobs["qualify"])
        self.assertNotIn("runs-on:", self.jobs["qualify"])

    def test_caller_passes_only_one_named_secret_without_inheritance(self):
        secrets = re.findall(r"secrets\.([A-Za-z_][A-Za-z0-9_]*)", self.text)
        self.assertEqual(secrets, ["PLATFORM_EVIDENCE_TOKEN"])
        self.assertIn(
            "    secrets:\n"
            "      PLATFORM_EVIDENCE_TOKEN: ${{ secrets.PLATFORM_EVIDENCE_TOKEN }}\n",
            self.jobs["qualify"],
        )
        self.assertNotIn("secrets: inherit", self.text)
        self.assertIsNone(re.search(r"gh[pousr]_[A-Za-z0-9]{20,}|github_pat_", self.text))

    def test_caller_permissions_are_read_only_but_cover_nested_readback(self):
        self.assertIn("permissions:\n  contents: read\n", self.top)
        self.assertIn(
            "    permissions:\n"
            "      actions: read\n"
            "      contents: read\n",
            self.jobs["qualify"],
        )
        self.assertNotIn("id-token", self.text)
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


class ProtectedBuildGateTests(unittest.TestCase):
    def setUp(self):
        self.text, self.top, self.jobs = split_workflow(BUILD)

    def test_all_three_builders_require_the_admission_but_stay_siblings(self):
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                self.assertEqual(needs(self.jobs[builder]), ["admit", "release_admission"])
        for builder in BUILDERS:
            for sibling in BUILDERS:
                if sibling != builder:
                    with self.subTest(builder=builder, sibling=sibling):
                        self.assertNotIn(f"needs: {sibling}", self.jobs[builder])

    def test_builder_gate_names_both_flows_and_the_approved_same_run(self):
        for builder in BUILDERS:
            gate = folded_field(self.jobs[builder], "if")
            with self.subTest(builder=builder):
                for expected in (
                    "!cancelled()",
                    "needs.admit.result == 'success'",
                    "github.run_attempt == '1'",
                    f"github.workflow_ref == '{BUILD_REF}'",
                    "needs.release_admission.result == 'skipped'",
                    f"github.workflow_ref == '{CALLER_REF}'",
                    "needs.release_admission.result == 'success'",
                    "needs.release_admission.outputs.approved == 'true'",
                    "needs.release_admission.outputs.run_id == github.run_id",
                    "needs.release_admission.outputs.run_attempt == github.run_attempt",
                    "needs.release_admission.outputs.workflow_sha == github.workflow_sha",
                    "needs.release_admission.outputs.source_revision == "
                    "needs.admit.outputs.source_commit",
                ):
                    self.assertIn(expected, gate)

    def test_direct_dispatch_keeps_its_ordinary_build_without_admission(self):
        github = {
            "event_name": "workflow_dispatch",
            "workflow_ref": BUILD_REF,
            "run_attempt": "1",
            "run_id": "17",
            "workflow_sha": WORKFLOW_SHA,
        }
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                self.assertTrue(evaluate(
                    folded_field(self.jobs[builder], "if"), github,
                    contexts(release=False),
                ))

    def test_release_builder_requires_the_same_run_approved_admission(self):
        github = {
            "event_name": "workflow_call",
            "workflow_ref": CALLER_REF,
            "run_attempt": "1",
            "run_id": "17",
            "workflow_sha": WORKFLOW_SHA,
        }
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                self.assertTrue(evaluate(
                    folded_field(self.jobs[builder], "if"), github,
                    contexts(release=True),
                ))

    def test_builders_fail_closed_on_missing_failed_or_mismatched_admission(self):
        release_github = {
            "event_name": "workflow_call",
            "workflow_ref": CALLER_REF,
            "run_attempt": "1",
            "run_id": "17",
            "workflow_sha": WORKFLOW_SHA,
        }
        scenarios = {
            "skipped admission": (release_github, contexts(release=False)),
            "failed admission": (release_github, contexts(release=True, result="failure")),
            "unapproved admission": (release_github, contexts(release=True, approved="false")),
            "different run": (release_github, contexts(release=True, run_id="18")),
            "different attempt": (release_github, contexts(release=True, run_attempt="2")),
            "different workflow revision": (
                release_github, contexts(release=True, workflow_sha="b" * 40),
            ),
            "different source revision": (
                release_github, contexts(release=True, source_revision="b" * 40),
            ),
            "failed base admission": (
                release_github,
                {"admit": SimpleNamespace(
                    result="failure", outputs=SimpleNamespace(source_commit=SOURCE),
                ), "release_admission": admission()},
            ),
            "second attempt": (
                release_github | {"run_attempt": "2"}, contexts(release=True),
            ),
            "cancelled": (release_github, contexts(release=True)),
        }
        for builder in BUILDERS:
            gate = folded_field(self.jobs[builder], "if")
            for name, (github, gate_contexts) in scenarios.items():
                with self.subTest(builder=builder, scenario=name):
                    self.assertFalse(evaluate(
                        gate, github, gate_contexts,
                        cancelled=name == "cancelled",
                    ))

    def test_direct_builds_never_reuse_a_successful_release_admission(self):
        github = {
            "event_name": "workflow_dispatch",
            "workflow_ref": BUILD_REF,
            "run_attempt": "1",
            "run_id": "17",
            "workflow_sha": WORKFLOW_SHA,
        }
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                self.assertFalse(evaluate(
                    folded_field(self.jobs[builder], "if"), github,
                    contexts(release=True),
                ))

    def test_tarball_path_is_default_off_and_never_enabled_by_the_caller(self):
        call = self.top.split("\n  workflow_call:\n", 1)[1]
        inputs = call.split("    inputs:\n", 1)[1].split("    secrets:\n", 1)[0]
        self.assertIn("      package_linux_tarball:\n", inputs)
        self.assertIn("        required: false\n", inputs)
        self.assertIn("        type: boolean\n", inputs)
        self.assertIn("        default: false\n", inputs)
        for job in ("linux_tar_policy", "linux_tar_input"):
            with self.subTest(job=job):
                gate = folded_field(self.jobs[job], "if")
                self.assertIn("inputs.package_linux_tarball == true", gate)
        self.assertIn(
            "needs.linux_tar_policy.outputs.enabled == 'true'",
            folded_field(self.jobs["linux_tar_input"], "if"),
        )
        self.assertNotIn("vars.", self.text)
        caller_text = CALLER.read_text(encoding="utf-8")
        self.assertNotIn("package_linux_tarball", caller_text)


if __name__ == "__main__":
    unittest.main(verbosity=2)
