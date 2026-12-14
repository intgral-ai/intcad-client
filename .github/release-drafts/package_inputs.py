"""Load the package inputs of one waiting protected Client release run.

The protected producer runs while ``desktop-release.yml`` waits at the
``intcad-linux-tarball-approval`` environment gate. Before it may stage any
package it must prove that the run's own, unexpired, exact artifacts are the
release inputs:

* the run is the one registered release workflow on ``refs/heads/main`` of this
  repository, first attempt, protected actor, and its head SHA is the workflow
  SHA;
* the admission, Linux build and both native scopes succeeded;
* every required artifact exists exactly once by exact name, is unexpired,
  belongs to this run and head SHA, and has the expected archive digest and
  ZIP member set;
* the release binding and admission parse, agree with each other, name this
  run, and the Linux payload is accepted by the existing pure verifier in
  ``linux_build_payload.py`` after the facts are reconstructed from the
  authenticated archive. The producer's own ``GITHUB_*`` context is never
  synthesized.

This module reads only. It downloads into a private directory, does not run a
packager, does not upload, and does not approve the waiting environment. The
GitHub artifact metadata does not expose the uploading job or the run attempt;
those links stay caller-trusted exactly as the existing lanes document.
"""

from dataclasses import dataclass
from pathlib import Path
import re
import time
from typing import Protocol
from urllib.request import ProxyHandler, Request, build_opener

import linux_build_payload as payload
import linux_build_payload_github as transport
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import native_package_readback as native
import native_package_workflow as native_workflow


# Reuse the tarball consumer's refusal so callers catch one class per release.
Refused = intake.Refused

RELEASE_WORKFLOW_PATH = ".github/workflows/desktop-release.yml"
RELEASE_BRANCH = "main"
RELEASE_EVENT = "workflow_dispatch"
# Display names of the registered jobs in .github/workflows/desktop-build.yml.
REQUIRED_JOBS = (
    "Admit approved Platform evidence for a release",
    "build",
    "Verify the one Linux build payload",
    "windows",
    "macos",
)
NATIVE_LABELS = {
    kind: lanes[0] for kind, lanes in native_workflow.LANES.items()
}
NATIVE_RECEIPT_MEMBER = "receipt.json"

ADMISSION_ARCHIVE = "admission.zip"
LINUX_ARCHIVE = "linux-payload.zip"
LINUX_RECEIPT_ARCHIVE = "linux-receipt.zip"
NATIVE_ARCHIVE = "native-payload-{kind}.zip"
NATIVE_RECEIPT_ARCHIVE = "native-receipt-{kind}.zip"

MAX_RUN_BYTES = 1024 * 1024
MAX_JOBS_BYTES = 4 * 1024 * 1024
MAX_ARTIFACT_PAGE_BYTES = 4 * 1024 * 1024
MAX_JOBS = 100
MAX_ARTIFACTS = 500
MAX_ARTIFACT_PAGES = 5
READ_TIMEOUT = 180
READ_TIMEOUT_SECONDS = 20

_ID = r"[1-9][0-9]{0,19}"
_PAGE = r"[1-9][0-9]{0,2}"
_ROUTE = re.compile(
    rf"repos/{re.escape(payload.REPOSITORY)}/actions/(?:"
    rf"runs/{_ID}(?:/attempts/1/jobs\?per_page=100"
    rf"|/artifacts\?per_page=100&page={_PAGE})?|artifacts/{_ID}(?:/zip)?)"
)

# Fixed routes. The by-ID metadata and ZIP routes come from the existing
# payload transport so this module never invents a new endpoint.
RUN_ROUTE = f"repos/{payload.REPOSITORY}/actions/runs/{{run_id}}"
JOBS_ROUTE = (
    f"repos/{payload.REPOSITORY}/actions/runs/{{run_id}}/attempts/1/jobs"
    "?per_page=100"
)
ARTIFACTS_ROUTE = (
    f"repos/{payload.REPOSITORY}/actions/runs/{{run_id}}/artifacts"
    "?per_page=100&page={page}"
)


@dataclass(frozen=True)
class ReleaseInputs:
    """The exact, authenticated inputs of one waiting protected release run."""

    run_id: int
    run_attempt: int
    workflow_sha: str
    binding: dict[str, object]
    binding_sha256: str
    admission: dict[str, object]
    linux_payload: Path
    linux_facts: dict[str, object]
    native_payloads: dict[str, Path]
    native_facts: dict[str, dict[str, dict[str, object]]]


