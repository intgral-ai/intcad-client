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
import package_assemble
import package_inputs
import package_inputs_workflow as inputs_workflow
import package_tools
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
INPUTS_ARTIFACT = 6201
PAYLOAD_ARTIFACT = 6401
UPLOAD_ARTIFACT = 6501
INPUTS_NAME = "intcad-package-inputs-linux"
ADMISSION_NAME = "intcad-release-admission"
EXPIRES = "2099-01-01T00:00:00Z"
PINS_ENV = "INTCAD_LINUX_TAR_INPUT_PINS"
LOCK_NAME = "package_tools.lock.json"
FORMAT_KINDS = {
    "tar.gz": "tar", "tar": "tar",
    "deb": "deb", "rpm": "rpm", "appimage": "appimage",
}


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


def gate_conditions(job):
    """Return every condition of a block ``if: >-`` gate, in order."""
    match = re.search(r"^    if: >-\n((?:      .+\n)+)", JOBS[job], re.M)
    if match is None:
        raise AssertionError(f"{job} has no block gate")
    conditions = []
    for line in match.group(1).splitlines():
        condition = line.strip()
        if condition.endswith(" &&"):
            condition = condition[:-2].strip()
        conditions.append(condition)
    return tuple(conditions)


def read_output_for(case, environment):
    values = {}
    output = Path(environment["INTCAD_LINUX_TAR_OUTPUT"])
    if output.exists():
        for line in output.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            values[key] = value
    return values


