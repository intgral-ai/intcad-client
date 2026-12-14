"""Offline contract for loading a waiting protected release run's inputs.

The fixtures are synthetic bytes in private temporary directories. No test
opens a network connection, reads a real credential, downloads a real
artifact, uploads a package or approves a release.
"""

import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from zipfile import ZIP_DEFLATED, ZipFile

import linux_build_payload as payload
import package_inputs
import test_linux_build_payload as linux_fixture


REPOSITORY_ID = payload.REPOSITORY_ID
RUN_ID = linux_fixture.RUN
WORKFLOW_SHA = linux_fixture.CONTROL
ENGINE_REVISION = linux_fixture.ENGINE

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

REQUIRED_JOBS = (
    "Admit approved Platform evidence for a release",
    "build",
    "Verify the one Linux build payload",
    "windows",
    "macos",
)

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


class FakeReader:
    """Serve fixed JSON and ZIP routes from memory; never touch the network."""

    def __init__(self, routes):
        self.routes = routes
        self.requests = []

    def fetch(self, path, limit):
        self.requests.append(path)
        return self.route(path, limit)

    def download(self, path, limit, sink):
        self.requests.append(path)
        sink.write(self.route(path, limit))

    def route(self, path, limit):
        raw = self.routes[path]
        if not 0 < len(raw) <= limit:
            raise AssertionError(f"route {path} ignores its limit")
        return raw


