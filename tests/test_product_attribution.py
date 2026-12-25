#!/usr/bin/env python3
"""Source-level checks for the INT-1501 attribution-only product wording.

These checks compare the shared statement, the two executable call sites, the
Linux templates and the provenance ledger. They do not build either executable,
resolve the Engine dependency, validate AppStream, package a DEB/RPM, or qualify
any artifact. The pinned Engine bodies are covered by the Rust notice-composition
test where the workspace can be built.
"""
from __future__ import annotations

import hashlib
import json
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT / "desktop"
SHARED = DESKTOP / "PRODUCT-ATTRIBUTION.txt"
ABOUT = DESKTOP / "crates/ui-egui/src/help.rs"
CLI = DESKTOP / "apps/solidcraft-cli/src/main.rs"
NFPM = DESKTOP / "packaging/linux/nfpm.yaml"
METAINFO = DESKTOP / "assets/platforms/linux/ai.intgral.intcad.metainfo.xml.in"
SOURCES_MD = DESKTOP / "SOURCES.md"
SOURCES_TSV = DESKTOP / "SOURCES.tsv"
ATTRIBUTION = DESKTOP / "ATTRIBUTION.md"
PENDING_LOCALES = DESKTOP / "assets/locales/pending"
LOCALE_OVERLAY = PENDING_LOCALES / "int1501-about-notice-headings.json"
ASSISTANT_NOTICES = DESKTOP / "packages/assistant-web/THIRD-PARTY-NOTICES.txt"
WEB_VIEW_NOTICES = DESKTOP / "packaging/notices/WEB-VIEW-PLATFORM-NOTICES.txt"
REQUIRED_LOCALES = ("en", "ar", "he", "ja", "vi", "zh")
HELP_IDS = {
    "help.assistant_page_notices": "Assistant page notices",
    "help.web_view_notices": "Web view notices",
}

STATEMENT = (
    "Intcad is an Intgral desktop CAD application and CLI derived from SolidCraft. "
    "The SolidCraft materials identified in the accompanying attribution retain their applicable "
    "MIT or Apache License 2.0 terms. Third-party components are covered by their respective terms, "
    "identified in the accompanying notices. These notices do not grant additional rights in other "
    "Intcad components."
)
OLD_ABOUT_LABEL = "Open-source parametric 3D CAD in Rust. Licensed MIT OR Apache-2.0."
OLD_NFPM_LABEL = "Open-source, independent parametric 3D CAD"
OLD_METAINFO_LABEL = "Intcad is an open-source parametric 3D CAD application written in Rust."


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def words(value: str) -> str:
    return " ".join(value.split())


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def provenance_rows() -> dict[str, dict[str, str]]:
    lines = read(SOURCES_TSV).splitlines()
    header = lines[0].split("\t")
    return {line.split("\t")[0]: dict(zip(header, line.split("\t"))) for line in lines[1:] if line}


def merged_pending_locale(locale: str, payload: dict[str, dict[str, str]]) -> dict[str, str]:
    catalog = json.loads(read(DESKTOP / f"assets/locales/{locale}.json"))
    for message_id, text in payload.get(locale, {}).items():
        if message_id in catalog:
            raise AssertionError(f"{message_id} is already in assets/locales/{locale}.json")
        catalog[message_id] = text
    return catalog


def function_body(source: str, start: str, end: str) -> str:
    begin = source.index(start)
    return source[begin : source.index(end, begin)]


def rust_block(source: str, marker: str) -> str:
    """The first brace-balanced block after marker, with ordinary Rust strings skipped."""
    try:
        start = source.index(marker)
    except ValueError:
        raise AssertionError(f"missing visible block {marker!r}") from None
    brace = source.index("{", start)
    depth = 0
    in_string = False
    escaped = False
    for index in range(brace, len(source)):
        char = source[index]
        if in_string:
            if escaped:
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == '"':
                in_string = False
        elif char == '"':
            in_string = True
        elif char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return source[start : index + 1]
    raise AssertionError(f"unbalanced block after {marker!r}")


