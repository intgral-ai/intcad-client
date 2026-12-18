"""Offline tests for the trusted GitHub transport of the Linux build payload.

The fake GitHub CLI is a local executable. No test opens a network connection,
reads real credentials, or writes outside its private temporary directory.
"""

from copy import deepcopy
import io
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
import textwrap
import unittest
from unittest.mock import patch
from zipfile import ZipInfo

import linux_build_payload as payload
import linux_build_payload_github as bridge
import package_inputs_workflow as inputs_workflow
import release_rehearsal as rehearsal
import test_linux_build_payload as fixture


WORKFLOW = Path(__file__).resolve().parents[1] / "workflows/desktop-build.yml"
ARTIFACT = fixture.ARTIFACT
RECEIPT_ARTIFACT = 3768310999
RECEIPT_NAME = f"{payload.ARTIFACT_NAME}-upload-receipt"
TOKEN = "synthetic-test-token"
PREFIX = f"repos/{payload.REPOSITORY}/actions/"


def digest(data):
    return fixture.digest(data)


def encode(document):
    return fixture.encode(document)


def workflow_receipt_script():
    lines = WORKFLOW.read_text().splitlines()
    try:
        start = lines.index("          python3 -B - <<'PY'")
    except ValueError:
        raise AssertionError("producer receipt script is missing") from None
    body = []
    for line in lines[start + 1:]:
        if line == "          PY":
            return textwrap.dedent("\n".join(body)) + "\n"
        body.append(line)
    raise AssertionError("producer receipt script is unterminated")


class GitHubPayloadTests(fixture.PayloadFixture):
    def setUp(self):
        super().setUp()
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.root = self.directory / "temporary"
        self.root.mkdir()
        self.pins_path = self.directory / "pins.json"
        self.receipt_path = self.directory / "receipt.json"
        self.receipt_raw = encode(self.producer)
        self.receipt_path.write_bytes(self.receipt_raw)
        self.receipt_zip = self.make_zip([("receipt.json", self.receipt_raw)])
        self.receipt_artifact = self.make_artifact_record(
            RECEIPT_ARTIFACT, RECEIPT_NAME, self.receipt_zip,
        )
        self.cli = self.directory / "fixture-gh"
        self.write_pins()
        self.install(self.responses())

    def make_artifact_record(self, artifact_id, name, archive):
        return {
            "id": artifact_id, "name": name, "expired": False,
            "size_in_bytes": len(archive), "digest": digest(archive),
            "workflow_run": deepcopy(self.artifact["workflow_run"]),
        }

    def pins_document(self):
        return self.pins_document_for(self.pins)

    def pins_document_for(self, pins):
        return {
            "artifact_id": pins.artifact_id,
            "run_id": pins.run_id,
            "run_attempt": pins.run_attempt,
            "workflow_sha": pins.workflow_sha,
            "engine_revision": pins.engine_revision,
            "source_revision": pins.source_revision,
            "source_tree": pins.source_tree,
            "lock_sha256": pins.lock_sha256,
            "archive_sha256": pins.archive_sha256,
            "inventory_sha256": pins.inventory_sha256,
            "inventory_bytes": pins.inventory_bytes,
            "binaries": [
                {"name": pin.name, "sha256": pin.sha256, "bytes": pin.bytes}
                for pin in pins.binaries
            ],
        }

    def write_pins(self, document=None, **changes):
        document = self.pins_document() if document is None else deepcopy(document)
        document.update(changes)
        self.pins_path.write_bytes(encode(document))

    def install(self, responses):
        mapping = {}
        for index, (route, data) in enumerate(responses.items()):
            fixture_path = self.directory / f"response-{index}"
            fixture_path.write_bytes(data)
            mapping[route] = str(fixture_path)
        self.install_program(
            "import pathlib, sys\n"
            f"responses = {mapping!r}\n"
            "route = sys.argv[-1]\n"
            "if route not in responses:\n"
            "    raise SystemExit(3)\n"
            "sys.stdout.buffer.write(pathlib.Path(responses[route]).read_bytes())\n"
        )

    def install_program(self, program):
        self.cli.write_text(f"#!{sys.executable}\n{program}\n", encoding="utf-8")
        self.cli.chmod(0o700)

    def responses(
        self, *, payload_artifact=None, receipt_artifact=None,
        payload_zip=None, receipt_zip=None,
    ):
        return {
            bridge._metadata_path(ARTIFACT): encode(
                self.artifact if payload_artifact is None else payload_artifact
            ),
            bridge._metadata_path(RECEIPT_ARTIFACT): encode(
                self.receipt_artifact if receipt_artifact is None else receipt_artifact
            ),
            bridge._zip_path(ARTIFACT): (
                self.archive if payload_zip is None else payload_zip
            ),
            bridge._zip_path(RECEIPT_ARTIFACT): (
                self.receipt_zip if receipt_zip is None else receipt_zip
            ),
        }

    def environment(self, **changes):
        environment = {
            "INTCAD_LINUX_BUILD_PINS": str(self.pins_path),
            "INTCAD_LINUX_BUILD_PRODUCER_RECEIPT": str(self.receipt_path),
            "INTCAD_LINUX_BUILD_RECEIPT_ARTIFACT_ID": str(RECEIPT_ARTIFACT),
            "INTCAD_LINUX_BUILD_GH_PATH": str(self.cli),
            "INTCAD_LINUX_BUILD_GH_TOKEN": TOKEN,
            "GITHUB_RUN_ID": str(fixture.RUN),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": fixture.CONTROL,
            "GITHUB_REPOSITORY": payload.REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(payload.REPOSITORY_ID),
            "RELEASE_VERSION": payload.PRODUCT_VERSION,
            "RELEASE_SOURCE_DATE_EPOCH": str(fixture.EPOCH),
        }
        environment.update(changes)
        return environment

    def run_main(self, *, environment=None, responses=None, program=None):
        if program is not None:
            self.install_program(program)
        elif responses is not None:
            self.install(responses)
        self.requests = []
        self.limits = []
        original_read = bridge._read_cli

        def record_read(executable, path, limit, home, child_env, sink):
            self.requests.append(path)
            self.limits.append(limit)
            return original_read(executable, path, limit, home, child_env, sink)

        stdout, stderr = io.StringIO(), io.StringIO()
        with patch.dict(
            os.environ,
            self.environment() if environment is None else environment,
            clear=True,
        ), patch.object(bridge, "_TEMP_ROOT", str(self.root)), patch.object(
            bridge, "_read_cli", side_effect=record_read,
        ), patch.object(
            bridge.subprocess, "Popen", wraps=subprocess.Popen,
        ) as spawn:
            with patch("sys.stdout", stdout), patch("sys.stderr", stderr):
                status = bridge.main()
        return status, stdout.getvalue(), stderr.getvalue(), spawn

    def expected_facts(self):
        return payload.verify_linux_build_payload(
            artifact=self.artifact, producer=self.producer,
            raw_archive=self.archive, inventory_raw=self.inventory_raw,
            pins=self.pins,
        )

    def assert_refused(self, **kwargs):
        status, stdout, stderr, spawn = self.run_main(**kwargs)
        self.assertEqual(status, 1)
        self.assertEqual(stdout, "")
        self.assertTrue(stderr.endswith("\n"))
        message = stderr[:-1]
        self.assertTrue(
            message == bridge.REFUSED_MESSAGE
            or message.startswith(bridge.REFUSED_MESSAGE + " "), message,
        )
        self.assertNotIn(TOKEN, stderr)
        return spawn


