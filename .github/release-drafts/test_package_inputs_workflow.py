"""Offline contract for the control-only same-run package input jobs.

Every lane fixture is the real T7a/T7.2/T7.3 synthetic same-run release:
``package_inputs.load_inputs`` and ``agent_inputs.load_agent_inputs`` load
from a fake GitHub reader, the admitted tree is exported from Git objects,
and the packaging tools are the existing offline fixture kits. Apple's
``hdiutil``/``codesign`` are never planned or fetched: the DMG job only calls
``stage_dmg``. The Linux positive case needs the measured Jammy ``tar`` and
``gzip`` for the tar prediction; elsewhere that case is refused rather than
faked, and it is skipped only on a host without those exact programs.
"""

from contextlib import redirect_stderr, redirect_stdout
import copy
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import unittest
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile

SCRIPTS = str(Path(__file__).resolve().parents[1] / "scripts")
if SCRIPTS not in sys.path:
    sys.path.append(SCRIPTS)
import agent_inputs  # noqa: E402
import desktop_build_policy  # noqa: E402
import native_package_readback as native_readback  # noqa: E402
import native_package_workflow as native_workflow  # noqa: E402
import package_assemble  # noqa: E402
import package_assemble_native as native_assemble  # noqa: E402
import package_inputs  # noqa: E402
import package_inputs_workflow as module  # noqa: E402
import package_tools as tools  # noqa: E402
import real_tools  # noqa: E402
import release_rehearsal as rehearsal  # noqa: E402
import test_package_assemble_same_run as same_run  # noqa: E402
import test_package_inputs as base  # noqa: E402
from test_native_package_readback import CodesignStandIn  # noqa: E402
from test_package_assemble import TOOL_BYTES  # noqa: E402
from test_package_assemble_same_run import SameRunAssemblyFixture  # noqa: E402
from test_package_inputs import (  # noqa: E402
    ADMISSION_ARTIFACT, ADMISSION_NAME, DMG_PAYLOAD_ARTIFACT,
    DMG_RECEIPT_ARTIFACT, FakeReader, LINUX_ARTIFACT, LINUX_RECEIPT_ARTIFACT,
    MSI_PAYLOAD_ARTIFACT, MSI_PAYLOAD_NAME, MSI_RECEIPT_ARTIFACT, NOW,
    REPOSITORY_ID, RUN_ID, encode, sha,
)
from test_package_tools import (  # noqa: E402
    FAKE_ZSTD, JAMMY, SEQUOIA, Opener, deb_bytes, entry, tar_bytes,
)
from test_agent_inputs import AGENT_IDS, SMOKE_IDS  # noqa: E402

import linux_build_payload as payload  # noqa: E402
import linux_tarball_workflow as intake  # noqa: E402
import make_linux_tarball as producer  # noqa: E402

CALLER_REF = (
    "intgral-ai/intcad-client/.github/workflows/"
    "desktop-release.yml@refs/heads/main")
BUILD_REF = (
    "intgral-ai/intcad-client/.github/workflows/"
    "desktop-build.yml@refs/heads/main")
JAMMY_READY = all(
    Path(f"/usr/bin/{name}").is_file()
    and sha(Path(f"/usr/bin/{name}").read_bytes()) == digest
    for name, digest in producer.JAMMY_TOOLS.items())
SENTINEL = "intcad-package-inputs-test-sentinel"
NATIVE_INPUT_PINS_ENV = "NATIVE_INPUT_PINS"
NATIVE_PAYLOAD_ID_ENV = "NATIVE_PACKAGE_PAYLOAD_ID"
NATIVE_PAYLOAD_SHA_ENV = "NATIVE_PACKAGE_PAYLOAD_SHA256"
NATIVE_RECEIPT_ID_ENV = "NATIVE_RECEIPT_ARTIFACT_ID"
NATIVE_RECEIPT_SHA_ENV = "NATIVE_RECEIPT_ARTIFACT_DIGEST"
ADMISSION_ID_ENV = "ADMISSION_ARTIFACT_ID"
ADMISSION_BINDING_ENV = "ADMISSION_BINDING_SHA256"
AGENT_ID_ENV = "AGENT_ARTIFACT_ID"
AGENT_DIGEST_ENV = "AGENT_ARTIFACT_DIGEST"
SMOKE_ID_ENV = "SMOKE_ARTIFACT_ID"
SMOKE_DIGEST_ENV = "SMOKE_ARTIFACT_DIGEST"