class SharedStatementTests(unittest.TestCase):
    def test_the_shared_file_contains_only_the_approved_statement(self) -> None:
        self.assertTrue(SHARED.is_file(), f"missing {SHARED.relative_to(ROOT)}")
        self.assertEqual(STATEMENT, words(read(SHARED)))
        self.assertEqual(STATEMENT, read(SHARED).strip())

    def test_about_shows_the_statement_visibly_and_copies_it_first(self) -> None:
        source = read(ABOUT)
        self.assertIn('include_str!("../../../PRODUCT-ATTRIBUTION.txt")', source)
        about = function_body(source, "fn about(", "#[cfg(test)]")
        self.assertRegex(about, r"ui_kit::text\(\s*ui,\s*PRODUCT_ATTRIBUTION,")
        self.assertNotIn(OLD_ABOUT_LABEL, about)
        self.assertIn("ctx.copy_text(all_licences())", about)

        licences = function_body(source, "fn all_licences(", "#[derive(Default)]")
        self.assertLess(licences.index("PRODUCT_ATTRIBUTION"), licences.index("solidcraft_engine::licences::all()"))
        self.assertIn("solidcraft_engine::licences::all()", licences)

        heading = function_body(source, "const UPSTREAM_NOTICES_HEADING", "use solidcraft_engine::licences")
        self.assertIn("HISTORICAL", heading)
        self.assertIn("not a current exhaustive inventory", heading)

        notice = rust_block(about, 'ui_kit::section(ui, "notice"')
        third_party = rust_block(about, 'ui_kit::section(ui, "third_party"')
        for block, body in (
            (notice, "ui_kit::text(ui, NOTICE,"),
            (third_party, 'ui_kit::text_lines(ui, "sc_third_party", THIRD_PARTY)'),
        ):
            self.assertIn("UPSTREAM_NOTICES_HEADING", block)
            self.assertLess(block.index("UPSTREAM_NOTICES_HEADING"), block.index(body))
        self.assertIn("ctx.copy_text(all_licences())", third_party)

        for engine_notice in ("NOTICE", "LICENSE_MIT", "LICENSE_APACHE", "THIRD_PARTY"):
            self.assertIn(engine_notice, about, f"About no longer shows Engine {engine_notice}")

    def test_about_keeps_assistant_and_web_view_notices_outside_the_upstream_label(self) -> None:
        source = read(ABOUT)
        about = function_body(source, "fn about(", "#[cfg(test)]")
        third_party = rust_block(about, 'ui_kit::section(ui, "third_party"')
        assistant = rust_block(about, 'ui_kit::section(ui, "assistant_page_notices"')
        web_view = rust_block(about, 'ui_kit::section(ui, "web_view_notices"')

        self.assertNotIn("ASSISTANT_PAGE_NOTICES", third_party)
        self.assertNotIn("WEB_VIEW_NOTICES", third_party)
        for block, constant in ((assistant, "ASSISTANT_PAGE_NOTICES"), (web_view, "WEB_VIEW_NOTICES")):
            self.assertIn(constant, block)
            self.assertNotIn("UPSTREAM_NOTICES_HEADING", block)
            self.assertNotIn('ui_kit::section(ui, "notice"', block)
            self.assertNotIn('ui_kit::section(ui, "third_party"', block)

        assistant_at = about.index('ui_kit::section(ui, "assistant_page_notices"')
        web_view_at = about.index('ui_kit::section(ui, "web_view_notices"')
        self.assertLess(about.index('ui_kit::section(ui, "third_party"'), assistant_at)
        self.assertLess(assistant_at, web_view_at)

    def test_existing_assistant_and_web_view_notices_stay_separate_and_byte_exact(self) -> None:
        source = read(ABOUT)
        self.assertIn('include_str!("../../../packages/assistant-web/THIRD-PARTY-NOTICES.txt")', source)
        self.assertIn('include_str!("../../../packaging/notices/WEB-VIEW-PLATFORM-NOTICES.txt")', source)
        self.assertIn("for notices in [WEB_VIEW_NOTICES, ASSISTANT_PAGE_NOTICES]", source)

        rows = provenance_rows()
        for rel in (
            "packages/assistant-web/THIRD-PARTY-NOTICES.txt",
            "packaging/notices/WEB-VIEW-PLATFORM-NOTICES.txt",
        ):
            self.assertEqual(rows[rel]["desktop_sha256"], sha256(DESKTOP / rel), f"{rel} changed from its recorded notice")
            if rel.startswith("packages/assistant-web/"):
                # The generated file differs from the frozen notice only in the bundle's source count.
                inventory = json.loads(read(DESKTOP / "packages/assistant-web/inventory.json"))
                count = len(inventory["mastra"]["sourceFilesInScript"])
                marker = f"Licence: Apache-2.0. {count} source files".encode()
                notice = (DESKTOP / rel).read_bytes()
                self.assertEqual(1, notice.count(marker))
                original = notice.replace(marker, b"Licence: Apache-2.0. 225 source files")
                self.assertEqual(rows[rel]["source_sha256_70e6855"], hashlib.sha256(original).hexdigest())
                self.assertEqual("derived", rows[rel]["disposition"])
            else:
                self.assertEqual("verbatim", rows[rel]["disposition"])
            self.assertNotIn(STATEMENT, read(DESKTOP / rel))

    def test_the_statement_is_embedded_once_not_copied_into_the_callers(self) -> None:
        for path in (ABOUT, CLI):
            source = read(path)
            self.assertIn('include_str!("../../../PRODUCT-ATTRIBUTION.txt")', source)
            self.assertNotIn(STATEMENT.split(". ")[0], source)


