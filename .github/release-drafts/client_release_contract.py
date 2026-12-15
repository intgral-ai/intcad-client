"""Strict local verifier for the versioned eight-format Client release contract.

The contract is a data-only table; this module checks consistency between it, an
untrusted release inventory and independently supplied release expectations.

One row carries a supplemental file: the Flatpak bundles Git, so the release
that publishes it must publish Git's GPL-2.0 corresponding source beside it,
the exact archive the tool lock's ``git-source`` entry pins
(``check_supplemental_source``). No other supplemental file is accepted.
``required_supplemental`` names the files a release of given formats must
carry: the archive with the Flatpak, and nothing without it.

It deliberately checks no remote origin, signer identity, artifact bytes, package
installation, upgrade result or publishing approval. A passing call is not trust
or release proof, and no package was built, installed, upgraded or published by
these tests.
"""
from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from typing import Any, NoReturn

_SCHEMA_VERSION = 1
_CONTRACT_KIND = "intcad-client-release-formats"
_INVENTORY_KIND = "intcad-client-release-inventory"

# The exact Rust targets and formats approved by the design. Supplemental files
# are not formats and never enter these sets.
_WINDOWS = "x86_64-pc-windows-msvc"
_MACOS = "aarch64-apple-darwin"
_LINUX = "x86_64-unknown-linux-gnu"
_SUPPORTED_IDENTITIES = frozenset(
    {
        (_WINDOWS, "msi"),
        (_MACOS, "dmg"),
        (_LINUX, "deb"),
        (_LINUX, "rpm"),
        (_LINUX, "arch"),
        (_LINUX, "flatpak"),
        (_LINUX, "appimage"),
        (_LINUX, "tar.gz"),
    }
)
_SUPPORTED_TARGETS = frozenset(target for target, _ in _SUPPORTED_IDENTITIES)
_SUPPORTED_FORMATS = frozenset(format_ for _, format_ in _SUPPORTED_IDENTITIES)

# Canonical versioned package naming rules derived from the old producers. The
# macOS entry is ARM64 only: no Intel or universal alias is derivable.
_TARGET_SLUGS = {
    _WINDOWS: "windows-x64",
    _MACOS: "macos-aarch64",
    _LINUX: "linux-x86_64",
}
_FORMAT_SUFFIXES = {
    "msi": ".msi",
    "dmg": ".dmg",
    "deb": ".deb",
    "rpm": ".rpm",
    "arch": ".pkg.tar.zst",
    "flatpak": ".flatpak",
    "appimage": ".AppImage",
    "tar.gz": ".tar.gz",
}

# Install, launch and upgrade/recovery lifecycle evidence are required per row.
_REQUIRED_EVIDENCE = frozenset({"install", "launch", "upgrade"})

_CONTRACT_KEYS = frozenset({"schemaVersion", "kind", "formats"})
_CONTRACT_ROW_KEYS = frozenset({"target", "format", "asset", "supplemental"})
_SUPPLEMENTAL_KEYS = frozenset({"name", "bytes", "sha256"})
# The one row with a supplemental file, and its name: Git's release archive.
_SOURCE_ROW = (_LINUX, "flatpak")
_GIT_SOURCE = re.compile(r"git-[0-9]+\.[0-9]+\.[0-9]+\.tar\.xz")
_GIT_SOURCE_TOOL = "git-source"
_INVENTORY_KEYS = frozenset(
    {
        "schemaVersion",
        "kind",
        "contractSha256",
        "qualificationSha256",
        "version",
        "sourceRevision",
        "runId",
        "runAttempt",
        "rows",
    }
)
_INVENTORY_ROW_KEYS = frozenset(
    {
        "target",
        "format",
        "sourceBinarySha256",
        "transportArchive",
        "asset",
        "evidence",
    }
)
_ARCHIVE_KEYS = frozenset({"name", "sha256"})
_ASSET_KEYS = frozenset({"name", "sha256"})
_EVIDENCE_KEYS = frozenset({"kind", "assetSha256"})

