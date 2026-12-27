"""Offline contract for binding a same-run lane to its built-in agent tree.

Every agent tree, smoke record and GitHub response is synthetic and built in
private temporary directories from the same small tool lock and folder fixtures
as the agent-tree and package-input tests. No test opens a network connection,
starts Node, executes candidate code, uploads or approves anything.
"""

from copy import deepcopy
from dataclasses import replace
import io
import json
from pathlib import Path
import unittest
from unittest.mock import patch
from zipfile import ZIP_STORED, ZipFile

import agent_inputs
import agent_tree
import package_inputs
import package_tools as tools
import release_admission
import test_agent_tree as agent_fixtures
import test_package_inputs as base
import test_package_tools as tool_fixtures


sha = base.sha
encode = base.encode
RUN_ID = base.RUN_ID

PLATFORMS = {
    "linux": "linux-x64",
    "msi": "windows-x64",
    "dmg": "macos-arm64",
}
TARGETS = {
    "linux": agent_fixtures.LINUX,
    "msi": agent_fixtures.WINDOWS,
    "dmg": agent_fixtures.MACOS,
}
AGENT_IDS = {"linux": 7501, "msi": 7502, "dmg": 7503}
SMOKE_IDS = {"msi": 7602, "dmg": 7603}
AGENT_JOB_NAMES = {
    "linux": ("Build, check and smoke the Linux agent",),
    "msi": ("Cross-build the Windows agent",
            "Smoke the Windows agent and probe its Visual C++ runtime"),
    "dmg": ("Cross-build the macOS agent", "Smoke the macOS agent"),
}
AGENT_SOURCE_FILES = {
    "desktop/packages/mastra-runtime/scripts/agent-smoke.mjs": b"// smoke\n",
    "desktop/packages/mastra-runtime/scripts/agent-package.mjs": b"// build\n",
    "desktop/packaging/windows/vc-runtime-files.json":
        agent_fixtures.RECEIPT_BYTES,
    "desktop/packaging/windows/VC-RUNTIME-NOTICE.txt": b"notice",
    "desktop/packaging/windows/VC-RUNTIME-TERMS.txt": b"terms",
}
WINDOWS_IMAGE = tools.HostImage(
    "windows-2025", "win25-vs2026", "20261201.1.0", "X64")
NATIVE_IMAGES = {"msi": WINDOWS_IMAGE, "dmg": tool_fixtures.SEQUOIA}


def tree_name(lane):
    return agent_tree.ARTIFACT_PREFIX + PLATFORMS[lane]


def smoke_name(lane):
    return "intcad-agent-smoke-" + PLATFORMS[lane]


