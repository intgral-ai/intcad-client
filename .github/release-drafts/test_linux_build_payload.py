"""Synthetic offline tests for the one-Linux-build payload handoff."""

from copy import deepcopy
from dataclasses import fields, replace
import hashlib
import io
import json
import os
from pathlib import Path
import stat
import sys
import tempfile
import unittest
from unittest.mock import patch
import warnings
from zipfile import ZIP_BZIP2, ZIP_DEFLATED, ZipFile, ZipInfo

import linux_build_payload as payload

SCRIPTS = str(Path(__file__).resolve().parents[1] / "scripts")
if SCRIPTS not in sys.path:
    sys.path.append(SCRIPTS)
import build_info_fixture as info  # noqa: E402
import build_info_record as reader  # noqa: E402
import desktop_build_policy as policy  # noqa: E402


CONTROL = "a" * 40
SOURCE = "b" * 40
TREE = "c" * 40
ENGINE = "a8afbe1e4edaeecb3e6331c102b0e58996a3737a"
LOCK = b"synthetic raw desktop lock bytes\n"
RUN = 47414539506
ARTIFACT = 3768310747
EPOCH = info.SOURCE_DATE_EPOCH
# The desktop program carries the build-info record of a release of SOURCE.
RECORD = info.record(version=payload.PRODUCT_VERSION, commit=SOURCE)
BINARIES = {
    "intcad": info.elf(RECORD, filler=b"synthetic intcad desktop bytes\n"),
    "intcad-cli": b"synthetic intcad cli bytes\n",
}


def release_environment(source=SOURCE, epoch=EPOCH):
    account, _ = payload._POLICY.account_config()
    return {
        "SOLIDCRAFT_RELEASE": "1", "SOLIDCRAFT_VERSION": payload.PRODUCT_VERSION,
        "SOLIDCRAFT_GIT_REVISION_OVERRIDE": source, "SOLIDCRAFT_WITH_MASTRA": "0",
        "SOURCE_DATE_EPOCH": str(epoch), **account,
    }


def release_evidence(source=SOURCE, epoch=EPOCH):
    environment = release_environment(source, epoch)
    canonical = json.dumps(environment, sort_keys=True, separators=(",", ":")).encode()
    return {
        "environment": environment,
        "environmentSha256": "sha256:" + hashlib.sha256(canonical).hexdigest(),
        "accountConfigSha256": payload._POLICY.account_config()[1],
    }


def expected_record(*, version=None, commit=SOURCE, epoch=EPOCH):
    return reader.expected(version=payload.PRODUCT_VERSION if version is None else version,
                           commit=commit, source_date_epoch=epoch,
                           account_values=payload._POLICY.account_config()[0])


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def encode(document):
    return json.dumps(document, indent=2, sort_keys=True).encode("utf-8")


def producer_run(*, purpose="release", lane=None, run_id=RUN, workflow_sha=CONTROL):
    """Build the inventory run object with the real protected producer."""
    if purpose == "rehearsal":
        caller = policy.REHEARSAL_CALLER_WORKFLOW_REF
        inputs = {"lane": lane}
    elif purpose == "release":
        caller = policy.CALLER_WORKFLOW_REF
        inputs = {"reuse_run_id": ""}
    elif purpose == "direct":
        caller = policy.WORKFLOW_REF
        inputs = None
    else:
        raise AssertionError(purpose)
    environment = {
        "GITHUB_EVENT_NAME": "workflow_dispatch",
        "GITHUB_REF": policy.MAIN_REF,
        "GITHUB_REF_PROTECTED": "true",
        "GITHUB_REPOSITORY": policy.REPOSITORY,
        "GITHUB_REPOSITORY_ID": str(policy.REPOSITORY_ID),
        "GITHUB_ACTOR_ID": str(policy.ACTOR_ID),
        "GITHUB_RUN_ATTEMPT": "1",
        "GITHUB_RUN_ID": str(run_id),
        "GITHUB_WORKFLOW_SHA": workflow_sha,
        "GITHUB_SHA": workflow_sha,
        "GITHUB_WORKFLOW_REF": caller,
        "CONTROL_JOB_CONTEXT": json.dumps({
            "workflow_ref": policy.WORKFLOW_REF,
            "workflow_sha": workflow_sha,
        }),
    }
    event = {
        "repository": {
            "id": policy.REPOSITORY_ID, "full_name": policy.REPOSITORY,
            "private": False, "default_branch": "main",
        },
        "sender": {"id": policy.ACTOR_ID},
    }
    if inputs is not None:
        event["inputs"] = inputs
    return policy.admit_run(environment, event)


class StreamingBuffer(io.BytesIO):
    def seek(self, *args):
        raise OSError("fixture upload is not seekable")


