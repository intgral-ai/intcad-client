"""Synthetic exact-eight needs → receipt → ZIP readback, with no network."""

from copy import deepcopy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_release_controller import emit_controller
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
        out_of_stage = tempfile.TemporaryDirectory()
        self.addCleanup(out_of_stage.cleanup)
        self.trusted = Path(out_of_stage.name)
        self.stage = fixture.independent.parent
        self.controller = self.trusted / "controller.json"
        self.workflow = "b" * 40
        self.admission = {
            "repositoryId": fixture.repository_id, "runId": fixture.current[0], "runAttempt": fixture.current[1],
            "workflowSha": self.workflow, "version": fixture.expected["version"], "sourceRef": "refs/heads/fixture",
            "sourceRevision": fixture.expected["source_sha"], "sourceTree": "c" * 40,
            "lockSha256": fixtures.sha(b"synthetic lock"), "qualificationSha256": fixture.expected["qualification_sha256"],
            "contractSha256": fixture.expected["contract_sha256"],
        }
        # The approved control copies and offered stage copies are separate.
        trusted_expected = self.trusted / "approved-expected.json"
        trusted_expected.write_bytes(fixture.independent.read_bytes())
        trusted_downloads = self.trusted / "observed-downloads.json"
        trusted_downloads.write_bytes(fixture.observations.read_bytes())
        self.approved = {
            "RELEASE_EXPECTED_SHA256": fixtures.sha(trusted_expected.read_bytes()),
            "RELEASE_DOWNLOADS_SHA256": fixtures.sha(trusted_downloads.read_bytes()),
        }
        self.needs = {}
        self.admit_fixture(self.admission)
        common = {
            "run_id": str(fixture.current[0]), "run_attempt": str(fixture.current[1]),
            "binding_sha256": self.approved["RELEASE_BINDING_SHA256"],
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

    def admit_fixture(self, binding):
        data = json.dumps(binding, sort_keys=True).encode()
        approved_binding = self.trusted / "approved-binding.json"
        approved_binding.write_bytes(data)
        (self.stage / "binding.json").write_bytes(data)
        digest = fixtures.sha(approved_binding.read_bytes())
        self.approved["RELEASE_BINDING_SHA256"] = digest
        for needed in self.needs.values():
            needed["outputs"]["binding_sha256"] = digest
        self.issue_controller()

    def issue_controller(self, **override):
        fixture = self.fixture
        result = emit_controller(self.approved | {
            "GITHUB_REPOSITORY_ID": str(fixture.repository_id),
            "GITHUB_RUN_ID": str(fixture.current[0]), "GITHUB_RUN_ATTEMPT": str(fixture.current[1]),
            "GITHUB_WORKFLOW_SHA": self.workflow,
        } | override)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.controller.write_bytes(result.stdout.encode())
        self.controller_pin = fixtures.sha(self.controller.read_bytes())

    def readback(self, *, controller_path=None, **override):
        fixture = self.fixture
        return subprocess.run(
            [sys.executable, "-B", str(AGGREGATE), "--stage", str(self.stage),
             "--controller", str(controller_path or self.controller)],
            env={
                "RELEASE_NEEDS": json.dumps(self.needs),
                "RELEASE_REPOSITORY_ID": str(fixture.repository_id),
                "RELEASE_RUN_ID": str(fixture.current[0]),
                "RELEASE_RUN_ATTEMPT": str(fixture.current[1]),
                "RELEASE_WORKFLOW_SHA": self.workflow,
                "RELEASE_CONTROLLER_SHA256": self.controller_pin,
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

    def test_controller_pin_is_required_and_legacy_pins_are_not_a_fallback(self):
        self.blocked("invalid controller digest pin", RELEASE_CONTROLLER_SHA256="", **self.approved)
        self.blocked("controller digest mismatch", RELEASE_CONTROLLER_SHA256=fixtures.sha(b"wrong controller"))
        self.controller.write_bytes(self.controller.read_bytes() + b"\n")
        self.blocked("controller digest mismatch")

    def test_controller_must_exist_outside_offered_stage(self):
        nested = self.stage / "controller.json"
        nested.write_bytes(self.controller.read_bytes())
        self.blocked("controller record must be outside the offered stage", controller_path=nested)
        self.controller.unlink()
        self.blocked("cannot open controller file")

    def test_independent_record_must_actually_carry_all_three_pins(self):
        record = json.loads(self.controller.read_bytes())
        for key in ("bindingSha256", "expectedSha256", "downloadsSha256"):
            with self.subTest(pin=key):
                incomplete = dict(record)
                incomplete.pop(key)
                self.controller.write_text(json.dumps(incomplete))
                self.controller_pin = fixtures.sha(self.controller.read_bytes())
                self.blocked("invalid controller record fields")

    def test_each_pinned_stage_record_is_required_and_byte_exact(self):
        for filename, label in (("binding.json", "admission binding"), ("expected.json", "expectation"),
                                ("downloads.json", "downloads")):
            with self.subTest(record=filename):
                file = self.stage / filename
                good = file.read_bytes()
                file.unlink()
                self.blocked(f"cannot open {label} file")
                file.write_bytes(good + b"\n")
                self.blocked(f"{label} digest mismatch")
                file.write_bytes(good)

    def test_admission_outputs_must_match_the_approved_binding(self):
        for needed in self.needs.values():
            needed["outputs"]["binding_sha256"] = fixtures.sha(b"another admission")
        self.blocked("admit binding does not match independent pin")

    def test_stale_controller_or_wrong_workflow_is_refused_even_with_correct_root_pin(self):
        for env in ({"GITHUB_RUN_ATTEMPT": "1"}, {"GITHUB_WORKFLOW_SHA": "e" * 40}):
            with self.subTest(context=env):
                self.issue_controller(**env)
                self.blocked("controller context mismatch")

    def test_valid_pins_cannot_admit_a_different_binding_context_or_release(self):
        self.admit_fixture(self.admission | {"runAttempt": 1})
        self.blocked("admission binding context mismatch")
        self.admit_fixture(self.admission | {"sourceRevision": "f" * 40})
        self.blocked("release expectations disagree with admission binding")

    def test_changed_zip_bytes_block_even_with_all_receipts(self):
        self.fixture.transport.write_bytes(b"changed bytes")
        self.blocked("transport digest mismatch")