class TransportAcceptanceTests(GitHubPayloadTests):
    def test_contract_constants_are_the_fixed_client_receipt_transport(self):
        self.assertEqual(bridge.REPOSITORY, "intgral-ai/intcad-client")
        self.assertEqual(bridge.REPOSITORY_ID, 1472230509)
        self.assertEqual(bridge.ARTIFACT_NAME, "intcad-desktop-build-jammy-x86_64")
        self.assertEqual(
            bridge.RECEIPT_ARTIFACT_NAME,
            "intcad-desktop-build-jammy-x86_64-upload-receipt",
        )
        self.assertEqual(bridge.PINS_FIELDS, {
            "artifact_id", "run_id", "run_attempt", "workflow_sha",
            "engine_revision", "source_revision", "source_tree", "lock_sha256",
            "archive_sha256", "inventory_sha256", "inventory_bytes", "binaries",
        })

    def test_accepts_by_id_payload_and_separate_receipt_and_prints_fixed_facts(self):
        status, stdout, stderr, spawn = self.run_main()
        self.assertEqual((status, stderr), (0, ""))
        facts = self.expected_facts()
        self.assertEqual(
            stdout,
            json.dumps(facts, sort_keys=True, separators=(",", ":")) + "\n",
        )
        self.assertEqual(json.loads(stdout), facts)
        self.assertEqual(self.requests, [
            bridge._metadata_path(ARTIFACT),
            bridge._metadata_path(RECEIPT_ARTIFACT),
            bridge._zip_path(ARTIFACT),
            bridge._zip_path(RECEIPT_ARTIFACT),
        ])
        self.assertEqual(self.limits, [
            bridge.MAX_METADATA_BYTES, bridge.MAX_METADATA_BYTES,
            len(self.archive), bridge.MAX_RECEIPT_ZIP_BYTES,
        ])
        self.assertEqual(spawn.call_count, 4)
        for call, route in zip(spawn.call_args_list, self.requests):
            arguments, options = call.args[0], call.kwargs
            self.assertEqual(arguments[:7], [
                str(self.cli), "api", "--hostname", "github.com",
                "--method", "GET", "--allow-escape-sequences",
            ])
            self.assertEqual(arguments[7], route)
            self.assertNotIn(TOKEN, arguments)
            self.assertEqual(options["env"]["GH_TOKEN"], TOKEN)
            self.assertEqual(options["stdin"], subprocess.DEVNULL)
            self.assertEqual(options["stdout"], subprocess.PIPE)
            self.assertEqual(options["stderr"], subprocess.DEVNULL)
        self.assertNotIn(TOKEN, stdout + stderr)
        self.assertEqual(list(self.root.iterdir()), [])

    def test_output_contains_only_verified_payload_facts(self):
        status, stdout, stderr, _ = self.run_main()
        self.assertEqual((status, stderr), (0, ""))
        serialized = stdout.lower()
        for forbidden in ("qualification", "eligibility", "rights", "accepted",
                          "authorization", "token"):
            self.assertNotIn(forbidden, serialized)
        self.assertEqual(set(json.loads(stdout)), {
            "schemaVersion", "kind", "repositoryId", "runId", "runAttempt",
            "workflowSha", "engineRevision", "artifactId", "artifactName",
            "archiveSha256", "archiveBytes", "inventorySha256", "inventoryBytes",
            "sourceRevision", "sourceTree", "lockSha256", "target", "binaries",
        })

    def test_facts_output_exposes_the_verified_workflow_sha(self):
        path = self.directory / "facts.txt"
        bridge._write_facts(path, self.expected_facts())
        values = dict(
            line.split("=", 1) for line in path.read_text(encoding="utf-8").splitlines()
        )
        self.assertEqual(values["verified"], "true")
        self.assertEqual(values["workflow_sha"], fixture.CONTROL)
        self.assertEqual(values["run_id"], str(fixture.RUN))

    def test_prepared_caller_inputs_drive_the_by_id_verifier(self):
        runner = self.directory / "prepare-runner"
        runner.mkdir()
        output = self.directory / "prepare-output"
        pins, receipt = bridge.prepare_from_environment({
            "RELEASE_APPROVED": "true",
            "RELEASE_BINDING_SHA256": "sha256:" + "a" * 64,
            "RELEASE_QUALIFICATION_SHA256": "sha256:" + "e" * 64,
            "RELEASE_ENGINE_REVISION": self.pins.engine_revision,
            "RELEASE_SOURCE_REVISION": self.pins.source_revision,
            "RELEASE_SOURCE_TREE": self.pins.source_tree,
            "RELEASE_LOCK_SHA256": self.pins.lock_sha256,
            "RELEASE_RUN_ID": str(self.pins.run_id),
            "RELEASE_RUN_ATTEMPT": "1",
            "RELEASE_WORKFLOW_SHA": self.pins.workflow_sha,
            "BUILD_ARTIFACT_ID": str(self.pins.artifact_id),
            "BUILD_RECEIPT_ARTIFACT_ID": str(RECEIPT_ARTIFACT),
            "BUILD_ARCHIVE_SHA256": self.pins.archive_sha256,
            "BUILD_RUN_ID": str(self.pins.run_id),
            "BUILD_RUN_ATTEMPT": "1",
            "BUILD_WORKFLOW_SHA": self.pins.workflow_sha,
            "BUILD_SOURCE_REVISION": self.pins.source_revision,
            "BUILD_SOURCE_TREE": self.pins.source_tree,
            "BUILD_LOCK_SHA256": self.pins.lock_sha256,
            "BUILD_ENGINE_REVISION": self.pins.engine_revision,
            "BUILD_INVENTORY_SHA256": self.pins.inventory_sha256,
            "BUILD_INVENTORY_BYTES": str(self.pins.inventory_bytes),
            "BUILD_INTCAD_SHA256": self.pins.binaries[0].sha256,
            "BUILD_INTCAD_BYTES": str(self.pins.binaries[0].bytes),
            "BUILD_INTCAD_CLI_SHA256": self.pins.binaries[1].sha256,
            "BUILD_INTCAD_CLI_BYTES": str(self.pins.binaries[1].bytes),
            "GITHUB_RUN_ID": str(fixture.RUN),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": fixture.CONTROL,
            "GITHUB_REPOSITORY": payload.REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(payload.REPOSITORY_ID),
            "RUNNER_TEMP": str(runner),
            "GITHUB_OUTPUT": str(output),
        })
        receipt_zip = self.make_zip([("receipt.json", receipt.read_bytes())])
        receipt_artifact = self.make_artifact_record(
            RECEIPT_ARTIFACT, RECEIPT_NAME, receipt_zip,
        )
        status, stdout, stderr, _ = self.run_main(
            environment=self.environment(
                INTCAD_LINUX_BUILD_PINS=str(pins),
                INTCAD_LINUX_BUILD_PRODUCER_RECEIPT=str(receipt),
            ),
            responses=self.responses(
                receipt_artifact=receipt_artifact, receipt_zip=receipt_zip,
            ),
        )
        self.assertEqual((status, stderr), (0, ""))
        self.assertEqual(json.loads(stdout)["archiveBytes"], len(self.archive))

    def test_private_temporary_files_are_removed_after_success_and_failure(self):
        self.assertEqual(self.run_main()[0], 0)
        self.assertEqual(list(self.root.iterdir()), [])
        broken = bytearray(self.archive)
        broken[-1] ^= 1
        self.assert_refused(responses=self.responses(payload_zip=bytes(broken)))
        self.assertEqual(list(self.root.iterdir()), [])


