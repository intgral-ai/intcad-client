import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


SOURCE = Path(__file__).resolve().parent.parent / "scripts/verify_linux_fanout.py"
FILES = {
    "bin/intcad": "0755", "bin/intcad-cli": "0755",
    "lib/intcad/mastra-agent/fixture": "0644",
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
            "scope": "private-linux-tarball", "binding": self.bound.copy(),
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

    def require_jammy(self):
        if not all(Path(f"/usr/bin/{tool}").is_file() and sha(Path(f"/usr/bin/{tool}").read_bytes()) == digest
                   for tool, digest in self.producer.JAMMY_TOOLS.items()):
            self.skipTest("requires the previously measured Jammy image")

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


if __name__ == "__main__":
    unittest.main(verbosity=2)
