"""CLI tests for the held Linux tarball fan-out; all input bytes are synthetic."""

import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest


VERIFIER = Path(__file__).with_name("verify_linux_fanout.py").resolve()
ASSET = "intcad-0.1.4-linux-x86_64.tar.gz"
BINDING = {
    "repositoryId": 1472230509,
    "workflowSha": "a" * 40,
    "runId": 47414539506,
    "runAttempt": 1,
    "version": "0.1.4",
    "sourceRef": "refs/heads/release/0.1.4",
    "sourceRevision": "b" * 40,
    "sourceTree": "c" * 40,
    "lockSha256": "sha256:" + "d" * 64,
    "qualificationSha256": "sha256:" + "e" * 64,
    "contractSha256": "sha256:" + "f" * 64,
}


def digest(path):
    return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()


class FanoutIntake(unittest.TestCase):
    def setUp(self):
        workspace = tempfile.TemporaryDirectory()
        self.addCleanup(workspace.cleanup)
        self.stage = Path(workspace.name)
        self.binding = self.stage / "expected.json"
        self.binding.write_text(json.dumps(BINDING), encoding="utf-8")
        self.handoff = self.stage / "handoff.json"
        self.tarball = self.stage / ASSET
        synthetic = b"not an IntCAD payload\n"
        with tarfile.open(self.tarball, "w:gz") as archive:
            member = tarfile.TarInfo("synthetic.txt")
            member.size = len(synthetic)
            archive.addfile(member, io.BytesIO(synthetic))
        self.expected_digest = digest(self.tarball)
        self.write_handoff()

    def write_handoff(self, *, binding=None, name=ASSET, sha256=None):
        self.handoff.write_text(json.dumps({
            "schemaVersion": 1,
            "kind": "intcad-client-linux-tarball-handoff",
            "binding": BINDING if binding is None else binding,
            "tarball": {"name": name, "sha256": self.expected_digest if sha256 is None else sha256},
        }), encoding="utf-8")

    def verify(self, consumer="arch", *, expected_digest=None, tarball=None):
        return subprocess.run(
            [sys.executable, "-B", str(VERIFIER), "--consumer", consumer,
             "--expected-binding", str(self.binding), "--handoff", str(self.handoff),
             "--expected-sha256", self.expected_digest if expected_digest is None else expected_digest,
             "--tarball", str(self.tarball if tarball is None else tarball)],
            cwd=self.stage, capture_output=True, text=True, timeout=5, check=False,
        )

    def assert_refused(self, result, reason):
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertIn(reason, result.stderr)

    def test_all_consumers_accept_the_same_tarball_without_sibling_artifacts(self):
        self.assertEqual(sorted(path.name for path in self.stage.iterdir()),
                         sorted((self.binding.name, self.handoff.name, self.tarball.name)))
        for consumer in ("tar", "arch", "flatpak"):
            with self.subTest(consumer=consumer):
                result = self.verify(consumer)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertIn(f"{consumer} tarball input verified", result.stdout)
                self.assertIn(self.expected_digest, result.stdout)

    def test_all_consumers_refuse_a_different_candidate_run_or_attempt(self):
        for field, value in (
            ("runId", 47414539507), ("runAttempt", 2), ("repositoryId", 1472230510),
            ("workflowSha", "1" * 40), ("version", "0.1.5"), ("sourceRef", "refs/heads/other"),
            ("sourceRevision", "1" * 40), ("sourceTree", "1" * 40),
            ("lockSha256", "sha256:" + "1" * 64), ("qualificationSha256", "sha256:" + "1" * 64),
            ("contractSha256", "sha256:" + "1" * 64),
        ):
            self.write_handoff(binding=BINDING | {field: value})
            for consumer in ("tar", "arch", "flatpak"):
                with self.subTest(consumer=consumer, field=field):
                    self.assert_refused(self.verify(consumer), f"binding mismatch: {field}")

    def test_same_size_tampering_is_remeasured_instead_of_trusting_the_handoff(self):
        original = self.tarball.read_bytes()
        self.tarball.write_bytes(original[:-1] + bytes((original[-1] ^ 1,)))
        self.assert_refused(self.verify("flatpak"), "tarball bytes do not match")

    def test_matching_a_rewritten_handoff_does_not_replace_the_independent_digest(self):
        self.tarball.write_bytes(b"an independently unapproved replacement")
        self.write_handoff(sha256=digest(self.tarball))
        self.assert_refused(self.verify(), "handoff digest does not match")
        self.assert_refused(self.verify(expected_digest=""), "invalid expected tarball SHA-256")

    def test_aliases_and_wrong_offered_names_are_refused(self):
        alias = self.stage / "intcad-linux-x86_64.tar.gz"
        alias.write_bytes(self.tarball.read_bytes())
        self.assert_refused(self.verify(tarball=alias), "tarball name is not canonical")
        self.write_handoff(name=f"other/{ASSET}")
        self.assert_refused(self.verify(), "handoff tarball name is not canonical")

    def test_only_regular_files_with_the_canonical_name_are_read(self):
        moved = self.tarball.with_suffix(".other")
        self.tarball.rename(moved)
        self.assert_refused(self.verify(), "cannot read fan-out inputs")
        self.tarball.symlink_to(moved)
        self.assert_refused(self.verify(), "cannot read fan-out inputs")
        self.tarball.unlink()
        os.mkfifo(self.tarball)
        self.assert_refused(self.verify(), "tarball must be a regular file")

    def test_strict_metadata_refuses_missing_unknown_duplicate_and_wrong_types(self):
        for binding in (
            {key: value for key, value in BINDING.items() if key != "runAttempt"},
            BINDING | {"debApproved": True},
            BINDING | {"runAttempt": True},
        ):
            with self.subTest(binding=binding):
                self.write_handoff(binding=binding)
                self.assert_refused(self.verify(), "invalid handoff binding")
        self.write_handoff()
        ambiguous = self.handoff.read_text(encoding="utf-8").replace(
            '"runAttempt": 1', '"runAttempt": 2, "runAttempt": 1')
        self.handoff.write_text(ambiguous, encoding="utf-8")
        self.assert_refused(self.verify(), "invalid handoff JSON")
