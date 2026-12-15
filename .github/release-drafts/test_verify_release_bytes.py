"""CLI readback tests using only synthetic bytes and provenance."""

from copy import copy
from datetime import datetime, timezone
import hashlib
import io
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import unittest
from zipfile import ZipFile, ZipInfo, ZIP_BZIP2, ZIP_DEFLATED
import zlib

from test_client_release_contract import (
    EXPECTED, canonical, expected, inventory_rows, shipped_value,
)
from test_release_upload_receipts import emit, emitter_env
import verify_release_bytes as verifier


HERE = Path(__file__).resolve().parent


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


class StreamingBuffer(io.BytesIO):
    def seek(self, *args):
        raise OSError("fixture upload is not seekable")


def fixture_zip(members, compression=ZIP_DEFLATED, *, streaming=False):
    stream = StreamingBuffer() if streaming else io.BytesIO()
    with ZipFile(stream, "w", compression=compression) as archive:
        for name, content in members:
            info = ZipInfo(name) if isinstance(name, str) else name
            archive.writestr(info, content, compress_type=compression)
    return stream.getvalue()


def fixture_contract(git_source):
    """The shipped contract with the Flatpak's Git source pinned to fixture bytes."""
    value = shipped_value()
    for row in value["formats"]:
        if row["format"] == "flatpak":
            row["supplemental"] = [{"name": "git-2.56.1.tar.xz", "bytes": len(git_source),
                                    "sha256": sha(git_source)}]
    return canonical(value)


def fixture_lock(git_source):
    """A tool lock whose git-source entry is the fixture archive."""
    return canonical({"schemaVersion": 1, "kind": "intcad-client-package-tools-lock",
                      "runners": {}, "tools": [{
                          "name": "git-source", "version": "2.56.1",
                          "url": "https://www.kernel.org/pub/software/scm/git/git-2.56.1.tar.xz",
                          "sha256": sha(git_source), "bytes": len(git_source),
                          "format": "tar.xz", "runner": None, "executable": None,
                          "measured": True}]})


