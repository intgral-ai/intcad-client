"""Offline contract for reusing payloads from a prior release run's record.

The prior run is the real T7.4d fixture record built by
``payload_record_workflow`` (real same-run payload/receipt artifacts and
build-info); the new run has its own admission and binding at a new control
commit. Every API call uses an in-memory fake reader; no network, secret,
runner or upload is touched.
"""

from contextlib import redirect_stderr, redirect_stdout
from copy import deepcopy
from datetime import timedelta
import io
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZipFile

SCRIPTS = str(Path(__file__).resolve().parents[1] / "scripts")
if SCRIPTS not in sys.path:
    sys.path.append(SCRIPTS)
import desktop_build_policy  # noqa: E402
import agent_tree  # noqa: E402
import package_inputs  # noqa: E402
import package_inputs_workflow as inputs_workflow  # noqa: E402
import payload_reuse  # noqa: E402
import payload_record_workflow as record_module  # noqa: E402
import release_admission  # noqa: E402
from test_package_inputs import (  # noqa: E402
    ADMISSION_ARTIFACT, ADMISSION_NAME, CALLER, DMG_PAYLOAD_NAME,
    DMG_RECEIPT_NAME, FakeReader, LINUX_ARTIFACT, LINUX_NAME,
    LINUX_RECEIPT_NAME, MSI_PAYLOAD_NAME, MSI_RECEIPT_NAME, NOW,
    REPOSITORY_ID, RUN_ID, archive, encode, git, sha,
)
from test_package_inputs_workflow import (  # noqa: E402
    CALLER_REF, read_outputs,
)
from test_package_tools import JAMMY, Opener  # noqa: E402
from test_agent_inputs import (  # noqa: E402
    AGENT_IDS, AGENT_JOB_NAMES, SMOKE_IDS, smoke_name, tree_name,
)
from test_payload_record_workflow import PayloadRecordFixture, outer_zip  # noqa: E402

NEW_RUN_ID = RUN_ID + 1000
RECORD_ARTIFACT_ID = 950001
NEW_ADMISSION_ARTIFACT_ID = 990001
RECORD_NAME = record_module.ARTIFACT_NAME


def pinned_document(text):
    return json.loads(text)


