"""Offline admission of a pinned Platform qualification archive.

The trusted caller supplies fresh, authenticated GitHub REST responses under
``/repos/intgral-ai/intcad-platform/actions``: ``runs/{run_id}`` (the current
run, so a later rerun is not hidden), ``runs/{run_id}/attempts/1/jobs`` (complete
response), ``artifacts/{artifact_id}``, and ``artifacts/{artifact_id}/zip``.
The scoped jobs endpoint binds the attempt even when a job omits
``run_attempt``. Artifact ``workflow_run`` links to the run and head, not to
an attempt or a job; the approved controller, first-attempt name, and
independent artifact ID and digest pins bind the aggregate to this evidence.
To establish who uploaded it when approving pins, a trusted reader can check
the upload receipt in the authenticated ``jobs/{gate_job_id}/logs`` endpoint.
This verifier does not authenticate inputs or derive pins.
"""

from dataclasses import dataclass
from datetime import datetime
from hashlib import sha256
from io import BytesIO
import re
from zipfile import BadZipFile, ZipFile

from platform_release_eligibility import (
    PlatformEligibilityError,
    PlatformEligibilityPins,
    _MAX_RECORD_BYTES,
    _REPOSITORY_ID,
    verify_platform_release_eligibility,
)
from verify_release_bytes import Blocked, check_zip_members


_WORKFLOW_PATH = ".github/workflows/release-eligibility.yml"
_GATE_NAME = "Bind three native results"
_MEMBER = "platform-release-eligibility.json"
_MAX_ARCHIVE_BYTES = 64 * 1024
_TIMESTAMP = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z")


@dataclass(frozen=True, kw_only=True)
class PlatformEligibilityArtifactPins:
    """Independent approval for the run, gate and exact artifact bytes.

    ``archive_sha256`` uses GitHub's lowercase ``sha256:`` form; the nested
    record pins include the separate digest of the uncompressed JSON.
    """

    record: PlatformEligibilityPins
    workflow_id: int
    gate_job_id: int
    artifact_id: int
    archive_sha256: str


def _require(condition, message):
    if not condition:
        raise PlatformEligibilityError(message)


def _matches(data, **expected):
    return type(data) is dict and all(
        type(data.get(key)) is type(value) and data[key] == value for key, value in expected.items()
    )


def _verify_gate(attempt_jobs, *, run_id, head_sha, gate_job_id):
    jobs = attempt_jobs.get("jobs") if type(attempt_jobs) is dict else None
    _require(type(jobs) is list and _matches(attempt_jobs, total_count=len(jobs)),
             "expected a complete Platform attempt-jobs response")
    # Match by either identity first to catch an ambiguous name or ID.
    gates = [job for job in jobs if _matches(job, id=gate_job_id) or _matches(job, name=_GATE_NAME)]
    _require(len(gates) == 1 and _matches(gates[0], id=gate_job_id, name=_GATE_NAME, run_id=run_id,
                                         head_sha=head_sha, status="completed", conclusion="success")
             and ("run_attempt" not in gates[0] or _matches(gates[0], run_attempt=1)),
             "Platform gate does not match the successful pinned first-attempt job")


def _unexpired(value, now):
    if type(value) is not str or _TIMESTAMP.fullmatch(value) is None:
        return False
    try:
        expires = datetime.fromisoformat(value[:-1] + "+00:00")
    except ValueError:
        return False
    return type(now) is datetime and now.utcoffset() is not None and now < expires


def _read_member(raw_archive, record_sha256):
    try:
        with ZipFile(BytesIO(raw_archive)) as archive:
            entries = archive.infolist()
            _require(len(entries) == 1 and entries[0].orig_filename == _MEMBER
                     and 0 < entries[0].file_size <= _MAX_RECORD_BYTES
                     and 0 < entries[0].compress_size <= len(raw_archive),
                     "expected one bounded Platform eligibility ZIP member")
            # Validate both headers, member type/flags and the real deflate
            # stream before ZipExtFile can truncate at the declared size.
            check_zip_members(BytesIO(raw_archive), {_MEMBER: (record_sha256, entries[0].file_size)})
            return archive.read(entries[0])
    except (BadZipFile, Blocked, EOFError, NotImplementedError, OSError, RuntimeError, UnicodeError) as error:
        raise PlatformEligibilityError("invalid Platform eligibility ZIP") from error


def verify_platform_eligibility_artifact(
    *, run: dict, attempt_jobs: dict, artifact: dict, raw_archive: bytes,
    pins: PlatformEligibilityArtifactPins, locked_engine_revision: str, now: datetime,
) -> str:
    """Return the verified raw qualification digest, using caller-supplied time."""
    _require(type(pins) is PlatformEligibilityArtifactPins and type(pins.record) is PlatformEligibilityPins,
             "invalid Platform eligibility artifact pins")
    run_id, control_sha = pins.record.run_id, pins.record.control_sha
    _require(all(type(value) is int and 0 < value < 10**20
                 for value in (pins.workflow_id, run_id, pins.gate_job_id, pins.artifact_id))
             and type(control_sha) is str and re.fullmatch(r"[0-9a-f]{40}", control_sha) is not None
             and type(pins.archive_sha256) is str
             and re.fullmatch(r"sha256:[0-9a-f]{64}", pins.archive_sha256) is not None,
             "invalid Platform eligibility artifact pins")
    _require(_matches(run, id=run_id, workflow_id=pins.workflow_id, path=_WORKFLOW_PATH, head_sha=control_sha,
                      head_branch="main", event="workflow_dispatch", run_attempt=1,
                      status="completed", conclusion="success")
             and _matches(run.get("repository"), id=_REPOSITORY_ID)
             and _matches(run.get("head_repository"), id=_REPOSITORY_ID),
             "Platform qualification run does not match the successful pinned first attempt")
    _verify_gate(attempt_jobs, run_id=run_id, head_sha=control_sha, gate_job_id=pins.gate_job_id)
    _require(type(raw_archive) is bytes and 0 < len(raw_archive) <= _MAX_ARCHIVE_BYTES,
             "expected bounded Platform qualification ZIP bytes")
    _require(_matches(artifact, id=pins.artifact_id, name=f"platform-release-eligibility-{run_id}-1",
                      expired=False, size_in_bytes=len(raw_archive), digest=pins.archive_sha256)
             and _matches(artifact.get("workflow_run"), id=run_id, repository_id=_REPOSITORY_ID,
                          head_repository_id=_REPOSITORY_ID, head_branch="main", head_sha=control_sha)
             and _unexpired(artifact.get("expires_at"), now),
             "Platform qualification artifact metadata does not match approval or has expired")
    _require("sha256:" + sha256(raw_archive).hexdigest() == pins.archive_sha256,
             "Platform qualification ZIP digest does not match approval")
    raw = _read_member(raw_archive, pins.record.record_sha256)
    return verify_platform_release_eligibility(raw, pins=pins.record, locked_engine_revision=locked_engine_revision)
