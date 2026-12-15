import copy
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZipFile

import real_tools


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


SOURCE = Path(__file__).resolve().parent.parent / "scripts/verify_linux_fanout.py"
AGENT_REQUIRED = {
    "lib/intcad/mastra-agent/node": "0755",
    "lib/intcad/mastra-agent/agent.json": "0644",
    "lib/intcad/mastra-agent/agent/main.mjs": "0644",
    "lib/intcad/mastra-agent/node_modules/@mastra/code-sdk/package.json": "0644",
    "lib/intcad/mastra-agent/node_modules/@agentclientprotocol/sdk/package.json": "0644",
    "lib/intcad/mastra-agent/licenses/THIRD-PARTY-LICENSES.txt": "0644",
    "lib/intcad/mastra-agent/licenses/NODE-LICENSE.txt": "0644",
}
DOC_REQUIRED = {
    "share/doc/intcad/ATTRIBUTION.md": "0644",
    "share/doc/intcad/NOTICE-BUNDLE.md": "0644",
}
REQUIRED_AUX = {
    **AGENT_REQUIRED,
    **DOC_REQUIRED,
    "share/applications/ai.intgral.intcad.desktop": "0644",
    "share/mime/packages/ai.intgral.intcad.xml": "0644",
    "share/metainfo/ai.intgral.intcad.metainfo.xml": "0644",
    **{f"share/icons/hicolor/{size}x{size}/apps/ai.intgral.intcad.png": "0644"
       for size in (16, 24, 32, 48, 64, 128, 256, 512)},
    **{f"share/doc/intcad/{name}": "0644" for name in (
        "LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "THIRD-PARTY-LICENSES.txt",
        "ASSISTANT-THIRD-PARTY-NOTICES.txt", "WEB-VIEW-PLATFORM-NOTICES.txt",
        "MASTRA-AGENT-THIRD-PARTY-LICENSES.txt", "MASTRA-AGENT-NODE-LICENSE.txt",
    )},
}
REQUIRED_BINARIES = {"bin/intcad": "0755", "bin/intcad-cli": "0755"}
FILES = {
    **REQUIRED_BINARIES,
    **REQUIRED_AUX,
    "lib/intcad/mastra-agent/fixture": "0644",
}
AUX_FILES = dict(REQUIRED_AUX)

PAYLOAD_KIND = "intcad-client-linux-build-payload"
PAYLOAD_ARTIFACT = "intcad-desktop-build-jammy-x86_64"
PAYLOAD_TARGET = "x86_64-unknown-linux-gnu"
ENGINE_REVISION = "e8c576e144d40e69d2875eac7c4b4da5d28adede"
REPOSITORY_ID = 1472230509


def fixture_bytes(label):
    return f"Synthetic fixture bytes only: {label}\n".encode()


def payload_zip(members):
    stream = io.BytesIO()
    with ZipFile(stream, "w", compression=ZIP_DEFLATED) as archive:
        for name, content in members.items():
            archive.writestr(name, content)
    return stream.getvalue()