def provider_info(name):
    # The actual actions/upload-artifact service writes Unix regular-file 0644
    # entries and, for a streamed upload, a data descriptor.
    info = ZipInfo(name)
    info.create_system = 3
    info.external_attr = (stat.S_IFREG | 0o644) << 16
    return info


def base_inventory(*, run_id=RUN, run_attempt=1, workflow_sha=CONTROL, engine=ENGINE, source=SOURCE,
                   purpose="release", lane=None):
    return {
        "schema": "intcad-desktop-build/1",
        "run": producer_run(
            purpose=purpose, lane=lane, run_id=run_id, workflow_sha=workflow_sha,
        ),
        "candidate": {
            "ref": "refs/heads/release-candidate/0.1.4",
            "commit": SOURCE, "tree": TREE, "lock_sha256": hashlib.sha256(LOCK).hexdigest(),
        },
        # Persistence-only producer provenance, not release eligibility.
        "qualification": {
            "commit": engine, "repository": payload.PLATFORM,
            "run_id": 51003201439, "run_attempt": 2,
            "artifact_id": 17525412566, "record_sha256": "e" * 64,
        },
        "build": {
            "runner": {
                "label": "ubuntu-22.04", "environment": "github-hosted", "arch": "x86_64",
                "image_os": "ubuntu22", "image_version": "20261101.1.0", "glibc": "glibc 2.35",
            },
            "toolchain": {
                "rustc": "rustc 1.99.1 (fixture)", "cargo": "cargo 1.99.1 (fixture)",
                "target": payload.TARGET,
            },
            "apt_packages": {"build-essential": "12.9ubuntu3", "libc6": "2.35-0ubuntu3"},
            "profile": "release", "features": "default",
            "engine_source": f"git+https://github.com/{payload.PLATFORM}?rev={engine}#{engine}",
            "cargo_metadata_sha256": "f" * 64,
            "release": release_evidence(source),
            "cache": "none",
        },
        "binaries": {
            name: {
                "sha256": hashlib.sha256(content).hexdigest(), "bytes": len(content),
                "version": f"{name} {payload.PRODUCT_VERSION}",
                "interpreter": payload.INTERPRETER,
                "loader": ["linux-vdso.so.1", "/lib/x86_64-linux-gnu/libc.so.6"],
            }
            for name, content in BINARIES.items()
        },
        "tests": [
            {
                "id": test_id, "status": "passed",
                "volumes_mm3": [float(value) for value in volumes],
                "sha256": "a" * 64,
            }
            for test_id, volumes in payload.CLI_VOLUMES.items()
        ],
        "artifact": {"name": payload.ARTIFACT_NAME, "members": list(payload.MEMBERS)},
    }


class PayloadFixture(unittest.TestCase):
    def setUp(self):
        self.inventory = base_inventory()
        self.inventory_raw = encode(self.inventory)
        self.archive = self.make_archive(self.inventory_raw, BINARIES)
        self.pins = self.make_pins(self.archive, self.inventory_raw)
        self.artifact = self.make_artifact(self.archive)
        self.producer = self.make_producer(self.archive)

    def make_zip(self, members, *, compression=ZIP_DEFLATED, streaming=True):
        stream = StreamingBuffer() if streaming else io.BytesIO()
        with ZipFile(stream, "w", compression=compression) as archive:
            for name, content in members:
                info = name if isinstance(name, ZipInfo) else provider_info(name)
                archive.writestr(info, content, compress_type=compression)
        return stream.getvalue()

    def make_archive(self, inventory_raw, binaries, **kwargs):
        members = [
            (name, inventory_raw if name == "inventory.json" else binaries[name])
            for name in payload.MEMBERS
        ]
        return self.make_zip(members, **kwargs)

    def make_pins(self, archive, inventory_raw, *, binaries=None):
        binaries = BINARIES if binaries is None else binaries
        return payload.LinuxBuildPayloadPins(
            artifact_id=ARTIFACT, run_id=RUN, run_attempt=1, workflow_sha=CONTROL,
            engine_revision=ENGINE,
            source_revision=SOURCE, source_tree=TREE, lock_sha256=digest(LOCK),
            archive_sha256=digest(archive),
            inventory_sha256=digest(inventory_raw),
            inventory_bytes=len(inventory_raw),
            binaries=tuple(
                payload.LinuxBinaryPin(name=name, sha256=digest(binaries[name]), bytes=len(binaries[name]))
                for name in payload.BINARIES
            ),
        )

    def make_artifact(self, archive):
        return {
            "id": ARTIFACT, "name": payload.ARTIFACT_NAME, "expired": False,
            "size_in_bytes": len(archive), "digest": digest(archive),
            "created_at": "2026-12-06T00:00:00Z", "updated_at": "2026-12-06T00:00:01Z",
            "workflow_run": {
                "id": RUN, "repository_id": payload.REPOSITORY_ID,
                "head_repository_id": payload.REPOSITORY_ID,
                "head_branch": "main", "head_sha": CONTROL,
            },
        }

    def make_producer(self, archive):
        return {
            "schemaVersion": 1, "kind": payload.PRODUCER_KIND,
            "repositoryId": payload.REPOSITORY_ID, "runId": RUN, "runAttempt": 1,
            "workflowSha": CONTROL, "artifactId": ARTIFACT,
            "archiveSha256": digest(archive),
        }

    def bundle(self, archive, inventory_raw=None, *, binaries=None):
        inventory_raw = self.inventory_raw if inventory_raw is None else inventory_raw
        return {
            "raw": archive,
            "inventory": inventory_raw,
            "pins": self.make_pins(archive, inventory_raw, binaries=binaries),
            "artifact": self.make_artifact(archive),
            "producer": self.make_producer(archive),
        }

    def bundle_document(self, inventory, *, binaries=None):
        raw = encode(inventory)
        return self.bundle(self.make_archive(raw, binaries or BINARIES), raw, binaries=binaries)

    def verify(self, *, artifact=None, producer=None, raw=None, inventory=None, pins=None,
               expected_purpose="release", expected_lane=None):
        return payload.verify_linux_build_payload(
            artifact=self.artifact if artifact is None else artifact,
            producer=self.producer if producer is None else producer,
            raw_archive=self.archive if raw is None else raw,
            inventory_raw=self.inventory_raw if inventory is None else inventory,
            pins=self.pins if pins is None else pins,
            expected_purpose=expected_purpose,
            expected_lane=expected_lane,
        )

    def assert_refused(self, reason, **kwargs):
        with self.assertRaisesRegex(payload.LinuxBuildPayloadError, reason):
            self.verify(**kwargs)