def canonical_json(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"))


class _Stop(Exception):
    pass


def read_outputs(path):
    values = {}
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            values[key] = value
    return values


class PackageInputsWorkflowFixture(SameRunAssemblyFixture):
    def setUp(self):
        original = same_run.lock_entries

        def lock_entries():
            rows, bodies = original()
            bodies = dict(bodies)
            for row in rows:
                if row["name"] == "git-source":
                    old = row["url"]
                    row["version"] = "2.56.1"
                    row["url"] = (
                        "https://www.kernel.org/pub/software/scm/git/"
                        "git-2.56.1.tar.xz")
                    if old in bodies:
                        bodies[row["url"]] = bodies.pop(old)
            return rows, bodies

        with patch.object(same_run, "lock_entries", lock_entries):
            super().setUp()

    def next_serial(self, label):
        self._serial_count = getattr(self, "_serial_count", 0) + 1
        return self.directory / f"{label}-{self._serial_count}"

    def new_runner(self):
        runner = self.next_serial("runner")
        runner.mkdir(mode=0o700)
        return runner

    def new_output(self):
        output = self.next_serial("github-output")
        output.touch()
        return output

    def fill_outputs(self, env, lane):
        admission = self.locators["admission"]
        for key, name in module.ADMISSION_ENV.items():
            env[name] = admission[key]
        if lane == "linux":
            for key, name in module.BUILD_ENV.items():
                env[name] = self.locators["build"][key]
            for key, name in module.LINUX_ENV.items():
                env[name] = self.locators["linux"][key]
        else:
            for key, name in module.NATIVE_ENV.items():
                env[name] = self.locators[lane][key]
        agent = self.agent_locators[lane]["agent"]
        for key, name in module.AGENT_ENV.items():
            env[name] = agent[key]
        if lane != "linux":
            smoke = self.agent_locators[lane]["smoke"]
            for key, name in module.SMOKE_ENV.items():
                env[name] = smoke[key]
        return env

    def rehearsal_event(self, lane):
        """The dispatch event of a protected rehearsal of ``lane``."""
        path = self.next_serial(f"rehearsal-event-{lane}")
        path.write_text(json.dumps({"inputs": {"lane": lane}}),
                        encoding="utf-8")
        return path

    def make_env(self, lane, *, runner=None, output=None, cache="present",
                 updates=None, omit=()):
        runner = self.new_runner() if runner is None else runner
        output = self.new_output() if output is None else output
        env = {
            "INTCAD_PACKAGE_INPUTS_LANE": lane,
            "INTCAD_PACKAGE_INPUTS_CONTROL": str(self.control),
            "INTCAD_PACKAGE_INPUTS_REPOSITORY": str(self.source),
            "INTCAD_PACKAGE_INPUTS_POLICY_ENABLED": "true",
            "INTCAD_PACKAGE_INPUTS_ADMIT_SOURCE_COMMIT":
                self.source_revision,
            "GITHUB_RUN_ID": str(RUN_ID),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": self.head_sha,
            "GITHUB_WORKFLOW_REF": CALLER_REF,
            "GITHUB_REPOSITORY": payload.REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(REPOSITORY_ID),
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_ACTOR_ID": str(payload.ACTOR_ID),
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "RUNNER_TEMP": str(runner),
            "GITHUB_OUTPUT": str(output),
        }
        if self.PURPOSE == "rehearsal":
            env["GITHUB_WORKFLOW_REF"] = rehearsal.REHEARSAL_CALLER_REF
            env["GITHUB_EVENT_PATH"] = str(self.rehearsal_event(lane))
        self.fill_outputs(env, lane)
        cache_env = (module.BUILD_ENV["cache_handoff"] if lane == "linux"
                     else module.NATIVE_ENV["cache_handoff"])
        if cache == "missing":
            env.pop(cache_env, None)
        elif cache == "empty":
            env[cache_env] = ""
        elif cache == "present":
            assert env.get(cache_env) == ""
        elif cache == "nonempty":
            env[cache_env] = "987654321"
        else:
            raise AssertionError(cache)
        for key in omit:
            env.pop(key, None)
        for key, value in (updates or {}).items():
            env[key] = value
        return env, runner, output

    def assemble(self, lane, *, env=None, reader=None, opener=None,
                 image=JAMMY, now=NOW, cache="present", updates=None,
                 omit=()):
        if env is None:
            env, runner, output = self.make_env(
                lane, cache=cache, updates=updates, omit=omit)
        else:
            runner = Path(env["RUNNER_TEMP"])
            output = Path(env["GITHUB_OUTPUT"])
        handoff = module.assemble_from_environment(
            env,
            reader=FakeReader(self.routes()) if reader is None else reader,
            opener=Opener(self.bodies_packaging) if opener is None else opener,
            image=image, now=now)
        outputs = read_outputs(output)
        self.assertEqual(outputs["publish"], str(runner / f"intcad-package-inputs-{lane}" / "publish"))
        handoff_raw = (runner / f"intcad-package-inputs-{lane}" / "handoff.json").read_bytes()
        self.assertEqual(outputs["handoff_sha256"], sha(handoff_raw))
        env["INTCAD_PACKAGE_INPUTS_HANDOFF_SHA256"] = outputs["handoff_sha256"]
        return handoff, env, outputs, runner, output

    def emit(self, env, *, upload_id="910001", digest=None, **changes):
        if digest is None:
            digest = sha(b"outer-upload-" + str(env["INTCAD_PACKAGE_INPUTS_LANE"]).encode())
        pin_env = dict(env)
        pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID"] = upload_id
        pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST"] = digest
        pin_env.update(changes)
        result = module.emit_pins_from_environment(pin_env)
        outputs = read_outputs(pin_env["GITHUB_OUTPUT"])
        self.assertEqual(outputs.get("pins"), result)
        return result, json.loads(result)

    def refusal(self):
        return self.assertRaises(package_inputs.Refused)

    def _msi_upload(self):
        """Assemble real MSI inputs, wrap the seven members, and emit pins."""
        handoff, env, outputs, runner, output = self.assemble("msi")
        publish = Path(outputs["publish"])
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
            for path in sorted(publish.iterdir(), key=lambda item: item.name):
                archive.writestr(path.name, path.read_bytes())
        wrapped = buffer.getvalue()
        artifact_name = module.ARTIFACT_NAMES["msi"]
        artifact_id = 920001
        self.replace(artifact_name, artifact_id, wrapped)
        pins_text, pins = self.emit(
            env, upload_id=str(artifact_id), digest=sha(wrapped))
        context = module._trusted_context(env)
        return pins_text, pins, context, wrapped, artifact_id

    def _dmg_upload(self):
        """Stage real DMG inputs, wrap the one manifest member, and emit pins."""
        handoff, env, outputs, runner, output = self.assemble("dmg")
        publish = Path(outputs["publish"])
        self.assertEqual([path.name for path in publish.iterdir()],
                         ["stage-manifest.json"])
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
            for path in sorted(publish.iterdir(), key=lambda item: item.name):
                archive.writestr(path.name, path.read_bytes())
        wrapped = buffer.getvalue()
        artifact_name = module.ARTIFACT_NAMES["dmg"]
        artifact_id = 930001
        self.replace(artifact_name, artifact_id, wrapped)
        pins_text, pins = self.emit(
            env, upload_id=str(artifact_id), digest=sha(wrapped))
        context = module._trusted_context(env)
        return pins_text, pins, context, wrapped, artifact_id


class LocatorContractTests(PackageInputsWorkflowFixture):
    def test_environment_field_names_match_the_exact_upstream_output_sets(self):
        self.assertEqual(frozenset(module.ADMISSION_ENV),
                         package_inputs.ADMISSION_OUTPUT_NAMES)
        self.assertEqual(frozenset(module.BUILD_ENV),
                         package_inputs.BUILD_OUTPUT_NAMES)
        self.assertEqual(frozenset(module.LINUX_ENV),
                         package_inputs.LINUX_OUTPUT_NAMES)
        self.assertEqual(frozenset(module.NATIVE_ENV),
                         package_inputs.NATIVE_OUTPUT_NAMES)
        self.assertEqual(frozenset(module.AGENT_ENV),
                         agent_inputs.AGENT_OUTPUT_NAMES)
        self.assertEqual(frozenset(module.SMOKE_ENV),
                         agent_inputs.SMOKE_OUTPUT_NAMES)
        self.assertEqual(frozenset(module.ARTIFACT_NAMES),
                         {"linux", "msi", "dmg", "flatpak"})
        env_names = (set(module.ADMISSION_ENV.values())
                     | set(module.BUILD_ENV.values())
                     | set(module.LINUX_ENV.values())
                     | set(module.NATIVE_ENV.values())
                     | set(module.AGENT_ENV.values())
                     | set(module.SMOKE_ENV.values()))
        self.assertEqual(len(env_names),
                         len(module.ADMISSION_ENV) + len(module.BUILD_ENV)
                         + len(module.LINUX_ENV) + len(module.NATIVE_ENV)
                         + len(module.AGENT_ENV) + len(module.SMOKE_ENV))

    def captured_locators(self, lane, **changes):
        captured = {}

        def stop(*args, **kwargs):
            captured["locators"] = args[6] if len(args) > 6 else kwargs["locators"]
            captured["lane"] = args[5] if len(args) > 5 else kwargs["lane"]
            raise _Stop()

        env, _, _ = self.make_env(lane, **changes)
        with patch.object(package_inputs, "load_inputs", side_effect=stop), \
                patch.object(module.package_inputs, "load_inputs", side_effect=stop):
            with self.assertRaises(_Stop):
                module.assemble_from_environment(
                    env, reader=FakeReader(self.routes()), opener=Opener(
                        self.bodies_packaging), image=JAMMY, now=NOW)
        return captured

    def test_cache_handoff_missing_and_empty_normalize_to_empty_for_every_lane(self):
        for lane in ("linux", "msi", "dmg"):
            section = "build" if lane == "linux" else lane
            for cache in ("missing", "empty", "present"):
                with self.subTest(lane=lane, cache=cache):
                    captured = self.captured_locators(lane, cache=cache)
                    locators = captured["locators"]
                    self.assertEqual(captured["lane"], lane)
                    self.assertEqual(locators[section]["cache_handoff"], "")
                    expected = {"admission", lane}
                    if lane == "linux":
                        expected.add("build")
                    self.assertEqual(set(locators), expected)
                    self.assertEqual(set(locators["admission"]),
                                     package_inputs.ADMISSION_OUTPUT_NAMES)
                    if lane == "linux":
                        self.assertEqual(set(locators["linux"]),
                                         package_inputs.LINUX_OUTPUT_NAMES)
                        self.assertEqual(set(locators["build"]),
                                         package_inputs.BUILD_OUTPUT_NAMES)
                    else:
                        self.assertEqual(set(locators[lane]),
                                         package_inputs.NATIVE_OUTPUT_NAMES)

    def test_nonempty_cache_handoff_is_refused_before_any_artifact_read(self):
        for lane in ("linux", "msi", "dmg"):
            with self.subTest(lane=lane):
                env, _, output = self.make_env(lane, cache="nonempty")
                reader = FakeReader({})
                with self.refusal():
                    module.assemble_from_environment(
                        env, reader=reader, opener=Opener({}), image=JAMMY,
                        now=NOW)
                self.assertEqual(reader.requests, [])
                self.assertNotIn("publish", read_outputs(output))

    def test_missing_or_empty_required_outputs_are_refused_not_dropped(self):
        cases = (
            ("linux", [module.ADMISSION_ENV["version"]]),
            ("linux", [module.BUILD_ENV["receipt_artifact_id"]]),
            ("linux", [module.LINUX_ENV["verified"]]),
            ("linux", [module.AGENT_ENV["tree_sha256"]]),
            ("msi", [module.NATIVE_ENV["package_binary_pins"]]),
            ("msi", [module.SMOKE_ENV["smoke_sha256"]]),
            ("msi", [module.AGENT_ENV["record_sha256"]]),
            ("dmg", [module.NATIVE_ENV["receipt_artifact_digest"]]),
            ("dmg", [module.SMOKE_ENV["tree_sha256"]]),
        )
        for lane, names in cases:
            for name in names:
                for mode in ("missing", "empty"):
                    with self.subTest(lane=lane, field=name, mode=mode):
                        if mode == "missing":
                            env, _, _ = self.make_env(lane, omit=[name])
                        else:
                            env, _, _ = self.make_env(lane, updates={name: ""})
                        with self.refusal():
                            module.assemble_from_environment(
                                env, reader=FakeReader({}),
                                opener=Opener({}), image=JAMMY, now=NOW)

    def test_trusted_workflow_run_and_packaging_context_is_validated(self):
        bad = {
            "direct dispatch": {"GITHUB_WORKFLOW_REF": BUILD_REF},
            "cancelled? push event": {"GITHUB_EVENT_NAME": "push"},
            "other actor": {"GITHUB_ACTOR_ID": "99"},
            "second attempt": {"GITHUB_RUN_ATTEMPT": "2"},
            "unprotected ref": {"GITHUB_REF_PROTECTED": "false"},
            "other branch": {"GITHUB_REF": "refs/heads/other"},
            "fork": {"GITHUB_REPOSITORY": "fork/intcad-client"},
            "other repository id": {"GITHUB_REPOSITORY_ID": "42"},
            "policy disabled": {"INTCAD_PACKAGE_INPUTS_POLICY_ENABLED": "false"},
            "policy missing": {"INTCAD_PACKAGE_INPUTS_POLICY_ENABLED": ""},
            "invalid lane": {"INTCAD_PACKAGE_INPUTS_LANE": "other"},
            "invalid control": {"INTCAD_PACKAGE_INPUTS_CONTROL": "control"},
            "invalid repository": {"INTCAD_PACKAGE_INPUTS_REPOSITORY": "candidate"},
            "invalid run id": {"GITHUB_RUN_ID": "0"},
            "invalid workflow sha": {"GITHUB_WORKFLOW_SHA": "not-a-commit"},
            "invalid admitted source": {
                "INTCAD_PACKAGE_INPUTS_ADMIT_SOURCE_COMMIT": "c" * 40},
        }
        for label, updates in bad.items():
            with self.subTest(label=label):
                env, _, output = self.make_env("msi", updates=updates)
                reader = FakeReader({})
                with self.refusal():
                    module.assemble_from_environment(
                        env, reader=reader, opener=Opener({}), image=JAMMY,
                        now=NOW)
                self.assertNotIn("publish", read_outputs(output))


class PositiveLaneTests(PackageInputsWorkflowFixture):
    def pin_shape(self, pin):
        self.assertEqual(set(pin), {"name", "artifactId", "digest", "size"})
        self.assertIsInstance(pin["artifactId"], int)
        self.assertRegex(pin["digest"], r"\Asha256:[0-9a-f]{64}\Z")
        self.assertIsInstance(pin["size"], int)

    def test_msi_job_assembles_explicit_wix_materials_and_pins(self):
        handoff, env, outputs, runner, output = self.assemble("msi")
        publish = Path(outputs["publish"])
        self.assertEqual(publish, runner / "intcad-package-inputs-msi" / "publish")
        expected = {module.approval_member("msi")}
        expected |= {module.evidence_member("msi", key)
                     for key in ("releasePlatform", "clientValidation",
                                 "noticeDisposition", "agentDisposition",
                                 "toolchain")}
        expected.add(module.inventory_member("msi"))
        entries = {path.name: path for path in publish.iterdir()}
        self.assertEqual(set(entries), expected)
        self.assertEqual(expected, module.member_set("msi"))
        for path in entries.values():
            self.assertTrue(path.is_file() and not path.is_symlink())
        self.assertEqual(set(handoff["members"]), expected)
        for name, path in entries.items():
            self.assertEqual(handoff["members"][name], sha(path.read_bytes()))
        record = handoff["formats"]["msi"]
        self.assertEqual(set(handoff["formats"]), {"msi"})
        self.assertEqual(record["approvalMember"], "approval-msi.zip")
        self.assertEqual(record["approvalArchiveSha256"],
                         handoff["members"]["approval-msi.zip"])
        self.assertEqual(record["approvalArtifact"], "intcad-msi-approval")
        archive_bytes = (publish / "approval-msi.zip").read_bytes()
        with ZipFile(publish / "approval-msi.zip") as archive_file:
            approval_raw = archive_file.read("approval.json")
            self.assertIn("kit/wix.exe", archive_file.namelist())
            self.assertIn("kit/package.wxs", archive_file.namelist())
            self.assertIn("files/vc-runtime-accepted.json",
                          archive_file.namelist())
        self.assertEqual(sha(approval_raw), record["approvalSha256"])
        approval = json.loads(approval_raw)
        self.assertEqual(approval["format"], "msi")
        self.assertEqual(approval["binding"], self.binding)
        work = runner / "intcad-package-inputs-msi"
        stage, kit = work / "check-stage", work / "check-kit"
        stage.mkdir()
        kit.mkdir()
        extracted = native_workflow.extract_materials(
            publish / "approval-msi.zip", record["approvalSha256"],
            self.binding, "msi", stage, kit)
        self.assertEqual(extracted, approval)
        self.assertEqual((kit / "wix.exe").read_bytes(),
                         (kit / "wix.exe").read_bytes())
        evidence = json.loads(
            (publish / "evidence-msi-releasePlatform.json").read_bytes())
        self.assertEqual(evidence["artifactPins"], handoff["artifacts"])
        inventory = json.loads(
            (publish / "inventory-msi.json").read_bytes())
        self.assertEqual(inventory["artifactPins"], handoff["artifacts"])
        self.assertEqual(handoff["kind"], "intcad-client-package-inputs")
        self.assertEqual(handoff["run"], {
            "id": RUN_ID, "attempt": 1, "workflowSha": self.head_sha})
        self.assertEqual(handoff["bindingSha256"],
                         self.admission["bindingSha256"])
        self.assertEqual(set(handoff["artifacts"]),
                         {"admission", "payload", "receipt", "agentTree",
                          "agentSmoke"})
        self.assertEqual(handoff["agent"]["lane"], "msi")
        self.assertEqual(handoff["agent"]["platform"], "windows-x64")
        self.assertRegex(handoff["agent"]["smokeSha256"],
                         r"\Asha256:[0-9a-f]{64}\Z")
        self.assertEqual(handoff["artifacts"]["admission"]["artifactId"],
                         ADMISSION_ARTIFACT)
        self.assertEqual(handoff["artifacts"]["payload"]["artifactId"],
                         MSI_PAYLOAD_ARTIFACT)
        self.assertEqual(handoff["artifacts"]["receipt"]["artifactId"],
                         MSI_RECEIPT_ARTIFACT)
        self.assertEqual(handoff["artifacts"]["agentTree"]["artifactId"],
                         AGENT_IDS["msi"])
        self.assertEqual(handoff["artifacts"]["agentSmoke"]["artifactId"],
                         SMOKE_IDS["msi"])
        for pin in handoff["artifacts"].values():
            self.pin_shape(pin)
        pins_text, pins = self.emit(env)
        self.assertEqual(pins["kind"], "intcad-client-package-inputs-pins")
        self.assertEqual(pins["members"], handoff["members"])
        self.assertEqual(pins["formats"], handoff["formats"])
        self.assertEqual(pins["artifacts"], handoff["artifacts"])
        self.assertEqual(pins["agent"], handoff["agent"])
        self.assertEqual(pins["upload"], {
            "artifactName": "intcad-package-inputs-msi",
            "artifactId": 910001,
            "digest": sha(b"outer-upload-msi"),
        })
        self.assertNotEqual(pins["upload"]["digest"],
                            pins["members"]["approval-msi.zip"])
        self.assertNotEqual(record["approvalSha256"],
                            record["approvalArchiveSha256"])
        self.assertEqual(pins_text, json.dumps(
            pins, sort_keys=True, separators=(",", ":")))
        self.assertNotIn("\n", pins_text)
        self.assertNotIn(str(self.directory), pins_text)
        self.assertEqual(len(pins_text), len(pins_text.encode("ascii")))

    def test_dmg_job_stages_only_the_manifest_without_acquiring_apple_tools(self):
        with patch.object(native_assemble, "_kit_plan",
                          side_effect=AssertionError("no Apple kit plan")), \
                patch.object(native_assemble, "_fetch_kit",
                             side_effect=AssertionError("no Apple kit fetch")):
            handoff, env, outputs, runner, output = self.assemble("dmg")
        publish = Path(outputs["publish"])
        self.assertEqual([path.name for path in publish.iterdir()],
                         ["stage-manifest.json"])
        manifest_path = publish / "stage-manifest.json"
        self.assertTrue(manifest_path.is_file()
                        and not manifest_path.is_symlink())
        raw = manifest_path.read_bytes()
        self.assertEqual(handoff["members"], {"stage-manifest.json": sha(raw)})
        self.assertEqual(module.member_set("dmg"), {"stage-manifest.json"})
        self.assertEqual(set(handoff["formats"]), {"dmg"})
        record = handoff["formats"]["dmg"]
        self.assertEqual(record, {
            "manifestMember": "stage-manifest.json",
            "manifestSha256": sha(raw),
            "manifestBytes": len(raw),
        })
        manifest = json.loads(raw)
        self.assertEqual(manifest["format"], "dmg")
        self.assertEqual(manifest["binding"], self.binding)
        self.assertEqual(manifest["bindingSha256"],
                         self.admission["bindingSha256"])
        self.assertEqual(manifest["admission"], self.admission)
        self.assertEqual(manifest["payload"], handoff["artifacts"]["payload"])
        self.assertEqual(manifest["agent"]["tree"],
                         handoff["artifacts"]["agentTree"])
        self.assertEqual(manifest["agent"]["smoke"],
                         handoff["artifacts"]["agentSmoke"])
        self.assertEqual(set(handoff["agent"]), {
            "lane", "platform", "target", "treeSha256", "recordSha256",
            "smokeSha256"})
        self.assertTrue(manifest["files"])
        work = runner / "intcad-package-inputs-dmg"
        self.assertFalse((work / "dmg-stage" / "dmg" / "kit").exists())
        self.assertFalse((work / "dmg-stage" / "dmg" / "tools").exists())
        self.assertEqual(set(handoff["artifacts"]),
                         {"admission", "payload", "receipt", "agentTree",
                          "agentSmoke"})
        self.assertEqual(handoff["artifacts"]["payload"]["artifactId"],
                         DMG_PAYLOAD_ARTIFACT)
        self.assertEqual(handoff["artifacts"]["receipt"]["artifactId"],
                         DMG_RECEIPT_ARTIFACT)
        pins_text, pins = self.emit(env)
        self.assertEqual(pins["formats"], handoff["formats"])
        self.assertEqual(pins["formats"]["dmg"]["manifestSha256"], sha(raw))
        self.assertEqual(pins["members"]["stage-manifest.json"], sha(raw))
        self.assertEqual(pins["upload"]["artifactId"], 910001)
        self.assertEqual(pins_text, json.dumps(
            pins, sort_keys=True, separators=(",", ":")))

    def test_linux_job_assembles_one_stage_shared_auxiliary_and_all_formats(self):
        if not JAMMY_READY:
            real_tools.missing("requires the measured Jammy tar and gzip")
        handoff, env, outputs, runner, output = self.assemble(
            "linux", cache="missing")
        publish = Path(outputs["publish"])
        kinds = ("tar", "deb", "rpm", "appimage", "arch")
        expected = {module.AUXILIARY_MEMBER}
        for kind in kinds:
            expected.add(module.approval_member(kind))
        self.assertEqual(set(handoff["formats"]), set(kinds))
        for kind in kinds:
            record = handoff["formats"][kind]
            expected |= {row["member"] for row in record["evidence"].values()}
            if "inventory" in record:
                expected.add(record["inventory"]["member"])
        entries = {path.name: path for path in publish.iterdir()}
        self.assertEqual(set(entries), expected)
        self.assertEqual(expected, module.member_set("linux"))
        for path in entries.values():
            self.assertTrue(path.is_file() and not path.is_symlink())
        self.assertEqual(set(handoff["members"]), expected)
        for name, path in entries.items():
            self.assertEqual(handoff["members"][name], sha(path.read_bytes()))
        stage = handoff["stage"]
        self.assertEqual(stage["auxiliaryMember"], "auxiliary.zip")
        self.assertEqual(stage["auxiliarySha256"], sha(
            (publish / "auxiliary.zip").read_bytes()))
        self.assertEqual(stage["auxiliarySha256"],
                         handoff["members"]["auxiliary.zip"])
        self.assertRegex(stage["identity"], r"\Asha256:[0-9a-f]{64}\Z")
        predicted = stage["predictedTarball"]
        self.assertEqual(predicted["name"],
                         f"intcad-{self.binding['version']}-linux-x86_64.tar.gz")
        self.assertRegex(predicted["sha256"], r"\Asha256:[0-9a-f]{64}\Z")
        self.assertGreater(predicted["bytes"], 0)
        for kind in kinds:
            record = handoff["formats"][kind]
            approval_member = module.approval_member(kind)
            self.assertEqual(record["approvalMember"], approval_member)
            self.assertEqual(record["approvalArchiveSha256"],
                             handoff["members"][approval_member])
            self.assertEqual(sha((publish / approval_member).read_bytes()),
                             record["approvalArchiveSha256"])
            with ZipFile(publish / approval_member) as archive_file:
                raw = archive_file.read("approval.json")
            self.assertEqual(sha(raw), record["approvalSha256"])
            approval = json.loads(raw)
            if kind == "arch":
                self.assertEqual(approval["format"], "arch")
                self.assertEqual(approval["bindingSha256"],
                                 handoff["bindingSha256"])
                self.assertEqual(approval["tarballSha256"],
                                 predicted["sha256"])
                self.assertNotIn("inventory", record)
            else:
                self.assertEqual(approval["binding"], self.binding)
                self.assertEqual(approval["format"],
                                 {"tar": "tar.gz"}.get(kind, kind))
                for key, row in record["evidence"].items():
                    self.assertEqual(approval["evidence"][key],
                                     row["sha256"])
                self.assertIn("inventory", record)
            for key, row in record["evidence"].items():
                raw_evidence = (publish / row["member"]).read_bytes()
                self.assertEqual(sha(raw_evidence), row["sha256"])
                self.assertEqual(handoff["members"][row["member"]],
                                 row["sha256"])
                document = json.loads(raw_evidence)
                self.assertEqual(document["bindingSha256"],
                                 handoff["bindingSha256"])
            if "inventory" in record:
                row = record["inventory"]
                raw_inventory = (publish / row["member"]).read_bytes()
                self.assertEqual(sha(raw_inventory), row["sha256"])
                self.assertEqual(handoff["members"][row["member"]],
                                 row["sha256"])
        release_platform = json.loads(
            (publish / handoff["formats"]["tar"]["evidence"][
                "releasePlatform"]["member"]).read_bytes())
        self.assertEqual(release_platform["artifactPins"],
                         handoff["artifacts"])
        toolchain = json.loads(
            (publish / handoff["formats"]["arch"]["evidence"][
                "toolchain"]["member"]).read_bytes())
        self.assertEqual(toolchain["artifactPins"], handoff["artifacts"])
        self.assertEqual(toolchain["tarball"]["name"], predicted["name"])
        self.assertEqual(toolchain["tarball"]["bytes"], predicted["bytes"])
        self.assertEqual(handoff["artifacts"]["admission"]["artifactId"],
                         ADMISSION_ARTIFACT)
        self.assertEqual(handoff["artifacts"]["payload"]["artifactId"],
                         LINUX_ARTIFACT)
        self.assertEqual(handoff["artifacts"]["receipt"]["artifactId"],
                         LINUX_RECEIPT_ARTIFACT)
        self.assertEqual(set(handoff["artifacts"]),
                         {"admission", "payload", "receipt", "agentTree"})
        self.assertEqual(set(handoff["agent"]), {
            "lane", "platform", "target", "treeSha256", "recordSha256"})
        pins_text, pins = self.emit(env)
        self.assertEqual(pins["stage"], stage)
        self.assertEqual(pins["formats"], handoff["formats"])
        self.assertEqual(pins["members"], handoff["members"])
        self.assertEqual(pins["upload"]["artifactName"],
                         "intcad-package-inputs-linux")
        self.assertEqual(pins_text, json.dumps(
            pins, sort_keys=True, separators=(",", ":")))


class RefusalTests(PackageInputsWorkflowFixture):
    def test_mismatched_locators_and_admission_are_refused(self):
        cases = {
            "linux": [
                (module.ADMISSION_ENV["artifact_digest"], sha(b"other")),
                (module.BUILD_ENV["receipt_artifact_digest"],
                 sha(b"other receipt")),
                (module.BUILD_ENV["artifact_id"], str(LINUX_ARTIFACT + 1)),
                (module.LINUX_ENV["artifact_id"], str(LINUX_ARTIFACT + 1)),
                (module.AGENT_ENV["tree_sha256"], sha(b"other tree")),
            ],
            "msi": [
                (module.NATIVE_ENV["package_payload_sha256"],
                 sha(b"other payload")),
                (module.NATIVE_ENV["receipt_artifact_id"],
                 str(MSI_RECEIPT_ARTIFACT + 1)),
                (module.AGENT_ENV["tree_sha256"], sha(b"other tree")),
                (module.SMOKE_ENV["smoke_sha256"], sha(b"other smoke")),
            ],
            "dmg": [
                (module.NATIVE_ENV["package_payload_id"],
                 str(DMG_PAYLOAD_ARTIFACT + 1)),
                (module.NATIVE_ENV["receipt_artifact_digest"],
                 sha(b"other receipt")),
                (module.AGENT_ENV["artifact_id"], str(AGENT_IDS["dmg"] + 1)),
                (module.SMOKE_ENV["artifact_id"], str(SMOKE_IDS["dmg"] + 1)),
            ],
        }
        for lane, mutations in cases.items():
            for name, value in mutations:
                with self.subTest(lane=lane, field=name):
                    env, _, output = self.make_env(lane, updates={name: value})
                    with self.refusal():
                        module.assemble_from_environment(
                            env, reader=FakeReader(self.routes()),
                            opener=Opener(self.bodies_packaging), image=JAMMY,
                            now=NOW)
                    self.assertNotIn("publish", read_outputs(output))

    def test_direct_dispatch_and_disabled_policy_never_start(self):
        for updates in (
            {"GITHUB_WORKFLOW_REF": BUILD_REF},
            {"GITHUB_EVENT_NAME": "workflow_call",
             "GITHUB_WORKFLOW_REF": CALLER_REF,
             "INTCAD_PACKAGE_INPUTS_POLICY_ENABLED": "false"},
        ):
            env, _, _ = self.make_env("msi", updates=updates)
            with self.subTest(updates=updates), self.refusal():
                module.assemble_from_environment(
                    env, reader=FakeReader({}), opener=Opener({}),
                    image=JAMMY, now=NOW)

    def test_missing_tools_fail_closed_and_never_fabricate_a_publish(self):
        class BrokenOpener:
            def open(self, request, timeout=None):
                raise OSError("offline")

        env, runner, output = self.make_env("msi")
        with self.assertRaisesRegex(package_inputs.Refused,
                                    "tool|download"):
            module.assemble_from_environment(
                env, reader=FakeReader(self.routes()), opener=BrokenOpener(),
                image=JAMMY, now=NOW)
        self.assertNotIn("publish", read_outputs(output))
        work = runner / "intcad-package-inputs-msi"
        self.assertFalse((work / "publish").exists())
        self.assertFalse((work / "handoff.json").exists())

        env, runner, output = self.make_env("linux")
        real = producer._regular

        def missing_tar(path):
            if str(path) == "/usr/bin/tar":
                raise OSError("no measured Jammy tar")
            return real(path)

        with patch.object(producer, "_regular", side_effect=missing_tar):
            with self.assertRaisesRegex(package_inputs.Refused,
                                        "tar|producer|Jammy"):
                module.assemble_from_environment(
                    env, reader=FakeReader(self.routes()),
                    opener=Opener(self.bodies_packaging), image=JAMMY, now=NOW)
        self.assertNotIn("publish", read_outputs(output))
        work = runner / "intcad-package-inputs-linux"
        self.assertFalse((work / "publish").exists())
        self.assertFalse((work / "handoff.json").exists())

    def test_publish_allowlist_excludes_work_tools_candidate_and_source(self):
        for lane in ("msi", "dmg"):
            with self.subTest(lane=lane):
                handoff, env, outputs, runner, output = self.assemble(lane)
                publish = Path(outputs["publish"])
                work = runner / f"intcad-package-inputs-{lane}"
                self.assertEqual(publish.parent, work)
                self.assertTrue(publish.is_dir()
                                and not publish.is_symlink())
                self.assertEqual(set(handoff["members"]),
                                 {path.name for path in publish.iterdir()})
                for forbidden in ("candidate", "lane-inputs", "agent",
                                  "asm-msi", "dmg-stage", "tools", "stage",
                                  "kit", "control", "source"):
                    self.assertNotIn(forbidden,
                                     {path.name for path in publish.iterdir()})
                self.assertFalse(any(path.is_dir() or path.is_symlink()
                                     for path in publish.iterdir()))

    def test_no_candidate_program_or_script_is_executed(self):
        calls = []
        real_run = subprocess.run
        real_popen = subprocess.Popen

        def run(argv, *args, **kwargs):
            calls.append([str(part) for part in argv])
            return real_run(argv, *args, **kwargs)

        def popen(argv, *args, **kwargs):
            calls.append([str(part) for part in argv])
            return real_popen(argv, *args, **kwargs)

        with patch.object(package_inputs.subprocess, "run", side_effect=run), \
                patch.object(producer.subprocess, "Popen", side_effect=popen):
            self.assemble("msi")
            self.assemble("dmg")
            if JAMMY_READY:
                self.assemble("linux")
        self.assertTrue(calls)
        allowed = {"git", "/usr/bin/tar", "/usr/bin/gzip"}
        for argv in calls:
            with self.subTest(argv=argv[:2]):
                self.assertIn(argv[0], allowed)
                joined = " ".join(argv)
                self.assertNotIn("mastra-runtime/scripts", joined)
                self.assertNotIn("agent-smoke.mjs", joined)
                self.assertNotIn("agent-package.mjs", joined)
                self.assertNotIn("python", argv[0])
                self.assertNotIn("node", argv[0])

    def test_pins_output_is_compact_deterministic_and_ignores_paths(self):
        for lane in ("msi", "dmg"):
            with self.subTest(lane=lane):
                first, env1, _, _, _ = self.assemble(lane)
                second, env2, _, _, _ = self.assemble(lane)
                self.assertEqual(first, second)
                text1, pins1 = self.emit(env1, upload_id="42",
                                         digest=sha(b"outer"))
                text2, pins2 = self.emit(env2, upload_id="42",
                                         digest=sha(b"outer"))
                self.assertEqual(text1, text2)
                self.assertEqual(pins1, pins2)
                self.assertEqual(text1, json.dumps(
                    pins1, sort_keys=True, separators=(",", ":")))
                self.assertNotIn("\n", text1)
                self.assertNotIn(str(self.directory), text1)

    def test_malformed_uploads_and_tampered_publish_are_refused(self):
        handoff, env, outputs, runner, output = self.assemble("msi")
        publish = Path(outputs["publish"])
        backup = {path.name: path.read_bytes()
                  for path in publish.iterdir()}
        handoff_path = runner / "intcad-package-inputs-msi" / "handoff.json"
        handoff_raw = handoff_path.read_bytes()

        def restore():
            shutil.rmtree(publish)
            publish.mkdir()
            for name, raw in backup.items():
                (publish / name).write_bytes(raw)
            handoff_path.write_bytes(handoff_raw)

        def emit_refused(**changes):
            pin_env = dict(env)
            pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID"] = changes.pop(
                "upload_id", "910001")
            pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST"] = changes.pop(
                "digest", sha(b"outer-upload-msi"))
            pin_env["GITHUB_OUTPUT"] = str(self.new_output())
            pin_env.update(changes)
            with self.refusal():
                module.emit_pins_from_environment(pin_env)
            self.assertNotIn("pins", read_outputs(pin_env["GITHUB_OUTPUT"]))

        for upload_id in ("", "0", "01", "abc", "-1", "99999999999999999999x"):
            with self.subTest(upload_id=upload_id):
                emit_refused(upload_id=upload_id)
        for digest in (
            "", "sha256:sha256:" + "a" * 64, "a" * 64,
            "sha256:" + "A" * 64, "sha256:" + "a" * 63,
            "sha256:" + "a" * 65, "sha512:" + "a" * 64,
            "sha256:" + "a" * 64 + "\n",
        ):
            with self.subTest(digest=digest[:20]):
                emit_refused(digest=digest)
        with self.subTest("wrong lane"):
            emit_refused(INTCAD_PACKAGE_INPUTS_LANE="dmg")
        with self.subTest("missing work root"):
            emit_refused(RUNNER_TEMP=str(self.new_runner()))
        with self.subTest("extra publish member"):
            (publish / "extra.bin").write_bytes(b"unexpected")
            emit_refused()
            restore()
        with self.subTest("missing publish member"):
            (publish / "inventory-msi.json").unlink()
            emit_refused()
            restore()
        with self.subTest("tampered publish bytes"):
            (publish / "inventory-msi.json").write_bytes(
                backup["inventory-msi.json"] + b" ")
            emit_refused()
            restore()
        with self.subTest("symlink in publish"):
            (publish / "link").symlink_to(publish / "approval-msi.zip")
            emit_refused()
            restore()
        with self.subTest("tampered approval JSON"):
            approval = publish / "approval-msi.zip"
            raw = bytearray(approval.read_bytes())
            raw[-1] ^= 1
            approval.write_bytes(bytes(raw))
            emit_refused()
            restore()
        with self.subTest("changed handoff"):
            document = json.loads(handoff_path.read_bytes())
            document["formats"]["msi"]["approvalSha256"] = sha(b"other")
            handoff_path.write_bytes(encode(document))
            emit_refused()
            restore()
        with self.subTest("changed handoff lane"):
            document = json.loads(handoff_path.read_bytes())
            document["lane"] = "dmg"
            handoff_path.write_bytes(encode(document))
            emit_refused()
            restore()
        # The intact state still emits the exact expected pins.
        text, pins = self.emit(env)
        self.assertEqual(pins["members"], handoff["members"])
        self.assertEqual(pins["formats"], handoff["formats"])


