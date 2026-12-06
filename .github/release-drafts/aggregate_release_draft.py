"""Offline entry for the unregistered exact-eight release aggregate.

RELEASE_NEEDS must come from the protected scheduler, not an artifact.
The caller supplies a separate --controller record and its independent
RELEASE_CONTROLLER_SHA256. That record pins the admitted binding, release
expectations and download observations. The verifier's current repository,
workflow SHA, run ID and attempt come from separate RELEASE_* context.
Never substitute the identity reported by a producer.

The isolated read-only stage contains binding.json, expected.json,
inventory.json, downloads.json, packages/ and transports/. There is no
receipt-file or pin fallback.
This tool does not authenticate the caller, fetch artifacts or grant release
authorization. The dormant graph does not supply a controller pin.
"""

import argparse
import json
import os
from pathlib import Path
import sys
from types import SimpleNamespace

from client_release_contract import ReleaseContractError
from release_controller import job_context, load_controller
from release_upload_receipts import ReceiptError
import verify_release_bytes as readback


HERE = Path(__file__).resolve().parent
# Use the existing status gate from the same trusted checkout.
sys.path.insert(0, str(HERE.parent / "scripts"))
import check_release_draft as scheduler
from verify_linux_fanout import IntakeError, check_binding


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


def aggregate(stage, controller_path, env):
    raw = env.get("RELEASE_NEEDS", "")
    readback.require(len(raw) <= readback.MAX_METADATA, "scheduler metadata exceeds limit")
    needs = scheduler.check(raw, env.get("RELEASE_RUN_ID", ""), env.get("RELEASE_RUN_ATTEMPT", ""))
    current = job_context(env, "RELEASE")
    readback.require(not controller_path.resolve().is_relative_to(stage.resolve()),
                     "controller record must be outside the offered stage")
    controller = load_controller(controller_path, env.get("RELEASE_CONTROLLER_SHA256", ""), current)
    binding_digest = controller["bindingSha256"]
    readback.require(needs["admit"]["outputs"]["binding_sha256"] == binding_digest,
                     "admit binding does not match independent pin")
    binding = readback.pinned_json(stage / "binding.json", binding_digest, "admission binding")
    check_binding(binding, "admission")
    readback.require(all(binding[key] == value for key, value in current.items()),
                     "admission binding context mismatch")
    args = SimpleNamespace(
        repository_id=current["repositoryId"],
        run_id=current["runId"],
        run_attempt=current["runAttempt"],
        contract=HERE / "client_release_formats.v1.json",
        expected=stage / "expected.json",
        expected_sha256=controller["expectedSha256"],
        inventory=stage / "inventory.json",
        downloads=stage / "downloads.json",
        downloads_sha256=controller["downloadsSha256"],
        packages=stage / "packages",
        transports=stage / "transports",
    )
    release = readback.load_expectations(args)
    readback.require(
        (binding["version"], binding["sourceRevision"], binding["qualificationSha256"], binding["contractSha256"])
        == (release.version, release.source_sha, release.qualification_sha256, release.contract_sha256),
        "release expectations disagree with admission binding",
    )
    receipts = collect_receipts(needs, release)
    packages, transports = readback.verify_release(args, release, receipts)
    return packages, transports, release.run_id, release.run_attempt


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--stage", type=Path, required=True)
    parser.add_argument("--controller", type=Path, required=True)
    args = parser.parse_args()
    try:
        packages, transports, run, attempt = aggregate(args.stage, args.controller, os.environ)
    except (readback.Blocked, scheduler.Blocked, ReceiptError, ReleaseContractError, IntakeError) as exc:
        parser.exit(1, f"Draft aggregation blocked: {exc}\n")
    except OSError:
        parser.exit(1, "Draft aggregation blocked: cannot read local inputs\n")
    except (ValueError, RecursionError):
        parser.exit(1, "Draft aggregation blocked: invalid local metadata\n")
    print(f"PASS: 8/8 producer receipts; {packages} packages and {transports} transports "
          f"match for run {run}/{attempt}; no release authorization.")


if __name__ == "__main__":
    main()
