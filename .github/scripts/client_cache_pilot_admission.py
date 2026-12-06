"""Validate a Client diagnostic cache pilot run before selecting its policy.

The caller must provide raw GitHub runner metadata before checkout or candidate
code execution, and pass trusted approvals separately. A future trusted
admission caller must independently identify and approve the specific dispatched
run for its mode, then supply that run's ID in the matching approval key. Never
fill the key from the run's own GITHUB_RUN_ID or dispatch inputs. With no such
approval, cloud modes stay off. This check does not authenticate GitHub metadata.
"""

from collections.abc import Mapping
from dataclasses import dataclass
import re
from typing import Literal


REPOSITORY = "intgral-ai/intcad-client"
REPOSITORY_ID = "1472230509"
MAIN_REF = "refs/heads/main"
WORKFLOW_REF = f"{REPOSITORY}/.github/workflows/client-cache-pilot.yml@{MAIN_REF}"

PILOT_ENABLED = "CLIENT_CACHE_PILOT_ENABLED"
APPROVED_SHA = "CLIENT_CACHE_PILOT_SHA"
APPROVED_ACTOR_ID = "CLIENT_CACHE_PILOT_ACTOR_ID"
READER_ENABLED = "CLIENT_CACHE_PILOT_READER_ENABLED"
APPROVED_READER_RUN_ID = "CLIENT_CACHE_PILOT_READER_RUN_ID"
WRITER_ENABLED = "CLIENT_CACHE_PILOT_WRITER_ENABLED"
APPROVED_WRITER_RUN_ID = "CLIENT_CACHE_PILOT_WRITER_RUN_ID"


class AdmissionError(ValueError):
    """The run has no matching approval and must not use a cache policy."""


@dataclass(frozen=True)
class PilotBinding:
    mode: Literal["reader", "writer"]
    sha: str
    run_id: str


def _expect(values: Mapping[str, str], key: str, expected: str) -> None:
    value = values.get(key)
    if type(value) is not str or value != expected:
        raise AdmissionError(f"Missing or mismatched {key}.")


def _pin(approval: Mapping[str, str], key: str, pattern: str) -> str:
    value = approval.get(key)
    if type(value) is not str or not re.fullmatch(pattern, value):
        raise AdmissionError(f"Missing or malformed {key}.")
    return value


def admit_run(
    env: Mapping[str, str],
    requested_mode: str,
    approval: Mapping[str, str] | None = None,
) -> PilotBinding:
    """Return an exact run binding or deny; the mode request is not approval."""
    if type(requested_mode) is not str or requested_mode not in ("reader", "writer"):
        raise AdmissionError("Cache pilot mode must be reader or writer.")
    if approval is None:
        raise AdmissionError("Cache pilot has no approval.")
    _expect(approval, PILOT_ENABLED, "true")

    mode: Literal["reader", "writer"]
    if requested_mode == "reader":
        mode = "reader"
        enabled_key, run_key = READER_ENABLED, APPROVED_READER_RUN_ID
    else:
        mode = "writer"
        enabled_key, run_key = WRITER_ENABLED, APPROVED_WRITER_RUN_ID
    _expect(approval, enabled_key, "true")
    sha = _pin(approval, APPROVED_SHA, r"[0-9a-f]{40}")
    actor_id = _pin(approval, APPROVED_ACTOR_ID, r"[1-9][0-9]*")
    run_id = _pin(approval, run_key, r"[1-9][0-9]*")

    for key, expected in {
        "GITHUB_REPOSITORY": REPOSITORY,
        "GITHUB_REPOSITORY_ID": REPOSITORY_ID,
        "GITHUB_WORKFLOW_REF": WORKFLOW_REF,
        "GITHUB_REF": MAIN_REF,
        "GITHUB_REF_PROTECTED": "true",
        "GITHUB_EVENT_NAME": "workflow_dispatch",
        "GITHUB_RUN_ATTEMPT": "1",
        "GITHUB_SHA": sha,
        "GITHUB_WORKFLOW_SHA": sha,
        "GITHUB_ACTOR_ID": actor_id,
        "GITHUB_RUN_ID": run_id,
    }.items():
        _expect(env, key, expected)

    return PilotBinding(mode, sha, run_id)
