"""Contract tests for the exact eight-format Client release inventory.

The version, source revision, run identifiers, package bytes, transport archive
and evidence in this file are synthetic and deliberately test-only. These tests
prove local schema and binding behaviour only: no package was built, installed,
upgraded or published, and no signer, remote origin or platform qualification is
checked here.
"""
from __future__ import annotations

import hashlib
import json
import unittest
from pathlib import Path

from client_release_contract import (
    Contract,
    ExpectedAsset,
    ExpectedRelease,
    ReleaseContractError,
    Supplemental,
    check_inventory,
    check_supplemental_source,
    load_contract,
    required_supplemental,
)

TEST_VERSION = "0.0.0-testonly.1"
LONG_VERSION = "0.0.0-" + "a" * 300
SOURCE = "0123456789abcdef0123456789abcdef01234567"
OTHER_SOURCE = "fedcba9876543210fedcba9876543210fedcba98"
RUN = 9101
ATTEMPT = 1
CONTRACT_DIGEST = "sha256:" + "a" * 64
QUALIFICATION_DIGEST = "sha256:" + "b" * 64
TRANSPORT_ARCHIVE = "intcad-0.0.0-testonly.1-transport.tar.zst"


def digest(label: str) -> str:
    return "sha256:" + hashlib.sha256(label.encode("utf-8")).hexdigest()


TRANSPORT_DIGEST = digest("transport archive bytes")
OTHER_TRANSPORT_DIGEST = digest("another transport archive")

# The independently expected release vectors, written from the old producers'
# canonical package names. These are not generated from the checked-in table.
IDENTITIES = (
    ("x86_64-pc-windows-msvc", "msi", "windows-x64.msi"),
    ("aarch64-apple-darwin", "dmg", "macos-aarch64.dmg"),
    ("x86_64-unknown-linux-gnu", "deb", "linux-x86_64.deb"),
    ("x86_64-unknown-linux-gnu", "rpm", "linux-x86_64.rpm"),
    ("x86_64-unknown-linux-gnu", "arch", "linux-x86_64.pkg.tar.zst"),
    ("x86_64-unknown-linux-gnu", "flatpak", "linux-x86_64.flatpak"),
    ("x86_64-unknown-linux-gnu", "appimage", "linux-x86_64.AppImage"),
    ("x86_64-unknown-linux-gnu", "tar.gz", "linux-x86_64.tar.gz"),
)
EXPECTED = tuple(
    (
        target,
        format_,
        f"intcad-{TEST_VERSION}-{tail}",
        digest(f"package:{target}:{format_}"),
        TRANSPORT_ARCHIVE,
        TRANSPORT_DIGEST,
        digest(f"source-binary:{target}"),
    )
    for target, format_, tail in IDENTITIES
)

CONTRACT_PATH = Path(__file__).with_name("client_release_formats.v1.json")
LOCK_PATH = Path(__file__).with_name("package_tools.lock.json")
SHIPPED_RAW = CONTRACT_PATH.read_bytes()


def canonical(value) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode("utf-8")


def shipped_value() -> dict:
    return json.loads(SHIPPED_RAW)


def contract_bytes(**changes) -> bytes:
    value = shipped_value()
    value.update(changes)
    return canonical(value)


def expected_assets(vectors=EXPECTED) -> tuple[ExpectedAsset, ...]:
    return tuple(
        ExpectedAsset(
            target=target,
            format=format_,
            name=name,
            sha256=sha,
            archive_name=archive_name,
            archive_sha256=archive_sha,
            source_binary_sha256=source_sha,
        )
        for target, format_, name, sha, archive_name, archive_sha, source_sha in vectors
    )


def expected(contract_raw=None, **changes) -> ExpectedRelease:
    raw = contract_raw if contract_raw is not None else SHIPPED_RAW
    values = {
        "version": TEST_VERSION,
        "source_sha": SOURCE,
        "run_id": RUN,
        "run_attempt": ATTEMPT,
        "contract_sha256": "sha256:" + hashlib.sha256(raw).hexdigest(),
        "qualification_sha256": QUALIFICATION_DIGEST,
        "assets": expected_assets(),
    }
    values.update(changes)
    return ExpectedRelease(**values)