class ReleaseFixture(unittest.TestCase):
    """One waiting protected release run with exact, own artifacts."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.work = self.directory / "inputs"

        self.inventory_raw = linux_fixture.encode(linux_fixture.base_inventory())
        self.binaries = dict(linux_fixture.BINARIES)
        self.linux_archive = self.linux_zip()

        self.binding = {
            "repositoryId": REPOSITORY_ID, "workflowSha": WORKFLOW_SHA,
            "runId": RUN_ID, "runAttempt": 1,
            "version": payload.PRODUCT_VERSION,
            "sourceRef": "refs/heads/int1501/desktop-test-0.1.4",
            "sourceRevision": linux_fixture.SOURCE,
            "sourceTree": linux_fixture.TREE,
            "lockSha256": sha(linux_fixture.LOCK),
            "qualificationSha256": sha(b"synthetic qualification"),
            "contractSha256": sha(b"synthetic contract"),
        }
        self.binding_raw = encode(self.binding)
        self.admission = {
            "schemaVersion": 1, "kind": "intcad-client-release-admission",
            "repositoryId": REPOSITORY_ID, "runId": RUN_ID, "runAttempt": 1,
            "workflowSha": WORKFLOW_SHA,
            "bindingSha256": sha(self.binding_raw),
            "qualificationSha256": self.binding["qualificationSha256"],
            "engineRevision": ENGINE_REVISION,
            "source": {
                "ref": self.binding["sourceRef"],
                "revision": self.binding["sourceRevision"],
                "tree": self.binding["sourceTree"],
                "lockSha256": self.binding["lockSha256"],
            },
            "platform": {
                "workflowId": 1, "runId": 2, "gateJobId": 3,
                "artifactId": 4, "archiveSha256": sha(b"synthetic platform archive"),
            },
        }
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
            "id": RUN_ID, "path": ".github/workflows/desktop-release.yml",
            "event": "workflow_dispatch", "head_branch": "main",
            "head_sha": WORKFLOW_SHA, "run_attempt": 1,
            "status": "in_progress", "conclusion": None,
            "repository": {"id": REPOSITORY_ID},
            "head_repository": {"id": REPOSITORY_ID},
            "actor": {"id": payload.ACTOR_ID},
        }
        self.jobs = [
            {"name": name, "status": "completed", "conclusion": "success",
             "run_id": RUN_ID, "run_attempt": 1, "head_sha": WORKFLOW_SHA}
            for name in ("admit", *REQUIRED_JOBS)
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

    def linux_zip(self, binaries=None):
        binaries = self.binaries if binaries is None else binaries
        return archive({"intcad": binaries["intcad"],
                        "intcad-cli": binaries["intcad-cli"],
                        "inventory.json": self.inventory_raw})

    def admission_zip(self):
        return archive({"binding.json": self.binding_raw,
                        "admission.json": encode(self.admission)})

    def record(self, artifact_id, name, content, *, run_id=RUN_ID,
               head_sha=WORKFLOW_SHA, expired=False):
        return {
            "id": artifact_id, "name": name, "expired": expired,
            "size_in_bytes": len(content), "digest": sha(content),
            "workflow_run": {
                "id": run_id, "repository_id": REPOSITORY_ID,
                "head_repository_id": REPOSITORY_ID,
                "head_branch": "main", "head_sha": head_sha,
            },
        }

    def replace(self, name, artifact_id, content):
        """Replace one artifact's metadata and bytes with the same identity."""
        self.records[name] = self.record(artifact_id, name, content)
        self.blobs[name] = content

    def linux_receipt(self):
        return {
            "schemaVersion": 1, "kind": payload.PRODUCER_KIND,
            "repositoryId": REPOSITORY_ID, "runId": RUN_ID, "runAttempt": 1,
            "workflowSha": WORKFLOW_SHA, "artifactId": LINUX_ARTIFACT,
            "archiveSha256": sha(self.linux_archive),
        }

    def native_receipt(self, kind):
        return {
            "schema": "intcad-desktop-native-smoke/1",
            "scope": "private-release-build-link-smoke",
            "run": {
                "repository_id": REPOSITORY_ID, "actor_id": payload.ACTOR_ID,
                "run_id": RUN_ID, "run_attempt": 1,
                "workflow_ref": payload.WORKFLOW_REF, "workflow_sha": WORKFLOW_SHA,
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
                      "rust": "1.99.1"},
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
            routes[f"{self.prefix()}/artifacts/{record['id']}"] = encode(record)
            routes[f"{self.prefix()}/artifacts/{record['id']}/zip"] = self.blobs[name]
        return routes

    def load(self, *, run_id=RUN_ID):
        self.reader = FakeReader(self.routes())
        return package_inputs.load_release(run_id, self.reader, self.work)

    def refusal(self):
        return self.assertRaises(package_inputs.Refused)


class LoadReleaseTests(ReleaseFixture):
    def test_required_job_names_are_the_registered_desktop_build_jobs(self):
        self.assertEqual(tuple(package_inputs.REQUIRED_JOBS), REQUIRED_JOBS)

    def test_waiting_protected_release_inputs_are_loaded_exactly(self):
        release = self.load()
        self.assertEqual(release.run_id, RUN_ID)
        self.assertEqual(release.run_attempt, 1)
        self.assertEqual(release.workflow_sha, WORKFLOW_SHA)
        self.assertEqual(release.binding, self.binding)
        self.assertEqual(release.binding_sha256, sha(self.binding_raw))
        self.assertEqual(release.admission, self.admission)
        self.assertEqual(release.linux_payload, self.work / "linux-payload.zip")
        self.assertEqual(release.linux_facts, {
            "schemaVersion": 1, "kind": payload.PAYLOAD_KIND,
            "repositoryId": REPOSITORY_ID, "runId": RUN_ID, "runAttempt": 1,
            "workflowSha": WORKFLOW_SHA, "engineRevision": ENGINE_REVISION,
            "artifactId": LINUX_ARTIFACT, "artifactName": payload.ARTIFACT_NAME,
            "archiveSha256": sha(self.linux_archive),
            "archiveBytes": len(self.linux_archive),
            "inventorySha256": sha(self.inventory_raw),
            "inventoryBytes": len(self.inventory_raw),
            "sourceRevision": self.binding["sourceRevision"],
            "sourceTree": self.binding["sourceTree"],
            "lockSha256": self.binding["lockSha256"], "target": payload.TARGET,
            "binaries": {
                name: {"sha256": sha(content), "bytes": len(content)}
                for name, content in self.binaries.items()
            },
        })
        self.assertEqual(set(release.native_payloads), set(NATIVE_MEMBERS))
        self.assertEqual(set(release.native_facts), set(NATIVE_MEMBERS))
        for kind, members in NATIVE_MEMBERS.items():
            self.assertEqual(release.native_payloads[kind],
                             self.work / f"native-payload-{kind}.zip")
            self.assertEqual(release.native_facts[kind], {
                name: {"sha256": sha(content), "bytes": len(content)}
                for name, content in members.items()
            })
            self.assertEqual(release.native_payloads[kind].stat().st_mode & 0o777,
                             0o600)
        self.assertEqual(release.linux_payload.stat().st_mode & 0o777, 0o600)
        self.assertEqual(release.linux_payload.read_bytes(), self.linux_archive)

    def test_run_must_be_the_desktop_release_workflow(self):
        self.run["path"] = ".github/workflows/desktop-build.yml"
        with self.refusal():
            self.load()

    def test_release_run_must_be_the_first_attempt(self):
        self.run["run_attempt"] = 2
        with self.refusal():
            self.load()

    def test_release_run_must_still_be_waiting(self):
        self.run["status"] = "completed"
        self.run["conclusion"] = "success"
        with self.refusal():
            self.load()

    def test_release_run_must_be_dispatched_by_the_protected_actor(self):
        self.run["actor"]["id"] = 1
        with self.refusal():
            self.load()

    def test_release_run_must_be_on_protected_main(self):
        self.run["head_branch"] = "release/other"
        with self.refusal():
            self.load()

    def test_required_jobs_must_have_succeeded(self):
        self.jobs[2]["conclusion"] = "failure"
        with self.refusal():
            self.load()

    def test_artifact_from_another_run_is_refused(self):
        self.records[LINUX_NAME]["workflow_run"]["id"] = RUN_ID + 1
        with self.assertRaisesRegex(package_inputs.Refused,
                                    "not from this protected run"):
            self.load()

    def test_artifact_at_another_head_sha_is_refused(self):
        self.records[MSI_PAYLOAD_NAME]["workflow_run"]["head_sha"] = "f" * 40
        with self.refusal():
            self.load()

    def test_expired_artifact_is_refused(self):
        self.records[DMG_PAYLOAD_NAME]["expired"] = True
        with self.assertRaisesRegex(package_inputs.Refused, "expired"):
            self.load()

    def test_duplicate_artifact_name_is_refused(self):
        duplicate = self.record(DMG_PAYLOAD_ARTIFACT + 1, DMG_PAYLOAD_NAME,
                                self.native_archives["dmg"])
        self.records["duplicate"] = duplicate
        self.blobs["duplicate"] = self.native_archives["dmg"]
        with self.assertRaisesRegex(package_inputs.Refused, "duplicated"):
            self.load()

    def test_missing_artifact_name_is_refused(self):
        del self.records[MSI_RECEIPT_NAME]
        del self.blobs[MSI_RECEIPT_NAME]
        with self.assertRaisesRegex(package_inputs.Refused, "missing"):
            self.load()

    def test_artifact_archive_digest_mismatch_is_refused(self):
        record = self.records[LINUX_NAME]
        record["digest"] = sha(b"another archive")
        with self.assertRaisesRegex(package_inputs.Refused, "digest mismatch"):
            self.load()

    def test_admission_archive_with_an_extra_member_is_refused(self):
        self.replace(ADMISSION_NAME, ADMISSION_ARTIFACT, archive({
            "binding.json": self.binding_raw,
            "admission.json": encode(self.admission),
            "extra.json": b"{}\n",
        }))
        with self.assertRaisesRegex(package_inputs.Refused, "member set"):
            self.load()

    def test_linux_archive_missing_a_payload_member_is_refused(self):
        self.replace(LINUX_NAME, LINUX_ARTIFACT, archive({
            "intcad": self.binaries["intcad"],
            "inventory.json": self.inventory_raw,
        }))
        with self.assertRaisesRegex(package_inputs.Refused, "member set"):
            self.load()

    def test_binding_and_admission_must_agree(self):
        self.admission["source"]["revision"] = "d" * 40
        self.replace(ADMISSION_NAME, ADMISSION_ARTIFACT, self.admission_zip())
        with self.assertRaisesRegex(package_inputs.Refused, "admission source"):
            self.load()

    def test_admission_binding_digest_must_match_the_binding_bytes(self):
        self.admission["bindingSha256"] = sha(b"another binding")
        self.replace(ADMISSION_NAME, ADMISSION_ARTIFACT, self.admission_zip())
        with self.assertRaisesRegex(package_inputs.Refused, "binding mismatch"):
            self.load()

    def test_admission_engine_must_be_the_trusted_revision(self):
        self.admission["engineRevision"] = "e" * 40
        self.replace(ADMISSION_NAME, ADMISSION_ARTIFACT, self.admission_zip())
        with self.assertRaisesRegex(package_inputs.Refused, "Engine revision"):
            self.load()

    def test_changed_linux_binary_is_refused_by_the_payload_verifier(self):
        first = self.binaries["intcad"]
        changed = bytes([first[0] ^ 1]) + first[1:]
        self.linux_archive = self.linux_zip({
            "intcad": changed, "intcad-cli": self.binaries["intcad-cli"],
        })
        self.replace(LINUX_NAME, LINUX_ARTIFACT, self.linux_archive)
        self.replace(LINUX_RECEIPT_NAME, LINUX_RECEIPT_ARTIFACT, archive({
            "receipt.json": encode(self.linux_receipt()),
        }))
        with self.assertRaisesRegex(package_inputs.Refused,
                                    "inventory binary digest"):
            self.load()

    def test_native_receipt_from_another_candidate_is_refused(self):
        receipt = self.native_receipt("dmg")
        receipt["candidate"]["commit"] = "d" * 40
        self.replace(DMG_RECEIPT_NAME, DMG_RECEIPT_ARTIFACT, archive({
            "receipt.json": encode(receipt),
        }))
        with self.assertRaisesRegex(package_inputs.Refused, "candidate"):
            self.load()

    def test_reader_refuses_routes_outside_the_fixed_release_endpoints(self):
        reader = package_inputs.GitHubReader("synthetic-token")
        for path in (
            "repos/intgral-ai/intcad-client/actions/runs/1/logs",
            "repos/intgral-ai/other/actions/runs/1",
            "repos/intgral-ai/intcad-client/actions/runs/1/attempts/2/jobs?per_page=100",
        ):
            with self.subTest(path=path), self.refusal():
                reader.fetch(path, 1024)


if __name__ == "__main__":
    unittest.main()
