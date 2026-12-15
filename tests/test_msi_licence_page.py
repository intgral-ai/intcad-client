#!/usr/bin/env python3
"""Offline checks for desktop/tools/msi_licence_page.py and the MSI licence page.

The page is `desktop/packaging/windows/INTCAD-LICENSE.rtf`, which WiX shows as
`WixUILicenseRtf`. These checks read it with a minimal RTF-to-text reader that
knows only the control words the generator emits; anything else is reported as
unknown instead of being silently dropped, which is how a real RTF renderer
loses text such as `\\vc` in a badly escaped path.

Whitespace rule. The terms file is hard-wrapped plain text; an RTF renderer
wraps a paragraph itself. So the comparison is by paragraph: a paragraph is a
run of non-blank lines, and inside one paragraph each run of whitespace (the
line break and the continuation indent) counts as a single space. Nothing else
is normalised: every other character, the order of the paragraphs and the
paragraph boundaries must match the terms file exactly.

This does not render the page in WiX or in the Windows RichEdit control.
"""
from __future__ import annotations

import hashlib
import importlib.util
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT / "desktop"
MODULE_PATH = DESKTOP / "tools/msi_licence_page.py"
RTF = DESKTOP / "packaging/windows/INTCAD-LICENSE.rtf"
TERMS = DESKTOP / "packaging/windows/VC-RUNTIME-TERMS.txt"
SOURCES_TSV = DESKTOP / "SOURCES.tsv"

# The text PP confirmed on 2026-11-27 (vc-runtime-compliance.md).
CONFIRMED_TERMS_SHA256 = "25a6b3b843dd55636e57560a791f552f22fea3b2bac09fc747e073c36549c8e4"

# The page's own first two paragraphs, unchanged from the imported page.
TITLE = "Intcad - License Agreement"
OWN_LICENCES = (
    "Intcad is free software under the MIT License or the Apache License 2.0; see LICENSE-MIT, "
    "LICENSE-APACHE and THIRD-PARTY-LICENSES.txt in the installation folder. Upstream SolidCraft "
    "is credited there too."
)

# Every control word the generator may emit. `u` is the Unicode escape.
KNOWN_CONTROL_WORDS = {"rtf", "ansi", "deff", "fonttbl", "f", "fs", "pard", "sa", "par", "u"}
# Groups that hold tables, not text.
SKIPPED_DESTINATIONS = {"fonttbl"}

CONTROL_WORD = re.compile(r"\\([A-Za-z]+)(-?\d+)? ?")


def load_module():
    spec = importlib.util.spec_from_file_location("msi_licence_page", MODULE_PATH)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def read_rtf(source: str) -> tuple[list[str], list[str]]:
    """Return (paragraphs, unknown control words) of an RTF document.

    Follows the RTF rules a renderer applies: `\\\\`, `\\{` and `\\}` are literal
    characters, a control word is letters plus an optional number and swallows
    one following space, raw line breaks in the source are not text, and
    `\\uN` is a UTF-16 code unit followed by one fallback character to skip.
    """
    paragraphs: list[str] = []
    unknown: list[str] = []
    current: list[str] = []
    units: list[int] = []  # pending UTF-16 code units
    skipping: list[bool] = [False]  # per open group: inside a skipped destination
    index = 0

    def flush_units() -> None:
        if units:
            raw = b"".join(unit.to_bytes(2, "little") for unit in units)
            current.append(raw.decode("utf-16-le"))
            units.clear()

    while index < len(source):
        char = source[index]
        if char == "{":
            flush_units()
            skipping.append(skipping[-1])
            index += 1
        elif char == "}":
            flush_units()
            skipping.pop()
            if not skipping:
                raise AssertionError("unbalanced closing brace")
            index += 1
        elif char == "\\":
            following = source[index + 1 : index + 2]
            if following in ("\\", "{", "}"):
                flush_units()
                if not skipping[-1]:
                    current.append(following)
                index += 2
                continue
            match = CONTROL_WORD.match(source, index)
            if not match:
                unknown.append(source[index : index + 2])
                index += 2
                continue
            word, number = match.group(1), match.group(2)
            index = match.end()
            if word not in KNOWN_CONTROL_WORDS:
                unknown.append("\\" + word + (number or ""))
            elif word in SKIPPED_DESTINATIONS:
                skipping[-1] = True
            elif word == "u":
                if not skipping[-1]:
                    units.append(int(number) % 0x10000)
                index += 1  # the one-character fallback
            elif word == "par" and not skipping[-1]:
                flush_units()
                paragraphs.append("".join(current))
                current.clear()
        elif char in "\r\n":
            index += 1
        else:
            flush_units()
            if not skipping[-1]:
                current.append(char)
            index += 1

    flush_units()
    if len(skipping) != 1:
        raise AssertionError("unbalanced opening brace")
    if "".join(current).strip():
        raise AssertionError(f"text after the last paragraph: {''.join(current)!r}")
    return paragraphs, unknown


