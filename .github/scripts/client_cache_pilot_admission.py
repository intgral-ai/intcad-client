"""Validate a Client diagnostic cache pilot run before selecting its policy.

The caller must provide raw GitHub runner metadata before checkout or candidate
code execution, and pass trusted approvals separately from dispatch inputs.
Before dispatch, an approver must pin one workflow run number and a fresh
request label for the selected mode. Never derive these pins from the run's
metadata or dispatch inputs. The label correlates requests; it is not a secret.
The actual run ID is a receipt, not an approval. This check is stateless and
does not authenticate GitHub metadata or advance a consumed slot.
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
APPROVED_READER_RUN_NUMBER = "CLIENT_CACHE_PILOT_READER_RUN_NUMBER"
APPROVED_READER_REQUEST_LABEL = "CLIENT_CACHE_PILOT_READER_REQUEST_LABEL"
WRITER_ENABLED = "CLIENT_CACHE_PILOT_WRITER_ENABLED"
APPROVED_WRITER_RUN_NUMBER = "CLIENT_CACHE_PILOT_WRITER_RUN_NUMBER"
APPROVED_WRITER_REQUEST_LABEL = "CLIENT_CACHE_PILOT_WRITER_REQUEST_LABEL"

POSITIVE_DECIMAL = r"[1-9][0-9]*"


class AdmissionError(ValueError):
    """The run has no matching approval and must not use a cache policy."""


@dataclass(frozen=True)
class PilotBinding:
    mode: Literal["reader", "writer"]
    sha: str
    run_id: str
    run_number: str


def _expect(values: Mapping[str, str], key: str, expected: str) -> None:
    value = values.get(key)
    if type(value) is not str or value != expected:
        raise AdmissionError(f"Missing or mismatched {key}.")


def _require_format(values: Mapping[str, str], key: str, pattern: str) -> str:
    value = values.get(key)
    if type(value) is not str or not re.fullmatch(pattern, value):
        raise AdmissionError(f"Missing or malformed {key}.")
    return value


def admit_run(
    env: Mapping[str, str],
    requested_mode: str,
    approval: Mapping[str, str] | None = None,
    *,
    requested_label: str | None = None,
) -> PilotBinding:
    """Return an exact run binding or deny; dispatch inputs are not approval."""
    if type(requested_mode) is not str or requested_mode not in ("reader", "writer"):
        raise AdmissionError("Cache pilot mode must be reader or writer.")
    if approval is None:
        raise AdmissionError("Cache pilot has no approval.")
    _expect(approval, PILOT_ENABLED, "true")

    mode: Literal["reader", "writer"]
    if requested_mode == "reader":
        mode = "reader"
        enabled_key = READER_ENABLED
        run_key = APPROVED_READER_RUN_NUMBER
        label_key = APPROVED_READER_REQUEST_LABEL
    else:
        mode = "writer"
        enabled_key = WRITER_ENABLED
        run_key = APPROVED_WRITER_RUN_NUMBER
        label_key = APPROVED_WRITER_REQUEST_LABEL
    _expect(approval, enabled_key, "true")
    sha = _require_format(approval, APPROVED_SHA, r"[0-9a-f]{40}")
    actor_id = _require_format(approval, APPROVED_ACTOR_ID, POSITIVE_DECIMAL)
    run_number = _require_format(approval, run_key, POSITIVE_DECIMAL)
    label = _require_format(approval, label_key, r"[0-9a-f]{32}")
    if type(requested_label) is not str or requested_label != label:
        raise AdmissionError("Missing or mismatched requested label.")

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
        "GITHUB_RUN_NUMBER": run_number,
    }.items():
        _expect(env, key, expected)

    run_id = _require_format(env, "GITHUB_RUN_ID", POSITIVE_DECIMAL)
    return PilotBinding(mode=mode, sha=sha, run_id=run_id, run_number=run_number)
