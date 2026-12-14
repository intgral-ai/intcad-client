#!/usr/bin/env python3
"""Offline checks for desktop/tools/third_party_licences.py.

The fixture is a tiny fake `cargo metadata` graph and matching crate
directories. Nothing here invokes Cargo or reads the network.
"""
from __future__ import annotations

import importlib.util
import json
import re
import shutil
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE_FIXTURE = ROOT / "tests/fixtures/third_party_licences"
MODULE_PATH = ROOT / "desktop/tools/third_party_licences.py"
MODULE_PATH = ROOT / "desktop/tools/third_party_licences.py"
RULE = "=" * 80
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
EXCEPTION = {("excepted", "0.1.0", REGISTRY): "fixture package ships no licence file"}


def load_module():
    spec = importlib.util.spec_from_file_location("third_party_licences", MODULE_PATH)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


licences = load_module()


def build_fixture(with_git: bool = True):
    """Copy the fixture tree so the test can create the untrackable .git marker."""
    directory = tempfile.TemporaryDirectory(prefix="intcad-licences-")
    fixture = Path(directory.name) / "third_party_licences"
    shutil.copytree(SOURCE_FIXTURE, fixture)
    if with_git:
        (fixture / "checkout/nested/.git").write_text("gitdir: fixture\n", encoding="utf-8")
    return directory, fixture


_FIXTURE_DIRECTORY, FIXTURE = build_fixture()


def fixture_metadata(root: Path | None = None) -> dict:
    root = FIXTURE if root is None else root
    return json.loads((root / "metadata.json").read_text(encoding="utf-8").replace("{root}", str(root)))


def sections(text: str) -> list[tuple[str, str]]:
    """Split the rendered file into (header, body) sections."""
    lines = text.split("\n")
    result = []
    index = 0
    while index < len(lines):
        if lines[index] != RULE:
            index += 1
            continue
        index += 1
        header = []
        while index < len(lines) and lines[index] != RULE:
            header.append(lines[index])
            index += 1
        index += 1
        body = []
        while index < len(lines) and lines[index] != RULE:
            body.append(lines[index])
            index += 1
        result.append((" ".join(header), "\n".join(body).strip("\n")))
    return result


class GraphTests(unittest.TestCase):
    def test_normal_and_build_dependencies_are_walked_but_dev_dependencies_are_not(self) -> None:
        crates = licences.reachable(fixture_metadata())
        self.assertEqual(
            [
                "alpha",
                "beta",
                "build-tool",
                "delta",
                "epaint_default_fonts",
                "excepted",
                "gamma",
                "gitdep",
                "nested-git",
            ],
            [crate["name"] for crate in crates],
        )

    def test_workspace_members_are_not_listed(self) -> None:
        names = {crate["name"] for crate in licences.reachable(fixture_metadata())}
        self.assertNotIn("solidcraft", names)
        self.assertNotIn("solidcraft-cli", names)
        self.assertNotIn("solidcraft-local", names)


class RenderingTests(unittest.TestCase):
    def render(self) -> str:
        return licences.render(licences.reachable(fixture_metadata()), EXCEPTION)

    def test_spdx_expressions_are_displayed_verbatim(self) -> None:
        text = self.render()
        self.assertIn("alpha 0.1.0  (MIT OR Apache-2.0)", text)
        self.assertIn("beta 0.1.0  (Apache-2.0 OR MIT)", text)
        self.assertIn("delta 0.1.0  (MIT/Apache-2.0)", text)
        self.assertIn("gamma 0.2.0  (see its licence file)", text)

    def test_identical_texts_share_one_section(self) -> None:
        shared = [section for section in sections(self.render()) if section[1] == "Alpha and beta share this fixture MIT text."]
        self.assertEqual(1, len(shared))
        self.assertEqual(["alpha 0.1.0", "beta 0.1.0"], shared[0][0].split(", "))

    def test_licence_file_notice_and_crlf_are_handled(self) -> None:
        rendered = self.render()
        bodies = {body for _, body in sections(rendered)}
        self.assertIn("Gamma fixture copying text.", bodies)
        self.assertIn("Alpha fixture notice.", bodies)
        self.assertIn("Delta fixture text, offered as MIT/Apache-2.0.", bodies)
        self.assertNotIn("\r", rendered)
        self.assertTrue(rendered.endswith("\n"))

    def test_git_dependency_licence_text_is_read_from_its_crate_directory(self) -> None:
        git_sections = [section for section in sections(self.render()) if section[1] == "Git fixture licence text."]
        self.assertEqual(1, len(git_sections))
        self.assertEqual("gitdep 1.0.0", git_sections[0][0])

    def test_nested_git_crate_reads_licences_from_its_git_checkout_root(self) -> None:
        rendered = self.render()
        for text in (
            "Nested checkout MIT fixture text.",
            "Nested checkout Apache fixture text.",
            "Nested checkout notice fixture text.",
        ):
            matches = [section for section in sections(rendered) if section[1] == text]
            self.assertEqual(1, len(matches), text)
            self.assertEqual("nested-git 1.1.0", matches[0][0])
        self.assertNotIn("Nested workspace MIT fixture text.", rendered)

    def test_epaint_font_notices_are_read_from_the_crate(self) -> None:
        rendered = self.render()
        bodies = {body for _, body in sections(rendered)}
        for text in (
            "Hack fixture font licence.",
            "Font fixture OFL text.",
            "Font fixture UFL text.",
            "Emoji fixture MIT text.",
        ):
            self.assertIn(text, bodies)
        self.assertIn("epaint_default_fonts 0.36.2  ((MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0)", rendered)

    def test_reviewed_exception_is_listed_without_inventing_licence_text(self) -> None:
        text = self.render()
        self.assertIn("excepted 0.1.0  (MIT)", text)
        without = sections(text)[-1][1]
        self.assertIn("excepted 0.1.0: MIT (https://example.invalid/excepted)", without)

    def test_output_is_deterministic_and_stably_ordered(self) -> None:
        first = self.render()
        self.assertEqual(first, self.render())

        top_block = first.split(f"\n{RULE}", 1)[0]
        top = [line for line in top_block.split("\n") if re.match(r"^\S+ \S+  \(", line)]
        self.assertEqual(sorted(top, key=lambda line: line.split("  (")[0].split(" ")[:2]), top)

        headings = [header for header, _ in sections(first) if not header.startswith("Crates whose package")]
        self.assertEqual(sorted(headings), headings)


