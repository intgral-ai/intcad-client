"""Offline contract for loading a same-run protected release lane's inputs.

The fixtures are synthetic bytes and API-shaped GitHub responses in private
temporary directories. Every response mirrors the fields of the real release
run (jobs prefixed with the caller job name, artifact ``expires_at``,
``referenced_workflows``). Control files are committed to a private repository
and read as commit blobs. No test opens a network connection, reads a real
credential, downloads a real artifact, uploads a package or approves a release.
"""

from copy import deepcopy
from dataclasses import replace
from datetime import datetime, timedelta, timezone
import hashlib
import io
import json
from pathlib import Path
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZipFile

import linux_build_payload as payload
import linux_tarball_workflow as intake
import native_package_readback as native
import package_inputs
import release_admission
import test_linux_build_payload as linux_fixture

SCRIPTS = str(Path(__file__).resolve().parents[1] / "scripts")
if SCRIPTS not in sys.path:
    sys.path.append(SCRIPTS)
import build_info_fixture as info  # noqa: E402
import build_info_record as build_info_reader  # noqa: E402
import windows_pe_fixture as pe_fixture  # noqa: E402


REPOSITORY_ID = payload.REPOSITORY_ID
RUN_ID = linux_fixture.RUN
ENGINE_REVISION = payload.ENGINE_REVISION
NOW = datetime(2026, 12, 14, 12, 0, tzinfo=timezone.utc)
EXPIRES = "2099-01-01T00:00:00Z"

CALLER = "Qualify the pinned Client with the protected desktop build / "
CALLED_JOBS = (
    "admit",
    "Admit approved Platform evidence for a release",
    "Check the versioned packaging switch",
    "Restore the private Linux sccache snapshot",
    "Restore the private macOS sccache snapshot",
    "Restore the private Windows sccache snapshot",
    "macos",
    "windows",
    "build",
    "Save the private macOS sccache snapshot",
    "Produce and verify private DMG",
    "Save the private Linux sccache snapshot",
    "Verify the one Linux build payload",
    "Package and verify AppImage independently",
    "Produce and verify private Flatpak",
    "Package and verify DEB independently",
    "Package and verify RPM independently",
    "Produce and verify the private Linux tarball",
    "Produce and verify private Arch",
    "Verify the installed tarball independently",
    "Save the private Windows sccache snapshot",
    "Produce and verify private MSI",
)
REQUIRED_JOBS = tuple(CALLER + name for name in (
    "Admit approved Platform evidence for a release",
    "build",
    "Verify the one Linux build payload",
    "windows",
    "macos",
))

SOURCE_REF = "refs/heads/release-candidate/0.1.4"

ADMISSION_ARTIFACT = 7101
LINUX_ARTIFACT = 7201
LINUX_RECEIPT_ARTIFACT = 7202
MSI_RECEIPT_ARTIFACT = 7301
MSI_PAYLOAD_ARTIFACT = 7302
DMG_RECEIPT_ARTIFACT = 7401
DMG_PAYLOAD_ARTIFACT = 7402

ADMISSION_NAME = "intcad-release-admission"
LINUX_NAME = payload.ARTIFACT_NAME
LINUX_RECEIPT_NAME = f"{payload.ARTIFACT_NAME}-upload-receipt"
MSI_RECEIPT_NAME = "intcad-desktop-native-windows-2025"
MSI_PAYLOAD_NAME = "intcad-native-package-payload-windows-2025"
DMG_RECEIPT_NAME = "intcad-desktop-native-macos-15"
DMG_PAYLOAD_NAME = "intcad-native-package-payload-macos-15"

NATIVE_MEMBERS = {
    "msi": {
        "intcad.exe": b"MZ synthetic Windows desktop binary\n",
        "intcad-cli.exe": b"MZ synthetic Windows cli binary\n",
    },
    "dmg": {
        "intcad": b"\xcf\xfa\xed\xfe synthetic macOS desktop binary\n",
        "intcad-cli": b"\xcf\xfa\xed\xfe synthetic macOS cli binary\n",
    },
}
NATIVE_TARGETS = {"msi": "x86_64-pc-windows-msvc", "dmg": "aarch64-apple-darwin"}
NATIVE_LABELS = {"msi": "windows-2025", "dmg": "macos-15"}
NATIVE_RUNNERS = {"msi": "Windows", "dmg": "macOS"}
NATIVE_ARCHES = {"msi": "X64", "dmg": "ARM64"}
PLATFORM_PINS = {
    "workflowId": 442788727, "gateJobId": 157876762597,
    "artifactId": 17575620998,
    "archiveSha256": "sha256:" + "a" * 64,
    "record": {
        "controlSha": "0c881a91f5114f8c51574a604abcd308cfd2a0e4",
        "runId": 51110723708, "policySha256": "b" * 64,
        "sourceRevision": ENGINE_REVISION, "sourceTree": "c" * 40,
        "sourceLockSha256": "d" * 64, "recordSha256": "sha256:" + "e" * 64,
    },
}


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def encode(document):
    return json.dumps(document, sort_keys=True, separators=(",", ":")).encode()


def archive(members):
    stream = io.BytesIO()
    with ZipFile(stream, "w", compression=ZIP_DEFLATED) as data:
        for name, content in members.items():
            data.writestr(linux_fixture.provider_info(name), content,
                          compress_type=ZIP_DEFLATED)
    return stream.getvalue()


def git(path, *arguments):
    return subprocess.check_output(
        ["git", "-C", str(path), "-c", "user.name=Test",
         "-c", "user.email=test@example.com", *arguments],
        text=True, stderr=subprocess.DEVNULL,
    ).strip()


class FakeReader:
    """Serve fixed JSON and ZIP routes from memory; never touch the network.

    A route value may be a list of responses: each fetch takes the next one and
    keeps the last, which models a snapshot that changes between reads.
    """

    def __init__(self, routes):
        self.routes = {
            path: list(value) if isinstance(value, list) else [value]
            for path, value in routes.items()
        }
        self.requests = []

    def fetch(self, path, limit):
        self.requests.append(path)
        raw = self.routes[path].pop(0) if len(self.routes[path]) > 1 \
            else self.routes[path][0]
        if not 0 < len(raw) <= limit:
            raise AssertionError(f"route {path} ignores its limit")
        return raw

    def download(self, path, limit, sink):
        sink.write(self.fetch(path, limit))


class ReleaseFixture(unittest.TestCase):
    """One protected release run with exact, own, approved artifacts.

    A subclass sets ``PURPOSE = "rehearsal"`` for a protected rehearsal run:
    the binding and admission carry the purpose, the run is the rehearsal
    caller's, and every uploaded artifact name has the rehearsal prefix.
    """

    PURPOSE = "release"

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.work = self.directory / "inputs"
        self.metadata_overrides = {}
        self.control_writes = {}
        self.control_removed = set()

        self.source = self.directory / "source"
        (self.source / "desktop").mkdir(parents=True)
        (self.source / "desktop/Cargo.toml").write_bytes(b"[workspace]\n")
        (self.source / "desktop/Cargo.lock").write_bytes(linux_fixture.LOCK)
        git(self.source, "init", "-q")
        git(self.source, "add", ".")
        git(self.source, "commit", "-qm", "fixture")
        self.source_revision = git(self.source, "rev-parse", "HEAD")
        self.source_tree = git(self.source, "rev-parse", "HEAD^{tree}")
        self.lock_sha256 = hashlib.sha256(linux_fixture.LOCK).hexdigest()

        self.control = self.directory / "control"
        self.control.mkdir()
        self.good_qualification = (
            b'{"fixture":"desktop build qualification","runAttempt":1}\n')
        self.good_contract = b'{"fixture":"client release formats"}\n'
        self.good_account = Path(__file__).with_name(
            "production_account_config.json").read_bytes()
        self.good_policy = self.policy_text().encode()
        self.good_approvals = {
            "schemaVersion": 1,
            "kind": "intcad-client-platform-eligibility-approvals",
            "approvals": [self.approval()],
        }
        self.approved = release_admission.approved_admission_from_bytes(
            encode(self.good_approvals), source_revision=self.source_revision,
        )
        self.build()

    # ----- control tree and fixture state -----------------------------------

    def build(self):
        """Commit the control files and rebuild all state at the new head SHA."""
        files = {
            package_inputs.CONTROL_POLICY: self.good_policy,
            package_inputs.CONTROL_QUALIFICATION: self.good_qualification,
            package_inputs.CONTROL_APPROVALS: encode(self.good_approvals),
            package_inputs.CONTROL_CONTRACT: self.good_contract,
            Path(".github/release-drafts/production_account_config.json"):
                self.good_account,
        }
        files.update(self.control_writes)
        for relative in self.control_removed:
            files.pop(relative, None)
            (self.control / relative).unlink(missing_ok=True)
        for relative, raw in files.items():
            path = self.control / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        if not (self.control / ".git").exists():
            git(self.control, "init", "-q")
        git(self.control, "add", "-A")
        git(self.control, "commit", "--allow-empty", "-qm", "fixture")
        self.head_sha = git(self.control, "rev-parse", "HEAD")

        self.metadata_overrides = {}
        self.binding = release_admission.build_release_binding(
            self.approved, repository_id=REPOSITORY_ID, run_id=RUN_ID,
            run_attempt=1, workflow_sha=self.head_sha, purpose=self.PURPOSE,
        )
        self.binding_raw = encode(self.binding)
        inventory = linux_fixture.base_inventory(
            run_id=RUN_ID, run_attempt=1, workflow_sha=self.head_sha,
            engine=ENGINE_REVISION, source=self.source_revision,
            purpose=self.PURPOSE,
            lane="linux" if self.PURPOSE == "rehearsal" else None,
        )
        inventory["candidate"] = {
            "ref": SOURCE_REF, "commit": self.source_revision,
            "tree": self.source_tree, "lock_sha256": self.lock_sha256,
        }
        self.inventory_raw = linux_fixture.encode(inventory)
        self.binaries = dict(linux_fixture.BINARIES)
        self.linux_archive = self.linux_zip()

        self.admission = release_admission.admission_record(
            self.approved, self.binding, self.binding_raw,
            run_id=RUN_ID, run_attempt=1, workflow_sha=self.head_sha,
        )
        self.admission_archive = self.admission_zip()

        self.native_archives = {
            kind: archive(members) for kind, members in NATIVE_MEMBERS.items()
        }
        self.native_receipts = {
            kind: encode(self.native_receipt(kind)) for kind in NATIVE_MEMBERS
        }
        self.native_receipt_archives = {
            kind: archive({"receipt.json": raw})
            for kind, raw in self.native_receipts.items()
        }
        self.run = {
            "id": RUN_ID, "path": (
                package_inputs.REHEARSAL_WORKFLOW_PATH
                if self.PURPOSE == "rehearsal"
                else ".github/workflows/desktop-release.yml"),
            "event": "workflow_dispatch", "head_branch": "main",
            "head_sha": self.head_sha, "run_attempt": 1,
            "status": "in_progress", "conclusion": None,
            "created_at": "2026-12-14T09:00:00Z",
            "workflow_id": 443638158, "run_number": 22,
            "name": "Protected Client release qualification",
            "repository": {"id": REPOSITORY_ID,
                           "full_name": payload.REPOSITORY, "private": True},
            "head_repository": {"id": REPOSITORY_ID,
                                "full_name": payload.REPOSITORY},
            "actor": {"id": payload.ACTOR_ID, "login": "fixture"},
            "triggering_actor": {"id": payload.ACTOR_ID, "login": "fixture"},
            "referenced_workflows": [{
                "path": f"{package_inputs.CALLED_WORKFLOW}@{self.head_sha}",
                "sha": self.head_sha, "ref": "refs/heads/main",
            }],
        }
        self.jobs = [
            {"id": 149700000000 + index, "run_id": RUN_ID, "run_attempt": 1,
             "head_sha": self.head_sha, "name": CALLER + name,
             "status": "completed", "conclusion": "success",
             "workflow_name": "Protected Client release qualification"}
            for index, name in enumerate(CALLED_JOBS)
        ]
        self.records = {
            ADMISSION_NAME: self.record(ADMISSION_ARTIFACT, ADMISSION_NAME,
                                        self.admission_archive),
            LINUX_NAME: self.record(LINUX_ARTIFACT, LINUX_NAME, self.linux_archive),
            LINUX_RECEIPT_NAME: self.record(
                LINUX_RECEIPT_ARTIFACT, LINUX_RECEIPT_NAME,
                archive({"receipt.json": encode(self.linux_receipt())}),
            ),
            MSI_RECEIPT_NAME: self.record(
                MSI_RECEIPT_ARTIFACT, MSI_RECEIPT_NAME,
                self.native_receipt_archives["msi"],
            ),
            MSI_PAYLOAD_NAME: self.record(MSI_PAYLOAD_ARTIFACT, MSI_PAYLOAD_NAME,
                                          self.native_archives["msi"]),
            DMG_RECEIPT_NAME: self.record(
                DMG_RECEIPT_ARTIFACT, DMG_RECEIPT_NAME,
                self.native_receipt_archives["dmg"],
            ),
            DMG_PAYLOAD_NAME: self.record(DMG_PAYLOAD_ARTIFACT, DMG_PAYLOAD_NAME,
                                          self.native_archives["dmg"]),
        }
        self.blobs = {
            ADMISSION_NAME: self.admission_archive,
            LINUX_NAME: self.linux_archive,
            LINUX_RECEIPT_NAME: archive(
                {"receipt.json": encode(self.linux_receipt())}),
            MSI_RECEIPT_NAME: self.native_receipt_archives["msi"],
            MSI_PAYLOAD_NAME: self.native_archives["msi"],
            DMG_RECEIPT_NAME: self.native_receipt_archives["dmg"],
            DMG_PAYLOAD_NAME: self.native_archives["dmg"],
        }

    def rebuild(self, *, writes=None, removed=()):
        if writes:
            self.control_writes.update(writes)
        self.control_removed.update(removed)
        self.build()

    def approval(self):
        return {
            "source": {
                "ref": SOURCE_REF, "revision": self.source_revision,
                "tree": self.source_tree,
                "lockSha256": "sha256:" + self.lock_sha256,
            },
            "release": {
                "version": payload.PRODUCT_VERSION,
                "contractSha256": sha(self.good_contract),
            },
            "platform": deepcopy(PLATFORM_PINS),
        }

    def policy_text(self):
        return (
            '"""Fixture control build policy."""\n'
            f'SOURCE_REF = "{SOURCE_REF}"\n'
            f'SOURCE_COMMIT = "{self.source_revision}"\n'
            f'SOURCE_TREE = "{self.source_tree}"\n'
            f'LOCK_SHA256 = "{self.lock_sha256}"\n'
            f'ENGINE_REV = "{ENGINE_REVISION}"\n'
            "QUALIFICATION_RUN = 51003201439\n"
            "QUALIFICATION_ATTEMPT = 1\n"
            "QUALIFICATION_ARTIFACT = 17525412566\n"
            f'QUALIFICATION_SHA256 = '
            f'"{hashlib.sha256(self.good_qualification).hexdigest()}"\n'
        )

    def policy_override(self, field, value):
        lines = self.good_policy.decode().splitlines()
        return ("\n".join(
            f'{field} = "{value}"' if line.startswith(f"{field} = ") else line
            for line in lines
        ) + "\n").encode()

    def linux_zip(self, binaries=None):
        binaries = self.binaries if binaries is None else binaries
        return archive({"intcad": binaries["intcad"],
                        "intcad-cli": binaries["intcad-cli"],
                        "inventory.json": self.inventory_raw})

    def admission_zip(self):
        return archive({"binding.json": self.binding_raw,
                        "admission.json": encode(self.admission)})

    def uploaded_name(self, name):
        """The name the workflow uploads a logical artifact under."""
        if self.PURPOSE == "rehearsal" and not name.startswith("rehearsal-"):
            return "rehearsal-" + name
        return name

    def record(self, artifact_id, name, content, *, run_id=RUN_ID,
               head_sha=None, expired=False, expires_at=EXPIRES):
        return {
            "id": artifact_id, "name": self.uploaded_name(name),
            "expired": expired,
            "size_in_bytes": len(content), "digest": sha(content),
            "created_at": "2026-12-14T10:00:00Z",
            "updated_at": "2026-12-14T10:00:00Z",
            "expires_at": expires_at,
            "workflow_run": {
                "id": run_id, "repository_id": REPOSITORY_ID,
                "head_repository_id": REPOSITORY_ID,
                "head_branch": "main",
                "head_sha": self.head_sha if head_sha is None else head_sha,
            },
        }

    def replace(self, name, artifact_id, content):
        """Replace one artifact's metadata and bytes with the same identity."""
        self.records[name] = self.record(artifact_id, name, content)
        self.blobs[name] = content

    def diverge_size(self, name, delta=1):
        record = deepcopy(self.records[name])
        record["size_in_bytes"] += delta
        self.metadata_overrides[name] = record

    def linux_receipt(self):
        return {
            "schemaVersion": 1, "kind": payload.PRODUCER_KIND,
            "repositoryId": REPOSITORY_ID, "runId": RUN_ID, "runAttempt": 1,
            "workflowSha": self.head_sha, "artifactId": LINUX_ARTIFACT,
            "archiveSha256": sha(self.linux_archive),
        }

    def native_receipt(self, kind):
        return {
            "schema": "intcad-desktop-native-smoke/1",
            "scope": "private-release-build-link-smoke",
            "run": {
                "repository_id": REPOSITORY_ID, "actor_id": payload.ACTOR_ID,
                "run_id": RUN_ID, "run_attempt": 1,
                "workflow_ref": payload.WORKFLOW_REF, "workflow_sha": self.head_sha,
            },
            "candidate": {
                "ref": self.binding["sourceRef"],
                "commit": self.binding["sourceRevision"],
                "tree": self.binding["sourceTree"],
                "lock_sha256": self.binding["lockSha256"].removeprefix("sha256:"),
            },
            "runner": {
                "label": NATIVE_LABELS[kind], "os": NATIVE_RUNNERS[kind],
                "arch": NATIVE_ARCHES[kind], "environment": "github-hosted",
                "image_os": "fixture", "image_version": "fixture",
            },
            "build": {"profile": "release", "target": NATIVE_TARGETS[kind],
                      "rust": "1.99.1", "cache": "none"},
            "checks": ["release-build-link"],
            "durations_ms": {},
            "excluded": ["platform-qualification"],
        }

    def prefix(self):
        return f"repos/{payload.REPOSITORY}/actions"

    def routes(self):
        routes = {
            f"{self.prefix()}/runs/{RUN_ID}": encode(self.run),
            f"{self.prefix()}/runs/{RUN_ID}/attempts/1/jobs?per_page=100":
                encode({"total_count": len(self.jobs), "jobs": self.jobs}),
            f"{self.prefix()}/runs/{RUN_ID}/artifacts?per_page=100&page=1":
                encode({"total_count": len(self.records),
                        "artifacts": list(self.records.values())}),
        }
        for name, record in self.records.items():
            metadata = self.metadata_overrides.get(name, record)
            routes[f"{self.prefix()}/artifacts/{record['id']}"] = encode(metadata)
            routes[f"{self.prefix()}/artifacts/{record['id']}/zip"] = self.blobs[name]
        return routes

    def context(self):
        """A verified shared context for candidate export/read tests."""
        return package_inputs.SharedInputs(
            run_id=RUN_ID, run_attempt=1, workflow_sha=self.head_sha,
            created_at=self.run["created_at"], binding=self.binding,
            binding_sha256=sha(self.binding_raw), admission=self.admission,
            admission_artifact=package_inputs.ArtifactPin(
                ADMISSION_NAME, ADMISSION_ARTIFACT,
                sha(self.admission_archive), len(self.admission_archive)),
            version=self.binding["version"], source_date_epoch="1797316305",
        )

    def refusal(self):
        return self.assertRaises(package_inputs.Refused)


