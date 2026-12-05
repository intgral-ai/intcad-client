"""Synthetic exact-eight needs → receipt → ZIP readback, with no network."""

from copy import deepcopy
import json
from pathlib import Path
import subprocess
import sys
import unittest

import test_verify_release_bytes as fixtures


AGGREGATE = Path(__file__).with_name("aggregate_release_draft.py").resolve()
JOBS = {
    "windows_msi": "msi", "macos_dmg": "dmg", "linux_deb": "deb", "linux_rpm": "rpm",
    "linux_appimage": "appimage", "linux_tar": "tar.gz", "linux_arch": "arch",
    "linux_flatpak": "flatpak",
}


class DraftAggregateTests(unittest.TestCase):
    def setUp(self):
        self.fixture = fixtures.ReleaseByteTests()
        self.addCleanup(self.fixture.doCleanups)
        self.fixture.setUp()
        fixture = self.fixture
        self.binding = fixtures.sha(b"synthetic admission binding")
        common = {
            "run_id": str(fixture.current[0]), "run_attempt": str(fixture.current[1]),
            "binding_sha256": self.binding,
        }
        assets = {row["format"]: row for row in fixture.expected["assets"]}
        self.needs = {"admit": {"result": "success", "outputs": common | {"approved": "true"}}}
        for job, format_ in JOBS.items():
            name = assets[format_]["archive_name"]
            self.needs[job] = {
                "result": "success",
                "outputs": common | {
                    "qualified": "true", "evidence_sha256": fixtures.sha(job.encode()),
                    "upload_receipt": json.dumps(fixture.upload_receipts[name]),
                },
            }

    def readback(self, **override):
        fixture = self.fixture
        return subprocess.run(
            [sys.executable, "-B", str(AGGREGATE), "--stage", str(fixture.independent.parent)],
            env={
                "RELEASE_NEEDS": json.dumps(self.needs),
                "RELEASE_REPOSITORY_ID": str(fixture.repository_id),
                "RELEASE_RUN_ID": str(fixture.current[0]),
                "RELEASE_RUN_ATTEMPT": str(fixture.current[1]),
                "RELEASE_BINDING_SHA256": self.binding,
                "RELEASE_EXPECTED_SHA256": fixture.expectation_pin,
                "RELEASE_DOWNLOADS_SHA256": fixture.download_pin,
            } | override,
            capture_output=True, text=True, timeout=5,
        )

    def blocked(self, reason, **override):
        result = self.readback(**override)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(reason, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_qualified_current_needs_feed_eight_packages_and_three_transports(self):
        result = self.readback()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("8/8 producer receipts; 8 packages and 3 transports", result.stdout)
        self.assertIn("9101/2", result.stdout)
        self.assertIn("no release authorization", result.stdout)

    def test_missing_receipt_from_each_job_blocks_even_with_local_receipt_file(self):
        self.assertTrue(self.fixture.receipts.is_file())
        for job in JOBS:
            with self.subTest(job=job):
                outputs = self.needs[job]["outputs"]
                original = outputs.pop("upload_receipt")
                self.blocked(f"{job} upload receipt missing")
                outputs["upload_receipt"] = original

    def test_old_job_status_or_old_receipt_blocks_even_with_unchanged_zip(self):
        outputs = self.needs["windows_msi"]["outputs"]
        outputs["run_attempt"] = "1"
        self.blocked("windows_msi run_attempt mismatch")
        outputs["run_attempt"] = "2"
        receipt = json.loads(outputs["upload_receipt"])
        name = receipt["archiveName"]
        self.assertEqual(receipt["sha256"], fixtures.sha(self.fixture.transports.joinpath(name).read_bytes()))
        outputs["upload_receipt"] = json.dumps(self.fixture.fixture_receipt(
            name, receipt["artifactId"], receipt["sha256"], receipt["runId"], 1,
        ))
        self.blocked("upload receipt run/attempt mismatch")

    def test_receipts_cannot_be_swapped_between_producers(self):
        self.needs["windows_msi"]["outputs"]["upload_receipt"] = self.needs["macos_dmg"]["outputs"]["upload_receipt"]
        self.blocked("windows_msi upload receipt transport mismatch")

    def test_conflicting_receipts_for_expected_shared_transport_block(self):
        outputs = self.needs["linux_arch"]["outputs"]
        receipt = json.loads(outputs["upload_receipt"])
        receipt["artifactId"] += 100
        outputs["upload_receipt"] = json.dumps(receipt)
        self.blocked("conflicting upload receipts for shared transport")
        receipt["artifactId"] -= 100
        receipt["schemaVersion"] = True
        outputs["upload_receipt"] = json.dumps(receipt)
        self.blocked("conflicting upload receipts for shared transport")

    def test_missing_dependency_or_unqualified_job_blocks(self):
        self.needs["unknown"] = deepcopy(self.needs["linux_tar"])
        self.blocked("incomplete or unexpected dependency set")
        self.needs.pop("unknown")
        self.needs["linux_flatpak"]["result"] = "skipped"
        self.blocked("linux_flatpak did not finish successfully")

    def test_ambiguous_or_empty_nested_receipt_blocks(self):
        outputs = self.needs["linux_tar"]["outputs"]
        outputs["upload_receipt"] = ""
        self.blocked("linux_tar upload receipt missing")
        outputs["upload_receipt"] = '{"runAttempt":2,"runAttempt":1}'
        self.blocked("linux_tar invalid upload receipt")

    def test_admission_and_download_pins_remain_independent(self):
        self.blocked("admit binding does not match independent pin", RELEASE_BINDING_SHA256="")
        self.blocked("admit binding does not match independent pin",
                     RELEASE_BINDING_SHA256=fixtures.sha(b"different admission"))
        self.blocked("invalid downloads digest pin", RELEASE_DOWNLOADS_SHA256="")

    def test_changed_zip_bytes_block_even_with_all_receipts(self):
        self.fixture.transport.write_bytes(b"changed bytes")
        self.blocked("transport digest mismatch")