class TransportPurposeTests(GitHubPayloadTests):
    def configure_inventory_purpose(self, inventory, *, payload_name, receipt_name):
        raw = fixture.encode(inventory)
        archive = self.make_archive(raw, fixture.BINARIES)
        pins = self.make_pins(archive, raw)
        producer = self.make_producer(archive)
        payload_artifact = self.make_artifact(archive) | {"name": payload_name}
        receipt_raw = fixture.encode(producer)
        receipt_zip = self.make_zip([("receipt.json", receipt_raw)])
        self.receipt_path.write_bytes(receipt_raw)
        self.write_pins(self.pins_document_for(pins))
        receipt_artifact = self.make_artifact_record(
            RECEIPT_ARTIFACT, receipt_name, receipt_zip)
        responses = self.responses(
            payload_artifact=payload_artifact,
            receipt_artifact=receipt_artifact,
            payload_zip=archive, receipt_zip=receipt_zip,
        )
        return archive, raw, pins, producer, payload_artifact, responses

    def test_rehearsal_caller_verifies_rehearsal_inventory_for_each_lane(self):
        event = self.directory / "rehearsal-event.json"
        event.write_text(json.dumps({"inputs": {"lane": "linux"}}), encoding="utf-8")
        environment = self.environment(
            GITHUB_WORKFLOW_REF=rehearsal.REHEARSAL_CALLER_REF,
            GITHUB_EVENT_PATH=str(event),
        )
        for lane in ("linux", "msi", "dmg"):
            with self.subTest(lane=lane):
                inventory = fixture.base_inventory(purpose="rehearsal", lane=lane)
                archive, raw, pins, producer, payload_artifact, responses = (
                    self.configure_inventory_purpose(
                        inventory,
                        payload_name=rehearsal.artifact_name(
                            payload.ARTIFACT_NAME, "rehearsal"),
                        receipt_name=rehearsal.artifact_name(
                            RECEIPT_NAME, "rehearsal"),
                    ))
                event.write_text(json.dumps({"inputs": {"lane": lane}}),
                                 encoding="utf-8")
                status, stdout, stderr, _ = self.run_main(
                    environment=environment, responses=responses)
                self.assertEqual((status, stderr), (0, ""))
                expected = payload.verify_linux_build_payload(
                    artifact=payload_artifact, producer=producer,
                    raw_archive=archive, inventory_raw=raw, pins=pins,
                    expected_name=payload_artifact["name"],
                    expected_purpose="rehearsal", expected_lane=lane,
                )
                self.assertEqual(json.loads(stdout), expected)
                other = "msi" if lane == "linux" else "linux"
                event.write_text(json.dumps({"inputs": {"lane": other}}),
                                 encoding="utf-8")
                status, stdout, stderr, _ = self.run_main(environment=environment)
                self.assertEqual((status, stdout), (1, ""))
                self.assertEqual(
                    stderr,
                    bridge.REFUSED_MESSAGE
                    + " inventory run lane mismatch\n")

    def test_release_caller_refuses_rehearsal_inventory(self):
        inventory = fixture.base_inventory(purpose="rehearsal", lane="linux")
        _, _, _, _, _, responses = self.configure_inventory_purpose(
            inventory, payload_name=payload.ARTIFACT_NAME,
            receipt_name=RECEIPT_NAME,
        )
        status, stdout, stderr, _ = self.run_main(responses=responses)
        self.assertEqual(
            (status, stdout, stderr),
            (1, "", bridge.REFUSED_MESSAGE
             + " inventory run purpose mismatch\n"))