class ReuseFixture(PayloadRecordFixture):
    """A completed prior run with a measured record, and a fresh new run."""

    def setUp(self):
        super().setUp()
        # Build a real prior payload record from the same-run fixture inputs.
        record, env, outputs, root = self.assemble_record()
        self.prior_record_doc = record
        raw = (root / "publish" / record_module.RECORD_MEMBER).read_bytes()
        self.prior_record_raw = raw
        wrapped = outer_zip(root / "publish")
        self.replace(RECORD_NAME, RECORD_ARTIFACT_ID, wrapped)
        self.jobs.append({
            "id": 149700000000 + len(self.jobs) + 1,
            "run_id": RUN_ID, "run_attempt": 1,
            "head_sha": self.head_sha, "name": record_module.RECORD_JOB_NAME,
            "status": "completed", "conclusion": "success",
            "workflow_name": "Protected Client release qualification",
        })
        self.run["status"] = "completed"
        self.run["conclusion"] = "failure"
        self.prior_run = deepcopy(self.run)
        self.prior_jobs = deepcopy(self.jobs)
        self.prior_records = deepcopy(self.records)
        self.prior_blobs = dict(self.blobs)
        self.prior_head_sha = self.head_sha

        # New control commit (same source, lock, policy and account files).
        git(self.control, "commit", "--allow-empty", "-qm", "new control")
        self.head_sha = git(self.control, "rev-parse", "HEAD")
        self.binding = release_admission.build_release_binding(
            self.approved, repository_id=REPOSITORY_ID, run_id=NEW_RUN_ID,
            run_attempt=1, workflow_sha=self.head_sha)
        self.binding_raw = encode(self.binding)
        self.admission = deepcopy(self.admission)
        self.admission.update({
            "runId": NEW_RUN_ID, "workflowSha": self.head_sha,
            "bindingSha256": sha(self.binding_raw),
        })
        self.admission_archive = archive({
            "binding.json": self.binding_raw,
            "admission.json": encode(self.admission),
        })
        self.new_records = {
            ADMISSION_NAME: self.record(
                NEW_ADMISSION_ARTIFACT_ID, ADMISSION_NAME,
                self.admission_archive, run_id=NEW_RUN_ID,
                head_sha=self.head_sha),
        }
        self.new_blobs = {ADMISSION_NAME: self.admission_archive}
        self.new_run = deepcopy(self.prior_run)
        self.new_run.update({
            "id": NEW_RUN_ID, "head_sha": self.head_sha,
            "created_at": "2026-12-14T10:00:00Z",
            "status": "in_progress", "conclusion": None,
            "referenced_workflows": [{
                "path": f"{package_inputs.CALLED_WORKFLOW}@{self.head_sha}",
                "sha": self.head_sha, "ref": "refs/heads/main",
            }],
        })
        self.new_jobs = [{
            "id": 149700010000, "run_id": NEW_RUN_ID, "run_attempt": 1,
            "head_sha": self.head_sha,
            "name": CALLER + "Admit approved Platform evidence for a release",
            "status": "completed", "conclusion": "success",
            "workflow_name": "Protected Client release qualification",
        }]
        self.new_jobs += [{
            "id": 149700010001 + index, "run_id": NEW_RUN_ID,
            "run_attempt": 1, "head_sha": self.head_sha,
            "name": record_module.INPUTS_JOB_NAMES[lane],
            "status": "completed", "conclusion": "success",
            "workflow_name": "Protected Client release qualification",
        } for index, lane in enumerate(("msi", "dmg"))]
        for names in AGENT_JOB_NAMES.values():
            for name in names:
                self.new_jobs.append({
                    "id": 149700010100 + len(self.new_jobs),
                    "run_id": NEW_RUN_ID, "run_attempt": 1,
                    "head_sha": self.head_sha, "name": CALLER + name,
                    "status": "completed", "conclusion": "success",
                    "workflow_name":
                        "Protected Client release qualification",
                })
        self.metadata_overrides = {}
        # Agents and package inputs are rebuilt fresh in the new run.
        self.new_agent_ids = {
            lane: AGENT_IDS[lane] + 100000 for lane in ("linux", "msi", "dmg")
        }
        self.new_smoke_ids = {
            lane: SMOKE_IDS[lane] + 100000 for lane in ("msi", "dmg")
        }
        self.agent_locators = {}
        for lane in ("linux", "msi", "dmg"):
            tree = self.make_tree(lane, run={
                "runId": NEW_RUN_ID, "runAttempt": 1,
                "workflowSha": self.head_sha})
            self.install_new_agent(lane, tree)
        self.locators = self.make_new_locators()
        record_pin = {
            "artifactName": RECORD_NAME,
            "artifactId": RECORD_ARTIFACT_ID,
            "digest": self.prior_records[RECORD_NAME]["digest"],
            "recordSha256": sha(raw),
        }
        self.reuse = payload_reuse.build_reuse_document(
            self.prior_record_doc, record_pin)

    def install_new_agent(self, lane, tree):
        name = tree_name(lane)
        artifact_id = self.new_agent_ids[lane]
        self.new_records[name] = self.record(
            artifact_id, name, tree["artifact"], run_id=NEW_RUN_ID,
            head_sha=self.head_sha)
        self.new_blobs[name] = tree["artifact"]
        agent_locator = {
            "artifact_id": str(artifact_id),
            "artifact_digest": sha(tree["artifact"]),
            "tree_sha256": tree["tree_sha256"],
            "record_sha256": tree["record_sha256"],
        }
        if lane == "linux":
            self.agent_locators[lane] = {"agent": agent_locator}
            return
        smoke_raw = self.make_smoke(lane, tree, run={
            "runId": NEW_RUN_ID, "runAttempt": 1,
            "workflowSha": self.head_sha})
        smoke_zip = archive({agent_tree.SMOKE_RECORD_NAME: smoke_raw})
        smoke = smoke_name(lane)
        smoke_id = self.new_smoke_ids[lane]
        self.new_records[smoke] = self.record(
            smoke_id, smoke, smoke_zip, run_id=NEW_RUN_ID,
            head_sha=self.head_sha)
        self.new_blobs[smoke] = smoke_zip
        self.agent_locators[lane] = {
            "agent": agent_locator,
            "smoke": {
                "artifact_id": str(smoke_id),
                "artifact_digest": sha(smoke_zip),
                "tree_sha256": tree["tree_sha256"],
                "smoke_sha256": sha(smoke_raw),
            },
        }

    def reuse_environment(self):
        return {
            "INTCAD_REUSE_RUN_ID": str(self.reuse["sourceRunId"]),
            "INTCAD_REUSE_WORKFLOW_SHA": self.reuse["workflowSha"],
            "INTCAD_REUSE_RECORD_ARTIFACT_ID":
                str(self.reuse["record"]["artifactId"]),
            "INTCAD_REUSE_RECORD_DIGEST": self.reuse["record"]["digest"],
            "INTCAD_REUSE_RECORD_SHA256":
                self.reuse["record"]["recordSha256"],
        }

    def new_input_env(self, lane, runner, output):
        env = {
            "INTCAD_PACKAGE_INPUTS_LANE": lane,
            "INTCAD_PACKAGE_INPUTS_CONTROL": str(self.control),
            "INTCAD_PACKAGE_INPUTS_REPOSITORY": str(self.source),
            "INTCAD_PACKAGE_INPUTS_POLICY_ENABLED": "true",
            "INTCAD_PACKAGE_INPUTS_ADMIT_SOURCE_COMMIT":
                self.source_revision,
            "GITHUB_RUN_ID": str(NEW_RUN_ID),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": self.head_sha,
            "GITHUB_WORKFLOW_REF": CALLER_REF,
            "GITHUB_REPOSITORY": package_inputs.payload.REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(REPOSITORY_ID),
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_ACTOR_ID": str(package_inputs.payload.ACTOR_ID),
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "RUNNER_TEMP": str(runner),
            "GITHUB_OUTPUT": str(output),
            **self.reuse_environment(),
        }
        for key, name in inputs_workflow.ADMISSION_ENV.items():
            env[name] = self.locators["admission"][key]
        if lane == "linux":
            for key, name in inputs_workflow.BUILD_ENV.items():
                env[name] = self.locators["build"][key]
            for key, name in inputs_workflow.LINUX_ENV.items():
                env[name] = self.locators["linux"][key]
        else:
            for key, name in inputs_workflow.NATIVE_ENV.items():
                env[name] = self.locators[lane][key]
        for key, name in inputs_workflow.AGENT_ENV.items():
            env[name] = self.agent_locators[lane]["agent"][key]
        if lane != "linux":
            for key, name in inputs_workflow.SMOKE_ENV.items():
                env[name] = self.agent_locators[lane]["smoke"][key]
        return env

    def assemble_new_inputs(self, lane):
        runner = self.new_runner()
        output = self.new_output()
        env = self.new_input_env(lane, runner, output)
        handoff = inputs_workflow.assemble_from_environment(
            env, reader=FakeReader(self.routes()),
            opener=Opener(self.bodies_packaging), image=JAMMY, now=NOW)
        outputs = read_outputs(output)
        env["INTCAD_PACKAGE_INPUTS_HANDOFF_SHA256"] =             outputs["handoff_sha256"]
        publish = Path(outputs["publish"])
        wrapped = outer_zip(publish)
        artifact_name = inputs_workflow.ARTIFACT_NAMES[lane]
        artifact_id = {"linux": 1910001, "msi": 1920001,
                       "dmg": 1930001}[lane]
        self.new_records[artifact_name] = self.record(
            artifact_id, artifact_name, wrapped, run_id=NEW_RUN_ID,
            head_sha=self.head_sha)
        self.new_blobs[artifact_name] = wrapped
        pin_env = dict(env)
        pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID"] =             str(artifact_id)
        pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST"] = sha(wrapped)
        pins_text = inputs_workflow.emit_pins_from_environment(pin_env)
        return handoff, json.loads(pins_text), pins_text

    def make_new_locators(self):
        common = {
            "engine_revision": self.admission["engineRevision"],
            "source_revision": self.admission["source"]["revision"],
            "source_tree": self.admission["source"]["tree"],
            "lock_sha256": self.admission["source"]["lockSha256"],
            "workflow_sha": self.head_sha,
            "run_id": str(NEW_RUN_ID),
            "run_attempt": "1",
        }
        admission = {
            "approved": "true",
            "artifact_id": str(NEW_ADMISSION_ARTIFACT_ID),
            "artifact_digest":
                self.admission_archive_digest().removeprefix("sha256:"),
            "binding_sha256": self.admission["bindingSha256"],
            "qualification_sha256": self.admission["qualificationSha256"],
            "version": self.binding["version"],
            "source_date_epoch": self.epoch_text,
            **common,
        }
        row = self.prior_record_doc["lanes"]["linux"]
        facts = row["facts"]
        payload_pin = row["payloadArtifact"]
        receipt_pin = row["receiptArtifact"]
        linux = {
            "verified": "true",
            "artifact_id": str(payload_pin["artifactId"]),
            "archive_sha256": facts["archiveSha256"],
            "archive_bytes": str(facts["archiveBytes"]),
            "inventory_sha256": facts["inventorySha256"],
            "inventory_bytes": str(facts["inventoryBytes"]),
            "intcad_sha256": facts["binaries"]["intcad"]["sha256"],
            "intcad_bytes": str(facts["binaries"]["intcad"]["bytes"]),
            "intcad_cli_sha256": facts["binaries"]["intcad-cli"]["sha256"],
            "intcad_cli_bytes": str(facts["binaries"]["intcad-cli"]["bytes"]),
            "binding_sha256": self.admission["bindingSha256"],
            "qualification_sha256": self.admission["qualificationSha256"],
            **common,
        }
        build = {
            "artifact_id": str(payload_pin["artifactId"]),
            "archive_sha256": facts["archiveSha256"],
            "receipt_artifact_id": str(receipt_pin["artifactId"]),
            "receipt_artifact_digest": receipt_pin["digest"],
            "cache_handoff": "",
            "inventory_sha256": facts["inventorySha256"],
            "inventory_bytes": str(facts["inventoryBytes"]),
            "intcad_sha256": facts["binaries"]["intcad"]["sha256"],
            "intcad_bytes": str(facts["binaries"]["intcad"]["bytes"]),
            "intcad_cli_sha256": facts["binaries"]["intcad-cli"]["sha256"],
            "intcad_cli_bytes": str(facts["binaries"]["intcad-cli"]["bytes"]),
            **common,
        }
        result = {"admission": admission, "linux": linux, "build": build}
        for lane, kind in (("msi", "msi"), ("dmg", "dmg")):
            row = self.prior_record_doc["lanes"][lane]
            payload_pin = row["payloadArtifact"]
            receipt_pin = row["receiptArtifact"]
            result[lane] = {
                "package_payload_id": str(payload_pin["artifactId"]),
                "package_payload_sha256": payload_pin["digest"],
                "package_binary_pins": json.dumps(
                    row["facts"]["binaries"], sort_keys=True,
                    separators=(",", ":")),
                "receipt_artifact_id": str(receipt_pin["artifactId"]),
                "receipt_artifact_digest": receipt_pin["digest"],
                "cache_handoff": "",
            }
        return result

    def admission_archive_digest(self):
        return sha(self.new_blobs[ADMISSION_NAME])

    def locators_for(self, lane):
        locators = {
            "admission": deepcopy(self.locators["admission"]),
            lane: deepcopy(self.locators[lane]),
        }
        if lane == "linux":
            locators["build"] = deepcopy(self.locators["build"])
        return locators

    def routes(self):
        if not hasattr(self, "prior_run"):
            return super().routes()
        routes = {
            f"{self.prefix()}/runs/{RUN_ID}": encode(self.prior_run),
            f"{self.prefix()}/runs/{RUN_ID}/attempts/1/jobs?per_page=100":
                encode({"total_count": len(self.prior_jobs),
                        "jobs": self.prior_jobs}),
            f"{self.prefix()}/runs/{RUN_ID}/artifacts?per_page=100&page=1":
                encode({"total_count": len(self.prior_records),
                        "artifacts": list(self.prior_records.values())}),
            f"{self.prefix()}/runs/{NEW_RUN_ID}": encode(self.new_run),
            f"{self.prefix()}/runs/{NEW_RUN_ID}/attempts/1/jobs?per_page=100":
                encode({"total_count": len(self.new_jobs),
                        "jobs": self.new_jobs}),
            f"{self.prefix()}/runs/{NEW_RUN_ID}/artifacts?per_page=100&page=1":
                encode({"total_count": len(self.new_records),
                        "artifacts": list(self.new_records.values())}),
        }
        for name, record in self.prior_records.items():
            metadata = self.metadata_overrides.get(record["id"], record)
            routes[f"{self.prefix()}/artifacts/{record['id']}"] = encode(
                metadata)
            routes[f"{self.prefix()}/artifacts/{record['id']}/zip"] = \
                self.prior_blobs[name]
        for name, record in self.new_records.items():
            metadata = self.metadata_overrides.get(record["id"], record)
            routes[f"{self.prefix()}/artifacts/{record['id']}"] = encode(
                metadata)
            routes[f"{self.prefix()}/artifacts/{record['id']}/zip"] = \
                self.new_blobs[name]
        return routes

    def load_reuse(self, lane, *, reuse=None, routes=None, now=NOW,
                   work=None, candidate=None):
        if work is None:
            self._counter += 1
            work = self.directory / f"reuse-inputs-{lane}-{self._counter}"
        self.reader = FakeReader(self.routes() if routes is None else routes)
        return package_inputs.load_inputs(
            NEW_RUN_ID, self.reader, work, control=self.control,
            trusted_control_sha=self.head_sha, lane=lane,
            locators=self.locators_for(lane), now=now,
            reuse=self.reuse if reuse is None else reuse,
            candidate=self.source if candidate is None else candidate,
        )

    def fabricated_older_reuse(self):
        original = deepcopy(payload_reuse.original_pins(self.prior_record_doc))
        original["admission"]["artifactId"] += 500000
        original["admission"]["digest"] = sha(b"older-admission")
        original["admission"]["size"] = 101
        for lane in ("linux", "msi", "dmg"):
            for kind in ("payload", "receipt"):
                pin = original["lanes"][lane][kind]
                pin["artifactId"] += 500000
                pin["digest"] = sha(
                    f"older-{lane}-{kind}".encode())
                pin["size"] = 102
        for lane in ("msi", "dmg"):
            row = original["packageInputs"][lane]
            row["pinsSha256"] = sha(f"older-{lane}-pins".encode())
            row["upload"]["artifactId"] += 500000
            row["upload"]["digest"] = sha(
                f"older-{lane}-upload".encode())
        return {
            "sourceRunId": 123456,
            "workflowSha": "d" * 40,
            "sourceToolLockSha256": "sha256:" + "c" * 64,
            "record": {
                "artifactName": payload_reuse.ARTIFACT_NAME,
                "artifactId": 888888,
                "digest": sha(b"older-record-outer"),
                "recordSha256": sha(b"older-record-member"),
            },
            "originalPins": original,
        }

    def install_prior_record(self, document, *, canonical=True):
        raw = (json.dumps(document, sort_keys=True, separators=(",", ":"))
               + "\n").encode()
        member = root = None
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
            archive.writestr(record_module.RECORD_MEMBER, raw)
        wrapped = buffer.getvalue()
        record = deepcopy(self.prior_records[RECORD_NAME])
        record.update({
            "size_in_bytes": len(wrapped), "digest": sha(wrapped),
        })
        self.prior_records[RECORD_NAME] = record
        self.prior_blobs[RECORD_NAME] = wrapped
        self.prior_record_raw = raw
        self.reuse = payload_reuse.build_reuse_document(
            document, {
                "artifactName": RECORD_NAME,
                "artifactId": record["id"],
                "digest": record["digest"],
                "recordSha256": sha(raw),
            })
        return raw, wrapped

    def load_reuse_shared(self):
        root = self.directory / f"shared-work-{getattr(self, '_shared', 0)}"
        self._shared = getattr(self, "_shared", 0) + 1
        root.mkdir(mode=0o700)
        reader = FakeReader(self.routes())
        return package_inputs.load_shared_inputs(
            NEW_RUN_ID, reader, root, control=self.control,
            trusted_control_sha=self.head_sha,
            locators=self.locators_for("linux"), now=NOW,
            require_lane_jobs=False)

    def refusal(self):
        return self.assertRaises(package_inputs.Refused)