class CliTests(unittest.TestCase):
    def test_both_aliases_write_the_statement_before_the_unchanged_engine_text(self) -> None:
        source = read(CLI)
        self.assertIn('include_str!("../../../PRODUCT-ATTRIBUTION.txt")', source)
        self.assertIn('Some("licences" | "licenses") =>', source)

        arm = function_body(source, 'Some("licences" | "licenses") =>', 'Some("validate") =>')
        self.assertIn("write_all(licence_notices().as_bytes())", arm)
        self.assertIn("let _ = std::io::stdout()", arm)
        self.assertNotIn("solidcraft_engine::licences::all().as_bytes()", arm)

        composition = function_body(source, "fn licence_notices(", "fn usage(")
        self.assertLess(composition.index("PRODUCT_ATTRIBUTION"), composition.index("solidcraft_engine::licences::all()"))
        self.assertIn("UPSTREAM_NOTICES_HEADING", composition)
        self.assertIn("HISTORICAL UPSTREAM", source)
        self.assertIn("not a current exhaustive inventory", source)


class LinuxTemplateTests(unittest.TestCase):
    def test_nfpm_description_carries_the_statement_and_no_product_licence_field(self) -> None:
        source = read(NFPM)
        self.assertNotRegex(source, r"(?m)^license:")
        self.assertNotIn(OLD_NFPM_LABEL, source)
        self.assertIn(STATEMENT, words(source))

        for token in (
            "name: intcad",
            "arch: ${NFPM_ARCH}",
            "platform: linux",
            "version: ${VERSION}",
            "release: 1",
            "section: graphics",
            "priority: optional",
            "maintainer: ${SOLIDCRAFT_MAINTAINER}",
            "vendor: Intgral",
            "homepage: https://github.com/intgral-ai/intcad",
            "libgtk-3-0t64 | libgtk-3-0",
            "libwebkit2gtk-4.1-0",
            "mesa-vulkan-drivers",
            "postinstall: packaging/linux/postinst.sh",
            "src: ${STAGE}/usr/bin/intcad-cli",
        ):
            self.assertIn(token, source)

    def test_appstream_description_carries_the_statement_without_inventing_an_spdx_licence(self) -> None:
        source = read(METAINFO)
        self.assertIn("<metadata_license>CC0-1.0</metadata_license>", source)
        self.assertNotIn("<project_license>", source)
        self.assertNotIn(OLD_METAINFO_LABEL, source)

        description = source[source.index("<description>") : source.index("</description>")]
        self.assertIn(STATEMENT, words(re.sub(r"<[^>]+>", " ", description)))

        for token in (
            "<id>ai.intgral.intcad</id>",
            "<name>Intcad</name>",
            "<summary>Independent parametric 3D CAD</summary>",
            '<developer id="io.github.intgral-ai">',
            '<launchable type="desktop-id">ai.intgral.intcad.desktop</launchable>',
            '<icon type="stock">ai.intgral.intcad</icon>',
            '<url type="homepage">https://github.com/intgral-ai/intcad</url>',
            '<url type="bugtracker">https://github.com/intgral-ai/intcad-releases/issues</url>',
            "<category>Graphics</category>",
            "<category>3DGraphics</category>",
            "<category>Engineering</category>",
            "<keyword>cad</keyword>",
            '<screenshot type="default">',
            '<display_length compare="ge">760</display_length>',
            "<control>keyboard</control>",
            "<binary>intcad</binary>",
            "<binary>intcad-cli</binary>",
            "<id>ai.storyteller.solidcraft.desktop</id>",
            '<content_rating type="oars-1.1"/>',
            '<release version="@VERSION@" date="@DATE@"/>',
        ):
            self.assertIn(token, source)


