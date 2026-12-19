"""Redacted lookup and terminal observations for a lane outcome refusal."""

import re

from desktop_cache_live_trace import _events

_LOOKUP = re.compile(r"DiskCache::get\([0-9a-f]{64}\)$")
_OUTCOME = re.compile(r"\]: compile result: cache (hit|miss)$")


def _lookup_state(messages, lane):
    rows = [message for message in messages if _LOOKUP.search(message)]
    if len(rows) > 1:
        return "multiple"
    if not rows:
        return "absent"
    return "matching" if rows[0].endswith(f"DiskCache::get({lane.key})") else "different-key"


def _terminal_state(messages, lane):
    rows = [message for message in messages if "]: compile result:" in message]
    if len(rows) > 1:
        return "multiple"
    if not rows:
        return "absent"
    expected = f"sccache::server] [{lane.crate}]: compile result: {lane.outcome}"
    if rows[0].endswith(expected):
        return "expected"
    if match := _OUTCOME.search(rows[0]):
        return "different-crate" if match[1] == lane.outcome.split()[-1] else "other-outcome"
    return "unrecognized"


def lane_outcome_summary(trace, lanes):
    """Report fixed observations only; strict acceptance still rejects the lane."""
    _, _, _, _, _, logs, *_ = _events(trace, lanes, False)
    summary = []
    for role, lane in zip(("seed", "novel"), lanes):
        messages = [message for _, _, message in logs.get(lane.daemon_log, ())]
        summary.append({"lane": role, "lookup": _lookup_state(messages, lane),
                        "terminal": _terminal_state(messages, lane)})
    return summary
