"""Offline contract for the control-only release_stage job.

Every fixture is synthetic bytes, API-shaped GitHub responses and private Git
repositories in a temporary directory. No test opens a network connection,
reads a real credential, uploads an artifact, signs or publishes a release.
"""

from contextlib import redirect_stderr, redirect_stdout
from copy import deepcopy
from datetime import datetime, timezone
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZipFile

import client_release_contract as contract_module
import flatpak_git
import linux_build_payload as payload
import linux_appimage_zsync as zsync
import linux_tar_smoke_host as smoke_host
import linux_tarball_workflow as intake
import package_assemble
import package_inputs
import package_inputs_workflow as inputs_flow
import package_tools
from test_linux_appimage_producer import synthetic_appimage
from test_linux_appimage_zsync import zsync_bytes
from test_package_inputs import FakeReader, encode, git, sha

import release_publish
import release_stage


REPOSITORY_ID = payload.REPOSITORY_ID
REPOSITORY = payload.REPOSITORY
RUN_ID = 47414539506
ACTOR_ID = "61653609"
CALLER_REF = (
    "intgral-ai/intcad-client/.github/workflows/"
    "desktop-release.yml@refs/heads/main")
VERSION = "0.1.4"
EPOCH = 1700000000
NOW = datetime(2026, 12, 15, 12, 0, tzinfo=timezone.utc)
EXPIRES = "2099-01-01T00:00:00Z"
TOKEN = "synthetic-release-stage-token"
SAFE_NOTES = b"# Intcad 0.1.4\n\nLinux, Windows and macOS packages are here.\n"
CONTRACT_RELATIVE = ".github/release-drafts/client_release_formats.v1.json"
LOCK_RELATIVE = ".github/release-drafts/package_tools.lock.json"
SMOKE_CONTROL_RELATIVE = ".github/release-drafts/linux_tar_smoke_control.json"
SMOKE_MEMBER = "smoke-evidence.json"
HERE = Path(__file__).resolve().parent
PACKAGE_LANES = (
    ("LINUX_TAR_INPUT", "tar", "tar.gz",
     "intcad-client-linux-tarball-x86_64"),
    ("LINUX_DEB", "deb", "deb", "intcad-client-linux-deb-x86_64"),
    ("LINUX_RPM", "rpm", "rpm", "intcad-client-linux-rpm-x86_64"),
    ("LINUX_APPIMAGE", "appimage", "appimage",
     "intcad-client-linux-appimage-x86_64"),
    ("LINUX_ARCH", "arch", "arch", "intcad-private-arch"),
    ("LINUX_FLATPAK", "flatpak", "flatpak", "intcad-private-flatpak"),
    ("WINDOWS_MSI", "msi", "msi", "intcad-private-msi"),
    ("MACOS_DMG", "dmg", "dmg", "intcad-private-dmg"),
)
ALIASES = {
    "appimage": "intcad-linux-x86_64.AppImage",
    "deb": "intcad-linux-x86_64.deb",
    "rpm": "intcad-linux-x86_64.rpm",
    "flatpak": "intcad-linux-x86_64.flatpak",
    "msi": "intcad-windows-x64.msi",
}


def zip_archive(members):
    stream = io.BytesIO()
    with ZipFile(stream, "w", compression=ZIP_DEFLATED) as archive:
        for name, content in members.items():
            archive.writestr(name, content)
    return stream.getvalue()


def bare_digest(data):
    return hashlib.sha256(data).hexdigest()


