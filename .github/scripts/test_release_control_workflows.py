"""Repository-wide workflow rules for the release path, and the control tests.

These checks read workflow text only. They do not run GitHub Actions or read
an environment, a secret or a cache. They hold three rules of the protected
release run (design W, sections 3, 4 and 8):

- at most two jobs, each named in ``release_workflow_rules``, reference the
  ``release-signing`` environment; every environment is a literal name, and
  no workflow calls a signing workflow;
- no job restores or saves through a GitHub Actions cache, because release
  builds are cold;
- ``release-control-tests.yml`` runs the unit suites with ``contents: read``
  and no secret, no environment and no cache.

The rules parse a strict subset of YAML and refuse any other form, so a
workflow cannot hide an environment or a cache step from them.
"""

from pathlib import Path
import re
import unittest

import release_workflow_rules as rules
from release_workflow_rules import Refused


GITHUB = Path(__file__).resolve().parents[1]
CONTROL = GITHUB / "workflows/release-control-tests.yml"
VERIFY = "workflows/verify-release-secrets.yml"
PROBE = "workflows/probe.yml"
PILOT = "workflows/client-cache-pilot.yml"
INSTALL = "Install the pinned cache SDK"
PINNED = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}")
SUITES = (".github/release-drafts", ".github/scripts")


def job(body, name="other", indent=4):
    """One job named ``name`` whose lines are ``body`` at ``indent`` spaces."""
    lines = [" " * indent + line if line else "" for line in body.split("\n")]
    return f"  {name}:\n" + "\n".join(lines) + "\n"


def workflow(*jobs, on="workflow_dispatch:\n", top=""):
    return f"name: probe\non:\n  {on}permissions: {{}}\n{top}jobs:\n" + "".join(jobs)


def signing(texts):
    return rules.signing_jobs(rules.load(texts))


def caches(texts):
    return rules.cache_jobs(rules.load(texts))


VERIFY_JOB = job("runs-on: ubuntu-24.04\nenvironment: release-signing\nsteps:\n  - run: true",
                 name="verify")


class RepositoryTests(unittest.TestCase):
    def setUp(self):
        self.texts = rules.repository()
        self.docs = rules.load(self.texts)

    def test_every_workflow_is_read(self):
        names = set(self.texts)
        self.assertIn(VERIFY, names)
        self.assertIn("workflows/desktop-build.yml", names)
        self.assertIn("release-drafts/desktop-release.yml", names)
        self.assertEqual(set(self.docs), names)

    def test_at_most_two_named_jobs_reference_release_signing(self):
        found = rules.signing_jobs(self.docs)
        self.assertLessEqual(found, rules.SIGNING_JOBS, "unlisted job references release-signing")
        self.assertLessEqual(len(found), 2)
        self.assertIn((VERIFY, "verify"), found, "the rule no longer sees the known reference")

    def test_no_job_uses_a_cache(self):
        self.assertEqual(rules.cache_jobs(self.docs) - rules.CACHE_JOBS, set(),
                         "release runs build cold; list a non-release exception in CACHE_JOBS")
        self.assertEqual(rules.CACHE_JOBS, frozenset(), "an exception must not name a release job")

    def test_release_build_and_caller_declare_no_environment(self):
        declared = rules.environment_jobs(self.docs)
        for workflow in ("workflows/desktop-build.yml",
                         "workflows/desktop-release.yml"):
            with self.subTest(workflow=workflow):
                self.assertEqual(
                    {job for name, job in declared if name == workflow}, set())
        self.assertEqual(
            {name for name, _ in declared} - {
                "workflows/verify-release-secrets.yml",
                "workflows/release-publish.yml",
            }, set())

    def test_no_workflow_mentions_the_retired_approval_gate(self):
        self.assertEqual(rules.retired_approval_mentions(self.texts), set())

    def test_signing_allowlist_is_exactly_the_two_design_pairs(self):
        self.assertEqual(rules.SIGNING_JOBS, frozenset({
            (VERIFY, "verify"),
            ("workflows/release-publish.yml", "publish"),
        }))
        self.assertLessEqual(rules.signing_jobs(self.docs), rules.SIGNING_JOBS)

    def test_release_jobs_read_only_the_allowed_credentials(self):
        rules.check_secret_reads(self.docs)
        reads = rules.secret_reads(self.docs)
        build = "workflows/desktop-build.yml"
        caller = "workflows/desktop-release.yml"
        publish = "workflows/release-publish.yml"
        self.assertEqual(
            reads[build, "release_admission"],
            {"secrets.PLATFORM_EVIDENCE_TOKEN"})
        self.assertEqual(
            reads[caller, "qualify"],
            {"secrets.PLATFORM_EVIDENCE_TOKEN"})
        self.assertEqual(
            reads[caller, "publish"], {
                "secrets.MINISIGN_SECRET_KEY",
                "secrets.MINISIGN_PASSWORD",
                "secrets.RELEASE_APP_PRIVATE_KEY",
            })
        self.assertEqual(
            reads["workflows/desktop-rehearsal.yml", "qualify"],
            {"secrets.PLATFORM_EVIDENCE_TOKEN"})
        self.assertNotIn((caller, "publish_preflight"), reads)
        self.assertEqual(
            reads[publish, "publish"], {
                "secrets.MINISIGN_SECRET_KEY",
                "secrets.MINISIGN_PASSWORD",
                "secrets.RELEASE_APP_PRIVATE_KEY",
            })
        verify = "workflows/verify-release-secrets.yml"
        self.assertIn(verify, rules.SECRET_WORKFLOWS)
        self.assertEqual(
            reads[verify, "verify"], {
                "secrets.MINISIGN_SECRET_KEY",
                "secrets.MINISIGN_PASSWORD",
                "secrets.RELEASE_APP_PRIVATE_KEY",
            })
        rehearsal_name = "workflows/desktop-rehearsal.yml"
        self.assertEqual(
            {name for name, _ in reads
             if name in (build, caller, rehearsal_name, publish, verify)},
            {build, caller, rehearsal_name, publish, verify})
        self.assertEqual(rules.unclassified_secret_reads(self.docs), set())
        self.assertNotIn("RELEASE_APP_ID", self.texts[verify])
        for name in (build, caller, publish, verify):
            self.assertNotIn("secrets[", self.texts[name])


