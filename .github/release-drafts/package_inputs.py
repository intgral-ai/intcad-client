"""Load and verify the same-run inputs of the protected Client release lanes.

The protected producer runs on Jammy; each same-run lane reads only the
outputs of its own run's upstream jobs, never an approval environment or a
waiting deployment. The shared hash helper uses POSIX open flags, so this
module refuses to run on Windows. Before it may stage any package it proves
that the selected lane's unexpired, exact artifacts are its release inputs:

* the run is the one registered release workflow on ``refs/heads/main`` of this
  repository, first attempt, protected actor, and its head SHA is the workflow
  SHA; it called ``.github/workflows/desktop-build.yml`` at that same SHA;
* the selected lane's protected control jobs succeeded; the run remains
  ``in_progress`` and unchanged when the read finishes;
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

``load_inputs`` admits one lane (``linux``, ``msi`` or ``dmg``) from the
actual upstream job outputs: the shared ``release_admission`` outputs, the lane
payload and receipt outputs and the agent/smoke outputs are accepted only as
exact artifact ID and digest locators, matched against the unique expected
name, run listing, by-ID metadata and downloaded bytes. A receipt is never
selected by name alone. It returns typed per-lane results carrying the shared
admission/binding and the selected verified payload, facts and per-slice
build-info records.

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

``export_candidate`` materialises the admitted commit's tree directly from Git
objects into a new, empty directory (replacement objects and all Git
configuration disabled), so ``.gitattributes`` such as ``export-ignore`` or
``export-subst`` cannot omit or rewrite files. It lists the tree with
``ls-tree -r -z --full-tree``, accepts only regular ``100644``/``100755``
blobs, refuses ``120000`` symlinks and ``160000`` gitlinks, writes each blob
from ``cat-file --batch`` with mode 0644/0755, re-hashes the exported inventory
against the tree, and verifies the exported ``desktop/Cargo.lock`` SHA-256
against the binding. Later steps use only the exported directory.

This module reads only. It downloads into a private directory, does not run a
packager, does not upload, and does not approve anything. The GitHub artifact
metadata does not expose the uploading job or the run attempt; those links stay
caller-trusted exactly as the existing lanes document.
"""

from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
import ast
import hashlib
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import sys
import tempfile
import time
from types import MappingProxyType
from typing import Mapping, Protocol
from urllib.request import ProxyHandler, Request, build_opener

import linux_build_payload as payload
import linux_build_payload_github as transport
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import native_package_readback as native
import native_package_workflow as native_workflow
import release_admission as admission_module
import release_rehearsal as rehearsal
import build_info_record
import desktop_build_policy


# Reuse the tarball consumer's refusal so callers catch one class per release.
Refused = intake.Refused

RELEASE_WORKFLOW_PATH = rehearsal.RELEASE_WORKFLOW_PATH
REHEARSAL_WORKFLOW_PATH = rehearsal.REHEARSAL_WORKFLOW_PATH
RELEASE_BRANCH = "main"
RELEASE_EVENT = "workflow_dispatch"
# The caller job display name GitHub prefixes onto every called job name.
CALLER_JOB = "Qualify the pinned Client with the protected desktop build"
CALLER_PREFIX = f"{CALLER_JOB} / "
# Display names of the registered jobs in .github/workflows/desktop-build.yml,
# as the release run reports them through the caller workflow.
ADMISSION_JOB = CALLER_PREFIX + "Admit approved Platform evidence for a release"
BUILD_JOB = CALLER_PREFIX + "build"
LINUX_VERIFY_JOB = CALLER_PREFIX + "Verify the one Linux build payload"
WINDOWS_JOB = CALLER_PREFIX + "windows"
MACOS_JOB = CALLER_PREFIX + "macos"
# A same-run intake waits only for the selected lane's control jobs, never for
# an unrelated platform build.
LANE_JOBS = {
    "linux": (ADMISSION_JOB, BUILD_JOB, LINUX_VERIFY_JOB),
    "msi": (ADMISSION_JOB, WINDOWS_JOB),
    "dmg": (ADMISSION_JOB, MACOS_JOB),
}
LANES = ("linux", "msi", "dmg")
CALLED_WORKFLOW = f"{payload.REPOSITORY}/.github/workflows/desktop-build.yml"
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
CONTROL_ACCOUNT = Path(".github/release-drafts/production_account_config.json")
SOURCE_LOCK = Path("desktop/Cargo.lock")

ADMISSION_ARCHIVE = "admission.zip"
LINUX_ARCHIVE = "linux-payload.zip"
LINUX_RECEIPT_ARCHIVE = "linux-receipt.zip"
NATIVE_ARCHIVE = "native-payload-{kind}.zip"
NATIVE_RECEIPT_ARCHIVE = "native-receipt-{kind}.zip"

MIN_LIFETIME = timedelta(hours=72)
# GitHub's REST API can briefly report a run as not started after its jobs
# already execute. Retry only those pre-start statuses with no conclusion; a
# terminal, concluded, unknown or malformed response is refused immediately.
RUN_STATUS_RETRY_DELAYS = (1.0, 2.0, 4.0, 8.0)
_PENDING_RUN_STATUSES = frozenset({"queued", "requested", "waiting", "pending"})
MAX_NATIVE_PINS_BYTES = 64 * 1024
MAX_RUN_BYTES = 1024 * 1024
MAX_JOBS_BYTES = 4 * 1024 * 1024
MAX_ARTIFACT_PAGE_BYTES = 4 * 1024 * 1024
MAX_CONTROL_BYTES = 8 * 1024 * 1024
MAX_SOURCE_BYTES = 8 * 1024 * 1024
MAX_LISTING_BYTES = 64 * 1024 * 1024
MAX_EXPORT_ENTRIES = 200_000
MAX_EXPORT_FILE_BYTES = 2 * 1024 * 1024 * 1024
MAX_EXPORT_BYTES = 4 * 1024 * 1024 * 1024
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
    rf"|/artifacts\?per_page=100&page={_PAGE})?"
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

# The actual output names of the protected jobs this intake consumes. Values
# are GitHub workflow outputs, so every value is a string.
ADMISSION_OUTPUT_NAMES = frozenset({
    "approved", "artifact_id", "artifact_digest", "binding_sha256",
    "qualification_sha256", "engine_revision", "source_revision",
    "source_tree", "lock_sha256", "workflow_sha", "run_id", "run_attempt",
    "version", "source_date_epoch",
})
LINUX_OUTPUT_NAMES = frozenset({
    "verified", "artifact_id", "archive_sha256", "archive_bytes",
    "inventory_sha256", "inventory_bytes", "intcad_sha256", "intcad_bytes",
    "intcad_cli_sha256", "intcad_cli_bytes", "engine_revision",
    "source_revision", "source_tree", "lock_sha256", "workflow_sha",
    "run_id", "run_attempt", "binding_sha256", "qualification_sha256",
})
BUILD_OUTPUT_NAMES = frozenset({
    "artifact_id", "archive_sha256", "receipt_artifact_id",
    "receipt_artifact_digest", "run_id", "run_attempt", "cache_handoff",
    "workflow_sha", "engine_revision", "source_revision", "source_tree",
    "lock_sha256", "inventory_sha256", "inventory_bytes", "intcad_sha256",
    "intcad_bytes", "intcad_cli_sha256", "intcad_cli_bytes",
})
NATIVE_OUTPUT_NAMES = frozenset({
    "package_payload_id", "package_payload_sha256", "package_binary_pins",
    "receipt_artifact_id", "receipt_artifact_digest", "cache_handoff",
})
_DECIMAL = re.compile(r"[1-9][0-9]{0,19}")


@dataclass(frozen=True)
class ArtifactPin:
    """The exact, independently checked identity of one same-run artifact."""

    name: str
    artifact_id: int
    digest: str
    size: int


@dataclass(frozen=True)
class SharedInputs:
    """Admission and binding shared by every independently loaded lane.

    ``source_date_epoch`` comes only from the same reusable workflow's
    protected ``release_admission`` job outputs. The shipped GUI build-info
    record proves the UTC date (``YYYY-MM-DD``), not the exact commit second.
    """

    run_id: int
    run_attempt: int
    workflow_sha: str
    created_at: str
    binding: dict[str, object]
    binding_sha256: str
    admission: dict[str, object]
    admission_artifact: ArtifactPin
    version: str
    source_date_epoch: str
    purpose: str = "release"


@dataclass(frozen=True)
class LinuxInputs:
    """The verified same-run Linux desktop payload and its build-info facts."""

    shared: SharedInputs
    payload: Path
    payload_artifact: ArtifactPin
    facts: dict[str, object]
    build_info: tuple[dict[str, object], ...]
    receipt: ArtifactPin
    reuse: dict[str, object] | None = None


@dataclass(frozen=True)
class NativeInputs:
    """The verified same-run MSI or DMG payload and its build-info facts."""

    shared: SharedInputs
    kind: str
    payload: Path
    payload_artifact: ArtifactPin
    facts: dict[str, dict[str, object]]
    build_info: tuple[dict[str, object], ...]
    receipt: ArtifactPin
    reuse: dict[str, object] | None = None


class Reader(Protocol):
    """The bounded GitHub read abstraction the release lanes already use."""

    def fetch(self, path: str, limit: int) -> bytes:
        """Return the bounded response bytes for one fixed API route."""

    def download(self, path: str, limit: int, sink) -> None:
        """Stream one fixed API route into ``sink``, stopping at ``limit``."""