class Reader(Protocol):
    """The bounded GitHub read abstraction the release lanes already use."""

    def fetch(self, path: str, limit: int) -> bytes:
        """Return the bounded response bytes for one fixed API route."""

    def download(self, path: str, limit: int, sink) -> None:
        """Stream one fixed API route into ``sink``, stopping at ``limit``."""


class GitHubReader:
    """Bounded urllib reader for the fixed release API and artifact routes.

    Redirects use the existing Client artifact handler, which follows only the
    GitHub signed-download hosts and never forwards the bearer token.
    """

    def __init__(self, token):
        intake._require(type(token) is str and re.fullmatch(r"[!-~]+", token),
                         "missing release read token")
        self.token = token
        self.opener = build_opener(
            ProxyHandler({}), native_workflow.ClientArtifactRedirect(),
        )

    def _read(self, path, limit, sink):
        intake._require(type(limit) is int and 0 < limit,
                        "invalid release read limit")
        intake._require(type(path) is str and _ROUTE.fullmatch(path) is not None,
                        "invalid release read route")
        request = Request("https://api.github.com/" + path, headers={
            "Accept": "application/vnd.github+json",
            "Authorization": "Bearer " + self.token,
            "User-Agent": "intcad-client-package-inputs",
        })
        deadline = time.monotonic() + READ_TIMEOUT
        buffer = bytearray() if sink is None else None
        total = 0
        with self.opener.open(request, timeout=READ_TIMEOUT_SECONDS) as response:
            while True:
                intake._require(time.monotonic() < deadline,
                                "release read timed out")
                chunk = response.read(min(1024 * 1024, limit - total + 1))
                if not chunk:
                    break
                total += len(chunk)
                intake._require(total <= limit,
                                "release read exceeds its byte limit")
                if sink is None:
                    buffer.extend(chunk)
                else:
                    sink.write(chunk)
        intake._require(total > 0, "empty release read")
        return None if sink is not None else bytes(buffer)

    def fetch(self, path, limit):
        return self._read(path, limit, None)

    def download(self, path, limit, sink):
        intake._require(callable(getattr(sink, "write", None)),
                        "invalid release download sink")
        self._read(path, limit, sink)


def load_release(run_id: int, reader: Reader, work: Path) -> ReleaseInputs:
    """Return the verified inputs of one waiting protected release run."""
    intake._require(intake._positive(run_id), "invalid release run ID")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "release work directory must be absolute")

    run = _document(reader, RUN_ROUTE.format(run_id=run_id), MAX_RUN_BYTES,
                    "release run record")
    workflow_sha = _validate_run(run, run_id)
    _validate_jobs(
        _document(reader, JOBS_ROUTE.format(run_id=run_id), MAX_JOBS_BYTES,
                  "release jobs record"),
        run_id=run_id, workflow_sha=workflow_sha,
    )
    context = {"run_id": run_id, "workflow_sha": workflow_sha}
    records = _artifact_listing(reader, run_id)
    root = _work_directory(work)

    admission_record = _single_artifact(
        records, intake.ADMISSION_ARTIFACT_NAME, **context,
    )
    admission_path = root / ADMISSION_ARCHIVE
    _download(reader, admission_record, intake.ADMISSION_ARTIFACT_NAME,
              intake.MAX_ADMISSION_ARCHIVE_BYTES, admission_path, context)
    binding, binding_sha256, admission = _release_documents(admission_path,
                                                            context)

    linux_payload, linux_facts = _linux_inputs(
        reader, records, root, binding=binding, admission=admission,
        run_id=run_id, workflow_sha=workflow_sha,
    )
    native_payloads, native_facts = _native_inputs(
        reader, records, root, binding=binding, run_id=run_id,
        workflow_sha=workflow_sha,
    )
    return ReleaseInputs(
        run_id=run_id,
        run_attempt=1,
        workflow_sha=workflow_sha,
        binding=binding,
        binding_sha256=binding_sha256,
        admission=admission,
        linux_payload=linux_payload,
        linux_facts=linux_facts,
        native_payloads=native_payloads,
        native_facts=native_facts,
    )


def _read(reader, path, limit, label):
    try:
        raw = reader.fetch(path, limit)
    except Exception:
        raise Refused(f"{label} is unavailable") from None
    intake._require(type(raw) is bytes and 0 < len(raw) <= limit,
                    f"{label} response is out of bounds")
    return raw