def evidence(package_digest: str) -> list[dict]:
    return [
        {"kind": kind, "assetSha256": package_digest}
        for kind in ("install", "launch", "upgrade")
    ]


def inventory_rows(release: ExpectedRelease) -> list[dict]:
    return [
        {
            "target": asset.target,
            "format": asset.format,
            "sourceBinarySha256": asset.source_binary_sha256,
            "transportArchive": {
                "name": asset.archive_name,
                "sha256": asset.archive_sha256,
            },
            "asset": {"name": asset.name, "sha256": asset.sha256},
            "evidence": evidence(asset.sha256),
        }
        for asset in release.assets
    ]


def inventory(release: ExpectedRelease, rows=None, **changes) -> bytes:
    value = {
        "schemaVersion": 1,
        "kind": "intcad-client-release-inventory",
        "contractSha256": release.contract_sha256,
        "qualificationSha256": release.qualification_sha256,
        "version": release.version,
        "sourceRevision": release.source_sha,
        "runId": release.run_id,
        "runAttempt": release.run_attempt,
        "rows": inventory_rows(release) if rows is None else rows,
    }
    value.update(changes)
    return canonical(value)


class ReleaseContractTest(unittest.TestCase):
    def setUp(self) -> None:
        self.raw = SHIPPED_RAW
        self.contract = load_contract(self.raw)
        self.release = expected(self.raw)

    def assert_contract_refused(self, raw: bytes) -> None:
        with self.assertRaises(ReleaseContractError):
            load_contract(raw)

    def assert_inventory_refused(self, raw: bytes) -> None:
        with self.assertRaises(ReleaseContractError):
            check_inventory(self.contract, raw, self.release)

    def test_shipped_contract_matches_independent_vectors(self) -> None:
        actual = {(row.target, row.format): row.asset for row in self.contract.rows}
        independent = {
            (
                target,
                format_,
                name.replace(TEST_VERSION, "{version}"),
            )
            for target, format_, name, _, _, _, _ in EXPECTED
        }
        self.assertEqual(len(self.contract.rows), 8)
        self.assertEqual(
            actual,
            {(target, format_): asset for target, format_, asset in independent},
        )
        self.assertEqual(self.contract.identities, {(t, f) for t, f, _ in IDENTITIES})
        self.assertEqual(
            self.contract.sha256,
            "sha256:" + hashlib.sha256(SHIPPED_RAW).hexdigest(),
        )
        # Only the Flatpak carries a supplemental file: the corresponding
        # source of the Git it bundles, exactly the tool lock's archive.
        self.assertEqual(
            {(row.target, row.format): row.supplemental for row in self.contract.rows
             if row.supplemental},
            {("x86_64-unknown-linux-gnu", "flatpak"): (Supplemental(
                "git-2.56.1.tar.xz", 8494608,
                "sha256:f0b0bf89264b9bd2e1c640363e7529643989da76281600473c50745cd34a607f"),)})
        check_supplemental_source(self.contract, LOCK_PATH.read_bytes())

    def test_one_inventory_with_independent_archive_bindings_is_accepted(self) -> None:
        self.assertIsNone(
            check_inventory(self.contract, inventory(self.release), self.release)
        )

    def test_multiple_packages_may_share_one_transport_archive(self) -> None:
        rows = inventory_rows(self.release)
        self.assertEqual(
            {row["transportArchive"]["name"] for row in rows},
            {TRANSPORT_ARCHIVE},
        )
        self.assertIsNone(
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)
        )

    def test_conflicting_digests_for_shared_archive_name_are_refused(self) -> None:
        changed = list(EXPECTED)
        changed[1] = changed[1][:5] + (OTHER_TRANSPORT_DIGEST, changed[1][6])
        with self.assertRaisesRegex(ReleaseContractError, "conflicting"):
            expected(self.raw, assets=expected_assets(tuple(changed)))

    def test_missing_transport_archive_is_refused(self) -> None:
        rows = inventory_rows(self.release)
        del rows[0]["transportArchive"]
        with self.assertRaisesRegex(ReleaseContractError, "missing or unknown"):
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)

    def test_wrong_transport_archive_name_is_refused(self) -> None:
        rows = inventory_rows(self.release)
        rows[0]["transportArchive"]["name"] = "intcad-0.0.0-testonly.1-other.tar.zst"
        with self.assertRaisesRegex(ReleaseContractError, "transport archive name"):
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)

    def test_wrong_transport_archive_digest_is_refused(self) -> None:
        rows = inventory_rows(self.release)
        rows[0]["transportArchive"]["sha256"] = OTHER_TRANSPORT_DIGEST
        with self.assertRaisesRegex(ReleaseContractError, "transport archive digest"):
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)

    def test_transport_archive_expectation_is_independent(self) -> None:
        changed = list(EXPECTED)
        changed[0] = changed[0][:4] + (
            "intcad-0.0.0-testonly.1-other.tar.zst",
            OTHER_TRANSPORT_DIGEST,
            changed[0][6],
        )
        wrong = expected(
            self.raw,
            assets=tuple(
                ExpectedAsset(
                    target=target,
                    format=format_,
                    name=name,
                    sha256=sha,
                    archive_name=archive_name,
                    archive_sha256=archive_sha,
                    source_binary_sha256=source_sha,
                )
                for target, format_, name, sha, archive_name, archive_sha, source_sha in changed
            ),
        )
        with self.assertRaisesRegex(ReleaseContractError, "transport archive"):
            check_inventory(self.contract, inventory(self.release), wrong)

    def test_source_binary_digest_is_independently_bound(self) -> None:
        rows = inventory_rows(self.release)
        rows[0]["sourceBinarySha256"] = digest("another source binary")
        with self.assertRaisesRegex(ReleaseContractError, "source binary"):
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)

    def test_long_version_package_basename_is_refused(self) -> None:
        assets = tuple(
            ExpectedAsset(
                target=target,
                format=format_,
                name=f"intcad-{LONG_VERSION}-{tail}",
                sha256=digest(f"package:{target}:{format_}"),
                archive_name=TRANSPORT_ARCHIVE,
                archive_sha256=TRANSPORT_DIGEST,
                source_binary_sha256=digest(f"source-binary:{target}"),
            )
            for target, format_, tail in IDENTITIES
        )
        with self.assertRaisesRegex(ReleaseContractError, "basename"):
            expected(self.raw, version=LONG_VERSION, assets=assets)

    def test_missing_row_is_refused(self) -> None:
        self.assert_inventory_refused(
            inventory(self.release, rows=inventory_rows(self.release)[:-1])
        )

    def test_extra_row_is_refused(self) -> None:
        rows = inventory_rows(self.release)
        rows.append(dict(rows[0]))
        self.assert_inventory_refused(inventory(self.release, rows=rows))

    def test_extra_unsupported_format_is_refused(self) -> None:
        value = shipped_value()
        value["formats"][0]["format"] = "snap"
        self.assert_contract_refused(canonical(value))

        rows = inventory_rows(self.release)
        rows[0] = dict(rows[0], format="snap")
        self.assert_inventory_refused(inventory(self.release, rows=rows))

    def test_duplicate_identity_is_refused(self) -> None:
        rows = inventory_rows(self.release)
        rows[-1] = dict(rows[0])
        with self.assertRaisesRegex(ReleaseContractError, "duplicate"):
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)

    def test_manually_constructed_contract_rows_are_not_digest_only(self) -> None:
        rows = list(self.contract.rows)
        rows[0] = rows[1]
        forged = Contract(tuple(rows), self.contract.sha256)
        with self.assertRaisesRegex(ReleaseContractError, "duplicates"):
            check_inventory(forged, inventory(self.release), self.release)

    def test_wrong_target_is_refused(self) -> None:
        rows = inventory_rows(self.release)
        rows[0] = dict(rows[0], target="x86_64-unknown-linux-gnu")
        with self.assertRaisesRegex(ReleaseContractError, "target"):
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)

        value = shipped_value()
        value["formats"][0]["target"] = "aarch64-apple-darwin"
        self.assert_contract_refused(canonical(value))

    def test_mismatched_contract_digest_is_refused(self) -> None:
        raw = inventory(
            self.release, contractSha256="sha256:" + "c" * 64
        )
        self.assert_inventory_refused(raw)

    def test_mismatched_expected_contract_digest_is_refused(self) -> None:
        wrong = expected(self.raw, contract_sha256=CONTRACT_DIGEST)
        with self.assertRaisesRegex(ReleaseContractError, "contract"):
            check_inventory(self.contract, inventory(self.release), wrong)

    def test_mismatched_qualification_digest_is_refused(self) -> None:
        raw = inventory(
            self.release, qualificationSha256="sha256:" + "d" * 64
        )
        self.assert_inventory_refused(raw)

    def test_mismatched_version_is_refused(self) -> None:
        self.assert_inventory_refused(inventory(self.release, version="0.0.0-testonly.2"))

    def test_mismatched_source_is_refused(self) -> None:
        self.assert_inventory_refused(
            inventory(self.release, sourceRevision=OTHER_SOURCE)
        )
        self.assert_inventory_refused(inventory(self.release, sourceRevision="ABC"))

    def test_mismatched_run_and_attempt_are_refused(self) -> None:
        self.assert_inventory_refused(inventory(self.release, runId=RUN + 1))
        self.assert_inventory_refused(inventory(self.release, runAttempt=2))

    def test_unpaired_install_result_is_refused(self) -> None:
        rows = inventory_rows(self.release)
        rows[0]["evidence"] = rows[0]["evidence"][1:]
        with self.assertRaisesRegex(ReleaseContractError, "install"):
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)

    def test_evidence_must_use_the_exact_package_digest(self) -> None:
        rows = inventory_rows(self.release)
        rows[0]["evidence"][0]["assetSha256"] = digest("some other package")
        with self.assertRaisesRegex(ReleaseContractError, "package digest"):
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)

    def test_lifecycle_evidence_does_not_bind_the_transport_archive_digest(self) -> None:
        rows = inventory_rows(self.release)
        rows[0]["evidence"][0]["assetSha256"] = rows[0]["transportArchive"]["sha256"]
        with self.assertRaisesRegex(ReleaseContractError, "package digest"):
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)

    def test_inventory_asset_digest_must_match_independent_expectation(self) -> None:
        rows = inventory_rows(self.release)
        wrong = digest("untrusted inventory bytes")
        rows[0]["asset"]["sha256"] = wrong
        rows[0]["evidence"] = evidence(wrong)
        with self.assertRaisesRegex(ReleaseContractError, "independent"):
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)

    def test_unversioned_or_universal_alias_is_refused(self) -> None:
        rows = inventory_rows(self.release)
        rows[0]["asset"]["name"] = "intcad-linux-x86_64.deb"
        with self.assertRaisesRegex(ReleaseContractError, "canonical"):
            check_inventory(self.contract, inventory(self.release, rows=rows), self.release)

    def test_mac_arm64_asset_is_not_an_intel_or_universal_match(self) -> None:
        for alias in (
            f"intcad-{TEST_VERSION}-macos-universal.dmg",
            f"intcad-{TEST_VERSION}-macos-x86_64.dmg",
        ):
            rows = inventory_rows(self.release)
            rows[1]["asset"]["name"] = alias
            with self.assertRaises(ReleaseContractError):
                check_inventory(self.contract, inventory(self.release, rows=rows), self.release)
            with self.assertRaises(ReleaseContractError):
                expected(
                    self.raw,
                    assets=tuple(
                        ExpectedAsset(
                            target=target,
                            format=format_,
                            name=alias if format_ == "dmg" else name,
                            sha256=sha,
                            archive_name=archive_name,
                            archive_sha256=archive_sha,
                            source_binary_sha256=source_sha,
                        )
                        for target, format_, name, sha, archive_name, archive_sha, source_sha in EXPECTED
                    ),
                )

    def test_legacy_contract_schema_is_refused(self) -> None:
        self.assert_contract_refused(contract_bytes(schemaVersion=2))
        legacy = shipped_value()
        del legacy["formats"][0]["supplemental"]
        self.assert_contract_refused(canonical(legacy))

    def test_legacy_inventory_schema_is_refused(self) -> None:
        self.assert_inventory_refused(inventory(self.release, schemaVersion=2))

    def test_diagnostic_schema_is_refused(self) -> None:
        self.assert_contract_refused(contract_bytes(mode="diagnostic"))
        self.assert_inventory_refused(inventory(self.release, mode="diagnostic"))

    def test_supplemental_files_other_than_the_flatpak_git_source_are_denied(self) -> None:
        source = {"name": "git-2.56.1.tar.xz", "bytes": 8494608,
                  "sha256": "sha256:" + "a" * 64}
        for proposal in (
            ["intcad-{version}-windows-x64.testonly"],
            ["intcad-{version}-windows-x64.MSI"],
            ["intcad-*-linux-x86_64.deb"],
            ["intcad-linux-x86_64.testonly.zsync"],
            [source],
        ):
            value = shipped_value()
            value["formats"][0]["supplemental"] = proposal
            with self.assertRaisesRegex(ReleaseContractError, "supplemental"):
                load_contract(canonical(value))
        flatpak = next(index for index, row in enumerate(shipped_value()["formats"])
                       if row["format"] == "flatpak")
        for label, proposal in {
            "none": [],
            "two": [source, {**source, "name": "git-2.56.2.tar.xz"}],
            "a name only": ["git-2.56.1.tar.xz"],
            "another file": [{**source, "name": "git-2.56.1.tar.gz"}],
            "a path": [{**source, "name": "../git-2.56.1.tar.xz"}],
            "no size": [{key: value for key, value in source.items() if key != "bytes"}],
            "a zero size": [{**source, "bytes": 0}],
            "a boolean size": [{**source, "bytes": True}],
            "a bare digest": [{**source, "sha256": "a" * 64}],
            "another field": [{**source, "url": "https://www.kernel.org/x"}],
        }.items():
            with self.subTest(label):
                value = shipped_value()
                value["formats"][flatpak]["supplemental"] = proposal
                with self.assertRaisesRegex(ReleaseContractError, "supplemental"):
                    load_contract(canonical(value))

    def test_required_supplemental_follows_the_formats_released(self) -> None:
        archive = required_supplemental(self.contract, {"flatpak", "deb"})
        self.assertEqual(list(archive), ["git-2.56.1.tar.xz"])
        self.assertEqual(archive["git-2.56.1.tar.xz"].bytes, 8494608)
        self.assertEqual(required_supplemental(self.contract, {"deb", "rpm"}), {})
        with self.assertRaises(ReleaseContractError):
            required_supplemental(self.contract, {"snap"})

    def test_the_git_source_must_be_the_tool_lock_entry(self) -> None:
        lock = json.loads(LOCK_PATH.read_bytes())
        row = next(row for row in lock["tools"] if row["name"] == "git-source")
        for label, change in {
            "size": {"bytes": row["bytes"] + 1},
            "digest": {"sha256": "sha256:" + "b" * 64},
            "name": {"url": row["url"].replace("2.56.1", "2.56.2")},
        }.items():
            with self.subTest(label):
                other = {**lock, "tools": [{**item, **change} if item is row else item
                                           for item in lock["tools"]]}
                with self.assertRaisesRegex(ReleaseContractError, "tool lock"):
                    check_supplemental_source(self.contract, canonical(other))
        missing = {**lock, "tools": [item for item in lock["tools"] if item is not row]}
        with self.assertRaisesRegex(ReleaseContractError, "tool lock"):
            check_supplemental_source(self.contract, canonical(missing))

    def test_unknown_inventory_field_is_refused(self) -> None:
        self.assert_inventory_refused(inventory(self.release, releaseApproved=True))

    def test_non_json_or_duplicate_key_bytes_are_refused(self) -> None:
        self.assert_contract_refused(b"not json")
        self.assert_inventory_refused(b"not json")
        self.assert_inventory_refused(
            b'{"kind":"intcad-client-release-inventory",'
            b'"kind":"intcad-client-release-inventory"}'
        )


if __name__ == "__main__":
    unittest.main()