class ReleaseByteTests(unittest.TestCase):
    run_attempt = 2

    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        self.packages = root / "packages"
        self.transports = root / "transports"
        self.packages.mkdir()
        self.transports.mkdir()
        self.independent = root / "expected.json"
        self.offer = root / "inventory.json"
        self.receipts = root / "upload-receipts.json"
        self.observations = root / "downloads.json"
        # The Flatpak's supplemental file: a stand-in for Git's source archive,
        # with a contract and a tool lock (trusted control, outside the stage)
        # that pin its size and digest.
        self.supplemental = root / "supplemental"
        self.supplemental.mkdir()
        self.git_source = self.supplemental / "git-2.56.1.tar.xz"
        self.git_source.write_bytes(b"fixture git source archive\n")
        control = tempfile.TemporaryDirectory()
        self.addCleanup(control.cleanup)
        self.control = Path(control.name)
        self.contract = self.control / "client_release_formats.v1.json"
        self.contract.write_bytes(fixture_contract(self.git_source.read_bytes()))
        self.tool_lock = self.control / "package_tools.lock.json"
        self.tool_lock.write_bytes(fixture_lock(self.git_source.read_bytes()))

        release = expected(self.contract.read_bytes(), run_attempt=self.run_attempt)
        self.current = release.run_id, release.run_attempt
        self.repository_id = 8765
        # Shared Linux transports and distinct Windows/macOS transports.
        rows = []
        self.upload_receipts = {}
        self.downloads = {}
        self.uploads = {}
        for target, format_, name, digest, _, _, source in EXPECTED:
            content = f"package:{target}:{format_}".encode()
            self.assertEqual(sha(content), digest)
            (self.packages / name).write_bytes(content)
            transport_name = f"fixture-{target}.zip"
            self.uploads.setdefault(transport_name, []).append((name, content))
            rows.append({
                "target": target, "format": format_, "name": name, "sha256": digest,
                "archive_name": transport_name, "source_binary_sha256": source,
            })
        for artifact_id, (name, members) in enumerate(self.uploads.items(), start=8001):
            self.fetch_fixture(name, fixture_zip(members), artifact_id, *self.current)
        for row in rows:
            row["archive_sha256"] = self.downloads[row["archive_name"]]["metadata"]["digest"]
        self.expected = vars(release) | {"assets": rows}
        offered_rows = inventory_rows(release)
        for offered, pinned in zip(offered_rows, rows):
            offered["transportArchive"] = {"name": pinned["archive_name"], "sha256": pinned["archive_sha256"]}
        self.inventory = {
            "schemaVersion": 1, "kind": "intcad-client-release-inventory", "version": release.version,
            "sourceRevision": release.source_sha, "runId": self.current[0], "runAttempt": self.current[1],
            "contractSha256": release.contract_sha256, "qualificationSha256": release.qualification_sha256,
            "rows": offered_rows,
        }
        self.package = self.packages / rows[0]["name"]
        self.transport = self.transports / rows[0]["archive_name"]
        self.save()

    def fixture_receipt(self, name, artifact_id, digest, run, attempt):
        result = emit(emitter_env(name, artifact_id, digest.removeprefix("sha256:"),
                                  self.repository_id, run, attempt))
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def fetch_fixture(self, name, archive_bytes, artifact_id, run, attempt):
        digest = sha(archive_bytes)
        self.upload_receipts[name] = self.fixture_receipt(name, artifact_id, digest, run, attempt)
        (self.transports / name).write_bytes(archive_bytes)
        # The independent fetch side only sees the by-ID REST metadata; it
        # deliberately has no attempt field and does not synthesize one.
        self.downloads[name] = {
            "requestedArtifactId": artifact_id,
            "metadata": {"id": artifact_id, "name": f"intcad-r{run}-a{attempt}-{name}",
                         "digest": digest, "expired": False,
                         "workflow_run": {"id": run, "repository_id": self.repository_id,
                                          "head_repository_id": self.repository_id}},
        }

    def replace_download_and_pins(self, archive_bytes):
        # Keep raw transport identity valid to exercise member validation alone.
        name = self.transport.name
        artifact_id = self.downloads[name]["requestedArtifactId"]
        self.fetch_fixture(name, archive_bytes, artifact_id, *self.current)
        for row, offered in zip(self.expected["assets"], self.inventory["rows"]):
            if row["archive_name"] == name:
                row["archive_sha256"] = self.downloads[name]["metadata"]["digest"]
                offered["transportArchive"]["sha256"] = row["archive_sha256"]
        self.save()

    def save(self):
        for path, value in ((self.independent, self.expected), (self.offer, self.inventory),
                            (self.receipts, list(self.upload_receipts.values())),
                            (self.observations, self.downloads)):
            path.write_text(json.dumps(value), encoding="utf-8")
        self.expectation_pin = sha(self.independent.read_bytes())
        self.receipt_pin = sha(self.receipts.read_bytes())
        self.download_pin = sha(self.observations.read_bytes())

    def readback(self, *, attempt=None, contract=None):
        return subprocess.run(
            [sys.executable, "-B", str(HERE / "verify_release_bytes.py"),
             "--contract", str(contract or self.contract),
             "--supplemental", str(self.supplemental),
             "--expected", str(self.independent), "--expected-sha256", self.expectation_pin,
             "--inventory", str(self.offer), "--upload-receipts", str(self.receipts),
             "--upload-receipts-sha256", self.receipt_pin, "--downloads", str(self.observations),
             "--downloads-sha256", self.download_pin, "--repository-id", str(self.repository_id),
             "--run-id", str(self.current[0]), "--run-attempt", str(attempt or self.current[1]),
             "--packages", str(self.packages), "--transports", str(self.transports)],
            capture_output=True, text=True, timeout=5,
        )

    def refuses(self, reason, **kwargs):
        result = self.readback(**kwargs)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(reason, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_eight_packages_and_three_distinct_transports(self):
        result = self.readback()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("8 packages, 3 transports and 1 supplemental file", result.stdout)
        self.assertIn("run 9101/2", result.stdout)
        self.assertIn("no release authorization", result.stdout)

    def test_streamed_zip_with_data_descriptor(self):
        self.replace_download_and_pins(fixture_zip(self.uploads[self.transport.name], streaming=True))
        result = self.readback()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("8 packages, 3 transports", result.stdout)

    def test_the_flatpak_needs_its_git_source_archive(self):
        content = self.git_source.read_bytes()
        self.git_source.unlink()
        self.refuses("supplemental file set mismatch")
        self.git_source.write_bytes(content + b"changed")
        self.refuses("supplemental digest mismatch")
        self.git_source.write_bytes(content)
        (self.supplemental / "git-2.56.2.tar.xz").write_bytes(content)
        self.refuses("supplemental file set mismatch")

    def test_supplemental_files_follow_the_formats_released(self):
        from client_release_contract import load_contract
        contract = load_contract(self.contract.read_bytes())
        # The archive without the Flatpak, or the Flatpak without the archive.
        with self.assertRaisesRegex(verifier.Blocked, "supplemental file set mismatch"):
            verifier.verify_supplemental(self.supplemental, contract, {"deb", "rpm"})
        self.assertEqual(verifier.verify_supplemental(self.supplemental, contract,
                                                      {"deb", "flatpak"}), 1)
        self.git_source.unlink()
        self.assertEqual(verifier.verify_supplemental(self.supplemental, contract, {"deb"}), 0)
        with self.assertRaisesRegex(verifier.Blocked, "supplemental file set mismatch"):
            verifier.verify_supplemental(self.supplemental, contract, {"flatpak"})

    def test_missing_or_extra_file_in_either_directory(self):
        for path, label in ((self.package, "package"), (self.transport, "transport")):
            with self.subTest(label=label):
                content = path.read_bytes()
                path.unlink()
                self.refuses(f"{label} file set mismatch")
                path.write_bytes(content)
                extra = path.parent / "extra"
                extra.write_bytes(b"extra")
                self.refuses(f"{label} file set mismatch")
                extra.unlink()

    def test_hash_mismatch_for_package_or_transport(self):
        for path, label in ((self.package, "package"), (self.transport, "transport")):
            with self.subTest(label=label):
                content = path.read_bytes()
                path.write_bytes(b"changed")
                self.refuses(f"{label} digest mismatch")
                path.write_bytes(content)

    def test_reused_upload_output_fails_even_with_matching_rest_metadata_and_zip(self):
        name = self.transport.name
        downloaded = self.downloads[name]
        digest = downloaded["metadata"]["digest"]
        self.assertEqual(digest, sha(self.transport.read_bytes()))
        self.upload_receipts[name] = self.fixture_receipt(
            name, downloaded["requestedArtifactId"], digest, self.current[0], 1,
        )
        self.save()
        self.refuses("upload receipt run/attempt mismatch")

    def test_old_artifact_id_cannot_be_restamped_by_an_emitter_in_current_attempt(self):
        name = self.transport.name
        # The protected verifier sees a new receipt for old action outputs,
        # but the by-ID observation still names the original attempt.
        self.downloads[name]["metadata"]["name"] = f"intcad-r9101-a1-{name}"
        self.save()
        self.refuses("download artifact name mismatch")

    def test_loose_package_cannot_substitute_for_wrong_bytes_inside_zip(self):
        name, content = self.uploads[self.transport.name][0]
        self.replace_download_and_pins(fixture_zip([(name, b"Z" * len(content))]))
        self.refuses("transport member digest mismatch")

    def test_zip_member_size_must_match_the_independently_measured_package(self):
        name, content = self.uploads[self.transport.name][0]
        self.replace_download_and_pins(fixture_zip([(name, content + b"extra")]))
        self.refuses("transport member size mismatch")

    def test_zip_member_set_must_be_exact_without_duplicates(self):
        pair = self.uploads[self.transport.name][0]
        for members in ([], [pair, ("extra.txt", b"extra")], [("nested/" + pair[0], pair[1])]):
            with self.subTest(members=members):
                self.replace_download_and_pins(fixture_zip(members))
                self.refuses("transport member set mismatch")
        with self.assertWarnsRegex(UserWarning, "Duplicate name"):
            duplicate = fixture_zip([pair, pair])
        self.replace_download_and_pins(duplicate)
        self.refuses("transport member set mismatch")

    def test_zip_symlink_member_cannot_pass_as_a_regular_package(self):
        name, content = self.uploads[self.transport.name][0]
        entry = ZipInfo(name)
        entry.create_system = 3
        entry.external_attr = (stat.S_IFLNK | 0o777) << 16
        self.replace_download_and_pins(fixture_zip([(entry, content)]))
        self.refuses("transport member must be a regular file")

    def test_zip_directory_marker_cannot_pass_as_a_regular_package(self):
        name, content = self.uploads[self.transport.name][0]
        entry = ZipInfo(name)
        entry.create_system = 0  # MS-DOS file attributes
        entry.external_attr = 0x10  # directory
        self.replace_download_and_pins(fixture_zip([(entry, content)]))
        self.refuses("transport member must be a regular file")

    def test_non_zip_or_unsupported_compression_is_refused(self):
        self.replace_download_and_pins(b"not a zip")
        self.refuses("invalid transport ZIP")
        self.replace_download_and_pins(fixture_zip(self.uploads[self.transport.name], ZIP_BZIP2))
        self.refuses("unsupported transport ZIP member")

    def test_upload_receipt_digest_must_match_independent_transport_pin(self):
        self.upload_receipts[self.transport.name]["sha256"] = sha(b"different transport")
        self.save()
        self.refuses("upload receipt digest mismatch")

    def test_missing_upload_receipt(self):
        self.upload_receipts.pop(self.transport.name)
        self.save()
        self.refuses("upload receipt set mismatch")

    def test_duplicate_artifact_ids_are_refused(self):
        first, second, *_ = self.upload_receipts.values()
        second["artifactId"] = first["artifactId"]
        self.save()
        self.refuses("duplicate upload artifact ID")

    def test_downloads_must_cover_exact_transport_set(self):
        self.downloads.pop(self.transport.name)
        self.save()
        self.refuses("download observation set mismatch")

    def test_download_request_and_api_id_both_match_upload_receipt(self):
        item = self.downloads[self.transport.name]
        for record, key in ((item, "requestedArtifactId"), (item["metadata"], "id")):
            with self.subTest(key=key):
                original = record[key]
                record[key] = original + 100
                self.save()
                self.refuses("download artifact ID mismatch")
                record[key] = original

    def test_download_metadata_is_independently_bound_to_the_upload(self):
        metadata = self.downloads[self.transport.name]["metadata"]
        for record, key, change, reason in (
            (metadata, "digest", sha(b"wrong archive"), "download digest mismatch"),
            (metadata, "name", "other.zip", "download artifact name mismatch"),
            (metadata, "expired", True, "download artifact is expired"),
            (metadata["workflow_run"], "id", self.current[0] + 1, "download run/repository mismatch"),
            (metadata["workflow_run"], "repository_id", self.repository_id + 1,
             "download run/repository mismatch"),
        ):
            with self.subTest(key=key):
                original = record[key]
                record[key] = change
                self.save()
                self.refuses(reason)
                record[key] = original

    def test_wrong_upload_repository_is_refused(self):
        self.upload_receipts[self.transport.name]["repositoryId"] += 1
        self.save()
        self.refuses("upload receipt repository mismatch")

    def test_inventory_and_expectations_cannot_be_a_coherent_other_attempt(self):
        self.refuses("expected run/attempt mismatch", attempt=3)
        self.inventory["runAttempt"] = 1
        self.save()
        self.refuses("inventory run attempt")

    def test_inventory_must_still_declare_exactly_eight(self):
        row = self.inventory["rows"].pop()
        self.save()
        self.refuses("exactly eight rows")
        self.inventory["rows"].extend([row, row])
        self.save()
        self.refuses("exactly eight rows")

    def test_pins_are_independent_of_offered_metadata(self):
        for path, label in ((self.independent, "expectation"), (self.receipts, "upload receipts"),
                            (self.observations, "downloads")):
            with self.subTest(label=label):
                path.write_bytes(path.read_bytes() + b"\n")
                self.refuses(f"{label} digest mismatch")
                self.save()

    def test_contract_bytes_must_match_the_independent_pin(self):
        other = self.offer.parent / "changed-contract.json"
        other.write_bytes(self.contract.read_bytes() + b"\n")
        self.refuses("expected contract digest", contract=other)

    def test_non_regular_entries_and_links_are_refused(self):
        content = self.package.read_bytes()
        outside = self.packages.parent / "outside"
        outside.write_bytes(content)
        self.package.unlink()
        self.package.symlink_to(outside)
        self.refuses("cannot open package file")
        self.package.unlink()
        os.link(outside, self.package)
        self.refuses("package must be a regular file with exactly one link")
        self.package.unlink()
        os.mkfifo(self.package)
        self.refuses("package must be a regular file with exactly one link")
        self.package.unlink()
        self.package.mkdir()
        self.refuses("package must be a regular file with exactly one link")


class PayloadReadbackTests(unittest.TestCase):
    def test_local_header_requires_agreement_with_the_member_metadata(self):
        self.assertTrue(hasattr(verifier, "read_local_header"), "local metadata check not implemented")
        raw = fixture_zip([("package", b"plain synthetic text")])
        with ZipFile(io.BytesIO(raw)) as archive:
            entry = archive.infolist()[0]
        self.assertFalse(verifier.read_local_header(io.BytesIO(raw), entry))
        for field in ("CRC", "compress_size", "file_size"):
            with self.subTest(field=field):
                different = copy(entry)
                setattr(different, field, getattr(entry, field) + 1)
                with self.assertRaisesRegex(verifier.Blocked, "inconsistent transport ZIP header"):
                    verifier.read_local_header(io.BytesIO(raw), different)

    def test_deflate_measurement_requires_a_complete_bounded_stream(self):
        self.assertTrue(hasattr(verifier, "measure_payload"), "bounded payload measurement not implemented")
        content = b"plain synthetic text" * 70_000
        encoder = zlib.compressobj(wbits=-zlib.MAX_WBITS)
        raw = encoder.compress(content) + encoder.flush()
        read = verifier.measure_payload
        self.assertEqual(
            read(io.BytesIO(raw), len(raw), ZIP_DEFLATED, len(content)),
            (sha(content), zlib.crc32(content)),
        )
        with self.assertRaisesRegex(verifier.Blocked, "size mismatch"):
            read(io.BytesIO(raw), len(raw), ZIP_DEFLATED, len(content) - 1)
        with self.assertRaisesRegex(verifier.Blocked, "incomplete transport ZIP stream"):
            read(io.BytesIO(raw[:-1]), len(raw) - 1, ZIP_DEFLATED, len(content))
        with self.assertRaisesRegex(verifier.Blocked, "trailing transport ZIP stream data"):
            read(io.BytesIO(raw + b"more"), len(raw) + 4, ZIP_DEFLATED, len(content))


class ProducerSnapshotTests(unittest.TestCase):
    NOW = datetime(2026, 12, 6, 0, 1, tzinfo=timezone.utc)

    def record(self, **changes):
        return {
            "schemaVersion": 1,
            "kind": verifier.PRODUCER_KIND,
            "repositoryId": 8765,
            "runId": 9101,
            "runAttempt": 1,
            "workflowSha": "a" * 40,
            "capturedAt": "2026-12-06T00:00:00Z",
            "expiresAt": "2026-12-06T00:05:00Z",
            "schedulerSha256": sha(b"historical scheduler"),
        } | changes

    def test_producer_must_be_the_first_attempt_without_a_promotion_context(self):
        record = self.record()
        self.assertEqual(verifier.check_producer_snapshot(record, now=self.NOW), {
            "repositoryId": 8765, "runId": 9101, "runAttempt": 1, "workflowSha": "a" * 40,
        })
        for attempt in (2, 3):
            with self.subTest(attempt=attempt), self.assertRaisesRegex(
                verifier.Blocked, "historical producer run attempt must be the first attempt",
            ):
                verifier.check_producer_snapshot(self.record(runAttempt=attempt), now=self.NOW)
