"""Read a pinned Platform eligibility archive through a trusted GitHub client."""

from datetime import datetime
import json
import re

from platform_eligibility_artifact import PlatformEligibilityArtifactPins
from platform_release_eligibility import PlatformEligibilityPins
from release_candidate_qualification import (
    CandidateQualificationError,
    admit_release,
    qualify_release_candidate,
)


_API = "repos/intgral-ai/intcad-platform/actions/"
_METADATA_BYTES = 1024 * 1024
_LOG_BYTES = 2 * 1024 * 1024
_ARCHIVE_BYTES = 64 * 1024
_UPLOAD_RECEIPT = re.compile(
    rb"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,9})?Z "
    rb"Artifact ([A-Za-z0-9][A-Za-z0-9._-]{0,199}) has been successfully uploaded! "
    rb"Final size is ([1-9][0-9]{0,19}) bytes\. Artifact ID is ([1-9][0-9]{0,19})"
)


def _read(fetch, path, limit):
    try:
        raw = fetch(_API + path, limit)
    except (OSError, ValueError, RuntimeError):
        raise CandidateQualificationError("Platform eligibility provider read failed.") from None
    if type(raw) is not bytes or not 0 < len(raw) <= limit:
        raise CandidateQualificationError("Expected a bounded Platform eligibility provider response.")
    return raw


def _unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("Duplicate field")
    return result


def _constant(_):
    raise ValueError("Non-JSON constant")


def _metadata(fetch, path):
    raw = _read(fetch, path, _METADATA_BYTES)
    try:
        response = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique, parse_constant=_constant)
    except (ValueError, RecursionError):
        raise CandidateQualificationError("Invalid Platform eligibility provider metadata.") from None
    if type(response) is not dict:
        raise CandidateQualificationError("Expected Platform eligibility provider metadata.")
    return response


def _provider_evidence(*, platform_pins, fetch):
    if type(platform_pins) is not PlatformEligibilityArtifactPins or type(platform_pins.record) is not PlatformEligibilityPins:
        raise CandidateQualificationError("Invalid Platform eligibility provider pins.")
    run_id = platform_pins.record.run_id
    job_id, artifact_id = platform_pins.gate_job_id, platform_pins.artifact_id
    if not all(type(value) is int and 0 < value < 10**20
               for value in (run_id, platform_pins.workflow_id, job_id, artifact_id)):
        raise CandidateQualificationError("Invalid Platform eligibility provider IDs.")

    # Read the initial snapshot before the slow log/ZIP reads; the final
    # run, attempt-jobs and artifact snapshots below are authoritative.
    _metadata(fetch, f"runs/{run_id}")
    _metadata(fetch, f"runs/{run_id}/attempts/1/jobs?per_page=10")
    artifact = _metadata(fetch, f"artifacts/{artifact_id}")
    size = artifact.get("size_in_bytes")
    if type(size) is not int or not 0 < size <= _ARCHIVE_BYTES:
        raise CandidateQualificationError("Invalid Platform eligibility artifact size.")
    log = _read(fetch, f"jobs/{job_id}/logs", _LOG_BYTES)
    expected = (f"platform-release-eligibility-{run_id}-1".encode("ascii"),
                str(size).encode("ascii"), str(artifact_id).encode("ascii"))
    receipts = [receipt.groups() for line in log.splitlines()
                if (receipt := _UPLOAD_RECEIPT.fullmatch(line)) is not None]
    if receipts != [expected]:
        raise CandidateQualificationError("Platform gate upload receipt does not match the approved artifact.")
    raw_archive = _read(fetch, f"artifacts/{artifact_id}/zip", _ARCHIVE_BYTES)
    # The log and ZIP reads are the slowest steps. Re-read the current run,
    # attempt-jobs and artifact snapshots afterwards so a rerun, status change,
    # expiry or replacement before the grant is refused by the verifier.
    run = _metadata(fetch, f"runs/{run_id}")
    attempt_jobs = _metadata(fetch, f"runs/{run_id}/attempts/1/jobs?per_page=10")
    artifact = _metadata(fetch, f"artifacts/{artifact_id}")
    return {
        "run": run, "attempt_jobs": attempt_jobs, "artifact": artifact, "raw_archive": raw_archive,
    }


def _sample_now(now):
    value = now() if callable(now) else now
    if type(value) is not datetime:
        raise CandidateQualificationError("Invalid Platform eligibility admission time.")
    return value


def qualify_from_provider(*, approved_binding, source_pins, checkout, platform_pins, now, fetch):
    """Qualify from fixed by-ID routes; the caller authenticates and bounds transport.

    ``fetch(path, limit)`` must return bytes from the exact GitHub API route,
    not follow caller-controlled endpoints, and stop reading at the limit.
    The run, job, artifact, and digests must be approved independently of it.
    ``now`` may be a callable; it is sampled only after the final snapshots.
    """
    evidence = _provider_evidence(platform_pins=platform_pins, fetch=fetch)
    return qualify_release_candidate(
        approved_binding=approved_binding, source_pins=source_pins, checkout=checkout,
        platform_pins=platform_pins, now=_sample_now(now), **evidence,
    )


def admit_from_provider(*, admissions, platform_pins, now, fetch):
    """Read one approved Platform record once and bind distinct Client admissions.

    ``now`` may be a callable; it is sampled only after the final snapshots.
    """
    evidence = _provider_evidence(platform_pins=platform_pins, fetch=fetch)
    return admit_release(admissions=admissions, platform_pins=platform_pins, now=_sample_now(now), **evidence)
