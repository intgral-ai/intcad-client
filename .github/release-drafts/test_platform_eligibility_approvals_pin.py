"""Pin the one owner-approved Platform record to the frozen Client candidate.

Offline only: this checks the checked-in approval against the repository's
verified fixtures and the frozen candidate's lock. It does not resolve the
candidate ref, fetch GitHub, build a desktop or authorize a release.
"""
from hashlib import sha256
from pathlib import Path
import unittest

import release_admission as admission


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
        self.assertEqual(pins.artifact_id, ARTIFACT)
        self.assertEqual(pins.gate_job_id, GATE_JOB)
        self.assertEqual(pins.archive_sha256, digest(ARCHIVE.read_bytes()))
        self.assertEqual(pins.record.record_sha256, digest(RECORD.read_bytes()))
        self.assertEqual(pins.record.run_id, PLATFORM_RUN)
        self.assertEqual(pins.record.source_revision, ENGINE)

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
