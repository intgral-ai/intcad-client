"""Print a redacted summary of native sccache 0.18.0 JSON stats."""

import json
from pathlib import Path
import sys
from typing import Sequence, TypedDict


class CacheSummary(TypedDict):
    cache_hits: int
    cache_misses: int
    cache_errors: int
    cache_read_errors: int
    cache_timeouts: int
    cache_write_errors: int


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


def summarize(source: Path) -> CacheSummary:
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


def main(argv: Sequence[str]) -> int:
    if len(argv) != 1:
        print("Usage: client_cache_pilot_stats.py STATS_JSON_FILE", file=sys.stderr)
        return 2
    try:
        summary = summarize(Path(argv[0]))
    except (OSError, ValueError, RecursionError):
        print("Invalid or unreadable sccache 0.18.0 stats.", file=sys.stderr)
        return 1
    print(json.dumps(summary))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