_VERSION_NUMBER = r"(?:0|[1-9][0-9]*)"
_PRERELEASE_ID = r"(?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*)"
_VERSION = re.compile(
    rf"{_VERSION_NUMBER}\.{_VERSION_NUMBER}\.{_VERSION_NUMBER}"
    rf"(?:-({_PRERELEASE_ID}(?:\.{_PRERELEASE_ID})*))?$"
)
_HEX40 = re.compile(r"[0-9a-f]{40}")
_SHA256 = re.compile(r"sha256:[0-9a-f]{64}")
_ASSET_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+-]{0,254}")
_VERSION_MARKER = "{version}"


class ReleaseContractError(ValueError):
    """A fail-closed contract, inventory or expectation refusal."""


def _require(condition: object, message: str) -> None:
    if not condition:
        raise ReleaseContractError(message)


def _object(value: object, label: str) -> None:
    _require(type(value) is dict, f"{label} must be a JSON object")


def _positive_int(value: object, label: str) -> None:
    _require(type(value) is int and value > 0, f"{label} must be a positive integer")


def _source_sha(value: object, label: str) -> None:
    _require(
        type(value) is str and _HEX40.fullmatch(value) is not None,
        f"{label} must be a full lowercase commit SHA",
    )


def _digest(value: object, label: str) -> None:
    _require(
        type(value) is str and _SHA256.fullmatch(value) is not None,
        f"{label} must be a sha256 digest",
    )


def _version(value: object, label: str) -> None:
    _require(
        type(value) is str and _VERSION.fullmatch(value) is not None,
        f"{label} must be a SemVer version without build metadata",
    )


def _plain_name(value: object, label: str) -> None:
    _require(
        type(value) is str
        and _ASSET_NAME.fullmatch(value) is not None
        and value not in {".", ".."},
        f"{label} must be a plain basename without wildcards",
    )


def _reject_constant(token: str) -> NoReturn:
    raise ReleaseContractError(f"non-finite JSON number is not allowed: {token}")


def _unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    value: dict[str, Any] = {}
    for key, item in pairs:
        if key in value:
            raise ReleaseContractError(f"duplicate JSON object key: {key}")
        value[key] = item
    return value


def _parse_json(raw: bytes, label: str) -> dict[str, Any]:
    _require(type(raw) is bytes, f"{label} must be bytes")
    try:
        data = json.loads(
            raw,
            object_pairs_hook=_unique_object,
            parse_constant=_reject_constant,
        )
    except ReleaseContractError:
        raise
    except (UnicodeDecodeError, ValueError, TypeError, RecursionError) as error:
        raise ReleaseContractError(f"{label} is not valid JSON") from error
    _object(data, label)
    return data


def _asset_template(value: object, label: str) -> str:
    _require(type(value) is str, f"{label} must be a string")
    _require(value.count(_VERSION_MARKER) == 1, f"{label} must contain exactly one version marker")
    _require(
        value.count("{") == 1 and value.count("}") == 1,
        f"{label} must not contain another brace or an unrestricted pattern",
    )
    left, right = value.split(_VERSION_MARKER)
    rendered = left + "0.0.0" + right
    _require(
        _ASSET_NAME.fullmatch(rendered) is not None,
        f"{label} must be a plain versioned asset basename without wildcards",
    )
    return value


def _canonical_template(identity: tuple[str, str]) -> str:
    target, format_ = identity
    return (
        "intcad-"
        + _VERSION_MARKER
        + "-"
        + _TARGET_SLUGS[target]
        + _FORMAT_SUFFIXES[format_]
    )


def _render(template: str, version: str) -> str:
    return template.replace(_VERSION_MARKER, version)


def _identity(target: object, format_: object, label: str) -> tuple[str, str]:
    _require(type(target) is str, f"{label} target must be a string")
    _require(type(format_) is str, f"{label} format must be a string")
    _require(
        target in _SUPPORTED_TARGETS,
        f"{label} target is not one of the supported Rust targets",
    )
    _require(
        format_ in _SUPPORTED_FORMATS,
        f"{label} format is not one of the supported package formats",
    )
    identity = (target, format_)
    _require(
        identity in _SUPPORTED_IDENTITIES,
        f"{label} target/format identity is unsupported",
    )
    return identity