class LocaleOverlayTests(unittest.TestCase):
    def overlay(self) -> dict[str, dict[str, str]]:
        self.assertTrue(LOCALE_OVERLAY.is_file(), f"missing {LOCALE_OVERLAY.relative_to(ROOT)}")
        return json.loads(read(LOCALE_OVERLAY))

    def test_pending_overlay_matches_the_build_merge_contract_and_exact_ids(self) -> None:
        overlay = self.overlay()
        self.assertEqual(set(REQUIRED_LOCALES), set(overlay))

        for locale in REQUIRED_LOCALES:
            self.assertEqual(set(HELP_IDS), set(overlay[locale]))
            catalog = json.loads(read(DESKTOP / f"assets/locales/{locale}.json"))
            for message_id in HELP_IDS:
                self.assertNotIn(message_id, catalog, f"{message_id} is already in {locale}.json")

        # build.rs folds every pending file in sorted order and rejects a duplicate id.
        seen: set[tuple[str, str]] = set()
        for file in sorted(PENDING_LOCALES.glob("*.json")):
            payload = json.loads(read(file))
            for locale, messages in payload.items():
                self.assertTrue((DESKTOP / f"assets/locales/{locale}.json").is_file(), f"{file.name}: {locale} has no catalog")
                for message_id in messages:
                    self.assertNotIn((locale, message_id), seen, f"{file.name}: duplicate {locale}/{message_id}")
                    seen.add((locale, message_id))

    def test_overlay_registers_localized_labels_for_every_required_locale(self) -> None:
        overlay = self.overlay()
        scripts = {
            "ar": ((0x0600, 0x06FF),),
            "he": ((0x0590, 0x05FF),),
            "ja": ((0x3040, 0x30FF), (0x4E00, 0x9FFF)),
            "zh": ((0x4E00, 0x9FFF),),
        }
        for message_id, english in HELP_IDS.items():
            self.assertEqual(english, overlay["en"][message_id])
            for locale in REQUIRED_LOCALES[1:]:
                text = overlay[locale][message_id]
                self.assertTrue(text.strip(), f"{locale}/{message_id} is empty")
                self.assertNotEqual(english, text, f"{locale}/{message_id} is still English")
                self.assertNotIn("help.", text)
                self.assertNotRegex(text, r"[{}]")
                if locale == "vi":
                    self.assertTrue(any(ord(char) > 127 for char in text), f"{locale}/{message_id} lacks Vietnamese diacritics")
                else:
                    ranges = scripts[locale]
                    self.assertTrue(
                        any(start <= ord(char) <= end for char in text for start, end in ranges),
                        f"{locale}/{message_id} lacks its expected script: {text}",
                    )

    def test_help_calls_stable_ids_and_the_merged_catalog_reaches_them(self) -> None:
        source = read(ABOUT)
        about = function_body(source, "fn about(", "#[cfg(test)]")
        overlay = self.overlay()
        for message_id in HELP_IDS:
            self.assertRegex(source, rf'crate::i18n::tr\(\s*"{re.escape(message_id)}"\s*\)')
            self.assertNotIn(message_id, json.loads(read(DESKTOP / "assets/locales/en.json")))
            self.assertIn(message_id, merged_pending_locale("en", overlay))
        self.assertNotRegex(about, r'tr_label\(\s*"Assistant page notices"\s*\)')
        self.assertNotRegex(about, r'tr_label\(\s*"Web view notices"\s*\)')

        for section, message_id in (
            ("assistant_page_notices", "help.assistant_page_notices"),
            ("web_view_notices", "help.web_view_notices"),
        ):
            block = rust_block(about, f'ui_kit::section(ui, "{section}"')
            self.assertIn(f'crate::i18n::tr("{message_id}")', block)
            self.assertNotIn("tr_label", block)

    def test_attribution_navigation_points_to_the_separate_sections(self) -> None:
        text = words(read(ATTRIBUTION))
        self.assertIn("The embedded Assistant frontend and the platform WebView have separate notices", text)
        self.assertIn("Help → About → Assistant page notices", text)
        self.assertIn("Help → About → Web view notices", text)
        self.assertNotIn("Help → About → Third party", text)