class HandoffBindingTests(PackageInputsWorkflowFixture):
    def rewrite(self, path, document):
        raw = (json.dumps(document, sort_keys=True, separators=(",", ":"))
               + "\n").encode("utf-8")
        path.write_bytes(raw)
        return sha(raw)

    def emit_with(self, env, handoff_sha, *, regex=None, remove=False):
        pin_env = dict(env)
        pin_env["GITHUB_OUTPUT"] = str(self.new_output())
        pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID"] = "910001"
        pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST"] = sha(
            b"outer-upload-" + env["INTCAD_PACKAGE_INPUTS_LANE"].encode())
        if remove:
            pin_env.pop(module.HANDOFF_SHA_ENV, None)
        else:
            pin_env[module.HANDOFF_SHA_ENV] = handoff_sha
        if regex is None:
            with self.refusal():
                module.emit_pins_from_environment(pin_env)
        else:
            with self.assertRaisesRegex(package_inputs.Refused, regex):
                module.emit_pins_from_environment(pin_env)
        self.assertNotIn("pins", read_outputs(pin_env["GITHUB_OUTPUT"]))

    def test_handoff_digest_is_required_and_checked_before_parsing(self):
        for lane in ("msi", "dmg"):
            with self.subTest(lane=lane):
                handoff, env, outputs, runner, output = self.assemble(lane)
                path = runner / f"intcad-package-inputs-{lane}" / "handoff.json"
                original = path.read_bytes()
                self.emit_with(env, "", remove=True, regex="handoff")
                for bad in (
                    "", sha(original).removeprefix("sha256:"),
                    "sha256:sha256:" + "a" * 64, "sha256:" + "A" * 64,
                    sha(b"another handoff"),
                ):
                    with self.subTest(lane=lane, digest=bad[:20]):
                        self.emit_with(env, bad, regex="handoff")
                document = json.loads(original)
                document["bindingSha256"] = sha(b"other binding")
                self.rewrite(path, document)
                with self.subTest(lane=lane, case="old digest valid JSON"):
                    self.emit_with(
                        env, env[module.HANDOFF_SHA_ENV],
                        regex="handoff.*measured digest")
                path.write_bytes(b"{not-json " + SENTINEL.encode())
                with self.subTest(lane=lane, case="old digest malformed JSON"):
                    self.emit_with(
                        env, env[module.HANDOFF_SHA_ENV],
                        regex="handoff.*measured digest")
                path.write_bytes(original)

    def test_valid_format_wrong_binding_and_artifact_pins_are_refused(self):
        for lane in ("msi", "dmg"):
            for field in ("binding", "artifact"):
                with self.subTest(lane=lane, field=field):
                    handoff, env, outputs, runner, output = self.assemble(lane)
                    path = runner / f"intcad-package-inputs-{lane}" / "handoff.json"
                    document = json.loads(path.read_bytes())
                    if field == "binding":
                        document["bindingSha256"] = sha(b"other binding")
                        regex = "binding"
                    else:
                        document["artifacts"]["payload"]["artifactId"] += 1
                        regex = "artifact pins|manifest"
                    new_digest = self.rewrite(path, document)
                    # Without a matching trusted handoff digest the measured
                    # byte binding refuses first.
                    self.emit_with(
                        env, env[module.HANDOFF_SHA_ENV],
                        regex="handoff.*measured digest")
                    # Even when the digest matches the forged handoff, the
                    # embedded measured evidence/manifest must agree.
                    self.emit_with(env, new_digest, regex=regex)

    def test_valid_format_wrong_stage_identity_is_refused(self):
        if not JAMMY_READY:
            real_tools.missing("requires measured Jammy tar and gzip")
        handoff, env, outputs, runner, output = self.assemble("linux")
        path = runner / "intcad-package-inputs-linux" / "handoff.json"
        document = json.loads(path.read_bytes())
        document["stage"]["identity"] = sha(b"other stage identity")
        self.rewrite(path, document)
        self.emit_with(
            env, env[module.HANDOFF_SHA_ENV],
            regex="handoff.*measured digest")

    def test_linux_valid_format_binding_artifact_pin_and_members_are_refused(self):
        if not JAMMY_READY:
            real_tools.missing("requires measured Jammy tar and gzip")
        handoff, env, outputs, runner, output = self.assemble("linux")
        path = runner / "intcad-package-inputs-linux" / "handoff.json"
        original = path.read_bytes()
        cases = {
            "binding": (lambda doc: doc.__setitem__(
                "bindingSha256", sha(b"other binding")), "binding"),
            "artifact pins": (lambda doc: doc["artifacts"]["payload"].__setitem__(
                "artifactId", doc["artifacts"]["payload"]["artifactId"] + 1),
                "artifact pins"),
            "missing member": (lambda doc: doc["members"].pop(
                next(iter(doc["members"]))), "members|allowlist"),
            "extra member": (lambda doc: doc["members"].__setitem__(
                "extra.bin", sha(b"extra")), "members|allowlist"),
        }
        for label, (change, regex) in cases.items():
            with self.subTest(case=label):
                document = json.loads(original)
                change(document)
                new_digest = self.rewrite(path, document)
                self.emit_with(env, new_digest, regex=regex)
                path.write_bytes(original)

    def test_handoff_and_publish_member_sets_must_equal_the_lane_allowlist(self):
        for lane in ("msi", "dmg"):
            for change in ("missing", "extra"):
                with self.subTest(lane=lane, change=change):
                    handoff, env, outputs, runner, output = self.assemble(lane)
                    path = runner / f"intcad-package-inputs-{lane}" / "handoff.json"
                    document = json.loads(path.read_bytes())
                    if change == "missing":
                        document["members"].pop(next(iter(document["members"])))
                    else:
                        document["members"]["extra.bin"] = sha(b"extra")
                    new_digest = self.rewrite(path, document)
                    self.emit_with(
                        env, new_digest, regex="members|allowlist")
            handoff, env, outputs, runner, output = self.assemble(lane)
            publish = Path(outputs["publish"])
            backup = {p.name: p.read_bytes() for p in publish.iterdir()}
            with self.subTest(lane=lane, change="publish extra"):
                (publish / "extra.bin").write_bytes(b"extra")
                self.emit_with(env, env[module.HANDOFF_SHA_ENV],
                               regex="allowlist|publish")
                (publish / "extra.bin").unlink()
            with self.subTest(lane=lane, change="publish missing"):
                victim = publish / sorted(backup)[0]
                victim.unlink()
                self.emit_with(env, env[module.HANDOFF_SHA_ENV],
                               regex="allowlist|publish")
                victim.write_bytes(backup[victim.name])


