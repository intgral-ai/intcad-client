"""Offline contract for the control-only rehearsal evidence collector."""

from datetime import datetime, timezone
from hashlib import sha256
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZipFile

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent / "scripts"
for path in (HERE, SCRIPTS):
    if str(path) not in sys.path:
        sys.path.insert(0, str(path))

import package_inputs
import package_inputs_workflow as inputs_flow
import release_rehearsal as rehearsal
import rehearsal_evidence

REPOSITORY = "intgral-ai/intcad-client"
REPOSITORY_ID = 1472230509
ACTOR_ID = "61653609"
RUN_ID = 47414539506
WORKFLOW_SHA = "a" * 40
TOKEN = "synthetic-rehearsal-evidence-token"
NOW = datetime(2026, 12, 16, 12, 0, tzinfo=timezone.utc)
CALLER = "Qualify the pinned Client with the protected desktop build / "
CONTROL_JOBS = ("admit", "Admit approved Platform evidence for a release",
                "Check the versioned packaging switch")
LANE_JOBS = {
    "linux": (
        "build", "Verify the one Linux build payload",
        "Build, check and smoke the Linux agent",
        "Assemble the same-run Linux package inputs",
        "Check the staged Linux tree in the pinned Flatpak runtime",
        "Assemble the same-run Flatpak inputs and Git source",
        "Produce and verify the private Linux tarball",
        "Package and verify DEB independently",
        "Package and verify RPM independently",
        "Package and verify AppImage independently",
        "Verify the installed tarball independently",
        "Produce and verify private Arch", "Produce and verify private Flatpak",
        "Stage and verify the exact release files"),
    "msi": ("windows", "Cross-build the Windows agent",
            "Smoke the Windows agent and probe its Visual C++ runtime",
            "Assemble the same-run MSI package inputs",
            "Produce and verify private MSI"),
    "dmg": ("macos", "Cross-build the macOS agent", "Smoke the macOS agent",
            "Assemble the same-run DMG package inputs",
            "Produce and verify private DMG"),
}
SKIPPED_JOBS = (
    "Restore the private Linux sccache snapshot",
    "Restore the private Windows sccache snapshot",
    "Restore the private macOS sccache snapshot",
    "Save the private Linux sccache snapshot",
    "Save the private Windows sccache snapshot",
    "Save the private macOS sccache snapshot",
    "Reuse verified payloads from a prior release run",
    "Record the verified release payloads for reuse",
)
# Real timestamps from hosted run 50237895107's jobs API (msi lane). GitHub
# reports skipped rows with real times, some one second inverted (started
# after completed), e.g. "Verify the one Linux build payload".
SKIPPED_TIMES = {
    "Restore the private Linux sccache snapshot": (
        "2026-12-18T06:11:32Z", "2026-12-18T06:11:32Z"),
    "Restore the private Windows sccache snapshot": (
        "2026-12-18T06:11:32Z", "2026-12-18T06:11:32Z"),
    "Restore the private macOS sccache snapshot": (
        "2026-12-18T06:11:32Z", "2026-12-18T06:11:32Z"),
    "Verify the one Linux build payload": (
        "2026-12-18T06:11:33Z", "2026-12-18T06:11:32Z"),
    "Save the private Linux sccache snapshot": (
        "2026-12-18T06:11:33Z", "2026-12-18T06:11:32Z"),
    "build": ("2026-12-18T06:11:33Z", "2026-12-18T06:11:32Z"),
    "Reuse verified payloads from a prior release run": (
        "2026-12-18T06:11:45Z", "2026-12-18T06:11:45Z"),
    "Save the private macOS sccache snapshot": (
        "2026-12-18T06:11:45Z", "2026-12-18T06:11:45Z"),
    "Produce and verify private Flatpak": (
        "2026-12-18T06:11:46Z", "2026-12-18T06:11:45Z"),
    "Save the private Windows sccache snapshot": (
        "2026-12-18T07:41:43Z", "2026-12-18T07:41:42Z"),
    "Record the verified release payloads for reuse": (
        "2026-12-18T07:42:54Z", "2026-12-18T07:42:54Z"),
    "Stage and verify the exact release files": (
        "2026-12-18T07:47:15Z", "2026-12-18T07:47:14Z"),
}
SKIPPED_DEFAULT_TIME = ("2026-12-18T06:11:45Z", "2026-12-18T06:11:45Z")
SUMMARY_JOB = "Collect the single-lane rehearsal evidence"
DOWNSTREAM_JOB = "Require the caller's evidence before the run concludes"
RUNTIME_SHA256 = "sha256:" + "6" * 64
LIBSQL = "node_modules/@libsql/win32-x64-msvc/"
AST_GREP = "node_modules/@ast-grep/napi-win32-x64-msvc/"


def digest(raw):
    return "sha256:" + sha256(raw).hexdigest()


def encode(document):
    return json.dumps(document, sort_keys=True, separators=(",", ":")).encode()


def zip_archive(members):
    stream = io.BytesIO()
    with ZipFile(stream, "w", compression=ZIP_DEFLATED) as archive:
        for name, raw in members.items():
            archive.writestr(name, raw)
    return stream.getvalue()


class FakeReader:
    def __init__(self, routes):
        self.routes = routes

    def fetch(self, path, limit):
        raw = self.routes[path]
        if len(raw) > limit:
            raise RuntimeError("oversized response")
        return raw

    def download(self, path, limit, sink):
        raw = self.routes[path]
        if len(raw) > limit:
            raise RuntimeError("oversized response")
        sink.write(raw)