class TransportMetadataRefusalTests(GitHubPayloadTests):
    def test_payload_metadata_must_match_the_pinned_by_id_identity_before_zip(self):
        for name, artifact in (
            ("id", self.artifact | {"id": ARTIFACT + 1}),
            ("name", self.artifact | {"name": "other-artifact"}),
            ("expired", self.artifact | {"expired": True}),
            ("digest", self.artifact | {"digest": digest(b"other")}),
            ("link", self.artifact | {"workflow_run": None}),
        ):
            with self.subTest(field=name):
                self.write_pins()
                self.assert_refused(responses=self.responses(payload_artifact=artifact))
                self.assertEqual(self.requests, [bridge._metadata_path(ARTIFACT)])

    def test_authenticated_metadata_size_is_the_archive_length_authority(self):
        # The job-output archive digest binds the by-ID record. Its size is
        # bounded and must match the downloaded body; the body itself never
        # supplies the accepted length.
        metadata = self.artifact | {"size_in_bytes": len(self.archive) + 1}
        self.assert_refused(responses=self.responses(payload_artifact=metadata))
        self.assertEqual(self.requests, [
            bridge._metadata_path(ARTIFACT),
            bridge._metadata_path(RECEIPT_ARTIFACT),
            bridge._zip_path(ARTIFACT),
        ])

        for size in (0, True, "1", bridge.MAX_PAYLOAD_BYTES + 1):
            with self.subTest(size=size):
                metadata = self.artifact | {"size_in_bytes": size}
                self.assert_refused(responses=self.responses(payload_artifact=metadata))
                self.assertEqual(self.requests, [bridge._metadata_path(ARTIFACT)])

    def test_payload_metadata_must_link_the_exact_client_run_repository_branch_and_controller(self):
        for name, change in (
            ("run", {"id": fixture.RUN + 1}),
            ("repository", {"repository_id": payload.REPOSITORY_ID + 1}),
            ("head repository", {"head_repository_id": payload.REPOSITORY_ID + 1}),
            ("branch", {"head_branch": "feature"}),
            ("controller", {"head_sha": fixture.SOURCE}),
        ):
            with self.subTest(link=name):
                self.write_pins()
                artifact = self.artifact | {
                    "workflow_run": self.artifact["workflow_run"] | change,
                }
                self.assert_refused(responses=self.responses(payload_artifact=artifact))
                self.assertEqual(self.requests, [bridge._metadata_path(ARTIFACT)])

    def test_receipt_metadata_must_match_the_separate_pinned_receipt_artifact(self):
        for name, artifact in (
            ("id", self.receipt_artifact | {"id": RECEIPT_ARTIFACT + 1}),
            ("name", self.receipt_artifact | {"name": payload.ARTIFACT_NAME}),
            ("expired", self.receipt_artifact | {"expired": True}),
            ("link", self.receipt_artifact | {"workflow_run": None}),
        ):
            with self.subTest(field=name):
                self.write_pins()
                self.assert_refused(
                    responses=self.responses(receipt_artifact=artifact),
                )
                self.assertEqual(self.requests, [
                    bridge._metadata_path(ARTIFACT),
                    bridge._metadata_path(RECEIPT_ARTIFACT),
                ])

    def test_receipt_metadata_must_link_the_payload_run_and_controller(self):
        for name, change in (
            ("run", {"id": fixture.RUN + 1}),
            ("repository", {"repository_id": payload.REPOSITORY_ID + 1}),
            ("head repository", {"head_repository_id": payload.REPOSITORY_ID + 1}),
            ("branch", {"head_branch": "feature"}),
            ("controller", {"head_sha": fixture.SOURCE}),
        ):
            with self.subTest(link=name):
                self.write_pins()
                artifact = self.receipt_artifact | {
                    "workflow_run": self.receipt_artifact["workflow_run"] | change,
                }
                self.assert_refused(
                    responses=self.responses(receipt_artifact=artifact),
                )
                self.assertEqual(self.requests, [
                    bridge._metadata_path(ARTIFACT),
                    bridge._metadata_path(RECEIPT_ARTIFACT),
                ])

    def test_receipt_artifact_id_is_an_independent_environment_pin(self):
        self.write_pins()
        environment = self.environment(
            INTCAD_LINUX_BUILD_RECEIPT_ARTIFACT_ID=str(RECEIPT_ARTIFACT + 1),
        )
        self.assert_refused(environment=environment)
        self.assertEqual(self.requests, [
            bridge._metadata_path(ARTIFACT),
            bridge._metadata_path(RECEIPT_ARTIFACT + 1),
        ])

    def test_receipt_artifact_must_not_be_the_payload_artifact(self):
        environment = self.environment(
            INTCAD_LINUX_BUILD_RECEIPT_ARTIFACT_ID=str(ARTIFACT),
        )
        self.assert_refused(environment=environment)
        self.assertEqual(self.requests, [])


class TransportByteRefusalTests(GitHubPayloadTests):
    def test_payload_zip_must_match_the_metadata_size_and_pinned_digest(self):
        self.write_pins()
        broken = bytearray(self.archive)
        broken[-1] ^= 1
        for name, body in (
            ("size", self.archive + b"x"),
            ("digest", bytes(broken)),
        ):
            with self.subTest(field=name):
                self.assert_refused(responses=self.responses(payload_zip=body))
                self.assertEqual(self.requests, [
                    bridge._metadata_path(ARTIFACT),
                    bridge._metadata_path(RECEIPT_ARTIFACT),
                    bridge._zip_path(ARTIFACT),
                ])

    def test_payload_download_is_bounded_before_reading_the_archive(self):
        with patch.object(bridge, "MAX_PAYLOAD_BYTES", len(self.archive)):
            self.write_pins()
            self.assert_refused(
                responses=self.responses(payload_zip=self.archive + b"x"),
            )
            self.assertEqual(self.requests, [
                bridge._metadata_path(ARTIFACT),
                bridge._metadata_path(RECEIPT_ARTIFACT),
                bridge._zip_path(ARTIFACT),
            ])

    def test_receipt_zip_must_contain_exactly_one_regular_receipt_json(self):
        symlink = ZipInfo("receipt.json")
        symlink.create_system = 3
        symlink.external_attr = (stat.S_IFLNK | 0o777) << 16
        directory = ZipInfo("receipt.json")
        directory.create_system = 0
        directory.external_attr = 0x10
        for name, members in (
            ("extra", [("receipt.json", self.receipt_raw), ("extra", b"x")]),
            ("missing", [("other.json", self.receipt_raw)]),
            ("nested", [("nested/receipt.json", self.receipt_raw)]),
            ("symlink", [(symlink, self.receipt_raw)]),
            ("directory", [(directory, self.receipt_raw)]),
        ):
            with self.subTest(member=name):
                self.write_pins()
                archive = self.make_zip(members)
                artifact = self.make_artifact_record(
                    RECEIPT_ARTIFACT, RECEIPT_NAME, archive,
                )
                self.assert_refused(responses=self.responses(
                    receipt_artifact=artifact, receipt_zip=archive,
                ))
                self.assertEqual(self.requests, [
                    bridge._metadata_path(ARTIFACT),
                    bridge._metadata_path(RECEIPT_ARTIFACT),
                    bridge._zip_path(ARTIFACT),
                    bridge._zip_path(RECEIPT_ARTIFACT),
                ])

    def test_receipt_zip_body_must_match_the_caller_receipt_bytes(self):
        other = self.producer | {"archiveSha256": digest(b"other")}
        other_raw = encode(other)
        other_zip = self.make_zip([("receipt.json", other_raw)])
        other_artifact = self.make_artifact_record(
            RECEIPT_ARTIFACT, RECEIPT_NAME, other_zip,
        )
        self.assert_refused(responses=self.responses(
            receipt_artifact=other_artifact, receipt_zip=other_zip,
        ))

    def test_receipt_metadata_size_and_digest_must_match_the_downloaded_zip(self):
        for name, artifact in (
            ("size", self.receipt_artifact | {
                "size_in_bytes": len(self.receipt_zip) + 1,
            }),
            ("digest", self.receipt_artifact | {"digest": digest(b"other")}),
        ):
            with self.subTest(field=name):
                self.write_pins()
                self.assert_refused(
                    responses=self.responses(receipt_artifact=artifact),
                )
                self.assertEqual(self.requests, [
                    bridge._metadata_path(ARTIFACT),
                    bridge._metadata_path(RECEIPT_ARTIFACT),
                    bridge._zip_path(ARTIFACT),
                    bridge._zip_path(RECEIPT_ARTIFACT),
                ])

    def test_receipt_zip_is_bounded(self):
        with patch.object(bridge, "MAX_RECEIPT_ZIP_BYTES", len(self.receipt_zip)):
            self.write_pins()
            self.assert_refused(
                responses=self.responses(receipt_zip=self.receipt_zip + b"x"),
            )

    def test_caller_receipt_must_be_the_exact_eight_field_contract(self):
        for name, raw in (
            ("missing", encode({
                key: value for key, value in self.producer.items()
                if key != "runAttempt"
            })),
            ("extra", encode(self.producer | {"jobId": 51})),
            ("schema", encode(self.producer | {"schemaVersion": 2})),
            ("kind", encode(self.producer | {"kind": "other"})),
            ("repository", encode(self.producer | {
                "repositoryId": payload.REPOSITORY_ID + 1,
            })),
            ("run", encode(self.producer | {"runId": fixture.RUN + 1})),
            ("attempt", encode(self.producer | {"runAttempt": 2})),
            ("controller", encode(self.producer | {"workflowSha": fixture.SOURCE})),
            ("artifact", encode(self.producer | {"artifactId": ARTIFACT + 1})),
            ("digest", encode(self.producer | {"archiveSha256": digest(b"other")})),
            ("duplicate", b'{"runAttempt":1,"runAttempt":1}'),
            ("json", b"not JSON"),
        ):
            with self.subTest(receipt=name):
                self.write_pins()
                self.receipt_path.write_bytes(raw)
                self.assert_refused()
                self.assertEqual(self.requests, [])
                self.receipt_path.write_bytes(self.receipt_raw)

    def test_caller_receipt_size_and_file_type_are_bounded(self):
        self.write_pins()
        self.receipt_path.write_bytes(b" " * (bridge.MAX_RECEIPT_BYTES + 1))
        self.assert_refused()
        self.assertEqual(self.requests, [])
        self.receipt_path.write_bytes(self.receipt_raw)
        target = self.directory / "receipt-target.json"
        target.write_bytes(self.receipt_raw)
        self.receipt_path.unlink()
        self.receipt_path.symlink_to(target)
        self.assert_refused()
        self.assertEqual(self.requests, [])