class ProvenanceTests(unittest.TestCase):
    def test_every_row_matches_its_file_and_disposition(self) -> None:
        lines = read(SOURCES_TSV).splitlines()
        self.assertTrue(lines, "empty provenance ledger")
        self.assertEqual(
            ["path", "source_sha256_70e6855", "desktop_sha256", "disposition", "rights_basis"],
            lines[0].split("\t"),
        )
        notices = {"LICENSE-APACHE", "LICENSE-MIT", "NOTICE"}
        dispositions = {
            "verbatim", "verbatim-private-asset", "verbatim-private-catalog", "verbatim-notice",
            "derived", "modified-manifest", "locally-authored",
        }
        seen = set()
        for line in lines[1:]:
            self.assertTrue(line.strip(), f"blank provenance row after {len(seen)} rows")
            columns = line.split("\t")
            self.assertEqual(5, len(columns), f"provenance row has {len(columns)} columns: {line[:80]}")
            path, source, working, disposition, rights = columns
            with self.subTest(path=path):
                self.assertNotIn(path, seen, f"duplicate provenance row: {path}")
                seen.add(path)
                self.assertIn(disposition, dispositions, f"unknown disposition: {path}")
                self.assertTrue(rights.strip(), f"empty rights basis: {path}")
                real = (DESKTOP / "assets/render/notices" / path) if path in notices else (DESKTOP / path)
                self.assertTrue(real.is_file(), f"missing provenance file: {path}")
                self.assertEqual(sha256(real), working, f"working hash differs: {path}")
                if disposition.startswith("verbatim") and source not in ("-", ""):
                    self.assertEqual(source, working, f"{disposition} row changed from its source: {path}")
        self.assertTrue(seen, "provenance ledger has no rows")

    def test_changed_paths_record_their_exact_current_digest(self) -> None:
        rows = provenance_rows()
        changed = {
            "PRODUCT-ATTRIBUTION.txt": "locally-authored",
            "ATTRIBUTION.md": "locally-authored",
            "assets/locales/pending/int1501-about-notice-headings.json": "locally-authored",
            "crates/ui-egui/src/help.rs": "derived",
            "apps/solidcraft-cli/src/main.rs": "derived",
            "packaging/linux/nfpm.yaml": "derived",
            "assets/platforms/linux/ai.intgral.intcad.metainfo.xml.in": "derived",
        }
        for path, disposition in changed.items():
            self.assertIn(path, rows)
            self.assertEqual(sha256(DESKTOP / path), rows[path]["desktop_sha256"], path)
            self.assertEqual(disposition, rows[path]["disposition"], path)
            self.assertIn("INT-1501", rows[path]["rights_basis"])

        self.assertEqual("-", rows["PRODUCT-ATTRIBUTION.txt"]["source_sha256_70e6855"])
        self.assertEqual("-", rows["ATTRIBUTION.md"]["source_sha256_70e6855"])
        self.assertEqual("-", rows["assets/locales/pending/int1501-about-notice-headings.json"]["source_sha256_70e6855"])
        self.assertIn("Client-authored attribution wording", rows["PRODUCT-ATTRIBUTION.txt"]["rights_basis"])

    def test_sources_md_names_the_client_text_and_its_digest(self) -> None:
        source = read(SOURCES_MD)
        self.assertIn("PRODUCT-ATTRIBUTION.txt", source)
        self.assertIn("Client-authored attribution wording", source)
        self.assertIn(sha256(SHARED), source)
        self.assertIn("ATTRIBUTION.md", source)
        self.assertIn("assets/locales/pending/int1501-about-notice-headings.json", source)
        self.assertIn(sha256(ATTRIBUTION), source)
        self.assertIn(sha256(LOCALE_OVERLAY), source)
        for path in (
            "crates/ui-egui/src/help.rs",
            "apps/solidcraft-cli/src/main.rs",
            "packaging/linux/nfpm.yaml",
            "assets/platforms/linux/ai.intgral.intcad.metainfo.xml.in",
        ):
            self.assertIn(path, source)


if __name__ == "__main__":
    unittest.main()
