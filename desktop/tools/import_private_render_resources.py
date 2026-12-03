#!/usr/bin/env python3
"""Verify and import the frozen private render resources (INT-1501).

The disposition in ``render-intake/DISPOSITION.md`` authorises exactly:

* the 216 binary render resources listed in ``render-intake/pack-intake.tsv``
  (24 HDR environments and 192 authored surface maps; the 48 height maps are
  *not* in that list), and
* the two SELENE authoring catalogs
  ``assets/render/selene/materials/appearance-pack.json`` and
  ``assets/render/selene/scenes/shots.json``.

This tool refuses to copy anything else:

1. it pins the intake TSV by SHA-256 and the frozen source commit by tree hash;
2. it re-reads every source blob from the frozen commit and checks its SHA-256
   against the intake row *before* writing it;
3. it parses the frozen ``library_data.rs`` ``asset`` map and requires the key
   set to be exactly those 216 paths with the same published digests;
4. it verifies the two SELENE catalog Git blob ids and SHA-256 values;
5. it refuses to overwrite a destination tree containing unexpected paths;
6. it generates ``PRIVATE-RESOURCES.tsv``, the Rust adapter table and the
   provenance rows appended to ``desktop/SOURCES.tsv``.

Run from anywhere:

    python3 desktop/tools/import_private_render_resources.py \
        --source-repo /home/hyjing/Code/intgral/intcad \
        --intake /home/hyjing/Code/.superpowers/sdd/2026-12-03-int-1501-desktop-separated/render-intake/pack-intake.tsv \
        --write

Use ``--check`` instead of ``--write`` to verify without touching files.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

FROZEN_COMMIT = "70e6855475aa55906128f8b7fd022259fbf062a4"
FROZEN_TREE = "5c2a915b6ee47e796a4cbea62aa9178c3d11725f"
INTAKE_SHA256 = "e9ab998d246e8847e5eb5a453e16097c55848594d3cca4e3089736ac67e5b89a"
EXPECTED_ASSET_COUNT = 216

SELENE_CATALOGS = {
    "selene_appearances": {
        "path": "assets/render/selene/materials/appearance-pack.json",
        "git_blob_sha1": "8d01c248cb5861e025932a6c99c560cbc85a6292",
        "rights": "MIT OR Apache-2.0; frozen ATTRIBUTION.md row: original clean-room English appearance authoring data",
    },
    "selene_shots": {
        "path": "assets/render/selene/scenes/shots.json",
        "git_blob_sha1": "e3296419fba354878e0fbf8bb1cfa014046712f2",
        "rights": "MIT OR Apache-2.0; frozen ATTRIBUTION.md row: original shot, framing and staged-sequence authoring specification",
    },
}

NOTICE_PATHS = ["NOTICE", "LICENSE-MIT", "LICENSE-APACHE"]

# The frozen library_data.rs pins this relative path. The copied tree mirrors it
# under desktop/assets/render so the generated include_bytes! strings are the
# same authoring paths, only with a source-file-relative prefix.
RELATIVE_ASSET_ROOT = "../../../assets/render"

ASSET_ENTRY_RE = re.compile(
    r'"([A-Za-z0-9_-]+(?:/[A-Za-z0-9_-]+)?)"\s*=>\s*Some\(\('
    r'include_bytes!\(concat!\(env!\("CARGO_MANIFEST_DIR"\),\s*'
    r'"(/../../assets/render/[^"]+)"\)\),\s*"([0-9a-f]{64})"\)\),'
)
KEY_RE = re.compile(r"^(HDR-[0-9]{3}|SURF-[0-9]{3}/[a-z_]+)$")


class ImportRefused(Exception):
    pass


@dataclass(frozen=True)
class Asset:
    path: str
    key: str
    sha256: str
    git_blob_sha1: str
    rights: str


@dataclass(frozen=True)
class Notice:
    path: str
    sha256: str
    git_blob_sha1: str


def run_git(repo: Path, *args: str) -> bytes:
    completed = subprocess.run(
        ["git", "-C", str(repo), *args],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    if completed.returncode != 0:
        raise ImportRefused(
            f"git {' '.join(args)} failed in {repo}: {completed.stderr.decode('utf-8', 'replace').strip()}"
        )
    return completed.stdout


def git_blob(repo: Path, path: str) -> bytes:
    return run_git(repo, "cat-file", "blob", f"{FROZEN_COMMIT}:{path}")


def git_blob_sha1(repo: Path, path: str) -> str:
    return run_git(repo, "rev-parse", f"{FROZEN_COMMIT}:{path}").decode().strip()


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    hasher = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def require_repo(repo: Path) -> None:
    if not repo.is_dir():
        raise ImportRefused(f"source repository does not exist: {repo}")
    tree = run_git(repo, "rev-parse", f"{FROZEN_COMMIT}^{{tree}}").decode().strip()
    if tree != FROZEN_TREE:
        raise ImportRefused(f"frozen commit {FROZEN_COMMIT} has tree {tree}, expected {FROZEN_TREE}")


def parse_intake(path: Path) -> list[dict[str, str]]:
    if not path.is_file():
        raise ImportRefused(f"intake TSV does not exist: {path}")
    if sha256_file(path) != INTAKE_SHA256:
        raise ImportRefused(f"intake TSV {path} is not the pinned disposition input")
    lines = path.read_text(encoding="utf-8").splitlines()
    expected_header = "asset_path\tsha256\tplatform_status\trights_basis"
    if not lines or lines[0] != expected_header:
        raise ImportRefused(f"unexpected intake header: {lines[0] if lines else '<empty>'}")
    rows: list[dict[str, str]] = []
    for line_number, line in enumerate(lines[1:], start=2):
        if not line:
            raise ImportRefused(f"blank intake row at line {line_number}")
        fields = line.split("\t")
        if len(fields) != 4:
            raise ImportRefused(f"intake row {line_number} has {len(fields)} fields, expected 4")
        asset_path, digest, platform_status, rights = fields
        if not asset_path.startswith("assets/render/starter/"):
            raise ImportRefused(f"intake row {line_number} is outside the authorised starter tree: {asset_path}")
        if not re.fullmatch(r"[0-9a-f]{64}", digest):
            raise ImportRefused(f"intake row {line_number} has a malformed SHA-256: {digest}")
        if platform_status != "absent":
            raise ImportRefused(f"intake row {line_number} is not marked absent from Platform: {platform_status}")
        if "MIT OR Apache-2.0" not in rights:
            raise ImportRefused(f"intake row {line_number} lacks the MIT OR Apache-2.0 basis")
        rows.append({"path": asset_path, "sha256": digest, "rights": rights})
    if len(rows) != EXPECTED_ASSET_COUNT:
        raise ImportRefused(f"intake lists {len(rows)} assets, expected exactly {EXPECTED_ASSET_COUNT}")
    paths = [row["path"] for row in rows]
    if len(set(paths)) != len(paths):
        raise ImportRefused("intake lists duplicate asset paths")
    for row in rows:
        path = row["path"]
        if "/height." in path:
            raise ImportRefused(f"intake unexpectedly includes a height map: {path}")
    return rows


def parse_frozen_mapping(repo: Path) -> dict[str, tuple[str, str]]:
    source = git_blob(repo, "crates/engine/src/cmd/render/library_data.rs").decode("utf-8")
    mapping: dict[str, tuple[str, str]] = {}
    for match in ASSET_ENTRY_RE.finditer(source):
        key, manifest_path, digest = match.groups()
        path = manifest_path.removeprefix("/../../")
        if key in mapping:
            raise ImportRefused(f"frozen library_data.rs repeats key {key}")
        mapping[key] = (path, digest)
    if len(mapping) != EXPECTED_ASSET_COUNT:
        raise ImportRefused(
            f"frozen library_data.rs maps {len(mapping)} keys, expected exactly {EXPECTED_ASSET_COUNT}"
        )
    return mapping


def classify_key(key: str, path: str) -> str:
    if path.startswith("assets/render/starter/environments/exports/") and path.endswith(".hdr"):
        if not re.fullmatch(r"HDR-[0-9]{3}", key):
            raise ImportRefused(f"environment {path} has a non-HDR key {key}")
        return "hdr"
    if path.startswith("assets/render/starter/materials/exports/") and path.endswith(".png"):
        if not re.fullmatch(r"SURF-[0-9]{3}/[a-z_]+", key):
            raise ImportRefused(f"surface map {path} has a non-channel key {key}")
        return "texture"
    raise ImportRefused(f"asset {path} is outside the authorised starter exports")


def verify_assets(repo: Path, repo_root: Path, intake_rows: list[dict[str, str]], mapping: dict[str, tuple[str, str]]) -> list[Asset]:
    intake_by_path = {row["path"]: row for row in intake_rows}
    mapping_by_path = {path: (key, digest) for key, (path, digest) in mapping.items()}
    if set(intake_by_path) != set(mapping_by_path):
        missing = sorted(set(intake_by_path) - set(mapping_by_path))
        extra = sorted(set(mapping_by_path) - set(intake_by_path))
        raise ImportRefused(
            f"intake and frozen library_data.rs disagree: missing from engine={missing[:4]} extra={extra[:4]}"
        )
    assets: list[Asset] = []
    kinds = {"hdr": 0, "texture": 0}
    channels = set()
    for path in sorted(intake_by_path):
        key, mapping_digest = mapping_by_path[path]
        row = intake_by_path[path]
        if mapping_digest != row["sha256"]:
            raise ImportRefused(f"{path}: engine digest {mapping_digest} != intake digest {row['sha256']}")
        kind = classify_key(key, path)
        kinds[kind] += 1
        if kind == "texture":
            channels.add(key.split("/", 1)[1])
        data = git_blob(repo, path)
        actual = sha256_bytes(data)
        if actual != row["sha256"]:
            raise ImportRefused(f"{path}: source SHA-256 {actual} != intake {row['sha256']}")
        blob = git_blob_sha1(repo, path)
        assets.append(Asset(path, key, actual, blob, row["rights"]))
    if kinds != {"hdr": 24, "texture": 192}:
        raise ImportRefused(f"unexpected split: {kinds}")
    if channels != {"base_color", "metallic", "normal_open_gl", "roughness"}:
        raise ImportRefused(f"unexpected texture channels: {sorted(channels)}")
    if len({asset.key for asset in assets}) != len(assets):
        raise ImportRefused("asset keys are not unique")
    return assets


def verify_selene(repo: Path) -> tuple[dict[str, tuple[bytes, str, str]], dict[str, Notice]]:
    catalogs: dict[str, tuple[bytes, str, str]] = {}
    notices: dict[str, Notice] = {}
    for key, pinned in SELENE_CATALOGS.items():
        data = git_blob(repo, pinned["path"])
        blob = git_blob_sha1(repo, pinned["path"])
        if blob != pinned["git_blob_sha1"]:
            raise ImportRefused(f"{pinned['path']}: Git blob {blob} != disposition {pinned['git_blob_sha1']}")
        try:
            parsed = json.loads(data)
        except json.JSONDecodeError as error:
            raise ImportRefused(f"{pinned['path']}: invalid JSON: {error}") from error
        if not isinstance(parsed, dict) or "items" not in parsed:
            raise ImportRefused(f"{pinned['path']}: expected a top-level object with items")
        catalogs[key] = (data, sha256_bytes(data), blob)
    for path in NOTICE_PATHS:
        data = git_blob(repo, path)
        notices[path] = Notice(path, sha256_bytes(data), git_blob_sha1(repo, path))
    return catalogs, notices


def verify_platform_absent(platform: Path | None, assets: list[Asset]) -> None:
    if platform is None:
        return
    if not (platform / "crates/engine/Cargo.toml").is_file():
        raise ImportRefused(f"platform checkout {platform} does not look like the pinned Platform")
    for asset in assets:
        if (platform / asset.path).exists():
            raise ImportRefused(f"{asset.path} is present in the Platform pin, not absent")


def destination_relative(path: str) -> str:
    return path.removeprefix("assets/render/")


def expected_destination_paths(assets: list[Asset], catalogs: dict[str, tuple[bytes, str, str]], notices: dict[str, Notice]) -> set[str]:
    allowed = {destination_relative(asset.path) for asset in assets}
    allowed.update(destination_relative(pinned["path"]) for pinned in SELENE_CATALOGS.values())
    allowed.update(f"notices/{path}" for path in notices)
    allowed.update({"PRIVATE-RESOURCES.tsv", "PRIVATE-NOTICE.md"})
    return allowed


def check_destination_tree(destination_root: Path, allowed: set[str]) -> None:
    if not destination_root.exists():
        return
    for path in destination_root.rglob("*"):
        if not path.is_file():
            continue
        relative = path.relative_to(destination_root).as_posix()
        if relative not in allowed:
            raise ImportRefused(f"destination already contains an unauthorised file: {destination_root.parent / relative}")


def write_bytes(path: Path, data: bytes, mode: int = 0o644) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile("wb", dir=path.parent, delete=False) as handle:
        handle.write(data)
        temporary = Path(handle.name)
    os.chmod(temporary, mode)
    temporary.replace(path)


def rust_digest(digest: str) -> str:
    pairs = [f"0x{digest[index:index + 2]}" for index in range(0, 64, 2)]
    lines = ["            sha256: ["]
    for start in range(0, 32, 8):
        lines.append("                " + ", ".join(pairs[start:start + 8]) + ",")
    lines.append("            ],")
    return "\n".join(lines)


def include_path(path: str) -> str:
    return f"{RELATIVE_ASSET_ROOT}/{path.removeprefix('assets/render/')}"


def generate_rust(assets: list[Asset], catalogs: dict[str, tuple[bytes, str, str]]) -> str:
    lines = [
        "//! Generated by desktop/tools/import_private_render_resources.py; do not edit by hand.",
        "//!",
        f"//! Exactly {len(assets)} frozen binary render resources plus {len(catalogs)} SELENE",
        f"//! authoring catalogs, copied verbatim from {FROZEN_COMMIT}.",
        "//!",
        "//! This table is a private Client carrier. It is not connected to the pinned Platform",
        "//! Engine (see desktop/PRIVATE-RENDER-RESOURCES.md); no public export is implied.",
        "",
        "use crate::Entry;",
        "",
        "#[rustfmt::skip]",
        "pub(crate) static ASSETS: &[Entry<'static>] = &[",
    ]
    for asset in sorted(assets, key=lambda item: item.key):
        lines.extend(
            [
                "    Entry {",
                f'        key: "{asset.key}",',
                f'        bytes: include_bytes!("{include_path(asset.path)}"),',
                rust_digest(asset.sha256),
                "    },",
            ]
        )
    lines.extend(["", "];", "", "#[rustfmt::skip]", "pub(crate) static CATALOGS: &[Entry<'static>] = &["])
    for key in sorted(catalogs):
        data, digest, _blob = catalogs[key]
        path = SELENE_CATALOGS[key]["path"]
        lines.extend(
            [
                "    Entry {",
                f'        key: "{key}",',
                f'        bytes: include_bytes!("{include_path(path)}"),',
                rust_digest(digest),
                "    },",
            ]
        )
    lines.extend(["", "];", ""])
    return "\n".join(lines)


def generate_manifest(assets: list[Asset], catalogs: dict[str, tuple[bytes, str, str]]) -> str:
    lines = ["path\tkey\tsha256\tgit_blob_sha1\trights_basis"]
    for asset in sorted(assets, key=lambda item: item.path):
        lines.append(f"{asset.path}\t{asset.key}\t{asset.sha256}\t{asset.git_blob_sha1}\t{asset.rights}")
    for key in sorted(catalogs):
        data, digest, blob = catalogs[key]
        del data
        pinned = SELENE_CATALOGS[key]
        lines.append(f"{pinned['path']}\t{key}\t{digest}\t{blob}\t{pinned['rights']}")
    return "\n".join(lines) + "\n"


def generate_notice(catalogs: dict[str, tuple[bytes, str, str]], notices: dict[str, Notice]) -> str:
    catalog_rows = "\n".join(
        f"- `{SELENE_CATALOGS[key]['path']}` — {SELENE_CATALOGS[key]['rights']}; Git blob "
        f"`{catalogs[key][2]}`, SHA-256 `{catalogs[key][1]}`."
        for key in sorted(catalogs)
    )
    notice_rows = "\n".join(
        f"- `notices/{path}` — SHA-256 `{notices[path].sha256}`, Git blob `{notices[path].git_blob_sha1}`."
        for path in sorted(notices)
    )
    return f"""# Private render resource notice

