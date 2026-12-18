"""Offline admission and binding contract for single-platform rehearsals."""

import hashlib
import json
from pathlib import Path
import sys
import unittest

HERE = Path(__file__).resolve().parent
DRAFTS = HERE.parent / "release-drafts"
for path in (HERE, DRAFTS):
    if str(path) not in sys.path:
        sys.path.insert(0, str(path))

import desktop_build_policy as policy
import release_rehearsal as rehearsal


CONTROL = "a" * 40
REHEARSAL_CALLER = rehearsal.REHEARSAL_CALLER_REF
RELEASE_CALLER = rehearsal.RELEASE_CALLER_REF


class RehearsalAdmissionTests(unittest.TestCase):
    def setUp(self):
        self.env = {
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_REPOSITORY": "intgral-ai/intcad-client",
            "GITHUB_REPOSITORY_ID": "1472230509",
            "GITHUB_ACTOR_ID": "61653609",
            "GITHUB_RUN_ID": "12345",
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_SHA": CONTROL,
            "GITHUB_WORKFLOW_SHA": CONTROL,
            "GITHUB_WORKFLOW_REF": REHEARSAL_CALLER,
            "CONTROL_JOB_CONTEXT": json.dumps({
                "workflow_ref": policy.WORKFLOW_REF,
                "workflow_sha": CONTROL,
            }),
        }
        self.event = {
            "inputs": {"lane": "linux"},
            "repository": {
                "id": 1472230509, "full_name": "intgral-ai/intcad-client",
                "private": True, "default_branch": "main",
            },
            "sender": {"id": 61653609},
        }

    def test_admits_the_three_exact_lanes_from_the_rehearsal_caller(self):
        for lane in ("linux", "msi", "dmg"):
            with self.subTest(lane=lane):
                facts = policy.admit_run(
                    self.env, self.event | {"inputs": {"lane": lane}})
                self.assertEqual(facts["purpose"], "rehearsal")
                self.assertEqual(facts["lane"], lane)
                self.assertEqual(facts["run_id"], 12345)
        release = policy.admit_run(
            self.env | {"GITHUB_WORKFLOW_REF": RELEASE_CALLER},
            self.event | {"inputs": {"reuse_run_id": ""}})
        self.assertEqual(release["purpose"], "release")
        self.assertIsNone(release["lane"])
        direct = policy.admit_run(
            self.env | {"GITHUB_WORKFLOW_REF": policy.WORKFLOW_REF,
                        "CONTROL_JOB_CONTEXT": None},
            self.event | {"inputs": None})
        self.assertEqual(direct["purpose"], "direct")
        self.assertIsNone(direct["lane"])

    def test_rehearsal_lane_and_caller_are_validated_strictly(self):
        for inputs in (
            {}, {"lane": ""}, {"lane": "Linux"}, {"lane": "all"},
            {"lane": "linux", "reuse_run_id": ""}, {"lane": 1},
            {"lane": "linux", "extra": "x"}, None, [],
        ):
            with self.subTest(inputs=inputs), self.assertRaises(policy.PolicyError):
                policy.admit_run(self.env, self.event | {"inputs": inputs})
        # A release caller cannot choose a lane, and a rehearsal caller cannot
        # set reuse_run_id.
        with self.assertRaises(policy.PolicyError):
            policy.admit_run(
                self.env | {"GITHUB_WORKFLOW_REF": RELEASE_CALLER},
                self.event | {"inputs": {"lane": "linux"}})
        with self.assertRaises(policy.PolicyError):
            policy.admit_run(
                self.env,
                self.event | {"inputs": {"reuse_run_id": "18"}})
        # Direct build dispatch cannot supply lane or reuse inputs.
        for inputs in ({"lane": "linux"}, {"reuse_run_id": "18"}):
            with self.subTest(inputs=inputs), self.assertRaises(policy.PolicyError):
                policy.admit_run(
                    self.env | {"GITHUB_WORKFLOW_REF": policy.WORKFLOW_REF,
                                "CONTROL_JOB_CONTEXT": None},
                    self.event | {"inputs": inputs})

    def test_rehearsal_keeps_every_protected_root_guard(self):
        for field, value in {
            "GITHUB_EVENT_NAME": "push",
            "GITHUB_REF": "refs/tags/main",
            "GITHUB_REF_PROTECTED": "false",
            "GITHUB_REPOSITORY": "fork/intcad-client",
            "GITHUB_REPOSITORY_ID": "42",
            "GITHUB_ACTOR_ID": "99",
            "GITHUB_RUN_ATTEMPT": "2",
            "GITHUB_ID_TOKEN": "ignored",
        }.items():
            if field == "GITHUB_ID_TOKEN":
                continue
            with self.subTest(field=field), self.assertRaises(policy.PolicyError):
                policy.admit_run(self.env | {field: value}, self.event)
        with self.assertRaises(policy.PolicyError):
            policy.admit_run(
                self.env | {"CONTROL_JOB_CONTEXT": json.dumps({
                    "workflow_ref": policy.WORKFLOW_REF,
                    "workflow_sha": "b" * 40,
                })},
                self.event)
        # The job context is authoritative over stray ambient variables.
        self.assertEqual(
            policy.admit_run(
                self.env | {"CONTROL_WORKFLOW_REF": policy.WORKFLOW_REF,
                            "CONTROL_WORKFLOW_SHA": CONTROL},
                self.event)["purpose"], "rehearsal")


