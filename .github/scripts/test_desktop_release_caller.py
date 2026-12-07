"""Contract for the manual release caller and the shared build gate.

These checks read and evaluate workflow text. One effective-permission model
also calls the offline credential parser with a reconstructed environment to
show that the cache path is inert when the caller grant is absent. Nothing
here runs GitHub Actions, enforces hosted permissions or the hosted scheduler,
dispatches, uploads, packages, or reads a real credential. Concurrency
configuration is inspected only; its live queueing behavior is a hosted
property.
"""

from contextlib import redirect_stdout
import io
from pathlib import Path
import re
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import desktop_build_cache as cache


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
BUILDERS = ("build", "windows", "macos")
TRUSTED_CACHE_JOBS = (
    "cache_restore_linux_x64", "cache_restore_windows_x64",
    "cache_restore_macos_arm64", "cache_save_linux_x64",
    "cache_save_windows_x64", "cache_save_macos_arm64",
)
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


def permission_scopes(block, indent="    "):
    """Read one literal ``permissions:`` mapping from a workflow block."""
    match = re.search(
        rf"^{indent}permissions:\n((?:{indent}  [a-z-]+: (?:read|write)\n)+)",
        block,
        flags=re.M,
    )
    if match is None:
        return {}
    scopes = {}
    for line in match.group(1).splitlines():
        name, value = line.strip().split(": ", 1)
        scopes[name] = value
    return scopes


def effective_oidc(caller_permissions, called_permissions):
    """GitHub intersects caller and called permissions; OIDC needs both write.

    Text-level model only: a called workflow can never elevate the token it
    receives from the caller. Hosted permission evaluation is not exercised.
    """
    return (
        caller_permissions.get("id-token") == "write"
        and called_permissions.get("id-token") == "write"
    )


def step_environment(block):
    """Collect every literal step-level ``env:`` mapping in a job block."""
    values = {}
    for match in re.finditer(
        r"^        env:\n((?:          [^\n]*\n)+)", block, flags=re.M,
    ):
        for line in match.group(1).splitlines():
            content = line.strip()
            if not content or content.startswith("#") or ":" not in content:
                continue
            name, _, value = content.partition(":")
            values[name.strip()] = value.strip()
    return values


def read_output(path):
    values = {}
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        name, separator, value = line.partition("=")
        if separator:
            values[name] = value
    return values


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


def evaluate(condition, github, contexts=None, *, cancelled=False):
    namespace = {
        "github": SimpleNamespace(**github),
        "needs": SimpleNamespace(**(contexts or {})),
        "cancelled": lambda: cancelled,
        "__builtins__": {},
    }
    return bool(eval(translate(condition), namespace))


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

    def test_caller_permissions_grant_oidc_only_to_the_step_free_job(self):
        self.assertIn("permissions:\n  contents: read\n", self.top)
        self.assertIn(
            "    permissions:\n"
            "      actions: read\n"
            "      contents: read\n"
            "      id-token: write\n",
            self.jobs["qualify"],
        )
        # The only OIDC grant is on the caller's one reusable-call job, which
        # has no step of its own where a token could be used.
        self.assertEqual(self.text.count("id-token"), 1)
        self.assertNotIn("steps:", self.jobs["qualify"])
        self.assertNotIn("runs-on:", self.jobs["qualify"])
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