class PayloadAcceptanceTests(PayloadFixture):
    def test_contract_is_the_existing_desktop_build_v1_artifact(self):
        self.assertEqual(payload.SCHEMA, "intcad-desktop-build/1")
        self.assertEqual(payload.PAYLOAD_KIND, "intcad-client-linux-build-payload")
        self.assertEqual(payload.PRODUCER_KIND, "intcad-client-linux-build-upload")
        self.assertEqual(payload.REPOSITORY, "intgral-ai/intcad-client")
        self.assertEqual(payload.REPOSITORY_ID, 1472230509)
        self.assertEqual(payload.ACTOR_ID, 61653609)
        self.assertEqual(
            payload.WORKFLOW_REF,
            "intgral-ai/intcad-client/.github/workflows/desktop-build.yml@refs/heads/main",
        )
        self.assertEqual(payload.ARTIFACT_NAME, "intcad-desktop-build-jammy-x86_64")
        self.assertEqual(payload.BINARIES, ("intcad", "intcad-cli"))
        self.assertEqual(payload.MEMBERS, ("intcad", "intcad-cli", "inventory.json"))
        self.assertEqual(payload.TARGET, "x86_64-unknown-linux-gnu")
        self.assertEqual(payload.ENGINE_REVISION, "a8afbe1e4edaeecb3e6331c102b0e58996a3737a")

    def test_returns_only_small_independently_pinned_facts(self):
        facts = self.verify()
        self.assertEqual(facts, {
            "schemaVersion": 1, "kind": payload.PAYLOAD_KIND,
            "repositoryId": payload.REPOSITORY_ID, "runId": RUN, "runAttempt": 1,
            "workflowSha": CONTROL, "artifactId": ARTIFACT,
            "artifactName": payload.ARTIFACT_NAME,
            "archiveSha256": digest(self.archive), "archiveBytes": len(self.archive),
            "inventorySha256": digest(self.inventory_raw),
            "inventoryBytes": len(self.inventory_raw),
            "sourceRevision": SOURCE, "sourceTree": TREE, "lockSha256": digest(LOCK),
            "engineRevision": ENGINE,
            "target": payload.TARGET,
            "binaries": {
                name: {"sha256": digest(content), "bytes": len(content)}
                for name, content in BINARIES.items()
            },
        })
        serialized = json.dumps(facts).lower()
        for forbidden in ("qualification", "eligibility", "rights", "accepted", "authorization"):
            self.assertNotIn(forbidden, serialized)

    def test_archive_length_is_not_a_caller_supplied_pin(self):
        self.assertNotIn(
            "archive_bytes",
            {item.name for item in fields(payload.LinuxBuildPayloadPins)},
        )

    def test_authenticated_artifact_metadata_is_the_archive_length_authority(self):
        # The by-ID metadata, bound to the job-output archive digest, is the
        # only length authority. A caller cannot supply a separate length, and
        # an offered body shorter or longer than that metadata is refused.
        self.assertEqual(self.verify()["archiveBytes"], len(self.archive))
        for size in (len(self.archive) + 1, 0, True, "1"):
            with self.subTest(size=size):
                self.assert_refused("size", artifact=self.artifact | {"size_in_bytes": size})

    def test_accepts_actual_provider_zip_mode_and_streamed_data_descriptor(self):
        with ZipFile(io.BytesIO(self.archive)) as archive:
            entries = archive.infolist()
            self.assertEqual([entry.filename for entry in entries], list(payload.MEMBERS))
            for entry in entries:
                self.assertTrue(entry.flag_bits & 8, "provider stream should use a data descriptor")
                self.assertEqual(stat.S_IFMT(entry.external_attr >> 16), stat.S_IFREG)
                self.assertEqual(stat.S_IMODE(entry.external_attr >> 16), 0o644)
        self.assertEqual(self.verify()["artifactId"], ARTIFACT)

        # A seekable, non-streaming ZIP is also a normal provider shape.
        archive = self.make_archive(self.inventory_raw, BINARIES, streaming=False)
        self.assertEqual(self.verify(**self.bundle(archive))["archiveSha256"], digest(archive))

    def test_validates_without_extracting_or_writing_anything(self):
        with tempfile.TemporaryDirectory() as temporary, patch.object(
            payload.ZipFile, "extract", side_effect=AssertionError("must not extract")
        ), patch.object(payload.ZipFile, "extractall", side_effect=AssertionError("must not extract")):
            original = Path.cwd()
            os.chdir(temporary)
            try:
                before = set(os.listdir(temporary))
                self.verify()
                self.assertEqual(set(os.listdir(temporary)), before)
            finally:
                os.chdir(original)

    def test_producer_platform_record_is_provenance_not_release_eligibility(self):
        changed = deepcopy(self.inventory)
        changed["qualification"]["run_id"] += 1
        changed["qualification"]["artifact_id"] += 1
        facts = self.verify(**self.bundle_document(changed))
        self.assertNotIn("qualification", json.dumps(facts).lower())
        self.assertEqual(facts["runId"], RUN)
        # Even arbitrary valid-looking provenance values are not payload facts;
        # a separate release gate must verify Platform eligibility.
        broken = deepcopy(changed)
        broken["qualification"]["record_sha256"] = "not-a-digest"
        self.assert_refused("Platform record", **self.bundle_document(broken))