class SigningRuleTests(unittest.TestCase):
    def assert_refused(self, texts):
        with self.assertRaises(Refused):
            signing(texts)

    def test_every_literal_form_of_the_name_is_seen(self):
        for label, body in {
            "plain": "environment: release-signing",
            "single-quoted": "environment: 'release-signing'",
            "double-quoted": 'environment: "release-signing"',
            "commented": "environment: release-signing # why",
            "mapping": "environment:\n  name: release-signing\n  url: https://example.invalid",
            "other case": "environment: Release-Signing",
            "reusable input": "uses: ./.github/workflows/desktop-build.yml\nwith:\n  target: release-signing",
        }.items():
            with self.subTest(form=label):
                text = workflow(job("runs-on: x\n" + body))
                self.assertEqual(signing({PROBE: text}), {(PROBE, "other")})

    def test_job_body_indent_is_taken_from_its_first_line(self):
        for indent in (3, 4, 6, 8):
            with self.subTest(indent=indent):
                text = workflow(job("runs-on: x\nenvironment: release-signing", indent=indent))
                self.assertEqual(signing({PROBE: text}), {(PROBE, "other")})
                self.assert_refused({PROBE: workflow(job("runs-on: x\nenvironment: ${{ vars.X }}",
                                                         indent=indent))})

    def test_an_environment_is_one_literal_name(self):
        for label, body in {
            "escaped": 'environment: "release\\x2dsigning"',
            "line break": 'environment: "release-\\\n  signing"',
            "expression": "environment: ${{ vars.X }}",
            "quoted expression": "environment: '${{ vars.X }}'",
            "folded name": "environment:\n  name: >-\n    ${{ vars.X }}",
            "literal name": "environment:\n  name: |\n    release-signing",
            "folded": "environment: >-\n  release-signing",
            "alias": "environment: *e",
            "anchor": "environment: &e release-signing",
            "flow mapping": "environment: { name: release-signing }",
            "flow sequence": "environment: [release-signing]",
            "tag": "environment: !!str release-signing",
            "empty": "environment:",
            "mapping without a name": "environment:\n  url: https://example.invalid",
            "unknown key": "environment:\n  name: production\n  other: release-signing",
            "plain with spaces": "environment: release signing",
        }.items():
            with self.subTest(form=label):
                self.assert_refused({PROBE: workflow(job("runs-on: x\n" + body))})

    def test_an_alias_cannot_carry_the_allowed_environment(self):
        anchored = job("runs-on: x\nenvironment: &e release-signing", name="verify")
        self.assert_refused({VERIFY: workflow(anchored, job("runs-on: x\nenvironment: *e"))})
        # No environment is read through an alias, even a copy of a whole job.
        whole = "  verify: &v\n    runs-on: x\n    environment: release-signing\n  other: *v\n"
        self.assert_refused({VERIFY: workflow(whole)})
        merged = "  verify: &v\n    runs-on: x\n    environment: release-signing\n  other:\n    <<: *v\n"
        self.assert_refused({VERIFY: workflow(merged)})

    def test_quoted_keys_are_refused(self):
        for text in (
            workflow(job('runs-on: x\n"environment": ${{ vars.X }}')),
            workflow(job("runs-on: x\n'environment': release-signing")),
            workflow(job("runs-on: x"), top="").replace("jobs:", '"jobs":'),
            workflow(job("runs-on: x")).replace("  other:", '  "other":'),
        ):
            with self.subTest(text=text):
                self.assert_refused({PROBE: text})

    def test_a_signing_workflow_cannot_be_called(self):
        for uses in ("./.github/workflows/verify-release-secrets.yml",
                     "./.github/workflows/release-publish.yml",
                     "intgral-ai/intcad-client/.github/workflows/verify-release-secrets.yml@main",
                     "'./.github/workflows/verify-release-secrets.yaml'"):
            with self.subTest(uses=uses):
                self.assert_refused({PROBE: workflow(job(f"uses: {uses}"))})

    def test_a_signing_workflow_has_no_workflow_call_trigger(self):
        for on in ("workflow_call:\n", "workflow_dispatch:\n  workflow_call:\n",
                   "workflow_call:\n    inputs:\n      x:\n        type: string\n"):
            with self.subTest(on=on):
                self.assert_refused({VERIFY: workflow(VERIFY_JOB, on=on)})
        for on in ("on: workflow_call\n", "on: [workflow_dispatch, workflow_call]\n"):
            with self.subTest(on=on):
                text = workflow(VERIFY_JOB).replace("on:\n  workflow_dispatch:\n", on)
                self.assert_refused({VERIFY: text})
        self.assertEqual(signing({VERIFY: workflow(VERIFY_JOB)}), {(VERIFY, "verify")})

    def test_the_name_outside_a_job_is_refused(self):
        self.assert_refused({PROBE: workflow(job("runs-on: x"), top="env:\n  TARGET: release-signing\n")})
        text = "# release-signing in a comment\n" + workflow(job("runs-on: x\nenvironment: other"))
        self.assertEqual(signing({PROBE: text}), set())

    def test_unlisted_signing_job_is_reported_not_hidden(self):
        found = signing({PROBE: workflow(job("runs-on: x\nenvironment: release-signing"))})
        self.assertFalse(found <= rules.SIGNING_JOBS)

    def test_environment_jobs_are_read_for_every_job(self):
        text = workflow(
            job("runs-on: x\nenvironment: build-env", name="first"),
            job("runs-on: x\nsteps:\n  - run: true", name="second"))
        self.assertEqual(rules.environment_jobs(rules.load({PROBE: text})),
                         {(PROBE, "first")})

    def test_retired_approval_mentions_are_found_case_insensitively(self):
        for text in (
            workflow(job("runs-on: x\nenvironment: intcad-linux-tarball-approval")),
            workflow(job("runs-on: x\nenvironment: INTCAD-LINUX-TARBALL-APPROVAL")),
            workflow(job("runs-on: x\nsteps:\n  - run: echo Intcad-Linux-Tarball-Approval")),
            workflow(job("runs-on: x\nenv:\n  PIN: INTCAD_MSI_ENVIRONMENT_PIN")),
            workflow(job("runs-on: x\nenv:\n  PIN: intcad_msi_environment_pin")),
            workflow(job("runs-on: x\nsteps:\n  - run: echo INTCAD_RELEASE_ACCEPTANCE_PIN")),
            workflow(job("runs-on: x\nsteps:\n  - run: echo intcad_release_acceptance_pin")),
            # intcad-linux-tarball-approval\n
            "# Intcad-Linux-Tarball-Approval\n" + workflow(job("runs-on: x")),
        ):
            with self.subTest(text=text):
                self.assertEqual(rules.retired_approval_mentions({PROBE: text}),
                                 {PROBE})

    def test_secret_reads_are_found_in_every_expression_position(self):
        text = workflow(
            job(
                "runs-on: x\n"
                "env:\n"
                "  TOKEN: ${{ secrets.PLATFORM_EVIDENCE_TOKEN }}\n"
                "steps:\n"
                "  - run: true\n"
                "    env:\n"
                "      OTHER: ${{ secrets[env.NAME] }}",
                name="other"),
            top="env:\n  TOP: ${{ secrets.TOP_TOKEN }}\n")
        self.assertEqual(rules.secret_reads(rules.load({PROBE: text})),
                         {(PROBE, "other"): {
                             "secrets.PLATFORM_EVIDENCE_TOKEN",
                             "secrets"},
                          (PROBE, None): {"secrets.TOP_TOKEN"}})