class ExportCandidateTests(ReleaseFixture):
    def export(self, release, destination=None, repository=None):
        return package_inputs.export_candidate(
            self.source if repository is None else repository, release,
            self.directory / "export" if destination is None else destination,
        )

    def with_source(self, release, revision, tree):
        return replace(release, binding=release.binding | {
            "sourceRevision": revision, "sourceTree": tree,
        })

    def commit_and_rebind(self, release):
        git(self.source, "add", "-A")
        git(self.source, "commit", "-qm", "candidate change")
        return self.with_source(
            release, git(self.source, "rev-parse", "HEAD"),
            git(self.source, "rev-parse", "HEAD^{tree}"),
        )

    def test_export_materialises_committed_bytes_despite_working_tree_state(self):
        release = self.context()
        git(self.source, "update-index", "--assume-unchanged",
            "desktop/Cargo.toml")
        (self.source / "desktop/Cargo.toml").write_bytes(b"[workspace]\n# local\n")
        (self.source / ".gitignore").write_bytes(b"ignored.txt\n")
        (self.source / "ignored.txt").write_bytes(b"ignored\n")
        destination = self.directory / "export"
        self.assertEqual(self.export(release, destination), destination)
        self.assertEqual((destination / "desktop/Cargo.toml").read_bytes(),
                         b"[workspace]\n")
        self.assertEqual((destination / "desktop/Cargo.lock").read_bytes(),
                         linux_fixture.LOCK)
        self.assertFalse((destination / "ignored.txt").exists())
        self.assertFalse((destination / ".gitignore").exists())

    def test_export_disables_git_replacement_objects(self):
        release = self.context()
        original = release.binding["sourceRevision"]
        (self.source / "desktop/Cargo.toml").write_bytes(b"# replacement\n")
        git(self.source, "add", ".")
        git(self.source, "commit", "-qm", "replacement target")
        replacement = git(self.source, "rev-parse", "HEAD")
        git(self.source, "reset", "--hard", original)
        git(self.source, "replace", original, replacement)
        destination = self.directory / "export"
        self.export(release, destination)
        self.assertEqual((destination / "desktop/Cargo.toml").read_bytes(),
                         b"[workspace]\n")

    def test_in_repo_attributes_do_not_omit_or_rewrite_files(self):
        release = self.context()
        (self.source / ".gitattributes").write_bytes(
            b"desktop/Cargo.toml export-ignore\n"
            b"desktop/stamped.txt export-subst\n"
            b"bin/tool export-ignore\n")
        (self.source / "desktop/stamped.txt").write_bytes(b"$Format:%H$\n")
        tool = self.source / "bin/tool"
        tool.parent.mkdir()
        tool.write_bytes(b"#!/bin/sh\necho fixture\n")
        tool.chmod(0o755)
        release = self.commit_and_rebind(release)
        destination = self.directory / "export"
        self.export(release, destination)
        self.assertEqual((destination / ".gitattributes").read_bytes(),
                         b"desktop/Cargo.toml export-ignore\n"
                         b"desktop/stamped.txt export-subst\n"
                         b"bin/tool export-ignore\n")
        self.assertEqual((destination / "desktop/Cargo.toml").read_bytes(),
                         b"[workspace]\n")
        self.assertEqual((destination / "desktop/stamped.txt").read_bytes(),
                         b"$Format:%H$\n")
        self.assertEqual((destination / "bin/tool").read_bytes(),
                         b"#!/bin/sh\necho fixture\n")
        self.assertEqual((destination / "bin/tool").stat().st_mode & 0o777,
                         0o755)
        self.assertEqual((destination / "desktop/Cargo.lock").stat().st_mode
                         & 0o777, 0o644)

    def test_global_attributes_cannot_omit_exported_files(self):
        release = self.context()
        attributes = self.directory / "global-attributes"
        attributes.write_bytes(b"desktop/Cargo.toml export-ignore\n")
        config = self.directory / "global-config"
        config.write_bytes(
            b"[core]\n\tattributesFile = " + str(attributes).encode() + b"\n")
        destination = self.directory / "export"
        with patch.dict(os.environ, {"GIT_CONFIG_GLOBAL": str(config)}):
            self.export(release, destination)
        self.assertEqual((destination / "desktop/Cargo.toml").read_bytes(),
                         b"[workspace]\n")

    def test_user_attributes_file_cannot_omit_exported_files(self):
        release = self.context()
        home = self.directory / "fake-home"
        (home / ".config/git").mkdir(parents=True)
        (home / ".config/git/attributes").write_bytes(
            b"desktop/Cargo.lock export-ignore\n")
        destination = self.directory / "export"
        with patch.dict(os.environ, {"HOME": str(home)}):
            self.export(release, destination)
        self.assertEqual((destination / "desktop/Cargo.lock").read_bytes(),
                         linux_fixture.LOCK)

    def test_symlink_tree_entry_is_refused(self):
        release = self.context()
        (self.source / "link").symlink_to("desktop/Cargo.lock")
        release = self.commit_and_rebind(release)
        with self.assertRaisesRegex(package_inputs.Refused,
                                    "symlink or gitlink"):
            self.export(release)

    def test_gitlink_tree_entry_is_refused(self):
        release = self.context()
        git(self.source, "update-index", "--add", "--cacheinfo",
            f"160000,{release.binding['sourceRevision']},vendor")
        git(self.source, "commit", "-qm", "gitlink")
        release = self.with_source(
            release, git(self.source, "rev-parse", "HEAD"),
            git(self.source, "rev-parse", "HEAD^{tree}"),
        )
        with self.assertRaisesRegex(package_inputs.Refused,
                                    "symlink or gitlink"):
            self.export(release)

    def test_export_inventory_rejects_a_tampered_file(self):
        release = self.context()
        real = package_inputs._write_blobs

        def corrupt(repository, home, listing, destination):
            real(repository, home, listing, destination)
            path = destination / "desktop/Cargo.toml"
            raw = path.read_bytes()
            path.write_bytes(bytes([raw[0] ^ 1]) + raw[1:])

        with patch.object(package_inputs, "_write_blobs", side_effect=corrupt):
            with self.assertRaisesRegex(package_inputs.Refused,
                                        "content differs from the tree"):
                self.export(release)

    def test_wrong_commit_is_refused(self):
        release = self.context()
        drifted = replace(release, binding=release.binding | {
            "sourceRevision": "9" * 40,
        })
        with self.assertRaisesRegex(package_inputs.Refused, "candidate commit"):
            self.export(drifted)

    def test_wrong_tree_is_refused(self):
        release = self.context()
        drifted = replace(release, binding=release.binding | {
            "sourceTree": "9" * 40,
        })
        with self.assertRaisesRegex(package_inputs.Refused, "tree differs"):
            self.export(drifted)

    def test_wrong_lock_is_refused(self):
        release = self.context()
        drifted = replace(release, binding=release.binding | {
            "lockSha256": "sha256:" + "0" * 64,
        })
        with self.assertRaisesRegex(package_inputs.Refused, "approved lock"):
            self.export(drifted)

    def test_non_empty_destination_is_refused(self):
        release = self.context()
        destination = self.directory / "export"
        destination.mkdir()
        (destination / "stale").write_bytes(b"stale\n")
        with self.assertRaisesRegex(package_inputs.Refused, "not empty"):
            self.export(release, destination)

    def test_candidate_repository_must_exist(self):
        release = self.context()
        with self.assertRaisesRegex(package_inputs.Refused, "repository is missing"):
            self.export(release, repository=self.directory / "absent")


