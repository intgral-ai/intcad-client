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
        real_node = shutil.which("node")
        if real_node is None:
            self.skipTest("node is needed: the script resolves paths with it")
        # Pass the folder check, which these stand-in folders would fail; run everything else.
        node = bin_dir / "node"
        node.write_text(
            "#!/bin/sh\n"
            'case "$1" in *agent-package.mjs) exit 0 ;; esac\n'
            f'exec "{real_node}" "$@"\n'
        )
        node.chmod(0o755)
        self.env = {**os.environ, "PATH": f"{bin_dir}{os.pathsep}{os.environ.get('PATH', '')}"}

    def built(self, relative: str) -> Path:
        folder = self.work / relative
        folder.mkdir(parents=True)
        (folder / "marker").write_text("keep")
        return folder

    def stage(self, source: Path | str, dest: Path | str, *, cwd: Path | None = None,
              env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["bash", str(STAGE), "--target", "x86_64-unknown-linux-gnu", "--from", str(source), "--dest", str(dest)],
            env=env or self.env, cwd=cwd, capture_output=True, text=True, check=False,
        )

    def assert_refused(self, source: Path | str, dest: Path | str, *, kept: Path | None = None,
                       cwd: Path | None = None, env: dict[str, str] | None = None) -> None:
        kept = kept or Path(source)
        before = sorted(str(p.relative_to(kept)) for p in kept.rglob("*"))
        result = self.stage(source, dest, cwd=cwd, env=env)
        self.assertNotEqual(0, result.returncode)
        self.assertIn("overlaps the built folder", result.stderr)
        self.assertTrue((kept / "marker").is_file(), "the built folder was removed")
        after = sorted(str(p.relative_to(kept)) for p in kept.rglob("*"))
        self.assertEqual(before, after, "a refused request changed the built folder")

    def test_a_relative_source_under_cdpath_is_refused(self) -> None:
        self.built("g/built")
        env = {**self.env, "CDPATH": "."}
        self.assert_refused("built", "built", kept=self.work / "g/built", cwd=self.work / "g", env=env)

    def test_a_source_named_through_a_link_and_dotdot_is_refused(self) -> None:
        source = self.built("h/real/built")
        (self.work / "h/real/inner").mkdir()
        (self.work / "h/link").symlink_to(self.work / "h/real/inner")
        (self.work / "h/built").mkdir()  # the folder a logical reading of link/../built would name
        # Physically link/.. is h/real, so the source is h/real/built; logically it is h/built.
        self.assert_refused(f"{self.work / 'h/link'}/../built", self.work / "h/real", kept=source)

    def test_a_destination_holding_a_source_link_is_refused(self) -> None:
        target = self.built("i/elsewhere/built")
        (self.work / "i/stage").mkdir()
        (self.work / "i/stage/source").symlink_to(target)
        self.assert_refused(self.work / "i/stage/source", self.work / "i/stage", kept=target)
        self.assertTrue((self.work / "i/stage/source").is_symlink(), "the source link was removed")

    def test_a_refused_nested_destination_creates_nothing_in_the_built_folder(self) -> None:
        source = self.built("j/built")
        self.assert_refused(source, source / "a/b/c")
        self.assertFalse((source / "a").exists())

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
