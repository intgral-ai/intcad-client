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
RECORD = FIXTURES / "platform-release-eligibility-47645199779.json"
ARCHIVE = FIXTURES / "platform-release-eligibility-47645199779.zip"
CLIENT_LOCK = FIXTURES / "client-628ad5c-desktop-Cargo.lock"
CONTRACT = HERE / "client_release_formats.v1.json"

SOURCE_REF = "refs/heads/int1501/desktop-test-0.1.4"
SOURCE_REVISION = "628ad5cf3336213f5859f098e184078a6e1da869"
SOURCE_TREE = "21529dbe36c5afcd2881c4002ef4075a43da554b"
ENGINE = "bf8988db47105666e33d29a5fad32d4d95d857db"
PLATFORM_RUN = 47645199779
GATE_JOB = 146085786682
ARTIFACT = 15988266976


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
        self.assertEqual(record.control_sha, "1932375babb9fe5b8f9905d3db48c58bbbce042b")
        self.assertEqual(record.run_id, PLATFORM_RUN)
        self.assertEqual(
            record.policy_sha256,
            "6fb1ec68c2829812885dfd84cd5fc3596f8ef568bdf2ec460dd0bc30b339ebb5",
        )
        self.assertEqual(record.source_revision, ENGINE)
        self.assertEqual(
            record.source_tree, "deec47961f6b3a7411ac508d4926ddf6be096fa2",
        )
        self.assertEqual(
            record.source_lock_sha256,
            "c70683b9fc8614bbefe38149b2047ee2aae4b49ec9493dfdcd12f8e60253d941",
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
