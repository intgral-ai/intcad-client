"""Load the package inputs of one waiting protected Client release run.

The protected producer runs on the Jammy job only, while ``desktop-release.yml``
waits at the ``intcad-linux-tarball-approval`` environment gate. The shared hash
helper uses POSIX open flags, so this module refuses to run on Windows. Before
it may stage any package it must prove that the run's own, unexpired, exact
artifacts are the release inputs:

* the run is the one registered release workflow on ``refs/heads/main`` of this
  repository, first attempt, protected actor, and its head SHA is the workflow
  SHA; it called ``.github/workflows/desktop-build.yml`` at that same SHA;
* the run is paused at the Linux tarball approval environment. GitHub reports
  ``waiting`` for a run paused at environment protection, so ``waiting`` or
  ``in_progress`` is accepted only while ``pending_deployments`` lists that
  environment; the run, attempt and gate are re-read at the end;
* the admission, Linux build and both native scopes succeeded;
* every required artifact exists exactly once by exact name, is unexpired with
  at least the requested remaining lifetime, belongs to this run and head SHA,
  and has the expected archive length and digest and ZIP member set;
* the release binding and admission parse and equal the owner-approved values
  read from the control checkout at the run's head SHA: the build policy
  constants, ``platform_eligibility_approvals.json`` and the release contract
  digest. Expectations never come from the downloaded binding;
* the Linux payload is accepted by the existing pure verifier in
  ``linux_build_payload.py`` after the facts are reconstructed from the
  authenticated archive. The producer's own ``GITHUB_*`` context is never
  synthesized.

The caller must supply ``control``, a checkout whose object store contains the
trusted control revision, and ``trusted_control_sha``: the protected-main SHA
the producer job itself runs at (its own ``GITHUB_SHA``, verified like the
existing modules verify their workflow SHA). The release run's ``head_sha`` and
``referenced_workflows`` SHA must equal it, so the producer runs at the same
main revision as the release it serves; main must not move during a release,
which the serialized release concurrency already implies. Every control file is
read from ``control`` as a blob of that SHA with Git replacement objects
disabled (``git --no-replace-objects``, ``GIT_NO_REPLACE_OBJECTS=1``); a
repository with any ``refs/replace/`` entry is refused, ``<sha>^{commit}`` must
resolve to the trusted SHA, working-tree edits are ignored, and nothing in the
control tree is imported or executed. The build policy constants are parsed as
data with ``ast`` and only plain top-level literal assignments are accepted.

``export_candidate`` materialises the admitted commit's tree into a new, empty
directory with ``git archive`` (replacement objects disabled) and verifies the
exported ``desktop/Cargo.lock`` SHA-256 against the binding. Later steps use
only the exported directory.

This module reads only. It downloads into a private directory, does not run a
packager, does not upload, and does not approve the waiting environment. The
GitHub artifact metadata does not expose the uploading job or the run attempt;
those links stay caller-trusted exactly as the existing lanes document.
"""

from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
import ast
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tarfile
import time
from typing import Protocol
from urllib.request import ProxyHandler, Request, build_opener

import linux_build_payload as payload
import linux_build_payload_github as transport
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import native_package_readback as native
import native_package_workflow as native_workflow
import release_admission as admission_module


# Reuse the tarball consumer's refusal so callers catch one class per release.
Refused = intake.Refused

RELEASE_WORKFLOW_PATH = ".github/workflows/desktop-release.yml"
RELEASE_BRANCH = "main"
RELEASE_EVENT = "workflow_dispatch"
# The caller job display name GitHub prefixes onto every called job name.
CALLER_JOB = "Qualify the pinned Client with the protected desktop build"
CALLER_PREFIX = f"{CALLER_JOB} / "
# Display names of the registered jobs in .github/workflows/desktop-build.yml,
# as the release run reports them through the caller workflow.
REQUIRED_JOBS = tuple(CALLER_PREFIX + name for name in (
    "Admit approved Platform evidence for a release",
    "build",
    "Verify the one Linux build payload",
    "windows",
    "macos",
))
CALLED_WORKFLOW = f"{payload.REPOSITORY}/.github/workflows/desktop-build.yml"
GATE_ENVIRONMENT = intake.POLICY_ENVIRONMENT
NATIVE_LABELS = {
    kind: lanes[0] for kind, lanes in native_workflow.LANES.items()
}
NATIVE_RECEIPT_MEMBER = "receipt.json"

