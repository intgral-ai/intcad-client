"""Controller lifecycle tests; no product build or provider calls."""
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import desktop_build_cache as desktop_cache
import desktop_build_run as build
from test_desktop_build_native import release_values

DIRECT = {"GITHUB_WORKFLOW_REF": desktop_cache.WORKFLOW_REF, "GITHUB_EVENT_NAME": "workflow_dispatch"}
RELEASE = {"GITHUB_WORKFLOW_REF": "intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main",
           "GITHUB_EVENT_NAME": "workflow_dispatch"}
RECEIPT = '{"platform":"linux-x64"}'


class ScratchLifecycleTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.addCleanup(self.remove_fixture_scratch)
        self.scratch = None
        self.fingerprint = None
        self.out = self.root / "intcad-desktop-evidence"
        self.marker = self.root / "controller-file"
        self.marker.write_text("leave alone")
        self.output = self.root / "output"
        self.run_facts = {"run_id": 42, "run_attempt": 1, "workflow_sha": "b" * 40}
        self.failure = subprocess.CalledProcessError(37, ["test-build"])

    def remove_fixture_scratch(self):
        if self.scratch is not None:
            shutil.rmtree(self.scratch, ignore_errors=True)

    def create_fingerprint(self, scratch):
        fingerprint = scratch / "target/release/.fingerprint/test-producer"
        fingerprint.mkdir(parents=True)
        (fingerprint / "invoked.timestamp").write_text("producer fixture")
        return fingerprint

    def run_controller(self, *, fail=False, environ=None, receipt=None):
        def produce(sandbox, candidate, toolchain, scratch, out, *, cache_receipt, release_env):
            self.assertEqual(cache_receipt, receipt or None)
            self.assertEqual(release_env, release_values())
            self.scratch = scratch
            self.fingerprint = self.create_fingerprint(scratch)
            (scratch / "producer-link").symlink_to(self.marker)
            if fail:
                raise self.failure
            out.mkdir()
            for name in ("intcad", "intcad-cli"):
                (out / name).write_bytes(b"test binary")
            return build.policy.ENGINE_SOURCE, "test-metadata", {}, []

        with patch.dict(os.environ, {
            "GITHUB_WORKSPACE": str(self.root), "RUNNER_TEMP": str(self.root),
            "GITHUB_OUTPUT": str(self.output),
        } | (environ or {})), \
                patch.object(build.policy, "run_facts", return_value=self.run_facts), \
                patch.object(build.policy, "verify_checkout"), \
                patch.object(build.policy, "release_env", return_value=release_values()) as release, \
                patch.object(build, "runner_facts", return_value={"environment": "github-hosted"}), \
                patch.object(build, "install_native_dependencies", return_value={}) as native_dependencies, \
                patch.object(build, "install_toolchain", return_value=({}, self.root, {})), \
                patch.object(build, "verify_platform", return_value={}), \
                patch.object(build, "build_and_test", side_effect=produce) as produced:
            self.produced, self.native_dependencies = produced, native_dependencies
            build.main(receipt)
        release.assert_called_once_with(self.root / "candidate")

    def assert_scratch_untouched(self):
        self.assertEqual(self.scratch.parent, Path("/tmp"))
        self.assertTrue(self.scratch.is_dir(), "scratch must remain for hosted VM teardown")
        self.assertEqual(self.scratch.stat().st_mode & 0o777, 0o711)
        self.assertEqual((self.fingerprint / "invoked.timestamp").read_text(), "producer fixture")
        self.assertTrue((self.scratch / "producer-link").is_symlink())
        self.assertEqual(self.marker.read_text(), "leave alone")

    def test_success_leaves_cross_uid_scratch_for_vm_and_writes_inventory(self):
        self.run_controller()
        inventory_raw = (self.out / "inventory.json").read_bytes()
        inventory = json.loads(inventory_raw)
        self.assertEqual(inventory["run"], self.run_facts)
        self.assertEqual(inventory["build"]["release"], build.policy.release_evidence(release_values()))
        self.assertEqual({p.name for p in self.out.iterdir()}, {"intcad", "intcad-cli", "inventory.json"})
        self.assertEqual(dict(
            line.split("=", 1) for line in self.output.read_text().splitlines()
        ), {
            "inventory_sha256": "sha256:" + hashlib.sha256(inventory_raw).hexdigest(),
            "inventory_bytes": str(len(inventory_raw)),
            "intcad_sha256": "sha256:" + hashlib.sha256(b"test binary").hexdigest(),
            "intcad_bytes": "11",
            "intcad_cli_sha256": "sha256:" + hashlib.sha256(b"test binary").hexdigest(),
            "intcad_cli_bytes": "11",
            "source_revision": build.policy.SOURCE_COMMIT,
            "source_tree": build.policy.SOURCE_TREE,
            "lock_sha256": "sha256:" + build.policy.LOCK_SHA256,
            "engine_revision": build.policy.ENGINE_REV,
            "run_id": "42",
            "run_attempt": "1",
            "workflow_sha": "b" * 40,
        })
        self.assert_scratch_untouched()

    def inventory(self):
        return json.loads((self.out / "inventory.json").read_bytes())

    def test_a_release_build_records_that_it_used_no_compiler_cache(self):
        for environ in ({}, RELEASE, DIRECT):
            with self.subTest(environ=environ):
                self.remove_fixture_scratch()
                self.setUp()
                self.run_controller(environ=environ)
                self.assertEqual(self.inventory()["build"]["cache"], "none")

    def test_a_direct_build_records_the_cache_it_was_offered(self):
        self.run_controller(environ=DIRECT, receipt=RECEIPT)
        self.assertEqual(self.inventory()["build"]["cache"], "sccache")

    def test_a_release_run_refuses_a_cache_before_any_build_step(self):
        for label, environ, receipt in (
            ("receipt", RELEASE, RECEIPT),
            ("wrapper variable", RELEASE | {"RUSTC_WRAPPER": "/tmp/sccache"}, None),
            ("cache variable", RELEASE | {"SCCACHE_DIR": "/tmp/cache"}, None),
            ("unregistered root", {}, RECEIPT),
        ):
            with self.subTest(case=label):
                self.remove_fixture_scratch()
                self.setUp()
                with self.assertRaises(desktop_cache.ColdBuildRequired):
                    self.run_controller(environ=environ, receipt=receipt)
                self.native_dependencies.assert_not_called()
                self.produced.assert_not_called()
                self.assertFalse(self.out.exists())

    def test_failure_leaves_scratch_and_propagates_the_original_build_error(self):
        with self.assertRaises(subprocess.CalledProcessError) as caught:
            self.run_controller(fail=True)
        self.assertIs(caught.exception, self.failure)
        self.assertFalse(self.out.exists())
        self.assert_scratch_untouched()


if __name__ == "__main__":
    unittest.main()
