"""Synthetic historical exact-eight needs → receipt → ZIP readback, no network."""

from copy import deepcopy
from datetime import datetime, timedelta, timezone
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import aggregate_release_draft as aggregate_module
from test_release_controller import emit_controller
import test_verify_release_bytes as fixtures


AGGREGATE = Path(__file__).with_name("aggregate_release_draft.py").resolve()
# Runs the aggregate with the fixture's trusted contract and tool lock in place
# of the shipped ones (which pin the real Git source archive): argv[1] and
# argv[2] are those files, the rest is the aggregate's own command line.
WITH_FIXTURE_CONTROL = (
    "import sys\n"
    "from pathlib import Path\n"
    "sys.path.insert(0, %r)\n"
    "import aggregate_release_draft as aggregate\n"
    "aggregate.CONTRACT, aggregate.TOOL_LOCK = Path(sys.argv[1]), Path(sys.argv[2])\n"
    "sys.argv = [%r, *sys.argv[3:]]\n"
    "aggregate.main()\n" % (str(AGGREGATE.parent), str(AGGREGATE)))
JOBS = {
    "windows_msi": "msi", "macos_dmg": "dmg", "linux_deb": "deb", "linux_rpm": "rpm",
    "linux_appimage": "appimage", "linux_tar": "tar.gz", "linux_arch": "arch",
    "linux_flatpak": "flatpak",
}
WORKFLOW_REF = "intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main"