class PayloadProducerContractTests(PayloadFixture):
    def test_real_producer_run_is_accepted_for_release_and_each_rehearsal_lane(self):
        cases = [("release", None), ("rehearsal", "linux"),
                 ("rehearsal", "msi"), ("rehearsal", "dmg")]
        for purpose, lane in cases:
            with self.subTest(purpose=purpose, lane=lane):
                inventory = base_inventory(purpose=purpose, lane=lane)
                run = inventory["run"]
                self.assertEqual(set(run), {
                    "repository_id", "actor_id", "run_id", "run_attempt",
                    "workflow_ref", "workflow_sha", "purpose", "lane",
                })
                self.assertEqual((run["purpose"], run["lane"]), (purpose, lane))
                bundle = self.bundle_document(inventory)
                facts = self.verify(
                    **bundle, expected_purpose=purpose, expected_lane=lane,
                )
                self.assertEqual(facts["runId"], RUN)
                self.assertEqual(facts["runAttempt"], 1)

    def test_inventory_run_must_match_the_expected_purpose_and_lane(self):
        release = self.bundle_document(base_inventory())
        self.assert_refused(
            "purpose", **release,
            expected_purpose="rehearsal", expected_lane="linux",
        )
        for lane in ("linux", "msi", "dmg"):
            with self.subTest(rehearsal_lane=lane):
                rehearsal = self.bundle_document(
                    base_inventory(purpose="rehearsal", lane=lane))
                self.assert_refused("purpose", **rehearsal)
                for other in ("linux", "msi", "dmg"):
                    if other == lane:
                        continue
                    with self.subTest(expected_lane=other):
                        self.assert_refused(
                            "lane", **rehearsal,
                            expected_purpose="rehearsal", expected_lane=other,
                        )
        direct = self.bundle_document(base_inventory(purpose="direct"))
        self.assert_refused("purpose", **direct)
        for purpose in ("direct", "other", "", None, 1, "Rehearsal"):
            with self.subTest(purpose=purpose):
                changed = base_inventory()
                changed["run"]["purpose"] = purpose
                self.assert_refused("purpose", **self.bundle_document(changed))
        changed = base_inventory(purpose="rehearsal", lane="linux")
        changed["run"]["lane"] = None
        self.assert_refused(
            "lane", **self.bundle_document(changed),
            expected_purpose="rehearsal", expected_lane="linux",
        )
        changed = base_inventory()
        changed["run"]["lane"] = "linux"
        self.assert_refused("lane", **self.bundle_document(changed))

    def test_inventory_run_requires_exactly_the_eight_admission_fields(self):
        for field in ("purpose", "lane"):
            with self.subTest(missing=field):
                changed = base_inventory()
                changed["run"].pop(field)
                self.assert_refused("inventory run", **self.bundle_document(changed))
        changed = base_inventory()
        changed["run"]["extra"] = True
        self.assert_refused("inventory run", **self.bundle_document(changed))

    def test_invalid_expected_purpose_or_lane_is_refused_before_inventory(self):
        bundle = self.bundle_document(base_inventory())
        for kwargs in (
            {"expected_purpose": "direct"},
            {"expected_purpose": "other"},
            {"expected_purpose": None},
            {"expected_purpose": "Release"},
            {"expected_purpose": "release", "expected_lane": "linux"},
            {"expected_purpose": "rehearsal", "expected_lane": None},
            {"expected_purpose": "rehearsal", "expected_lane": "windows"},
            {"expected_purpose": "rehearsal", "expected_lane": True},
        ):
            with self.subTest(kwargs=kwargs):
                self.assert_refused("expected payload", **bundle, **kwargs)


