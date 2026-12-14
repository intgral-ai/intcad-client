#!/usr/bin/env python3
"""Checks that packaging/mastra/stage-agent.sh never removes the folder it stages.

The script deletes its destination before copying. A destination that is the built folder,
holds it, or lies inside it must be refused before anything is removed. A stand-in `node`
makes the folder check pass, so only the overlap guard decides; the real check is covered
where an agent folder is built.
"""
from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
STAGE = ROOT / "desktop/packaging/mastra/stage-agent.sh"


class StageAgentOverlap(unittest.TestCase):
    def setUp(self) -> None:
        self.work = Path(tempfile.mkdtemp(prefix="stage-agent-test-"))
        self.addCleanup(shutil.rmtree, self.work, ignore_errors=True)
        bin_dir = self.work / "bin"
        bin_dir.mkdir()
        node = bin_dir / "node"
        node.write_text("#!/bin/sh\nexit 0\n")
        node.chmod(0o755)
        self.env = {**os.environ, "PATH": f"{bin_dir}{os.pathsep}{os.environ.get('PATH', '')}"}

    def built(self, relative: str) -> Path:
        folder = self.work / relative
        folder.mkdir(parents=True)
        (folder / "marker").write_text("keep")
        return folder

    def stage(self, source: Path, dest: Path | str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["bash", str(STAGE), "--target", "x86_64-unknown-linux-gnu", "--from", str(source), "--dest", str(dest)],
            env=self.env, capture_output=True, text=True, check=False,
        )

    def assert_refused(self, source: Path, dest: Path | str) -> None:
        result = self.stage(source, dest)
        self.assertNotEqual(0, result.returncode)
        self.assertIn("overlaps the built folder", result.stderr)
        self.assertTrue((source / "marker").is_file(), "the built folder was removed")

    def test_the_built_folder_itself_is_refused(self) -> None:
        source = self.built("a/built")
        self.assert_refused(source, source)

    def test_a_folder_holding_the_built_folder_is_refused(self) -> None:
        source = self.built("b/x/built")
        self.assert_refused(source, self.work / "b")

    def test_a_folder_inside_the_built_folder_is_refused(self) -> None:
        source = self.built("c/built")
        self.assert_refused(source, source / "sub")

    def test_a_holding_folder_reached_through_a_link_is_refused(self) -> None:
        source = self.built("d/real/built")
        (self.work / "d/alias").symlink_to(self.work / "d/real")
        # A string, not a Path: pathlib would drop the trailing "/." and name the link itself.
        self.assert_refused(source, f"{self.work / 'd/alias'}/.")

    def test_a_link_to_the_built_folder_is_replaced_and_the_folder_kept(self) -> None:
        source = self.built("e/built")
        link = self.work / "e/link"
        link.symlink_to(source)
        result = self.stage(source, link)
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertFalse(link.is_symlink())
        self.assertTrue((link / "marker").is_file())
        self.assertTrue((source / "marker").is_file())

    def test_a_separate_destination_gets_a_copy(self) -> None:
        source = self.built("f/built")
        dest = self.work / "f/stage/usr/lib/intcad/mastra-agent"
        result = self.stage(source, dest)
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertTrue((dest / "marker").is_file())
        self.assertTrue((source / "marker").is_file())


if __name__ == "__main__":
    unittest.main()