class SharedPinsParserTests(PackageInputsWorkflowFixture):
    def test_parse_input_pins_checks_canonical_fields_kind_run_and_upload(self):
        pins_text, pins, context, _, _ = self._msi_upload()
        document, raw, digest = module.parse_input_pins(
            pins_text, "msi", context, self.tools_lock)
        self.assertEqual(document, pins)
        self.assertEqual(raw, pins_text.encode("utf-8"))
        self.assertEqual(digest, sha(raw))

        def canonical(value):
            return json.dumps(value, sort_keys=True, separators=(",", ":"))

        mutations = {
            "non-canonical": pins_text + " ",
            "indented": json.dumps(pins, sort_keys=True, indent=1),
            "missing field": canonical(
                {key: value for key, value in pins.items()
                 if key != "formats"}),
            "extra field": canonical(pins | {"extra": 1}),
            "wrong kind": canonical(pins | {"kind": module.PLACEHOLDER}),
            "kind int": canonical(pins | {"kind": 1}),
            "kind bool": canonical(pins | {"kind": True}),
            "schema bool": canonical(pins | {"schemaVersion": True}),
            "schema float": canonical(pins | {"schemaVersion": 1.0}),
            "schema str": canonical(pins | {"schemaVersion": "1"}),
            "wrong lane": canonical(pins | {"lane": "dmg"}),
            "wrong run": canonical(
                pins | {"run": pins["run"] | {"id": RUN_ID + 1}}),
            "wrong attempt": canonical(
                pins | {"run": pins["run"] | {"attempt": True}}),
            "wrong workflow": canonical(
                pins | {"run": pins["run"] | {"workflowSha": "e" * 40}}),
            "wrong upload name": canonical(pins | {
                "upload": pins["upload"] | {
                    "artifactName": module.ARTIFACT_NAMES["dmg"]}}),
            "upload id zero": canonical(pins | {
                "upload": pins["upload"] | {"artifactId": 0}}),
            "upload id bool": canonical(pins | {
                "upload": pins["upload"] | {"artifactId": True}}),
            "upload id float": canonical(pins | {
                "upload": pins["upload"] | {"artifactId": 1.0}}),
            "upload id str": canonical(pins | {
                "upload": pins["upload"] | {"artifactId": "1"}}),
            "upload digest": canonical(pins | {
                "upload": pins["upload"] | {"digest": "0" * 64}}),
            "wrong tool lock": canonical(
                pins | {"toolLockSha256": "sha256:" + "1" * 64}),
            "extra member pin": canonical(pins | {
                "members": pins["members"] | {"extra.json": sha(b"x")}}),
        }
        for label, text in mutations.items():
            with self.subTest(label=label):
                with self.refusal():
                    module.parse_input_pins(
                        text, "msi", context, self.tools_lock)
        for label, wrong_context in (
                ("context run", context | {"run_id": RUN_ID + 1}),
                ("context attempt", context | {"attempt": 2}),
                ("context workflow", context | {"workflow_sha": "f" * 40})):
            with self.subTest(label=label):
                with self.refusal():
                    module.parse_input_pins(
                        pins_text, "msi", wrong_context, self.tools_lock)
        with self.subTest(label="wrong lane argument"):
            with self.refusal():
                module.parse_input_pins(
                    pins_text, "linux", context, self.tools_lock)

    def _flatpak_upload(self):
        import flatpak_git

        def canonical_json(value):
            return json.dumps(
                value, sort_keys=True, separators=(",", ":"))

        def zipped(members):
            buffer = io.BytesIO()
            with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
                for name in sorted(members):
                    archive.writestr(name, members[name])
            return buffer.getvalue()

        approval_raw = canonical_json({"fixture": "flatpak approval"}).encode()
        approval_zip = zipped({"approval.json": approval_raw})
        runtime_abi = canonical_json({"fixture": "runtimeAbi"}).encode()
        toolchain = canonical_json({"fixture": "toolchain"}).encode()
        members = {
            "approval-flatpak.zip": approval_zip,
            "evidence-flatpak-runtimeAbi.json": runtime_abi,
            "evidence-flatpak-toolchain.json": toolchain,
        }
        outer = zipped(members)
        artifact_id = 920010
        artifact_name = module.ARTIFACT_NAMES["flatpak"]
        self.replace(artifact_name, artifact_id, outer)
        member_pins = {name: sha(raw) for name, raw in members.items()}
        source_tool = self.tools_lock.tool(flatpak_git.SOURCE_TOOL)
        digest = sha(b"fixture source identity")
        pins = {
            "schemaVersion": 1,
            "kind": module.PINS_KIND,
            "lane": "flatpak",
            "run": {"id": RUN_ID, "attempt": 1,
                    "workflowSha": self.head_sha},
            "version": "0.1.4",
            "bindingSha256": digest,
            "source": {
                "revision": "a" * 40, "tree": "b" * 40,
                "lockSha256": digest,
            },
            "sourceDateEpoch": "1797316305",
            "toolLockSha256": self.tools_lock.sha256,
            "artifacts": {
                label: {"name": f"intcad-{label}-artifact",
                        "artifactId": 1, "digest": digest, "size": 1}
                for label in ("admission", "payload", "receipt", "agentTree")
            },
            "agent": {
                "lane": "linux",
                "platform": package_assemble.LANE_PLATFORMS["linux"][0],
                "target": package_assemble.LANE_PLATFORMS["linux"][1],
                "treeSha256": digest, "recordSha256": digest,
            },
            "members": member_pins,
            "formats": {"flatpak": {
                "approvalMember": "approval-flatpak.zip",
                "approvalArchiveSha256":
                    member_pins["approval-flatpak.zip"],
                "approvalSha256": sha(approval_raw),
                "approvalArtifact": "intcad-flatpak-approval",
                "evidence": {
                    key: {
                        "member": f"evidence-flatpak-{key}.json",
                        "sha256": member_pins[
                            f"evidence-flatpak-{key}.json"],
                    }
                    for key in ("runtimeAbi", "toolchain")
                },
            }},
            "upload": {
                "artifactName": artifact_name, "artifactId": artifact_id,
                "digest": sha(outer),
            },
            "linux": {
                "pinsSha256": digest,
                "upload": {
                    "artifactName": "intcad-package-inputs-linux",
                    "artifactId": 920011, "digest": digest,
                },
                "stage": {
                    "identity": digest,
                    "auxiliaryMember": "auxiliary.zip",
                    "auxiliarySha256": digest,
                    "predictedTarball": {
                        "name": "intcad-0.1.4-linux-x86_64.tar.gz",
                        "sha256": digest, "bytes": 1,
                    },
                },
            },
            "runtimeCheck": {
                "artifactName": "intcad-flatpak-runtime-check",
                "artifactId": 920012, "digest": digest,
                "members": {
                    "runtime.json": digest,
                    "extra.tar": sha(b"git tree"),
                },
            },
            "gitSource": {
                "tool": flatpak_git.SOURCE_TOOL,
                "version": flatpak_git.GIT_VERSION,
                "member": f"{flatpak_git.SOURCE_ROOT}.tar.xz",
                "memberSha256": source_tool.sha256,
                "bytes": source_tool.bytes,
                "upload": {
                    "artifactName": "intcad-git-source",
                    "artifactId": 920013, "digest": digest,
                },
            },
        }
        text = canonical_json(pins)
        context = {
            "run_id": RUN_ID, "attempt": 1,
            "workflow_sha": self.head_sha,
        }
        return text, pins, context, outer, artifact_id

    def test_parse_and_verify_input_pins_support_flatpak_lane(self):
        import flatpak_git

        def canonical_json(value):
            return json.dumps(
                value, sort_keys=True, separators=(",", ":"))

        text, pins, context, outer, artifact_id = self._flatpak_upload()
        document, raw, digest = module.parse_input_pins(
            text, "flatpak", context, self.tools_lock)
        self.assertEqual(document, pins)
        self.assertEqual(raw, text.encode("utf-8"))
        self.assertEqual(digest, sha(raw))
        self.assertEqual(
            module.member_limits("flatpak"),
            {"approval-flatpak.zip":
                intake.MAX_APPROVAL_ARCHIVE_BYTES,
             "evidence-flatpak-runtimeAbi.json": module.EVIDENCE_LIMIT,
             "evidence-flatpak-toolchain.json": module.EVIDENCE_LIMIT})
        actual = module.verify_input_upload(
            FakeReader(self.routes()), context, document,
            self.directory / "flatpak-outer.zip", now=NOW,
            min_lifetime=package_inputs.MIN_LIFETIME)
        self.assertEqual(actual.name, module.ARTIFACT_NAMES["flatpak"])
        self.assertEqual(actual.artifact_id, artifact_id)
        self.assertEqual(actual.digest, sha(outer))

        mutations = {
            "kind": lambda d: d.__setitem__("kind", module.PLACEHOLDER),
            "lane": lambda d: d.__setitem__("lane", "linux"),
            "schema": lambda d: d.__setitem__("schemaVersion", True),
            "run": lambda d: d["run"].__setitem__("attempt", True),
            "binding": lambda d: d.__setitem__("bindingSha256", "bad"),
            "tool lock": lambda d: d.__setitem__(
                "toolLockSha256", sha(b"another tool lock")),
            "upload name": lambda d: d["upload"].__setitem__(
                "artifactName", "intcad-package-inputs-linux"),
            "upload id": lambda d: d["upload"].__setitem__(
                "artifactId", True),
            "upload digest": lambda d: d["upload"].__setitem__(
                "digest", "bad"),
            "approval json": lambda d: d["formats"]["flatpak"].__setitem__(
                "approvalSha256", "bad"),
            "member": lambda d: d["members"].__setitem__(
                "approval-flatpak.zip", "bad"),
            "runtime members": lambda d: d["runtimeCheck"]["members"].pop(
                "extra.tar"),
            "runtime name": lambda d: d["runtimeCheck"].__setitem__(
                "artifactName", "other-runtime"),
            "git source tool": lambda d: d["gitSource"].__setitem__(
                "tool", "other"),
            "git source version": lambda d: d["gitSource"].__setitem__(
                "version", flatpak_git.GIT_VERSION + "0"),
            "git source member": lambda d: d["gitSource"].__setitem__(
                "member", "git-other.tar.xz"),
            "git source digest": lambda d: d["gitSource"].__setitem__(
                "memberSha256", sha(b"another source")),
            "git source bytes": lambda d: d["gitSource"].__setitem__(
                "bytes", d["gitSource"]["bytes"] + 1),
            "git upload duplicate": lambda d: d["gitSource"]["upload"].__setitem__(
                "artifactId", d["upload"]["artifactId"]),
            "linux stage": lambda d: d["linux"]["stage"].__setitem__(
                "auxiliarySha256", "bad"),
        }
        for label, mutate in mutations.items():
            with self.subTest(label=label):
                changed = copy.deepcopy(pins)
                mutate(changed)
                with self.refusal():
                    module.parse_input_pins(
                        canonical_json(changed), "flatpak", context,
                        self.tools_lock)
        with self.subTest(label="non-canonical"):
            with self.refusal():
                module.parse_input_pins(
                    text + " ", "flatpak", context, self.tools_lock)

        changed_pins = copy.deepcopy(pins)
        # Replace one outer member while keeping honest outer metadata/digest
        # and pinning the new outer upload digest: the member pin still refuses.
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
            archive.writestr("approval-flatpak.zip", b"tampered approval")
            archive.writestr("evidence-flatpak-runtimeAbi.json",
                             b'{"fixture":"runtimeAbi"}')
            archive.writestr("evidence-flatpak-toolchain.json",
                             b'{"fixture":"toolchain"}')
        bad_outer = buffer.getvalue()
        self.replace(module.ARTIFACT_NAMES["flatpak"], artifact_id, bad_outer)
        changed_pins["upload"]["digest"] = sha(bad_outer)
        bad_doc, _, _ = module.parse_input_pins(
            canonical_json(changed_pins), "flatpak", context, self.tools_lock)
        with self.refusal():
            module.verify_input_upload(
                FakeReader(self.routes()), context, bad_doc,
                self.directory / "flatpak-bad.zip", now=NOW,
                min_lifetime=package_inputs.MIN_LIFETIME)

    def test_flatpak_git_source_version_must_match_the_tool_lock(self):
        import flatpak_git

        text, pins, context, _, _ = self._flatpak_upload()
        lock = json.loads(self.lock_raw)
        row = next(row for row in lock["tools"]
                   if row["name"] == flatpak_git.SOURCE_TOOL)
        row["version"] = flatpak_git.GIT_VERSION + ".drift"
        drifted_raw = canonical_json(lock).encode("utf-8") + b"\n"
        path = self.directory / "drifted-package-lock.json"
        path.write_bytes(drifted_raw)
        drifted_lock = tools.load_tool_lock(path)
        # Keep the lock digest honest: only the git-source tool version drifts
        # from the code constant and from the pins document.
        changed = copy.deepcopy(pins)
        changed["toolLockSha256"] = sha(drifted_raw)
        with self.refusal():
            module.parse_input_pins(
                canonical_json(changed), "flatpak", context, drifted_lock)
        # The unchanged pins still bind the original lock, not the drifted one.
        with self.refusal():
            module.parse_input_pins(text, "flatpak", context, drifted_lock)

    def test_verify_input_upload_checks_listing_expiry_before_download(self):
        pins_text, pins, context, wrapped, artifact_id = self._msi_upload()
        artifact_name = module.ARTIFACT_NAMES["msi"]
        cases = {
            "missing": lambda record: record.pop("expires_at"),
            "malformed": lambda record: record.__setitem__(
                "expires_at", "2026-12-20"),
            "expired": lambda record: record.__setitem__(
                "expires_at", "2026-12-14T11:00:00Z"),
            "too soon": lambda record: record.__setitem__(
                "expires_at", "2026-12-16T12:00:00Z"),
        }
        for label, mutate in cases.items():
            with self.subTest(label=label):
                original = dict(self.records[artifact_name])
                self.metadata_overrides[artifact_name] = dict(original)
                try:
                    mutate(self.records[artifact_name])
                    with self.refusal():
                        module.verify_input_upload(
                            FakeReader(self.routes()), context, pins,
                            self.directory / f"listing-{label}.zip",
                            now=NOW,
                            min_lifetime=package_inputs.MIN_LIFETIME)
                finally:
                    self.records[artifact_name] = original
                    self.metadata_overrides.pop(artifact_name, None)

    def test_verify_input_upload_measures_by_id_and_matches_members(self):
        pins_text, pins, context, wrapped, artifact_id = self._msi_upload()
        destination = self.directory / "shared-msi-outer.zip"
        actual = module.verify_input_upload(
            FakeReader(self.routes()), context, pins, destination,
            now=NOW, min_lifetime=package_inputs.MIN_LIFETIME)
        self.assertEqual(actual.name, "intcad-package-inputs-msi")
        self.assertEqual(actual.artifact_id, artifact_id)
        self.assertEqual(actual.digest, sha(wrapped))
        self.assertTrue(destination.is_file())

        def outer_bytes(members):
            buffer = io.BytesIO()
            with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
                for name in sorted(members):
                    archive.writestr(name, members[name])
            return buffer.getvalue()

        with ZipFile(io.BytesIO(wrapped)) as archive:
            members = {name: archive.read(name)
                       for name in archive.namelist()}
        changed_members = dict(members)
        changed_members["inventory-msi.json"] += b" "
        changed = outer_bytes(changed_members)
        self.replace("intcad-package-inputs-msi", artifact_id, changed)
        changed_pins = json.dumps(
            pins | {"upload": pins["upload"] | {"digest": sha(changed)}},
            sort_keys=True, separators=(",", ":"))
        changed_doc, _, _ = module.parse_input_pins(
            changed_pins, "msi", context, self.tools_lock)
        with self.subTest(label="member digest differs"):
            with self.refusal():
                module.verify_input_upload(
                    FakeReader(self.routes()), context, changed_doc,
                    self.directory / "changed-msi.zip", now=NOW,
                    min_lifetime=package_inputs.MIN_LIFETIME)

        self.replace("intcad-package-inputs-msi", artifact_id + 1, wrapped)
        with self.subTest(label="same name other artifact ID"):
            with self.refusal():
                module.verify_input_upload(
                    FakeReader(self.routes()), context, pins,
                    self.directory / "other-id.zip", now=NOW,
                    min_lifetime=package_inputs.MIN_LIFETIME)

        extra = outer_bytes(members | {"extra.json": b"{}"})
        self.replace("intcad-package-inputs-msi", artifact_id, extra)
        extra_doc, _, _ = module.parse_input_pins(
            json.dumps(
                pins | {"upload": pins["upload"] | {"digest": sha(extra)}},
                sort_keys=True, separators=(",", ":")),
            "msi", context, self.tools_lock)
        with self.subTest(label="extra outer member"):
            with self.refusal():
                module.verify_input_upload(
                    FakeReader(self.routes()), context, extra_doc,
                    self.directory / "extra-msi.zip", now=NOW,
                    min_lifetime=package_inputs.MIN_LIFETIME)

        self.replace("intcad-package-inputs-msi", artifact_id, wrapped)
        real_members = module.member_limits

        def tiny(lane):
            return {name: 1 for name in real_members(lane)}

        with self.subTest(label="shared member limits"):
            with patch.object(module, "member_limits", side_effect=tiny), \
                    patch.object(module, "upload_limit",
                                 return_value=len(wrapped) + 1024):
                with self.refusal():
                    module.verify_input_upload(
                        FakeReader(self.routes()), context, pins,
                        self.directory / "tight-msi.zip", now=NOW,
                        min_lifetime=package_inputs.MIN_LIFETIME)


