"""Exercise Client candidate qualification with real offline Platform verification."""

from dataclasses import replace
import json
from pathlib import Path
import re
import unittest
from unittest.mock import patch

import release_candidate_qualification as candidate
import test_platform_eligibility_artifact as platform
from test_platform_release_eligibility import SOURCE, digest


CLIENT_REF = "refs/heads/int1501/desktop-test-0.1.4"
CLIENT_SHA = "acfca17121591acb2c7096188ce6679698c72783"
CLIENT_TREE = "25a3fefd1be320602141a02a2ab0597013385756"
LOCK = b"# a synthetic desktop Cargo.lock\r\nversion = 4\r\n"
SECOND_REF = "refs/heads/int1501/desktop-test-0.1.5"
SECOND_SHA = "9" * 40
SECOND_TREE = "8" * 40
SECOND_LOCK = b"# a second synthetic desktop Cargo.lock\nversion = 4\n"
CHECKOUT = Path("/staging/reviewed-client")
WORKFLOW = Path(__file__).resolve().parents[1] / "workflows" / "desktop-build.yml"
ENGINE_URL = "git+https://github.com/intgral-ai/intcad-platform"


def cargo_metadata(revision=SOURCE, *, source=None):
    package_source = f"{ENGINE_URL}?rev={revision}#{revision}" if source is None else source
    engine = {
        "name": "solidcraft-engine", "version": "0.1.4", "source": package_source,
        "id": f"{ENGINE_URL}?rev={revision}#solidcraft-engine@0.1.4",
    }
    desktop = {
        "name": "solidcraft", "version": "0.1.4", "source": None,
        "id": f"path+file://{CHECKOUT}/desktop#solidcraft@0.1.4",
    }
    return {
        "version": 1, "workspace_root": str(CHECKOUT / "desktop"),
        "workspace_members": [desktop["id"]], "packages": [desktop, engine],
        "resolve": {"root": desktop["id"], "nodes": [
            {"id": desktop["id"], "dependencies": [engine["id"]]},
            {"id": engine["id"], "dependencies": []},
        ]},
    }


