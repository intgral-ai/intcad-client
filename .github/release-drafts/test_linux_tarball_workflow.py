"""Offline contract for the registered, default-closed Linux tarball consumer.

The fixtures are synthetic bytes in private temporary directories. No test
opens a network connection, reads a real credential, uploads a package, creates
a GitHub environment, or authorizes a release.
"""

from copy import deepcopy
from contextlib import redirect_stderr, redirect_stdout
import hashlib
import io
import json
import os
from pathlib import Path
import re
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile, ZipInfo

import linux_build_payload as payload
import linux_build_payload_github as transport
import linux_tarball_workflow as consumer
import make_linux_tarball as producer
import real_tools
import test_make_linux_tarball as tarball_fixture
import verify_release_bytes


WORKFLOW = Path(__file__).resolve().parents[1] / "workflows" / "desktop-build.yml"
DRAFT = Path(__file__).resolve().parent / "desktop-release.yml"
POLICY = Path(__file__).resolve().parent / "linux_tarball_policy.json"
FANOUT = Path(__file__).resolve().parent.parent / "scripts" / "verify_linux_fanout.py"

REPOSITORY_ID = payload.REPOSITORY_ID
RUN_ID = 47414539506
WORKFLOW_SHA = "a" * 40
SOURCE_REVISION = "b" * 40
SOURCE_TREE = "c" * 40
ENGINE_REVISION = payload.ENGINE_REVISION
TARBALL_FORMAT = "tar.gz"
TARGET = payload.TARGET
TOKEN = "synthetic-tarball-read-token"

ADMISSION_ARTIFACT = 6101
APPROVAL_ARTIFACT = 6201
AUXILIARY_ARTIFACT = 6301
PAYLOAD_ARTIFACT = 6401
UPLOAD_ARTIFACT = 6501
APPROVAL_NAME = "intcad-client-linux-tarball-approval"
AUXILIARY_NAME = "intcad-client-linux-tarball-auxiliary"
ADMISSION_NAME = "intcad-release-admission"


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def bare_sha(data):
    return hashlib.sha256(data).hexdigest()


def encode(document):
    return json.dumps(document, sort_keys=True, separators=(",", ":")).encode()


def zip_bytes(members):
    stream = io.BytesIO()
    with ZipFile(stream, "w", compression=ZIP_DEFLATED) as archive:
        for name, content in members.items():
            archive.writestr(name, content)
    return stream.getvalue()


def load_jobs():
    text = WORKFLOW.read_text(encoding="utf-8")
    marker = "\njobs:\n"
    if marker not in text:
        raise AssertionError("jobs mapping is missing")
    body = text.split(marker, 1)[1]
    jobs, current = {}, None
    for line in body.splitlines():
        match = re.fullmatch(r"  ([a-z][a-z0-9_]*):", line)
        if match:
            current = match.group(1)
            jobs[current] = []
        elif current is not None:
            if line and not line.startswith(" "):
                break
            jobs[current].append(line)
    return {name: "\n".join(lines).rstrip() for name, lines in jobs.items()}


JOBS = load_jobs()


def needs(job):
    match = re.search(r"^    needs: (.+)$", JOBS[job], flags=re.M)
    if match is None:
        return []
    value = match.group(1)
    if value.startswith("[") and value.endswith("]"):
        return [item.strip() for item in value[1:-1].split(",")]
    return [value]


def step_block(job, name):
    start = JOBS[job].index(f"      - name: {name}\n")
    end = JOBS[job].find("\n      - ", start + 10)
    return JOBS[job][start:] if end == -1 else JOBS[job][start:end]