class PayloadMetadataRefusalTests(PayloadFixture):
    def test_artifact_metadata_must_be_the_independently_pinned_by_id_artifact(self):
        for change, reason in (
            ({"id": ARTIFACT + 1}, "ID"),
            ({"name": "other-artifact"}, "name"),
            ({"expired": True}, "expired"),
            ({"expired": 0}, "expired"),
            ({"size_in_bytes": len(self.archive) + 1}, "size"),
            ({"size_in_bytes": True}, "size"),
            ({"digest": digest(b"swapped archive")}, "digest"),
            ({"workflow_run": None}, "workflow"),
        ):
            with self.subTest(field=next(iter(change))):
                self.assert_refused(reason, artifact=self.artifact | change)

    def test_artifact_must_link_to_the_exact_client_run_repository_branch_and_controller(self):
        for change, reason in (
            ({"id": RUN + 1}, "run"),
            ({"id": str(RUN)}, "run"),
            ({"repository_id": payload.REPOSITORY_ID + 1}, "repository"),
            ({"head_repository_id": payload.REPOSITORY_ID + 1}, "repository"),
            ({"head_branch": "feature"}, "branch"),
            ({"head_sha": SOURCE}, "controller"),
        ):
            with self.subTest(linkage=next(iter(change))):
                self.assert_refused(
                    reason,
                    artifact=self.artifact | {"workflow_run": self.artifact["workflow_run"] | change},
                )

    def test_producer_receipt_is_required_and_must_match_the_same_approved_facts(self):
        for change, reason in (
            ({"artifactId": ARTIFACT + 1}, "artifact"),
            ({"archiveSha256": digest(b"other")}, "digest"),
            ({"runId": RUN + 1}, "run"),
            ({"runAttempt": 2}, "attempt"),
            ({"workflowSha": "1" * 40}, "controller"),
            ({"repositoryId": payload.REPOSITORY_ID + 1}, "repository"),
            ({"schemaVersion": 2}, "receipt"),
            ({"kind": "other"}, "receipt"),
        ):
            with self.subTest(field=next(iter(change))):
                self.assert_refused(reason, producer=self.producer | change)
        for producer in (
            {key: value for key, value in self.producer.items() if key != "runAttempt"},
            self.producer | {"jobId": 51},
            self.producer | {"runAttempt": True},
        ):
            with self.subTest(producer=producer):
                self.assert_refused("producer", producer=producer)

    def test_archive_size_is_bounded_before_zip_parsing(self):
        self.assertTrue(hasattr(payload, "MAX_ARCHIVE_BYTES"))
        with patch.object(payload, "MAX_ARCHIVE_BYTES", len(self.archive) - 1), patch.object(
            payload, "check_zip_members", side_effect=AssertionError("must not stream")
        ):
            self.assert_refused("size", raw=self.archive)

    def test_archive_body_or_digest_swap_cannot_reuse_the_approved_identity(self):
        other_inventory = base_inventory(run_id=RUN + 1)
        other_raw = encode(other_inventory)
        other_archive = self.make_archive(other_raw, BINARIES)
        self.assert_refused("archive", raw=other_archive)
        mutated = bytearray(self.archive)
        mutated[-1] ^= 1
        self.assert_refused("archive digest", raw=bytes(mutated))

    def test_inventory_member_digest_is_independent_of_the_archive_pin(self):
        other_inventory = base_inventory(run_id=RUN + 1)
        other_raw = encode(other_inventory)
        archive = self.make_archive(other_raw, BINARIES)
        bundle = self.bundle(archive, other_raw)
        bundle["pins"] = replace(bundle["pins"], inventory_sha256=digest(self.inventory_raw))
        self.assert_refused("inventory", **bundle)

    def test_caller_supplied_inventory_bytes_must_match_the_pin_and_the_archive(self):
        other_raw = encode(base_inventory(run_id=RUN + 1))
        bundle = self.bundle(self.archive, other_raw)
        self.assert_refused("inventory", **bundle)

        bundle = self.bundle(self.archive, self.inventory_raw)
        bundle["pins"] = replace(bundle["pins"], inventory_sha256=digest(other_raw))
        self.assert_refused("inventory", **bundle)

        bundle = self.bundle(self.archive, self.inventory_raw)
        bundle["pins"] = replace(
            bundle["pins"], inventory_bytes=len(self.inventory_raw) + 1,
        )
        self.assert_refused("inventory size", **bundle)

        for inventory in (bytearray(self.inventory_raw), "not bytes", b""):
            with self.subTest(inventory=type(inventory).__name__):
                self.assert_refused("inventory", inventory=inventory)