class ReadCandidateTests(ReleaseFixture):
    """An exported tree is re-hashed to the admitted Git tree at the time of use."""

    export = ExportCandidateTests.export
    with_source = ExportCandidateTests.with_source
    commit_and_rebind = ExportCandidateTests.commit_and_rebind

    def exported(self):
        release = self.context()
        # Names whose Git order differs from plain path order, an executable
        # file, an empty file and a nested folder.
        for name, raw in (("a/x", b"x"), ("a-b", b"dash"), ("a.b", b"dot"),
                          ("a0", b"zero"), ("desktop/tools/run.sh", b"#!/bin/sh\n"),
                          ("desktop/empty", b""), ("desktop/deep/er/file", b"deep")):
            path = self.source / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        (self.source / "desktop/tools/run.sh").chmod(0o755)
        release = self.commit_and_rebind(release)
        return release, self.export(release)

    def test_exported_tree_hashes_to_the_admitted_git_tree(self):
        release, destination = self.exported()
        candidate = package_inputs.read_candidate(destination, release)
        self.assertEqual(candidate.tree, release.binding["sourceTree"])
        self.assertEqual(candidate.tree, git(self.source, "rev-parse", "HEAD^{tree}"))
        self.assertEqual(candidate.root, destination)
        self.assertEqual(
            {path: f"{mode} {oid}" for path, (mode, oid) in candidate.blobs.items()},
            {line.split("\t")[1]: line.split("\t")[0].replace(" blob", "")
             for line in git(self.source, "ls-tree", "-r", "HEAD").splitlines()})
        self.assertEqual(
            package_inputs.read_candidate_file(candidate, "desktop/deep/er/file", 64),
            b"deep")
        self.assertEqual(package_inputs.read_candidate_file(candidate, "desktop/empty", 64), b"")

    def test_a_tree_that_is_not_the_admitted_tree_is_refused(self):
        release, destination = self.exported()

        def refused(message="differs from the admitted"):
            with self.assertRaisesRegex(package_inputs.Refused, message):
                package_inputs.read_candidate(destination, release)

        target = destination / "desktop/deep/er/file"
        target.write_bytes(b"DEEP")
        refused()
        target.write_bytes(b"deep")
        package_inputs.read_candidate(destination, release)
        (destination / "desktop/extra").write_bytes(b"extra")
        refused()
        (destination / "desktop/extra").unlink()
        (destination / "a0").unlink()
        refused()
        (destination / "a0").write_bytes(b"zero")
        (destination / "a0").chmod(0o755)
        refused()
        (destination / "a0").chmod(0o600)
        refused("mode")
        (destination / "a0").chmod(0o644)
        (destination / "desktop/hollow").mkdir()
        refused("empty directory")
        (destination / "desktop/hollow").rmdir()
        (destination / "link").symlink_to("a0")
        refused("not a regular file")
        (destination / "link").unlink()
        os.link(destination / "a0", destination / "twin")
        refused("not a regular file")
        (destination / "twin").unlink()
        package_inputs.read_candidate(destination, release)
        with self.assertRaisesRegex(package_inputs.Refused, "differs from the admitted"):
            package_inputs.read_candidate(destination, replace(
                release, binding=release.binding | {"sourceTree": "9" * 40}))
        with self.assertRaisesRegex(package_inputs.Refused, "missing"):
            package_inputs.read_candidate(self.directory / "absent", release)

    def test_a_file_is_verified_again_when_it_is_read(self):
        release, destination = self.exported()
        candidate = package_inputs.read_candidate(destination, release)
        target = destination / "desktop/deep/er/file"
        target.write_bytes(b"DEEP")
        with self.assertRaisesRegex(package_inputs.Refused, "differs from the admitted"):
            package_inputs.read_candidate_file(candidate, "desktop/deep/er/file", 64)
        target.write_bytes(b"deep")
        target.chmod(0o755)
        with self.assertRaisesRegex(package_inputs.Refused, "differs from the admitted"):
            package_inputs.read_candidate_file(candidate, "desktop/deep/er/file", 64)
        target.chmod(0o644)
        with self.assertRaisesRegex(package_inputs.Refused, "size limit"):
            package_inputs.read_candidate_file(candidate, "desktop/deep/er/file", 3)
        with self.assertRaisesRegex(package_inputs.Refused, "not in the admitted"):
            package_inputs.read_candidate_file(candidate, "desktop/absent", 64)
        moved = self.directory / "moved"
        (destination / "desktop/deep").rename(moved)
        (destination / "desktop/deep").symlink_to(moved)
        with self.assertRaisesRegex(package_inputs.Refused, "outside"):
            package_inputs.read_candidate_file(candidate, "desktop/deep/er/file", 64)



def _patch(raw, fmt, offset, value):
    data = bytearray(raw)
    struct.pack_into(fmt, data, offset, value)
    return bytes(data)


class SameRunFixture(ReleaseFixture):
    """One in-progress protected release run whose payloads carry real build-info."""

    def setUp(self):
        self._counter = 0
        super().setUp()

    def build(self):
        super().build()
        self.epoch = int(git(self.source, "show", "-s", "--format=%ct", "HEAD"))
        self.epoch_text = str(self.epoch)
        self.record_bytes = info.record(
            version=payload.PRODUCT_VERSION, commit=self.source_revision,
            date=build_info_reader.utc_date(self.epoch),
            account=info.PRODUCTION_ACCOUNT_DIGEST,
        )
        self.binaries = {
            "intcad": info.elf_executable(
                self.record_bytes, filler=b"synthetic intcad desktop bytes\n"),
            "intcad-cli": info.elf_executable(
                filler=b"synthetic intcad cli bytes\n"),
        }
        self.inventory_document = linux_fixture.base_inventory(
            run_id=RUN_ID, run_attempt=1, workflow_sha=self.head_sha,
            engine=ENGINE_REVISION, source=self.source_revision,
            purpose=self.PURPOSE,
            lane="linux" if self.PURPOSE == "rehearsal" else None,
        )
        self.inventory_document["candidate"] = {
            "ref": SOURCE_REF, "commit": self.source_revision,
            "tree": self.source_tree, "lock_sha256": self.lock_sha256,
        }
        self.inventory_document["build"]["release"] = (
            linux_fixture.release_evidence(self.source_revision, self.epoch))
        self._refresh_linux()
        self.native_members = {
            "msi": {
                "intcad.exe": info.pe(self.record_bytes),
                "intcad-cli.exe": info.pe(),
            },
            "dmg": {
                "intcad": info.macho(self.record_bytes),
                "intcad-cli": info.macho(
                    filler=b"synthetic macOS cli bytes\n"),
            },
        }
        self._refresh_native()
        self.run["status"] = "in_progress"
        self.locators = self.make_locators()

    def _refresh_linux(self):
        for name, content in self.binaries.items():
            row = self.inventory_document["binaries"][name]
            row["sha256"] = hashlib.sha256(content).hexdigest()
            row["bytes"] = len(content)
        self.inventory_raw = linux_fixture.encode(self.inventory_document)
        self.linux_archive = self.linux_zip()
        if hasattr(self, "records"):
            receipt_archive = archive({"receipt.json": encode(self.linux_receipt())})
            self.replace(LINUX_NAME, LINUX_ARTIFACT, self.linux_archive)
            self.replace(LINUX_RECEIPT_NAME, LINUX_RECEIPT_ARTIFACT,
                         receipt_archive)

    def _refresh_native(self):
        self.native_pins = {
            kind: {
                name: {"sha256": sha(content), "bytes": len(content)}
                for name, content in members.items()
            }
            for kind, members in self.native_members.items()
        }
        self.native_archives = {
            kind: archive(members)
            for kind, members in self.native_members.items()
        }
        self.native_receipts = {}
        self.native_receipt_archives = {}
        for kind in self.native_members:
            receipt = self.native_receipt(kind)
            receipt["release"] = linux_fixture.release_evidence(
                self.source_revision, self.epoch)
            receipt["package_binary_pins"] = self.native_pins[kind]
            raw = encode(receipt)
            self.native_receipts[kind] = raw
            self.native_receipt_archives[kind] = archive({"receipt.json": raw})
        if hasattr(self, "records"):
            names = {
                "msi": (MSI_PAYLOAD_NAME, MSI_PAYLOAD_ARTIFACT,
                        MSI_RECEIPT_NAME, MSI_RECEIPT_ARTIFACT),
                "dmg": (DMG_PAYLOAD_NAME, DMG_PAYLOAD_ARTIFACT,
                        DMG_RECEIPT_NAME, DMG_RECEIPT_ARTIFACT),
            }
            for kind, (payload_name, payload_id, receipt_name, receipt_id) in names.items():
                self.replace(payload_name, payload_id, self.native_archives[kind])
                self.replace(receipt_name, receipt_id,
                             self.native_receipt_archives[kind])

    def make_locators(self):
        common = {
            "engine_revision": self.admission["engineRevision"],
            "source_revision": self.admission["source"]["revision"],
            "source_tree": self.admission["source"]["tree"],
            "lock_sha256": self.admission["source"]["lockSha256"],
            "workflow_sha": self.head_sha,
            "run_id": str(RUN_ID),
            "run_attempt": "1",
        }
        admission = {
            "approved": "true",
            "artifact_id": str(ADMISSION_ARTIFACT),
            "artifact_digest": self.records[ADMISSION_NAME]["digest"].removeprefix(
                "sha256:"),
            "binding_sha256": self.admission["bindingSha256"],
            "qualification_sha256": self.admission["qualificationSha256"],
            "version": self.binding["version"],
            "source_date_epoch": self.epoch_text,
            **common,
        }
        linux = {
            "verified": "true",
            "artifact_id": str(LINUX_ARTIFACT),
            "archive_sha256": sha(self.linux_archive),
            "archive_bytes": str(len(self.linux_archive)),
            "inventory_sha256": sha(self.inventory_raw),
            "inventory_bytes": str(len(self.inventory_raw)),
            "intcad_sha256": sha(self.binaries["intcad"]),
            "intcad_bytes": str(len(self.binaries["intcad"])),
            "intcad_cli_sha256": sha(self.binaries["intcad-cli"]),
            "intcad_cli_bytes": str(len(self.binaries["intcad-cli"])),
            "binding_sha256": self.admission["bindingSha256"],
            "qualification_sha256": self.admission["qualificationSha256"],
            **common,
        }
        build = {
            "artifact_id": str(LINUX_ARTIFACT),
            "archive_sha256": sha(self.linux_archive),
            "receipt_artifact_id": str(LINUX_RECEIPT_ARTIFACT),
            "receipt_artifact_digest": self.records[LINUX_RECEIPT_NAME]["digest"],
            "cache_handoff": "",
            "inventory_sha256": sha(self.inventory_raw),
            "inventory_bytes": str(len(self.inventory_raw)),
            "intcad_sha256": sha(self.binaries["intcad"]),
            "intcad_bytes": str(len(self.binaries["intcad"])),
            "intcad_cli_sha256": sha(self.binaries["intcad-cli"]),
            "intcad_cli_bytes": str(len(self.binaries["intcad-cli"])),
            **common,
        }
        return {
            "admission": admission,
            "build": build,
            "linux": linux,
            "msi": self._native_locators("msi", MSI_PAYLOAD_ARTIFACT),
            "dmg": self._native_locators("dmg", DMG_PAYLOAD_ARTIFACT),
        }

    def _native_locators(self, kind, payload_id):
        receipt_name = {"msi": MSI_RECEIPT_NAME, "dmg": DMG_RECEIPT_NAME}[kind]
        receipt_id = {"msi": MSI_RECEIPT_ARTIFACT,
                      "dmg": DMG_RECEIPT_ARTIFACT}[kind]
        return {
            "package_payload_id": str(payload_id),
            "package_payload_sha256": sha(self.native_archives[kind]),
            "package_binary_pins": json.dumps(
                self.native_pins[kind], sort_keys=True, separators=(",", ":")),
            "receipt_artifact_id": str(receipt_id),
            "receipt_artifact_digest": self.records[receipt_name]["digest"],
            "cache_handoff": "",
        }

    def locators_for(self, lane):
        locators = {
            "admission": deepcopy(self.locators["admission"]),
            lane: deepcopy(self.locators[lane]),
        }
        if lane == "linux":
            locators["build"] = deepcopy(self.locators["build"])
        return locators

    def load_inputs(self, lane, *, locators=None, routes=None, now=NOW,
                    trusted_control_sha=None, work=None, **kwargs):
        if work is None:
            self._counter += 1
            work = self.directory / f"inputs-{lane}-{self._counter}"
        self.reader = FakeReader(self.routes() if routes is None else routes)
        kwargs.setdefault("purpose", self.PURPOSE)
        return package_inputs.load_inputs(
            RUN_ID, self.reader, work, control=self.control,
            trusted_control_sha=self.head_sha if trusted_control_sha is None
            else trusted_control_sha,
            lane=lane,
            locators=self.locators_for(lane) if locators is None else locators,
            now=now, **kwargs,
        )

    def replace_linux_binary(self, name, content):
        self.binaries = self.binaries | {name: content}
        self._refresh_linux()
        self.locators = self.make_locators()

    def replace_linux_program(self, content):
        self.replace_linux_binary("intcad", content)

    def replace_native_member(self, kind, name, content):
        self.native_members[kind] = self.native_members[kind] | {name: content}
        self._refresh_native()
        self.locators = self.make_locators()

    def replace_native_program(self, kind, content):
        program = "intcad.exe" if kind == "msi" else "intcad"
        self.replace_native_member(kind, program, content)

    def replace_native_receipt(self, kind, receipt):
        raw = encode(receipt)
        self.native_receipts[kind] = raw
        archive_bytes = archive({"receipt.json": raw})
        self.native_receipt_archives[kind] = archive_bytes
        names = {
            "msi": (MSI_RECEIPT_NAME, MSI_RECEIPT_ARTIFACT),
            "dmg": (DMG_RECEIPT_NAME, DMG_RECEIPT_ARTIFACT),
        }
        name, artifact_id = names[kind]
        self.replace(name, artifact_id, archive_bytes)
        self.locators = self.make_locators()

    def mutate_receipt(self, kind):
        if kind == "linux":
            receipt = self.linux_receipt()
        else:
            receipt = self.native_receipt(kind)
            receipt["release"] = linux_fixture.release_evidence(
                self.source_revision, self.epoch)
            receipt["package_binary_pins"] = self.native_pins[kind]
        return receipt