class ReusePositiveTests(ReuseFixture):
    def test_linux_reuse_loads_prior_payload_and_receipt_through_the_record(self):
        result = self.load_reuse("linux")
        self.assertIsInstance(result, package_inputs.LinuxInputs)
        self.assertEqual(result.shared.run_id, NEW_RUN_ID)
        self.assertEqual(result.shared.workflow_sha, self.head_sha)
        self.assertEqual(result.shared.binding_sha256, self.admission["bindingSha256"])
        row = self.prior_record_doc["lanes"]["linux"]
        self.assertEqual(result.payload_artifact.artifact_id, LINUX_ARTIFACT)
        self.assertEqual(result.payload_artifact.digest,
                         row["payloadArtifact"]["digest"])
        self.assertEqual(result.payload_artifact.name, LINUX_NAME)
        self.assertEqual(result.receipt.artifact_id,
                         row["receiptArtifact"]["artifactId"])
        self.assertEqual(result.receipt.digest, row["receiptArtifact"]["digest"])
        self.assertEqual(result.facts["runId"], NEW_RUN_ID)
        self.assertEqual(result.facts["workflowSha"], self.head_sha)
        self.assertEqual(result.facts["artifactId"], LINUX_ARTIFACT)
        self.assertEqual(result.facts["archiveSha256"], row["facts"]["archiveSha256"])
        self.assertEqual(result.reuse, self.reuse)
        self.assertTrue(result.build_info)

    def test_native_reuse_loads_msi_and_dmg_through_the_record(self):
        for lane in ("msi", "dmg"):
            with self.subTest(lane=lane):
                result = self.load_reuse(lane)
                self.assertIsInstance(result, package_inputs.NativeInputs)
                self.assertEqual(result.shared.run_id, NEW_RUN_ID)
                row = self.prior_record_doc["lanes"][lane]
                self.assertEqual(result.payload_artifact.artifact_id,
                                 row["payloadArtifact"]["artifactId"])
                self.assertEqual(result.payload_artifact.digest,
                                 row["payloadArtifact"]["digest"])
                self.assertEqual(result.receipt.artifact_id,
                                 row["receiptArtifact"]["artifactId"])
                self.assertEqual(result.facts, row["facts"]["binaries"])
                self.assertEqual(result.reuse, self.reuse)
                self.assertTrue(result.build_info)

    def test_dmg_reuse_retries_a_lagged_pre_start_current_run_status(self):
        run_route = f"{self.prefix()}/runs/{NEW_RUN_ID}"
        lagged = deepcopy(self.new_run)
        lagged.update({"status": "queued", "conclusion": None})
        routes = self.routes()
        routes[run_route] = [encode(lagged), routes[run_route]]
        with patch.object(package_inputs, "RUN_STATUS_RETRY_DELAYS",
                          (0.0,), create=True):
            result = self.load_reuse("dmg", routes=routes)
        self.assertEqual(result.shared.run_id, NEW_RUN_ID)

    def test_current_run_that_stays_queued_is_refused(self):
        run_route = f"{self.prefix()}/runs/{NEW_RUN_ID}"
        lagged = deepcopy(self.new_run)
        lagged.update({"status": "queued", "conclusion": None})
        routes = self.routes()
        routes[run_route] = encode(lagged)
        with patch.object(package_inputs, "RUN_STATUS_RETRY_DELAYS",
                          (0.0, 0.0), create=True):
            with self.assertRaisesRegex(
                    package_inputs.Refused, "release run is not in progress"):
                self.load_reuse("dmg", routes=routes)

    def test_resolved_record_locator_matches_pinned_verification(self):
        reader = FakeReader(self.routes())
        resolved = payload_reuse.resolve_reuse(
            reader, current_run_id=NEW_RUN_ID, shared=self.load_reuse_shared(),
            control=self.control, trusted_control_sha=self.head_sha,
            candidate=self.source, reuse_run_id=RUN_ID,
            work=self.directory / "resolved", now=NOW)
        self.assertEqual(resolved["reuse"], self.reuse)
        self.assertEqual(resolved["record"], self.prior_record_doc)

    def test_package_inputs_workflow_reuse_records_original_pins(self):
        for lane in ("msi", "dmg"):
            with self.subTest(lane=lane):
                handoff, pins, _ = self.assemble_new_inputs(lane)
                self.assertEqual(handoff["reuse"], self.reuse)
                self.assertEqual(pins["reuse"], self.reuse)
                original = self.reuse["originalPins"]["lanes"][lane]
                self.assertEqual(pins["artifacts"]["payload"],
                                 original["payload"])
                self.assertEqual(pins["artifacts"]["receipt"],
                                 original["receipt"])
                self.assertEqual(
                    pins["artifacts"]["admission"]["artifactId"],
                    NEW_ADMISSION_ARTIFACT_ID)
                _, _, pins_text = self.assemble_new_inputs(lane)
                parsed, _, _ = inputs_workflow.parse_input_pins(
                    pins_text, lane, inputs_workflow._trusted_context(
                        self.new_input_env(lane, self.new_runner(),
                                           self.new_output())),
                    self.tools_lock)
                self.assertEqual(parsed["reuse"], self.reuse)

    def test_payload_record_reuse_records_source_run_and_original_pins(self):
        input_pins = {}
        for lane in ("msi", "dmg"):
            _, _, pins_text = self.assemble_new_inputs(lane)
            input_pins[lane] = pins_text
        env = self.new_input_env("msi", self.new_runner(), self.new_output())
        env.pop("INTCAD_PACKAGE_INPUTS_LANE", None)
        for key, name in record_module.ADMISSION_ENV.items():
            env[name] = self.locators["admission"][key]
        for key, name in record_module.BUILD_ENV.items():
            env[name] = self.locators["build"][key]
        for key, name in record_module.LINUX_ENV.items():
            env[name] = self.locators["linux"][key]
        for key, name in record_module.WINDOWS_ENV.items():
            env[name] = self.locators["msi"][key]
        for key, name in record_module.MACOS_ENV.items():
            env[name] = self.locators["dmg"][key]
        env[record_module.INPUTS_MSI_PINS_ENV] = input_pins["msi"]
        env[record_module.INPUTS_DMG_PINS_ENV] = input_pins["dmg"]
        runner = Path(env["RUNNER_TEMP"])
        output = Path(env["GITHUB_OUTPUT"])
        record = record_module.assemble_from_environment(
            env, reader=FakeReader(self.routes()), now=NOW)
        self.assertEqual(record["reuse"], self.reuse)
        self.assertEqual(record["provenance"]["run"]["id"], NEW_RUN_ID)
        self.assertEqual(record["provenance"]["run"]["workflowSha"],
                         self.head_sha)
        self.assertEqual(record["reusable"]["packagingTools"]
                         ["toolLockSha256"], self.tools_lock.sha256)
        for lane in ("linux", "msi", "dmg"):
            original = self.reuse["originalPins"]["lanes"][lane]
            self.assertEqual(record["lanes"][lane]["payloadArtifact"],
                             original["payload"])
            self.assertEqual(record["lanes"][lane]["receiptArtifact"],
                             original["receipt"])
        raw = (runner / "intcad-payload-record" / "publish"
               / record_module.RECORD_MEMBER).read_bytes()
        pins_env = dict(env)
        pins_env["GITHUB_OUTPUT"] = str(self.new_output())
        pins_env[record_module.UPLOAD_ID_ENV] = "1940001"
        pins_env[record_module.UPLOAD_DIGEST_ENV] = sha(
            b"new-record-outer")
        pins_env[record_module.RECORD_SHA_ENV] = sha(raw)
        values = record_module.emit_pins_from_environment(pins_env)
        self.assertEqual(values["record_sha256"], sha(raw))

    def test_reuse_job_emits_prefixed_outputs_from_measured_lanes(self):
        runner = self.new_runner()
        output = self.new_output()
        env = {
            "INTCAD_PACKAGE_INPUTS_CONTROL": str(self.control),
            "INTCAD_PACKAGE_INPUTS_REPOSITORY": str(self.source),
            "INTCAD_PACKAGE_INPUTS_POLICY_ENABLED": "true",
            "INTCAD_PACKAGE_INPUTS_ADMIT_SOURCE_COMMIT":
                self.source_revision,
            "GITHUB_RUN_ID": str(NEW_RUN_ID),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": self.head_sha,
            "GITHUB_WORKFLOW_REF": CALLER_REF,
            "GITHUB_REPOSITORY": package_inputs.payload.REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(REPOSITORY_ID),
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_ACTOR_ID": str(package_inputs.payload.ACTOR_ID),
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "RUNNER_TEMP": str(runner),
            "GITHUB_OUTPUT": str(output),
            payload_reuse.REQUEST_ENV: str(RUN_ID),
        }
        for key, name in record_module.ADMISSION_ENV.items():
            env[name] = self.locators["admission"][key]
        result = payload_reuse.assemble_from_environment(
            env, reader=FakeReader(self.routes()), now=NOW)
        outputs = read_outputs(output)
        self.assertEqual(outputs["reuse_run_id"], str(RUN_ID))
        self.assertEqual(outputs["reuse_workflow_sha"], self.prior_head_sha)
        self.assertEqual(outputs["record_artifact_id"],
                         str(RECORD_ARTIFACT_ID))
        self.assertEqual(outputs["record_sha256"],
                         sha(self.prior_record_raw))
        self.assertEqual(outputs["build_artifact_id"], str(LINUX_ARTIFACT))
        self.assertEqual(outputs["windows_package_payload_id"],
                         str(self.prior_record_doc["lanes"]["msi"]
                             ["payloadArtifact"]["artifactId"]))
        self.assertEqual(outputs["macos_receipt_artifact_id"],
                         str(self.prior_record_doc["lanes"]["dmg"]
                             ["receiptArtifact"]["artifactId"]))
        self.assertEqual(result["reuse"], self.reuse)
        self.assertEqual(outputs["linux_verified"], "true")

    def test_packaging_tool_lock_change_is_allowed_and_recorded(self):
        prior_lock = "sha256:" + "b" * 64
        document = deepcopy(self.prior_record_doc)
        document["reusable"]["packagingTools"]["toolLockSha256"] = prior_lock
        self.install_prior_record(document)
        self.assertEqual(self.reuse["sourceToolLockSha256"], prior_lock)
        result = self.load_reuse("linux")
        self.assertEqual(result.reuse["sourceToolLockSha256"], prior_lock)
        pins = {}
        for lane in ("msi", "dmg"):
            _, _, pins_text = self.assemble_new_inputs(lane)
            pins[lane] = pins_text
        env = self.new_input_env("msi", self.new_runner(), self.new_output())
        env.pop("INTCAD_PACKAGE_INPUTS_LANE", None)
        for key, name in record_module.BUILD_ENV.items():
            env[name] = self.locators["build"][key]
        for key, name in record_module.LINUX_ENV.items():
            env[name] = self.locators["linux"][key]
        for key, name in record_module.WINDOWS_ENV.items():
            env[name] = self.locators["msi"][key]
        for key, name in record_module.MACOS_ENV.items():
            env[name] = self.locators["dmg"][key]
        env[record_module.INPUTS_MSI_PINS_ENV] = pins["msi"]
        env[record_module.INPUTS_DMG_PINS_ENV] = pins["dmg"]
        record = record_module.assemble_from_environment(
            env, reader=FakeReader(self.routes()), now=NOW)
        self.assertEqual(record["reuse"]["sourceToolLockSha256"], prior_lock)
        self.assertEqual(record["reusable"]["packagingTools"]
                         ["toolLockSha256"], self.tools_lock.sha256)
        self.assertNotEqual(prior_lock, self.tools_lock.sha256)

    def test_new_run_attempt_two_is_refused(self):
        self.new_run["run_attempt"] = 2
        with self.refusal():
            self.load_reuse("linux")

    def test_same_reuse_run_as_current_run_is_refused(self):
        reuse = deepcopy(self.reuse)
        reuse["sourceRunId"] = NEW_RUN_ID
        with self.refusal():
            self.load_reuse("linux", reuse=reuse)