class MsiNativePrepareTests(PackageInputsWorkflowFixture):
    """windows_msi prepare consumes one explicit same-run MSI pins document."""

    def setUp(self):
        super().setUp()
        self.policy_path = (
            self.control / ".github/release-drafts/linux_tarball_policy.json")
        self.write_policy(enabled=True)
        (self.native_pins_text, self.native_pins, self.native_context,
         self.native_wrapped, self.native_artifact_id) = self._msi_upload()
        with ZipFile(io.BytesIO(self.native_wrapped)) as archive:
            self.native_outer_members = {
                name: archive.read(name) for name in archive.namelist()}
        self.assertEqual(set(self.native_outer_members),
                         module.member_set("msi"))
        with ZipFile(io.BytesIO(
                self.native_outer_members["approval-msi.zip"])) as archive:
            self.native_approval_raw = archive.read("approval.json")

    def write_policy(self, *, enabled):
        self.policy_path.write_bytes(json.dumps({
            "schemaVersion": intake.POLICY_SCHEMA_VERSION,
            "kind": intake.POLICY_KIND,
            "enabled": enabled,
        }, sort_keys=True).encode("utf-8"))
        return self.policy_path

    def prepare_environment(self, pins_text=None, *, policy=None, **changes):
        pins = self.native_pins
        admission = pins["artifacts"]["admission"]
        payload = pins["artifacts"]["payload"]
        env, _, _ = self.make_env("msi")
        env.update({
            NATIVE_INPUT_PINS_ENV: (
                self.native_pins_text if pins_text is None else pins_text),
            "INTCAD_LINUX_TAR_POLICY": str(policy or self.policy_path),
            "RELEASE_BINDING_SHA256": pins["bindingSha256"],
            "ADMISSION_ID": str(admission["artifactId"]),
            "ADMISSION_SHA256": admission["digest"],
            "PAYLOAD_ID": str(payload["artifactId"]),
            "PAYLOAD_SHA256": payload["digest"],
            "NATIVE_ARTIFACT_TOKEN": "synthetic-native-read-token",
            "PATH": os.environ.get("PATH", ""),
            "INTCAD_LINUX_TAR_OUTPUT": str(
                self.next_serial("native-output")),
        })
        env.update(changes)
        return env

    def target_requests(self):
        prefix = f"repos/{payload.REPOSITORY}/actions"
        return (
            f"{prefix}/runs/{RUN_ID}/artifacts?per_page=100&page=1",
            f"{prefix}/artifacts/{self.native_artifact_id}",
            f"{prefix}/artifacts/{self.native_artifact_id}/zip",
            f"{prefix}/artifacts/{ADMISSION_ARTIFACT}",
            f"{prefix}/artifacts/{ADMISSION_ARTIFACT}/zip",
            f"{prefix}/artifacts/{MSI_PAYLOAD_ARTIFACT}",
            f"{prefix}/artifacts/{MSI_PAYLOAD_ARTIFACT}/zip",
        )

    def read_output(self, env):
        path = Path(env["INTCAD_LINUX_TAR_OUTPUT"])
        if not path.exists():
            return {}
        values = {}
        for line in path.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            values[key] = value
        return values

    def run_prepare(self, env, context=None, *, now=NOW):
        context = self.native_context if context is None else context
        work = self.next_serial("native-msi")
        reader = FakeReader(self.routes())
        calls = []

        def make_reader(*args, **kwargs):
            calls.append((args, kwargs))
            return reader

        with patch.object(native_workflow, "Reader", side_effect=make_reader):
            native_workflow.prepare("msi", env, work, context, now=now)
        self.reader_calls = calls
        return work, env, reader

    def refuse_without_reader(self, env, context=None):
        context = self.native_context if context is None else context
        work = self.next_serial("native-msi-refused")
        with patch.object(native_workflow, "Reader",
                          side_effect=AssertionError(
                              "artifact reader created before pins check")):
            with self.assertRaises(intake.Refused):
                native_workflow.prepare("msi", env, work, context, now=NOW)
        self.assertEqual(self.read_output(env), {})

    def refuse_after_reader(self, env, context=None):
        context = self.native_context if context is None else context
        work = self.next_serial("native-msi-refused")
        reader = FakeReader(self.routes())
        with patch.object(native_workflow, "Reader", return_value=reader):
            with self.assertRaises(intake.Refused):
                native_workflow.prepare("msi", env, work, context, now=NOW)
        self.assertEqual(self.read_output(env), {})
        return work, reader

    def replace_outer(self, members):
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
            for name in sorted(members):
                archive.writestr(name, members[name])
        raw = buffer.getvalue()
        self.replace(module.ARTIFACT_NAMES["msi"], self.native_artifact_id,
                     raw)
        changed = copy.deepcopy(self.native_pins)
        changed["upload"]["digest"] = sha(raw)
        return canonical_json(changed)

    def test_msi_prepare_measures_outer_once_and_keeps_original_approval(self):
        self.assertEqual(native_workflow.INPUT_PINS_ENV, NATIVE_INPUT_PINS_ENV)
        env = self.prepare_environment()
        work, env, reader = self.run_prepare(env)
        values = self.read_output(env)
        self.assertEqual(values, {
            "approval_sha256":
                self.native_pins["formats"]["msi"]["approvalSha256"]})
        self.assertEqual(reader.requests, list(self.target_requests()))
        self.assertEqual((work / "inputs-upload.zip").read_bytes(),
                         self.native_wrapped)
        self.assertEqual(
            (work / "approval.zip").read_bytes(),
            self.native_outer_members["approval-msi.zip"])
        self.assertEqual((work / "admission.zip").read_bytes(),
                         self.blobs[ADMISSION_NAME])
        self.assertEqual((work / "payload.zip").read_bytes(),
                         self.blobs[MSI_PAYLOAD_NAME])
        self.assertEqual(self.reader_calls, [(
            ("synthetic-native-read-token",),
            {"listing_run_id": RUN_ID})])

    def test_msi_prepare_rejects_crlf_tool_lock_worktree_bytes(self):
        lock_path = self.control / ".github/release-drafts" / intake.TOOL_LOCK_NAME
        original = lock_path.read_bytes()
        converted = original.replace(b", ", b",\r\n")
        self.assertNotEqual(original, converted)
        lock_path.write_bytes(converted)
        try:
            env = self.prepare_environment()
            work = self.next_serial("native-msi-refused")
            with patch.object(native_workflow, "Reader",
                              side_effect=AssertionError(
                                  "artifact reader created for bad control lock")):
                with self.assertRaisesRegex(
                        intake.Refused,
                        "differs from the trusted workflow Git blob"):
                    native_workflow.prepare(
                        "msi", env, work, self.native_context, now=NOW)
            self.assertEqual(self.read_output(env), {})
        finally:
            lock_path.write_bytes(original)
        # The unchanged LF worktree passes and reads the lock normally.
        env = self.prepare_environment()
        work, env, reader = self.run_prepare(env)
        self.assertEqual(self.read_output(env)["approval_sha256"],
                         self.native_pins["formats"]["msi"]["approvalSha256"])
        self.assertEqual(reader.requests, list(self.target_requests()))

    def test_msi_prepare_main_reads_explicit_pins_and_writes_output(self):
        env = self.prepare_environment()
        reader = FakeReader(self.routes())
        with patch.object(sys, "argv",
                          ["native_package_workflow.py", "msi", "prepare"]), \
                patch.dict(os.environ, env, clear=True), \
                patch.object(native_workflow, "Reader", return_value=reader), \
                redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            self.assertEqual(native_workflow.main(), 0)
        self.assertEqual(self.read_output(env), {
            "approval_sha256":
                self.native_pins["formats"]["msi"]["approvalSha256"]})
        self.assertEqual(reader.requests, list(self.target_requests()))

    def test_msi_prepare_absent_malformed_and_mismatched_pins_refused(self):
        cases = {}
        for label, mutate in (
                ("wrong run", lambda d: d["run"].__setitem__(
                    "id", RUN_ID + 1)),
                ("wrong attempt", lambda d: d["run"].__setitem__(
                    "attempt", 2)),
                ("wrong workflow", lambda d: d["run"].__setitem__(
                    "workflowSha", "d" * 40)),
                ("wrong lane", lambda d: d.__setitem__("lane", "dmg")),
                ("wrong binding", lambda d: d.__setitem__(
                    "bindingSha256", sha(b"another binding"))),
                ("wrong tool lock", lambda d: d.__setitem__(
                    "toolLockSha256", sha(b"another tool lock"))),
                ("wrong payload id", lambda d: d["artifacts"]["payload"]
                    .__setitem__("artifactId", MSI_PAYLOAD_ARTIFACT + 1)),
                ("wrong payload digest", lambda d: d["artifacts"]["payload"]
                    .__setitem__("digest", sha(b"another payload"))),
                ("wrong admission id", lambda d: d["artifacts"]["admission"]
                    .__setitem__("artifactId", ADMISSION_ARTIFACT + 1)),
                ("wrong upload id", lambda d: d["upload"].__setitem__(
                    "artifactId", True)),
        ):
            changed = copy.deepcopy(self.native_pins)
            mutate(changed)
            cases[label] = canonical_json(changed)
        tests = [
            ("absent", self.prepare_environment(None)),
            ("empty", self.prepare_environment("")),
            ("non-canonical",
             self.prepare_environment(self.native_pins_text + " ")),
        ]
        for label, pins_text in cases.items():
            tests.append((label, self.prepare_environment(pins_text)))
        tests.extend((
            ("env binding",
             self.prepare_environment(RELEASE_BINDING_SHA256=sha(b"other"))),
            ("env payload id",
             self.prepare_environment(PAYLOAD_ID=str(
                 MSI_PAYLOAD_ARTIFACT + 1))),
            ("env payload digest",
             self.prepare_environment(PAYLOAD_SHA256=sha(b"other payload"))),
            ("env admission id",
             self.prepare_environment(ADMISSION_ID=str(
                 ADMISSION_ARTIFACT + 1))),
            ("env admission digest",
             self.prepare_environment(ADMISSION_SHA256=sha(b"other"))),
        ))
        for label, env in tests:
            with self.subTest(label=label):
                env = dict(env)
                if label == "absent":
                    env.pop(NATIVE_INPUT_PINS_ENV, None)
                self.refuse_without_reader(env)

    def test_msi_prepare_wrong_upload_and_members_are_refused(self):
        for label, mutate in (
                ("upload id", lambda d: d["upload"].__setitem__(
                    "artifactId", self.native_artifact_id + 1)),
                ("upload digest", lambda d: d["upload"].__setitem__(
                    "digest", sha(b"other outer upload"))),
        ):
            with self.subTest(label=label):
                changed = copy.deepcopy(self.native_pins)
                mutate(changed)
                env = self.prepare_environment(canonical_json(changed))
                work, reader = self.refuse_after_reader(env)
                self.assertTrue(reader.requests)
                self.assertNotIn(
                    f"repos/{payload.REPOSITORY}/actions/artifacts/"
                    f"{self.native_artifact_id}/zip", reader.requests)
                self.assertFalse((work / "inputs-upload.zip").exists())

        for label in ("missing", "extra"):
            with self.subTest(label=label):
                if label == "missing":
                    members = {name: raw for name, raw in
                               self.native_outer_members.items()
                               if name != "inventory-msi.json"}
                else:
                    members = self.native_outer_members | {
                        "extra.json": b"{}"}
                try:
                    changed = self.replace_outer(members)
                    env = self.prepare_environment(changed)
                    self.refuse_after_reader(env)
                finally:
                    self.replace(module.ARTIFACT_NAMES["msi"],
                                 self.native_artifact_id, self.native_wrapped)

        with self.subTest(label="inner approval digest"):
            members = dict(self.native_outer_members)
            members["approval-msi.zip"] = b"tampered approval archive"
            try:
                env = self.prepare_environment(self.replace_outer(members))
                self.refuse_after_reader(env)
            finally:
                self.replace(module.ARTIFACT_NAMES["msi"],
                             self.native_artifact_id, self.native_wrapped)

        with self.subTest(label="approval json digest"):
            changed = copy.deepcopy(self.native_pins)
            changed["formats"]["msi"]["approvalSha256"] = sha(
                b"another approval json")
            env = self.prepare_environment(canonical_json(changed))
            work = self.next_serial("native-msi-refused")
            reader = FakeReader(self.routes())
            with patch.object(native_workflow, "Reader", return_value=reader):
                with self.assertRaisesRegex(intake.Refused,
                                            "approval JSON digest"):
                    native_workflow.prepare(
                        "msi", env, work, self.native_context, now=NOW)
            self.assertEqual(self.read_output(env), {})

    def test_msi_prepare_streams_approval_archive_past_json_limit(self):
        self.assertEqual(module.MSI_APPROVAL_BYTES, 16 * 1024 * 1024)
        self.assertEqual(
            module.member_limits("msi")["approval-msi.zip"],
            native_workflow.ZIP_LIMIT)
        self.assertEqual(native_workflow.ZIP_LIMIT, 2 * 1024 * 1024 * 1024)
        large = b"\xa5" * (module.MSI_APPROVAL_BYTES + 1024)
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=ZIP_STORED) as archive:
            archive.writestr("approval.json", self.native_approval_raw)
            archive.writestr("files/large.bin", large)
        approval_archive = buffer.getvalue()
        self.assertGreater(len(approval_archive), module.MSI_APPROVAL_BYTES)
        members = dict(self.native_outer_members)
        members["approval-msi.zip"] = approval_archive
        changed = copy.deepcopy(self.native_pins)
        changed["members"]["approval-msi.zip"] = sha(approval_archive)
        changed["formats"]["msi"]["approvalArchiveSha256"] = sha(
            approval_archive)
        pins_text = self.replace_outer(members)
        pins_document = json.loads(pins_text)
        pins_document["members"] = changed["members"]
        pins_document["formats"] = changed["formats"]
        try:
            env = self.prepare_environment(canonical_json(pins_document))
            work, env, _ = self.run_prepare(env)
            self.assertEqual((work / "approval.zip").read_bytes(),
                             approval_archive)
            self.assertEqual(self.read_output(env), {
                "approval_sha256": changed["formats"]["msi"]
                ["approvalSha256"]})
        finally:
            self.replace(module.ARTIFACT_NAMES["msi"],
                         self.native_artifact_id, self.native_wrapped)

    def test_msi_prepare_refuses_a_disabled_policy(self):
        disabled = self.write_policy(enabled=False)
        env = self.prepare_environment(policy=disabled)
        with patch.object(sys, "argv",
                          ["native_package_workflow.py", "msi", "prepare"]), \
                patch.dict(os.environ, env, clear=True), \
                patch.object(native_workflow, "Reader",
                             side_effect=AssertionError(
                                 "reader created for disabled policy")), \
                redirect_stdout(io.StringIO()) as out, \
                redirect_stderr(io.StringIO()) as err:
            self.assertEqual(native_workflow.main(), 1)
        self.assertEqual(self.read_output(env), {})
        self.assertIn("Native package step refused", err.getvalue())