CONTROL_POLICY = Path(".github/scripts/desktop_build_policy.py")
CONTROL_QUALIFICATION = Path(".github/scripts/desktop_build_qualification.json")
CONTROL_APPROVALS = Path(
    ".github/release-drafts/platform_eligibility_approvals.json")
CONTROL_CONTRACT = Path(
    ".github/release-drafts/client_release_formats.v1.json")
SOURCE_LOCK = Path("desktop/Cargo.lock")

ADMISSION_ARCHIVE = "admission.zip"
LINUX_ARCHIVE = "linux-payload.zip"
LINUX_RECEIPT_ARCHIVE = "linux-receipt.zip"
NATIVE_ARCHIVE = "native-payload-{kind}.zip"
NATIVE_RECEIPT_ARCHIVE = "native-receipt-{kind}.zip"

MIN_LIFETIME = timedelta(hours=72)
MAX_RUN_BYTES = 1024 * 1024
MAX_JOBS_BYTES = 4 * 1024 * 1024
MAX_ARTIFACT_PAGE_BYTES = 4 * 1024 * 1024
MAX_PENDING_BYTES = 256 * 1024
MAX_CONTROL_BYTES = 8 * 1024 * 1024
MAX_SOURCE_BYTES = 8 * 1024 * 1024
MAX_JOBS = 100
MAX_ARTIFACTS = 500
MAX_ARTIFACT_PAGES = 5
READ_TIMEOUT = 180
READ_TIMEOUT_SECONDS = 20
GIT_TIMEOUT = 30

