"""Offline contract for the retained same-run payload record.

The three desktop payloads are the real T7a/T7.2/T7.3/T7.4b synthetic
same-run release built by ``test_package_inputs_workflow``: Linux payload and
receipt verification uses ``package_inputs.load_inputs``; the two native
``inputs_*`` pins come from the real control entrypoint.  All packaging tools
are existing offline fixtures; no candidate program, script, package or
installer runs, no network or secret is touched, and no artifact is uploaded.
"""

from contextlib import redirect_stderr, redirect_stdout
import copy
import dataclasses
import io
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import unittest
import warnings
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile

SCRIPTS = str(Path(__file__).resolve().parents[1] / "scripts")
if SCRIPTS not in sys.path:
    sys.path.append(SCRIPTS)
import agent_inputs  # noqa: E402
import build_info_record  # noqa: E402
import desktop_build_native  # noqa: E402
import desktop_build_policy  # noqa: E402
import desktop_build_run  # noqa: E402
import linux_build_payload as payload  # noqa: E402
import linux_build_payload_github as transport  # noqa: E402
import linux_tarball_workflow as intake  # noqa: E402
import package_assemble  # noqa: E402
import package_assemble_native as native_assemble  # noqa: E402
import native_package_workflow as native_workflow  # noqa: E402
import package_assemble_fanout as fanout  # noqa: E402
import package_inputs  # noqa: E402
import package_inputs_workflow as inputs_workflow  # noqa: E402
import payload_record_workflow as module  # noqa: E402
from test_package_inputs import (  # noqa: E402
    ADMISSION_ARTIFACT, DMG_PAYLOAD_NAME, DMG_RECEIPT_NAME, FakeReader,
    LINUX_ARTIFACT, LINUX_RECEIPT_NAME, MSI_PAYLOAD_NAME, MSI_RECEIPT_NAME,
    NOW, RUN_ID, encode, sha,
)
from test_package_inputs_workflow import (  # noqa: E402
    CALLER_REF, PackageInputsWorkflowFixture, SENTINEL, read_outputs,
)

LINUX_NAME = payload.ARTIFACT_NAME
NATIVE_NAMES = {
    "msi": (MSI_PAYLOAD_NAME, "intcad-native-package-payload-windows-2025",
            MSI_RECEIPT_NAME, "intcad-desktop-native-windows-2025"),
    "dmg": (DMG_PAYLOAD_NAME, "intcad-native-package-payload-macos-15",
            DMG_RECEIPT_NAME, "intcad-desktop-native-macos-15"),
}
ARTIFACT_NAMES = {
    "linux": (LINUX_NAME, LINUX_RECEIPT_NAME),
    "msi": NATIVE_NAMES["msi"][:2],
    "dmg": NATIVE_NAMES["dmg"][:2],
}
RECEIPT_NAMES = {
    "linux": (LINUX_NAME, LINUX_RECEIPT_NAME),
    "msi": NATIVE_NAMES["msi"][2:],
    "dmg": NATIVE_NAMES["dmg"][2:],
}
LINUX_PAYLOAD_ID = LINUX_ARTIFACT


def outer_zip(directory):
    directory = Path(directory)
    buffer = io.BytesIO()
    with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
        for path in sorted(directory.iterdir(), key=lambda item: item.name):
            archive.writestr(path.name, path.read_bytes())
    return buffer.getvalue()