def text_paragraphs(text: str) -> list[str]:
    """The whitespace rule from the module docstring, applied to plain text."""
    return [" ".join(block.split()) for block in re.split(r"\n[ \t]*\n", text.replace("\r\n", "\n")) if block.strip()]


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run_tool(*arguments: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, "-B", str(MODULE_PATH), *arguments], capture_output=True, text=True, check=False
    )


class ReaderTests(unittest.TestCase):
    """The reader must catch the defect it exists for."""

    def test_reader_reports_the_control_word_that_swallowed_the_imported_path(self) -> None:
        paragraphs, unknown = read_rtf(r"{\rtf1\ansi \pard mastra-agent\\\vc-runtime-receipt.json\par" + "\n}")
        self.assertEqual(["\\vc"], unknown)
        self.assertEqual(["mastra-agent\\-runtime-receipt.json"], paragraphs)

    def test_reader_decodes_escapes_and_skips_the_font_table(self) -> None:
        paragraphs, unknown = read_rtf(
            r"{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\f0\fs20 \pard\sa200\fs20 a\\b \{c\} \u233?\u-10179?\u-8704?\par" + "\n}"
        )
        self.assertEqual([], unknown)
        self.assertEqual(["a\\b {c} \u00e9\U0001f600"], paragraphs)


class PageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.source = RTF.read_bytes()
        cls.paragraphs, cls.unknown = read_rtf(cls.source.decode("ascii"))
        cls.terms = TERMS.read_text(encoding="utf-8")

    def test_the_terms_file_is_the_confirmed_text(self) -> None:
        self.assertEqual(CONFIRMED_TERMS_SHA256, sha256(TERMS))
        row = next(
            line.split("\t")
            for line in SOURCES_TSV.read_text(encoding="utf-8").splitlines()
            if line.startswith("packaging/windows/VC-RUNTIME-TERMS.txt\t")
        )
        self.assertEqual([CONFIRMED_TERMS_SHA256, CONFIRMED_TERMS_SHA256, "verbatim"], row[1:4])

    def test_page_is_ascii_rtf_with_the_font_header_and_no_unknown_control_word(self) -> None:
        text = self.source.decode("ascii")
        self.assertTrue(text.startswith(r"{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\f0\fs20 "), text[:80])
        self.assertTrue(text.endswith("\\par\n}\n"), text[-20:])
        self.assertNotIn("\r", text)
        self.assertEqual([], self.unknown)

    def test_page_opens_with_the_two_unchanged_intcad_paragraphs(self) -> None:
        self.assertEqual([TITLE, OWN_LICENCES], self.paragraphs[:2])

    def test_page_carries_the_whole_terms_text_paragraph_for_paragraph(self) -> None:
        expected = text_paragraphs(self.terms)
        self.assertEqual(11, len(expected), "the terms file's paragraph count changed")
        self.assertEqual(expected, self.paragraphs[2:])
        # The same claim without the paragraph split: no character of the terms is missing.
        self.assertEqual(" ".join(self.terms.split()), " ".join(self.paragraphs[2:]))

    def test_numbered_clauses_each_start_their_own_paragraph(self) -> None:
        starts = [paragraph.split(" ", 1)[0] for paragraph in self.paragraphs[2:] if re.match(r"\d+\. ", paragraph)]
        self.assertEqual([f"{number}." for number in range(1, 8)], starts)
        self.assertEqual("INTCAD - MICROSOFT VISUAL C++ RUNTIME TERMS", self.paragraphs[2])
        self.assertEqual("Last updated: 2026-11-27", self.paragraphs[3])

    def test_both_backslash_paths_render_with_single_backslashes(self) -> None:
        rendered = "\n".join(self.paragraphs)
        self.assertEqual(1, rendered.count("mastra-agent\\vc-runtime-receipt.json"))
        self.assertEqual(1, rendered.count("mastra-agent\\licenses\\. You must ensure"))
        self.assertEqual(3, rendered.count("\\"))
        self.assertNotIn("\\\\", rendered)
        self.assertNotIn("runtime-receipt.json", rendered.replace("vc-runtime-receipt.json", ""))

    def test_the_shortened_summary_is_gone(self) -> None:
        rendered = "\n".join(self.paragraphs)
        for old in (
            "Microsoft Visual C++ Runtime. This package also carries",
            "only as part of this Intcad installation",
            "Security updates arrive with an Intcad update.",
            "you confirm you are authorized to accept these terms on its behalf",
        ):
            self.assertNotIn(old, rendered)


class GeneratorTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.tool = load_module()

    def test_generator_is_stdlib_only(self) -> None:
        imports = re.findall(r"(?m)^(?:import|from) ([a-z_]+)", MODULE_PATH.read_text(encoding="utf-8"))
        self.assertLessEqual(set(imports), {"__future__", "argparse", "hashlib", "sys", "pathlib"})

    def test_committed_page_is_exactly_what_the_generator_writes(self) -> None:
        terms = TERMS.read_text(encoding="utf-8")
        self.assertEqual(self.tool.render(terms), self.tool.render(terms))
        self.assertEqual(RTF.read_bytes(), self.tool.render(terms).encode("ascii"))
        self.assertEqual(CONFIRMED_TERMS_SHA256, self.tool.CONFIRMED_TERMS_SHA256)
        self.assertEqual((TITLE, OWN_LICENCES), self.tool.INTCAD_PARAGRAPHS)

    def test_escaping_survives_a_round_trip(self) -> None:
        awkward = "C:\\vc\\u1\\par {braces} caf\u00e9 \u4e2d\u6587 \U0001f600 \\'e9\n   continued line\n\nsecond\\"
        page = self.tool.render(awkward)
        page.encode("ascii")
        paragraphs, unknown = read_rtf(page)
        self.assertEqual([], unknown)
        self.assertEqual(
            [TITLE, OWN_LICENCES, "C:\\vc\\u1\\par {braces} caf\u00e9 \u4e2d\u6587 \U0001f600 \\'e9 continued line", "second\\"],
            paragraphs,
        )

    def test_check_passes_on_the_repository(self) -> None:
        result = run_tool("--check")
        self.assertEqual(0, result.returncode, result.stderr)

    def test_check_fails_when_the_page_drifts(self) -> None:
        with tempfile.TemporaryDirectory(prefix="intcad-licence-page-") as directory:
            page = Path(directory) / "INTCAD-LICENSE.rtf"
            page.write_bytes(RTF.read_bytes().replace(b"Runtime Files", b"Runtime files", 1))
            result = run_tool("--check", "--output", str(page))
            self.assertEqual(1, result.returncode, result.stderr)
            self.assertIn("out of date", result.stderr)

            missing = run_tool("--check", "--output", str(Path(directory) / "absent.rtf"))
            self.assertEqual(1, missing.returncode, missing.stderr)

    def test_check_and_write_fail_when_the_terms_drift_by_one_character(self) -> None:
        with tempfile.TemporaryDirectory(prefix="intcad-licence-page-") as directory:
            terms = Path(directory) / "VC-RUNTIME-TERMS.txt"
            terms.write_bytes(TERMS.read_bytes().replace(b"Microsoft Corporation under", b"Microsoft Corporation  under", 1))
            self.assertNotEqual(TERMS.read_bytes(), terms.read_bytes())

            result = run_tool("--check", "--terms", str(terms))
            self.assertEqual(1, result.returncode, result.stderr)
            self.assertIn("confirmed", result.stderr)

            page = Path(directory) / "INTCAD-LICENSE.rtf"
            written = run_tool("--terms", str(terms), "--output", str(page))
            self.assertEqual(1, written.returncode, written.stderr)
            self.assertFalse(page.exists(), "a page was written from unconfirmed terms")

    def test_write_reproduces_the_committed_page(self) -> None:
        with tempfile.TemporaryDirectory(prefix="intcad-licence-page-") as directory:
            page = Path(directory) / "INTCAD-LICENSE.rtf"
            result = run_tool("--output", str(page))
            self.assertEqual(0, result.returncode, result.stderr)
            self.assertEqual(RTF.read_bytes(), page.read_bytes())


if __name__ == "__main__":
    unittest.main()