class GitHubReader:
    """Bounded urllib reader for the fixed release API and artifact routes.

    Run-scoped routes (run metadata, first-attempt jobs and artifact listings)
    are default closed: only the exact configured ``run_id`` and optional exact
    ``reuse_run_id`` are admitted.  Artifact metadata and ZIP downloads use the
    fixed by-ID routes.  Redirects use the existing Client artifact handler,
    which follows only the GitHub signed-download hosts and never forwards the
    bearer token.
    """

    def __init__(self, token, *, run_id=None, reuse_run_id=None):
        intake._require(type(token) is str and re.fullmatch(r"[!-~]+", token),
                         "missing release read token")
        allowed = set()
        for label, value in (("run", run_id), ("reuse run", reuse_run_id)):
            if value is not None:
                intake._require(type(value) is int and 0 < value < 10**20,
                                f"invalid release {label} ID")
                allowed.add(value)
        self.token = token
        self.allowed_run_ids = frozenset(allowed)
        self.opener = build_opener(
            ProxyHandler({}), native_workflow.ClientArtifactRedirect(),
        )

    def _read(self, path, limit, sink):
        intake._require(type(limit) is int and 0 < limit,
                        "invalid release read limit")
        intake._require(type(path) is str and _ROUTE.fullmatch(path) is not None,
                        "invalid release read route")
        run_route = re.fullmatch(
            rf"repos/{re.escape(payload.REPOSITORY)}/actions/runs/"
            rf"({_ID})(?:/.*)?", path,
        )
        if run_route is not None:
            intake._require(int(run_route.group(1)) in self.allowed_run_ids,
                            "release read route names another run")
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


def _private_work_directory(work):
    """Create a new private work directory or reuse an existing empty one."""
    try:
        work.mkdir(mode=0o700)
    except FileExistsError:
        intake._require(work.is_dir() and not work.is_symlink(),
                        "release work directory is invalid")
        intake._require(not any(work.iterdir()),
                        "release work directory is not empty")
        os.chmod(work, 0o700)
    except OSError:
        raise Refused("release work directory cannot be created") from None
    return work


def _load_current_shared(reader, run_id, root, *, control, trusted_control_sha,
                         admission_locator, job_names, now, min_lifetime,
                         purpose="release"):
    """Validate the current run and load its fresh admission and binding."""
    state = _load_current_run(reader, run_id, purpose=purpose)
    intake._require(state["workflow_sha"] == trusted_control_sha,
                    "release run is not at the trusted control revision")
    _validate_selected_jobs(
        _document(reader, JOBS_ROUTE.format(run_id=run_id), MAX_JOBS_BYTES,
                  "release jobs record"),
        job_names, run_id=run_id, workflow_sha=state["workflow_sha"],
    )
    approved = _approved_release(
        control, trusted_control_sha, run_id=run_id,
        workflow_sha=state["workflow_sha"], purpose=purpose,
    )
    expected_build_info = _build_info_expected(
        control, trusted_control_sha, binding=approved["binding"],
        source_date_epoch=admission_locator["source_date_epoch"],
    )
    context = {"run_id": run_id, "workflow_sha": state["workflow_sha"],
               "purpose": purpose}
    records = _artifact_listing(reader, run_id)
    admission_record = _located_artifact(
        records, intake.ADMISSION_ARTIFACT_NAME,
        artifact_id=admission_locator["artifact_id"],
        digest=admission_locator["artifact_digest"], **context,
    )
    admission_path = root / ADMISSION_ARCHIVE
    _, admission_actual = _download_checked(
        reader, admission_record, intake.ADMISSION_ARTIFACT_NAME,
        intake.MAX_ADMISSION_ARCHIVE_BYTES, admission_path, context,
        now=now, min_lifetime=min_lifetime,
    )
    binding, binding_sha256, admission = _release_documents(
        admission_path, context, approved,
    )
    _validate_admission_locators(
        admission_locator, binding=binding,
        binding_sha256=binding_sha256, admission=admission,
    )
    shared = SharedInputs(
        run_id=run_id,
        run_attempt=1,
        workflow_sha=state["workflow_sha"],
        created_at=state["created_at"],
        binding=binding,
        binding_sha256=binding_sha256,
        admission=admission,
        admission_artifact=_artifact_pin(admission_actual),
        version=admission_locator["version"],
        source_date_epoch=admission_locator["source_date_epoch"],
        purpose=purpose,
    )
    return {
        "shared": shared, "binding": binding, "admission": admission,
        "admission_record": admission_record, "records": records,
        "expected_build_info": expected_build_info, "state": state,
    }


def load_shared_inputs(
    run_id: int,
    reader: Reader,
    work: Path,
    *,
    control: Path,
    trusted_control_sha: str,
    locators: Mapping,
    now: datetime | None = None,
    min_lifetime: timedelta = MIN_LIFETIME,
    require_lane_jobs: bool = False,
    lane: str | None = None,
    purpose: str = "release",
) -> SharedInputs:
    """Load only the current run's verified admission and binding.

    This is the control-side preparation used by the reuse job before it
    resolves and verifies a prior run's record.  With
    ``require_lane_jobs=False`` only the protected admission job must have
    succeeded (builders are skipped in a reuse run).
    """
    _require_posix()
    intake._require(intake._positive(run_id), "invalid release run ID")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "release work directory must be absolute")
    intake._require(intake._matches(intake.COMMIT, trusted_control_sha),
                    "invalid trusted control SHA")
    _require_posix()
    admission_value = locators
    if isinstance(locators, Mapping) and "admission" in locators:
        admission_value = locators["admission"]
    admission_locator = _parse_admission_locators(
        admission_value, run_id=run_id, trusted_control_sha=trusted_control_sha,
    )
    now, min_lifetime = _sampled_time(now, min_lifetime)
    if require_lane_jobs:
        intake._require(lane in LANES, "invalid release input lane")
        jobs = LANE_JOBS[lane]
    else:
        jobs = (ADMISSION_JOB,)
    root = _private_work_directory(work)
    loaded = _load_current_shared(
        reader, run_id, root, control=control,
        trusted_control_sha=trusted_control_sha,
        admission_locator=admission_locator, job_names=jobs,
        now=now, min_lifetime=min_lifetime, purpose=purpose,
    )
    return loaded["shared"]


def load_inputs(
    run_id: int,
    reader: Reader,
    work: Path,
    *,
    control: Path,
    trusted_control_sha: str,
    lane: str,
    locators: Mapping[str, Mapping[str, str]],
    now: datetime | None = None,
    min_lifetime: timedelta = MIN_LIFETIME,
    reuse: Mapping | None = None,
    candidate: Path | None = None,
    purpose: str = "release",
) -> LinuxInputs | NativeInputs:
    """Load one lane's verified desktop inputs from a protected in-progress run.

    Without ``reuse`` the lane's own build/payload/receipt jobs and artifacts
    are required in this run, exactly as before.  With ``reuse`` (the verified
    record provenance document) the earlier run's payload and receipt are
    accepted only through that run's verified ``intcad-payload-record``: the
    prior run identity and successful ``payload_record`` job are checked, the
    record is downloaded by exact ID/digest and re-measured, and its reusable
    identity must equal this new admission, ``release_env()`` and toolchain.
    The new run still validates its own first-attempt admission, new binding,
    control revision and build-info expectation; agents and inputs stay fresh.
    """
    _require_posix()
    intake._require(intake._positive(run_id), "invalid release run ID")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "release work directory must be absolute")
    intake._require(intake._matches(intake.COMMIT, trusted_control_sha),
                    "invalid trusted control SHA")
    parsed = _parse_locators(
        locators, lane=lane, run_id=run_id,
        trusted_control_sha=trusted_control_sha,
    )
    now, min_lifetime = _sampled_time(now, min_lifetime)
    root = _work_directory(work)
    if reuse is None:
        loaded = _load_current_shared(
            reader, run_id, root, control=control,
            trusted_control_sha=trusted_control_sha,
            admission_locator=parsed["admission"],
            job_names=LANE_JOBS[lane], now=now,
            min_lifetime=min_lifetime, purpose=purpose,
        )
        shared = loaded["shared"]
        if lane == "linux":
            result = _linux_same_run_inputs(
                reader, loaded["records"], root, shared=shared,
                admission_record=loaded["admission_record"],
                binding=loaded["binding"], admission=loaded["admission"],
                locators=parsed["linux"],
                build_locators=parsed["build"],
                expected_build_info=loaded["expected_build_info"],
                now=now, min_lifetime=min_lifetime,
            )
        else:
            result = _native_same_run_inputs(
                reader, loaded["records"], root, shared=shared,
                admission_record=loaded["admission_record"],
                binding=loaded["binding"], lane=lane,
                locators=parsed[lane],
                expected_build_info=loaded["expected_build_info"],
                now=now, min_lifetime=min_lifetime,
            )
        _recheck_inputs_run(reader, run_id, loaded["state"], purpose=purpose)
        return result

    intake._require(isinstance(candidate, Path) and candidate.is_absolute()
                    and candidate.is_dir() and not candidate.is_symlink(),
                    "reuse candidate repository is missing")
    import payload_reuse
    if type(reuse) is dict and "originalPins" in reuse:
        payload_reuse.validate_reuse_document(reuse)
    else:
        payload_reuse.validate_reuse_locator(reuse)
    intake._require(reuse["sourceRunId"] != run_id,
                    "reuse source run must be an earlier run")
    intake._require(purpose == "release", "rehearsal runs do not reuse payload records")
    loaded = _load_current_shared(
        reader, run_id, root, control=control,
        trusted_control_sha=trusted_control_sha,
        admission_locator=parsed["admission"],
        job_names=(ADMISSION_JOB,), now=now, min_lifetime=min_lifetime,
        purpose=purpose,
    )
    shared = loaded["shared"]
    verified = payload_reuse.verify_reuse(
        reader, reuse, current_run_id=run_id, shared=shared,
        control=control, trusted_control_sha=trusted_control_sha,
        candidate=candidate, work=root, now=now,
        min_lifetime=min_lifetime,
    )
    record = verified["record"]
    if lane == "linux":
        result = _linux_reuse_inputs(
            reader, root, shared=shared, binding=loaded["binding"],
            admission=loaded["admission"], record=record,
            reuse=verified["reuse"], locators=parsed["linux"],
            build_locators=parsed["build"],
            expected_build_info=loaded["expected_build_info"],
            prior_run_id=reuse["sourceRunId"],
            prior_workflow_sha=reuse["workflowSha"],
            now=now, min_lifetime=min_lifetime,
        )
    else:
        result = _native_reuse_inputs(
            reader, root, shared=shared, binding=loaded["binding"],
            admission=loaded["admission"], record=record, lane=lane,
            reuse=verified["reuse"], locators=parsed[lane],
            expected_build_info=loaded["expected_build_info"],
            prior_run_id=reuse["sourceRunId"],
            prior_workflow_sha=reuse["workflowSha"],
            now=now, min_lifetime=min_lifetime,
        )
    _recheck_inputs_run(reader, run_id, loaded["state"])
    return result

