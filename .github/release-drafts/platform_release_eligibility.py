"""Bind already verified Platform eligibility bytes to a Desktop release.

The caller supplies independent approved pins and the Engine Git revision
from the admitted Desktop lock/resolution. This adapter does not establish
provider provenance, fetch evidence, or resolve Cargo dependencies.
"""

from dataclasses import dataclass
from hashlib import sha256
import json
import re


_MAX_RECORD_BYTES = 16 * 1024
_REPOSITORY_ID = 1472230006
_WORKFLOW_REF = "intgral-ai/intcad-platform/.github/workflows/release-eligibility.yml@refs/heads/main"
_TARGETS = frozenset({"x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin"})
_GIT_SHA = re.compile(r"[0-9a-f]{40}")
_HEX_SHA256 = re.compile(r"[0-9a-f]{64}")
_PREFIXED_SHA256 = re.compile(r"sha256:[0-9a-f]{64}")
_LANE_EVIDENCE_FIELDS = {"jobId", "artifactId", "artifactSha256", "recordSha256"}


class PlatformEligibilityError(ValueError):
    """Platform qualification cannot be bound to the Desktop release."""


@dataclass(frozen=True, kw_only=True)
class PlatformEligibilityPins:
    """Approved Platform context, source identity and exact aggregate digest.

    Policy and source lock SHA-256 use the producer's bare hex. The aggregate
    record pin uses the Client contract's ``sha256:`` prefix.
    """

    control_sha: str
    run_id: int
    policy_sha256: str
    source_revision: str
    source_tree: str
    source_lock_sha256: str
    record_sha256: str


def _require(condition, reason):
    if not condition:
        raise PlatformEligibilityError(reason)


def _matches(pattern, value):
    return type(value) is str and pattern.fullmatch(value) is not None


def _positive_int(value):
    return type(value) is int and value > 0


def _unique_object(pairs):
    result = {}
    for key, value in pairs:
        _require(key not in result, "duplicate Platform eligibility JSON key")
        result[key] = value
    return result


def _reject_constant(_):
    raise PlatformEligibilityError("non-finite Platform eligibility JSON number")


def _check_fields(value, expected, label, *, extra_fields=()):
    _require(type(value) is dict and value.keys() == expected.keys() | set(extra_fields),
             f"invalid {label} fields")
    # Python would otherwise consider JSON true and 1.0 equal to integer 1.
    _require(all(type(value[key]) is type(pin) and value[key] == pin for key, pin in expected.items()),
             f"{label} does not match expected values")


def verify_platform_release_eligibility(
    raw: bytes, *, pins: PlatformEligibilityPins, locked_engine_revision: str,
) -> str:
    """Return the exact raw bytes' SHA-256 in Client ``qualificationSha256`` form."""
    _require(type(raw) is bytes and 0 < len(raw) <= _MAX_RECORD_BYTES,
             "expected bounded Platform eligibility JSON bytes")
    _require(_matches(_GIT_SHA, pins.control_sha) and _positive_int(pins.run_id) and pins.run_id < 10**20
             and _matches(_HEX_SHA256, pins.policy_sha256) and _matches(_GIT_SHA, pins.source_revision)
             and _matches(_GIT_SHA, pins.source_tree) and _matches(_HEX_SHA256, pins.source_lock_sha256)
              and _matches(_PREFIXED_SHA256, pins.record_sha256),
              "invalid Platform eligibility pins")
    _require(pins.control_sha != pins.source_revision,
             "Platform eligibility requires distinct controller and source revisions")
    _require(_matches(_GIT_SHA, locked_engine_revision) and locked_engine_revision == pins.source_revision,
             "Platform source pin does not match the locked Desktop Engine revision")
    # The aggregate pin also binds each provider ID to its specific lane.
    digest = "sha256:" + sha256(raw).hexdigest()
    _require(digest == pins.record_sha256, "Platform eligibility aggregate digest differs")
    try:
        record = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique_object, parse_constant=_reject_constant)
    except PlatformEligibilityError:
        raise
    except (ValueError, RecursionError) as error:
        raise PlatformEligibilityError("invalid Platform eligibility JSON") from error

    context = {"controlSha": pins.control_sha, "runId": pins.run_id, "runAttempt": 1,
               "policySha256": pins.policy_sha256}
    _check_fields(record, {
        **context, "schemaVersion": 1, "kind": "platform-release-eligibility",
        "repositoryId": _REPOSITORY_ID, "workflowRef": _WORKFLOW_REF,
    }, "Platform eligibility aggregate", extra_fields=("source", "lanes"))
    _check_fields(record["source"], {
        "revision": pins.source_revision, "tree": pins.source_tree, "lockSha256": pins.source_lock_sha256,
    }, "Platform eligibility source")

    lanes = record["lanes"]
    _require(type(lanes) is dict and lanes.keys() == _TARGETS,
             "Platform eligibility requires the exact three native lanes")
    jobs, artifacts = set(), set()
    for target, lane in lanes.items():
        _check_fields(lane, {**context, "target": target, "conclusion": "success"},
                      "Platform eligibility lane", extra_fields=_LANE_EVIDENCE_FIELDS)
        job, artifact = lane["jobId"], lane["artifactId"]
        _require(_positive_int(job) and _positive_int(artifact) and job not in jobs and artifact not in artifacts,
                 "invalid or duplicate Platform eligibility job or artifact ID")
        _require(_matches(_PREFIXED_SHA256, lane["artifactSha256"])
                 and _matches(_HEX_SHA256, lane["recordSha256"]),
                 "invalid Platform eligibility lane digest")
        jobs.add(job)
        artifacts.add(artifact)
    return digest