These files are frozen first-party SolidCraft render authoring resources. They are
carried only in the private `intcad-client` desktop-separated workspace; they are not
exported to the public Platform and are not a runnable desktop by themselves.

## Scope

- The 216 binary resources listed in `PRIVATE-RESOURCES.tsv` (24 HDR environments and
  192 surface maps: base color, OpenGL normal, roughness and metallic). Each row
  records the authoring path, the frozen key, the SHA-256 and the frozen Git blob id.
- Two SELENE authoring catalogs:

{catalog_rows}

The 48 height maps, the other render catalogs, the SELENE native design, native fonts,
and every other referenced payload are **not** included.

## Attribution and licence

All 218 assets are `SolidCraft contributors`, `MIT OR Apache-2.0`. The frozen
`ATTRIBUTION.md` rows describe the 216 maps as original authored data (analytic
relative-radiance HDR exports and authored surface maps) and the two catalogs as
original clean-room appearance/shot authoring data. The upstream copyright and
licence notice is carried verbatim at:

{notice_rows}

The frozen SELENE `licenses/UFL.txt` covers fonts in the separately pinned native
design, which is not imported here; it is therefore not reproduced for these two
JSON catalogs.

Source: frozen desktop commit `{FROZEN_COMMIT}` (tree `{FROZEN_TREE}`).
Intake: `pack-intake.tsv` SHA-256 `{INTAKE_SHA256}`.
"""


def append_sources(sources: Path, assets: list[Asset], catalogs: dict[str, tuple[bytes, str, str]], notices: dict[str, Notice]) -> None:
    text = sources.read_text(encoding="utf-8")
    existing = {line.split("\t", 1)[0] for line in text.splitlines()[1:] if line}
    rows: list[str] = []
    for asset in sorted(assets, key=lambda item: item.path):
        if asset.path in existing:
            continue
        rows.append(f"{asset.path}\t{asset.sha256}\t{asset.sha256}\tverbatim-private-asset\t{asset.rights}")
    for key in sorted(catalogs):
        pinned = SELENE_CATALOGS[key]
        if pinned["path"] in existing:
            continue
        rows.append(
            f"{pinned['path']}\t{catalogs[key][1]}\t{catalogs[key][1]}\tverbatim-private-catalog\t{pinned['rights']}"
        )
    for path in sorted(notices):
        if path in existing:
            continue
        rows.append(
            f"{path}\t{notices[path].sha256}\t{notices[path].sha256}\tverbatim-notice\t"
            "upstream SolidCraft NOTICE/licence text; MIT OR Apache-2.0"
        )
    if not rows:
        return
    if not text.endswith("\n"):
        text += "\n"
    write_bytes(sources, (text + "\n".join(rows) + "\n").encode())


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--source-repo", type=Path, required=True, help="git repository holding the frozen commit")
    parser.add_argument("--intake", type=Path, required=True, help="render-intake/pack-intake.tsv")
    parser.add_argument("--platform-checkout", type=Path, default=None, help="optional pinned Platform checkout for absence checks")
    parser.add_argument("--write", action="store_true", help="write assets, generated table, manifest and notices")
    parser.add_argument("--check", action="store_true", help="verify only; do not write")
    args = parser.parse_args()
    if not (args.write or args.check):
        parser.error("choose --write or --check")
    if args.write and args.check:
        parser.error("--write and --check are mutually exclusive")

    desktop = Path(__file__).resolve().parent.parent
    destination = desktop / "assets/render"
    generated = desktop / "crates/render-resources/src/generated.rs"
    sources = desktop / "SOURCES.tsv"

    require_repo(args.source_repo)
    intake_rows = parse_intake(args.intake)
    mapping = parse_frozen_mapping(args.source_repo)
    assets = verify_assets(args.source_repo, args.source_repo, intake_rows, mapping)
    catalogs, notices = verify_selene(args.source_repo)
    verify_platform_absent(args.platform_checkout, assets)
    print(
        f"verified {len(assets)} assets ({sum(len(git_blob(args.source_repo, a.path)) for a in assets)} bytes), "
        f"{len(catalogs)} SELENE catalogs and {len(notices)} notices"
    )
    print(f"asset source digests: all {len(intake_rows)} match intake {INTAKE_SHA256}")

    if args.check:
        return 0

    allowed = expected_destination_paths(assets, catalogs, notices)
    check_destination_tree(destination, allowed)
    for asset in assets:
        write_bytes(destination / destination_relative(asset.path), git_blob(args.source_repo, asset.path))
    for key in sorted(catalogs):
        pinned = SELENE_CATALOGS[key]
        write_bytes(destination / destination_relative(pinned["path"]), git_blob(args.source_repo, pinned["path"]))
    for path in sorted(notices):
        write_bytes(destination / "notices" / path, git_blob(args.source_repo, path))
    write_bytes(destination / "PRIVATE-RESOURCES.tsv", generate_manifest(assets, catalogs).encode())
    write_bytes(destination / "PRIVATE-NOTICE.md", generate_notice(catalogs, notices).encode())
    write_bytes(generated, generate_rust(assets, catalogs).encode())
    append_sources(sources, assets, catalogs, notices)
    print(f"copied {len(assets)} assets and {len(catalogs)} catalogs -> {destination}")
    print(f"wrote {generated.relative_to(desktop)} and updated {sources.name}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except ImportRefused as error:
        print(f"REFUSED: {error}", file=sys.stderr)
        sys.exit(1)