class LoadInputsTests(SameRunFixture):
    def test_linux_inputs_load_independently_without_other_lanes_or_gate(self):
        for job in self.jobs:
            if job["name"] in (CALLER + "windows", CALLER + "macos"):
                job["status"] = "in_progress"
                job["conclusion"] = None
        routes = self.routes()
        result = self.load_inputs("linux", routes=routes, work=self.work)
        self.assertIsInstance(result, package_inputs.LinuxInputs)
        shared = result.shared
        self.assertEqual(shared.run_id, RUN_ID)
        self.assertEqual(shared.run_attempt, 1)
        self.assertEqual(shared.workflow_sha, self.head_sha)
        self.assertEqual(shared.created_at, "2026-12-14T09:00:00Z")
        self.assertEqual(shared.binding, self.binding)
        self.assertEqual(shared.binding_sha256, sha(self.binding_raw))
        self.assertEqual(shared.admission, self.admission)
        self.assertEqual(shared.version, payload.PRODUCT_VERSION)
        self.assertEqual(shared.source_date_epoch, self.epoch_text)
        self.assertEqual(shared.admission_artifact.name, ADMISSION_NAME)
        self.assertEqual(shared.admission_artifact.artifact_id, ADMISSION_ARTIFACT)
        self.assertEqual(shared.admission_artifact.digest,
                         self.records[ADMISSION_NAME]["digest"])
        self.assertEqual(result.payload_artifact.name, LINUX_NAME)
        self.assertEqual(result.payload_artifact.artifact_id, LINUX_ARTIFACT)
        self.assertEqual(result.payload_artifact.digest,
                         self.records[LINUX_NAME]["digest"])
        self.assertEqual(result.payload_artifact.size,
                         self.records[LINUX_NAME]["size_in_bytes"])
        self.assertEqual(result.payload, self.work / "linux-payload.zip")
        self.assertEqual(result.payload.stat().st_mode & 0o777, 0o600)
        self.assertEqual(result.payload.read_bytes(), self.linux_archive)
        self.assertEqual(result.facts, {
            "schemaVersion": 1, "kind": payload.PAYLOAD_KIND,
            "repositoryId": REPOSITORY_ID, "runId": RUN_ID, "runAttempt": 1,
            "workflowSha": self.head_sha, "engineRevision": ENGINE_REVISION,
            "artifactId": LINUX_ARTIFACT, "artifactName": payload.ARTIFACT_NAME,
            "archiveSha256": sha(self.linux_archive),
            "archiveBytes": len(self.linux_archive),
            "inventorySha256": sha(self.inventory_raw),
            "inventoryBytes": len(self.inventory_raw),
            "sourceRevision": self.source_revision,
            "sourceTree": self.source_tree,
            "lockSha256": "sha256:" + self.lock_sha256,
            "target": payload.TARGET,
            "binaries": {
                name: {"sha256": sha(content), "bytes": len(content)}
                for name, content in self.binaries.items()
            },
        })
        self.assertEqual([row["slice"] for row in result.build_info], ["elf"])
        self.assertEqual(result.receipt.name, LINUX_RECEIPT_NAME)
        self.assertEqual(result.receipt.artifact_id, LINUX_RECEIPT_ARTIFACT)
        self.assertEqual(result.receipt.digest,
                         self.records[LINUX_RECEIPT_NAME]["digest"])

    def test_msi_inputs_load_independently(self):
        for job in self.jobs:
            if job["name"] in (CALLER + "build",
                               CALLER + "Verify the one Linux build payload",
                               CALLER + "macos"):
                job["status"] = "in_progress"
                job["conclusion"] = None
        result = self.load_inputs("msi", work=self.work)
        self.assertIsInstance(result, package_inputs.NativeInputs)
        self.assertEqual(result.kind, "msi")
        self.assertEqual(result.shared.binding, self.binding)
        self.assertEqual(result.payload.read_bytes(), self.native_archives["msi"])
        self.assertEqual(result.payload.stat().st_mode & 0o777, 0o600)
        self.assertEqual(result.payload_artifact.name, MSI_PAYLOAD_NAME)
        self.assertEqual(result.payload_artifact.artifact_id, MSI_PAYLOAD_ARTIFACT)
        self.assertEqual(result.payload_artifact.digest,
                         self.records[MSI_PAYLOAD_NAME]["digest"])
        self.assertEqual(result.facts, self.native_pins["msi"])
        self.assertEqual([row["slice"] for row in result.build_info], ["pe"])
        self.assertEqual(result.receipt.name, MSI_RECEIPT_NAME)
        self.assertEqual(result.receipt.artifact_id, MSI_RECEIPT_ARTIFACT)
        self.assertEqual(result.receipt.digest,
                         self.records[MSI_RECEIPT_NAME]["digest"])

    def test_dmg_inputs_load_independently(self):
        for job in self.jobs:
            if job["name"] in (CALLER + "build",
                               CALLER + "Verify the one Linux build payload",
                               CALLER + "windows"):
                job["status"] = "in_progress"
                job["conclusion"] = None
        result = self.load_inputs("dmg", work=self.work)
        self.assertIsInstance(result, package_inputs.NativeInputs)
        self.assertEqual(result.kind, "dmg")
        self.assertEqual(result.shared.admission, self.admission)
        self.assertEqual(result.payload.read_bytes(), self.native_archives["dmg"])
        self.assertEqual(result.payload_artifact.name, DMG_PAYLOAD_NAME)
        self.assertEqual(result.payload_artifact.artifact_id, DMG_PAYLOAD_ARTIFACT)
        self.assertEqual(result.payload_artifact.digest,
                         self.records[DMG_PAYLOAD_NAME]["digest"])
        self.assertEqual(result.facts, self.native_pins["dmg"])
        self.assertEqual([row["slice"] for row in result.build_info], ["macho"])
        self.assertEqual(result.receipt.name, DMG_RECEIPT_NAME)
        self.assertEqual(result.receipt.artifact_id, DMG_RECEIPT_ARTIFACT)
        self.assertEqual(result.receipt.digest,
                         self.records[DMG_RECEIPT_NAME]["digest"])

    def test_dmg_universal_program_must_contain_only_the_arm64_target(self):
        slices = info.fat(
            (info.CPU_X86_64, info.macho(self.record_bytes,
                                          cputype=info.CPU_X86_64)),
            (info.CPU_ARM64, info.macho(self.record_bytes)),
        )
        self.replace_native_program("dmg", slices)
        with self.assertRaisesRegex(package_inputs.Refused, "x86_64|ARM64"):
            self.load_inputs("dmg")

    def test_wrong_run_and_attempt_are_refused(self):
        cases = (
            ("run id", lambda: self.run.update(id=RUN_ID + 1)),
            ("second attempt", lambda: self.run.update(run_attempt=2)),
            ("release path", lambda: self.run.update(
                path=".github/workflows/desktop-build.yml")),
            ("branch", lambda: self.run.update(head_branch="release/other")),
            ("actor", lambda: self.run["actor"].update(id=1)),
            ("completed run", lambda: self.run.update(
                status="completed", conclusion="success")),
            ("failed run", lambda: self.run.update(
                status="completed", conclusion="failure")),
        )
        for label, mutate in cases:
            with self.subTest(label=label):
                self.setUp()
                mutate()
                with self.refusal():
                    self.load_inputs("linux")

    def test_admission_output_run_and_attempt_must_match(self):
        for field, value in (("run_id", str(RUN_ID + 1)),
                             ("run_attempt", "2"),
                             ("approved", "false")):
            with self.subTest(field=field):
                self.setUp()
                locators = self.locators_for("linux")
                locators["admission"][field] = value
                with self.refusal():
                    self.load_inputs("linux", locators=locators)

    def test_changed_or_failed_run_at_the_end_is_refused(self):
        run_route = f"{self.prefix()}/runs/{RUN_ID}"
        for label, changed in (
            ("completed", self.run | {"status": "completed",
                                       "conclusion": "success"}),
            ("failed", self.run | {"status": "completed",
                                    "conclusion": "failure"}),
            ("attempt", self.run | {"run_attempt": 2}),
            ("head", self.run | {"head_sha": "f" * 40}),
        ):
            with self.subTest(label=label):
                self.setUp()
                routes = self.routes()
                routes[run_route] = [encode(self.run), encode(changed)]
                with self.refusal():
                    self.load_inputs("linux", routes=routes)

    def test_upstream_artifact_id_and_digest_must_match_github_metadata(self):
        cases = (
            ("linux", "admission", "artifact_id", str(ADMISSION_ARTIFACT + 1)),
            ("linux", "admission", "artifact_digest", "0" * 64),
            ("linux", "linux", "artifact_id", str(LINUX_ARTIFACT + 1)),
            ("linux", "linux", "archive_sha256", sha(b"wrong archive")),
            ("msi", "msi", "package_payload_id", str(MSI_PAYLOAD_ARTIFACT + 1)),
            ("msi", "msi", "package_payload_sha256", sha(b"wrong archive")),
            ("dmg", "dmg", "package_payload_id", str(DMG_PAYLOAD_ARTIFACT + 1)),
            ("dmg", "dmg", "package_payload_sha256", sha(b"wrong archive")),
        )
        for lane, section, field, value in cases:
            with self.subTest(lane=lane, field=field):
                self.setUp()
                locators = self.locators_for(lane)
                locators[section][field] = value
                with self.refusal():
                    self.load_inputs(lane, locators=locators)

    def test_listing_artifact_expiry_is_checked_while_by_id_metadata_is_valid(self):
        cases = {
            "missing": lambda record: record.pop("expires_at"),
            "malformed": lambda record: record.__setitem__(
                "expires_at", "2026-12-20"),
            "expired": lambda record: record.__setitem__(
                "expires_at", "2026-12-14T11:00:00Z"),
            "too soon": lambda record: record.__setitem__(
                "expires_at", "2026-12-16T12:00:00Z"),
        }
        for label, mutate in cases.items():
            with self.subTest(label=label):
                self.setUp()
                self.metadata_overrides[LINUX_NAME] = dict(
                    self.records[LINUX_NAME])
                mutate(self.records[LINUX_NAME])
                with self.refusal():
                    self.load_inputs("linux")

    def test_by_id_metadata_and_downloaded_bytes_are_checked(self):
        self.metadata_overrides[LINUX_NAME] = deepcopy(
            self.records[LINUX_NAME]) | {"id": LINUX_ARTIFACT + 1}
        with self.refusal():
            self.load_inputs("linux")
        self.setUp()
        self.metadata_overrides[MSI_PAYLOAD_NAME] = deepcopy(
            self.records[MSI_PAYLOAD_NAME]) | {"digest": sha(b"other")}
        with self.refusal():
            self.load_inputs("msi")
        self.setUp()
        self.blobs[DMG_PAYLOAD_NAME] = archive({
            "intcad": b"other bytes", "intcad-cli": b"other cli",
        })
        with self.assertRaisesRegex(package_inputs.Refused, "mismatch"):
            self.load_inputs("dmg")

    def test_duplicate_or_missing_or_expired_artifact_is_refused(self):
        duplicate = self.record(MSI_RECEIPT_ARTIFACT + 1, MSI_RECEIPT_NAME,
                                self.native_receipt_archives["msi"])
        self.records["duplicate"] = duplicate
        self.blobs["duplicate"] = self.native_receipt_archives["msi"]
        with self.assertRaisesRegex(package_inputs.Refused, "duplicated"):
            self.load_inputs("msi")
        self.setUp()
        del self.records[DMG_RECEIPT_NAME]
        del self.blobs[DMG_RECEIPT_NAME]
        with self.assertRaisesRegex(package_inputs.Refused, "missing"):
            self.load_inputs("dmg")
        self.setUp()
        self.records[LINUX_RECEIPT_NAME]["expired"] = True
        with self.assertRaisesRegex(package_inputs.Refused, "expired"):
            self.load_inputs("linux")

    def test_stale_or_changed_binding_is_refused(self):
        for field, value in (
            ("binding_sha256", sha(b"stale binding")),
            ("qualification_sha256", sha(b"stale qualification")),
            ("source_revision", "9" * 40),
            ("workflow_sha", "f" * 40),
            ("version", "9.9.9"),
        ):
            with self.subTest(field=field):
                self.setUp()
                locators = self.locators_for("linux")
                locators["admission"][field] = value
                with self.refusal():
                    self.load_inputs("linux", locators=locators)
        self.setUp()
        self.binding = deepcopy(self.binding)
        self.binding["sourceRevision"] = "9" * 40
        self.binding_raw = encode(self.binding)
        self.replace(ADMISSION_NAME, ADMISSION_ARTIFACT, self.admission_zip())
        self.locators = self.make_locators()
        with self.assertRaisesRegex(package_inputs.Refused, "approved release"):
            self.load_inputs("linux")

    def test_linux_locator_must_match_verified_payload_facts(self):
        for field in (
            "archive_bytes", "inventory_sha256", "inventory_bytes",
            "intcad_sha256", "intcad_bytes", "intcad_cli_sha256",
            "intcad_cli_bytes", "engine_revision", "source_revision",
            "source_tree", "lock_sha256", "workflow_sha", "run_id",
            "run_attempt", "binding_sha256", "qualification_sha256",
        ):
            with self.subTest(field=field):
                self.setUp()
                locators = self.locators_for("linux")
                locators["linux"][field] = "1" if field.endswith("_bytes") else (
                    "f" * 40 if field in ("engine_revision", "source_revision",
                                          "source_tree", "workflow_sha")
                    else "2" if field in ("run_id", "run_attempt")
                    else sha(b"other"))
                with self.refusal():
                    self.load_inputs("linux", locators=locators)
        self.setUp()
        locators = self.locators_for("linux")
        locators["linux"]["verified"] = "false"
        with self.refusal():
            self.load_inputs("linux", locators=locators)

    def test_output_names_must_be_the_current_workflow_outputs(self):
        cases = (
            ("linux", "admission",
             lambda value: value["admission"].pop("artifact_id")),
            ("linux", "linux",
             lambda value: value["linux"].update(archive_sha="wrong-name")),
            ("msi", "msi",
             lambda value: value["msi"].update(package_payload_id="wrong-name")),
        )
        for lane, section, mutate in cases:
            with self.subTest(lane=lane, section=section):
                self.setUp()
                locators = self.locators_for(lane)
                mutate(locators)
                with self.refusal():
                    self.load_inputs(lane, locators=locators)

    def test_unknown_lane_or_locator_sections_are_refused(self):
        with self.refusal():
            self.load_inputs("flatpak", locators=self.locators_for("linux"))
        with self.refusal():
            self.load_inputs("linux", locators={
                "admission": self.locators["admission"],
                "linux": self.locators["linux"],
                "msi": self.locators["msi"],
            })

    def test_native_pins_must_match_payload_bytes(self):
        for lane in ("msi", "dmg"):
            with self.subTest(lane=lane):
                self.setUp()
                locators = self.locators_for(lane)
                pins = json.loads(locators[lane]["package_binary_pins"])
                key = next(iter(pins))
                pins[key]["sha256"] = sha(b"other")
                locators[lane]["package_binary_pins"] = json.dumps(pins)
                with self.refusal():
                    self.load_inputs(lane, locators=locators)
            with self.subTest(lane=lane, size=True):
                self.setUp()
                locators = self.locators_for(lane)
                pins = json.loads(locators[lane]["package_binary_pins"])
                key = next(iter(pins))
                pins[key]["bytes"] += 1
                locators[lane]["package_binary_pins"] = json.dumps(pins)
                with self.refusal():
                    self.load_inputs(lane, locators=locators)
        for lane, payload_name, payload_id in (
            ("msi", MSI_PAYLOAD_NAME, MSI_PAYLOAD_ARTIFACT),
            ("dmg", DMG_PAYLOAD_NAME, DMG_PAYLOAD_ARTIFACT),
        ):
            with self.subTest(lane=lane, swapped=True):
                self.setUp()
                program = "intcad.exe" if lane == "msi" else "intcad"
                changed = self.native_members[lane][program] + b"tampered"
                archive_bytes = archive(self.native_members[lane] | {program: changed})
                self.replace(payload_name, payload_id, archive_bytes)
                self.native_archives[lane] = archive_bytes
                self.locators = self.make_locators()
                with self.assertRaisesRegex(package_inputs.Refused, "payload|digest"):
                    self.load_inputs(lane)

    def test_msi_payload_keeps_the_windows_static_crt_check(self):
        dynamic = info.pe_image(
            imports=("KERNEL32.dll", "VCRUNTIME140.dll"),
            marker=self.record_bytes,
        )
        self.replace_native_program("msi", dynamic)
        with self.assertRaisesRegex(package_inputs.Refused, "VCRUNTIME140.dll"):
            self.load_inputs("msi")

    def test_missing_or_mismatched_linux_build_info_is_refused(self):
        for label, reason in (
            ("missing", "no build-info record"),
            ("release flag", "field release"),
            ("version", "field version"),
            ("commit", "field commit"),
            ("date", "field date"),
            ("account", "field account"),
        ):
            with self.subTest(label=label):
                self.setUp()
                fields = {
                    "version": payload.PRODUCT_VERSION,
                    "commit": self.source_revision,
                    "date": build_info_reader.utc_date(self.epoch),
                    "account": info.PRODUCTION_ACCOUNT_DIGEST,
                }
                if label == "missing":
                    content = info.elf_executable(
                        filler=b"no build-info record\n")
                else:
                    fields[{
                        "release flag": "release",
                    }.get(label, label)] = {
                        "release flag": "0", "version": "9.9.9",
                        "commit": "9" * 40, "date": "2020-01-01",
                        "account": "sha256:" + "0" * 64,
                    }[label]
                    content = info.elf_executable(info.record(**fields))
                self.replace_linux_program(content)
                with self.assertRaisesRegex(package_inputs.Refused, reason):
                    self.load_inputs("linux")

    def test_missing_or_mismatched_native_build_info_is_refused(self):
        cases = (
            ("msi missing", "msi", None, "no build-info record"),
            ("msi release flag", "msi", "release", "field release"),
            ("msi version", "msi", "version", "field version"),
            ("dmg missing", "dmg", None, "no build-info record"),
            ("dmg commit", "dmg", "commit", "field commit"),
            ("dmg date", "dmg", "date", "field date"),
            ("dmg account", "dmg", "account", "field account"),
        )
        for label, lane, kind, reason in cases:
            with self.subTest(label=label):
                self.setUp()
                fields = {
                    "version": payload.PRODUCT_VERSION,
                    "commit": self.source_revision,
                    "date": build_info_reader.utc_date(self.epoch),
                    "account": info.PRODUCTION_ACCOUNT_DIGEST,
                }
                if kind is None:
                    content = info.pe() if lane == "msi" else info.macho()
                else:
                    fields[kind] = {
                        "release": "0", "version": "9.9.9", "commit": "9" * 40,
                        "date": "2020-01-01", "account": "sha256:" + "0" * 64,
                    }[kind]
                    record = info.record(**fields)
                    content = info.pe(record) if lane == "msi" else info.macho(record)
                self.replace_native_program(lane, content)
                with self.assertRaisesRegex(package_inputs.Refused, reason):
                    self.load_inputs(lane)

    def test_source_date_epoch_locator_changes_the_build_info_expectation(self):
        locators = self.locators_for("linux")
        locators["admission"]["source_date_epoch"] = str(self.epoch - 86400)
        with self.assertRaisesRegex(package_inputs.Refused, "field date"):
            self.load_inputs("linux", locators=locators)
        self.setUp()
        locators = self.locators_for("msi")
        locators["admission"]["source_date_epoch"] = "0"
        with self.refusal():
            self.load_inputs("msi", locators=locators)

    def test_warm_cache_is_refused(self):
        for change in ("sccache", "restored", None):
            with self.subTest(label=change):
                self.setUp()
                receipt = self.mutate_receipt("msi")
                if change is None:
                    receipt["build"].pop("cache")
                else:
                    receipt["build"]["cache"] = change
                self.replace_native_receipt("msi", receipt)
                with self.assertRaisesRegex(package_inputs.Refused,
                                            "compiler cache"):
                    self.load_inputs("msi")
        self.setUp()
        self.inventory_document["build"]["cache"] = "sccache"
        self._refresh_linux()
        self.locators = self.make_locators()
        with self.assertRaisesRegex(package_inputs.Refused, "compiler cache"):
            self.load_inputs("linux")
        self.setUp()
        locators = self.locators_for("dmg")
        locators["dmg"]["cache_handoff"] = "12345"
        with self.refusal():
            self.load_inputs("dmg", locators=locators)

    def test_completed_selected_job_is_required_but_unrelated_jobs_are_not(self):
        index = next(index for index, job in enumerate(self.jobs)
                     if job["name"] == CALLER + "Verify the one Linux build payload")
        self.jobs[index]["conclusion"] = "failure"
        with self.refusal():
            self.load_inputs("linux")

    def test_loading_refuses_a_windows_runner(self):
        with patch.object(package_inputs.sys, "platform", "win32"), self.refusal():
            self.load_inputs("linux")


    def test_linux_binary_formats_are_static_x86_64_elf_executables(self):
        cases = (
            ("wrong machine", lambda raw: _patch(raw, "<H", 18, 183),
             "x86_64"),
            ("short header", lambda raw: raw[:64], "ELF|program header"),
            ("non-executable type", lambda raw: _patch(raw, "<H", 16, 1),
             "executable ELF"),
            ("entry outside load segment", lambda raw: _patch(raw, "<Q", 24, 0x10000),
             "entry"),
            ("non-executable load segment",
             lambda raw: _patch(raw, "<I", 64 + 4, 4),
             "executable ELF program segment"),
            ("ELF32", lambda raw: _patch(raw, "<B", 4, 1), "ELF64"),
            ("not ELF", lambda raw: b"#!/bin/sh\nexit 0\n", "ELF"),
        )
        for name in ("intcad", "intcad-cli"):
            base = (info.elf_executable(self.record_bytes) if name == "intcad"
                    else info.elf_executable(filler=b"synthetic cli bytes\n"))
            for label, mutate, reason in cases:
                with self.subTest(name=name, label=label):
                    self.setUp()
                    self.replace_linux_binary(name, mutate(base))
                    with self.assertRaisesRegex(package_inputs.Refused, reason):
                        self.load_inputs("linux")

    def test_linux_pie_entrypoint_inside_executable_load_segment_is_accepted(self):
        for name, content in (
            ("intcad", info.elf_executable(self.record_bytes)),
            ("intcad-cli", info.elf_executable(filler=b"pie cli bytes\n")),
        ):
            with self.subTest(name=name):
                raw = content
                self.assertEqual(struct.unpack_from("<H", raw, 16)[0], 3)
                self.assertEqual(struct.unpack_from("<H", raw, 18)[0], 62)
        result = self.load_inputs("linux")
        self.assertEqual(result.facts["target"], payload.TARGET)

    def test_macho_load_commands_and_entry_are_bounded_and_executable(self):
        for name in ("intcad", "intcad-cli"):
            base = (info.macho(self.record_bytes) if name == "intcad"
                    else info.macho(filler=b"synthetic cli bytes\n"))
            main_at = base.find(struct.pack("<I", 0x80000028))
            self.assertGreater(main_at, 0)

            def misaligned(raw):
                offset = raw.find(struct.pack("<I", 0x80000028))
                changed = _patch(raw, "<I", 20, 180)
                changed = _patch(changed, "<I", offset + 4, 28)
                return _patch(changed, "<Q", offset + 8, 212)

            def no_header_mapping(raw):
                changed = _patch(raw, "<Q", 32 + 40, 0x10)
                return _patch(changed, "<Q", 32 + 48, len(raw) - 0x10)

            def zero_fill(raw):
                offset = raw.find(struct.pack("<I", 0x80000028))
                changed = _patch(raw, "<Q", 32 + 32, len(raw) + 0x1000)
                return _patch(changed, "<Q", offset + 8, len(raw) + 0x10)

            cases = (
                ("misaligned 64-bit command size", misaligned,
                 "load command"),
                ("no header mapping", no_header_mapping,
                 "header|__TEXT"),
                ("entry in zero-fill", zero_fill, "entry|executable"),
                ("zero load commands",
                 lambda raw: _patch(_patch(raw, "<I", 16, 0), "<I", 20, 0),
                 "load command|LC_MAIN"),
                ("missing LC_MAIN",
                 lambda raw: _patch(raw, "<I", raw.find(
                     struct.pack("<I", 0x80000028)), 0x1B),
                 "LC_MAIN"),
                ("entry outside executable mapping",
                 lambda raw: _patch(raw, "<Q", raw.find(
                     struct.pack("<I", 0x80000028)) + 8, 0x100000),
                 "entry"),
                ("entry inside header",
                 lambda raw: _patch(raw, "<Q", raw.find(
                     struct.pack("<I", 0x80000028)) + 8, 16),
                 "entry"),
                ("unbounded load commands",
                 lambda raw: _patch(raw, "<I", 20, len(raw) + 1),
                 "load command"),
                ("invalid command size",
                 lambda raw: _patch(raw, "<I", 32 + 4, 0),
                 "load command"),
                ("non-executable mapping",
                 lambda raw: _patch(_patch(raw, "<i", 32 + 56, 1),
                                     "<i", 32 + 60, 1),
                 "executable Mach-O segment"),
                ("segment outside slice",
                 lambda raw: _patch(raw, "<Q", 32 + 48, len(raw) + 1),
                 "segment"),
            )
            for label, mutate, reason in cases:
                with self.subTest(name=name, label=label):
                    self.setUp()
                    base = (info.macho(self.record_bytes) if name == "intcad"
                            else info.macho(filler=b"synthetic cli bytes\n"))
                    self.replace_native_member("dmg", name, mutate(base))
                    with self.assertRaisesRegex(package_inputs.Refused, reason):
                        self.load_inputs("dmg")

    def test_macho_truncated_fat_header_is_refused_without_struct_error(self):
        for name in ("intcad", "intcad-cli"):
            for magic in (b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf"):
                for length in (4, 7):
                    with self.subTest(name=name, magic=magic, length=length):
                        self.setUp()
                        raw = magic + bytes(length - 4)
                        self.replace_native_member("dmg", name, raw)
                        with self.assertRaisesRegex(package_inputs.Refused,
                                                    "Mach-O|truncated"):
                            self.load_inputs("dmg")

    def test_native_binary_formats_are_static_target_executables(self):
        for lane in ("msi", "dmg"):
            for name in native.BINARY_LAYOUTS[lane]:
                with self.subTest(lane=lane, name=name, label="wrong machine"):
                    self.setUp()
                    if lane == "msi":
                        base = (info.pe(self.record_bytes) if name == "intcad.exe"
                                else info.pe())
                        raw = _patch(base, "<H", pe_fixture.PE_OFFSET + 4, 0xAA64)
                        reason = "AMD64|x64"
                    else:
                        base = (info.macho(self.record_bytes) if name == "intcad"
                                else info.macho(filler=b"synthetic cli bytes\n"))
                        raw = info.macho(
                            self.record_bytes if name == "intcad"
                            else b"synthetic cli bytes\n",
                            cputype=info.CPU_X86_64)
                        reason = "ARM64|x86_64"
                    self.replace_native_member(lane, name, raw)
                    with self.assertRaisesRegex(package_inputs.Refused, reason):
                        self.load_inputs(lane)
                with self.subTest(lane=lane, name=name, label="short header"):
                    self.setUp()
                    raw = b"MZ" + bytes(24) if lane == "msi" else (
                        info.macho(self.record_bytes)[:16]
                        if name == "intcad" else
                        info.macho(filler=b"cli")[:16])
                    self.replace_native_member(lane, name, raw)
                    with self.assertRaisesRegex(package_inputs.Refused,
                                                "PE|Windows|Mach-O|header"):
                        self.load_inputs(lane)
                with self.subTest(lane=lane, name=name,
                                  label="non-executable type"):
                    self.setUp()
                    if lane == "msi":
                        base = (info.pe(self.record_bytes) if name == "intcad.exe"
                                else info.pe())
                        raw = _patch(base, "<H", pe_fixture.PE_OFFSET + 22,
                                     0x2022)
                        reason = "executable image|DLL|Windows"
                    else:
                        base = (info.macho(self.record_bytes) if name == "intcad"
                                else info.macho(filler=b"synthetic cli bytes\n"))
                        raw = _patch(base, "<I", 12, 6)
                        reason = "executable|file type|Mach-O"
                    self.replace_native_member(lane, name, raw)
                    with self.assertRaisesRegex(package_inputs.Refused, reason):
                        self.load_inputs(lane)
                with self.subTest(lane=lane, name=name, label="not executable"):
                    self.setUp()
                    raw = (b"not a PE executable\n" if lane == "msi"
                           else b"not a Mach-O executable\n")
                    self.replace_native_member(lane, name, raw)
                    with self.assertRaisesRegex(package_inputs.Refused,
                                                "PE|Windows|Mach-O"):
                        self.load_inputs(lane)

    def test_linux_build_outputs_must_match_the_verified_payload(self):
        self.setUp()
        locators = self.locators_for("linux")
        locators.pop("build")
        with self.refusal():
            self.load_inputs("linux", locators=locators)
        for field, value in (
            ("artifact_id", str(LINUX_ARTIFACT + 1)),
            ("archive_sha256", sha(b"other archive")),
            ("receipt_artifact_id", str(LINUX_RECEIPT_ARTIFACT + 1)),
            ("cache_handoff", "12345"),
            ("inventory_sha256", sha(b"other inventory")),
            ("intcad_sha256", sha(b"other binary")),
            ("source_revision", "9" * 40),
            ("run_id", str(RUN_ID + 1)),
            ("run_attempt", "2"),
        ):
            with self.subTest(field=field):
                self.setUp()
                locators = self.locators_for("linux")
                locators["build"][field] = value
                with self.refusal():
                    self.load_inputs("linux", locators=locators)
        with self.subTest(field="missing output"):
            self.setUp()
            locators = self.locators_for("linux")
            locators["build"].pop("receipt_artifact_id")
            with self.refusal():
                self.load_inputs("linux", locators=locators)

    def test_linux_receipt_artifact_id_and_digest_are_checked(self):
        result = self.load_inputs("linux")
        self.assertEqual(result.receipt.artifact_id, LINUX_RECEIPT_ARTIFACT)
        self.assertEqual(result.receipt.digest,
                         self.records[LINUX_RECEIPT_NAME]["digest"])
        self.setUp()
        self.metadata_overrides[LINUX_RECEIPT_NAME] = deepcopy(
            self.records[LINUX_RECEIPT_NAME]) | {"digest": sha(b"other")}
        with self.refusal():
            self.load_inputs("linux")
        self.setUp()
        changed = bytearray(self.blobs[LINUX_RECEIPT_NAME])
        changed[-1] ^= 1
        self.blobs[LINUX_RECEIPT_NAME] = bytes(changed)
        with self.assertRaisesRegex(package_inputs.Refused, "digest mismatch|mismatch"):
            self.load_inputs("linux")
        self.setUp()
        del self.records[LINUX_RECEIPT_NAME]
        del self.blobs[LINUX_RECEIPT_NAME]
        with self.assertRaisesRegex(package_inputs.Refused, "missing"):
            self.load_inputs("linux")

    def test_linux_receipt_locator_digest_is_required_and_single_prefixed(self):
        for label, value in (
            ("bare", self.records[LINUX_RECEIPT_NAME]["digest"].removeprefix(
                "sha256:")),
            ("double prefix", "sha256:" + self.records[LINUX_RECEIPT_NAME][
                "digest"]),
            ("uppercase", "sha256:" + "A" * 64),
            ("other", sha(b"other receipt")),
        ):
            with self.subTest(label=label):
                self.setUp()
                locators = self.locators_for("linux")
                locators["build"]["receipt_artifact_digest"] = value
                with self.refusal():
                    self.load_inputs("linux", locators=locators)
        self.setUp()
        locators = self.locators_for("linux")
        locators["build"].pop("receipt_artifact_digest")
        with self.refusal():
            self.load_inputs("linux", locators=locators)

    def test_native_receipt_locators_are_required_and_bound_by_id_and_digest(self):
        for lane in ("msi", "dmg"):
            receipt_name = {"msi": MSI_RECEIPT_NAME, "dmg": DMG_RECEIPT_NAME}[lane]
            receipt_id = {"msi": MSI_RECEIPT_ARTIFACT,
                          "dmg": DMG_RECEIPT_ARTIFACT}[lane]
            payload_id = {"msi": MSI_PAYLOAD_ARTIFACT,
                          "dmg": DMG_PAYLOAD_ARTIFACT}[lane]
            self.setUp()
            result = self.load_inputs(
                lane, work=self.directory / f"valid-{lane}")
            self.assertEqual(result.receipt.name, receipt_name)
            self.assertEqual(result.receipt.artifact_id, receipt_id)
            self.assertEqual(result.receipt.digest,
                             self.records[receipt_name]["digest"])
            for field in ("receipt_artifact_id", "receipt_artifact_digest"):
                with self.subTest(lane=lane, missing=field):
                    self.setUp()
                    locators = self.locators_for(lane)
                    locators[lane].pop(field)
                    with self.refusal():
                        self.load_inputs(lane, locators=locators)
            for field, value in (
                ("receipt_artifact_id", str(receipt_id + 1)),
                ("receipt_artifact_id", str(payload_id)),
                ("receipt_artifact_digest", sha(self.native_archives[lane])),
                ("receipt_artifact_digest", self.records[receipt_name][
                    "digest"].removeprefix("sha256:")),
                ("receipt_artifact_digest", "sha256:" + self.records[
                    receipt_name]["digest"]),
            ):
                with self.subTest(lane=lane, field=field, value=value[:24]):
                    self.setUp()
                    locators = self.locators_for(lane)
                    locators[lane][field] = value
                    with self.refusal():
                        self.load_inputs(lane, locators=locators)
            with self.subTest(lane=lane, by_id="metadata"):
                self.setUp()
                self.metadata_overrides[receipt_name] = deepcopy(
                    self.records[receipt_name]) | {
                        "digest": sha(b"other receipt")}
                with self.refusal():
                    self.load_inputs(lane)
            with self.subTest(lane=lane, bytes="downloaded"):
                self.setUp()
                changed = bytearray(self.blobs[receipt_name])
                changed[-1] ^= 1
                self.blobs[receipt_name] = bytes(changed)
                with self.assertRaisesRegex(package_inputs.Refused,
                                            "digest mismatch|mismatch"):
                    self.load_inputs(lane)

    def test_explicit_empty_cache_handoffs_are_required_for_every_lane(self):
        for lane, section in (("linux", "build"), ("msi", "msi"),
                              ("dmg", "dmg")):
            with self.subTest(lane=lane):
                self.setUp()
                locators = self.locators_for(lane)
                self.assertEqual(locators[section]["cache_handoff"], "")
                locators[section].pop("cache_handoff")
                with self.refusal():
                    self.load_inputs(lane, locators=locators)

    def test_native_receipt_must_bind_the_measured_binary_pins(self):
        for lane in ("msi", "dmg"):
            with self.subTest(lane=lane, label="sha256"):
                self.setUp()
                receipt = self.mutate_receipt(lane)
                pins = deepcopy(receipt["package_binary_pins"])
                next(iter(pins.values()))["sha256"] = sha(b"other")
                receipt["package_binary_pins"] = pins
                self.replace_native_receipt(lane, receipt)
                with self.assertRaisesRegex(package_inputs.Refused,
                                            "binary pins|receipt"):
                    self.load_inputs(lane)
            with self.subTest(lane=lane, label="bytes"):
                self.setUp()
                receipt = self.mutate_receipt(lane)
                pins = deepcopy(receipt["package_binary_pins"])
                next(iter(pins.values()))["bytes"] += 1
                receipt["package_binary_pins"] = pins
                self.replace_native_receipt(lane, receipt)
                with self.assertRaisesRegex(package_inputs.Refused,
                                            "binary pins|receipt"):
                    self.load_inputs(lane)
            for label, value in (("missing", None), ("wrong type", [])):
                with self.subTest(lane=lane, label=label):
                    self.setUp()
                    receipt = self.mutate_receipt(lane)
                    if value is None:
                        receipt.pop("package_binary_pins")
                    else:
                        receipt["package_binary_pins"] = value
                    self.replace_native_receipt(lane, receipt)
                    with self.assertRaisesRegex(package_inputs.Refused,
                                                "binary pins|receipt"):
                        self.load_inputs(lane)

    def test_job_run_attempt_may_be_omitted_or_must_be_int_one(self):
        for job in self.jobs:
            job.pop("run_attempt", None)
        result = self.load_inputs("linux")
        self.assertEqual(result.shared.run_id, RUN_ID)
        for value in (2, True, "1", None):
            with self.subTest(value=value):
                self.setUp()
                index = next(index for index, job in enumerate(self.jobs)
                             if job["name"] == CALLER + "Verify the one Linux build payload")
                self.jobs[index]["run_attempt"] = value
                with self.refusal():
                    self.load_inputs("linux")

    def test_native_receipt_run_attempt_must_be_a_strict_int_one(self):
        for lane in ("msi", "dmg"):
            for value in (True, 1.0, "1", 2, None):
                with self.subTest(lane=lane, value=value):
                    self.setUp()
                    receipt = self.mutate_receipt(lane)
                    receipt["run"]["run_attempt"] = value
                    self.replace_native_receipt(lane, receipt)
                    with self.refusal():
                        self.load_inputs(lane)

    def test_run_record_attempt_stays_strict_at_start_and_end(self):
        for value in (2, True, "1", None):
            with self.subTest(start=value):
                self.setUp()
                self.run["run_attempt"] = value
                with self.refusal():
                    self.load_inputs("linux")
        for value in (2, True, "1", None):
            with self.subTest(end=value):
                self.setUp()
                routes = self.routes()
                run_route = f"{self.prefix()}/runs/{RUN_ID}"
                changed = self.run | {"run_attempt": value}
                routes[run_route] = [encode(self.run), encode(changed)]
                with self.refusal():
                    self.load_inputs("linux", routes=routes)

    def test_release_run_must_be_dispatched_by_the_protected_actor(self):
        self.run["actor"]["id"] = 1
        with self.refusal():
            self.load_inputs("linux")

    def test_release_run_must_be_on_protected_main(self):
        self.run["head_branch"] = "release/other"
        with self.refusal():
            self.load_inputs("linux")

    def test_release_must_call_the_desktop_build_at_its_own_sha(self):
        for case in ("path", "sha", "ref"):
            with self.subTest(case=case):
                self.setUp()
                if case == "path":
                    path = f"{package_inputs.CALLED_WORKFLOW}@{'f' * 40}"
                    sha_value, ref = "f" * 40, "refs/heads/main"
                    self.assertNotEqual(
                        path, f"{package_inputs.CALLED_WORKFLOW}@{self.head_sha}")
                elif case == "sha":
                    path = f"{package_inputs.CALLED_WORKFLOW}@{self.head_sha}"
                    sha_value, ref = "f" * 40, "refs/heads/main"
                    self.assertNotEqual(sha_value, self.head_sha)
                else:
                    path = f"{package_inputs.CALLED_WORKFLOW}@{self.head_sha}"
                    sha_value, ref = self.head_sha, "refs/heads/other"
                    self.assertEqual(sha_value, self.head_sha)
                    self.assertNotEqual(ref, "refs/heads/main")
                self.run["referenced_workflows"] = [{
                    "path": path, "sha": sha_value, "ref": ref,
                }]
                with self.refusal():
                    self.load_inputs("linux")

    def test_no_referenced_workflow_is_refused(self):
        self.run["referenced_workflows"] = []
        with self.refusal():
            self.load_inputs("linux")

    def test_control_files_come_from_the_commit_not_the_working_tree(self):
        pollution = {
            package_inputs.CONTROL_POLICY: self.policy_override(
                "ENGINE_REV", "7" * 40),
            package_inputs.CONTROL_APPROVALS: encode({
                "schemaVersion": 1,
                "kind": "intcad-client-platform-eligibility-approvals",
                "approvals": [],
            }),
            package_inputs.CONTROL_CONTRACT: b'{"working tree":"pollution"}\n',
            package_inputs.CONTROL_QUALIFICATION: b'{"working tree":"pollution"}\n',
        }
        for relative, raw in pollution.items():
            (self.control / relative).write_bytes(raw)
        result = self.load_inputs("linux")
        self.assertEqual(result.shared.workflow_sha, self.head_sha)

    def test_policy_constant_must_be_a_literal_assignment(self):
        broken = self.good_policy.replace(
            f'SOURCE_TREE = "{self.source_tree}"'.encode(),
            b"SOURCE_TREE = compute_tree()\n",
        )
        self.rebuild(writes={package_inputs.CONTROL_POLICY: broken})
        with self.assertRaisesRegex(package_inputs.Refused, "not a literal"):
            self.load_inputs("linux")

    def test_policy_constant_must_be_assigned_once(self):
        broken = self.good_policy + f'SOURCE_TREE = "{self.source_tree}"\n'.encode()
        self.rebuild(writes={package_inputs.CONTROL_POLICY: broken})
        with self.assertRaisesRegex(package_inputs.Refused,
                                    "one literal assignment"):
            self.load_inputs("linux")

    def test_policy_must_declare_every_needed_constant(self):
        broken = b"\n".join(
            line for line in self.good_policy.splitlines()
            if not line.startswith(b"SOURCE_TREE = ")
        ) + b"\n"
        self.rebuild(writes={package_inputs.CONTROL_POLICY: broken})
        with self.assertRaisesRegex(package_inputs.Refused, "SOURCE_TREE"):
            self.load_inputs("linux")

    def test_control_policy_is_never_executed(self):
        marker = self.directory / "policy-ran"
        hostile = (
            '"""Fixture policy with import-time side effects."""\n'
            "import pathlib\n"
            "import module_that_does_not_exist\n"
            f'pathlib.Path({str(marker)!r}).write_text("ran")\n'
            'raise SystemExit("must not run")\n'
        ).encode() + self.good_policy
        self.rebuild(writes={package_inputs.CONTROL_POLICY: hostile})
        result = self.load_inputs("linux")
        self.assertEqual(result.shared.workflow_sha, self.head_sha)
        self.assertFalse(marker.exists())

    def test_control_file_missing_from_the_commit_is_refused(self):
        for relative in (package_inputs.CONTROL_APPROVALS,
                         package_inputs.CONTROL_CONTRACT,
                         package_inputs.CONTROL_QUALIFICATION,
                         package_inputs.CONTROL_POLICY):
            with self.subTest(relative=str(relative)):
                self.setUp()
                self.rebuild(removed=(relative,))
                with self.assertRaisesRegex(package_inputs.Refused,
                                            "unavailable"):
                    self.load_inputs("linux")

    def test_approvals_must_name_the_control_source(self):
        approval = self.approval() | {"source": {
            "ref": SOURCE_REF, "revision": "9" * 40,
            "tree": self.source_tree,
            "lockSha256": "sha256:" + self.lock_sha256,
        }}
        self.rebuild(writes={package_inputs.CONTROL_APPROVALS: encode({
            "schemaVersion": 1,
            "kind": "intcad-client-platform-eligibility-approvals",
            "approvals": [approval],
        })})
        with self.assertRaisesRegex(package_inputs.Refused, "no approved"):
            self.load_inputs("linux")

    def test_control_policy_must_equal_the_approval(self):
        for field, value, message in (
            ("SOURCE_TREE", "8" * 40, "Client sources"),
            ("ENGINE_REV", "7" * 40, "Engine revisions"),
            ("QUALIFICATION_SHA256", "6" * 64, "qualification record"),
        ):
            with self.subTest(field=field):
                self.setUp()
                self.rebuild(writes={
                    package_inputs.CONTROL_POLICY:
                        self.policy_override(field, value),
                })
                with self.assertRaisesRegex(package_inputs.Refused, message):
                    self.load_inputs("linux")

    def test_qualification_attempt_must_be_positive_and_equal_the_record(self):
        def policy_for(literal, record):
            lines = []
            for line in self.good_policy.decode().splitlines():
                if line.startswith("QUALIFICATION_ATTEMPT = "):
                    line = f"QUALIFICATION_ATTEMPT = {literal}"
                elif line.startswith("QUALIFICATION_SHA256 = "):
                    line = ('QUALIFICATION_SHA256 = '
                            f'"{hashlib.sha256(record).hexdigest()}"')
                lines.append(line)
            return ("\n".join(lines) + "\n").encode()

        second = b'{"fixture":"attempt two","runAttempt":2}\n'
        self.rebuild(writes={
            package_inputs.CONTROL_QUALIFICATION: second,
            package_inputs.CONTROL_POLICY: policy_for("2", second),
        })
        self.assertIsInstance(self.load_inputs("linux"), package_inputs.LinuxInputs)
        for literal, record, message in (
            ("2", b'{"runAttempt":1}\n', "qualification record attempt"),
            ("0", second, "positive integer"),
            ("-1", second, "QUALIFICATION_ATTEMPT"),
            ("True", second, "QUALIFICATION_ATTEMPT"),
            ('"2"', second, "QUALIFICATION_ATTEMPT"),
        ):
            with self.subTest(literal=literal):
                self.setUp()
                self.rebuild(writes={
                    package_inputs.CONTROL_QUALIFICATION: record,
                    package_inputs.CONTROL_POLICY: policy_for(literal, record),
                })
                with self.assertRaisesRegex(package_inputs.Refused, message):
                    self.load_inputs("linux")

    def test_contract_bytes_must_equal_the_approved_digest(self):
        self.rebuild(writes={
            package_inputs.CONTROL_CONTRACT: b'{"fixture":"another contract"}\n',
        })
        with self.assertRaisesRegex(package_inputs.Refused, "contract"):
            self.load_inputs("linux")

    def test_reader_refuses_routes_outside_the_fixed_release_endpoints(self):
        reader = package_inputs.GitHubReader("synthetic-token")
        for path in (
            "repos/intgral-ai/intcad-client/actions/runs/1/logs",
            "repos/intgral-ai/other/actions/runs/1",
            "repos/intgral-ai/intcad-client/actions/runs/1/attempts/2/jobs?per_page=100",
            "repos/intgral-ai/intcad-client/actions/runs/1/pending_deployments",
            "repos/intgral-ai/intcad-client/actions/runs/1/pending_deployments?x=1",
        ):
            with self.subTest(path=path), self.refusal():
                reader.fetch(path, 1024)
        self.assertIsNone(package_inputs._ROUTE.fullmatch(
            "repos/intgral-ai/intcad-client/actions/runs/1/pending_deployments"))
        for path in (
            "repos/intgral-ai/intcad-client/actions/runs/1",
            "repos/intgral-ai/intcad-client/actions/runs/1/attempts/1/jobs?per_page=100",
            "repos/intgral-ai/intcad-client/actions/runs/1/artifacts?per_page=100&page=1",
            "repos/intgral-ai/intcad-client/actions/artifacts/17",
            "repos/intgral-ai/intcad-client/actions/artifacts/17/zip",
        ):
            with self.subTest(allowed=path):
                self.assertIsNotNone(package_inputs._ROUTE.fullmatch(path))


class RehearsalLinuxPayloadTests(SameRunFixture):
    """A rehearsal binding accepts only its own rehearsal-lane inventory."""

    PURPOSE = "rehearsal"

    def replace_run(self, run):
        self.inventory_document["run"] = run
        self._refresh_linux()
        self.locators = self.make_locators()

    def test_rehearsal_linux_loads_only_the_rehearsal_lane_inventory(self):
        result = self.load_inputs("linux", work=self.work)
        self.assertEqual(result.shared.purpose, "rehearsal")
        self.assertEqual(result.facts["runId"], RUN_ID)
        other_lane = dict(self.inventory_document["run"], lane="msi")
        self.replace_run(other_lane)
        with self.assertRaisesRegex(package_inputs.Refused, "lane mismatch"):
            self.load_inputs("linux")
        release_run = linux_fixture.producer_run(
            run_id=RUN_ID, workflow_sha=self.head_sha)
        self.replace_run(release_run)
        with self.assertRaisesRegex(package_inputs.Refused, "purpose mismatch"):
            self.load_inputs("linux")


class LinuxPayloadMemberLimitTests(SameRunFixture):
    """The payload reader bounds uncompressed binaries by the 1 GiB pin bound."""

    def payload_paths(self, archive_bytes):
        archive_path = self.directory / "limit-linux-payload.zip"
        archive_path.write_bytes(archive_bytes)
        receipt = self.linux_receipt()
        receipt["archiveSha256"] = sha(archive_bytes)
        receipt_path = self.directory / "limit-linux-receipt.zip"
        receipt_path.write_bytes(archive({"receipt.json": encode(receipt)}))
        artifact = self.record(LINUX_ARTIFACT, LINUX_NAME, archive_bytes)
        return archive_path, receipt_path, artifact

    def test_binary_member_just_over_256_mib_is_accepted(self):
        size = 256 * 1024 * 1024 + 1
        content = b"\0" * size
        self.inventory_document["binaries"]["intcad"].update({
            "sha256": hashlib.sha256(content).hexdigest(), "bytes": size,
        })
        raw = encode(self.inventory_document)
        archive_bytes = archive({
            "intcad": content, "intcad-cli": self.binaries["intcad-cli"],
            "inventory.json": raw,
        })
        archive_path, receipt_path, artifact = self.payload_paths(archive_bytes)
        facts, pins, read_back = package_inputs._linux_payload_from_download(
            archive_path, receipt_path, artifact, binding=self.binding,
            admission=self.admission, run_id=RUN_ID,
            workflow_sha=self.head_sha,
        )
        self.assertEqual(facts["binaries"]["intcad"]["bytes"], size)
        self.assertEqual(pins.binaries[0].bytes
                         if pins.binaries[0].name == "intcad"
                         else pins.binaries[1].bytes, size)
        self.assertEqual(len(read_back), len(archive_bytes))

    def test_binary_member_over_the_per_binary_bound_is_refused(self):
        raw = encode(self.inventory_document)
        archive_bytes = archive({
            "intcad": self.binaries["intcad"],
            "intcad-cli": self.binaries["intcad-cli"],
            "inventory.json": raw,
        })
        oversized = bytearray(archive_bytes)
        patched = False
        start = 0
        while True:
            at = bytes(oversized).find(b"PK\x01\x02", start)
            if at < 0:
                break
            name_length = int.from_bytes(oversized[at + 28:at + 30], "little")
            name = bytes(oversized[at + 46:at + 46 + name_length])
            if name == b"intcad":
                struct.pack_into("<I", oversized, at + 24,
                                 payload.MAX_ARCHIVE_BYTES + 1)
                patched = True
                break
            start = at + 4
        self.assertTrue(patched)
        archive_path, receipt_path, artifact = self.payload_paths(bytes(oversized))
        with self.assertRaisesRegex(
                package_inputs.Refused, "artifact member exceeds its size limit"):
            package_inputs._linux_payload_from_download(
                archive_path, receipt_path, artifact, binding=self.binding,
                admission=self.admission, run_id=RUN_ID,
                workflow_sha=self.head_sha,
            )

    def test_payload_archive_transport_bound_remains_256_mib(self):
        transport = package_inputs.transport
        self.assertEqual(intake.MAX_PAYLOAD_ARCHIVE_BYTES,
                         transport.MAX_PAYLOAD_BYTES)
        self.assertEqual(intake.MAX_PAYLOAD_ARCHIVE_BYTES, 256 * 1024 * 1024)
        self.assertEqual(payload.MAX_ARCHIVE_BYTES, 1024 * 1024 * 1024)
        sparse = self.directory / "oversized-payload.zip"
        with sparse.open("wb") as stream:
            stream.truncate(intake.MAX_PAYLOAD_ARCHIVE_BYTES + 1)
        with self.assertRaisesRegex(package_inputs.Refused, "exceeds its size limit"):
            intake._read_regular(
                sparse, intake.MAX_PAYLOAD_ARCHIVE_BYTES,
                "Linux build payload archive")


class NativeReceiptProducerTests(unittest.TestCase):
    def test_producer_native_receipt_is_accepted_for_both_purposes_and_lanes(self):
        import desktop_build_native as native_producer

        workflow_sha = "a" * 40
        for purpose, lane in (
            ("release", "msi"), ("release", "dmg"),
            ("rehearsal", "msi"), ("rehearsal", "dmg"),
        ):
            with self.subTest(purpose=purpose, lane=lane):
                target = {"msi": "x86_64-pc-windows-msvc",
                          "dmg": "aarch64-apple-darwin"}[lane]
                binding = {
                    "repositoryId": REPOSITORY_ID,
                    "runId": RUN_ID, "runAttempt": 1,
                    "workflowSha": workflow_sha,
                    "version": "0.1.4", "sourceRef": linux_fixture.policy.SOURCE_REF,
                    "sourceRevision": linux_fixture.policy.SOURCE_COMMIT,
                    "sourceTree": linux_fixture.policy.SOURCE_TREE,
                    "lockSha256": "sha256:" + linux_fixture.policy.LOCK_SHA256,
                }
                if purpose == "rehearsal":
                    binding["purpose"] = "rehearsal"
                label = {"msi": "windows-2025", "dmg": "macos-15"}[lane]
                runner = {
                    "label": label,
                    "os": {"msi": "Windows", "dmg": "macOS"}[lane],
                    "arch": {"msi": "X64", "dmg": "ARM64"}[lane],
                    "environment": "github-hosted",
                    "image_os": {"msi": "win25-vs2026", "dmg": "macos15"}[lane],
                    "image_version": "20261201.1.0",
                }
                names = {"msi": ("intcad.exe", "intcad-cli.exe"),
                         "dmg": ("intcad", "intcad-cli")}[lane]
                pins = {
                    name: {"sha256": "sha256:" + hashlib.sha256(
                        f"{purpose}-{lane}-{name}".encode()).hexdigest(),
                        "bytes": 1024 + index}
                    for index, name in enumerate(names)
                }
                receipt = native_producer.receipt(
                    facts=linux_fixture.producer_run(
                        purpose=purpose, lane=lane,
                        run_id=RUN_ID, workflow_sha=workflow_sha),
                    runner=runner, target=target, durations={},
                    release=linux_fixture.release_environment(
                        source=linux_fixture.policy.SOURCE_COMMIT),
                    cache="none", package_pins=pins,
                )
                package_inputs._validate_native_receipt(
                    receipt, lane, binding, run_id=RUN_ID,
                    workflow_sha=workflow_sha,
                )
                validated = package_inputs._validate_native_pins(
                    receipt["package_binary_pins"], lane,
                    "native packaging receipt",
                )
                self.assertEqual(validated, pins)


class LinuxPayloadProducerRecordTests(unittest.TestCase):
    def test_real_build_inventory_producer_is_accepted_for_every_purpose_and_lane(self):
        import desktop_build_run as build

        source = linux_fixture.policy.SOURCE_COMMIT
        tree = linux_fixture.policy.SOURCE_TREE
        lock_sha = linux_fixture.policy.LOCK_SHA256
        binaries = linux_fixture.BINARIES
        binary_rows = {
            name: {
                "sha256": hashlib.sha256(content).hexdigest(),
                "bytes": len(content),
                "version": f"{name} {linux_fixture.payload.PRODUCT_VERSION}",
                "interpreter": linux_fixture.payload.INTERPRETER,
                "loader": ["linux-vdso.so.1", "/lib/x86_64-linux-gnu/libc.so.6"],
            }
            for name, content in binaries.items()
        }
        tests = linux_fixture.base_inventory()["tests"]
        runner = {
            "label": "ubuntu-22.04", "environment": "github-hosted",
            "arch": "x86_64", "image_os": "ubuntu22",
            "image_version": "20261213.390.1", "glibc": "glibc 2.35",
        }
        toolchain = {
            "rustc": "rustc 1.99.1 (fixture)",
            "cargo": "cargo 1.99.1 (fixture)",
            "target": linux_fixture.payload.TARGET,
        }
        qualification = {
            "commit": linux_fixture.policy.ENGINE_REV,
            "repository": linux_fixture.policy.PLATFORM,
            "run_id": linux_fixture.policy.QUALIFICATION_RUN,
            "run_attempt": linux_fixture.policy.QUALIFICATION_ATTEMPT,
            "artifact_id": linux_fixture.policy.QUALIFICATION_ARTIFACT,
            "record_sha256": linux_fixture.policy.QUALIFICATION_SHA256,
        }
        for purpose, lane in (
            ("release", None), ("rehearsal", "linux"),
            ("rehearsal", "msi"), ("rehearsal", "dmg"),
        ):
            with self.subTest(purpose=purpose, lane=lane):
                release = linux_fixture.release_environment(source=source)
                inventory = build.build_inventory(
                    run=linux_fixture.producer_run(
                        purpose=purpose, lane=lane,
                        run_id=linux_fixture.RUN,
                        workflow_sha=linux_fixture.CONTROL),
                    runner=runner, toolchain=toolchain,
                    native_dependencies={"libc6": "2.35-0ubuntu3"},
                    qualification=qualification,
                    build_result=(
                        linux_fixture.policy.ENGINE_SOURCE,
                        "f" * 64, binary_rows, tests,
                    ),
                    release=release, cache="none",
                )
                raw = linux_fixture.encode(inventory)
                archive_bytes = archive({
                    name: raw if name == "inventory.json" else binaries[name]
                    for name in linux_fixture.payload.MEMBERS
                })
                pins = linux_fixture.payload.LinuxBuildPayloadPins(
                    artifact_id=linux_fixture.ARTIFACT,
                    run_id=linux_fixture.RUN, run_attempt=1,
                    workflow_sha=linux_fixture.CONTROL,
                    engine_revision=linux_fixture.ENGINE,
                    source_revision=source, source_tree=tree,
                    lock_sha256="sha256:" + lock_sha,
                    archive_sha256=linux_fixture.digest(archive_bytes),
                    inventory_sha256=linux_fixture.digest(raw),
                    inventory_bytes=len(raw),
                    binaries=tuple(
                        linux_fixture.payload.LinuxBinaryPin(
                            name=name,
                            sha256=linux_fixture.digest(binaries[name]),
                            bytes=len(binaries[name]),
                        )
                        for name in linux_fixture.payload.BINARIES
                    ),
                )
                artifact = {
                    "id": linux_fixture.ARTIFACT,
                    "name": linux_fixture.payload.ARTIFACT_NAME,
                    "expired": False, "size_in_bytes": len(archive_bytes),
                    "digest": linux_fixture.digest(archive_bytes),
                    "workflow_run": {
                        "id": linux_fixture.RUN,
                        "repository_id": linux_fixture.payload.REPOSITORY_ID,
                        "head_repository_id": linux_fixture.payload.REPOSITORY_ID,
                        "head_branch": "main",
                        "head_sha": linux_fixture.CONTROL,
                    },
                }
                producer = {
                    "schemaVersion": 1,
                    "kind": linux_fixture.payload.PRODUCER_KIND,
                    "repositoryId": linux_fixture.payload.REPOSITORY_ID,
                    "runId": linux_fixture.RUN, "runAttempt": 1,
                    "workflowSha": linux_fixture.CONTROL,
                    "artifactId": linux_fixture.ARTIFACT,
                    "archiveSha256": linux_fixture.digest(archive_bytes),
                }
                facts = linux_fixture.payload.verify_linux_build_payload(
                    artifact=artifact, producer=producer,
                    raw_archive=archive_bytes, inventory_raw=raw, pins=pins,
                    expected_purpose=purpose, expected_lane=lane,
                )
                self.assertEqual(facts["sourceRevision"], source)


class BindingAdmissionProducerTests(ReleaseFixture):
    def test_producer_binding_and_admission_are_accepted_for_both_purposes(self):
        for purpose in ("release", "rehearsal"):
            lanes = ("linux",) if purpose == "release" else ("linux", "msi", "dmg")
            for lane in lanes:
                with self.subTest(purpose=purpose, lane=lane):
                    binding = release_admission.build_release_binding(
                        self.approved, repository_id=REPOSITORY_ID,
                        run_id=RUN_ID, run_attempt=1,
                        workflow_sha=self.head_sha, purpose=purpose,
                    )
                    raw_binding = encode(binding)
                    admission = release_admission.admission_record(
                        self.approved, binding, raw_binding,
                        run_id=RUN_ID, run_attempt=1,
                        workflow_sha=self.head_sha,
                    )
                    raw_admission = encode(admission)
                    package_inputs.producer._validate_binding(binding)
                    context = {
                        "run_id": RUN_ID, "attempt": 1,
                        "workflow_sha": self.head_sha, "purpose": purpose,
                    }
                    expected = {
                        "run_id": RUN_ID, "attempt": 1,
                        "workflow_sha": self.head_sha,
                        "qualification_sha256":
                            binding["qualificationSha256"],
                        "engine_revision": ENGINE_REVISION,
                        "source_revision": self.source_revision,
                        "source_tree": self.source_tree,
                        "lock_sha256": binding["lockSha256"],
                        "binding_sha256": sha(raw_binding),
                    }
                    intake._validate_admission(
                        raw_binding, raw_admission,
                        binding_sha256=sha(raw_binding),
                        context=context, expected=expected,
                    )
                    path = self.directory / f"binding-{purpose}-{lane}.zip"
                    path.write_bytes(archive({
                        "binding.json": raw_binding,
                        "admission.json": raw_admission,
                    }))
                    verified_binding, binding_sha, verified_admission = (
                        package_inputs._release_documents(
                            path, context,
                            {"approved": self.approved, "binding": binding},
                        ))
                    self.assertEqual(verified_binding, binding)
                    self.assertEqual(binding_sha, sha(raw_binding))
                    self.assertEqual(verified_admission, admission)


class WorkflowOutputContractTests(unittest.TestCase):
    """The intake's exact locator names and workflow outputs agree."""

    WORKFLOW = (
        Path(__file__).resolve().parents[1] / "workflows" / "desktop-build.yml")

    @classmethod
    def setUpClass(cls):
        cls.text = cls.WORKFLOW.read_text(encoding="utf-8")
        cls.top, jobs = cls.text.split("\njobs:\n", 1)
        parts = re.split(r"^  ([a-z][a-z0-9_]*):\n", jobs, flags=re.M)
        cls.jobs = dict(zip(parts[1::2], parts[2::2]))

    @classmethod
    def outputs(cls, job):
        lines = cls.jobs[job].splitlines()
        start = lines.index("    outputs:") + 1
        result = {}
        for line in lines[start:]:
            if re.fullmatch(r"    [A-Za-z_][A-Za-z0-9_]*:.*", line):
                break
            match = re.fullmatch(r"      ([a-z][a-z0-9_]*): (.*)", line)
            if match:
                result[match.group(1)] = match.group(2).strip()
        return result

    def test_locator_names_equal_the_registered_workflow_outputs(self):
        admission_outputs = self.outputs("release_admission")
        self.assertEqual(
            set(admission_outputs) - set(package_inputs.ADMISSION_OUTPUT_NAMES),
            {"purpose", "artifact_prefix", "retention_90", "retention_7"})
        self.assertLessEqual(set(package_inputs.ADMISSION_OUTPUT_NAMES),
                             set(admission_outputs))
        self.assertEqual(set(package_inputs.LINUX_OUTPUT_NAMES),
                         set(self.outputs("linux_build_payload")))
        self.assertEqual(set(package_inputs.BUILD_OUTPUT_NAMES),
                         set(self.outputs("build")))
        for job in ("windows", "macos"):
            with self.subTest(job=job):
                self.assertEqual(set(package_inputs.NATIVE_OUTPUT_NAMES),
                                 set(self.outputs(job)))

    def test_receipt_locators_are_single_prefixed_and_shared_by_both_natives(self):
        build = self.outputs("build")
        self.assertEqual(build["receipt_artifact_id"],
                         "${{ steps.receipt_upload.outputs.artifact-id }}")
        self.assertEqual(
            build["receipt_artifact_digest"],
            "${{ format('sha256:{0}', steps.receipt_upload.outputs.artifact-digest) }}",
        )
        for job in ("windows", "macos"):
            with self.subTest(job=job):
                outputs = self.outputs(job)
                self.assertEqual(outputs["receipt_artifact_id"],
                                 "${{ steps.native_receipt.outputs.artifact-id }}")
                self.assertEqual(
                    outputs["receipt_artifact_digest"],
                    "${{ format('sha256:{0}', steps.native_receipt.outputs.artifact-digest) }}",
                )
                # Existing Linux evidence and native payload pins stay.
                self.assertEqual(outputs["package_payload_id"],
                                 "${{ steps.native_payload.outputs.artifact-id }}")
                self.assertEqual(
                    outputs["package_payload_sha256"],
                    "${{ format('sha256:{0}', steps.native_payload.outputs.artifact-digest) }}",
                )
                self.assertIn("package_binary_pins", outputs)
                self.assertIn("cache_handoff", outputs)
        self.assertIn("      - &native-receipt\n", self.jobs["windows"])
        self.assertIn("      - *native-receipt\n", self.jobs["macos"])
        self.assertEqual(self.text.count("id: native_receipt"), 1)
        anchored = self.jobs["windows"].split(
            "      - &native-receipt\n", 1)[1].split("\n      - ", 1)[0]
        self.assertIn("        id: native_receipt\n", anchored)
        self.assertNotIn("sha256:sha256:", self.text)
        self.assertNotIn("receipt_artifact_digest", self.top)


class RetiredWaitingRunApiTests(unittest.TestCase):
    """The waiting-run intake and its approval gate are gone."""

    def test_waiting_run_and_approval_gate_api_is_removed(self):
        for name in ("ReleaseInputs", "load_release", "GATE_ENVIRONMENT",
                     "PENDING_ROUTE"):
            with self.subTest(name=name):
                self.assertFalse(hasattr(package_inputs, name))
        with self.assertRaisesRegex(package_inputs.Refused, "invalid release inputs"):
            package_inputs.export_candidate(self.source
                                            if hasattr(self, "source") else Path("/tmp"),
                                            object(), Path("/tmp/out"))


if __name__ == "__main__":
    unittest.main()