class SecretRuleTests(unittest.TestCase):
    BUILD = "workflows/desktop-build.yml"
    CALLER = "workflows/desktop-release.yml"

    def assert_refused(self, workflow_name, text):
        with self.assertRaises(Refused):
            rules.check_secret_reads(rules.load({workflow_name: text}))

    def test_any_secrets_context_reference_outside_the_allowlist_is_refused(self):
        bad_expressions = {
            "uppercase": "${{ SECRETS.PLATFORM_EVIDENCE_TOKEN }}",
            "mixed case": "${{ SeCrEtS.OTHER_TOKEN }}",
            "spaced dot": "${{ SECRETS . OTHER_TOKEN }}",
            "spaced brackets": "${{ secrets [ 'PLATFORM_EVIDENCE_TOKEN' ] }}",
            "whole context": "${{ toJSON(secrets) }}",
            "function argument": "${{ format('{0}', secrets) }}",
            "bare context": "${{ secrets }}",
            "dynamic index": "${{ secrets[env.SECRET_NAME] }}",
        }
        for label, expression in bad_expressions.items():
            with self.subTest(form=label):
                text = workflow(job(
                    "runs-on: x\n"
                    "env:\n"
                    f"  TOKEN: {expression}\n"
                    "steps:\n"
                    "  - run: true",
                    name="other"))
                reads = rules.secret_reads(rules.load({self.BUILD: text}))
                self.assertEqual(
                    reads, {(self.BUILD, "other"): self.expected_ref(label)})
                self.assert_refused(self.BUILD, text)

    def test_expression_strings_may_contain_braces_without_hiding_secrets(self):
        for expression in (
                "${{ format('}}', secrets.OTHER) }}",
                "${{ '}}' && secrets.OTHER }}",
                "${{ format('${{ }}', secrets.OTHER) }}",
                "${{ 'it''s }} ok' && secrets.OTHER }}"):
            with self.subTest(expression=expression):
                text = workflow(job(
                    "runs-on: x\nenv:\n  TOKEN: " + expression))
                reads = rules.secret_reads(rules.load({self.BUILD: text}))
                self.assertIn((self.BUILD, "other"), reads)
                self.assertIn("secrets.OTHER", reads[(self.BUILD, "other")])
                self.assert_refused(self.BUILD, text)

    def test_malformed_expressions_and_strings_are_refused_not_skipped(self):
        for label, value in {
            "unclosed expression": "${{ secrets.OTHER",
            "unclosed single string": "${{ 'unclosed }}",
            "unclosed double string": '${{ "unclosed }}',
            "nested open": "${{ format(${{ secrets.OTHER) }}",
        }.items():
            with self.subTest(form=label):
                text = workflow(job(
                    "runs-on: x\nenv:\n  TOKEN: " + value))
                with self.assertRaises(Refused):
                    rules.secret_reads(rules.load({self.BUILD: text}))
                with self.assertRaises(Refused):
                    rules.check_secret_reads(rules.load({self.BUILD: text}))

    def test_whitespace_property_access_is_not_misread_as_secrets_context(self):
        for expression in (
                "${{ github . secrets }}",
                "${{ github . SECRETS }}",
                "${{ steps.x.outputs . secrets }}",
                "${{ github.secrets }}",
                "${{ toJSON(github . secrets) }}"):
            with self.subTest(expression=expression):
                text = workflow(job(
                    "runs-on: x\nenv:\n  TOKEN: " + expression))
                docs = rules.load({self.BUILD: text})
                self.assertEqual(rules.secret_reads(docs), {})
                rules.check_secret_reads(docs)
        # A real secrets context in the same job is still refused.
        text = workflow(job(
            "runs-on: x\nenv:\n"
            "  SAFE: ${{ github . secrets }}\n"
            "  TOKEN: ${{ secrets.OTHER }}"))
        self.assert_refused(self.BUILD, text)

    def test_workflow_and_job_violations_sort_and_report_deterministically(self):
        text = workflow(
            job("runs-on: x\nenv:\n  TOKEN: ${{ secrets.JOB }}",
                name="other"),
            top="env:\n  TOKEN: ${{ secrets.TOP }}\n")
        docs = rules.load({self.BUILD: text})
        messages = []
        for _ in range(2):
            with self.assertRaises(Refused) as caught:
                rules.check_secret_reads(docs)
            messages.append(str(caught.exception))
        self.assertEqual(messages[0], messages[1])
        self.assertIn("secrets.TOP", messages[0])
        self.assertIn("secrets.JOB", messages[0])
        self.assertIn("<workflow>", messages[0])

    def test_double_quotes_inside_expressions_are_refused(self):
        for label, value in {
            "double quoted literal": '${{ "OTHER" }}',
            "double quoted bracket index": '${{ secrets["OTHER"] }}',
            "double quote in function": '${{ format("x") }}',
            "double quote inside single string": "${{ 'a\"b' }}",
        }.items():
            with self.subTest(form=label):
                text = workflow(job(
                    "runs-on: x\nenv:\n  TOKEN: " + value))
                for rule in (rules.secret_reads, rules.check_secret_reads):
                    with self.assertRaises(Refused):
                        rule(rules.load({self.BUILD: text}))
        for label, condition in {
            "implicit if bracket": 'secrets["OTHER"]',
            "implicit if literal": '"OTHER" == github.ref',
        }.items():
            with self.subTest(form=label):
                text = workflow(job("runs-on: x\nif: " + condition))
                with self.assertRaises(Refused):
                    rules.secret_reads(rules.load({self.BUILD: text}))

    def test_yaml_outer_double_quotes_are_not_expression_double_quotes(self):
        text = workflow(job(
            "runs-on: x\n"
            "if: \"${{ github.event_name == 'push' }}\"\n"
            "env:\n"
            '  SAFE: "${{ github.sha }}"\n'
            "steps:\n"
            "  - run: true"))
        docs = rules.load({self.BUILD: text})
        self.assertEqual(rules.secret_reads(docs), {})
        rules.check_secret_reads(docs)
        allowed = workflow(job(
            "runs-on: x\nenv:\n"
            '  TOKEN: "${{ secrets.PLATFORM_EVIDENCE_TOKEN }}"',
            name="release_admission"))
        docs = rules.load({self.BUILD: allowed})
        rules.check_secret_reads(docs)
        self.assertEqual(
            rules.secret_reads(docs),
            {(self.BUILD, "release_admission"):
                {"secrets.PLATFORM_EVIDENCE_TOKEN"}})

    def test_stray_closing_braces_outside_expressions_are_allowed(self):
        text = workflow(job(
            "runs-on: x\n"
            "steps:\n"
            "  - run: echo '}}' && printf '{{}}'\n"
            "    name: plain }} text\n"))
        docs = rules.load({self.BUILD: text})
        self.assertEqual(rules.secret_reads(docs), {})
        rules.check_secret_reads(docs)

    def test_expression_single_quote_boundaries_are_valid_and_closed(self):
        for expression in (
                "${{ '}}' }}",
                "${{ '${{' }}",
                "${{ 'it''s }}' }}"):
            with self.subTest(expression=expression):
                text = workflow(job(
                    "runs-on: x\nenv:\n  TOKEN: " + expression))
                docs = rules.load({self.BUILD: text})
                self.assertEqual(rules.secret_reads(docs), {})
                rules.check_secret_reads(docs)

    def expected_ref(self, label):
        return {
            "uppercase": {"secrets.PLATFORM_EVIDENCE_TOKEN"},
            "mixed case": {"secrets.OTHER_TOKEN"},
            "spaced dot": {"secrets.OTHER_TOKEN"},
            "spaced brackets": {"secrets.PLATFORM_EVIDENCE_TOKEN"},
            "whole context": {"secrets"},
            "function argument": {"secrets"},
            "bare context": {"secrets"},
            "dynamic index": {"secrets"},
        }[label]

    def test_secret_context_is_refused_in_all_job_and_workflow_levels(self):
        cases = {
            "top level env": (workflow(
                job("runs-on: x"),
                top="env:\n  TOKEN: ${{ secrets.TOP }}\n"), None),
            "job if": (workflow(job(
                "runs-on: x\nif: ${{ secrets.CONDITION }}")), "other"),
            "step with": (workflow(job(
                "runs-on: x\nsteps:\n"
                "  - uses: actions/checkout@v4\n"
                "    with:\n"
                "      token: ${{ SECRETS . WITH_TOKEN }}")), "other"),
            "step if": (workflow(job(
                "runs-on: x\nsteps:\n"
                "  - run: true\n"
                "    if: ${{ secrets.STEP_CONDITION }}")), "other"),
            "job if implicit": (workflow(job(
                "runs-on: x\nif: secrets.CONDITION")), "other"),
            "step run": (workflow(job(
                "runs-on: x\nsteps:\n"
                "  - run: echo ${{ toJSON(secrets) }}")), "other"),
            "job env": (workflow(job(
                "runs-on: x\nenv:\n  TOKEN: ${{ secrets.JOB_TOKEN }}")), "other"),
            "step env": (workflow(job(
                "runs-on: x\nsteps:\n"
                "  - run: true\n"
                "    env:\n"
                "      TOKEN: ${{ secrets.STEP_TOKEN }}")), "other"),
        }
        for workflow_name in (self.BUILD, self.CALLER):
            for label, (text, job_name) in cases.items():
                with self.subTest(workflow=workflow_name, position=label):
                    reads = rules.secret_reads(
                        rules.load({workflow_name: text}))
                    self.assertIn((workflow_name, job_name), reads)
                    self.assert_refused(workflow_name, text)
                    self.assertTrue(rules.unclassified_secret_reads(
                        rules.load({workflow_name: text})))

    def test_only_the_admitted_reads_pass_case_and_whitespace_insensitively(self):
        for expression in (
                "${{ secrets.PLATFORM_EVIDENCE_TOKEN }}",
                "${{ SECRETS.platform_evidence_token }}",
                "${{ SeCrEtS . PLATFORM_EVIDENCE_TOKEN }}",
                "${{ secrets [ 'PLATFORM_EVIDENCE_TOKEN' ] }}"):
            with self.subTest(expression=expression):
                build_text = workflow(job(
                    "runs-on: x\nsteps:\n"
                    "  - uses: actions/checkout@v4\n"
                    "    with:\n"
                    f"      token: {expression}", name="release_admission"))
                caller_text = workflow(job(
                    "runs-on: x\nuses: ./.github/workflows/desktop-build.yml\n"
                    "secrets:\n"
                    f"  PLATFORM_EVIDENCE_TOKEN: {expression}", name="qualify"))
                docs = rules.load({self.BUILD: build_text,
                                   self.CALLER: caller_text})
                rules.check_secret_reads(docs)
                self.assertEqual(rules.unclassified_secret_reads(docs), set())
                self.assertEqual(rules.secret_reads(docs), {
                    (self.BUILD, "release_admission"):
                        {"secrets.PLATFORM_EVIDENCE_TOKEN"},
                    (self.CALLER, "qualify"):
                        {"secrets.PLATFORM_EVIDENCE_TOKEN"},
                })

    def test_release_app_private_key_outside_signing_publish_is_refused(self):
        for workflow_name, job_name in (
                (self.CALLER, "publish_preflight"),
                (self.CALLER, "other"),
                ("workflows/release-publish.yml", "other")):
            with self.subTest(workflow=workflow_name, job=job_name):
                text = workflow(job(
                    "runs-on: x\nenv:\n"
                    "  KEY: ${{ secrets.RELEASE_APP_PRIVATE_KEY }}",
                    name=job_name))
                with self.assertRaises(Refused):
                    rules.check_secret_reads(
                        rules.load({workflow_name: text}))
        allowed = workflow(job(
            "runs-on: x\nenv:\n"
            "  KEY: ${{ secrets.RELEASE_APP_PRIVATE_KEY }}",
            name="publish"))
        rules.check_secret_reads(
            rules.load({"workflows/release-publish.yml": allowed}))

    def test_caller_side_secret_reference_must_be_the_same_credential(self):
        for name, expression in (
                ("wrong secret", "${{ secrets.OTHER_TOKEN }}"),
                ("whole context", "${{ toJSON(secrets) }}"),
                ("wrong job", None)):
            with self.subTest(case=name):
                if expression is None:
                    text = workflow(
                        job("runs-on: x\nuses: ./.github/workflows/"
                            "desktop-build.yml\nsecrets:\n"
                            "  PLATFORM_EVIDENCE_TOKEN: "
                            "${{ secrets.PLATFORM_EVIDENCE_TOKEN }}",
                            name="qualify"),
                        job("runs-on: x\nenv:\n"
                            "  TOKEN: ${{ secrets.OTHER }}", name="other"))
                else:
                    text = workflow(job(
                        "runs-on: x\nuses: ./.github/workflows/"
                        "desktop-build.yml\nsecrets:\n"
                        f"  PLATFORM_EVIDENCE_TOKEN: {expression}",
                        name="qualify"))
                self.assert_refused(self.CALLER, text)