class PayloadInventoryRefusalTests(PayloadFixture):
    def test_rejects_cross_attempt_run_and_candidate_substitutions(self):
        changed = deepcopy(self.inventory)
        for path, value, reason in (
            (("run", "run_id"), RUN + 1, "run"),
            (("run", "run_attempt"), 2, "attempt"),
            (("run", "repository_id"), payload.REPOSITORY_ID + 1, "repository"),
            (("run", "actor_id"), payload.ACTOR_ID + 1, "actor"),
            (("run", "workflow_ref"), "other/workflow@refs/heads/main", "workflow"),
            (("run", "workflow_sha"), SOURCE, "controller"),
            (("candidate", "commit"), "1" * 40, "revision"),
            (("candidate", "tree"), "1" * 40, "tree"),
            (("candidate", "lock_sha256"), "1" * 64, "lock"),
            (("candidate", "ref"), "refs/heads/../main", "ref"),
        ):
            with self.subTest(path=path):
                changed = deepcopy(self.inventory)
                changed[path[0]][path[1]] = value
                self.assert_refused(reason, **self.bundle_document(changed))

    def test_rejects_nonrelease_profile_build_target_or_artifact_shape(self):
        for path, value, reason in (
            (("build", "profile"), "debug", "release"),
            (("build", "features"), "extra", "release"),
            (("build", "toolchain", "target"), "aarch64-unknown-linux-gnu", "target"),
            (("build", "engine_source"),
             f"git+https://github.com/{payload.PLATFORM}?rev={'1' * 40}#{'1' * 40}", "Engine"),
            (("build", "cargo_metadata_sha256"), "not-a-digest", "Cargo"),
            (("artifact", "name"), "other", "artifact"),
            (("artifact", "members"), ["intcad", "inventory.json"], "members"),
            (("schema",), "intcad-desktop-build/2", "schema"),
        ):
            with self.subTest(path=path):
                changed = deepcopy(self.inventory)
                target = changed
                for key in path[:-1]:
                    target = target[key]
                target[path[-1]] = value
                self.assert_refused(reason, **self.bundle_document(changed))

    def test_rejects_coherent_engine_substitution_not_in_independent_pins(self):
        # The producer's build and persisted qualification agree with each
        # other, but neither may override the independently pinned Engine.
        changed = base_inventory(engine="2" * 40)
        raw = encode(changed)
        archive = self.make_archive(raw, BINARIES)
        self.assert_refused("Engine", **self.bundle(archive, raw))

    def test_engine_pin_must_name_the_trusted_producer_revision(self):
        self.assert_refused(
            "Engine", pins=replace(self.pins, engine_revision="2" * 40),
        )

    def test_rejects_binary_or_smoke_test_evidence_that_differs_from_the_pins(self):
        for path, value, reason in (
            (("binaries", "intcad", "sha256"), "1" * 64, "binary digest"),
            (("binaries", "intcad-cli", "bytes"), len(BINARIES["intcad-cli"]) + 1, "binary size"),
            (("binaries", "intcad", "version"), "intcad 9.9.9", "version"),
            (("binaries", "intcad-cli", "interpreter"), "/lib/ld-other.so", "interpreter"),
            (("tests", 0, "status"), "failed", "test"),
        ):
            with self.subTest(path=path):
                changed = deepcopy(self.inventory)
                target = changed
                for key in path[:-1]:
                    target = target[key]
                target[path[-1]] = value
                self.assert_refused(reason, **self.bundle_document(changed))
        changed = deepcopy(self.inventory)
        changed["binaries"].pop("intcad-cli")
        self.assert_refused("binary", **self.bundle_document(changed))

    def test_rejects_malformed_inventory_json_or_extra_and_missing_fields(self):
        for raw, reason in (
            (b"not JSON", "inventory JSON"),
            (b'{"schema":"intcad-desktop-build/1","schema":"intcad-desktop-build/1"}', "inventory JSON"),
            (b'{"schema": NaN}', "inventory JSON"),
        ):
            with self.subTest(raw=raw):
                archive = self.make_archive(raw, BINARIES)
                self.assert_refused(reason, **self.bundle(archive, raw))
        for mutate, reason in (
            (lambda document: document.pop("build"), "inventory"),
            (lambda document: document.update({"extra": True}), "inventory"),
            (lambda document: document["run"].pop("run_attempt"), "inventory"),
            (lambda document: document["qualification"].pop("record_sha256"), "Platform record"),
        ):
            with self.subTest(mutate=mutate):
                changed = deepcopy(self.inventory)
                mutate(changed)
                self.assert_refused(reason, **self.bundle_document(changed))

    def test_rejects_oversized_inventory_before_parsing(self):
        raw = self.inventory_raw + b" " * payload.MAX_INVENTORY_BYTES
        archive = self.make_archive(raw, BINARIES)
        self.assert_refused("inventory", **self.bundle(archive, raw))