class PayloadRecordFixture(PackageInputsWorkflowFixture):
    def setUp(self):
        super().setUp()
        # The fixture control policy names this checkout's synthetic admitted
        # commit; point the committed policy module at the same admitted
        # identity so release_env() reads the fixture commit's real Git object.
        for name, value in (
                ("SOURCE_COMMIT", self.source_revision),
                ("SOURCE_TREE", self.source_tree),
                ("LOCK_SHA256", self.lock_sha256),
                ("ENGINE_REV", self.admission["engineRevision"])):
            patcher = patch.object(desktop_build_policy, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        for name in (module.INPUTS_JOB_NAMES["msi"], module.INPUTS_JOB_NAMES["dmg"]):
            self.jobs.append({
                "id": 149700000000 + len(self.jobs) + 1,
                "run_id": RUN_ID, "run_attempt": 1,
                "head_sha": self.head_sha, "name": name,
                "status": "completed", "conclusion": "success",
                "workflow_name": "Protected Client release qualification",
            })
        self._native_input_pins = {}
        for lane in ("msi", "dmg"):
            self._native_input_pins[lane] = self.make_native_inputs(lane)

    def make_native_inputs(self, lane):
        handoff, env, outputs, runner, output = self.assemble(lane)
        publish = Path(outputs["publish"])
        wrapped = outer_zip(publish)
        artifact_name = inputs_workflow.ARTIFACT_NAMES[lane]
        artifact_id = 920001 if lane == "msi" else 930001
        self.replace(artifact_name, artifact_id, wrapped)
        pins_text, pins = self.emit(
            env, upload_id=str(artifact_id), digest=sha(wrapped))
        return pins_text, pins

    def record_env(self, *, runner=None, output=None, updates=None, omit=()):
        runner = self.new_runner() if runner is None else runner
        output = self.new_output() if output is None else output
        env = {
            "INTCAD_PACKAGE_INPUTS_CONTROL": str(self.control),
            "INTCAD_PACKAGE_INPUTS_REPOSITORY": str(self.source),
            "INTCAD_PACKAGE_INPUTS_POLICY_ENABLED": "true",
            "INTCAD_PACKAGE_INPUTS_ADMIT_SOURCE_COMMIT": self.source_revision,
            "GITHUB_RUN_ID": str(RUN_ID),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": self.head_sha,
            "GITHUB_WORKFLOW_REF": CALLER_REF,
            "GITHUB_REPOSITORY": payload.REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(payload.REPOSITORY_ID),
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_ACTOR_ID": str(payload.ACTOR_ID),
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "RUNNER_TEMP": str(runner),
            "GITHUB_OUTPUT": str(output),
        }
        for key, name in module.ADMISSION_ENV.items():
            env[name] = self.locators["admission"][key]
        for key, name in module.BUILD_ENV.items():
            env[name] = self.locators["build"][key]
        for key, name in module.LINUX_ENV.items():
            env[name] = self.locators["linux"][key]
        for key, name in module.WINDOWS_ENV.items():
            env[name] = self.locators["msi"][key]
        for key, name in module.MACOS_ENV.items():
            env[name] = self.locators["dmg"][key]
        env[module.INPUTS_MSI_PINS_ENV] = self._native_input_pins["msi"][0]
        env[module.INPUTS_DMG_PINS_ENV] = self._native_input_pins["dmg"][0]
        for key in omit:
            env.pop(key, None)
        for key, value in (updates or {}).items():
            env[key] = value
        return env, runner, output

    def assemble_record(self, env=None, *, reader=None, now=NOW):
        if env is None:
            env, runner, output = self.record_env()
        else:
            runner = Path(env["RUNNER_TEMP"])
            output = Path(env["GITHUB_OUTPUT"])
        record = module.assemble_from_environment(
            env,
            reader=FakeReader(self.routes())
            if reader is None else reader,
            now=now)
        outputs = read_outputs(output)
        root = runner / "intcad-payload-record"
        self.assertEqual(outputs["publish"], str(root / "publish"))
        raw = (root / "publish" / module.RECORD_MEMBER).read_bytes()
        self.assertEqual(outputs["record_sha256"], sha(raw))
        self.assertEqual(raw, (json.dumps(record, sort_keys=True,
                                          separators=(",", ":")) + "\n").encode())
        return record, env, outputs, root

    def pins_env(self, env, outputs, *, upload_id="940001", digest=None,
                 **changes):
        pin_env = dict(env)
        pin_env["GITHUB_OUTPUT"] = str(self.new_output())
        pin_env[module.UPLOAD_ID_ENV] = upload_id
        pin_env[module.UPLOAD_DIGEST_ENV] = (
            sha(b"payload-record-outer-upload") if digest is None else digest)
        pin_env[module.RECORD_SHA_ENV] = outputs["record_sha256"]
        pin_env.update(changes)
        pin_env.pop(module.TOKEN_ENV, None)
        return pin_env

    def outer_members(self, lane):
        artifact_name = inputs_workflow.ARTIFACT_NAMES[lane]
        with ZipFile(io.BytesIO(self.blobs[artifact_name])) as archive:
            return {name: archive.read(name)
                    for name in archive.namelist()}

    def make_outer(self, members, *, compression=ZIP_DEFLATED):
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=compression) as archive:
            for name in sorted(members):
                archive.writestr(name, members[name])
        return buffer.getvalue()

    def install_input_pins(self, lane, pins, outer):
        artifact_name = inputs_workflow.ARTIFACT_NAMES[lane]
        record = self.records[artifact_name]
        document = copy.deepcopy(pins)
        document["upload"]["digest"] = sha(outer)
        text = json.dumps(document, sort_keys=True, separators=(",", ":"))
        self.replace(artifact_name, record["id"], outer)
        self._native_input_pins[lane] = (text, document)
        return document

    def refusal(self):
        return self.assertRaises(package_inputs.Refused)