class CacheRuleTests(unittest.TestCase):
    def steps(self, *steps, name="other"):
        return job("runs-on: x\nsteps:\n" + "\n".join("  " + step for step in steps), name=name)

    def test_cache_actions_are_seen(self):
        for step in ("- uses: actions/cache@" + "a" * 40,
                     "- uses: actions/cache/restore@v4",
                     "- uses: 'actions/cache/save@v4'",
                     '- uses: "Actions/Cache@v4"',
                     "- uses: Swatinem/rust-cache@v2",
                     "- name: x\n    uses: actions/cache@v4",
                     "- uses: actions/setup-python@v5\n    with:\n      cache: pip",
                     "- uses: actions/setup-java@v4\n    with:\n      cache: gradle",
                     "- uses: actions/setup-node@v4",
                     "- uses: actions/setup-go@v5",
                     "- uses: actions/setup-go@v5\n    with:\n      cache: true"):
            with self.subTest(step=step):
                self.assertEqual(caches({PROBE: workflow(self.steps(step))}), {(PROBE, "other")})

    def test_uncached_steps_are_not_reported(self):
        for step in ("- uses: actions/checkout@v4",
                     "- uses: actions/cache-like@v1",
                     "- run: echo actions/cache@v4",
                     "- run: |\n      uses: actions/cache@v4",
                     "- uses: actions/setup-python@v5",
                     "- uses: actions/setup-python@v5\n    with:\n      cache: ''",
                     "- uses: actions/setup-go@v5\n    with:\n      cache: false",
                     "- uses: actions/setup-node@v5\n    with:\n      package-manager-cache: false"):
            with self.subTest(step=step):
                self.assertEqual(caches({PROBE: workflow(self.steps(step))}), set())

    def test_hidden_step_forms_are_refused(self):
        for step in ("- {uses: actions/cache@v4}",
                     '- "uses": actions/cache@v4',
                     "- 'uses': actions/cache@v4",
                     "- uses: ./.github/actions/local-cache",
                     "- uses: actions/checkout@v4\n    with: {path: x}",
                     "-\n    uses: actions/cache@v4"):
            with self.subTest(step=step), self.assertRaises(Refused):
                caches({PROBE: workflow(self.steps(step))})
        with self.assertRaises(Refused):
            caches({PROBE: workflow(job("runs-on: x\nsteps: [{uses: actions/cache@v4}]"))})

    def test_an_aliased_cache_step_counts_in_every_job(self):
        first = self.steps("- &c\n    uses: actions/cache@v4", name="first")
        second = self.steps("- *c", name="second")
        third = job("runs-on: x\nsteps: [*c]", name="third")
        self.assertEqual(caches({PROBE: workflow(first, second, third)}),
                         {(PROBE, "first"), (PROBE, "second"), (PROBE, "third")})
        inputs = self.steps("- uses: actions/checkout@v4\n    with: &w\n      cache: pip", name="first")
        setup = self.steps("- uses: actions/setup-python@v5\n    with: *w", name="second")
        self.assertEqual(caches({PROBE: workflow(inputs, setup)}), {(PROBE, "second")})


