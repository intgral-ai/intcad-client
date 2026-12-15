#!/usr/bin/env python3
"""Offline checks for desktop/tools/agent_licences.py.

Each test builds two tiny agent folders and an exceptions table in a temporary
directory. Nothing here runs Node, reads a real agent build or the network.
The last class checks the committed table against the texts stored beside it.
"""
from __future__ import annotations

import hashlib
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MODULE_PATH = ROOT / "desktop/tools/agent_licences.py"
TABLE = ROOT / "desktop/packaging/mastra/agent-licence-exceptions.json"
RULE = "=" * 80
MIT = "MIT License\n\nCopyright (c) Fixture\n\nPermission is hereby granted."
UPSTREAM = "MIT License\n\nCopyright (c) Upstream Fixture\n"
README_LICENCE = "(The MIT License)\n\nCopyright (c) Readme Fixture\n"


def load_module():
    spec = importlib.util.spec_from_file_location("agent_licences", MODULE_PATH)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


licences = load_module()


def package(modules: Path, path: str, name: str, version: str, licence, files: dict[str, bytes | str] | None = None) -> Path:
    folder = modules / path
    folder.mkdir(parents=True)
    manifest: dict = {"name": name, "version": version}
    if licence is not None:
        manifest["license"] = licence
    (folder / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
    for file_name, content in (files or {}).items():
        data = content if isinstance(content, bytes) else content.encode("utf-8")
        (folder / file_name).write_bytes(data)
    return folder


def agent(root: Path, target: str, native: str) -> Path:
    """An agent folder: shared packages plus one native package named for the target."""
    directory = root / target
    modules = directory / "node_modules"
    modules.mkdir(parents=True)
    (directory / "agent.json").write_text(json.dumps({"target": target, "node": "22.0.0"}), encoding="utf-8")
    (directory / "agent").mkdir()
    (directory / "agent/session.mjs").write_text("// adapted\n", encoding="utf-8")
    package(modules, "alpha", "alpha", "1.0.0", "MIT", {"LICENSE": MIT + "\n"})
    package(modules, "@scope/beta", "@scope/beta", "2.0.0", "MIT", {"license.md": MIT.replace("\n", "\r\n") + "\r\n\r\n"})
    package(modules, "gamma", "gamma", "3.0.0", "Apache-2.0", {"LICENSE": "Apache fixture text", "NOTICE.txt": "Gamma notice"})
    # A nested second copy of alpha, and a nested package of another version.
    package(modules, "gamma/node_modules/alpha", "alpha", "1.0.0", "MIT", {"LICENSE": MIT})
    package(modules, "gamma/node_modules/delta", "delta", "0.9.0", [{"type": "MIT"}, {"type": "ISC"}], {"COPYING": "Delta copying"})
    package(modules, "bare", "bare", "1.2.3", "MIT", {"README.md": "bare\n"})
    package(modules, "inline", "inline", "4.0.0", "MIT", {"README.md": "# inline\n\nLicense\n-------\n\n" + README_LICENCE + "\n[link]: x\n"})
    package(
        modules,
        "noticed",
        "noticed",
        "6.0.0",
        "MIT",
        {"LICENSE.txt": MIT, "thirdpartynotices.txt": "Third party fixture\r\n", "CopyrightNotice.txt": "Copyright fixture"},
    )
    package(modules, "unknown-holder", "unknown-holder", "0.1.0", "ISC", {"index.js": ""})
    package(modules, f"@native/{native}", f"@native/{native}", "5.0.0", "MIT", {"index.node": b"\x00\xff"})
    # Not packages: a dot folder, a plain file and a folder without package.json.
    (modules / ".bin").mkdir()
    (modules / ".package-lock.json").write_text("{}", encoding="utf-8")
    (modules / "not-a-package").mkdir()
    return directory


def table(root: Path, natives: tuple[str, ...] = ("linux", "win")) -> Path:
    base = root / "table"
    (base / "texts").mkdir(parents=True)
    (base / "texts/upstream.txt").write_text(UPSTREAM, encoding="utf-8")
    (base / "texts/readme.txt").write_text(README_LICENCE, encoding="utf-8")

    def digest(name: str) -> str:
        return hashlib.sha256((base / name).read_bytes()).hexdigest()

    upstream = {
        "file": "texts/upstream.txt",
        "sha256": digest("texts/upstream.txt"),
        "url": "https://example.invalid/upstream/0123abc/LICENSE",
        "commit": "0123abc",
        "ref": "tag v1",
        "path": "LICENSE",
    }
    entries = [
        {"name": "bare", "version": "1.2.3", "declared": "MIT", "status": "resolved", "texts": [upstream]},
        {
            "name": "inline",
            "version": "4.0.0",
            "declared": "MIT",
            "status": "resolved",
            "texts": [
                {
                    "file": "texts/readme.txt",
                    "sha256": digest("texts/readme.txt"),
                    "url": "https://example.invalid/inline-4.0.0.tgz",
                    "archive_sha256": "ab" * 32,
                    "path": "package/README.md",
                    "lines": "5-7",
                    "contained_in": "README.md",
                }
            ],
        },
        {"name": "unknown-holder", "version": "0.1.0", "declared": "ISC", "status": "open", "checked": ["the package", "the repository"]},
    ]
    for native in natives:
        entries.append({"name": f"@native/{native}", "version": "5.0.0", "declared": "MIT", "status": "resolved", "texts": [upstream]})
    path = base / "exceptions.json"
    path.write_text(json.dumps({"exceptions": entries}), encoding="utf-8")
    return path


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
        result.append(("\n".join(header), "\n".join(body).strip("\n")))
    return result


class Fixture(unittest.TestCase):
    def setUp(self) -> None:
        self._directory = tempfile.TemporaryDirectory(prefix="intcad-agent-licences-")
        self.addCleanup(self._directory.cleanup)
        self.root = Path(self._directory.name)
        self.linux = agent(self.root, "linux", "linux")
        self.win = agent(self.root, "win", "win")
        self.table = table(self.root)

    def agents(self, *directories: Path) -> list[dict]:
        return [licences.read_agent(directory) for directory in directories]

    def render(self, *directories: Path, **arguments) -> str:
        return licences.render(self.agents(*directories), licences.load_exceptions(self.table), **arguments)

    def rewrite(self, change) -> None:
        document = json.loads(self.table.read_text(encoding="utf-8"))
        change(document["exceptions"])
        self.table.write_text(json.dumps(document), encoding="utf-8")


class ScanTests(Fixture):
    def test_scoped_and_nested_packages_are_found_and_other_entries_are_not(self) -> None:
        packages = licences.read_agent(self.linux)["packages"]
        self.assertEqual(
            [package["path"] for package in packages],
            [
                "@native/linux",
                "@scope/beta",
                "alpha",
                "bare",
                "gamma",
                "gamma/node_modules/alpha",
                "gamma/node_modules/delta",
                "inline",
                "noticed",
                "unknown-holder",
            ],
        )

    def test_declared_licence_reads_the_old_array_and_object_forms(self) -> None:
        self.assertEqual(licences.declared_licence({"license": " MIT "}), "MIT")
        self.assertEqual(licences.declared_licence({"licenses": [{"type": "MIT"}, {"type": "ISC"}]}), "MIT OR ISC")
        self.assertEqual(licences.declared_licence({"license": {"type": "BSD-3-Clause"}}), "BSD-3-Clause")
        self.assertEqual(licences.declared_licence({}), "")

    def test_licence_files_are_matched_by_name_any_case_and_normalised(self) -> None:
        by_path = {package["path"]: package for package in licences.read_agent(self.linux)["packages"]}
        self.assertEqual(by_path["@scope/beta"]["files"], [MIT])
        self.assertEqual(by_path["gamma"]["files"], ["Apache fixture text"])
        self.assertEqual(by_path["gamma/node_modules/delta"]["files"], ["Delta copying"])
        self.assertEqual(by_path["bare"]["files"], [])

    def test_notice_files_are_kept_apart_from_licence_files(self) -> None:
        by_path = {package["path"]: package for package in licences.read_agent(self.linux)["packages"]}
        self.assertEqual(by_path["gamma"]["notices"], [("NOTICE.txt", "Gamma notice")])
        self.assertEqual(by_path["noticed"]["files"], [MIT])
        self.assertEqual(
            by_path["noticed"]["notices"],
            [("CopyrightNotice.txt", "Copyright fixture"), ("thirdpartynotices.txt", "Third party fixture")],
        )
        self.assertEqual(by_path["alpha"]["notices"], [])

    def test_notice_names_are_recognised_and_other_root_files_are_not(self) -> None:
        for name in ("NOTICE", "notice.md", "NOTICES.txt", "thirdpartynotices.txt", "ThirdPartyNotices", "THIRD-PARTY-NOTICES.md", "CopyrightNotice.txt", "COPYRIGHT"):
            self.assertTrue(licences.NOTICE_FILE.search(name), name)
            self.assertFalse(licences.LICENCE_FILE.match(name), name)
        for name in ("LICENSE", "licence.md", "LICENSE-MIT", "COPYING", "UNLICENSE"):
            self.assertTrue(licences.LICENCE_FILE.match(name), name)
            self.assertFalse(licences.NOTICE_FILE.search(name), name)
        for name in ("README.md", "CODEOWNERS", "SECURITY.md", "CHANGELOG.md", "package.json", "index.js"):
            self.assertFalse(licences.NOTICE_FILE.search(name) or licences.LICENCE_FILE.match(name), name)

    def test_a_folder_without_package_json_is_not_a_package(self) -> None:
        (self.linux / "node_modules/not-a-package/LICENSE").write_text(MIT, encoding="utf-8")
        (self.linux / "node_modules/@scope/loose").mkdir()
        paths = [package["path"] for package in licences.read_agent(self.linux)["packages"]]
        self.assertNotIn("not-a-package", paths)
        self.assertNotIn("@scope/loose", paths)

    def test_a_package_json_that_cannot_be_read_as_an_object_is_an_error(self) -> None:
        manifest = self.linux / "node_modules/gamma/node_modules/delta/package.json"
        for content in (b"{not json", b"[]", b'"text"', b"\xff\xfe"):
            with self.subTest(content=content):
                manifest.write_bytes(content)
                with self.assertRaisesRegex(licences.LicenceError, r"node_modules/gamma/node_modules/delta/package\.json: "):
                    licences.read_agent(self.linux)

    def test_a_licence_file_that_is_not_utf8_is_an_error(self) -> None:
        (self.linux / "node_modules/alpha/LICENSE").write_bytes(b"\xff\xfe")
        with self.assertRaisesRegex(licences.LicenceError, "alpha/LICENSE: not UTF-8"):
            licences.read_agent(self.linux)

    def test_an_agent_folder_without_a_target_is_an_error(self) -> None:
        (self.linux / "agent.json").write_text("{}", encoding="utf-8")
        with self.assertRaisesRegex(licences.LicenceError, "names no target"):
            licences.read_agent(self.linux)


class RenderTests(Fixture):
    def test_one_target_lists_every_package_once_with_its_declared_licence(self) -> None:
        text = self.render(self.linux)
        self.assertIn("Target: linux (10 installed packages, 9 distinct name and version).\n", text)
        inventory = text.split(RULE)[0]
        for line in (
            "@native/linux 5.0.0  (MIT)\n",
            "@scope/beta 2.0.0  (MIT)\n",
            "alpha 1.0.0  (MIT)\n",
            "delta 0.9.0  (MIT OR ISC)\n",
            "gamma 3.0.0  (Apache-2.0)\n",
            "unknown-holder 0.1.0  (ISC)\n",
        ):
            self.assertEqual(inventory.count(line), 1, line)
        self.assertNotIn("[only", text)

    def test_identical_texts_are_printed_once_for_the_packages_they_cover(self) -> None:
        found = dict(sections(self.render(self.linux)))
        self.assertEqual(found["@scope/beta 2.0.0, alpha 1.0.0, noticed 6.0.0"], MIT)
        self.assertEqual(found["gamma 3.0.0"], "Apache fixture text")
        self.assertEqual(found["delta 0.9.0"], "Delta copying")

    def test_notices_are_printed_in_their_own_part_and_name_their_file(self) -> None:
        text = self.render(self.linux)
        found = dict(sections(text))
        self.assertEqual(found["gamma 3.0.0\nNotice file: NOTICE.txt"], "Gamma notice")
        self.assertEqual(found["noticed 6.0.0\nNotice file: CopyrightNotice.txt"], "Copyright fixture")
        self.assertEqual(found["noticed 6.0.0\nNotice file: thirdpartynotices.txt"], "Third party fixture")
        licence_part = text.index("Licence texts shipped in the packages")
        notice_part = text.index("Notice files shipped in the packages")
        upstream_part = text.index("Packages that ship no licence file.")
        self.assertLess(licence_part, text.index("\nApache fixture text\n"))
        self.assertLess(text.index("\nApache fixture text\n"), notice_part)
        self.assertLess(notice_part, text.index("\nGamma notice\n"))
        self.assertLess(text.index("\nThird party fixture\n"), upstream_part)
        self.assertEqual(text.count("Gamma notice"), 1)

    def test_a_notice_does_not_stand_in_for_a_missing_licence_file(self) -> None:
        (self.linux / "node_modules/gamma/LICENSE").unlink()
        with self.assertRaisesRegex(licences.LicenceError, r"gamma 3\.0\.0 \(Apache-2\.0\) in node_modules/gamma: no licence file and no entry"):
            self.render(self.linux)

    def test_resolved_exceptions_carry_the_stored_text_and_its_source(self) -> None:
        text = self.render(self.linux)
        digest = hashlib.sha256(UPSTREAM.encode()).hexdigest()
        found = dict(sections(text))
        header = (
            "@native/linux 5.0.0, bare 1.2.3\n"
            f"Source: https://example.invalid/upstream/0123abc/LICENSE (LICENSE; commit 0123abc; tag v1); SHA-256 {digest}"
        )
        self.assertEqual(found[header], UPSTREAM.strip())
        readme = hashlib.sha256(README_LICENCE.encode()).hexdigest()
        header = f"inline 4.0.0\nSource: https://example.invalid/inline-4.0.0.tgz (package/README.md, lines 5-7); SHA-256 {readme}"
        self.assertEqual(found[header], README_LICENCE.strip())
        self.assertLess(text.index("Packages that ship no licence file."), text.index("Source: "))

    def test_open_exceptions_are_listed_last_with_what_was_checked(self) -> None:
        text = self.render(self.linux)
        tail = text[text.index("OPEN EXCEPTIONS") :]
        self.assertIn("\nunknown-holder 0.1.0: ISC\n  checked: the package\n  checked: the repository\n", tail)
        self.assertNotIn("bare 1.2.3", tail)
        self.assertTrue(text.endswith("  checked: the repository\n"))

    def test_the_header_names_the_session_adaptation_only_when_the_file_is_there(self) -> None:
        self.assertIn("Mastra AI and contributors; modified by Intcad.", self.render(self.linux))
        (self.linux / "agent/session.mjs").unlink()
        self.assertNotIn("modified by Intcad", self.render(self.linux))

    def test_the_union_marks_packages_carried_for_some_targets_only(self) -> None:
        text = self.render(self.linux, self.win)
        self.assertIn("Union of 2 targets, 10 distinct name and version:\n  linux: 10 installed packages\n  win: 10 installed packages\n", text)
        self.assertIn("@native/linux 5.0.0  (MIT)  [only linux]\n", text)
        self.assertIn("@native/win 5.0.0  (MIT)  [only win]\n", text)
        self.assertIn("alpha 1.0.0  (MIT)\n", text)
        self.assertIn("@native/linux 5.0.0, @native/win 5.0.0, bare 1.2.3\n", text)

    def test_output_does_not_depend_on_the_order_of_the_folders(self) -> None:
        self.assertEqual(self.render(self.linux, self.win), self.render(self.win, self.linux))
        self.assertEqual(self.render(self.linux), self.render(self.linux))

    def test_the_same_target_twice_is_an_error(self) -> None:
        with self.assertRaisesRegex(licences.LicenceError, "same target is given twice"):
            self.render(self.linux, self.linux)


class ExceptionTableTests(Fixture):
    def test_a_package_without_a_licence_file_and_without_an_entry_fails(self) -> None:
        self.rewrite(lambda entries: entries.pop(0))
        with self.assertRaisesRegex(licences.LicenceError, r"bare 1\.2\.3 \(MIT\) in node_modules/bare: no licence file and no entry"):
            self.render(self.linux)

    def test_a_new_version_of_an_excepted_package_reopens_the_review(self) -> None:
        manifest = self.linux / "node_modules/bare/package.json"
        manifest.write_text(json.dumps({"name": "bare", "version": "1.2.4", "license": "MIT"}), encoding="utf-8")
        with self.assertRaisesRegex(licences.LicenceError, r"bare 1\.2\.4 \(MIT\)"):
            self.render(self.linux)

    def test_a_changed_declared_licence_reopens_the_review(self) -> None:
        manifest = self.linux / "node_modules/bare/package.json"
        manifest.write_text(json.dumps({"name": "bare", "version": "1.2.3", "license": "ISC"}), encoding="utf-8")
        with self.assertRaisesRegex(licences.LicenceError, "bare 1.2.3: declares 'ISC', the table was reviewed for 'MIT'"):
            self.render(self.linux)

    def test_a_package_that_states_no_licence_fails(self) -> None:
        manifest = self.linux / "node_modules/alpha/package.json"
        manifest.write_text(json.dumps({"name": "alpha", "version": "1.0.1"}), encoding="utf-8")
        with self.assertRaisesRegex(licences.LicenceError, r"alpha 1\.0\.1: package.json states no licence"):
            self.render(self.linux)

    def test_a_stored_text_that_no_longer_matches_its_digest_fails(self) -> None:
        (self.table.parent / "texts/upstream.txt").write_text(UPSTREAM + "changed\n", encoding="utf-8")
        with self.assertRaisesRegex(licences.LicenceError, r"texts/upstream\.txt is [0-9a-f]{64}, the table records"):
            self.render(self.linux)

    def test_a_readme_text_must_still_be_in_the_package(self) -> None:
        (self.linux / "node_modules/inline/README.md").write_text("# inline\n", encoding="utf-8")
        with self.assertRaisesRegex(licences.LicenceError, r"inline 4\.0\.0: texts/readme\.txt is not part of the package's README\.md"):
            self.render(self.linux)

    def test_an_entry_for_a_package_that_now_ships_a_licence_fails(self) -> None:
        (self.linux / "node_modules/bare/LICENSE").write_text(MIT, encoding="utf-8")
        with self.assertRaisesRegex(licences.LicenceError, "bare 1.2.3: has a licence file but is in the exceptions table"):
            self.render(self.linux)

    def test_the_union_fails_on_an_entry_no_target_uses_but_one_target_does_not(self) -> None:
        self.table = table(self.root / "second", natives=("linux", "win", "mac"))
        self.assertIn("@native/linux 5.0.0", self.render(self.linux))
        with self.assertRaisesRegex(licences.LicenceError, r"@native/mac 5\.0\.0: in the exceptions table but in none"):
            self.render(self.linux, self.win)

    def test_malformed_entries_are_rejected(self) -> None:
        cases = {
            "status must be": lambda entries: entries[0].update(status="waived"),
            "needs at least one text": lambda entries: entries[0].update(texts=[]),
            "must say what was checked": lambda entries: entries[2].update(checked=[]),
            "a text needs `url`": lambda entries: entries[0]["texts"][0].pop("url"),
            "must be https": lambda entries: entries[0]["texts"][0].update(url="http://example.invalid/x"),
            "commit or the archive SHA-256": lambda entries: entries[0]["texts"][0].pop("commit"),
            "listed twice": lambda entries: entries.append(dict(entries[0])),
        }
        original = self.table.read_text(encoding="utf-8")
        for message, change in cases.items():
            with self.subTest(message=message):
                self.table.write_text(original, encoding="utf-8")
                self.rewrite(change)
                with self.assertRaisesRegex(licences.LicenceError, message):
                    licences.load_exceptions(self.table)


class CommandTests(Fixture):
    def run_main(self, *arguments: str) -> int:
        return licences.main(["--exceptions", str(self.table), *arguments])

    def test_main_writes_lf_utf8_and_reports_open_exceptions(self) -> None:
        output = self.root / "out.txt"
        self.assertEqual(self.run_main("--output", str(output), str(self.linux), str(self.win)), 0)
        data = output.read_bytes()
        self.assertNotIn(b"\r", data)
        self.assertEqual(data.decode("utf-8"), self.render(self.linux, self.win))
        self.assertEqual(self.run_main("--fail-on-open", "--output", str(output), str(self.linux)), 1)

    def test_main_fails_without_writing_when_the_table_is_incomplete(self) -> None:
        self.rewrite(lambda entries: entries.pop(0))
        output = self.root / "out.txt"
        self.assertEqual(self.run_main("--output", str(output), str(self.linux)), 1)
        self.assertFalse(output.exists())


class CommittedTableTests(unittest.TestCase):
    """The reviewed table in the repository is internally consistent."""

    def test_every_stored_text_matches_its_recorded_digest(self) -> None:
        exceptions = licences.load_exceptions(TABLE)
        self.assertEqual(len(exceptions), 21)
        self.assertEqual(
            sorted(name for (name, _), entry in exceptions.items() if entry["status"] == "open"),
            ["promise-limit"],
        )

    def test_left_out_packages_are_recorded_apart_from_the_exceptions(self) -> None:
        document = json.loads(TABLE.read_text(encoding="utf-8"))
        left_out = {(entry["name"], entry["version"]): entry for entry in document["left_out"]}
        self.assertEqual(
            sorted(left_out),
            [("@standard-community/standard-json", "0.4.1"), ("@standard-community/standard-openapi", "0.2.12")],
        )
        exceptions = licences.load_exceptions(TABLE)
        for key, entry in left_out.items():
            with self.subTest(package=f"{key[0]} {key[1]}"):
                self.assertNotIn(key, exceptions)
                self.assertEqual(entry["left_out_with"], "hono-openapi")
                self.assertTrue(entry["why"].strip())
        # The builder's LEFT_OUT list is what keeps them out of the agent folder.
        builder = (ROOT / "desktop/packages/mastra-runtime/scripts/agent-package.mjs").read_text(encoding="utf-8")
        left_out_block = builder[builder.index("const LEFT_OUT = [") : builder.index("];", builder.index("const LEFT_OUT = ["))]
        self.assertIn('packages: ["hono-openapi"]', left_out_block)

    def test_every_text_file_is_referenced_and_stored_with_lf_endings(self) -> None:
        exceptions = licences.load_exceptions(TABLE)
        referenced = {source["file"] for entry in exceptions.values() for source in entry["texts"]}
        stored = {f"agent-licence-texts/{path.name}" for path in (TABLE.parent / "agent-licence-texts").iterdir()}
        self.assertEqual(referenced, stored)
        for name in stored:
            self.assertNotIn(b"\r", (TABLE.parent / name).read_bytes(), name)

    def test_sources_are_pinned_to_a_commit_or_an_archive_digest(self) -> None:
        for (name, version), entry in licences.load_exceptions(TABLE).items():
            for source in entry["texts"]:
                with self.subTest(package=f"{name} {version}"):
                    if source.get("commit"):
                        self.assertRegex(source["commit"], r"^[0-9a-f]{40}$")
                        self.assertIn(source["commit"], source["url"])
                    else:
                        self.assertRegex(source["archive_sha256"], r"^[0-9a-f]{64}$")
                        self.assertTrue(source["url"].startswith("https://registry.npmjs.org/"))
                        self.assertTrue(source.get("contained_in"))


if __name__ == "__main__":
    unittest.main()