def _candidate_binding(release):
    """Return the admitted binding of a verified same-run context or lane."""
    if type(release) is SharedInputs:
        binding = release.binding
    elif type(release) in (LinuxInputs, NativeInputs):
        shared = release.shared
        intake._require(type(shared) is SharedInputs, "invalid release inputs")
        binding = shared.binding
    else:
        raise Refused("invalid release inputs")
    intake._require(type(binding) is dict, "invalid release inputs")
    return binding


def export_candidate(repository: Path,
                      release: SharedInputs | LinuxInputs | NativeInputs,
                      destination: Path) -> Path:
    """Materialise the admitted commit's tree into a new, empty directory.

    Objects, not the working tree or ``git archive``, are the source: the
    admitted commit and its tree must exist with replacement objects disabled,
    and only regular blobs are written (symlinks, gitlinks, devices and unsafe
    paths are refused) with modes 0644/0755. The exported inventory is re-hashed
    against the tree listing and ``desktop/Cargo.lock`` must equal the binding.
    ``release`` is a same-run verified ``SharedInputs``, ``LinuxInputs`` or
    ``NativeInputs``; the admitted binding checks are the same. This does not
    build, qualify or accept the candidate.
    """
    _require_posix()
    binding = _candidate_binding(release)
    intake._require(isinstance(repository, Path) and repository.is_absolute()
                    and repository.is_dir(),
                    "candidate repository is missing")
    revision = binding.get("sourceRevision")
    intake._require(intake._matches(intake.COMMIT, revision),
                    "invalid admitted source revision")
    with tempfile.TemporaryDirectory(prefix="intcad-export-git-") as home:
        resolved = _git_text(
            repository, "candidate commit", home, "rev-parse", "--verify",
            f"{revision}^{{commit}}",
        ).strip()
        intake._require(resolved == revision, "candidate commit is unavailable")
        tree = _git_text(
            repository, "candidate tree", home, "rev-parse", "--verify",
            f"{revision}^{{tree}}",
        ).strip()
        intake._require(tree == binding["sourceTree"],
                        "candidate tree differs from the approved source")
        _prepare_destination(destination)
        listing = _tree_listing(repository, revision, home)
        _write_blobs(repository, home, listing, destination)
        _verify_export(destination, listing)
    try:
        raw = intake._read_regular(destination / SOURCE_LOCK, MAX_SOURCE_BYTES,
                                   "exported Desktop lock")
    except FileNotFoundError:
        raise Refused("exported Desktop lock is missing") from None
    intake._require(intake._sha(raw) == binding["lockSha256"],
                    "exported Desktop lock differs from the approved lock")
    return destination


@dataclass(frozen=True)
class CandidateTree:
    """An exported candidate tree that hashed to the admitted Git tree."""

    root: Path
    tree: str
    blobs: Mapping[str, tuple[str, str]]


def read_candidate(source: Path,
                   release: SharedInputs | LinuxInputs | NativeInputs
                   ) -> CandidateTree:
    """Re-hash an exported tree and require the admitted Git tree identity.

    Every file below ``source`` is read and hashed as a Git blob, the Git tree
    objects are rebuilt from those blobs and the file modes, and the root tree
    id must equal the binding's ``sourceTree``. So the directory is exactly
    the admitted tree at the moment it is read: no file changed, added or
    removed, no mode changed. Links, multiply linked files, modes other than
    0644 and 0755 and empty directories, none of which an export holds, are
    refused. ``blobs`` maps every path to its Git mode and blob id;
    ``read_candidate_file`` uses it to verify a file again when it is read.
    ``release`` is a same-run verified ``SharedInputs``, ``LinuxInputs`` or
    ``NativeInputs``; the admitted tree check is unchanged.
    """
    _require_posix()
    binding = _candidate_binding(release)
    intake._require(isinstance(source, Path) and source.is_absolute(),
                    "candidate source tree must be absolute")
    admitted = binding.get("sourceTree")
    intake._require(intake._matches(intake.COMMIT, admitted),
                    "invalid admitted source tree")
    blobs = {}
    try:
        info = source.lstat()
    except OSError:
        raise Refused("candidate source tree is missing") from None
    intake._require(stat.S_ISDIR(info.st_mode),
                    "candidate source tree is missing")
    tree = _hash_directory(source, PurePosixPath(""), blobs)
    intake._require(tree is not None and tree == admitted,
                    "candidate source tree differs from the admitted tree")
    return CandidateTree(root=source, tree=tree, blobs=MappingProxyType(blobs))


def read_candidate_file(candidate: CandidateTree, relative: str,
                        limit: int) -> bytes:
    """Return one file of a read candidate tree, verified again as it is read.

    The bytes returned are the bytes hashed: they and the file's mode must
    still be the blob and mode the admitted tree lists for ``relative``, and
    the file must lie in the tree itself, not behind a link.
    """
    intake._require(type(candidate) is CandidateTree, "invalid candidate tree")
    entry = candidate.blobs.get(relative) if type(relative) is str else None
    intake._require(entry is not None,
                    f"candidate file {relative} is not in the admitted tree")
    mode, oid = entry
    path = candidate.root.joinpath(*relative.split("/"))
    label = f"candidate file {relative}"
    intake._require(
        os.path.realpath(path)
        == os.path.join(os.path.realpath(candidate.root), *relative.split("/")),
        f"{label} is outside the candidate tree")
    try:
        with producer._regular(path) as stream:
            info = os.fstat(stream.fileno())
            intake._require(info.st_size <= limit,
                            f"{label} exceeds its size limit")
            raw = stream.read(limit + 1)
    except (OSError, producer.Refused):
        raise Refused(f"{label} differs from the admitted tree") from None
    digest = hashlib.sha1(b"blob %d\0" % len(raw) + raw).hexdigest()
    intake._require(
        len(raw) == info.st_size and info.st_nlink == 1 and digest == oid
        and stat.S_IMODE(info.st_mode) == (0o755 if mode == "100755" else 0o644),
        f"{label} differs from the admitted tree")
    return raw


def _hash_directory(directory, relative, blobs):
    """Return the Git tree id of one directory, recording its blobs."""
    entries = []
    try:
        names = sorted(os.listdir(directory))
        intake._require(len(blobs) + len(names) <= MAX_EXPORT_ENTRIES,
                        "candidate source tree has too many entries")
        for name in names:
            path, inner = directory / name, relative / name
            info = path.lstat()
            if stat.S_ISDIR(info.st_mode):
                oid = _hash_directory(path, inner, blobs)
                intake._require(oid is not None,
                                f"candidate source tree has an empty directory: {inner}")
                entries.append((os.fsencode(name) + b"/", b"40000", oid))
                continue
            intake._require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                            f"candidate source entry is not a regular file: {inner}")
            mode = {0o644: "100644", 0o755: "100755"}.get(stat.S_IMODE(info.st_mode))
            intake._require(mode is not None,
                            f"candidate source file has an unexpected mode: {inner}")
            intake._require(info.st_size <= MAX_EXPORT_FILE_BYTES,
                            "candidate source file is out of bounds")
            with producer._regular(path) as stream:
                oid = _blob_digest(stream, info.st_size, 40)
            blobs[inner.as_posix()] = (mode, oid)
            entries.append((os.fsencode(name), mode.encode("ascii"), oid))
    except (OSError, producer.Refused):
        raise Refused("candidate source tree cannot be read") from None
    if not entries:
        return None
    # Git orders tree entries by name, a directory as if its name ended in "/".
    body = b"".join(
        mode + b" " + key.rstrip(b"/") + b"\0" + bytes.fromhex(oid)
        for key, mode, oid in sorted(entries))
    return hashlib.sha1(b"tree %d\0" % len(body) + body).hexdigest()


def _require_posix():
    intake._require(os.name == "posix" and sys.platform != "win32",
                    "the release input loader requires a POSIX runner")


def lifetime_for_purpose(purpose):
    """The artifact lifetime threshold for a release or rehearsal binding."""
    try:
        return rehearsal.min_lifetime(purpose)
    except ValueError as error:
        raise Refused(str(error)) from None


def _sampled_time_for_purpose(now, purpose):
    try:
        minimum = lifetime_for_purpose(purpose)
    except Refused:
        raise
    except Exception:
        raise Refused("invalid minimum artifact lifetime") from None
    return _sampled_time(now, minimum)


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


