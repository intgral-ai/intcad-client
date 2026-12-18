"""Offline contract for the Linux tar/DEB/RPM/AppImage package inputs.

Every input is synthetic: a fixture source tree, a fixture agent folder, a
fixture payload archive and a fixture tool lock served by a fake opener. The
produced document and kit are fed to the real lane code: the intake
validators, the auxiliary extraction and each lane's producer and readback.
The tar producer runs for real where ``/usr/bin/tar`` and ``/usr/bin/gzip`` are
the measured Jammy programs; the DEB, RPM and AppImage producers run with
stand-ins for the packaging programs, so their staging, tool intake and
readback are real and the package container is not.
"""

import dataclasses
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import stat
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

SCRIPTS = str(Path(__file__).resolve().parents[1] / "scripts")
if SCRIPTS not in sys.path:
    sys.path.append(SCRIPTS)
import build_info_fixture as info  # noqa: E402

import agent_inputs
import linux_appimage_producer as appimage_lane
import linux_deb_producer as deb_lane
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import package_assemble as assemble_module
import package_inputs
import package_tools as tools
import real_tools
import linux_format_readback as readback
from test_linux_format_readback import (
    EPOCH, RECIPE, SCRIPT, control_tar, deb_container, rpm_answers,
)
from test_package_tools import (
    BASE, FAKE_ZSTD, JAMMY, Opener, deb_bytes, entry, lock_bytes, sha, tar_bytes,
)

LINUX = "x86_64-unknown-linux-gnu"
KINDS = ("tar", "deb", "rpm", "appimage")
APP = "ai.intgral.intcad"
SIZES = (16, 24, 32, 48, 64, 128, 256, 512)
NOTICES = "desktop/assets/render/notices/"
SOURCE_FILES = {
    **{f"desktop/{name}": f"fixture {name}\n".encode() for name in (
        "ATTRIBUTION.md", "NOTICE-BUNDLE.md", "THIRD-PARTY-LICENSES.txt")},
    **{f"{NOTICES}{name}": f"fixture product {name}\n".encode()
       for name in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE")},
    "desktop/packages/assistant-web/THIRD-PARTY-NOTICES.txt": b"assistant\n",
    "desktop/packaging/notices/WEB-VIEW-PLATFORM-NOTICES.txt": b"web view\n",
    "desktop/packaging/notices/README": b"keeps the folder in the tree\n",
    f"desktop/assets/platforms/linux/{APP}.desktop": b"[Desktop Entry]\n",
    f"desktop/assets/platforms/linux/{APP}.mime.xml": b"<mime-info/>\n",
    f"desktop/assets/platforms/linux/{APP}.metainfo.xml.in":
        b'<release version="@VERSION@" date="@DATE@"/>\n',
    **{f"desktop/assets/icons/app/linux/exports/hicolor/{size}x{size}/apps/"
       f"{APP}.png": f"png {size}".encode() for size in SIZES},
    "desktop/packaging/linux/nfpm.yaml": RECIPE,
    "desktop/packaging/linux/postinst.sh": SCRIPT,
    "desktop/packaging/linux/AppRun": b"#!/bin/sh\nexec intcad\n",
}
AGENT_FILES = {
    "node": (b"\x7fELF fixture node", 0o755),
    "agent.json": (json.dumps({"target": LINUX}).encode(), 0o644),
    # The built entry file is executable; the lanes install it as data.
    "agent/main.mjs": (b"export {}\n", 0o755),
    "node_modules/@mastra/code-sdk/package.json": (b"{}\n", 0o644),
    "node_modules/@agentclientprotocol/sdk/package.json": (b"{}\n", 0o644),
    "node_modules/proto/lib/protocol.$.js": (b"// dollar\n", 0o644),
    "node_modules/proto/lib/empty.js": (b"", 0o644),
    "licenses/THIRD-PARTY-LICENSES.txt": (b"agent notices\n", 0o644),
    "licenses/NODE-LICENSE.txt": (b"node licence\n", 0o644),
}
TOOL_BYTES = {name: f"fixture program {name}\n".encode() for name in (
    "nfpm", "dpkg-deb", "rpm", "rpm2cpio", "unsquashfs", "flatpak", "ostree")}
# A program that really runs: the fan-out lanes compress and decompress with it.
TOOL_BYTES["zstd"] = FAKE_ZSTD
APPIMAGETOOL = b"\x7fELF fixture appimagetool"
RUNTIME = b"\x7fELF" + bytes(4) + b"AI\x02" + bytes(53)
GIT_SOURCE = tar_bytes([("git-2.56.1/COPYING", "file", b"GPL v2\n", 0o644)], "w:xz")


def write_tree(root, files):
    for name, value in files.items():
        raw, mode = value if type(value) is tuple else (value, 0o644)
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)
        path.chmod(mode)