class PayloadZipRefusalTests(PayloadFixture):
    def test_rejects_missing_or_extra_members_even_with_matching_archive_pin(self):
        for members in (
            [],
            [(name, self.inventory_raw if name == "inventory.json" else BINARIES[name])
             for name in payload.MEMBERS] + [("extra", b"extra")],
            [(name, self.inventory_raw if name == "inventory.json" else BINARIES[name])
             for name in payload.MEMBERS if name != "intcad-cli"],
            [("nested/" + name, self.inventory_raw if name == "inventory.json" else BINARIES[name])
             for name in payload.MEMBERS],
        ):
            with self.subTest(members=[name for name, _ in members]):
                archive = self.make_zip(members)
                self.assert_refused("member set", **self.bundle(archive))

    def test_rejects_duplicate_member_names(self):
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            archive = self.make_zip([
                ("intcad", BINARIES["intcad"]),
                ("intcad", BINARIES["intcad"]),
                ("intcad-cli", BINARIES["intcad-cli"]),
                ("inventory.json", self.inventory_raw),
            ])
        self.assert_refused("member set", **self.bundle(archive))

    def test_rejects_symlink_and_directory_members_with_a_valid_archive_pin(self):
        symlink = ZipInfo("intcad")
        symlink.create_system = 3
        symlink.external_attr = (stat.S_IFLNK | 0o777) << 16
        directory = ZipInfo("intcad-cli")
        directory.create_system = 0
        directory.external_attr = 0x10
        for entry in (symlink, directory):
            with self.subTest(mode=entry.external_attr):
                members = [(entry, BINARIES["intcad"]), ("intcad-cli", BINARIES["intcad-cli"]),
                           ("inventory.json", self.inventory_raw)]
                if entry.filename == "intcad-cli":
                    members[0], members[1] = ("intcad", BINARIES["intcad"]), (entry, BINARIES["intcad-cli"])
                archive = self.make_zip(members)
                self.assert_refused("regular file", **self.bundle(archive))

    def test_rejects_a_swapped_binary_body_even_when_the_zip_pin_is_updated(self):
        swapped = dict(BINARIES)
        swapped["intcad"] = b"Z" * len(BINARIES["intcad"])
        archive = self.make_archive(self.inventory_raw, swapped)
        self.assert_refused("digest", **self.bundle(archive))

    def test_rejects_non_zip_and_unsupported_compression(self):
        raw = b"not a ZIP archive"
        archive = self.make_archive(self.inventory_raw, BINARIES, compression=ZIP_BZIP2)
        for candidate in (raw, archive):
            with self.subTest(length=len(candidate)):
                self.assert_refused("archive", **self.bundle(candidate))

    def test_rejects_invalid_pins_before_reading_the_archive(self):
        for pins, reason in (
            (replace(self.pins, artifact_id=0), "pins"),
            (replace(self.pins, run_attempt=2), "first attempt"),
            (replace(self.pins, workflow_sha="A" * 40), "controller"),
            (replace(self.pins, engine_revision="x"), "Engine"),
            (replace(self.pins, source_revision="x"), "revision"),
            (replace(self.pins, archive_sha256="sha256:0"), "archive"),
            (replace(self.pins, inventory_sha256="sha256:0"), "inventory"),
            (replace(self.pins, inventory_bytes=0), "inventory size"),
            (replace(self.pins, binaries=self.pins.binaries[:1]), "binary"),
        ):
            with self.subTest(reason=reason):
                self.assert_refused(reason, pins=pins)