class ReusePriorRunRefusalTests(ReuseFixture):
    def test_wrong_prior_workflow_path_is_refused(self):
        self.prior_run["path"] = ".github/workflows/desktop-build.yml"
        with self.refusal():
            self.load_reuse("linux")

    def test_prior_non_main_branch_is_refused(self):
        self.prior_run["head_branch"] = "release/test"
        with self.refusal():
            self.load_reuse("linux")

    def test_prior_attempt_two_is_refused(self):
        self.prior_run["run_attempt"] = 2
        with self.refusal():
            self.load_reuse("linux")

    def test_prior_other_actor_is_refused(self):
        self.prior_run["actor"]["id"] = 99
        self.prior_record_doc["provenance"]["actorId"] = 99
        with self.refusal():
            self.load_reuse("linux")

    def test_failed_payload_record_job_is_refused(self):
        job = next(row for row in self.prior_jobs
                   if row["name"] == record_module.RECORD_JOB_NAME)
        job["conclusion"] = "failure"
        with self.refusal():
            self.load_reuse("linux")

    def test_missing_payload_record_job_is_refused(self):
        self.prior_jobs[:] = [
            row for row in self.prior_jobs
            if row["name"] != record_module.RECORD_JOB_NAME]
        with self.refusal():
            self.load_reuse("linux")

    def test_prior_run_must_be_earlier_and_completed(self):
        for created_at in (
            "2026-12-14T10:00:00Z",  # same second as the current run
            "2026-12-14T11:00:00Z",  # later than the current run
            "2026-02-30T09:00:00Z",  # malformed calendar timestamp
            "2026-12-14T09:00:00+00:00",
        ):
            with self.subTest(created_at=created_at):
                self.prior_run["created_at"] = created_at
                with self.refusal():
                    self.load_reuse("linux")
        self.prior_run["created_at"] = "2026-12-14T09:00:00Z"
        for status in ("in_progress", "queued", "waiting", "pending"):
            with self.subTest(status=status):
                self.prior_run["status"] = status
                with self.refusal():
                    self.load_reuse("linux")
        self.prior_run["status"] = "completed"
        for conclusion in ("success", "failure", "cancelled", "timed_out"):
            with self.subTest(conclusion=conclusion):
                self.prior_run["conclusion"] = conclusion
                self.assertEqual(self.load_reuse("linux").shared.run_id,
                                 NEW_RUN_ID)

    def test_chained_reuse_record_is_refused(self):
        document = deepcopy(self.prior_record_doc)
        document["reuse"] = self.fabricated_older_reuse()
        self.install_prior_record(document)
        with self.assertRaisesRegex(
                package_inputs.Refused,
                payload_reuse.REUSE_CHAIN_REFUSED):
            self.load_reuse("linux")

    def test_wrong_prior_workflow_sha_is_refused(self):
        reuse = deepcopy(self.reuse)
        reuse["workflowSha"] = "f" * 40
        with self.refusal():
            self.load_reuse("linux", reuse=reuse)