class PositiveRecordTests(PayloadRecordFixture):
    def test_successful_deterministic_record_and_separate_outputs(self):
        record, env, outputs, root = self.assemble_record()
        raw_path = root / "publish" / module.RECORD_MEMBER
        raw = raw_path.read_bytes()
        self.assertLessEqual(len(raw), module.MAX_RECORD_BYTES)
        self.assertEqual([path.name for path in (root / "publish").iterdir()],
                         [module.RECORD_MEMBER])
        info = raw_path.lstat()
        self.assertTrue(raw_path.is_file() and not raw_path.is_symlink())
        self.assertEqual(info.st_nlink, 1)
        text = raw.decode("utf-8")
        self.assertTrue(text.endswith("\n"))
        self.assertEqual(text, json.dumps(
            record, sort_keys=True, separators=(",", ":")) + "\n")
        for forbidden in (str(self.directory), str(self.control),
                          str(self.source), "RUNNER_TEMP", "GITHUB_OUTPUT",
                          str(self.directory / "inputs")):
            self.assertNotIn(forbidden, text)
        # No raw release environment or account values are dumped.
        for key in desktop_build_policy.RELEASE_ENV_KEYS:
            self.assertNotIn(key, text)

        # A second identical run produces the exact same bounded bytes.
        second, _, _, second_root = self.assemble_record(self.record_env()[0])
        self.assertEqual(
            raw, (second_root / "publish" / module.RECORD_MEMBER).read_bytes())
        self.assertEqual(
            raw, (json.dumps(second, sort_keys=True, separators=(",", ":"))
                  + "\n").encode())

        provenance = record["provenance"]
        self.assertEqual(provenance["repository"], {
            "name": payload.REPOSITORY, "id": payload.REPOSITORY_ID})
        self.assertEqual(provenance["actorId"], payload.ACTOR_ID)
        self.assertEqual(provenance["run"], {
            "id": RUN_ID, "attempt": 1, "workflowSha": self.head_sha})
        self.assertEqual(provenance["bindingSha256"],
                         self.admission["bindingSha256"])
        self.assertEqual(provenance["admission"], self.admission)
        self.assertEqual(provenance["admissionArtifact"], {
            "name": "intcad-release-admission",
            "artifactId": ADMISSION_ARTIFACT,
            "digest": self.records["intcad-release-admission"]["digest"],
            "size": self.records["intcad-release-admission"]["size_in_bytes"],
        })

        reusable = record["reusable"]
        self.assertEqual(reusable["version"], self.binding["version"])
        self.assertEqual(reusable["source"], {
            "revision": self.binding["sourceRevision"],
            "tree": self.binding["sourceTree"],
            "lockSha256": self.binding["lockSha256"],
        })
        self.assertEqual(reusable["sourceDateEpoch"], self.epoch_text)
        self.assertEqual(reusable["engine"], {
            "repository": payload.PLATFORM,
            "revision": self.admission["engineRevision"],
        })
        release = desktop_build_policy.release_env(self.source)
        evidence = desktop_build_policy.release_evidence(
            release, commit=self.source_revision)
        self.assertEqual(reusable["releaseEnvironment"], {
            "environmentSha256": evidence["environmentSha256"],
            "accountConfigSha256": evidence["accountConfigSha256"],
        })
        self.assertEqual(reusable["buildToolchain"]["rust"], "1.99.1")
        targets = reusable["buildToolchain"]["targets"]
        self.assertEqual(set(targets), {"linux", "msi", "dmg"})
        for lane in ("linux", "msi", "dmg"):
            platform, target = package_assemble.LANE_PLATFORMS[lane]
            self.assertEqual(targets[lane]["platform"], platform)
            self.assertEqual(targets[lane]["target"], target)
        self.assertEqual(
            targets["msi"]["rustflags"] | {}, {
                "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS":
                    "-C target-feature=+crt-static"})
        self.assertEqual(targets["linux"]["rustflags"], {})
        self.assertEqual(targets["dmg"]["rustflags"], {})
        self.assertEqual(reusable["packagingTools"]["toolLockSha256"],
                         self.tools_lock.sha256)

        lanes = record["lanes"]
        self.assertEqual(set(lanes), {"linux", "msi", "dmg"})
        all_ids = [provenance["admissionArtifact"]["artifactId"]]
        for lane in ("linux", "msi", "dmg"):
            lane_input = self.load_inputs(lane)
            row = lanes[lane]
            platform, target = package_assemble.LANE_PLATFORMS[lane]
            self.assertEqual(row["platform"], platform)
            self.assertEqual(row["target"], target)
            self.assertEqual(row["payloadArtifact"],
                             self.pin(lane_input.payload_artifact))
            self.assertEqual(row["receiptArtifact"],
                             self.pin(lane_input.receipt))
            all_ids += [row["payloadArtifact"]["artifactId"],
                        row["receiptArtifact"]["artifactId"]]
            expected_binaries = (
                lane_input.facts["binaries"] if lane == "linux"
                else lane_input.facts)
            self.assertEqual(row["facts"]["binaries"], expected_binaries)
            if lane == "linux":
                self.assertEqual(row["facts"]["archiveSha256"],
                                 lane_input.facts["archiveSha256"])
                self.assertEqual(row["facts"]["archiveBytes"],
                                 lane_input.facts["archiveBytes"])
                self.assertEqual(row["facts"]["inventorySha256"],
                                 lane_input.facts["inventorySha256"])
                self.assertEqual(row["facts"]["inventoryBytes"],
                                 lane_input.facts["inventoryBytes"])
            else:
                self.assertEqual(set(row["facts"]), {"binaries"})
            self.assertTrue(row["buildInfo"])
            for build_info in row["buildInfo"]:
                fields = build_info["fields"]
                self.assertEqual(fields["release"], "1")
                self.assertEqual(fields["version"], self.binding["version"])
                self.assertEqual(fields["commit"], self.source_revision)
                self.assertEqual(
                    fields["date"], build_info_record.utc_date(self.epoch))
                self.assertRegex(fields["account"], r"\Asha256:[0-9a-f]{64}\Z")
        self.assertEqual(len(set(all_ids)), len(all_ids))

        package_inputs = record["packageInputs"]
        self.assertEqual(set(package_inputs), {"msi", "dmg"})
        for lane, env_name in (("msi", module.INPUTS_MSI_PINS_ENV),
                               ("dmg", module.INPUTS_DMG_PINS_ENV)):
            pins_text, pins = self._native_input_pins[lane]
            self.assertEqual(package_inputs[lane], {
                "pinsSha256": sha(pins_text.encode()),
                "upload": pins["upload"],
            })

        pin_env = self.pins_env(env, outputs)
        emitted = module.emit_pins_from_environment(pin_env)
        written = read_outputs(Path(pin_env["GITHUB_OUTPUT"]))
        self.assertEqual(emitted, written)
        self.assertEqual(written, {
            "artifact_id": "940001",
            "artifact_digest": sha(b"payload-record-outer-upload"),
            "record_sha256": outputs["record_sha256"],
        })
        self.assertNotEqual(written["artifact_digest"],
                            written["record_sha256"])
        self.assertEqual(written["record_sha256"], sha(raw))

    def test_record_survives_failed_packaging_jobs_and_is_not_coupled_to_them(self):
        for name in ("Produce and verify private MSI",
                     "Produce and verify private DMG",
                     "Package and verify DEB independently",
                     "Produce and verify private Flatpak"):
            self.jobs.append({
                "id": 149700000000 + len(self.jobs) + 1,
                "run_id": RUN_ID, "run_attempt": 1,
                "head_sha": self.head_sha,
                "name": payload_record_job_name(name),
                "status": "completed", "conclusion": "failure",
                "workflow_name": "Protected Client release qualification",
            })
        record, _, _, _ = self.assemble_record()
        self.assertEqual(record["provenance"]["run"]["id"], RUN_ID)

    def test_assemble_and_pins_run_no_candidate_code(self):
        sentinel = self.directory / "candidate-was-executed"
        script = self.source / "desktop" / "candidate-script.sh"
        script.write_text(f"#!/bin/sh\ntouch {sentinel}\n")
        script.chmod(0o755)
        calls = []
        real_run = subprocess.run
        real_popen = subprocess.Popen

        def record_run(argv, *args, **kwargs):
            calls.append((list(argv), kwargs.get("env")))
            return real_run(argv, *args, **kwargs)

        def record_popen(argv, *args, **kwargs):
            calls.append((list(argv), kwargs.get("env")))
            return real_popen(argv, *args, **kwargs)

        env, _, _ = self.record_env()
        with patch.object(subprocess, "run", side_effect=record_run), \
                patch.object(subprocess, "Popen", side_effect=record_popen):
            record, env, outputs, root = self.assemble_record(env)
            module.emit_pins_from_environment(self.pins_env(env, outputs))
        self.assertFalse(sentinel.exists())
        self.assertTrue(calls)
        for argv, call_env in calls:
            self.assertEqual(argv[0], "git", argv)
            self.assertNotIn(str(script), argv)
            self.assertNotIn("candidate-script.sh", " ".join(argv))
            if call_env is not None:
                self.assertNotIn(module.TOKEN_ENV, call_env)
        self.assertEqual(record["reusable"]["source"]["revision"],
                         self.source_revision)
        # The candidate checkout was read only as Git objects; no file changed.
        self.assertEqual(script.read_text(), f"#!/bin/sh\ntouch {sentinel}\n")