class ConsumerFixture(unittest.TestCase):
    """Synthetic same-run payload, admission, approval, auxiliary and upload."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.root = self.directory / "runner"
        self.root.mkdir()
        self.policy = self.directory / "linux_tarball_policy.json"
        self.output = self.directory / "output.txt"
        self.authorization_output = self.directory / "authorize-output.txt"

        self.binding = {
            "repositoryId": REPOSITORY_ID, "workflowSha": WORKFLOW_SHA,
            "runId": RUN_ID, "runAttempt": 1, "version": "0.1.4",
            "sourceRef": "refs/heads/fixture", "sourceRevision": SOURCE_REVISION,
            "sourceTree": SOURCE_TREE, "lockSha256": sha(b"synthetic lock"),
            "qualificationSha256": sha(b"synthetic qualification"),
            "contractSha256": sha(b"synthetic contract"),
        }
        self.binding_raw = encode(self.binding)

        self.binaries = {
            "intcad": b"\x7fELF" + b"synthetic tarball consumer intcad\n",
            "intcad-cli": b"\x7fELF" + b"synthetic tarball consumer cli\n",
        }
        self.inventory_raw = b'{"fixture":"synthetic inventory only"}\n'
        self.archive = zip_bytes({
            "intcad": self.binaries["intcad"],
            "intcad-cli": self.binaries["intcad-cli"],
            "inventory.json": self.inventory_raw,
        })
        self.facts = {
            "schemaVersion": 1, "kind": payload.PAYLOAD_KIND,
            "repositoryId": REPOSITORY_ID, "runId": RUN_ID, "runAttempt": 1,
            "workflowSha": WORKFLOW_SHA, "engineRevision": ENGINE_REVISION,
            "artifactId": PAYLOAD_ARTIFACT, "artifactName": payload.ARTIFACT_NAME,
            "archiveSha256": sha(self.archive), "archiveBytes": len(self.archive),
            "inventorySha256": sha(self.inventory_raw),
            "inventoryBytes": len(self.inventory_raw),
            "sourceRevision": SOURCE_REVISION, "sourceTree": SOURCE_TREE,
            "lockSha256": self.binding["lockSha256"], "target": TARGET,
            "binaries": {
                name: {"sha256": sha(content), "bytes": len(content)}
                for name, content in self.binaries.items()
            },
        }

        self.auxiliary = {
            name: tarball_fixture.fixture_bytes(name)
            for name in tarball_fixture.AUX_FILES
        }
        files = {
            f"bin/{name}": {
                "size": len(content), "mode": "0755", "sha256": sha(content),
            }
            for name, content in self.binaries.items()
        }
        for name, content in self.auxiliary.items():
            files[name] = {
                "size": len(content), "mode": tarball_fixture.AUX_FILES[name],
                "sha256": sha(content),
            }
        self.approval = {
            "schemaVersion": 1, "kind": "intcad-client-linux-tarball-approval",
            "scope": "private-linux-tarball", "format": TARBALL_FORMAT,
            "target": TARGET, "binding": deepcopy(self.binding),
            "evidence": {
                name: sha(f"synthetic disposition: {name}".encode())
                for name in ("releasePlatform", "clientValidation",
                             "noticeDisposition", "agentDisposition", "toolchain")
            },
            "tools": dict(producer.JAMMY_TOOLS), "files": files,
        }
        self.approval_raw = encode(self.approval)
        self.approval_zip = zip_bytes({"approval.json": self.approval_raw})
        self.auxiliary_zip = zip_bytes(self.auxiliary)

        self.admission = {
            "schemaVersion": 1, "kind": "intcad-client-release-admission",
            "repositoryId": REPOSITORY_ID, "runId": RUN_ID, "runAttempt": 1,
            "workflowSha": WORKFLOW_SHA,
            "bindingSha256": sha(self.binding_raw),
            "qualificationSha256": self.binding["qualificationSha256"],
            "engineRevision": ENGINE_REVISION,
            "source": {
                "ref": self.binding["sourceRef"],
                "revision": SOURCE_REVISION, "tree": SOURCE_TREE,
                "lockSha256": self.binding["lockSha256"],
            },
            "platform": {
                "workflowId": 1, "runId": 2, "gateJobId": 3,
                "artifactId": 4, "archiveSha256": sha(b"synthetic platform archive"),
            },
        }
        self.admission_zip = zip_bytes({
            "binding.json": self.binding_raw,
            "admission.json": encode(self.admission),
        })
        self.artifacts = {
            ADMISSION_ARTIFACT: self.record(
                ADMISSION_ARTIFACT, ADMISSION_NAME, self.admission_zip,
                run_id=RUN_ID, head_sha=WORKFLOW_SHA,
            ),
            APPROVAL_ARTIFACT: self.record(
                APPROVAL_ARTIFACT, APPROVAL_NAME, self.approval_zip,
                run_id=5001, head_sha="9" * 40,
            ),
            AUXILIARY_ARTIFACT: self.record(
                AUXILIARY_ARTIFACT, AUXILIARY_NAME, self.auxiliary_zip,
                run_id=5002, head_sha="8" * 40,
            ),
            PAYLOAD_ARTIFACT: self.record(
                PAYLOAD_ARTIFACT, payload.ARTIFACT_NAME, self.archive,
                run_id=RUN_ID, head_sha=WORKFLOW_SHA,
            ),
        }
        self.write_policy(enabled=True)
        self.pin = self.pin_document()
        self.install_reader()

    def record(self, artifact_id, name, archive, *, run_id, head_sha):
        return {
            "id": artifact_id, "name": name, "expired": False,
            "size_in_bytes": len(archive), "digest": sha(archive),
            "workflow_run": {
                "id": run_id, "repository_id": REPOSITORY_ID,
                "head_repository_id": REPOSITORY_ID,
                "head_branch": "main", "head_sha": head_sha,
            },
        }

    def write_policy(self, *, enabled, **changes):
        document = {
            "schemaVersion": 1,
            "kind": consumer.POLICY_KIND,
            "enabled": enabled,
            "environment": consumer.POLICY_ENVIRONMENT,
        }
        document.update(changes)
        self.policy.write_bytes(encode(document))

    def pin_document(self, **changes):
        document = {
            "schemaVersion": 1,
            "kind": consumer.RUNTIME_PIN_KIND,
            "environment": consumer.POLICY_ENVIRONMENT,
            "repositoryId": REPOSITORY_ID,
            "runId": RUN_ID,
            "runAttempt": 1,
            "workflowSha": WORKFLOW_SHA,
            "bindingSha256": sha(self.binding_raw),
            "approval": {
                "artifactId": APPROVAL_ARTIFACT,
                "archiveSha256": sha(self.approval_zip),
                "sha256": sha(self.approval_raw),
            },
            "auxiliary": {
                "artifactId": AUXILIARY_ARTIFACT,
                "archiveSha256": sha(self.auxiliary_zip),
            },
        }
        document.update(changes)
        return document

    def install_reader(self, extra=None):
        self.reader_log = self.directory / "reader.log"
        self.reader = self.directory / "fixture-gh"
        responses = {}
        for artifact_id, record in self.artifacts.items():
            responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{artifact_id}"] = encode(record)
        responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{ADMISSION_ARTIFACT}/zip"] = self.admission_zip
        responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{APPROVAL_ARTIFACT}/zip"] = self.approval_zip
        responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{AUXILIARY_ARTIFACT}/zip"] = self.auxiliary_zip
        responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{PAYLOAD_ARTIFACT}/zip"] = self.archive
        if extra:
            responses.update(extra)
        self.responses = responses
        self.install_responses(responses)

    def install_responses(self, responses):
        mapping = {}
        for index, (route, data) in enumerate(responses.items()):
            path = self.directory / f"response-{index}"
            path.write_bytes(data)
            mapping[route] = str(path)
        log = str(self.reader_log)
        program = (
            f"#!{sys.executable}\n"
            "import pathlib, sys\n"
            f"responses = {mapping!r}\n"
            f"log = {log!r}\n"
            "route = sys.argv[-1]\n"
            "with open(log, 'a', encoding='utf-8') as stream:\n"
            "    stream.write(route + '\\n')\n"
            "if route not in responses:\n"
            "    raise SystemExit(3)\n"
            "sys.stdout.buffer.write(pathlib.Path(responses[route]).read_bytes())\n"
        )
        self.reader.write_text(program, encoding="utf-8")
        self.reader.chmod(0o700)

    def requests(self):
        if not self.reader_log.exists():
            return []
        return self.reader_log.read_text(encoding="utf-8").splitlines()

    def environment(self, *, output=None, guard=None, pin=None, **changes):
        environment = {
            "INTCAD_LINUX_TAR_POLICY": str(self.policy),
            "INTCAD_LINUX_TAR_RUNTIME_PIN": json.dumps(
                self.pin if pin is None else pin, sort_keys=True,
            ),
            "RELEASE_APPROVED": "true",
            "RELEASE_BINDING_SHA256": self.admission["bindingSha256"],
            "RELEASE_QUALIFICATION_SHA256": self.admission["qualificationSha256"],
            "RELEASE_ENGINE_REVISION": ENGINE_REVISION,
            "RELEASE_SOURCE_REVISION": SOURCE_REVISION,
            "RELEASE_SOURCE_TREE": SOURCE_TREE,
            "RELEASE_LOCK_SHA256": self.binding["lockSha256"],
            "RELEASE_RUN_ID": str(RUN_ID),
            "RELEASE_RUN_ATTEMPT": "1",
            "RELEASE_WORKFLOW_SHA": WORKFLOW_SHA,
            "LINUX_PAYLOAD_VERIFIED": "true",
            "LINUX_PAYLOAD_ARTIFACT_ID": str(PAYLOAD_ARTIFACT),
            "LINUX_PAYLOAD_ARCHIVE_SHA256": self.facts["archiveSha256"],
            "LINUX_PAYLOAD_ARCHIVE_BYTES": str(self.facts["archiveBytes"]),
            "LINUX_PAYLOAD_INVENTORY_SHA256": self.facts["inventorySha256"],
            "LINUX_PAYLOAD_INVENTORY_BYTES": str(self.facts["inventoryBytes"]),
            "LINUX_PAYLOAD_INTCAD_SHA256": self.facts["binaries"]["intcad"]["sha256"],
            "LINUX_PAYLOAD_INTCAD_BYTES": str(self.facts["binaries"]["intcad"]["bytes"]),
            "LINUX_PAYLOAD_INTCAD_CLI_SHA256": self.facts["binaries"]["intcad-cli"]["sha256"],
            "LINUX_PAYLOAD_INTCAD_CLI_BYTES": str(self.facts["binaries"]["intcad-cli"]["bytes"]),
            "LINUX_PAYLOAD_ENGINE_REVISION": ENGINE_REVISION,
            "LINUX_PAYLOAD_SOURCE_REVISION": SOURCE_REVISION,
            "LINUX_PAYLOAD_SOURCE_TREE": SOURCE_TREE,
            "LINUX_PAYLOAD_LOCK_SHA256": self.binding["lockSha256"],
            "LINUX_PAYLOAD_RUN_ID": str(RUN_ID),
            "LINUX_PAYLOAD_RUN_ATTEMPT": "1",
            "LINUX_PAYLOAD_WORKFLOW_SHA": WORKFLOW_SHA,
            "LINUX_PAYLOAD_BINDING_SHA256": self.admission["bindingSha256"],
            "LINUX_PAYLOAD_QUALIFICATION_SHA256": self.admission["qualificationSha256"],
            "ADMISSION_ARTIFACT_ID": str(ADMISSION_ARTIFACT),
            "ADMISSION_ARCHIVE_SHA256": sha(self.admission_zip),
            "INTCAD_LINUX_TAR_GH_PATH": str(self.reader),
            "INTCAD_LINUX_TAR_GH_TOKEN": TOKEN,
            "INTCAD_LINUX_TAR_OUTPUT": str(output or self.output),
            "INTCAD_LINUX_TAR_GUARD": "" if guard is None else str(guard),
            "RUNNER_TEMP": str(self.root),
            "GITHUB_RUN_ID": str(RUN_ID),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": WORKFLOW_SHA,
            "GITHUB_REPOSITORY": payload.REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(REPOSITORY_ID),
        }
        environment.update(changes)
        return environment

    def policy_environment(self, **changes):
        environment = {
            "INTCAD_LINUX_TAR_POLICY": str(self.policy),
            "INTCAD_LINUX_TAR_OUTPUT": str(self.output),
        }
        environment.update(changes)
        return environment

    def authorize(self, environment=None):
        if environment is None:
            environment = self.environment()
            environment["INTCAD_LINUX_TAR_OUTPUT"] = str(self.authorization_output)
        with patch.dict(os.environ, environment, clear=True):
            status = consumer.main(["authorize"])
        values = {}
        output = Path(environment["INTCAD_LINUX_TAR_OUTPUT"])
        if output.exists():
            for line in output.read_text(encoding="utf-8").splitlines():
                key, _, value = line.partition("=")
                values[key] = value
        return status, values

    def authorized_environment(self, pin=None, **changes):
        import shutil

        work = self.root / consumer.WORK_NAME
        if work.exists():
            shutil.rmtree(work)
        self.authorization_output.unlink(missing_ok=True)
        environment = self.environment(pin=pin)
        environment["INTCAD_LINUX_TAR_OUTPUT"] = str(self.authorization_output)
        status, values = self.authorize(environment)
        self.assertEqual(status, 0)
        self.assertEqual(values.get("authorized"), "true")
        self.output.unlink(missing_ok=True)
        return self.environment(guard=values["guard"], **changes)

    def acquire(self, environment=None):
        environment = self.authorized_environment() if environment is None else environment
        with patch.dict(os.environ, environment, clear=True):
            status = consumer.main(["acquire"])
        values = {}
        if self.output.exists():
            for line in self.output.read_text(encoding="utf-8").splitlines():
                key, _, value = line.partition("=")
                values[key] = value
        return status, values

    def successful_acquisition(self):
        environment = self.authorized_environment()
        status, values = self.acquire(environment)
        self.assertEqual(status, 0)
        self.assertIn("manifest", values)
        values["guard"] = environment["INTCAD_LINUX_TAR_GUARD"]
        return environment, values

    def stage_environment(self, acquisition, **changes):
        environment = self.environment() | {
            "INTCAD_LINUX_TAR_GUARD": acquisition["guard"],
            "INTCAD_LINUX_TAR_ACQUISITION": acquisition["manifest"],
            "INTCAD_LINUX_TAR_OUTPUT": str(self.directory / "stage.txt"),
        }
        environment.update(changes)
        return environment

    def stage(self, environment):
        with patch.dict(os.environ, environment, clear=True):
            status = consumer.main(["stage"])
        values = {}
        output = Path(environment["INTCAD_LINUX_TAR_OUTPUT"])
        if output.exists():
            for line in output.read_text(encoding="utf-8").splitlines():
                key, _, value = line.partition("=")
                values[key] = value
        return status, values

    def install_upload(self, record, archive, *, route_id=UPLOAD_ARTIFACT):
        extra = {
            f"repos/{payload.REPOSITORY}/actions/artifacts/{route_id}": encode(record),
            f"repos/{payload.REPOSITORY}/actions/artifacts/{route_id}/zip": archive,
        }
        self.install_reader(extra=extra)
        self.artifacts[route_id] = record

    def make_upload(self, stage_values, **changes):
        tar = Path(stage_values["tarball"]).read_bytes()
        handoff = Path(stage_values["handoff"]).read_bytes()
        archive = zip_bytes({
            stage_values["tarball_name"]: tar,
            "tar-handoff.json": handoff,
        })
        record = self.record(
            UPLOAD_ARTIFACT, consumer.TARBALL_ARTIFACT_NAME, archive,
            run_id=RUN_ID, head_sha=WORKFLOW_SHA,
        )
        record.update(changes)
        return record, archive

    def readback_environment(self, stage_values, record, upload_id=UPLOAD_ARTIFACT):
        self.artifacts[upload_id] = record
        readback = self.root / consumer.WORK_NAME / consumer.READBACK_NAME
        if readback.exists():
            import shutil

            shutil.rmtree(readback)
        return {
            "INTCAD_LINUX_TAR_POLICY": str(self.policy),
            "INTCAD_LINUX_TAR_BINDING": stage_values["binding"],
            "RELEASE_BINDING_SHA256": self.admission["bindingSha256"],
            "INTCAD_LINUX_TAR_TARBALL_NAME": stage_values["tarball_name"],
            "INTCAD_LINUX_TAR_TARBALL_SHA256": stage_values["tarball_sha256"],
            "INTCAD_LINUX_TAR_TARBALL_BYTES": stage_values["tarball_bytes"],
            "INTCAD_LINUX_TAR_HANDOFF_SHA256": stage_values["handoff_sha256"],
            "INTCAD_LINUX_TAR_HANDOFF_BYTES": stage_values["handoff_bytes"],
            "INTCAD_LINUX_TAR_UPLOAD_ARTIFACT_ID": str(upload_id),
            "INTCAD_LINUX_TAR_UPLOAD_ARTIFACT_DIGEST": record["digest"][7:],
            "INTCAD_LINUX_TAR_GH_PATH": str(self.reader),
            "INTCAD_LINUX_TAR_GH_TOKEN": TOKEN,
            "INTCAD_LINUX_TAR_OUTPUT": str(self.directory / "readback.txt"),
            "RUNNER_TEMP": str(self.root),
            "GITHUB_RUN_ID": str(RUN_ID),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": WORKFLOW_SHA,
            "GITHUB_REPOSITORY": payload.REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(REPOSITORY_ID),
        }

    def readback(self, environment):
        with patch.dict(os.environ, environment, clear=True):
            status = consumer.main(["readback"])
        values = {}
        output = Path(environment["INTCAD_LINUX_TAR_OUTPUT"])
        if output.exists():
            for line in output.read_text(encoding="utf-8").splitlines():
                key, _, value = line.partition("=")
                values[key] = value
        return status, values

    def published(self):
        return self.root / consumer.WORK_NAME / consumer.PUBLISHED_NAME


class PolicyTests(ConsumerFixture):
    def test_checked_in_policy_is_disabled_and_has_no_run_bound_values(self):
        document = json.loads(POLICY.read_text(encoding="utf-8"))
        self.assertEqual(document, {
            "schemaVersion": 1,
            "kind": "intcad-client-linux-tarball-policy",
            "enabled": False,
            "environment": "intcad-linux-tarball-approval",
        })
        text = POLICY.read_text(encoding="utf-8")
        for forbidden in ("artifactId", "sha256", "runId", '"approval":', '"auxiliary":'):
            self.assertNotIn(forbidden, text)

    def test_policy_mode_reads_only_the_versioned_switch(self):
        self.write_policy(enabled=False)
        with patch.dict(os.environ, self.policy_environment(), clear=True):
            status = consumer.main(["policy"])
        self.assertEqual(status, 0)
        values = dict(
            line.split("=", 1)
            for line in self.output.read_text(encoding="utf-8").splitlines()
        )
        self.assertEqual(values, {"enabled": "false"})
        self.assertEqual(self.requests(), [])

        self.write_policy(enabled=True)
        self.output.unlink()
        with patch.dict(os.environ, self.policy_environment(), clear=True):
            status = consumer.main(["policy"])
        self.assertEqual(status, 0)
        self.assertEqual(
            self.output.read_text(encoding="utf-8").splitlines(), ["enabled=true"],
        )

    def test_malformed_policy_and_wrong_environment_fail_closed(self):
        for changes in (
            {"environment": "another-environment"},
            {"enabled": "false"},
            {"extra": True},
            {"kind": "other"},
        ):
            with self.subTest(changes=changes):
                document = {
                    "schemaVersion": 1,
                    "kind": consumer.POLICY_KIND,
                    "enabled": True,
                    "environment": consumer.POLICY_ENVIRONMENT,
                }
                document.update(changes)
                self.policy.write_bytes(encode(document))
                self.output.unlink(missing_ok=True)
                with patch.dict(os.environ, self.policy_environment(), clear=True):
                    status = consumer.main(["policy"])
                self.assertEqual(status, 1)
                self.assertFalse(self.output.exists())


class AuthorizationTests(ConsumerFixture):
    def test_absent_or_missing_runtime_pin_holds_without_downloads_or_output(self):
        for pin in (None, "", "not-json", json.dumps(self.pin | {"extra": True})):
            with self.subTest(pin=pin):
                environment = self.environment()
                environment["INTCAD_LINUX_TAR_OUTPUT"] = str(self.authorization_output)
                if pin is None:
                    environment.pop("INTCAD_LINUX_TAR_RUNTIME_PIN")
                else:
                    environment["INTCAD_LINUX_TAR_RUNTIME_PIN"] = pin
                status, values = self.authorize(environment)
                self.assertIn(status, (1, 78))
                self.assertEqual(values, {})
                self.assertEqual(self.requests(), [])
                self.assertFalse(self.authorization_output.exists())

    def test_disabled_policy_holds_even_with_a_valid_pin(self):
        self.write_policy(enabled=False)
        status, values = self.authorize()
        self.assertEqual(status, 78)
        self.assertEqual(values, {})
        self.assertEqual(self.requests(), [])

    def test_pin_must_bind_this_exact_attempt_and_binding(self):
        original = self.pin
        for change in (
            {"runId": RUN_ID + 1},
            {"runAttempt": 2},
            {"workflowSha": "d" * 40},
            {"bindingSha256": sha(b"another binding")},
            {"repositoryId": REPOSITORY_ID + 1},
            {"environment": "another-environment"},
            {"approval": original["approval"] | {"archiveSha256": "bad"}},
            {"auxiliary": original["auxiliary"] | {"archiveSha256": "bad"}},
        ):
            with self.subTest(change=change):
                pin = deepcopy(original) | change
                status, values = self.authorize(self.environment(pin=pin))
                self.assertIn(status, (1, 78))
                self.assertEqual(values, {})
                self.assertEqual(self.requests(), [])
                self.assertFalse(self.authorization_output.exists())

    def test_owner_pin_artifact_identities_are_checked_by_the_token_read_step(self):
        for change in (
            {"approval": self.pin["approval"] | {"artifactId": AUXILIARY_ARTIFACT}},
            {"auxiliary": self.pin["auxiliary"] | {"artifactId": APPROVAL_ARTIFACT}},
        ):
            with self.subTest(change=change):
                pin = deepcopy(self.pin) | change
                environment = self.authorized_environment(pin=pin)
                status, values = self.acquire(environment)
                self.assertEqual(status, 1)
                self.assertEqual(values, {})

    def test_runtime_pin_is_validated_once_the_run_binding_exists(self):
        self.assertEqual(self.pin["bindingSha256"], sha(self.binding_raw))
        status, values = self.authorize()
        self.assertEqual(status, 0)
        guard = Path(values["guard"])
        selection = json.loads(guard.read_text(encoding="utf-8"))
        self.assertEqual(selection["pin"], self.pin)
        self.assertEqual(selection["bindingSha256"], sha(self.binding_raw))
        self.assertEqual(guard.stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.requests(), [])
        self.assertNotIn(TOKEN, self.authorization_output.read_text(encoding="utf-8"))


class AcquisitionRefusalTests(ConsumerFixture):
    def assert_refused(self, environment=None, fragment=None):
        environment = self.authorized_environment() if environment is None else environment
        status, values = self.acquire(environment)
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertFalse(self.published().exists())
        self.assertFalse(self.output.exists())
        self.assertNotIn("verified=true", self.output.read_text() if self.output.exists() else "")
        if fragment is not None:
            self.assertIn(fragment, json.dumps(values))

    def test_wrong_verification_or_context_fails_before_staging(self):
        for name, value in (
            ("LINUX_PAYLOAD_VERIFIED", "false"),
            ("RELEASE_APPROVED", "false"),
            ("GITHUB_RUN_ATTEMPT", "2"),
            ("LINUX_PAYLOAD_RUN_ID", str(RUN_ID + 1)),
            ("LINUX_PAYLOAD_RUN_ATTEMPT", "2"),
            ("LINUX_PAYLOAD_WORKFLOW_SHA", "d" * 40),
            ("GITHUB_WORKFLOW_SHA", "d" * 40),
            ("LINUX_PAYLOAD_SOURCE_REVISION", "d" * 40),
            ("RELEASE_LOCK_SHA256", sha(b"another lock")),
            ("LINUX_PAYLOAD_ENGINE_REVISION", "d" * 40),
            ("LINUX_PAYLOAD_BINDING_SHA256", sha(b"another binding")),
            ("RELEASE_BINDING_SHA256", sha(b"another release binding")),
            ("LINUX_PAYLOAD_QUALIFICATION_SHA256", sha(b"another qualification")),
        ):
            with self.subTest(name=name):
                self.assert_refused(self.authorized_environment() | {name: value})

    def test_wrong_admission_identity_or_binding_fails(self):
        self.assert_refused(self.authorized_environment() | {
            "ADMISSION_ARTIFACT_ID": str(PAYLOAD_ARTIFACT),
        })
        original = self.artifacts[ADMISSION_ARTIFACT]
        self.artifacts[ADMISSION_ARTIFACT] = original | {"id": PAYLOAD_ARTIFACT}
        self.install_reader()
        self.assert_refused(self.authorized_environment())
        self.artifacts[ADMISSION_ARTIFACT] = original
        self.install_reader()
        self.assert_refused(self.authorized_environment() | {
            "ADMISSION_ARCHIVE_SHA256": sha(b"another admission archive"),
        })
        self.assert_refused(self.authorized_environment() | {
            "RELEASE_BINDING_SHA256": sha(b"another binding"),
            "LINUX_PAYLOAD_BINDING_SHA256": sha(b"another binding"),
        })

    def test_wrong_owner_approval_or_auxiliary_pin_fails(self):
        for change in (
            {"approval": self.pin["approval"] | {"archiveSha256": sha(b"another approval archive")}},
            {"approval": self.pin["approval"] | {"sha256": sha(b"another approval")}},
            {"auxiliary": self.pin["auxiliary"] | {"archiveSha256": sha(b"another auxiliary")}},
        ):
            with self.subTest(change=change):
                pin = deepcopy(self.pin) | change
                environment = self.authorized_environment(pin=pin)
                status, values = self.acquire(environment)
                self.assertEqual(status, 1)
                self.assertEqual(values, {})
                self.assertFalse(self.published().exists())

    def test_changed_or_unavailable_artifact_bytes_fail_without_output(self):
        environment = self.authorized_environment()
        changed = bytearray(self.archive)
        changed[-1] ^= 1
        self.responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{PAYLOAD_ARTIFACT}/zip"] = bytes(changed)
        self.install_responses(self.responses)
        self.assert_refused(environment)

        self.responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{PAYLOAD_ARTIFACT}/zip"] = self.archive
        self.install_responses(self.responses)
        broken_aux = bytearray(self.auxiliary_zip)
        broken_aux[-1] ^= 1
        self.responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{AUXILIARY_ARTIFACT}/zip"] = bytes(broken_aux)
        self.install_responses(self.responses)
        self.assert_refused(self.authorized_environment())

        self.responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{AUXILIARY_ARTIFACT}/zip"] = self.auxiliary_zip
        self.responses.pop(f"repos/{payload.REPOSITORY}/actions/artifacts/{PAYLOAD_ARTIFACT}")
        self.install_responses(self.responses)
        self.assert_refused(self.authorized_environment())

    def test_trusted_payload_length_is_checked_before_the_zip_download(self):
        environment = self.authorized_environment() | {
            "LINUX_PAYLOAD_ARCHIVE_BYTES": str(len(self.archive) + 1),
        }
        status, values = self.acquire(environment)
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertIn(
            f"repos/{payload.REPOSITORY}/actions/artifacts/{PAYLOAD_ARTIFACT}",
            self.requests(),
        )
        self.assertNotIn(
            f"repos/{payload.REPOSITORY}/actions/artifacts/{PAYLOAD_ARTIFACT}/zip",
            self.requests(),
        )


class AcquisitionAcceptanceTests(ConsumerFixture):
    def test_authorized_acquisition_stages_exact_pinned_inputs_without_producing(self):
        environment, values = self.successful_acquisition()
        manifest = json.loads(Path(values["manifest"]).read_text(encoding="utf-8"))
        self.assertEqual(manifest["kind"], consumer.ACQUISITION_KIND)
        self.assertEqual(manifest["bindingSha256"], sha(self.binding_raw))
        self.assertEqual(manifest["pin"], self.pin)
        self.assertEqual(
            Path(manifest["binding"]["path"]).read_bytes(), self.binding_raw,
        )
        self.assertEqual(
            Path(manifest["approval"]["path"]).read_bytes(), self.approval_raw,
        )
        self.assertEqual(
            Path(manifest["payload"]["path"]).read_bytes(), self.archive,
        )
        self.assertEqual(
            Path(manifest["facts"]["path"]).read_text(encoding="utf-8"),
            json.dumps(self.facts, separators=(",", ":"), sort_keys=True) + "\n",
        )
        auxiliary = Path(manifest["auxiliary"]["path"])
        self.assertEqual(
            {path.relative_to(auxiliary).as_posix() for path in auxiliary.rglob("*") if path.is_file()},
            set(self.auxiliary),
        )
        for name, content in self.auxiliary.items():
            self.assertEqual((auxiliary / name).read_bytes(), content)
        self.assertFalse(self.published().exists())
        self.assertEqual(self.requests(), [
            f"repos/{payload.REPOSITORY}/actions/artifacts/{ADMISSION_ARTIFACT}",
            f"repos/{payload.REPOSITORY}/actions/artifacts/{ADMISSION_ARTIFACT}/zip",
            f"repos/{payload.REPOSITORY}/actions/artifacts/{APPROVAL_ARTIFACT}",
            f"repos/{payload.REPOSITORY}/actions/artifacts/{APPROVAL_ARTIFACT}/zip",
            f"repos/{payload.REPOSITORY}/actions/artifacts/{AUXILIARY_ARTIFACT}",
            f"repos/{payload.REPOSITORY}/actions/artifacts/{AUXILIARY_ARTIFACT}/zip",
            f"repos/{payload.REPOSITORY}/actions/artifacts/{PAYLOAD_ARTIFACT}",
            f"repos/{payload.REPOSITORY}/actions/artifacts/{PAYLOAD_ARTIFACT}/zip",
        ])
        for value in values.values():
            self.assertNotIn(TOKEN, value)


class StageAcceptanceTests(ConsumerFixture):
    def fake_producer(self, calls):
        def produce(**kwargs):
            calls.append(kwargs)
            output = kwargs["output"]
            output.mkdir()
            binding = json.loads(kwargs["expected_binding"].read_text(encoding="utf-8"))
            name = f"intcad-{binding['version']}-linux-x86_64.tar.gz"
            tarball = output / name
            tarball.write_bytes(b"synthetic tarball bytes only\n")
            handoff = output / "tar-handoff.json"
            handoff.write_text(json.dumps({
                "schemaVersion": 1,
                "kind": "intcad-client-linux-tarball-handoff",
                "binding": binding,
                "tarball": {"name": name, "sha256": sha(tarball.read_bytes())},
            }, sort_keys=True) + "\n", encoding="utf-8")
            return tarball, handoff
        return produce

    def test_stage_revalidates_private_inputs_and_runs_the_producer_without_token(self):
        environment, acquisition = self.successful_acquisition()
        stage_environment = self.stage_environment(acquisition)
        calls = []
        with patch.object(
            producer, "produce_from_verified_payload", side_effect=self.fake_producer(calls),
        ):
            status, values = self.stage(stage_environment)
        self.assertEqual(status, 0)
        self.assertEqual(len(calls), 1)
        arguments = calls[0]
        self.assertEqual(arguments["approval_sha256"], sha(self.approval_raw))
        self.assertEqual(arguments["payload_zip"].read_bytes(), self.archive)
        self.assertEqual(arguments["expected_binding"].read_bytes(), self.binding_raw)
        self.assertEqual(json.loads(arguments["verified_facts"].read_text()), self.facts)
        self.assertEqual(values["tarball_name"], "intcad-0.1.4-linux-x86_64.tar.gz")
        self.assertEqual(values["tarball_sha256"], sha(Path(values["tarball"]).read_bytes()))
        self.assertEqual(values["tarball_bytes"], str(Path(values["tarball"]).stat().st_size))
        self.assertEqual(values["handoff_sha256"], sha(Path(values["handoff"]).read_bytes()))
        self.assertEqual(values["handoff_bytes"], str(Path(values["handoff"]).stat().st_size))

    def test_stage_refuses_tampered_staging_without_running_the_producer(self):
        environment, acquisition = self.successful_acquisition()
        manifest = json.loads(Path(acquisition["manifest"]).read_text(encoding="utf-8"))
        payload = Path(manifest["payload"]["path"])
        payload.write_bytes(payload.read_bytes() + b"x")
        calls = []
        with patch.object(
            producer, "produce_from_verified_payload", side_effect=self.fake_producer(calls),
        ):
            status, values = self.stage(self.stage_environment(acquisition))
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertEqual(calls, [])


class ReadbackTests(ConsumerFixture):
    def fake_stage(self):
        calls = []
        producer_impl = StageAcceptanceTests.fake_producer(self, calls)
        environment, acquisition = self.successful_acquisition()
        with patch.object(producer, "produce_from_verified_payload", side_effect=producer_impl):
            status, values = self.stage(self.stage_environment(acquisition))
        self.assertEqual(status, 0)
        return values

    def test_readback_verifies_the_actual_uploaded_bytes_by_id(self):
        stage_values = self.fake_stage()
        record, archive = self.make_upload(stage_values)
        self.install_upload(record, archive)
        environment = self.readback_environment(stage_values, record)
        status, values = self.readback(environment)
        self.assertEqual(status, 0)
        self.assertEqual(values["verified"], "true")
        self.assertEqual(values["artifact_id"], str(UPLOAD_ARTIFACT))
        self.assertEqual(values["tarball_sha256"], stage_values["tarball_sha256"])
        self.assertIn(
            f"repos/{payload.REPOSITORY}/actions/artifacts/{UPLOAD_ARTIFACT}",
            self.requests(),
        )
        self.assertIn(
            f"repos/{payload.REPOSITORY}/actions/artifacts/{UPLOAD_ARTIFACT}/zip",
            self.requests(),
        )
        output = Path(environment["INTCAD_LINUX_TAR_OUTPUT"])
        self.assertIn("verified=true", output.read_text(encoding="utf-8"))

    def test_wrong_upload_identity_digest_or_members_never_declares_verified(self):
        stage_values = self.fake_stage()
        record, archive = self.make_upload(stage_values)
        cases = (
            ("metadata id", record | {"id": UPLOAD_ARTIFACT + 1}, archive, str(UPLOAD_ARTIFACT)),
            ("metadata name", record | {"name": "other-artifact"}, archive, str(UPLOAD_ARTIFACT)),
            ("metadata run", record | {"workflow_run": record["workflow_run"] | {"id": RUN_ID + 1}}, archive, str(UPLOAD_ARTIFACT)),
            ("metadata controller", record | {"workflow_run": record["workflow_run"] | {"head_sha": "d" * 40}}, archive, str(UPLOAD_ARTIFACT)),
            ("archive digest", record, bytes([archive[0] ^ 1]) + archive[1:], str(UPLOAD_ARTIFACT)),
            ("archive size", record, archive[:-1], str(UPLOAD_ARTIFACT)),
            ("archive members", record, zip_bytes({"unexpected": b"x"}), str(UPLOAD_ARTIFACT)),
            ("upload digest", record, archive, str(UPLOAD_ARTIFACT)),
        )
        for index, (name, metadata, body, upload_id) in enumerate(cases):
            with self.subTest(case=name):
                self.install_reader()
                self.install_upload(metadata, body, route_id=int(upload_id))
                environment = self.readback_environment(stage_values, metadata, upload_id=int(upload_id))
                if name == "upload digest":
                    environment["INTCAD_LINUX_TAR_UPLOAD_ARTIFACT_DIGEST"] = "0" * 64
                status, values = self.readback(environment)
                self.assertEqual(status, 1)
                self.assertEqual(values, {})
                self.assertFalse(Path(environment["INTCAD_LINUX_TAR_OUTPUT"]).exists())

    def test_changed_uploaded_member_bytes_fail_even_with_matching_archive_metadata(self):
        stage_values = self.fake_stage()
        record, archive = self.make_upload(stage_values)
        # Rebuild the upload ZIP with changed tar bytes, then forge metadata to
        # match the substituted ZIP. The handoff/tar member pins must refuse.
        tampered = zip_bytes({
            stage_values["tarball_name"]: b"substituted tar bytes\n",
            "tar-handoff.json": Path(stage_values["handoff"]).read_bytes(),
        })
        forged = self.record(
            UPLOAD_ARTIFACT, consumer.TARBALL_ARTIFACT_NAME, tampered,
            run_id=RUN_ID, head_sha=WORKFLOW_SHA,
        )
        self.install_upload(forged, tampered)
        environment = self.readback_environment(stage_values, forged)
        status, values = self.readback(environment)
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertFalse(Path(environment["INTCAD_LINUX_TAR_OUTPUT"]).exists())


class JammyAuthorizedHandoffTests(ConsumerFixture):
    def require_jammy(self):
        if not all(
            Path(f"/usr/bin/{tool}").is_file()
            and sha(Path(f"/usr/bin/{tool}").read_bytes()) == digest
            for tool, digest in producer.JAMMY_TOOLS.items()
        ):
            real_tools.missing("requires the previously measured Jammy image")

    def test_authorized_synthetic_handoff_uses_the_real_tar_producer(self):
        self.require_jammy()
        environment, acquisition = self.successful_acquisition()
        status, stage_values = self.stage(self.stage_environment(acquisition))
        self.assertEqual(status, 0)
        tarball = Path(stage_values["tarball"])
        handoff = json.loads(Path(stage_values["handoff"]).read_text(encoding="utf-8"))
        self.assertEqual(handoff["binding"], self.binding)
        self.assertEqual(handoff["tarball"]["sha256"], sha(tarball.read_bytes()))
        self.assertEqual(handoff["tarball"]["name"], tarball.name)
        with tarfile.open(tarball, "r:gz") as archive:
            names = {row.name for row in archive}
        root = f"intcad-{self.binding['version']}-linux-x86_64"
        self.assertIn(f"{root}/bin/intcad", names)
        self.assertIn(f"{root}/bin/intcad-cli", names)
        self.assertNotIn(f"{root}/inventory.json", names)
        for consumer_name in ("arch", "flatpak"):
            completed = subprocess.run(
                [sys.executable, "-I", str(FANOUT), "--consumer", consumer_name,
                 "--expected-binding", stage_values["binding"],
                 "--expected-sha256", stage_values["tarball_sha256"],
                 "--handoff", stage_values["handoff"], "--tarball", stage_values["tarball"]],
                capture_output=True, text=True,
            )
            self.assertEqual(completed.returncode, 0, completed.stderr)


class PhaseOutputTests(ConsumerFixture):
    def run_main(self, mode, environment):
        stdout, stderr = io.StringIO(), io.StringIO()
        with patch.dict(os.environ, environment, clear=True), \
                redirect_stdout(stdout), redirect_stderr(stderr):
            status = consumer.main([mode])
        return status, stdout.getvalue(), stderr.getvalue()

    def assert_no_remote_claim(self, stdout):
        self.assertNotIn(consumer.PUBLISHED, stdout)
        for forbidden in ("uploaded", "read back"):
            with self.subTest(forbidden=forbidden):
                self.assertNotIn(forbidden, stdout.lower())

    def test_acquire_stdout_never_claims_post_upload_readback(self):
        environment = self.authorized_environment()
        status, stdout, stderr = self.run_main("acquire", environment)
        self.assertEqual(status, 0, stderr)
        self.assertIn("acquired and measured", stdout.lower())
        self.assert_no_remote_claim(stdout)

    def test_stage_stdout_never_claims_post_upload_readback(self):
        environment, acquisition = self.successful_acquisition()
        calls = []
        with patch.object(
            producer, "produce_from_verified_payload",
            side_effect=StageAcceptanceTests.fake_producer(self, calls),
        ):
            status, stdout, stderr = self.run_main(
                "stage", self.stage_environment(acquisition),
            )
        self.assertEqual(status, 0, stderr)
        self.assertEqual(len(calls), 1)
        self.assertIn("local readback", stdout.lower())
        self.assert_no_remote_claim(stdout)

    def test_policy_and_authorize_stdout_never_claims_remote_verification(self):
        status, stdout, stderr = self.run_main("policy", self.policy_environment())
        self.assertEqual(status, 0, stderr)
        self.assert_no_remote_claim(stdout)
        self.authorization_output.unlink(missing_ok=True)
        environment = self.environment()
        environment["INTCAD_LINUX_TAR_OUTPUT"] = str(self.authorization_output)
        status, stdout, stderr = self.run_main("authorize", environment)
        self.assertEqual(status, 0, stderr)
        self.assert_no_remote_claim(stdout)

    def test_only_readback_stdout_claims_uploaded_bytes(self):
        stage_values = ReadbackTests.fake_stage(self)
        record, archive = self.make_upload(stage_values)
        self.install_upload(record, archive)
        status, stdout, stderr = self.run_main(
            "readback", self.readback_environment(stage_values, record),
        )
        self.assertEqual(status, 0, stderr)
        self.assertEqual(stdout.strip(), consumer.PUBLISHED)
        self.assertIn("uploaded", stdout.lower())
        self.assertIn("read back", stdout.lower())


class MeasureZipEntriesTests(unittest.TestCase):
    """Every explicit refusal branch of the streamed outer ZIP reader."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)

    def measure(self, raw, limits=None, label="fixture ZIP"):
        path = self.directory / "outer.zip"
        path.write_bytes(raw)
        return consumer._measure_zip_entries(
            path, {"member": 1024} if limits is None else limits, label=label)

    def test_encrypted_member_flag_is_refused(self):
        data = bytearray(zip_bytes({"member": b"plain data"}))
        local = data.find(b"PK\x03\x04")
        central = data.find(b"PK\x01\x02")
        self.assertGreater(local, -1)
        self.assertGreater(central, -1)
        flags = struct.unpack_from("<H", data, local + 6)[0]
        struct.pack_into("<H", data, local + 6, flags | 1)
        flags = struct.unpack_from("<H", data, central + 8)[0]
        struct.pack_into("<H", data, central + 8, flags | 1)
        with self.assertRaisesRegex(
                consumer.Refused, "member uses unsupported ZIP options"):
            self.measure(bytes(data))

    def test_symlink_member_external_attributes_are_refused(self):
        stream = io.BytesIO()
        with ZipFile(stream, "w", compression=ZIP_STORED) as archive:
            info = ZipInfo("member")
            info.external_attr = (stat.S_IFLNK | 0o777) << 16
            archive.writestr(info, b"../other")
        with self.assertRaisesRegex(
                consumer.Refused, "member is not a regular file"):
            self.measure(stream.getvalue())

    def test_crc_mismatch_is_refused(self):
        stream = io.BytesIO()
        with ZipFile(stream, "w", compression=ZIP_STORED) as archive:
            archive.writestr("member", b"crc mismatch payload")
        data = bytearray(stream.getvalue())
        local = data.find(b"PK\x03\x04")
        central = data.find(b"PK\x01\x02")
        self.assertGreater(local, -1)
        self.assertGreater(central, -1)
        crc = struct.unpack_from("<I", data, local + 14)[0]
        wrong = crc ^ 0xFFFFFFFF
        struct.pack_into("<I", data, local + 14, wrong)
        struct.pack_into("<I", data, central + 16, wrong)
        with self.assertRaisesRegex(consumer.Refused, "member CRC mismatch"):
            self.measure(bytes(data))

    def test_descriptor_mismatch_is_refused(self):
        class Unseekable:
            def __init__(self):
                self.buffer = io.BytesIO()

            def write(self, data):
                return self.buffer.write(data)

            def flush(self):
                pass

            def tell(self):
                return self.buffer.tell()

        stream = Unseekable()
        with ZipFile(stream, "w", compression=ZIP_STORED) as archive:
            archive.writestr("member", b"descriptor payload")
        data = bytearray(stream.buffer.getvalue())
        descriptor = data.find(b"PK\x07\x08")
        self.assertGreater(descriptor, -1)
        data[descriptor + 4] ^= 1
        with self.assertRaisesRegex(
                consumer.Refused, "member descriptor is inconsistent"):
            self.measure(bytes(data))

    def test_zip64_member_is_refused(self):
        stream = io.BytesIO()
        with ZipFile(stream, "w", compression=ZIP_STORED) as archive:
            archive.writestr("member", b"zip64 payload")
        data = bytearray(stream.getvalue())
        local = data.find(b"PK\x03\x04")
        central = data.find(b"PK\x01\x02")
        self.assertGreater(local, -1)
        self.assertGreater(central, -1)
        struct.pack_into("<H", data, local + 4, 45)
        struct.pack_into("<H", data, central + 6, 45)
        raw = bytes(data)
        with ZipFile(io.BytesIO(raw)) as archive:
            self.assertEqual(archive.read("member"), b"zip64 payload")
        with ZipFile(io.BytesIO(raw)) as archive:
            row = archive.getinfo("member")
            with io.BytesIO(raw) as stream:
                with self.assertRaisesRegex(
                        verify_release_bytes.Blocked,
                        "unsupported ZIP64 transport member"):
                    verify_release_bytes.read_local_header(stream, row)
        with self.assertRaisesRegex(consumer.Refused, "ZIP64 zip is invalid"):
            self.measure(raw, label="ZIP64 zip")