class AgentFixture(base.SameRunFixture):
    """A same-run release whose selected lanes have real packed agent trees."""

    def setUp(self):
        super().setUp()
        patcher = patch.object(tools, "MIN_AGENT_FILES", 1)
        patcher.start()
        self.addCleanup(patcher.stop)
        rows = []
        for target, (name, program, runner) in agent_fixtures.NODES.items():
            raw = tool_fixtures.tar_bytes([
                (program, "file", agent_fixtures.node_bytes(target), 0o755),
            ])
            rows.append(tool_fixtures.entry(
                name, raw, "tar.xz", runner=runner,
                executable={"path": program,
                            "sha256": tool_fixtures.sha(
                                agent_fixtures.node_bytes(target))}))
        rows.append(tool_fixtures.runtime_row()[0])
        self.lock_raw = tool_fixtures.lock_bytes(rows)
        lock_path = self.directory / "fixture-agent-lock.json"
        lock_path.write_bytes(self.lock_raw)
        self.tools_lock = tools.load_tool_lock(lock_path)

        # The candidate export carries the runtime receipt the Windows tree
        # builder needs. Rebind the fixture's source, approval and control
        # commit to include these files and the control tool lock.
        for relative, raw in AGENT_SOURCE_FILES.items():
            path = self.source / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        base.git(self.source, "add", "-A")
        base.git(self.source, "commit", "-qm", "agent fixture candidate")
        self.source_revision = base.git(self.source, "rev-parse", "HEAD")
        self.source_tree = base.git(self.source, "rev-parse", "HEAD^{tree}")
        approval = self.good_approvals["approvals"][0]
        approval["source"]["revision"] = self.source_revision
        approval["source"]["tree"] = self.source_tree
        self.good_policy = self.policy_text().encode()
        self.approved = release_admission.approved_admission_from_bytes(
            encode(self.good_approvals), source_revision=self.source_revision)
        self.control_writes[agent_inputs.CONTROL_TOOL_LOCK] = self.lock_raw
        self.rebuild()
        for names in AGENT_JOB_NAMES.values():
            for name in names:
                self.jobs.append({
                    "id": 149700000000 + len(self.jobs) + 1,
                    "run_id": RUN_ID, "run_attempt": 1,
                    "head_sha": self.head_sha, "name": base.CALLER + name,
                    "status": "completed", "conclusion": "success",
                    "workflow_name": "Protected Client release qualification",
                })
        self._serial = 0
        self.agent_data = {}
        self.agent_locators = {}
        for lane in ("linux", "msi", "dmg"):
            self.install_agent(lane, self.make_tree(lane))
        self.agent_work = {}

    def next_path(self, label):
        self._serial += 1
        return self.directory / f"agent-{label}-{self._serial}"

    def expected_run(self):
        return {"runId": RUN_ID, "runAttempt": 1,
                "workflowSha": self.head_sha}

    def make_tree(self, lane, *, run="default", source_revision="default",
                  lock=None, tree_smoke=None, host_image="default",
                  mutate_record=None, target=None):
        target = TARGETS[lane] if target is None else target
        lock = self.tools_lock if lock is None else lock
        run = self.expected_run() if run == "default" else run
        source_revision = (self.source_revision
                           if source_revision == "default" else source_revision)
        host_image = (agent_fixtures.fixtures.JAMMY
                      if host_image == "default" else host_image)
        build = self.next_path("build")
        root = build / "mastra-agent"
        for relative, (raw, mode) in agent_fixtures.tree_files(target).items():
            path = root / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
            path.chmod(mode)
        inventory = tools._inventory(root)
        manifest_raw = (root / "agent.json").read_bytes()
        log = build / "check.log"
        log.write_bytes(b"check\n")
        check = {"status": "PASS", "log": log, "logSha256": sha(b"check\n"),
                 "report": {"status": "ok", "problemCount": 0,
                            "target": target, "files": len(inventory)}}
        if tree_smoke is not None:
            smoke = tree_smoke
        elif lane == "linux":
            smoke_log = build / "smoke.log"
            smoke_log.write_bytes(b"smoke\n")
            smoke = {"status": "PASS",
                     "summary": {"summary": "all passed", "cases": 28},
                     "log": smoke_log, "logSha256": sha(b"smoke\n")}
        else:
            smoke = {"status": "NOT_RUN",
                     "reason": "the target is not this host",
                     "log": None, "logSha256": None}
        agent = tools.AgentBuild(
            target=target, root=root, agent_json=json.loads(manifest_raw),
            agent_json_sha256=sha(manifest_raw), inventory=inventory,
            file_count=len(inventory), check=check, smoke=smoke,
            host_image=host_image,
        )
        handoff = agent_tree.pack_tree(
            agent, self.next_path("handoff"), tools=lock, source=self.source,
            source_revision=source_revision, run=run,
        )
        raw_record = handoff.record.read_bytes()
        if mutate_record is not None:
            document = json.loads(raw_record)
            mutate_record(document)
            raw_record = (json.dumps(document, sort_keys=True, indent=1)
                          + "\n").encode("ascii")
            handoff.record.write_bytes(raw_record)
            handoff = replace(handoff, record_sha256=sha(raw_record))
        archive_bytes = handoff.archive.read_bytes()
        outer = io.BytesIO()
        with ZipFile(outer, "w", ZIP_STORED) as upload:
            upload.writestr(agent_tree.RECORD_NAME, raw_record)
            upload.writestr(agent_tree.ARCHIVE_NAME, archive_bytes)
        return {
            "artifact": outer.getvalue(), "archive": archive_bytes,
            "record": raw_record, "tree_sha256": handoff.tree_sha256,
            "record_sha256": handoff.record_sha256, "agent": agent,
            "target": target,
        }

    def windows_runtime_evidence(self, loaded=None):
        loaded = agent_fixtures.RUNTIMES[0] if loaded is None else loaded
        root = "C:\\r2\\ws\\p"
        shared = [
            "C:\\Windows\\System32\\ntdll.dll",
            root + "\\node.exe",
            root + "\\node_modules\\@libsql\\win32-x64-msvc\\index.node",
            root + "\\" + loaded.replace("/", "\\"),
        ]
        runtime = tools.check_vc_runtime_loaded(
            {"libsql": True, "astGrep": True, "sharedObjects": shared},
            root, tool_fixtures.RECEIPT)
        runtime["sha256"] = tool_fixtures.sha(agent_fixtures.DLL)
        return runtime

    def make_smoke(self, lane, tree, *, run="default", target="default",
                   tree_sha=None, record_sha=None, image="default",
                   mutate=None):
        target = tree["target"] if target == "default" else target
        run = self.expected_run() if run == "default" else run
        tree_sha = tree["tree_sha256"] if tree_sha is None else tree_sha
        record_sha = (tree["record_sha256"]
                      if record_sha is None else record_sha)
        image = NATIVE_IMAGES[lane] if image == "default" else image
        build = self.next_path("smoke")
        build.mkdir(parents=True)
        log = build / "smoke.log"
        log.write_bytes(b"smoke\n")
        smoke = {"status": "PASS",
                 "summary": {"summary": "all passed", "cases": 28},
                 "log": log, "logSha256": sha(b"smoke\n")}
        if target == tools.WINDOWS_TARGET:
            smoke["vcRuntime"] = self.windows_runtime_evidence()
        smoked = replace(tree["agent"], target=target, smoke=smoke)
        raw = agent_tree.smoke_record(
            smoked, tree_sha256=tree_sha, record_sha256=record_sha, run=run,
            image=image,
        )
        if mutate is not None:
            document = json.loads(raw)
            mutate(document)
            raw = (json.dumps(document, sort_keys=True, indent=1)
                   + "\n").encode("ascii")
        return raw

    def install_agent(self, lane, tree, *, smoke_raw=None):
        self.replace(tree_name(lane), AGENT_IDS[lane], tree["artifact"])
        agent_locator = {
            "artifact_id": str(AGENT_IDS[lane]),
            "artifact_digest": sha(tree["artifact"]),
            "tree_sha256": tree["tree_sha256"],
            "record_sha256": tree["record_sha256"],
        }
        if lane == "linux":
            self.agent_locators[lane] = {"agent": agent_locator}
            self.agent_data[lane] = {"tree": tree, "smoke_raw": None}
            return
        if smoke_raw is None:
            smoke_raw = self.make_smoke(lane, tree)
        smoke_zip = base.archive({agent_tree.SMOKE_RECORD_NAME: smoke_raw})
        self.replace(smoke_name(lane), SMOKE_IDS[lane], smoke_zip)
        self.agent_locators[lane] = {
            "agent": agent_locator,
            "smoke": {
                "artifact_id": str(SMOKE_IDS[lane]),
                "artifact_digest": sha(smoke_zip),
                "tree_sha256": tree["tree_sha256"],
                "smoke_sha256": sha(smoke_raw),
            },
        }
        self.agent_data[lane] = {"tree": tree, "smoke_raw": smoke_raw}

    def mutate_smoke(self, lane, apply):
        tree = self.agent_data[lane]["tree"]
        document = json.loads(self.agent_data[lane]["smoke_raw"])
        apply(document)
        raw = (json.dumps(document, sort_keys=True, indent=1)
               + "\n").encode("ascii")
        self.install_agent(lane, tree, smoke_raw=raw)

    def load_agent(self, lane, *, locators=None, routes=None, lane_inputs=None,
                   work=None, repository="default", trusted_control_sha=None,
                   now=base.NOW, **kwargs):
        if lane_inputs is None:
            lane_inputs = self.load_inputs(lane)
        if work is None:
            work = self.next_path(f"load-{lane}")
        reader = base.FakeReader(self.routes() if routes is None else routes)
        if locators is None:
            locators = deepcopy(self.agent_locators[lane])
        repository = self.source if repository == "default" else repository
        result = agent_inputs.load_agent_inputs(
            lane_inputs, reader, work, control=self.control,
            trusted_control_sha=(self.head_sha if trusted_control_sha is None
                                 else trusted_control_sha),
            locators=locators, repository=repository, now=now, **kwargs,
        )
        self.agent_work[lane] = work
        return result

    def routes_with_listing(self, records):
        routes = self.routes()
        route = (f"{self.prefix()}/runs/{RUN_ID}/artifacts"
                 "?per_page=100&page=1")
        routes[route] = encode({"total_count": len(records),
                                "artifacts": records})
        return routes