class TransportInputRefusalTests(GitHubPayloadTests):
    def test_pins_file_must_be_private_bounded_and_exactly_shaped(self):
        document = self.pins_document()
        cases = (
            ("extra", document | {"extra": True}),
            ("missing", {key: value for key, value in document.items()
                         if key != "engine_revision"}),
            ("artifact", document | {"artifact_id": 0}),
            ("attempt", document | {"run_attempt": 2}),
            ("attempt type", document | {"run_attempt": True}),
            ("engine", document | {"engine_revision": "2" * 40}),
            ("archive length", document | {"archive_bytes": len(self.archive)}),
            ("inventory length", document | {"inventory_bytes": 0}),
            ("inventory length bound", document | {
                "inventory_bytes": payload.MAX_INVENTORY_BYTES + 1,
            }),
            ("binary count", document | {"binaries": document["binaries"][:1]}),
            ("binary name", document | {"binaries": [
                document["binaries"][0] | {"name": "other"},
                document["binaries"][1],
            ]}),
            ("binary digest", document | {"binaries": [
                document["binaries"][0] | {"sha256": "sha256:0"},
                document["binaries"][1],
            ]}),
        )
        for name, document in cases:
            with self.subTest(field=name):
                self.write_pins(document)
                self.assert_refused()
                self.assertEqual(self.requests, [])

    def test_pins_file_is_read_from_the_environment_path_only(self):
        target = self.directory / "pins-target.json"
        target.write_bytes(encode(self.pins_document()))
        self.pins_path.unlink()
        self.pins_path.symlink_to(target)
        self.assert_refused()
        self.assertEqual(self.requests, [])
        self.pins_path.unlink()
        self.pins_path.write_bytes(b" " * (bridge.MAX_PINS_BYTES + 1))
        self.assert_refused()
        self.assertEqual(self.requests, [])

    def test_current_run_attempt_workflow_and_client_repository_are_required(self):
        for name, environment, pins in (
            ("run", {"GITHUB_RUN_ID": str(fixture.RUN + 1)}, {}),
            ("attempt", {"GITHUB_RUN_ATTEMPT": "2"}, {}),
            ("attempt format", {"GITHUB_RUN_ATTEMPT": "01"}, {}),
            ("controller", {"GITHUB_WORKFLOW_SHA": fixture.SOURCE}, {}),
            ("repository", {"GITHUB_REPOSITORY": "intgral-ai/other"}, {}),
            ("repository id", {
                "GITHUB_REPOSITORY_ID": str(payload.REPOSITORY_ID + 1),
            }, {}),
            ("pins run", {}, {"run_id": fixture.RUN + 1}),
            ("pins attempt", {}, {"run_attempt": 2}),
            ("pins controller", {}, {"workflow_sha": fixture.SOURCE}),
        ):
            with self.subTest(field=name):
                self.write_pins(**pins)
                self.assert_refused(environment=self.environment(**environment))
                self.assertEqual(self.requests, [])

    def test_missing_context_and_receipt_artifact_pin_are_refused_before_read(self):
        for name in (
            "INTCAD_LINUX_BUILD_PINS", "INTCAD_LINUX_BUILD_PRODUCER_RECEIPT",
            "INTCAD_LINUX_BUILD_RECEIPT_ARTIFACT_ID", "INTCAD_LINUX_BUILD_GH_PATH",
            "INTCAD_LINUX_BUILD_GH_TOKEN", "GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT",
            "GITHUB_WORKFLOW_SHA", "GITHUB_REPOSITORY", "GITHUB_REPOSITORY_ID",
            "RELEASE_VERSION", "RELEASE_SOURCE_DATE_EPOCH",
        ):
            with self.subTest(field=name):
                environment = self.environment()
                environment.pop(name)
                self.assert_refused(environment=environment)
                self.assertEqual(self.requests, [])

    def test_malformed_release_expectations_are_refused_before_read(self):
        for name, value in (
            ("RELEASE_VERSION", "9.9.9"),
            ("RELEASE_VERSION", ""),
            ("RELEASE_SOURCE_DATE_EPOCH", "1.5"),
            ("RELEASE_SOURCE_DATE_EPOCH", "-1"),
            ("RELEASE_SOURCE_DATE_EPOCH", "0" + str(fixture.EPOCH)),
            ("RELEASE_SOURCE_DATE_EPOCH", ""),
        ):
            with self.subTest(name=name, value=value):
                self.assert_refused(environment=self.environment(**{name: value}))
                self.assertEqual(self.requests, [])