class DraftAggregateTests(unittest.TestCase):
    def setUp(self):
        self.configure(attempt=1)

    def configure(self, *, attempt):
        self.fixture = fixtures.ReleaseByteTests()
        self.fixture.run_attempt = attempt
        self.addCleanup(self.fixture.doCleanups)
        self.fixture.setUp()
        fixture = self.fixture
        out_of_stage = tempfile.TemporaryDirectory()
        self.addCleanup(out_of_stage.cleanup)
        self.trusted = Path(out_of_stage.name)
        self.stage = fixture.independent.parent
        self.controller = self.trusted / "controller.json"
        self.scheduler = self.trusted / "scheduler.json"
        self.producer = self.trusted / "producer.json"
        self.promotion = self.trusted / "promotion-authorization.json"
        self.authority = self.trusted / "promotion-authority.json"
        self.workflow = "b" * 40
        self.decision_workflow = "a" * 40
        self.workflow_ref = WORKFLOW_REF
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
        self.scheduler.write_text(json.dumps(self.needs, sort_keys=True), encoding="utf-8")
        self.producer_record = {
            "schemaVersion": 1,
            "kind": "intcad-client-release-producer",
            "repositoryId": fixture.repository_id,
            "runId": fixture.current[0],
            "runAttempt": fixture.current[1],
            "workflowSha": self.workflow,
            "capturedAt": self.stamp(-300),
            "expiresAt": self.stamp(3600),
            "schedulerSha256": fixtures.sha(self.scheduler.read_bytes()),
        }
        self.publish_producer()
        # The later decision has a different workflow, run and attempt.
        self.decision = {
            "repositoryId": fixture.repository_id,
            "workflowRef": self.workflow_ref,
            "workflowSha": self.decision_workflow,
            "runId": fixture.current[0] + 99,
            "runAttempt": 1,
        }
        self.frozen = {
            "RELEASE_SOURCE_REVISION": fixture.expected["source_sha"],
            "RELEASE_SOURCE_TREE": self.admission["sourceTree"],
            "RELEASE_LOCK_SHA256": self.admission["lockSha256"],
            "RELEASE_ENGINE_REVISION": "d" * 40,
            "RELEASE_QUALIFICATION_SHA256": fixture.expected["qualification_sha256"],
        }
        self.promotion_record = {
            "schemaVersion": 1,
            "kind": "intcad-client-release-promotion-authorization",
            "decidedAt": self.stamp(-300),
            "expiresAt": self.stamp(3600),
            "revoked": False,
            "producer": {
                "repositoryId": fixture.repository_id, "runId": fixture.current[0],
                "runAttempt": fixture.current[1], "workflowSha": self.workflow,
            },
            "decision": dict(self.decision),
            "candidate": {
                "version": fixture.expected["version"], "sourceRef": self.admission["sourceRef"],
                "sourceRevision": self.admission["sourceRevision"],
                "sourceTree": self.admission["sourceTree"], "lockSha256": self.admission["lockSha256"],
                "engineRevision": self.frozen["RELEASE_ENGINE_REVISION"],
                "bindingSha256": self.approved["RELEASE_BINDING_SHA256"],
                "expectedSha256": self.approved["RELEASE_EXPECTED_SHA256"],
            },
            "approvals": {
                "qualificationSha256": fixture.expected["qualification_sha256"],
                "contractSha256": fixture.expected["contract_sha256"],
            },
            "formats": {
                job: {"evidenceSha256": self.needs[job]["outputs"]["evidence_sha256"]}
                for job in JOBS
            },
        }
        self.authority_record = {
            "schemaVersion": 1,
            "kind": "intcad-client-release-promotion-authority",
            "refreshedAt": self.stamp(-60),
            "expiresAt": self.stamp(1800),
            "decision": dict(self.decision),
            "activePromotionSha256": "",
        }
        self.publish_promotion()
        self.publish_authority()

    @staticmethod
    def stamp(offset):
        return (datetime.now(timezone.utc) + timedelta(seconds=offset)).strftime("%Y-%m-%dT%H:%M:%SZ")

    @staticmethod
    def iso(value):
        return value.strftime("%Y-%m-%dT%H:%M:%SZ")

    def publish_scheduler(self):
        self.scheduler.write_text(json.dumps(self.needs, sort_keys=True), encoding="utf-8")
        self.producer_record["schedulerSha256"] = fixtures.sha(self.scheduler.read_bytes())
        self.publish_producer()

    def publish_producer(self):
        self.producer.write_text(json.dumps(self.producer_record, sort_keys=True), encoding="utf-8")
        self.producer_pin = fixtures.sha(self.producer.read_bytes())

    def publish_promotion(self):
        self.promotion.write_text(json.dumps(self.promotion_record, sort_keys=True), encoding="utf-8")
        self.promotion_pin = fixtures.sha(self.promotion.read_bytes())
        if hasattr(self, "authority_record"):
            self.authority_record["activePromotionSha256"] = self.promotion_pin
            self.publish_authority()

    def publish_authority(self):
        self.authority.write_text(json.dumps(self.authority_record, sort_keys=True), encoding="utf-8")
        self.authority_pin = fixtures.sha(self.authority.read_bytes())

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

    def environment(self, **override):
        return {
            "RELEASE_REPOSITORY_ID": str(self.decision["repositoryId"]),
            "RELEASE_RUN_ID": str(self.decision["runId"]),
            "RELEASE_RUN_ATTEMPT": str(self.decision["runAttempt"]),
            "RELEASE_WORKFLOW_SHA": self.decision["workflowSha"],
            "RELEASE_WORKFLOW_REF": self.decision["workflowRef"],
            "RELEASE_CONTROLLER_SHA256": self.controller_pin,
            "RELEASE_PRODUCER_SHA256": self.producer_pin,
            "RELEASE_AUTHORITY_SHA256": self.authority_pin,
            **self.frozen,
        } | override

    def readback(
        self, *, producer_path=None, scheduler_path=None, controller_path=None,
        authority_path=None, promotion_path=None, publish_scheduler=True, publish_authority=True,
        **override,
    ):
        if publish_scheduler:
            self.publish_scheduler()
        if publish_authority:
            self.publish_authority()
        return subprocess.run(
            [sys.executable, "-B", "-c", WITH_FIXTURE_CONTROL, str(self.fixture.contract),
             str(self.fixture.tool_lock), "--stage", str(self.stage),
             "--producer", str(producer_path or self.producer),
             "--scheduler", str(scheduler_path or self.scheduler),
             "--controller", str(controller_path or self.controller),
             "--authority", str(authority_path or self.authority),
             "--promotion", str(promotion_path or self.promotion)],
            env=self.environment(**override),
            capture_output=True, text=True, timeout=5,
        )

    def run_aggregate(self, clock):
        with mock.patch.object(aggregate_module, "CONTRACT", self.fixture.contract), \
                mock.patch.object(aggregate_module, "TOOL_LOCK", self.fixture.tool_lock):
            return aggregate_module.aggregate(
                self.stage, self.producer, self.scheduler, self.controller,
                self.authority, self.promotion, self.environment(), clock=clock,
            )

    def blocked(self, reason, **override):
        result = self.readback(**override)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(reason, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_old_first_attempt_producer_promotes_after_a_later_decision(self):
        self.assertEqual(self.fixture.current, (9101, 1))
        self.assertNotEqual(self.fixture.current[0], self.decision["runId"])
        self.assertNotEqual(self.workflow, self.decision["workflowSha"])
        result = self.readback()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("8/8 producer receipts; 8 packages, 3 transports and 1 supplemental file", result.stdout)
        self.assertIn("producer run 9101/1", result.stdout)
        self.assertIn("current decision run 9200/1", result.stdout)
        self.assertIn("promotion gate satisfied", result.stdout)
        self.assertIn("frozen source", result.stdout)
        self.assertIn("no signing, publication or release authorization", result.stdout)

    def test_the_flatpak_git_source_archive_is_required_and_locked(self):
        archive = self.fixture.git_source
        content = archive.read_bytes()
        archive.unlink()
        self.blocked("supplemental file set mismatch")
        archive.write_bytes(content)
        # The contract's archive must be the control checkout's tool lock entry.
        import test_verify_release_bytes as byte_fixtures
        self.fixture.tool_lock.write_bytes(byte_fixtures.fixture_lock(content + b"other"))
        self.blocked("tool lock")

    def test_second_attempt_producer_blocks_even_with_coherent_metadata(self):
        self.configure(attempt=2)
        fixture = self.fixture
        self.assertEqual(fixture.current, (9101, 2))
        self.assertEqual(fixture.expected["run_attempt"], 2)
        self.assertEqual(json.loads(fixture.independent.read_text())["run_attempt"], 2)
        self.assertEqual(json.loads((self.stage / "inventory.json").read_text())["runAttempt"], 2)
        downloads = json.loads(fixture.observations.read_text())
        transport_name = "fixture-x86_64-pc-windows-msvc.zip"
        self.assertEqual(downloads[transport_name]["metadata"]["name"],
                         f"intcad-r9101-a2-{transport_name}")
        self.assertEqual(self.producer_record["runAttempt"], 2)
        self.assertEqual(self.admission["runAttempt"], 2)
        self.assertEqual(self.promotion_record["producer"]["runAttempt"], 2)
        self.assertEqual(json.loads(self.controller.read_text())["runAttempt"], 2)
        scheduler = json.loads(self.scheduler.read_text())
        self.assertEqual(scheduler["admit"]["outputs"]["run_attempt"], "2")
        for needed in self.needs.values():
            self.assertEqual(needed["outputs"]["run_attempt"], "2")
            if "upload_receipt" in needed["outputs"]:
                self.assertEqual(json.loads(needed["outputs"]["upload_receipt"])["runAttempt"], 2)
        self.blocked("historical producer run attempt must be the first attempt")

    def test_arbitrary_release_needs_environment_is_not_the_scheduler_snapshot(self):
        result = self.readback(RELEASE_NEEDS='{"arbitrary":"environment"}')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("8/8 producer receipts", result.stdout)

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
        outputs["run_attempt"] = "2"
        self.blocked("windows_msi run_attempt mismatch")
        outputs["run_attempt"] = "1"
        receipt = json.loads(outputs["upload_receipt"])
        name = receipt["archiveName"]
        self.assertEqual(receipt["sha256"], fixtures.sha(self.fixture.transports.joinpath(name).read_bytes()))
        outputs["upload_receipt"] = json.dumps(self.fixture.fixture_receipt(
            name, receipt["artifactId"], receipt["sha256"], receipt["runId"], 2,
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
        for env in ({"GITHUB_RUN_ATTEMPT": "2"}, {"GITHUB_WORKFLOW_SHA": "e" * 40}):
            with self.subTest(context=env):
                self.issue_controller(**env)
                self.blocked("controller context mismatch")

    def test_valid_pins_cannot_admit_a_different_binding_context_or_release(self):
        self.admit_fixture(self.admission | {"runAttempt": 2})
        self.blocked("admission binding context mismatch")
        self.admit_fixture(self.admission | {"sourceRevision": "f" * 40})
        self.blocked("release expectations disagree with admission binding")

    def test_changed_zip_bytes_block_even_with_all_receipts(self):
        self.fixture.transport.write_bytes(b"changed bytes")
        self.blocked("transport digest mismatch")

    def test_control_records_require_independent_pins_and_live_outside_stage(self):
        self.blocked("invalid producer snapshot digest pin", RELEASE_PRODUCER_SHA256="")
        self.blocked("producer snapshot digest mismatch", RELEASE_PRODUCER_SHA256=fixtures.sha(b"wrong producer"))
        self.blocked("invalid promotion authority digest pin", RELEASE_AUTHORITY_SHA256="")
        self.blocked("promotion authority digest mismatch", RELEASE_AUTHORITY_SHA256=fixtures.sha(b"wrong authority"))
        for name, path, override in (
            ("producer snapshot", self.producer, "producer_path"),
            ("historical scheduler metadata", self.scheduler, "scheduler_path"),
            ("promotion authority", self.authority, "authority_path"),
            ("promotion authorization", self.promotion, "promotion_path"),
        ):
            with self.subTest(record=name):
                nested = self.stage / f"nested-{path.name}"
                nested.write_bytes(path.read_bytes())
                self.blocked(f"{name} must be outside the offered stage",
                             **{override: nested, "publish_scheduler": False, "publish_authority": False})

    def test_missing_control_record_blocks(self):
        self.producer.unlink()
        self.blocked("cannot open producer snapshot file", publish_scheduler=False)
        self.publish_producer()
        self.controller.unlink()
        self.blocked("cannot open controller file")
        self.issue_controller()
        self.scheduler.unlink()
        self.blocked("cannot open historical scheduler metadata file", publish_scheduler=False)
        self.publish_scheduler()
        self.authority.unlink()
        self.blocked("cannot open promotion authority file", publish_authority=False)
        self.publish_authority()
        self.promotion.unlink()
        self.blocked("cannot open promotion authorization file")

    def test_changed_scheduler_snapshot_or_pin_blocks(self):
        self.scheduler.write_bytes(self.scheduler.read_bytes() + b"\n")
        self.blocked("historical scheduler metadata digest mismatch", publish_scheduler=False)
        self.publish_scheduler()
        record = deepcopy(self.producer_record)
        record["schedulerSha256"] = fixtures.sha(b"other scheduler")
        self.producer_record = record
        self.publish_producer()
        self.blocked("historical scheduler metadata digest mismatch", publish_scheduler=False)
        self.publish_scheduler()

    def test_producer_snapshot_identity_and_age_block(self):
        original = deepcopy(self.producer_record)
        for key, value, reason in (
            ("capturedAt", self.stamp(600), "producer snapshot capture time is in the future"),
            ("expiresAt", self.stamp(-60), "producer snapshot has expired"),
            ("capturedAt", "not-a-timestamp", "invalid producer snapshot capture time"),
            ("expiresAt", self.stamp(-7200), "invalid producer snapshot window"),
        ):
            with self.subTest(field=key):
                record = deepcopy(original)
                record[key] = value
                self.producer_record = record
                self.publish_producer()
                self.blocked(reason)
        self.producer_record = original
        self.publish_producer()
        for key, value, reason in (
            ("runId", self.fixture.current[0] + 1, "admit run_id mismatch"),
            ("runAttempt", self.fixture.current[1] + 1,
             "historical producer run attempt must be the first attempt"),
            ("workflowSha", "e" * 40, "controller context mismatch"),
        ):
            with self.subTest(identity=key):
                record = deepcopy(original)
                record[key] = value
                self.producer_record = record
                self.publish_producer()
                self.blocked(reason)
        self.producer_record = original
        self.publish_producer()

    def test_promotion_authorization_schema_is_exact_and_complete(self):
        original = deepcopy(self.promotion_record)
        for key in ("schemaVersion", "kind", "decidedAt", "expiresAt", "revoked",
                    "producer", "decision", "candidate", "approvals", "formats"):
            with self.subTest(field=key):
                record = deepcopy(original)
                record.pop(key)
                self.promotion_record = record
                self.publish_promotion()
                self.blocked("invalid promotion authorization fields")
        self.promotion_record = original
        self.publish_promotion()

    def test_promotion_authorization_must_cover_all_eight_formats(self):
        original = deepcopy(self.promotion_record["formats"])
        for job in JOBS:
            with self.subTest(missing=job):
                self.promotion_record["formats"] = {
                    key: deepcopy(value) for key, value in original.items() if key != job
                }
                self.publish_promotion()
                self.blocked("promotion authorization must cover exactly eight formats")
        self.promotion_record["formats"] = deepcopy(original) | {
            "unknown": {"evidenceSha256": fixtures.sha(b"extra")},
        }
        self.publish_promotion()
        self.blocked("promotion authorization must cover exactly eight formats")

    def test_another_candidate_producer_or_controller_binding_cannot_roll_forward(self):
        original = deepcopy(self.promotion_record)
        cases = (
            (("candidate", "sourceRevision"), "e" * 40, "promotion candidate source revision differs"),
            (("candidate", "sourceTree"), "e" * 40, "promotion candidate source tree differs"),
            (("candidate", "lockSha256"), fixtures.sha(b"other lock"), "promotion candidate lock differs"),
            (("candidate", "engineRevision"), "e" * 40, "current frozen Engine differs"),
            (("candidate", "bindingSha256"), fixtures.sha(b"other binding"), "promotion candidate binding differs"),
            (("candidate", "expectedSha256"), fixtures.sha(b"other expectations"),
             "promotion candidate expectations differ"),
            (("producer", "runId"), self.fixture.current[0] + 1, "promotion producer differs"),
            (("producer", "workflowSha"), "e" * 40, "promotion producer workflow differs"),
        )
        for (section, key), value, reason in cases:
            with self.subTest(field=f"{section}.{key}"):
                record = deepcopy(original)
                record[section][key] = value
                self.promotion_record = record
                self.publish_promotion()
                self.blocked(reason)

    def test_altered_qualification_contract_or_format_tool_rights_binding_blocks(self):
        original = deepcopy(self.promotion_record)
        for key, value, reason in (
            ("qualificationSha256", fixtures.sha(b"other qualification"),
             "promotion qualification differs"),
            ("contractSha256", fixtures.sha(b"other contract"), "promotion contract differs"),
        ):
            with self.subTest(approval=key):
                record = deepcopy(original)
                record["approvals"][key] = value
                self.promotion_record = record
                self.publish_promotion()
                self.blocked(reason)
        for job in ("windows_msi", "linux_tar"):
            with self.subTest(format=job):
                record = deepcopy(original)
                record["formats"][job]["evidenceSha256"] = fixtures.sha(b"other " + job.encode())
                self.promotion_record = record
                self.publish_promotion()
                self.blocked(f"promotion format evidence differs: {job}")
        evidence = self.needs["linux_tar"]["outputs"]["evidence_sha256"]
        self.needs["linux_tar"]["outputs"]["evidence_sha256"] = fixtures.sha(b"changed job evidence")
        self.promotion_record = original
        self.publish_promotion()
        self.blocked("promotion format evidence differs: linux_tar")
        self.needs["linux_tar"]["outputs"]["evidence_sha256"] = evidence

    def test_revoked_expired_or_future_authorization_blocks(self):
        original = deepcopy(self.promotion_record)
        cases = (
            ("revoked", {"revoked": True}, "release promotion authorization is revoked"),
            ("expired", {"expiresAt": self.stamp(-60)}, "promotion authorization has expired"),
            ("future decision", {"decidedAt": self.stamp(600), "expiresAt": self.stamp(1200)},
             "promotion decision time is in the future"),
            ("invalid window", {"decidedAt": self.stamp(-3600), "expiresAt": self.stamp(-7200)},
             "invalid promotion decision window"),
            ("invalid time", {"decidedAt": "not-a-timestamp"}, "invalid promotion decision time"),
        )
        for label, changes, reason in cases:
            with self.subTest(case=label):
                record = deepcopy(original)
                record.update(changes)
                self.promotion_record = record
                self.publish_promotion()
                self.blocked(reason)

    def test_authority_window_selection_and_decision_context_block(self):
        original = deepcopy(self.authority_record)
        for changes, reason in (
            ({"expiresAt": self.stamp(-30)}, "promotion authority has expired"),
            ({"refreshedAt": self.stamp(600), "expiresAt": self.stamp(1200)},
             "promotion authority refresh time is in the future"),
            ({"refreshedAt": "not-a-timestamp"}, "invalid promotion authority refresh time"),
            ({"activePromotionSha256": ""}, "invalid promotion authority active selection"),
            ({"activePromotionSha256": "sha256:bad"}, "invalid promotion authority active selection"),
        ):
            with self.subTest(changes=changes):
                record = deepcopy(original)
                record.update(changes)
                self.authority_record = record
                self.publish_authority()
                self.blocked(reason)
        self.authority_record = original
        self.publish_authority()
        for name, value in (
            ("RELEASE_RUN_ID", str(self.decision["runId"] + 1)),
            ("RELEASE_RUN_ATTEMPT", str(self.decision["runAttempt"] + 1)),
            ("RELEASE_WORKFLOW_SHA", "e" * 40),
            ("RELEASE_WORKFLOW_REF", "intgral-ai/intcad-client/.github/workflows/other.yml@refs/heads/main"),
            ("RELEASE_REPOSITORY_ID", str(self.fixture.repository_id + 1)),
        ):
            with self.subTest(decision=name):
                self.blocked("promotion authority decision differs from the current decision",
                             **{name: value})

    def test_authority_expiry_during_byte_readback_blocks_selected_authorization(self):
        base = datetime.now(timezone.utc)
        authority_expiry = base + timedelta(seconds=300)
        late = base + timedelta(seconds=600)
        self.authority_record["refreshedAt"] = self.iso(base - timedelta(seconds=60))
        self.authority_record["expiresAt"] = self.iso(authority_expiry)
        self.publish_authority()
        promotion_expiry = datetime.fromisoformat(
            self.promotion_record["expiresAt"][:-1] + "+00:00"
        )
        self.assertGreater(promotion_expiry, late)

        class Clock:
            after_bytes = False

            def __call__(self):
                return late if self.after_bytes else base

        clock = Clock()
        original = aggregate_module.readback.verify_release

        def verify(*args, **kwargs):
            result = original(*args, **kwargs)
            clock.after_bytes = True
            return result

        with mock.patch.object(aggregate_module.readback, "verify_release", new=verify):
            with self.assertRaisesRegex(
                aggregate_module.readback.Blocked, "promotion authority has expired",
            ):
                self.run_aggregate(clock)

    def test_final_authority_timestamp_equality_is_expired(self):
        base = datetime.now(timezone.utc).replace(microsecond=0)
        boundary = base + timedelta(seconds=300)
        self.authority_record["refreshedAt"] = self.iso(base - timedelta(seconds=60))
        self.authority_record["expiresAt"] = self.iso(boundary)
        self.publish_authority()

        class Clock:
            after_bytes = False

            def __call__(self):
                return boundary if self.after_bytes else base

        clock = Clock()
        original = aggregate_module.readback.verify_release

        def verify(*args, **kwargs):
            result = original(*args, **kwargs)
            clock.after_bytes = True
            return result

        with mock.patch.object(aggregate_module.readback, "verify_release", new=verify):
            with self.assertRaisesRegex(
                aggregate_module.readback.Blocked, "promotion authority has expired",
            ):
                self.run_aggregate(clock)

    def test_final_producer_timestamp_equality_is_expired(self):
        base = datetime.now(timezone.utc).replace(microsecond=0)
        boundary = base + timedelta(seconds=300)
        self.producer_record["capturedAt"] = self.iso(base - timedelta(seconds=60))
        self.producer_record["expiresAt"] = self.iso(boundary)
        self.publish_producer()

        class Clock:
            after_bytes = False

            def __call__(self):
                return boundary if self.after_bytes else base

        clock = Clock()
        original = aggregate_module.readback.verify_release

        def verify(*args, **kwargs):
            result = original(*args, **kwargs)
            clock.after_bytes = True
            return result

        with mock.patch.object(aggregate_module.readback, "verify_release", new=verify):
            with self.assertRaisesRegex(
                aggregate_module.readback.Blocked, "producer snapshot has expired",
            ):
                self.run_aggregate(clock)

    def test_final_clock_is_sampled_once_after_promotion_read(self):
        events = []
        original = aggregate_module.readback.pinned_json

        def pinned_json(path, digest, label):
            result = original(path, digest, label)
            events.append(("read", label))
            return result

        def clock():
            events.append(("clock", None))
            return datetime.now(timezone.utc)

        with mock.patch.object(aggregate_module.readback, "pinned_json", new=pinned_json):
            self.run_aggregate(clock)
        self.assertEqual(events[-1], ("clock", None))
        self.assertEqual(events.count(("clock", None)), 1)
        self.assertGreater(
            events.index(("clock", None)), events.index(("read", "promotion authorization")),
        )

    def test_superseded_active_selection_refuses_old_authorization_even_if_unexpired(self):
        self.authority_record["activePromotionSha256"] = fixtures.sha(b"new active selection")
        self.publish_authority()
        self.blocked("promotion authorization digest mismatch")

    def test_promotion_decision_context_is_bound_separately_from_producer(self):
        self.decision = self.decision | {"runId": self.decision["runId"] + 1}
        self.authority_record["decision"] = dict(self.decision)
        self.publish_authority()
        self.blocked("promotion authorization decision differs from the current decision")

    def test_missing_or_changed_frozen_release_context_blocks(self):
        for name in self.frozen:
            with self.subTest(missing=name):
                self.blocked("missing current frozen release context", **{name: ""})
        changed = (
            ("RELEASE_SOURCE_REVISION", "e" * 40, "current frozen source revision differs"),
            ("RELEASE_SOURCE_TREE", "e" * 40, "current frozen source tree differs"),
            ("RELEASE_LOCK_SHA256", fixtures.sha(b"other lock"), "current frozen lock differs"),
            ("RELEASE_ENGINE_REVISION", "e" * 40, "current frozen Engine differs"),
            ("RELEASE_QUALIFICATION_SHA256", fixtures.sha(b"other qualification"),
             "current frozen qualification differs"),
        )
        for name, value, reason in changed:
            with self.subTest(context=name):
                self.blocked(reason, **{name: value})

    def test_missing_retained_package_or_transport_bytes_blocks_promotion(self):
        for path, reason in ((self.fixture.package, "package file set mismatch"),
                             (self.fixture.transport, "transport file set mismatch")):
            with self.subTest(file=path.name):
                content = path.read_bytes()
                path.unlink()
                self.blocked(reason)
                path.write_bytes(content)


if __name__ == "__main__":
    unittest.main(verbosity=2)