@dataclass(frozen=True)
class Supplemental:
    """A file published beside one format's package, pinned by size and digest."""

    name: str
    bytes: int
    sha256: str

    def __post_init__(self) -> None:
        _require(
            type(self.name) is str and _GIT_SOURCE.fullmatch(self.name) is not None,
            "a supplemental file must be Git's source archive git-<x.y.z>.tar.xz",
        )
        _require(
            type(self.bytes) is int and self.bytes > 0,
            "a supplemental file size must be a positive integer",
        )
        _require(
            type(self.sha256) is str and _SHA256.fullmatch(self.sha256) is not None,
            "a supplemental file digest must be a sha256 digest",
        )


def _check_supplemental(identity: tuple[str, str], supplemental: object, label: str) -> None:
    """Only the Flatpak row has a supplemental file: exactly Git's source archive."""
    _require(type(supplemental) is tuple, f"{label} supplemental must be a tuple")
    if identity == _SOURCE_ROW:
        _require(
            len(supplemental) == 1 and isinstance(supplemental[0], Supplemental),
            f"{label} supplemental must be exactly Git's source archive",
        )
        Supplemental.__post_init__(supplemental[0])
    else:
        _require(
            supplemental == (),
            f"{label} supplemental files are denied for this format",
        )


@dataclass(frozen=True)
class FormatRow:
    """One approved ``(Rust target, major format)`` identity in the contract."""

    target: str
    format: str
    asset: str
    supplemental: tuple[Supplemental, ...]

    def __post_init__(self) -> None:
        identity = _identity(self.target, self.format, "contract row")
        _asset_template(self.asset, "contract row asset")
        _require(
            self.asset == _canonical_template((self.target, self.format)),
            "contract row asset is not the canonical versioned name",
        )
        _check_supplemental(identity, self.supplemental, "contract row")


@dataclass(frozen=True)
class Contract:
    """A loaded contract table plus the SHA-256 of the exact bytes loaded.

    The intended construction path is :func:`load_contract`. ``check_inventory``
    revalidates the rows it receives, so a manually built ``Contract`` cannot
    authorize an inventory by matching a digest alone.
    """

    rows: tuple[FormatRow, ...]
    sha256: str

    @property
    def identities(self) -> frozenset[tuple[str, str]]:
        return frozenset((row.target, row.format) for row in self.rows)


def _contract_rows(contract: Contract) -> dict[tuple[str, str], FormatRow]:
    _require(isinstance(contract, Contract), "a loaded release contract is required")
    _require(type(contract.rows) is tuple, "contract rows must be a tuple")
    _digest(contract.sha256, "contract digest")
    _require(
        len(contract.rows) == len(_SUPPORTED_IDENTITIES),
        "contract must declare exactly eight formats",
    )
    rows: dict[tuple[str, str], FormatRow] = {}
    for index, row in enumerate(contract.rows):
        _require(isinstance(row, FormatRow), f"contract rows[{index}] must be a FormatRow")
        identity = _identity(row.target, row.format, f"contract rows[{index}]")
        _require(
            identity not in rows,
            f"contract rows[{index}] duplicates the {identity[0]}/{identity[1]} identity",
        )
        _asset_template(row.asset, f"contract rows[{index}] asset")
        _require(
            row.asset == _canonical_template(identity),
            f"contract rows[{index}] asset is not the canonical versioned name",
        )
        _check_supplemental(identity, row.supplemental, f"contract rows[{index}]")
        rows[identity] = row
    _require(
        set(rows) == set(_SUPPORTED_IDENTITIES),
        "contract does not declare exactly the supported target and format identities",
    )
    return rows


