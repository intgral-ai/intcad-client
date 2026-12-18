"""Offline contract for per-lane assembly from the same-run lane and agent.

The lane and agent are produced by the real T7a (`package_inputs.load_inputs`)
and T7.2 (`agent_inputs.load_agent_inputs`) loaders from private synthetic
same-run fixtures. Every packaging tool is one of the existing offline fixture
kits. Apple's ``hdiutil`` and ``codesign`` are explicitly simulated fixture
files and stand-ins: no Apple binary, macOS host, signing identity, network
connection, candidate program or installer is executed or measured here.
"""

from copy import deepcopy
import dataclasses
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import stat
import sys
import tarfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from zipfile import ZipFile

SCRIPTS = str(Path(__file__).resolve().parents[1] / "scripts")
if SCRIPTS not in sys.path:
    sys.path.append(SCRIPTS)
import build_info_fixture as info  # noqa: E402
import agent_inputs
import flatpak_git as git_module
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import native_package_readback as native
import native_package_workflow as workflow
import package_assemble as assemble_module
import package_assemble_fanout as fanout_module
import package_assemble_native as native_assemble
import package_inputs
import package_tools as tools
import release_admission
import test_agent_inputs as agent_fixture
import test_agent_tree as agent_tree_fixture
from test_native_package_readback import CodesignStandIn
from test_package_assemble import (
    LINUX, NOTICES, SOURCE_FILES, TOOL_BYTES, lock_entries, sha, write_tree,
)
from test_package_assemble_fanout import recipe as fanout_recipe, tar_gz
from test_package_assemble_native import (
    CONTEXT, NATIVE_SOURCES, WIX_PACKAGE, EXTENSIONS,
)
from test_package_inputs import (
    RUN_ID, FakeReader, archive, encode, git,
)
from test_package_tools import (
    DISPLAY, JAMMY, SEQUOIA, Opener, apple_row, entry, lock_bytes, system_row,
)

AGENT_SOURCE = agent_fixture.AGENT_SOURCE_FILES
PACKAGING_SOURCES = {
    **{path: raw for path, raw in SOURCE_FILES.items()},
    "desktop/packaging/linux/nfpm.yaml": fanout_recipe(),
    **{path: raw for path, raw in NATIVE_SOURCES.items()
       if path not in AGENT_SOURCE},
}
MACHO = b"\xcf\xfa\xed\xfe"
WINDOWS = "x86_64-pc-windows-msvc"
MACOS = "aarch64-apple-darwin"
FANOUT = ("arch", "flatpak")
GIT_TREE = {
    "bin/git": (b"\x7fELF fixture git\n", "0755"),
    "libexec/git-core/git-upload-pack": (b"\x7fELF fixture git\n", "0755"),
    "libexec/git-core/git-remote-https": (b"\x7fELF remote\n", "0755"),
    "share/git-core/templates/description": (b"Unnamed repository\n", "0644"),
    "share/doc/intcad/GIT-COPYING.txt": (b"GPL v2\n", "0644"),
}


