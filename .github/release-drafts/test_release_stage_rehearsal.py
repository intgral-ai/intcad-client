"""Offline contract for Linux-only rehearsal staging and its lifetime threshold."""

from datetime import datetime, timedelta, timezone
import json
from pathlib import Path
from zipfile import ZipFile

from test_release_stage import (
    EXPIRES, NOW, PACKAGE_LANES, ReleaseStageFixture, zip_archive,
)
import release_rehearsal as rehearsal
import release_stage


class RehearsalStageFixture(ReleaseStageFixture):
    def setUp(self):
        super().setUp()
        self.event = self.directory / "event.json"
        self.event.write_text(json.dumps({"inputs": {"lane": "linux"}}),
                              encoding="utf-8")
        self.env["GITHUB_WORKFLOW_REF"] = rehearsal.REHEARSAL_CALLER_REF
        self.env["GITHUB_EVENT_PATH"] = str(self.event)
        for artifact_id, record in list(self.artifacts.items()):
            if record["name"] in ("intcad-private-msi", "intcad-private-dmg"):
                del self.artifacts[artifact_id]
                self.artifact_archives.pop(artifact_id, None)
                self.artifact_names.pop(artifact_id, None)
                continue
            self.replace_artifact(
                artifact_id, self.artifact_archives[artifact_id],
                name=rehearsal.artifact_name(record["name"], "rehearsal"))
        self.rebuild_routes()


class RehearsalStageTests(RehearsalStageFixture):
    def test_rehearsal_stages_only_the_linux_subset_without_a_release_manifest(self):
        env, runner, output = self.fresh_environment()
        # Windows/DMG environment outputs are absent in the linux lane.
        for prefix, key, format_name, artifact_name in PACKAGE_LANES:
            if not prefix.startswith("LINUX_"):
                for suffix in ("VERIFIED", "ARTIFACT_ID", "ARCHIVE_SHA256",
                               "BINDING_SHA256", "PACKAGE_SHA256",
                               "PACKAGE_BYTES"):
                    env.pop(f"{prefix}_{suffix}", None)
        values = release_stage.stage_from_environment(
            env, reader=self.new_reader(), now=NOW)
        publish = Path(values["publish"])
        names = {path.name for path in publish.iterdir()}
        expected = {
            self.package_name(fmt) for fmt in
            ("tar.gz", "deb", "rpm", "appimage", "arch", "flatpak")
        } | {
            "intcad-linux-x86_64.AppImage",
            "intcad-linux-x86_64.deb",
            "intcad-linux-x86_64.rpm",
            "intcad-linux-x86_64.flatpak",
            self.zsync_name,
            self.git_name,
        }
        self.assertEqual(names, expected | {
            "manifest.json", "SHA256SUMS", "SHA256SUMS.txt",
            "release-notes-0.1.4.md"})
        self.assertNotIn("intcad-windows-x64.msi", names)
        manifest_raw = (publish / "manifest.json").read_bytes()
        manifest = json.loads(manifest_raw)
        self.assertEqual(
            manifest["kind"], release_stage.REHEARSAL_MANIFEST_KIND)
        self.assertEqual(len(manifest["files"]), 12)
        self.assertEqual({row["name"] for row in manifest["files"]}, expected)
        roles = [row["role"] for row in manifest["files"]]
        self.assertEqual(roles.count("package"), 6)
        self.assertEqual(roles.count("alias"), 4)
        self.assertEqual(roles.count("zsync"), 1)
        self.assertEqual(roles.count("source"), 1)
        # The rehearsal manifest is not a release manifest and is refused by
        # the release manifest validator before it could ever be published.
        with self.assertRaises(release_stage.Refused):
            release_stage._validate_manifest(
                manifest, {
                    "run_id": 47414539506, "attempt": 1,
                    "workflow_sha": self.workflow_sha,
                },
                {
                    "binding": self.binding,
                    "version": "0.1.4",
                    "source_revision": self.source_revision,
                    "source_tree": self.source_tree,
                    "lock_sha256": self.lock_sha,
                    "epoch": 1700000000,
                },
                set(names))
        sums = (publish / "SHA256SUMS.txt").read_text(encoding="ascii")
        self.assertEqual(len(sums.splitlines()), 12)
        self.assertEqual((publish / "SHA256SUMS").read_bytes(),
                         (publish / "SHA256SUMS.txt").read_bytes())

    def test_rehearsal_requires_the_linux_lane(self):
        for lane in ("msi", "dmg"):
            with self.subTest(lane=lane):
                self.event.write_text(
                    json.dumps({"inputs": {"lane": lane}}), encoding="utf-8")
                env, runner, output = self.fresh_environment()
                with self.assertRaises(release_stage.Refused):
                    release_stage.stage_from_environment(
                        env, reader=self.new_reader(), now=NOW)

    def test_rehearsal_lifetime_accepts_60h_remaining_and_release_refuses_it(self):
        record = self.artifacts[self.artifact_ids["tar.gz"]]
        expires = (NOW + timedelta(hours=60)).strftime("%Y-%m-%dT%H:%M:%SZ")
        self.artifacts[self.artifact_ids["tar.gz"]] = record | {
            "expires_at": expires}
        self.rebuild_routes()
        env, runner, output = self.fresh_environment()
        release_stage.stage_from_environment(
            env, reader=self.new_reader(), now=NOW)

        # The same 60-hour artifact is refused by the ordinary release path.
        self.env["GITHUB_WORKFLOW_REF"] = (
            "intgral-ai/intcad-client/.github/workflows/"
            "desktop-release.yml@refs/heads/main")
        env, runner, output = self.fresh_environment()
        with self.assertRaises(release_stage.Refused):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)


if __name__ == "__main__":
    import unittest
    unittest.main()