def payload_record_job_name(name):
    return package_inputs.CALLER_PREFIX + name


class RefusalRecordTests(PayloadRecordFixture):
    def test_cross_lane_admission_run_and_duplicate_artifact_mismatches(self):
        real = package_inputs.load_inputs

        def override(lane, mutate):
            def wrapper(*args, **kwargs):
                result = real(*args, **kwargs)
                actual = kwargs.get("lane", args[5] if len(args) > 5 else None)
                return mutate(result) if actual == lane else result
            return wrapper

        def different_binding(result):
            shared = dataclasses.replace(
                result.shared,
                binding=result.shared.binding | {
                    "sourceRevision": "9" * 40})
            return dataclasses.replace(result, shared=shared)

        def different_run(result):
            shared = dataclasses.replace(
                result.shared, run_id=result.shared.run_id + 1)
            return dataclasses.replace(result, shared=shared)

        def different_epoch(result):
            shared = dataclasses.replace(
                result.shared,
                source_date_epoch=str(int(result.shared.source_date_epoch) + 1))
            return dataclasses.replace(result, shared=shared)

        def different_admission(result):
            shared = dataclasses.replace(
                result.shared,
                admission=result.shared.admission | {
                    "workflowSha": "8" * 40})
            return dataclasses.replace(result, shared=shared)

        def duplicated_payload(result):
            return dataclasses.replace(
                result, payload_artifact=result.receipt)

        def cross_lane_duplicate(result):
            pin = dataclasses.replace(
                result.payload_artifact, artifact_id=LINUX_PAYLOAD_ID)
            return dataclasses.replace(result, payload_artifact=pin)

        def duplicate_digest(result):
            pin = dataclasses.replace(
                result.payload_artifact, digest=result.receipt.digest)
            return dataclasses.replace(result, payload_artifact=pin)

        cases = {
            "binding": different_binding,
            "run": different_run,
            "epoch": different_epoch,
            "admission": different_admission,
            "duplicate payload/receipt": duplicated_payload,
            "cross-lane duplicate ID": cross_lane_duplicate,
            "different IDs same digest": duplicate_digest,
        }
        for label, mutate in cases.items():
            for lane in ("msi", "dmg"):
                with self.subTest(label=label, lane=lane):
                    env, _, output = self.record_env()
                    with patch.object(package_inputs, "load_inputs",
                                      side_effect=override(lane, mutate)):
                        with self.refusal():
                            module.assemble_from_environment(
                                env, reader=FakeReader(
                                    self.routes()), now=NOW)
                    self.assertNotIn("publish", read_outputs(output))

    def test_distinct_ids_with_same_measured_digest_are_refused(self):
        real = package_inputs.load_inputs

        def wrapper(*args, **kwargs):
            result = real(*args, **kwargs)
            lane = kwargs.get("lane", args[5] if len(args) > 5 else None)
            if lane == "linux":
                pin = dataclasses.replace(
                    result.receipt, digest=result.payload_artifact.digest)
                return dataclasses.replace(result, receipt=pin)
            return result

        env, _, output = self.record_env()
        with patch.object(package_inputs, "load_inputs", side_effect=wrapper):
            with self.refusal():
                module.assemble_from_environment(
                    env, reader=FakeReader(self.routes()), now=NOW)
        self.assertNotIn("publish", read_outputs(output))

    def test_absent_or_substituted_payload_and_receipt_are_refused(self):
        names = [
            LINUX_NAME, LINUX_RECEIPT_NAME,
            MSI_PAYLOAD_NAME, MSI_RECEIPT_NAME,
            DMG_PAYLOAD_NAME, DMG_RECEIPT_NAME,
        ]
        for mode in ("absent", "substituted", "wrong-name"):
            for name in names:
                with self.subTest(mode=mode, artifact=name):
                    saved_records = dict(self.records)
                    saved_blobs = dict(self.blobs)
                    try:
                        if mode == "absent":
                            self.records.pop(name)
                            self.blobs.pop(name)
                        elif mode == "substituted":
                            record = self.records[name]
                            self.replace(name, record["id"], b"substituted")
                        else:
                            record = self.records[name]
                            other = "other-" + name
                            moved = copy.deepcopy(record)
                            moved["name"] = other
                            self.records[other] = moved
                            self.blobs[other] = self.blobs[name]
                            self.records.pop(name)
                            self.blobs.pop(name)
                        env, _, output = self.record_env()
                        with self.refusal():
                            module.assemble_from_environment(
                                env, reader=FakeReader(
                                    self.routes()), now=NOW)
                        self.assertNotIn("publish", read_outputs(output))
                    finally:
                        self.records = saved_records
                        self.blobs = saved_blobs

    def test_toolchain_and_environment_drift_are_refused(self):
        with patch.object(desktop_build_native, "RUST", "1.98.0"):
            env, _, output = self.record_env()
            with self.refusal():
                module.assemble_from_environment(
                    env, reader=FakeReader(self.routes()),
                    now=NOW)
        with patch.object(desktop_build_run, "RUST", "1.98.0"):
            env, _, output = self.record_env()
            with self.refusal():
                module.assemble_from_environment(
                    env, reader=FakeReader(self.routes()),
                    now=NOW)
        account, _ = desktop_build_policy.account_config()
        altered = dict(account)
        altered[desktop_build_policy.ACCOUNT_KEYS[0]] += "-drift"
        with patch.object(desktop_build_policy, "account_config",
                          return_value=(altered, "sha256:" + "0" * 64)):
            env, _, output = self.record_env()
            with self.refusal():
                module.assemble_from_environment(
                    env, reader=FakeReader(self.routes()),
                    now=NOW)
        tampered = desktop_build_policy.release_evidence(
            desktop_build_policy.release_env(self.source),
            commit=self.source_revision)
        tampered = tampered | {"environmentSha256": "sha256:" + "1" * 64}
        with patch.object(desktop_build_policy, "release_evidence",
                          return_value=tampered):
            env, _, output = self.record_env()
            with self.refusal():
                module.assemble_from_environment(
                    env, reader=FakeReader(self.routes()),
                    now=NOW)

    def test_mismatched_epoch_within_the_same_utc_day_is_refused(self):
        epoch = self.epoch
        delta = 1 if build_info_record.utc_date(epoch + 1) == \
            build_info_record.utc_date(epoch) else -1
        other = epoch + delta
        self.assertEqual(build_info_record.utc_date(other),
                         build_info_record.utc_date(epoch))
        # The GUI date is identical, so only an exact epoch comparison catches it.
        env, _, output = self.record_env(updates={
            module.ADMISSION_ENV["source_date_epoch"]: str(other)})
        with self.refusal():
            module.assemble_from_environment(
                env, reader=FakeReader(self.routes()), now=NOW)
        self.assertNotIn("publish", read_outputs(output))

    def test_trusted_context_policy_and_source_guards_refuse_before_reads(self):
        bad = {
            "policy disabled": {
                "INTCAD_PACKAGE_INPUTS_POLICY_ENABLED": "false"},
            "policy empty": {"INTCAD_PACKAGE_INPUTS_POLICY_ENABLED": ""},
            "direct dispatch": {
                "GITHUB_WORKFLOW_REF": (
                    "intgral-ai/intcad-client/.github/workflows/"
                    "desktop-build.yml@refs/heads/main")},
            "event push": {"GITHUB_EVENT_NAME": "push"},
            "second attempt": {"GITHUB_RUN_ATTEMPT": "2"},
            "other actor": {"GITHUB_ACTOR_ID": "99"},
            "unprotected": {"GITHUB_REF_PROTECTED": "false"},
            "other ref": {"GITHUB_REF": "refs/heads/other"},
            "fork": {"GITHUB_REPOSITORY": "fork/intcad-client"},
            "other repo id": {"GITHUB_REPOSITORY_ID": "42"},
            "invalid run id": {"GITHUB_RUN_ID": "0"},
            "invalid workflow sha": {"GITHUB_WORKFLOW_SHA": "nope"},
            "control path relative": {
                "INTCAD_PACKAGE_INPUTS_CONTROL": "control"},
            "candidate path missing": {
                "INTCAD_PACKAGE_INPUTS_REPOSITORY": str(
                    self.directory / "missing")},
        }
        for label, updates in bad.items():
            with self.subTest(label=label):
                env, _, output = self.record_env(updates=updates)
                reader = FakeReader({})
                with self.refusal():
                    module.assemble_from_environment(
                        env, reader=reader, now=NOW)
                self.assertEqual(reader.requests, [])
                self.assertNotIn("publish", read_outputs(output))
        env, _, output = self.record_env(updates={
            "INTCAD_PACKAGE_INPUTS_ADMIT_SOURCE_COMMIT": "c" * 40})
        with self.refusal():
            module.assemble_from_environment(
                env, reader=FakeReader(self.routes()), now=NOW)
        self.assertNotIn("publish", read_outputs(output))

    def test_missing_or_malformed_input_job_pins_and_job_failures_refuse(self):
        env, _, _ = self.record_env(omit=[module.INPUTS_MSI_PINS_ENV])
        with self.refusal():
            module.assemble_from_environment(
                env, reader=FakeReader(self.routes()), now=NOW)
        env, _, _ = self.record_env(updates={module.INPUTS_DMG_PINS_ENV: ""})
        with self.refusal():
            module.assemble_from_environment(
                env, reader=FakeReader(self.routes()), now=NOW)
        pins_text, pins = self._native_input_pins["msi"]
        # Non-canonical text and mismatched binding/source/version/artifacts.
        cases = {
            "non-canonical": pins_text + " ",
            "bad json": "{",
            "other binding": json.dumps(
                pins | {"bindingSha256": "sha256:" + "a" * 64},
                sort_keys=True, separators=(",", ":")),
            "other version": json.dumps(
                pins | {"version": "9.9.9"},
                sort_keys=True, separators=(",", ":")),
            "other source": json.dumps(
                pins | {"source": pins["source"] | {"tree": "d" * 40}},
                sort_keys=True, separators=(",", ":")),
            "other date": json.dumps(
                pins | {"sourceDateEpoch": str(self.epoch + 1)},
                sort_keys=True, separators=(",", ":")),
            "other tool lock": json.dumps(
                pins | {"toolLockSha256": "sha256:" + "b" * 64},
                sort_keys=True, separators=(",", ":")),
            "other payload pin": json.dumps(
                pins | {"artifacts": pins["artifacts"] | {
                    "payload": pins["artifacts"]["payload"] | {
                        "digest": "sha256:" + "e" * 64}}},
                sort_keys=True, separators=(",", ":")),
            "other receipt pin": json.dumps(
                pins | {"artifacts": pins["artifacts"] | {
                    "receipt": pins["artifacts"]["receipt"] | {
                        "artifactId": pins["artifacts"]["receipt"]["artifactId"] + 1}}},
                sort_keys=True, separators=(",", ":")),
            "wrong lane pins": self._native_input_pins["dmg"][0],
            "wrong kind value": json.dumps(
                pins | {"kind": inputs_workflow.PLACEHOLDER},
                sort_keys=True, separators=(",", ":")),
            "wrong kind type": json.dumps(
                pins | {"kind": 1},
                sort_keys=True, separators=(",", ":")),
        }
        for label, changed in cases.items():
            with self.subTest(label=label):
                env, _, output = self.record_env(updates={
                    module.INPUTS_MSI_PINS_ENV: changed})
                with self.refusal():
                    module.assemble_from_environment(
                        env, reader=FakeReader(self.routes()),
                        now=NOW)
                self.assertNotIn("publish", read_outputs(output))
        # A failed input job in the run is refused independently of its pins.
        saved = list(self.jobs)
        try:
            for job in self.jobs:
                if job["name"] == module.INPUTS_JOB_NAMES["msi"]:
                    job["conclusion"] = "failure"
            env, _, output = self.record_env()
            with self.refusal():
                module.assemble_from_environment(
                    env, reader=FakeReader(self.routes()),
                    now=NOW)
        finally:
            self.jobs = saved

    def test_input_outer_upload_is_live_measured_and_members_match(self):
        artifact_name = inputs_workflow.ARTIFACT_NAMES["msi"]
        original_pins_text, original_pins = self._native_input_pins["msi"]
        original_record = copy.deepcopy(self.records[artifact_name])
        original_blob = self.blobs[artifact_name]

        def restore():
            self.records[artifact_name] = copy.deepcopy(original_record)
            self.blobs[artifact_name] = original_blob
            self._native_input_pins["msi"] = (
                original_pins_text, original_pins)

        def pins_text(document):
            return json.dumps(
                document, sort_keys=True, separators=(",", ":"))

        def tampered_outer(*, change_member=True):
            with ZipFile(io.BytesIO(original_blob)) as archive:
                entries = {name: archive.read(name)
                           for name in archive.namelist()}
            if change_member:
                entries["inventory-msi.json"] += b" "
            buffer = io.BytesIO()
            with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
                for name in sorted(entries):
                    archive.writestr(name, entries[name])
            return buffer.getvalue()

        def run_refused():
            env, _, output = self.record_env()
            with self.refusal():
                module.assemble_from_environment(
                    env, reader=FakeReader(self.routes()), now=NOW)
            self.assertNotIn("publish", read_outputs(output))

        try:
            # Absent input artifact.
            self.records.pop(artifact_name)
            self.blobs.pop(artifact_name)
            run_refused()
            restore()

            # Same name replaced by another artifact ID.
            other_id = original_record["id"] + 1000
            self.records[artifact_name] = self.record(
                other_id, artifact_name, original_blob)
            run_refused()
            restore()

            # Pins carry a wrong outer upload digest.
            pins = copy.deepcopy(original_pins)
            pins["upload"]["digest"] = "sha256:" + "9" * 64
            self._native_input_pins["msi"] = (
                pins_text(pins), pins)
            run_refused()
            restore()

            # Live metadata/bytes differ from the pinned digest.
            self.replace(artifact_name, original_record["id"], b"other-upload")
            run_refused()
            restore()

            # Outer upload is expired or lacks the minimum lifetime.
            expired = copy.deepcopy(original_record)
            expired["expired"] = True
            self.records[artifact_name] = expired
            run_refused()
            restore()
            short = copy.deepcopy(original_record)
            short["expires_at"] = "2026-12-15T12:00:00Z"
            self.records[artifact_name] = short
            run_refused()
            restore()

            # Outer upload is live and its digest matches, but a member differs
            # from the pins.
            changed = tampered_outer()
            self.replace(artifact_name, original_record["id"], changed)
            pins = copy.deepcopy(original_pins)
            pins["upload"]["digest"] = sha(changed)
            self._native_input_pins["msi"] = (pins_text(pins), pins)
            run_refused()
            restore()

            # Extra outer member is refused by the exact member-set check.
            with ZipFile(io.BytesIO(original_blob)) as archive:
                entries = {name: archive.read(name)
                           for name in archive.namelist()}
            entries["extra.json"] = b"{}"
            buffer = io.BytesIO()
            with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
                for name in sorted(entries):
                    archive.writestr(name, entries[name])
            extra = buffer.getvalue()
            self.replace(artifact_name, original_record["id"], extra)
            pins = copy.deepcopy(original_pins)
            pins["upload"]["digest"] = sha(extra)
            self._native_input_pins["msi"] = (pins_text(pins), pins)
            run_refused()
            restore()

            # The untouched live upload still succeeds.
            env, _, output = self.record_env()
            module.assemble_from_environment(
                env, reader=FakeReader(self.routes()), now=NOW)
            self.assertIn("publish", read_outputs(output))
        finally:
            restore()

    def test_validator_rejects_distinct_ids_with_duplicate_digests(self):
        record, _, _, _ = self.assemble_record()
        cases = {
            "input upload digest equals lane payload": lambda doc: (
                doc["packageInputs"]["msi"]["upload"].__setitem__(
                    "digest", doc["lanes"]["linux"]["payloadArtifact"]["digest"])),
            "admission digest equals lane receipt": lambda doc: (
                doc["provenance"]["admissionArtifact"].__setitem__(
                    "digest", doc["lanes"]["dmg"]["receiptArtifact"]["digest"])),
            "two lane payloads share a digest": lambda doc: (
                doc["lanes"]["msi"]["payloadArtifact"].__setitem__(
                    "digest", doc["lanes"]["linux"]["payloadArtifact"]["digest"])),
        }
        for label, mutate in cases.items():
            with self.subTest(label=label):
                changed = copy.deepcopy(record)
                mutate(changed)
                with self.refusal():
                    module._validate_record(changed)

    def test_large_msi_approval_member_above_16mib_is_accepted(self):
        artifact_name = inputs_workflow.ARTIFACT_NAMES["msi"]
        pins_text, pins = self._native_input_pins["msi"]
        original_record = copy.deepcopy(self.records[artifact_name])
        original_blob = self.blobs[artifact_name]
        try:
            members = self.outer_members("msi")
            with ZipFile(io.BytesIO(members["approval-msi.zip"])) as archive:
                approval = {name: archive.read(name)
                            for name in archive.namelist()}
            approval["files/mastra-agent/node.exe"] = (
                b"\0" * (17 * 1024 * 1024))
            buffer = io.BytesIO()
            with ZipFile(buffer, "w", compression=ZIP_STORED) as archive:
                for name in sorted(approval):
                    archive.writestr(name, approval[name])
            large = buffer.getvalue()
            self.assertGreater(len(large), inputs_workflow.MSI_APPROVAL_BYTES)
            self.assertGreater(len(large), 16 * 1024 * 1024)
            members["approval-msi.zip"] = large
            outer = self.make_outer(members)
            document = copy.deepcopy(pins)
            document["members"]["approval-msi.zip"] = sha(large)
            document["formats"]["msi"]["approvalArchiveSha256"] = sha(large)
            # Persist pins with updated upload digest after building the outer.
            document["upload"]["digest"] = sha(outer)
            text = json.dumps(
                document, sort_keys=True, separators=(",", ":"))
            self.replace(artifact_name, original_record["id"], outer)
            self._native_input_pins["msi"] = (text, document)
            record, env, outputs, _ = self.assemble_record()
            self.assertEqual(record["packageInputs"]["msi"]["upload"]["digest"],
                             sha(outer))
        finally:
            self.records[artifact_name] = copy.deepcopy(original_record)
            self.blobs[artifact_name] = original_blob
            self._native_input_pins["msi"] = (pins_text, pins)

    def test_shared_member_limits_are_single_source_and_bounded_streaming(self):
        # Shared limits match the producer's archive/evidence/manifest limits.
        self.assertEqual(
            inputs_workflow.member_limits("msi")["approval-msi.zip"],
            native_workflow.ZIP_LIMIT)
        self.assertGreater(
            inputs_workflow.member_limits("msi")["approval-msi.zip"],
            inputs_workflow.MSI_APPROVAL_BYTES)
        self.assertEqual(
            inputs_workflow.member_limits("linux")["approval-tar.zip"],
            intake.MAX_APPROVAL_ARCHIVE_BYTES)
        self.assertEqual(
            inputs_workflow.member_limits("linux")["approval-arch.zip"],
            intake.MAX_APPROVAL_ARCHIVE_BYTES)
        self.assertEqual(
            inputs_workflow.member_limits("linux")["auxiliary.zip"],
            intake.MAX_AUXILIARY_ARCHIVE_BYTES)
        self.assertEqual(
            inputs_workflow.member_limits("dmg")["stage-manifest.json"],
            native_assemble.MAX_STAGE_MANIFEST_BYTES)
        self.assertEqual(inputs_workflow.MSI_APPROVAL_BYTES,
                         16 * 1024 * 1024)
        self.assertEqual(intake.MAX_APPROVAL_BYTES, 16 * 1024 * 1024)
        self.assertEqual(fanout.MAX_APPROVAL_BYTES, 64 * 1024)
        self.assertEqual(inputs_workflow.EVIDENCE_LIMIT, 64 * 1024 * 1024)
        for lane in ("linux", "msi", "dmg"):
            limits = inputs_workflow.member_limits(lane)
            self.assertEqual(set(limits), inputs_workflow.member_set(lane))
            self.assertEqual(
                inputs_workflow.upload_limit(lane),
                sum(limits.values()) + 1024 * 1024)
            self.assertGreaterEqual(
                inputs_workflow.upload_limit(lane),
                max(limits.values()))
        # The producer copies members through the same shared limits.
        env, _, _ = self.make_env("msi")
        real = inputs_workflow.member_limits

        def tight(lane):
            limits = dict(real(lane))
            if lane == "msi":
                limits["approval-msi.zip"] = 1
            return limits

        with patch.object(inputs_workflow, "member_limits", side_effect=tight):
            with self.refusal():
                self.assemble("msi", env=env)

    def test_outer_member_over_limit_declared_mismatch_and_duplicates_refused(self):
        artifact_name = inputs_workflow.ARTIFACT_NAMES["dmg"]
        pins_text, pins = self._native_input_pins["dmg"]
        original_record = copy.deepcopy(self.records[artifact_name])
        original_blob = self.blobs[artifact_name]

        def restore():
            self.records[artifact_name] = copy.deepcopy(original_record)
            self.blobs[artifact_name] = original_blob
            self._native_input_pins["dmg"] = (pins_text, pins)

        def run_refused():
            env, _, output = self.record_env()
            with self.refusal():
                module.assemble_from_environment(
                    env, reader=FakeReader(self.routes()), now=NOW)
            self.assertNotIn("publish", read_outputs(output))

        try:
            # Member just over the shared DMG manifest limit.
            too_big = b"\0" * (
                inputs_workflow.member_limits("dmg")["stage-manifest.json"] + 1)
            members = self.outer_members("dmg")
            members["stage-manifest.json"] = too_big
            outer = self.make_outer(members)
            doc = copy.deepcopy(pins)
            doc["members"]["stage-manifest.json"] = sha(too_big)
            doc["formats"]["dmg"]["manifestSha256"] = sha(too_big)
            doc["formats"]["dmg"]["manifestBytes"] = len(too_big)
            doc["upload"]["digest"] = sha(outer)
            text = json.dumps(doc, sort_keys=True, separators=(",", ":"))
            self.replace(artifact_name, original_record["id"], outer)
            self._native_input_pins["dmg"] = (text, doc)
            run_refused()
            restore()

            # Declared uncompressed size in the ZIP headers differs from the
            # actual streamed member bytes (one byte smaller).
            content = b"manifest-bytes"
            raw_outer = self.make_outer({"stage-manifest.json": content})
            changed = bytearray(raw_outer)
            local = changed.find(b"PK\x03\x04")
            central = changed.find(b"PK\x01\x02")
            declared = struct.unpack_from("<I", changed, local + 22)[0]
            self.assertEqual(declared, len(content))
            struct.pack_into("<I", changed, local + 22, declared - 1)
            self.assertEqual(
                struct.unpack_from("<I", changed, central + 24)[0], declared)
            struct.pack_into("<I", changed, central + 24, declared - 1)
            bad_declared = bytes(changed)
            doc = copy.deepcopy(pins)
            doc["members"]["stage-manifest.json"] = sha(content)
            doc["formats"]["dmg"]["manifestSha256"] = sha(content)
            doc["formats"]["dmg"]["manifestBytes"] = len(content)
            doc["upload"]["digest"] = sha(bad_declared)
            text = json.dumps(doc, sort_keys=True, separators=(",", ":"))
            self.replace(artifact_name, original_record["id"], bad_declared)
            self._native_input_pins["dmg"] = (text, doc)
            run_refused()
            restore()

            # Duplicate member names in the outer archive.
            buffer = io.BytesIO()
            with warnings.catch_warnings():
                warnings.simplefilter("ignore")
                with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
                    archive.writestr("stage-manifest.json", content)
                    archive.writestr("stage-manifest.json", content)
            duplicate = buffer.getvalue()
            doc = copy.deepcopy(pins)
            doc["members"]["stage-manifest.json"] = sha(content)
            doc["formats"]["dmg"]["manifestSha256"] = sha(content)
            doc["formats"]["dmg"]["manifestBytes"] = len(content)
            doc["upload"]["digest"] = sha(duplicate)
            text = json.dumps(doc, sort_keys=True, separators=(",", ":"))
            self.replace(artifact_name, original_record["id"], duplicate)
            self._native_input_pins["dmg"] = (text, doc)
            run_refused()
            restore()
        finally:
            restore()

    def test_pins_step_requires_exact_member_and_upload_identity(self):
        record, env, outputs, root = self.assemble_record()
        path = root / "publish" / module.RECORD_MEMBER
        original = path.read_bytes()
        # Missing/invalid upload id or digest or member digest.
        bad_envs = {
            "missing upload id": {"INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID": ""},
            "zero upload id": {"INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID": "0"},
            "leading zero id": {
                "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID": "0940001"},
            "non-numeric id": {
                "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID": "94x"},
            "bare hex digest": {
                "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST": "a" * 64},
            "double prefix digest": {
                "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST":
                    "sha256:sha256:" + "a" * 64},
            "uppercase digest": {
                "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST":
                    "sha256:" + "A" * 64},
            "short digest": {
                "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST":
                    "sha256:" + "a" * 63},
            "same as member digest": {
                "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST":
                    outputs["record_sha256"]},
            "same as recorded artifact id": {
                "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID":
                    str(ADMISSION_ARTIFACT)},
            "missing record digest": {module.RECORD_SHA_ENV: ""},
            "malformed record digest": {module.RECORD_SHA_ENV: "sha256:bad"},
        }
        for label, changes in bad_envs.items():
            with self.subTest(label=label):
                pin_env = self.pins_env(env, outputs, **changes)
                before = Path(pin_env["GITHUB_OUTPUT"]).read_text()
                with self.refusal():
                    module.emit_pins_from_environment(pin_env)
                self.assertEqual(
                    Path(pin_env["GITHUB_OUTPUT"]).read_text(), before)
        # Tampered member bytes, extra publish member, symlink and token.
        path.write_bytes(original + b" ")
        with self.refusal():
            module.emit_pins_from_environment(self.pins_env(env, outputs))
        path.write_bytes(original)
        extra = root / "publish" / "extra.json"
        extra.write_text("{}")
        with self.refusal():
            module.emit_pins_from_environment(self.pins_env(env, outputs))
        extra.unlink()
        path.unlink()
        path.symlink_to(root / "elsewhere")
        with self.refusal():
            module.emit_pins_from_environment(self.pins_env(env, outputs))
        path.unlink()
        path.write_bytes(original)
        pin_env = self.pins_env(env, outputs)
        pin_env[module.TOKEN_ENV] = "fixture-token"
        with self.refusal():
            module.emit_pins_from_environment(pin_env)

    def test_cli_refusals_print_only_fixed_categories_without_sensitive_text(self):
        env, _, output = self.record_env()
        for phase in ("assemble", "pins"):
            for error in (package_inputs.Refused(
                    f"{SENTINEL} {self.directory} token"), RuntimeError(
                    f"{SENTINEL} {self.directory} token")):
                with self.subTest(phase=phase, error=type(error).__name__):
                    stdout, stderr = io.StringIO(), io.StringIO()
                    with patch.object(module, (
                            "assemble_from_environment" if phase == "assemble"
                            else "emit_pins_from_environment"),
                            side_effect=error):
                        with redirect_stdout(stdout), redirect_stderr(stderr):
                            result = module.main(
                                [phase], environ=dict(env, GITHUB_OUTPUT=str(output)))
                    self.assertEqual(result, 1)
                    self.assertEqual(stdout.getvalue(), "")
                    self.assertEqual(stderr.getvalue().strip(),
                                     module.REFUSED_MESSAGE
                                     if isinstance(error, package_inputs.Refused)
                                     else module.FAILED_MESSAGE)
                    self.assertNotIn(SENTINEL, stderr.getvalue())
                    self.assertNotIn(str(self.directory), stderr.getvalue())
        for arguments in (["--help"], ["-h"], ["bogus"], [], ["assemble", "extra"],
                          ["--unknown", "assemble"]):
            with self.subTest(arguments=arguments):
                stdout, stderr = io.StringIO(), io.StringIO()
                with redirect_stdout(stdout), redirect_stderr(stderr):
                    result = module.main(arguments, environ={
                        module.TOKEN_ENV: "fixture-token"})
                self.assertEqual(result, 1)
                self.assertEqual(stdout.getvalue(), "")
                self.assertEqual(stderr.getvalue().strip(),
                                 module.REFUSED_MESSAGE)
                self.assertNotIn(SENTINEL, stderr.getvalue())
                self.assertNotIn("usage", stderr.getvalue().lower())
                self.assertNotIn("fixture-token", stderr.getvalue())
        stdout, stderr = io.StringIO(), io.StringIO()
        with redirect_stdout(stdout), redirect_stderr(stderr):
            result = module.main(["pins"], environ={
                module.TOKEN_ENV: "fixture-token", "PATH": os.environ.get("PATH", "")})
        self.assertEqual(result, 1)
        self.assertEqual(stderr.getvalue().strip(), module.REFUSED_MESSAGE)


    def test_cli_forwards_token_only_to_assemble_and_prints_fixed_success(self):
        env, _, _ = self.record_env()
        env[module.TOKEN_ENV] = "fixture-token"
        calls = []
        stdout, stderr = io.StringIO(), io.StringIO()
        with patch.object(module, "assemble_from_environment",
                          side_effect=lambda environ, **kwargs: calls.append(
                              (dict(environ), kwargs))), \
                redirect_stdout(stdout), redirect_stderr(stderr):
            result = module.main(["assemble"], environ=env)
        self.assertEqual(result, 0)
        self.assertEqual(stderr.getvalue(), "")
        self.assertIn("PASS:", stdout.getvalue())
        self.assertNotIn("fixture-token", stdout.getvalue())
        self.assertEqual(len(calls), 1)
        passed_env, kwargs = calls[0]
        self.assertNotIn(module.TOKEN_ENV, passed_env)
        self.assertEqual(kwargs, {"token": "fixture-token"})
        stdout, stderr = io.StringIO(), io.StringIO()
        pins_env = dict(env)
        pins_env.pop(module.TOKEN_ENV)
        with patch.object(module, "emit_pins_from_environment",
                          side_effect=lambda environ: {"fixture": "ok"}), \
                redirect_stdout(stdout), redirect_stderr(stderr):
            result = module.main(["pins"], environ=pins_env)
        self.assertEqual(result, 0)
        self.assertEqual(stderr.getvalue(), "")
        self.assertIn("PASS:", stdout.getvalue())


if __name__ == "__main__":
    unittest.main()