class RegisteredWorkflowContractTests(unittest.TestCase):
    def test_deb_reads_its_own_approved_inputs_after_the_shared_linux_build(self):
        job = JOBS["linux_deb"]
        self.assertEqual(needs("linux_deb"),
                         ["linux_tar_policy", "linux_build_payload", "release_admission"])
        self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", job)
        self.assertIn("needs.linux_build_payload.outputs.artifact_id", job)
        self.assertIn("needs.linux_build_payload.outputs.archive_sha256", job)
        self.assertIn("INTCAD_LINUX_DEB_ENVIRONMENT_PIN", job)
        stage = step_block("linux_deb", "Produce and verify the private DEB")
        self.assertNotIn("github.token", stage)
        self.assertNotIn("cargo", job)
        self.assertNotIn("id-token:", job)

    def test_rpm_has_independent_same_run_inputs_and_uploaded_readback(self):
        job = JOBS["linux_rpm"]
        self.assertEqual(needs("linux_rpm"),
                         ["linux_tar_policy", "linux_build_payload", "release_admission"])
        self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", job)
        self.assertIn("needs.linux_build_payload.outputs.artifact_id", job)
        self.assertIn("needs.linux_build_payload.outputs.archive_sha256", job)
        self.assertIn("INTCAD_LINUX_RPM_ENVIRONMENT_PIN", job)
        self.assertIn("RPM_ARTIFACT_ID: ${{ steps.upload.outputs.artifact-id }}", job)
        self.assertIn("readback --format rpm", job)
        self.assertNotIn("github.token", step_block("linux_rpm", "Produce and verify the private RPM"))
        self.assertNotIn("cargo", job)
        self.assertNotIn("id-token:", job)

    def test_appimage_needs_no_other_format_and_reads_back_by_id(self):
        job = JOBS["linux_appimage"]
        self.assertEqual(needs("linux_appimage"),
                         ["linux_tar_policy", "linux_build_payload", "release_admission"])
        self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", job)
        self.assertIn("needs.linux_build_payload.outputs.artifact_id", job)
        self.assertIn("needs.linux_build_payload.outputs.archive_sha256", job)
        self.assertIn("INTCAD_LINUX_APPIMAGE_ENVIRONMENT_PIN", job)
        self.assertIn("APPIMAGE_ARTIFACT_ID: ${{ steps.upload.outputs.artifact-id }}", job)
        self.assertIn("readback --format appimage", job)
        stage = step_block("linux_appimage", "Produce and verify the private AppImage")
        self.assertNotIn("github.token", stage)
        self.assertNotIn("cargo", job)

    def test_policy_job_is_default_closed_and_has_no_environment_or_secret(self):
        self.assertIn("linux_tar_policy", JOBS)
        policy = JOBS["linux_tar_policy"]
        self.assertNotIn("environment:", policy)
        self.assertNotIn("secrets.", policy)
        self.assertNotIn("github.token", policy)
        self.assertNotIn("actions: read", policy)
        # Native formats must be able to use this gate without waiting for Linux.
        self.assertEqual(needs("linux_tar_policy"), ["admit", "release_admission"])
        for fact, expected in (
            ("run_id", "github.run_id"), ("run_attempt", "github.run_attempt"),
            ("workflow_sha", "github.workflow_sha"),
            ("source_revision", "needs.admit.outputs.source_commit"),
        ):
            self.assertIn(f"needs.release_admission.outputs.{fact} == {expected}", policy)
        self.assertIn("linux_tarball_workflow.py policy", policy)

    def test_tar_job_references_the_named_environment_only_after_enable(self):
        job = JOBS["linux_tar_input"]
        self.assertIn("environment:\n      name: intcad-linux-tarball-approval", job)
        self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", job)
        self.assertIn(
            "github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/"
            "desktop-release.yml@refs/heads/main'",
            job,
        )
        self.assertEqual(needs("linux_tar_input"), [
            "linux_tar_policy", "linux_build_payload", "release_admission",
        ])
        for forbidden in ("windows", "macos", "linux_deb"):
            with self.subTest(forbidden=forbidden):
                self.assertNotIn(forbidden, job)
        self.assertNotIn("desktop_build_run.py", job)
        self.assertNotIn("cargo ", job)

    def test_one_linux_compile_and_no_new_registered_entry(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        self.assertEqual(text.count("scripts/desktop_build_run.py"), 1)
        self.assertNotIn("uses: ./.github/workflows/", text)
        self.assertEqual(text.count("\n  linux_deb:\n"), 1)
        self.assertNotIn("pull_request:", text)
        self.assertNotIn("schedule:", text)
        draft = DRAFT.read_text(encoding="utf-8")
        self.assertIn("\non:\n  workflow_call:\n", draft)
        self.assertNotIn("workflow_dispatch", draft)

    def test_token_and_environment_pin_boundaries_are_explicit(self):
        policy = step_block("linux_tar_policy", "Read the default-closed tarball policy")
        for forbidden in ("github.token", "INTCAD_LINUX_TAR_GH_TOKEN", "secrets."):
            self.assertNotIn(forbidden, policy)

        job = JOBS["linux_tar_input"]
        self.assertEqual(job.count("INTCAD_LINUX_TAR_GH_TOKEN"), 2)
        self.assertEqual(job.count("INTCAD_LINUX_TAR_ENVIRONMENT_PIN"), 1)
        self.assertIn(
            "INTCAD_LINUX_TAR_ENVIRONMENT_SECRET: INTCAD_LINUX_TAR_ENVIRONMENT_PIN",
            job,
        )
        authorize = step_block("linux_tar_input", "Select the owner runtime pin for this protected attempt")
        self.assertIn(
            "secrets[env.INTCAD_LINUX_TAR_ENVIRONMENT_SECRET]", authorize,
        )
        self.assertNotIn("github.token", authorize)
        stage = step_block("linux_tar_input", "Stage the approved bytes and produce the private tarball")
        self.assertNotIn("github.token", stage)
        self.assertNotIn("INTCAD_LINUX_TAR_GH_TOKEN", stage)
        provision = step_block("linux_tar_input", "Provision the pinned official GitHub CLI")
        self.assertNotIn("github.token", provision)
        acquire = step_block("linux_tar_input", "Acquire and measure the exact approved inputs")
        readback = step_block("linux_tar_input", "Read back the uploaded tarball bytes by ID")
        self.assertIn("INTCAD_LINUX_TAR_GH_TOKEN: ${{ github.token }}", acquire)
        self.assertIn("INTCAD_LINUX_TAR_GH_TOKEN: ${{ github.token }}", readback)
        self.assertNotIn("INTCAD_LINUX_TAR_ENVIRONMENT_PIN", acquire)
        self.assertNotIn("INTCAD_LINUX_TAR_ENVIRONMENT_PIN", stage)
        top = WORKFLOW.read_text(encoding="utf-8").split("\njobs:\n", 1)[0]
        self.assertNotIn("INTCAD_LINUX_TAR_ENVIRONMENT_PIN", top)

    def test_steps_split_acquisition_staging_and_post_upload_readback(self):
        acquire = step_block("linux_tar_input", "Acquire and measure the exact approved inputs")
        stage = step_block("linux_tar_input", "Stage the approved bytes and produce the private tarball")
        readback = step_block("linux_tar_input", "Read back the uploaded tarball bytes by ID")
        upload = step_block("linux_tar_input", "Upload the private tarball and handoff")
        self.assertIn("linux_tarball_workflow.py acquire", acquire)
        self.assertIn("linux_tarball_workflow.py stage", stage)
        self.assertIn("linux_tarball_workflow.py readback", readback)
        self.assertIn("id: upload", upload)
        self.assertIn("if: steps.upload.outcome == 'success'", readback)
        self.assertEqual(
            JOBS["linux_tar_input"].split("id: upload", 1)[0].count("linux_tarball_workflow.py"),
            3,
        )
        self.assertNotIn("produce_from_verified_payload", acquire)

    def test_workflow_passes_the_exact_protected_job_output_contract(self):
        acquire = step_block("linux_tar_input", "Acquire and measure the exact approved inputs")
        expected = {
            "RELEASE_APPROVED": "needs.release_admission.outputs.approved",
            "RELEASE_BINDING_SHA256": "needs.release_admission.outputs.binding_sha256",
            "RELEASE_QUALIFICATION_SHA256": "needs.release_admission.outputs.qualification_sha256",
            "RELEASE_ENGINE_REVISION": "needs.release_admission.outputs.engine_revision",
            "RELEASE_SOURCE_REVISION": "needs.release_admission.outputs.source_revision",
            "RELEASE_SOURCE_TREE": "needs.release_admission.outputs.source_tree",
            "RELEASE_LOCK_SHA256": "needs.release_admission.outputs.lock_sha256",
            "RELEASE_RUN_ID": "needs.release_admission.outputs.run_id",
            "RELEASE_RUN_ATTEMPT": "needs.release_admission.outputs.run_attempt",
            "RELEASE_WORKFLOW_SHA": "needs.release_admission.outputs.workflow_sha",
            "LINUX_PAYLOAD_VERIFIED": "needs.linux_build_payload.outputs.verified",
            "LINUX_PAYLOAD_ARTIFACT_ID": "needs.linux_build_payload.outputs.artifact_id",
            "LINUX_PAYLOAD_ARCHIVE_SHA256": "needs.linux_build_payload.outputs.archive_sha256",
            "LINUX_PAYLOAD_ARCHIVE_BYTES": "needs.linux_build_payload.outputs.archive_bytes",
            "LINUX_PAYLOAD_INVENTORY_SHA256": "needs.linux_build_payload.outputs.inventory_sha256",
            "LINUX_PAYLOAD_INVENTORY_BYTES": "needs.linux_build_payload.outputs.inventory_bytes",
            "LINUX_PAYLOAD_INTCAD_SHA256": "needs.linux_build_payload.outputs.intcad_sha256",
            "LINUX_PAYLOAD_INTCAD_BYTES": "needs.linux_build_payload.outputs.intcad_bytes",
            "LINUX_PAYLOAD_INTCAD_CLI_SHA256": "needs.linux_build_payload.outputs.intcad_cli_sha256",
            "LINUX_PAYLOAD_INTCAD_CLI_BYTES": "needs.linux_build_payload.outputs.intcad_cli_bytes",
            "LINUX_PAYLOAD_ENGINE_REVISION": "needs.linux_build_payload.outputs.engine_revision",
            "LINUX_PAYLOAD_SOURCE_REVISION": "needs.linux_build_payload.outputs.source_revision",
            "LINUX_PAYLOAD_SOURCE_TREE": "needs.linux_build_payload.outputs.source_tree",
            "LINUX_PAYLOAD_LOCK_SHA256": "needs.linux_build_payload.outputs.lock_sha256",
            "LINUX_PAYLOAD_RUN_ID": "needs.linux_build_payload.outputs.run_id",
            "LINUX_PAYLOAD_RUN_ATTEMPT": "needs.linux_build_payload.outputs.run_attempt",
            "LINUX_PAYLOAD_WORKFLOW_SHA": "needs.linux_build_payload.outputs.workflow_sha",
            "LINUX_PAYLOAD_BINDING_SHA256": "needs.linux_build_payload.outputs.binding_sha256",
            "LINUX_PAYLOAD_QUALIFICATION_SHA256": "needs.linux_build_payload.outputs.qualification_sha256",
            "ADMISSION_ARTIFACT_ID": "needs.release_admission.outputs.artifact_id",
        }
        for name, source in expected.items():
            with self.subTest(name=name):
                self.assertIn(f"          {name}: ${{{{ {source} }}}}", acquire)
        self.assertIn(
            "          ADMISSION_ARCHIVE_SHA256: ${{ format('sha256:{0}', "
            "needs.release_admission.outputs.artifact_digest) }}",
            acquire,
        )
        readback = step_block("linux_tar_input", "Read back the uploaded tarball bytes by ID")
        for name, source in (
            ("INTCAD_LINUX_TAR_UPLOAD_ARTIFACT_ID", "steps.upload.outputs.artifact-id"),
            ("INTCAD_LINUX_TAR_UPLOAD_ARTIFACT_DIGEST", "steps.upload.outputs.artifact-digest"),
            ("INTCAD_LINUX_TAR_TARBALL_SHA256", "steps.stage.outputs.tarball_sha256"),
            ("INTCAD_LINUX_TAR_HANDOFF_SHA256", "steps.stage.outputs.handoff_sha256"),
            ("INTCAD_LINUX_TAR_BINDING", "steps.stage.outputs.binding"),
        ):
            with self.subTest(readback=name):
                self.assertIn(f"          {name}: ${{{{ {source} }}}}", readback)

    def test_verified_identity_comes_only_from_the_post_upload_readback(self):
        job = JOBS["linux_tar_input"]
        outputs = job.split("    outputs:\n", 1)[1].split("    steps:\n", 1)[0]
        self.assertIn("verified: ${{ steps.readback.outputs.verified }}", outputs)
        self.assertIn("artifact_id: ${{ steps.readback.outputs.artifact_id }}", outputs)
        self.assertIn(
            "tarball_sha256: ${{ steps.readback.outputs.tarball_sha256 }}",
            outputs,
        )
        self.assertNotIn("steps.upload.outputs.artifact-id", outputs)
        self.assertNotIn("steps.stage.outputs.tarball_sha256", outputs)

    def test_release_admission_exposes_the_authoritative_upload_artifact(self):
        job = JOBS["release_admission"]
        self.assertIn("artifact_id: ${{ steps.upload.outputs.artifact-id }}", job)
        self.assertIn("artifact_digest: ${{ steps.upload.outputs.artifact-digest }}", job)
        upload = step_block("release_admission", "Upload only the private release admission")
        self.assertIn("        id: upload\n", upload)

    def test_auxiliary_bound_reuses_the_shared_reader_limit(self):
        self.assertEqual(consumer.MAX_AUXILIARY_ARCHIVE_BYTES, transport.MAX_PAYLOAD_BYTES)
        self.assertLessEqual(consumer.MAX_AUXILIARY_ARCHIVE_BYTES, 256 * 1024 * 1024)


if __name__ == "__main__":
    unittest.main(verbosity=2)