class SubsetTests(unittest.TestCase):
    """Only the forms the rules understand are read; anything else is refused."""

    def test_other_yaml_forms_are_refused(self):
        base = workflow(job("runs-on: x\nsteps:\n  - run: true"))
        for label, text in {
            "tab": base.replace("    runs-on", "\truns-on"),
            "carriage return": base.replace("\n", "\r\n"),
            "document marker": "---\n" + base,
            "second document": base + "---\nname: other\n",
            "directive": "%YAML 1.2\n" + base,
            "complex key": base.replace("    runs-on: x", "    ? runs-on\n    : x"),
            "multi-line plain scalar": base.replace("runs-on: x", "runs-on: x\n      y"),
            "misaligned key": base.replace("    runs-on: x\n", "    runs-on: x\n     if: true\n"),
            "duplicate key": base.replace("    runs-on: x\n", "    runs-on: x\n    runs-on: y\n"),
            "duplicate job": base + job("runs-on: x"),
            "unknown top-level key": "jobz: 1\n" + base,
            "unknown job key": base.replace("    runs-on: x\n", "    environmnt: x\n    runs-on: x\n"),
            "job as scalar": workflow("  other: x\n"),
            "jobs as flow": workflow().rstrip() + " {}\n",
            "no jobs": "name: x\non: push\n",
            "indentless sequence": base.replace("  - run: true", "- run: true"),
            "unknown alias": base.replace("  - run: true", "  - *missing"),
            "merge key": base.replace("    runs-on: x\n", "    <<: {}\n    runs-on: x\n"),
            "flow mapping": base.replace("runs-on: x", "runs-on: {a: b}"),
            "unclosed quote": base.replace("runs-on: x", "runs-on: 'x"),
            "two spaces after dash": base.replace("  - run: true", "  -   run: true"),
        }.items():
            with self.subTest(form=label), self.assertRaises(Refused):
                rules.load({PROBE: text})

    def test_the_repository_forms_are_read(self):
        text = (
            "name: x\non:\n  push:\n    branches: [main]\npermissions: {}\njobs:\n"
            "  a:\n    if: &gate >-\n      ${{ true }}\n    needs: [b, c]\n    runs-on: x\n"
            "    steps:\n      - &step\n        name: n\n        run: |\n          echo 'a: b' # c\n"
            "      - *step\n  b:\n    if: *gate\n    runs-on: x\n    steps: [*step]\n"
        )
        doc = rules.load({PROBE: text})[PROBE]
        self.assertEqual(rules.job_names(doc), ["a", "b"])