class ReleaseEvidenceTests(PayloadFixture):
    def test_inventory_records_the_release_values_the_controller_derived(self):
        self.verify()
        evidence = self.inventory["build"]["release"]
        self.assertEqual(evidence["accountConfigSha256"], "sha256:" + hashlib.sha256(
            payload._POLICY.ACCOUNT_CONFIG_PATH.read_bytes()).hexdigest())

    def test_rejects_missing_or_inconsistent_release_evidence(self):
        good = self.inventory["build"]["release"]
        environment = good["environment"]
        for label, value, reason in (
            ("missing", None, "inventory build"),
            ("not a release", release_evidence() | {"environment": environment | {"SOLIDCRAFT_RELEASE": "0"}},
             "release"),
            ("other commit", release_evidence("1" * 40), "release"),
            ("other version", release_evidence() | {
                "environment": environment | {"SOLIDCRAFT_VERSION": "9.9.9"}}, "release"),
            ("other account", release_evidence() | {
                "environment": environment | {"INTCAD_PRODUCT_HTTPS_ORIGIN": "https://other.example.test"}},
             "release"),
            ("malformed epoch", release_evidence(epoch="1.5"), "release"),
            ("environment digest", good | {"environmentSha256": "sha256:" + "0" * 64}, "release"),
            ("account file digest", good | {"accountConfigSha256": "sha256:" + "0" * 64}, "release"),
            ("extra field", good | {"extra": True}, "release"),
        ):
            with self.subTest(label=label):
                changed = deepcopy(self.inventory)
                if value is None:
                    changed["build"].pop("release")
                else:
                    changed["build"]["release"] = value
                self.assert_refused(reason, **self.bundle_document(changed))


class ColdBuildTests(PayloadFixture):
    """A release payload is built cold: its inventory records no compiler cache."""

    def test_accepts_a_payload_built_without_a_compiler_cache(self):
        self.assertEqual(self.inventory["build"]["cache"], "none")
        self.verify()

    def test_refuses_a_payload_whose_evidence_shows_a_cache(self):
        for label, value, reason in (
            ("missing", None, "inventory build"),
            ("offered snapshot", "sccache", "compiler cache"),
            ("restored", "restored", "compiler cache"),
            ("capitalised", "None", "compiler cache"),
            ("not a string", False, "compiler cache"),
            ("object", {"kind": "none"}, "compiler cache"),
        ):
            with self.subTest(label=label):
                changed = deepcopy(self.inventory)
                if value is None:
                    changed["build"].pop("cache")
                else:
                    changed["build"]["cache"] = value
                self.assert_refused(reason, **self.bundle_document(changed))


class BuildInfoTests(PayloadFixture):
    def check(self, *, raw=None, pins=None, expected=None):
        return payload.verify_linux_build_info(
            raw_archive=self.archive if raw is None else raw,
            pins=self.pins if pins is None else pins,
            expected=expected_record() if expected is None else expected,
        )

    def assert_build_info_refused(self, reason, **kwargs):
        with self.assertRaisesRegex(payload.LinuxBuildPayloadError, reason):
            self.check(**kwargs)

    def test_the_shipped_desktop_program_carries_one_matching_record(self):
        facts = self.check()
        self.assertEqual(facts, [{"slice": "elf", "offset": BINARIES["intcad"].index(RECORD),
                                  "fields": expected_record().fields()}])

    def test_rejects_a_program_without_or_with_a_wrong_record(self):
        for label, intcad, reason in (
            ("missing", info.elf(filler=b"no record\n"), "no build-info record"),
            ("duplicated", info.elf(RECORD, RECORD), "2 build-info records"),
            ("not a release", info.elf(info.record(release="0", version=payload.PRODUCT_VERSION,
                                                   commit=SOURCE)), "field release"),
            ("other commit", info.elf(info.record(version=payload.PRODUCT_VERSION)), "field commit"),
            ("other version", info.elf(info.record(version="0.1.3", commit=SOURCE)), "field version"),
            ("other date", info.elf(info.record(version=payload.PRODUCT_VERSION, commit=SOURCE,
                                                date="2026-12-16")), "field date"),
            ("no account", info.elf(info.record(version=payload.PRODUCT_VERSION, commit=SOURCE,
                                                account="none")), "field account"),
            ("truncated", info.elf(filler=b"") + RECORD[:-1], "truncated"),
            ("not ELF", RECORD, "ELF"),
        ):
            with self.subTest(label=label):
                binaries = dict(BINARIES) | {"intcad": intcad}
                bundle = self.bundle(self.make_archive(self.inventory_raw, binaries), binaries=binaries)
                self.assert_build_info_refused(reason, raw=bundle["raw"], pins=bundle["pins"])

    def test_the_expectation_must_name_the_pinned_candidate(self):
        self.assert_build_info_refused("candidate", expected=expected_record(commit="1" * 40))

    def test_the_archive_and_program_must_be_the_pinned_bytes(self):
        self.assert_build_info_refused("archive digest", raw=self.archive + b"x")
        swapped = dict(BINARIES) | {"intcad": info.elf(RECORD, filler=b"other bytes of a release\n")}
        archive = self.make_archive(self.inventory_raw, swapped)
        self.assert_build_info_refused(
            "digest", raw=archive, pins=replace(self.pins, archive_sha256=digest(archive)))


if __name__ == "__main__":
    unittest.main(verbosity=2)
