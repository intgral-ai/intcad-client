#!/usr/bin/env python3
"""Generate and verify the source-level vendor notice bundle (INT-1501).

The window/accessibility vendor tree contains third-party code with notices that
must be shipped outside the frozen source files.  This tool:

* reads ``vendor/notices/NOTICES.tsv`` (a fixed-order manifest with SHA-256);
* verifies every notice file byte-for-byte and rejects path escapes;
* verifies that the retained crate licence files match the notice copies;
* verifies that the embedded-source notices are exact substrings of the frozen
  vendored files;
* builds ``NOTICE-BUNDLE.md`` deterministically and checks it against
  ``NOTICE-BUNDLE.sha256``.

Run from anywhere:

    python3 desktop/tools/verify_vendor_notices.py --check
    python3 desktop/tools/verify_vendor_notices.py --write

``--write`` is only for intentionally updating the generated bundle and its
SHA-256; ``--check`` is the review/packaging gate.  It does not modify any
frozen vendor source or crate manifest.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import sys
from pathlib import Path

DESKTOP = Path(__file__).resolve().parents[1]
VENDOR = DESKTOP / "vendor"
NOTICES = VENDOR / "notices"
MANIFEST = NOTICES / "NOTICES.tsv"
BUNDLE = DESKTOP / "NOTICE-BUNDLE.md"
BUNDLE_SHA = DESKTOP / "NOTICE-BUNDLE.sha256"

EXPECTED_ROWS = 27

REQUIRED_TEXT = [
    "BEGINNING OF W3C LICENSE",
    "W3C SHORT NOTICE",
    "Copyright © 2021 World Wide Web Consortium",
    "Copyright 2018 The Chromium Authors",
    "Redistribution and use in source and binary forms",
    "MIT License",
    "Copyright (c) Steven Sheldon",
    "objc2 0.4.1",
    "objc2 0.6.3",
    "softbuffer 0.3.2",
    "Rust Project",
    "Druid",
    "Linux-syscall-note",
    "OPEN / HELD",
    "Packaging responsibility remains open",
    "No macOS execution is claimed",
]

COMPONENTS = [
    ("winit", "0.30.13", "Apache-2.0 only", "W3C keyboard notice; SolidCraft Wayland/X11 patches"),
    ("egui-winit", "0.36.2", "MIT OR Apache-2.0", "SolidCraft empty-Paste patch"),
    ("egui-wgpu", "0.36.2", "MIT OR Apache-2.0", "SolidCraft renderer patches; shader attribution"),
    ("accesskit_macos", "0.26.3", "MIT OR Apache-2.0; BSD-style Chromium-derived portion", "0.27.2 subclass/test backport"),
    ("objc2", "0.4.1 / 0.5.2 / 0.6.3 / 0.6.4", "MIT", "copied/derived helpers in accesskit_macos"),
    ("softbuffer", "0.3.2 source at ab7688e", "MIT OR Apache-2.0", "adapted web-cursor snippet in winit"),
    ("Rust std", "commit db547657", "MIT OR Apache-2.0", "dur2timeout snippet in winit"),
    ("Druid", "commit 5d5a68ce", "Apache-2.0", "get_location mapping in winit"),
    ("Linux UAPI keycodes", "unpinned revision", "OPEN / HELD", "no licence text asserted; legal/provenance review required"),
]

RETAINED_LICENCE_PAIRS = [
    ("winit-0.30.13-LICENSE-Apache-2.0.txt", VENDOR / "winit" / "LICENSE"),
    ("egui-0.36.2-LICENSE-MIT.txt", VENDOR / "egui-winit" / "LICENSE-MIT"),
    ("egui-0.36.2-LICENSE-MIT.txt", VENDOR / "egui-wgpu" / "LICENSE-MIT"),
    ("egui-0.36.2-LICENSE-APACHE.txt", VENDOR / "egui-winit" / "LICENSE-APACHE"),
    ("egui-0.36.2-LICENSE-APACHE.txt", VENDOR / "egui-wgpu" / "LICENSE-APACHE"),
    ("accesskit_macos-0.26.3-LICENSE-MIT.txt", VENDOR / "accesskit_macos" / "LICENSE-MIT"),
    ("accesskit_macos-0.26.3-LICENSE-APACHE.txt", VENDOR / "accesskit_macos" / "LICENSE-APACHE"),
    ("accesskit_macos-0.26.3-LICENSE-chromium.txt", VENDOR / "accesskit_macos" / "LICENSE.chromium"),
]

SOURCE_SUBSTRING_PAIRS = [
    ("winit-keyboard-W3C-NOTICE.txt", VENDOR / "winit" / "src" / "keyboard.rs"),
    ("accesskit_macos-CHROMIUM-ATTRIBUTION.txt", VENDOR / "accesskit_macos" / "src" / "node.rs"),
    ("egui-wgpu-shader-ATTRIBUTION.txt", VENDOR / "egui-wgpu" / "src" / "egui.wgsl"),
    ("winit-web-cursor-ATTRIBUTION.txt", VENDOR / "winit" / "src" / "platform_impl" / "web" / "cursor.rs"),
    ("rust-std-SOURCE-NOTICE.txt", VENDOR / "winit" / "src" / "platform_impl" / "windows" / "event_loop.rs"),
    ("druid-SOURCE-NOTICE.txt", VENDOR / "winit" / "src" / "platform_impl" / "windows" / "keyboard.rs"),
    ("linux-uapi-keycodes-SOURCE-NOTICE.txt", VENDOR / "winit" / "src" / "platform_impl" / "linux" / "common" / "xkb" / "keymap.rs"),
]


class Failure(Exception):
    pass


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def read_manifest() -> list[dict[str, str]]:
    with MANIFEST.open(newline="", encoding="utf-8") as handle:
        rows = list(csv.DictReader(handle, delimiter="\t"))
    if len(rows) != EXPECTED_ROWS:
        raise Failure(f"NOTICES.tsv has {len(rows)} rows, expected {EXPECTED_ROWS}")
    expected_fields = {
        "order",
        "notice_file",
        "sha256",
        "component_scope",
        "license",
        "upstream_source",
    }
    if set(rows[0]) != expected_fields:
        raise Failure(f"unexpected NOTICES.tsv columns: {set(rows[0])}")
    seen = set()
    for expected_order, row in enumerate(rows, start=1):
        if row["order"] != str(expected_order):
            raise Failure(f"notice order {row['order']} is not {expected_order}")
        name = row["notice_file"]
        if name in seen:
            raise Failure(f"duplicate notice file {name}")
        seen.add(name)
        path = (NOTICES / name).resolve()
        if not path.is_file():
            raise Failure(f"missing notice file {name}")
        if NOTICES.resolve() not in path.parents:
            raise Failure(f"notice path escapes the notices directory: {name}")
        data = path.read_bytes()
        if sha256_bytes(data) != row["sha256"]:
            raise Failure(f"notice hash mismatch for {name}")
        row["_text"] = data.decode("utf-8")
    return rows


def verify_retained_licences(rows: list[dict[str, str]]) -> None:
    by_name = {row["notice_file"]: row["_text"].encode("utf-8") for row in rows}
    for notice_name, retained in RETAINED_LICENCE_PAIRS:
        if not retained.is_file():
            raise Failure(f"missing retained licence file {retained.relative_to(DESKTOP)}")
        if retained.read_bytes() != by_name[notice_name]:
            raise Failure(
                f"retained licence {retained.relative_to(DESKTOP)} does not match {notice_name}"
            )


def verify_source_substrings(rows: list[dict[str, str]]) -> None:
    by_name = {row["notice_file"]: row["_text"] for row in rows}
    for notice_name, source in SOURCE_SUBSTRING_PAIRS:
        if not source.is_file():
            raise Failure(f"missing embedded-attribution source {source.relative_to(DESKTOP)}")
        if by_name[notice_name] not in source.read_text(encoding="utf-8"):
            raise Failure(f"{notice_name} is not an exact substring of {source.relative_to(DESKTOP)}")


def build_bundle(rows: list[dict[str, str]]) -> str:
    lines: list[str] = []
    lines.append("# Third-party notices: private desktop window/accessibility vendor crates")
    lines.append("")
    lines.append(
        "This is the source-level notice bundle for the private desktop workspace. "
        "It is generated deterministically from `vendor/notices/NOTICES.tsv`; do not edit "
        "the generated file by hand. All fixed-order notice files and their SHA-256 values "
        "are in `vendor/notices/`."
    )
    lines.append("")
    lines.append("## Packaging status")
    lines.append("")
    lines.append(
        "Packaging responsibility remains open until the actual desktop artifact (installer, "
        "app image, or archive) is opened and these notices and licence files are read back "
        "from the artifact. This source-level bundle is not proof that any package contains it. "
        "No macOS execution is claimed here; `accesskit_macos` was resolved and traced, not run."
    )
    lines.append("")
    lines.append("## Component map")
    lines.append("")
    lines.append("| Component | Version / scope | Licence | Notes |")
    lines.append("| --- | --- | --- | --- |")
    for component, version, licence, note in COMPONENTS:
        lines.append(f"| `{component}` | {version} | {licence} | {note} |")
    lines.append("")
    lines.append("## Local modifications")
    lines.append("")
    lines.append(
        "`winit`, `egui-winit`, `egui-wgpu` and `accesskit_macos` carry SolidCraft local "
        "changes. The authoritative change descriptions and per-file provenance are in "
        "`vendor/README.md` and `vendor/PROVENANCE.md`; the frozen source bytes are retained. "
        "The third-party notices below continue to apply to the retained code and to the "
        "adapted portions identified in the attribution files."
    )
    lines.append("")
    lines.append("## Notice manifest")
    lines.append("")
    lines.append("| # | Notice file | SHA-256 | Scope | Licence |")
    lines.append("| ---: | --- | --- | --- | --- |")
    for row in rows:
        lines.append(
            f"| {row['order']} | `{row['notice_file']}` | `{row['sha256']}` | "
            f"{row['component_scope']} | {row['license']} |"
        )
    lines.append("")
    lines.append("## Full notices")
    for row in rows:
        lines.append("")
        lines.append(f"### {row['order']}. `{row['notice_file']}`")
        lines.append("")
        lines.append(f"Scope: {row['component_scope']}")
        lines.append("")
        lines.append(f"Licence: {row['license']}")
        lines.append("")
        lines.append(f"Upstream source: {row['upstream_source']}")
        lines.append("")
        lines.append(f"SHA-256: `{row['sha256']}`")
        lines.append("")
        lines.append("```text")
        lines.append(row["_text"].rstrip("\n"))
        lines.append("```")
    lines.append("")
    return "\n".join(lines)


def check_bundle(rows: list[dict[str, str]]) -> str:
    expected = build_bundle(rows)
    if not BUNDLE.is_file():
        raise Failure("NOTICE-BUNDLE.md is missing; run --write")
    actual = BUNDLE.read_text(encoding="utf-8")
    if actual != expected:
        raise Failure("NOTICE-BUNDLE.md is not the deterministic build output; run --write")
    digest = sha256_bytes(actual.encode("utf-8"))
    if not BUNDLE_SHA.is_file():
        raise Failure("NOTICE-BUNDLE.sha256 is missing; run --write")
    if BUNDLE_SHA.read_text(encoding="utf-8").strip() != f"{digest}  NOTICE-BUNDLE.md":
        raise Failure("NOTICE-BUNDLE.sha256 does not match NOTICE-BUNDLE.md")
    for text in REQUIRED_TEXT:
        if text not in actual:
            raise Failure(f"bundle is missing required notice text: {text!r}")
    return digest


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--check", action="store_true", help="verify manifest and bundle")
    group.add_argument("--write", action="store_true", help="regenerate bundle and its SHA-256")
    args = parser.parse_args()

    try:
        rows = read_manifest()
        verify_retained_licences(rows)
        verify_source_substrings(rows)
        if args.write:
            bundle = build_bundle(rows)
            BUNDLE.write_text(bundle, encoding="utf-8")
            digest = sha256_bytes(bundle.encode("utf-8"))
            BUNDLE_SHA.write_text(f"{digest}  NOTICE-BUNDLE.md\n", encoding="utf-8")
            print(f"wrote NOTICE-BUNDLE.md ({len(bundle)} bytes) sha256={digest}")
        digest = check_bundle(rows)
        print(
            f"OK: {len(rows)} notice files, all hashes and embedded substrings verified; "
            f"NOTICE-BUNDLE.md sha256={digest}"
        )
        return 0
    except Failure as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
