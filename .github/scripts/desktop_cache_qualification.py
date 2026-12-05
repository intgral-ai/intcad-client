"""Join sealed seeds, a trusted full desktop build observer, and private export.

Only the trusted workflow controller may supply run_offline: its inventory
and observations must be derived from independently captured full-build
evidence, never candidate stdout, a replay, or a dispatch input. Neither this
module nor its caller may count a build while that observer is unavailable.
"""

from dataclasses import dataclass
from pathlib import Path
import re

import desktop_build_policy as policy
from desktop_build_isolation import read_regular
from desktop_cache_seed_guard import VerityUnsupported, protect_seed
from desktop_cache_transfer import (
    MAX_OBJECT, _load_admitted, _prepare_export, _private_rows, export_new, import_seed, require, sha256,
)

@dataclass(frozen=True)
class SealedBuildSeed:
    cache: Path
    mounts: tuple


@dataclass(frozen=True)
class FullDesktopResult:
    inventory: bytes
    attribution: bytes
    new_objects: dict


def _data(record, key):
    return record.get(key) if isinstance(record, dict) else None


def _digest(value):
    return isinstance(value, str) and re.fullmatch(r"[a-f0-9]{64}", value) is not None


def _build_identity(raw, run):
    require(type(raw) is bytes, "missing detached build inventory")
    inventory = _load_admitted(raw, sha256(raw))
    require(inventory.get("schema") == "intcad-desktop-build/1"
            and type(_data(inventory.get("run"), "run_id")) is int
            and _data(inventory.get("run"), "run_id") == run
            and type(_data(inventory.get("run"), "run_attempt")) is int
            and _data(inventory.get("run"), "run_attempt") == 1,
            "build inventory does not bind the completed run")
    candidate = inventory.get("candidate")
    require(all(_data(candidate, field) == value for field, value in (
        ("commit", policy.SOURCE_COMMIT), ("tree", policy.SOURCE_TREE), ("lock_sha256", policy.LOCK_SHA256),
    )), "wrong desktop candidate or lock")
    binaries = inventory.get("binaries")
    require(isinstance(binaries, dict) and set(binaries) == set(policy.BINARIES),
            "missing tested Desktop and CLI binaries")
    for name, evidence in binaries.items():
        size, loader = _data(evidence, "bytes"), _data(evidence, "loader")
        require(_digest(_data(evidence, "sha256")) and type(size) is int and 0 < size <= 512 * 1024 * 1024
                and evidence.get("version") == f"{name} {policy.PRODUCT_VERSION}"
                and evidence.get("interpreter") == policy.INTERPRETER
                and isinstance(loader, list) and len(loader) > 0
                and all(isinstance(line, str) and line.strip()
                        and not re.search(r"not found|undefined symbol", line, re.IGNORECASE) for line in loader),
                "missing or contradictory binary version, ELF or loader evidence")
    tests = inventory.get("tests")
    require(isinstance(tests, list) and len(tests) == len(policy.CLI_VOLUMES)
            and all(isinstance(_data(row, "id"), str) and row.get("status") == "passed" for row in tests)
            and {_data(row, "id") for row in tests} == set(policy.CLI_VOLUMES), "required CLI checks not verified")
    test_digests = {}
    for row in tests:
        expected = policy.CLI_VOLUMES[row["id"]]
        volumes, digest = row.get("volumes_mm3"), row.get("sha256")
        require(_digest(digest) and isinstance(volumes, list) and len(volumes) == len(expected)
                and all(type(value) in (int, float) and abs(value - volume) < 1e-6
                        for value, volume in zip(volumes, expected)),
                "missing CLI measurement or file digest")
        test_digests[row["id"]] = digest
    first, update, backup = (test_digests[name] for name in (
        "cli-native-save-reopen", "cli-native-update-reopen", "cli-native-backup-exact-reopen",
    ))
    require(first == backup and first != update, "CLI save/update/backup digests contradict the result")
    return sha256(raw)


def _consumed_hit(attribution, seeds):
    require(attribution.get("scope") == "full-desktop-build", "only full desktop attribution qualifies")
    hits = attribution.get("hits")
    require(isinstance(hits, list) and len(hits) == 1, "exactly one admitted producer hit is required")
    hit, = hits
    fields = {"suffix", "bytes", "sha256", "request_id", "invocation_sha256", "terminal", "compiler_runs"}
    require(isinstance(hit, dict) and set(hit) == fields and isinstance(hit["suffix"], str)
            and hit["suffix"] in seeds and type(hit["bytes"]) is int
            and all(hit[field] == seeds[hit["suffix"]][field] for field in ("bytes", "sha256"))
            and hit["terminal"] == "cache hit" and type(hit["compiler_runs"]) is int and hit["compiler_runs"] == 0
            and _digest(hit["invocation_sha256"]) and isinstance(hit["request_id"], str)
            and re.fullmatch(r"[A-Za-z0-9_-]{1,128}", hit["request_id"]),
            "missing or conflicting consumed-hit evidence")
    return hit


def qualify_and_export(make_reader, make_writer, ledger, ledger_sha256, run, prefix, cache_parent, run_offline):
    """Build using the sealed seed; request the allowlisted writer only on proof.

    make_reader(prefix, seeds) may list only that prefix and GET only seeds.
    make_writer(prefix, seeds, novel) may also GET novel keys for readback,
    but may conditionally PUT only those admitted novel keys.
    """
    seeds = _private_rows(ledger, ledger_sha256, run, prefix)
    copy = _load_admitted(ledger, ledger_sha256)
    require(len(seeds) == 1 and type(copy.get("producer_artifact_id")) is int and copy["producer_artifact_id"] > 0
            and _digest(copy.get("producer_archive_sha256")), "copy ledger lacks independent publication admission")
    cache = import_seed(make_reader(prefix, tuple(sorted(seeds))), ledger, ledger_sha256, run, prefix, cache_parent)
    mounts = protect_seed(cache, {suffix.rsplit("/", 1)[-1]: row["sha256"] for suffix, row in seeds.items()})
    result = run_offline(SealedBuildSeed(cache, tuple(mounts.items())))
    require(isinstance(result, FullDesktopResult), "missing full desktop result")

    for suffix, row in seeds.items():
        first, second, _third, stock_key = suffix.split("/")
        content = read_regular(cache, f"{first}/{second}/{stock_key}", limit=MAX_OBJECT)
        require(len(content) == row["bytes"] and sha256(content) == row["sha256"], "sealed seed changed during build")
    inventory_sha = _build_identity(result.inventory, run)
    raw_attribution = result.attribution
    require(type(raw_attribution) is bytes, "missing detached observer evidence")
    attribution_sha = sha256(raw_attribution)
    hit = _consumed_hit(_load_admitted(raw_attribution, attribution_sha), seeds)
    _, novel, stores, examined = _prepare_export(
        ledger, ledger_sha256, raw_attribution, attribution_sha, run, prefix, inventory_sha, result.new_objects,
    )
    require(all(store["request_id"] != hit["request_id"] for store in stores),
            "one compiler request cannot be a seed hit and a new store")
    writer = make_writer(prefix, tuple(sorted(seeds)), tuple(sorted(novel)))
    exported = export_new(writer, ledger, ledger_sha256, raw_attribution, attribution_sha, run, prefix,
                          inventory_sha, examined)
    return {"schema": 1, "client_run": run, "build_sha256": inventory_sha, "ledger_sha256": ledger_sha256,
            "hit": hit, "export": exported}