def _validate_same_run(run, run_id, purpose="release"):
    state = _validate_run_identity(run, run_id, purpose=purpose)
    intake._require(state["status"] == "in_progress"
                    and run.get("conclusion") is None,
                    "release run is not in progress")
    return state


def _load_current_run(reader, run_id, *, purpose="release"):
    """Read the current run, retrying a transient pre-start status snapshot.

    A job executing inside the run proves the run is in progress, so a read
    that briefly reports ``queued``/``waiting``/``pending``/``requested`` with
    no conclusion is a lagged API read and is read again. Identity changes,
    terminal or concluded statuses, unknown statuses and malformed responses
    are refused immediately. Only ``in_progress`` with no conclusion is
    accepted.
    """
    path = RUN_ROUTE.format(run_id=run_id)
    delays = RUN_STATUS_RETRY_DELAYS
    for attempt in range(len(delays) + 1):
        run = _document(reader, path, MAX_RUN_BYTES, "release run record")
        state = _validate_run_identity(run, run_id, purpose=purpose)
        if state["status"] == "in_progress" and run.get("conclusion") is None:
            return state
        if (attempt < len(delays)
                and state["status"] in _PENDING_RUN_STATUSES
                and run.get("conclusion") is None):
            time.sleep(delays[attempt])
            continue
        break
    intake._require(False, "release run is not in progress")


def _validate_run_identity(run, run_id, purpose="release"):
    try:
        rehearsal.validate_purpose(purpose)
    except ValueError as error:
        raise Refused(str(error)) from None
    expected_path = (REHEARSAL_WORKFLOW_PATH if purpose == "rehearsal"
                     else RELEASE_WORKFLOW_PATH)
    intake._require(type(run) is dict, "invalid release run record")
    intake._require(type(run_id) is int
                    and type(run.get("id")) is int
                    and run["id"] == run_id,
                    "release run identity mismatch")
    intake._require(run.get("path") == expected_path,
                    "run is not the protected release workflow")
    intake._require(run.get("event") == RELEASE_EVENT,
                    "run is not a workflow_dispatch")
    intake._require(run.get("head_branch") == RELEASE_BRANCH,
                    "release run is not on protected main")
    intake._require(type(run.get("run_attempt")) is int
                    and run.get("run_attempt") == 1,
                    "release run is not the first attempt")
    repository = run.get("repository")
    intake._require(type(repository) is dict
                    and type(repository.get("id")) is int
                    and repository["id"] == payload.REPOSITORY_ID,
                    "wrong release repository")
    head_repository = run.get("head_repository")
    intake._require(type(head_repository) is dict
                    and type(head_repository.get("id")) is int
                    and head_repository["id"] == payload.REPOSITORY_ID,
                    "wrong release head repository")
    actor = run.get("actor")
    intake._require(type(actor) is dict
                    and type(actor.get("id")) is int
                    and actor["id"] == payload.ACTOR_ID,
                    "wrong release actor")
    workflow_sha = run.get("head_sha")
    intake._require(intake._matches(intake.COMMIT, workflow_sha),
                    "invalid release workflow SHA")
    _validate_referenced_workflows(run.get("referenced_workflows"),
                                   workflow_sha)
    # GitHub's creation time of the run: the release date packages record, so
    # no producer clock reaches a package.
    created_at = run.get("created_at")
    intake._require(type(created_at) is str
                    and _TIMESTAMP.fullmatch(created_at) is not None,
                    "invalid release run creation time")
    return {"workflow_sha": workflow_sha, "status": run.get("status"),
            "created_at": created_at}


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


def _job_rows(document):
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
    return rows, counts


def _require_job(rows, counts, name, *, run_id, workflow_sha):
    intake._require(counts.get(name) == 1,
                    f"release job {name!r} is missing or duplicated")
    row = next(row for row in rows if row["name"] == name)
    intake._require(row.get("status") == "completed"
                    and row.get("conclusion") == "success",
                    f"release job {name!r} did not succeed")
    intake._require(type(run_id) is int
                    and type(row.get("run_id")) is int
                    and row["run_id"] == run_id
                    and ("run_attempt" not in row
                         or (type(row["run_attempt"]) is int
                             and row["run_attempt"] == 1)),
                    f"release job {name!r} is not from this run attempt")
    intake._require(row.get("head_sha") == workflow_sha,
                    f"release job {name!r} is not at the release workflow SHA")


def _validate_selected_jobs(document, names, *, run_id, workflow_sha):
    rows, counts = _job_rows(document)
    for name in names:
        _require_job(rows, counts, name, run_id=run_id,
                     workflow_sha=workflow_sha)


def _recheck_inputs_run(reader, run_id, state, purpose="release"):
    current = _load_current_run(reader, run_id, purpose=purpose)
    intake._require(current == state,
                    "release run changed while its inputs were loaded")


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


def _single_artifact(records, name, *, run_id, workflow_sha, purpose="release"):
    try:
        actual = rehearsal.artifact_name(name, purpose)
    except ValueError as error:
        raise Refused(str(error)) from None
    found = [row for row in records if row.get("name") == actual]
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
                    and type(run.get("id")) is int
                    and run["id"] == run_id
                    and type(run.get("repository_id")) is int
                    and run["repository_id"] == payload.REPOSITORY_ID
                    and type(run.get("head_repository_id")) is int
                    and run["head_repository_id"] == payload.REPOSITORY_ID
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


def _download_checked(reader, record, name, limit, destination, context, *,
                      now, min_lifetime):
    """Validate the listing record, re-read the by-ID record, then download."""
    _remaining_lifetime(record, name, now, min_lifetime)
    actual, _ = intake._download_artifact(
        reader, record["id"], name, record["digest"], limit, destination,
        same_run=context, expected_size=record["size_in_bytes"],
    )
    _remaining_lifetime(actual, name, now, min_lifetime)
    return destination, actual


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