class DmgNativePrepareTests(PackageInputsWorkflowFixture):
    """macos_dmg prepare consumes one explicit same-run DMG pins document."""

    def setUp(self):
        super().setUp()
        self.policy_path = (
            self.control / ".github/release-drafts/linux_tarball_policy.json")
        self.write_policy(enabled=True)
        (self.native_pins_text, self.native_pins, self.native_context,
         self.native_wrapped, self.native_artifact_id) = self._dmg_upload()
        with ZipFile(io.BytesIO(self.native_wrapped)) as archive:
            self.native_outer_members = {
                name: archive.read(name) for name in archive.namelist()}
        self.assertEqual(set(self.native_outer_members),
                         module.member_set("dmg"))
        self.assertEqual(set(self.native_outer_members), {"stage-manifest.json"})
        self.native_manifest_raw = self.native_outer_members["stage-manifest.json"]

    def write_policy(self, *, enabled):
        self.policy_path.write_bytes(json.dumps({
            "schemaVersion": intake.POLICY_SCHEMA_VERSION,
            "kind": intake.POLICY_KIND,
            "enabled": enabled,
        }, sort_keys=True).encode("utf-8"))
        return self.policy_path

    def prepare_environment(self, pins_text=None, *, policy=None, **changes):
        pins = self.native_pins
        env, _, _ = self.make_env("dmg")
        env.update({
            NATIVE_INPUT_PINS_ENV: (
                self.native_pins_text if pins_text is None else pins_text),
            "INTCAD_LINUX_TAR_POLICY": str(policy or self.policy_path),
            "NATIVE_ARTIFACT_TOKEN": "synthetic-native-read-token",
            "PATH": os.environ.get("PATH", ""),
            "ImageOS": "macos15",
            "ImageVersion": "20261201.0001",
            "RUNNER_ARCH": "ARM64",
            "INTCAD_LINUX_TAR_OUTPUT": str(
                self.next_serial("native-output")),
        })
        env.update(changes)
        return env

    def read_output(self, env):
        path = Path(env["INTCAD_LINUX_TAR_OUTPUT"])
        if not path.exists():
            return {}
        values = {}
        for line in path.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            values[key] = value
        return values

    def run_prepare(self, env, context=None, *, now=NOW, image=SEQUOIA):
        context = self.native_context if context is None else context
        work = self.next_serial("native-dmg")
        reader = FakeReader(self.routes())
        calls = []

        def make_reader(*args, **kwargs):
            calls.append((args, kwargs))
            return reader

        with patch.object(native_workflow, "Reader", side_effect=make_reader):
            native_workflow.prepare(
                "dmg", env, work, context, now=now, image=image)
        self.reader_calls = calls
        return work, env, reader

    def refuse_without_reader(self, env, context=None):
        context = self.native_context if context is None else context
        work = self.next_serial("native-dmg-refused")
        with patch.object(native_workflow, "Reader",
                          side_effect=AssertionError(
                              "artifact reader created before pins check")):
            with self.assertRaises(intake.Refused):
                native_workflow.prepare(
                    "dmg", env, work, context, now=NOW, image=SEQUOIA)
        self.assertEqual(self.read_output(env), {})

    def stage_environment(self, approval_sha, **changes):
        env = {
            "INTCAD_LINUX_TAR_POLICY": str(self.policy_path),
            "ADMISSION_SHA256":
                self.native_pins["artifacts"]["admission"]["digest"],
            "RELEASE_BINDING_SHA256": self.native_pins["bindingSha256"],
            "NATIVE_APPROVAL_SHA256": approval_sha,
            "PAYLOAD_SHA256": self.native_pins["artifacts"]["payload"]["digest"],
            "PAYLOAD_BINARY_PINS":
                self.locators["dmg"]["package_binary_pins"],
            "RELEASE_SOURCE_DATE_EPOCH": self.native_pins["sourceDateEpoch"],
            "INTCAD_LINUX_TAR_OUTPUT": str(
                self.next_serial("dmg-stage-output")),
        }
        env.update(changes)
        return env

    def run_stage(self, work, approval_sha, context=None, **changes):
        # Explicitly simulated Apple tools: fixture bytes and stand-ins, no
        # real hdiutil/codesign or Apple platform identifiers are claimed.
        env = self.stage_environment(approval_sha, **changes)
        codesign = CodesignStandIn()
        created = {}

        def run(argv, *, work):
            argv = [str(part) for part in argv]
            if Path(argv[0]).name == "codesign":
                return codesign(argv, work=work)
            if argv[1] == "create":
                created["source"] = Path(argv[argv.index("-srcfolder") + 1])
                Path(argv[-1]).write_bytes(b"simulated fixture image")
            elif argv[1] == "attach":
                shutil.copytree(
                    created["source"], argv[argv.index("-mountpoint") + 1],
                    dirs_exist_ok=True)

        with patch.object(native_readback, "_run_dmg_tool", side_effect=run):
            native_workflow.stage(
                "dmg", env, work,
                self.native_context if context is None else context)
        return env, self.read_output(env)

    def replace_outer(self, members):
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
            for name in sorted(members):
                archive.writestr(name, members[name])
        raw = buffer.getvalue()
        self.replace(module.ARTIFACT_NAMES["dmg"], self.native_artifact_id,
                     raw)
        return raw

    def test_dmg_prepare_assembles_and_stage_seals_with_simulated_apple(self):
        self.assertEqual(native_workflow.INPUT_PINS_ENV, NATIVE_INPUT_PINS_ENV)
        env = self.prepare_environment()
        work, env, reader = self.run_prepare(env)
        values = self.read_output(env)
        approval_raw = (work / "dmg" / "approval.json").read_bytes()
        self.assertEqual(values, {"approval_sha256": sha(approval_raw)})
        self.assertEqual(self.reader_calls, [(
            ("synthetic-native-read-token",),
            {"listing_run_id": RUN_ID})])
        prefix = f"repos/{payload.REPOSITORY}/actions"
        self.assertEqual(reader.requests[:3], [
            f"{prefix}/runs/{RUN_ID}/artifacts?per_page=100&page=1",
            f"{prefix}/artifacts/{self.native_artifact_id}",
            f"{prefix}/artifacts/{self.native_artifact_id}/zip",
        ])
        self.assertEqual((work / "stage-manifest.json").read_bytes(),
                         self.native_manifest_raw)
        self.assertTrue((work / "lane-inputs" / "admission.zip").is_file())
        self.assertTrue(
            (work / "lane-inputs" / "native-payload-dmg.zip").is_file())
        self.assertTrue((work / "candidate" / "desktop/Cargo.lock").is_file())
        approval = json.loads(approval_raw)
        self.assertEqual((approval["format"], approval["binding"]),
                         ("dmg", self.binding))
        self.assertEqual(set(approval["kit"]), {"hdiutil", "codesign"})
        self.assertEqual(approval["fileIds"], {})
        validation = json.loads(
            (work / "dmg" / "evidence" / "client-validation.json").read_bytes())
        self.assertEqual(validation["stageManifestSha256"],
                         sha(self.native_manifest_raw))
        # Explicitly simulated Apple tools: fixture stand-ins copied as kit.
        for name, path in self.simulated_apple.items():
            self.assertEqual((work / "dmg" / "kit" / name).read_bytes(),
                             path.read_bytes())
        # The existing stage step seals and produces the installer from the
        # assembled approval, stage and kit, with the same output contract.
        _, outputs = self.run_stage(work, values["approval_sha256"])
        self.assertEqual(outputs["name"], "intcad-0.1.4-macos-aarch64.dmg")
        package = Path(outputs["package"])
        self.assertEqual(package, work / "intcad-0.1.4-macos-aarch64.dmg")
        self.assertTrue(package.is_file())
        self.assertEqual(outputs["package"], str(package))
        self.assertEqual(outputs["sha256"], sha(package.read_bytes()))
        record = work / "sealed-inventory.json"
        self.assertEqual(outputs["sealed_inventory"], str(record))
        self.assertEqual(outputs["sealed_inventory_sha256"],
                         sha(record.read_bytes()))

    def test_dmg_prepare_main_reads_explicit_pins_and_writes_output(self):
        env = self.prepare_environment()
        reader = FakeReader(self.routes())
        with patch.object(sys, "argv",
                          ["native_package_workflow.py", "dmg", "prepare"]), \
                patch.dict(os.environ, env, clear=True), \
                patch.object(native_workflow, "Reader", return_value=reader), \
                redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            self.assertEqual(native_workflow.main(), 0)
        work = Path(env["RUNNER_TEMP"]) / "intcad-native-dmg"
        raw = (work / "dmg" / "approval.json").read_bytes()
        self.assertEqual(self.read_output(env), {"approval_sha256": sha(raw)})
        self.assertEqual((work / "stage-manifest.json").read_bytes(),
                         self.native_manifest_raw)

    def test_dmg_prepare_absent_malformed_and_mismatched_pins_refused(self):
        cases = {}
        for label, mutate in (
                ("wrong run", lambda d: d["run"].__setitem__(
                    "id", RUN_ID + 1)),
                ("wrong attempt", lambda d: d["run"].__setitem__(
                    "attempt", 2)),
                ("wrong workflow", lambda d: d["run"].__setitem__(
                    "workflowSha", "d" * 40)),
                ("wrong lane", lambda d: d.__setitem__("lane", "msi")),
                ("wrong binding", lambda d: d.__setitem__(
                    "bindingSha256", sha(b"another binding"))),
                ("wrong tool lock", lambda d: d.__setitem__(
                    "toolLockSha256", sha(b"another tool lock"))),
                ("wrong payload id", lambda d: d["artifacts"]["payload"]
                    .__setitem__("artifactId", DMG_PAYLOAD_ARTIFACT + 1)),
                ("wrong payload digest", lambda d: d["artifacts"]["payload"]
                    .__setitem__("digest", sha(b"another payload"))),
                ("wrong receipt id", lambda d: d["artifacts"]["receipt"]
                    .__setitem__("artifactId", DMG_RECEIPT_ARTIFACT + 1)),
                ("wrong receipt digest", lambda d: d["artifacts"]["receipt"]
                    .__setitem__("digest", sha(b"another receipt"))),
                ("wrong admission id", lambda d: d["artifacts"]["admission"]
                    .__setitem__("artifactId", ADMISSION_ARTIFACT + 1)),
                ("wrong agent id", lambda d: d["artifacts"]["agentTree"]
                    .__setitem__("artifactId", AGENT_IDS["dmg"] + 1)),
                ("wrong smoke id", lambda d: d["artifacts"]["agentSmoke"]
                    .__setitem__("artifactId", SMOKE_IDS["dmg"] + 1)),
                ("wrong upload id", lambda d: d["upload"].__setitem__(
                    "artifactId", True)),
        ):
            changed = copy.deepcopy(self.native_pins)
            mutate(changed)
            cases[label] = canonical_json(changed)
        tests = [
            ("absent", self.prepare_environment(None)),
            ("empty", self.prepare_environment("")),
            ("non-canonical",
             self.prepare_environment(self.native_pins_text + " ")),
        ]
        for label, pins_text in cases.items():
            tests.append((label, self.prepare_environment(pins_text)))
        tests.extend((
            ("env payload id", self.prepare_environment(**{
                NATIVE_PAYLOAD_ID_ENV: str(DMG_PAYLOAD_ARTIFACT + 1)})),
            ("env payload digest", self.prepare_environment(**{
                NATIVE_PAYLOAD_SHA_ENV: sha(b"other payload")})),
            ("env receipt id", self.prepare_environment(**{
                NATIVE_RECEIPT_ID_ENV: str(DMG_RECEIPT_ARTIFACT + 1)})),
            ("env receipt digest", self.prepare_environment(**{
                NATIVE_RECEIPT_SHA_ENV: sha(b"other receipt")})),
            ("env admission id", self.prepare_environment(**{
                ADMISSION_ID_ENV: str(ADMISSION_ARTIFACT + 1)})),
            ("env binding", self.prepare_environment(**{
                ADMISSION_BINDING_ENV: sha(b"other binding")})),
            ("env agent id", self.prepare_environment(**{
                AGENT_ID_ENV: str(AGENT_IDS["dmg"] + 1)})),
            ("env agent digest", self.prepare_environment(**{
                AGENT_DIGEST_ENV: sha(b"other agent")})),
            ("env smoke id", self.prepare_environment(**{
                SMOKE_ID_ENV: str(SMOKE_IDS["dmg"] + 1)})),
            ("env smoke digest", self.prepare_environment(**{
                SMOKE_DIGEST_ENV: sha(b"other smoke")})),
        ))
        for label, env in tests:
            with self.subTest(label=label):
                env = dict(env)
                if label == "absent":
                    env.pop(NATIVE_INPUT_PINS_ENV, None)
                self.refuse_without_reader(env)

    def test_dmg_prepare_rejects_crlf_tool_lock_worktree_bytes(self):
        lock_path = self.control / ".github/release-drafts" / intake.TOOL_LOCK_NAME
        original = lock_path.read_bytes()
        converted = original.replace(b", ", b",\r\n")
        self.assertNotEqual(original, converted)
        lock_path.write_bytes(converted)
        try:
            env = self.prepare_environment()
            work = self.next_serial("native-dmg-refused")
            with patch.object(native_workflow, "Reader",
                              side_effect=AssertionError(
                                  "artifact reader created for bad control lock")):
                with self.assertRaisesRegex(
                        intake.Refused,
                        "differs from the trusted workflow Git blob"):
                    native_workflow.prepare(
                        "dmg", env, work, self.native_context, now=NOW,
                        image=SEQUOIA)
            self.assertEqual(self.read_output(env), {})
        finally:
            lock_path.write_bytes(original)

    def test_dmg_prepare_verifies_macos_account_config_control_blob(self):
        account_path = (self.control / ".github/release-drafts"
                        / "production_account_config.json")
        original = account_path.read_bytes()
        self.assertIn(b"\n", original)
        self.assertNotEqual(original, original.replace(b"\n", b"\r\n"))
        with patch.object(desktop_build_policy, "ACCOUNT_CONFIG_PATH",
                          account_path), \
                patch.object(desktop_build_policy, "_control_blob_required",
                             return_value=True), \
                patch.dict(os.environ, {
                    "GITHUB_WORKFLOW_SHA": self.native_context["workflow_sha"]}):
            env = self.prepare_environment()
            work, env, _ = self.run_prepare(env)
            self.assertEqual(self.read_output(env), {
                "approval_sha256":
                    sha((work / "dmg" / "approval.json").read_bytes())})
            account_path.write_bytes(original.replace(b"\n", b"\r\n"))
            try:
                env = self.prepare_environment()
                work = self.next_serial("native-dmg-account-refused")
                reader = FakeReader(self.routes())
                with patch.object(native_workflow, "Reader",
                                  return_value=reader):
                    with self.assertRaisesRegex(
                            intake.Refused,
                            "differs from the trusted workflow Git blob"):
                        native_workflow.prepare(
                            "dmg", env, work, self.native_context,
                            now=NOW, image=SEQUOIA)
                self.assertEqual(self.read_output(env), {})
                self.assertFalse((work / "dmg" / "kit").exists())
            finally:
                account_path.write_bytes(original)

    def test_dmg_prepare_wrong_upload_and_manifest_digest_are_refused(self):
        for label, mutate in (
                ("upload id", lambda d: d["upload"].__setitem__(
                    "artifactId", self.native_artifact_id + 1)),
                ("upload digest", lambda d: d["upload"].__setitem__(
                    "digest", sha(b"other outer upload"))),
                ("manifest digest", lambda d: d["formats"]["dmg"].__setitem__(
                    "manifestSha256", sha(b"another manifest"))),
                ("manifest bytes", lambda d: d["formats"]["dmg"].__setitem__(
                    "manifestBytes", d["formats"]["dmg"]["manifestBytes"] + 1)),
        ):
            with self.subTest(label=label):
                changed = copy.deepcopy(self.native_pins)
                mutate(changed)
                env = self.prepare_environment(canonical_json(changed))
                if label.startswith("upload") or label == "manifest bytes":
                    work = self.next_serial("native-dmg-refused")
                    reader = FakeReader(self.routes())
                    with patch.object(native_workflow, "Reader",
                                      return_value=reader):
                        with self.assertRaises(intake.Refused):
                            native_workflow.prepare(
                                "dmg", env, work, self.native_context,
                                now=NOW, image=SEQUOIA)
                    self.assertEqual(self.read_output(env), {})
                    self.assertTrue(reader.requests)
                    if label.startswith("upload"):
                        self.assertNotIn(
                            f"repos/{payload.REPOSITORY}/actions/artifacts/"
                            f"{self.native_artifact_id}/zip", reader.requests)
                else:
                    self.refuse_without_reader(env)
        for label in ("missing", "extra"):
            with self.subTest(label=label):
                if label == "missing":
                    members = {}
                else:
                    members = self.native_outer_members | {
                        "extra.json": b"{}"}
                try:
                    raw = self.replace_outer(members)
                    changed = copy.deepcopy(self.native_pins)
                    changed["upload"]["digest"] = sha(raw)
                    env = self.prepare_environment(canonical_json(changed))
                    work = self.next_serial("native-dmg-refused")
                    reader = FakeReader(self.routes())
                    with patch.object(native_workflow, "Reader",
                                      return_value=reader):
                        with self.assertRaises(intake.Refused):
                            native_workflow.prepare(
                                "dmg", env, work, self.native_context,
                                now=NOW, image=SEQUOIA)
                    self.assertEqual(self.read_output(env), {})
                finally:
                    self.replace(module.ARTIFACT_NAMES["dmg"],
                                 self.native_artifact_id, self.native_wrapped)
        with self.subTest(label="outer manifest tampered"):
            members = {"stage-manifest.json":
                       self.native_manifest_raw + b" "}
            try:
                raw = self.replace_outer(members)
                changed = copy.deepcopy(self.native_pins)
                changed["upload"]["digest"] = sha(raw)
                env = self.prepare_environment(canonical_json(changed))
                work = self.next_serial("native-dmg-refused")
                reader = FakeReader(self.routes())
                with patch.object(native_workflow, "Reader",
                                  return_value=reader):
                    with self.assertRaises(intake.Refused):
                        native_workflow.prepare(
                            "dmg", env, work, self.native_context,
                            now=NOW, image=SEQUOIA)
                self.assertEqual(self.read_output(env), {})
            finally:
                self.replace(module.ARTIFACT_NAMES["dmg"],
                             self.native_artifact_id, self.native_wrapped)

    def test_dmg_manifest_mismatch_is_refused_before_any_apple_kit(self):
        document = json.loads(self.native_manifest_raw)
        first = next(iter(document["files"]))
        document["files"][first]["sha256"] = sha(b"tampered staged file")
        tampered = json.dumps(
            document, sort_keys=True, separators=(",", ":")).encode()
        self.assertNotEqual(tampered, self.native_manifest_raw)
        try:
            raw = self.replace_outer({"stage-manifest.json": tampered})
            changed = copy.deepcopy(self.native_pins)
            changed["members"]["stage-manifest.json"] = sha(tampered)
            changed["formats"]["dmg"]["manifestSha256"] = sha(tampered)
            changed["formats"]["dmg"]["manifestBytes"] = len(tampered)
            changed["upload"]["digest"] = sha(raw)
            env = self.prepare_environment(canonical_json(changed))
            work = self.next_serial("native-dmg-manifest-refused")
            reader = FakeReader(self.routes())

            def no_kit(*args, **kwargs):
                raise AssertionError("Apple kit planned or fetched")

            with patch.object(native_workflow, "Reader", return_value=reader), \
                    patch.object(native_assemble, "_kit_plan",
                                 side_effect=no_kit), \
                    patch.object(native_assemble, "_fetch_kit",
                                 side_effect=no_kit):
                with self.assertRaisesRegex(intake.Refused, "manifest"):
                    native_workflow.prepare(
                        "dmg", env, work, self.native_context,
                        now=NOW, image=SEQUOIA)
            self.assertEqual(self.read_output(env), {})
            self.assertFalse((work / "dmg" / "kit").exists())
            self.assertFalse((work / "dmg" / "tools").exists())
        finally:
            self.replace(module.ARTIFACT_NAMES["dmg"],
                         self.native_artifact_id, self.native_wrapped)

    def test_dmg_stage_rejects_a_tampered_assembled_stage(self):
        env = self.prepare_environment()
        work, env, _ = self.run_prepare(env)
        approval_sha = self.read_output(env)["approval_sha256"]
        victim = work / "dmg" / "stage" / "Intcad.app/Contents/PkgInfo"
        self.assertTrue(victim.is_file())
        victim.write_bytes(b"APPL!!!?")
        stage_env = self.stage_environment(approval_sha)
        with self.assertRaises((intake.Refused, native_workflow.Refused)):
            native_workflow.stage("dmg", stage_env, work,
                                  self.native_context)
        self.assertEqual(self.read_output(stage_env), {})

    def test_dmg_stage_refuses_retired_flat_admission_and_payload_fallback(self):
        env = self.prepare_environment()
        work, env, _ = self.run_prepare(env)
        approval_sha = self.read_output(env)["approval_sha256"]
        # Move the prepared inputs to the retired flat locations. The new
        # layout must be the only accepted one.
        shutil.move(work / "lane-inputs/admission.zip", work / "admission.zip")
        shutil.move(work / "lane-inputs/native-payload-dmg.zip",
                    work / "payload.zip")
        stage_env = self.stage_environment(approval_sha)
        with patch.object(native_readback, "_run_dmg_tool",
                          side_effect=AssertionError("Apple tool ran")):
            with self.assertRaisesRegex(
                    intake.Refused, "admission|payload|missing"):
                native_workflow.stage("dmg", stage_env, work,
                                      self.native_context)
        self.assertEqual(self.read_output(stage_env), {})

    def test_dmg_stage_refuses_missing_new_layout_files(self):
        for relative in (
                "dmg/approval.json",
                "lane-inputs/admission.zip",
                "lane-inputs/native-payload-dmg.zip"):
            with self.subTest(missing=relative):
                env = self.prepare_environment()
                work, env, _ = self.run_prepare(env)
                approval_sha = self.read_output(env)["approval_sha256"]
                (work / relative).unlink()
                stage_env = self.stage_environment(approval_sha)
                with patch.object(native_readback, "_run_dmg_tool",
                                  side_effect=AssertionError("Apple tool ran")):
                    with self.assertRaisesRegex(
                            intake.Refused, "missing|approval|admission|payload"):
                        native_workflow.stage("dmg", stage_env, work,
                                              self.native_context)
                self.assertEqual(self.read_output(stage_env), {})

    def test_dmg_prepare_main_removes_token_before_tool_lock_and_export(self):
        env = self.prepare_environment()
        reader = FakeReader(self.routes())
        seen = []
        real_load = tools.load_tool_lock
        real_export = package_inputs.export_candidate

        def observed(label, call):
            def wrapper(*args, **kwargs):
                seen.append((label, "NATIVE_ARTIFACT_TOKEN" in os.environ))
                return call(*args, **kwargs)
            return wrapper

        with patch.object(sys, "argv",
                          ["native_package_workflow.py", "dmg", "prepare"]), \
                patch.dict(os.environ, env, clear=True), \
                patch.object(native_workflow, "Reader", return_value=reader), \
                patch.object(tools, "load_tool_lock",
                             side_effect=observed("tool lock", real_load)), \
                patch.object(package_inputs, "export_candidate",
                             side_effect=observed("candidate", real_export)), \
                redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            self.assertEqual(native_workflow.main(), 0)
            self.assertNotIn("NATIVE_ARTIFACT_TOKEN", os.environ)
        self.assertTrue(seen)
        self.assertIn("candidate", {label for label, _ in seen})
        self.assertEqual({missing for _, missing in seen}, {False})

    def test_dmg_prepare_refuses_a_disabled_policy(self):
        disabled = self.write_policy(enabled=False)
        env = self.prepare_environment(policy=disabled)
        with patch.object(sys, "argv",
                          ["native_package_workflow.py", "dmg", "prepare"]), \
                patch.dict(os.environ, env, clear=True), \
                patch.object(native_workflow, "Reader",
                             side_effect=AssertionError(
                                 "reader created for disabled policy")), \
                redirect_stdout(io.StringIO()) as out, \
                redirect_stderr(io.StringIO()) as err:
            self.assertEqual(native_workflow.main(), 1)
        self.assertEqual(self.read_output(env), {})
        self.assertIn("Native package step refused", err.getvalue())