class CheckTests(unittest.TestCase):
    def test_check_compares_exact_utf8_bytes(self) -> None:
        text = "Third-party software in Intcad\n\nline\n"
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "THIRD-PARTY-LICENSES.txt"
            path.write_text(text, encoding="utf-8", newline="\n")
            self.assertTrue(licences.matches(path, text))
            path.write_bytes(text.replace("\n", "\r\n").encode("utf-8"))
            self.assertFalse(licences.matches(path, text))


class FailureTests(unittest.TestCase):
    def test_crate_without_a_licence_file_fails_unless_excepted(self) -> None:
        with self.assertRaises(licences.LicenceError) as caught:
            licences.render(licences.reachable(fixture_metadata()), {})
        message = str(caught.exception)
        self.assertIn("excepted 0.1.0", message)
        self.assertIn("EXCEPTIONS", message)

    def test_git_crate_without_a_git_checkout_boundary_fails(self) -> None:
        directory, root = build_fixture(with_git=False)
        with directory:
            with self.assertRaises(licences.LicenceError) as caught:
                licences.render(licences.reachable(fixture_metadata(root)), EXCEPTION)
        message = str(caught.exception)
        self.assertIn("nested-git 1.1.0", message)
        self.assertIn(".git", message)

    def test_exception_is_bound_to_the_locked_source(self) -> None:
        wrong_source = {("excepted", "0.1.0", "registry+https://wrong.invalid/index"): "reviewed"}
        with self.assertRaises(licences.LicenceError) as caught:
            licences.render(licences.reachable(fixture_metadata()), wrong_source)
        self.assertIn("excepted 0.1.0", str(caught.exception))

    def test_exception_without_a_reason_is_rejected(self) -> None:
        with self.assertRaises(licences.LicenceError) as caught:
            licences.render(licences.reachable(fixture_metadata()), {("excepted", "0.1.0", REGISTRY): "  "})
        self.assertIn("has no reason", str(caught.exception))

    def test_exception_does_not_hide_a_crate_with_no_entry(self) -> None:
        metadata = fixture_metadata()
        metadata["resolve"]["nodes"][1]["deps"].append(
            {"name": "unlisted", "pkg": "unlisted", "dep_kinds": [{"kind": None, "target": None}]}
        )
        metadata["packages"].append(
            {
                "id": "unlisted",
                "name": "unlisted",
                "version": "9.9.9",
                "license": "MIT",
                "license_file": None,
                "repository": None,
                "manifest_path": f"{FIXTURE}/crates/unlisted/Cargo.toml",
                "source": "registry+https://github.com/rust-lang/crates.io-index",
            }
        )
        with self.assertRaises(licences.LicenceError) as caught:
            licences.render(licences.reachable(metadata), EXCEPTION)
        self.assertIn("unlisted 9.9.9", str(caught.exception))


class InstalledPackageTests(unittest.TestCase):
    def test_companion_notice_files_ship_beside_the_generated_file(self) -> None:
        notices = ROOT / "desktop/assets/render/notices"
        for name in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE"):
            path = notices / name
            self.assertTrue(path.is_file(), path)
            self.assertGreater(path.stat().st_size, 0, path)


if __name__ == "__main__":
    unittest.main()