class ReleaseStageFixture(unittest.TestCase):
    """One protected same-run release with fixture artifacts and Git checkouts."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.runner_serial = 0
        self.control = self.directory / "control"
        self.control.mkdir()
        contract_raw = (HERE / "client_release_formats.v1.json").read_bytes()
        self.contract = contract_module.load_contract(contract_raw)
        smoke_control_raw = (
            HERE / "linux_tar_smoke_control.json").read_bytes()
        self.smoke_control_doc = json.loads(
            smoke_control_raw.decode("utf-8"))
        self.smoke_control_digest = sha(smoke_control_raw)
        lock = json.loads((HERE / "package_tools.lock.json").read_text(encoding="utf-8"))
        self.git_archive = b"synthetic git-2.56.1 source archive fixture\n"
        for row in lock["tools"]:
            if row["name"] == flatpak_git.SOURCE_TOOL:
                row["sha256"] = sha(self.git_archive)
                row["bytes"] = len(self.git_archive)
        lock_raw = (json.dumps(lock, indent=2) + "\n").encode("utf-8")
        for relative, raw in (
            (CONTRACT_RELATIVE, contract_raw),
            (LOCK_RELATIVE, lock_raw),
            (SMOKE_CONTROL_RELATIVE, smoke_control_raw),
        ):
            path = self.control / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        git(self.control, "init", "-q")
        git(self.control, "add", "-A")
        git(self.control, "commit", "-qm", "control fixture")
        self.workflow_sha = git(self.control, "rev-parse", "HEAD")
        self.tools_lock = package_tools.load_tool_lock(self.control / LOCK_RELATIVE)
        self.source_tool = self.tools_lock.tool(flatpak_git.SOURCE_TOOL)
        self.binding = sha(b"synthetic release binding")
        self.qualification = sha(b"synthetic qualification")
        self.lock_sha = sha(b"synthetic source lock")

        self.candidate = self.directory / "candidate"
        self.build_candidate(notes=SAFE_NOTES, tracked=True)
        self.build_artifacts()
        self.pins = {}
        self.env = {}
        self.refresh_pins_and_env()

    # ----- fixture construction --------------------------------------------

    def build_candidate(self, *, notes=None, tracked=True, extra=None):
        if self.candidate.exists():
            shutil.rmtree(self.candidate)
        self.candidate.mkdir()
        (self.candidate / "desktop").mkdir()
        (self.candidate / "desktop/Cargo.lock").write_bytes(b"fixture lock\n")
        note_path = self.candidate / f"docs/release-notes-{VERSION}.md"
        if notes is not None and tracked:
            note_path.parent.mkdir(parents=True, exist_ok=True)
            note_path.write_bytes(notes)
        if extra:
            for relative, raw in extra.items():
                path = self.candidate / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(raw)
        git(self.candidate, "init", "-q")
        git(self.candidate, "add", "-A")
        git(self.candidate, "commit", "--allow-empty", "-qm", "candidate fixture")
        if notes is not None and not tracked:
            note_path.parent.mkdir(parents=True, exist_ok=True)
            note_path.write_bytes(notes)
        self.source_revision = git(self.candidate, "rev-parse", "HEAD")
        self.source_tree = git(self.candidate, "rev-parse", "HEAD^{tree}")

    def package_name(self, format_name):
        for row in self.contract.rows:
            if row.format == format_name:
                return row.asset.replace("{version}", VERSION)
        raise AssertionError(format_name)

    def make_smoke_evidence(self, *, tarball=None, **changes):
        tar_name = self.package_name("tar.gz")
        content = (self.package_contents["tar.gz"]
                   if tarball is None else tarball)
        runner = self.smoke_control_doc["runner"]
        document = {
            "schemaVersion": 1,
            "kind": intake.SMOKE_EVIDENCE_KIND,
            "consumer": "tar",
            "inputVerified": True,
            "qualified": False,
            "lifecycle": "PARTIAL",
            "productAcceptance": "NOT_RUN",
            "repositoryId": REPOSITORY_ID,
            "runId": RUN_ID,
            "runAttempt": 1,
            "workflowSha": self.workflow_sha,
            "bindingSha256": self.binding,
            "tarball": {
                "name": tar_name,
                "sha256": sha(content),
                "bytes": len(content),
            },
            "target": payload.TARGET,
            "controlSha256": self.smoke_control_digest,
            "runner": {
                "protocol": self.smoke_control_doc["runnerProtocol"],
                "path": runner["path"],
                "sha256": runner["sha256"],
            },
            "host": {
                "label": smoke_host.LABEL,
                "environment": "github-hosted",
                "arch": "x86_64",
                "imageOs": smoke_host.IMAGE_OS,
                "imageVersion": "20261201.1.0",
                "os": {"id": "ubuntu", "versionId": "22.04"},
                "kernel": "6.8.0-fixture",
                "glibc": smoke_host.GLIBC,
                "python": {
                    "path": smoke_host.PYTHON,
                    "sha256": sha(b"fixture python"),
                },
                "bubblewrap": {
                    "path": smoke_host.BWRAP,
                    "version": smoke_host.BWRAP_VERSION,
                    "sha256": smoke_host.BWRAP_SHA256,
                },
                "userNamespaces": "PASS",
                "libraries": {
                    name: "1.0-fixture"
                    for name in smoke_host.RUNTIME_LIBRARIES
                },
            },
            "install": {
                "verified": True,
                "root": tar_name.removesuffix(".tar.gz"),
                "files": 4,
                "directories": 7,
                "bytes": len(content),
                "inventorySha256": sha(b"fixture inventory"),
            },
            "checks": [
                {
                    "id": "desktop-version", "status": "PASS",
                    "value": f"intcad {VERSION}",
                },
                {
                    "id": "cli-version", "status": "PASS",
                    "value": f"intcad-cli {VERSION}",
                },
                {
                    "id": "cli-save-reopen", "status": "PASS",
                    "saveVolumesMm3": [6000],
                    "reopenVolumesMm3": [6000],
                    "savedBytes": 128,
                    "savedSha256": sha(b"fixture saved model"),
                },
            ],
            "notRun": list(intake.SMOKE_NOT_RUN),
        }
        document.update(changes)
        return document

    @staticmethod
    def canonical_evidence(document):
        return (json.dumps(
            document, sort_keys=True, separators=(",", ":")) + "\n"
        ).encode("utf-8")

    def build_artifacts(self):
        self.artifacts = {}
        self.artifact_archives = {}
        self.artifact_names = {}
        self.artifact_ids = {}
        self.package_contents = {}
        self.next_artifact_id = 8101
        for prefix, key, format_name, artifact_name in PACKAGE_LANES:
            name = self.package_name(format_name)
            if format_name == "appimage":
                content = synthetic_appimage()
            else:
                content = f"synthetic {format_name} package bytes\n".encode()
            self.package_contents[format_name] = content
            if format_name == "tar.gz":
                handoff = b'{"schemaVersion":1,"fixture":"handoff"}\n'
                self.tar_handoff = handoff
                outer = zip_archive({
                    name: content, "tar-handoff.json": handoff,
                })
            else:
                outer = zip_archive({name: content})
            self.add_artifact(
                artifact_name, outer, artifact_ids_key=format_name)
        self.appimage_name = self.package_name("appimage")
        appimage = self.package_contents["appimage"]
        self.zsync_name = self.appimage_name + ".zsync"
        self.zsync_raw = zsync_bytes(
            name=self.appimage_name, length=len(appimage),
            sha1=hashlib.sha1(appimage).hexdigest(), epoch=EPOCH)
        self.add_artifact(
            "intcad-linux-appimage-zsync",
            zip_archive({self.zsync_name: self.zsync_raw}),
            artifact_ids_key="zsync")
        self.git_name = "git-2.56.1.tar.xz"
        self.add_artifact(
            "intcad-git-source",
            zip_archive({self.git_name: self.git_archive}),
            artifact_ids_key="git")
        self.smoke_evidence = self.make_smoke_evidence()
        self.smoke_evidence_raw = self.canonical_evidence(self.smoke_evidence)
        self.add_artifact(
            "intcad-linux-tar-smoke",
            zip_archive({SMOKE_MEMBER: self.smoke_evidence_raw}),
            artifact_ids_key="smoke")
        self.next_artifact_id = 8201
        self.rebuild_routes()

    def add_artifact(self, name, archive, *, artifact_id=None,
                     artifact_ids_key=None):
        if not hasattr(self, "next_artifact_id"):
            self.next_artifact_id = 8101
        if artifact_id is None:
            artifact_id = self.next_artifact_id
            self.next_artifact_id += 1
        record = {
            "id": artifact_id,
            "name": name,
            "expired": False,
            "expires_at": EXPIRES,
            "size_in_bytes": len(archive),
            "digest": sha(archive),
            "workflow_run": {
                "id": RUN_ID,
                "repository_id": REPOSITORY_ID,
                "head_repository_id": REPOSITORY_ID,
                "head_branch": "main",
                "head_sha": self.workflow_sha,
            },
        }
        self.artifacts[artifact_id] = record
        self.artifact_archives[artifact_id] = archive
        self.artifact_names[artifact_id] = name
        if artifact_ids_key is not None:
            self.artifact_ids[artifact_ids_key] = artifact_id
        return artifact_id, record

    def replace_artifact(self, artifact_id, archive, *, name=None):
        record = self.artifacts[artifact_id]
        record = dict(record)
        record["size_in_bytes"] = len(archive)
        record["digest"] = sha(archive)
        if name is not None:
            record["name"] = name
            self.artifact_names[artifact_id] = name
        self.artifacts[artifact_id] = record
        self.artifact_archives[artifact_id] = archive
        self.rebuild_routes()
        return record

    def rebuild_routes(self):
        records = [self.artifacts[key] for key in sorted(self.artifacts)]
        listing_route = (
            f"repos/{REPOSITORY}/actions/runs/{RUN_ID}/artifacts"
            "?per_page=100&page=1")
        routes = {
            listing_route: encode({
                "total_count": len(records),
                "artifacts": deepcopy(records),
            }),
        }
        for artifact_id, record in self.artifacts.items():
            routes[f"repos/{REPOSITORY}/actions/artifacts/{artifact_id}"] = \
                encode(record)
            routes[f"repos/{REPOSITORY}/actions/artifacts/{artifact_id}/zip"] = \
                self.artifact_archives[artifact_id]
        self.routes = routes

    def new_reader(self):
        return FakeReader(self.routes)

    def make_pins(self):
        linux_format = {
            "approvalMember": "approval-flatpak.zip",
            "approvalArchiveSha256": sha(b"approval zip"),
            "approvalSha256": sha(b"approval json"),
            "approvalArtifact": "intcad-flatpak-approval",
            "evidence": {
                "runtimeAbi": {
                    "member": "evidence-flatpak-runtimeAbi.json",
                    "sha256": sha(b"runtime abi"),
                },
                "toolchain": {
                    "member": "evidence-flatpak-toolchain.json",
                    "sha256": sha(b"toolchain"),
                },
            },
        }
        members = {
            "approval-flatpak.zip": linux_format["approvalArchiveSha256"],
            "evidence-flatpak-runtimeAbi.json": sha(b"runtime abi"),
            "evidence-flatpak-toolchain.json": sha(b"toolchain"),
        }
        platform, target = package_assemble.LANE_PLATFORMS["linux"]
        git_record = self.artifacts[self.artifact_ids["git"]]
        return {
            "schemaVersion": 1,
            "kind": inputs_flow.PINS_KIND,
            "lane": "flatpak",
            "run": {
                "id": RUN_ID, "attempt": 1,
                "workflowSha": self.workflow_sha,
            },
            "version": VERSION,
            "bindingSha256": self.binding,
            "source": {
                "revision": self.source_revision,
                "tree": self.source_tree,
                "lockSha256": self.lock_sha,
            },
            "sourceDateEpoch": str(EPOCH),
            "toolLockSha256": self.tools_lock.sha256,
            "artifacts": {
                "admission": {
                    "name": "intcad-release-admission",
                    "artifactId": 8100, "digest": sha(b"admission"),
                    "size": 42,
                },
                "payload": {
                    "name": "intcad-desktop-build-jammy-x86_64",
                    "artifactId": 8101, "digest": sha(b"payload"),
                    "size": 43,
                },
                "receipt": {
                    "name": "intcad-desktop-build-jammy-x86_64-upload-receipt",
                    "artifactId": 8102, "digest": sha(b"receipt"),
                    "size": 44,
                },
                "agentTree": {
                    "name": "intcad-agent-tree-linux-x64",
                    "artifactId": 8103, "digest": sha(b"agent"),
                    "size": 45,
                },
            },
            "agent": {
                "lane": "linux", "platform": platform, "target": target,
                "treeSha256": sha(b"tree"), "recordSha256": sha(b"record"),
            },
            "members": members,
            "formats": {"flatpak": linux_format},
            "upload": {
                "artifactName": "intcad-package-inputs-flatpak",
                "artifactId": 9101,
                "digest": sha(b"flatpak outer upload"),
            },
            "linux": {
                "pinsSha256": sha(b"linux pins"),
                "upload": {
                    "artifactName": "intcad-package-inputs-linux",
                    "artifactId": 9100,
                    "digest": sha(b"linux outer upload"),
                },
                "stage": {
                    "identity": sha(b"stage identity"),
                    "auxiliaryMember": "auxiliary.zip",
                    "auxiliarySha256": sha(b"auxiliary"),
                    "predictedTarball": {
                        "name": f"intcad-{VERSION}-linux-x86_64.tar.gz",
                        "sha256": sha(self.package_contents["tar.gz"]),
                        "bytes": len(self.package_contents["tar.gz"]),
                    },
                },
            },
            "runtimeCheck": {
                "artifactName": "intcad-flatpak-runtime-check",
                "artifactId": 9102,
                "digest": sha(b"runtime outer"),
                "members": {
                    "runtime.json": sha(b"runtime json"),
                    "extra.tar": sha(b"extra tar"),
                },
            },
            "gitSource": {
                "tool": flatpak_git.SOURCE_TOOL,
                "version": flatpak_git.GIT_VERSION,
                "member": self.git_name,
                "memberSha256": self.source_tool.sha256,
                "bytes": self.source_tool.bytes,
                "upload": {
                    "artifactName": "intcad-git-source",
                    "artifactId": git_record["id"],
                    "digest": git_record["digest"],
                },
            },
        }

    def refresh_pins_and_env(self):
        self.pins = self.make_pins()
        self.pins_text = json.dumps(
            self.pins, sort_keys=True, separators=(",", ":"))
        self.env = {
            "INTCAD_RELEASE_STAGE_POLICY_ENABLED": "true",
            "INTCAD_RELEASE_STAGE_CONTROL": str(self.control),
            "INTCAD_RELEASE_STAGE_REPOSITORY": str(self.candidate),
            "GITHUB_RUN_ID": str(RUN_ID),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": self.workflow_sha,
            "GITHUB_WORKFLOW_REF": CALLER_REF,
            "GITHUB_REPOSITORY": REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(REPOSITORY_ID),
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_ACTOR_ID": ACTOR_ID,
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "INTCAD_RELEASE_STAGE_TOKEN": TOKEN,
            "ADMIT_SOURCE_COMMIT": self.source_revision,
            "ADMISSION_APPROVED": "true",
            "ADMISSION_BINDING_SHA256": self.binding,
            "ADMISSION_QUALIFICATION_SHA256": self.qualification,
            "ADMISSION_SOURCE_REVISION": self.source_revision,
            "ADMISSION_SOURCE_TREE": self.source_tree,
            "ADMISSION_LOCK_SHA256": self.lock_sha,
            "ADMISSION_VERSION": VERSION,
            "ADMISSION_SOURCE_DATE_EPOCH": str(EPOCH),
            "ADMISSION_WORKFLOW_SHA": self.workflow_sha,
            "ADMISSION_RUN_ID": str(RUN_ID),
            "ADMISSION_RUN_ATTEMPT": "1",
            "LINUX_TAR_SMOKE_VERIFIED": "true",
            "INPUTS_FLATPAK_PINS": self.pins_text,
        }
        smoke_record = self.artifacts[self.artifact_ids["smoke"]]
        self.env["LINUX_TAR_SMOKE_ARTIFACT_ID"] = str(smoke_record["id"])
        self.env["LINUX_TAR_SMOKE_ARCHIVE_SHA256"] = smoke_record["digest"]
        for prefix, key, format_name, artifact_name in PACKAGE_LANES:
            artifact_id = self.artifact_ids[format_name]
            record = self.artifacts[artifact_id]
            content = self.package_contents[format_name]
            self.env[f"{prefix}_VERIFIED"] = "true"
            self.env[f"{prefix}_ARTIFACT_ID"] = str(artifact_id)
            self.env[f"{prefix}_ARCHIVE_SHA256"] = record["digest"]
            self.env[f"{prefix}_BINDING_SHA256"] = self.binding
            if format_name == "tar.gz":
                self.env[f"{prefix}_TARBALL_NAME"] = self.package_name(format_name)
                self.env[f"{prefix}_TARBALL_SHA256"] = sha(content)
                self.env[f"{prefix}_TARBALL_BYTES"] = str(len(content))
                self.env[f"{prefix}_HANDOFF_SHA256"] = sha(self.tar_handoff)
                self.env[f"{prefix}_HANDOFF_BYTES"] = str(len(self.tar_handoff))
            else:
                self.env[f"{prefix}_PACKAGE_SHA256"] = sha(content)
                self.env[f"{prefix}_PACKAGE_BYTES"] = str(len(content))
        appimage_record = self.artifacts[self.artifact_ids["appimage"]]
        self.env["LINUX_APPIMAGE_PACKAGE_SHA256"] = sha(
            self.package_contents["appimage"])
        self.env["LINUX_APPIMAGE_PACKAGE_BYTES"] = str(
            len(self.package_contents["appimage"]))
        zsync_record = self.artifacts[self.artifact_ids["zsync"]]
        self.env["LINUX_APPIMAGE_ZSYNC_ARTIFACT_ID"] = str(zsync_record["id"])
        self.env["LINUX_APPIMAGE_ZSYNC_ARCHIVE_SHA256"] = zsync_record["digest"]
        self.env["LINUX_APPIMAGE_ZSYNC_SHA256"] = sha(self.zsync_raw)

    def fresh_environment(self, **changes):
        self.runner_serial += 1
        runner = self.directory / f"runner-{self.runner_serial}"
        runner.mkdir(parents=True)
        output = runner / "output.txt"
        output.touch()
        env = dict(self.env)
        env.update({
            "RUNNER_TEMP": str(runner),
            "GITHUB_OUTPUT": str(output),
        })
        env.update(changes)
        return env, runner, output

    def stage(self, *, reader=None, now=NOW, **changes):
        env, runner, output = self.fresh_environment(**changes)
        reader = self.new_reader() if reader is None else reader
        values = release_stage.stage_from_environment(
            env, reader=reader, now=now)
        return env, runner, output, values, reader

    def stage_refused(self, *, reader=None, now=NOW, changes=None):
        env, runner, output = self.fresh_environment(**(changes or {}))
        reader = self.new_reader() if reader is None else reader
        with self.assertRaises(release_stage.Refused):
            release_stage.stage_from_environment(env, reader=reader, now=now)
        return env, runner, output, reader

    def read_outputs(self, path):
        values = {}
        for line in Path(path).read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            values[key] = value
        return values

    def expected_published_names(self):
        names = {
            self.package_name(format_name)
            for _, _, format_name, _ in PACKAGE_LANES
        }
        names |= set(ALIASES.values())
        names |= {self.zsync_name, self.git_name}
        return names


class PositiveStageTests(ReleaseStageFixture):
    def test_positive_stage_writes_exact_files_manifest_checksums_and_notes(self):
        env, runner, output, values, reader = self.stage()
        publish = Path(values["publish"])
        outputs = self.read_outputs(output)
        self.assertEqual(outputs, {
            "publish": str(publish),
            "manifest": str(publish / "manifest.json"),
            "manifest_sha256": values["manifest_sha256"],
            "sums": str(publish / "SHA256SUMS"),
            "sums_txt": str(publish / "SHA256SUMS.txt"),
            "notes": str(publish / f"release-notes-{VERSION}.md"),
        })
        expected = self.expected_published_names()
        self.assertEqual(len(expected), 15)
        all_members = {path.name for path in publish.iterdir()}
        self.assertEqual(all_members, expected | {
            "SHA256SUMS", "SHA256SUMS.txt", "manifest.json",
            f"release-notes-{VERSION}.md",
        })
        # No DMG alias or legacy renamed alias exists.
        self.assertNotIn("intcad-macos-aarch64.dmg", all_members)
        for name in all_members:
            self.assertFalse(name.startswith(("solidcraft-", "solvecraft-")))
        # Byte-identical aliases and no extra DMG alias.
        for format_name, alias in ALIASES.items():
            self.assertEqual(
                (publish / alias).read_bytes(),
                self.package_contents[format_name])
        # The zsync bytes are the verified fixture bytes.
        self.assertEqual((publish / self.zsync_name).read_bytes(), self.zsync_raw)
        # The Git source archive is staged under its upstream name.
        self.assertEqual((publish / self.git_name).read_bytes(), self.git_archive)
        # Notes come from the admitted Git blob.
        notes_path = publish / f"release-notes-{VERSION}.md"
        self.assertEqual(notes_path.read_bytes(), SAFE_NOTES)
        # Both checksum lists are identical, LF only, sorted and exact.
        sums = (publish / "SHA256SUMS").read_bytes()
        sums_txt = (publish / "SHA256SUMS.txt").read_bytes()
        self.assertEqual(sums, sums_txt)
        self.assertNotIn(b"\r", sums)
        self.assertTrue(sums.endswith(b"\n"))
        lines = sums.decode("ascii").splitlines()
        self.assertEqual(len(lines), 15)
        self.assertEqual(sums.decode("ascii").count("\n"), 15)
        parsed = []
        for line in lines:
            digest, name = line.split("  ")
            self.assertRegex(digest, r"^[0-9a-f]{64}$")
            if parsed:
                self.assertLess(parsed[-1][0], name)
            parsed.append((name, digest))
        self.assertEqual({name for name, _ in parsed}, expected)
        self.assertEqual([name for name, _ in parsed], sorted(expected))
        for name, digest in parsed:
            self.assertEqual(digest, bare_digest((publish / name).read_bytes()))
            self.assertEqual(
                release_stage.updater_expected_sha256(
                    sums.decode("ascii"), name),
                digest)
        # Manifest is canonical JSON with the exact schema and provenance.
        manifest_raw = (publish / "manifest.json").read_bytes()
        manifest = json.loads(manifest_raw)
        canonical = (json.dumps(
            manifest, sort_keys=True, separators=(",", ":")) + "\n"
        ).encode("utf-8")
        self.assertEqual(manifest_raw, canonical)
        self.assertEqual(release_stage.sha256_bytes(manifest_raw),
                         values["manifest_sha256"])
        self.assertEqual(values["manifest_sha256"],
                         outputs["manifest_sha256"])
        self.assertEqual(set(manifest), {
            "schemaVersion", "kind", "run", "bindingSha256", "version",
            "source", "sourceDateEpoch", "files",
        })
        self.assertEqual(manifest["schemaVersion"], 1)
        self.assertEqual(manifest["kind"], release_stage.MANIFEST_KIND)
        self.assertEqual(manifest["run"], {
            "id": RUN_ID, "attempt": 1, "workflowSha": self.workflow_sha})
        self.assertEqual(manifest["bindingSha256"], self.binding)
        self.assertEqual(manifest["version"], VERSION)
        self.assertEqual(manifest["source"], {
            "revision": self.source_revision,
            "tree": self.source_tree,
            "lockSha256": self.lock_sha,
        })
        self.assertEqual(manifest["sourceDateEpoch"], EPOCH)
        self.assertIs(type(manifest["sourceDateEpoch"]), int)
        files = manifest["files"]
        self.assertEqual([row["name"] for row in files], sorted(expected))
        roles = {}
        for row in files:
            self.assertEqual(set(row), {
                "name", "bytes", "sha256", "role", "sourceArtifact"})
            roles[row["role"]] = roles.get(row["role"], 0) + 1
            source = row["sourceArtifact"]
            self.assertEqual(set(source), {
                "name", "artifactId", "outerDigest", "member"})
            path = publish / row["name"]
            self.assertEqual(row["bytes"], path.stat().st_size)
            self.assertEqual(row["sha256"], sha(path.read_bytes()))
        self.assertEqual(roles, {
            "package": 8, "alias": 5, "zsync": 1, "source": 1})
        by_name = {row["name"]: row for row in files}
        deb_row = by_name[self.package_name("deb")]
        self.assertEqual(deb_row["sourceArtifact"], {
            "name": "intcad-client-linux-deb-x86_64",
            "artifactId": self.artifact_ids["deb"],
            "outerDigest": self.artifacts[self.artifact_ids["deb"]]["digest"],
            "member": self.package_name("deb"),
        })
        alias_row = by_name["intcad-linux-x86_64.deb"]
        self.assertEqual(alias_row["sourceArtifact"], deb_row["sourceArtifact"])
        self.assertEqual(by_name[self.zsync_name]["sourceArtifact"], {
            "name": "intcad-linux-appimage-zsync",
            "artifactId": self.artifact_ids["zsync"],
            "outerDigest": self.artifacts[self.artifact_ids["zsync"]]["digest"],
            "member": self.zsync_name,
        })
        self.assertEqual(by_name[self.git_name]["sourceArtifact"], {
            "name": "intcad-git-source",
            "artifactId": self.artifact_ids["git"],
            "outerDigest": self.artifacts[self.artifact_ids["git"]]["digest"],
            "member": self.git_name,
        })
        # Only by-ID artifact routes were read; the token never appears in output.
        self.assertIn(
            f"repos/{REPOSITORY}/actions/runs/{RUN_ID}/artifacts"
            "?per_page=100&page=1", reader.requests)
        for value in values.values():
            self.assertNotIn(TOKEN, str(value))
        # Smoke evidence was read by ID/digest and is not part of the 15 files.
        self.assertIn(
            f"repos/{REPOSITORY}/actions/artifacts/"
            f"{self.artifact_ids['smoke']}/zip", reader.requests)
        # Every downloaded outer archive is discarded after member validation.
        downloads = runner / release_stage.WORK_NAME / release_stage.DOWNLOAD_NAME
        self.assertTrue(downloads.is_dir())
        self.assertEqual(list(downloads.iterdir()), [])
        # Contract placeholders never enter the release manifest.
        for marker in (b"sourceBinarySha256", b'"evidence"', b'"install"',
                       b'"launch"', b'"upgrade"'):
            self.assertNotIn(marker, manifest_raw)
        # The publish verifier accepts the real staged manifest and file rows.
        release_publish._validate_state_files(manifest["files"])
        expected_map = release_publish._expected_release_map(
            (self.control / CONTRACT_RELATIVE).read_bytes(),
            package_tools.load_tool_lock(self.control / LOCK_RELATIVE),
            VERSION,
        )
        release_publish._validate_manifest_roles(manifest, expected_map)

    def test_stage_refuses_missing_lane_output_before_any_reader_request(self):
        env, runner, output = self.fresh_environment()
        env.pop("LINUX_DEB_PACKAGE_BYTES")
        reader = self.new_reader()
        with self.assertRaisesRegex(
                release_stage.Refused, "LINUX_DEB_PACKAGE_BYTES"):
            release_stage.stage_from_environment(env, reader=reader, now=NOW)
        self.assertEqual(reader.requests, [])
        self.assertEqual(output.read_text(encoding="utf-8"), "")

    def test_stage_refuses_package_member_name_digest_and_size_mismatches(self):
        cases = []
        # Digest mismatch inside the outer ZIP while the outer upload matches.
        changed_content = self.package_contents["deb"][:-1] + b"X"
        replacement = zip_archive({
            self.package_name("deb"): changed_content})
        cases.append(("digest", {
            "LINUX_DEB_ARCHIVE_SHA256": sha(replacement),
        }, replacement))
        # Size output larger than the streamed member.
        cases.append(("larger size", {
            "LINUX_RPM_PACKAGE_BYTES": str(
                len(self.package_contents["rpm"]) + 1),
        }, None))
        # Size output smaller than the streamed member.
        cases.append(("smaller size", {
            "LINUX_ARCH_PACKAGE_BYTES": str(
                len(self.package_contents["arch"]) - 1),
        }, None))
        for label, env_change, replacement in cases:
            with self.subTest(label=label):
                if replacement is not None:
                    key = {"digest": "deb"}[label]
                    artifact_id = self.artifact_ids[key]
                    self.replace_artifact(artifact_id, replacement)
                    self.refresh_pins_and_env()
                    # The replacement is already reflected in rebuild routes;
                    # keep the fixture's original archive for later subtests.
                env, runner, output = (
                    self.fresh_environment(**env_change))
                with self.assertRaisesRegex(
                        release_stage.Refused, "size|digest"):
                    release_stage.stage_from_environment(
                        env, reader=self.new_reader(), now=NOW)
        # Restore fixture artefacts for later tests in the same class.
        self.build_artifacts()
        self.refresh_pins_and_env()

    def test_stage_refuses_wrong_member_name_and_extra_members(self):
        # Replace the DEB package member with a universal/unlisted file name.
        replacement = zip_archive({
            "intcad-0.1.4-macos-universal.dmg": self.package_contents["deb"],
        })
        artifact_id = self.artifact_ids["deb"]
        record = self.replace_artifact(artifact_id, replacement)
        self.refresh_pins_and_env()
        env, runner, output = self.fresh_environment(
            LINUX_DEB_ARCHIVE_SHA256=record["digest"])
        with self.assertRaisesRegex(release_stage.Refused, "member set|name"):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)
        self.build_artifacts()
        self.refresh_pins_and_env()
        # Extra member in the RPM outer upload.
        rpm_name = self.package_name("rpm")
        replacement = zip_archive({
            rpm_name: self.package_contents["rpm"], "extra.txt": b"extra"})
        artifact_id = self.artifact_ids["rpm"]
        record = self.replace_artifact(artifact_id, replacement)
        self.refresh_pins_and_env()
        env, runner, output = self.fresh_environment(
            LINUX_RPM_ARCHIVE_SHA256=record["digest"])
        with self.assertRaisesRegex(release_stage.Refused, "member set"):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)

    def test_stage_refuses_missing_duplicate_and_mismatched_artifacts(self):
        # Missing artifact record for one package lane.
        artifact_id = self.artifact_ids["rpm"]
        saved = self.artifacts.pop(artifact_id)
        saved_archive = self.artifact_archives.pop(artifact_id)
        self.rebuild_routes()
        env, runner, output = self.fresh_environment()
        with self.assertRaisesRegex(release_stage.Refused, "missing or duplicated"):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)
        self.artifacts[artifact_id] = saved
        self.artifact_archives[artifact_id] = saved_archive
        self.rebuild_routes()
        # Duplicate artifact name in the run listing.
        duplicate = dict(self.artifacts[artifact_id])
        duplicate["id"] = 9999
        self.artifacts[9999] = duplicate
        self.artifact_archives[9999] = self.artifact_archives[artifact_id]
        self.rebuild_routes()
        env, runner, output = self.fresh_environment()
        with self.assertRaisesRegex(release_stage.Refused, "duplicated"):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)
        self.artifacts.pop(9999)
        self.artifact_archives.pop(9999)
        self.rebuild_routes()
        # An extra unlisted/universal package artifact in the run is refused.
        extra_id, _ = self.add_artifact(
            "intcad-private-macos-universal",
            zip_archive({f"intcad-{VERSION}-macos-universal.dmg": b"universal"}))
        self.rebuild_routes()
        env, runner, output = self.fresh_environment()
        with self.assertRaisesRegex(
                release_stage.Refused, "unexpected release package artifact"):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)
        self.artifacts.pop(extra_id)
        self.artifact_archives.pop(extra_id)
        self.artifact_names.pop(extra_id)
        self.rebuild_routes()
        # Wrong outer upload digest in the upstream output.
        env, runner, output = self.fresh_environment(
            LINUX_DEB_ARCHIVE_SHA256=sha(b"not the outer archive"))
        with self.assertRaisesRegex(release_stage.Refused, "digest"):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)

    def test_stage_refuses_wrong_tar_handoff(self):
        tar_name = self.package_name("tar.gz")
        changed_handoff = self.tar_handoff[:-2] + b"XX"
        replacement = zip_archive({
            tar_name: self.package_contents["tar.gz"],
            "tar-handoff.json": changed_handoff,
        })
        artifact_id = self.artifact_ids["tar.gz"]
        record = self.replace_artifact(artifact_id, replacement)
        self.refresh_pins_and_env()
        env, runner, output = self.fresh_environment(
            LINUX_TAR_INPUT_ARCHIVE_SHA256=record["digest"])
        with self.assertRaisesRegex(release_stage.Refused, "digest"):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)

    def test_stage_refuses_zsync_bound_to_another_appimage(self):
        other = b"a different staged AppImage fixture\n"
        wrong_zsync = zsync_bytes(
            name=self.appimage_name, length=len(other),
            sha1=hashlib.sha1(other).hexdigest(), epoch=EPOCH)
        artifact_id = self.artifact_ids["zsync"]
        record = self.replace_artifact(
            artifact_id, zip_archive({self.zsync_name: wrong_zsync}))
        env, runner, output = self.fresh_environment(
            LINUX_APPIMAGE_ZSYNC_ARCHIVE_SHA256=record["digest"],
            LINUX_APPIMAGE_ZSYNC_SHA256=sha(wrong_zsync))
        with self.assertRaisesRegex(
                release_stage.Refused, "AppImage zsync"):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)

    def test_stage_refuses_staged_appimage_without_valid_update_info(self):
        invalid = b"not an ELF AppImage fixture\n"
        zsync_raw = zsync_bytes(
            name=self.appimage_name, length=len(invalid),
            sha1=hashlib.sha1(invalid).hexdigest(), epoch=EPOCH)
        record = self.replace_artifact(
            self.artifact_ids["appimage"],
            zip_archive({self.appimage_name: invalid}))
        zrecord = self.replace_artifact(
            self.artifact_ids["zsync"], zip_archive({self.zsync_name: zsync_raw}))
        self.refresh_pins_and_env()
        env, runner, output = self.fresh_environment(
            LINUX_APPIMAGE_ARCHIVE_SHA256=record["digest"],
            LINUX_APPIMAGE_PACKAGE_SHA256=sha(invalid),
            LINUX_APPIMAGE_PACKAGE_BYTES=str(len(invalid)),
            LINUX_APPIMAGE_ZSYNC_ARCHIVE_SHA256=zrecord["digest"],
            LINUX_APPIMAGE_ZSYNC_SHA256=sha(zsync_raw))
        with self.assertRaisesRegex(release_stage.Refused, "AppImage"):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)

    def test_stage_refuses_wrong_git_archive_and_lock_mismatch(self):
        wrong = b"wrong Git source archive fixture bytes\n"
        artifact_id = self.artifact_ids["git"]
        record = self.replace_artifact(
            artifact_id, zip_archive({self.git_name: wrong}))
        self.refresh_pins_and_env()
        # Outer digest in pins must be updated to the replaced artifact while
        # the pinned member digest/size still comes from the tool lock.
        self.pins["gitSource"]["upload"]["digest"] = record["digest"]
        self.refresh_pins_and_env()
        env, runner, output = self.fresh_environment()
        with self.assertRaisesRegex(release_stage.Refused, "digest|size"):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)
        # A pins Git source pin that disagrees with the tool lock is refused
        # before any artifact read.
        self.build_artifacts()
        self.refresh_pins_and_env()
        pins = deepcopy(self.pins)
        pins["gitSource"]["memberSha256"] = sha(b"other lock digest")
        env, runner, output = self.fresh_environment(
            INPUTS_FLATPAK_PINS=json.dumps(
                pins, sort_keys=True, separators=(",", ":")))
        reader = self.new_reader()
        with self.assertRaisesRegex(
                release_stage.Refused, "Git source|tool lock"):
            release_stage.stage_from_environment(env, reader=reader, now=NOW)
        self.assertEqual(reader.requests, [])

    def test_stage_refuses_duplicate_alias(self):
        duplicated = tuple(release_stage.ALIASES) + (
            ("intcad-linux-x86_64.deb", "deb"),)
        with patch.object(release_stage, "ALIASES", duplicated):
            env, runner, output = self.fresh_environment()
            with self.assertRaisesRegex(
                    release_stage.Refused, "duplicate alias"):
                release_stage.stage_from_environment(
                    env, reader=self.new_reader(), now=NOW)

    def test_contract_verification_refuses_missing_extra_duplicate_and_unlisted(self):
        expected_assets = []
        rows = []
        for row in self.contract.rows:
            name = row.asset.replace("{version}", VERSION)
            digest = sha(("contract:" + row.format).encode())
            asset = contract_module.ExpectedAsset(
                target=row.target, format=row.format, name=name,
                sha256=digest,
                archive_name=f"fixture-{row.format}",
                archive_sha256=digest,
                source_binary_sha256=digest,
            )
            expected_assets.append(asset)
            rows.append({
                "target": row.target, "format": row.format,
                "sourceBinarySha256": digest,
                "transportArchive": {
                    "name": asset.archive_name,
                    "sha256": asset.archive_sha256,
                },
                "asset": {"name": name, "sha256": digest},
                "evidence": [
                    {"kind": kind, "assetSha256": digest}
                    for kind in ("install", "launch", "upgrade")
                ],
            })
        expected = contract_module.ExpectedRelease(
            version=VERSION, source_sha=self.source_revision, run_id=RUN_ID,
            run_attempt=1, contract_sha256=self.contract.sha256,
            qualification_sha256=self.qualification,
            assets=tuple(expected_assets))
        release_stage._verify_contract_inventory(
            self.contract, expected, rows)
        for label, mutate in (
            ("missing", lambda copy: copy.pop()),
            ("duplicate", lambda copy: copy.append(deepcopy(copy[0]))),
            ("extra", lambda copy: copy.append({
                **deepcopy(copy[0]),
                "asset": {"name": copy[0]["asset"]["name"], "sha256": copy[0]["asset"]["sha256"]},
            })),
            ("unlisted universal", lambda copy: copy[0].update({
                "target": "aarch64-apple-darwin", "format": "dmg",
                "asset": {"name": f"intcad-{VERSION}-macos-universal.dmg",
                          "sha256": copy[0]["asset"]["sha256"]},
            })),
        ):
            with self.subTest(label=label):
                copy = deepcopy(rows)
                if label == "missing":
                    copy.pop()
                elif label == "duplicate":
                    copy.append(deepcopy(copy[0]))
                elif label == "extra":
                    extra = deepcopy(copy[0])
                    copy.append(extra)
                else:
                    copy[0] = {
                        **deepcopy(copy[0]),
                        "target": "aarch64-apple-darwin", "format": "dmg",
                        "asset": {
                            "name": f"intcad-{VERSION}-macos-universal.dmg",
                            "sha256": copy[0]["asset"]["sha256"],
                        },
                    }
                with self.assertRaises(release_stage.Refused):
                    release_stage._verify_contract_inventory(
                        self.contract, expected, copy)


class SmokeEvidenceTests(ReleaseStageFixture):
    def replace_smoke(self, raw, *, extra=None):
        members = {SMOKE_MEMBER: raw}
        if extra:
            members.update(extra)
        record = self.replace_artifact(
            self.artifact_ids["smoke"], zip_archive(members))
        self.refresh_pins_and_env()
        return record

    def assert_stage_refused_clearly(self, pattern=None):
        env, runner, output = self.fresh_environment()
        reader = self.new_reader()
        with self.assertRaisesRegex(
                release_stage.Refused, pattern or "smoke"):
            release_stage.stage_from_environment(
                env, reader=reader, now=NOW)
        self.assertEqual(output.read_text(encoding="utf-8"), "")
        return reader

    def test_refuses_missing_smoke_locator_record_and_member(self):
        env, runner, output = self.fresh_environment()
        for name in ("LINUX_TAR_SMOKE_ARTIFACT_ID",
                     "LINUX_TAR_SMOKE_ARCHIVE_SHA256"):
            with self.subTest(missing_env=name):
                changed = dict(env)
                changed.pop(name)
                reader = self.new_reader()
                with self.assertRaisesRegex(
                        release_stage.Refused, name):
                    release_stage.stage_from_environment(
                        changed, reader=reader, now=NOW)
                self.assertEqual(reader.requests, [])
                self.assertEqual(output.read_text(encoding="utf-8"), "")
        # Missing artifact record in the run listing.
        smoke_id = self.artifact_ids["smoke"]
        saved = self.artifacts.pop(smoke_id)
        saved_archive = self.artifact_archives.pop(smoke_id)
        self.rebuild_routes()
        self.assert_stage_refused_clearly("missing or duplicated")
        self.artifacts[smoke_id] = saved
        self.artifact_archives[smoke_id] = saved_archive
        self.rebuild_routes()
        # Missing expected member, and an extra member.
        self.replace_artifact(
            self.artifact_ids["smoke"], zip_archive({"other.json": b"{}"}))
        self.refresh_pins_and_env()
        self.assert_stage_refused_clearly("member set")
        self.replace_smoke(self.smoke_evidence_raw, extra={
            "extra.json": b"{}"})
        self.assert_stage_refused_clearly("member set")

    def test_refuses_bad_smoke_run_identity_binding_and_tarball(self):
        cases = {
            "run id": lambda doc: doc.__setitem__("runId", RUN_ID + 1),
            "run attempt": lambda doc: doc.__setitem__("runAttempt", 2),
            "workflow sha": lambda doc: doc.__setitem__(
                "workflowSha", "d" * 40),
            "repository id": lambda doc: doc.__setitem__(
                "repositoryId", REPOSITORY_ID + 1),
            "binding": lambda doc: doc.__setitem__(
                "bindingSha256", sha(b"other binding")),
            "control sha": lambda doc: doc.__setitem__(
                "controlSha256", sha(b"other control")),
            "tarball name": lambda doc: doc["tarball"].__setitem__(
                "name", "intcad-0.1.4-linux-arm64.tar.gz"),
            "tarball digest": lambda doc: doc["tarball"].__setitem__(
                "sha256", sha(b"other tarball")),
            "tarball bytes": lambda doc: doc["tarball"].__setitem__(
                "bytes", doc["tarball"]["bytes"] + 1),
            "install root": lambda doc: doc["install"].__setitem__(
                "root", "wrong-root"),
            "version value": lambda doc: doc["checks"][0].__setitem__(
                "value", "intcad 9.9.9"),
        }
        for label, mutate in cases.items():
            with self.subTest(case=label):
                document = deepcopy(self.smoke_evidence)
                mutate(document)
                self.replace_smoke(self.canonical_evidence(document))
                self.assert_stage_refused_clearly()

    def test_refuses_noncanonical_schema_types_and_non_pass_status(self):
        cases = {
            "runAttempt bool": lambda doc: doc.__setitem__(
                "runAttempt", True),
            "runId string": lambda doc: doc.__setitem__(
                "runId", str(RUN_ID)),
            "extra field": lambda doc: doc.__setitem__("extra", 1),
            "missing field": lambda doc: doc.pop("notRun"),
            "consumer": lambda doc: doc.__setitem__("consumer", "arch"),
            "qualified": lambda doc: doc.__setitem__("qualified", True),
            "inputVerified": lambda doc: doc.__setitem__(
                "inputVerified", 1),
            "lifecycle": lambda doc: doc.__setitem__(
                "lifecycle", "COMPLETE"),
            "productAcceptance": lambda doc: doc.__setitem__(
                "productAcceptance", "PASS"),
            "notRun": lambda doc: doc["notRun"].pop(),
            "status fail": lambda doc: doc["checks"][0].__setitem__(
                "status", "FAIL"),
            "status missing": lambda doc: doc["checks"][1].pop("status"),
            "check extra field": lambda doc: doc["checks"][2].__setitem__(
                "extra", 1),
            "checks reordered": lambda doc: doc["checks"].reverse(),
            "host extra field": lambda doc: doc["host"].__setitem__(
                "extra", 1),
            "host library": lambda doc: doc["host"]["libraries"].__setitem__(
                "not-a-library", "1"),
            "host bubblewrap": lambda doc: doc["host"]["bubblewrap"].__setitem__(
                "version", "other"),
            "runner protocol": lambda doc: doc["runner"].__setitem__(
                "protocol", 2),
            "runner path": lambda doc: doc["runner"].__setitem__(
                "path", "other-runner.py"),
            "check volume type": lambda doc: doc["checks"][2].__setitem__(
                "saveVolumesMm3", [True]),
        }
        for label, mutate in cases.items():
            with self.subTest(case=label):
                document = deepcopy(self.smoke_evidence)
                mutate(document)
                self.replace_smoke(self.canonical_evidence(document))
                self.assert_stage_refused_clearly()
        # Non-canonical bytes (extra whitespace) are refused.
        self.replace_smoke(self.smoke_evidence_raw + b" \n")
        self.assert_stage_refused_clearly("canonical|smoke")

    def test_refuses_smoke_outer_digest_mismatch_size_limit_and_over_limit(self):
        # Outer digest in the workflow output differs from the artifact record.
        env, runner, output = self.fresh_environment(
            LINUX_TAR_SMOKE_ARCHIVE_SHA256=sha(b"wrong outer archive"))
        with self.assertRaisesRegex(release_stage.Refused, "digest"):
            release_stage.stage_from_environment(
                env, reader=self.new_reader(), now=NOW)
        self.assertEqual(output.read_text(encoding="utf-8"), "")
        # The evidence member exceeds the size limit.
        document = deepcopy(self.smoke_evidence)
        document["host"]["kernel"] = "a" * (64 * 1024)
        self.replace_smoke(self.canonical_evidence(document))
        self.assert_stage_refused_clearly("size|exceeds")


class ChecksumListTests(unittest.TestCase):
    def expected(self):
        names = [
            "intcad-linux-x86_64.AppImage",
            "intcad-linux-x86_64.deb",
            "intcad-linux-x86_64.flatpak",
            "intcad-linux-x86_64.rpm",
            "intcad-windows-x64.msi",
            "intcad-0.1.4-linux-x86_64.AppImage",
            "intcad-0.1.4-linux-x86_64.AppImage.zsync",
            "intcad-0.1.4-linux-x86_64.deb",
            "intcad-0.1.4-linux-x86_64.flatpak",
            "intcad-0.1.4-linux-x86_64.pkg.tar.zst",
            "intcad-0.1.4-linux-x86_64.rpm",
            "intcad-0.1.4-linux-x86_64.tar.gz",
            "intcad-0.1.4-macos-aarch64.dmg",
            "intcad-0.1.4-windows-x64.msi",
            "git-2.56.1.tar.xz",
        ]
        names.sort()
        return {
            name: sha(("file:" + name).encode()) for name in names
        }

    def text(self, expected, *, upper=False, crlf=False, stars=False):
        lines = []
        for name, digest in expected.items():
            hex_value = digest.removeprefix("sha256:")
            if upper:
                hex_value = hex_value.upper()
            lines.append(f"{hex_value}  {name}")
        if stars:
            lines = [f"{line.split('  ')[0]}  *{line.split('  ', 1)[1]}"
                     for line in lines]
        raw = "\n".join(lines) + "\n"
        if crlf:
            raw = raw.replace("\n", "\r\n")
        return raw.encode("ascii")

    def test_checksum_list_is_strict_and_updater_parseback_matches(self):
        expected = self.expected()
        raw = self.text(expected)
        release_stage._validate_checksum_lists(raw, expected)
        text = raw.decode("ascii")
        for name, digest in expected.items():
            self.assertEqual(
                release_stage.updater_expected_sha256(text, name),
                digest.removeprefix("sha256:"))
        # Same rules as install.rs: uppercase hex and '*' marker accepted,
        # matching is by first matching line and lowercased.
        uppercase = self.text(expected, upper=True, stars=True).decode("ascii")
        self.assertEqual(
            release_stage.updater_expected_sha256(
                uppercase, "intcad-0.1.4-linux-x86_64.deb"),
            expected["intcad-0.1.4-linux-x86_64.deb"].removeprefix("sha256:"))
        self.assertIsNone(
            release_stage.updater_expected_sha256(
                "prefix " + text, "not-a-file"))
        # A line that is not a digest or has no separator is ignored.
        self.assertIsNone(release_stage.updater_expected_sha256(
            "bad line\nnohex  intcad\n", "intcad"))

    def test_checksum_list_refuses_mismatches_and_noncanonical_forms(self):
        expected = self.expected()
        valid = self.text(expected)
        lines = valid.decode("ascii").splitlines()
        changed = dict(expected)
        first = lines[0].split("  ")[1]
        changed[first] = sha(b"other")
        bad_upper = valid.decode("ascii").replace(
            expected[first].removeprefix("sha256:"),
            expected[first].removeprefix("sha256:").upper(), 1).encode()
        cases = {
            "wrong digest": self.text(changed),
            "missing line": ("\n".join(lines[1:]) + "\n").encode(),
            "extra line": (valid.decode("ascii")
                           + f"{bare_digest(b'extra')}  extra.txt\n").encode(),
            "duplicate line": (valid.decode("ascii") + lines[0] + "\n").encode(),
            "unsorted": ("\n".join(reversed(lines)) + "\n").encode(),
            "crlf": self.text(expected, crlf=True),
            "uppercase": bad_upper,
            "single space": valid.replace(b"  ", b" ", 1),
            "missing final lf": valid.rstrip(b"\n"),
            "blank line": valid + b"\n",
        }
        for label, raw in cases.items():
            with self.subTest(label=label):
                with self.assertRaises(release_stage.Refused):
                    release_stage._validate_checksum_lists(raw, expected)


class ReleaseNotesTests(ReleaseStageFixture):
    def note(self, content, *, tracked=True):
        self.build_candidate(notes=content, tracked=tracked)
        return self.source_revision

    def test_notes_blob_reader_accepts_safe_notes_and_64_kib_boundary(self):
        boundary = b"a" * (64 * 1024)
        for content in (SAFE_NOTES, boundary):
            with self.subTest(size=len(content)):
                revision = self.note(content)
                self.assertEqual(
                    release_stage.read_release_notes(
                        self.candidate, revision, VERSION),
                    content)
        # A one-byte-over-limit note, empty note and missing note are refused.
        revision = self.note(b"a" * (64 * 1024 + 1))
        with self.assertRaisesRegex(release_stage.Refused, "64 KiB"):
            release_stage.read_release_notes(
                self.candidate, revision, VERSION)
        revision = self.note(b"")
        with self.assertRaisesRegex(release_stage.Refused, "empty"):
            release_stage.read_release_notes(
                self.candidate, revision, VERSION)
        revision = self.note(None)
        with self.assertRaisesRegex(release_stage.Refused, "missing"):
            release_stage.read_release_notes(
                self.candidate, revision, VERSION)

    def test_notes_blob_reader_refuses_untracked_and_uses_blob_not_worktree(self):
        # Untracked notes in the working tree do not satisfy the Git blob read.
        revision = self.note(SAFE_NOTES, tracked=False)
        with self.assertRaisesRegex(release_stage.Refused, "missing"):
            release_stage.read_release_notes(
                self.candidate, revision, VERSION)
        # A modified working-tree file does not change the committed blob.
        revision = self.note(SAFE_NOTES)
        note_path = self.candidate / f"docs/release-notes-{VERSION}.md"
        note_path.write_bytes(b"modified worktree with @mention\n")
        self.assertEqual(
            release_stage.read_release_notes(self.candidate, revision, VERSION),
            SAFE_NOTES)
        # A symlink note is refused as not a regular blob.
        self.build_candidate(notes=None)
        note_path = self.candidate / f"docs/release-notes-{VERSION}.md"
        note_path.parent.mkdir(parents=True, exist_ok=True)
        note_path.symlink_to("../desktop/Cargo.lock")
        git(self.candidate, "add", "-A")
        git(self.candidate, "commit", "--allow-empty", "-qm", "symlink note")
        revision = git(self.candidate, "rev-parse", "HEAD")
        with self.assertRaisesRegex(release_stage.Refused, "regular"):
            release_stage.read_release_notes(
                self.candidate, revision, VERSION)

    def test_notes_reader_refuses_repository_name_and_mentions(self):
        for label, content in (
            ("repository name", b"Built from intgral-ai/intcad-client\n"),
            ("repository name upper case",
             b"Built from INTGRAL-AI/INTCAD-CLIENT\n"),
            ("mention at start", b"@hyjing please test\n"),
            ("mention after space", b"Thanks @reviewer-1!\n"),
            ("mention after punctuation", b"see (@foo.bar)\n"),
            ("mention after newline", b"first\n@someone\n"),
            ("mention dash start", b"@-dash\n"),
        ):
            with self.subTest(label=label):
                revision = self.note(content)
                with self.assertRaises(release_stage.Refused):
                    release_stage.read_release_notes(
                        self.candidate, revision, VERSION)
        for label, content in (
            ("plain", b"No mentions here.\n"),
            ("email", b"contact user@example.com for support\n"),
            ("at sign alone", b"an @ by itself\n"),
            ("at after word", b"prefix@foo\n"),
            ("at underscore", b"foo_@bar\n"),
        ):
            with self.subTest(accepted=label):
                revision = self.note(content)
                self.assertEqual(
                    release_stage.read_release_notes(
                        self.candidate, revision, VERSION),
                    content)

    def test_stage_refuses_bad_notes_without_writing_manifest_outputs(self):
        self.build_candidate(notes=b"Thanks @reviewer\n")
        self.refresh_pins_and_env()
        env, runner, output, reader = self.stage_refused()
        self.assertEqual(output.read_text(encoding="utf-8"), "")
        publish = runner / release_stage.WORK_NAME / release_stage.PUBLISH_NAME
        if publish.exists():
            self.assertNotIn(
                "manifest.json", {p.name for p in publish.iterdir()})


class TokenAndCliTests(ReleaseStageFixture):
    def test_token_is_only_handed_to_reader_and_removed_before_git_subprocess(self):
        token_env = {key: value for key, value in self.env.items()
                     if key != "INTCAD_RELEASE_STAGE_TOKEN"}
        token_env.setdefault("PATH", os.environ.get("PATH", ""))
        captured = {}
        fake = self.new_reader()

        def factory(token, **kwargs):
            captured["token"] = token
            captured["kwargs"] = kwargs
            return fake

        calls = []
        real_run = subprocess.run

        def recording_run(*args, **kwargs):
            calls.append((dict(os.environ), dict(kwargs.get("env") or {})))
            return real_run(*args, **kwargs)

        with patch.dict(os.environ, dict(token_env), clear=True), \
                patch.dict(os.environ, {
                    release_stage.TOKEN_ENV: TOKEN,
                }), \
                patch.object(release_stage.package_inputs, "GitHubReader",
                             side_effect=factory), \
                patch.object(subprocess, "run", side_effect=recording_run):
            env, runner, output = self.fresh_environment()
            # fresh_environment copies self.env which contains the token.
            release_stage.stage_from_environment(env, now=NOW)
        self.assertEqual(captured["token"], TOKEN)
        self.assertEqual(captured["kwargs"], {"run_id": int(RUN_ID)})
        self.assertTrue(calls, "Git subprocesses for notes must have run")
        for process_env, child_env in calls:
            self.assertNotIn(release_stage.TOKEN_ENV, process_env)
            self.assertNotIn(release_stage.TOKEN_ENV, child_env)
            self.assertNotIn(TOKEN, json.dumps(child_env))
        self.assertNotIn(release_stage.TOKEN_ENV, os.environ)
        self.assertNotIn(release_stage.TOKEN_ENV, env)

    def test_reader_absence_without_token_is_refused(self):
        env, runner, output = self.fresh_environment()
        env.pop(release_stage.TOKEN_ENV)
        with self.assertRaisesRegex(release_stage.Refused, "token"):
            release_stage.stage_from_environment(env, now=NOW)

    def test_cli_refusals_use_fixed_category_and_never_echo_token(self):
        token = "SENTINEL-release-stage-token"
        for label, argv, env in (
            ("bad argument", ["bad"], {
                release_stage.TOKEN_ENV: token}),
            ("missing context", ["stage"], {
                release_stage.TOKEN_ENV: token,
                "GITHUB_RUN_ID": "not-a-number",
            }),
        ):
            with self.subTest(label=label):
                stdout, stderr = io.StringIO(), io.StringIO()
                passed = dict(env)
                with patch.dict(os.environ, passed, clear=True), \
                        patch.dict(os.environ, {
                            release_stage.TOKEN_ENV: token}), \
                        redirect_stdout(stdout), redirect_stderr(stderr):
                    status = release_stage.main(argv, environ=passed)
                self.assertEqual(status, 1)
                self.assertEqual(stdout.getvalue(), "")
                self.assertEqual(
                    stderr.getvalue(), release_stage.REFUSED_MESSAGE + "\n")
                for text in (stdout.getvalue(), stderr.getvalue()):
                    self.assertNotIn(token, text)
                self.assertNotIn(release_stage.TOKEN_ENV, os.environ)
                self.assertNotIn(release_stage.TOKEN_ENV, passed)
        stdout, stderr = io.StringIO(), io.StringIO()
        passed = {release_stage.TOKEN_ENV: token}
        with patch.object(release_stage, "stage_from_environment",
                          side_effect=release_stage.appimage_producer.Refused(
                              token)), \
                patch.dict(os.environ, passed, clear=True), \
                redirect_stdout(stdout), redirect_stderr(stderr):
            status = release_stage.main(["stage"], environ=passed)
        self.assertEqual(status, 1)
        self.assertEqual(stdout.getvalue(), "")
        self.assertEqual(stderr.getvalue().strip(),
                         release_stage.REFUSED_MESSAGE)
        self.assertNotIn(token, stderr.getvalue())

    def test_cli_stage_succeeds_with_injected_reader_and_fixed_passes(self):
        env, runner, output = self.fresh_environment()
        stdout, stderr = io.StringIO(), io.StringIO()
        reader = self.new_reader()

        def factory(token, **kwargs):
            self.assertEqual(token, TOKEN)
            self.assertEqual(kwargs, {"run_id": int(RUN_ID)})
            return reader

        with patch.object(release_stage.package_inputs, "GitHubReader",
                          side_effect=factory), \
                redirect_stdout(stdout), redirect_stderr(stderr):
            status = release_stage.main(["stage"], environ=env)
        self.assertEqual(status, 0, stderr.getvalue())
        self.assertEqual(stderr.getvalue(), "")
        self.assertIn("PASS", stdout.getvalue())
        self.assertNotIn(TOKEN, stdout.getvalue())
        self.assertNotIn(TOKEN, stderr.getvalue())
        self.assertTrue((runner / release_stage.WORK_NAME / "publish" /
                         "manifest.json").is_file())


if __name__ == "__main__":
    unittest.main()