class RehearsalPackageInputsTests(PackageInputsWorkflowFixture):
    PURPOSE = "rehearsal"

    def test_rehearsal_package_inputs_handoff_round_trips_for_every_lane(self):
        for lane in ("msi", "dmg", "linux"):
            with self.subTest(lane=lane):
                if lane == "linux" and not JAMMY_READY:
                    real_tools.missing(
                        "requires the measured Jammy tar and gzip")
                handoff, env, outputs, runner, output = self.assemble(lane)
                self.assertEqual(handoff["kind"], module.PLACEHOLDER)
                self.assertEqual(handoff["lane"], lane)
                for pin in handoff["artifacts"].values():
                    self.assertTrue(pin["name"].startswith("rehearsal-"))
                pins_text, pins = self.emit(env)
                self.assertEqual(pins["lane"], lane)
                self.assertEqual(pins["members"], handoff["members"])
                self.assertEqual(pins["formats"], handoff["formats"])
                self.assertEqual(pins["artifacts"], handoff["artifacts"])
                self.assertEqual(pins["agent"], handoff["agent"])


class NativeCliCategoryTests(PackageInputsWorkflowFixture):
    def test_native_main_prints_fixed_refusal_and_unexpected_categories(self):
        sentinel = "intcad-native-cli-sentinel"
        cases = (
            (native_workflow.intake.Refused(f"{sentinel} /secret/path"),
             native_workflow.REFUSED_MESSAGE),
            (native_workflow.Refused(f"{sentinel} /secret/path"),
             native_workflow.REFUSED_MESSAGE),
            (RuntimeError(f"{sentinel} https://example.test/api"),
             native_workflow.FAILED_MESSAGE),
        )
        for error, expected in cases:
            with self.subTest(error=type(error).__name__):
                stdout, stderr = io.StringIO(), io.StringIO()
                with patch.object(native_workflow.intake, "_load_policy",
                                  side_effect=error), \
                        redirect_stdout(stdout), redirect_stderr(stderr):
                    code = native_workflow.main(["msi", "prepare"], environ={})
                self.assertEqual(code, 1)
                self.assertEqual(stdout.getvalue(), "")
                self.assertEqual(stderr.getvalue(), expected + "\n")
                self.assertNotIn(sentinel, stderr.getvalue())
                self.assertNotIn("example.test", stderr.getvalue())