class ReleaseCandidateQualificationTests(unittest.TestCase):
    def setUp(self):
        provider = platform.PlatformEligibilityArtifactTests()
        provider.setUp()
        self.approved = {
            "repositoryId": 1472230509, "runId": 1234, "runAttempt": 1, "workflowSha": "a" * 40,
            "version": "0.1.4", "sourceRef": CLIENT_REF, "sourceRevision": CLIENT_SHA,
            "sourceTree": CLIENT_TREE, "lockSha256": digest(LOCK),
            "qualificationSha256": digest(provider.record), "contractSha256": "sha256:" + "c" * 64,
        }
        self.pins = candidate.ClientSourcePins(
            ref=CLIENT_REF, revision=CLIENT_SHA, tree=CLIENT_TREE, lock_sha256=digest(LOCK),
        )
        self.checkout = candidate.ClientCheckoutFacts(
            root=CHECKOUT, revision=CLIENT_SHA, tree=CLIENT_TREE, desktop_lock=LOCK,
            cargo_metadata=cargo_metadata(),
        )
        self.provider = {
            "run": provider.run, "attempt_jobs": provider.jobs, "artifact": provider.artifact,
            "raw_archive": provider.archive, "platform_pins": provider.pins, "now": platform.NOW,
        }
        self.record = provider.record

    def qualify(self, **changes):
        args = {"approved_binding": self.approved, "source_pins": self.pins, "checkout": self.checkout}
        return candidate.qualify_release_candidate(**(args | self.provider | changes))

    def client_admission(self, **changes):
        admission = candidate.ClientAdmission(
            binding=self.approved, source_pins=self.pins, checkout=self.checkout,
        )
        return replace(admission, **changes) if changes else admission

    def second_client_admission(self, **changes):
        pins = replace(self.pins, ref=SECOND_REF, revision=SECOND_SHA, tree=SECOND_TREE,
                       lock_sha256=digest(SECOND_LOCK))
        checkout = replace(self.checkout, revision=SECOND_SHA, tree=SECOND_TREE,
                           desktop_lock=SECOND_LOCK)
        binding = self.approved | {
            "sourceRef": SECOND_REF, "sourceRevision": SECOND_SHA, "sourceTree": SECOND_TREE,
            "lockSha256": digest(SECOND_LOCK),
        }
        admission = candidate.ClientAdmission(binding=binding, source_pins=pins, checkout=checkout)
        return replace(admission, **changes) if changes else admission

    def admit(self, *admissions, **changes):
        args = {
            "admissions": tuple(admissions), "run": self.provider["run"],
            "attempt_jobs": self.provider["attempt_jobs"], "artifact": self.provider["artifact"],
            "raw_archive": self.provider["raw_archive"],
            "platform_pins": self.provider["platform_pins"], "now": self.provider["now"],
        }
        return candidate.admit_release(**(args | changes))

    def test_returns_an_unchanged_copy_after_platform_readback(self):
        approved = self.approved.copy()
        actual = self.qualify()
        self.assertEqual(actual, approved)
        self.assertEqual(self.approved, approved)
        self.assertIsNot(actual, self.approved)

    def test_refuses_checkout_sha_tree_or_exact_raw_lock_mismatch(self):
        for field, value in (
            ("revision", "a" * 40), ("tree", "a" * 40),
            ("desktop_lock", LOCK.replace(b"\r\n", b"\n")), ("desktop_lock", bytearray(LOCK)),
        ):
            with self.subTest(field=field), self.assertRaises(candidate.CandidateQualificationError):
                self.qualify(checkout=replace(self.checkout, **{field: value}))

    def test_binding_has_fixed_repository_attempt_and_exact_shape(self):
        for field, value in (
            ("repositoryId", 1472230006), ("runAttempt", 2), ("runAttempt", True),
            ("contractSha256", "invalid"), ("extra", "unrecognized"),
        ):
            with self.subTest(field=field, value=value), self.assertRaises(candidate.CandidateQualificationError):
                self.qualify(approved_binding=self.approved | {field: value})

    def test_binding_must_also_match_independent_source_pins(self):
        for field, value in (
            ("ref", "refs/heads/alternate"), ("revision", "0" * 40),
            ("tree", "0" * 40), ("lock_sha256", "sha256:" + "0" * 64),
        ):
            with self.subTest(field=field), self.assertRaises(candidate.CandidateQualificationError):
                self.qualify(source_pins=replace(self.pins, **{field: value}))

    def test_requires_a_unique_engine_package_and_resolve_node(self):
        metadata = cargo_metadata()
        packages, graph = metadata["packages"], metadata["resolve"]
        desktop_node, engine_node = graph["nodes"]
        for name, changes in (
            ("duplicate package", {"packages": packages + [packages[1] | {"id": "other"}]}),
            ("no matching node", {"resolve": graph | {"nodes": [desktop_node]}}),
            ("duplicate node", {"resolve": graph | {"nodes": graph["nodes"] + [engine_node]}}),
            ("not resolved", {"resolve": None}),
        ):
            with self.subTest(name=name), self.assertRaises(candidate.CandidateQualificationError):
                self.qualify(checkout=replace(self.checkout, cargo_metadata=metadata | changes))

    def test_refuses_diagnostic_root_even_with_an_engine_package(self):
        metadata = cargo_metadata() | {"workspace_root": str(CHECKOUT)}
        with self.assertRaises(candidate.CandidateQualificationError):
            self.qualify(checkout=replace(self.checkout, cargo_metadata=metadata))

    def test_refuses_noncanonical_or_inconsistent_engine_source(self):
        for source in (
            f"{ENGINE_URL}.git?rev={SOURCE}#{SOURCE}",
            f"{ENGINE_URL}?rev={SOURCE}#{'0' * 40}",
            f"{ENGINE_URL}?rev={SOURCE.upper()}#{SOURCE.upper()}",
            f"{ENGINE_URL}?branch=main#{SOURCE}",
        ):
            with self.subTest(source=source), self.assertRaises(candidate.CandidateQualificationError):
                self.qualify(checkout=replace(self.checkout, cargo_metadata=cargo_metadata(source=source)))

    def test_platform_record_must_qualify_the_engine_observed_in_cargo(self):
        metadata = cargo_metadata(revision="0" * 40)
        with self.assertRaises(candidate.CandidateQualificationError):
            self.qualify(checkout=replace(self.checkout, cargo_metadata=metadata))

    def test_platform_refusal_does_not_yield_a_binding(self):
        with self.assertRaises(candidate.CandidateQualificationError):
            self.qualify(run=self.provider["run"] | {"run_attempt": 2})
        self.assertEqual(self.approved["runAttempt"], 1)

    def test_verified_raw_record_digest_must_match_the_approved_binding(self):
        # The ZIP digest is valid and independently approved, but is the wrong object.
        wrong_binding = self.approved | {"qualificationSha256": self.provider["artifact"]["digest"]}
        with self.assertRaises(candidate.CandidateQualificationError):
            self.qualify(approved_binding=wrong_binding)

    def test_release_admission_binds_the_verified_qualification_digest(self):
        admission = self.admit(self.client_admission())
        self.assertEqual(admission.qualification_sha256, digest(self.record))
        self.assertEqual(admission.engine_revision, SOURCE)
        self.assertEqual(admission.bindings, (self.approved,))
        self.assertIsNot(admission.bindings[0], self.approved)

    def test_two_distinct_applicable_client_admissions_share_one_platform_readback(self):
        first, second = self.client_admission(), self.second_client_admission()
        with patch.object(candidate, "verify_platform_eligibility_artifact",
                          wraps=candidate.verify_platform_eligibility_artifact) as verify:
            admission = self.admit(first, second)
        self.assertEqual(verify.call_count, 1)
        self.assertEqual(admission.qualification_sha256, digest(self.record))
        self.assertEqual(admission.engine_revision, SOURCE)
        self.assertEqual(admission.bindings, (first.binding, second.binding))
        self.assertNotEqual(first.source_pins.revision, second.source_pins.revision)
        self.assertNotEqual(first.source_pins.lock_sha256, second.source_pins.lock_sha256)

    def test_second_client_context_lock_engine_expiry_or_record_is_refused(self):
        first = self.client_admission()
        second = self.second_client_admission()
        cases = {
            "wrong attempt": {"binding": second.binding | {"runAttempt": 2}},
            "wrong repository": {"binding": second.binding | {"repositoryId": 1472230006}},
            "wrong qualification": {"binding": second.binding | {"qualificationSha256": "sha256:" + "0" * 64}},
            "changed lock": {"checkout": replace(second.checkout, desktop_lock=LOCK)},
            "different engine": {"checkout": replace(
                second.checkout, cargo_metadata=cargo_metadata(revision="2" * 40),
            )},
        }
        for label, change in cases.items():
            with self.subTest(label=label), self.assertRaises(candidate.CandidateQualificationError):
                self.admit(first, replace(second, **change))
        for label, change in {
            "expired record": {"artifact": self.provider["artifact"] | {"expires_at": "2000-01-01T00:00:00Z"}},
            "replaced record": {"raw_archive": self.provider["raw_archive"][:-1]
                                               + bytes([self.provider["raw_archive"][-1] ^ 1])},
        }.items():
            with self.subTest(label=label), self.assertRaises(candidate.CandidateQualificationError):
                self.admit(first, second, **change)

    def test_release_admission_requires_distinct_client_sources(self):
        with self.assertRaises(candidate.CandidateQualificationError):
            self.admit(self.client_admission(), self.client_admission())
        with self.assertRaises(candidate.CandidateQualificationError):
            self.admit()