class ReuseIdentityRefusalTests(ReuseFixture):
    def _valid_tampered_record(self, mutate):
        document = deepcopy(self.prior_record_doc)
        mutate(document)
        self.install_prior_record(document)

    def test_source_commit_mismatch_is_refused(self):
        def mutate(document):
            document["reusable"]["source"]["revision"] = "9" * 40
            document["reusable"]["source"]["tree"] = "8" * 40
            document["reusable"]["source"]["lockSha256"] = "sha256:" + "7" * 64
            document["provenance"]["admission"]["source"].update(
                document["reusable"]["source"])
            for lane in record_module.LANES:
                for entry in document["lanes"][lane]["buildInfo"]:
                    entry["fields"]["commit"] = "9" * 40
        self._valid_tampered_record(mutate)
        with self.refusal():
            self.load_reuse("linux")

    def test_cargo_lock_mismatch_is_refused(self):
        def mutate(document):
            lock = "sha256:" + "7" * 64
            document["reusable"]["source"]["lockSha256"] = lock
            document["provenance"]["admission"]["source"]["lockSha256"] = lock
        self._valid_tampered_record(mutate)
        with self.refusal():
            self.load_reuse("linux")

    def test_toolchain_mismatch_is_refused(self):
        def mutate(document):
            document["reusable"]["buildToolchain"]["rust"] = "1.99.2"
        self._valid_tampered_record(mutate)
        with self.refusal():
            self.load_reuse("linux")

    def test_release_environment_digest_mismatch_is_refused(self):
        def mutate(document):
            document["reusable"]["releaseEnvironment"][
                "environmentSha256"] = "sha256:" + "6" * 64
        self._valid_tampered_record(mutate)
        with self.refusal():
            self.load_reuse("linux")

    def test_same_binding_is_refused(self):
        def mutate(document):
            document["provenance"]["bindingSha256"] = \
                self.admission["bindingSha256"]
            document["provenance"]["admission"]["bindingSha256"] = \
                self.admission["bindingSha256"]
        self._valid_tampered_record(mutate)
        with self.refusal():
            self.load_reuse("linux")