def lock_entries():
    def package(name, path):
        archive = deb_bytes(tar_bytes(
            [(path, "file", TOOL_BYTES[name], 0o755)], "w:xz"))
        return entry(name, archive, "deb", runner="ubuntu-22.04", executable={
            "path": path, "sha256": sha(TOOL_BYTES[name])}), archive

    rows, bodies = [], {}
    for name in ("tar", "gzip"):
        archive = deb_bytes(tar_bytes([(f"bin/{name}", "file", b"x", 0o755)], "w:xz"))
        rows.append(entry(name, archive, "deb", runner="ubuntu-22.04", executable={
            "path": f"bin/{name}", "sha256": producer.JAMMY_TOOLS[name]}))
    for name in ("dpkg-deb", "rpm", "rpm2cpio", "unsquashfs", "zstd", "flatpak",
                 "ostree"):
        row, archive = package(name, f"usr/bin/{name}")
        rows.append(row)
        bodies[row["url"]] = archive
    archive = tar_bytes([("nfpm", "file", TOOL_BYTES["nfpm"], 0o755),
                         ("README.md", "file", b"read me", 0o644)], "w:gz")
    rows.append(entry("nfpm", archive, "tar.gz", runner="ubuntu-22.04", executable={
        "path": "nfpm", "sha256": sha(TOOL_BYTES["nfpm"])}))
    bodies[rows[-1]["url"]] = archive
    rows.append(entry("appimagetool", APPIMAGETOOL, "raw", runner="ubuntu-22.04",
                      url=BASE + "appimagetool-x86_64.AppImage", executable={
                          "path": "appimagetool-x86_64.AppImage",
                          "sha256": sha(APPIMAGETOOL)}))
    bodies[rows[-1]["url"]] = APPIMAGETOOL
    rows.append(entry("type2-runtime", RUNTIME, "raw", runner="ubuntu-22.04",
                      url=BASE + "runtime-x86_64"))
    bodies[rows[-1]["url"]] = RUNTIME
    # The Flatpak's Git is built from this source; assembly records its pin.
    rows.append(entry("git-source", GIT_SOURCE, "tar.xz"))
    bodies[rows[-1]["url"]] = GIT_SOURCE
    return rows, bodies


def tree_digest(root):
    """Hash every path, kind, mode, mtime and byte below ``root``."""
    digest = hashlib.sha256()
    for current, directories, files in os.walk(root):
        directories.sort()
        for name in sorted(directories + files):
            path = Path(current) / name
            info = path.lstat()
            digest.update(repr((
                path.relative_to(root).as_posix(), stat.S_IFMT(info.st_mode),
                stat.S_IMODE(info.st_mode), int(info.st_mtime),
            )).encode())
            if stat.S_ISREG(info.st_mode):
                digest.update(path.read_bytes())
    return digest.hexdigest()