class RehearsalNativePrepareTests(PackageInputsWorkflowFixture):
    """The native prepare step of a rehearsal, from the real caller context.

    ``native_package_workflow.main`` reads the rehearsal caller ref and the
    dispatch event through ``linux_tarball_workflow._current_context``. The
    checked-in packaging switch stays off; the rehearsal enables packaging
    only for itself.
    """

    PURPOSE = "rehearsal"

    def setUp(self):
        super().setUp()
        self.policy_path = (
            self.control / ".github/release-drafts/linux_tarball_policy.json")
        self.policy_path.write_bytes(json.dumps({
            "schemaVersion": intake.POLICY_SCHEMA_VERSION,
            "kind": intake.POLICY_KIND,
            "enabled": False,
        }, sort_keys=True).encode("utf-8"))

    def native_environment(self, kind, *, event_lane=None,
                           admitted="rehearsal"):
        upload = self._msi_upload() if kind == "msi" else self._dmg_upload()
        pins_text, pins = upload[0], upload[1]
        env, _, _ = self.make_env(kind)
        if admitted is not None:
            # needs.release_admission.outputs.purpose, as the job passes it.
            env["RELEASE_PURPOSE"] = admitted
        env.update({
            NATIVE_INPUT_PINS_ENV: pins_text,
            "INTCAD_LINUX_TAR_POLICY": str(self.policy_path),
            "NATIVE_ARTIFACT_TOKEN": "synthetic-native-read-token",
            "PATH": os.environ.get("PATH", ""),
            "INTCAD_LINUX_TAR_OUTPUT": str(self.next_serial("native-output")),
        })
        if kind == "msi":
            admission = pins["artifacts"]["admission"]
            payload_pin = pins["artifacts"]["payload"]
            env.update({
                "RELEASE_BINDING_SHA256": pins["bindingSha256"],
                "ADMISSION_ID": str(admission["artifactId"]),
                "ADMISSION_SHA256": admission["digest"],
                "PAYLOAD_ID": str(payload_pin["artifactId"]),
                "PAYLOAD_SHA256": payload_pin["digest"],
            })
        else:
            env.update({"ImageOS": "macos15", "ImageVersion": "20261201.0001",
                        "RUNNER_ARCH": "ARM64"})
        if event_lane is not None:
            env["GITHUB_EVENT_PATH"] = str(self.rehearsal_event(event_lane))
        return env, pins

    def run_main(self, kind, env, phase="prepare"):
        reader = FakeReader(self.routes())
        with patch.object(sys, "argv",
                          ["native_package_workflow.py", kind, phase]), \
                patch.dict(os.environ, env, clear=True), \
                patch.object(native_workflow, "Reader", return_value=reader), \
                redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            code = native_workflow.main()
        output = Path(env["INTCAD_LINUX_TAR_OUTPUT"])
        return code, read_outputs(output) if output.exists() else {}

    def test_native_prepare_runs_from_the_real_rehearsal_context(self):
        for kind in ("msi", "dmg"):
            with self.subTest(kind=kind):
                env, pins = self.native_environment(kind)
                context = intake._current_context(env)
                self.assertEqual((context["purpose"], context["lane"]),
                                 ("rehearsal", kind))
                self.assertTrue(pins["artifacts"]["admission"]["name"]
                                .startswith("rehearsal-"))
                code, outputs = self.run_main(kind, env)
                self.assertEqual(code, 0)
                self.assertTrue(intake._matches(
                    intake.SHA, outputs["approval_sha256"]))
                self.assertIs(json.loads(self.policy_path.read_bytes())[
                    "enabled"], False)

    def test_native_steps_need_the_admitted_rehearsal_purpose(self):
        for kind in ("msi", "dmg"):
            for admitted in (None, "release"):
                with self.subTest(kind=kind, admitted=admitted):
                    env, _ = self.native_environment(kind, admitted=admitted)
                    for phase in ("prepare", "stage", "readback"):
                        code, outputs = self.run_main(kind, env, phase)
                        self.assertEqual((code, outputs), (1, {}), phase)

    def test_native_phases_refuse_another_rehearsal_lane(self):
        for kind, other in (("msi", "dmg"), ("dmg", "msi"),
                            ("msi", "linux"), ("dmg", "linux")):
            with self.subTest(kind=kind, lane=other):
                env, _ = self.native_environment(kind, event_lane=other)
                self.assertEqual(intake._current_context(env)["lane"], other)
                for phase in ("prepare", "stage", "readback"):
                    code, outputs = self.run_main(kind, env, phase)
                    self.assertEqual((code, outputs), (1, {}), phase)
                context = {"run_id": RUN_ID, "attempt": 1,
                           "workflow_sha": self.head_sha,
                           "purpose": "rehearsal", "lane": other}
                work = self.next_serial(f"other-lane-{kind}")
                with patch.object(native_workflow, "Reader",
                                  side_effect=AssertionError("no reader")):
                    for call in (
                            lambda: native_workflow.prepare(
                                kind, dict(env), work, context, now=NOW),
                            lambda: native_workflow.stage(
                                kind, dict(env), work, context),
                            lambda: native_workflow.readback(
                                kind, dict(env), work, context)):
                        with self.assertRaisesRegex(intake.Refused, "lane"):
                            call()
                self.assertFalse(work.exists())


class ZstdDebWorkflowFixture(PackageInputsWorkflowFixture):
    """A Linux fixture whose dpkg-deb tool archive uses data.tar.zst."""

    def setUp(self):
        original = same_run.lock_entries

        def zstd_entries():
            rows, bodies = original()
            new_rows, new_bodies = [], dict(bodies)
            for row in rows:
                if row["name"] != "dpkg-deb":
                    new_rows.append(row)
                    continue
                path = "usr/bin/dpkg-deb"
                archive = deb_bytes(
                    tar_bytes([(path, "file", TOOL_BYTES["dpkg-deb"], 0o755)],
                              "w:"), "zst")
                replacement = entry(
                    "dpkg-deb", archive, "deb", runner="ubuntu-22.04",
                    executable={"path": path,
                                "sha256": sha(TOOL_BYTES["dpkg-deb"])})
                new_rows.append(replacement)
                new_bodies.pop(row["url"], None)
                new_bodies[replacement["url"]] = archive
            return new_rows, new_bodies

        with patch.object(same_run, "lock_entries", zstd_entries):
            super().setUp()


class ZstdDebTests(ZstdDebWorkflowFixture):
    def test_deb_extraction_runs_only_the_pinned_host_zstd(self):
        if not JAMMY_READY:
            real_tools.missing("requires measured Jammy tar and gzip")
        host = self.directory / "fixture-zstd"
        host.write_bytes(FAKE_ZSTD)
        host.chmod(0o755)
        calls = []
        real_popen = subprocess.Popen

        def popen(argv, *args, **kwargs):
            calls.append(([str(part) for part in argv],
                          dict(kwargs.get("env") or {})))
            return real_popen(argv, *args, **kwargs)

        with patch.object(tools, "ZSTD_PROGRAM", host), \
                patch.object(subprocess, "Popen", side_effect=popen):
            handoff, env, outputs, runner, output = self.assemble("linux")
        zstd_calls = [item for item in calls
                      if item[0] and "host-zstd" in item[0][0]]
        self.assertEqual(len(zstd_calls), 1)
        argv, environment = zstd_calls[0]
        self.assertTrue(argv[0].startswith(str(runner)))
        self.assertEqual(argv[1:3], ["-d", "-c"])
        self.assertEqual(environment, {
            "PATH": tools.SYSTEM_PATH, "LANG": "C"})
        for other, _ in calls:
            if other[0] in ("git", "/usr/bin/tar", "/usr/bin/gzip"):
                continue
            self.assertIn("host-zstd", other[0])
            self.assertNotIn("mastra-runtime/scripts", " ".join(other))
        self.assertIn("approval-deb.zip", handoff["members"])


class CliRefusalTests(PackageInputsWorkflowFixture):
    def test_fixed_refusal_reason_is_printed_without_input_echo(self):
        env, _, _ = self.make_env("msi")
        reason = (
            "the tar lane's producer refused: local Jammy tool bytes do not "
            "match approval; predicting the tarball needs the measured Jammy "
            "tar and gzip"
        )
        for error in (package_inputs.Refused(reason), producer.Refused(reason)):
            with self.subTest(error=type(error).__name__):
                stdout, stderr = io.StringIO(), io.StringIO()
                with patch.object(module, "assemble_from_environment",
                                  side_effect=error), \
                        redirect_stdout(stdout), redirect_stderr(stderr):
                    code = module.main(["assemble"], environ=dict(env))
                self.assertEqual(code, 1)
                self.assertEqual(stdout.getvalue(), "")
                self.assertEqual(
                    stderr.getvalue().strip(),
                    f"{module.REFUSED_MESSAGE} {reason}",
                )
        unsafe = f"{SENTINEL} https://example.test/private {self.source}"
        stdout, stderr = io.StringIO(), io.StringIO()
        with patch.object(module, "assemble_from_environment",
                          side_effect=package_inputs.Refused(unsafe)), \
                redirect_stdout(stdout), redirect_stderr(stderr):
            code = module.main(["assemble"], environ=dict(env))
        self.assertEqual(code, 1)
        self.assertEqual(stdout.getvalue(), "")
        self.assertEqual(stderr.getvalue().strip(), module.REFUSED_MESSAGE)
        self.assertNotIn(SENTINEL, stderr.getvalue())
        self.assertNotIn("example.test", stderr.getvalue())
        self.assertNotIn(str(self.source), stderr.getvalue())

    def test_cli_refusals_print_only_fixed_categories_without_sensitive_text(self):
        env, _, _ = self.make_env("msi")
        for phase, target, error in (
            ("assemble", "assemble_from_environment", package_inputs.Refused(
                f"{SENTINEL} candidate/desktop/secret {self.source}")),
            ("assemble", "assemble_from_environment", producer.Refused(
                f"{SENTINEL} candidate/desktop/secret {self.source}")),
            ("assemble", "assemble_from_environment",
             RuntimeError(f"{SENTINEL} /secret/token")),
            ("pins", "emit_pins_from_environment", package_inputs.Refused(
                f"{SENTINEL} handoff/path")),
            ("pins", "emit_pins_from_environment",
             ValueError(f"{SENTINEL} unexpected")),
        ):
            stdout, stderr = io.StringIO(), io.StringIO()
            with patch.object(module, target, side_effect=error), \
                    redirect_stdout(stdout), redirect_stderr(stderr):
                code = module.main([phase], environ=env)
            self.assertEqual(code, 1)
            output = stdout.getvalue() + stderr.getvalue()
            self.assertNotIn(SENTINEL, output)
            self.assertNotIn(str(self.directory), output)
            self.assertNotIn("candidate/desktop", output)
            expected = (module.REFUSED_MESSAGE
                        if isinstance(error, (package_inputs.Refused,
                                              module.producer.Refused))
                        else module.FAILED_MESSAGE)
            self.assertEqual(stdout.getvalue(), "")
            self.assertEqual(stderr.getvalue().strip(), expected)


class CliArgumentTests(PackageInputsWorkflowFixture):
    def test_argument_errors_print_only_fixed_category_without_echo(self):
        env, _, _ = self.make_env("msi")
        env = dict(env)
        env[module.TOKEN_ENV] = "fixture-read-token"
        cases = (
            ["invalid-" + SENTINEL],
            ["invalid-" + SENTINEL, "pins"],
            ["assemble", "extra-" + SENTINEL],
            ["pins", "extra-" + SENTINEL],
            ["assemble", "--" + SENTINEL],
            ["--" + SENTINEL],
            ["-h"],
            ["--help"],
            [],
        )
        for argv in cases:
            with self.subTest(argv=argv):
                stdout, stderr = io.StringIO(), io.StringIO()
                with redirect_stdout(stdout), redirect_stderr(stderr):
                    code = module.main(argv, environ=env)
                self.assertEqual(code, 1)
                self.assertEqual(stdout.getvalue(), "")
                self.assertEqual(stderr.getvalue().strip(),
                                 module.REFUSED_MESSAGE)
                output = stdout.getvalue() + stderr.getvalue()
                self.assertNotIn(SENTINEL, output)
                self.assertNotIn("usage", output.lower())
                self.assertNotIn("fixture-read-token", output)
                self.assertNotIn(str(self.directory), output)


class EmitContextTests(PackageInputsWorkflowFixture):
    def test_main_passes_the_token_separately_from_child_environment(self):
        env, _, _ = self.make_env("msi")
        env["INTCAD_PACKAGE_INPUTS_TOKEN"] = "fixture-read-token"
        seen = {}

        def fake(environ, token=None):
            seen["environ"] = environ
            seen["token"] = token

        with patch.object(module, "assemble_from_environment", side_effect=fake):
            code = module.main(["assemble"], environ=env)
        self.assertEqual(code, 0)
        self.assertEqual(seen["token"], "fixture-read-token")
        self.assertNotIn("INTCAD_PACKAGE_INPUTS_TOKEN", seen["environ"])
        self.assertNotIn("fixture-read-token", json.dumps(seen["environ"]))

    def test_emit_validates_github_context_again(self):
        handoff, env, outputs, runner, output = self.assemble("dmg")
        for updates in (
            {"GITHUB_WORKFLOW_REF": BUILD_REF},
            {"GITHUB_ACTOR_ID": "99"},
            {"GITHUB_WORKFLOW_SHA": "b" * 40},
            {"INTCAD_PACKAGE_INPUTS_POLICY_ENABLED": "false"},
        ):
            pin_env = dict(env)
            pin_env["GITHUB_OUTPUT"] = str(self.new_output())
            pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID"] = "910001"
            pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST"] = sha(
                b"outer-upload-dmg")
            pin_env.update(updates)
            with self.subTest(updates=updates), self.refusal():
                module.emit_pins_from_environment(pin_env)
            self.assertNotIn("pins", read_outputs(pin_env["GITHUB_OUTPUT"]))


if __name__ == "__main__":
    unittest.main()