class ReuseArtifactRefusalTests(ReuseFixture):
    def test_tampered_record_member_digest_is_refused(self):
        reuse = deepcopy(self.reuse)
        reuse["record"]["recordSha256"] = "sha256:" + "5" * 64
        with self.refusal():
            self.load_reuse("linux", reuse=reuse)

    def test_tampered_record_outer_digest_is_refused(self):
        record = self.prior_records[RECORD_NAME] | {
            "digest": "sha256:" + "4" * 64}
        self.prior_records[RECORD_NAME] = record
        self.metadata_overrides[record["id"]] = record
        with self.refusal():
            self.load_reuse("linux")

    def test_tampered_record_member_bytes_are_refused(self):
        raw = bytearray(self.prior_record_raw)
        raw[-2] = ord(" ")
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
            archive.writestr(record_module.RECORD_MEMBER, bytes(raw))
        wrapped = buffer.getvalue()
        record = self.prior_records[RECORD_NAME] | {
            "size_in_bytes": len(wrapped), "digest": sha(wrapped)}
        self.prior_records[RECORD_NAME] = record
        self.prior_blobs[RECORD_NAME] = wrapped
        self.metadata_overrides[record["id"]] = record
        with self.refusal():
            self.load_reuse("linux")

    def test_tampered_payload_digest_is_refused(self):
        record = self.prior_records[LINUX_NAME] | {
            "digest": "sha256:" + "3" * 64}
        self.prior_records[LINUX_NAME] = record
        self.metadata_overrides[record["id"]] = record
        with self.refusal():
            self.load_reuse("linux")

    def test_tampered_receipt_digest_is_refused(self):
        record = self.prior_records[LINUX_RECEIPT_NAME] | {
            "digest": "sha256:" + "3" * 64}
        self.prior_records[LINUX_RECEIPT_NAME] = record
        self.metadata_overrides[record["id"]] = record
        with self.refusal():
            self.load_reuse("linux")

    def test_missing_prior_record_artifact_is_refused(self):
        record = self.prior_records.pop(RECORD_NAME)
        self.metadata_overrides.pop(record["id"], None)
        with self.refusal():
            self.load_reuse("linux")

    def test_tampered_reuse_original_pins_are_refused(self):
        reuse = deepcopy(self.reuse)
        reuse["originalPins"]["lanes"]["linux"]["payload"]["digest"] = (
            "sha256:" + "9" * 64)
        with self.refusal():
            self.load_reuse("linux", reuse=reuse)

    def test_expired_prior_payload_is_refused(self):
        record = self.prior_records[LINUX_NAME] | {"expired": True}
        self.prior_records[LINUX_NAME] = record
        self.metadata_overrides[record["id"]] = record
        with self.refusal():
            self.load_reuse("linux")

    def test_short_lifetime_prior_receipt_is_refused(self):
        record = self.prior_records[MSI_RECEIPT_NAME] | {
            "expires_at": "2026-12-15T12:00:00Z"}
        self.prior_records[MSI_RECEIPT_NAME] = record
        self.metadata_overrides[record["id"]] = record
        with self.refusal():
            self.load_reuse("msi")

    def test_short_lifetime_prior_record_is_refused(self):
        record = self.prior_records[RECORD_NAME] | {
            "expires_at": "2026-12-15T12:00:00Z"}
        self.prior_records[RECORD_NAME] = record
        self.metadata_overrides[record["id"]] = record
        with self.refusal():
            self.load_reuse("linux")

    def test_name_substitution_is_refused(self):
        record = self.prior_records[LINUX_NAME] | {
            "name": "intcad-other-payload"}
        self.prior_records[LINUX_NAME] = record
        self.metadata_overrides[record["id"]] = record
        with self.refusal():
            self.load_reuse("linux")

    def test_record_artifact_name_substitution_is_refused(self):
        reuse = deepcopy(self.reuse)
        reuse["record"]["artifactName"] = "intcad-other-record"
        with self.refusal():
            self.load_reuse("linux", reuse=reuse)


