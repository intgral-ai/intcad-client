"""Pin the one owner-approved Platform record to the frozen Client candidate.

Offline only: this checks the checked-in approval against the repository's
verified fixtures and the frozen candidate's lock. It does not resolve the
candidate ref, fetch GitHub, build a desktop or authorize a release.
"""
from hashlib import sha256
from pathlib import Path
import unittest

import release_admission as admission
from platform_release_eligibility import verify_platform_release_eligibility


HERE = Path(__file__).resolve().parent
APPROVALS = HERE / "platform_eligibility_approvals.json"
FIXTURES = HERE / "fixtures"
RECORD = FIXTURES / "platform-release-eligibility-51110723708.json"
ARCHIVE = FIXTURES / "platform-release-eligibility-51110723708.zip"
CLIENT_LOCK = FIXTURES / "client-304a54a-desktop-Cargo.lock"
CONTRACT = HERE / "client_release_formats.v1.json"

SOURCE_REF = "refs/heads/release-candidate/0.1.4"
SOURCE_REVISION = "304a54a364f0def819e770972299980ba034a5f7"
SOURCE_TREE = "05f51c0ff0793ad5ad871629fbd583a9f5485d51"
ENGINE = "a8afbe1e4edaeecb3e6331c102b0e58996a3737a"
PLATFORM_RUN = 51110723708
GATE_JOB = 157876762597
ARTIFACT = 17575620998


def digest(raw):
    return "sha256:" + sha256(raw).hexdigest()


class ApprovedPlatformPinTest(unittest.TestCase):
    def test_the_single_pin_matches_the_verified_fixtures(self):
        approved = admission.load_approved_admission(
            APPROVALS, source_revision=SOURCE_REVISION,
        )
        self.assertEqual(approved.source.ref, SOURCE_REF)
        self.assertEqual(approved.source.revision, SOURCE_REVISION)
        self.assertEqual(approved.source.tree, SOURCE_TREE)
        self.assertEqual(approved.source.lock_sha256, digest(CLIENT_LOCK.read_bytes()))
        self.assertEqual(approved.version, "0.1.4")
        self.assertEqual(approved.contract_sha256, digest(CONTRACT.read_bytes()))
        pins = approved.platform_pins
        self.assertEqual(pins.workflow_id, 442788727)
        self.assertEqual(pins.artifact_id, ARTIFACT)
        self.assertEqual(pins.gate_job_id, GATE_JOB)
        self.assertEqual(pins.archive_sha256, digest(ARCHIVE.read_bytes()))
        record = pins.record
        self.assertEqual(record.control_sha, "0c881a91f5114f8c51574a604abcd308cfd2a0e4")
        self.assertEqual(record.run_id, PLATFORM_RUN)
        self.assertEqual(
            record.policy_sha256,
            "bf95741a4a88ffcabb8ae264645e591d84d73c53d1eb52a6593c9387e97e7804",
        )
        self.assertEqual(record.source_revision, ENGINE)
        self.assertEqual(
            record.source_tree, "05dda9e73b4cab6fb45feba8b3f1246df496e6b1",
        )
        self.assertEqual(
            record.source_lock_sha256,
            "194a99fa3929a15b8bad1bd14f38192df0d9954fdaeba5d174c720e88263e0e1",
        )
        self.assertEqual(record.record_sha256, digest(RECORD.read_bytes()))
        # The reviewed fixture itself must satisfy the pinned record and Engine.
        self.assertEqual(
            verify_platform_release_eligibility(
                RECORD.read_bytes(), pins=record, locked_engine_revision=ENGINE,
            ),
            record.record_sha256,
        )

    def test_the_pin_selects_only_the_frozen_revision(self):
        for other in ("0" * 40, SOURCE_TREE):
            with self.subTest(revision=other), self.assertRaises(
                    admission.AdmissionError):
                admission.load_approved_admission(
                    APPROVALS, source_revision=other,
                )

    def test_the_control_file_keeps_one_approval(self):
        text = APPROVALS.read_text(encoding="utf-8")
        self.assertEqual(text.count('"revision"'), 1)


if __name__ == "__main__":
    unittest.main()