def load_contract(raw: bytes) -> Contract:
    """Parse and validate the versioned release contract, or raise.

    This validates contract shape, canonical identities and that the only
    supplemental file is the Flatpak row's Git source archive, named and
    pinned by size and digest. ``check_supplemental_source`` ties that pin to
    the tool lock. It does not establish that any named asset exists or that
    a publisher will produce it.
    """
    data = _parse_json(raw, "contract")
    _require(set(data) == _CONTRACT_KEYS, "contract has missing or unknown fields")
    _require(
        type(data["schemaVersion"]) is int
        and data["schemaVersion"] == _SCHEMA_VERSION,
        "contract schema version is not supported",
    )
    _require(
        data["kind"] == _CONTRACT_KIND,
        "contract is not an eight-format Client release contract",
    )
    _require(type(data["formats"]) is list, "contract formats must be a list")
    _require(len(data["formats"]) == len(_SUPPORTED_IDENTITIES), "contract must declare exactly eight formats")

    rows: list[FormatRow] = []
    seen: set[tuple[str, str]] = set()
    for index, item in enumerate(data["formats"]):
        label = f"contract formats[{index}]"
        _object(item, label)
        _require(set(item) == _CONTRACT_ROW_KEYS, f"{label} has missing or unknown fields")
        identity = _identity(item["target"], item["format"], label)
        _require(identity not in seen, f"{label} duplicates the {identity[0]}/{identity[1]} identity")
        asset = _asset_template(item["asset"], f"{label} asset")
        _require(
            asset == _canonical_template(identity),
            f"{label} asset is not the canonical versioned name",
        )
        _require(
            type(item["supplemental"]) is list,
            f"{label} supplemental must be a list",
        )
        supplemental = []
        for entry in item["supplemental"]:
            _require(
                type(entry) is dict and set(entry) == _SUPPLEMENTAL_KEYS,
                f"{label} supplemental entry must name a file, its bytes and sha256",
            )
            supplemental.append(Supplemental(entry["name"], entry["bytes"], entry["sha256"]))
        _check_supplemental(identity, tuple(supplemental), label)
        seen.add(identity)
        rows.append(FormatRow(identity[0], identity[1], asset, tuple(supplemental)))

    _require(
        seen == set(_SUPPORTED_IDENTITIES),
        "contract does not declare exactly the supported target and format identities",
    )
    return Contract(tuple(rows), "sha256:" + hashlib.sha256(raw).hexdigest())


@dataclass(frozen=True)
class ExpectedAsset:
    """An independently expected final package and transport archive identity."""

    target: str
    format: str
    name: str
    sha256: str
    archive_name: str
    archive_sha256: str
    source_binary_sha256: str

    def __post_init__(self) -> None:
        _identity(self.target, self.format, "expected asset")
        _require(type(self.name) is str, "expected asset name must be a string")
        _digest(self.sha256, "expected asset digest")
        _plain_name(self.archive_name, "expected transport archive name")
        _digest(self.archive_sha256, "expected transport archive digest")
        _digest(self.source_binary_sha256, "expected source binary digest")


@dataclass(frozen=True)
class ExpectedRelease:
    """Independently supplied release identity and final asset expectations.

    The caller owns these values. They may come from a separate trusted release
    record or measurement; this module only compares the untrusted inventory
    against them and never derives them from the inventory. Package and transport
    archive identities are separate. Multiple packages may name the same archive.
    """

    version: str
    source_sha: str
    run_id: int
    run_attempt: int
    contract_sha256: str
    qualification_sha256: str
    assets: tuple[ExpectedAsset, ...]

    def __post_init__(self) -> None:
        _version(self.version, "expected version")
        _source_sha(self.source_sha, "expected source revision")
        _positive_int(self.run_id, "expected run id")
        _positive_int(self.run_attempt, "expected run attempt")
        _digest(self.contract_sha256, "expected contract digest")
        _digest(self.qualification_sha256, "expected qualification digest")
        _require(type(self.assets) is tuple, "expected assets must be a tuple")
        _require(
            len(self.assets) == len(_SUPPORTED_IDENTITIES),
            "expected assets must cover exactly the eight release identities",
        )
        seen: set[tuple[str, str]] = set()
        archive_digests: dict[str, str] = {}
        for asset in self.assets:
            _require(
                isinstance(asset, ExpectedAsset),
                "expected assets must be ExpectedAsset values",
            )
            identity = (asset.target, asset.format)
            _require(
                identity not in seen,
                f"expected assets duplicate the {asset.target}/{asset.format} identity",
            )
            canonical = _render(_canonical_template(identity), self.version)
            _require(
                asset.name == canonical,
                f"expected asset {asset.target}/{asset.format} is not the canonical versioned name",
            )
            _plain_name(
                canonical,
                f"expected asset {asset.target}/{asset.format} rendered package name",
            )
            previous = archive_digests.setdefault(asset.archive_name, asset.archive_sha256)
            _require(
                previous == asset.archive_sha256,
                f"expected transport archive {asset.archive_name} has conflicting digests",
            )
            seen.add(identity)
        _require(
            seen == set(_SUPPORTED_IDENTITIES),
            "expected assets do not cover exactly the eight release identities",
        )