class TarProducerTests(unittest.TestCase):
    def setUp(self):
        self.assertIsNotNone(importlib.util.find_spec("make_linux_tarball"), "draft producer is not installed")
        import make_linux_tarball

        self.producer = make_linux_tarball
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.stage = self.root / "stage"
        self.output = self.root / "out"
        self.approval = self.root / "approval.json"
        self.binding = self.root / "binding.json"
        self.bound = {
            "repositoryId": 1472230509, "workflowSha": "1" * 40, "runId": 456, "runAttempt": 1,
            "version": "99.0.0", "sourceRef": "refs/heads/fixture",
            "sourceRevision": "2" * 40, "sourceTree": "3" * 40, "lockSha256": sha(b"fixture lock"),
            "qualificationSha256": sha(b"fixture platform"), "contractSha256": sha(b"fixture contract"),
        }
        self.binding.write_text(json.dumps(self.bound))
        files = {}
        for name, mode in FILES.items():
            path = self.stage / name
            path.parent.mkdir(parents=True, exist_ok=True)
            content = f"Synthetic bytes only: {name}\n".encode()
            path.write_bytes(content)
            path.chmod(int(mode, 8))
            files[name] = {"size": len(content), "mode": mode, "sha256": sha(content)}
        self.approved = {
            "schemaVersion": 1, "kind": "intcad-client-linux-tarball-approval",
            "scope": "private-linux-tarball", "format": "tar.gz", "target": PAYLOAD_TARGET,
            "binding": self.bound.copy(),
            "evidence": {name: sha(name.encode()) for name in (
                "releasePlatform", "clientValidation", "noticeDisposition", "agentDisposition", "toolchain",
            )},
            "tools": dict(self.producer.JAMMY_TOOLS), "files": files,
        }
        self.seal()

    def seal(self):
        self.approval.write_text(json.dumps(self.approved, sort_keys=True))
        self.pin = sha(self.approval.read_bytes())

    def produce(self, output=None):
        return self.producer.produce(self.stage, self.binding, self.approval, self.pin, output or self.output)

    def rejects(self, message):
        with patch.object(self.producer, "_archive") as archive:
            with self.assertRaisesRegex(self.producer.Refused, message):
                self.produce()
            archive.assert_not_called()
        self.assertFalse(self.output.exists())

    def test_missing_or_substituted_approval_does_not_start_tar(self):
        self.approval.write_text("{}")
        self.rejects("approval digest")
        self.approval.unlink()
        self.rejects("cannot read")

    def test_different_attempt_does_not_start_tar(self):
        self.binding.write_text(json.dumps(self.bound | {"runAttempt": 2}))
        self.rejects("binding mismatch")
        self.binding.unlink()
        self.rejects("cannot read")

    def test_another_or_wrong_format_approval_does_not_start_tar(self):
        self.approved["format"] = "deb"
        self.seal()
        self.rejects("invalid private tarball approval")
        self.approved["format"] = "tar.gz"
        self.approved["kind"] = "intcad-client-linux-deb-approval"
        self.approved["scope"] = "private-linux-deb"
        self.seal()
        self.rejects("invalid private tarball approval")

    def test_missing_release_evidence_or_required_notice_refuses(self):
        agent = self.approved["evidence"].pop("agentDisposition")
        self.seal()
        self.rejects("approval evidence")
        self.approved["evidence"]["agentDisposition"] = agent
        self.approved["files"].pop("share/doc/intcad/NOTICE")
        self.seal()
        self.rejects("required members")

    def test_staged_bytes_cannot_differ_from_approval(self):
        self.require_jammy()
        (self.stage / "bin/intcad").write_bytes(b"different")
        self.rejects("member bytes")

    def test_link_and_extra_files_are_rejected(self):
        self.require_jammy()
        path = self.stage / "lib/intcad/mastra-agent/fixture"
        path.unlink()
        path.symlink_to(self.stage / "bin/intcad")
        self.rejects("non-regular")
        path.unlink()
        path.write_bytes(b"Synthetic bytes only: lib/intcad/mastra-agent/fixture\n")
        (self.stage / "bin/unapproved").write_bytes(b"extra file")
        self.rejects("stage members")

    def test_wrong_tool_hash_refuses_before_archiving(self):
        self.approved["tools"]["tar"] = sha(b"not Jammy tar")
        self.seal()
        self.rejects("tool approval")

    def test_each_required_member_is_removed_from_low_level_manifest_and_stage(self):
        originals = copy.deepcopy(self.approved["files"])
        for name in (*REQUIRED_BINARIES, *REQUIRED_AUX):
            with self.subTest(name=name):
                self.approved["files"].pop(name)
                path = self.stage / name
                content = path.read_bytes()
                path.unlink()
                self.seal()
                self.rejects("required members")
                self.approved["files"] = copy.deepcopy(originals)
                path.write_bytes(content)
                path.chmod(int(originals[name]["mode"], 8))
                self.seal()

    def test_required_modes_and_nonempty_content_are_enforced_by_the_low_level_producer(self):
        originals = copy.deepcopy(self.approved["files"])
        for name in ("bin/intcad", "lib/intcad/mastra-agent/node"):
            with self.subTest(name=name, check="executable-mode"):
                self.approved["files"][name] = originals[name] | {"mode": "0644"}
                self.seal()
                self.rejects("invalid required member size or mode")
                self.approved["files"] = copy.deepcopy(originals)
                self.seal()
        text = "share/doc/intcad/ATTRIBUTION.md"
        with self.subTest(path=text, check="text-mode"):
            self.approved["files"][text] = originals[text] | {"mode": "0755"}
            self.seal()
            self.rejects("invalid required member size or mode")
            self.approved["files"] = copy.deepcopy(originals)
            self.seal()
        for name in (*REQUIRED_BINARIES, *REQUIRED_AUX):
            with self.subTest(name=name, check="empty"):
                self.approved["files"][name] = {
                    "size": 0, "mode": originals[name]["mode"], "sha256": sha(b""),
                }
                self.seal()
                self.rejects("invalid required member size or mode")
                self.approved["files"] = copy.deepcopy(originals)
                self.seal()

    def require_jammy(self):
        if not all(Path(f"/usr/bin/{tool}").is_file() and sha(Path(f"/usr/bin/{tool}").read_bytes()) == digest
                   for tool, digest in self.producer.JAMMY_TOOLS.items()):
            real_tools.missing("requires the previously measured Jammy image")

    def test_jammy_produces_deterministic_archive_for_both_consumers(self):
        self.require_jammy()
        tarball, handoff = self.produce()
        again, _ = self.produce(self.root / "again")
        self.assertEqual(sha(tarball.read_bytes()), sha(again.read_bytes()))
        for consumer in ("arch", "flatpak"):
            result = subprocess.run(
                [sys.executable, "-I", str(SOURCE), "--consumer", consumer,
                 "--expected-binding", str(self.binding), "--expected-sha256", sha(tarball.read_bytes()),
                 "--handoff", str(handoff), "--tarball", str(tarball)],
                capture_output=True, text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
        with self.assertRaisesRegex(self.producer.Refused, "output directory"):
            self.produce()

    def test_interruption_after_a_file_move_cannot_expose_half_a_result(self):
        self.require_jammy()
        original = Path.rename

        def interrupt_after_move(path, target):
            result = original(path, target)
            if target.parent == self.output:
                raise SystemExit(91)
            return result

        try:
            with patch.object(Path, "rename", interrupt_after_move):
                self.produce()
        except SystemExit:
            pass
        visible = {path.name for path in self.output.iterdir()} if self.output.exists() else set()
        self.assertIn(visible, (set(), {"intcad-99.0.0-linux-x86_64.tar.gz", "tar-handoff.json"}))

    def test_publisher_does_not_replace_even_an_empty_destination(self):
        self.assertTrue(hasattr(self.producer, "_publish"), "atomic no-replace publisher is missing")
        prepared = self.root / "prepared"
        prepared.mkdir()
        (prepared / "data").write_text("staged")
        self.output.mkdir()
        with self.assertRaisesRegex(self.producer.Refused, "output directory"):
            self.producer._publish(prepared, self.output)
        self.assertFalse(any(self.output.iterdir()))
        self.assertTrue((prepared / "data").is_file())


class VerifiedPayloadStageTests(unittest.TestCase):
    def setUp(self):
        self.assertIsNotNone(importlib.util.find_spec("make_linux_tarball"), "draft producer is not installed")
        import make_linux_tarball

        self.producer = make_linux_tarball
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.output = self.root / "out"
        self.payload = self.root / "payload.zip"
        self.facts_path = self.root / "facts.json"
        self.binding_path = self.root / "binding.json"
        self.approval = self.root / "approval.json"
        self.aux = self.root / "auxiliary"
        self.bound = {
            "repositoryId": REPOSITORY_ID, "workflowSha": "1" * 40, "runId": 456, "runAttempt": 1,
            "version": "99.0.0", "sourceRef": "refs/heads/fixture",
            "sourceRevision": "2" * 40, "sourceTree": "3" * 40, "lockSha256": sha(b"fixture lock"),
            "qualificationSha256": sha(b"fixture platform"), "contractSha256": sha(b"fixture contract"),
        }
        self.binaries = {
            "intcad": b"\x7fELF" + b"synthetic intcad fixture only\n",
            "intcad-cli": b"\x7fELF" + b"synthetic intcad-cli fixture only\n",
        }
        self.inventory = b'{"fixture":"synthetic inventory; not a package"}\n'
        self.archive = payload_zip({
            "intcad": self.binaries["intcad"],
            "intcad-cli": self.binaries["intcad-cli"],
            "inventory.json": self.inventory,
        })
        self.payload.write_bytes(self.archive)
        self.facts = {
            "schemaVersion": 1, "kind": PAYLOAD_KIND, "repositoryId": REPOSITORY_ID,
            "runId": self.bound["runId"], "runAttempt": 1,
            "workflowSha": self.bound["workflowSha"], "engineRevision": ENGINE_REVISION,
            "artifactId": 789, "artifactName": PAYLOAD_ARTIFACT,
            "archiveSha256": sha(self.archive), "archiveBytes": len(self.archive),
            "inventorySha256": sha(self.inventory), "inventoryBytes": len(self.inventory),
            "sourceRevision": self.bound["sourceRevision"], "sourceTree": self.bound["sourceTree"],
            "lockSha256": self.bound["lockSha256"], "target": PAYLOAD_TARGET,
            "binaries": {
                name: {"sha256": sha(content), "bytes": len(content)}
                for name, content in self.binaries.items()
            },
        }
        files = {
            f"bin/{name}": {"size": len(content), "mode": "0755", "sha256": sha(content)}
            for name, content in self.binaries.items()
        }
        for name, mode in AUX_FILES.items():
            content = fixture_bytes(name)
            files[name] = {"size": len(content), "mode": mode, "sha256": sha(content)}
            path = self.aux / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(content)
            path.chmod(int(mode, 8))
        self.approved = {
            "schemaVersion": 1, "kind": "intcad-client-linux-tarball-approval",
            "scope": "private-linux-tarball", "format": "tar.gz", "target": PAYLOAD_TARGET,
            "binding": self.bound.copy(),
            "evidence": {name: sha(f"fixture disposition: {name}".encode()) for name in (
                "releasePlatform", "clientValidation", "noticeDisposition", "agentDisposition", "toolchain",
            )},
            "tools": dict(self.producer.JAMMY_TOOLS), "files": files,
        }
        self.save()

    def save(self):
        self.facts_path.write_text(json.dumps(self.facts, sort_keys=True))
        self.binding_path.write_text(json.dumps(self.bound, sort_keys=True))
        self.approval.write_text(json.dumps(self.approved, sort_keys=True))
        self.pin = sha(self.approval.read_bytes())

    def produce(self, output=None):
        return self.producer.produce_from_verified_payload(
            payload_zip=self.payload,
            verified_facts=self.facts_path,
            expected_binding=self.binding_path,
            approval_path=self.approval,
            approval_sha256=self.pin,
            auxiliary_snapshot=self.aux,
            output=output or self.output,
        )

    def rejects(self, message):
        with patch.object(self.producer, "_archive") as archive:
            with self.assertRaisesRegex(self.producer.Refused, message):
                self.produce()
            archive.assert_not_called()
        self.assertFalse(self.output.exists())

    def require_jammy(self):
        if not all(Path(f"/usr/bin/{tool}").is_file() and sha(Path(f"/usr/bin/{tool}").read_bytes()) == digest
                   for tool, digest in self.producer.JAMMY_TOOLS.items()):
            real_tools.missing("requires the previously measured Jammy image")

    def test_missing_or_substituted_approval_is_refused_without_output(self):
        self.approval.write_text("{}")
        self.rejects("approval digest")
        self.approval.unlink()
        self.rejects("cannot read")

    def test_another_format_or_wrong_format_approval_is_refused(self):
        self.approved["format"] = "deb"
        self.save()
        self.rejects("invalid private tarball approval")
        self.approved["format"] = "tar.gz"
        self.approved["kind"] = "intcad-client-linux-deb-approval"
        self.approved["scope"] = "private-linux-deb"
        self.save()
        self.rejects("invalid private tarball approval")

    def test_wrong_target_runtime_is_refused(self):
        self.approved["target"] = "x86_64-pc-windows-msvc"
        self.save()
        self.rejects("invalid private tarball approval")

    def test_changed_run_or_source_is_refused_before_staging(self):
        self.facts["runId"] = 457
        self.save()
        self.rejects("verified payload run")
        self.facts["runId"] = self.bound["runId"]
        self.facts["sourceTree"] = "4" * 40
        self.save()
        self.rejects("verified payload source")

    def test_approved_but_different_elf_is_refused(self):
        self.approved["files"]["bin/intcad"]["sha256"] = sha(b"different approved ELF")
        self.approved["files"]["bin/intcad"]["size"] = len(b"different approved ELF")
        self.save()
        self.rejects("approved ELF")

    def test_changed_payload_archive_or_member_is_refused(self):
        substituted = payload_zip({
            "intcad": self.binaries["intcad"],
            "intcad-cli": self.binaries["intcad-cli"] + b" ",
            "inventory.json": self.inventory,
        })
        self.payload.write_bytes(substituted)
        self.rejects("verified payload archive")
        self.payload.write_bytes(self.archive)
        changed_member = payload_zip({
            "intcad": self.binaries["intcad"][:-1] + b"X",
            "intcad-cli": self.binaries["intcad-cli"],
            "inventory.json": self.inventory,
        })
        self.payload.write_bytes(changed_member)
        self.facts["archiveSha256"] = sha(changed_member)
        self.facts["archiveBytes"] = len(changed_member)
        self.save()
        self.rejects("verified payload")

    def test_verified_binary_handoff_is_byte_exact_and_never_executes_a_tool(self):
        with patch.object(self.producer.subprocess, "run",
                          side_effect=AssertionError("handoff must not execute a tool")):
            with self.producer.verified_binary_handoff(
                    self.payload, self.facts_path, self.binding_path,
                    workspace=self.payload.parent) as bins:
                self.assertEqual({path.name: path.read_bytes() for path in bins.iterdir()},
                                 self.binaries)
            self.assertFalse(bins.exists())

            self.payload.write_bytes(self.archive[:-1] + bytes([self.archive[-1] ^ 1]))
            with self.assertRaisesRegex(self.producer.Refused, "archive digest mismatch"):
                with self.producer.verified_binary_handoff(
                        self.payload, self.facts_path, self.binding_path,
                        workspace=self.payload.parent):
                    self.fail("a changed archive must not reach the consumer")

    def test_native_linux_staging_requires_its_own_format_and_tool_approval(self):
        stage = self.producer.verified_format_stage
        args = dict(payload_zip=self.payload, verified_facts=self.facts_path,
                    expected_binding=self.binding_path, approval_path=self.approval,
                    auxiliary_snapshot=self.aux, workspace=self.payload.parent)
        with patch.object(self.producer.subprocess, "run",
                          side_effect=AssertionError("staging is byte-only")):
            for format_name, tools in (
                ("deb", ("nfpm", "dpkg-deb", "nfpm.yaml", "postinst.sh")),
                ("rpm", ("nfpm", "rpm", "rpm2cpio", "nfpm.yaml", "postinst.sh")),
                ("appimage", ("appimagetool", "runtime", "unsquashfs", "AppRun")),
            ):
                with self.subTest(format=format_name):
                    self.approved.update(kind=f"intcad-client-linux-{format_name}-approval",
                                         scope=f"private-linux-{format_name}", format=format_name,
                                         tools={name: sha(name.encode()) for name in tools})
                    self.save()
                    with stage(format_name, approval_sha256=self.pin, **args) as (root, pins):
                        self.assertEqual(pins["tools"], self.approved["tools"])
                        for name, raw in self.binaries.items():
                            self.assertEqual((root / "bin" / name).read_bytes(), raw)
                    wrong_format = "rpm" if format_name == "deb" else "deb"
                    with self.assertRaisesRegex(self.producer.Refused, "format approval"):
                        with stage(wrong_format, approval_sha256=self.pin, **args):
                            self.fail("wrong format reached the packager")
                    self.approved["tools"].pop(tools[-1])
                    self.save()
                    with self.assertRaisesRegex(self.producer.Refused, "tool approval"):
                        with stage(format_name, approval_sha256=self.pin, **args):
                            self.fail("missing tool pin reached the packager")

    def test_substituted_or_missing_auxiliary_snapshot_member_is_refused(self):
        notice = self.aux / "share/doc/intcad/NOTICE"
        notice.write_bytes(b"substituted auxiliary bytes")
        self.rejects("auxiliary")
        notice.write_bytes(fixture_bytes("share/doc/intcad/NOTICE"))
        notice.unlink()
        self.rejects("auxiliary snapshot")
        notice.write_bytes(fixture_bytes("share/doc/intcad/NOTICE"))
        (self.aux / "unapproved.txt").write_bytes(b"extra auxiliary file")
        self.rejects("auxiliary snapshot")

    def test_auxiliary_snapshot_cannot_substitute_a_binary(self):
        path = self.aux / "bin/intcad"
        path.parent.mkdir()
        path.write_bytes(b"\x7fELFsubstituted")
        self.rejects("auxiliary snapshot")

    def test_extra_binary_member_in_approval_is_refused(self):
        self.approved["files"]["bin/helper"] = {
            "size": len(b"helper"), "mode": "0755", "sha256": sha(b"helper"),
        }
        self.save()
        self.rejects("binary member")

    def test_missing_evidence_or_required_notice_is_refused(self):
        agent = self.approved["evidence"].pop("agentDisposition")
        self.save()
        self.rejects("approval evidence")
        self.approved["evidence"]["agentDisposition"] = agent
        self.approved["files"].pop("share/doc/intcad/NOTICE")
        self.save()
        self.rejects("required members")

    def test_wrong_tool_disposition_is_refused(self):
        self.approved["tools"]["gzip"] = sha(b"not Jammy gzip")
        self.save()
        self.rejects("tool approval")

    def test_each_required_member_is_removed_from_manifest_and_offered_source(self):
        original_files = copy.deepcopy(self.approved["files"])
        original_facts = copy.deepcopy(self.facts)
        original_archive = self.archive
        members = {
            "intcad": self.binaries["intcad"],
            "intcad-cli": self.binaries["intcad-cli"],
            "inventory.json": self.inventory,
        }
        for name in (*REQUIRED_BINARIES, *REQUIRED_AUX):
            with self.subTest(name=name):
                if name in REQUIRED_BINARIES:
                    self.approved["files"].pop(name)
                    payload_name = name.split("/", 1)[1]
                    mutated = payload_zip({
                        key: value for key, value in members.items() if key != payload_name
                    })
                    self.payload.write_bytes(mutated)
                    self.facts["archiveSha256"] = sha(mutated)
                    self.facts["archiveBytes"] = len(mutated)
                else:
                    self.approved["files"].pop(name)
                    (self.aux / name).unlink()
                self.save()
                self.rejects("required members")
                self.approved["files"] = copy.deepcopy(original_files)
                self.facts = copy.deepcopy(original_facts)
                self.payload.write_bytes(original_archive)
                if name in REQUIRED_AUX:
                    path = self.aux / name
                    path.write_bytes(fixture_bytes(name))
                    path.chmod(int(original_files[name]["mode"], 8))
                self.save()

    def test_each_required_auxiliary_member_is_required_in_the_offered_snapshot(self):
        for name in sorted(REQUIRED_AUX):
            with self.subTest(name=name):
                path = self.aux / name
                content = path.read_bytes()
                path.unlink()
                self.rejects("auxiliary snapshot")
                path.write_bytes(content)
                path.chmod(int(REQUIRED_AUX[name], 8))

    def test_each_required_binary_is_required_in_the_offered_payload(self):
        original_facts = copy.deepcopy(self.facts)
        original_archive = self.archive
        members = {
            "intcad": self.binaries["intcad"],
            "intcad-cli": self.binaries["intcad-cli"],
            "inventory.json": self.inventory,
        }
        for name in REQUIRED_BINARIES:
            with self.subTest(name=name):
                payload_name = name.split("/", 1)[1]
                mutated = payload_zip({
                    key: value for key, value in members.items() if key != payload_name
                })
                self.payload.write_bytes(mutated)
                self.facts["archiveSha256"] = sha(mutated)
                self.facts["archiveBytes"] = len(mutated)
                self.save()
                self.rejects("verified payload archive")
                self.payload.write_bytes(original_archive)
                self.facts = copy.deepcopy(original_facts)
                self.save()

    def test_required_executable_and_text_modes_are_enforced(self):
        originals = copy.deepcopy(self.approved["files"])
        for name in ("bin/intcad", "bin/intcad-cli", "lib/intcad/mastra-agent/node"):
            with self.subTest(name=name, check="approval-executable-mode"):
                self.approved["files"][name] = originals[name] | {"mode": "0644"}
                self.save()
                self.rejects("invalid required member size or mode")
                self.approved["files"] = copy.deepcopy(originals)
                self.save()
        text = "share/doc/intcad/ATTRIBUTION.md"
        with self.subTest(path=text, check="approval-text-mode"):
            self.approved["files"][text] = originals[text] | {"mode": "0755"}
            self.save()
            self.rejects("invalid required member size or mode")
            self.approved["files"] = copy.deepcopy(originals)
            self.save()
        node = self.aux / "lib/intcad/mastra-agent/node"
        node.chmod(0o640)
        self.rejects("auxiliary mode or link mismatch")
        node.chmod(0o755)
        attribution = self.aux / "share/doc/intcad/ATTRIBUTION.md"
        attribution.chmod(0o755)
        self.rejects("auxiliary mode or link mismatch")
        attribution.chmod(0o644)

    def test_each_required_file_must_be_nonempty_in_the_approval(self):
        originals = copy.deepcopy(self.approved["files"])
        for name in (*REQUIRED_BINARIES, *REQUIRED_AUX):
            with self.subTest(name=name):
                self.approved["files"][name] = {
                    "size": 0, "mode": originals[name]["mode"], "sha256": sha(b""),
                }
                self.save()
                self.rejects("invalid required member size or mode")
                self.approved["files"] = copy.deepcopy(originals)
                self.save()

    def test_offered_snapshot_empty_content_is_refused(self):
        path = self.aux / "lib/intcad/mastra-agent/agent.json"
        path.write_bytes(b"")
        self.rejects("auxiliary bytes differ")
        path.write_bytes(fixture_bytes("lib/intcad/mastra-agent/agent.json"))

    def test_actual_task2_verifier_output_feeds_the_staged_path(self):
        self.require_jammy()
        import linux_build_payload as linux_payload
        import test_linux_build_payload as task2

        binaries = {
            "intcad": b"\x7fELF" + b"synthetic Task 2 intcad fixture only\n",
            "intcad-cli": b"\x7fELF" + b"synthetic Task 2 intcad-cli fixture only\n",
        }
        inventory = task2.base_inventory()
        inventory["binaries"] = {
            name: row | {
                "sha256": hashlib.sha256(binaries[name]).hexdigest(),
                "bytes": len(binaries[name]),
            }
            for name, row in inventory["binaries"].items()
        }
        inventory_raw = task2.encode(inventory)
        stream = io.BytesIO()
        with ZipFile(stream, "w", compression=ZIP_DEFLATED) as archive:
            for name in linux_payload.MEMBERS:
                content = inventory_raw if name == "inventory.json" else binaries[name]
                archive.writestr(
                    task2.provider_info(name), content, compress_type=ZIP_DEFLATED,
                )
        raw_archive = stream.getvalue()
        pins = linux_payload.LinuxBuildPayloadPins(
            artifact_id=task2.ARTIFACT, run_id=task2.RUN, run_attempt=1,
            workflow_sha=task2.CONTROL, engine_revision=task2.ENGINE,
            source_revision=task2.SOURCE, source_tree=task2.TREE,
            lock_sha256=task2.digest(task2.LOCK),
            archive_sha256=task2.digest(raw_archive),
            inventory_sha256=task2.digest(inventory_raw),
            inventory_bytes=len(inventory_raw),
            binaries=tuple(
                linux_payload.LinuxBinaryPin(
                    name=name, sha256=task2.digest(binaries[name]),
                    bytes=len(binaries[name]),
                )
                for name in linux_payload.BINARIES
            ),
        )
        artifact = {
            "id": task2.ARTIFACT, "name": linux_payload.ARTIFACT_NAME,
            "expired": False, "size_in_bytes": len(raw_archive),
            "digest": task2.digest(raw_archive),
            "workflow_run": {
                "id": task2.RUN, "repository_id": linux_payload.REPOSITORY_ID,
                "head_repository_id": linux_payload.REPOSITORY_ID,
                "head_branch": "main", "head_sha": task2.CONTROL,
            },
        }
        producer = {
            "schemaVersion": 1, "kind": linux_payload.PRODUCER_KIND,
            "repositoryId": linux_payload.REPOSITORY_ID, "runId": task2.RUN,
            "runAttempt": 1, "workflowSha": task2.CONTROL,
            "artifactId": task2.ARTIFACT, "archiveSha256": task2.digest(raw_archive),
        }
        facts = linux_payload.verify_linux_build_payload(
            artifact=artifact, producer=producer, raw_archive=raw_archive,
            inventory_raw=inventory_raw, pins=pins,
        )
        bound = {
            "repositoryId": linux_payload.REPOSITORY_ID,
            "workflowSha": task2.CONTROL, "runId": task2.RUN, "runAttempt": 1,
            "version": linux_payload.PRODUCT_VERSION,
            "sourceRef": inventory["candidate"]["ref"],
            "sourceRevision": task2.SOURCE, "sourceTree": task2.TREE,
            "lockSha256": task2.digest(task2.LOCK),
            "qualificationSha256": sha(b"fixture platform"),
            "contractSha256": sha(b"fixture contract"),
        }
        self.payload.write_bytes(raw_archive)
        self.archive = raw_archive
        self.facts = facts
        self.bound = bound
        self.approved["binding"] = bound.copy()
        for name in linux_payload.BINARIES:
            row = facts["binaries"][name]
            self.approved["files"][f"bin/{name}"] = {
                "size": row["bytes"], "mode": "0755", "sha256": row["sha256"],
            }
        self.save()
        tarball, handoff = self.produce()
        self.assertEqual(tarball.name, "intcad-0.1.4-linux-x86_64.tar.gz")
        result = subprocess.run(
            [sys.executable, "-I", str(SOURCE), "--consumer", "flatpak",
             "--expected-binding", str(self.binding_path),
             "--expected-sha256", sha(tarball.read_bytes()),
             "--handoff", str(handoff), "--tarball", str(tarball)],
            capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_jammy_staged_payload_produces_deterministic_tar(self):
        self.require_jammy()
        tarball, handoff = self.produce()
        again, _ = self.produce(self.root / "again")
        self.assertEqual(tarball.name, "intcad-99.0.0-linux-x86_64.tar.gz")
        self.assertEqual(sha(tarball.read_bytes()), sha(again.read_bytes()))
        root = "intcad-99.0.0-linux-x86_64"
        with tarfile.open(tarball, "r:gz") as archive:
            rows = {row.name: row for row in archive}
        self.assertIn(f"{root}/bin/intcad", rows)
        self.assertIn(f"{root}/bin/intcad-cli", rows)
        self.assertNotIn(f"{root}/inventory.json", rows)
        self.assertEqual(rows[f"{root}/bin/intcad"].mode, 0o755)
        self.assertEqual(rows[f"{root}/bin/intcad-cli"].mode, 0o755)
        for consumer in ("arch", "flatpak"):
            result = subprocess.run(
                [sys.executable, "-I", str(SOURCE), "--consumer", consumer,
                 "--expected-binding", str(self.binding_path),
                 "--expected-sha256", sha(tarball.read_bytes()),
                 "--handoff", str(handoff), "--tarball", str(tarball)],
                capture_output=True, text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
        with self.assertRaisesRegex(self.producer.Refused, "output directory"):
            self.produce()


if __name__ == "__main__":
    unittest.main(verbosity=2)