class EvidenceFixture(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.runner_temp = self.root / "runner"
        self.runner_temp.mkdir()
        self.github_output = self.root / "output"
        self.github_output.touch()
        self.binding = {
            "repositoryId": REPOSITORY_ID, "runId": RUN_ID,
            "runAttempt": 1, "workflowSha": WORKFLOW_SHA,
            "version": "0.1.4", "purpose": "rehearsal",
        }
        self.binding_raw = encode(self.binding)
        self.admission_record = {
            "schemaVersion": 1, "kind": "intcad-client-release-admission",
            "repositoryId": REPOSITORY_ID, "runId": RUN_ID,
            "runAttempt": 1, "workflowSha": WORKFLOW_SHA,
            "bindingSha256": digest(self.binding_raw), "purpose": "rehearsal",
        }
        self.add_artifact(
            "intcad-release-admission",
            zip_archive({"binding.json": self.binding_raw,
                         "admission.json": encode(self.admission_record)}),
        )
        self.add_artifact(
            "intcad-package-inputs-linux",
            zip_archive({
                "evidence-tar-clientValidation.json": encode({
                    "checks": {"buildInfo": "PASS", "payloadVerifier": "PASS"},
                    "format": "tar.gz",
                }),
                "evidence-tar-toolchain.json": encode({
                    "hostImage": {"runner": "ubuntu-22.04"},
                    "members": [
                        {"member": "tar", "origin": "tool-lock", "tool": "tar",
                         "version": "1.34", "sha256": "sha256:" + "1" * 64},
                        {"member": "gzip", "origin": "tool-lock", "tool": "gzip",
                         "version": "1.10", "sha256": "sha256:" + "2" * 64},
                    ],
                }),
            }),
        )
        self.add_artifact(
            "intcad-linux-tar-smoke",
            zip_archive({"smoke-evidence.json": encode({
                "checks": [
                    {"id": "desktop-version", "status": "PASS"},
                    {"id": "cli-version", "status": "PASS"},
                    {"id": "cli-save-reopen", "status": "PASS"},
                ],
                "host": {"label": "ubuntu-22.04"},
                "notes": "fresh",
            })}),
        )
        self.add_artifact(
            "intcad-linux-appimage-zsync",
            zip_archive({"intcad-0.1.4-linux-x86_64.AppImage.zsync": b"zsync: 0.6.2\nLength: 1\n"}),
        )
        self.git_archive = b"extra git tree archive"
        self.runtime_git = {"version": "2.56.1",
                            "archiveSha256": digest(self.git_archive),
                            "bytes": len(self.git_archive)}
        self.add_runtime_artifact()
        self.runtime_abi = {
            "bindingSha256": digest(self.binding_raw),
            "checks": {"gitRunsInRuntime": "PASS"},
            "measured": {"gitVersion": "2.56.1",
                         "gitArchiveSha256": digest(self.git_archive)},
        }
        self.add_flatpak_inputs_artifact()
        self.msi_record = {
            "schemaVersion": 1,
            "kind": "intcad-client-rehearsal-msi-record",
            "purpose": "rehearsal", "version": "0.1.4",
            "buildInfo": "PASS",
            "desktopStaticCrt": {"status": "PASS",
                                 "executables": ["intcad-cli.exe", "intcad.exe"]},
            "vcRuntime": {
                "receiptSha256": "sha256:" + "c" * 64,
                "files": [{
                    "name": "VCRUNTIME140.dll", "version": "14.52.37029.0",
                    "productVersion": "14.52.37029.0",
                    "sha256": RUNTIME_SHA256, "bytes": 176488,
                    "source": {
                        "package": "Microsoft.VC.14.52.CRT.Redist.X64.base.vsix",
                        "url": ("https://download.visualstudio.microsoft.com/"
                                "download/pr/fixture/"
                                "Microsoft.VC.14.52.CRT.Redist.X64.base.vsix"),
                        "packageSha256": "sha256:" + "d" * 64,
                        "packageBytes": 3380682,
                        "member": ("Contents/VC/Redist/MSVC/14.52.37025/x64/"
                                   "Microsoft.VC145.CRT/vcruntime140.dll"),
                    },
                    "deployments": [
                        {"path": "mastra-agent/" + module + "VCRUNTIME140.dll",
                         "fileId": file_id,
                         "besideNativeModules": ["mastra-agent/" + module + node],
                         "measured": {"sha256": RUNTIME_SHA256, "bytes": 176488},
                         "result": "MATCH"}
                        for module, node, file_id in (
                            (AST_GREP, "ast-grep-napi.win32-x64-msvc.node", "fid2"),
                            (LIBSQL, "index.node", "fid1"))],
                }],
            },
            "wix": {"fileCount": 10741, "fileIdCount": 10749,
                    "decompileBytes": 1234567,
                    "decompileCapBytes": 16 * 1024 * 1024},
            "readback": {"tables": "PASS", "cabinet": "PASS",
                         "packageSha256": "sha256:" + "5" * 64,
                         "packageBytes": 42},
        }
        self.add_msi_record()
        self.vc_runtime_smoke = {
            "status": "PASS",
            "loaded": [LIBSQL + "VCRUNTIME140.dll"],
            "sha256": RUNTIME_SHA256,
            "logSha256": "sha256:" + "7" * 64,
        }
        self.add_windows_smoke()
        self.add_artifact(
            "intcad-dmg-readback",
            zip_archive({"dmg-readback.json": encode({
                "schemaVersion": 1,
                "kind": "intcad-client-rehearsal-dmg-record",
                "purpose": "rehearsal", "version": "0.1.4",
                "buildInfo": "PASS",
                "tools": {
                    "hdiutil": {"sha256": "sha256:" + "8" * 64, "size": 100},
                    "codesign": {"sha256": "sha256:" + "9" * 64, "size": 101},
                },
                "sealing": {"signed": [{"path": "Intcad.app/Contents/MacOS/Intcad"}],
                            "added": ["Intcad.app/Contents/_CodeSignature/CodeResources"]},
                "readback": {"sealedFiles": 10,
                             "sealedInventorySha256": "sha256:" + "a" * 64,
                             "packageSha256": "sha256:" + "b" * 64,
                             "packageBytes": 99,
                             "mountedReadback": "PASS"},
            })}),
        )
        self.install_jobs(self.lane_jobs("linux"))
        self.jobs_lane = "linux"
        self.rebuild_listing()

    def record(self, artifact_id, name, archive):
        return {
            "id": artifact_id, "name": name, "expired": False,
            "expires_at": "2099-01-01T00:00:00Z",
            "size_in_bytes": len(archive), "digest": digest(archive),
            "workflow_run": {
                "id": RUN_ID, "repository_id": REPOSITORY_ID,
                "head_repository_id": REPOSITORY_ID, "head_branch": "main",
                "head_sha": WORKFLOW_SHA,
            },
        }

    def add_route(self, path, raw):
        self.routes = getattr(self, "routes", {})
        self.routes[path] = raw

    def add_runtime_artifact(self):
        """The candidate job's self-attested Flatpak runtime record."""
        self.add_artifact(
            "intcad-flatpak-runtime-check",
            zip_archive({
                "runtime.json": encode({
                    "checks": {"gitRunsInRuntime": "PASS",
                               "nativeAddonsLoadInRuntime": "PASS"},
                    "git": self.runtime_git,
                    "runtime": {"ref": "runtime", "commit": "4" * 40},
                }),
                "extra.tar": self.git_archive,
            }),
        )

    def add_flatpak_inputs_artifact(self):
        """The control job inputs_flatpak's upload with its runtime evidence."""
        self.add_artifact(
            "intcad-package-inputs-flatpak",
            zip_archive({
                "approval-flatpak.zip": b"approval",
                "evidence-flatpak-runtimeAbi.json": encode(self.runtime_abi),
                "evidence-flatpak-toolchain.json": encode({"members": []}),
            }),
        )

    def fresh_runner(self):
        """A new runner temporary folder: one collection per runner."""
        self.next_runner = getattr(self, "next_runner", 0) + 1
        self.runner_temp = self.root / f"runner-{self.next_runner}"
        self.runner_temp.mkdir()

    def add_msi_record(self):
        """The control MSI stage's rehearsal readback record."""
        self.add_artifact(
            "intcad-wix-readback",
            zip_archive({"msi-readback.json": encode(self.msi_record)}))

    def add_windows_smoke(self):
        """The candidate Windows agent smoke's self-attested runtime probe."""
        self.add_artifact(
            "intcad-agent-smoke-windows-x64",
            zip_archive({"agent-smoke.json": encode({
                "smoke": {"status": "PASS", "vcRuntime": self.vc_runtime_smoke},
            })}))

    def replace_artifact(self, logical_name, add):
        name = rehearsal.artifact_name(logical_name, "rehearsal")
        self.records = [row for row in self.records if row["name"] != name]
        add()
        self.rebuild_listing()

    def add_artifact(self, logical_name, archive, *, rename=None):
        name = rename or rehearsal.artifact_name(logical_name, "rehearsal")
        # Unique even after a test removes and re-adds an artifact.
        self.next_id = getattr(self, "next_id", 8000) + 1
        record_id = self.next_id
        record = self.record(record_id, name, archive)
        self.records = getattr(self, "records", [])
        self.artifacts = getattr(self, "artifacts", {})
        self.records.append(record)
        self.artifacts[record_id] = archive
        self.add_route(
            f"repos/{REPOSITORY}/actions/artifacts/{record_id}",
            encode(record))
        self.add_route(
            f"repos/{REPOSITORY}/actions/artifacts/{record_id}/zip",
            archive)

    def rebuild_listing(self):
        records = list(reversed(self.records))
        self.add_route(
            package_inputs.ARTIFACTS_ROUTE.format(run_id=RUN_ID, page=1),
            encode({"total_count": len(records), "artifacts": records}))
        self.reader = FakeReader(self.routes)

    def lane_jobs(self, lane):
        """The attempt's jobs as the jobs API lists them for one lane."""
        rows = []

        def add(name, *, status="completed", conclusion="success",
                minutes=None, started_at=None, completed_at=None):
            row = {"id": 1000 + len(rows), "name": CALLER + name,
                   "run_id": RUN_ID, "run_attempt": 1,
                   "status": status, "conclusion": conclusion,
                   "started_at": started_at, "completed_at": completed_at}
            if minutes is not None:
                row["started_at"] = "2026-12-16T10:00:00Z"
                row["completed_at"] = f"2026-12-16T{10 + minutes // 60:02d}:{minutes % 60:02d}:00Z"
            rows.append(row)
            return row

        for index, name in enumerate((*CONTROL_JOBS, *LANE_JOBS[lane]), 1):
            add(name, minutes=index)
        for other, names in LANE_JOBS.items():
            if other != lane:
                for name in names:
                    started, completed = SKIPPED_TIMES.get(
                        name, SKIPPED_DEFAULT_TIME)
                    add(name, conclusion="skipped",
                        started_at=started, completed_at=completed)
        for name in SKIPPED_JOBS:
            started, completed = SKIPPED_TIMES[name]
            add(name, conclusion="skipped",
                started_at=started, completed_at=completed)
        # GitHub's own in-progress row has a start time and no completion.
        add(SUMMARY_JOB, status="in_progress", conclusion=None,
            started_at="2026-12-18T07:47:22Z", completed_at=None)
        return {"total_count": len(rows), "jobs": rows}

    def add_job(self, jobs, name, *, status="completed", conclusion="success",
                started_at=None, completed_at=None):
        row = {"id": 1000 + len(jobs["jobs"]), "name": CALLER + name,
               "run_id": RUN_ID, "run_attempt": 1,
               "status": status, "conclusion": conclusion,
               "started_at": started_at, "completed_at": completed_at}
        jobs["jobs"].append(row)
        jobs["total_count"] = len(jobs["jobs"])
        return row

    def install_jobs(self, jobs):
        self.jobs = jobs
        self.add_route(package_inputs.JOBS_ROUTE.format(run_id=RUN_ID),
                       encode(jobs))
        self.reader = FakeReader(self.routes)

    def release_api(self):
        class Api:
            def get_json_measured(api_self, method, route, *, allowed, limit):
                assert method == "GET"
                assert route == (
                    "repos/intgral-ai/intcad-releases/releases?per_page=100&page=1")
                assert limit == 4 * 1024 * 1024
                return 200, [{"id": 1}, {"id": 2}], 4321
        return Api()

    def environment(self, lane="linux", **changes):
        env = {
            "INTCAD_REHEARSAL_EVIDENCE_TOKEN": TOKEN,
            "INTCAD_REHEARSAL_EVIDENCE_LANE": lane,
            "INTCAD_REHEARSAL_EVIDENCE_RUN_ID": str(RUN_ID),
            "INTCAD_REHEARSAL_EVIDENCE_RUN_ATTEMPT": "1",
            "INTCAD_REHEARSAL_EVIDENCE_WORKFLOW_SHA": WORKFLOW_SHA,
            "INTCAD_REHEARSAL_EVIDENCE_WORKFLOW_REF": rehearsal.REHEARSAL_CALLER_REF,
            "INTCAD_REHEARSAL_EVIDENCE_REPOSITORY": REPOSITORY,
            "INTCAD_REHEARSAL_EVIDENCE_REPOSITORY_ID": str(REPOSITORY_ID),
            "INTCAD_REHEARSAL_EVIDENCE_REF": "refs/heads/main",
            "INTCAD_REHEARSAL_EVIDENCE_REF_PROTECTED": "true",
            "INTCAD_REHEARSAL_EVIDENCE_ACTOR_ID": ACTOR_ID,
            "INTCAD_REHEARSAL_EVIDENCE_EVENT_NAME": "workflow_dispatch",
            "RUNNER_TEMP": str(self.runner_temp),
            "GITHUB_OUTPUT": str(self.github_output),
        }
        env.update(changes)
        return env

    def collect(self, lane="linux", **changes):
        if self.jobs is None or self.jobs_lane != lane:
            self.install_jobs(self.lane_jobs(lane))
            self.jobs_lane = lane
        env = self.environment(lane, **changes)
        return rehearsal_evidence.collect_from_environment(
            env, reader=self.reader, now=NOW,
            release_api=self.release_api())


class EvidenceCollectionTests(EvidenceFixture):
    def test_linux_evidence_marks_self_attested_records_and_collects_tools(self):
        result = self.collect("linux")
        self.assertEqual(result["purpose"], "rehearsal")
        self.assertEqual(result["lane"], "linux")
        self.assertEqual(result["binding"]["purpose"], "rehearsal")
        self.assertEqual(result["binding"]["sha256"],
                         digest(self.binding_raw))
        self.assertEqual(result["artifactPrefix"], "rehearsal-")
        self.assertEqual(result["linux"]["buildInfo"]["status"], "PASS")
        self.assertEqual(result["linux"]["buildInfo"]["selfAttested"], False)
        tools = result["linux"]["jammyTools"]["tools"]
        self.assertEqual({row["name"] for row in tools}, {"tar", "gzip"})
        self.assertEqual(result["linux"]["jammyTools"]["selfAttested"], False)
        self.assertEqual(result["linux"]["tarSmoke"]["selfAttested"], True)
        self.assertEqual(result["linux"]["tarSmoke"]["source"],
                         "self-attested smoke record")
        self.assertEqual(result["linux"]["zsync"]["artifact"]["name"],
                         "rehearsal-intcad-linux-appimage-zsync")
        # The candidate job says Git ran in the runtime: self-attested.
        flatpak_git = result["linux"]["flatpakGit"]
        self.assertEqual(flatpak_git["gitRunsInRuntime"], "PASS")
        self.assertEqual(flatpak_git["git"]["version"], "2.56.1")
        self.assertIs(flatpak_git["selfAttested"], True)
        self.assertEqual(flatpak_git["source"],
                         "self-attested Flatpak runtime record")
        self.assertEqual(flatpak_git["artifact"]["name"],
                         "rehearsal-intcad-flatpak-runtime-check")
        # Control measures the Git archive bytes itself and the control job
        # inputs_flatpak re-measured the same archive.
        archive = result["linux"]["flatpakGitArchive"]
        self.assertIs(archive["selfAttested"], False)
        self.assertEqual((archive["member"], archive["sha256"], archive["bytes"]),
                         ("extra.tar", digest(self.git_archive),
                          len(self.git_archive)))
        self.assertEqual(archive["runtimeRecord"], "MATCH")
        self.assertEqual(archive["inputsFlatpak"]["gitArchiveSha256"],
                         digest(self.git_archive))
        self.assertEqual(archive["inputsFlatpak"]["artifact"]["name"],
                         "rehearsal-intcad-package-inputs-flatpak")
        self.assertTrue(archive["source"].startswith("control"))
        self.assertEqual(result["timings"][0]["source"], "jobs_api")
        self.assertEqual(result["releaseListing"]["pageSize"], 100)
        self.assertEqual(result["releaseListing"]["responseLimitBytes"],
                         4 * 1024 * 1024)
        self.assertEqual(result["releaseListing"]["measuredResponseBytes"], 4321)
        self.assertEqual(result["releaseListing"]["truncated"], False)
        timings = {row["name"]: row for row in result["timings"]}
        required = [CALLER + name for name in (*CONTROL_JOBS, *LANE_JOBS["linux"])]
        self.assertEqual(result["requiredJobs"], required)
        self.assertEqual([timings[name]["durationSeconds"] for name in required],
                         [60 * index for index in range(1, len(required) + 1)])
        self.assertTrue(all(timings[name]["required"] for name in required))
        skipped = [row for row in result["timings"] if row["conclusion"] == "skipped"]
        self.assertTrue(skipped)
        self.assertTrue(all(row["durationSeconds"] is None
                            and row["required"] is False for row in skipped))
        summary = timings[CALLER + SUMMARY_JOB]
        self.assertEqual((summary["status"], summary["durationSeconds"],
                          summary["required"], summary["startedAt"],
                          summary["completedAt"]),
                         ("in_progress", None, False,
                          "2026-12-18T07:47:22Z", None))
        output = self.github_output.read_text().strip().split("=", 1)[1]
        self.assertTrue(Path(output).is_file())

    def test_skipped_rows_may_end_one_second_before_they_start(self):
        result = self.collect("msi")
        timings = {row["name"]: row for row in result["timings"]}
        inverted = timings[CALLER + "Verify the one Linux build payload"]
        self.assertEqual(
            (inverted["status"], inverted["conclusion"],
             inverted["startedAt"], inverted["completedAt"],
             inverted["durationSeconds"], inverted["required"]),
            ("completed", "skipped",
             "2026-12-18T06:11:33Z", "2026-12-18T06:11:32Z", None, False))
        equal = timings[
            CALLER + "Restore the private Linux sccache snapshot"]
        self.assertEqual(
            (equal["startedAt"], equal["completedAt"],
             equal["durationSeconds"]),
            ("2026-12-18T06:11:32Z", "2026-12-18T06:11:32Z", None))

    def test_allows_the_downstream_evidence_gate_job_without_counting_or_timing_it(self):
        states = {
            "queued": ("queued", None, None, None),
            "in_progress": ("in_progress", None,
                            "2026-12-18T07:47:37Z", None),
            "completed": ("completed", "failure",
                          "2026-12-18T07:47:37Z", "2026-12-18T07:47:40Z"),
        }
        for label, (status, conclusion, started, completed) in states.items():
            with self.subTest(state=label):
                jobs = self.lane_jobs("msi")
                self.add_job(
                    jobs, DOWNSTREAM_JOB, status=status,
                    conclusion=conclusion, started_at=started,
                    completed_at=completed)
                self.install_jobs(jobs)
                self.jobs_lane = "msi"
                self.fresh_runner()
                result = self.collect("msi")
                self.assertEqual(
                    result["requiredJobs"],
                    list(rehearsal_evidence.required_jobs("msi")))
                self.assertNotIn(
                    CALLER + DOWNSTREAM_JOB, result["requiredJobs"])
                timings = {row["name"]: row for row in result["timings"]}
                gate = timings[CALLER + DOWNSTREAM_JOB]
                self.assertEqual(
                    (gate["status"], gate["conclusion"],
                     gate["required"], gate["durationSeconds"]),
                    (status, conclusion, False, None))

    def test_msi_evidence_collects_build_info_wix_and_dll_records(self):
        result = self.collect("msi")
        self.assertEqual(result["msi"]["buildInfo"]["status"], "PASS")
        self.assertEqual(result["msi"]["buildInfo"]["selfAttested"], False)
        self.assertEqual(result["msi"]["wix"]["fileCount"], 10741)
        self.assertEqual(result["msi"]["wix"]["decompileBytes"], 1234567)
        self.assertEqual(result["msi"]["wix"]["decompileCapBytes"],
                         16 * 1024 * 1024)
        dll = result["msi"]["dll"]
        self.assertNotIn("imports", dll)
        # The desktop executables' static-CRT import check, named as such.
        self.assertEqual(dll["desktopStaticCrt"]["status"], "PASS")
        self.assertEqual(dll["desktopStaticCrt"]["executables"],
                         ["intcad-cli.exe", "intcad.exe"])
        self.assertIs(dll["desktopStaticCrt"]["selfAttested"], False)
        # The runtime's lock identity, source package and measured placement.
        runtime = dll["runtime"]
        self.assertIs(runtime["selfAttested"], False)
        self.assertEqual(runtime["files"], self.msi_record["vcRuntime"]["files"])
        self.assertEqual(runtime["receiptSha256"], "sha256:" + "c" * 64)
        self.assertEqual(runtime["artifact"]["name"],
                         "rehearsal-intcad-wix-readback")
        loaded = dll["loaded"]
        self.assertEqual(loaded["status"], "PASS")
        self.assertEqual(loaded["libraries"], [LIBSQL + "VCRUNTIME140.dll"])
        self.assertTrue(loaded["selfAttested"])
        self.assertEqual(loaded["source"], "self-attested smoke record")
        self.assertEqual(loaded["matchesControlDeployments"], "MATCH")
        self.assertNotIn("linux", result)

    def test_dmg_evidence_collects_tool_identities_and_readback(self):
        result = self.collect("dmg")
        self.assertEqual(result["dmg"]["hdiutil"]["sha256"],
                         "sha256:" + "8" * 64)
        self.assertEqual(result["dmg"]["codesign"]["sha256"],
                         "sha256:" + "9" * 64)
        self.assertEqual(result["dmg"]["sealing"]["signed"][0]["path"],
                         "Intcad.app/Contents/MacOS/Intcad")
        self.assertEqual(result["dmg"]["readback"]["mountedReadback"], "PASS")
        self.assertEqual(result["dmg"]["readback"]["selfAttested"], False)
        self.assertNotIn("msi", result)

    def test_timings_are_measured_from_the_jobs_api_not_self_reported(self):
        jobs = self.lane_jobs("linux")
        build = next(row for row in jobs["jobs"] if row["name"] == CALLER + "build")
        build["completed_at"] = "2026-12-16T11:00:00Z"
        self.install_jobs(jobs)
        result = self.collect("linux")
        by_name = {row["name"]: row for row in result["timings"]}
        self.assertEqual(
            by_name[CALLER + "build"]["durationSeconds"], 3600)
        self.assertTrue(all(row["source"] == "jobs_api"
                            for row in result["timings"]))
        self.assertEqual(result["timingSource"],
                         "GitHub jobs API (control job, not self-reported)")

    def test_token_is_removed_before_work_and_never_written(self):
        env = self.environment("linux")
        with patch.dict(os.environ, {"KEEP": "yes"}, clear=True):
            result = rehearsal_evidence.collect_from_environment(
                env, reader=self.reader, now=NOW)
            self.assertNotIn(
                "INTCAD_REHEARSAL_EVIDENCE_TOKEN", os.environ)
        self.assertNotIn("INTCAD_REHEARSAL_EVIDENCE_TOKEN", env)
        self.assertNotIn(TOKEN, json.dumps(result))
        for path in self.runner_temp.rglob("*"):
            if path.is_file():
                self.assertNotIn(TOKEN.encode(), path.read_bytes())

    def test_release_listing_response_cap_fails_instead_of_truncating(self):
        import release_publish
        class Overflow:
            def get_json_measured(self, *args, **kwargs):
                raise release_publish.ResponseTooLarge(
                    "GitHub API response exceeds its byte limit")
        with self.assertRaises(release_publish.ReleaseListingOverCap) as raised:
            rehearsal_evidence._measure_release_listing(Overflow())
        self.assertEqual(str(raised.exception),
                         release_publish.RELEASE_LISTING_REFUSED)
        self.assertIn("refusing to truncate", str(raised.exception))
        class Unavailable:
            def get_json_measured(self, *args, **kwargs):
                raise release_publish.Refused("GitHub API server error")
        with self.assertRaises(rehearsal_evidence.Refused) as raised:
            rehearsal_evidence._measure_release_listing(Unavailable())
        self.assertNotIsInstance(raised.exception,
                                 release_publish.ReleaseListingOverCap)

    def test_cli_prints_the_fixed_listing_category(self):
        import contextlib
        import release_publish
        class Overflow:
            def get_json_measured(self, *args, **kwargs):
                raise release_publish.ResponseTooLarge(
                    "GitHub API response exceeds its byte limit")
        env = self.environment("linux")
        original = rehearsal_evidence.collect_from_environment

        def collect(environ):
            return original(environ, reader=self.reader, now=NOW,
                            release_api=Overflow())

        stdout, stderr = io.StringIO(), io.StringIO()
        with patch.object(rehearsal_evidence, "collect_from_environment",
                          side_effect=collect), \
                contextlib.redirect_stdout(stdout), \
                contextlib.redirect_stderr(stderr):
            code = rehearsal_evidence.main(["collect"], environ=env)
        self.assertEqual(code, 1)
        self.assertEqual(stderr.getvalue(),
                         release_publish.RELEASE_LISTING_REFUSED + "\n")
        self.assertEqual(stdout.getvalue(), "")
        self.assertNotIn(TOKEN, stderr.getvalue())


class EvidenceRefusalTests(EvidenceFixture):
    def test_refuses_invalid_lane_environment_or_non_rehearsal_runs(self):
        cases = {
            "invalid lane": {"LANE": "all"},
            "release caller": {"WORKFLOW_REF":
                               rehearsal.RELEASE_CALLER_REF},
            "unprotected main": {"REF_PROTECTED": "false"},
            "second attempt": {"RUN_ATTEMPT": "2"},
            "wrong actor": {"ACTOR_ID": "99"},
            "wrong event": {"EVENT_NAME": "push"},
            "wrong repository": {"REPOSITORY": "fork/intcad-client"},
            "wrong repository id": {"REPOSITORY_ID": "42"},
            "non-integer run": {"RUN_ID": "1234.0"},
            "boolean run": {"RUN_ID": True},
            "zero run": {"RUN_ID": "0"},
            "bad sha": {"WORKFLOW_SHA": "a" * 39},
        }
        for label, change in cases.items():
            with self.subTest(label=label):
                env = self.environment("linux", **{
                    "INTCAD_REHEARSAL_EVIDENCE_" + key: value
                    for key, value in change.items()})
                with self.assertRaises(rehearsal_evidence.Refused):
                    rehearsal_evidence.collect_from_environment(
                        env, reader=self.reader, now=NOW)

    def test_refuses_missing_token_or_non_rehearsal_artifacts_or_binding(self):
        env = self.environment("linux")
        env.pop(rehearsal_evidence.TOKEN_ENV)
        with self.assertRaises(rehearsal_evidence.Refused):
            rehearsal_evidence.collect_from_environment(
                env, reader=self.reader, now=NOW)

        # An artifact without the rehearsal prefix is refused.
        self.records[-1]["name"] = "intcad-dmg-readback"
        self.rebuild_listing()
        with self.assertRaises(rehearsal_evidence.Refused):
            self.collect("linux")

    def test_refuses_a_release_binding_or_missing_lane_record(self):
        admission_row = next(row for row in self.records
                             if row["name"] == "rehearsal-intcad-release-admission")
        admission_id = admission_row["id"]
        binding = dict(self.binding)
        binding.pop("purpose")
        raw = encode(binding)
        record = dict(self.admission_record,
                      bindingSha256=digest(raw))
        self.records = [row for row in self.records if row["id"] != admission_id]
        self.rebuild_listing()
        self.add_artifact(
            "intcad-release-admission",
            zip_archive({"binding.json": raw, "admission.json": encode(record)}))
        self.rebuild_listing()
        with self.assertRaises(rehearsal_evidence.Refused):
            self.collect("linux")

    def test_refuses_a_git_archive_the_control_measurement_contradicts(self):
        cases = {
            "record digest": lambda: self.runtime_git.update(
                archiveSha256="sha256:" + "3" * 64),
            "record size": lambda: self.runtime_git.update(
                bytes=len(self.git_archive) + 1),
            "control evidence digest": lambda: self.runtime_abi["measured"].update(
                gitArchiveSha256="sha256:" + "3" * 64),
            "control evidence binding": lambda: self.runtime_abi.update(
                bindingSha256="sha256:" + "4" * 64),
            "control evidence check": lambda: self.runtime_abi["checks"].update(
                gitRunsInRuntime="NOT_RUN"),
        }
        runtime_git, runtime_abi = (json.loads(json.dumps(self.runtime_git)),
                                    json.loads(json.dumps(self.runtime_abi)))
        for label, mutate in cases.items():
            with self.subTest(label=label):
                self.runtime_git = json.loads(json.dumps(runtime_git))
                self.runtime_abi = json.loads(json.dumps(runtime_abi))
                mutate()
                self.replace_artifact("intcad-flatpak-runtime-check",
                                      self.add_runtime_artifact)
                self.replace_artifact("intcad-package-inputs-flatpak",
                                      self.add_flatpak_inputs_artifact)
                self.fresh_runner()
                with self.assertRaisesRegex(rehearsal_evidence.Refused,
                                            "Git archive"):
                    self.collect("linux")
        # Without the control job's Flatpak inputs upload nothing is claimed.
        self.runtime_git, self.runtime_abi = runtime_git, runtime_abi
        self.replace_artifact("intcad-flatpak-runtime-check",
                              self.add_runtime_artifact)
        self.records = [row for row in self.records
                        if row["name"] != "rehearsal-intcad-package-inputs-flatpak"]
        self.rebuild_listing()
        self.fresh_runner()
        with self.assertRaisesRegex(rehearsal_evidence.Refused,
                                    "package-inputs-flatpak"):
            self.collect("linux")

    def test_refuses_msi_runtime_evidence_without_lock_identity_or_placement(self):
        import copy
        record, smoke = (copy.deepcopy(self.msi_record),
                         copy.deepcopy(self.vc_runtime_smoke))
        files = lambda: self.msi_record["vcRuntime"]["files"]
        cases = {
            "old static-CRT label": lambda: self.msi_record.update(
                staticCrt="PASS"),
            "no runtime record": lambda: self.msi_record.pop("vcRuntime"),
            "no source package": lambda: files()[0].pop("source"),
            "not a VSIX": lambda: files()[0]["source"].update(
                package="vcruntime140.dll"),
            "no deployment": lambda: files()[0].update(deployments=[]),
            "measured differs": lambda: files()[0]["deployments"][0].update(
                measured={"sha256": "sha256:" + "0" * 64, "bytes": 176488}),
            "outside the agent": lambda: files()[0]["deployments"][0].update(
                path="VCRUNTIME140.dll"),
            "no native module": lambda: files()[0]["deployments"][0].update(
                besideNativeModules=[]),
            "loaded elsewhere": lambda: self.vc_runtime_smoke.update(
                loaded=["node_modules/other/VCRUNTIME140.dll"]),
            "loaded other bytes": lambda: self.vc_runtime_smoke.update(
                sha256="sha256:" + "0" * 64),
        }
        for label, mutate in cases.items():
            with self.subTest(label=label):
                self.msi_record = copy.deepcopy(record)
                self.vc_runtime_smoke = copy.deepcopy(smoke)
                mutate()
                self.replace_artifact("intcad-wix-readback", self.add_msi_record)
                self.replace_artifact("intcad-agent-smoke-windows-x64",
                                      self.add_windows_smoke)
                self.fresh_runner()
                with self.assertRaisesRegex(rehearsal_evidence.Refused,
                                            "MSI|Windows"):
                    self.collect("msi")

    def test_refuses_incomplete_or_unclear_cold_timings(self):
        def job(jobs, name):
            return next(row for row in jobs["jobs"] if row["name"] == CALLER + name)

        def drop(jobs, name):
            jobs["jobs"].remove(job(jobs, name))

        def duplicate(jobs, name):
            jobs["jobs"].append(dict(job(jobs, name), id=99999))

        lane_job = {"linux": "Verify the one Linux build payload",
                    "msi": "Produce and verify private MSI",
                    "dmg": "macos"}
        cases = {
            "empty job list": lambda jobs, name: jobs.update(jobs=[]),
            "missing build job": lambda jobs, name: drop(jobs, LANE_JOBS[lane][0]),
            "missing lane job": drop,
            "missing control job": lambda jobs, name: drop(jobs, "admit"),
            "duplicate display name": duplicate,
            "failed": lambda jobs, name: job(jobs, name).update(conclusion="failure"),
            "cancelled": lambda jobs, name: job(jobs, name).update(
                conclusion="cancelled"),
            "skipped required job": lambda jobs, name: job(jobs, name).update(
                conclusion="skipped"),
            "still running": lambda jobs, name: job(jobs, name).update(
                status="in_progress", conclusion=None, completed_at=None),
            "no start time": lambda jobs, name: job(jobs, name).update(
                started_at=None),
            "no completion time": lambda jobs, name: job(jobs, name).update(
                completed_at=None),
            "ends before it starts": lambda jobs, name: job(jobs, name).update(
                started_at="2026-12-16T12:00:00Z"),
            "another run": lambda jobs, name: job(jobs, name).update(
                run_id=RUN_ID + 1),
            "second attempt": lambda jobs, name: job(jobs, name).update(
                run_attempt=2),
            "float attempt": lambda jobs, name: job(jobs, name).update(
                run_attempt=1.0),
            "boolean attempt": lambda jobs, name: job(jobs, name).update(
                run_attempt=True),
            "string run": lambda jobs, name: job(jobs, name).update(
                run_id=str(RUN_ID)),
            "another lane ran": lambda jobs, name: job(
                jobs, LANE_JOBS["msi" if lane != "msi" else "dmg"][0]).update(
                    conclusion="success", started_at="2026-12-16T10:00:00Z",
                    completed_at="2026-12-16T10:05:00Z"),
            "count differs": lambda jobs, name: jobs.update(
                total_count=jobs["total_count"] + 1),
        }
        for lane in ("linux", "msi", "dmg"):
            for label, mutate in cases.items():
                with self.subTest(lane=lane, case=label):
                    jobs = self.lane_jobs(lane)
                    mutate(jobs, lane_job[lane])
                    if label != "count differs":
                        jobs["total_count"] = len(jobs["jobs"])
                    self.install_jobs(jobs)
                    self.jobs_lane = lane
                    self.fresh_runner()
                    with self.assertRaisesRegex(rehearsal_evidence.Refused,
                                                "job"):
                        self.collect(lane)

    def test_refuses_a_required_job_with_inverted_times(self):
        jobs = self.lane_jobs("msi")
        row = next(row for row in jobs["jobs"]
                   if row["name"] == CALLER + "Produce and verify private MSI")
        row["started_at"] = "2026-12-18T07:47:15Z"
        row["completed_at"] = "2026-12-18T07:47:14Z"
        self.install_jobs(jobs)
        self.jobs_lane = "msi"
        with self.assertRaisesRegex(rehearsal_evidence.Refused,
                                    "release job time is invalid"):
            self.collect("msi")

    def test_refuses_a_required_job_missing_a_time(self):
        jobs = self.lane_jobs("msi")
        row = next(row for row in jobs["jobs"]
                   if row["name"] == CALLER + "Produce and verify private MSI")
        row["completed_at"] = None
        self.install_jobs(jobs)
        self.jobs_lane = "msi"
        with self.assertRaisesRegex(rehearsal_evidence.Refused,
                                    "did not complete with success and both times"):
            self.collect("msi")

    def test_refuses_an_unknown_job_that_ran_instead_of_the_lane(self):
        jobs = self.lane_jobs("msi")
        self.add_job(
            jobs, "Some other job", started_at="2026-12-18T07:40:00Z",
            completed_at="2026-12-18T07:40:01Z")
        self.install_jobs(jobs)
        self.jobs_lane = "msi"
        with self.assertRaisesRegex(rehearsal_evidence.Refused,
                                    "outside the rehearsal lane"):
            self.collect("msi")

    def test_cli_uses_fixed_error_categories_without_echoing_input(self):
        import contextlib
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            code = rehearsal_evidence.main(
                ["collect", "--token", TOKEN],
                environ={"INTCAD_REHEARSAL_EVIDENCE_TOKEN": TOKEN})
        self.assertEqual(code, 1)
        self.assertEqual(
            stderr.getvalue().strip(),
            rehearsal_evidence.REFUSED_MESSAGE + " invalid command line")
        self.assertNotIn(TOKEN, stderr.getvalue())

    def test_cli_prints_the_refusal_reason_after_the_fixed_message(self):
        import contextlib
        env = self.environment("linux")
        env.pop(rehearsal_evidence.TOKEN_ENV)
        stdout, stderr = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(stdout), \
                contextlib.redirect_stderr(stderr):
            code = rehearsal_evidence.main(["collect"], environ=env)
        self.assertEqual(code, 1)
        self.assertEqual(
            stderr.getvalue().strip(),
            rehearsal_evidence.REFUSED_MESSAGE
            + " missing rehearsal evidence token")
        self.assertEqual(stdout.getvalue(), "")

    def test_cli_producer_refusal_prints_only_the_fixed_category(self):
        import contextlib
        sentinel = "intcad-evidence-producer-refusal-sentinel"
        stdout, stderr = io.StringIO(), io.StringIO()
        with patch.object(rehearsal_evidence, "collect_from_environment",
                          side_effect=rehearsal_evidence.intake.producer.Refused(
                              sentinel)), \
                contextlib.redirect_stdout(stdout), \
                contextlib.redirect_stderr(stderr):
            code = rehearsal_evidence.main(
                ["collect"], environ={"INTCAD_REHEARSAL_EVIDENCE_TOKEN": TOKEN})
        self.assertEqual(code, 1)
        self.assertEqual(stdout.getvalue(), "")
        self.assertEqual(stderr.getvalue().strip(),
                         rehearsal_evidence.REFUSED_MESSAGE)
        self.assertNotIn(sentinel, stderr.getvalue())


if __name__ == "__main__":
    import unittest.mock
    unittest.main()
