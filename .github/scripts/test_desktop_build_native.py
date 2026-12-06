import hashlib
import importlib
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import desktop_build_policy as policy


WORKFLOW = Path(__file__).resolve().parents[1] / "workflows/desktop-build.yml"


def git(repo, *args):
    return subprocess.check_output(["git", "-C", str(repo), *args], text=True).strip()


def source_repository(temporary):
    repo = Path(temporary) / "source"
    repo.mkdir()
    git(repo, "init", "-q")
    git(repo, "config", "core.autocrlf", "false")
    git(repo, "config", "user.name", "Test")
    git(repo, "config", "user.email", "test@example.com")
    (repo / "desktop/src").mkdir(parents=True)
    lock = repo / "desktop/Cargo.lock"
    raw = b"version = 4\n"
    lock.write_bytes(raw)
    (repo / "desktop/src/lib.rs").write_bytes(b"pub fn value() -> u8 { 1 }\n")
    # Keep the pinned lock byte-exact while letting autocrlf convert the other
    # tracked text file in the clone used by the byte-change test.
    (repo / ".gitattributes").write_text("desktop/Cargo.lock -text\n")
    (repo / ".gitignore").write_text("*.tmp\n")
    git(repo, "add", ".")
    git(repo, "commit", "-qm", "fixture")
    return repo, raw


def pinned_source(repo):
    return patch.multiple(policy, SOURCE_COMMIT=git(repo, "rev-parse", "HEAD"),
                          SOURCE_TREE=git(repo, "rev-parse", "HEAD^{tree}"),
                          LOCK_SHA256=policy.sha256(repo / "desktop/Cargo.lock"))


class DesktopBuildWorkflowTest(unittest.TestCase):
    def test_three_siblings_follow_the_one_protected_admission(self):
        top, jobs = WORKFLOW.read_text().split("\njobs:\n", 1)
        parts = re.split(r"^  ([a-z-]+):\n", jobs, flags=re.M)
        lanes = dict(zip(parts[1::2], parts[2::2]))
        self.assertEqual(set(lanes), {"admit", "build", "windows", "macos"})
        self.assertIn("int1501-protected-desktop-build", top)
        self.assertIn("cancel-in-progress: false", top)
        self.assertIn("workflow_dispatch:\n\n", top)
        self.assertIn("contents: read", top)
        for guard in ("github.repository_id == '1472230509'", "github.ref_protected",
                      "github.actor_id == '61653609'", "github.run_attempt == '1'"):
            self.assertIn(guard, lanes["admit"])
        self.assertEqual(jobs.count("scripts/desktop_build_policy.py"), 1)
        self.assertEqual(jobs.count("GH_TOKEN:"), 1)
        self.assertIn("ref: ${{ github.workflow_sha }}", lanes["admit"])
        self.assertIn("source_commit: ${{ steps.admission.outputs.source_commit }}", lanes["admit"])
        for job, runner in (("build", "ubuntu-22.04"), ("windows", "windows-2025"), ("macos", "macos-15")):
            with self.subTest(job=job):
                self.assertIn("needs: admit\n", lanes[job])
                self.assertIn("github.run_attempt == '1'", lanes[job])
                self.assertIn(f"runs-on: {runner}", lanes[job])
                self.assertNotIn("concurrency:", lanes[job])

    def test_private_artifact_boundaries(self):
        text = WORKFLOW.read_text()
        self.assertEqual(text.count("scripts/desktop_build_run.py"), 1)
        for member in ("intcad", "intcad-cli", "inventory.json"):
            self.assertIn(f"/intcad-desktop-evidence/{member}\n", text)
        native = text.split("\n  windows:\n", 1)
        self.assertEqual(len(native), 2, "native release lane is missing")
        self.assertIn("GIT_CONFIG_KEY_0: core.autocrlf", native[1])
        self.assertIn("GIT_CONFIG_VALUE_0: 'false'", native[1])
        self.assertIn("ref: ${{ needs.admit.outputs.source_commit }}", native[1])
        self.assertIn("persist-credentials: false", native[1])
        self.assertIn("path: ${{ runner.temp }}/intcad-desktop-native/receipt.json", native[1])
        self.assertNotRegex(native[1], r"actions/cache|id-token:|\.msi|\.dmg|GITHUB_TOKEN")


