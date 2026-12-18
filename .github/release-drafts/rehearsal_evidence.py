"""Control-only single-platform rehearsal evidence collection.

The control job runs after the selected lane's jobs succeed on the protected
``desktop-rehearsal.yml`` first attempt. It measures cold job timings from the
GitHub jobs API itself (never from a record uploaded by a job), reads the
selected lane's control evidence records and self-attested smoke records, and
writes one ``rehearsal-evidence`` summary. Self-attested records stay labelled
``selfAttested: true``. No signing, publication or secret read occurs.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import io
import json
import os
from pathlib import Path
import re
import stat
import sys
import tempfile
from zipfile import BadZipFile, ZipFile

import agent_tree
import flatpak_inputs_workflow as flatpak_flow
import linux_appimage_zsync as appimage_zsync
import linux_tarball_workflow as intake
import native_package_readback as native_readback
import native_package_workflow as native_flow
import package_inputs
import package_inputs_workflow as inputs_flow
import release_rehearsal as rehearsal
import release_publish


Refused = intake.Refused
_require = intake._require

TOKEN_ENV = "INTCAD_REHEARSAL_EVIDENCE_TOKEN"
LANE_ENV = "INTCAD_REHEARSAL_EVIDENCE_LANE"
RUN_ID_ENV = "INTCAD_REHEARSAL_EVIDENCE_RUN_ID"
RUN_ATTEMPT_ENV = "INTCAD_REHEARSAL_EVIDENCE_RUN_ATTEMPT"
WORKFLOW_SHA_ENV = "INTCAD_REHEARSAL_EVIDENCE_WORKFLOW_SHA"
WORKFLOW_REF_ENV = "INTCAD_REHEARSAL_EVIDENCE_WORKFLOW_REF"
REPOSITORY_ENV = "INTCAD_REHEARSAL_EVIDENCE_REPOSITORY"
REPOSITORY_ID_ENV = "INTCAD_REHEARSAL_EVIDENCE_REPOSITORY_ID"
REF_ENV = "INTCAD_REHEARSAL_EVIDENCE_REF"
REF_PROTECTED_ENV = "INTCAD_REHEARSAL_EVIDENCE_REF_PROTECTED"
ACTOR_ID_ENV = "INTCAD_REHEARSAL_EVIDENCE_ACTOR_ID"
EVENT_NAME_ENV = "INTCAD_REHEARSAL_EVIDENCE_EVENT_NAME"
OUTPUT_ENV = "GITHUB_OUTPUT"
RUNNER_TEMP_ENV = "RUNNER_TEMP"

REPOSITORY = "intgral-ai/intcad-client"
REPOSITORY_ID = 1472230509
ACTOR_ID = "61653609"
KIND = "intcad-client-rehearsal-evidence"
WORK_NAME = "intcad-rehearsal-evidence"
EVIDENCE_NAME = "rehearsal-evidence.json"
# Refusal reasons printed after this fixed message are fixed categories chosen
# by this module or its control helpers; none embeds a token, URL or input.
REFUSED_MESSAGE = "Rehearsal evidence refused."
FAILED_MESSAGE = "Rehearsal evidence failed: unexpected control error."
PASS_MESSAGE = (
    "PASS: rehearsal evidence collected from the jobs API and artifacts; "
    "no signing or publication.")
MAX_RECORD_BYTES = 1024 * 1024
MAX_EVIDENCE_BYTES = 64 * 1024 * 1024
MAX_ZSYNC_ARCHIVE_BYTES = appimage_zsync.MAX_ZSYNC_BYTES + 64 * 1024
MAX_SMOKE_ARCHIVE_BYTES = agent_tree.MAX_SMOKE_RECORD_BYTES + 64 * 1024
# Display names of the jobs in .github/workflows/desktop-build.yml that each
# rehearsal lane runs (the design's section 8 table), as the jobs API reports
# them under the caller prefix. scripts/test_rehearsal_jobs.py checks them
# against the workflow.
CONTROL_JOBS = ("admit", "Admit approved Platform evidence for a release",
                "Check the versioned packaging switch")
LANE_JOBS = {
    "linux": (
        "build",
        "Verify the one Linux build payload",
        "Build, check and smoke the Linux agent",
        "Assemble the same-run Linux package inputs",
        "Check the staged Linux tree in the pinned Flatpak runtime",
        "Assemble the same-run Flatpak inputs and Git source",
        "Produce and verify the private Linux tarball",
        "Package and verify DEB independently",
        "Package and verify RPM independently",
        "Package and verify AppImage independently",
        "Verify the installed tarball independently",
        "Produce and verify private Arch",
        "Produce and verify private Flatpak",
        "Stage and verify the exact release files",
    ),
    "msi": (
        "windows",
        "Cross-build the Windows agent",
        "Smoke the Windows agent and probe its Visual C++ runtime",
        "Assemble the same-run MSI package inputs",
        "Produce and verify private MSI",
    ),
    "dmg": (
        "macos",
        "Cross-build the macOS agent",
        "Smoke the macOS agent",
        "Assemble the same-run DMG package inputs",
        "Produce and verify private DMG",
    ),
}
# This collector's own job: still running while it reads the jobs record.
SUMMARY_JOB = "Collect the single-lane rehearsal evidence"
# Jobs in .github/workflows/desktop-build.yml downstream of this collector.
# GitHub may create their rows while this job runs; they are neither lane
# jobs nor timed. scripts/test_rehearsal_jobs.py checks them against the
# workflow.
DOWNSTREAM_JOBS = ("Require the caller's evidence before the run concludes",)
_TIMESTAMP = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z")
_DECIMAL = re.compile(r"[1-9][0-9]{0,19}")
_COMMIT = re.compile(r"[0-9a-f]{40}")
_REF = re.compile(r"refs/heads/[A-Za-z0-9._/-]+")


class _RefusingArgumentParser(argparse.ArgumentParser):
    def __init__(self, *args, **kwargs):
        kwargs["add_help"] = False
        super().__init__(*args, **kwargs)

    def error(self, message):
        raise Refused("invalid command line")

    def exit(self, status=0, message=None):
        raise Refused("invalid command line")


def _env_text(env, name, pattern=None, *, allow_empty=False):
    value = env.get(name)
    _require(type(value) is str and (allow_empty or bool(value)),
             f"missing or invalid {name}")
    if pattern is not None:
        _require(pattern.fullmatch(value) is not None, f"invalid {name}")
    return value


def _env_number(env, name):
    value = _env_text(env, name, _DECIMAL)
    return int(value)


def _ref(record):
    return {"name": record["name"], "artifactId": record["id"],
            "digest": record["digest"]}


def _write_private(path, raw):
    descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    os.fchmod(descriptor, 0o600)
    with os.fdopen(descriptor, "wb") as output:
        output.write(raw)


def _output(env, values):
    path = env.get(OUTPUT_ENV)
    _require(type(path) is str and os.path.isabs(path),
             "missing step output path")
    lines = []
    for key, value in values.items():
        _require(type(key) is str and re.fullmatch(r"[a-z][a-z0-9_]*", key)
                 is not None, "invalid step output name")
        _require(type(value) is str and "\n" not in value
                 and "\r" not in value and "\x00" not in value,
                 "invalid step output value")
        lines.append(f"{key}={value}\n")
    with open(path, "a", encoding="utf-8") as output:
        output.writelines(lines)


def _document(reader, path, limit, label):
    try:
        raw = reader.fetch(path, limit)
    except Exception:
        raise Refused(f"{label} is unavailable") from None
    _require(type(raw) is bytes and 0 < len(raw) <= limit,
             f"{label} response is out of bounds")
    try:
        document = json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, ValueError, RecursionError):
        raise Refused(f"{label} JSON is invalid") from None
    return document


def required_jobs(lane):
    """Display names of the jobs one rehearsal lane must run, in order."""
    _require(rehearsal.valid_lane(lane), "invalid rehearsal evidence lane")
    return tuple(package_inputs.CALLER_PREFIX + name
                 for name in (*CONTROL_JOBS, *LANE_JOBS[lane]))


def _timings(document, *, run_id, lane):
    """Cold timings of the lane's jobs, measured from the jobs API.

    Every job the lane needs must appear exactly once in this run's first
    attempt, completed with success and with both start and completion
    times. Skipped jobs and jobs downstream of this collector are not timed
    and may have no duration; GitHub may report a skipped job as starting one
    second after it completed, which is not a cold timing. Only a skipped job,
    this summary job, which is still running, and an allow-listed downstream
    job may be non-required; any other job of the attempt must have been
    skipped, so another lane cannot pass for this one.
    """
    _require(type(document) is dict and type(document.get("jobs")) is list
             and type(document.get("total_count")) is int
             and document["total_count"] == len(document["jobs"])
             and len(document["jobs"]) <= package_inputs.MAX_JOBS,
             "release jobs record is invalid")
    required = required_jobs(lane)
    summary = package_inputs.CALLER_PREFIX + SUMMARY_JOB
    downstream = tuple(package_inputs.CALLER_PREFIX + name
                       for name in DOWNSTREAM_JOBS)
    names = [row.get("name") if type(row) is dict else None
             for row in document["jobs"]]
    _require(len(names) == len(set(names)),
             "release jobs record repeats a job display name")
    missing = [name for name in required if name not in names]
    _require(not missing, "a required rehearsal job is missing from the jobs record")
    rows = []
    for row in document["jobs"]:
        _require(type(row) is dict, "release job record is invalid")
        job_id = row.get("id")
        name = row.get("name")
        status = row.get("status")
        conclusion = row.get("conclusion")
        _require(type(job_id) is int and 0 < job_id < 10**20
                 and type(name) is str and bool(name)
                 and type(status) is str and bool(status)
                 and (conclusion is None or type(conclusion) is str),
                 "release job record is invalid")
        _require(type(row.get("run_id")) is int and row["run_id"] == run_id
                 and type(row.get("run_attempt")) is int
                 and row["run_attempt"] == 1,
                 "release job record names another run or attempt")
        started, completed = row.get("started_at"), row.get("completed_at")
        is_required = name in required
        is_skipped = conclusion == "skipped"
        is_downstream = name in downstream
        if is_required:
            _require(status == "completed" and conclusion == "success"
                     and started is not None and completed is not None,
                     "a required rehearsal job did not complete with success "
                     "and both times")
        else:
            _require(is_skipped or name == summary or is_downstream,
                     "a job outside the rehearsal lane ran")
        for value in (started, completed):
            _require(value is None or (type(value) is str
                      and _TIMESTAMP.fullmatch(value) is not None),
                     "release job time is invalid")
        duration = None
        if (not is_skipped and not is_downstream
                and started is not None and completed is not None):
            try:
                start_time = datetime.strptime(
                    started, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=timezone.utc)
                end_time = datetime.strptime(
                    completed, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=timezone.utc)
            except ValueError:
                raise Refused("release job time is invalid") from None
            _require(end_time >= start_time, "release job time is invalid")
            duration = int((end_time - start_time).total_seconds())
        rows.append({
            "jobId": job_id, "name": name, "status": status,
            "conclusion": conclusion, "startedAt": started,
            "completedAt": completed, "durationSeconds": duration,
            "required": is_required, "source": "jobs_api",
        })
    return rows, list(required)


def _artifacts(reader, run_id, *, workflow_sha):
    records = package_inputs._artifact_listing(reader, run_id)
    for record in records:
        name = record.get("name")
        _require(type(name) is str
                 and name.startswith(rehearsal.REHEARSAL_PREFIX),
                 "rehearsal run uploaded an artifact without the rehearsal prefix")
    return records


def _download(reader, record, work, limit):
    purpose = "rehearsal"
    path = Path(work) / f"artifact-{record['id']}.zip"
    try:
        intake._download_artifact(
            reader, record["id"], record["name"], record["digest"],
            limit, path,
            same_run={"run_id": record["workflow_run"]["id"],
                      "workflow_sha": record["workflow_run"]["head_sha"],
                      "purpose": purpose},
            expected_size=record["size_in_bytes"])
    except Refused:
        raise
    except Exception:
        raise Refused("rehearsal artifact is unavailable") from None
    return path


def _read_members(path, limits):
    try:
        with ZipFile(path) as archive:
            entries = archive.infolist()
            names = [entry.filename for entry in entries]
            _require(len(names) == len(set(names))
                     and set(limits) <= set(names),
                     "rehearsal artifact members are incomplete")
            raw = {}
            for name, limit in limits.items():
                entry = next(entry for entry in entries if entry.filename == name)
                _require(not entry.is_dir() and entry.orig_filename == name
                         and type(entry.file_size) is int
                         and 0 < entry.file_size <= limit,
                         "rehearsal artifact member is invalid")
                with archive.open(entry) as member:
                    data = member.read(limit + 1)
                _require(len(data) == entry.file_size,
                         "rehearsal artifact member size differs")
                raw[name] = data
    except Refused:
        raise
    except (BadZipFile, OSError, KeyError, RuntimeError, ValueError):
        raise Refused("rehearsal artifact ZIP is invalid") from None
    return raw


def _json_member(raw, label):
    try:
        value = json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, ValueError, RecursionError):
        raise Refused(f"{label} JSON is invalid") from None
    _require(type(value) is dict, f"{label} is not a JSON object")
    return value


def _locate(records, logical, *, run_id, workflow_sha):
    record = package_inputs._single_artifact(
        records, logical, run_id=run_id, workflow_sha=workflow_sha,
        purpose="rehearsal")
    _require(record.get("expired") is False,
             "rehearsal artifact is expired")
    return record


def _collect_admission(reader, records, work, *, run_id, workflow_sha):
    record = _locate(records, "intcad-release-admission", run_id=run_id,
                     workflow_sha=workflow_sha)
    archive = _download(
        reader, record, work, intake.MAX_ADMISSION_ARCHIVE_BYTES)
    members = _read_members(archive, {
        "binding.json": intake.MAX_BINDING_BYTES,
        "admission.json": intake.MAX_ADMISSION_BYTES,
    })
    binding_raw = members["binding.json"]
    admission = _json_member(members["admission.json"], "rehearsal admission")
    try:
        binding = intake._json(binding_raw, "rehearsal binding")
        purpose = rehearsal.binding_purpose(binding)
    except ValueError as error:
        raise Refused(str(error)) from None
    _require(purpose == "rehearsal",
             "rehearsal evidence requires a rehearsal binding")
    _require(binding.get("repositoryId") == REPOSITORY_ID
             and type(binding.get("runId")) is int
             and binding["runId"] == run_id
             and type(binding.get("runAttempt")) is int
             and binding["runAttempt"] == 1
             and binding.get("workflowSha") == workflow_sha,
             "rehearsal binding names another run")
    _require(admission.get("schemaVersion") == 1
             and admission.get("kind") == "intcad-client-release-admission"
             and admission.get("purpose") == "rehearsal"
             and admission.get("bindingSha256") == intake._sha(binding_raw)
             and admission.get("runId") == run_id
             and admission.get("runAttempt") == 1
             and admission.get("workflowSha") == workflow_sha,
             "rehearsal admission differs from its binding")
    return {
        "purpose": "rehearsal",
        "sha256": intake._sha(binding_raw),
        "runId": run_id,
        "runAttempt": 1,
        "workflowSha": workflow_sha,
        "artifact": _ref(record),
    }


def _collect_linux(reader, records, work, *, run_id, workflow_sha,
                   binding_sha256):
    inputs_record = _locate(records, "intcad-package-inputs-linux",
                            run_id=run_id, workflow_sha=workflow_sha)
    inputs_archive = _download(
        reader, inputs_record, work,
        inputs_flow.upload_limit("linux"))
    evidence = _read_members(inputs_archive, {
        "evidence-tar-clientValidation.json": MAX_EVIDENCE_BYTES,
        "evidence-tar-toolchain.json": MAX_EVIDENCE_BYTES,
    })
    validation = _json_member(
        evidence["evidence-tar-clientValidation.json"],
        "Linux client validation evidence")
    checks = validation.get("checks")
    _require(type(checks) is dict and checks.get("buildInfo") == "PASS",
             "Linux build-info check did not pass")
    toolchain = _json_member(
        evidence["evidence-tar-toolchain.json"], "Linux toolchain evidence")
    members = toolchain.get("members")
    _require(type(members) is list and bool(members),
             "Linux toolchain evidence is incomplete")
    tools = []
    for row in members:
        _require(type(row) is dict, "Linux toolchain member is invalid")
        if row.get("origin") != "tool-lock":
            continue
        name = row.get("member") or row.get("tool")
        _require(type(name) is str and bool(name)
                 and type(row.get("version")) is str
                 and type(row.get("sha256")) is str
                 and intake.SHA.fullmatch(row["sha256"]) is not None,
                 "Linux Jammy tool record is invalid")
        tools.append({"name": name, "version": row["version"],
                      "sha256": row["sha256"]})
    _require(bool(tools), "Linux Jammy tool records are missing")
    tools.sort(key=lambda row: row["name"])

    smoke_record = _locate(records, "intcad-linux-tar-smoke",
                           run_id=run_id, workflow_sha=workflow_sha)
    smoke_archive = _download(
        reader, smoke_record, work, MAX_SMOKE_ARCHIVE_BYTES)
    smoke_doc = _json_member(
        _read_members(smoke_archive, {
            "smoke-evidence.json": 64 * 1024,
        })["smoke-evidence.json"], "tar smoke evidence")
    smoke_checks = smoke_doc.get("checks")
    _require(type(smoke_checks) is list and len(smoke_checks) == 3
             and all(type(row) is dict and row.get("status") == "PASS"
                     and type(row.get("id")) is str for row in smoke_checks),
             "tar smoke checks did not pass")
    _require(type(smoke_doc.get("host")) is dict,
             "tar smoke host record is missing")

    zsync_record = _locate(records, "intcad-linux-appimage-zsync",
                           run_id=run_id, workflow_sha=workflow_sha)
    zsync_archive = _download(
        reader, zsync_record, work, MAX_ZSYNC_ARCHIVE_BYTES)
    try:
        with ZipFile(zsync_archive) as archive:
            entries = [entry for entry in archive.infolist()
                       if not entry.is_dir()]
            _require(len(entries) == 1
                     and entries[0].orig_filename == entries[0].filename
                     and entries[0].filename.endswith(".zsync")
                     and 0 < entries[0].file_size <= appimage_zsync.MAX_ZSYNC_BYTES,
                     "zsync artifact member is invalid")
            with archive.open(entries[0]) as member:
                zsync_raw = member.read(appimage_zsync.MAX_ZSYNC_BYTES + 1)
    except Refused:
        raise
    except (BadZipFile, OSError, RuntimeError, ValueError):
        raise Refused("zsync artifact is invalid") from None
    _require(len(zsync_raw) == entries[0].file_size,
             "zsync artifact member size differs")

    runtime_record, runtime_doc, git, archive_evidence = _collect_flatpak_git(
        reader, records, work, run_id=run_id, workflow_sha=workflow_sha,
        binding_sha256=binding_sha256)
    return {
        "buildInfo": {
            "status": "PASS", "selfAttested": False,
            "source": "control-artifact (package inputs evidence)",
            "artifact": _ref(inputs_record),
        },
        "jammyTools": {
            "tools": tools, "hostImage": toolchain.get("hostImage"),
            "selfAttested": False,
            "source": "control-artifact (package inputs toolchain evidence)",
            "artifact": _ref(inputs_record),
        },
        "tarSmoke": {
            "status": "PASS",
            "checks": [{"id": row["id"], "status": row["status"]}
                       for row in smoke_checks],
            "host": smoke_doc["host"], "selfAttested": True,
            "source": "self-attested smoke record",
            "artifact": _ref(smoke_record),
        },
        "zsync": {
            "member": entries[0].filename, "sha256": intake._sha(zsync_raw),
            "bytes": len(zsync_raw), "selfAttested": False,
            "source": "control-artifact (uploaded .zsync)",
            "artifact": _ref(zsync_record),
        },
        # The candidate runtime-check job reports that Git ran in the
        # runtime; that conclusion is the job's own statement.
        "flatpakGit": {
            "gitRunsInRuntime": "PASS",
            "git": {"version": git["version"],
                    "archiveSha256": git["archiveSha256"],
                    "bytes": git["bytes"]},
            "runtime": runtime_doc.get("runtime"),
            "selfAttested": True,
            "source": "self-attested Flatpak runtime record",
            "artifact": _ref(runtime_record),
        },
        "flatpakGitArchive": archive_evidence,
    }


def _collect_flatpak_git(reader, records, work, *, run_id, workflow_sha,
                         binding_sha256):
    """Read the self-attested Git runtime record and measure its archive.

    ``runtime.json`` is written by the candidate runtime-check job after
    candidate content ran, so its conclusion stays self-attested. The Git
    archive digest is control evidence twice over: this control job hashes
    the uploaded ``extra.tar`` bytes itself, and the control job
    ``inputs_flatpak`` re-measured the same archive with
    ``flatpak_git.read_git_archive`` before it wrote its runtime evidence.
    """
    runtime_record = _locate(records, flatpak_flow.RUNTIME_ARTIFACT_NAME,
                             run_id=run_id, workflow_sha=workflow_sha)
    runtime_archive = _download(
        reader, runtime_record, work, flatpak_flow.MAX_RUNTIME_UPLOAD_BYTES)
    members = _read_members(runtime_archive, {
        flatpak_flow.RUNTIME_RECORD_MEMBER: flatpak_flow.MAX_RUNTIME_RECORD_BYTES,
        flatpak_flow.RUNTIME_ARCHIVE_MEMBER: flatpak_flow.MAX_RUNTIME_ARCHIVE_BYTES,
    })
    runtime_doc = _json_member(
        members[flatpak_flow.RUNTIME_RECORD_MEMBER], "Flatpak runtime record")
    runtime_checks = runtime_doc.get("checks")
    git = runtime_doc.get("git")
    _require(type(runtime_checks) is dict
             and runtime_checks.get("gitRunsInRuntime") == "PASS"
             and type(git) is dict
             and type(git.get("version")) is str
             and intake._matches(intake.SHA, git.get("archiveSha256"))
             and type(git.get("bytes")) is int and git["bytes"] > 0,
             "Flatpak runtime Git record did not pass")
    archive_raw = members[flatpak_flow.RUNTIME_ARCHIVE_MEMBER]
    measured_sha256, measured_bytes = intake._sha(archive_raw), len(archive_raw)
    _require(git["archiveSha256"] == measured_sha256
             and git["bytes"] == measured_bytes,
             "Flatpak Git archive differs from the self-attested runtime record")

    inputs_record = _locate(records, inputs_flow.ARTIFACT_NAMES["flatpak"],
                            run_id=run_id, workflow_sha=workflow_sha)
    inputs_archive = _download(
        reader, inputs_record, work, inputs_flow.upload_limit("flatpak"))
    member = inputs_flow.evidence_member("flatpak", "runtimeAbi")
    runtime_abi = _json_member(
        _read_members(inputs_archive, {member: inputs_flow.EVIDENCE_LIMIT})[member],
        "Flatpak runtime ABI control evidence")
    abi_checks = runtime_abi.get("checks")
    abi_measured = runtime_abi.get("measured")
    _require(runtime_abi.get("bindingSha256") == binding_sha256
             and type(abi_checks) is dict
             and abi_checks.get("gitRunsInRuntime") == "PASS"
             and type(abi_measured) is dict
             and abi_measured.get("gitVersion") == git["version"]
             and abi_measured.get("gitArchiveSha256") == measured_sha256,
             "Flatpak Git archive differs from the inputs_flatpak control evidence")
    return runtime_record, runtime_doc, git, {
        "member": flatpak_flow.RUNTIME_ARCHIVE_MEMBER,
        "sha256": measured_sha256,
        "bytes": measured_bytes,
        "runtimeRecord": "MATCH",
        "inputsFlatpak": {
            "gitArchiveSha256": abi_measured["gitArchiveSha256"],
            "evidenceMember": member,
            "artifact": _ref(inputs_record),
        },
        "selfAttested": False,
        "source": ("control re-measurement of the uploaded Git archive by the "
                   "rehearsal evidence job, matching the inputs_flatpak "
                   "control evidence"),
        "artifact": _ref(runtime_record),
    }


def _msi_runtime(value):
    """Validate the MSI stage's record of the agent's Visual C++ runtime."""
    problem = "MSI Visual C++ runtime control record is invalid"
    _require(type(value) is dict and set(value) == {"receiptSha256", "files"}
             and intake._matches(intake.SHA, value["receiptSha256"])
             and type(value["files"]) is list and bool(value["files"]),
             problem)
    prefix = native_flow.AGENT_PREFIXES["msi"]
    for row in value["files"]:
        _require(type(row) is dict and set(row) == {
                     "name", "version", "productVersion", "sha256", "bytes",
                     "source", "deployments"}
                 and all(type(row[key]) is str and bool(row[key])
                         for key in ("name", "version", "productVersion"))
                 and intake._matches(intake.SHA, row["sha256"])
                 and type(row["bytes"]) is int and row["bytes"] > 0,
                 problem)
        source = row["source"]
        _require(type(source) is dict and set(source) == {
                     "package", "url", "packageSha256", "packageBytes", "member"}
                 and type(source["package"]) is str
                 and source["package"].endswith(".vsix")
                 and type(source["url"]) is str
                 and source["url"].startswith("https://")
                 and source["url"].endswith("/" + source["package"])
                 and intake._matches(intake.SHA, source["packageSha256"])
                 and type(source["packageBytes"]) is int
                 and source["packageBytes"] > 0
                 and type(source["member"]) is str and bool(source["member"]),
                 problem)
        deployments = row["deployments"]
        _require(type(deployments) is list and bool(deployments), problem)
        for deployment in deployments:
            _require(
                type(deployment) is dict and set(deployment) == {
                    "path", "fileId", "besideNativeModules", "measured", "result"}
                and type(deployment["path"]) is str
                and deployment["path"].startswith(prefix)
                and deployment["path"].rsplit("/", 1)[-1].casefold()
                == row["name"].casefold()
                and type(deployment["fileId"]) is str and bool(deployment["fileId"])
                and deployment["measured"] == {"sha256": row["sha256"],
                                               "bytes": row["bytes"]}
                and deployment["result"] == "MATCH"
                and type(deployment["besideNativeModules"]) is list
                and bool(deployment["besideNativeModules"])
                and all(type(module) is str and module.endswith(".node")
                        and module.rsplit("/", 1)[0]
                        == deployment["path"].rsplit("/", 1)[0]
                        for module in deployment["besideNativeModules"]),
                problem)
    return value


def _collect_msi(reader, records, work, *, run_id, workflow_sha):
    record = _locate(records, "intcad-wix-readback", run_id=run_id,
                     workflow_sha=workflow_sha)
    archive = _download(reader, record, work, MAX_RECORD_BYTES)
    document = _json_member(
        _read_members(archive, {"msi-readback.json": MAX_RECORD_BYTES})
        ["msi-readback.json"], "MSI readback record")
    _require(document.get("schemaVersion") == 1
             and document.get("kind") == "intcad-client-rehearsal-msi-record"
             and document.get("purpose") == "rehearsal"
             and document.get("buildInfo") == "PASS"
             and "staticCrt" not in document
             and document.get("desktopStaticCrt") == {
                 "status": "PASS",
                 "executables": sorted(
                     native_readback.BINARY_LAYOUTS["msi"].values())},
             "MSI readback control record is invalid")
    runtime_record = _msi_runtime(document.get("vcRuntime"))
    wix = document.get("wix")
    readback = document.get("readback")
    _require(type(wix) is dict
             and type(wix.get("fileCount")) is int and wix["fileCount"] > 0
             and type(wix.get("fileIdCount")) is int and wix["fileIdCount"] > 0
             and type(wix.get("decompileBytes")) is int
             and 0 < wix["decompileBytes"] <= 16 * 1024 * 1024
             and wix.get("decompileCapBytes") == 16 * 1024 * 1024
             and type(readback) is dict
             and readback.get("tables") == "PASS"
             and readback.get("cabinet") == "PASS",
             "MSI WiX readback record is invalid")
    smoke_record = _locate(records, "intcad-agent-smoke-windows-x64",
                           run_id=run_id, workflow_sha=workflow_sha)
    smoke_archive = _download(
        reader, smoke_record, work, MAX_SMOKE_ARCHIVE_BYTES)
    smoke_doc = _json_member(
        _read_members(smoke_archive, {
            "agent-smoke.json": agent_tree.MAX_SMOKE_RECORD_BYTES,
        })["agent-smoke.json"], "Windows agent smoke record")
    smoke = smoke_doc.get("smoke")
    runtime = smoke.get("vcRuntime") if type(smoke) is dict else None
    _require(type(smoke) is dict and smoke.get("status") == "PASS"
             and type(runtime) is dict and runtime.get("status") == "PASS"
             and type(runtime.get("loaded")) is list
             and bool(runtime["loaded"])
             and all(type(item) is str and bool(item)
                     for item in runtime["loaded"])
             and type(runtime.get("sha256")) is str,
             "Windows agent smoke runtime load record is invalid")
    # The smoke's report stays self-attested; it must still name only the
    # placements and bytes the control MSI stage measured.
    placements = {row["path"]: entry["sha256"]
                  for entry in runtime_record["files"]
                  for row in entry["deployments"]}
    _require(all(placements.get(native_flow.AGENT_PREFIXES["msi"] + path)
                 == runtime["sha256"] for path in runtime["loaded"]),
             "Windows agent smoke loaded a runtime the MSI stage did not place")
    return {
        "buildInfo": {
            "status": "PASS", "selfAttested": False,
            "source": "control-job record (MSI stage)",
            "artifact": _ref(record),
        },
        "wix": {
            "fileCount": wix["fileCount"],
            "fileIdCount": wix["fileIdCount"],
            "decompileBytes": wix["decompileBytes"],
            "decompileCapBytes": wix["decompileCapBytes"],
            "selfAttested": False,
            "source": "control-job record (MSI stage)",
            "artifact": _ref(record),
        },
        "dll": {
            # The desktop executables import no Visual C++ runtime DLL.
            "desktopStaticCrt": {
                **document["desktopStaticCrt"], "selfAttested": False,
                "source": ("control-job record (MSI stage import check of the "
                           "desktop executables)"),
                "artifact": _ref(record),
            },
            # The agent's runtime: identity and source package from the
            # trusted tool lock, placement measured in the staged MSI tree.
            "runtime": {
                **runtime_record, "selfAttested": False,
                "source": ("control-job record (MSI stage: trusted tool lock "
                           "and staged tree)"),
                "artifact": _ref(record),
            },
            "loaded": {
                "status": "PASS",
                "libraries": sorted(set(runtime["loaded"])),
                "sha256": runtime["sha256"],
                "logSha256": runtime.get("logSha256"),
                "matchesControlDeployments": "MATCH",
                "selfAttested": True,
                "source": "self-attested smoke record",
                "artifact": _ref(smoke_record),
            },
        },
        "readback": {
            **readback, "selfAttested": False,
            "source": "control-job record (MSI stage)",
            "artifact": _ref(record),
        },
    }


def _collect_dmg(reader, records, work, *, run_id, workflow_sha):
    record = _locate(records, "intcad-dmg-readback", run_id=run_id,
                     workflow_sha=workflow_sha)
    archive = _download(reader, record, work, MAX_RECORD_BYTES)
    document = _json_member(
        _read_members(archive, {"dmg-readback.json": MAX_RECORD_BYTES})
        ["dmg-readback.json"], "DMG readback record")
    _require(document.get("schemaVersion") == 1
             and document.get("kind") == "intcad-client-rehearsal-dmg-record"
             and document.get("purpose") == "rehearsal"
             and document.get("buildInfo") == "PASS",
             "DMG readback control record is invalid")
    tools = document.get("tools")
    sealing = document.get("sealing")
    readback = document.get("readback")
    _require(type(tools) is dict
             and set(tools) == {"hdiutil", "codesign"}
             and all(type(row) is dict and type(row.get("sha256")) is str
                     and intake.SHA.fullmatch(row["sha256"]) is not None
                     for row in tools.values())
             and type(sealing) is dict
             and type(sealing.get("signed")) is list and bool(sealing["signed"])
             and type(sealing.get("added")) is list
             and type(readback) is dict
             and readback.get("mountedReadback") == "PASS"
             and type(readback.get("sealedFiles")) is int
             and readback["sealedFiles"] > 0
             and type(readback.get("packageSha256")) is str
             and intake.SHA.fullmatch(readback["packageSha256"]) is not None,
             "DMG readback control record is invalid")
    return {
        "buildInfo": {
            "status": "PASS", "selfAttested": False,
            "source": "control-job record (DMG stage)",
            "artifact": _ref(record),
        },
        "hdiutil": {
            **tools["hdiutil"], "selfAttested": False,
            "source": "control-job record (DMG stage)",
        },
        "codesign": {
            **tools["codesign"], "selfAttested": False,
            "source": "control-job record (DMG stage)",
        },
        "sealing": {
            "signed": sealing["signed"], "added": sealing["added"],
            "selfAttested": False, "source": "control-job record (DMG stage)",
        },
        "readback": {
            **readback, "selfAttested": False,
            "source": "control-job record (DMG stage)",
            "artifact": _ref(record),
        },
    }


def _measure_release_listing(api):
    """Measure the public releases listing page size against the publish cap."""
    route = (f"repos/{release_publish.DIST_REPO}/releases"
             f"?per_page={release_publish.RELEASES_PAGE_SIZE}&page=1")
    try:
        if hasattr(api, "get_json_measured"):
            status, document, size = api.get_json_measured(
                "GET", route, allowed=(200,),
                limit=release_publish.RELEASES_RESPONSE_LIMIT)
        else:
            raw = api.fetch(route, release_publish.RELEASES_RESPONSE_LIMIT)
            _require(type(raw) is bytes, "release listing response is invalid")
            document = json.loads(raw.decode("utf-8"))
            status, size = 200, len(raw)
    except release_publish.ResponseTooLarge:
        raise release_publish.ReleaseListingOverCap() from None
    except Refused:
        raise Refused("release listing measurement is unavailable") from None
    except Exception:
        raise Refused("release listing measurement is unavailable") from None
    _require(status == 200 and type(document) is list
             and len(document) <= release_publish.RELEASES_PAGE_SIZE
             and type(size) is int and 0 < size <= release_publish.RELEASES_RESPONSE_LIMIT,
             "release listing measurement is invalid")
    return {
        "status": "PASS",
        "source": "anonymous public releases API response",
        "pageSize": release_publish.RELEASES_PAGE_SIZE,
        "responseLimitBytes": release_publish.RELEASES_RESPONSE_LIMIT,
        "measuredResponseBytes": size,
        "releasesOnPage": len(document),
        "truncated": False,
        "selfAttested": False,
    }


def collect_from_environment(environ=None, *, reader=None, now=None,
                             release_api=None):
    """Collect the selected lane's rehearsal evidence into one private JSON."""
    source = os.environ if environ is None else environ
    env = dict(source)
    token = env.pop(TOKEN_ENV, None)
    if isinstance(source, dict):
        source.pop(TOKEN_ENV, None)
    os.environ.pop(TOKEN_ENV, None)
    try:
        _require(type(token) is str and bool(token)
                 and re.fullmatch(r"[!-~]+", token) is not None,
                 "missing rehearsal evidence token")
        lane = _env_text(env, LANE_ENV)
        _require(rehearsal.valid_lane(lane), "invalid rehearsal evidence lane")
        run_id = _env_number(env, RUN_ID_ENV)
        _require(_env_text(env, RUN_ATTEMPT_ENV) == "1",
                 "rehearsal evidence requires the first attempt")
        workflow_sha = _env_text(env, WORKFLOW_SHA_ENV, _COMMIT)
        _require(_env_text(env, WORKFLOW_REF_ENV) == rehearsal.REHEARSAL_CALLER_REF,
                 "rehearsal evidence requires the protected rehearsal caller")
        _require(_env_text(env, REPOSITORY_ENV) == REPOSITORY
                 and _env_number(env, REPOSITORY_ID_ENV) == REPOSITORY_ID,
                 "wrong rehearsal evidence repository")
        _require(_env_text(env, REF_ENV) == "refs/heads/main"
                 and _env_text(env, REF_PROTECTED_ENV) == "true",
                 "rehearsal evidence requires protected main")
        _require(_env_number(env, ACTOR_ID_ENV) == int(ACTOR_ID),
                 "wrong rehearsal evidence actor")
        _require(_env_text(env, EVENT_NAME_ENV) == "workflow_dispatch",
                 "rehearsal evidence requires workflow_dispatch")
        runner_temp = _env_text(env, RUNNER_TEMP_ENV)
        _require(os.path.isabs(runner_temp)
                 and Path(runner_temp).is_dir(),
                 "invalid runner temporary directory")
        if now is None:
            now = datetime.now(timezone.utc)
        _require(type(now) is datetime and now.utcoffset() is not None,
                 "invalid evidence time")
        reader_object = reader
        if reader_object is None:
            reader_object = package_inputs.GitHubReader(
                token, run_id=run_id)
        if release_api is None and reader is None:
            release_api = release_publish.ApiClient(
                release_publish.UrllibTransport(), None)
        if release_api is not None:
            release_listing = _measure_release_listing(release_api)
        else:
            release_listing = {
                "status": "NOT_MEASURED",
                "source": "injected reader test",
                "pageSize": release_publish.RELEASES_PAGE_SIZE,
                "responseLimitBytes": release_publish.RELEASES_RESPONSE_LIMIT,
                "measuredResponseBytes": None,
                "truncated": False,
                "selfAttested": False,
            }
        jobs, required = _timings(_document(
            reader_object,
            package_inputs.JOBS_ROUTE.format(run_id=run_id),
            package_inputs.MAX_JOBS_BYTES, "release jobs record"),
            run_id=run_id, lane=lane)
        records = _artifacts(reader_object, run_id, workflow_sha=workflow_sha)
        root = Path(runner_temp) / WORK_NAME
        _require(not root.is_symlink(), "evidence work directory is a link")
        try:
            root.mkdir(mode=0o700)
        except FileExistsError:
            raise Refused("evidence work directory already exists") from None
        except OSError:
            raise Refused("evidence work directory cannot be created") from None
        root.chmod(0o700)
        binding = _collect_admission(
            reader_object, records, root, run_id=run_id,
            workflow_sha=workflow_sha)
        with tempfile.TemporaryDirectory(
                dir=root, prefix="downloads-") as work:
            if lane == "linux":
                lane_evidence = _collect_linux(
                    reader_object, records, work, run_id=run_id,
                    workflow_sha=workflow_sha,
                    binding_sha256=binding["sha256"])
            elif lane == "msi":
                lane_evidence = _collect_msi(
                    reader_object, records, work, run_id=run_id,
                    workflow_sha=workflow_sha)
            else:
                lane_evidence = _collect_dmg(
                    reader_object, records, work, run_id=run_id,
                    workflow_sha=workflow_sha)
        document = {
            "schemaVersion": 1,
            "kind": KIND,
            "purpose": "rehearsal",
            "lane": lane,
            "run": {"id": run_id, "attempt": 1,
                    "workflowSha": workflow_sha},
            "workflowRef": rehearsal.REHEARSAL_CALLER_REF,
            "binding": binding,
            "artifactPrefix": rehearsal.REHEARSAL_PREFIX,
            "artifacts": [
                {"id": row["id"], "name": row["name"],
                 "digest": row["digest"]}
                for row in sorted(records, key=lambda item: item["id"])
            ],
            "timingSource":
                "GitHub jobs API (control job, not self-reported)",
            "requiredJobs": required,
            "timings": jobs,
            "releaseListing": release_listing,
            lane: lane_evidence,
        }
        raw = (json.dumps(document, sort_keys=True, separators=(",", ":"))
               + "\n").encode("utf-8")
        _require(0 < len(raw) <= MAX_EVIDENCE_BYTES,
                 "rehearsal evidence exceeds its size limit")
        path = root / EVIDENCE_NAME
        _write_private(path, raw)
        _require(path.read_bytes() == raw,
                 "rehearsal evidence changed after writing")
        _output(env, {"evidence": str(path)})
        return document
    except Refused:
        raise
    except Exception:
        raise Refused("invalid or mismatched rehearsal evidence") from None


def main(argv=None, environ=None):
    parser = _RefusingArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("collect",))
    try:
        arguments = parser.parse_args(argv)
        if arguments.phase != "collect":
            raise Refused("invalid rehearsal evidence phase")
        collect_from_environment(environ)
    except release_publish.ReleaseListingOverCap:
        print(release_publish.RELEASE_LISTING_REFUSED, file=sys.stderr)
        return 1
    except intake.producer.Refused:
        print(REFUSED_MESSAGE, file=sys.stderr)
        return 1
    except Refused as error:
        print(f"{REFUSED_MESSAGE} {error}", file=sys.stderr)
        return 1
    except SystemExit:
        print(REFUSED_MESSAGE, file=sys.stderr)
        return 1
    except Exception:
        print(FAILED_MESSAGE, file=sys.stderr)
        return 1
    print(PASS_MESSAGE)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