class TransportBuildInfoTests(GitHubPayloadTests):
    def test_the_admitted_source_date_must_be_the_record_date(self):
        # 86,400 seconds later is the next UTC day: the program records another date.
        self.assert_refused(environment=self.environment(
            RELEASE_SOURCE_DATE_EPOCH=str(fixture.EPOCH + 86_400)))
        self.assertEqual(self.requests[-1], bridge._zip_path(RECEIPT_ARTIFACT))

    def test_a_program_without_the_release_record_is_refused_after_read(self):
        binaries = dict(fixture.BINARIES) | {"intcad": b"\x7fELF without a record"}
        inventory = fixture.base_inventory()
        inventory["binaries"]["intcad"] |= {
            "sha256": digest(binaries["intcad"]).removeprefix("sha256:"),
            "bytes": len(binaries["intcad"]),
        }
        self.inventory_raw = encode(inventory)
        archive = self.make_archive(self.inventory_raw, binaries)
        self.pins = self.make_pins(archive, self.inventory_raw, binaries=binaries)
        self.archive = archive
        self.artifact = self.make_artifact(archive)
        self.producer = self.make_producer(archive)
        self.receipt_raw = encode(self.producer)
        self.receipt_path.write_bytes(self.receipt_raw)
        self.receipt_zip = self.make_zip([("receipt.json", self.receipt_raw)])
        self.receipt_artifact = self.make_artifact_record(
            RECEIPT_ARTIFACT, RECEIPT_NAME, self.receipt_zip,
        )
        self.write_pins()
        self.install(self.responses())
        # The verified payload is otherwise acceptable.
        payload.verify_linux_build_payload(
            artifact=self.artifact, producer=self.producer, raw_archive=archive,
            inventory_raw=self.inventory_raw, pins=self.pins,
        )
        self.assert_refused()


class TransportRouteTests(GitHubPayloadTests):
    def test_only_fixed_client_artifact_routes_and_limits_are_accepted(self):
        reader = bridge.make_reader(gh_path=self.cli, token=TOKEN)
        invalid = (
            (f"https://api.github.com/{PREFIX}artifacts/1", bridge.MAX_METADATA_BYTES),
            ("/" + PREFIX + "artifacts/1", bridge.MAX_METADATA_BYTES),
            (f"repos/{payload.REPOSITORY}/actions/runs/1", bridge.MAX_METADATA_BYTES),
            (f"repos/{payload.REPOSITORY}/actions/jobs/1/logs", bridge.MAX_METADATA_BYTES),
            ("repos/intgral-ai/intcad-platform/actions/artifacts/1",
             bridge.MAX_METADATA_BYTES),
            (PREFIX + "artifacts/0", bridge.MAX_METADATA_BYTES),
            (PREFIX + "artifacts/01", bridge.MAX_METADATA_BYTES),
            (PREFIX + "artifacts/-1", bridge.MAX_METADATA_BYTES),
            (PREFIX + "artifacts/1\n", bridge.MAX_METADATA_BYTES),
            (PREFIX + "artifacts/1?per_page=10", bridge.MAX_METADATA_BYTES),
            (PREFIX + "artifacts/1/zip/extra", bridge.MAX_PAYLOAD_BYTES),
            (PREFIX + "runs/1/artifacts?per_page=100&page=1",
             4 * 1024 * 1024),
            (PREFIX + "artifacts/1", bridge.MAX_METADATA_BYTES - 1),
            (PREFIX + "artifacts/1/zip", 0),
            (PREFIX + "artifacts/1/zip", bridge.MAX_PAYLOAD_BYTES + 1),
            (PREFIX + "artifacts/1", bridge.MAX_PAYLOAD_BYTES),
        )
        with patch.object(bridge.subprocess, "Popen") as spawn:
            for path, limit in invalid:
                with self.subTest(path=path, limit=limit), self.assertRaisesRegex(
                    RuntimeError, r"^" + re.escape(bridge._FAILURE) + r"$",
                ):
                    reader.fetch(path, limit)
            with self.assertRaises(RuntimeError):
                reader.download(PREFIX + "artifacts/1", bridge.MAX_PAYLOAD_BYTES,
                                io.BytesIO())
            spawn.assert_not_called()

    def test_optional_reader_requires_explicit_exact_run_scope(self):
        limit = inputs_workflow.upload_limit("linux")
        with self.assertRaises(RuntimeError):
            bridge.make_reader(
                gh_path=self.cli, token=TOKEN, allow_run_artifacts=True,
                max_zip_bytes=limit)
        reader = bridge.make_reader(
            gh_path=self.cli, token=TOKEN, allow_run_artifacts=True,
            max_zip_bytes=limit, run_id=1, reuse_run_id=2)
        with patch.object(bridge, "_read_cli", return_value=b"{}") as read:
            self.assertEqual(reader.fetch(
                f"{PREFIX}runs/2/artifacts?per_page=100&page=1",
                4 * 1024 * 1024), b"{}")
            for run in (0, 3):
                with self.subTest(run=run), self.assertRaises(RuntimeError):
                    reader.fetch(
                        f"{PREFIX}runs/{run}/artifacts?per_page=100&page=1",
                        4 * 1024 * 1024)
            self.assertEqual(read.call_count, 1)
        default = bridge.make_reader(gh_path=self.cli, token=TOKEN)
        with patch.object(bridge, "_read_cli") as read:
            with self.assertRaises(RuntimeError):
                default.fetch(
                    f"{PREFIX}runs/1/artifacts?per_page=100&page=1",
                    4 * 1024 * 1024)
            read.assert_not_called()

    def test_optional_reader_allows_only_exact_listing_route_and_scoped_zip_limit(self):
        limit = inputs_workflow.upload_limit("linux")
        self.assertGreater(limit, bridge.MAX_PAYLOAD_BYTES)
        reader = bridge.make_reader(
            gh_path=self.cli, token=TOKEN, allow_run_artifacts=True,
            max_zip_bytes=limit, run_id=1)
        listing = f"{PREFIX}runs/1/artifacts?per_page=100&page=1"
        with patch.object(bridge, "_read_cli", return_value=b"{}") as read:
            self.assertEqual(reader.fetch(listing, 4 * 1024 * 1024), b"{}")
            self.assertEqual(read.call_count, 1)
            for path, request_limit in (
                (f"{PREFIX}runs/1/artifacts?per_page=100&page=6",
                 4 * 1024 * 1024),
                (f"{PREFIX}runs/0/artifacts?per_page=100&page=1",
                 4 * 1024 * 1024),
                (listing, 4 * 1024 * 1024 + 1),
                (listing, 4 * 1024 * 1024 - 1),
            ):
                with self.subTest(path=path, limit=request_limit):
                    with self.assertRaises(RuntimeError):
                        reader.fetch(path, request_limit)
            reader.download(PREFIX + "artifacts/1/zip", limit,
                            io.BytesIO())
            self.assertEqual(read.call_count, 2)
            with self.assertRaises(RuntimeError):
                reader.download(PREFIX + "artifacts/1/zip", limit + 1,
                                io.BytesIO())

    def test_zip_limit_cannot_rise_without_listing_opt_in_or_outside_shared_limits(self):
        linux_limit = inputs_workflow.upload_limit("linux")
        self.assertGreater(linux_limit, bridge.MAX_PAYLOAD_BYTES)
        with patch.object(bridge.subprocess, "Popen") as spawn:
            reader = bridge.make_reader(gh_path=self.cli, token=TOKEN)
            self.assertEqual(reader._max_zip_bytes, bridge.MAX_PAYLOAD_BYTES)
            bridge.make_reader(
                gh_path=self.cli, token=TOKEN,
                max_zip_bytes=bridge.MAX_PAYLOAD_BYTES)
            for kwargs in (
                {"max_zip_bytes": bridge.MAX_PAYLOAD_BYTES + 1},
                {"max_zip_bytes": linux_limit},
                {"allow_run_artifacts": True,
                 "max_zip_bytes": bridge.MAX_PAYLOAD_BYTES + 1},
                {"allow_run_artifacts": True, "max_zip_bytes": linux_limit - 1},
                {"allow_run_artifacts": True, "max_zip_bytes": 123456},
                {"allow_run_artifacts": True, "max_zip_bytes": True},
                {"allow_run_artifacts": "yes", "max_zip_bytes": linux_limit},
            ):
                with self.subTest(kwargs=kwargs), self.assertRaisesRegex(
                        RuntimeError, r"^" + re.escape(bridge._FAILURE) + r"$"):
                    bridge.make_reader(
                        gh_path=self.cli, token=TOKEN, **kwargs)
            for lane in ("linux", "msi", "dmg", "flatpak"):
                bridge.make_reader(
                    gh_path=self.cli, token=TOKEN, allow_run_artifacts=True,
                    max_zip_bytes=inputs_workflow.upload_limit(lane),
                    run_id=1)
            spawn.assert_not_called()

    def test_requires_explicit_existing_executable_and_plain_token(self):
        with patch.object(bridge.subprocess, "Popen") as spawn:
            for gh_path in ("gh", self.directory, self.directory / "missing"):
                with self.subTest(gh_path=gh_path), self.assertRaises(RuntimeError):
                    bridge.make_reader(gh_path=gh_path, token=TOKEN)
            for token in ("", "bad\nvalue", None):
                with self.subTest(token=token), self.assertRaises(RuntimeError):
                    bridge.make_reader(gh_path=self.cli, token=token)
            reader = bridge.make_reader(gh_path=self.cli, token=TOKEN)
            self.assertNotIn(TOKEN, repr(reader))
            spawn.assert_not_called()