def _document(reader, path, limit, label):
    return intake._json(_read(reader, path, limit, label), label)


def _validate_run(run, run_id):
    intake._require(type(run) is dict, "invalid release run record")
    intake._require(type(run.get("id")) is int and run.get("id") == run_id,
                    "release run identity mismatch")
    intake._require(run.get("path") == RELEASE_WORKFLOW_PATH,
                    "run is not the protected desktop release workflow")
    intake._require(run.get("event") == RELEASE_EVENT,
                    "run is not a workflow_dispatch")
    intake._require(run.get("head_branch") == RELEASE_BRANCH,
                    "release run is not on protected main")
    intake._require(type(run.get("run_attempt")) is int
                    and run.get("run_attempt") == 1,
                    "release run is not the first attempt")
    intake._require(run.get("status") == "in_progress"
                    and run.get("conclusion") is None,
                    "release run is not a waiting run")
    repository = run.get("repository")
    intake._require(type(repository) is dict
                    and repository.get("id") == payload.REPOSITORY_ID,
                    "wrong release repository")
    head_repository = run.get("head_repository")
    intake._require(type(head_repository) is dict
                    and head_repository.get("id") == payload.REPOSITORY_ID,
                    "wrong release head repository")
    actor = run.get("actor")
    intake._require(type(actor) is dict and actor.get("id") == payload.ACTOR_ID,
                    "wrong release actor")
    workflow_sha = run.get("head_sha")
    intake._require(intake._matches(intake.COMMIT, workflow_sha),
                    "invalid release workflow SHA")
    return workflow_sha


def _validate_jobs(document, *, run_id, workflow_sha):
    intake._require(type(document) is dict
                    and type(document.get("jobs")) is list,
                    "invalid release jobs record")
    rows = document["jobs"]
    intake._require(type(document.get("total_count")) is int
                    and document["total_count"] == len(rows)
                    and len(rows) <= MAX_JOBS,
                    "incomplete or oversized release job list")
    counts = {}
    for row in rows:
        intake._require(type(row) is dict and type(row.get("name")) is str,
                        "invalid release job record")
        counts[row["name"]] = counts.get(row["name"], 0) + 1
    for name in REQUIRED_JOBS:
        intake._require(counts.get(name) == 1,
                        f"release job {name!r} is missing or duplicated")
        row = next(row for row in rows if row["name"] == name)
        intake._require(row.get("status") == "completed"
                        and row.get("conclusion") == "success",
                        f"release job {name!r} did not succeed")
        intake._require(row.get("run_id") == run_id
                        and row.get("run_attempt") == 1,
                        f"release job {name!r} is not from this run attempt")
        intake._require(row.get("head_sha") == workflow_sha,
                        f"release job {name!r} is not at the release workflow SHA")


def _artifact_listing(reader, run_id):
    records, total = [], None
    for page in range(1, MAX_ARTIFACT_PAGES + 1):
        document = _document(
            reader, ARTIFACTS_ROUTE.format(run_id=run_id, page=page),
            MAX_ARTIFACT_PAGE_BYTES, "release artifact listing",
        )
        intake._require(type(document) is dict
                        and type(document.get("artifacts")) is list,
                        "invalid release artifact listing")
        total = document.get("total_count")
        intake._require(type(total) is int and total >= 0,
                        "invalid release artifact count")
        intake._require(total <= MAX_ARTIFACTS,
                        "release run uploaded too many artifacts")
        rows = document["artifacts"]
        intake._require(all(type(row) is dict for row in rows),
                        "invalid release artifact record")
        records.extend(rows)
        if len(records) >= total:
            break
    intake._require(total is not None and len(records) == total,
                    "incomplete release artifact listing")
    return records


def _single_artifact(records, name, *, run_id, workflow_sha):
    found = [row for row in records if row.get("name") == name]
    intake._require(len(found) == 1,
                    f"release artifact {name!r} is missing or duplicated")
    record = found[0]
    intake._require(record.get("expired") is False,
                    f"release artifact {name!r} is expired")
    intake._require(intake._positive(record.get("id"))
                    and intake._matches(intake.SHA, record.get("digest"))
                    and intake._positive(record.get("size_in_bytes")),
                    f"release artifact {name!r} identity is invalid")
    run = record.get("workflow_run")
    intake._require(type(run) is dict
                    and run.get("id") == run_id
                    and run.get("repository_id") == payload.REPOSITORY_ID
                    and run.get("head_repository_id") == payload.REPOSITORY_ID
                    and run.get("head_branch") == RELEASE_BRANCH
                    and run.get("head_sha") == workflow_sha,
                    f"release artifact {name!r} is not from this protected run")
    return record