class ControlTestsWorkflowTests(unittest.TestCase):
    def setUp(self):
        self.text = CONTROL.read_text(encoding="utf-8")
        self.doc = rules.load({"workflows/release-control-tests.yml": self.text})[
            "workflows/release-control-tests.yml"]
        self.assertEqual(rules.job_names(self.doc), ["control_tests"], "one short job only")
        self.top, self.job = self.text.split("\njobs:\n  control_tests:\n")
        self.top += "\n"

    def test_runs_on_pull_requests_and_pushes_to_main(self):
        self.assertIn(
            "on:\n"
            "  pull_request:\n    branches: [main]\n"
            "  push:\n    branches: [main]\n"
            "  workflow_dispatch:\n", self.top)
        self.assertNotIn("pull_request_target", self.text)
        self.assertNotIn("paths", self.top, "a path filter would leave a required check pending")

    def test_reads_contents_only_with_no_secret_environment_or_token(self):
        self.assertIn("\npermissions:\n  contents: read\n", self.top)
        self.assertEqual(self.text.count("permissions:"), 1, "no job widens permissions")
        for forbidden in ("secrets", "environment:", "id-token", "github.token", "GITHUB_TOKEN",
                          "vars.", "write"):
            self.assertNotIn(forbidden, self.text)

    def test_one_short_job_on_jammy_system_python(self):
        self.assertIn("    runs-on: ubuntu-22.04\n", self.job)
        minutes = re.search(r"\n    timeout-minutes: (\d+)\n", self.job)
        self.assertIsNotNone(minutes)
        self.assertLessEqual(int(minutes.group(1)), 15)
        self.assertNotIn("setup-python", self.text)
        self.assertIn("sys.version_info[:2] == (3, 10)", self.job)
        for suite in SUITES:
            self.assertIn(f" -B -m unittest discover -s {suite} -p 'test_*.py'\n", self.job)

    def test_cancels_superseded_pull_request_runs_only(self):
        self.assertIn("\nconcurrency:\n", self.top)
        self.assertIn("  cancel-in-progress: ${{ github.event_name == 'pull_request' }}\n", self.top)
        group = re.search(r"\n  group: (.+)\n", self.top).group(1)
        self.assertIn("github.workflow", group)
        self.assertIn("github.event.pull_request.number || github.ref", group)

    def test_actions_are_pinned_and_checkout_keeps_no_credentials(self):
        uses = re.findall(r"uses:\s*(\S+)", self.text)
        self.assertEqual(uses, ["actions/checkout@11d5960a326750d5838078e36cf38b85af677262"])
        for action in uses:
            self.assertRegex(action, PINNED)
        self.assertIn("          persist-credentials: false\n", self.job)

    def test_does_not_require_real_tools_yet(self):
        self.assertNotIn("INTCAD_REQUIRE_REAL_TOOLS", self.text)

    def steps(self, doc):
        """{step name: path} for every named step of ``doc``."""
        found = {}
        for name in rules.job_names(doc):
            for path in rules.steps(doc, name):
                if doc.get(path + ("name",)) is not None:
                    found[doc.get(path + ("name",)).text] = path
        return found

    def commands(self, doc, step):
        run = doc.get(self.steps(doc)[step] + ("run",)).text
        return [line.strip() for line in run.splitlines()
                if line.strip() and not line.strip().startswith("#")]

    def test_installs_the_hash_locked_sdk_with_the_pilot_recipe(self):
        pilot = rules.load({PILOT: (GITHUB / PILOT).read_text(encoding="utf-8")})[PILOT]
        recipe = self.commands(pilot, INSTALL)
        self.assertEqual(self.commands(self.doc, INSTALL), recipe)
        self.assertIn("--require-hashes", " ".join(recipe))
        self.assertIn("-r .github/scripts/cache-copy-requirements.txt", " ".join(recipe))

    def test_the_scripts_suite_runs_on_the_sdk_and_requires_it(self):
        steps = self.steps(self.doc)
        order = list(steps)
        self.assertLess(order.index(INSTALL), order.index("CI scripts suite"))
        scripts = steps["CI scripts suite"]
        self.assertEqual(self.doc.children(scripts + ("env",)), ["INTCAD_REQUIRE_PINNED_SDK"])
        self.assertEqual(self.doc.get(scripts + ("env", "INTCAD_REQUIRE_PINNED_SDK")).text, "1")
        self.assertEqual(self.commands(self.doc, "CI scripts suite"), [
            '"$RUNNER_TEMP/client-cache-sdk/bin/python" -B -m unittest discover '
            "-s .github/scripts -p 'test_*.py'"])
        drafts = steps["Release drafts suite"]
        self.assertIsNone(self.doc.get(drafts + ("env",)))
        self.assertEqual(self.doc.get(drafts + ("run",)).text,
                         "python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'")


if __name__ == "__main__":
    unittest.main()
