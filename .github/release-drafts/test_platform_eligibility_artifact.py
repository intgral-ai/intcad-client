"""Offline admission tests for the GitHub Platform eligibility archive."""

from dataclasses import replace
from datetime import datetime, timezone
from io import BytesIO
import stat
import struct
import unittest
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile, ZipInfo
from zlib import crc32

from platform_eligibility_artifact import PlatformEligibilityArtifactPins, verify_platform_eligibility_artifact
from platform_release_eligibility import PlatformEligibilityError, PlatformEligibilityPins
from test_platform_release_eligibility import CONTROL, LOCK, POLICY, RUN_ID, SOURCE, TREE, aggregate, digest, encode


MEMBER = "platform-release-eligibility.json"
GATE = "Bind three native results"
REPO_ID = 1472230006
NOW = datetime(2026, 1, 1, tzinfo=timezone.utc)


def archive_bytes(members, *, compression=ZIP_DEFLATED):
    stream = BytesIO()
    with ZipFile(stream, "w", compression=compression) as archive:
        for name, raw in members:
            archive.writestr(name, raw)
    return stream.getvalue()


class PlatformEligibilityArtifactTests(unittest.TestCase):
    def setUp(self):
        self.record = encode(aggregate())
        self.archive = archive_bytes([(MEMBER, self.record)])
        self.run = {
            "id": RUN_ID, "workflow_id": 55, "path": ".github/workflows/release-eligibility.yml",
            "event": "workflow_dispatch", "head_branch": "main", "head_sha": CONTROL, "run_attempt": 1,
            "status": "completed", "conclusion": "success",
            "repository": {"id": REPO_ID}, "head_repository": {"id": REPO_ID},
        }
        self.gate = {
            "id": 56, "name": GATE, "run_id": RUN_ID, "head_sha": CONTROL,
            "status": "completed", "conclusion": "success",
        }
        self.jobs = {"total_count": 2, "jobs": [self.gate | {"id": 57, "name": "Native regression"}, self.gate]}
        self.artifact = {
            "id": 58, "name": "platform-release-eligibility-2001-1", "expired": False,
            "expires_at": "2026-01-08T00:00:00Z", "size_in_bytes": len(self.archive), "digest": digest(self.archive),
            "workflow_run": {"id": RUN_ID, "repository_id": REPO_ID, "head_repository_id": REPO_ID,
                             "head_branch": "main", "head_sha": CONTROL},
        }
        self.record_pins = PlatformEligibilityPins(
            control_sha=CONTROL, run_id=RUN_ID, policy_sha256=POLICY, source_revision=SOURCE,
            source_tree=TREE, source_lock_sha256=LOCK, record_sha256=digest(self.record),
        )
        self.pins = PlatformEligibilityArtifactPins(
            record=self.record_pins, workflow_id=55, gate_job_id=56, artifact_id=58,
            archive_sha256=digest(self.archive),
        )

    def verify(self, **changes):
        options = {
            "run": self.run, "attempt_jobs": self.jobs, "artifact": self.artifact, "raw_archive": self.archive,
            "pins": self.pins,
            "locked_engine_revision": SOURCE, "now": NOW,
        }
        return verify_platform_eligibility_artifact(**(options | changes))

    def test_returns_record_digest_not_zip_digest(self):
        self.assertNotEqual(digest(self.record), digest(self.archive))
        self.assertEqual(self.verify(), digest(self.record))

    def test_accepts_a_streamed_zip_with_a_data_descriptor(self):
        class StreamedZip(BytesIO):
            def seek(self, *args):
                raise OSError("not seekable")

        stream = StreamedZip()
        with ZipFile(stream, "w", ZIP_DEFLATED) as archive:
            archive.writestr(MEMBER, self.record)
        self.assertEqual(self.verify_repinned_archive(stream.getvalue()), digest(self.record))

    def test_requires_completed_manual_first_run_on_platform_main_at_the_pinned_revision(self):
        for field, wrong in (
            ("id", RUN_ID + 1), ("id", str(RUN_ID)), ("workflow_id", 56), ("workflow_id", 55.0),
            ("path", ".github/workflows/release-test-inventory.yml"), ("event", "push"),
            ("head_branch", "Main"), ("head_sha", SOURCE), ("run_attempt", 2), ("run_attempt", True),
            ("status", "in_progress"), ("conclusion", "neutral"), ("repository", {"id": 1}),
            ("head_repository", {"id": str(REPO_ID)}),
        ):
            with self.subTest(field=field, value=wrong), self.assertRaises(PlatformEligibilityError):
                self.verify(run=self.run | {field: wrong})

    def test_requires_exact_successful_gate_in_the_scoped_attempt_jobs_response(self):
        for field, wrong in (
            ("id", 59), ("id", 56.0), ("name", "admit"), ("run_id", RUN_ID + 1),
            ("head_sha", SOURCE), ("status", "in_progress"), ("conclusion", "skipped"),
            ("run_attempt", 2), ("run_attempt", True), ("run_attempt", "1"),
        ):
            with self.subTest(field=field, value=wrong), self.assertRaises(PlatformEligibilityError):
                self.verify(attempt_jobs={"total_count": 1, "jobs": [self.gate | {field: wrong}]})
        for wrong in (self.gate, {"total_count": 1, "jobs": []},
                      {"total_count": 2, "jobs": [self.gate, self.gate | {"name": "alternate"}]}):
            with self.subTest(jobs=wrong), self.assertRaises(PlatformEligibilityError):
                self.verify(attempt_jobs=wrong)
        self.assertEqual(
            self.verify(attempt_jobs={"total_count": 1, "jobs": [self.gate | {"run_attempt": 1}]}),
            digest(self.record),
        )

    def test_rejects_artifact_substitutions_bad_linkage_and_expiry(self):
        for field, wrong in (
            ("id", 62), ("id", "58"), ("name", "platform-release-eligibility-2001-2"),
            ("expired", True), ("expired", 0), ("size_in_bytes", len(self.archive) + 1),
            ("size_in_bytes", float(len(self.archive))), ("digest", "sha256:" + "0" * 64),
            ("expires_at", "2026-01-01T00:00:00Z"), ("expires_at", "2026-01-08"),
            ("expires_at", "2026-02-30T00:00:00Z"), ("expires_at", None), ("workflow_run", None),
        ):
            with self.subTest(field=field, value=wrong), self.assertRaises(PlatformEligibilityError):
                self.verify(artifact=self.artifact | {field: wrong})
        for field, wrong in (
            ("id", str(RUN_ID)), ("id", RUN_ID + 1), ("repository_id", 1), ("head_repository_id", 1),
            ("head_branch", "feature"), ("head_sha", SOURCE),
        ):
            with self.subTest(linkage=field, value=wrong), self.assertRaises(PlatformEligibilityError):
                self.verify(artifact=self.artifact | {"workflow_run": self.artifact["workflow_run"] | {field: wrong}})
        with self.assertRaises(PlatformEligibilityError):
            self.verify(now=NOW.replace(tzinfo=None))

    def test_rejects_malformed_and_independently_mismatched_pins(self):
        for field, wrong in (
            ("workflow_id", True), ("gate_job_id", "56"), ("artifact_id", 0), ("artifact_id", 59),
            ("archive_sha256", "sha256:" + "0" * 64), ("archive_sha256", digest(self.archive).upper()),
            ("archive_sha256", digest(self.archive)[7:]), ("record", None),
            ("record", replace(self.record_pins, control_sha=CONTROL.upper())),
            ("record", replace(self.record_pins, run_id=True)),
        ):
            with self.subTest(field=field, value=wrong), self.assertRaises(PlatformEligibilityError):
                self.verify(pins=replace(self.pins, **{field: wrong}))

    def test_rejects_actual_zip_substitution_even_when_provider_metadata_matches_pin(self):
        mutated = self.archive[:-1] + bytes([self.archive[-1] ^ 1])
        with self.assertRaises(PlatformEligibilityError):
            self.verify(raw_archive=mutated)
        with self.assertRaises(PlatformEligibilityError):
            self.verify(raw_archive=bytearray(self.archive))

    def verify_repinned_archive(self, archive):
        # Keep the raw-record pin independent; only the transport digest is re-pinned.
        return self.verify(
            raw_archive=archive, pins=replace(self.pins, archive_sha256=digest(archive)),
            artifact=self.artifact | {"size_in_bytes": len(archive), "digest": digest(archive)},
        )

    def test_rejects_invalid_member_sets_and_member_types_even_with_valid_archive_pin(self):
        symlink = ZipInfo(MEMBER)
        symlink.create_system = 3
        symlink.external_attr = (stat.S_IFLNK | 0o777) << 16
        dos_dir = ZipInfo(MEMBER)
        dos_dir.create_system = 0
        dos_dir.external_attr = 0x10
        for name, archive in (
            ("zero members", archive_bytes([])),
            ("wrong name", archive_bytes([("other.json", self.record)])),
            ("nested path", archive_bytes([("some/" + MEMBER, self.record)])),
            ("extra", archive_bytes([(MEMBER, self.record), ("other.json", b"other")])),
            ("directory", archive_bytes([(MEMBER + "/", b"")])),
            ("DOS directory attribute", archive_bytes([(dos_dir, self.record)])),
            ("symlink", archive_bytes([(symlink, self.record)])),
            ("not ZIP", b"not ZIP"),
        ):
            with self.subTest(name=name), self.assertRaises(PlatformEligibilityError):
                self.verify_repinned_archive(archive)

    def test_rejects_encryption_flags_in_either_zip_header(self):
        central = self.archive.index(b"PK\x01\x02")
        for offset in (6, central + 8):
            with self.subTest(offset=offset), self.assertRaises(PlatformEligibilityError):
                encrypted = bytearray(self.archive)
                encrypted[offset] |= 1
                self.verify_repinned_archive(bytes(encrypted))

    def test_rejects_archive_and_expanded_limits_even_with_valid_archive_pin(self):
        oversized_record = self.record + b" " * (17 * 1024)
        for archive in (
            archive_bytes([(MEMBER, oversized_record)]),
            archive_bytes([(MEMBER, self.record + b" " * (64 * 1024))], compression=ZIP_STORED),
        ):
            with self.subTest(length=len(archive)), self.assertRaises(PlatformEligibilityError):
                self.verify_repinned_archive(archive)

    def test_rejects_false_zip_size_even_when_the_prefix_keeps_the_pinned_digest_and_crc(self):
        archive = bytearray(archive_bytes([(MEMBER, self.record + b" " * (17 * 1024))]))
        central = archive.index(b"PK\x01\x02")
        # Declare only the valid record prefix in both headers but leave the deflate stream unchanged.
        for crc_offset, size_offset in ((14, 22), (central + 16, central + 24)):
            struct.pack_into("<I", archive, crc_offset, crc32(self.record))
            struct.pack_into("<I", archive, size_offset, len(self.record))
        with self.assertRaises(PlatformEligibilityError):
            self.verify_repinned_archive(bytes(archive))

    def test_archive_admission_does_not_override_raw_record_or_desktop_engine_pins(self):
        with self.assertRaises(PlatformEligibilityError):
            self.verify_repinned_archive(archive_bytes([(MEMBER, self.record + b"\n")]))
        with self.assertRaises(PlatformEligibilityError):
            self.verify(locked_engine_revision=CONTROL)

    def test_checks_record_semantics_even_when_both_digests_match(self):
        wrong_record = encode(aggregate() | {"runId": RUN_ID + 1})
        archive = archive_bytes([(MEMBER, wrong_record)])
        with self.assertRaises(PlatformEligibilityError):
            self.verify(
                raw_archive=archive,
                artifact=self.artifact | {"size_in_bytes": len(archive), "digest": digest(archive)},
                pins=replace(self.pins, archive_sha256=digest(archive),
                             record=replace(self.record_pins, record_sha256=digest(wrong_record))),
            )