def _work_directory(work):
    try:
        work.mkdir(mode=0o700)
    except FileExistsError:
        raise Refused("release work directory already exists") from None
    except OSError:
        raise Refused("release work directory cannot be created") from None
    return work


def _download(reader, record, name, limit, destination, context):
    """Re-read the by-ID record, then download and measure the exact archive."""
    intake._download_artifact(
        reader, record["id"], name, record["digest"], limit, destination,
        same_run=context,
    )
    return destination


def _release_documents(path, context):
    members = intake._read_zip_entries(path, {
        "binding.json": intake.MAX_BINDING_BYTES,
        "admission.json": intake.MAX_ADMISSION_BYTES,
    })
    raw_binding = members["binding.json"]
    raw_admission = members["admission.json"]
    binding = intake._json(raw_binding, "release binding")
    try:
        producer._validate_binding(binding)
    except producer.Refused as error:
        raise Refused(str(error)) from None
    intake._require(binding["runId"] == context["run_id"]
                    and binding["runAttempt"] == 1
                    and binding["workflowSha"] == context["workflow_sha"],
                    "release binding is not for this protected attempt")
    admission = intake._json(raw_admission, "release admission")
    intake._require(type(admission) is dict
                    and type(admission.get("engineRevision")) is str,
                    "invalid release admission record")
    intake._require(admission["engineRevision"] == payload.ENGINE_REVISION,
                    "release admission names another Engine revision")
    binding_sha256 = intake._sha(raw_binding)
    intake._validate_admission(
        raw_binding, raw_admission, binding_sha256=binding_sha256,
        context={
            "run_id": context["run_id"], "attempt": 1,
            "workflow_sha": context["workflow_sha"],
        },
        expected={
            "qualification_sha256": binding["qualificationSha256"],
            "engine_revision": admission["engineRevision"],
            "source_revision": binding["sourceRevision"],
            "source_tree": binding["sourceTree"],
            "lock_sha256": binding["lockSha256"],
        },
    )
    return binding, binding_sha256, admission


def _linux_inputs(reader, records, root, *, binding, admission, run_id,
                  workflow_sha):
    """Reconstruct the producer's exact facts and accept them as the verifier would."""
    context = {"run_id": run_id, "workflow_sha": workflow_sha}
    artifact = _single_artifact(records, payload.ARTIFACT_NAME, **context)
    receipt_artifact = _single_artifact(
        records, transport.RECEIPT_ARTIFACT_NAME, **context,
    )
    archive_path = root / LINUX_ARCHIVE
    receipt_path = root / LINUX_RECEIPT_ARCHIVE
    _download(reader, artifact, payload.ARTIFACT_NAME,
              intake.MAX_PAYLOAD_ARCHIVE_BYTES, archive_path, context)
    _download(reader, receipt_artifact, transport.RECEIPT_ARTIFACT_NAME,
              transport.MAX_RECEIPT_ZIP_BYTES, receipt_path, context)
    receipt = intake._json(
        intake._read_zip_entries(
            receipt_path, {transport.RECEIPT_MEMBER: transport.MAX_RECEIPT_BYTES},
        )[transport.RECEIPT_MEMBER],
        "producer upload receipt",
    )
    members = intake._read_zip_entries(archive_path, {
        name: (intake.MAX_PAYLOAD_ARCHIVE_BYTES if name in payload.BINARIES
               else payload.MAX_INVENTORY_BYTES)
        for name in payload.MEMBERS
    })
    inventory = members["inventory.json"]
    binaries = {
        name: {"sha256": intake._sha(members[name]), "bytes": len(members[name])}
        for name in payload.BINARIES
    }
    document = {
        "artifact_id": artifact["id"],
        "run_id": run_id,
        "run_attempt": 1,
        "workflow_sha": workflow_sha,
        "engine_revision": admission["engineRevision"],
        "source_revision": binding["sourceRevision"],
        "source_tree": binding["sourceTree"],
        "lock_sha256": binding["lockSha256"],
        "archive_sha256": artifact["digest"],
        "inventory_sha256": intake._sha(inventory),
        "inventory_bytes": len(inventory),
        "binaries": [
            {"name": name, "sha256": binaries[name]["sha256"],
             "bytes": binaries[name]["bytes"]}
            for name in payload.BINARIES
        ],
    }
    try:
        pins = transport._pins_from_document(document)
    except Exception:
        raise Refused("invalid reconstructed Linux payload pins") from None
    raw_archive = intake._read_regular(
        archive_path, intake.MAX_PAYLOAD_ARCHIVE_BYTES,
        "Linux build payload archive",
    )
    try:
        facts = payload.verify_linux_build_payload(
            artifact=artifact, producer=receipt, raw_archive=raw_archive,
            inventory_raw=inventory, pins=pins,
        )
    except payload.LinuxBuildPayloadError as error:
        raise Refused(str(error)) from None
    try:
        producer._validate_facts(facts)
        producer._facts_match_binding(facts, binding)
    except producer.Refused as error:
        raise Refused(str(error)) from None
    intake._require(facts["engineRevision"] == admission["engineRevision"],
                    "release facts and admission name different Engine revisions")
    return archive_path, facts


