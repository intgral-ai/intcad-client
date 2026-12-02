"""Verify a Platform qualification record against separately trusted run facts.

``TrustedRun`` is a caller-supplied statement about a provider run, attempt,
source revision, artifact and revocation state. It must be built by a trusted
caller from provider data, never from the qualification record. A record with
plausible run fields proves nothing on its own.

The local fixtures used in tests are synthetic unit-test data only. Passing
these checks locally cannot make a run trusted or support a release decision.
"""
from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from typing import Any, NoReturn

POLICY_VERSION = "int-1501-d2-v1"

_MODE = "qualification"
_SCHEMA_VERSION = 1
_HEX40 = re.compile(r"[0-9a-f]{40}")
_SHA256 = re.compile(r"sha256:[0-9a-f]{64}")
_WORKFLOW = re.compile(r"\.github/workflows/[A-Za-z0-9][A-Za-z0-9._-]*\.yml")
_TEST_ID = re.compile(r"[A-Za-z0-9_.:-]+")

_RECORD_KEYS = frozenset(
    {
        "schemaVersion",
        "policyVersion",
        "mode",
        "repositoryId",
        "workflow",
        "runId",
        "runAttempt",
        "sourceRevision",
        "contextSha256",
        "tests",
    }
)
_TEST_KEYS = frozenset({"id", "status"})


class QualificationError(ValueError):
    """A fail-closed refusal. No partial qualification is returned."""


def _require(condition: object, message: str) -> None:
    if not condition:
        raise QualificationError(message)


def _positive_int(value: object, label: str) -> None:
    _require(type(value) is int and value > 0, f"{label} must be a positive integer")


def _boolean(value: object, label: str) -> None:
    _require(type(value) is bool, f"{label} must be a boolean")


def _source_sha(value: object, label: str) -> None:
    _require(type(value) is str and _HEX40.fullmatch(value) is not None, f"{label} must be a full lowercase commit SHA")


def _digest(value: object, label: str) -> None:
    _require(type(value) is str and _SHA256.fullmatch(value) is not None, f"{label} must be a sha256 digest")


def _workflow(value: object, label: str) -> None:
    _require(type(value) is str and _WORKFLOW.fullmatch(value) is not None, f"{label} must be an exact workflow path")


def _test_id(value: object) -> None:
    _require(
        type(value) is str
        and value.strip() == value
        and _TEST_ID.fullmatch(value) is not None,
        "test identity must be a non-empty exact test ID",
    )


def _object(value: object, label: str) -> None:
    _require(type(value) is dict, f"{label} must be a JSON object")


@dataclass(frozen=True)
class TrustedRun:
    """Facts supplied by a trusted provider caller, never parsed from a record."""

    repository_id: int
    workflow: str
    source_sha: str
    run_id: int
    run_attempt: int
    artifact_sha256: str
    successful: bool
    revoked: bool

    def __post_init__(self) -> None:
        _positive_int(self.repository_id, "repository id")
        _workflow(self.workflow, "workflow")
        _source_sha(self.source_sha, "source revision")
        _positive_int(self.run_id, "run id")
        _positive_int(self.run_attempt, "run attempt")
        _digest(self.artifact_sha256, "artifact digest")
        _boolean(self.successful, "successful")
        _boolean(self.revoked, "revoked")


@dataclass(frozen=True)
class ExpectedContext:
    """The exact source, policy and normalized build context a record must prove."""

    source_sha: str
    schema_version: int
    policy_version: str
    context_sha256: str
    required_test_ids: tuple[str, ...]

    def __post_init__(self) -> None:
        _source_sha(self.source_sha, "expected source revision")
        _require(
            type(self.schema_version) is int and self.schema_version == _SCHEMA_VERSION,
            "expected schema version is not supported",
        )
        _require(
            type(self.policy_version) is str and self.policy_version == POLICY_VERSION,
            "expected policy version is not supported",
        )
        _digest(self.context_sha256, "expected context digest")
        _require(
            type(self.required_test_ids) is tuple and bool(self.required_test_ids),
            "expected test IDs must be a non-empty tuple",
        )
        for test_id in self.required_test_ids:
            _test_id(test_id)
        _require(
            len(set(self.required_test_ids)) == len(self.required_test_ids),
            "expected test IDs must be unique",
        )


