"""Check independent exact-eight readback using only local proof bytes."""

import importlib.util
import json
import unittest

from stage0_admission import Blocked, bind_first_attempt, verify_prerequisites
from test_stage0_admission import AdmissionFixture, FORMATS, encoded, pin, sha


class LifecycleTests(unittest.TestCase):
    def setUp(self):
        if importlib.util.find_spec("stage0_lifecycle") is None:
            self.fail("offline lifecycle verifier is not implemented")
        import stage0_lifecycle as verifier
        self.v = verifier
        self.f = AdmissionFixture()
        raw = encoded(self.f.prerequisites)
        prerequisites = verify_prerequisites(raw, pin(raw), self.f.resolve, self.f.policy)
        raw = encoded(self.f.admission)
        self.decision = self.f.decision()
        self.admitted = bind_first_attempt(
            prerequisites, raw, pin(raw), self.f.provider, self.read_current,
        )
        self.packages = {
            fmt: {"sha256": sha(fmt.encode()), "size": 500 + i,
                  "artifactId": 100 + i, "producerJobId": 200 + i}
            for i, fmt in enumerate(FORMATS)
        }
        self.index = {
            "schemaVersion": 1, "kind": "intcad-client-stage0-lifecycle-index",
            "admissionSha256": self.admitted.sha256, "context": self.f.provider.copy(), "rows": {},
        }
        self.proofs = {}
        self.retrieved = {}
        for i, fmt in enumerate(FORMATS):
            proof = {
                "schemaVersion": 1, "kind": "package-lifecycle", "format": fmt,
                "admissionSha256": self.admitted.sha256, "context": self.f.provider.copy(),
                "source": self.f.source, "package": self.packages[fmt].copy(),
                "checks": [{"name": step, "result": "PASS"} for step in
                           ("install", "launch", "upgrade", "retention", "rollback")],
                "predecessorSha256": prerequisites.predecessors[fmt],
                "packagedNoticeSha256": prerequisites.notices[fmt],
                "tarInput": self.tar_input() if fmt in ("linux_arch", "linux_flatpak") else None,
                "timing": {
                    "runId": 9010, "runAttempt": 1, "jobId": 200 + i,
                    "ready": "2026-12-06T01:00:05Z" if fmt in ("linux_arch", "linux_flatpak")
                             else "2026-12-06T01:00:00Z",
                    "start": "2026-12-06T01:00:06Z" if fmt in ("linux_arch", "linux_flatpak")
                             else "2026-12-06T01:00:01Z",
                    "finish": "2026-12-06T01:00:08Z" if fmt in ("linux_arch", "linux_flatpak")
                              else "2026-12-06T01:00:05Z",
                },
            }
            self.index["rows"][fmt] = {"receipt": {
                "artifactId": 300 + i, "jobId": 400 + i, "runId": 9010, "runAttempt": 1,
                "kind": "independent-lifecycle-verifier",
            }}
            self.proofs[fmt] = proof
            self.seal(fmt)

    def read_current(self, _approval_id, _run_id):
        return self.decision

    def resolve(self, fmt, _descriptor):
        return self.retrieved[fmt]

    def tar_input(self):
        return {**self.packages["linux_tar"], "runId": 9010, "runAttempt": 1}

    def seal(self, fmt):
        raw = encoded(self.proofs[fmt])
        row = self.index["rows"][fmt]
        row["sha256"] = sha(raw)
        self.retrieved[fmt] = (raw, row["receipt"].copy())

    def verify(self, *, trusted_pin="default", scheduler_digests=None):
        raw = encoded(self.index)
        if trusted_pin == "default":
            trusted_pin = pin(raw)
        return self.v.verify_lifecycle_index(
            self.admitted, self.packages, raw, trusted_pin, self.resolve, self.read_current,
            scheduler_digests=scheduler_digests,
        )

    def test_l01_eight_verified_fixture_proofs_are_not_authorization(self):
        report = self.verify()
        self.assertEqual(report.status, "OFFLINE_ONLY")
        self.assertEqual(set(report.proof_digests), set(FORMATS))

    def test_l02_no_pass_without_the_exact_proof_bytes(self):
        original = self.retrieved["linux_deb"]
        for replacement in (None, (original[0][:-1], original[1]), (original[0] + b" ", original[1])):
            if replacement is None:
                del self.retrieved["linux_deb"]
            else:
                self.retrieved["linux_deb"] = replacement
            with self.subTest(present=replacement is not None), self.assertRaises(Blocked):
                self.verify()

    def test_l03_proof_requires_actual_independent_uploader(self):
        raw, receipt = self.retrieved["linux_deb"]
        self.retrieved["linux_deb"] = (raw, dict(receipt, jobId=77))
        with self.assertRaises(Blocked):
            self.verify()
        self.index["rows"]["linux_deb"]["receipt"]["jobId"] = self.packages["linux_deb"]["producerJobId"]
        self.seal("linux_deb")
        with self.assertRaises(Blocked):
            self.verify()

    def test_l04_proof_context_is_exact(self):
        proof = self.proofs["linux_deb"]
        for key, value in (("runId", 32), ("runAttempt", 2), ("workflowPath", "other.yml"),
                           ("workflowRef", "refs/heads/other"), ("workflowSha", "5" * 40)):
            old = proof["context"][key]
            proof["context"][key] = value
            self.seal("linux_deb")
            with self.subTest(key=key), self.assertRaises(Blocked):
                self.verify()
            proof["context"][key] = old
        proof["admissionSha256"] = sha(b"another admission")
        self.seal("linux_deb")
        with self.assertRaises(Blocked):
            self.verify()

    def test_l05_proof_cannot_describe_different_verified_bytes(self):
        package = self.proofs["linux_deb"]["package"]
        for key, value in (("sha256", sha(b"another package")), ("size", 3), ("artifactId", 789)):
            old = package[key]
            package[key] = value
            self.seal("linux_deb")
            with self.subTest(key=key), self.assertRaises(Blocked):
                self.verify()
            package[key] = old

    def test_l05_packaged_notices_must_match_the_approved_bytes(self):
        self.proofs["linux_deb"]["packagedNoticeSha256"] = sha(b"other notices")
        self.seal("linux_deb")
        with self.assertRaises(Blocked):
            self.verify()

    def test_l06_tar_has_its_own_proof_and_formats_cannot_swap(self):
        row = self.index["rows"].pop("linux_tar")
        with self.assertRaises(Blocked):
            self.verify()
        self.index["rows"]["linux_tar"] = row
        self.proofs["linux_tar"]["format"] = "linux_flatpak"
        self.seal("linux_tar")
        with self.assertRaises(Blocked):
            self.verify()

    def test_l07_incomplete_outcomes_never_pass(self):
        for result in ("FAIL", "SKIPPED", "NOT_RUN", "BLOCKED", "UNKNOWN"):
            self.proofs["linux_tar"]["checks"][0]["result"] = result
            self.seal("linux_tar")
            with self.subTest(result=result), self.assertRaises(Blocked):
                self.verify()

    def test_l08_no_unapproved_not_applicable(self):
        self.proofs["linux_tar"]["checks"][0]["result"] = "NOT_APPLICABLE"
        self.seal("linux_tar")
        with self.assertRaises(Blocked):
            self.verify()

    def test_l09_predecessor_digest_and_product_proof_kind(self):
        proof = self.proofs["linux_arch"]
        old = proof["predecessorSha256"]
        proof["predecessorSha256"] = sha(b"other predecessor")
        self.seal("linux_arch")
        with self.assertRaises(Blocked):
            self.verify()
        proof["predecessorSha256"] = old
        for kind in ("synthetic", "windows-scope-receipt"):
            proof["kind"] = kind
            self.seal("linux_arch")
            with self.subTest(kind=kind), self.assertRaises(Blocked):
                self.verify()

    def test_l10_missing_producer_or_other_attempt_timing(self):
        producer = self.packages["linux_rpm"].pop("producerJobId")
        with self.assertRaises(Blocked):
            self.verify()
        self.packages["linux_rpm"]["producerJobId"] = producer
        self.proofs["linux_rpm"]["timing"]["runAttempt"] = 2
        self.seal("linux_rpm")
        with self.assertRaises(Blocked):
            self.verify()

    def test_l11_index_root_is_independent(self):
        for bad in (None, pin(encoded(self.index), origin="producer")):
            with self.subTest(pin=bad), self.assertRaises(Blocked):
                self.verify(trusted_pin=bad)

    def test_l12_required_check_appears_once(self):
        steps = self.proofs["linux_deb"]["checks"]
        missing = steps.pop()
        self.seal("linux_deb")
        with self.assertRaises(Blocked):
            self.verify()
        steps.extend([missing, missing.copy()])
        self.seal("linux_deb")
        with self.assertRaises(Blocked):
            self.verify()

    def test_l13_scheduler_digest_is_only_a_consistency_check(self):
        scheduler = {fmt: row["sha256"] for fmt, row in self.index["rows"].items()}
        self.assertEqual(self.verify(scheduler_digests=scheduler).status, "OFFLINE_ONLY")
        scheduler["linux_tar"] = sha(b"other proof")
        with self.assertRaises(Blocked):
            self.verify(scheduler_digests=scheduler)

    def test_l14_timing_requires_complete_ordered_receipts_and_tar_ready(self):
        timing = self.proofs["linux_arch"]["timing"]
        for key, value in (("finish", None), ("start", "2026-12-06T01:00:06"),
                           ("finish", "2026-12-06T00:59:59Z"),
                           ("ready", "2026-12-06T01:00:04Z")):
            old = timing[key]
            timing[key] = value
            self.seal("linux_arch")
            with self.subTest(key=key, value=value), self.assertRaises(Blocked):
                self.verify()
            timing[key] = old

    def test_l15_both_consumers_bind_the_actual_tar_transport(self):
        for fmt in ("linux_arch", "linux_flatpak"):
            proof = self.proofs[fmt]
            for key, value in (("artifactId", 876), ("runId", 9009), ("runAttempt", 2)):
                proof["tarInput"] = dict(self.tar_input(), **{key: value})
                self.seal(fmt)
                with self.subTest(fmt=fmt, key=key), self.assertRaises(Blocked):
                    self.verify()
            proof["tarInput"] = self.tar_input()
            self.seal(fmt)

    def test_l16_fresh_decision_required_even_after_eight_proofs(self):
        self.decision["status"] = "WITHDRAWN"
        with self.assertRaises(Blocked):
            self.verify()