class DesktopReleaseAdmissionWorkflowTests(unittest.TestCase):
    """Static wiring only; no workflow run or provider read is performed."""

    def test_release_admission_is_separate_default_closed_and_read_only(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        top, jobs = text.split("\njobs:\n", 1)
        parts = re.split(r"^  ([a-z][a-z0-9_]*):\n", jobs, flags=re.M)
        lanes = dict(zip(parts[1::2], parts[2::2]))
        self.assertIn("release_admission", lanes)
        job = lanes["release_admission"]
        self.assertIn("needs: admit\n", job)
        self.assertIn("github.event_name == 'workflow_dispatch'", job)
        self.assertIn("github.workflow_ref == "
                      "'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main'", job)
        for guard in ("github.repository_id == '1472230509'", "github.ref == 'refs/heads/main'",
                      "github.ref_protected", "github.actor_id == '61653609'",
                      "github.run_attempt == '1'"):
            with self.subTest(guard=guard):
                self.assertIn(guard, job)
        self.assertNotIn("workflows/*", job)
        self.assertIn("CONTROL_JOB_CONTEXT: ${{ toJSON(job) }}", job)
        self.assertIn("permissions:\n      contents: read\n", job)
        self.assertIn("PLATFORM_EVIDENCE_TOKEN: ${{ secrets.PLATFORM_EVIDENCE_TOKEN }}", job)
        for output in ("binding_sha256", "qualification_sha256", "engine_revision",
                       "source_revision", "source_tree", "lock_sha256", "workflow_sha"):
            with self.subTest(output=output):
                self.assertIn(f"{output}: ${{{{ steps.admission.outputs.{output} }}}}", job)
        self.assertIn("release_admission.py", job)
        self.assertIn("platform_eligibility_approvals.json", job)
        self.assertIn("path: candidate\n", job)
        self.assertIn("persist-credentials: false", job)
        self.assertNotIn("id-token", job)
        self.assertEqual(job.count("secrets."), 1)
        self.assertIsNone(re.search(
            r"\b(?:contents|actions|checks|packages|pull-requests|security-events|"
            r"statuses|deployments|issues|discussions|attestations):\s*write\b", job,
        ))
        for ordinary in ("build", "windows", "macos"):
            with self.subTest(ordinary=ordinary):
                suffix = {"build": "linux_x64", "windows": "windows_x64", "macos": "macos_arm64"}[ordinary]
                package_gate = ", linux_tar_policy" if ordinary != "build" else ""
                self.assertIn(f"needs: [admit, release_admission, cache_restore_{suffix}{package_gate}]\n", lanes[ordinary])
                self.assertIn("if: >-", lanes[ordinary])
                self.assertNotIn("if: *build_gate", lanes[ordinary])
                self.assertIn("needs.release_admission.result == 'success'", lanes[ordinary])
                self.assertIn("needs.release_admission.outputs.approved == 'true'", lanes[ordinary])
                self.assertIn("github.workflow_ref == "
                              "'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main'",
                              lanes[ordinary])
                self.assertIn("desktop-rehearsal.yml@refs/heads/main", lanes[ordinary])
                self.assertIn("inputs.lane == ''", lanes[ordinary])
                self.assertNotIn("PLATFORM_EVIDENCE_TOKEN", lanes[ordinary])
        self.assertIn(
            "secrets:\n"
            "      PLATFORM_EVIDENCE_TOKEN:\n"
            "        description: Read-only Platform evidence credential\n"
            "        required: false\n",
            top,
        )
        # Historical IDs are evidence, not protected active approval pins.
        for historical in ("48664651911", "149609126882", "16469545983"):
            with self.subTest(historical=historical):
                self.assertNotIn(historical, text)

    def test_owner_approval_channel_ships_only_the_reviewed_pin(self):
        # The file is the single reviewed owner pin; nothing is implicit in the
        # workflow text and only that checked-in entry can admit a candidate.
        approvals = json.loads(
            (Path(__file__).resolve().parent / "platform_eligibility_approvals.json").read_text()
        )
        self.assertEqual(approvals["schemaVersion"], 1)
        self.assertEqual(approvals["kind"], "intcad-client-platform-eligibility-approvals")
        self.assertEqual(len(approvals["approvals"]), 1)
