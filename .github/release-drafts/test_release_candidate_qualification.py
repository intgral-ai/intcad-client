"""Exercise Client candidate qualification with real offline Platform verification."""

from dataclasses import replace
from pathlib import Path
import unittest

import release_candidate_qualification as candidate
import test_platform_eligibility_artifact as platform
from test_platform_release_eligibility import SOURCE, digest


CLIENT_REF = "refs/heads/int1501/desktop-test-0.1.4"
CLIENT_SHA = "628ad5cf3336213f5859f098e184078a6e1da869"
CLIENT_TREE = "21529dbe36c5afcd2881c4002ef4075a43da554b"
LOCK = b"# a synthetic desktop Cargo.lock\r\nversion = 4\r\n"
CHECKOUT = Path("/staging/reviewed-client")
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

    def qualify(self, **changes):
        args = {"approved_binding": self.approved, "source_pins": self.pins, "checkout": self.checkout}
        return candidate.qualify_release_candidate(**(args | self.provider | changes))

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