class Case(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        # The reviewed pins are of the real product notices; fixtures use their own.
        pins = patch.object(assemble_module, "PRODUCT_NOTICES", {
            name: sha(SOURCE_FILES[NOTICES + name])
            for name in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE")})
        pins.start()
        self.addCleanup(pins.stop)
        self.source = self.root / "source"
        write_tree(self.source, SOURCE_FILES)
        self.agent_root = self.root / "agent" / "mastra-agent"
        write_tree(self.agent_root, AGENT_FILES)
        rows, self.bodies = lock_entries()
        lock_path = self.root / "lock.json"
        lock_path.write_bytes(lock_bytes(rows))
        self.lock = tools.load_tool_lock(lock_path)
        record = info.record(
            version="99.0.0", commit="2" * 40, date=info.DATE,
            account=info.PRODUCTION_ACCOUNT_DIGEST)
        self.binaries = {
            "intcad": info.elf_executable(
                record, filler=b"\x7fELF fixture intcad\n"),
            "intcad-cli": info.elf_executable(
                filler=b"\x7fELF fixture intcad-cli\n"),
        }
        inventory = b'{"fixture":"inventory"}\n'
        buffer = io.BytesIO()
        with ZipFile(buffer, "w") as archive:
            for name, raw in {**self.binaries, "inventory.json": inventory}.items():
                archive.writestr(name, raw)
        self.payload = self.root / "linux-payload.zip"
        self.payload.write_bytes(buffer.getvalue())
        self.binding = {
            "repositoryId": producer.payload.REPOSITORY_ID, "workflowSha": "1" * 40,
            "runId": 456, "runAttempt": 1, "version": "99.0.0",
            "sourceRef": "refs/heads/fixture", "sourceRevision": "2" * 40,
            "sourceTree": "3" * 40, "lockSha256": sha(b"lock"),
            "qualificationSha256": sha(b"qualification"),
            "contractSha256": sha(b"contract"),
        }
        self.facts = {
            "schemaVersion": 1, "kind": producer.payload.PAYLOAD_KIND,
            "repositoryId": producer.payload.REPOSITORY_ID, "runId": 456,
            "runAttempt": 1, "workflowSha": "1" * 40,
            "engineRevision": producer.payload.ENGINE_REVISION, "artifactId": 789,
            "artifactName": producer.payload.ARTIFACT_NAME,
            "archiveSha256": sha(buffer.getvalue()),
            "archiveBytes": len(buffer.getvalue()),
            "inventorySha256": sha(inventory), "inventoryBytes": len(inventory),
            "sourceRevision": "2" * 40, "sourceTree": "3" * 40,
            "lockSha256": self.binding["lockSha256"], "target": LINUX,
            "binaries": {name: {"sha256": sha(raw), "bytes": len(raw)}
                         for name, raw in self.binaries.items()},
        }
        self.binding_sha256 = sha(b"binding")
        self.admission = {
            "schemaVersion": 1, "kind": "intcad-client-release-admission",
            "repositoryId": producer.payload.REPOSITORY_ID, "runId": 456,
            "runAttempt": 1, "workflowSha": "1" * 40,
            "bindingSha256": self.binding_sha256,
            "qualificationSha256": self.binding["qualificationSha256"],
            "engineRevision": producer.payload.ENGINE_REVISION,
            "source": {
                "ref": self.binding["sourceRef"],
                "revision": self.binding["sourceRevision"],
                "tree": self.binding["sourceTree"],
                "lockSha256": self.binding["lockSha256"],
            },
        }
        self.admission_artifact = package_inputs.ArtifactPin(
            intake.ADMISSION_ARTIFACT_NAME, 7101, sha(b"admission"), 1)
        self.payload_artifact = package_inputs.ArtifactPin(
            producer.payload.ARTIFACT_NAME, 789, sha(buffer.getvalue()),
            len(buffer.getvalue()))
        self.receipt_artifact = package_inputs.ArtifactPin(
            "intcad-linux-build-receipt", 790, sha(b"receipt"), 7)
        self.shared_inputs = package_inputs.SharedInputs(
            run_id=456, run_attempt=1, workflow_sha="1" * 40,
            created_at="2026-12-14T10:00:00Z", binding=self.binding,
            binding_sha256=self.binding_sha256, admission=self.admission,
            admission_artifact=self.admission_artifact, version="99.0.0",
            source_date_epoch=str(info.SOURCE_DATE_EPOCH))
        self.release = package_inputs.LinuxInputs(
            shared=self.shared_inputs, payload=self.payload,
            payload_artifact=self.payload_artifact, facts=self.facts,
            build_info=({"slice": "fixture"},), receipt=self.receipt_artifact)
        self.rebind()

    def rebind(self):
        """Make the fixture source, as it is now, the admitted tree."""
        tree = package_inputs._hash_directory(self.source, PurePosixPath(""), {})
        self.binding = {**self.binding, "sourceTree": tree}
        self.facts = {**self.facts, "sourceTree": tree}
        self.admission = {**self.admission, "source": {
            **self.admission["source"], "tree": tree}}
        self.shared_inputs = dataclasses.replace(
            self.shared_inputs, binding=self.binding, admission=self.admission)
        self.release = dataclasses.replace(
            self.release, shared=self.shared_inputs, facts=self.facts)

    def agent(self, **changes):
        raw = (self.agent_root / "agent.json").read_bytes()
        inventory = tools._inventory(self.agent_root)
        build = tools.AgentBuild(
            target=LINUX, root=self.agent_root, agent_json=json.loads(raw),
            agent_json_sha256=sha(raw), inventory=inventory,
            file_count=len(inventory),
            check={"status": "PASS", "report": {"files": len(inventory)},
                   "log": self.root / "check.log", "logSha256": sha(b"check")},
            smoke={"status": "PASS", "summary": {"summary": "all passed"},
                   "log": self.root / "smoke.log", "logSha256": sha(b"smoke")},
            host_image=JAMMY,
        )
        build = dataclasses.replace(build, **changes)
        platform, target = assemble_module.LANE_PLATFORMS["linux"]
        tree_bytes = b"agent-tree-pin"
        return agent_inputs.AgentInputs(
            lane="linux", platform=platform, target=target,
            shared=self.release.shared, agent=build,
            tree_artifact=package_inputs.ArtifactPin(
                assemble_module.AGENT_TREE_PREFIX + platform, 8801,
                sha(tree_bytes), len(tree_bytes)),
            smoke_artifact=None,
            tree_sha256=sha(b"agent tree"), record_sha256=sha(b"record"),
            smoke_sha256=None)

    def assemble(self, kind, work="work", rebind=True, **changes):
        # By default the admitted tree is the fixture source as it now is, so
        # a test that edits the source tests the edit, not the drift.
        if rebind and "release" not in changes:
            self.rebind()
        options = {"source": self.source, "opener": Opener(self.bodies),
                   "image": JAMMY}
        arguments = {"release": self.release, "agent": None, "tools": self.lock}
        for key, value in changes.items():
            (arguments if key in arguments else options)[key] = value
        if arguments["agent"] is None:
            arguments["agent"] = self.agent()
        return assemble_module.assemble(
            kind, arguments["release"], arguments["agent"], arguments["tools"],
            self.root / work, **options)

    def refuses(self, message, kind="tar", **changes):
        work = f"refused-{len(list(self.root.iterdir()))}"
        with self.assertRaisesRegex(assemble_module.Refused, message):
            self.assemble(kind, work, **changes)

    def lane(self, artifacts):
        """Take the document and kit in exactly as the lane's acquire step does."""
        name = "tar.gz" if artifacts.kind == "tar" else artifacts.kind
        members = {"approval.json": intake.MAX_APPROVAL_BYTES} | {
            tool: 256 * 1024 * 1024
            for tool in producer.FORMAT_TOOLS.get(name, ())}
        raw = intake._read_zip_entries(artifacts.kit_archive, members)
        approval = intake._validate_approval(
            raw["approval.json"], pin=artifacts.approval_sha256,
            binding=self.binding, facts=self.facts, format_name=name)
        staging = artifacts.root / "lane"
        staging.mkdir()
        for tool in members:
            if tool != "approval.json":
                self.assertEqual(sha(raw[tool]), approval["tools"][tool])
            intake._write_input(staging, tool, raw[tool])
        intake._check_auxiliary(artifacts.auxiliary_archive, approval)
        auxiliary = intake._extract_auxiliary(
            artifacts.auxiliary_archive, approval, staging / "auxiliary")
        binding, facts = staging / "binding.json", staging / "facts.json"
        binding.write_text(json.dumps(self.binding))
        facts.write_text(json.dumps(self.facts))
        inputs = {"payload_zip": self.payload, "verified_facts": facts,
                  "expected_binding": binding,
                  "approval_path": staging / "approval.json",
                  "approval_sha256": artifacts.approval_sha256,
                  "auxiliary_snapshot": auxiliary}
        return approval, staging, inputs


class ReviewedPinTests(unittest.TestCase):
    def test_reviewed_product_notice_pins(self):
        # The product's own licence and notice files, byte-identical to the
        # files at the root of the published v0.1.3 source.
        self.assertEqual(dict(assemble_module.PRODUCT_NOTICES), {
            "LICENSE-MIT": "sha256:1a26c1e94401d5d221896c74dd1c58d227edc645"
                           "16da95aaac6f675567c8af63",
            "LICENSE-APACHE": "sha256:0d542e0c8804e39aa7f37eb00da5a762149dc6"
                              "82d7829451287e11b938e94594",
            "NOTICE": "sha256:5d30e1a5739a5f75f58f97e99735b51527e6eb3f621c25"
                      "956b5694a081516d22",
        })


class AssembleTests(Case):
    def test_kit_plan_accepts_the_previous_jammy_tar_pin_for_replay(self):
        current = json.loads((self.root / "lock.json").read_text(encoding="utf-8"))
        row = next(row for row in current["tools"] if row["name"] == "tar")
        row["executable"]["sha256"] = (
            "sha256:fd0d62eed19efd3e115aa1be44160f89d777cd1e6d6d8eb0ce7c8bdc879f59e2")
        previous = self.root / "previous-lock.json"
        previous.write_text(json.dumps(current), encoding="utf-8")
        lock = tools.load_tool_lock(previous)
        self.assertEqual(assemble_module._kit_plan("tar", None, lock), {})

    def test_each_kind_is_accepted_by_its_real_validator(self):
        for kind in KINDS:
            with self.subTest(kind):
                artifacts = self.assemble(kind, f"work-{kind}")
                approval, staging, _ = self.lane(artifacts)
                files = approval["files"]
                self.assertEqual(artifacts.root, self.root / f"work-{kind}" / kind)
                self.assertEqual(dict(artifacts.files), files)
                for name, raw in self.binaries.items():
                    self.assertEqual(files[f"bin/{name}"], {
                        "size": len(raw), "mode": "0755", "sha256": sha(raw)})
                prefix = "lib/intcad/mastra-agent/"
                self.assertEqual(
                    {name[len(prefix):]: (row["sha256"], row["mode"])
                     for name, row in files.items() if name.startswith(prefix)},
                    {name: (sha(raw), "0644" if name == "agent/main.mjs"
                            else f"{mode:04o}")
                     for name, (raw, mode) in AGENT_FILES.items()})
                disposition = json.loads(
                    artifacts.evidence["agentDisposition"].read_bytes())
                self.assertEqual(disposition["installedModeChanges"], [
                    {"path": "agent/main.mjs", "built": "0755",
                     "installed": "0644"}])
                self.assertEqual(files[prefix + "node_modules/proto/lib/empty.js"]["size"], 0)
                doc = "share/doc/intcad/"
                for target, origin in (
                    ("THIRD-PARTY-LICENSES.txt", "desktop/THIRD-PARTY-LICENSES.txt"),
                    ("ASSISTANT-THIRD-PARTY-NOTICES.txt",
                     "desktop/packages/assistant-web/THIRD-PARTY-NOTICES.txt"),
                    ("LICENSE-MIT", NOTICES + "LICENSE-MIT"),
                    ("LICENSE-APACHE", NOTICES + "LICENSE-APACHE"),
                    ("NOTICE", NOTICES + "NOTICE"),
                ):
                    self.assertEqual(files[doc + target]["sha256"],
                                     sha(SOURCE_FILES[origin]))
                self.assertEqual(
                    files[doc + "MASTRA-AGENT-NODE-LICENSE.txt"]["sha256"],
                    sha(AGENT_FILES["licenses/NODE-LICENSE.txt"][0]))
                metainfo = artifacts.stage / f"share/metainfo/{APP}.metainfo.xml"
                self.assertEqual(metainfo.read_bytes(),
                                 b'<release version="99.0.0" date="2026-12-14"/>\n')
                # The staged tree is exactly the inventory.
                seen = {path.relative_to(artifacts.stage).as_posix()
                        for path in artifacts.stage.rglob("*") if path.is_file()}
                self.assertEqual(seen, set(files))
                self.assertEqual(artifacts.file_count, len(files))
                inventory = json.loads(artifacts.inventory.read_bytes())
                self.assertEqual({name: {key: row[key] for key in
                                         ("size", "mode", "sha256")}
                                  for name, row in inventory["files"].items()}, files)
                # The document carries the digest of each evidence document.
                self.assertEqual(set(artifacts.evidence), producer.EVIDENCE)
                for key, path in artifacts.evidence.items():
                    self.assertEqual(approval["evidence"][key], sha(path.read_bytes()))
                    json.loads(path.read_bytes())
                self.assertEqual(
                    sorted(path.name for path in artifacts.evidence.values()),
                    ["agent-disposition.json", "client-validation.json",
                     "notice-disposition.json", "release-platform.json",
                     "toolchain.json"])
                self.assertEqual(
                    sorted(path.name for path in artifacts.kit.iterdir()),
                    sorted(["approval.json", *producer.FORMAT_TOOLS.get(kind, ())]))
                self.assertEqual(sha(artifacts.approval.read_bytes()),
                                 artifacts.approval_sha256)
                expected = ("intcad-client-linux-tarball-approval",
                            "intcad-client-linux-tarball-auxiliary") if kind == "tar" \
                    else (f"intcad-linux-{kind}-approval",
                          f"intcad-linux-{kind}-auxiliary")
                self.assertEqual((artifacts.approval_artifact,
                                  artifacts.auxiliary_artifact), expected)
                for archive, digest in (
                    (artifacts.kit_archive, artifacts.kit_archive_sha256),
                    (artifacts.auxiliary_archive, artifacts.auxiliary_archive_sha256),
                ):
                    self.assertEqual(sha(archive.read_bytes()), digest)

    def test_kit_members_are_the_pinned_tool_bytes_and_candidate_recipes(self):
        deb = self.assemble("deb", "w-deb")
        self.assertEqual((deb.kit / "nfpm").read_bytes(), TOOL_BYTES["nfpm"])
        self.assertEqual((deb.kit / "dpkg-deb").read_bytes(), TOOL_BYTES["dpkg-deb"])
        self.assertEqual((deb.kit / "nfpm.yaml").read_bytes(),
                         SOURCE_FILES["desktop/packaging/linux/nfpm.yaml"])
        self.assertEqual(stat.S_IMODE((deb.kit / "nfpm").stat().st_mode), 0o755)
        self.assertEqual(stat.S_IMODE((deb.kit / "postinst.sh").stat().st_mode), 0o644)
        image = self.assemble("appimage", "w-appimage")
        self.assertEqual((image.kit / "appimagetool").read_bytes(), APPIMAGETOOL)
        self.assertEqual((image.kit / "runtime").read_bytes(), RUNTIME)
        self.assertEqual((image.kit / "AppRun").read_bytes(),
                         SOURCE_FILES["desktop/packaging/linux/AppRun"])
        toolchain = json.loads(image.evidence["toolchain"].read_bytes())
        self.assertEqual(toolchain["lockSha256"], self.lock.sha256)
        self.assertEqual({row["member"] for row in toolchain["members"]},
                         producer.FORMAT_TOOLS["appimage"])

    def test_output_is_byte_identical_across_runs(self):
        for kind in KINDS:
            with self.subTest(kind):
                first = self.assemble(kind, f"one-{kind}")
                # Modes must not follow the caller's umask.
                previous = os.umask(0o077)
                try:
                    second = self.assemble(kind, f"two-{kind}")
                finally:
                    os.umask(previous)
                for name in ("stage", "kit", "evidence"):
                    self.assertEqual(tree_digest(first.root / name),
                                     tree_digest(second.root / name), name)
                for name in ("kit_archive", "auxiliary_archive", "inventory",
                             "approval"):
                    self.assertEqual(getattr(first, name).read_bytes(),
                                     getattr(second, name).read_bytes(), name)
                for path in first.stage.rglob("*"):
                    self.assertEqual(int(path.lstat().st_mtime), 0, path)

    def test_refuses_an_agent_that_is_not_linux_x86_64(self):
        self.refuses("agent target|agent inputs carry an invalid agent build",
                     agent=self.agent(target="aarch64-apple-darwin"))
        (self.agent_root / "agent.json").write_bytes(
            json.dumps({"target": "aarch64-apple-darwin"}).encode())
        self.refuses("agent target")

    def test_refuses_an_agent_tree_that_differs_from_its_build(self):
        build = self.agent()
        (self.agent_root / "agent/main.mjs").write_bytes(b"changed\n")
        self.refuses("differs from its build", agent=build)
        build = self.agent()
        (self.agent_root / "extra.js").write_bytes(b"extra\n")
        self.refuses("differs from its build", agent=build)
        build = self.agent()
        self.refuses("differs from its build",
                     agent=dataclasses.replace(
                         build, agent=dataclasses.replace(
                             build.agent, file_count=build.agent.file_count + 1)))
        os.unlink(self.agent_root / "extra.js")
        os.unlink(self.agent_root / "licenses/NODE-LICENSE.txt")
        self.refuses("required agent file")
        (self.agent_root / "licenses/NODE-LICENSE.txt").write_bytes(b"licence\n")
        (self.agent_root / "node").chmod(0o644)
        self.refuses("not executable")

    def disposition(self, artifacts):
        return json.loads(artifacts.evidence["agentDisposition"].read_bytes())

    def test_refuses_an_agent_that_did_not_pass_its_check(self):
        for check in ({"status": "FAIL", "logSha256": sha(b"log")},
                      {"status": "NOT_RUN", "reason": "not run"}, {}, None):
            with self.subTest(check=check):
                self.refuses("agent check", agent=self.agent(check=check))
        with self.assertRaisesRegex(assemble_module.Refused, "agent check"):
            assemble_module.stage(self.release, self.agent(check={"status": "FAIL"}),
                                  self.root / "stage-check", source=self.source)

    def test_agent_smoke_must_pass_and_local_reference_is_refused(self):
        not_run = {"status": "NOT_RUN", "reason": "the target is not this host",
                   "log": None, "logSha256": None}
        self.assertIs(self.disposition(self.assemble("tar", "passed"))[
            "localReference"], False)
        for smoke in ({"status": "FAIL", "logSha256": sha(b"log")},
                      {"status": "SKIPPED"}, {}, None,
                      {"status": "NOT_RUN", "reason": ""}, {"status": "NOT_RUN"}):
            with self.subTest(smoke=smoke):
                self.refuses("agent smoke", agent=self.agent(smoke=smoke))
        # A smoke that did not run is never a release build.
        with patch.object(tools, "host_target", return_value=LINUX):
            self.refuses("smoke did not run", agent=self.agent(smoke=not_run))
            with self.assertRaisesRegex(assemble_module.Refused, "smoke did not run"):
                assemble_module.stage(self.release, self.agent(smoke=not_run),
                                      self.root / "stage-smoke", source=self.source)
        for host in ("aarch64-apple-darwin", None):
            with self.subTest(host=host), \
                    patch.object(tools, "host_target", return_value=host):
                self.refuses("smoke did not run", agent=self.agent(smoke=not_run))
        self.refuses("local_reference", local_reference="yes")
        self.refuses("local_reference", local_reference=True)

    def test_refuses_colliding_paths(self):
        # An agent file may never land on a payload or documentation path.
        (self.agent_root / "intcad").write_bytes(b"agent file\n")
        with patch.object(assemble_module, "AGENT", "bin/"):
            self.refuses("collides")
        os.unlink(self.agent_root / "intcad")
        (self.agent_root / "Node").write_bytes(b"case twin\n")
        self.refuses("collides")

    def test_refuses_anything_outside_the_staged_root(self):
        build = self.agent()
        row = dict(build.agent.inventory[0], path="../escape")
        self.refuses("unsafe", agent=dataclasses.replace(
            build, agent=dataclasses.replace(
                build.agent, inventory=(row, *build.agent.inventory[1:]))))
        outside = self.root / "outside.txt"
        outside.write_bytes(b"outside\n")
        notice = self.source / NOTICES / "NOTICE"
        notice.unlink()
        notice.symlink_to(outside)
        self.refuses("not a regular file", rebind=False)
        notice.unlink()
        notice.write_bytes(SOURCE_FILES[NOTICES + "NOTICE"])
        shutil.move(self.source / "desktop/packaging", self.root / "moved")
        (self.source / "desktop/packaging").symlink_to(self.root / "moved")
        self.refuses("not a regular file", rebind=False)

    def test_refuses_a_source_that_is_not_the_admitted_tree(self):
        recipe = self.source / "desktop/packaging/linux/nfpm.yaml"
        raw = recipe.read_bytes()
        cases = {
            "changed recipe": lambda: recipe.write_bytes(raw + b"# changed\n"),
            "added file": lambda: (self.source / "desktop/extra").write_bytes(b"x"),
            "executable recipe": lambda: recipe.chmod(0o755),
            "removed file": lambda: (
                self.source / "desktop/packaging/notices/README").unlink(),
        }
        for label, change in cases.items():
            with self.subTest(label):
                self.rebind()
                change()
                for kind in ("tar", "deb"):
                    self.refuses("differs from the admitted tree", kind=kind,
                                 rebind=False)
                with self.assertRaisesRegex(assemble_module.Refused,
                                            "differs from the admitted tree"):
                    assemble_module.stage(self.release, self.agent(),
                                          self.root / f"stage-{label[:5]}",
                                          source=self.source)

    def test_a_source_file_is_verified_again_when_it_is_read(self):
        real = package_inputs.read_candidate
        for name, kind in (("desktop/packaging/linux/postinst.sh", "deb"),
                           ("desktop/packaging/linux/AppRun", "appimage"),
                           (f"desktop/assets/platforms/linux/{APP}.desktop", "tar"),
                           ("desktop/ATTRIBUTION.md", "tar")):
            def then_change(source, release, name=name):
                candidate = real(source, release)
                (source / name).write_bytes(b"changed after the tree was read\n")
                return candidate

            with self.subTest(name), patch.object(
                    package_inputs, "read_candidate", side_effect=then_change):
                self.refuses("differs from the admitted tree", kind=kind)

    def test_evidence_names_the_admitted_tree_and_each_source_blob(self):
        def blob(raw):
            return hashlib.sha1(b"blob %d\0" % len(raw) + raw).hexdigest()

        artifacts = self.assemble("deb", "blobs")
        tree = self.binding["sourceTree"]
        for key, path in artifacts.evidence.items():
            with self.subTest(key):
                self.assertEqual(json.loads(path.read_bytes())["source"], {
                    "revision": self.binding["sourceRevision"], "tree": tree})
        toolchain = json.loads(artifacts.evidence["toolchain"].read_bytes())
        self.assertEqual(
            {row["member"]: row.get("gitBlob") for row in toolchain["members"]},
            {"nfpm": None, "dpkg-deb": None,
             "nfpm.yaml": blob(RECIPE), "postinst.sh": blob(SCRIPT)})
        notices = json.loads(
            artifacts.evidence["noticeDisposition"].read_bytes())["notices"]
        self.assertEqual(notices["share/doc/intcad/NOTICE"]["gitBlob"],
                         blob(SOURCE_FILES[NOTICES + "NOTICE"]))
        self.assertNotIn("gitBlob",
                         notices["share/doc/intcad/MASTRA-AGENT-NODE-LICENSE.txt"])
        inventory = json.loads(artifacts.inventory.read_bytes())["files"]
        self.assertEqual(
            inventory[f"share/metainfo/{APP}.metainfo.xml"]["templateGitBlob"],
            blob(SOURCE_FILES[f"desktop/assets/platforms/linux/{APP}.metainfo.xml.in"]))
        self.assertEqual(
            inventory[f"share/applications/{APP}.desktop"]["gitBlob"],
            blob(SOURCE_FILES[f"desktop/assets/platforms/linux/{APP}.desktop"]))

    def test_refuses_missing_licence_files(self):
        for name in (NOTICES + "LICENSE-MIT", NOTICES + "LICENSE-APACHE",
                     NOTICES + "NOTICE", "desktop/THIRD-PARTY-LICENSES.txt",
                     "desktop/packaging/notices/WEB-VIEW-PLATFORM-NOTICES.txt"):
            with self.subTest(name):
                path = self.source / name
                raw = path.read_bytes()
                path.unlink()
                self.refuses("is missing")
                path.write_bytes(b"")
                self.refuses("is empty")
                path.write_bytes(raw)

    def test_product_notices_are_the_reviewed_bytes(self):
        for name in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE"):
            with self.subTest(name):
                path = self.source / NOTICES / name
                raw = path.read_bytes()
                path.write_bytes(raw + b"changed\n")
                self.refuses("reviewed product notice")
                path.write_bytes(raw)
                # A file at the old root location is not what is installed.
                (self.source / "desktop" / name).write_bytes(b"other\n")
        artifacts = self.assemble("tar", "root-copies")
        self.assertEqual(artifacts.files["share/doc/intcad/NOTICE"]["sha256"],
                         sha(SOURCE_FILES[NOTICES + "NOTICE"]))

    def test_refuses_inconsistent_release_inputs_and_bad_arguments(self):
        self.refuses("unknown package kind", kind="snap")
        self.refuses("verified payload", release=dataclasses.replace(
            self.release, facts={**self.facts, "runId": 457}))
        bad_shared = dataclasses.replace(
            self.shared_inputs, binding={**self.binding, "version": "1.0"})
        self.refuses("binding", release=dataclasses.replace(
            self.release, shared=bad_shared))
        self.refuses("creation time", release=dataclasses.replace(
            self.release, shared=dataclasses.replace(
                self.shared_inputs, created_at="today")))
        self.payload.write_bytes(self.payload.read_bytes() + b"\0")
        self.refuses("payload archive")

    def test_refuses_tools_that_differ_from_the_lane(self):
        rows, _ = lock_entries()
        rows[0]["executable"]["sha256"] = sha(b"another tar")
        path = self.root / "other-lock.json"
        path.write_bytes(lock_bytes(rows))
        self.refuses("Jammy", tools=tools.load_tool_lock(path))
        template = self.source / "desktop/packaging/linux/nfpm.yaml"
        template.write_bytes(b"contents: []\n")
        self.refuses("layout", kind="deb")
        self.refuses("layout", kind="rpm")

    def test_work_directory_must_be_new(self):
        self.assemble("tar", "again")
        with self.assertRaises(assemble_module.Refused):
            self.assemble("tar", "again")


class SharedStageTests(Case):
    """One staged tree serves the four lanes without weakening a lane's checks."""

    def shared(self, name="shared", **changes):
        if "release" not in changes:
            self.rebind()
        return assemble_module.stage(
            changes.get("release", self.release), changes.get("agent") or self.agent(),
            self.root / name, source=self.source)

    def test_four_documents_come_from_one_staged_tree(self):
        staged = self.shared()
        self.assertEqual(sha(staged.auxiliary_archive.read_bytes()),
                         staged.auxiliary_archive_sha256)
        for kind in KINDS:
            with self.subTest(kind):
                alone = self.assemble(kind, f"alone-{kind}")
                artifacts = self.assemble(kind, "with-shared", staged=staged)
                self.assertEqual(artifacts.root, self.root / "with-shared" / kind)
                self.assertEqual(artifacts.stage, staged.stage)
                self.assertEqual(artifacts.auxiliary_archive, staged.auxiliary_archive)
                self.assertFalse((artifacts.root / "stage").exists())
                self.assertFalse((artifacts.root / "auxiliary.zip").exists())
                # Byte for byte what a lane staged on its own gets.
                for name in ("approval", "kit_archive", "auxiliary_archive", "inventory"):
                    self.assertEqual(getattr(artifacts, name).read_bytes(),
                                     getattr(alone, name).read_bytes(), name)
                self.assertEqual(tree_digest(artifacts.stage), tree_digest(alone.stage))
                self.assertEqual(tree_digest(artifacts.root / "evidence"),
                                 tree_digest(alone.root / "evidence"))
                self.lane(artifacts)

    def test_refuses_a_staged_tree_of_another_release_or_agent(self):
        staged = self.shared()
        changed_shared = dataclasses.replace(
            self.shared_inputs, created_at="2026-12-15T10:00:00Z")
        self.refuses("another release or agent", staged=staged,
                     release=dataclasses.replace(
                         self.release, shared=changed_shared),
                     agent=dataclasses.replace(
                         self.agent(), shared=changed_shared))
        (self.agent_root / "agent/main.mjs").write_bytes(b"another build\n")
        self.refuses("another release or agent", staged=staged)
        self.refuses("invalid staged tree", staged=object())

    def test_refuses_a_staged_tree_with_another_source(self):
        staged = self.shared()
        # Another directory, however alike, must itself be the admitted tree.
        other = self.root / "other-source"
        shutil.copytree(self.source, other)
        self.assemble("deb", "same-tree", staged=staged, source=other, rebind=False)
        (other / "desktop/packaging/linux/postinst.sh").write_bytes(b"#!/bin/sh\ncurl x\n")
        self.refuses("differs from the admitted tree", kind="deb", staged=staged,
                     source=other, rebind=False)
        # A release admitted with that other tree is another release.
        (self.source / "desktop/packaging/linux/postinst.sh").write_bytes(
            b"#!/bin/sh\ncurl x\n")
        self.refuses("another release or agent", kind="deb", staged=staged)

    def test_refuses_a_staged_tree_or_archive_changed_after_staging(self):
        staged = self.shared()
        notice = staged.stage / "share/doc/intcad/NOTICE"
        raw = notice.read_bytes()
        notice.write_bytes(raw[::-1])
        self.refuses("staged tree differs", staged=staged)
        notice.write_bytes(raw)
        notice.chmod(0o755)
        self.refuses("staged tree differs", staged=staged)
        notice.chmod(0o644)
        (staged.stage / "share/extra").write_bytes(b"extra\n")
        self.refuses("staged tree differs", staged=staged)
        (staged.stage / "share/extra").unlink()
        self.assemble("tar", "restored", staged=staged)
        archive = staged.auxiliary_archive.read_bytes()
        staged.auxiliary_archive.write_bytes(archive[:-1] + bytes([archive[-1] ^ 1]))
        self.refuses("auxiliary archive differs", staged=staged)

    def test_staging_refuses_what_assembly_refuses(self):
        with self.assertRaisesRegex(
                assemble_module.Refused,
                "agent target|agent inputs carry an invalid agent build"):
            self.shared("bad-agent", agent=self.agent(target="aarch64-apple-darwin"))
        (self.source / NOTICES / "NOTICE").unlink()
        with self.assertRaisesRegex(assemble_module.Refused, "is missing"):
            self.shared("bad-source")
        self.assertFalse((self.root / "bad-source").exists())


def data_tar(root):
    """Stand in for ``dpkg-deb --fsys-tarfile``: the data tar of ``root/usr``."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w") as archive:
        def as_nfpm(member):
            member.uid = member.gid = 0
            member.uname = member.gname = "root"
            if member.isdir():
                member.mode = 0o755
            return member

        archive.add(root / "usr", arcname="./usr", filter=as_nfpm)
    return buffer.getvalue()


def newc(root):
    """Stand in for ``rpm2cpio`` on an nfpm package: absolute member names."""
    out = io.BytesIO()

    def member(name, mode, raw):
        path = name.encode() + b"\0"
        fields = (0, mode, 0, 0, 1, 0, len(raw), 0, 0, 0, 0, len(path), 0)
        out.write(b"070701" + b"".join(b"%08X" % field for field in fields) + path)
        out.write(bytes(-(110 + len(path)) % 4) + raw + bytes(-len(raw) % 4))

    for path in sorted((root / "usr").rglob("*")):
        info = path.lstat()
        member("/" + path.relative_to(root).as_posix(), info.st_mode,
               b"" if path.is_dir() else path.read_bytes())
    member("TRAILER!!!", 0, b"")
    return out.getvalue()


class LaneTests(Case):
    """The lanes' own staging, tool intake and readback on the assembled inputs."""

    def test_deb_and_rpm_producers_read_the_staged_tree_back(self):
        for kind, magic in (("deb", b"!<arch>\n"), ("rpm", b"\xed\xab\xee\xdb")):
            with self.subTest(kind):
                artifacts = self.assemble(kind, f"lane-{kind}")
                approval, staging, inputs = self.lane(artifacts)
                answers = rpm_answers(approval["files"], "99.0.0")

                def run(argv, *, cwd, env, stdout, kind=kind, magic=magic):
                    name = Path(argv[0]).name
                    self.assertEqual(Path(argv[0]).read_bytes(), TOOL_BYTES[name])
                    if name == "nfpm":
                        self.assertEqual(env["VERSION"], "99.0.0")
                        # The release date the assembled metadata carries.
                        self.assertEqual(env["SOURCE_DATE_EPOCH"], str(EPOCH))
                        Path(argv[-1]).write_bytes(
                            deb_container() if kind == "deb" else magic + b"fixture")
                    elif name == "rpm" and argv[3] in readback.RPM_QUERIES.values():
                        stdout.write(next(
                            answers[key] for key, query in readback.RPM_QUERIES.items()
                            if query == argv[3]))
                    elif name == "rpm":
                        # As nfpm: the recorded archive size is the file bytes.
                        stdout.write(b"%d" % artifacts.total_bytes
                                     if "%{LONGARCHIVESIZE}" in argv
                                     else b"intcad 99.0.0 x86_64")
                    elif "--ctrl-tarfile" in argv:
                        stdout.write(control_tar(approval["files"], "99.0.0", sums={
                            name: hashlib.md5((cwd / "usr" / name).read_bytes()).hexdigest()
                            for name in approval["files"]}))
                    else:
                        stdout.write(data_tar(cwd))
                    if hasattr(stdout, "flush"):
                        stdout.flush()

                def decode(argv, *, cwd, env, stdout):
                    self.assertEqual(Path(argv[0]).read_bytes(),
                                     TOOL_BYTES["rpm2cpio"])
                    stdout.write(newc(cwd))
                    stdout.flush()
                    return 1

                with patch.object(deb_lane, "_run", side_effect=run), \
                        patch.object(deb_lane, "_run_status", side_effect=decode):
                    package = deb_lane.produce(
                        assets={name: staging / name
                                for name in producer.FORMAT_TOOLS[kind]},
                        output=artifacts.root / "out", inputs=inputs,
                        format_name=kind)
                self.assertEqual(package.name, f"intcad-99.0.0-linux-x86_64.{kind}")

    def test_appimage_producer_reads_the_staged_tree_back(self):
        artifacts = self.assemble("appimage", "lane-appimage")
        _, staging, inputs = self.lane(artifacts)

        def run(argv, *, cwd, env, stdout):
            name = Path(argv[0]).name
            if name == "appimagetool":
                self.assertEqual(Path(argv[0]).read_bytes(), APPIMAGETOOL)
                self.assertEqual(env["SOURCE_DATE_EPOCH"], str(EPOCH))
                Path(argv[-1]).write_bytes(
                    RUNTIME + b"hsqs" + bytes(4) + EPOCH.to_bytes(4, "little"))
            else:
                self.assertEqual(Path(argv[0]).read_bytes(), TOOL_BYTES["unsquashfs"])
                shutil.copytree(cwd / "Intcad.AppDir", argv[argv.index("-d") + 1],
                                symlinks=True)

        with patch.object(appimage_lane, "_run", side_effect=run):
            package = appimage_lane.produce(
                assets={name: staging / name
                        for name in producer.FORMAT_TOOLS["appimage"]},
                output=artifacts.root / "out", inputs=inputs)
        self.assertEqual(package.name, "intcad-99.0.0-linux-x86_64.AppImage")

    def test_tar_producer_runs_for_real_on_the_measured_jammy_image(self):
        artifacts = self.assemble("tar", "lane-tar")
        _, _, inputs = self.lane(artifacts)
        if not all(Path(f"/usr/bin/{tool}").is_file()
                   and sha(Path(f"/usr/bin/{tool}").read_bytes()) == digest
                   for tool, digest in producer.JAMMY_TOOLS.items()):
            real_tools.missing("requires the previously measured Jammy image")
        digests = set()
        for name in ("first", "second"):
            tarball, handoff = producer.produce_from_verified_payload(
                output=artifacts.root / name, **inputs)
            self.assertEqual(json.loads(handoff.read_bytes())["tarball"]["sha256"],
                             sha(tarball.read_bytes()))
            digests.add(sha(tarball.read_bytes()))
            with tarfile.open(tarball) as archive:
                names = archive.getnames()
        self.assertEqual(len(digests), 1)
        self.assertIn("intcad-99.0.0-linux-x86_64/lib/intcad/mastra-agent/agent.json",
                      names)


if __name__ == "__main__":
    unittest.main()
