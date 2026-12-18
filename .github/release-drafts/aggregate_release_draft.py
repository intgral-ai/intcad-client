"""Offline entry for the unregistered exact-eight release aggregate.

The historical producer snapshot is supplied by protected control, not by the
current run or an offered artifact. --producer, pinned by
RELEASE_PRODUCER_SHA256, pins the old repository, run, first attempt, workflow,
its validity window and the exact historical scheduler bytes in --scheduler.
The producer must be the first attempt independently of the later decision
context. The separate --controller and RELEASE_CONTROLLER_SHA256 pin the
admitted binding, release expectations and download observations. The
scheduler, controller, binding, receipts and expected run all use that
historical identity.

The current protected final decision supplies its own repository, workflow ref,
workflow SHA, run and attempt through RELEASE_* context. --authority, pinned by
RELEASE_AUTHORITY_SHA256, must be freshly selected from independently refreshed
authoritative control and must name the active promotion authorization pin.
That pin, not a current-run fallback, loads --promotion. The authorization binds
the historical producer and the intended final decision context, including the
current workflow/run/attempt, and is checked only after the exact-eight receipt
and byte checks pass. A superseded or withdrawn active selection refuses an old
authorization even if its own window has not expired. After all retained bytes
and authorization reads, one final clock instant is sampled and used for the
producer snapshot, authority and authorization expiry checks together.

The current frozen Client source/tree/lock, Engine and qualification come
through RELEASE_SOURCE_REVISION, RELEASE_SOURCE_TREE, RELEASE_LOCK_SHA256,
RELEASE_ENGINE_REVISION and RELEASE_QUALIFICATION_SHA256. The isolated
read-only stage contains binding.json, expected.json, inventory.json,
downloads.json, packages/, transports/ and supplemental/. There is no
receipt-file, scheduler environment or pin fallback.

supplemental/ must hold exactly what the contract requires for the released
formats: with the Flatpak, Git's source archive (its GPL-2.0 corresponding
source) at the contract's size and digest, which must equal the tool lock's
git-source entry in this control checkout (TOOL_LOCK); a release without the
Flatpak may not carry it.

This tool does not authenticate the caller, fetch fresh control, check current
artifact availability online, rebuild, sign or grant publication authority.
The dormant graph supplies no real control pin or promotion selection. A live
caller must attest that the authority record was just read from the
independently refreshed authoritative control and that its active selection is
current.
"""

import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import sys
from types import SimpleNamespace

from client_release_contract import ReleaseContractError, check_supplemental_source, load_contract
from release_controller import job_context, load_controller
from release_upload_receipts import ReceiptError
import verify_release_bytes as readback


HERE = Path(__file__).resolve().parent
# The trusted control copies of the contract and the tool lock.
CONTRACT = HERE / "client_release_formats.v1.json"
TOOL_LOCK = HERE / "package_tools.lock.json"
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
FROZEN_ENV = {
    "sourceRevision": "RELEASE_SOURCE_REVISION",
    "sourceTree": "RELEASE_SOURCE_TREE",
    "lockSha256": "RELEASE_LOCK_SHA256",
    "engineRevision": "RELEASE_ENGINE_REVISION",
    "qualificationSha256": "RELEASE_QUALIFICATION_SHA256",
}
CONTROL_PATHS = (
    ("producer snapshot", "producer"),
    ("historical scheduler metadata", "scheduler"),
    ("controller record", "controller"),
    ("promotion authority", "authority"),
    ("promotion authorization", "promotion"),
)


def utcnow():
    return datetime.now(timezone.utc)


def frozen_context(env):
    """Read the independently supplied current frozen release pins."""
    values = {}
    for key, name in FROZEN_ENV.items():
        value = env.get(name, "")
        readback.require(bool(value), f"missing current frozen release context: {name}")
        values[key] = value
    readback.require(
        all(readback.GIT_SHA.fullmatch(values[key])
            for key in ("sourceRevision", "sourceTree", "engineRevision")),
        "invalid current frozen release source or Engine",
    )
    readback.require(
        all(readback.SHA256.fullmatch(values[key])
            for key in ("lockSha256", "qualificationSha256")),
        "invalid current frozen release digest",
    )
    return values


def decision_context(env):
    """Read the current protected final-decision identity."""
    context = job_context(env, "RELEASE")
    workflow_ref = env.get("RELEASE_WORKFLOW_REF", "")
    readback.require(type(workflow_ref) is str
                     and readback.WORKFLOW_REF.fullmatch(workflow_ref) is not None,
                     "invalid current decision workflow ref")
    context["workflowRef"] = workflow_ref
    return context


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