def _check_row(
    item: object,
    index: int,
    expected: ExpectedRelease,
    expected_assets: dict[tuple[str, str], ExpectedAsset],
    contract_rows: dict[tuple[str, str], FormatRow],
    seen: dict[tuple[str, str], None],
) -> None:
    label = f"inventory rows[{index}]"
    _object(item, label)
    _require(set(item) == _INVENTORY_ROW_KEYS, f"{label} has missing or unknown fields")
    identity = _identity(item["target"], item["format"], label)
    _require(identity not in seen, f"{label} duplicates the {identity[0]}/{identity[1]} identity")
    _require(identity in contract_rows, f"{label} identity is not in the loaded contract")
    source_digest = item["sourceBinarySha256"]
    _digest(source_digest, f"{label} source binary digest")
    expected_asset = expected_assets[identity]
    _require(
        source_digest == expected_asset.source_binary_sha256,
        f"{label} source binary digest does not match the independently expected digest",
    )

    _object(item["transportArchive"], f"{label} transport archive")
    _require(
        set(item["transportArchive"]) == _ARCHIVE_KEYS,
        f"{label} transport archive has missing or unknown fields",
    )
    archive_name = item["transportArchive"]["name"]
    _plain_name(archive_name, f"{label} transport archive name")
    archive_digest = item["transportArchive"]["sha256"]
    _digest(archive_digest, f"{label} transport archive digest")
    _require(
        archive_name == expected_asset.archive_name,
        f"{label} transport archive name does not match the independently expected name",
    )
    _require(
        archive_digest == expected_asset.archive_sha256,
        f"{label} transport archive digest does not match the independently expected digest",
    )

    _object(item["asset"], f"{label} asset")
    _require(set(item["asset"]) == _ASSET_KEYS, f"{label} asset has missing or unknown fields")
    name = item["asset"]["name"]
    _require(type(name) is str, f"{label} asset name must be a string")
    canonical = _render(contract_rows[identity].asset, expected.version)
    _require(
        name == canonical,
        f"{label} asset name is not the canonical versioned name from the loaded contract",
    )
    _require(
        name == expected_asset.name,
        f"{label} asset name does not match the independently expected name",
    )
    digest = item["asset"]["sha256"]
    _digest(digest, f"{label} asset digest")
    _require(
        digest == expected_asset.sha256,
        f"{label} asset digest does not match the independently expected digest",
    )

    _require(type(item["evidence"]) is list, f"{label} evidence must be a list")
    evidence_kinds: set[str] = set()
    for entry in item["evidence"]:
        _object(entry, f"{label} evidence")
        _require(set(entry) == _EVIDENCE_KEYS, f"{label} evidence has missing or unknown fields")
        kind = entry["kind"]
        _require(
            type(kind) is str and kind in _REQUIRED_EVIDENCE,
            f"{label} evidence kind must be install, launch or upgrade",
        )
        _require(kind not in evidence_kinds, f"{label} evidence duplicates the {kind} kind")
        _digest(entry["assetSha256"], f"{label} {kind} evidence digest")
        _require(
            entry["assetSha256"] == digest,
            f"{label} {kind} evidence digest does not match the package digest",
        )
        evidence_kinds.add(kind)
    _require(
        evidence_kinds == _REQUIRED_EVIDENCE,
        f"{label} release evidence must pair exactly install, launch and upgrade",
    )
    seen[identity] = None


