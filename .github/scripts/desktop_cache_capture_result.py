"""Bind one controller-traced dual-binary build to its Client copy ledger."""

from dataclasses import dataclass
import json
from pathlib import Path

from desktop_build_policy import DESKTOP_RELEASE_ARGV
from desktop_cache_live_trace import TraceLane, attribute_trace
from desktop_cache_qualification import FullDesktopResult, _build_identity
from desktop_cache_transfer import MAX_OBJECT, _private_rows, require, sha256


@dataclass(frozen=True)
class TracedDesktop:
    """Evidence obtained by the trusted host launcher, never dispatch input.

    `novel_bytes` must be detached from a daemon-owned, candidate-inaccessible
    snapshot, not read from a writable candidate cache after the fact. The
    launcher also proves the seed mounts and independently pins both argv
    recipes. This object is neither a serialization format nor an admission
    token: the host must establish those properties before constructing it.
    """

    trace: Path
    cargo_argv: tuple
    hit: TraceLane
    novel: TraceLane
    novel_bytes: bytes


def _suffix(key):
    return f"{key[0]}/{key[1]}/{key[2]}/{key}"


def bind_traced_desktop(capture, inventory, ledger, ledger_sha256, run, prefix):
    """Join strict live trace observations to the seed and tested binaries."""
    require(isinstance(capture, TracedDesktop) and isinstance(capture.trace, Path)
            and isinstance(capture.hit, TraceLane) and isinstance(capture.novel, TraceLane)
            and capture.hit.outcome == "cache hit" and capture.novel.outcome == "cache miss"
            and type(capture.novel_bytes) is bytes and 0 < len(capture.novel_bytes) <= MAX_OBJECT,
            "missing trusted full desktop trace or novel snapshot")
    require(capture.cargo_argv == DESKTOP_RELEASE_ARGV, "trace does not use the pinned offline release command")
    seeds = _private_rows(ledger, ledger_sha256, run, prefix)
    require(len(seeds) == 1, "expected one copied Platform seed")
    seed, = seeds.values()
    require(seed["suffix"].rsplit("/", 1)[-1] == capture.hit.key
            and capture.novel.key != capture.hit.key, "trace lanes do not match the private seed ledger")
    inventory_sha = _build_identity(inventory, run)
    hit, store = attribute_trace(capture.trace, DESKTOP_RELEASE_ARGV, (capture.hit, capture.novel),
                                 snapshot={capture.novel.key: capture.novel_bytes})
    require(hit["key"] == capture.hit.key and hit["terminal"] == "cache hit" and hit["compiler_runs"] == 0
            and store["key"] == capture.novel.key and store["outcome"] == "stored"
            and store["terminal"] == "cache miss" and store["compiler_runs"] == 1
            and store["bytes"] == len(capture.novel_bytes) and store["sha256"] == sha256(capture.novel_bytes)
            and hit["request_id"] != store["request_id"], "trace outcomes contradict the admitted bytes")
    stored_suffix = _suffix(store["key"])
    attribution = {
        "schema": 1, "scope": "full-desktop-build", "client_run": run, "private_prefix": prefix,
        "ledger_sha256": ledger_sha256, "build_sha256": inventory_sha,
        "hits": [seed | {field: hit[field] for field in
                         ("terminal", "compiler_runs", "request_id", "invocation_sha256")}],
        "stores": [{"suffix": stored_suffix} | {field: store[field] for field in
                                                ("outcome", "request_id", "invocation_sha256", "bytes", "sha256")}],
    }
    return FullDesktopResult(inventory, json.dumps(attribution, sort_keys=True, separators=(",", ":")).encode(),
                             {stored_suffix: capture.novel_bytes})
