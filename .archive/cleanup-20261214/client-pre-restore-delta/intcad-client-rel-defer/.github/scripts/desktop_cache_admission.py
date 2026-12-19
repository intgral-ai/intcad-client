"""Admit a pinned Platform publication before opening a Client storage session.

The trusted controller must obtain run, attempt-jobs and artifact metadata
directly from GitHub using the pinned IDs, not from the producer's ZIP.
The archive contains two typed receipts and is never extracted to disk.
"""

from dataclasses import dataclass
import io
import re
import stat
from zipfile import BadZipFile, ZIP_DEFLATED, ZIP_STORED, ZipFile
import zlib

from desktop_cache_transfer import (
    TransferError, _load_admitted, _receipt, copy_seed, require, sha256, validate_run_prefix,
)

REPOSITORY_ID = 1472230006
WORKFLOW_PATH = ".github/workflows/cache-publish.yml"
MAX_RECEIPT = 64 * 1024
MAX_ARCHIVE = 256 * 1024


@dataclass(frozen=True)
class ProducerPin:
    workflow_id: int
    workflow_sha: str
    run_id: int
    actor_id: int
    artifact_id: int
    archive_sha256: str
    suffix: str


def _matches(record, **expected):
    return isinstance(record, dict) and all(
        type(record.get(field)) is type(value) and record[field] == value
        for field, value in expected.items()
    )


def _admit_archive(pin, run, jobs, artifact, raw):
    require(isinstance(pin, ProducerPin)
            and all(type(value) is int and 0 < value < 10**20 for value in
                    (pin.workflow_id, pin.run_id, pin.actor_id, pin.artifact_id))
            and isinstance(pin.workflow_sha, str) and re.fullmatch(r"[0-9a-f]{40}", pin.workflow_sha)
            and isinstance(pin.archive_sha256, str) and re.fullmatch(r"[0-9a-f]{64}", pin.archive_sha256)
            and isinstance(pin.suffix, str), "invalid pinned producer identity")
    require(_matches(run, id=pin.run_id, workflow_id=pin.workflow_id, path=WORKFLOW_PATH,
                     head_sha=pin.workflow_sha, head_branch="main", run_attempt=1, event="workflow_dispatch",
                     status="completed", conclusion="success")
            and all(_matches(run.get(field), id=expected) for field, expected in (
                ("repository", REPOSITORY_ID), ("head_repository", REPOSITORY_ID),
                ("actor", pin.actor_id), ("triggering_actor", pin.actor_id),
            )), "producer run does not match approval")
    require(_matches(jobs, total_count=2) and isinstance(jobs.get("jobs"), list)
            and len(jobs["jobs"]) == 2, "unrecognized producer attempt jobs")
    for name, conclusion in (("publish", "success"), ("admission", "skipped")):
        require(any(_matches(job, name=name, conclusion=conclusion, status="completed",
                             run_id=pin.run_id, run_attempt=1, head_sha=pin.workflow_sha)
                    for job in jobs["jobs"]), "producer did not complete the admitted publish job")
    require(type(raw) is bytes and 0 < len(raw) <= MAX_ARCHIVE
            and _matches(artifact, id=pin.artifact_id, name=f"platform-cache-publication-{pin.run_id}-1",
                         expired=False, size_in_bytes=len(raw), digest=f"sha256:{pin.archive_sha256}")
            and _matches(artifact.get("workflow_run"), id=pin.run_id, head_sha=pin.workflow_sha,
                         head_branch="main", repository_id=REPOSITORY_ID, head_repository_id=REPOSITORY_ID)
            and sha256(raw) == pin.archive_sha256, "publication archive does not match approval")
    try:
        with ZipFile(io.BytesIO(raw)) as archive:
            entries = archive.infolist()
            require(len(entries) == 2
                    and {item.orig_filename for item in entries} == {"prewarm.json", "publication.json"}
                    and all(stat.S_IFMT(item.external_attr >> 16) in (0, stat.S_IFREG)
                            and 0 < item.file_size <= MAX_RECEIPT and not item.flag_bits & 1
                            and item.compress_type in (ZIP_STORED, ZIP_DEFLATED) for item in entries),
                    "unexpected publication archive members")
            return archive.read("prewarm.json"), archive.read("publication.json")
    except (BadZipFile, RuntimeError, OSError, NotImplementedError, zlib.error) as error:
        raise TransferError("unreadable publication archive") from error


def copy_pending_seed(make_store, pin, run, jobs, artifact, raw_archive, client_run, private_prefix):
    """Verify handoff, then open an exact-scope Client session and copy the stock bytes.

    make_store(shared_prefix, private_prefix, suffix) must supply authenticated
    access limited to shared read and run-private read/conditional creation.
    """
    validate_run_prefix(private_prefix, "client-private", client_run)
    prewarm, publication = _admit_archive(pin, run, jobs, artifact, raw_archive)
    prewarm_digest = sha256(prewarm)
    pending = _load_admitted(publication, sha256(publication))
    context, rows = _receipt(prewarm, prewarm_digest, pin.workflow_sha, pin.run_id, canonical=True)
    require(set(rows) == {pin.suffix}, "platform object does not match the approved stock key")
    shared_prefix = f"shared/d2/sccache/int1501/{context}/run-{pin.run_id}-1/"
    expected = {
        "schema": 1, "state": "pending-client-readback", "producer_run": pin.run_id,
        "producer_workflow_sha": pin.workflow_sha, "receipt_sha256": prewarm_digest,
        "shared_prefix": shared_prefix, "public_context_sha256": context, "object": rows[pin.suffix],
    }
    require(set(pending) == set(expected) and _matches(pending, **expected)
            and _matches(pending["object"], **rows[pin.suffix]), "pending receipt does not bind the admitted artifact")
    ledger = copy_seed(make_store(shared_prefix, private_prefix, pin.suffix),
                       prewarm, prewarm_digest, pin.workflow_sha, pin.run_id, client_run,
                       shared_prefix, private_prefix)
    return ledger | {"producer_artifact_id": pin.artifact_id, "producer_archive_sha256": pin.archive_sha256,
                     "producer_workflow_id": pin.workflow_id, "producer_actor_id": pin.actor_id}