class BuildOidcScopeTests(unittest.TestCase):
    """Text-level model of caller/called permission intersection.

    These tests do not run GitHub Actions or claim hosted behavior. They check
    that OIDC is declared only where the reviewed cache path needs it, and that
    the credential path is inert when the caller grant is absent.
    """

    def setUp(self):
        _, _, self.caller_jobs = split_workflow(CALLER)
        self.build_text, _, self.build_jobs = split_workflow(BUILD)

    def test_build_oidc_is_confined_to_the_trusted_cache_jobs(self):
        granted = {
            name for name, job in self.build_jobs.items()
            if "id-token: write" in job
        }
        self.assertEqual(granted, set(TRUSTED_CACHE_JOBS))
        self.assertEqual(self.build_text.count("id-token"), len(TRUSTED_CACHE_JOBS))
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                job = self.build_jobs[builder]
                self.assertIn("permissions:\n      contents: read\n", job)
                self.assertNotIn("id-token", job)
                self.assertNotIn("ACTIONS_ID_TOKEN", job)
                self.assertNotIn("AWS_", job)

    def test_candidate_build_job_and_step_environments_gain_no_oidc_or_aws(self):
        forbidden = (
            "ACTIONS_ID_TOKEN_REQUEST_URL", "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
            "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN",
        )
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                job = self.build_jobs[builder]
                environment = step_environment(job)
                for name in forbidden:
                    self.assertNotIn(name, environment)
                for name in environment:
                    self.assertNotIn("AWS_", name)
                    self.assertNotIn("ACTIONS_ID_TOKEN", name)

    def test_effective_oidc_needs_the_caller_and_called_write_grant(self):
        caller = permission_scopes(self.caller_jobs["qualify"])
        self.assertTrue(effective_oidc(caller, permission_scopes(
            self.build_jobs["cache_restore_linux_x64"],
        )))
        without_caller_grant = dict(caller)
        without_caller_grant.pop("id-token")
        self.assertIn("id-token: write", self.build_jobs["cache_restore_linux_x64"])
        self.assertFalse(effective_oidc(
            without_caller_grant,
            permission_scopes(self.build_jobs["cache_restore_linux_x64"]),
        ))

    def test_oidc_is_functional_only_with_the_caller_grant(self):
        platform = "linux-x64"
        caller = permission_scopes(self.caller_jobs["qualify"])
        called = permission_scopes(self.build_jobs["cache_restore_linux_x64"])
        granted = effective_oidc(caller, called)
        self.assertTrue(granted)

        environment = {
            cache.SWITCHES[platform]: "true",
            "ACTIONS_ID_TOKEN_REQUEST_URL": (
                "https://token.actions.githubusercontent.com/actions/"
                "oidc?api-version=2.0"
            ),
            "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "oidc-request-token",
        }
        request = cache._oidc_request(environment)
        self.assertTrue(request.full_url.endswith(
            f"audience={cache.AUDIENCE}",
        ))
        with patch.object(cache, "_oidc_token", return_value="token") as token, \
                patch.object(cache, "_sts_credentials",
                             return_value={
                                 "AWS_ACCESS_KEY_ID": "access",
                                 "AWS_SECRET_ACCESS_KEY": "secret",
                                 "AWS_SESSION_TOKEN": "session",
                             }) as sts:
            self.assertEqual(
                set(cache._exchange_session(environment, platform)),
                {"AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN"},
            )
        token.assert_called_once()
        sts.assert_called_once()

        without_caller_grant = dict(caller)
        without_caller_grant.pop("id-token")
        self.assertFalse(effective_oidc(without_caller_grant, called))
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / "output"
            output.write_text("", encoding="utf-8")
            environ = {
                cache.SWITCHES[platform]: "true",
                "RUNNER_TEMP": str(root),
                "GITHUB_OUTPUT": str(output),
            }
            with self.assertRaises(cache.CacheError):
                cache._oidc_request(environ)
            with patch.object(cache, "_s3_connection",
                              side_effect=AssertionError("network")), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertFalse(
                    cache.restore_from_environment(environ, platform)
                )
            self.assertEqual(stdout.getvalue().strip(), cache.SNAPSHOT_FALLBACK_LINE)
            self.assertEqual(read_output(output), {"available": "false"})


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

    def test_all_three_builders_require_the_admission_but_stay_siblings(self):
        cache_restore = {
            "build": "cache_restore_linux_x64",
            "windows": "cache_restore_windows_x64",
            "macos": "cache_restore_macos_arm64",
        }
        for builder in BUILDERS:
            with self.subTest(builder=builder):
                self.assertEqual(
                    needs(self.jobs[builder]),
                    ["admit", "release_admission", cache_restore[builder]],
                )
        for builder in BUILDERS:
            for sibling in BUILDERS:
                if sibling != builder:
                    with self.subTest(builder=builder, sibling=sibling):
                        self.assertNotIn(f"needs: {sibling}", self.jobs[builder])

    def test_all_three_builder_gates_share_one_yaml_anchor(self):
        anchor, build_gate = _field_parts(self.jobs["build"], "if")
        self.assertEqual(anchor, "build_gate")
        for builder in ("windows", "macos"):
            with self.subTest(builder=builder):
                sibling_anchor, value = _field_parts(self.jobs[builder], "if")
                self.assertIsNone(sibling_anchor)
                self.assertEqual(value, "*build_gate")
                self.assertEqual(gate_value(self.jobs, builder), build_gate)
        self.assertIn("!cancelled()", build_gate)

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

    def test_tarball_path_is_default_off_and_never_enabled_by_the_caller(self):
        call = self.top.split("\n  workflow_call:\n", 1)[1]
        inputs = call.split("    inputs:\n", 1)[1].split("    secrets:\n", 1)[0]
        self.assertIn("      package_linux_tarball:\n", inputs)
        self.assertIn("        required: false\n", inputs)
        self.assertIn("        type: boolean\n", inputs)
        self.assertIn("        default: false\n", inputs)
        for job in ("linux_tar_policy", "linux_tar_input"):
            with self.subTest(job=job):
                self.assertIn("inputs.package_linux_tarball == true", gate_value(self.jobs, job))
        self.assertIn(
            "needs.linux_tar_policy.outputs.enabled == 'true'",
            gate_value(self.jobs, "linux_tar_input"),
        )
        # The cache switches are the only vars.* consumers. The tarball path
        # remains independent of repository variables and of the caller.
        for job in ("linux_tar_policy", "linux_tar_input"):
            with self.subTest(vars_job=job):
                self.assertNotIn("vars.", gate_value(self.jobs, job))
        self.assertNotIn("vars.package_linux_tarball", self.text)
        caller_text = CALLER.read_text(encoding="utf-8")
        self.assertNotIn("package_linux_tarball", caller_text)


if __name__ == "__main__":
    unittest.main(verbosity=2)