def aggregate(stage, producer_path, scheduler_path, controller_path, authority_path,
              promotion_path, env, *, clock=None):
    frozen = frozen_context(env)
    decision = decision_context(env)
    paths = {
        "producer": producer_path, "scheduler": scheduler_path,
        "controller": controller_path, "authority": authority_path,
        "promotion": promotion_path,
    }
    for label, key in CONTROL_PATHS:
        readback.require(not paths[key].resolve().is_relative_to(stage.resolve()),
                         f"{label} must be outside the offered stage")

    producer = readback.pinned_json(
        producer_path, env.get("RELEASE_PRODUCER_SHA256", ""), "producer snapshot",
    )
    producer_context = readback.check_producer_snapshot(producer)
    raw_scheduler = readback.pinned_bytes(
        scheduler_path, producer["schedulerSha256"], "historical scheduler metadata",
    )
    try:
        scheduler_text = raw_scheduler.decode("utf-8")
    except UnicodeDecodeError:
        raise readback.Blocked("invalid historical scheduler metadata") from None
    needs = scheduler.check(
        scheduler_text, str(producer_context["runId"]), str(producer_context["runAttempt"]),
    )
    controller = load_controller(
        controller_path, env.get("RELEASE_CONTROLLER_SHA256", ""), producer_context,
    )
    binding_digest = controller["bindingSha256"]
    readback.require(needs["admit"]["outputs"]["binding_sha256"] == binding_digest,
                     "admit binding does not match independent pin")
    binding = readback.pinned_json(stage / "binding.json", binding_digest, "admission binding")
    check_binding(binding, "admission")
    readback.require(all(binding[key] == value for key, value in producer_context.items()),
                     "admission binding context mismatch")
    args = SimpleNamespace(
        repository_id=producer_context["repositoryId"],
        run_id=producer_context["runId"],
        run_attempt=producer_context["runAttempt"],
        contract=CONTRACT,
        expected=stage / "expected.json",
        expected_sha256=controller["expectedSha256"],
        inventory=stage / "inventory.json",
        downloads=stage / "downloads.json",
        downloads_sha256=controller["downloadsSha256"],
        packages=stage / "packages",
        transports=stage / "transports",
        supplemental=stage / "supplemental",
    )
    check_supplemental_source(load_contract(readback.metadata(CONTRACT, "contract")),
                              readback.metadata(TOOL_LOCK, "tool lock"))
    release = readback.load_expectations(args)
    readback.require(
        (binding["version"], binding["sourceRevision"], binding["qualificationSha256"], binding["contractSha256"])
        == (release.version, release.source_sha, release.qualification_sha256, release.contract_sha256),
        "release expectations disagree with admission binding",
    )
    authority = readback.pinned_json(
        authority_path, env.get("RELEASE_AUTHORITY_SHA256", ""), "promotion authority",
    )
    active_pin = readback.check_promotion_authority(authority, decision=decision)
    receipts = collect_receipts(needs, release)
    packages, transports, supplemental = readback.verify_release(args, release, receipts)
    promotion = readback.pinned_json(promotion_path, active_pin, "promotion authorization")
    # Sample once after all retained bytes and authorization reads. The same
    # instant must decide every independent expiry; an earlier fail-fast check
    # cannot substitute for this final evaluation.
    final_now = (clock or utcnow)()
    final_producer = readback.check_producer_snapshot(producer, now=final_now)
    readback.require(final_producer == producer_context, "producer snapshot changed during readback")
    final_active_pin = readback.check_promotion_authority(authority, decision=decision, now=final_now)
    readback.require(final_active_pin == active_pin, "promotion authority selection changed during readback")
    evidence = {job: needs[job]["outputs"]["evidence_sha256"] for job in scheduler.FORMATS}
    readback.check_promotion(
        promotion, producer_context=producer_context, decision=decision, frozen=frozen,
        binding=binding, release=release, controller=controller, evidence=evidence, now=final_now,
    )
    return packages, transports, supplemental, producer_context, decision, promotion, frozen


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--stage", type=Path, required=True)
    parser.add_argument("--producer", type=Path, required=True)
    parser.add_argument("--scheduler", type=Path, required=True)
    parser.add_argument("--controller", type=Path, required=True)
    parser.add_argument("--authority", type=Path, required=True)
    parser.add_argument("--promotion", type=Path, required=True)
    args = parser.parse_args()
    try:
        packages, transports, supplemental, producer, decision, promotion, frozen = aggregate(
            args.stage, args.producer, args.scheduler, args.controller,
            args.authority, args.promotion, os.environ,
        )
    except (readback.Blocked, scheduler.Blocked, ReceiptError, ReleaseContractError, IntakeError) as exc:
        parser.exit(1, f"Draft aggregation blocked: {exc}\n")
    except OSError:
        parser.exit(1, "Draft aggregation blocked: cannot read local inputs\n")
    except (ValueError, RecursionError):
        parser.exit(1, "Draft aggregation blocked: invalid local metadata\n")
    print(f"PASS: 8/8 producer receipts; {packages} packages, {transports} transports and "
          f"{supplemental} supplemental file{'' if supplemental == 1 else 's'} "
          f"match for producer run {producer['runId']}/{producer['runAttempt']}; "
          f"current decision run {decision['runId']}/{decision['runAttempt']}; promotion gate "
          f"satisfied for frozen source {frozen['sourceRevision']} "
          f"(authorized decision time {promotion['decidedAt']}); "
          f"no signing, publication or release authorization.")


if __name__ == "__main__":
    main()