class ReuseInputValidationTests(unittest.TestCase):
    def test_reuse_run_id_is_strict_positive_decimal_or_empty(self):
        self.assertIsNone(payload_reuse.parse_reuse_run_id(""))
        self.assertIsNone(payload_reuse.parse_reuse_run_id(None))
        self.assertEqual(payload_reuse.parse_reuse_run_id("123"), 123)
        for bad in ("0", "01", "+1", "-1", " 1", "1 ", "abc",
                    "1.0", "1e2", 123, True, "9" * 21):
            with self.subTest(bad=bad), self.assertRaises(
                    package_inputs.Refused):
                payload_reuse.parse_reuse_run_id(bad)

    def test_reuse_environment_is_all_or_none_and_strict(self):
        good = {
            "INTCAD_REUSE_RUN_ID": "17",
            "INTCAD_REUSE_WORKFLOW_SHA": "c" * 40,
            "INTCAD_REUSE_RECORD_ARTIFACT_ID": "950001",
            "INTCAD_REUSE_RECORD_DIGEST": "sha256:" + "a" * 64,
            "INTCAD_REUSE_RECORD_SHA256": "sha256:" + "b" * 64,
        }
        self.assertIsNone(package_inputs.intake.reuse_environment({}))
        parsed = package_inputs.intake.reuse_environment(good)
        self.assertEqual(parsed["sourceRunId"], 17)
        self.assertEqual(parsed["record"]["artifactId"], 950001)
        for key in good:
            partial = dict(good)
            partial.pop(key)
            with self.subTest(missing=key), self.assertRaises(
                    package_inputs.Refused):
                package_inputs.intake.reuse_environment(partial)
        for key, bad in (
            ("INTCAD_REUSE_RUN_ID", "01"),
            ("INTCAD_REUSE_WORKFLOW_SHA", "c" * 39),
            ("INTCAD_REUSE_RECORD_ARTIFACT_ID", "0"),
            ("INTCAD_REUSE_RECORD_DIGEST", "sha256:bad"),
            ("INTCAD_REUSE_RECORD_SHA256", "sha256:" + "b" * 64),
        ):
            env = dict(good)
            env[key] = bad
            if key == "INTCAD_REUSE_RECORD_SHA256":
                env["INTCAD_REUSE_RECORD_DIGEST"] = "sha256:" + "b" * 64
            with self.subTest(key=key), self.assertRaises(
                    package_inputs.Refused):
                package_inputs.intake.reuse_environment(env)

    def test_scoped_readers_default_closed_and_admit_exact_reuse_run(self):
        path = ("repos/intgral-ai/intcad-client/actions/runs/18/"
                "attempts/1/jobs?per_page=100")
        reader = package_inputs.GitHubReader("synthetic-token")
        self.assertEqual(reader.allowed_run_ids, frozenset())
        with self.assertRaises(package_inputs.Refused):
            reader.fetch(path, 1024)
        scoped = package_inputs.GitHubReader(
            "synthetic-token", run_id=17, reuse_run_id=18)
        self.assertEqual(scoped.allowed_run_ids, frozenset({17, 18}))
        for bad in (True, "18", 0, 10**20, 18.0):
            with self.subTest(bad=bad), self.assertRaises(
                    package_inputs.Refused):
                package_inputs.GitHubReader(
                    "synthetic-token", run_id=17, reuse_run_id=bad)
        import native_package_workflow as native_workflow
        self.assertEqual(native_workflow.Reader(
            "synthetic-token", listing_run_id=17,
            reuse_run_id=18).allowed_run_ids, frozenset({17, 18}))
        with self.assertRaises(package_inputs.Refused):
            native_workflow.Reader("synthetic-token", reuse_run_id=0)

    def test_reader_run_routes_are_default_closed_and_scoped_to_exact_ids(self):
        allowed = {
            f"repos/{package_inputs.payload.REPOSITORY}/actions/runs/17",
            f"repos/{package_inputs.payload.REPOSITORY}/actions/runs/17/attempts/1/jobs?per_page=100",
            f"repos/{package_inputs.payload.REPOSITORY}/actions/runs/17/artifacts?per_page=100&page=1",
        }
        for path in allowed:
            with self.subTest(allowed=path):
                self.assertTrue(payload_reuse.reader_allows_route(
                    path, run_ids=(17,)))
                self.assertFalse(payload_reuse.reader_allows_route(
                    path, run_ids=()))
                self.assertFalse(payload_reuse.reader_allows_route(
                    path, run_ids=(18,)))
        stale = "repos/intgral-ai/intcad-client/actions/runs/18/attempts/1/jobs?per_page=100"
        self.assertTrue(payload_reuse.reader_allows_route(stale, run_ids=(17, 18)))
        self.assertFalse(payload_reuse.reader_allows_route(stale, run_ids=(17,)))
        self.assertTrue(payload_reuse.reader_allows_route(
            "repos/intgral-ai/intcad-client/actions/artifacts/99", run_ids=()))
        for bad in (None, True, "17", 0, 10**20):
            with self.subTest(bad=bad), self.assertRaises(
                    package_inputs.Refused):
                payload_reuse.reader_allows_route(
                    stale, run_ids=(bad,))