def check_inventory(
    contract: Contract, inventory_bytes: bytes, expected: ExpectedRelease
) -> None:
    """Check an untrusted inventory against the contract and independent values.

    On success this returns ``None``. It proves only that the inventory declares
    the exact eight identities, canonical package names, independently expected
    transport archive and package identities/digests, and paired lifecycle
    evidence tied to each package digest. It does not prove that the declared
    bytes exist, were installed, or came from a trusted signer or run.
    """
    contract_rows = _contract_rows(contract)
    _require(type(inventory_bytes) is bytes, "inventory must be bytes")
    _require(
        isinstance(expected, ExpectedRelease),
        "independently expected release values are required",
    )
    _require(
        contract.sha256 == expected.contract_sha256,
        "independently expected contract digest does not match the loaded contract",
    )

    data = _parse_json(inventory_bytes, "inventory")
    _require(set(data) == _INVENTORY_KEYS, "inventory has missing or unknown fields")
    _require(
        type(data["schemaVersion"]) is int
        and data["schemaVersion"] == _SCHEMA_VERSION,
        "inventory schema version is not supported",
    )
    _require(
        data["kind"] == _INVENTORY_KIND,
        "inventory is not an eight-format Client release inventory",
    )
    _digest(data["contractSha256"], "inventory contract digest")
    _require(
        data["contractSha256"] == expected.contract_sha256,
        "inventory contract digest does not match the independently expected digest",
    )
    _digest(data["qualificationSha256"], "inventory qualification digest")
    _require(
        data["qualificationSha256"] == expected.qualification_sha256,
        "inventory qualification digest does not match the independently expected digest",
    )
    _version(data["version"], "inventory version")
    _require(
        data["version"] == expected.version,
        "inventory version does not match the independently expected version",
    )
    _source_sha(data["sourceRevision"], "inventory source revision")
    _require(
        data["sourceRevision"] == expected.source_sha,
        "inventory source revision does not match the independently expected source",
    )
    _positive_int(data["runId"], "inventory run id")
    _require(
        data["runId"] == expected.run_id,
        "inventory run id does not match the independently expected run",
    )
    _positive_int(data["runAttempt"], "inventory run attempt")
    _require(
        data["runAttempt"] == expected.run_attempt,
        "inventory run attempt does not match the independently expected attempt",
    )
    _require(type(data["rows"]) is list, "inventory rows must be a list")
    _require(
        len(data["rows"]) == len(_SUPPORTED_IDENTITIES),
        "inventory must declare exactly eight rows",
    )

    expected_assets = {
        (asset.target, asset.format): asset for asset in expected.assets
    }
    seen: dict[tuple[str, str], None] = {}
    for index, item in enumerate(data["rows"]):
        _check_row(item, index, expected, expected_assets, contract_rows, seen)
    _require(
        set(seen) == set(expected_assets),
        "inventory rows do not cover exactly the independently expected identities",
    )
    return None


def required_supplemental(contract: Contract, formats: object) -> dict[str, Supplemental]:
    """Return the supplemental files a release of exactly ``formats`` must carry.

    A release with the Flatpak carries Git's source archive; one without the
    Flatpak carries none.
    """
    rows = _contract_rows(contract)
    _require(
        isinstance(formats, (set, frozenset)) and formats <= _SUPPORTED_FORMATS,
        "released formats must be a set of supported formats",
    )
    files: dict[str, Supplemental] = {}
    for (_, format_), row in rows.items():
        if format_ in formats:
            for item in row.supplemental:
                _require(item.name not in files, f"supplemental file {item.name} repeats")
                files[item.name] = item
    return files


def check_supplemental_source(contract: Contract, lock_bytes: bytes) -> None:
    """Require the Flatpak's Git source archive to be the tool lock's ``git-source``.

    ``lock_bytes`` is ``package_tools.lock.json`` from the same trusted
    control revision. Its entry's file name (the last part of its address),
    size and SHA-256 must equal the contract's pin.
    """
    (archive,) = _contract_rows(contract)[_SOURCE_ROW].supplemental
    lock = _parse_json(lock_bytes, "tool lock")
    tools = lock.get("tools")
    _require(type(tools) is list, "tool lock has no tool list")
    entries = [row for row in tools if type(row) is dict and row.get("name") == _GIT_SOURCE_TOOL]
    _require(len(entries) == 1, "tool lock has no single git-source entry")
    entry = entries[0]
    url = entry.get("url")
    _require(type(url) is str, "tool lock git-source entry has no address")
    _require(
        (url.rsplit("/", 1)[-1], entry.get("bytes"), entry.get("sha256"))
        == (archive.name, archive.bytes, archive.sha256),
        "the Flatpak's Git source archive differs from the tool lock's git-source entry",
    )
