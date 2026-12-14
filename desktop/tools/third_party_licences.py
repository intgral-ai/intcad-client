#!/usr/bin/env python3
"""Write THIRD-PARTY-LICENSES.txt for the Intcad desktop workspace.

The file covers every crate built into the shipped programs: the `solidcraft`
package (binary `intcad`) and the `solidcraft-cli` package (binary
`intcad-cli`). It is a port of the v0.1.3 Platform `cargo xtask licences`
generator: walk the `cargo metadata` resolve graph from those two roots, read
each crate's own licence files from its source directory, group identical
texts, and print one section per distinct text. A nested git crate falls back
to the licence files at the `.git` boundary of its pinned checkout, and fails
if that boundary is missing; `epaint_default_fonts` contributes the font
notices it ships in `fonts/`.

Unlike the original, a crate whose licence text cannot be found is an error
unless it has an explicit, reviewed entry in EXCEPTIONS. Cargo's dependency
graph cannot point at a licence file that the published package did not ship,
so those entries record the Cargo.toml licence expression and why no text is
available. A dependency update that introduces a new unlicensed crate (or a new
version of one) fails the run until the table is reviewed again.

The header names LICENSE-MIT, LICENSE-APACHE and NOTICE because release
packages stage those flat names beside this file in share/doc/intcad/, taken
from desktop/assets/render/notices/{LICENSE-MIT,LICENSE-APACHE,NOTICE} (the
upstream SolidCraft texts; the first two equal Platform's root files). The
generated file describes the installed package, not the source tree layout.

Usage:
    python3 desktop/tools/third_party_licences.py
    python3 desktop/tools/third_party_licences.py --check
    python3 desktop/tools/third_party_licences.py --manifest-path desktop/Cargo.toml
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from collections import deque
from pathlib import Path

FILE = "THIRD-PARTY-LICENSES.txt"
ROOTS = ("solidcraft", "solidcraft-cli")
LICENCE_PREFIXES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT")

# crates.io packages that ship their licence/notice files in a subdirectory.
# epaint_default_fonts is embedded by egui and its notices are the Hack, OFL,
# UFL and emoji licence texts used by the bundled faces.
NOTICE_FILES: dict[tuple[str, str], tuple[str, ...]] = {
    ("epaint_default_fonts", "0.36.2"): (
        "fonts/Hack-Regular.txt",
        "fonts/OFL.txt",
        "fonts/UFL.txt",
        "fonts/emoji-icon-font-mit-license.txt",
    ),
}

# The crates.io index the locked registry packages come from.
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"

# Crates whose package directory has no licence file, reviewed for the graph
# pinned in desktop/Cargo.lock. Keys bind name, version and the locked source
# (the registry index or git URL+rev), so a lock move or source change reopens
# the review. The value records why no text is available; the generated file
# names the crate and its Cargo.toml licence expression. Add or remove entries
# only after checking the package archive or git checkout again.
EXCEPTIONS: dict[tuple[str, str, str], str] = {
    ("accesskit", "0.24.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("accesskit_atspi_common", "0.18.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("accesskit_consumer", "0.35.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("accesskit_consumer", "0.36.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("accesskit_consumer", "0.38.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("accesskit_unix", "0.21.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("accesskit_windows", "0.32.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("accesskit_winit", "0.32.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Apache-2.0.",
    ("block2", "0.5.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("block2", "0.6.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("cadmpeg-codec-freecad", "0.6.7", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Apache-2.0.",
    ("cadmpeg-codec-rhino", "0.6.7", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Apache-2.0.",
    ("cadmpeg-codec-step", "0.6.7", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Apache-2.0.",
    ("cadmpeg-container", "0.6.7", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Apache-2.0.",
    ("cadmpeg-core", "0.6.7", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Apache-2.0.",
    ("cadmpeg-ir", "0.6.7", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Apache-2.0.",
    ("cadmpeg-registry", "0.6.7", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Apache-2.0.",
    ("clipboard-win", "5.4.3", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares BSL-1.0.",
    ("dispatch", "0.2.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("dispatch2", "0.3.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Zlib OR Apache-2.0 OR MIT.",
    ("ecolor", "0.36.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("eframe", "0.36.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("egui", "0.36.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("egui_glow", "0.36.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("emath", "0.36.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("epaint", "0.36.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("gl_generator", "0.14.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Apache-2.0.",
    ("jni", "0.22.4", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("jni-macros", "0.22.4", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("jni-sys-macros", "0.4.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("khronos_api", "3.1.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Apache-2.0.",
    ("ndk", "0.9.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("ndk-context", "0.1.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("ndk-sys", "0.6.0+11769913", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("objc-sys", "0.3.5", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2", "0.5.3", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2", "0.6.5", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-app-kit", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-app-kit", "0.3.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Zlib OR Apache-2.0 OR MIT.",
    ("objc2-cloud-kit", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-contacts", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-core-data", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-core-foundation", "0.3.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Zlib OR Apache-2.0 OR MIT.",
    ("objc2-core-graphics", "0.3.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Zlib OR Apache-2.0 OR MIT.",
    ("objc2-core-image", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-core-location", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-encode", "4.1.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-exception-helper", "0.1.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Zlib OR Apache-2.0 OR MIT.",
    ("objc2-foundation", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-foundation", "0.3.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-io-surface", "0.3.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Zlib OR Apache-2.0 OR MIT.",
    ("objc2-link-presentation", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-metal", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-metal", "0.3.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Zlib OR Apache-2.0 OR MIT.",
    ("objc2-quartz-core", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-quartz-core", "0.3.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Zlib OR Apache-2.0 OR MIT.",
    ("objc2-symbols", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-ui-kit", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-ui-kit", "0.3.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Zlib OR Apache-2.0 OR MIT.",
    ("objc2-uniform-type-identifiers", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-user-notifications", "0.2.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("objc2-web-kit", "0.3.2", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Zlib OR Apache-2.0 OR MIT.",
    ("profiling", "1.0.18", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("r-efi", "5.3.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0 OR LGPL-2.1-or-later.",
    ("r-efi", "6.0.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0 OR LGPL-2.1-or-later.",
    ("rustls-platform-verifier-android", "0.2.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT OR Apache-2.0.",
    ("selectors", "0.41.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MPL-2.0.",
    ("spirv", "0.4.0+sdk-1.4.341.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares Apache-2.0.",
    ("webview2-com", "0.39.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("webview2-com-macros", "0.8.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("webview2-com-sys", "0.39.1", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT.",
    ("winapi-i686-pc-windows-gnu", "0.4.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT/Apache-2.0.",
    ("winapi-x86_64-pc-windows-gnu", "0.4.0", REGISTRY): "The crates.io package ships no licence file; Cargo.toml declares MIT/Apache-2.0.",
}
class LicenceError(Exception):
    """The dependency graph could not be turned into a complete licence text."""


def read_text(path: Path) -> str | None:
    """A licence text with CRLF normalised and surrounding whitespace removed."""
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return None
    text = text.replace("\r\n", "\n").strip()
    return text or None


def licence_files(directory: Path, package: dict) -> list[str]:
    """The licence texts at the top of a crate package, in file-name order.

    Mirrors the original generator: regular files whose upper-cased name starts
    with LICENSE, LICENCE, COPYING, NOTICE, UNLICENSE or COPYRIGHT, plus the
    package's Cargo.toml `license_file` entry. CRLF becomes LF, the text is
    trimmed, and empty or non-UTF-8 files are skipped.
    """
    names: set[str] = set()
    try:
        with os.scandir(directory) as entries:
            for entry in entries:
                upper = entry.name.upper()
                if entry.is_file() and upper.startswith(LICENCE_PREFIXES):
                    names.add(entry.name)
    except FileNotFoundError:
        pass
    license_file = package.get("license_file")
    if license_file:
        names.add(license_file)

    texts: list[str] = []
    for name in sorted(names):
        text = read_text(directory / name)
        if text:
            texts.append(text)
    return texts


def checkout_root(directory: Path) -> Path | None:
    """The `.git` boundary of the cargo git checkout containing a crate manifest.

    Cargo's checkouts under `$CARGO_HOME/git/checkouts/<repo>-<hash>/<rev>/`
    carry a `.git` entry at the root. An intermediate workspace manifest is not
    a checkout boundary and must not stop the search.
    """
    current = directory
    while True:
        if (current / ".git").exists():
            return current
        if current.parent == current:
            return None
        current = current.parent


def licence_texts(directory: Path, package: dict) -> list[str]:
    """The licence texts for one crate, including its documented special cases.

    A git crate nested below its checkout root has no licence files of its own;
    the pinned repository carries them at the root. Those texts are associated
    with the nested crate, as the release ships the repository's licence terms.
    """
    texts = licence_files(directory, package)
    name = package.get("name", "")
    version = package.get("version", "")

    for relative in NOTICE_FILES.get((name, version), ()):
        text = read_text(directory / relative)
        if text is None:
            raise LicenceError(f"{name} {version}: missing notice file {relative}")
        texts.append(text)

    if not texts and (package.get("source") or "").startswith("git+"):
        root = checkout_root(directory)
        if root is None:
            raise LicenceError(
                f"{name} {version}: no .git checkout boundary found above {directory}; "
                "cannot locate the repository's licence files"
            )
        if root != directory:
            texts.extend(licence_files(root, {}))
    return texts


def reachable(metadata: dict) -> list[dict]:
    """The non-workspace crates reachable from the shipped programs.

    Follows normal and build dependencies on every target, as release notices
    cover both the linked code and the build tooling, but not dev-only
    dependencies. Workspace members other than the two roots are skipped from
    the result, matching the original generator.
    """
    packages = {package["id"]: package for package in metadata.get("packages", [])}
    nodes = {node["id"]: node for node in (metadata.get("resolve") or {}).get("nodes", [])}
    members = set(metadata.get("workspace_members", []))

    queue = deque(
        sorted(
            package["id"]
            for package in packages.values()
            if package["id"] in members and package.get("name") in ROOTS
        )
    )
    if not queue:
        raise LicenceError("cargo metadata has no solidcraft or solidcraft-cli workspace member")

    seen: set[str] = set()
    while queue:
        package_id = queue.popleft()
        if package_id in seen:
            continue
        seen.add(package_id)
        for dependency in nodes.get(package_id, {}).get("deps", []):
            included = any(kind.get("kind") in (None, "build") for kind in dependency.get("dep_kinds", []))
            if included and dependency.get("pkg"):
                queue.append(dependency["pkg"])

    crates = []
    for package_id in seen:
        package = packages.get(package_id)
        if package is None or package_id in members:
            continue
        directory = Path(package.get("manifest_path", "")).parent
        crates.append(
            {
                "name": package.get("name", ""),
                "version": package.get("version", ""),
                "license": package.get("license") or "",
                "repository": package.get("repository") or "",
                "source": package.get("source") or "",
                "files": licence_texts(directory, package),
            }
        )
    crates.sort(key=lambda crate: (crate["name"], crate["version"]))
    return crates


def wrap(text: str, width: int = 100) -> str:
    """Wrap a long crate list at `width` columns, as the original does."""
    out = ""
    column = 0
    for word in text.split(" "):
        if column > 0 and column + len(word) + 1 > width:
            out += "\n"
            column = 0
        elif column > 0:
            out += " "
            column += 1
        out += word
        column += len(word)
    return out


def crate_key(crate: dict) -> tuple[str, str, str]:
    """The locked identity an exception must name: name, version and source."""
    return (crate["name"], crate["version"], crate["source"])


def render(crates: list[dict], exceptions: dict[tuple[str, str, str], str]) -> str:
    """Render the complete licence text; fail on an unreviewed missing text."""
    missing = [crate for crate in crates if not crate["files"] and crate_key(crate) not in exceptions]
    if missing:
        lines = [
            f"{crate['name']} {crate['version']} ({crate['license'] or 'no Cargo.toml licence'}) "
            f"[{crate['source'] or 'path'}]"
            for crate in missing
        ]
        raise LicenceError(
            "no licence text found for these crates; review the package and add each to EXCEPTIONS "
            "with a reason:\n  " + "\n  ".join(lines)
        )
    for (name, version, source), reason in exceptions.items():
        if not reason.strip():
            raise LicenceError(f"EXCEPTIONS entry {name} {version} [{source or 'path'}] has no reason")

    rule = "=" * 80
    out = (
        "Third-party software in Intcad\n\n"
        f"Intcad (the desktop app and intcad-cli) is built from the {len(crates)} crates below.\n"
        "Generated by `desktop/tools/third_party_licences.py` from Cargo.lock and the crates' own licence files.\n"
        "Intcad's product attribution is in PRODUCT-ATTRIBUTION.txt; the MIT and Apache-2.0 licence texts\n"
        "are in LICENSE-MIT and LICENSE-APACHE, and NOTICE.\n\n"
    )
    for crate in crates:
        license_expression = crate["license"] or "see its licence file"
        out += f"{crate['name']} {crate['version']}  ({license_expression})\n"

    # One copy of each distinct licence text, with the crates it covers.
    by_text: dict[str, list[str]] = {}
    for crate in crates:
        for text in crate["files"]:
            by_text.setdefault(text, []).append(f"{crate['name']} {crate['version']}")
    sections = sorted(((names, text) for text, names in by_text.items()), key=lambda item: (item[0], item[1]))
    for names, text in sections:
        out += f"\n{rule}\n{wrap(', '.join(names))}\n{rule}\n\n{text}\n"

    without = [crate for crate in crates if not crate["files"]]
    if without:
        out += (
            f"\n{rule}\n"
            "Crates whose package carries no licence file (their licence expression is in Cargo.toml; the MIT and\n"
            "Apache-2.0 texts are as in Intcad's LICENSE-MIT and LICENSE-APACHE)\n"
            f"{rule}\n\n"
        )
        for crate in without:
            repository = f" ({crate['repository']})" if crate["repository"] else ""
            out += f"{crate['name']} {crate['version']}: {crate['license']}{repository}\n"
    return out


def read_metadata(manifest_path: Path) -> dict:
    """Run `cargo metadata` for the workspace, pinned to Cargo.lock."""
    command = [
        os.environ.get("CARGO", "cargo"),
        "metadata",
        "--format-version",
        "1",
        "--locked",
        "--manifest-path",
        str(manifest_path),
    ]
    try:
        result = subprocess.run(command, capture_output=True, text=True)
    except OSError as error:
        raise LicenceError(f"cargo metadata: {error}") from error
    if result.returncode != 0:
        raise LicenceError(f"cargo metadata failed:\n{result.stderr}")
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise LicenceError(f"cargo metadata JSON: {error}") from error


def matches(path: Path, text: str) -> bool:
    """Whether the checked-in file is exactly the generated UTF-8 bytes."""
    try:
        return path.read_bytes() == text.encode("utf-8")
    except OSError:
        return False


def generate(manifest_path: Path, exceptions: dict[tuple[str, str, str], str] | None = None) -> str:
    metadata = read_metadata(manifest_path)
    return render(reachable(metadata), EXCEPTIONS if exceptions is None else exceptions)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Write Intcad's THIRD-PARTY-LICENSES.txt.")
    parser.add_argument("--check", action="store_true", help="fail if the checked-in file differs")
    parser.add_argument(
        "--manifest-path",
        type=Path,
        default=Path(__file__).resolve().parents[1] / "Cargo.toml",
        help="workspace Cargo.toml (default: desktop/Cargo.toml)",
    )
    arguments = parser.parse_args(argv)
    manifest_path = arguments.manifest_path.resolve()
    output_path = manifest_path.parent / FILE

    try:
        text = generate(manifest_path)
    except LicenceError as error:
        print(f"licences: {error}", file=sys.stderr)
        return 1

    if arguments.check:
        if not matches(output_path, text):
            print(f"licences: {output_path} is out of date; run desktop/tools/third_party_licences.py", file=sys.stderr)
            return 1
        print(f"licences: {output_path} is up to date")
        return 0

    output_path.write_text(text, encoding="utf-8", newline="\n")
    print(f"licences: wrote {output_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