_TIMESTAMP = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z")
_ID = r"[1-9][0-9]{0,19}"
_PAGE = r"[1-9][0-9]{0,2}"
_ROUTE = re.compile(
    rf"repos/{re.escape(payload.REPOSITORY)}/actions/(?:"
    rf"runs/{_ID}(?:/attempts/1/jobs\?per_page=100"
    rf"|/artifacts\?per_page=100&page={_PAGE}|/pending_deployments)?"
    rf"|artifacts/{_ID}(?:/zip)?)"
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
PENDING_ROUTE = (
    f"repos/{payload.REPOSITORY}/actions/runs/{{run_id}}/pending_deployments"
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


def load_release(
    run_id: int,
    reader: Reader,
    work: Path,
    *,
    control: Path,
    trusted_control_sha: str,
    now: datetime | None = None,
    min_lifetime: timedelta = MIN_LIFETIME,
) -> ReleaseInputs:
    """Return the verified inputs of one waiting protected release run.

    ``trusted_control_sha`` is the producer job's own protected-main SHA; the
    release run must name the same revision. ``control`` is a checkout whose
    object store contains it. ``now`` is the caller's sampled UTC time;
    artifacts must have ``min_lifetime`` left.
    """
    _require_posix()
    intake._require(intake._positive(run_id), "invalid release run ID")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "release work directory must be absolute")
    intake._require(intake._matches(intake.COMMIT, trusted_control_sha),
                    "invalid trusted control SHA")
    now, min_lifetime = _sampled_time(now, min_lifetime)

    run = _document(reader, RUN_ROUTE.format(run_id=run_id), MAX_RUN_BYTES,
                    "release run record")
    state = _validate_run(run, run_id)
    intake._require(state["workflow_sha"] == trusted_control_sha,
                    "release run is not at the trusted control revision")
    _validate_jobs(
        _document(reader, JOBS_ROUTE.format(run_id=run_id), MAX_JOBS_BYTES,
                  "release jobs record"),
        run_id=run_id, workflow_sha=state["workflow_sha"],
    )
    _require_gate(reader, run_id)
    approved = _approved_release(
        control, trusted_control_sha, run_id=run_id,
        workflow_sha=state["workflow_sha"],
    )
    context = {"run_id": run_id, "workflow_sha": state["workflow_sha"]}
    records = _artifact_listing(reader, run_id)
    root = _work_directory(work)

    admission_record = _single_artifact(
        records, intake.ADMISSION_ARTIFACT_NAME, **context,
    )
    admission_path = root / ADMISSION_ARCHIVE
    _download(reader, admission_record, intake.ADMISSION_ARTIFACT_NAME,
              intake.MAX_ADMISSION_ARCHIVE_BYTES, admission_path, context,
              now=now, min_lifetime=min_lifetime)
    binding, binding_sha256, admission = _release_documents(
        admission_path, context, approved,
    )

    linux_payload, linux_facts = _linux_inputs(
        reader, records, root, binding=binding, admission=admission,
        run_id=run_id, workflow_sha=state["workflow_sha"],
        now=now, min_lifetime=min_lifetime,
    )
    native_payloads, native_facts = _native_inputs(
        reader, records, root, binding=binding, run_id=run_id,
        workflow_sha=state["workflow_sha"], now=now, min_lifetime=min_lifetime,
    )
    _recheck_release(reader, run_id, state)
    return ReleaseInputs(
        run_id=run_id,
        run_attempt=1,
        workflow_sha=state["workflow_sha"],
        binding=binding,
        binding_sha256=binding_sha256,
        admission=admission,
        linux_payload=linux_payload,
        linux_facts=linux_facts,
        native_payloads=native_payloads,
        native_facts=native_facts,
    )


def export_candidate(repository: Path, release: ReleaseInputs,
                     destination: Path) -> Path:
    """Materialise the admitted commit's tree into a new, empty directory.

    The commit must exist in ``repository`` (with Git replacement objects
    disabled), its tree and the exported ``desktop/Cargo.lock`` must equal the
    binding, and ``destination`` must be new or empty. Working-tree state such
    as ignored, ``assume-unchanged`` or ``skip-worktree`` files is irrelevant.
    This does not build, qualify or accept the candidate.
    """
    _require_posix()
    intake._require(type(release) is ReleaseInputs, "invalid release inputs")
    intake._require(isinstance(repository, Path) and repository.is_absolute()
                    and repository.is_dir(),
                    "candidate repository is missing")
    binding = release.binding
    revision = binding["sourceRevision"]
    resolved = _git_text(repository, "candidate commit", "rev-parse", "--verify",
                         f"{revision}^{{commit}}").strip()
    intake._require(resolved == revision, "candidate commit is unavailable")
    tree = _git_text(repository, "candidate tree", "rev-parse", "--verify",
                     f"{revision}^{{tree}}").strip()
    intake._require(tree == binding["sourceTree"],
                    "candidate tree differs from the approved source")
    _prepare_destination(destination)
    _archive_tree(repository, revision, destination)
    try:
        raw = intake._read_regular(destination / SOURCE_LOCK, MAX_SOURCE_BYTES,
                                   "exported Desktop lock")
    except FileNotFoundError:
        raise Refused("exported Desktop lock is missing") from None
    intake._require(intake._sha(raw) == binding["lockSha256"],
                    "exported Desktop lock differs from the approved lock")
    return destination


def _require_posix():
    intake._require(os.name == "posix" and sys.platform != "win32",
                    "the release input loader requires a POSIX runner")


def _sampled_time(now, min_lifetime):
    if now is None:
        now = datetime.now(timezone.utc)
    intake._require(type(now) is datetime and now.utcoffset() is not None,
                    "release input time must be an aware datetime")
    intake._require(type(min_lifetime) is timedelta
                    and min_lifetime >= timedelta(0),
                    "invalid minimum artifact lifetime")
    return now.astimezone(timezone.utc), min_lifetime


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
    intake._require(run.get("status") in ("waiting", "in_progress")
                    and run.get("conclusion") is None,
                    "release run is not paused at the approval gate")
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
    _validate_referenced_workflows(run.get("referenced_workflows"),
                                   workflow_sha)
    return {"workflow_sha": workflow_sha, "status": run["status"]}


def _validate_referenced_workflows(value, workflow_sha):
    intake._require(type(value) is list and value, "release called no workflow")
    called = []
    for row in value:
        intake._require(type(row) is dict and type(row.get("path")) is str
                        and type(row.get("sha")) is str
                        and type(row.get("ref")) is str,
                        "invalid referenced workflow record")
        if row["path"].startswith(CALLED_WORKFLOW + "@"):
            called.append(row)
    intake._require(len(called) == 1,
                    "release did not call the desktop build workflow exactly once")
    row = called[0]
    intake._require(row["path"] == f"{CALLED_WORKFLOW}@{workflow_sha}"
                    and row["sha"] == workflow_sha
                    and row["ref"] == f"refs/heads/{RELEASE_BRANCH}",
                    "release called another desktop build revision")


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


def _pending_environments(reader, run_id):
    document = _document(reader, PENDING_ROUTE.format(run_id=run_id),
                         MAX_PENDING_BYTES, "release pending deployments")
    intake._require(type(document) is list, "invalid pending deployments")
    names = []
    for row in document:
        intake._require(type(row) is dict, "invalid pending deployment record")
        environment = row.get("environment")
        intake._require(type(environment) is dict
                        and type(environment.get("name")) is str
                        and bool(environment["name"]),
                        "invalid pending deployment environment")
        names.append(environment["name"])
    return names


def _require_gate(reader, run_id):
    names = _pending_environments(reader, run_id)
    intake._require(names.count(GATE_ENVIRONMENT) == 1,
                    "release run is not waiting for the Linux tarball approval")


def _recheck_release(reader, run_id, state):
    run = _document(reader, RUN_ROUTE.format(run_id=run_id), MAX_RUN_BYTES,
                    "release run record")
    intake._require(type(run) is dict and run.get("id") == run_id
                    and run.get("run_attempt") == 1
                    and run.get("head_sha") == state["workflow_sha"],
                    "release run changed while its inputs were loaded")
    intake._require(run.get("status") == state["status"]
                    and run.get("conclusion") is None,
                    "release run is no longer paused at the approval gate")
    _require_gate(reader, run_id)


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


def _remaining_lifetime(record, name, now, min_lifetime):
    value = record.get("expires_at")
    intake._require(type(value) is str and _TIMESTAMP.fullmatch(value) is not None,
                    f"release artifact {name!r} has no valid expiry")
    try:
        expires = datetime.fromisoformat(value[:-1] + "+00:00")
    except ValueError:
        raise Refused(f"release artifact {name!r} has no valid expiry") from None
    intake._require(expires - now >= min_lifetime,
                    f"release artifact {name!r} expires too soon")


def _download(reader, record, name, limit, destination, context, *, now,
              min_lifetime):
    """Re-read the by-ID record, then download and measure the exact archive."""
    actual, _ = intake._download_artifact(
        reader, record["id"], name, record["digest"], limit, destination,
        same_run=context, expected_size=record["size_in_bytes"],
    )
    _remaining_lifetime(actual, name, now, min_lifetime)
    return destination


_POLICY_CONSTANTS = {
    "SOURCE_REF": str,
    "SOURCE_COMMIT": str,
    "SOURCE_TREE": str,
    "LOCK_SHA256": str,
    "ENGINE_REV": str,
    "QUALIFICATION_RUN": int,
    "QUALIFICATION_ATTEMPT": int,
    "QUALIFICATION_ARTIFACT": int,
    "QUALIFICATION_SHA256": str,
}
_BARE_SHA256 = re.compile(r"[0-9a-f]{64}")


def _approved_release(control, trusted_control_sha, *, run_id, workflow_sha):
    """Return the owner-approved binding read from the trusted control blobs."""
    intake._require(isinstance(control, Path) and control.is_absolute()
                    and control.is_dir(), "control checkout is missing")
    _require_no_replace_refs(control)
    _require_control_commit(control, trusted_control_sha)
    policy = _policy_constants(
        _control_blob(control, trusted_control_sha, CONTROL_POLICY),
    )
    source = {
        "ref": policy["SOURCE_REF"],
        "revision": policy["SOURCE_COMMIT"],
        "tree": policy["SOURCE_TREE"],
        "lockSha256": "sha256:" + policy["LOCK_SHA256"],
    }
    engine = policy["ENGINE_REV"]
    try:
        approved = admission_module.approved_admission_from_bytes(
            _control_blob(control, trusted_control_sha, CONTROL_APPROVALS),
            source_revision=source["revision"],
        )
    except admission_module.AdmissionError as error:
        raise Refused(str(error)) from None
    qualification = _control_blob(
        control, trusted_control_sha, CONTROL_QUALIFICATION,
    )
    contract = _control_blob(control, trusted_control_sha, CONTROL_CONTRACT)
    intake._require(
        _BARE_SHA256.fullmatch(policy["LOCK_SHA256"]) is not None
        and _BARE_SHA256.fullmatch(policy["QUALIFICATION_SHA256"]) is not None
        and policy["QUALIFICATION_ATTEMPT"] == 1,
        "control build policy carries invalid digest or attempt constants")
    intake._require(intake._matches(intake.COMMIT, engine)
                    and approved.platform_pins.record.source_revision == engine,
                    "control policy and approval name different Engine revisions")
    intake._require((approved.source.ref, approved.source.revision,
                     approved.source.tree, approved.source.lock_sha256)
                    == (source["ref"], source["revision"], source["tree"],
                        source["lockSha256"]),
                    "control policy and approval name different Client sources")
    intake._require(
        intake._sha(qualification)
        == "sha256:" + policy["QUALIFICATION_SHA256"],
        "control qualification record differs from its pinned digest")
    intake._require(intake._sha(contract) == approved.contract_sha256,
                    "release contract differs from the approved digest")
    try:
        expected = admission_module.build_release_binding(
            approved, repository_id=payload.REPOSITORY_ID, run_id=run_id,
            run_attempt=1, workflow_sha=workflow_sha,
        )
    except admission_module.AdmissionError as error:
        raise Refused(str(error)) from None
    return {"binding": expected, "approved": approved}


def _policy_constants(raw):
    """Parse only the needed top-level literal constants; never execute code."""
    try:
        tree = ast.parse(raw)
    except (SyntaxError, ValueError):
        raise Refused("control build policy is not valid data") from None
    values = {}
    for node in tree.body:
        for name in _policy_bindings(node):
            if name not in _POLICY_CONSTANTS:
                continue
            intake._require(
                isinstance(node, ast.Assign) and len(node.targets) == 1
                and isinstance(node.targets[0], ast.Name)
                and node.targets[0].id == name and name not in values,
                f"control build policy constant {name} is not one literal "
                "assignment")
            intake._require(isinstance(node.value, ast.Constant),
                            f"control build policy constant {name} is not a "
                            "literal")
            values[name] = node.value.value
    for name, kind in _POLICY_CONSTANTS.items():
        intake._require(name in values and type(values[name]) is kind,
                        f"control build policy constant {name} is missing or "
                        "invalid")
    return values


def _policy_bindings(node):
    if isinstance(node, ast.Assign):
        for target in node.targets:
            nodes = target.elts if isinstance(target, (ast.Tuple, ast.List)) \
                else [target]
            for element in nodes:
                if isinstance(element, ast.Name):
                    yield element.id
    elif isinstance(node, (ast.AnnAssign, ast.AugAssign)):
        if isinstance(node.target, ast.Name):
            yield node.target.id
    elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
        yield node.name
    elif isinstance(node, ast.Import):
        for alias in node.names:
            yield alias.asname or alias.name.split(".", 1)[0]
    elif isinstance(node, ast.ImportFrom):
        for alias in node.names:
            yield alias.asname or alias.name


def _require_no_replace_refs(control):
    refs = _git_text(control, "control replace refs", "for-each-ref",
                     "--format=%(refname)", "refs/replace/")
    intake._require(not refs.strip(), "control repository uses replace objects")


def _require_control_commit(control, trusted_control_sha):
    resolved = _git_text(
        control, "control commit", "rev-parse", "--verify",
        f"{trusted_control_sha}^{{commit}}",
    ).strip()
    intake._require(resolved == trusted_control_sha,
                    "control commit is not the trusted revision")


def _control_blob(control, revision, relative):
    raw = _git_bytes(control, f"control file {relative.as_posix()!r}",
                     "cat-file", "blob", f"{revision}:{relative.as_posix()}")
    intake._require(0 < len(raw) <= MAX_CONTROL_BYTES,
                    f"control file {relative.as_posix()!r} is unavailable")
    return raw


def _git_environment():
    environment = dict(os.environ)
    environment["GIT_NO_REPLACE_OBJECTS"] = "1"
    environment["GIT_TERMINAL_PROMPT"] = "0"
    return environment


def _git_text(path, label, *arguments):
    try:
        result = subprocess.run(
            ["git", "--no-replace-objects", "-C", str(path), *arguments],
            capture_output=True, text=True, timeout=GIT_TIMEOUT,
            env=_git_environment(),
        )
    except (OSError, subprocess.SubprocessError):
        raise Refused(f"{label} is unavailable") from None
    intake._require(result.returncode == 0, f"{label} is unavailable")
    return result.stdout


def _git_bytes(path, label, *arguments):
    try:
        result = subprocess.run(
            ["git", "--no-replace-objects", "-C", str(path), *arguments],
            capture_output=True, timeout=GIT_TIMEOUT,
            env=_git_environment(),
        )
    except (OSError, subprocess.SubprocessError):
        raise Refused(f"{label} is unavailable") from None
    intake._require(result.returncode == 0, f"{label} is unavailable")
    return result.stdout


def _prepare_destination(destination):
    intake._require(isinstance(destination, Path) and destination.is_absolute()
                    and not destination.is_symlink(),
                    "candidate destination must be a new absolute directory")
    try:
        destination.mkdir(mode=0o700)
    except FileExistsError:
        intake._require(destination.is_dir(),
                        "candidate destination is not a directory")
        intake._require(not any(destination.iterdir()),
                        "candidate destination is not empty")
    except OSError:
        raise Refused("candidate destination cannot be created") from None


def _archive_tree(repository, revision, destination):
    try:
        process = subprocess.Popen(
            ["git", "--no-replace-objects", "-C", str(repository),
             "archive", "--format=tar", revision],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            env=_git_environment(),
        )
    except (OSError, subprocess.SubprocessError):
        raise Refused("candidate archive is unavailable") from None
    try:
        _extract_tree(process.stdout, destination)
    finally:
        process.stdout.close()
        try:
            code = process.wait(timeout=GIT_TIMEOUT)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            raise Refused("candidate archive timed out") from None
    intake._require(code == 0, "candidate archive failed")


def _extract_tree(stream, destination):
    seen = set()
    try:
        with tarfile.open(fileobj=stream, mode="r|") as archive:
            for member in archive:
                name = member.name
                parts = name.split("/")
                intake._require(
                    bool(name) and not name.startswith("/")
                    and "\\" not in name and "\x00" not in name
                    and all(part not in ("", ".", "..") for part in parts)
                    and name not in seen,
                    "candidate archive member is unsafe")
                seen.add(name)
                target = destination.joinpath(*parts)
                if member.isdir():
                    target.mkdir(parents=True, exist_ok=True)
                    target.chmod(stat.S_IMODE(member.mode))
                    continue
                intake._require(member.isreg() and not member.issparse(),
                                "candidate archive member is unsafe")
                target.parent.mkdir(parents=True, exist_ok=True)
                source = archive.extractfile(member)
                intake._require(source is not None,
                                "candidate archive member is unreadable")
                with source, target.open("xb") as output:
                    size, _ = producer._measure(
                        source, output, byte_limit=member.size)
                intake._require(size == member.size,
                                "candidate archive member size mismatch")
                target.chmod(stat.S_IMODE(member.mode))
    except (tarfile.TarError, OSError, EOFError, producer.Refused) as error:
        raise Refused("candidate archive is invalid") from error


def _release_documents(path, context, approved):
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
    intake._require(binding == approved["binding"],
                    "release binding differs from the approved release")
    admission = intake._json(raw_admission, "release admission")
    intake._require(type(admission) is dict, "invalid release admission record")
    binding_sha256 = intake._sha(raw_binding)
    try:
        expected = admission_module.admission_record(
            approved["approved"], binding, raw_binding,
            run_id=context["run_id"], run_attempt=1,
            workflow_sha=context["workflow_sha"],
        )
    except admission_module.AdmissionError as error:
        raise Refused(str(error)) from None
    intake._require(admission == expected,
                    "release admission differs from the approved admission")
    return binding, binding_sha256, admission


def _linux_inputs(reader, records, root, *, binding, admission, run_id,
                  workflow_sha, now, min_lifetime):
    """Reconstruct the producer's exact facts and accept them as the verifier would."""
    context = {"run_id": run_id, "workflow_sha": workflow_sha}
    artifact = _single_artifact(records, payload.ARTIFACT_NAME, **context)
    receipt_artifact = _single_artifact(
        records, transport.RECEIPT_ARTIFACT_NAME, **context,
    )
    archive_path = root / LINUX_ARCHIVE
    receipt_path = root / LINUX_RECEIPT_ARCHIVE
    _download(reader, artifact, payload.ARTIFACT_NAME,
              intake.MAX_PAYLOAD_ARCHIVE_BYTES, archive_path, context,
              now=now, min_lifetime=min_lifetime)
    _download(reader, receipt_artifact, transport.RECEIPT_ARTIFACT_NAME,
              transport.MAX_RECEIPT_ZIP_BYTES, receipt_path, context,
              now=now, min_lifetime=min_lifetime)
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


def _native_inputs(reader, records, root, *, binding, run_id, workflow_sha,
                   now, min_lifetime):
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
                  archive_path, context, now=now, min_lifetime=min_lifetime)
        _download(reader, receipt_artifact, receipt_name,
                  transport.MAX_RECEIPT_ZIP_BYTES, receipt_path, context,
                  now=now, min_lifetime=min_lifetime)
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