class DesktopBuildNativeTest(unittest.TestCase):
    def setUp(self):
        try:
            self.native = importlib.import_module("desktop_build_native")
        except ModuleNotFoundError as error:
            if error.name != "desktop_build_native":
                raise
            self.fail("trusted native build controller is missing")

    def test_source_gate_rejects_crlf_even_if_git_status_is_clean(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo = Path(temporary) / "source"
            repo.mkdir()

            def git(*args):
                return subprocess.check_output(["git", "-C", repo, *args], text=True).strip()

            git("init", "-q")
            git("config", "core.autocrlf", "false")
            (repo / "desktop").mkdir()
            lock = repo / "desktop/Cargo.lock"
            raw = b"version = 4\n"
            lock.write_bytes(raw)
            git("add", ".")
            git("-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qm", "fixture")
            with patch.multiple(policy, SOURCE_COMMIT=git("rev-parse", "HEAD"),
                                SOURCE_TREE=git("rev-parse", "HEAD^{tree}"),
                                LOCK_SHA256=hashlib.sha256(raw).hexdigest()):
                self.native.verify_source(repo, policy.SOURCE_COMMIT)
                with self.assertRaisesRegex(policy.PolicyError, "admitted"):
                    self.native.verify_source(repo, "0" * 40)
                converted = Path(temporary) / "converted"
                git("clone", "-q", "-c", "core.autocrlf=true", repo, converted)
                repo = converted
                self.assertEqual(git("status", "--porcelain"), "")
                with self.assertRaisesRegex(policy.PolicyError, "lock digest"):
                    self.native.verify_source(converted, policy.SOURCE_COMMIT)

    def test_source_gate_rejects_non_lock_byte_change_that_status_ignores(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, _ = source_repository(temporary)
            converted = Path(temporary) / "converted"
            with pinned_source(repo):
                self.native.verify_source(repo, policy.SOURCE_COMMIT)
                git(repo, "clone", "-q", "-c", "core.autocrlf=true", str(repo), str(converted))
                self.assertEqual(git(converted, "status", "--porcelain", "--untracked-files=no"), "")
                policy.verify_checkout(converted)
                self.assertEqual(policy.sha256(converted / "desktop/Cargo.lock"), policy.LOCK_SHA256)
                self.assertNotEqual((converted / "desktop/src/lib.rs").read_bytes(),
                                    (repo / "desktop/src/lib.rs").read_bytes())
                with self.assertRaisesRegex(policy.PolicyError, "bytes differ"):
                    self.native.verify_source(converted, policy.SOURCE_COMMIT)

    def test_source_gate_accepts_genuine_clean_tree(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, _ = source_repository(temporary)
            with pinned_source(repo):
                self.native.verify_source(repo, policy.SOURCE_COMMIT)

    def test_source_gate_rejects_untracked_extra_even_when_ignored(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, _ = source_repository(temporary)
            with pinned_source(repo):
                for name in ("desktop/extra.bin", "desktop/generated.tmp"):
                    with self.subTest(name=name):
                        extra = repo / name
                        extra.write_bytes(b"extra")
                        with self.assertRaisesRegex(policy.PolicyError, "untracked"):
                            self.native.verify_source(repo, policy.SOURCE_COMMIT)
                        extra.unlink()

    def test_source_gate_rejects_output_after_clean_prebuild(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, _ = source_repository(temporary)
            with pinned_source(repo):
                self.native.verify_source(repo, policy.SOURCE_COMMIT)
                build = repo / "desktop/target/release/intcad"
                build.parent.mkdir(parents=True)
                build.write_bytes(b"build output")
                with self.assertRaisesRegex(policy.PolicyError, "untracked"):
                    self.native.verify_source(repo, policy.SOURCE_COMMIT)

    def test_source_gate_rejects_tracked_symlink(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, _ = source_repository(temporary)
            try:
                (repo / "desktop/link").symlink_to("Cargo.lock")
            except OSError:
                self.skipTest("symlinks are unavailable")
            git(repo, "add", ".")
            git(repo, "commit", "-qm", "symlink")
            with pinned_source(repo):
                with self.assertRaisesRegex(policy.PolicyError, "non-regular"):
                    self.native.verify_source(repo, policy.SOURCE_COMMIT)

    def test_child_environment_excludes_credentials_and_workflow_commands(self):
        with tempfile.TemporaryDirectory() as temporary, patch.dict(os.environ, {
            "GH_TOKEN": "private", "GITHUB_TOKEN": "private", "GITHUB_OUTPUT": "/output",
            "ACTIONS_RUNTIME_TOKEN": "private", "CARGO_TARGET_DIR": "/foreign",
            "RUSTC_WRAPPER": "/foreign", "GIT_CONFIG_COUNT": "1",
        }):
            env = self.native.child_environment(Path(temporary))
            self.assertTrue({"GH_TOKEN", "GITHUB_TOKEN", "GITHUB_OUTPUT", "GIT_CONFIG_COUNT",
                             "ACTIONS_RUNTIME_TOKEN", "CARGO_TARGET_DIR", "RUSTC_WRAPPER"}.isdisjoint(env))
            self.assertEqual(env["GIT_TERMINAL_PROMPT"], "0")
            self.assertEqual(Path(env["CARGO_HOME"]).parent, Path(temporary))

    def test_native_release_invocation_and_receipt_scope(self):
        for label, target, suffix in (("windows-2025", "x86_64-pc-windows-msvc", ".exe"),
                                      ("macos-15", "aarch64-apple-darwin", "")):
            with self.subTest(label=label):
                argv = self.native.release_command(Path("cargo"), target, Path("target"))
                self.assertEqual(argv[1:], [
                    "build", "--release", "--locked", "--target", target, "--target-dir", Path("target"),
                    "-p", "solidcraft", "-p", "solidcraft-cli", "--bin", "intcad", "--bin", "intcad-cli",
                ])
                binaries = self.native.release_binaries(Path("target"), target, suffix)
                self.assertEqual(binaries, tuple(Path("target", target, "release", name + suffix)
                                                for name in ("intcad", "intcad-cli")))
                receipt = self.native.receipt({"run_attempt": 1}, {"label": label}, target, {"cargo-release-build": 12})
                self.assertEqual(receipt["schema"], "intcad-desktop-native-smoke/1")
                self.assertEqual(receipt["scope"], "private-release-build-link-smoke")
                self.assertEqual(receipt["durations_ms"], {"cargo-release-build": 12})
                self.assertEqual(receipt["build"], {"profile": "release", "target": target, "rust": "1.99.1"})
                self.assertIn("platform-qualification", receipt["excluded"])
                self.assertIn("binary-publication", receipt["excluded"])


if __name__ == "__main__":
    unittest.main()
