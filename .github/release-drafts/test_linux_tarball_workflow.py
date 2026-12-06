"""Offline contract for the registered, default-closed Linux tarball consumer.

The fixtures are synthetic bytes in private temporary directories. No test
opens a network connection, reads a real credential, uploads a package, or
authorizes a release.
"""

from copy import deepcopy
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZipFile

import linux_build_payload as payload
import make_linux_tarball as producer
import test_make_linux_tarball as tarball_fixture


WORKFLOW = Path(__file__).resolve().parents[1] / "workflows" / "desktop-build.yml"
DRAFT = Path(__file__).resolve().parent / "desktop-release.yml"
CONTROL = Path(__file__).resolve().parent / "linux_tarball_approvals.json"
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
APPROVAL_NAME = "intcad-client-linux-tarball-approval"
AUXILIARY_NAME = "intcad-client-linux-tarball-auxiliary"
ADMISSION_NAME = "intcad-release-admission"


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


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
    """Synthetic same-run payload, admission, approval and auxiliary artifacts."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.root = self.directory / "runner"
        self.root.mkdir()
        self.control = self.directory / "linux_tarball_approvals.json"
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
        self.authorization = {
            "format": TARBALL_FORMAT, "target": TARGET,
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
        self.write_control([deepcopy(self.authorization)])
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

    def write_control(self, authorizations, **changes):
        document = {
            "schemaVersion": 1,
            "kind": "intcad-client-linux-tarball-authorizations",
            "authorizations": authorizations,
        }
        document.update(changes)
        self.control.write_bytes(encode(document))

    def install_reader(self):
        self.reader_log = self.directory / "reader.log"
        self.reader = self.directory / "fixture-gh"
        responses = {}
        for artifact_id, record in self.artifacts.items():
            responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{artifact_id}"] = encode(record)
        responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{ADMISSION_ARTIFACT}/zip"] = self.admission_zip
        responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{APPROVAL_ARTIFACT}/zip"] = self.approval_zip
        responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{AUXILIARY_ARTIFACT}/zip"] = self.auxiliary_zip
        responses[f"repos/{payload.REPOSITORY}/actions/artifacts/{PAYLOAD_ARTIFACT}/zip"] = self.archive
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

    def environment(self, *, authorize=True, output=None, guard=None, **changes):
        environment = {
            "INTCAD_LINUX_TAR_AUTHORIZATIONS": str(self.control),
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
        if not authorize:
            for name in tuple(environment):
                if name.startswith(("LINUX_PAYLOAD_", "ADMISSION_", "INTCAD_LINUX_TAR_GH_")):
                    environment.pop(name)
        environment.update(changes)
        return environment

    def authorize(self, environment=None):
        import linux_tarball_workflow as consumer

        if environment is None:
            environment = self.environment(authorize=False)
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

    def authorized_environment(self, **changes):
        import shutil

        import linux_tarball_workflow as consumer

        work = self.root / consumer.WORK_NAME
        if work.exists():
            shutil.rmtree(work)
        self.authorization_output.unlink(missing_ok=True)
        status, values = self.authorize()
        self.assertEqual(status, 0)
        self.assertEqual(values.get("authorized"), "true")
        self.output.unlink(missing_ok=True)
        environment = self.environment(guard=values["guard"], **changes)
        return environment

    def acquire(self, environment=None):
        import linux_tarball_workflow as consumer

        environment = self.authorized_environment() if environment is None else environment
        return consumer.acquire_from_environment(environment)

    def published(self):
        import linux_tarball_workflow as consumer

        return self.root / consumer.WORK_NAME / consumer.PUBLISHED_NAME


class AuthorizationTests(ConsumerFixture):
    def test_default_control_starts_with_no_authorization(self):
        document = json.loads(CONTROL.read_text(encoding="utf-8"))
        self.assertEqual(document, {
            "schemaVersion": 1,
            "kind": "intcad-client-linux-tarball-authorizations",
            "authorizations": [],
        })

    def test_absent_or_unmatched_authorization_holds_without_reader_or_output(self):
        for document in (
            None,
            {"schemaVersion": 1, "kind": "intcad-client-linux-tarball-authorizations", "authorizations": []},
            {"schemaVersion": 1, "kind": "intcad-client-linux-tarball-authorizations", "authorizations": [
                self.authorization | {"bindingSha256": sha(b"another release")},
            ]},
            {"schemaVersion": 1, "kind": "intcad-client-linux-tarball-authorizations", "authorizations": [
                self.authorization | {"format": "deb"},
            ]},
            {"schemaVersion": 1, "kind": "intcad-client-linux-tarball-authorizations", "authorizations": [
                self.authorization | {"target": "aarch64-unknown-linux-gnu"},
            ]},
        ):
            with self.subTest(document=document):
                if document is None:
                    self.control.unlink(missing_ok=True)
                else:
                    self.control.write_bytes(encode(document))
                status, values = self.authorize()
                self.assertEqual(status, 78)
                self.assertEqual(values, {})
                self.assertEqual(self.requests(), [])
                self.assertFalse(self.authorization_output.exists())

    def test_malformed_or_duplicate_authorization_is_refused(self):
        for document in (
            self.authorization | {"extra": True},
            self.authorization | {"format": "tar"},
            self.authorization | {"approval": self.authorization["approval"] | {"artifactId": True}},
            self.authorization | {"auxiliary": self.authorization["auxiliary"] | {"archiveSha256": "bad"}},
        ):
            with self.subTest(document=document):
                self.write_control([document])
                status, values = self.authorize()
                self.assertEqual(status, 1)
                self.assertEqual(values, {})
                self.assertEqual(self.requests(), [])

        self.write_control([deepcopy(self.authorization), deepcopy(self.authorization)])
        status, values = self.authorize()
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertEqual(self.requests(), [])

    def test_successful_authorization_is_private_and_performs_no_download(self):
        status, values = self.authorize()
        self.assertEqual(status, 0)
        self.assertEqual(values.get("authorized"), "true")
        guard = Path(values["guard"])
        self.assertTrue(guard.is_file())
        self.assertEqual(guard.stat().st_mode & 0o777, 0o600)
        selection = json.loads(guard.read_text(encoding="utf-8"))
        self.assertEqual(selection["authorization"], self.authorization)
        self.assertEqual(selection["controlSha256"], sha(self.control.read_bytes()))
        self.assertEqual(self.requests(), [])
        self.assertNotIn(TOKEN, self.authorization_output.read_text(encoding="utf-8"))

    def test_authorize_requires_the_admitted_release_context(self):
        for name, value in (
            ("RELEASE_APPROVED", "false"),
            ("RELEASE_BINDING_SHA256", ""),
            ("RELEASE_BINDING_SHA256", "sha256:" + "0" * 64),
        ):
            with self.subTest(name=name):
                status, values = self.authorize(self.environment(authorize=False) | {name: value})
                self.assertEqual(status, 78)
                self.assertEqual(values, {})
                self.assertEqual(self.requests(), [])


class AcquisitionRefusalTests(ConsumerFixture):
    def assert_refused(self, environment=None, fragment=None):
        import linux_tarball_workflow as consumer

        environment = self.authorized_environment() if environment is None else environment
        with patch.object(
            producer, "produce_from_verified_payload",
            side_effect=AssertionError("producer must not run"),
        ) as produce:
            with self.assertRaises((consumer.Refused, consumer.Held)) as caught:
                consumer.acquire_from_environment(environment)
            produce.assert_not_called()
        if fragment is not None:
            self.assertIn(fragment, str(caught.exception))
        self.assertFalse(self.published().exists())
        self.assertFalse(self.output.exists())

    def test_wrong_verification_or_context_fails_before_production(self):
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
            {"approval": self.authorization["approval"] | {"artifactId": AUXILIARY_ARTIFACT}},
            {"approval": self.authorization["approval"] | {"archiveSha256": sha(b"another approval archive")}},
            {"approval": self.authorization["approval"] | {"sha256": sha(b"another approval")}},
            {"auxiliary": self.authorization["auxiliary"] | {"artifactId": APPROVAL_ARTIFACT}},
            {"auxiliary": self.authorization["auxiliary"] | {"archiveSha256": sha(b"another auxiliary")}},
        ):
            with self.subTest(change=change):
                self.write_control([deepcopy(self.authorization) | change])
                self.assert_refused(self.authorized_environment())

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

    def test_approval_binding_must_equal_the_admission_binding(self):
        another = deepcopy(self.binding)
        another["runId"] += 1
        self.approval["binding"] = another
        self.approval_raw = encode(self.approval)
        self.approval_zip = zip_bytes({"approval.json": self.approval_raw})
        self.artifacts[APPROVAL_ARTIFACT] = self.record(
            APPROVAL_ARTIFACT, APPROVAL_NAME, self.approval_zip,
            run_id=5001, head_sha="9" * 40,
        )
        self.authorization["approval"] = {
            "artifactId": APPROVAL_ARTIFACT,
            "archiveSha256": sha(self.approval_zip),
            "sha256": sha(self.approval_raw),
        }
        self.write_control([deepcopy(self.authorization)])
        self.install_reader()
        self.assert_refused(self.authorized_environment(), fragment="binding")

    def test_another_format_or_an_approval_substitution_is_refused(self):
        original = (self.approval_raw, self.approval_zip, deepcopy(self.authorization))
        self.approval["format"] = "deb"
        self.approval_raw = encode(self.approval)
        self.approval_zip = zip_bytes({"approval.json": self.approval_raw})
        self.artifacts[APPROVAL_ARTIFACT] = self.record(
            APPROVAL_ARTIFACT, APPROVAL_NAME, self.approval_zip,
            run_id=5001, head_sha="9" * 40,
        )
        self.authorization["approval"] = {
            "artifactId": APPROVAL_ARTIFACT,
            "archiveSha256": sha(self.approval_zip),
            "sha256": sha(self.approval_raw),
        }
        self.write_control([deepcopy(self.authorization)])
        self.install_reader()
        self.assert_refused(self.authorized_environment())

        # Restore the owner approval bytes and pin, but serve a substituted
        # document under the same artifact identity: the byte pin must refuse it.
        approval_raw, approval_zip, authorization = original
        self.approval_raw, self.approval_zip = approval_raw, approval_zip
        self.authorization = authorization
        substituted = json.loads(approval_raw)
        substituted["target"] = "aarch64-unknown-linux-gnu"
        substituted_zip = zip_bytes({"approval.json": encode(substituted)})
        self.artifacts[APPROVAL_ARTIFACT] = self.record(
            APPROVAL_ARTIFACT, APPROVAL_NAME, substituted_zip,
            run_id=5001, head_sha="9" * 40,
        )
        self.write_control([deepcopy(self.authorization)])
        self.install_reader()
        self.assert_refused(self.authorized_environment())


class AcquisitionAcceptanceTests(ConsumerFixture):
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

    def test_authorized_synthetic_acquisition_uses_only_pinned_by_id_inputs(self):
        calls = []
        with patch.object(
            producer, "produce_from_verified_payload", side_effect=self.fake_producer(calls),
        ):
            result = self.acquire()
        self.assertEqual(result["verified"], "true")
        self.assertEqual(len(calls), 1)
        arguments = calls[0]
        self.assertEqual(arguments["approval_sha256"], sha(self.approval_raw))
        self.assertEqual(arguments["payload_zip"].read_bytes(), self.archive)
        self.assertEqual(arguments["expected_binding"].read_bytes(), self.binding_raw)
        self.assertEqual(json.loads(arguments["verified_facts"].read_text()), self.facts)
        snapshot = arguments["auxiliary_snapshot"]
        self.assertEqual(
            {path.relative_to(snapshot).as_posix() for path in snapshot.rglob("*") if path.is_file()},
            set(self.auxiliary),
        )
        for name, content in self.auxiliary.items():
            self.assertEqual((snapshot / name).read_bytes(), content)
        values = {}
        for line in self.output.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            values[key] = value
        self.assertEqual(values["verified"], "true")
        self.assertEqual(values["tarball_sha256"], sha(Path(values["tarball"]).read_bytes()))
        self.assertEqual(Path(values["published"]), self.published())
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

    def test_publish_requires_upload_identity_and_readback(self):
        import linux_tarball_workflow as consumer

        calls = []
        with patch.object(
            producer, "produce_from_verified_payload", side_effect=self.fake_producer(calls),
        ):
            result = self.acquire()
        environment = self.environment(authorize=True) | {
            "INTCAD_LINUX_TAR_PUBLISHED": result["published"],
            "INTCAD_LINUX_TAR_TARBALL": result["tarball"],
            "INTCAD_LINUX_TAR_HANDOFF": result["handoff"],
            "INTCAD_LINUX_TAR_BINDING": result["binding"],
            "INTCAD_LINUX_TAR_TARBALL_SHA256": result["tarball_sha256"],
            "INTCAD_LINUX_TAR_UPLOAD_ARTIFACT_ID": "7001",
        }
        environment["INTCAD_LINUX_TAR_OUTPUT"] = str(self.directory / "publish.txt")
        values = consumer.publish_from_environment(environment)
        self.assertEqual(values["verified"], "true")
        self.assertEqual(values["tarball_sha256"], result["tarball_sha256"])

        for change in (
            {"INTCAD_LINUX_TAR_UPLOAD_ARTIFACT_ID": ""},
            {"INTCAD_LINUX_TAR_TARBALL_SHA256": sha(b"another tarball")},
            {"INTCAD_LINUX_TAR_HANDOFF": str(self.directory / "missing.json")},
        ):
            with self.subTest(change=change):
                broken = environment | change
                broken["INTCAD_LINUX_TAR_OUTPUT"] = str(self.directory / "broken.txt")
                with self.assertRaises(consumer.Refused):
                    consumer.publish_from_environment(broken)
                self.assertFalse(Path(broken["INTCAD_LINUX_TAR_OUTPUT"]).exists())


class JammyAuthorizedHandoffTests(ConsumerFixture):
    def require_jammy(self):
        if not all(
            Path(f"/usr/bin/{tool}").is_file()
            and sha(Path(f"/usr/bin/{tool}").read_bytes()) == digest
            for tool, digest in producer.JAMMY_TOOLS.items()
        ):
            self.skipTest("requires the previously measured Jammy image")

    def test_authorized_synthetic_handoff_uses_the_real_tar_producer(self):
        self.require_jammy()
        result = self.acquire()
        tarball = Path(result["tarball"])
        handoff = json.loads(Path(result["handoff"]).read_text(encoding="utf-8"))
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
                 "--expected-binding", result["binding"],
                 "--expected-sha256", result["tarball_sha256"],
                 "--handoff", result["handoff"], "--tarball", result["tarball"]],
                capture_output=True, text=True,
            )
            self.assertEqual(completed.returncode, 0, completed.stderr)


class RegisteredWorkflowContractTests(unittest.TestCase):
    def test_tar_consumer_waits_only_on_payload_and_protected_admission(self):
        self.assertIn("linux_tar_input", JOBS)
        self.assertEqual(needs("linux_tar_input"), ["linux_build_payload", "release_admission"])
        job = JOBS["linux_tar_input"]
        for token in (
            "needs.linux_build_payload.outputs.verified == 'true'",
            "needs.release_admission.outputs.approved == 'true'",
            "needs.linux_build_payload.outputs.run_id == github.run_id",
            "needs.linux_build_payload.outputs.run_attempt == github.run_attempt",
            "needs.linux_build_payload.outputs.binding_sha256 == needs.release_admission.outputs.binding_sha256",
            "needs.release_admission.outputs.artifact_id != ''",
            "needs.release_admission.outputs.artifact_digest != ''",
            "github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main'",
        ):
            with self.subTest(token=token):
                self.assertIn(token, job)
        for forbidden in ("windows", "macos", "linux_deb"):
            with self.subTest(forbidden=forbidden):
                self.assertNotIn(forbidden, job)
        self.assertNotIn("desktop_build_run.py", job)
        self.assertNotIn("cargo ", job)

    def test_one_linux_compile_and_no_new_registered_entry(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        self.assertEqual(text.count("scripts/desktop_build_run.py"), 1)
        self.assertEqual(text.count("jobs.build.outputs"), 5)
        self.assertNotIn("uses: ./.github/workflows/", text)
        self.assertNotIn("linux_deb", text)
        self.assertNotIn("pull_request:", text)
        self.assertNotIn("schedule:", text)
        draft = DRAFT.read_text(encoding="utf-8")
        self.assertIn("\non:\n  workflow_call:\n", draft)
        self.assertNotIn("workflow_dispatch", draft)

    def test_authorization_precedes_every_tool_and_artifact_download(self):
        job = JOBS["linux_tar_input"]
        self.assertLess(job.index("id: authorize"), job.index("id: provision_gh"))
        self.assertLess(job.index("id: provision_gh"), job.index("id: produce"))

    def test_tokens_are_scoped_to_the_single_by_id_acquisition_step(self):
        self.assertEqual(JOBS["linux_tar_input"].count("INTCAD_LINUX_TAR_GH_TOKEN"), 1)
        acquire = step_block(
            "linux_tar_input",
            "Acquire the exact approved bytes and produce the private tarball",
        )
        self.assertIn("INTCAD_LINUX_TAR_GH_TOKEN: ${{ github.token }}", acquire)
        for name in (
            "Select the owner-pinned tarball authorization",
            "Provision the pinned official GitHub CLI",
            "Confirm the uploaded tarball handoff before declaring it verified",
        ):
            with self.subTest(step=name):
                block = step_block("linux_tar_input", name)
                self.assertNotIn("github.token", block)
                self.assertNotIn("INTCAD_LINUX_TAR_GH_TOKEN", block)
                self.assertNotIn("secrets.", block)
        self.assertNotIn("secrets.", JOBS["linux_tar_input"])

    def test_workflow_passes_the_exact_protected_job_output_contract(self):
        acquire = step_block(
            "linux_tar_input",
            "Acquire the exact approved bytes and produce the private tarball",
        )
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
        self.assertIn(
            "          INTCAD_LINUX_TAR_GH_PATH: ${{ steps.provision_gh.outputs.path }}",
            acquire,
        )
        self.assertIn("INTCAD_LINUX_TAR_AUTHORIZATIONS: control/.github/release-drafts/"
                      "linux_tarball_approvals.json", acquire)
        self.assertIn("steps.authorize.outputs.guard", acquire)

    def test_release_admission_exposes_the_authoritative_upload_artifact(self):
        job = JOBS["release_admission"]
        self.assertIn("artifact_id: ${{ steps.upload.outputs.artifact-id }}", job)
        self.assertIn("artifact_digest: ${{ steps.upload.outputs.artifact-digest }}", job)
        upload = step_block("release_admission", "Upload only the private release admission")
        self.assertIn("        id: upload\n", upload)

    def test_tar_command_uses_the_registered_consumer_entrypoint(self):
        for name in (
            "Select the owner-pinned tarball authorization",
            "Acquire the exact approved bytes and produce the private tarball",
            "Confirm the uploaded tarball handoff before declaring it verified",
        ):
            with self.subTest(step=name):
                block = step_block("linux_tar_input", name)
                self.assertIn("control/.github/release-drafts/linux_tarball_workflow.py", block)
        self.assertIn("linux_tarball_workflow.py authorize",
                      step_block("linux_tar_input", "Select the owner-pinned tarball authorization"))
        self.assertIn("linux_tarball_workflow.py acquire",
                      step_block("linux_tar_input",
                                 "Acquire the exact approved bytes and produce the private tarball"))
        self.assertIn("linux_tarball_workflow.py publish",
                      step_block("linux_tar_input",
                                 "Confirm the uploaded tarball handoff before declaring it verified"))


if __name__ == "__main__":
    unittest.main(verbosity=2)
