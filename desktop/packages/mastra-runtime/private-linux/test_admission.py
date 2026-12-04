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
import base64
import io
import json
import tarfile
from contextlib import ExitStack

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


class BuildHandoff(unittest.TestCase):
    """Only this in-process harness supplies inert inputs; never mount a donor producer."""

    def setUp(self):
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        self.root = Path(self.stack.enter_context(tempfile.TemporaryDirectory()))
        self.out = self.root / "result"
        self.module = controller()
        self.transcript = ""

    def build(self, witness="good", fail_npm=False, alter_witness_after_gate=False):
        m = self.module

        def fixture(args, inputs):
            for name, folder in [("node", args.node_dir), ("npm.tgz", args.npm_dir)]:
                m.copy_checked(folder / name, inputs / name, m.PINS[name])
            (inputs / "node").chmod(0o755)
            for name, digest in m.WORKER.items():
                m.copy_checked(ENTRY.parent / name, inputs / name, digest)
            rt = Path("packages/mastra-runtime")
            lock = rt / "agent-package/package-lock.json"
            entry = json.loads((m.DESKTOP / lock).read_text())["packages"]["node_modules/ms"]
            h = base64.b64decode(entry["integrity"][7:]).hex()
            content = Path("_cacache/content-v2/sha512")
            archive = (args.cache_dir / content / h[:2] / h[2:4] / h[4:]).read_bytes()
            if witness != "good":
                buf = io.BytesIO()
                with tarfile.open(fileobj=buf, mode="w:gz") as tar:
                    files = {"package.json": b'{"name":"ms","version":"2.1.3"}'}
                    if witness == "wrong":
                        files["index.js"] = b"wrong witness"
                    for name, data in files.items():
                        member = tarfile.TarInfo("package/" + name)
                        member.size = len(data)
                        tar.addfile(member, io.BytesIO(data))
                archive = buf.getvalue()
                digest = hashlib.sha512(archive).digest()
                h = digest.hex()
                entry["integrity"] = "sha512-" + base64.b64encode(digest).decode()
            destination = inputs / "cache" / content / h[:2] / h[2:4] / h[4:]
            destination.parent.mkdir(parents=True)
            destination.write_bytes(archive)
            (inputs / "src" / lock).parent.mkdir(parents=True)
            (inputs / "src" / lock).write_text(json.dumps({"packages": {"node_modules/ms": entry}}))
            program = inputs / "src" / rt / "scripts/agent-package.mjs"
            program.parent.mkdir()
            program.write_text('''
import assert from "node:assert/strict";
import fs from "node:fs";
import {spawnSync} from "node:child_process";
console.log("INERT_HANDOFF");
const out = "/spool/mastra-agent";
assert.deepEqual(process.argv, ["/inputs/node", "/inputs/src/packages/mastra-runtime/scripts/agent-package.mjs",
  "build", "--target", "x86_64-unknown-linux-gnu", "--out", out, "--node", "/inputs/node"]);
fs.mkdirSync(out);
fs.copyFileSync("/tmp/fixture/package.json", `${out}/package.json`);
if (COPY_LOCK) fs.copyFileSync("/tmp/fixture/package-lock.json", `${out}/package-lock.json`);
const child = spawnSync("npm", ["ci", "--ignore-scripts", "--omit=dev", "--no-audit", "--no-fund",
  "--os=linux", "--cpu=x64", "--libc=glibc"], {cwd:out, stdio:"inherit"});
console.log(`NPM_EXIT=${child.status}`);
if (child.status !== 0) process.exit(child.status ?? 70);
fs.renameSync(`${out}/node_modules/ms/index.js`, `${out}/inert-witness`);
fs.rmSync(`${out}/node_modules`, {recursive:true});
fs.unlinkSync(`${out}/package.json`);
fs.unlinkSync(`${out}/package-lock.json`);
'''.replace("COPY_LOCK", "false" if fail_npm else "true") +
                ('fs.writeFileSync("/spool/probe-ms.js", "changed");' if alter_witness_after_gate else ""))

        # Capture both the worker exit code and its marker even when the controller
        # subsequently rejects the independent host witness or publication fails.
        real_run = subprocess.run

        def observed(cmd, **kwargs):
            if "run" not in cmd:
                return real_run(cmd, **kwargs)
            kwargs.pop("check")
            result = real_run(cmd, capture_output=True, text=True, **kwargs)
            self.transcript = result.stdout + result.stderr
            result.check_returncode()
            return result

        argv = [str(ENTRY), "build", "--target", m.TARGET, "--output", str(self.out),
                "--retained-index", "unused-by-harness", "--node-dir", os.environ["NODE_DIR"],
                "--npm-dir", os.environ["NPM_DIR"], "--cache-dir", os.environ["CACHE_DIR"]]
        with (patch.object(m, "snapshot", fixture), patch.object(sys, "argv", argv),
              patch.object(m, "expected_files", return_value={"inert-witness": None}),
              patch.object(subprocess, "run", observed)):
            m.main()

    def test_fixed_build_handoff_and_npm_in_output(self):
        self.build()
        self.assertIn("NPM_EXIT=0", self.transcript)
        data = (self.out / "mastra-agent/inert-witness").read_bytes()
        receipt = json.loads((self.out / "private-readback.json").read_bytes())
        self.assertEqual(receipt["inert-witness"]["sha256"], hashlib.sha256(data).hexdigest())

    def test_npm_failure_propagates_without_publication(self):
        with self.assertRaises(subprocess.CalledProcessError) as err:
            self.build(fail_npm=True)
        self.assertGreater(err.exception.returncode, 0)
        self.assertIn(f"NPM_EXIT={err.exception.returncode}", self.transcript)
        self.assertFalse(self.out.exists())

    def test_host_rechecks_witness_after_handoff(self):
        with self.assertRaisesRegex(ValueError, "digest mismatch"):
            self.build(alter_witness_after_gate=True)
        self.assertIn("NPM_EXIT=0", self.transcript)
        self.assertFalse(self.out.exists())

    def test_bad_or_missing_witness_never_dispatches(self):
        for kind in ["wrong", "missing"]:
            with self.subTest(kind=kind):
                with self.assertRaises((ValueError, subprocess.CalledProcessError)):
                    self.build(kind)
                self.assertNotIn("INERT_HANDOFF", self.transcript)
                self.assertFalse(self.out.exists())

    def test_receipt_write_failure_is_private(self):
        write = Path.write_text

        def fault(path, text, **kwargs):
            if path.name == "private-readback.json":
                write(path, text[:2], **kwargs)
                raise OSError("receipt write fault")
            return write(path, text, **kwargs)

        with patch.object(Path, "write_text", fault), self.assertRaisesRegex(OSError, "receipt write fault"):
            self.build()
        self.assertFalse(self.out.exists())

    def test_silent_receipt_truncation_is_private(self):
        write = Path.write_text

        def truncate(path, text, **kwargs):
            return write(path, text[:1] if path.name == "private-readback.json" else text, **kwargs)

        with patch.object(Path, "write_text", truncate), self.assertRaisesRegex(ValueError, "incomplete"):
            self.build()
        self.assertFalse(self.out.exists())

    def test_unsupported_atomic_rename_has_no_fallback(self):
        with (patch.object(self.module.ctypes, "CDLL", return_value=object()),
              self.assertRaisesRegex(OSError, "no-replace rename unavailable")):
            self.build()
        self.assertFalse(self.out.exists())

    def test_late_empty_destination_wins(self):
        write = Path.write_text
        inode = []

        def race(path, text, **kwargs):
            size = write(path, text, **kwargs)
            if path.name == "private-readback.json":
                self.out.mkdir()
                inode.append(self.out.stat().st_ino)
            return size

        with patch.object(Path, "write_text", race), self.assertRaises(FileExistsError):
            self.build()
        self.assertEqual(inode, [self.out.stat().st_ino])
        self.assertEqual(list(self.out.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