class PayloadPreparationTests(fixture.PayloadFixture):
    """The release-only job builds pins from admitted job outputs only."""

    def setUp(self):
        super().setUp()
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.runner_temp = self.root / "runner"
        self.runner_temp.mkdir()
        self.output = self.root / "output"
        self.environment = {
            "RELEASE_APPROVED": "true",
            "RELEASE_BINDING_SHA256": "sha256:" + "a" * 64,
            "RELEASE_QUALIFICATION_SHA256": "sha256:" + "e" * 64,
            "RELEASE_ENGINE_REVISION": payload.ENGINE_REVISION,
            "RELEASE_SOURCE_REVISION": fixture.SOURCE,
            "RELEASE_SOURCE_TREE": fixture.TREE,
            "RELEASE_LOCK_SHA256": digest(fixture.LOCK),
            "RELEASE_RUN_ID": str(fixture.RUN),
            "RELEASE_RUN_ATTEMPT": "1",
            "RELEASE_WORKFLOW_SHA": fixture.CONTROL,
            "BUILD_ARTIFACT_ID": str(ARTIFACT),
            "BUILD_RECEIPT_ARTIFACT_ID": str(RECEIPT_ARTIFACT),
            "BUILD_ARCHIVE_SHA256": digest(self.archive),
            "BUILD_RUN_ID": str(fixture.RUN),
            "BUILD_RUN_ATTEMPT": "1",
            "BUILD_WORKFLOW_SHA": fixture.CONTROL,
            "BUILD_SOURCE_REVISION": fixture.SOURCE,
            "BUILD_SOURCE_TREE": fixture.TREE,
            "BUILD_LOCK_SHA256": digest(fixture.LOCK),
            "BUILD_ENGINE_REVISION": payload.ENGINE_REVISION,
            "BUILD_INVENTORY_SHA256": digest(self.inventory_raw),
            "BUILD_INVENTORY_BYTES": str(len(self.inventory_raw)),
            "BUILD_INTCAD_SHA256": digest(fixture.BINARIES["intcad"]),
            "BUILD_INTCAD_BYTES": str(len(fixture.BINARIES["intcad"])),
            "BUILD_INTCAD_CLI_SHA256": digest(fixture.BINARIES["intcad-cli"]),
            "BUILD_INTCAD_CLI_BYTES": str(len(fixture.BINARIES["intcad-cli"])),
            "GITHUB_RUN_ID": str(fixture.RUN),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": fixture.CONTROL,
            "GITHUB_REPOSITORY": payload.REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(payload.REPOSITORY_ID),
            "RUNNER_TEMP": str(self.runner_temp),
            "GITHUB_OUTPUT": str(self.output),
        }

    def prepare(self, **changes):
        environment = self.environment | changes
        return bridge.prepare_from_environment(environment)

    def test_prepare_matches_the_exact_literal_workflow_receipt_emitter(self):
        result = subprocess.run(
            [sys.executable, "-B", "-"],
            input=workflow_receipt_script(), text=True, capture_output=True,
            env={
                "RUNNER_TEMP": str(self.runner_temp),
                "EVIDENCE_ARTIFACT_ID": str(ARTIFACT),
                "EVIDENCE_ARTIFACT_DIGEST": digest(self.archive).removeprefix("sha256:"),
                "GITHUB_REPOSITORY_ID": str(payload.REPOSITORY_ID),
                "GITHUB_RUN_ID": str(fixture.RUN),
                "GITHUB_RUN_ATTEMPT": "1",
                "GITHUB_WORKFLOW_SHA": fixture.CONTROL,
            },
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        emitted = (
            self.runner_temp / "intcad-desktop-upload-receipt/receipt.json"
        )
        _, prepared = self.prepare()
        self.assertEqual(prepared.read_bytes(), emitted.read_bytes())

    def test_prepare_reads_the_process_environment_when_no_mapping_is_given(self):
        with patch.dict(os.environ, self.environment, clear=True):
            pins, receipt = bridge.prepare_from_environment()
        self.assertTrue(pins.is_file())
        self.assertTrue(receipt.is_file())

    def test_prepare_writes_only_admitted_pins_and_callers_provenance(self):
        pins_path, receipt_path = self.prepare()
        self.assertEqual(pins_path.parent, self.runner_temp / "intcad-linux-build-payload")
        self.assertEqual(receipt_path.parent, pins_path.parent)
        pins = json.loads(pins_path.read_bytes())
        self.assertEqual(pins, {
            "artifact_id": ARTIFACT,
            "run_id": fixture.RUN,
            "run_attempt": 1,
            "workflow_sha": fixture.CONTROL,
            "engine_revision": payload.ENGINE_REVISION,
            "source_revision": fixture.SOURCE,
            "source_tree": fixture.TREE,
            "lock_sha256": digest(fixture.LOCK),
            "archive_sha256": digest(self.archive),
            "inventory_sha256": digest(self.inventory_raw),
            "inventory_bytes": len(self.inventory_raw),
            "binaries": [
                {"name": "intcad", "sha256": digest(fixture.BINARIES["intcad"]),
                 "bytes": len(fixture.BINARIES["intcad"])},
                {"name": "intcad-cli", "sha256": digest(fixture.BINARIES["intcad-cli"]),
                 "bytes": len(fixture.BINARIES["intcad-cli"])},
            ],
        })
        self.assertNotIn("archive_bytes", pins)
        receipt = json.loads(receipt_path.read_bytes())
        self.assertEqual(receipt, {
            "schemaVersion": 1, "kind": payload.PRODUCER_KIND,
            "repositoryId": payload.REPOSITORY_ID,
            "runId": fixture.RUN, "runAttempt": 1,
            "workflowSha": fixture.CONTROL, "artifactId": ARTIFACT,
            "archiveSha256": digest(self.archive),
        })
        self.assertEqual(stat.S_IMODE(pins_path.stat().st_mode), 0o600)
        self.assertEqual(stat.S_IMODE(pins_path.parent.stat().st_mode), 0o700)
        self.assertEqual(self.output.read_text().splitlines(), [
            f"pins={pins_path}",
            f"receipt={receipt_path}",
        ])

    def test_prepare_refuses_missing_or_cross_attempt_job_outputs(self):
        for name in sorted(self.environment):
            with self.subTest(missing=name), tempfile.TemporaryDirectory() as temporary:
                environment = self.environment | {"RUNNER_TEMP": temporary,
                                                  "GITHUB_OUTPUT": str(Path(temporary) / "output")}
                environment.pop(name)
                with self.assertRaises(RuntimeError):
                    bridge.prepare_from_environment(environment)

        for name, value in (
            ("RELEASE_APPROVED", "false"),
            ("RELEASE_RUN_ATTEMPT", "2"),
            ("BUILD_RUN_ATTEMPT", "2"),
            ("BUILD_RUN_ID", str(fixture.RUN + 1)),
            ("RELEASE_RUN_ID", str(fixture.RUN + 1)),
            ("BUILD_SOURCE_REVISION", "1" * 40),
            ("RELEASE_SOURCE_TREE", "1" * 40),
            ("RELEASE_LOCK_SHA256", digest(b"other")),
            ("BUILD_ENGINE_REVISION", "1" * 40),
            ("RELEASE_WORKFLOW_SHA", "1" * 40),
            ("BUILD_RECEIPT_ARTIFACT_ID", str(ARTIFACT)),
            ("BUILD_INVENTORY_BYTES", "0"),
            ("BUILD_INTCAD_BYTES", "0"),
            ("BUILD_ARCHIVE_SHA256", "sha256:0"),
        ):
            with self.subTest(field=name), tempfile.TemporaryDirectory() as temporary:
                environment = self.environment | {"RUNNER_TEMP": temporary,
                                                  "GITHUB_OUTPUT": str(Path(temporary) / "output")}
                environment[name] = value
                with self.assertRaises(RuntimeError):
                    bridge.prepare_from_environment(environment)
                self.assertFalse((Path(temporary) / "intcad-linux-build-payload").exists())


class TransportFailureTests(GitHubPayloadTests):
    def test_payload_refusal_reason_is_printed_after_fixed_category(self):
        reason = "invalid Linux build no such record"
        with patch.object(
                payload, "verify_linux_build_payload",
                side_effect=payload.LinuxBuildPayloadError(reason),
        ):
            status, stdout, stderr, _ = self.run_main()
        self.assertEqual((status, stdout), (1, ""))
        self.assertEqual(
            stderr, bridge.REFUSED_MESSAGE + " " + reason + "\n")
        self.assertNotIn(TOKEN, stderr)

    def test_unexpected_error_prints_only_the_fixed_failed_category(self):
        secret = f"{TOKEN} https://user:pass@example.test/api"
        with patch.object(
                bridge, "_verify_from_environment",
                side_effect=RuntimeError(secret),
        ):
            status, stdout, stderr, _ = self.run_main()
        self.assertEqual(
            (status, stdout, stderr),
            (1, "", bridge.FAILED_MESSAGE + "\n"),
        )
        with patch.object(
                bridge, "_verify_from_environment",
                side_effect=RuntimeError(secret),
        ):
            with self.assertRaisesRegex(
                    RuntimeError, "^" + re.escape(bridge.FAILED_MESSAGE) + "$"):
                bridge.verify_from_environment(self.environment())

    def test_failure_has_no_partial_output_and_never_prints_child_bytes_or_token(self):
        self.install_program(
            "import os, sys\n"
            "token = os.environ['GH_TOKEN'].encode()\n"
            "sys.stdout.buffer.write(token + b'partial')\n"
            "sys.stderr.buffer.write(token)\n"
            "raise SystemExit(4)\n"
        )
        status, stdout, stderr, spawn = self.run_main()
        self.assertEqual((status, stdout, stderr), (1, "", bridge._FAILURE + "\n"))
        self.assertNotIn(TOKEN, stdout + stderr)
        for call in spawn.call_args_list:
            self.assertNotIn(TOKEN, call.args[0])
            self.assertEqual(call.kwargs["stderr"], subprocess.DEVNULL)
            self.assertEqual(call.kwargs["stdin"], subprocess.DEVNULL)
        self.assertEqual(list(self.root.iterdir()), [])


if __name__ == "__main__":
    unittest.main(verbosity=2)
