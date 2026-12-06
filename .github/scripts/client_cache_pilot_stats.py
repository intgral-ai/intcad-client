"""Summarize native sccache 0.18.0 JSON or verify a remote cache arm offline."""

import json
from pathlib import Path
import sys
from typing import Literal, Sequence, TypedDict

from client_cache_pilot_policy import _BUCKET_ARN, _PREFIX


class CacheSummary(TypedDict):
    cache_hits: int
    cache_misses: int
    cache_errors: int
    cache_read_errors: int
    cache_timeouts: int
    cache_write_errors: int


class RemoteCacheSummary(CacheSummary):
    mode: Literal["reader", "writer"]
    cache_writes: int


class RemoteCacheError(ValueError):
    """Native evidence cannot qualify the requested arm; messages are redacted."""


def unique_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Duplicate JSON key")
        result[key] = value
    return result


def reject_constant(_: str) -> None:
    raise ValueError("Non-JSON constant")


def counter(value: object) -> int:
    if type(value) is not int or not 0 <= value < 2**64:
        raise ValueError("Expected a u64 counter")
    return value


def breakdown_total(value: object) -> int:
    # v0.18.0 (01c35e69b97f516c2ebfbdb418b5cd6277bde280), src/server.rs:
    # PerLanguageCount increments both views; all() sums only counts.
    if not isinstance(value, dict) or value.keys() != {"counts", "adv_counts"}:
        raise ValueError("Expected PerLanguageCount")
    counts, adv_counts = value["counts"], value["adv_counts"]
    if not isinstance(counts, dict) or not isinstance(adv_counts, dict):
        raise ValueError("Expected counter maps")
    total = counter(sum(counter(count) for count in counts.values()))
    if total != sum(counter(count) for count in adv_counts.values()):
        raise ValueError("Counter views disagree")
    return total


def _read_server_info(source: Path) -> tuple[dict[str, object], dict[str, object]]:
    document: object = json.loads(
        source.read_text(encoding="utf-8"),
        object_pairs_hook=unique_object,
        parse_constant=reject_constant,
    )
    if not isinstance(document, dict) or document.get("version") != "0.18.0":
        raise ValueError("Expected sccache 0.18.0 ServerInfo")
    stats = document.get("stats")
    if not isinstance(stats, dict):
        raise ValueError("Expected ServerStats")
    return document, stats


def _summarize_stats(stats: dict[str, object]) -> CacheSummary:
    # v0.18.0 cache_errors includes read-error misses and other request
    # failures (e.g. preprocessing). Preserve the native buckets separately.
    return {
        "cache_hits": breakdown_total(stats.get("cache_hits")),
        "cache_misses": breakdown_total(stats.get("cache_misses")),
        "cache_errors": breakdown_total(stats.get("cache_errors")),
        "cache_read_errors": counter(stats.get("cache_read_errors")),
        "cache_timeouts": counter(stats.get("cache_timeouts")),
        "cache_write_errors": counter(stats.get("cache_write_errors")),
    }


def summarize(source: Path) -> CacheSummary:
    """Return the original mode-neutral counters, without qualifying an arm."""
    _, stats = _read_server_info(source)
    return _summarize_stats(stats)


def verify_remote_arm(source: Path, mode: str) -> RemoteCacheSummary:
    """Verify stats for the caller's trusted mode, not the endpoint or IAM policy."""
    if type(mode) is not str or mode not in ("reader", "writer"):
        raise RemoteCacheError("Cache pilot mode must be reader or writer.")

    document, stats = _read_server_info(source)
    # sccache 01c35e69b97f516c2ebfbdb418b5cd6277bde280:
    # src/server.rs copies Storage::location(); src/cache/cache.rs formats
    # the operator's scheme, name and root. Locked OpenDAL 0.58.1 uses the S3
    # bucket as the name and normalizes the root with leading/trailing slashes.
    bucket = _BUCKET_ARN.removeprefix("arn:aws:s3:::")
    if document.get("cache_location") != f"s3, name: {bucket}, prefix: /{_PREFIX}":
        raise RemoteCacheError("Cache location does not match the pinned S3 namespace.")
    if "multi_level" not in stats or stats["multi_level"] is not None:
        raise RemoteCacheError("Expected single-level S3 cache stats.")

    summary = _summarize_stats(stats)
    writes = counter(stats.get("cache_writes"))
    write_errors = summary["cache_write_errors"]
    misses = summary["cache_misses"]
    if summary["cache_errors"] or summary["cache_read_errors"] or summary["cache_timeouts"]:
        raise RemoteCacheError("Cache stats report lookup or read failures or timeouts.")

    if mode == "writer":
        # The startup probe runs outside the server's compiler-cache counters.
        if writes == 0 or writes > misses or write_errors:
            raise RemoteCacheError(
                "Writer needs successful compiler-cache writes and no write errors."
            )
        return {**summary, "mode": "writer", "cache_writes": writes}

    if not summary["cache_hits"] or writes:
        raise RemoteCacheError("Reader needs compiler-cache hits and no successful writes.")
    # src/compiler/compiler.rs creates one write future per cacheable miss;
    # src/server.rs increments misses before accounting for that future.
    if write_errors > misses:
        raise RemoteCacheError("Reader write errors exceed native misses.")
    # RemoteStorage::get_with_raw maps both NotFound and unexpected operator
    # errors to Cache::Miss. Even within the write-error bound, stats alone
    # cannot prove the misses were clean. Do not qualify ambiguous evidence.
    if misses:
        raise RemoteCacheError("Reader native misses cannot rule out lookup failures.")
    return {**summary, "mode": "reader", "cache_writes": writes}


def main(argv: Sequence[str]) -> int:
    remote = len(argv) == 3 and argv[0] == "--mode"
    if len(argv) != 1 and not remote:
        print(
            "Usage: client_cache_pilot_stats.py [--mode reader|writer] STATS_JSON_FILE",
            file=sys.stderr,
        )
        return 2
    try:
        summary = (
            verify_remote_arm(Path(argv[2]), argv[1]) if remote else summarize(Path(argv[0]))
        )
    except RemoteCacheError as error:
        print(error, file=sys.stderr)
        return 1
    except (OSError, ValueError, RecursionError):
        print("Invalid or unreadable sccache 0.18.0 stats.", file=sys.stderr)
        return 1
    print(json.dumps(summary))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
