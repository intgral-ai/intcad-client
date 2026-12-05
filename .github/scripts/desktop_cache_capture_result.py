"""Bind one controller-traced dual-binary build to its Client copy ledger."""

from dataclasses import dataclass
import json
import os
from pathlib import Path

from desktop_build_isolation import regular_file
from desktop_build_policy import DESKTOP_RELEASE_ARGV
from desktop_cache_live_trace import TraceLane, attribute_trace
from desktop_cache_qualification import FullDesktopResult, _build_identity
from desktop_cache_store_snapshot import MAX_TRACED_OBJECT
from desktop_cache_transfer import _private_rows, require, sha256


@dataclass(frozen=True)
class TracedDesktop:
    """Evidence obtained by the trusted host launcher, never dispatch input.

    Exported bytes come only from the candidate-inaccessible host trace.
    `finished_novel_cache` is an independent equality check after the entire
    sandbox has exited, not an export source or proof of inode exclusivity
    during rename. The launcher proves seed mounts and pins both recipes.
    This object is neither a serialization format nor an admission token.
    """

    trace: Path
    cargo_argv: tuple
    hit: TraceLane
    novel: TraceLane
    finished_novel_cache: Path


def _suffix(key):
    return f"{key[0]}/{key[1]}/{key[2]}/{key}"


def _require_traced_desktop(capture):
    require(isinstance(capture, TracedDesktop) and isinstance(capture.trace, Path)
            and isinstance(capture.finished_novel_cache, Path)
            and isinstance(capture.hit, TraceLane) and isinstance(capture.novel, TraceLane)
            and capture.hit.outcome == "cache hit" and capture.novel.outcome == "cache miss",
            "missing trusted full desktop trace")
    require(capture.cargo_argv == DESKTOP_RELEASE_ARGV, "trace does not use the pinned offline release command")


def verify_trace_outcomes(capture):
    """Verify strict cache outcomes and disk bytes without issuing any storage session."""
    _require_traced_desktop(capture)
    hit, store = attribute_trace(capture.trace, DESKTOP_RELEASE_ARGV, (capture.hit, capture.novel),
                                 require_daemon_shutdown=True)
    content = store.get("detached_bytes")
    require(hit["key"] == capture.hit.key and hit["terminal"] == "cache hit" and hit["compiler_runs"] == 0
            and store["key"] == capture.novel.key and store["outcome"] == "stored"
            and store["terminal"] == "cache miss" and store["compiler_runs"] == 1
            and type(content) is bytes and 0 < len(content) <= MAX_TRACED_OBJECT
            and store["bytes"] == len(content) and store["sha256"] == sha256(content)
            and hit["request_id"] != store["request_id"], "trace outcomes contradict the admitted bytes")
    stored_suffix = _suffix(store["key"])
    first, second, _third, key = stored_suffix.split("/")
    with regular_file(capture.finished_novel_cache, f"{first}/{second}/{key}", MAX_TRACED_OBJECT) as file:
        require(os.fstat(file.fileno()).st_nlink == 1
                and file.read(MAX_TRACED_OBJECT + 1) == content,
                "post-build novel cache bytes disagree with the daemon write witness")
    return hit, store, content


def bind_traced_desktop(capture, inventory, ledger, ledger_sha256, run, prefix):
    """Join strict live trace observations to the seed and tested binaries."""
    _require_traced_desktop(capture)
    seeds = _private_rows(ledger, ledger_sha256, run, prefix)
    require(len(seeds) == 1, "expected one copied Platform seed")
    seed, = seeds.values()
    require(seed["suffix"].rsplit("/", 1)[-1] == capture.hit.key
            and capture.novel.key != capture.hit.key, "trace lanes do not match the private seed ledger")
    inventory_sha = _build_identity(inventory, run)
    hit, store, content = verify_trace_outcomes(capture)
    stored_suffix = _suffix(store["key"])
    attribution = {
        "schema": 1, "scope": "full-desktop-build", "client_run": run, "private_prefix": prefix,
        "ledger_sha256": ledger_sha256, "build_sha256": inventory_sha,
        "store_evidence": "daemon-write-and-post-build-byte-equality",
        "hits": [seed | {field: hit[field] for field in
                         ("terminal", "compiler_runs", "request_id", "invocation_sha256")}],
        "stores": [{"suffix": stored_suffix} | {field: store[field] for field in
                                                ("outcome", "request_id", "invocation_sha256", "bytes", "sha256")}],
    }
    return FullDesktopResult(inventory, json.dumps(attribution, sort_keys=True, separators=(",", ":")).encode(),
                             {stored_suffix: content})