class ConsumerFixture(unittest.TestCase):
    """Synthetic same-run payload, admission, 7.4b pins and outer upload."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.root = self.directory / "runner"
        self.root.mkdir()
        self.policy = self.directory / "linux_tarball_policy.json"
        self.tool_lock_raw = Path(__file__).with_name(LOCK_NAME).read_bytes()
        (self.directory / LOCK_NAME).write_bytes(self.tool_lock_raw)
        self.tools_lock = package_tools.load_tool_lock(
            self.directory / LOCK_NAME)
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
        self.predicted_tarball_sha = sha(b"predicted tarball")
        self.arch_tool_raw = b"fixture arch zstd\n"
        self.format_approvals = {}
        self.format_approval_raws = {}
        self.format_approval_zips = {}
        for kind in inputs_workflow.LINUX_FORMATS:
            if kind == "tar":
                document = self.approval
            elif kind == "arch":
                document = {
                    "format": "arch",
                    "bindingSha256": sha(self.binding_raw),
                    "tarballSha256": self.predicted_tarball_sha,
                    "tools": {"zstd": sha(self.arch_tool_raw)},
                    "dependencies": ["glibc"],
                }
            else:
                document = deepcopy(self.approval)
                document["kind"] = f"intcad-client-linux-{kind}-approval"
                document["scope"] = f"private-linux-{kind}"
                document["format"] = kind
                document["tools"] = {
                    name: sha(f"fixture tool {kind} {name}".encode())
                    for name in sorted(producer.FORMAT_TOOLS[kind])
                }
            raw = encode(document)
            self.format_approvals[kind] = document
            self.format_approval_raws[kind] = raw
            members = {"approval.json": raw}
            if kind == "arch":
                members["zstd"] = self.arch_tool_raw
            elif kind in producer.FORMAT_TOOLS:
                for name in producer.FORMAT_TOOLS[kind]:
                    content = f"fixture tool {kind} {name}".encode()
                    members[name] = content
                    if document["tools"][name] != sha(content):
                        raise AssertionError("fixture tool digest mismatch")
            self.format_approval_zips[kind] = zip_bytes(members)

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
        self.outer_members = {}
        for kind in inputs_workflow.LINUX_FORMATS:
            approval_member = f"approval-{kind}.zip"
            self.outer_members[approval_member] = self.format_approval_zips[kind]
            keys = (("toolchain",) if kind == "arch"
                    else inputs_workflow.LINUX_EVIDENCE_KEYS)
            for key in keys:
                self.outer_members[f"evidence-{kind}-{key}.json"] = encode(
                    {"fixture": f"evidence-{kind}-{key}"})
            if kind != "arch":
                self.outer_members[f"inventory-{kind}.json"] = encode(
                    {"fixture": f"inventory-{kind}"})
        self.outer_members[inputs_workflow.AUXILIARY_MEMBER] = self.auxiliary_zip
        self.assert_same_set(
            set(self.outer_members), inputs_workflow.member_set("linux"))
        self.outer_zip = zip_bytes(self.outer_members)
        self.artifacts = {
            ADMISSION_ARTIFACT: self.record(
                ADMISSION_ARTIFACT, ADMISSION_NAME, self.admission_zip,
                run_id=RUN_ID, head_sha=WORKFLOW_SHA,
            ),
            PAYLOAD_ARTIFACT: self.record(
                PAYLOAD_ARTIFACT, payload.ARTIFACT_NAME, self.archive,
                run_id=RUN_ID, head_sha=WORKFLOW_SHA,
            ),
            INPUTS_ARTIFACT: self.record(
                INPUTS_ARTIFACT, INPUTS_NAME, self.outer_zip,
                run_id=RUN_ID, head_sha=WORKFLOW_SHA,
            ),
        }
        self.write_policy(enabled=True)
        self.pins_text, self.pins = self.make_pins()
        self.install_reader()

    @staticmethod
    def assert_same_set(left, right):
        if set(left) != set(right):
            raise AssertionError((sorted(left), sorted(right)))

    def make_pins(self):
        members = {name: sha(content)
                   for name, content in self.outer_members.items()}
        approval_artifacts = {
            "tar": "intcad-client-linux-tarball-approval",
            "deb": "intcad-linux-deb-approval",
            "rpm": "intcad-linux-rpm-approval",
            "appimage": "intcad-linux-appimage-approval",
            "arch": "intcad-arch-approval",
        }
        formats = {}
        for kind in inputs_workflow.LINUX_FORMATS:
            member = inputs_workflow.approval_member(kind)
            keys = (("toolchain",) if kind == "arch"
                    else inputs_workflow.LINUX_EVIDENCE_KEYS)
            record = {
                "approvalMember": member,
                "approvalArchiveSha256": members[member],
                "approvalSha256": sha(self.format_approval_raws[kind]),
                "approvalArtifact": approval_artifacts[kind],
                "evidence": {},
            }
            for key in keys:
                evidence_member = inputs_workflow.evidence_member(kind, key)
                record["evidence"][key] = {
                    "member": evidence_member,
                    "sha256": members[evidence_member],
                }
            if kind != "arch":
                inventory_member = inputs_workflow.inventory_member(kind)
                record["inventory"] = {
                    "member": inventory_member,
                    "sha256": members[inventory_member],
                }
            formats[kind] = record
        artifact_pins = {
            "admission": {
                "name": ADMISSION_NAME, "artifactId": ADMISSION_ARTIFACT,
                "digest": sha(self.admission_zip),
                "size": len(self.admission_zip),
            },
            "payload": {
                "name": payload.ARTIFACT_NAME, "artifactId": PAYLOAD_ARTIFACT,
                "digest": sha(self.archive), "size": len(self.archive),
            },
            "receipt": {
                "name": "intcad-desktop-build-jammy-x86_64-upload-receipt",
                "artifactId": 6402, "digest": sha(b"receipt"), "size": 1,
            },
            "agentTree": {
                "name": "intcad-agent-tree-linux-x64",
                "artifactId": 6403, "digest": sha(b"agent tree"), "size": 1,
            },
        }
        version = self.binding["version"]
        handoff = {
            "schemaVersion": 1,
            "kind": inputs_workflow.PLACEHOLDER,
            "lane": "linux",
            "run": {"id": RUN_ID, "attempt": 1,
                    "workflowSha": WORKFLOW_SHA},
            "version": version,
            "bindingSha256": sha(self.binding_raw),
            "source": {
                "revision": SOURCE_REVISION, "tree": SOURCE_TREE,
                "lockSha256": self.binding["lockSha256"],
            },
            "sourceDateEpoch": "1797316305",
            "toolLockSha256": sha(self.tool_lock_raw),
            "artifactName": INPUTS_NAME,
            "artifacts": artifact_pins,
            "agent": {
                "lane": "linux",
                "platform": package_assemble.LANE_PLATFORMS["linux"][0],
                "target": TARGET,
                "treeSha256": sha(b"agent tree"),
                "recordSha256": sha(b"agent record"),
            },
            "members": members,
            "formats": formats,
            "stage": {
                "identity": sha(b"device stage identity"),
                "auxiliaryMember": inputs_workflow.AUXILIARY_MEMBER,
                "auxiliarySha256": members[inputs_workflow.AUXILIARY_MEMBER],
                "predictedTarball": {
                    "name": f"intcad-{version}-linux-x86_64.tar.gz",
                    "sha256": self.predicted_tarball_sha,
                    "bytes": 100,
                },
            },
        }
        inputs_workflow._validate_handoff(handoff, "linux")
        document = {
            key: value for key, value in handoff.items()
            if key not in ("artifactName",)
        }
        document["kind"] = inputs_workflow.PINS_KIND
        document["upload"] = {
            "artifactName": INPUTS_NAME,
            "artifactId": INPUTS_ARTIFACT,
            "digest": sha(self.outer_zip),
        }
        text = json.dumps(document, sort_keys=True, separators=(",", ":"))
        inputs_workflow.parse_input_pins(
            text, "linux",
            {"run_id": RUN_ID, "attempt": 1,
             "workflow_sha": WORKFLOW_SHA},
            self.tools_lock)
        return text, json.loads(text)

    def selection_pin(self, kind="tar"):
        pins = self.pins
        return {
            "lane": "linux",
            "bindingSha256": pins["bindingSha256"],
            "run": pins["run"],
            "version": pins["version"],
            "source": pins["source"],
            "sourceDateEpoch": pins["sourceDateEpoch"],
            "toolLockSha256": pins["toolLockSha256"],
            "upload": pins["upload"],
            "members": pins["members"],
            "format": kind,
            "approval": pins["formats"][kind],
            "auxiliary": {
                "member": pins["stage"]["auxiliaryMember"],
                "sha256": pins["stage"]["auxiliarySha256"],
            },
        }

    def pins_with(self, mutate):
        document = deepcopy(self.pins)
        mutate(document)
        return json.dumps(document, sort_keys=True, separators=(",", ":"))

    def record(self, artifact_id, name, archive, *, run_id, head_sha,
               expires_at=EXPIRES):
        return {
            "id": artifact_id, "name": name, "expired": False,
            "expires_at": expires_at,
            "size_in_bytes": len(archive), "digest": sha(archive),
            "workflow_run": {
                "id": run_id, "repository_id": REPOSITORY_ID,
                "head_repository_id": REPOSITORY_ID,
                "head_branch": "main", "head_sha": head_sha,
            },
        }

    def write_policy(self, *, enabled, schema=2, **changes):
        document = {
            "schemaVersion": schema,
            "kind": consumer.POLICY_KIND,
            "enabled": enabled,
        }
        document.update(changes)
        self.policy.write_bytes(encode(document))

    @staticmethod
    def metadata_route(artifact_id):
        return f"repos/{payload.REPOSITORY}/actions/artifacts/{artifact_id}"

    @staticmethod
    def zip_route(artifact_id):
        return (f"repos/{payload.REPOSITORY}/actions/artifacts/"
                f"{artifact_id}/zip")

    @staticmethod
    def listing_route(page=1):
        return (f"repos/{payload.REPOSITORY}/actions/runs/{RUN_ID}/artifacts"
                f"?per_page=100&page={page}")

    def install_reader(self, extra=None):
        self.reader_log = self.directory / "reader.log"
        self.reader = self.directory / "fixture-gh"
        responses = {
            self.listing_route(): encode({
                "total_count": len(self.artifacts),
                "artifacts": list(self.artifacts.values()),
            }),
        }
        for artifact_id, record in self.artifacts.items():
            responses[self.metadata_route(artifact_id)] = encode(record)
        responses[self.zip_route(ADMISSION_ARTIFACT)] = self.admission_zip
        responses[self.zip_route(PAYLOAD_ARTIFACT)] = self.archive
        responses[self.zip_route(INPUTS_ARTIFACT)] = self.outer_zip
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

    def environment(self, *, output=None, guard=None, pins=None, **changes):
        environment = {
            "INTCAD_LINUX_TAR_POLICY": str(self.policy),
            PINS_ENV: self.pins_text if pins is None else pins,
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

    def authorize(self, environment=None, *, format_name=TARBALL_FORMAT):
        if environment is None:
            environment = self.environment()
            environment["INTCAD_LINUX_TAR_OUTPUT"] = str(self.authorization_output)
        with patch.dict(os.environ, environment, clear=True):
            status = consumer.main(["authorize", "--format", format_name])
        values = {}
        output = Path(environment["INTCAD_LINUX_TAR_OUTPUT"])
        if output.exists():
            for line in output.read_text(encoding="utf-8").splitlines():
                key, _, value = line.partition("=")
                values[key] = value
        return status, values

    def authorized_environment(self, pins=None, *, format_name=TARBALL_FORMAT,
                               **changes):
        import shutil

        work = self.root / consumer.WORK_NAME
        if work.exists():
            shutil.rmtree(work)
        self.authorization_output.unlink(missing_ok=True)
        environment = self.environment(pins=pins)
        environment["INTCAD_LINUX_TAR_OUTPUT"] = str(self.authorization_output)
        status, values = self.authorize(environment, format_name=format_name)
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

    def successful_acquisition(self, *, format_name=TARBALL_FORMAT):
        environment = self.authorized_environment(format_name=format_name)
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
        self.artifacts[route_id] = record
        extra = {
            self.metadata_route(route_id): encode(record),
            self.zip_route(route_id): archive,
        }
        self.install_reader(extra=extra)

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
    def test_checked_in_policy_is_schema_two_disabled_without_environment(self):
        document = json.loads(POLICY.read_text(encoding="utf-8"))
        self.assertEqual(document, {
            "schemaVersion": 2,
            "kind": "intcad-client-linux-tarball-policy",
            "enabled": False,
        })
        self.assertNotIn("environment", document)
        text = POLICY.read_text(encoding="utf-8")
        for forbidden in ("artifactId", "sha256", "runId",
                          '"approval":', '"auxiliary":', "environment"):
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

    def test_schema_one_and_malformed_policy_fail_closed(self):
        cases = {
            "schema 1": {
                "schemaVersion": 1, "kind": consumer.POLICY_KIND,
                "enabled": True,
            },
            "schema 1 environment": {
                "schemaVersion": 1, "kind": consumer.POLICY_KIND,
                "enabled": True,
                "environment": "old-approved-environment",
            },
            "schema bool": {
                "schemaVersion": True, "kind": consumer.POLICY_KIND,
                "enabled": True,
            },
            "schema float": {
                "schemaVersion": 2.0, "kind": consumer.POLICY_KIND,
                "enabled": True,
            },
            "schema str": {
                "schemaVersion": "2", "kind": consumer.POLICY_KIND,
                "enabled": True,
            },
            "environment extra": {
                "schemaVersion": 2, "kind": consumer.POLICY_KIND,
                "enabled": True, "environment": "another-environment",
            },
            "enabled string": {
                "schemaVersion": 2, "kind": consumer.POLICY_KIND,
                "enabled": "false",
            },
            "extra": {
                "schemaVersion": 2, "kind": consumer.POLICY_KIND,
                "enabled": True, "extra": True,
            },
            "kind other": {
                "schemaVersion": 2, "kind": "other", "enabled": True,
            },
        }
        for label, document in cases.items():
            with self.subTest(label=label):
                self.policy.write_bytes(encode(document))
                self.output.unlink(missing_ok=True)
                with patch.dict(os.environ, self.policy_environment(), clear=True):
                    status = consumer.main(["policy"])
                self.assertEqual(status, 1)
                self.assertFalse(self.output.exists())


class AuthorizationTests(ConsumerFixture):
    def test_absent_or_malformed_pins_holds_without_downloads_or_output(self):
        cases = (None, "", "not-json", self.pins_text + " ",
                 json.dumps(self.pins | {"extra": True}))
        for pins in cases:
            with self.subTest(pins=pins):
                environment = self.environment()
                environment["INTCAD_LINUX_TAR_OUTPUT"] = str(
                    self.authorization_output)
                if pins is None:
                    environment.pop(PINS_ENV)
                else:
                    environment[PINS_ENV] = pins
                status, values = self.authorize(environment)
                self.assertIn(status, (1, 78))
                self.assertEqual(values, {})
                self.assertEqual(self.requests(), [])
                self.assertFalse(self.authorization_output.exists())

    def test_disabled_policy_holds_even_with_valid_pins(self):
        self.write_policy(enabled=False)
        status, values = self.authorize()
        self.assertEqual(status, 78)
        self.assertEqual(values, {})
        self.assertEqual(self.requests(), [])

    def test_pins_must_bind_this_exact_attempt_workflow_and_binding(self):
        mutations = {
            "run id": lambda d: d["run"].__setitem__("id", RUN_ID + 1),
            "run attempt": lambda d: d["run"].__setitem__("attempt", 2),
            "workflow": lambda d: d["run"].__setitem__(
                "workflowSha", "d" * 40),
            "binding": lambda d: d.__setitem__(
                "bindingSha256", sha(b"another binding")),
            "lane": lambda d: d.__setitem__("lane", "msi"),
            "kind": lambda d: d.__setitem__(
                "kind", inputs_workflow.PLACEHOLDER),
            "schema": lambda d: d.__setitem__("schemaVersion", 2),
            "upload name": lambda d: d["upload"].__setitem__(
                "artifactName", "intcad-package-inputs-msi"),
            "upload id": lambda d: d["upload"].__setitem__("artifactId", 0),
            "upload digest": lambda d: d["upload"].__setitem__(
                "digest", "0" * 64),
            "tool lock": lambda d: d.__setitem__(
                "toolLockSha256", sha(b"another tool lock")),
            "member digest": lambda d: d["members"].__setitem__(
                "auxiliary.zip", "not-a-digest"),
            "stage auxiliary": lambda d: d["stage"].__setitem__(
                "auxiliarySha256", sha(b"another auxiliary")),
            "approval record": lambda d: d["formats"]["tar"].__setitem__(
                "approvalSha256", "bad"),
        }
        for label, mutate in mutations.items():
            with self.subTest(label=label):
                self.setUp()
                pins = self.pins_with(mutate)
                environment = self.environment(pins=pins)
                environment["INTCAD_LINUX_TAR_OUTPUT"] = str(
                    self.authorization_output)
                status, values = self.authorize(environment)
                self.assertIn(status, (1, 78))
                self.assertEqual(values, {})
                self.assertEqual(self.requests(), [])
                self.assertFalse(self.authorization_output.exists())

    def test_pins_binding_differs_from_release_binding_refused(self):
        environment = self.environment()
        environment["INTCAD_LINUX_TAR_OUTPUT"] = str(
            self.authorization_output)
        environment["RELEASE_BINDING_SHA256"] = sha(b"another release binding")
        status, values = self.authorize(environment)
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertEqual(self.requests(), [])
        self.assertFalse(self.authorization_output.exists())

    def test_selection_keeps_policy_digest_and_selects_format_and_auxiliary(self):
        for format_name, kind in (("tar.gz", "tar"), ("deb", "deb"),
                                  ("rpm", "rpm"), ("appimage", "appimage")):
            with self.subTest(format_name=format_name):
                self.setUp()
                environment = self.environment()
                environment["INTCAD_LINUX_TAR_OUTPUT"] = str(
                    self.authorization_output)
                status, values = self.authorize(
                    environment, format_name=format_name)
                self.assertEqual(status, 0)
                guard = Path(values["guard"])
                selection = json.loads(guard.read_text(encoding="utf-8"))
                self.assertEqual(set(selection), {
                    "schemaVersion", "kind", "policySha256",
                    "bindingSha256", "pinsSha256", "pin",
                })
                self.assertEqual(selection["schemaVersion"], 1)
                self.assertEqual(selection["kind"], consumer.SELECTION_KIND)
                self.assertEqual(selection["policySha256"],
                                 sha(self.policy.read_bytes()))
                self.assertEqual(selection["bindingSha256"],
                                 sha(self.binding_raw))
                self.assertEqual(selection["pinsSha256"],
                                 sha(self.pins_text.encode()))
                self.assertEqual(selection["pin"],
                                 self.selection_pin(kind))
                self.assertEqual(selection["pin"]["approval"],
                                 self.pins["formats"][kind])
                self.assertEqual(selection["pin"]["auxiliary"], {
                    "member": "auxiliary.zip",
                    "sha256": self.pins["stage"]["auxiliarySha256"],
                })
                self.assertEqual(guard.stat().st_mode & 0o777, 0o600)
                self.assertEqual(self.requests(), [])
                self.assertNotIn(TOKEN, self.authorization_output.read_text(
                    encoding="utf-8"))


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

    def test_outer_upload_identity_digest_and_name_are_checked(self):
        # Wrong upload ID or digest in the pins passes strict pins parsing but
        # is refused by verify_input_upload against the live listing.
        for label, mutate in (
            ("upload id", lambda d: d["upload"].__setitem__(
                "artifactId", INPUTS_ARTIFACT + 1)),
            ("upload digest", lambda d: d["upload"].__setitem__(
                "digest", sha(b"another outer upload"))),
        ):
            with self.subTest(label=label):
                self.setUp()
                environment = self.authorized_environment(
                    pins=self.pins_with(mutate))
                self.assert_refused(environment)

        # Same name replaced by another artifact ID.
        with self.subTest(label="substituted ID"):
            self.setUp()
            original = dict(self.artifacts[INPUTS_ARTIFACT])
            self.artifacts[INPUTS_ARTIFACT] = self.record(
                INPUTS_ARTIFACT + 100, INPUTS_NAME, self.outer_zip,
                run_id=RUN_ID, head_sha=WORKFLOW_SHA)
            self.install_reader()
            self.assert_refused(self.authorized_environment())
            self.artifacts[INPUTS_ARTIFACT] = original
            self.install_reader()

        # Outer artifact substituted/renamed under another name.
        with self.subTest(label="substituted name"):
            self.setUp()
            original = dict(self.artifacts[INPUTS_ARTIFACT])
            self.artifacts[INPUTS_ARTIFACT] = self.record(
                INPUTS_ARTIFACT, "other-inputs-upload", self.outer_zip,
                run_id=RUN_ID, head_sha=WORKFLOW_SHA)
            self.install_reader()
            self.assert_refused(self.authorized_environment())
            self.artifacts[INPUTS_ARTIFACT] = original
            self.install_reader()

        # Absent outer upload.
        with self.subTest(label="absent upload"):
            self.setUp()
            self.artifacts.pop(INPUTS_ARTIFACT)
            self.install_reader()
            self.assert_refused(self.authorized_environment())

    def test_inner_approval_auxiliary_digests_and_member_sets_are_checked(self):
        mutations = {
            "approval json digest": lambda d: d["formats"]["tar"].__setitem__(
                "approvalSha256", sha(b"another approval")),
            "approval archive digest": lambda d: (
                d["formats"]["tar"].__setitem__(
                    "approvalArchiveSha256", sha(b"another approval archive")),
                d["members"].__setitem__(
                    "approval-tar.zip", sha(b"another approval archive"))),
            "auxiliary digest": lambda d: (
                d["stage"].__setitem__(
                    "auxiliarySha256", sha(b"another auxiliary")),
                d["members"].__setitem__(
                    "auxiliary.zip", sha(b"another auxiliary"))),
        }
        for label, mutate in mutations.items():
            with self.subTest(label=label):
                self.setUp()
                environment = self.authorized_environment(
                    pins=self.pins_with(mutate))
                self.assert_refused(environment)

        for label, members in (
            ("missing member",
             {name: value for name, value in self.outer_members.items()
              if name != "evidence-tar-toolchain.json"}),
            ("extra member", self.outer_members | {"extra.json": b"{}"}),
        ):
            with self.subTest(label=label):
                self.setUp()
                outer = zip_bytes(members)
                self.outer_members = members
                self.outer_zip = outer
                self.artifacts[INPUTS_ARTIFACT] = self.record(
                    INPUTS_ARTIFACT, INPUTS_NAME, outer, run_id=RUN_ID,
                    head_sha=WORKFLOW_SHA)
                self.install_reader()
                pins = self.pins_with(lambda d: d["upload"].__setitem__(
                    "digest", sha(outer)))
                environment = self.authorized_environment(pins=pins)
                self.assert_refused(environment)

    def test_changed_or_unavailable_artifact_bytes_fail_without_output(self):
        environment = self.authorized_environment()
        changed = bytearray(self.archive)
        changed[-1] ^= 1
        self.responses[self.zip_route(PAYLOAD_ARTIFACT)] = bytes(changed)
        self.install_responses(self.responses)
        self.assert_refused(environment)

        self.responses[self.zip_route(PAYLOAD_ARTIFACT)] = self.archive
        self.responses.pop(self.metadata_route(PAYLOAD_ARTIFACT))
        self.install_responses(self.responses)
        self.assert_refused(self.authorized_environment())

        self.setUp()
        environment = self.authorized_environment()
        changed_outer = bytearray(self.outer_zip)
        changed_outer[-1] ^= 1
        self.responses[self.zip_route(INPUTS_ARTIFACT)] = bytes(changed_outer)
        self.install_responses(self.responses)
        self.assert_refused(environment)

    def test_missing_or_wrong_selection_format_and_policy_fails(self):
        environment = self.authorized_environment(format_name="deb")
        status, values = self.acquire(environment)
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        # The selection's own policy digest is checked again at acquisition.
        self.setUp()
        environment = self.authorized_environment()
        guard = Path(environment["INTCAD_LINUX_TAR_GUARD"])
        selection = json.loads(guard.read_text(encoding="utf-8"))
        selection["policySha256"] = sha(b"another policy")
        guard.write_bytes(encode(selection))
        status, values = self.acquire(environment)
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        # Disabled policy refuses even with an existing valid selection.
        self.setUp()
        environment = self.authorized_environment()
        self.write_policy(enabled=False)
        status, values = self.acquire(environment)
        self.assertIn(status, (1, 78))
        self.assertEqual(values, {})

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
        self.assertEqual(manifest["pin"], self.selection_pin("tar"))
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
            self.metadata_route(ADMISSION_ARTIFACT),
            self.zip_route(ADMISSION_ARTIFACT),
            self.listing_route(),
            self.metadata_route(INPUTS_ARTIFACT),
            self.zip_route(INPUTS_ARTIFACT),
            self.metadata_route(PAYLOAD_ARTIFACT),
            self.zip_route(PAYLOAD_ARTIFACT),
        ])
        for value in values.values():
            self.assertNotIn(TOKEN, value)

    def test_outer_archive_modes_and_compression_do_not_change_inner_bytes(self):
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=ZIP_STORED) as archive:
            for name in sorted(self.outer_members):
                info = ZipInfo(name)
                info.compress_type = ZIP_STORED
                info.external_attr = 0o700 << 16
                archive.writestr(info, self.outer_members[name])
        outer = buffer.getvalue()
        self.outer_zip = outer
        self.artifacts[INPUTS_ARTIFACT] = self.record(
            INPUTS_ARTIFACT, INPUTS_NAME, outer, run_id=RUN_ID,
            head_sha=WORKFLOW_SHA)
        self.install_reader()
        pins = self.pins_with(lambda d: d["upload"].__setitem__(
            "digest", sha(outer)))
        environment = self.authorized_environment(pins=pins)
        status, values = self.acquire(environment)
        self.assertEqual(status, 0)
        manifest = json.loads(Path(values["manifest"]).read_text(encoding="utf-8"))
        self.assertEqual(
            Path(manifest["approval"]["path"]).read_bytes(), self.approval_raw)
        auxiliary = Path(manifest["auxiliary"]["path"])
        for name, content in self.auxiliary.items():
            path = auxiliary / name
            self.assertEqual(path.read_bytes(), content)
            self.assertEqual(
                stat.S_IMODE(path.lstat().st_mode),
                int(tarball_fixture.AUX_FILES[name], 8))

    def test_each_format_selects_and_acquires_its_own_approval_member(self):
        for format_name, kind in (("deb", "deb"), ("rpm", "rpm"),
                                  ("appimage", "appimage")):
            with self.subTest(format_name=format_name):
                self.setUp()
                environment = self.authorized_environment(
                    format_name=format_name)
                consumer.acquire_from_environment(
                    environment, format_name=format_name)
                values = read_output_for(self, environment)
                manifest = json.loads(
                    Path(values["manifest"]).read_text(encoding="utf-8"))
                self.assertEqual(manifest["pin"]["format"], kind)
                self.assertEqual(manifest["pin"]["approval"],
                                 self.pins["formats"][kind])
                self.assertEqual(
                    Path(manifest["approval"]["path"]).read_bytes(),
                    self.format_approval_raws[kind])
                self.assertEqual(
                    Path(manifest["payload"]["path"]).read_bytes(),
                    self.archive)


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

    def test_deb_stage_uses_the_selected_format_approval_and_sha(self):
        import linux_deb_workflow

        environment = self.authorized_environment(format_name="deb")
        consumer.acquire_from_environment(environment, format_name="deb")
        acquisition = read_output_for(self, environment)
        output = str(self.directory / "deb-stage.txt")
        stage_environment = self.environment() | {
            "INTCAD_LINUX_TAR_GUARD": environment["INTCAD_LINUX_TAR_GUARD"],
            "INTCAD_LINUX_TAR_ACQUISITION": acquisition["manifest"],
            "INTCAD_LINUX_TAR_OUTPUT": output,
        }
        calls = []

        def produce(**kwargs):
            calls.append(kwargs)
            result = kwargs["output"]
            result.mkdir(mode=0o700, parents=True)
            package = result / "intcad-0.1.4-linux-x86_64.deb"
            package.write_bytes(b"fixture deb")
            return package

        with patch.object(linux_deb_workflow.deb, "produce", side_effect=produce):
            linux_deb_workflow.stage(stage_environment, "deb")
        self.assertEqual(len(calls), 1)
        arguments = calls[0]["inputs"]
        self.assertEqual(arguments["approval_sha256"],
                         sha(self.format_approval_raws["deb"]))
        self.assertEqual(arguments["approval_path"].read_bytes(),
                         self.format_approval_raws["deb"])
        values = read_output_for(self, stage_environment)
        self.assertEqual(values["sha256"], sha(b"fixture deb"))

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

    def test_consumer_cli_refusals_print_only_fixed_categories(self):
        sentinel = "intcad-tarball-sentinel-token"
        for mode, target in (
            ("policy", "policy_from_environment"),
            ("authorize", "authorize_from_environment"),
            ("acquire", "acquire_from_environment"),
            ("stage", "stage_from_environment"),
            ("readback", "readback_from_environment"),
        ):
            for error, expected_status, expected in (
                (consumer.Refused(f"{sentinel} {self.directory}"),
                 1, consumer.REFUSED),
                (producer.Refused(f"{sentinel} {self.directory}"),
                 1, consumer.REFUSED),
                (consumer.Held(f"{sentinel} {self.directory}"),
                 78, consumer.HELD_MESSAGE),
                (RuntimeError(f"{sentinel} {self.directory}"),
                 1, consumer.FAILED_MESSAGE),
            ):
                with self.subTest(mode=mode, error=type(error).__name__):
                    stdout, stderr = io.StringIO(), io.StringIO()
                    environment = self.environment()
                    with patch.object(consumer, target, side_effect=error), \
                            patch.dict(os.environ, environment, clear=True), \
                            redirect_stdout(stdout), redirect_stderr(stderr):
                        status = consumer.main([mode])
                    self.assertEqual(status, expected_status)
                    self.assertEqual(stdout.getvalue(), "")
                    self.assertEqual(stderr.getvalue().strip(), expected)
                    self.assertNotIn(sentinel, stderr.getvalue())
                    self.assertNotIn(str(self.directory), stderr.getvalue())
        for arguments in (
            ["-h"], ["--help"], ["bogus"], [], ["authorize", "--format", "x"],
            ["authorize", "--format", f"x{sentinel}"],
        ):
            with self.subTest(arguments=arguments):
                stdout, stderr = io.StringIO(), io.StringIO()
                with redirect_stdout(stdout), redirect_stderr(stderr):
                    status = consumer.main(arguments)
                self.assertEqual(status, 1)
                self.assertEqual(stdout.getvalue(), "")
                self.assertEqual(stderr.getvalue().strip(), consumer.REFUSED)
                self.assertNotIn(sentinel, stderr.getvalue())
                self.assertNotIn("usage", stderr.getvalue().lower())


class PayloadSizeBoundTests(unittest.TestCase):
    def test_upload_archive_bound_covers_real_tarball_and_deb_with_headroom(self):
        # Real rehearsal build sizes: tar.gz 232.6 MB, DEB 236.2 MB.
        self.assertGreaterEqual(consumer.MAX_UPLOAD_ARCHIVE_BYTES,
                                236_200_000 * 5 // 4)
        self.assertLessEqual(consumer.MAX_UPLOAD_ARCHIVE_BYTES,
                             2 * 1024 * 1024 * 1024)
        self.assertGreaterEqual(consumer.MAX_INSTALL_BYTES,
                                828_635_939 * 5 // 4)
        self.assertGreaterEqual(payload.MAX_ARCHIVE_BYTES,
                                283_584_920 * 5 // 4)
        self.assertGreaterEqual(consumer.MAX_PAYLOAD_ARCHIVE_BYTES,
                                149_518_199 * 5 // 4)

    def test_deb_readback_uses_the_shared_upload_bound(self):
        import linux_deb_workflow as deb

        source = Path(deb.__file__).read_text(encoding="utf-8")
        self.assertIn("intake.MAX_UPLOAD_ARCHIVE_BYTES", source)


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


class HashPathTests(unittest.TestCase):
    def test_hash_path_reuses_the_regular_single_link_guard(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            path = root / "bytes.bin"
            raw = b"synthetic tarball bytes\n"
            path.write_bytes(raw)
            self.assertEqual(consumer._hash_path(path), (len(raw), sha(raw)))
            link = root / "link.bin"
            link.symlink_to(path)
            with self.assertRaisesRegex(
                    consumer.Refused, "regular single-link file"):
                consumer._hash_path(link)
            hard = root / "hard.bin"
            os.link(path, hard)
            with self.assertRaisesRegex(
                    consumer.Refused, "regular single-link file"):
                consumer._hash_path(path)
            hard.unlink()
            before = os.lstat(path)

            class ReparseStat:
                st_mode = stat.S_IFREG | 0o644
                st_ino = before.st_ino
                st_dev = before.st_dev
                st_file_attributes = getattr(
                    stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0x400)

            with patch.object(producer.os, "lstat",
                              return_value=ReparseStat()):
                with self.assertRaisesRegex(
                        consumer.Refused, "regular single-link file"):
                    consumer._hash_path(path)


class RegisteredWorkflowContractTests(unittest.TestCase):
    AUTHORIZE_STEP = (
        "Select the same-run Linux inputs pins for this protected attempt")
    FOUR_JOBS = ("linux_tar_input", "linux_deb", "linux_rpm",
                 "linux_appimage")
    LINUX_CONSUMER_GATE = (
        '!cancelled()',
        "needs.linux_tar_policy.result == 'success'",
        "needs.linux_tar_policy.outputs.enabled == 'true'",
        "(github.event_name == 'workflow_dispatch' || github.event_name == 'workflow_call')",
        "(github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main' || github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/desktop-rehearsal.yml@refs/heads/main')",
        "github.repository == 'intgral-ai/intcad-client'",
        "github.repository_id == '1472230509'",
        "github.ref == 'refs/heads/main'",
        "github.ref_protected",
        "github.actor_id == '61653609'",
        "github.run_attempt == '1'",
        "(inputs.lane == '' || inputs.lane == 'linux')",
        "((needs.linux_build_payload.result == 'success'",
        "needs.reuse_payloads.result == 'skipped') || (needs.reuse_payloads.result == 'success'",
        "needs.linux_build_payload.result == 'skipped'))",
        "needs.release_admission.result == 'success'",
        "(needs.linux_build_payload.outputs.verified || needs.reuse_payloads.outputs.linux_verified) == 'true'",
        "needs.release_admission.outputs.approved == 'true'",
        '(needs.linux_build_payload.outputs.run_id || needs.reuse_payloads.outputs.linux_run_id) == github.run_id',
        '(needs.linux_build_payload.outputs.run_attempt || needs.reuse_payloads.outputs.linux_run_attempt) == github.run_attempt',
        'needs.release_admission.outputs.run_id == github.run_id',
        'needs.release_admission.outputs.run_attempt == github.run_attempt',
        '(needs.linux_build_payload.outputs.binding_sha256 || needs.reuse_payloads.outputs.linux_binding_sha256) == needs.release_admission.outputs.binding_sha256',
        '(needs.linux_build_payload.outputs.qualification_sha256 || needs.reuse_payloads.outputs.linux_qualification_sha256) == needs.release_admission.outputs.qualification_sha256',
        "(needs.linux_build_payload.outputs.artifact_id || needs.reuse_payloads.outputs.linux_artifact_id) != ''",
        "(needs.linux_build_payload.outputs.archive_sha256 || needs.reuse_payloads.outputs.linux_archive_sha256) != ''",
        "(needs.linux_build_payload.outputs.archive_bytes || needs.reuse_payloads.outputs.linux_archive_bytes) != ''",
        "(needs.linux_build_payload.outputs.inventory_sha256 || needs.reuse_payloads.outputs.linux_inventory_sha256) != ''",
        "(needs.linux_build_payload.outputs.inventory_bytes || needs.reuse_payloads.outputs.linux_inventory_bytes) != ''",
        "(needs.linux_build_payload.outputs.intcad_sha256 || needs.reuse_payloads.outputs.linux_intcad_sha256) != ''",
        "(needs.linux_build_payload.outputs.intcad_bytes || needs.reuse_payloads.outputs.linux_intcad_bytes) != ''",
        "(needs.linux_build_payload.outputs.intcad_cli_sha256 || needs.reuse_payloads.outputs.linux_intcad_cli_sha256) != ''",
        "(needs.linux_build_payload.outputs.intcad_cli_bytes || needs.reuse_payloads.outputs.linux_intcad_cli_bytes) != ''",
        "needs.release_admission.outputs.artifact_id != ''",
        "needs.release_admission.outputs.artifact_digest != ''",
        "needs.inputs_linux.result == 'success'",
        "needs.inputs_linux.outputs.pins != ''",
    )

    def assert_pins_and_gate(self, name):
        job = JOBS[name]
        self.assertIn("inputs_linux", needs(name))
        self.assertEqual(gate_conditions(name), self.LINUX_CONSUMER_GATE)
        for forbidden in (
            "environment:", "secrets.", "secrets[",
            "INTCAD_LINUX_TAR_ENVIRONMENT_SECRET",
            "INTCAD_LINUX_TAR_ENVIRONMENT_PIN", "INTCAD_LINUX_TAR_RUNTIME_PIN",
            "RUNTIME_PIN", "toJSON(needs)", "toJSON(job)",
        ):
            with self.subTest(job=name, forbidden=forbidden):
                self.assertNotIn(forbidden, job)
        self.assertEqual(job.count("needs.inputs_linux.outputs.pins"), 2, name)
        for line in job.splitlines():
            if "needs.inputs_linux.outputs.pins" in line:
                self.assertTrue(
                    re.fullmatch(
                        r"\s+INTCAD_LINUX_TAR_INPUT_PINS: "
                        r"\$\{\{ needs\.inputs_linux\.outputs\.pins \}\}",
                        line)
                    or re.fullmatch(
                        r"\s+needs\.inputs_linux\.outputs\.pins != ''(?: &&)?",
                        line),
                    line,
                )
        authorize = step_block(name, self.AUTHORIZE_STEP)
        self.assertIn(
            "          INTCAD_LINUX_TAR_INPUT_PINS: "
            "${{ needs.inputs_linux.outputs.pins }}", authorize)
        self.assertEqual(authorize.count("needs.inputs_linux.outputs.pins"), 1)
        self.assertNotIn("needs.inputs_linux.outputs.pins",
                         authorize.split("run:", 1)[1])
        self.assertNotIn("github.token", authorize)
        self.assertNotIn("INTCAD_LINUX_TAR_GH_TOKEN", authorize)

    def test_deb_reads_its_own_approved_inputs_after_the_shared_linux_build(self):
        job = JOBS["linux_deb"]
        self.assertEqual(needs("linux_deb"), [
            "linux_tar_policy", "linux_build_payload", "release_admission",
            "inputs_linux", "reuse_payloads",
        ])
        self.assert_pins_and_gate("linux_deb")
        self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", job)
        self.assertIn("needs.linux_build_payload.outputs.artifact_id", job)
        self.assertIn("needs.linux_build_payload.outputs.archive_sha256", job)
        self.assertIn("linux_tarball_workflow.py authorize --format deb", job)
        stage = step_block("linux_deb", "Produce and verify the private DEB")
        self.assertNotIn("github.token", stage)
        self.assertNotIn("cargo", job)
        self.assertNotIn("id-token:", job)

    def test_rpm_has_independent_same_run_inputs_and_uploaded_readback(self):
        job = JOBS["linux_rpm"]
        self.assertEqual(needs("linux_rpm"), [
            "linux_tar_policy", "linux_build_payload", "release_admission",
            "inputs_linux", "reuse_payloads",
        ])
        self.assert_pins_and_gate("linux_rpm")
        self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", job)
        self.assertIn("needs.linux_build_payload.outputs.artifact_id", job)
        self.assertIn("needs.linux_build_payload.outputs.archive_sha256", job)
        self.assertIn("linux_tarball_workflow.py authorize --format rpm", job)
        self.assertIn("RPM_ARTIFACT_ID: ${{ steps.upload.outputs.artifact-id }}", job)
        self.assertIn("readback --format rpm", job)
        self.assertNotIn("github.token", step_block("linux_rpm", "Produce and verify the private RPM"))
        self.assertNotIn("cargo", job)
        self.assertNotIn("id-token:", job)

    def test_appimage_needs_no_other_format_and_reads_back_by_id(self):
        job = JOBS["linux_appimage"]
        self.assertEqual(needs("linux_appimage"), [
            "linux_tar_policy", "linux_build_payload", "release_admission",
            "inputs_linux", "reuse_payloads",
        ])
        self.assert_pins_and_gate("linux_appimage")
        self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", job)
        self.assertIn("needs.linux_build_payload.outputs.artifact_id", job)
        self.assertIn("needs.linux_build_payload.outputs.archive_sha256", job)
        self.assertIn("linux_tarball_workflow.py authorize --format appimage", job)
        self.assertIn("APPIMAGE_ARTIFACT_ID: ${{ steps.upload.outputs.artifact-id }}", job)
        self.assertIn("readback --format appimage", job)
        stage = step_block("linux_appimage", "Produce and verify the private AppImage")
        self.assertNotIn("github.token", stage)
        self.assertNotIn("cargo", job)

    def test_appimage_zsync_follows_readback_and_keeps_the_token_out(self):
        job = JOBS["linux_appimage"]
        names = ("Read back the uploaded AppImage bytes by ID",
                 "Make and verify the AppImage .zsync",
                 "Upload only the private AppImage .zsync")
        positions = [job.index(f"      - name: {name}\n") for name in names]
        self.assertEqual(positions, sorted(positions))
        self.assertEqual(len(set(positions)), len(names))
        readback = step_block("linux_appimage", names[0])
        zsync = step_block("linux_appimage", names[1])
        upload = step_block("linux_appimage", names[2])
        self.assertIn("id: zsync\n", zsync)
        self.assertIn("if: steps.readback.outputs.verified == 'true'", zsync)
        self.assertIn("linux_deb_workflow.py zsync --format appimage", zsync)
        for env_line in (
            "          INTCAD_LINUX_TAR_POLICY: control/.github/release-drafts/linux_tarball_policy.json",
            "          APPIMAGE_PACKAGE_NAME: ${{ steps.stage.outputs.name }}",
            "          APPIMAGE_PACKAGE_SHA256: ${{ steps.stage.outputs.sha256 }}",
            "          APPIMAGE_PACKAGE_BYTES: ${{ steps.stage.outputs.bytes }}",
            "          APPIMAGE_SOURCE_DATE_EPOCH: ${{ needs.release_admission.outputs.source_date_epoch }}",
        ):
            self.assertIn(env_line, zsync)
        for forbidden in ("github.token", "INTCAD_LINUX_TAR_GH_TOKEN",
                          "INTCAD_LINUX_TAR_GH_PATH", "secrets.", "secrets[",
                          "needs.inputs_linux.outputs.pins"):
            self.assertNotIn(forbidden, zsync)
        self.assertNotIn("${{", zsync.split("run:", 1)[1])
        self.assertEqual(job.count("github.token"), 2)
        self.assertEqual(job.count("INTCAD_LINUX_TAR_GH_TOKEN"), 2)
        self.assertEqual(job.count("INTCAD_LINUX_TAR_GH_PATH"), 2)
        for token in ("github.token", "INTCAD_LINUX_TAR_GH_TOKEN",
                      "INTCAD_LINUX_TAR_GH_PATH"):
            self.assertIn(token, readback)
            self.assertNotIn(token, upload)
        self.assertIn("id: zsync_upload\n", upload)
        self.assertIn("uses: actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02", upload)
        self.assertIn(
            "name: ${{ format('{0}{1}', needs.release_admission.outputs.artifact_prefix, "
            "'intcad-linux-appimage-zsync') }}", upload)
        self.assertIn("path: ${{ steps.zsync.outputs.package }}", upload)
        self.assertIn(
            "retention-days: ${{ needs.release_admission.outputs.retention_90 }}",
            upload)
        self.assertIn("compression-level: 0", upload)
        self.assertIn("if-no-files-found: error", upload)
        for output in ("verified", "artifact_id", "archive_sha256",
                       "package_sha256", "package_bytes", "binding_sha256"):
            self.assertIn(f"      {output}:", job)
        self.assertIn("      zsync_artifact_id: ${{ steps.zsync_upload.outputs.artifact-id }}", job)
        self.assertIn(
            "      zsync_archive_sha256: ${{ format('sha256:{0}', "
            "steps.zsync_upload.outputs.artifact-digest) }}", job)
        self.assertIn("      zsync_sha256: ${{ steps.zsync.outputs.sha256 }}", job)
        self.assertEqual(gate_conditions("linux_appimage"), self.LINUX_CONSUMER_GATE)
        self.assertNotIn("environment:", job)
        self.assertNotIn("secrets.", job)
        self.assertNotIn("secrets[", job)

    def test_policy_job_is_default_closed_and_has_no_environment_or_secret(self):
        self.assertIn("linux_tar_policy", JOBS)
        policy = JOBS["linux_tar_policy"]
        self.assertNotIn("environment:", policy)
        for forbidden in ("secrets.", "secrets["):
            self.assertNotIn(forbidden, policy)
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

    def test_tar_job_uses_same_run_inputs_without_environment_or_secrets(self):
        job = JOBS["linux_tar_input"]
        self.assert_pins_and_gate("linux_tar_input")
        self.assertIn("needs.linux_tar_policy.outputs.enabled == 'true'", job)
        self.assertIn(
            "github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/"
            "desktop-release.yml@refs/heads/main'",
            job,
        )
        self.assertEqual(needs("linux_tar_input"), [
            "linux_tar_policy", "linux_build_payload", "release_admission",
            "inputs_linux", "reuse_payloads",
        ])
        self.assertIn("linux_tarball_workflow.py authorize\n", job)
        for forbidden in ("windows", "macos", "linux_deb"):
            with self.subTest(forbidden=forbidden):
                self.assertNotIn(forbidden, job)
        self.assertNotIn("desktop_build_run.py", job)
        self.assertNotIn("cargo ", job)
        # Output names stay unchanged for Arch and the old fan-out.
        for output in ("verified", "artifact_id", "archive_sha256",
                       "archive_bytes", "tarball_name", "tarball_sha256",
                       "tarball_bytes", "handoff_sha256", "handoff_bytes",
                       "binding_sha256", "workflow_sha", "run_id",
                       "run_attempt"):
            self.assertIn(f"      {output}:", job)

    def test_four_consumer_jobs_declare_no_environment_or_secrets(self):
        for job_name in self.FOUR_JOBS:
            with self.subTest(job=job_name):
                job = JOBS[job_name]
                self.assertNotIn("environment:", job)
                for forbidden in ("secrets.", "secrets["):
                    self.assertNotIn(forbidden, job)
                self.assertNotIn("INTCAD_LINUX_TAR_ENVIRONMENT_SECRET", job)
                self.assertNotIn("INTCAD_LINUX_TAR_ENVIRONMENT_PIN", job)
                self.assertNotIn("RUNTIME_PIN", job)
                self.assertIn("inputs_linux", needs(job_name))
                self.assertEqual(gate_conditions(job_name),
                                 self.LINUX_CONSUMER_GATE)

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

    def test_token_and_pins_boundaries_are_explicit(self):
        policy = step_block("linux_tar_policy", "Read the default-closed tarball policy")
        for forbidden in ("github.token", "INTCAD_LINUX_TAR_GH_TOKEN",
                          "secrets.", "secrets["):
            self.assertNotIn(forbidden, policy)

        job = JOBS["linux_tar_input"]
        self.assertEqual(job.count("INTCAD_LINUX_TAR_GH_TOKEN"), 2)
        authorize = step_block("linux_tar_input", self.AUTHORIZE_STEP)
        self.assertIn(
            "INTCAD_LINUX_TAR_INPUT_PINS: ${{ needs.inputs_linux.outputs.pins }}",
            authorize,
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
        self.assertNotIn("INTCAD_LINUX_TAR_INPUT_PINS", acquire)
        self.assertNotIn("INTCAD_LINUX_TAR_INPUT_PINS", stage)
        top = WORKFLOW.read_text(encoding="utf-8").split("\njobs:\n", 1)[0]
        self.assertNotIn("INTCAD_LINUX_TAR_INPUT_PINS", top)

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
                if source.startswith("needs.linux_build_payload.outputs."):
                    key = source.rsplit(".", 1)[1]
                    text = (f"${{{{ ({source} || needs.reuse_payloads.outputs."
                            f"linux_{key}) }}}}")
                else:
                    text = f"${{{{ {source} }}}}"
                self.assertIn(f"          {name}: {text}", acquire)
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