def _native_inputs(reader, records, root, *, binding, run_id, workflow_sha):
    context = {"run_id": run_id, "workflow_sha": workflow_sha}
    payloads, facts = {}, {}
    for kind, label in NATIVE_LABELS.items():
        payload_name = f"intcad-native-package-payload-{label}"
        receipt_name = f"intcad-desktop-native-{label}"
        artifact = _single_artifact(records, payload_name, **context)
        receipt_artifact = _single_artifact(records, receipt_name, **context)
        archive_path = root / NATIVE_ARCHIVE.format(kind=kind)
        receipt_path = root / NATIVE_RECEIPT_ARCHIVE.format(kind=kind)
        _download(reader, artifact, payload_name, native.MAX_NATIVE_ARCHIVE_BYTES,
                  archive_path, context)
        _download(reader, receipt_artifact, receipt_name,
                  transport.MAX_RECEIPT_ZIP_BYTES, receipt_path, context)
        members = intake._read_zip_entries(archive_path, {
            name: native.MAX_NATIVE_ARCHIVE_BYTES // 2
            for name in native.BINARY_LAYOUTS[kind]
        })
        _validate_native_receipt(
            intake._json(
                intake._read_zip_entries(
                    receipt_path,
                    {NATIVE_RECEIPT_MEMBER: transport.MAX_RECEIPT_BYTES},
                )[NATIVE_RECEIPT_MEMBER],
                "native build receipt",
            ),
            kind, binding, **context,
        )
        payloads[kind] = archive_path
        facts[kind] = {
            name: {"sha256": intake._sha(content), "bytes": len(content)}
            for name, content in members.items()
        }
    return payloads, facts


def _validate_native_receipt(receipt, kind, binding, *, run_id, workflow_sha):
    intake._require(type(receipt) is dict, "invalid native build receipt")
    intake._require(receipt.get("schema") == "intcad-desktop-native-smoke/1"
                    and receipt.get("scope") == "private-release-build-link-smoke",
                    "invalid native build receipt scope")
    run = receipt.get("run")
    intake._require(type(run) is dict
                    and run.get("repository_id") == payload.REPOSITORY_ID
                    and run.get("actor_id") == payload.ACTOR_ID
                    and run.get("run_id") == run_id
                    and run.get("run_attempt") == 1
                    and run.get("workflow_sha") == workflow_sha,
                    "native build receipt is not from this protected run")
    intake._require(run.get("workflow_ref") == payload.WORKFLOW_REF,
                    "native build receipt names another control workflow")
    candidate = receipt.get("candidate")
    intake._require(type(candidate) is dict
                    and candidate.get("ref") == binding["sourceRef"]
                    and candidate.get("commit") == binding["sourceRevision"]
                    and candidate.get("tree") == binding["sourceTree"]
                    and candidate.get("lock_sha256")
                    == binding["lockSha256"].removeprefix("sha256:"),
                    "native build receipt is not from this protected release "
                    "candidate")
    build = receipt.get("build")
    intake._require(type(build) is dict and build.get("profile") == "release",
                    "native build receipt is not a release build")
    runner = receipt.get("runner")
    intake._require(type(runner) is dict
                    and runner.get("label") == NATIVE_LABELS[kind]
                    and runner.get("environment") == "github-hosted",
                    "native build receipt names the wrong runner")