class LoadAgentInputsTests(AgentFixture):
    def test_linux_agent_inputs_load_from_in_tree_smoke(self):
        lane = self.load_inputs("linux")
        result = self.load_agent("linux", lane_inputs=lane)
        self.assertIsInstance(result, agent_inputs.AgentInputs)
        self.assertEqual((result.lane, result.platform, result.target),
                         ("linux", "linux-x64", agent_fixtures.LINUX))
        self.assertIs(result.shared, lane.shared)
        tree = self.agent_data["linux"]["tree"]
        self.assertEqual(result.tree_sha256, tree["tree_sha256"])
        self.assertEqual(result.record_sha256, tree["record_sha256"])
        self.assertIsNone(result.smoke_artifact)
        self.assertIsNone(result.smoke_sha256)
        self.assertEqual(result.tree_artifact, package_inputs.ArtifactPin(
            name=tree_name("linux"), artifact_id=AGENT_IDS["linux"],
            digest=sha(tree["artifact"]), size=len(tree["artifact"]),
        ))
        self.assertEqual(result.agent.target, agent_fixtures.LINUX)
        self.assertEqual(result.agent.file_count, len(result.agent.inventory))
        self.assertEqual(result.agent.check["status"], "PASS")
        self.assertEqual(result.agent.smoke["status"], "PASS")
        self.assertIs(result.agent.smoke["selfAttested"], True)
        self.assertEqual(tools._inventory(result.agent.root),
                         result.agent.inventory)
        work = self.agent_work["linux"]
        self.assertEqual(work.stat().st_mode & 0o777, 0o700)
        self.assertEqual((work / "agent-tree-artifact.zip").read_bytes(),
                         tree["artifact"])

    def test_msi_agent_inputs_need_separate_smoke_and_runtime_plan(self):
        lane = self.load_inputs("msi")
        result = self.load_agent("msi", lane_inputs=lane)
        self.assertEqual((result.lane, result.platform, result.target),
                         ("msi", "windows-x64", agent_fixtures.WINDOWS))
        self.assertIs(result.shared, lane.shared)
        tree = self.agent_data["msi"]["tree"]
        self.assertEqual(result.tree_artifact.name, tree_name("msi"))
        self.assertEqual(result.tree_artifact.artifact_id, AGENT_IDS["msi"])
        self.assertEqual(result.tree_artifact.digest, sha(tree["artifact"]))
        self.assertEqual(result.smoke_artifact.name, smoke_name("msi"))
        self.assertEqual(result.smoke_artifact.artifact_id, SMOKE_IDS["msi"])
        self.assertEqual(result.smoke_sha256,
                         self.agent_locators["msi"]["smoke"]["smoke_sha256"])
        self.assertEqual(result.agent.target, agent_fixtures.WINDOWS)
        self.assertEqual(result.agent.smoke["status"], "PASS")
        self.assertEqual(result.agent.smoke["vcRuntime"]["status"], "PASS")
        self.assertIs(result.agent.smoke["selfAttested"], True)
        runtime = ("node_modules/@libsql/win32-x64-msvc/"
                   "VCRUNTIME140.dll")
        self.assertEqual(
            (result.agent.root / runtime).read_bytes(), agent_fixtures.DLL)
        self.assertTrue((self.agent_work["msi"] / "candidate").is_dir())

    def test_dmg_agent_inputs_need_separate_macos_image_smoke(self):
        result = self.load_agent("dmg")
        self.assertEqual((result.lane, result.platform, result.target),
                         ("dmg", "macos-arm64", agent_fixtures.MACOS))
        self.assertEqual(result.smoke_artifact.name, smoke_name("dmg"))
        self.assertEqual(result.agent.target, agent_fixtures.MACOS)
        self.assertEqual(result.agent.smoke["status"], "PASS")
        self.assertIs(result.agent.smoke["selfAttested"], True)
        self.assertFalse((self.agent_work["dmg"] / "candidate").exists())

    def test_wrong_ids_digests_and_downloaded_bytes_are_refused(self):
        for lane in ("linux", "msi", "dmg"):
            cases = [
                ("agent_id", lambda loc: loc["agent"].__setitem__(
                    "artifact_id", str(AGENT_IDS[lane] + 1))),
                ("agent_digest", lambda loc: loc["agent"].__setitem__(
                    "artifact_digest", "sha256:" + "0" * 64)),
                ("tree_digest", lambda loc: loc["agent"].__setitem__(
                    "tree_sha256", "sha256:" + "1" * 64)),
                ("record_digest", lambda loc: loc["agent"].__setitem__(
                    "record_sha256", "sha256:" + "2" * 64)),
            ]
            if lane != "linux":
                cases += [
                    ("smoke_id", lambda loc: loc["smoke"].__setitem__(
                        "artifact_id", str(SMOKE_IDS[lane] + 1))),
                    ("smoke_digest", lambda loc: loc["smoke"].__setitem__(
                        "artifact_digest", "sha256:" + "3" * 64)),
                    ("smoke_tree", lambda loc: loc["smoke"].__setitem__(
                        "tree_sha256", "sha256:" + "4" * 64)),
                    ("smoke_record_digest", lambda loc: loc["smoke"].__setitem__(
                        "smoke_sha256", "sha256:" + "5" * 64)),
                ]
            for label, change in cases:
                with self.subTest(lane=lane, label=label):
                    locators = deepcopy(self.agent_locators[lane])
                    change(locators)
                    with self.refusal():
                        self.load_agent(lane, locators=locators)
        for lane in ("linux", "msi"):
            with self.subTest(lane=lane, label="artifact bytes differ"):
                name = tree_name(lane)
                self.blobs[name] = b"not the uploaded bytes"
                with self.refusal():
                    self.load_agent(lane)

    def test_duplicate_missing_expired_and_foreign_agent_artifacts_are_refused(self):
        tree = self.agent_data["linux"]["tree"]
        record = self.records[tree_name("linux")]
        duplicate = self.routes_with_listing(
            [*self.records.values(), deepcopy(record)])
        with self.refusal():
            self.load_agent("linux", routes=duplicate)

        missing_records = {name: value for name, value in self.records.items()
                           if name != tree_name("linux")}
        missing_routes = self.routes_with_listing(list(missing_records.values()))
        with self.refusal():
            self.load_agent("linux", routes=missing_routes)

        expired = deepcopy(record)
        expired["expired"] = True
        with self.refusal():
            self.load_agent(
                "linux",
                routes=self.routes_with_listing([
                    expired if name == tree_name("linux") else value
                    for name, value in self.records.items()]),
            )
        self.records[tree_name("linux")]["expires_at"] = "2026-12-15T12:00:00Z"
        with self.refusal():
            self.load_agent("linux")
        self.records[tree_name("linux")]["expires_at"] = base.EXPIRES
        self.records[tree_name("linux")]["workflow_run"]["head_sha"] = "f" * 40
        with self.refusal():
            self.load_agent("linux")

    def test_relevant_agent_jobs_must_have_succeeded(self):
        for lane, job_name in (
            ("linux", "Build, check and smoke the Linux agent"),
            ("msi", "Smoke the Windows agent and probe its Visual C++ runtime"),
            ("dmg", "Cross-build the macOS agent"),
        ):
            with self.subTest(lane=lane, label="failed"):
                self.setUp()
                job = next(row for row in self.jobs
                           if row["name"] == base.CALLER + job_name)
                job["conclusion"] = "failure"
                with self.refusal():
                    self.load_agent(lane)
            with self.subTest(lane=lane, label="foreign run"):
                self.setUp()
                job = next(row for row in self.jobs
                           if row["name"] == base.CALLER + job_name)
                job["run_id"] = RUN_ID + 1
                with self.refusal():
                    self.load_agent(lane)
            with self.subTest(lane=lane, label="missing"):
                self.setUp()
                self.jobs[:] = [row for row in self.jobs
                                if row["name"] != base.CALLER + job_name]
                with self.refusal():
                    self.load_agent(lane)

    def test_tree_record_run_source_and_reference_only_identities_are_refused(self):
        lane = "linux"
        for label, change in (
            ("run id", lambda doc: doc["run"].__setitem__("runId", RUN_ID + 1)),
            ("attempt", lambda doc: doc["run"].__setitem__("runAttempt", 2)),
            ("workflow sha", lambda doc: doc["run"].__setitem__(
                "workflowSha", "f" * 40)),
            ("null run", lambda doc: doc.__setitem__("run", None)),
            ("source revision", lambda doc: doc.__setitem__(
                "sourceRevision", "f" * 40)),
            ("null source revision", lambda doc: doc.__setitem__(
                "sourceRevision", None)),
            ("lowercase tool lock", lambda doc: doc.__setitem__(
                "toolLockSha256", "sha256:" + "0" * 64)),
            ("null host image", lambda doc: doc.__setitem__(
                "hostImage", None)),
            ("reference host", lambda doc: doc.__setitem__(
                "hostImage", {
                    "runner": None, "imageOS": None,
                    "imageVersion": None, "architecture": None})),
            ("wrong target", lambda doc: doc.__setitem__(
                "target", agent_fixtures.MACOS)),
        ):
            with self.subTest(label=label):
                self.setUp()
                tree = self.make_tree(lane, mutate_record=change)
                self.install_agent(lane, tree)
                with self.refusal():
                    self.load_agent(lane)

    def test_reference_only_tree_source_and_run_are_refused(self):
        for label, options in (
            ("run", {"run": None}),
            ("source", {"source_revision": None}),
            ("host image", {"host_image": None}),
            ("reference host image", {
                "host_image": tools.REFERENCE_HOST}),
        ):
            with self.subTest(label=label):
                self.setUp()
                tree = self.make_tree("linux", **options)
                self.install_agent("linux", tree)
                with self.refusal():
                    self.load_agent("linux")

    def test_tree_must_use_the_tool_lock_from_the_trusted_control_commit(self):
        alternate = json.loads(self.lock_raw)
        alternate["tools"][0]["version"] = "22.23.5"
        alt_path = self.directory / "alternate-lock.json"
        alt_path.write_bytes(json.dumps(alternate).encode())
        alt_lock = tools.load_tool_lock(alt_path)
        self.assertNotEqual(alt_lock.sha256, self.tools_lock.sha256)
        tree = self.make_tree("linux", lock=alt_lock)
        self.install_agent("linux", tree)
        with self.refusal():
            self.load_agent("linux")

    def test_control_tool_lock_comes_from_the_committed_blob_not_the_worktree(self):
        control_lock = self.control / agent_inputs.CONTROL_TOOL_LOCK
        control_lock.write_bytes(b"{}")
        result = self.load_agent("linux")
        self.assertEqual(result.tree_sha256,
                         self.agent_data["linux"]["tree"]["tree_sha256"])

    def test_missing_control_tool_lock_is_refused(self):
        self.control_removed.add(agent_inputs.CONTROL_TOOL_LOCK)
        self.rebuild()
        for names in AGENT_JOB_NAMES.values():
            for name in names:
                self.jobs.append({
                    "id": 149700000000 + len(self.jobs) + 1,
                    "run_id": RUN_ID, "run_attempt": 1,
                    "head_sha": self.head_sha, "name": base.CALLER + name,
                    "status": "completed", "conclusion": "success",
                    "workflow_name": "Protected Client release qualification",
                })
        for lane in ("linux", "msi", "dmg"):
            self.install_agent(lane, self.make_tree(lane))
        with self.refusal():
            self.load_agent("linux")

    def test_linux_requires_in_tree_pass(self):
        tree = self.make_tree("linux", tree_smoke={
            "status": "NOT_RUN", "reason": "fixture did not smoke",
            "log": None, "logSha256": None})
        self.install_agent("linux", tree)
        with self.refusal():
            self.load_agent("linux")

    def test_native_smoke_must_pass_and_match_tree_run_and_image(self):
        lane = "msi"
        for label, change in (
            ("failed", lambda doc: doc["smoke"].__setitem__("status", "FAIL")),
            ("not run", lambda doc: doc["smoke"].__setitem__("status", "NOT_RUN")),
            ("run id", lambda doc: doc["run"].__setitem__("runId", RUN_ID + 1)),
            ("attempt", lambda doc: doc["run"].__setitem__("runAttempt", 2)),
            ("workflow sha", lambda doc: doc["run"].__setitem__(
                "workflowSha", "f" * 40)),
            ("null run", lambda doc: doc.__setitem__("run", None)),
            ("other target", lambda doc: doc.__setitem__(
                "target", agent_fixtures.MACOS)),
            ("other tree", lambda doc: doc.__setitem__(
                "treeSha256", "sha256:" + "6" * 64)),
            ("other record", lambda doc: doc.__setitem__(
                "recordSha256", "sha256:" + "7" * 64)),
            ("no image", lambda doc: doc.__setitem__("hostImage", None)),
            ("other runner", lambda doc: doc.__setitem__("hostImage", {
                "runner": "ubuntu-22.04", "imageOS": "ubuntu22",
                "imageVersion": "20261207.1.0", "architecture": "X64"})),
            ("other image os", lambda doc: doc["hostImage"].__setitem__(
                "imageOS", "macos15")),
            ("old windows image os", lambda doc: doc["hostImage"].__setitem__(
                "imageOS", "win25")),
            ("odd windows image os", lambda doc: doc["hostImage"].__setitem__(
                "imageOS", "WIN25-vs2026")),
            ("other architecture", lambda doc: doc["hostImage"].__setitem__(
                "architecture", "ARM64")),
            ("no image version", lambda doc: doc["hostImage"].__setitem__(
                "imageVersion", None)),
            ("missing vc runtime", lambda doc: doc["smoke"].pop("vcRuntime")),
        ):
            with self.subTest(label=label):
                self.setUp()
                self.mutate_smoke(lane, change)
                with self.refusal():
                    self.load_agent(lane)

    def test_windows_smoke_runtime_evidence_accepts_planned_copies(self):
        targets = list(agent_fixtures.RUNTIMES)
        self.assertEqual(len(targets), 2)
        tree = self.agent_data["msi"]["tree"]
        for loaded in ([targets[0]], [targets[1]], targets):
            with self.subTest(loaded=loaded):
                raw = self.make_smoke(
                    "msi", tree,
                    mutate=lambda doc, loaded=loaded: doc["smoke"][
                        "vcRuntime"].__setitem__("loaded", list(loaded)))
                self.install_agent("msi", tree, smoke_raw=raw)
                result = self.load_agent("msi")
                self.assertIs(result.agent.smoke["selfAttested"], True)
                self.assertEqual(set(result.agent.smoke["vcRuntime"]["loaded"]),
                                 set(loaded))
                self.assertEqual(result.agent.smoke["vcRuntime"]["sha256"],
                                 tool_fixtures.sha(agent_fixtures.DLL))

    def test_windows_smoke_runtime_evidence_must_match_plan_and_measured_dll(self):
        lane = "msi"
        targets = agent_fixtures.RUNTIMES
        cases = (
            ("unplanned path", lambda doc: doc["smoke"]["vcRuntime"].__setitem__(
                "loaded", ["VCRUNTIME140.dll"]),
             "outside the reviewed plan"),
            ("unplanned nested path", lambda doc: doc["smoke"][
                "vcRuntime"].__setitem__(
                    "loaded", ["node_modules/evil/VCRUNTIME140.dll"]),
             "outside the reviewed plan"),
            ("backslash path", lambda doc: doc["smoke"]["vcRuntime"].__setitem__(
                "loaded", [targets[0].replace("/", "\\")]),
             "outside the reviewed plan"),
            ("noncanonical case", lambda doc: doc["smoke"][
                "vcRuntime"].__setitem__("loaded", [targets[0].lower()]),
             "outside the reviewed plan"),
            ("duplicate path", lambda doc: doc["smoke"]["vcRuntime"].__setitem__(
                "loaded", [targets[0], targets[0]]), "more than once"),
            ("empty loaded", lambda doc: doc["smoke"]["vcRuntime"].__setitem__(
                "loaded", []), None),
            ("wrong digest", lambda doc: doc["smoke"]["vcRuntime"].__setitem__(
                "sha256", "sha256:" + "1" * 64), "digest"),
            ("null digest", lambda doc: doc["smoke"]["vcRuntime"].__setitem__(
                "sha256", None), "digest"),
            ("missing digest", lambda doc: doc["smoke"][
                "vcRuntime"].pop("sha256"), None),
            ("wrong status", lambda doc: doc["smoke"]["vcRuntime"].__setitem__(
                "status", "FAIL"), None),
            ("missing vc runtime", lambda doc: doc["smoke"].pop("vcRuntime"),
             None),
        )
        for label, change, message in cases:
            with self.subTest(label=label):
                self.setUp()
                self.mutate_smoke(lane, change)
                if message is None:
                    with self.refusal():
                        self.load_agent(lane)
                else:
                    with self.assertRaisesRegex(package_inputs.Refused,
                                                message):
                        self.load_agent(lane)

    def test_native_smoke_locators_and_artifacts_are_required(self):
        locators = deepcopy(self.agent_locators["msi"])
        del locators["smoke"]
        with self.refusal():
            self.load_agent("msi", locators=locators)
        locators = deepcopy(self.agent_locators["linux"])
        locators["smoke"] = deepcopy(self.agent_locators["msi"]["smoke"])
        with self.refusal():
            self.load_agent("linux", locators=locators)
        locators = deepcopy(self.agent_locators["dmg"])
        locators["smoke"]["tree_sha256"] = "sha256:" + "8" * 64
        with self.refusal():
            self.load_agent("dmg", locators=locators)
        missing = {name: value for name, value in self.records.items()
                   if name != smoke_name("dmg")}
        with self.refusal():
            self.load_agent("dmg", routes=self.routes_with_listing(
                list(missing.values())))
        valid_smoke = self.agent_data["dmg"]["smoke_raw"]
        bad_zip = base.archive({
            agent_tree.SMOKE_RECORD_NAME: valid_smoke, "extra": b"x"})
        self.replace(smoke_name("dmg"), SMOKE_IDS["dmg"], bad_zip)
        self.agent_locators["dmg"]["smoke"]["artifact_digest"] = sha(bad_zip)
        with self.assertRaisesRegex(package_inputs.Refused,
                                    "artifact ZIP member set mismatch"):
            self.load_agent("dmg")

    def test_wrong_lane_trusted_sha_or_shared_identity_is_refused(self):
        lane = self.load_inputs("linux")
        with self.refusal():
            self.load_agent("linux", lane_inputs={})
        with self.refusal():
            self.load_agent("linux", lane_inputs=lane,
                            trusted_control_sha="f" * 40)
        bad = replace(lane, shared=replace(
            lane.shared, binding=lane.shared.binding | {"runId": RUN_ID + 1}))
        with self.refusal():
            self.load_agent("linux", lane_inputs=bad)
        bad = replace(lane, shared=replace(
            lane.shared, binding=lane.shared.binding | {
                "sourceRevision": "f" * 40}))
        with self.refusal():
            self.load_agent("linux", lane_inputs=bad)
        bad = replace(lane, shared=replace(lane.shared, run_attempt=2))
        with self.refusal():
            self.load_agent("linux", lane_inputs=bad)
        native = self.load_inputs("msi")
        bad = replace(native, kind="linux")
        with self.refusal():
            self.load_agent("linux", lane_inputs=bad)

    def test_windows_runtime_plan_requires_reverified_committed_export(self):
        with self.refusal():
            self.load_agent("msi", repository=None)
        # An uncommitted edit of the candidate runtime receipt is ignored by
        # export_candidate; the committed admitted tree is used.
        receipt = (self.source / "desktop/packaging/windows/"
                   "vc-runtime-files.json")
        receipt.write_bytes(b"{}")
        result = self.load_agent("msi")
        self.assertEqual(result.agent.target, agent_fixtures.WINDOWS)

        real = package_inputs.read_candidate
        calls = []

        def checked(source, release, *args, **kwargs):
            calls.append(source)
            return real(source, release, *args, **kwargs)

        with patch.object(package_inputs, "read_candidate", checked):
            self.load_agent("msi")
        self.assertEqual(len(calls), 1)

    def test_run_must_remain_in_progress_and_unchanged(self):
        run_route = f"{self.prefix()}/runs/{RUN_ID}"
        for label, changed in (
                ("completed", self.run | {"status": "completed",
                                           "conclusion": "success"}),
                ("failed", self.run | {"status": "completed",
                                        "conclusion": "failure"}),
                ("attempt", self.run | {"run_attempt": 2}),
                ("head", self.run | {"head_sha": "f" * 40})):
            with self.subTest(label=label):
                self.setUp()
                routes = self.routes()
                routes[run_route] = [encode(self.run), encode(changed)]
                with self.refusal():
                    self.load_agent("linux", routes=routes)

    def test_agent_end_recheck_retries_a_transient_pending_status(self):
        run_route = f"{self.prefix()}/runs/{RUN_ID}"
        for status in ("queued", "requested", "waiting", "pending"):
            with self.subTest(status=status):
                self.setUp()
                lane_inputs = self.load_inputs("linux")
                routes = self.routes()
                pending = self.run | {"status": status, "conclusion": None}
                routes[run_route] = [
                    encode(self.run), encode(pending), encode(self.run)]
                reader = base.FakeReader(routes)
                with patch.object(
                        package_inputs, "RUN_STATUS_RETRY_DELAYS",
                        (0.0,), create=True):
                    result = agent_inputs.load_agent_inputs(
                        lane_inputs, reader, self.next_path("guard-end"),
                        control=self.control,
                        trusted_control_sha=self.head_sha,
                        locators=deepcopy(self.agent_locators["linux"]),
                        repository=self.source, now=base.NOW)
                self.assertEqual(result.lane, "linux")
                self.assertEqual(reader.requests.count(run_route), 3)

    def test_agent_run_guard_retry_exhaustion_refuses(self):
        run_route = f"{self.prefix()}/runs/{RUN_ID}"
        lane_inputs = self.load_inputs("linux")
        routes = self.routes()
        routes[run_route] = encode(
            self.run | {"status": "queued", "conclusion": None})
        reader = base.FakeReader(routes)
        with patch.object(package_inputs, "RUN_STATUS_RETRY_DELAYS",
                          (0.0, 0.0), create=True):
            with self.assertRaisesRegex(
                    package_inputs.Refused, "release run is not in progress"):
                agent_inputs.load_agent_inputs(
                    lane_inputs, reader, self.next_path("guard-exhaust"),
                    control=self.control, trusted_control_sha=self.head_sha,
                    locators=deepcopy(self.agent_locators["linux"]),
                    repository=self.source, now=base.NOW)
        self.assertEqual(reader.requests.count(run_route), 3)

    def test_agent_run_guard_refuses_terminal_concluded_unknown_or_malformed_immediately(self):
        run_route = f"{self.prefix()}/runs/{RUN_ID}"
        cases = (
            ("terminal", self.run | {"status": "completed",
                                     "conclusion": None}),
            ("concluded pending", self.run | {"status": "queued",
                                              "conclusion": "success"}),
            ("concluded in-progress", self.run | {
                "status": "in_progress", "conclusion": "failure"}),
            ("unknown", self.run | {"status": "mystery", "conclusion": None}),
            ("missing status", {key: value for key, value in self.run.items()
                                if key != "status"}),
            ("identity attempt", self.run | {"run_attempt": 2}),
            ("identity head", self.run | {"head_sha": "f" * 40}),
            ("malformed json", b"{"),
            ("malformed type", encode([])),
        )
        for label, response in cases:
            with self.subTest(label=label):
                self.setUp()
                lane_inputs = self.load_inputs("linux")
                routes = self.routes()
                routes[run_route] = (
                    encode(response) if isinstance(response, dict) else response)
                reader = base.FakeReader(routes)
                with patch.object(package_inputs, "RUN_STATUS_RETRY_DELAYS",
                                  (0.0, 0.0), create=True):
                    with self.assertRaises(package_inputs.Refused):
                        agent_inputs.load_agent_inputs(
                            lane_inputs, reader, self.next_path("guard-now"),
                            control=self.control,
                            trusted_control_sha=self.head_sha,
                            locators=deepcopy(self.agent_locators["linux"]),
                            repository=self.source, now=base.NOW)
                self.assertEqual(reader.requests.count(run_route), 1)