class StrictIntegerComparisonTests(ReuseFixture):
    def test_current_run_identity_rejects_float_repository_and_actor_ids(self):
        for section, field, value in (
            ("repository", "id", float(REPOSITORY_ID)),
            ("head_repository", "id", float(REPOSITORY_ID)),
            ("actor", "id", float(package_inputs.payload.ACTOR_ID)),
        ):
            with self.subTest(section=section, field=field):
                original = self.new_run[section][field]
                self.new_run[section][field] = value
                try:
                    with self.refusal():
                        self.load_reuse("linux")
                finally:
                    self.new_run[section][field] = original

    def test_job_run_id_and_artifact_workflow_run_id_are_strict_ints(self):
        sha_commit = "a" * 40
        for value in (1.0, True):
            with self.subTest(kind="job", value=value):
                row = {
                    "name": "x", "status": "completed",
                    "conclusion": "success", "run_id": value,
                    "head_sha": sha_commit,
                }
                with self.assertRaises(package_inputs.Refused):
                    package_inputs._require_job(
                        [row], {"x": 1}, "x", run_id=1,
                        workflow_sha=sha_commit)
            with self.subTest(kind="artifact", value=value):
                record = self.record(
                    999001, "x", b"data", run_id=1,
                    head_sha=sha_commit)
                record["workflow_run"]["id"] = value
                with self.assertRaises(package_inputs.Refused):
                    package_inputs._single_artifact(
                        [record], "x", run_id=1,
                        workflow_sha=sha_commit)

    def test_native_receipt_run_id_is_a_strict_int(self):
        receipt = self.native_receipt("msi")
        receipt["run"]["run_id"] = NEW_RUN_ID
        package_inputs._validate_native_receipt(
            receipt, "msi", self.binding, run_id=NEW_RUN_ID,
            workflow_sha=self.head_sha)
        for value in (float(NEW_RUN_ID),):
            with self.subTest(value=value):
                changed = deepcopy(receipt)
                changed["run"]["run_id"] = value
                with self.assertRaises(package_inputs.Refused):
                    package_inputs._validate_native_receipt(
                        changed, "msi", self.binding,
                        run_id=NEW_RUN_ID, workflow_sha=self.head_sha)
        changed = deepcopy(receipt)
        changed["run"]["run_id"] = True
        with self.assertRaises(package_inputs.Refused):
            package_inputs._validate_native_receipt(
                changed, "msi", self.binding, run_id=1,
                workflow_sha=self.head_sha)

    def test_prior_artifact_metadata_run_id_is_a_strict_int(self):
        digest = sha(b"artifact")
        metadata = {
            "id": 950001, "name": "intcad-payload-record",
            "digest": digest, "expired": False, "size_in_bytes": 4,
            "expires_at": "2026-12-20T12:00:00Z",
            "workflow_run": {
                "id": 18, "repository_id": REPOSITORY_ID,
                "head_repository_id": REPOSITORY_ID,
                "head_branch": "main", "head_sha": "c" * 40,
            },
        }
        path = (f"repos/{package_inputs.payload.REPOSITORY}/actions/"
                "artifacts/950001")
        for prior_run_id, value in ((18, 18.0), (1, True)):
            with self.subTest(prior_run_id=prior_run_id, value=value):
                changed = deepcopy(metadata)
                changed["workflow_run"]["id"] = value
                reader = FakeReader({path: encode(changed)})
                with self.assertRaises(package_inputs.Refused):
                    payload_reuse._prior_metadata(
                        reader, name="intcad-payload-record",
                        artifact_id=950001, digest=digest, size=4,
                        prior_run_id=prior_run_id,
                        prior_workflow_sha="c" * 40, limit=1024,
                        label="prior artifact", now=NOW,
                        min_lifetime=timedelta(0))

    def test_resolve_rejects_float_workflow_run_id_in_prior_listing(self):
        record = self.prior_records[RECORD_NAME]
        clean = deepcopy(record)
        record["workflow_run"]["id"] = float(RUN_ID)
        self.prior_records[RECORD_NAME] = record
        self.metadata_overrides[record["id"]] = clean
        shared = self.load_reuse_shared()
        with self.refusal():
            payload_reuse.resolve_reuse(
                FakeReader(self.routes()), current_run_id=NEW_RUN_ID,
                shared=shared, control=self.control,
                trusted_control_sha=self.head_sha, candidate=self.source,
                reuse_run_id=RUN_ID, work=self.directory / "resolved-float",
                now=NOW)


class ReuseCliTests(unittest.TestCase):
    def test_cli_refuses_with_fixed_category_without_echoing_input(self):
        for argv, env in (([], {}), (["bad"], {}),
                          (["bad"], {package_inputs.intake.REUSE_RUN_ID_ENV:
                                     "secret-token-value"})):
            with self.subTest(argv=argv):
                stdout, stderr = io.StringIO(), io.StringIO()
                with redirect_stdout(stdout), redirect_stderr(stderr):
                    status = payload_reuse.main(argv, environ=env)
                self.assertEqual(status, 1)
                self.assertEqual(stdout.getvalue(), "")
                self.assertEqual(stderr.getvalue(),
                                 payload_reuse.REFUSED_MESSAGE + "\n")
                self.assertNotIn("secret-token-value", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
