"""Fail-closed controls for the independent synthetic bundle readback."""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest


FORMATS = {
    "msi": "msi", "dmg": "dmg", "deb": "deb", "rpm": "rpm",
    "appimage": "AppImage", "tar": "tar.gz", "arch": "pkg.tar.zst", "flatpak": "flatpak",
}
CONTEXT = {"run": "456", "attempt": "1", "sha": "d" * 40}


def digest(data):
    return hashlib.sha256(data).hexdigest()


class WorkflowTests(unittest.TestCase):
    def test_tar_download_preflight_refuses_prior_attempt_id_on_rerun(self):
        workflow = Path(__file__).resolve().parents[1] / "workflows/synthetic-eight-rehearsal.yml"
        fanout = workflow.read_text().split("\n  linux_fanout:\n")[1].split("\n  verify:\n")[0]
        pre_download = fanout.split("actions/download-artifact@", 1)[0]
        guard = re.search(r"^        run: '(.*)'$", pre_download, re.MULTILINE)
        self.assertIsNotNone(guard, "expected a shell preflight before tar download")
        for attempt, expected in (("1", 0), ("2", 1), ("", 1)):
            with self.subTest(attempt=attempt):
                env = dict(os.environ, TAR_ARTIFACT_ID="123", GITHUB_RUN_ATTEMPT=attempt)
                result = subprocess.run(["bash", "-e", "-c", guard[1]], env=env, check=False)
                self.assertEqual(result.returncode, expected)


class ReadbackTests(unittest.TestCase):
    def setUp(self):
        if importlib.util.find_spec("rehearsal") is None:
            self.fail("synthetic aggregate is not implemented")
        import rehearsal
        self.mod = rehearsal
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.seed = digest(b"common text")
        self.tar = digest(b"tar")
        for fmt, extension in FORMATS.items():
            directory = self.artifact(fmt)
            directory.mkdir()
            filename = f"fixture.{extension}"
            (directory / filename).write_bytes(fmt.encode())
            self.write(fmt, {
                "kind": "private-synthetic-rehearsal", **CONTEXT, "format": fmt,
                "file": filename, "size": len(fmt), "sha256": digest(fmt.encode()),
                "input_sha256": self.tar if fmt in ("arch", "flatpak") else self.seed,
            })

    def artifact(self, fmt):
        return self.root / f"synthetic-456-1-{fmt}"

    def write(self, fmt, receipt):
        (self.artifact(fmt) / "receipt.json").write_text(json.dumps(receipt))

    def modify(self, fmt, **changes):
        receipt = json.loads((self.artifact(fmt) / "receipt.json").read_text())
        self.write(fmt, receipt | changes)

    def verify(self, context=CONTEXT):
        return self.mod.verify(self.root, context, self.seed, self.tar)

    def test_exact_eight_reports_synthetic_only(self):
        report = self.verify()
        self.assertEqual(set(report), set(FORMATS))
        self.assertEqual(report["tar"]["sha256"], self.tar)

    def test_missing_row_blocks_everything(self):
        missing = self.root.parent / (self.root.name + "-missing-dmg")
        self.artifact("dmg").rename(missing)
        self.addCleanup(lambda: missing.rename(self.artifact("dmg")))
        with self.assertRaises(ValueError):
            self.verify()

    def test_unexpected_row_blocks_everything(self):
        (self.root / "synthetic-456-1-extra").mkdir()
        with self.assertRaises(ValueError):
            self.verify()

    def test_changed_same_size_body_is_refused(self):
        (self.artifact("msi") / "fixture.msi").write_bytes(b"bad")
        with self.assertRaises(ValueError):
            self.verify()

    def test_foreign_run_attempt_and_sha_are_refused(self):
        for key, foreign in (("run", "457"), ("attempt", "2"), ("sha", "e" * 40)):
            with self.subTest(key=key):
                self.modify("arch", **{key: foreign})
                with self.assertRaises(ValueError):
                    self.verify()
                self.modify("arch", **{key: CONTEXT[key]})

    def test_first_attempt_only_even_if_consistent(self):
        with self.assertRaises(ValueError):
            self.verify(CONTEXT | {"attempt": "2"})

    def test_arch_and_flatpak_must_use_verified_tar(self):
        for fmt in ("arch", "flatpak"):
            with self.subTest(fmt=fmt):
                self.modify(fmt, input_sha256=self.seed)
                with self.assertRaises(ValueError):
                    self.verify()
                self.modify(fmt, input_sha256=self.tar)

    def test_regular_files_and_exact_receipt_schema(self):
        self.modify("rpm", approved=True)
        with self.assertRaises(ValueError):
            self.verify()
        path = self.artifact("rpm") / "receipt.json"
        receipt = json.loads(path.read_text())
        del receipt["approved"]
        self.write("rpm", receipt)
        body = self.artifact("rpm") / "fixture.rpm"
        body.unlink()
        body.symlink_to(self.artifact("deb") / "fixture.deb")
        with self.assertRaises(ValueError):
            self.verify()
