"""Offline entry for the unregistered exact-eight release aggregate.

RELEASE_NEEDS must come from the protected scheduler, not an artifact. The
caller independently pins admission, expectations and download observations
via RELEASE_BINDING_SHA256, RELEASE_EXPECTED_SHA256 and
RELEASE_DOWNLOADS_SHA256. The current repository ID, run ID and attempt come
from the separate RELEASE_REPOSITORY_ID, RELEASE_RUN_ID and RELEASE_RUN_ATTEMPT
context. Never substitute the identity reported by a producer.

The isolated read-only stage contains expected.json, inventory.json,
downloads.json, packages/ and transports/. There is no receipt file fallback.
This tool does not authenticate the caller, fetch artifacts or grant release
authorization. The dormant graph does not supply the required trusted pins.
"""

import argparse
import json
import os
from pathlib import Path
import sys
from types import SimpleNamespace

from client_release_contract import ReleaseContractError
from release_upload_receipts import ReceiptError, number_from_env
import verify_release_bytes as readback


HERE = Path(__file__).resolve().parent
# Use the existing status gate from the same trusted checkout.
sys.path.insert(0, str(HERE.parent / "scripts"))
import check_release_draft as scheduler


JOB_FORMAT = {
    "windows_msi": "msi", "macos_dmg": "dmg", "linux_deb": "deb", "linux_rpm": "rpm",
    "linux_appimage": "appimage", "linux_tar": "tar.gz", "linux_arch": "arch",
    "linux_flatpak": "flatpak",
}
MAX_RECEIPT = 4096


def collect_receipts(needs, release):
    assets = {asset.format: asset for asset in release.assets}
    receipts, encoded = {}, {}
    for job in scheduler.FORMATS:
        raw = needs[job]["outputs"].get("upload_receipt")
        readback.require(type(raw) is str and bool(raw.strip()), f"{job} upload receipt missing")
        readback.require(len(raw) <= MAX_RECEIPT, f"{job} upload receipt exceeds limit")
        try:
            receipt = json.loads(raw, object_pairs_hook=readback.unique_object)
        except (ValueError, RecursionError):
            raise readback.Blocked(f"{job} invalid upload receipt") from None
        name = assets[JOB_FORMAT[job]].archive_name
        readback.require(type(receipt) is dict and receipt.get("archiveName") == name,
                         f"{job} upload receipt transport mismatch")
        # Canonical JSON preserves type differences that dict equality ignores.
        canonical = json.dumps(receipt, sort_keys=True, separators=(",", ":"))
        readback.require(encoded.setdefault(name, canonical) == canonical,
                         "conflicting upload receipts for shared transport")
        receipts.setdefault(name, receipt)
    return list(receipts.values())


def aggregate(stage, env):
    raw = env.get("RELEASE_NEEDS", "")
    readback.require(len(raw) <= readback.MAX_METADATA, "scheduler metadata exceeds limit")
    needs = scheduler.check(raw, env.get("RELEASE_RUN_ID", ""), env.get("RELEASE_RUN_ATTEMPT", ""))
    binding = env.get("RELEASE_BINDING_SHA256")
    readback.require(scheduler.matching_digest(binding)
                     and needs["admit"]["outputs"]["binding_sha256"] == binding,
                     "admit binding does not match independent pin")
    args = SimpleNamespace(
        repository_id=number_from_env(env, "RELEASE_REPOSITORY_ID"),
        run_id=number_from_env(env, "RELEASE_RUN_ID"),
        run_attempt=number_from_env(env, "RELEASE_RUN_ATTEMPT"),
        contract=HERE / "client_release_formats.v1.json",
        expected=stage / "expected.json",
        expected_sha256=env.get("RELEASE_EXPECTED_SHA256", ""),
        inventory=stage / "inventory.json",
        downloads=stage / "downloads.json",
        downloads_sha256=env.get("RELEASE_DOWNLOADS_SHA256", ""),
        packages=stage / "packages",
        transports=stage / "transports",
    )
    release = readback.load_expectations(args)
    receipts = collect_receipts(needs, release)
    packages, transports = readback.verify_release(args, release, receipts)
    return packages, transports, release.run_id, release.run_attempt


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--stage", type=Path, required=True)
    args = parser.parse_args()
    try:
        packages, transports, run, attempt = aggregate(args.stage, os.environ)
    except (readback.Blocked, scheduler.Blocked, ReceiptError, ReleaseContractError) as exc:
        parser.exit(1, f"Draft aggregation blocked: {exc}\n")
    except OSError:
        parser.exit(1, "Draft aggregation blocked: cannot read local inputs\n")
    except (ValueError, RecursionError):
        parser.exit(1, "Draft aggregation blocked: invalid local metadata\n")
    print(f"PASS: 8/8 producer receipts; {packages} packages and {transports} transports "
          f"match for run {run}/{attempt}; no release authorization.")


if __name__ == "__main__":
    main()