class CandidateContextTests(AgentFixture):
    def export_read(self, release, destination):
        package_inputs.export_candidate(self.source, release, destination)
        return package_inputs.read_candidate(destination, release)

    def test_export_and_read_accept_the_verified_shared_context(self):
        linux = self.load_inputs("linux")
        native = self.load_inputs("msi")
        for index, release in enumerate((
                linux, native, linux.shared, native.shared)):
            with self.subTest(index=index, kind=type(release).__name__):
                destination = self.next_path(f"export-{index}")
                candidate = self.export_read(release, destination)
                self.assertEqual(candidate.tree,
                                 self.binding["sourceTree"])
                self.assertEqual(candidate.root, destination)

    def test_export_and_read_still_refuse_wrong_context_and_checks(self):
        linux = self.load_inputs("linux")
        for index, bad in enumerate(({}, object(), None)):
            with self.subTest(index=index), self.assertRaisesRegex(
                    package_inputs.Refused, "invalid release inputs"):
                package_inputs.export_candidate(
                    self.source, bad, self.next_path(f"bad-export-{index}"))
            with self.subTest(index=index), self.assertRaisesRegex(
                    package_inputs.Refused, "invalid release inputs"):
                package_inputs.read_candidate(self.directory, bad)
        drifted = replace(
            linux.shared,
            binding=linux.shared.binding | {"sourceRevision": "9" * 40})
        with self.assertRaisesRegex(package_inputs.Refused,
                                    "candidate commit"):
            package_inputs.export_candidate(
                self.source, drifted, self.next_path("wrong-commit"))
        destination = self.next_path("export-tamper")
        package_inputs.export_candidate(self.source, linux.shared, destination)
        (destination / "desktop/Cargo.toml").write_bytes(b"tampered\n")
        with self.assertRaisesRegex(package_inputs.Refused,
                                    "differs from the admitted"):
            package_inputs.read_candidate(destination, linux.shared)



if __name__ == "__main__":
    unittest.main()