class RehearsalBindingTests(unittest.TestCase):
    def setUp(self):
        import release_admission as admission
        self.admission = admission
        sys.path.insert(0, str(HERE))
        from test_platform_release_eligibility import (
            CONTROL as RECORD_CONTROL, LOCK, POLICY, RUN_ID, SOURCE, TREE)
        self.record_control = RECORD_CONTROL
        self.lock = LOCK
        self.policy = POLICY
        self.run_id = RUN_ID
        self.source = SOURCE
        self.tree = TREE
        self.approved = admission.ApprovedAdmission(
            source=admission.ClientSourcePins(
                ref="refs/heads/int1501/desktop-test-0.1.4",
                revision=self.source,
                tree=self.tree,
                lock_sha256="sha256:" + "3" * 64,
            ),
            version="0.1.4",
            contract_sha256="sha256:" + "4" * 64,
            platform_pins=admission.PlatformEligibilityArtifactPins(
                record=admission.PlatformEligibilityPins(
                    control_sha=self.record_control,
                    run_id=self.run_id,
                    policy_sha256=self.policy,
                    source_revision=self.source,
                    source_tree=self.tree,
                    source_lock_sha256=self.lock,
                    record_sha256="sha256:" + "6" * 64,
                ),
                workflow_id=55, gate_job_id=56, artifact_id=58,
                archive_sha256="sha256:" + "5" * 64,
            ),
        )

    def build(self, purpose="release", **changes):
        values = {
            "repository_id": 1472230509, "run_id": 12345,
            "run_attempt": 1, "workflow_sha": CONTROL,
        } | changes
        return self.admission.build_release_binding(
            self.approved, purpose=purpose, **values)

    def test_release_binding_bytes_are_unchanged(self):
        binding = self.build()
        self.assertNotIn("purpose", binding)
        self.assertEqual(binding["version"], "0.1.4")
        self.assertEqual(rehearsal.binding_purpose(binding), "release")

    def test_rehearsal_binding_names_purpose_and_changes_the_digest(self):
        release = self.build()
        rehearsal_binding = self.build("rehearsal")
        self.assertEqual(rehearsal_binding["purpose"], "rehearsal")
        self.assertEqual(rehearsal.binding_purpose(rehearsal_binding), "rehearsal")
        raw_release = json.dumps(release, sort_keys=True, separators=(",", ":")).encode()
        raw_rehearsal = json.dumps(
            rehearsal_binding, sort_keys=True, separators=(",", ":")).encode()
        self.assertNotEqual(
            hashlib.sha256(raw_release).hexdigest(),
            hashlib.sha256(raw_rehearsal).hexdigest())
        self.assertEqual(
            set(rehearsal_binding) - set(release), {"purpose"})

    def test_only_release_and_rehearsal_purposes_are_built(self):
        for purpose in ("", "Rehearsal", "publish", None, True, 1):
            with self.subTest(purpose=purpose), self.assertRaises(
                    self.admission.AdmissionError):
                self.build(purpose)

    def test_admission_outputs_name_prefix_and_retention_without_changing_release(self):
        for purpose, prefix, r90, r7 in (
            ("release", "", "90", "7"),
            ("rehearsal", "rehearsal-", "3", "3"),
        ):
            with self.subTest(purpose=purpose):
                binding = self.build(purpose)
                if purpose == "release":
                    binding.pop("purpose", None)
                raw = json.dumps(binding, sort_keys=True, separators=(",", ":")).encode()
                record = self.admission.admission_record(
                    self.approved, binding, raw, run_id=12345, run_attempt=1,
                    workflow_sha=CONTROL)
                outputs = self.admission.admission_outputs(
                    record, binding, source_date_epoch=1797316305)
                self.assertEqual(outputs["artifact_prefix"], prefix)
                self.assertEqual(outputs["retention_90"], r90)
                self.assertEqual(outputs["retention_7"], r7)

    def test_admission_record_binds_the_rehearsal_purpose_into_its_digest(self):
        binding = self.build("rehearsal")
        raw = json.dumps(binding, sort_keys=True, separators=(",", ":")).encode()
        record = self.admission.admission_record(
            self.approved, binding, raw, run_id=12345, run_attempt=1,
            workflow_sha=CONTROL)
        self.assertEqual(record["bindingSha256"], admission_digest(raw))
        self.assertEqual(record.get("purpose"), "rehearsal")
        # A binding with a rehearsal digest but missing purpose is refused by
        # rebuilding the record from the raw bytes.
        no_purpose = dict(binding)
        no_purpose.pop("purpose")
        raw_no_purpose = json.dumps(
            no_purpose, sort_keys=True, separators=(",", ":")).encode()
        with self.assertRaises(self.admission.AdmissionError):
            self.admission.admission_record(
                self.approved, no_purpose, raw, run_id=12345, run_attempt=1,
                workflow_sha=CONTROL)


def admission_digest(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


if __name__ == "__main__":
    unittest.main()