class SameRunAssemblyFixture(agent_fixture.AgentFixture):
    """One complete same-run release with real lane and agent loader results."""

    def setUp(self):
        original = dict(agent_fixture.AGENT_SOURCE_FILES)
        real_node = agent_tree_fixture.node_bytes
        explicit_apple = {}

        def node_bytes(target):
            raw = real_node(target)
            # The DMG lane's sealing-target check only needs a Mach-O magic.
            return MACHO + raw if target == MACOS else raw

        node_patch = patch.object(
            agent_tree_fixture, "node_bytes", node_bytes)
        node_patch.start()
        self.addCleanup(node_patch.stop)
        real_tree_files = agent_tree_fixture.tree_files

        def tree_files(target):
            files = dict(real_tree_files(target))
            if target == agent_tree_fixture.LINUX:
                raw, mode = files["agent.json"]
                manifest = json.loads(raw)
                manifest["node"] = "22.23.4"
                files["agent.json"] = (
                    json.dumps(manifest, sort_keys=True).encode(), mode)
                files["node_modules/@fixture/native/index.node"] = (
                    b"\x7fELF fixture addon\n", 0o644)
            return files

        tree_patch = patch.object(
            agent_tree_fixture, "tree_files", tree_files)
        tree_patch.start()
        self.addCleanup(tree_patch.stop)
        try:
            agent_fixture.AGENT_SOURCE_FILES.clear()
            agent_fixture.AGENT_SOURCE_FILES.update(
                {**PACKAGING_SOURCES, **original})
            super().setUp()
        finally:
            agent_fixture.AGENT_SOURCE_FILES.clear()
            agent_fixture.AGENT_SOURCE_FILES.update(original)
        pins = patch.object(assemble_module, "PRODUCT_NOTICES", {
            name: sha(SOURCE_FILES[NOTICES + name])
            for name in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE")})
        pins.start()
        self.addCleanup(pins.stop)

        # Extend the committed lock with the existing fixture packaging kits.
        rows = json.loads(self.lock_raw)["tools"]
        names = {row["name"] for row in rows}
        pkg_rows, pkg_bodies = lock_entries()
        rows += [row for row in pkg_rows if row["name"] not in names]
        self.bodies_packaging = dict(pkg_bodies)
        for name, archive_bytes, fmt in (
                ("wix", WIX_PACKAGE, "zip"),):
            row = entry(name, archive_bytes, fmt, runner="windows-2025")
            rows.append(row)
            self.bodies_packaging[row["url"]] = archive_bytes
        for name, dll in EXTENSIONS.items():
            raw = agent_fixture.tool_fixtures.zip_bytes([
                (f"wixext5/{dll}", f"MZ {dll}".encode(), 0o100644),
                (f"{name}.nuspec", b"<package/>", 0o100644)])
            row = entry(name, raw, "zip", runner="windows-2025")
            rows.append(row)
            self.bodies_packaging[row["url"]] = raw
        # Explicitly simulated Apple runner programs (fixture bytes, not Apple).
        programs = self.directory / "runner-bin"
        programs.mkdir()
        self.simulated_apple = {}
        for name in ("hdiutil", "codesign"):
            path = programs / name
            path.write_bytes(MACHO + f" simulated {name} fixture".encode())
            self.simulated_apple[name] = path
            rows.append(system_row(name, path.read_bytes(), path))
        self.lock_raw = lock_bytes(rows)
        lock_path = self.directory / "packaging-lock.json"
        lock_path.write_bytes(self.lock_raw)
        self.tools_lock = tools.load_tool_lock(lock_path)
        self.control_writes[agent_inputs.CONTROL_TOOL_LOCK] = self.lock_raw
        self.rebuild()
        # Rebuild reset the jobs and artifacts; restore the agent jobs.
        for names_for_lane in agent_fixture.AGENT_JOB_NAMES.values():
            for name in names_for_lane:
                self.jobs.append({
                    "id": 149700000000 + len(self.jobs) + 1,
                    "run_id": RUN_ID, "run_attempt": 1,
                    "head_sha": self.head_sha, "name": agent_fixture.base.CALLER + name,
                    "status": "completed", "conclusion": "success",
                    "workflow_name": "Protected Client release qualification",
                })
        self.agent_data = {}
        self.agent_locators = {}
        self.agent_work = {}
        for lane in ("linux", "msi", "dmg"):
            self.install_agent(lane, self.make_tree(lane))
        # Assembly consumes the exported candidate tree, as the real jobs do,
        # never the checkout's .git directory.
        self.candidate = self.directory / "candidate"
        context = package_inputs.SharedInputs(
            run_id=RUN_ID, run_attempt=1, workflow_sha=self.head_sha,
            created_at=self.run["created_at"], binding=self.binding,
            binding_sha256=sha(self.binding_raw), admission=self.admission,
            admission_artifact=package_inputs.ArtifactPin(
                "intcad-release-admission", 7101, sha(b"admission"), 1),
            version=self.binding["version"],
            source_date_epoch=str(self.epoch))
        package_inputs.export_candidate(self.source, context, self.candidate)

    def inputs(self, lane):
        lane_input = self.load_inputs(lane)
        return lane_input, self.load_agent(lane, lane_inputs=lane_input)

    def opener(self):
        return Opener(self.bodies_packaging)

    def work_dir(self, label):
        self._counter += 1
        return self.directory / f"asm-{label}-{self._counter}"

    def stage(self, lane_input, agent_inputs_value, label="stage", *,
              source=None):
        return assemble_module.stage(
            lane_input, agent_inputs_value, self.work_dir(label),
            source=self.candidate if source is None else source)

    def assemble_lane(self, kind, lane_input, agent_inputs_value, work,
                      staged=None, **options):
        defaults = {"source": self.candidate, "opener": self.opener(),
                    "image": JAMMY}
        defaults.update(options)
        return assemble_module.assemble(
            kind, lane_input, agent_inputs_value, self.tools_lock, work,
            staged=staged, **defaults)

    def extract(self, artifacts, binding, payload, facts):
        work = artifacts.root / "lane-extract"
        stage, kit = work / "stage", work / "kit"
        stage.mkdir(parents=True)
        kit.mkdir()
        approval = workflow.extract_materials(
            artifacts.archive, artifacts.approval_sha256, binding,
            artifacts.kind, stage, kit)
        native.stage_native_payload(
            artifacts.kind, payload, sha(payload.read_bytes()), facts, stage)
        native.verify_installer_tree(stage, approval["files"])
        native.verify_installer_tree(kit, approval["kit"])
        return approval, stage, kit

    def extract_approval(self, artifacts):
        """Extract approval materials and payload, despite no payload copy."""
        work = artifacts.root / "lane-approval"
        stage, kit = work / "stage", work / "kit"
        stage.mkdir(parents=True)
        kit.mkdir()
        approval = workflow.extract_materials(
            artifacts.archive, artifacts.approval_sha256, self.binding,
            artifacts.kind, stage, kit)
        return approval, kit, stage

    def tar_from_staged(self, staged, name="tarball"):
        root = "intcad-0.1.4-linux-x86_64"
        raw = tar_gz(root, staged.stage, staged.files)
        path = self.directory / name / f"{root}.tar.gz"
        path.parent.mkdir(parents=True)
        path.write_bytes(raw)
        return fanout_module.Tarball(
            path=path, name=path.name, sha256=sha(raw), bytes=len(raw))

    def git_tree(self, name="git"):
        root = self.directory / name / "tree"
        for path, (raw, mode) in GIT_TREE.items():
            (root / path).parent.mkdir(parents=True, exist_ok=True)
            (root / path).write_bytes(raw)
            (root / path).chmod(int(mode, 8))
        inventory = {
            path: {"size": len(raw), "mode": mode, "sha256": sha(raw)}
            for path, (raw, mode) in GIT_TREE.items()}
        archive_path = self.directory / name / "extra.tar"
        git_module.write_archive(root, inventory, archive_path)
        return git_module.GitTree(
            root=root, files=inventory, archive=archive_path,
            archive_sha256=sha(archive_path.read_bytes()),
            archive_bytes=archive_path.stat().st_size)

    def pin(self, value):
        return {"name": value.name, "artifactId": value.artifact_id,
                "digest": value.digest, "size": value.size}

    def git_archive_digest(self):
        if not hasattr(self, "_git_archive_digest"):
            self._git_archive_digest = self.git_tree(
                name="git-identity").archive_sha256
        return self._git_archive_digest

    def staged_runtime_check(self, staged, *, git_tree=None, **changes):
        """A RuntimeCheck measured from the staged Linux tree, or a refusal case."""
        agent_root = staged.stage / assemble_module.AGENT.rstrip("/")
        manifest = json.loads((agent_root / "agent.json").read_bytes())
        addons = sum(
            1 for name in staged.files
            if name.startswith(assemble_module.AGENT + "node_modules/")
            and name.endswith(".node"))
        values = {
            "subject": "staged-tree",
            "staged_identity": staged.identity,
            "runtime_commit": fanout_module.FLATPAK_RUNTIME_COMMITS["runtime"],
            "node_version": "v" + manifest["node"],
            "native_addons": addons,
            "flatpak_sha256": sha(TOOL_BYTES["flatpak"]),
            "bundle_sha256": None,
            "sdk_commit": fanout_module.FLATPAK_RUNTIME_COMMITS["sdk"],
            "git_version": git_module.GIT_VERSION,
            "git_archive_sha256": (git_tree.archive_sha256 if git_tree is not None
                                   else self.git_archive_digest()),
        }
        values.update(changes)
        return fanout_module.RuntimeCheck(**values)

    def drifting_stage(self, drift):
        """Patch native _stage to leave a content or mode drift on disk."""
        real = native_assemble._stage

        def wrapped(*args, **kwargs):
            result = real(*args, **kwargs)
            stage, files = args[2], result[0]
            if drift == "content":
                path = stage / "Intcad.app/Contents/PkgInfo"
                self.assertIn("Intcad.app/Contents/PkgInfo", files)
                path.write_bytes(b"APPL!!!?")
            elif drift == "mode":
                path = stage / "Intcad.app/Contents/Resources/Intcad.icns"
                self.assertIn("Intcad.app/Contents/Resources/Intcad.icns",
                              files)
                path.chmod(0o755)
            else:
                raise AssertionError(drift)
            return result

        return patch.object(native_assemble, "_stage", side_effect=wrapped)

    def run_dmg_lane_stage(self, artifacts, lane, *, context=None, run=None):
        """Run the DMG lane's stage phase with explicitly simulated tools."""
        work = artifacts.root / "lane-dmg"
        work.mkdir()
        inputs = work / "lane-inputs"
        inputs.mkdir()
        prepared = work / "dmg"
        prepared.mkdir()
        binding = json.dumps(self.binding).encode()
        with ZipFile(inputs / "admission.zip", "w") as archive_file:
            archive_file.writestr("binding.json", binding)
            archive_file.writestr("admission.json", b"{}")
        shutil.copyfile(artifacts.approval, prepared / "approval.json")
        shutil.copytree(artifacts.stage, prepared / "stage")
        shutil.copytree(artifacts.kit, prepared / "kit")
        shutil.copyfile(lane.payload, inputs / "native-payload-dmg.zip")
        output = artifacts.root / "lane-outputs"
        output.touch()
        env = {
            "ADMISSION_SHA256": sha((inputs / "admission.zip").read_bytes()),
            "RELEASE_BINDING_SHA256": sha(binding),
            "NATIVE_APPROVAL_SHA256": artifacts.approval_sha256,
            "PAYLOAD_SHA256": sha(lane.payload.read_bytes()),
            "PAYLOAD_BINARY_PINS": json.dumps(lane.facts),
            "RELEASE_SOURCE_DATE_EPOCH": lane.shared.source_date_epoch,
            "INTCAD_LINUX_TAR_OUTPUT": str(output),
        }
        codesign = CodesignStandIn()
        created = {}

        def simulated(argv, *, work):
            argv = [str(part) for part in argv]
            if Path(argv[0]).name == "codesign":
                return codesign(argv, work=work)
            if argv[1] == "create":
                created["source"] = Path(argv[argv.index("-srcfolder") + 1])
                Path(argv[-1]).write_bytes(b"fixture image")
            elif argv[1] == "attach":
                shutil.copytree(
                    created["source"],
                    argv[argv.index("-mountpoint") + 1],
                    dirs_exist_ok=True)

        if context is None:
            context = {"run_id": RUN_ID, "attempt": 1,
                       "workflow_sha": self.head_sha}
        with patch.object(native, "_run_dmg_tool",
                          side_effect=simulated if run is None else run):
            workflow.stage("dmg", env, work, context)
        return dict(line.split("=", 1)
                    for line in output.read_text().splitlines())


class SameRunLinuxTests(SameRunAssemblyFixture):
    def test_shared_stage_and_four_lanes_consume_the_linux_lane(self):
        lane, agent = self.inputs("linux")
        staged = self.stage(lane, agent)
        self.assertEqual(sha(staged.auxiliary_archive.read_bytes()),
                         staged.auxiliary_archive_sha256)
        for kind in ("tar", "deb", "rpm", "appimage"):
            with self.subTest(kind=kind):
                work = self.work_dir(kind)
                artifacts = self.assemble_lane(
                    kind, lane, agent, work, staged=staged)
                self.assertEqual(artifacts.auxiliary_archive,
                                 staged.auxiliary_archive)
                self.assertFalse((artifacts.root / "stage").exists())
                format_name = "tar.gz" if kind == "tar" else kind
                limits = {"approval.json": intake.MAX_APPROVAL_BYTES} | {
                    tool: 256 * 1024 * 1024
                    for tool in producer.FORMAT_TOOLS.get(format_name, ())}
                raw = intake._read_zip_entries(artifacts.kit_archive, limits)
                accepted = intake._validate_approval(
                    raw["approval.json"], pin=artifacts.approval_sha256,
                    binding=self.binding, facts=lane.facts,
                    format_name=format_name)
                intake._check_auxiliary(artifacts.auxiliary_archive, accepted)
                platform = json.loads(
                    artifacts.evidence["releasePlatform"].read_bytes())
                self.assertEqual(platform["artifactPins"], {
                    "admission": self.pin(lane.shared.admission_artifact),
                    "payload": self.pin(lane.payload_artifact),
                    "receipt": self.pin(lane.receipt),
                    "agentTree": self.pin(agent.tree_artifact),
                })

    def test_linux_fanout_and_tar_prediction_use_verified_linux_lane(self):
        lane, agent = self.inputs("linux")
        staged = self.stage(lane, agent)
        tarball = self.tar_from_staged(staged)
        git_tree = self.git_tree()
        pin = patch.object(git_module, "GIT_FILES", dict(git_tree.files))
        pin.start()
        self.addCleanup(pin.stop)
        version = patch.object(producer.payload, "PRODUCT_VERSION", "0.1.4")
        version.start()
        self.addCleanup(version.stop)
        for kind in FANOUT:
            with self.subTest(kind=kind):
                options = {"staged": staged, "tarball": tarball}
                if kind == "flatpak":
                    options["git_tree"] = git_tree
                    options["runtime_check"] = self.staged_runtime_check(staged)
                artifacts = self.assemble_lane(
                    kind, lane, agent, self.work_dir(kind), **options)
                toolchain = json.loads(
                    artifacts.evidence["toolchain"].read_bytes())
                self.assertIn("artifactPins", toolchain)
                self.assertEqual(artifacts.tarball, tarball)
                if kind == "flatpak":
                    self.assertEqual(
                        json.loads(artifacts.approval.read_bytes())["extraFiles"],
                        dict(git_tree.files))

    def test_linux_fanout_requires_git_tree_runtime_check_and_tar_prediction(self):
        lane, agent = self.inputs("linux")
        staged = self.stage(lane, agent)
        tarball = self.tar_from_staged(staged)
        git_tree = self.git_tree()
        pin = patch.object(git_module, "GIT_FILES", dict(git_tree.files))
        pin.start()
        self.addCleanup(pin.stop)
        version = patch.object(producer.payload, "PRODUCT_VERSION", "0.1.4")
        version.start()
        self.addCleanup(version.stop)
        with self.assertRaisesRegex(assemble_module.Refused, "Git tree"):
            self.assemble_lane("flatpak", lane, agent, self.work_dir("no-git"),
                               staged=staged, tarball=tarball, git_tree=None)
        record = self.staged_runtime_check(staged)
        self.assertGreater(record.native_addons, 0)
        artifacts = self.assemble_lane(
            "flatpak", lane, agent, self.work_dir("runtime"),
            staged=staged, tarball=tarball, git_tree=git_tree,
            runtime_check=record)
        self.assertIn("runtimeAbi", artifacts.evidence)
        with self.assertRaisesRegex(assemble_module.Refused, "runtime check"):
            self.assemble_lane(
                "arch", lane, agent, self.work_dir("bad-runtime"),
                staged=staged, tarball=tarball, runtime_check=record)
        tar = self.assemble_lane(
            "tar", lane, agent, self.work_dir("tar"), staged=staged)
        jammy = all(
            Path(f"/usr/bin/{tool}").is_file()
            and sha(Path(f"/usr/bin/{tool}").read_bytes()) == digest
            for tool, digest in producer.JAMMY_TOOLS.items())
        if not jammy:
            with self.assertRaisesRegex(assemble_module.Refused, "Jammy"):
                fanout_module.predict_tarball(
                    tar, lane, self.work_dir("predict"))
            return
        predicted = fanout_module.predict_tarball(
            tar, lane, self.work_dir("predict"))
        self.assertEqual(predicted.name, tarball.name)
        self.assertEqual(intake._sha(predicted.path.read_bytes()),
                         predicted.sha256)
        # The tar prediction check reads the lane with its verified facts.
        self.assertEqual(predicted.bytes, predicted.path.stat().st_size)

    def test_flatpak_same_run_requires_matching_staged_runtime_check(self):
        lane, agent = self.inputs("linux")
        staged = self.stage(lane, agent)
        tarball = self.tar_from_staged(staged)
        git_tree = self.git_tree()
        pin = patch.object(git_module, "GIT_FILES", dict(git_tree.files))
        pin.start()
        self.addCleanup(pin.stop)
        version = patch.object(producer.payload, "PRODUCT_VERSION", "0.1.4")
        version.start()
        self.addCleanup(version.stop)
        valid = self.staged_runtime_check(staged, git_tree=git_tree)
        cases = {
            "missing": None,
            "bundle record": self.staged_runtime_check(
                staged, git_tree=git_tree, bundle_sha256=sha(b"bundle")),
            "wrong subject": self.staged_runtime_check(
                staged, git_tree=git_tree, subject="bundle"),
            "staged identity": self.staged_runtime_check(
                staged, git_tree=git_tree, staged_identity="0" * 64),
            "runtime commit": self.staged_runtime_check(
                staged, git_tree=git_tree, runtime_commit="0" * 64),
            "node version": self.staged_runtime_check(
                staged, git_tree=git_tree, node_version="v0.0.0"),
            "zero addons": self.staged_runtime_check(
                staged, git_tree=git_tree, native_addons=0),
            "addon count": self.staged_runtime_check(
                staged, git_tree=git_tree, native_addons=valid.native_addons + 1),
            "flatpak digest": self.staged_runtime_check(
                staged, git_tree=git_tree, flatpak_sha256="sha256:" + "0" * 64),
            "git sdk commit": self.staged_runtime_check(
                staged, git_tree=git_tree, sdk_commit="0" * 64),
            "git version": self.staged_runtime_check(
                staged, git_tree=git_tree, git_version="2.56.0"),
            "git archive": self.staged_runtime_check(
                staged, git_tree=git_tree, git_archive_sha256="sha256:" + "0" * 64),
            "wrong type": {"checks": "PASS"},
        }
        for label, record in cases.items():
            with self.subTest(label):
                with self.assertRaisesRegex(assemble_module.Refused,
                                            "runtime check"):
                    self.assemble_lane(
                        "flatpak", lane, agent,
                        self.work_dir("bad-check-" + label.replace(" ", "-")),
                        staged=staged, tarball=tarball, git_tree=git_tree,
                        runtime_check=record)

    def test_same_run_payload_pin_stage_drift_and_wrong_gui_record(self):
        lane, agent = self.inputs("linux")
        # A payload whose bytes no longer match the measured artifact pin.
        original = lane.payload.read_bytes()
        lane.payload.write_bytes(original + b"\0")
        with self.assertRaisesRegex(assemble_module.Refused, "artifact pin|payload"):
            self.stage(lane, agent, "bad-pin")
        lane.payload.write_bytes(original)
        staged = self.stage(lane, agent, "good-stage")
        notice = staged.stage / "share/doc/intcad/NOTICE"
        raw = notice.read_bytes()
        notice.write_bytes(raw[::-1])
        with self.assertRaisesRegex(assemble_module.Refused, "staged tree differs"):
            self.assemble_lane(
                "tar", lane, agent, self.work_dir("drift"), staged=staged)
        notice.write_bytes(raw)
        # A wrong GUI build-info record in an otherwise pin-consistent lane.
        bad = self.bad_linux_lane(lane)
        with self.assertRaisesRegex(assemble_module.Refused, "build-info"):
            self.stage(bad, agent, "bad-record")

    def bad_linux_lane(self, lane):
        bad_record = info.record(
            version=producer.payload.PRODUCT_VERSION,
            commit=self.source_revision,
            date=info.DATE,
            account="sha256:" + "0" * 64)
        binaries = {
            "intcad": info.elf_executable(
                bad_record, filler=b"synthetic wrong account\n"),
            "intcad-cli": self.binaries["intcad-cli"],
        }
        zip_bytes = archive({
            "intcad": binaries["intcad"], "intcad-cli": binaries["intcad-cli"],
            "inventory.json": self.inventory_raw})
        path = self.directory / "bad-linux-payload.zip"
        path.write_bytes(zip_bytes)
        facts = {
            **lane.facts,
            "archiveSha256": sha(zip_bytes),
            "archiveBytes": len(zip_bytes),
            "binaries": {
                name: {"sha256": sha(raw), "bytes": len(raw)}
                for name, raw in binaries.items()},
        }
        pin = package_inputs.ArtifactPin(
            name=lane.payload_artifact.name,
            artifact_id=lane.payload_artifact.artifact_id,
            digest=sha(zip_bytes), size=len(zip_bytes))
        return dataclasses.replace(
            lane, payload=path, payload_artifact=pin, facts=facts)


class SameRunNativeTests(SameRunAssemblyFixture):
    def test_msi_same_run_kit_round_trip(self):
        lane, agent = self.inputs("msi")
        artifacts = self.assemble_lane(
            "msi", lane, agent, self.work_dir("msi"))
        self.assertEqual(artifacts.kind, "msi")
        approval, stage, kit = self.extract(
            artifacts, self.binding, lane.payload, lane.facts)
        self.assertEqual(approval["format"], "msi")
        self.assertEqual(approval["binding"], self.binding)
        self.assertIn("package.wxs", approval["kit"])
        platform = json.loads(
            artifacts.evidence["releasePlatform"].read_bytes())
        self.assertEqual(platform["artifactPins"], {
            "admission": self.pin(lane.shared.admission_artifact),
            "payload": self.pin(lane.payload_artifact),
            "receipt": self.pin(lane.receipt),
            "agentTree": self.pin(agent.tree_artifact),
            "agentSmoke": self.pin(agent.smoke_artifact),
        })

    def test_msi_refuses_wrong_gui_record_after_pin_consistent_staging(self):
        lane, agent = self.inputs("msi")
        bad = self.bad_native_lane(lane, "msi")
        with self.assertRaisesRegex(assemble_module.Refused, "build-info"):
            self.assemble_lane(
                "msi", bad, agent, self.work_dir("bad-msi"))

    def test_dmg_split_stage_manifest_and_simulated_macos_approval(self):
        lane, agent = self.inputs("dmg")
        # Explicitly simulated Apple: Linux staging must not plan or fetch any
        # hdiutil/codesign bytes at all.
        with patch.object(native_assemble, "_kit_plan",
                          side_effect=AssertionError("no Apple kit plan")), \
                patch.object(native_assemble, "_fetch_kit",
                             side_effect=AssertionError("no Apple kit fetch")):
            staged = native_assemble.stage_dmg(
                lane, agent, self.tools_lock, self.work_dir("dmg-stage"),
                source=self.candidate)
        self.assertTrue(staged.manifest.is_file())
        self.assertFalse((staged.root / "kit").exists())
        self.assertFalse((staged.root / "tools").exists())
        manifest = json.loads(staged.manifest.read_bytes())
        self.assertEqual(manifest["format"], "dmg")
        self.assertEqual(manifest["binding"], self.binding)
        self.assertEqual(manifest["bindingSha256"],
                         lane.shared.binding_sha256)
        self.assertEqual(manifest["admission"], self.admission)
        self.assertEqual(manifest["admissionArtifact"],
                         self.pin(lane.shared.admission_artifact))
        self.assertEqual(manifest["source"], {
            "revision": self.source_revision, "tree": self.source_tree})
        self.assertEqual(manifest["payload"], self.pin(lane.payload_artifact))
        self.assertEqual(manifest["files"], {
            name: dict(row) for name, row in staged.files.items()})
        # The final approval is emitted only on the (simulated) macOS host,
        # after the manifest matches the freshly reconstructed stage.
        artifacts = native_assemble.assemble_dmg(
            staged.manifest, lane, agent, self.tools_lock,
            self.work_dir("dmg-final"), source=self.candidate,
            opener=self.opener(), image=SEQUOIA)
        approval, stage, kit = self.extract(
            artifacts, self.binding, lane.payload, lane.facts)
        self.assertEqual(approval["format"], "dmg")
        self.assertEqual(set(approval["kit"]), {"hdiutil", "codesign"})
        for name, path in self.simulated_apple.items():
            self.assertEqual((kit / name).read_bytes(), path.read_bytes())
            self.assertEqual(approval["kit"][name]["sha256"],
                             sha(path.read_bytes()))
        validation = json.loads(
            artifacts.evidence["clientValidation"].read_bytes())
        self.assertEqual(validation["stageManifestSha256"],
                         staged.manifest_sha256)
        toolchain = json.loads(
            artifacts.evidence["toolchain"].read_bytes())
        self.assertEqual({row["member"] for row in toolchain["members"]},
                         {"hdiutil", "codesign"})
        self.assertEqual(toolchain["artifactPins"]["payload"],
                         self.pin(lane.payload_artifact))
        self.assertEqual(toolchain["artifactPins"]["agentSmoke"],
                         self.pin(agent.smoke_artifact))
        # Retain the lane's seal and readback path with simulated tools.
        outputs = self.run_dmg_lane_stage(artifacts, lane)
        self.assertEqual(outputs["name"], "intcad-0.1.4-macos-aarch64.dmg")
        self.assertTrue((Path(outputs["package"])).is_file())

    def test_dmg_final_binds_simulated_apple_signature_evidence(self):
        lane, agent = self.inputs("dmg")
        # Explicitly simulated Apple behavior: fixture bytes and a stand-in
        # codesign, never a real Apple platform signature.
        system = self.directory / "simulated-apple-root"
        (system / "usr/bin").mkdir(parents=True)
        identifiers = {"hdiutil": "com.apple.hdiutil",
                       "codesign": "com.apple.security.codesign"}
        for name in identifiers:
            (system / "usr/bin" / name).write_bytes(
                self.simulated_apple[name].read_bytes())
        document = json.loads(self.lock_raw)
        document["tools"] = [
            apple_row(row["name"], identifiers[row["name"]])
            if row["name"] in identifiers else row
            for row in document["tools"]]
        lock_path = self.directory / "apple-lock.json"
        lock_path.write_bytes(lock_bytes(document["tools"],
                                         document["runners"]))
        apple_lock = tools.load_tool_lock(lock_path)
        staged = native_assemble.stage_dmg(
            lane, agent, apple_lock, self.work_dir("dmg-signed"),
            source=self.candidate)
        shown = []

        def codesign(argv):
            argv = [str(part) for part in argv]
            shown.append(argv)
            name = Path(argv[-1]).name
            if "--verify" in argv:
                return 0, ""
            return 0, DISPLAY.format(path=argv[-1],
                                     identifier=identifiers[name])

        with patch.object(tools, "_APPLE_ROOT", system), \
                patch.object(tools, "_codesign", codesign):
            artifacts = native_assemble.assemble_dmg(
                staged.manifest, lane, agent, apple_lock,
                self.work_dir("dmg-signed-final"), source=self.candidate,
                opener=self.opener(), image=SEQUOIA)
        approval, kit, _ = self.extract_approval(artifacts)
        self.assertEqual(set(approval["kit"]), set(identifiers))
        toolchain = json.loads(
            artifacts.evidence["toolchain"].read_bytes())
        rows = {row["member"]: row for row in toolchain["members"]}
        for name in identifiers:
            raw = (system / "usr/bin" / name).read_bytes()
            self.assertEqual((kit / name).read_bytes(), raw)
            self.assertEqual(approval["kit"][name]["sha256"], sha(raw))
            self.assertEqual(rows[name]["trust"]["rule"], "apple-platform")
            self.assertEqual(rows[name]["trust"]["identifier"],
                             identifiers[name])
            self.assertEqual(rows[name]["trust"]["sha256"], sha(raw))
        self.assertTrue(any("--verify" in argv for argv in shown))

    def test_dmg_stage_and_final_verify_full_tree_before_manifest_or_kit(self):
        lane, agent = self.inputs("dmg")
        for drift in ("content", "mode"):
            with self.subTest(phase="stage", drift=drift):
                work = self.work_dir(f"dmg-stage-drift-{drift}")
                with self.drifting_stage(drift):
                    with self.assertRaisesRegex(
                            assemble_module.Refused,
                            "installer member|staged tree|differs|staged"):
                        native_assemble.stage_dmg(
                            lane, agent, self.tools_lock, work,
                            source=self.candidate)
                self.assertFalse(
                    (work / "dmg" / "stage-manifest.json").exists())
        staged = native_assemble.stage_dmg(
            lane, agent, self.tools_lock, self.work_dir("dmg-verify-good"),
            source=self.candidate)
        for drift in ("content", "mode"):
            with self.subTest(phase="final", drift=drift):
                work = self.work_dir(f"dmg-final-drift-{drift}")
                with self.drifting_stage(drift), \
                        patch.object(native_assemble, "_kit_plan",
                                     side_effect=AssertionError("no kit plan")), \
                        patch.object(native_assemble, "_fetch_kit",
                                     side_effect=AssertionError("no kit fetch")):
                    with self.assertRaisesRegex(
                            assemble_module.Refused,
                            "installer member|staged tree|differs|staged"):
                        native_assemble.assemble_dmg(
                            staged.manifest, lane, agent, self.tools_lock,
                            work, source=self.candidate,
                            opener=self.opener(), image=SEQUOIA)
                self.assertFalse((work / "dmg" / "kit").exists())
                self.assertFalse((work / "dmg" / "tools").exists())

    def test_dmg_changed_manifest_is_refused_before_apple_kit(self):
        lane, agent = self.inputs("dmg")
        staged = native_assemble.stage_dmg(
            lane, agent, self.tools_lock, self.work_dir("dmg-good"),
            source=self.candidate)
        changed = self.directory / "changed-manifest.json"
        document = json.loads(staged.manifest.read_bytes())
        first = next(iter(document["files"]))
        document["files"][first]["sha256"] = "sha256:" + "0" * 64
        changed.write_bytes(encode(document))
        with patch.object(native_assemble, "_kit_plan",
                          side_effect=AssertionError("no kit plan")), \
                patch.object(native_assemble, "_fetch_kit",
                             side_effect=AssertionError("no kit fetch")):
            with self.assertRaisesRegex(assemble_module.Refused, "manifest"):
                native_assemble.assemble_dmg(
                    changed, lane, agent, self.tools_lock,
                    self.work_dir("dmg-bad"), source=self.candidate,
                    opener=self.opener(), image=SEQUOIA)
        # A truncated or non-JSON manifest is refused the same way.
        bad = self.directory / "missing-manifest.json"
        with self.assertRaisesRegex(assemble_module.Refused, "manifest"):
            native_assemble.assemble_dmg(
                bad, lane, agent, self.tools_lock,
                self.work_dir("dmg-missing"), source=self.candidate,
                opener=self.opener(), image=SEQUOIA)

    def bad_native_lane(self, lane, kind):
        bad_record = info.record(
            version=producer.payload.PRODUCT_VERSION,
            commit=self.source_revision,
            date=info.DATE,
            account="sha256:" + "0" * 64)
        if kind == "msi":
            members = {
                "intcad.exe": info.pe(bad_record),
                "intcad-cli.exe": self.native_members["msi"]["intcad-cli.exe"],
            }
        else:
            members = {
                "intcad": info.macho(bad_record),
                "intcad-cli": self.native_members["dmg"]["intcad-cli"],
            }
        raw = archive(members)
        path = self.directory / f"bad-native-{kind}.zip"
        path.write_bytes(raw)
        facts = {name: {"sha256": sha(value), "bytes": len(value)}
                 for name, value in members.items()}
        pin = package_inputs.ArtifactPin(
            name=lane.payload_artifact.name,
            artifact_id=lane.payload_artifact.artifact_id,
            digest=sha(raw), size=len(raw))
        return dataclasses.replace(
            lane, payload=path, payload_artifact=pin, facts=facts)


class SameRunRefusalTests(SameRunAssemblyFixture):
    def test_wrong_lane_binding_candidate_and_mixed_types_are_refused(self):
        linux, linux_agent = self.inputs("linux")
        msi, msi_agent = self.inputs("msi")
        dmg, dmg_agent = self.inputs("dmg")
        with self.assertRaisesRegex(assemble_module.Refused, "lane"):
            self.assemble_lane("msi", linux, msi_agent, self.work_dir("wrong-msi"))
        with self.assertRaisesRegex(assemble_module.Refused, "lane"):
            self.assemble_lane("dmg", msi, dmg_agent, self.work_dir("wrong-dmg"),
                               dmg_manifest=self.directory / "none.json")
        with self.assertRaisesRegex(assemble_module.Refused, "lane"):
            self.stage(msi, linux_agent, "wrong-stage")
        # An agent for another lane, run or binding is refused.
        with self.assertRaisesRegex(assemble_module.Refused, "lane|shared|binding"):
            self.stage(linux, dmg_agent, "wrong-agent-lane")
        other_shared = dataclasses.replace(
            linux_agent.shared,
            binding={**linux_agent.shared.binding, "runId": RUN_ID + 1})
        bad_agent = dataclasses.replace(
            linux_agent, shared=other_shared)
        with self.assertRaisesRegex(assemble_module.Refused, "run|binding|shared"):
            self.stage(linux, bad_agent, "wrong-binding")
        bad_lane = dataclasses.replace(
            linux, shared=dataclasses.replace(
                linux.shared,
                binding={**linux.shared.binding,
                         "sourceTree": "f" * 40}))
        with self.assertRaisesRegex(assemble_module.Refused,
                                    "binding|admission|source|mismatch"):
            self.stage(bad_lane, linux_agent, "wrong-lane-binding")
        # The candidate tree must still hash to the admitted Git tree.
        notice = self.candidate / "desktop/packaging/linux/postinst.sh"
        original = notice.read_bytes()
        notice.write_bytes(original + b"# drift\n")
        with self.assertRaisesRegex(assemble_module.Refused,
                                    "differs from the admitted tree"):
            self.stage(linux, linux_agent, "source-drift")
        notice.write_bytes(original)
        # Mixed legacy and same-run objects are never accepted.
        stage_obj = object()
        with self.assertRaisesRegex(assemble_module.Refused, "agent build|invalid"):
            self.stage(linux, stage_obj, "mixed")
        with self.assertRaisesRegex(assemble_module.Refused, "inputs|same-run"):
            self.stage(stage_obj, linux_agent, "mixed-release")

    def test_attempted_local_reference_and_incomplete_smoke_are_refused(self):
        linux, linux_agent = self.inputs("linux")
        with self.assertRaisesRegex(assemble_module.Refused, "local_reference"):
            assemble_module.stage(
                linux, linux_agent, self.work_dir("local-stage"),
                source=self.candidate, local_reference=True)
        with self.assertRaisesRegex(assemble_module.Refused, "local_reference"):
            self.assemble_lane(
                "tar", linux, linux_agent, self.work_dir("local-tar"),
                local_reference=True)
        msi, msi_agent = self.inputs("msi")
        with self.assertRaisesRegex(assemble_module.Refused, "local_reference"):
            self.assemble_lane(
                "msi", msi, msi_agent, self.work_dir("local-msi"),
                local_reference=True)
        not_run = {"status": "NOT_RUN", "reason": "not run here",
                   "log": None, "logSha256": None}
        for lane, agent, label in ((linux, linux_agent, "linux"),
                                   (msi, msi_agent, "msi")):
            with self.subTest(label=label):
                build = dataclasses.replace(agent.agent, smoke=not_run)
                bad = dataclasses.replace(agent, agent=build)
                with self.assertRaisesRegex(assemble_module.Refused, "smoke"):
                    self.assemble_lane(
                        ("tar" if label == "linux" else "msi"),
                        lane, bad, self.work_dir(f"smoke-{label}"))
        # Missing or malformed measured agent pins are refused.
        bad_pin = dataclasses.replace(
            linux_agent.tree_artifact,
            name="intcad-agent-tree-windows-x64")
        with self.assertRaisesRegex(assemble_module.Refused, "artifact pin|pin"):
            self.stage(linux, dataclasses.replace(
                linux_agent, tree_artifact=bad_pin), "bad-pin")
        bad_smoke = dataclasses.replace(msi_agent, smoke_artifact=None)
        with self.assertRaisesRegex(assemble_module.Refused, "artifact pin|smoke"):
            self.assemble_lane(
                "msi", msi, bad_smoke, self.work_dir("bad-smoke-pin"))

    def test_rehearsal_agent_names_are_refused_under_a_release_binding(self):
        for lane_name in ("linux", "msi", "dmg"):
            lane, agent = self.inputs(lane_name)
            self.assertEqual(lane.shared.purpose, "release")
            for field in agent_pin_fields(lane_name):
                with self.subTest(lane=lane_name, pin=field):
                    pin = getattr(agent, field)
                    renamed = dataclasses.replace(
                        agent, **{field: dataclasses.replace(
                            pin, name="rehearsal-" + pin.name)})
                    with self.assertRaisesRegex(
                            assemble_module.Refused,
                            "agent (tree|smoke) artifact pin"):
                        assemble_agent_lane(self, lane_name, lane, renamed)


def agent_pin_fields(lane_name):
    return (("tree_artifact",) if lane_name == "linux"
            else ("tree_artifact", "smoke_artifact"))


def assemble_agent_lane(case, lane_name, lane, agent, label="lane"):
    """Run the lane's own first assembly step that takes the agent pins."""
    work = case.work_dir(f"{label}-{lane_name}")
    if lane_name == "linux":
        return case.assemble_lane("tar", lane, agent, work)
    if lane_name == "msi":
        return case.assemble_lane("msi", lane, agent, work)
    staged = native_assemble.stage_dmg(
        lane, agent, case.tools_lock, work, source=case.candidate)
    return native_assemble.assemble_dmg(
        staged.manifest, lane, agent, case.tools_lock,
        case.work_dir(f"{label}-dmg-final"), source=case.candidate,
        opener=case.opener(), image=SEQUOIA)


class RehearsalSameRunAssemblyTests(SameRunAssemblyFixture):
    """A protected rehearsal run: every upload is named ``rehearsal-*``.

    The lane and the agent come from the real ``load_inputs`` and
    ``load_agent_inputs`` reading the run's own artifact listing, so the
    agent pins carry the names the workflow actually uploads.
    """

    PURPOSE = "rehearsal"

    def test_three_lanes_assemble_from_measured_rehearsal_agent_pins(self):
        for lane_name in ("linux", "msi", "dmg"):
            with self.subTest(lane=lane_name):
                lane, agent = self.inputs(lane_name)
                platform = assemble_module.LANE_PLATFORMS[lane_name][0]
                self.assertEqual(lane.shared.purpose, "rehearsal")
                self.assertEqual(lane.shared.binding["purpose"], "rehearsal")
                self.assertEqual(agent.tree_artifact.name,
                                 "rehearsal-intcad-agent-tree-" + platform)
                if lane_name != "linux":
                    self.assertEqual(agent.smoke_artifact.name,
                                     "rehearsal-intcad-agent-smoke-" + platform)
                artifacts = assemble_agent_lane(
                    self, lane_name, lane, agent, "rehearsal")
                pins = json.loads(artifacts.evidence["releasePlatform"]
                                  .read_bytes())["artifactPins"]
                self.assertEqual(pins["agentTree"], self.pin(agent.tree_artifact))
                if lane_name != "linux":
                    self.assertEqual(pins["agentSmoke"],
                                     self.pin(agent.smoke_artifact))
                self.assertTrue(all(pin["name"].startswith("rehearsal-")
                                    for pin in pins.values()), pins)

    def test_release_agent_names_are_refused_under_a_rehearsal_binding(self):
        for lane_name in ("linux", "msi", "dmg"):
            lane, agent = self.inputs(lane_name)
            for field in agent_pin_fields(lane_name):
                with self.subTest(lane=lane_name, pin=field):
                    pin = getattr(agent, field)
                    renamed = dataclasses.replace(
                        agent, **{field: dataclasses.replace(
                            pin, name=pin.name.removeprefix("rehearsal-"))})
                    with self.assertRaisesRegex(
                            assemble_module.Refused,
                            "agent (tree|smoke) artifact pin"):
                        assemble_agent_lane(self, lane_name, lane, renamed)

    def test_lane_purpose_must_match_its_binding(self):
        lane, agent = self.inputs("msi")
        shared = dataclasses.replace(lane.shared, purpose="release")
        with self.assertRaisesRegex(assemble_module.Refused, "purpose"):
            assemble_agent_lane(
                self, "msi", dataclasses.replace(lane, shared=shared),
                dataclasses.replace(agent, shared=shared))

    def test_rehearsal_native_stage_writes_its_record_without_fchmod(self):
        from test_package_assemble_native import simulated_dmg_tools, without_fchmod

        lane, agent = self.inputs("dmg")
        artifacts = assemble_agent_lane(self, "dmg", lane, agent, "record")
        with without_fchmod():
            outputs = self.run_dmg_lane_stage(
                artifacts, lane, context=self.stage_context("dmg"),
                run=simulated_dmg_tools())
        record = Path(outputs["readback_record"])
        self.assertEqual(record.name, "dmg-readback.json")
        document = json.loads(record.read_bytes())
        self.assertEqual((document["kind"], document["purpose"]),
                         ("intcad-client-rehearsal-dmg-record", "rehearsal"))
        self.assertEqual(set(document["tools"]), {"hdiutil", "codesign"})
        self.assertTrue(document["sealing"]["signed"])
        self.assertEqual(document["readback"]["mountedReadback"], "PASS")
        self.assertIs(type(document["readback"]["sealedFiles"]), int)
        self.assertGreater(document["readback"]["sealedFiles"], 0)
        lane, agent = self.inputs("msi")
        artifacts = assemble_agent_lane(self, "msi", lane, agent, "record")
        with without_fchmod():
            outputs = self.run_msi_lane_stage(
                artifacts, lane, context=self.stage_context("msi"))
        record = Path(outputs["readback_record"])
        self.assertEqual(record.name, "msi-readback.json")
        document = json.loads(record.read_bytes())
        self.assertEqual((document["kind"], document["purpose"]),
                         ("intcad-client-rehearsal-msi-record", "rehearsal"))
        import rehearsal_evidence
        self.assertEqual(
            rehearsal_evidence._msi_runtime(document["vcRuntime"]),
            document["vcRuntime"])
        # The executables' static-CRT check is named for what it checks, and
        # the agent's runtime comes from the trusted tool lock and is
        # measured where the MSI installs it.
        self.assertNotIn("staticCrt", document)
        self.assertEqual(document["desktopStaticCrt"], {
            "status": "PASS", "executables": ["intcad-cli.exe", "intcad.exe"]})
        tool = self.tools_lock.tool("vcruntime140.dll")
        runtime = document["vcRuntime"]["files"]
        self.assertEqual(len(runtime), 1)
        self.assertEqual(
            (runtime[0]["version"], runtime[0]["sha256"], runtime[0]["bytes"],
             runtime[0]["source"]["url"], runtime[0]["source"]["member"]),
            (tool.version, tool.executable_sha256, tool.executable_bytes,
             tool.url, tool.executable_path))
        deployments = runtime[0]["deployments"]
        self.assertTrue(deployments)
        for row in deployments:
            self.assertTrue(row["path"].startswith("mastra-agent/node_modules/"))
            self.assertEqual(row["measured"], {"sha256": tool.executable_sha256,
                                               "bytes": tool.executable_bytes})
            self.assertEqual(row["result"], "MATCH")
            self.assertTrue(row["besideNativeModules"])

    def stage_context(self, lane_name):
        return {"run_id": RUN_ID, "attempt": 1, "workflow_sha": self.head_sha,
                "purpose": "rehearsal", "lane": lane_name}

    def run_msi_lane_stage(self, artifacts, lane, *, context):
        """Run the MSI lane's stage phase with a stand-in for wix.exe."""
        from test_package_assemble_native import decompiled, msi_tables, wxs_layout

        work = artifacts.root / "lane-msi"
        work.mkdir()
        binding = json.dumps(self.binding).encode()
        with ZipFile(work / "admission.zip", "w") as archive_file:
            archive_file.writestr("binding.json", binding)
            archive_file.writestr("admission.json", b"{}")
        shutil.copyfile(artifacts.archive, work / "approval.zip")
        shutil.copyfile(lane.payload, work / "payload.zip")
        output = artifacts.root / "lane-outputs"
        output.touch()
        env = {
            "ADMISSION_SHA256": sha((work / "admission.zip").read_bytes()),
            "RELEASE_BINDING_SHA256": sha(binding),
            "NATIVE_APPROVAL_SHA256": artifacts.approval_sha256,
            "PAYLOAD_SHA256": sha(lane.payload.read_bytes()),
            "PAYLOAD_BINARY_PINS": json.dumps(lane.facts),
            "RELEASE_SOURCE_DATE_EPOCH": lane.shared.source_date_epoch,
            "INTCAD_LINUX_TAR_OUTPUT": str(output),
            "INTCAD_NATIVE_CONTROL": str(self.control),
        }
        approval = json.loads(artifacts.approval.read_bytes())
        tables, directories = msi_tables(
            approval["fileIds"], approval["files"], self.binding["version"])

        def wix(argv, *, work):
            argv = [str(part) for part in argv]
            if argv[1] == "build":
                Path(argv[argv.index("-o") + 1]).write_bytes(
                    bytes.fromhex("d0cf11e0a1b11ae1") + b"fixture database")
                return
            layout = wxs_layout((Path(work) / "wix/package.wxs").read_bytes())
            extracted = Path(argv[argv.index("-x") + 1]) / "File"
            extracted.mkdir(parents=True)
            for identity, path in layout.items():
                shutil.copyfile(work.parent / "stage" / path, extracted / identity)
                (extracted / identity).chmod(
                    int(approval["files"][path]["mode"], 8))
            Path(argv[argv.index("-o") + 1]).write_bytes(decompiled(layout))

        with patch.object(native, "_run_wix", side_effect=wix), \
                patch.object(native, "read_tables", return_value=tables), \
                patch.object(native, "read_summary_word_count",
                             return_value=native.SUMMARY_COMPRESSED), \
                patch.object(native, "embedded_cabinet_directories",
                             return_value=directories):
            workflow.stage("msi", env, work, context)
        return dict(line.split("=", 1)
                    for line in output.read_text().splitlines())


if __name__ == "__main__":
    unittest.main()