def _approved_release(control, trusted_control_sha, *, run_id, workflow_sha,
                      purpose="release"):
    """Return the owner-approved binding read from the trusted control blobs."""
    intake._require(isinstance(control, Path) and control.is_absolute()
                    and control.is_dir(), "control checkout is missing")
    with tempfile.TemporaryDirectory(prefix="intcad-control-git-") as home:
        _require_no_replace_refs(control, home)
        _require_control_commit(control, trusted_control_sha, home)
        policy = _policy_constants(
            _control_blob(control, trusted_control_sha, CONTROL_POLICY, home),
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
                _control_blob(
                    control, trusted_control_sha, CONTROL_APPROVALS, home,
                ),
                source_revision=source["revision"],
            )
        except admission_module.AdmissionError as error:
            raise Refused(str(error)) from None
        qualification = _control_blob(
            control, trusted_control_sha, CONTROL_QUALIFICATION, home,
        )
        contract = _control_blob(
            control, trusted_control_sha, CONTROL_CONTRACT, home,
        )
    intake._require(
        _BARE_SHA256.fullmatch(policy["LOCK_SHA256"]) is not None
        and _BARE_SHA256.fullmatch(policy["QUALIFICATION_SHA256"]) is not None,
        "control build policy carries invalid digest constants")
    attempt = policy["QUALIFICATION_ATTEMPT"]
    intake._require(type(attempt) is int and attempt > 0,
                    "control build policy qualification attempt must be a positive integer")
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
    record = intake._json(qualification, "control qualification record")
    intake._require(
        type(record) is dict
        and type(record.get("runAttempt")) is int
        and record["runAttempt"] == attempt,
        "control qualification record attempt differs from the pinned attempt")
    intake._require(intake._sha(contract) == approved.contract_sha256,
                    "release contract differs from the approved digest")
    try:
        expected = admission_module.build_release_binding(
            approved, repository_id=payload.REPOSITORY_ID, run_id=run_id,
            run_attempt=1, workflow_sha=workflow_sha, purpose=purpose,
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


def _require_no_replace_refs(control, home):
    refs = _git_text(control, "control replace refs", home, "for-each-ref",
                     "--format=%(refname)", "refs/replace/")
    intake._require(not refs.strip(), "control repository uses replace objects")


def _require_control_commit(control, trusted_control_sha, home):
    resolved = _git_text(
        control, "control commit", home, "rev-parse", "--verify",
        f"{trusted_control_sha}^{{commit}}",
    ).strip()
    intake._require(resolved == trusted_control_sha,
                    "control commit is not the trusted revision")


def _control_blob(control, revision, relative, home):
    raw = _git_bytes(control, f"control file {relative.as_posix()!r}", home,
                     "cat-file", "blob", f"{revision}:{relative.as_posix()}")
    intake._require(0 < len(raw) <= MAX_CONTROL_BYTES,
                    f"control file {relative.as_posix()!r} is unavailable")
    return raw


def _git_environment(home):
    environment = dict(os.environ)
    environment.update({
        "GIT_NO_REPLACE_OBJECTS": "1",
        "GIT_TERMINAL_PROMPT": "0",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": os.devnull,
        "GIT_ATTR_NOSYSTEM": "1",
        "HOME": str(home),
        "XDG_CONFIG_HOME": str(home),
    })
    return environment


def _git_command(path, home, *arguments):
    return ["git", "--no-replace-objects", "-C", str(path), *arguments]


def _git_text(path, label, home, *arguments):
    try:
        result = subprocess.run(
            _git_command(path, home, *arguments), capture_output=True,
            text=True, timeout=GIT_TIMEOUT, env=_git_environment(home),
        )
    except (OSError, subprocess.SubprocessError):
        raise Refused(f"{label} is unavailable") from None
    intake._require(result.returncode == 0, f"{label} is unavailable")
    return result.stdout


def _git_bytes(path, label, home, *arguments):
    try:
        result = subprocess.run(
            _git_command(path, home, *arguments), capture_output=True,
            timeout=GIT_TIMEOUT, env=_git_environment(home),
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


def _tree_listing(repository, revision, home):
    """Return the ordered (path, mode, blob id) listing of the commit's tree."""
    raw = _git_bytes(repository, "candidate tree listing", home, "ls-tree",
                     "-r", "-z", "--full-tree", revision)
    intake._require(0 < len(raw) <= MAX_LISTING_BYTES,
                    "candidate tree listing is out of bounds")
    listing, seen = [], set()
    for record in raw.split(b"\0"):
        if not record:
            continue
        intake._require(b"\t" in record, "candidate tree entry is malformed")
        meta, raw_path = record.split(b"\t", 1)
        fields = meta.split(b" ")
        intake._require(len(fields) == 3, "candidate tree entry is malformed")
        mode, kind, oid = (fields[0].decode(), fields[1], fields[2].decode())
        try:
            path = raw_path.decode("utf-8")
        except UnicodeDecodeError:
            raise Refused("candidate tree path is not UTF-8") from None
        parts = path.split("/")
        intake._require(
            bool(path) and not path.startswith("/") and "\\" not in path
            and "\x00" not in path
            and all(part not in ("", ".", "..") for part in parts)
            and path not in seen,
            "candidate tree path is unsafe")
        intake._require(mode not in ("120000", "160000"),
                        "candidate tree refuses a symlink or gitlink")
        intake._require(mode in ("100644", "100755") and kind == b"blob",
                        "candidate tree entry is not a regular blob")
        intake._require(
            (len(oid) == 40 and re.fullmatch(r"[0-9a-f]{40}", oid) is not None)
            or (len(oid) == 64 and re.fullmatch(r"[0-9a-f]{64}", oid) is not None),
            "candidate tree object id is invalid")
        seen.add(path)
        listing.append((path, mode, oid))
    intake._require(len(listing) <= MAX_EXPORT_ENTRIES,
                    "candidate tree has too many entries")
    return listing


def _write_blobs(repository, home, listing, destination):
    """Write every listed blob from ``cat-file --batch`` into the destination."""
    try:
        process = subprocess.Popen(
            _git_command(repository, home, "cat-file", "--batch"),
            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, env=_git_environment(home),
        )
    except (OSError, subprocess.SubprocessError):
        raise Refused("candidate blob reader is unavailable") from None
    written = 0
    try:
        for path, mode, oid in listing:
            process.stdin.write(oid.encode("ascii") + b"\n")
            process.stdin.flush()
            header = process.stdout.readline()
            fields = header.rstrip(b"\n").split(b" ")
            intake._require(len(fields) == 3
                            and fields[0].decode("ascii") == oid
                            and fields[1] == b"blob"
                            and fields[2].isdigit(),
                            "candidate blob header is invalid")
            size = int(fields[2])
            intake._require(0 <= size <= MAX_EXPORT_FILE_BYTES,
                            "candidate blob is out of bounds")
            target = destination.joinpath(*path.split("/"))
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("xb") as output:
                remaining = size
                while remaining:
                    block = process.stdout.read(min(1024 * 1024, remaining))
                    intake._require(bool(block), "candidate blob is truncated")
                    output.write(block)
                    remaining -= len(block)
            intake._require(process.stdout.read(1) == b"\n",
                            "candidate blob framing is invalid")
            target.chmod(0o755 if mode == "100755" else 0o644)
            written += size
            intake._require(written <= MAX_EXPORT_BYTES,
                            "candidate export exceeds its byte limit")
    except (OSError, subprocess.SubprocessError) as error:
        raise Refused("candidate blob reader failed") from error
    finally:
        process.stdin.close()
        process.stdout.close()
        try:
            code = process.wait(timeout=GIT_TIMEOUT)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            raise Refused("candidate blob reader timed out") from None
    intake._require(code == 0, "candidate blob reader failed")


def _verify_export(destination, listing):
    """Re-hash the exported inventory and require it to equal the tree listing."""
    expected = {path: (mode, oid) for path, mode, oid in listing}
    intake._require(len(expected) == len(listing),
                    "candidate tree has duplicate paths")
    observed, directories = set(), set()
    try:
        for root, dirs, files in os.walk(destination,
                                         onerror=producer._walk_error):
            current = Path(root)
            for name in dirs:
                path = current / name
                intake._require(stat.S_ISDIR(path.lstat().st_mode),
                                "exported member is not a directory")
                directories.add(path.relative_to(destination).as_posix())
            for name in files:
                path = current / name
                key = path.relative_to(destination).as_posix()
                intake._require(key in expected,
                                "exported inventory has an unexpected file")
                mode, oid = expected[key]
                info = path.lstat()
                intake._require(
                    stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                    "exported member is not a regular file")
                intake._require(
                    stat.S_IMODE(info.st_mode)
                    == (0o755 if mode == "100755" else 0o644),
                    "exported member mode differs from the tree")
                with path.open("rb") as stream:
                    intake._require(
                        _blob_digest(stream, info.st_size, len(oid)) == oid,
                        "exported member content differs from the tree")
                observed.add(key)
    except OSError as error:
        raise Refused("exported inventory cannot be read") from error
    intake._require(observed == set(expected),
                    "exported inventory is incomplete")
    implied = {str(parent) for name in expected
               for parent in PurePosixPath(name).parents} - {"."}
    intake._require(directories == implied,
                    "exported directories differ from the tree")


def _blob_digest(stream, size, oid_length):
    algorithm = {40: "sha1", 64: "sha256"}.get(oid_length)
    intake._require(algorithm is not None,
                    "unsupported candidate object format")
    digest = hashlib.new(algorithm)
    digest.update(b"blob " + str(size).encode("ascii") + b"\0")
    remaining = size
    while remaining:
        block = stream.read(min(1024 * 1024, remaining))
        intake._require(bool(block), "exported member is truncated")
        digest.update(block)
        remaining -= len(block)
    intake._require(stream.read(1) == b"", "exported member size differs")
    return digest.hexdigest()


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
    intake._require(type(binding["runId"]) is int
                    and binding["runId"] == context["run_id"]
                    and type(binding["runAttempt"]) is int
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


def _linux_payload_member_limits():
    """Bound compressed transport outside; bound unpacked binaries by 1 GiB."""
    return {
        name: (payload.MAX_ARCHIVE_BYTES if name in payload.BINARIES
               else payload.MAX_INVENTORY_BYTES)
        for name in payload.MEMBERS
    }


def _linux_payload_from_download(archive_path, receipt_path, artifact, *,
                                 binding, admission, run_id, workflow_sha,
                                 match_binding=True):
    """Verify one downloaded Linux payload and its receipt against the binding."""
    receipt = intake._json(
        intake._read_zip_entries(
            receipt_path, {transport.RECEIPT_MEMBER: transport.MAX_RECEIPT_BYTES},
        )[transport.RECEIPT_MEMBER],
        "producer upload receipt",
    )
    members = intake._read_zip_entries(
        archive_path, _linux_payload_member_limits())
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
        try:
            binding_purpose = rehearsal.binding_purpose(binding)
            expected_name = rehearsal.artifact_name(
                payload.ARTIFACT_NAME, binding_purpose)
        except ValueError as error:
            raise Refused(str(error)) from None
        facts = payload.verify_linux_build_payload(
            artifact=artifact, producer=receipt, raw_archive=raw_archive,
            inventory_raw=inventory, pins=pins, expected_name=expected_name,
            expected_purpose=binding_purpose,
            expected_lane="linux" if binding_purpose == "rehearsal" else None,
        )
    except payload.LinuxBuildPayloadError as error:
        raise Refused(str(error)) from None
    try:
        producer._validate_facts(facts)
        if match_binding:
            producer._facts_match_binding(facts, binding)
    except producer.Refused as error:
        raise Refused(str(error)) from None
    intake._require(facts["engineRevision"] == admission["engineRevision"],
                    "release facts and admission name different Engine revisions")
    return facts, pins, raw_archive


def _download_native_lane(reader, root, kind, label, payload_record,
                          receipt_record, *, binding, run_id, workflow_sha,
                          now, min_lifetime, purpose="release"):
    """Download and authenticate both the native payload and its cold receipt."""
    context = {"run_id": run_id, "workflow_sha": workflow_sha}
    download_context = context | {"purpose": purpose}
    archive_path = root / NATIVE_ARCHIVE.format(kind=kind)
    receipt_path = root / NATIVE_RECEIPT_ARCHIVE.format(kind=kind)
    _, payload_actual = _download_checked(
        reader, payload_record, f"intcad-native-package-payload-{label}",
        native.MAX_NATIVE_ARCHIVE_BYTES, archive_path, download_context,
        now=now, min_lifetime=min_lifetime,
    )
    _, receipt_actual = _download_checked(
        reader, receipt_record, f"intcad-desktop-native-{label}",
        transport.MAX_RECEIPT_ZIP_BYTES, receipt_path, download_context,
        now=now, min_lifetime=min_lifetime,
    )
    receipt = intake._json(
        intake._read_zip_entries(
            receipt_path,
            {NATIVE_RECEIPT_MEMBER: transport.MAX_RECEIPT_BYTES},
        )[NATIVE_RECEIPT_MEMBER],
        "native build receipt",
    )
    _validate_native_receipt(receipt, kind, binding, **context)
    return archive_path, receipt_path, payload_actual, receipt_actual, receipt


def _located_artifact(records, name, *, artifact_id, digest=None, run_id,
                      workflow_sha, purpose="release"):
    record = _single_artifact(records, name, run_id=run_id,
                              workflow_sha=workflow_sha, purpose=purpose)
    intake._require(type(artifact_id) is int
                    and type(record["id"]) is int
                    and record["id"] == artifact_id,
                    f"release artifact {name!r} ID differs from its upstream locator")
    if digest is not None:
        intake._require(record["digest"] == digest,
                        f"release artifact {name!r} digest differs from its upstream locator")
    return record


def _require_independent_artifacts(*records):
    identifiers = [record["id"] for record in records]
    names = [record["name"] for record in records]
    intake._require(len(set(identifiers)) == len(identifiers)
                    and len(set(names)) == len(names),
                    "selected release artifacts must be unique and independent")


def _artifact_pin(record):
    return ArtifactPin(
        name=record["name"], artifact_id=record["id"],
        digest=record["digest"], size=record["size_in_bytes"],
    )


def _linux_same_run_inputs(reader, records, root, *, shared, admission_record,
                           binding, admission, locators, build_locators,
                           expected_build_info, now, min_lifetime):
    context = {"run_id": shared.run_id, "workflow_sha": shared.workflow_sha,
               "purpose": shared.purpose}
    artifact = _located_artifact(
        records, payload.ARTIFACT_NAME,
        artifact_id=locators["artifact_id"],
        digest=locators["archive_sha256"], **context,
    )
    receipt_record = _located_artifact(
        records, transport.RECEIPT_ARTIFACT_NAME,
        artifact_id=build_locators["receipt_artifact_id"],
        digest=build_locators["receipt_artifact_digest"], **context,
    )
    _require_independent_artifacts(
        admission_record, artifact, receipt_record,
    )
    archive_path = root / LINUX_ARCHIVE
    receipt_path = root / LINUX_RECEIPT_ARCHIVE
    _, payload_actual = _download_checked(
        reader, artifact, payload.ARTIFACT_NAME,
        intake.MAX_PAYLOAD_ARCHIVE_BYTES, archive_path, context,
        now=now, min_lifetime=min_lifetime,
    )
    _, receipt_actual = _download_checked(
        reader, receipt_record, transport.RECEIPT_ARTIFACT_NAME,
        transport.MAX_RECEIPT_ZIP_BYTES, receipt_path, context,
        now=now, min_lifetime=min_lifetime,
    )
    facts, pins, raw_archive = _linux_payload_from_download(
        archive_path, receipt_path, artifact, binding=binding,
        admission=admission, run_id=shared.run_id,
        workflow_sha=shared.workflow_sha,
    )
    _validate_linux_locators(locators, facts=facts)
    try:
        payload.verify_linux_binary_formats(
            raw_archive=raw_archive, pins=pins,
        )
        build_info = payload.verify_linux_build_info(
            raw_archive=raw_archive, pins=pins, expected=expected_build_info,
        )
    except payload.LinuxBuildPayloadError as error:
        raise Refused(str(error)) from None
    return LinuxInputs(
        shared=shared, payload=archive_path,
        payload_artifact=_artifact_pin(payload_actual),
        facts=facts, build_info=tuple(build_info),
        receipt=_artifact_pin(receipt_actual),
    )


def _native_same_run_inputs(reader, records, root, *, shared, admission_record,
                            binding, lane, locators, expected_build_info, now,
                            min_lifetime):
    kind, label = lane, NATIVE_LABELS[lane]
    context = {"run_id": shared.run_id, "workflow_sha": shared.workflow_sha,
               "purpose": shared.purpose}
    payload_record = _located_artifact(
        records, f"intcad-native-package-payload-{label}",
        artifact_id=locators["artifact_id"], digest=locators["digest"],
        **context,
    )
    receipt_name = f"intcad-desktop-native-{label}"
    receipt_record = _located_artifact(
        records, receipt_name, artifact_id=locators["receipt_artifact_id"],
        digest=locators["receipt_artifact_digest"], **context,
    )
    _require_independent_artifacts(
        admission_record, payload_record, receipt_record,
    )
    archive_path, _, payload_actual, receipt_actual, receipt = (
        _download_native_lane(
            reader, root, kind, label, payload_record, receipt_record,
            binding=binding, run_id=shared.run_id,
            workflow_sha=shared.workflow_sha, now=now,
            min_lifetime=min_lifetime, purpose=shared.purpose,
        )
    )
    stage = root / f"native-stage-{kind}"
    stage.mkdir(mode=0o700)
    try:
        native.stage_native_payload(
            kind, archive_path, payload_record["digest"], locators["pins"],
            stage,
        )
        native.verify_native_binary_formats(kind, stage)
    except native.Refused as error:
        raise Refused(str(error)) from None
    facts = _native_stage_facts(kind, stage, locators["pins"])
    receipt_pins = receipt.get("package_binary_pins")
    intake._require(type(receipt_pins) is dict,
                    "native packaging receipt has no binary pins")
    receipt_pins = _validate_native_pins(
        receipt_pins, kind, "native packaging receipt",
    )
    intake._require(receipt_pins == facts,
                    "native packaging receipt binary pins differ from the "
                    "measured payload")
    try:
        build_info = native.check_build_info(kind, stage, expected_build_info)
    except native.Refused as error:
        raise Refused(str(error)) from None
    return NativeInputs(
        shared=shared, kind=kind, payload=archive_path,
        payload_artifact=_artifact_pin(payload_actual), facts=facts,
        build_info=tuple(build_info), receipt=_artifact_pin(receipt_actual),
    )


def _linux_reuse_inputs(reader, root, *, shared, binding, admission,
                         record, reuse, locators, build_locators,
                         expected_build_info, prior_run_id,
                         prior_workflow_sha, now, min_lifetime):
    import package_assemble
    import payload_reuse
    lane_row = record["lanes"]["linux"]
    platform, target = package_assemble.LANE_PLATFORMS["linux"]
    intake._require(lane_row["platform"] == platform
                    and lane_row["target"] == target,
                    "prior Linux record platform differs")
    payload_pin = lane_row["payloadArtifact"]
    receipt_pin = lane_row["receiptArtifact"]
    intake._require(locators["artifact_id"] == payload_pin["artifactId"]
                    and locators["archive_sha256"] == payload_pin["digest"]
                    and locators["archive_bytes"] == payload_pin["size"],
                    "reuse Linux payload locator differs from the verified record")
    intake._require(build_locators["artifact_id"] == payload_pin["artifactId"]
                    and build_locators["archive_sha256"] == payload_pin["digest"]
                    and build_locators["receipt_artifact_id"]
                    == receipt_pin["artifactId"]
                    and build_locators["receipt_artifact_digest"]
                    == receipt_pin["digest"],
                    "reuse Linux build locator differs from the verified record")
    archive_path = root / LINUX_ARCHIVE
    receipt_path = root / LINUX_RECEIPT_ARCHIVE
    metadata, payload_actual = payload_reuse.download_prior_artifact(
        reader, payload_pin, archive_path, prior_run_id=prior_run_id,
        prior_workflow_sha=prior_workflow_sha,
        limit=intake.MAX_PAYLOAD_ARCHIVE_BYTES, label="Linux payload",
        now=now, min_lifetime=min_lifetime)
    _, receipt_actual = payload_reuse.download_prior_artifact(
        reader, receipt_pin, receipt_path, prior_run_id=prior_run_id,
        prior_workflow_sha=prior_workflow_sha,
        limit=transport.MAX_RECEIPT_ZIP_BYTES, label="Linux receipt",
        now=now, min_lifetime=min_lifetime)
    facts_old, pins_old, raw_archive = _linux_payload_from_download(
        archive_path, receipt_path, metadata, binding=binding,
        admission=admission, run_id=prior_run_id,
        workflow_sha=prior_workflow_sha, match_binding=False)
    intake._require(facts_old["sourceRevision"] == binding["sourceRevision"]
                    and facts_old["sourceTree"] == binding["sourceTree"]
                    and facts_old["lockSha256"] == binding["lockSha256"],
                    "reused Linux facts name another candidate")
    facts = dict(facts_old)
    facts.update({
        "runId": shared.run_id, "runAttempt": 1,
        "workflowSha": shared.workflow_sha,
    })
    try:
        producer._validate_facts(facts)
        producer._facts_match_binding(facts, binding)
    except producer.Refused as error:
        raise Refused(str(error)) from None
    try:
        payload.verify_linux_binary_formats(
            raw_archive=raw_archive, pins=pins_old)
        build_info = payload.verify_linux_build_info(
            raw_archive=raw_archive, pins=pins_old,
            expected=expected_build_info)
    except payload.LinuxBuildPayloadError as error:
        raise Refused(str(error)) from None
    _validate_linux_locators(locators, facts=facts)
    payload_reuse.match_record_lane(
        record, "linux", facts=facts_old, build_info=build_info)
    return LinuxInputs(
        shared=shared, payload=archive_path,
        payload_artifact=payload_actual,
        facts=facts, build_info=tuple(build_info),
        receipt=receipt_actual, reuse=reuse,
    )


def _native_reuse_inputs(reader, root, *, shared, binding, admission, record,
                         lane, reuse, locators, expected_build_info,
                         prior_run_id, prior_workflow_sha, now, min_lifetime):
    import package_assemble
    import payload_reuse
    kind, label = lane, NATIVE_LABELS[lane]
    lane_row = record["lanes"][lane]
    platform, target = package_assemble.LANE_PLATFORMS[lane]
    intake._require(lane_row["platform"] == platform
                    and lane_row["target"] == target,
                    f"prior {lane} record platform differs")
    payload_pin = lane_row["payloadArtifact"]
    receipt_pin = lane_row["receiptArtifact"]
    pins = locators["pins"]
    intake._require(locators["artifact_id"] == payload_pin["artifactId"]
                    and locators["digest"] == payload_pin["digest"]
                    and locators["receipt_artifact_id"]
                    == receipt_pin["artifactId"]
                    and locators["receipt_artifact_digest"]
                    == receipt_pin["digest"]
                    and pins == lane_row["facts"]["binaries"],
                    f"reuse {lane} locators differ from the verified record")
    archive_path = root / NATIVE_ARCHIVE.format(kind=kind)
    receipt_path = root / NATIVE_RECEIPT_ARCHIVE.format(kind=kind)
    payload_reuse.download_prior_artifact(
        reader, payload_pin, archive_path, prior_run_id=prior_run_id,
        prior_workflow_sha=prior_workflow_sha,
        limit=native.MAX_NATIVE_ARCHIVE_BYTES, label=f"{lane} payload",
        now=now, min_lifetime=min_lifetime)
    _, receipt_actual = payload_reuse.download_prior_artifact(
        reader, receipt_pin, receipt_path, prior_run_id=prior_run_id,
        prior_workflow_sha=prior_workflow_sha,
        limit=transport.MAX_RECEIPT_ZIP_BYTES, label=f"{lane} receipt",
        now=now, min_lifetime=min_lifetime)
    receipt = intake._json(
        intake._read_zip_entries(
            receipt_path,
            {NATIVE_RECEIPT_MEMBER: transport.MAX_RECEIPT_BYTES},
        )[NATIVE_RECEIPT_MEMBER],
        "native build receipt",
    )
    _validate_native_receipt(
        receipt, kind, binding, run_id=prior_run_id,
        workflow_sha=prior_workflow_sha)
    stage = root / f"native-stage-{kind}"
    stage.mkdir(mode=0o700)
    try:
        native.stage_native_payload(
            kind, archive_path, payload_pin["digest"], pins, stage)
        native.verify_native_binary_formats(kind, stage)
    except native.Refused as error:
        raise Refused(str(error)) from None
    facts = _native_stage_facts(kind, stage, pins)
    receipt_pins = receipt.get("package_binary_pins")
    intake._require(type(receipt_pins) is dict,
                    "native packaging receipt has no binary pins")
    receipt_pins = _validate_native_pins(
        receipt_pins, kind, "native packaging receipt")
    intake._require(receipt_pins == facts,
                    "native packaging receipt binary pins differ from the "
                    "measured payload")
    try:
        build_info = native.check_build_info(
            kind, stage, expected_build_info)
    except native.Refused as error:
        raise Refused(str(error)) from None
    payload_reuse.match_record_lane(
        record, lane, facts=facts, build_info=build_info)
    return NativeInputs(
        shared=shared, kind=kind, payload=archive_path,
        payload_artifact=package_inputs_pin(payload_pin),
        facts=facts, build_info=tuple(build_info),
        receipt=receipt_actual, reuse=reuse,
    )


def package_inputs_pin(pin_row):
    return ArtifactPin(
        name=pin_row["name"], artifact_id=pin_row["artifactId"],
        digest=pin_row["digest"], size=pin_row["size"],
    )


def _native_stage_facts(kind, stage, pins):
    facts = {}
    limit = native.MAX_NATIVE_ARCHIVE_BYTES // 2
    for name, relative in native.BINARY_LAYOUTS[kind].items():
        try:
            with producer._regular(stage / relative) as stream:
                size, digest = producer._measure(stream, byte_limit=limit)
        except (OSError, producer.Refused):
            raise Refused(f"staged native payload {name} is unreadable") from None
        fact = {"sha256": digest, "bytes": size}
        intake._require(fact == pins[name],
                        f"staged native payload {name} differs from its binary pin")
        facts[name] = fact
    return facts


def _validate_linux_locators(locators, *, facts):
    expected = {
        "artifact_id": facts["artifactId"],
        "archive_sha256": facts["archiveSha256"],
        "archive_bytes": facts["archiveBytes"],
        "inventory_sha256": facts["inventorySha256"],
        "inventory_bytes": facts["inventoryBytes"],
        "intcad_sha256": facts["binaries"]["intcad"]["sha256"],
        "intcad_bytes": facts["binaries"]["intcad"]["bytes"],
        "intcad_cli_sha256": facts["binaries"]["intcad-cli"]["sha256"],
        "intcad_cli_bytes": facts["binaries"]["intcad-cli"]["bytes"],
        "engine_revision": facts["engineRevision"],
        "source_revision": facts["sourceRevision"],
        "source_tree": facts["sourceTree"],
        "lock_sha256": facts["lockSha256"],
        "workflow_sha": facts["workflowSha"],
        "run_id": facts["runId"],
        "run_attempt": facts["runAttempt"],
    }
    for key, value in expected.items():
        intake._require(locators[key] == value,
                        f"verified Linux payload differs from its upstream output {key}")


def _workflow_outputs(value, names, label):
    intake._require(isinstance(value, Mapping),
                    f"{label} workflow outputs are missing")
    outputs = {}
    for key, raw in value.items():
        intake._require(type(key) is str and type(raw) is str,
                        f"invalid {label} workflow output")
        outputs[key] = raw
    intake._require(set(outputs) == set(names),
                    f"{label} workflow outputs do not match the current workflow")
    return outputs


def _output_number(outputs, key, label):
    raw = outputs[key]
    intake._require(type(raw) is str and _DECIMAL.fullmatch(raw) is not None,
                    f"invalid {label} output {key}")
    return int(raw)


def _output_pattern(outputs, key, pattern, label):
    raw = outputs[key]
    intake._require(type(raw) is str and pattern.fullmatch(raw) is not None,
                    f"invalid {label} output {key}")
    return raw


def _parse_admission_locators(value, *, run_id, trusted_control_sha):
    outputs = _workflow_outputs(
        value, ADMISSION_OUTPUT_NAMES, "release admission",
    )
    intake._require(outputs["approved"] == "true",
                    "release admission is not approved")
    artifact_id = _output_number(outputs, "artifact_id", "release admission")
    raw_digest = _output_pattern(
        outputs, "artifact_digest", _BARE_SHA256, "release admission",
    )
    result = {
        "artifact_id": artifact_id,
        "artifact_digest": "sha256:" + raw_digest,
        "binding_sha256": _output_pattern(
            outputs, "binding_sha256", intake.SHA, "release admission"),
        "qualification_sha256": _output_pattern(
            outputs, "qualification_sha256", intake.SHA, "release admission"),
        "engine_revision": _output_pattern(
            outputs, "engine_revision", intake.COMMIT, "release admission"),
        "source_revision": _output_pattern(
            outputs, "source_revision", intake.COMMIT, "release admission"),
        "source_tree": _output_pattern(
            outputs, "source_tree", intake.COMMIT, "release admission"),
        "lock_sha256": _output_pattern(
            outputs, "lock_sha256", intake.SHA, "release admission"),
        "workflow_sha": _output_pattern(
            outputs, "workflow_sha", intake.COMMIT, "release admission"),
        "run_id": _output_number(outputs, "run_id", "release admission"),
        "run_attempt": _output_number(
            outputs, "run_attempt", "release admission"),
        # The exact commit second comes only from the same reusable workflow's
        # protected needs.release_admission outputs; the shipped GUI record
        # proves only its UTC date, not the second.
        "source_date_epoch": str(_output_number(
            outputs, "source_date_epoch", "release admission")),
    }
    version = outputs["version"]
    intake._require(type(version) is str and bool(version),
                    "invalid release admission output version")
    result["version"] = version
    intake._require(result["run_id"] == run_id
                    and result["run_attempt"] == 1,
                    "release admission outputs name another run or attempt")
    intake._require(result["workflow_sha"] == trusted_control_sha,
                    "release admission outputs name another control revision")
    intake._require(0 < int(result["source_date_epoch"])
                    <= build_info_record.LAST_FOUR_DIGIT_YEAR,
                    "invalid release admission output source_date_epoch")
    return result


def _parse_linux_locators(value, *, admission):
    outputs = _workflow_outputs(value, LINUX_OUTPUT_NAMES, "Linux payload")
    intake._require(outputs["verified"] == "true",
                    "Linux payload is not verified")
    result = {
        "artifact_id": _output_number(outputs, "artifact_id", "Linux payload"),
        "archive_sha256": _output_pattern(
            outputs, "archive_sha256", intake.SHA, "Linux payload"),
        "archive_bytes": _output_number(
            outputs, "archive_bytes", "Linux payload"),
        "inventory_sha256": _output_pattern(
            outputs, "inventory_sha256", intake.SHA, "Linux payload"),
        "inventory_bytes": _output_number(
            outputs, "inventory_bytes", "Linux payload"),
        "intcad_sha256": _output_pattern(
            outputs, "intcad_sha256", intake.SHA, "Linux payload"),
        "intcad_bytes": _output_number(
            outputs, "intcad_bytes", "Linux payload"),
        "intcad_cli_sha256": _output_pattern(
            outputs, "intcad_cli_sha256", intake.SHA, "Linux payload"),
        "intcad_cli_bytes": _output_number(
            outputs, "intcad_cli_bytes", "Linux payload"),
        "engine_revision": _output_pattern(
            outputs, "engine_revision", intake.COMMIT, "Linux payload"),
        "source_revision": _output_pattern(
            outputs, "source_revision", intake.COMMIT, "Linux payload"),
        "source_tree": _output_pattern(
            outputs, "source_tree", intake.COMMIT, "Linux payload"),
        "lock_sha256": _output_pattern(
            outputs, "lock_sha256", intake.SHA, "Linux payload"),
        "workflow_sha": _output_pattern(
            outputs, "workflow_sha", intake.COMMIT, "Linux payload"),
        "run_id": _output_number(outputs, "run_id", "Linux payload"),
        "run_attempt": _output_number(
            outputs, "run_attempt", "Linux payload"),
        "binding_sha256": _output_pattern(
            outputs, "binding_sha256", intake.SHA, "Linux payload"),
        "qualification_sha256": _output_pattern(
            outputs, "qualification_sha256", intake.SHA, "Linux payload"),
    }
    for key in (
        "engine_revision", "source_revision", "source_tree", "lock_sha256",
        "workflow_sha", "run_id", "run_attempt", "binding_sha256",
        "qualification_sha256",
    ):
        intake._require(result[key] == admission[key],
                        "Linux payload outputs differ from the release admission")
    return result


def _validate_native_pins(pins, kind, label):
    layout = native.BINARY_LAYOUTS[kind]
    intake._require(type(pins) is dict and set(pins) == set(layout),
                    f"invalid {label} binary pins")
    validated = {}
    for name, pin in pins.items():
        intake._require(type(pin) is dict
                        and set(pin) == {"sha256", "bytes"}
                        and intake._matches(intake.SHA, pin["sha256"])
                        and type(pin["bytes"]) is int
                        and 0 < pin["bytes"] <= native.MAX_NATIVE_ARCHIVE_BYTES // 2,
                        f"invalid {label} binary pins")
        validated[name] = {"sha256": pin["sha256"], "bytes": pin["bytes"]}
    return validated


def _parse_native_locators(value, kind):
    outputs = _workflow_outputs(
        value, NATIVE_OUTPUT_NAMES, f"{kind} payload",
    )
    intake._require(outputs["cache_handoff"] == "",
                    "native build handed over a warm compiler cache")
    raw_pins = outputs["package_binary_pins"]
    intake._require(0 < len(raw_pins.encode("utf-8")) <= MAX_NATIVE_PINS_BYTES,
                    "invalid native binary pins output")
    pins = _validate_native_pins(
        intake._json(raw_pins.encode("utf-8"), "native binary pins"),
        kind, "native",
    )
    return {
        "artifact_id": _output_number(
            outputs, "package_payload_id", f"{kind} payload"),
        "digest": _output_pattern(
            outputs, "package_payload_sha256", intake.SHA,
            f"{kind} payload"),
        "pins": pins,
        "receipt_artifact_id": _output_number(
            outputs, "receipt_artifact_id", f"{kind} payload"),
        "receipt_artifact_digest": _output_pattern(
            outputs, "receipt_artifact_digest", intake.SHA,
            f"{kind} payload"),
    }


def _parse_build_locators(value, *, admission, linux):
    outputs = _workflow_outputs(value, BUILD_OUTPUT_NAMES, "Linux build")
    intake._require(outputs["cache_handoff"] == "",
                    "Linux build handed over a warm compiler cache")
    result = {
        "artifact_id": _output_number(
            outputs, "artifact_id", "Linux build"),
        "archive_sha256": _output_pattern(
            outputs, "archive_sha256", intake.SHA, "Linux build"),
        "receipt_artifact_id": _output_number(
            outputs, "receipt_artifact_id", "Linux build"),
        "receipt_artifact_digest": _output_pattern(
            outputs, "receipt_artifact_digest", intake.SHA, "Linux build"),
        "run_id": _output_number(outputs, "run_id", "Linux build"),
        "run_attempt": _output_number(
            outputs, "run_attempt", "Linux build"),
        "workflow_sha": _output_pattern(
            outputs, "workflow_sha", intake.COMMIT, "Linux build"),
        "engine_revision": _output_pattern(
            outputs, "engine_revision", intake.COMMIT, "Linux build"),
        "source_revision": _output_pattern(
            outputs, "source_revision", intake.COMMIT, "Linux build"),
        "source_tree": _output_pattern(
            outputs, "source_tree", intake.COMMIT, "Linux build"),
        "lock_sha256": _output_pattern(
            outputs, "lock_sha256", intake.SHA, "Linux build"),
        "inventory_sha256": _output_pattern(
            outputs, "inventory_sha256", intake.SHA, "Linux build"),
        "inventory_bytes": _output_number(
            outputs, "inventory_bytes", "Linux build"),
        "intcad_sha256": _output_pattern(
            outputs, "intcad_sha256", intake.SHA, "Linux build"),
        "intcad_bytes": _output_number(
            outputs, "intcad_bytes", "Linux build"),
        "intcad_cli_sha256": _output_pattern(
            outputs, "intcad_cli_sha256", intake.SHA, "Linux build"),
        "intcad_cli_bytes": _output_number(
            outputs, "intcad_cli_bytes", "Linux build"),
    }
    for key in (
        "artifact_id", "archive_sha256", "run_id", "run_attempt",
        "workflow_sha", "engine_revision", "source_revision", "source_tree",
        "lock_sha256", "inventory_sha256", "inventory_bytes",
        "intcad_sha256", "intcad_bytes", "intcad_cli_sha256",
        "intcad_cli_bytes",
    ):
        intake._require(result[key] == linux[key],
                        "Linux build outputs differ from the verified Linux "
                        "payload outputs")
    intake._require(result["run_id"] == admission["run_id"]
                    and result["run_attempt"] == admission["run_attempt"]
                    and result["workflow_sha"] == admission["workflow_sha"],
                    "Linux build outputs differ from the release admission")
    return result


def _parse_locators(locators, *, lane, run_id, trusted_control_sha):
    intake._require(lane in LANES, "invalid release input lane")
    intake._require(isinstance(locators, Mapping),
                    "upstream workflow output locators are missing")
    expected = {"admission", lane}
    if lane == "linux":
        expected.add("build")
    intake._require(set(locators) == expected,
                    "upstream locators do not name this lane")
    admission = _parse_admission_locators(
        locators["admission"], run_id=run_id,
        trusted_control_sha=trusted_control_sha,
    )
    if lane == "linux":
        linux = _parse_linux_locators(locators[lane], admission=admission)
        return {
            "admission": admission,
            "linux": linux,
            "build": _parse_build_locators(
                locators["build"], admission=admission, linux=linux),
        }
    return {
        "admission": admission,
        lane: _parse_native_locators(locators[lane], lane),
    }


def _validate_admission_locators(locators, *, binding, binding_sha256,
                                 admission):
    intake._require(binding_sha256 == locators["binding_sha256"],
                    "release binding digest differs from the admission outputs")
    intake._require(admission["bindingSha256"] == locators["binding_sha256"],
                    "release admission binding differs from the admission outputs")
    intake._require(admission["qualificationSha256"]
                    == locators["qualification_sha256"],
                    "release admission qualification differs from the admission outputs")
    intake._require(admission["engineRevision"] == locators["engine_revision"],
                    "release admission Engine differs from the admission outputs")
    source = admission["source"]
    intake._require(source["revision"] == locators["source_revision"]
                    and source["tree"] == locators["source_tree"]
                    and source["lockSha256"] == locators["lock_sha256"],
                    "release admission source differs from the admission outputs")
    intake._require(type(admission["runId"]) is int
                    and admission["runId"] == locators["run_id"]
                    and type(admission["runAttempt"]) is int
                    and admission["runAttempt"] == locators["run_attempt"]
                    and admission["workflowSha"] == locators["workflow_sha"],
                    "release admission run differs from the admission outputs")
    intake._require(binding["version"] == locators["version"],
                    "release binding version differs from the admission outputs")


def _build_info_expected(control, trusted_control_sha, *, binding,
                         source_date_epoch):
    intake._require(type(source_date_epoch) is str
                    and _DECIMAL.fullmatch(source_date_epoch) is not None
                    and 0 < int(source_date_epoch)
                    <= build_info_record.LAST_FOUR_DIGIT_YEAR,
                    "invalid release source date")
    epoch = int(source_date_epoch)
    with tempfile.TemporaryDirectory(prefix="intcad-control-git-") as home:
        _require_no_replace_refs(control, home)
        _require_control_commit(control, trusted_control_sha, home)
        raw_account = _control_blob(
            control, trusted_control_sha, CONTROL_ACCOUNT, home,
        )
    try:
        account = desktop_build_policy.parse_account_config(raw_account)
        return build_info_record.expected(
            version=binding["version"],
            commit=binding["sourceRevision"],
            source_date_epoch=epoch,
            account_values=account,
        )
    except (desktop_build_policy.PolicyError,
            build_info_record.BuildInfoError) as error:
        raise Refused(f"invalid release build-info expectation: {error}") from None


def _validate_native_receipt(receipt, kind, binding, *, run_id, workflow_sha):
    intake._require(type(receipt) is dict, "invalid native build receipt")
    intake._require(receipt.get("schema") == "intcad-desktop-native-smoke/1"
                    and receipt.get("scope") == "private-release-build-link-smoke",
                    "invalid native build receipt scope")
    run = receipt.get("run")
    intake._require(type(run) is dict
                    and type(run.get("repository_id")) is int
                    and run["repository_id"] == payload.REPOSITORY_ID
                    and type(run.get("actor_id")) is int
                    and run["actor_id"] == payload.ACTOR_ID
                    and type(run.get("run_id")) is int
                    and run["run_id"] == run_id
                    and type(run.get("run_attempt")) is int
                    and run["run_attempt"] == 1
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
    # This field is a refusal veto only, not proof: cold builds are guaranteed
    # by preceding policy refusing a compiler cache before candidate code runs.
    intake._require(build.get("cache") == "none",
                    "native build receipt shows a compiler cache; a release payload "
                    "is built cold")
    runner = receipt.get("runner")
    intake._require(type(runner) is dict
                    and runner.get("label") == NATIVE_LABELS[kind]
                    and runner.get("environment") == "github-hosted",
                    "native build receipt names the wrong runner")