def _reject_constant(token: str) -> NoReturn:
    raise QualificationError(f"non-finite JSON number is not allowed: {token}")


def _unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    value: dict[str, Any] = {}
    for key, item in pairs:
        if key in value:
            raise QualificationError(f"duplicate JSON object key: {key}")
        value[key] = item
    return value


def _parse_record(record: bytes) -> dict[str, Any]:
    try:
        data = json.loads(
            record,
            object_pairs_hook=_unique_object,
            parse_constant=_reject_constant,
        )
    except QualificationError:
        raise
    except (UnicodeDecodeError, ValueError, TypeError, RecursionError) as error:
        raise QualificationError("record is not valid JSON") from error
    _object(data, "record")
    return data


def _parse_tests(value: object) -> tuple[str, ...]:
    _require(type(value) is list, "tests must be a JSON array")
    _require(bool(value), "tests must contain at least one result")
    seen: set[str] = set()
    for item in value:
        _object(item, "test result")
        _require(set(item) == _TEST_KEYS, "test result has missing or unknown fields")
        _test_id(item["id"])
        _require(item["status"] == "passed", "test result did not pass")
        _require(item["id"] not in seen, "duplicate test identity")
        seen.add(item["id"])
    return tuple(seen)


def verify_qualification(
    record: bytes, trusted: TrustedRun, expected: ExpectedContext
) -> tuple[str, ...]:
    """Return the verified test IDs or raise ``QualificationError``.

    The record bytes must hash to the artifact digest named by the trusted run.
    Run, repository, workflow, source, policy and context fields are checked
    against the trusted run and expected context, not accepted from the record.
    """
    _require(type(record) is bytes, "record must be bytes")
    _require(type(trusted) is TrustedRun, "a separately trusted run is required")
    _require(type(expected) is ExpectedContext, "an expected context is required")

    measured = "sha256:" + hashlib.sha256(record).hexdigest()
    _require(measured == trusted.artifact_sha256, "record bytes do not match the trusted artifact digest")
    _require(trusted.successful, "trusted run did not succeed")
    _require(not trusted.revoked, "trusted run was revoked")
    _require(
        trusted.source_sha == expected.source_sha,
        "trusted run and expected context name different source revisions",
    )

    data = _parse_record(record)
    _require(set(data) == _RECORD_KEYS, "record has missing or unknown fields")
    _require(
        type(data["schemaVersion"]) is int and data["schemaVersion"] == _SCHEMA_VERSION,
        "record schema version is not supported",
    )
    _require(
        type(data["policyVersion"]) is str and data["policyVersion"] == POLICY_VERSION,
        "record policy version is not supported",
    )
    _require(
        type(data["mode"]) is str and data["mode"] == _MODE,
        "record is not a qualification record",
    )
    _positive_int(data["repositoryId"], "record repository id")
    _require(data["repositoryId"] == trusted.repository_id, "record repository does not match the trusted run")
    _workflow(data["workflow"], "record workflow")
    _require(data["workflow"] == trusted.workflow, "record workflow does not match the trusted run")
    _positive_int(data["runId"], "record run id")
    _require(data["runId"] == trusted.run_id, "record run id does not match the trusted run")
    _positive_int(data["runAttempt"], "record run attempt")
    _require(data["runAttempt"] == trusted.run_attempt, "record run attempt does not match the trusted run")
    _source_sha(data["sourceRevision"], "record source revision")
    _require(
        data["sourceRevision"] == trusted.source_sha
        and data["sourceRevision"] == expected.source_sha,
        "record source revision does not match the trusted run and expected context",
    )
    _digest(data["contextSha256"], "record context digest")
    _require(data["contextSha256"] == expected.context_sha256, "record context does not match the expected context")

    verified = _parse_tests(data["tests"])
    _require(
        set(verified) == set(expected.required_test_ids),
        "record tests do not exactly cover the required test IDs",
    )
    return tuple(sorted(verified))
