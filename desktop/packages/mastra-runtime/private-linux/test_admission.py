"""Run with NODE_DIR, NPM_DIR, CACHE_DIR pointing to the three offline inputs."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import importlib.util
import hashlib
import shutil

ENTRY = Path(__file__).with_name("admit.py")


def controller():
    spec = importlib.util.spec_from_file_location("controller", ENTRY)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class Admission(unittest.TestCase):
    def invoke(self, *extra, command="probe"):
        return subprocess.run([
            sys.executable, "-I", ENTRY, command, "--target", "x86_64-unknown-linux-gnu",
            "--node-dir", os.environ["NODE_DIR"], "--npm-dir", os.environ["NPM_DIR"],
            "--cache-dir", os.environ["CACHE_DIR"], *extra,
        ], capture_output=True, text=True)

    def test_gate_runs_offline_fixture_without_agent(self):
        r = self.invoke()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("isolated offline fixture passed", r.stdout)

    def test_wrong_target(self):
        r = self.invoke("--target", "aarch64-apple-darwin")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("invalid choice", r.stderr)

    def test_tool_drift_before_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "npm.tgz").write_bytes(b"wrong tool")
            out = Path(tmp) / "result"
            r = self.invoke("--npm-dir", tmp, "--output", out, command="build")
            self.assertNotEqual(r.returncode, 0)
            self.assertIn("digest mismatch", r.stderr)
            self.assertFalse(out.exists())

    def test_output_reuse_and_path_escape(self):
        with tempfile.TemporaryDirectory() as tmp:
            alias = Path(tmp) / "alias"
            alias.symlink_to(tmp)
            for out in [Path(tmp), alias / "bad"]:
                r = self.invoke("--output", out, command="build")
                self.assertNotEqual(r.returncode, 0)
                self.assertIn("fresh canonical", r.stderr)
            self.assertFalse((Path(tmp) / "bad").exists())

    def test_probe_ignores_caller_podman(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp) / "podman"
            fake.write_text("#!/bin/sh\nexit 79\n")
            fake.chmod(0o755)
            with patch.dict(os.environ, PATH=tmp):
                r = self.invoke()
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertIn("isolated offline fixture passed", r.stdout)

    def test_readback_rejects_changed_missing_extra_and_links(self):
        module = controller()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            f = root / "copied"
            expected = {"copied": hashlib.sha256(b"a").hexdigest(), "generated": None}
            f.write_bytes(b"a")
            (root / "generated").write_text("needs review")
            receipt = module.readback(root, expected)
            self.assertEqual(receipt["copied"]["sha256"], expected["copied"])
            f.write_bytes(b"b")
            with self.assertRaisesRegex(ValueError, "digest"):
                module.readback(root, expected)
            f.unlink()
            with self.assertRaisesRegex(ValueError, "missing"):
                module.readback(root, expected)
            f.symlink_to("/does-not-exist")
            with self.assertRaisesRegex(ValueError, "type"):
                module.readback(root, expected)
            f.unlink()
            f.write_bytes(b"a")
            (root / "extra").touch()
            with self.assertRaisesRegex(ValueError, "unexpected"):
                module.readback(root, expected)

    def test_source_and_cache_drift_before_gate(self):
        with tempfile.TemporaryDirectory() as tmp:
            desktop = Path(tmp) / "desktop"
            module = controller()
            for name in module.PINS["source"]:
                dest = desktop / name
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(module.DESKTOP / name, dest)
            for name in ["admit.py", "inputs.json", "gate.mjs", "worker.sh"]:
                dest = desktop / "packages/mastra-runtime/private-linux" / name
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(ENTRY.parent / name, dest)
            with patch(__name__ + ".ENTRY", dest.with_name("admit.py")):
                worker = dest.with_name("worker.sh")
                original = worker.read_bytes()
                worker.write_text("exit 0\n")
                r = self.invoke()
                self.assertNotEqual(r.returncode, 0, "silently bypassed the positive gate")
                worker.write_bytes(original)
                r = self.invoke("--cache-dir", tmp)
                self.assertNotEqual(r.returncode, 0)
                self.assertIn("archive set", r.stderr)
                (desktop / "skills/solidcraft-modeling/SKILL.md").write_text("changed")
                r = self.invoke()
                self.assertNotEqual(r.returncode, 0)
                self.assertIn("digest mismatch", r.stderr)

    def test_unavailable_isolation_and_direct_entries(self):
        module = controller()
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, XDG_RUNTIME_DIR=tmp + "/absent/file"):
            r = self.invoke()
            self.assertNotEqual(r.returncode, 0)
            self.assertNotIn("isolated offline fixture passed", r.stdout)
        for script in ["agent-package.mjs", "remove-enterprise.mjs", "agent-smoke.mjs"]:
            r = subprocess.run(["node", ENTRY.parents[1] / "scripts" / script, "build"], capture_output=True)
            self.assertEqual((r.returncode, r.stdout, r.stderr), (78, b"", b""))
        stage = module.DESKTOP / "packaging/mastra/stage-agent.sh"
        self.assertEqual(subprocess.run(["sh", stage]).returncode, 78)


if __name__ == "__main__":
    unittest.main()
