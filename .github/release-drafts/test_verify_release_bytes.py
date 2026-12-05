"""CLI readback tests using only synthetic bytes and provenance."""

from copy import copy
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

from test_client_release_contract import EXPECTED, expected, inventory_rows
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


class ReleaseByteTests(unittest.TestCase):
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
        self.receipts = root / "origins.json"

        release = expected(run_attempt=2)
        self.current = release.run_id, release.run_attempt
        # Shared Linux transports and distinct Windows/macOS transports.
        rows = []
        self.origins = {}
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
        for name, members in self.uploads.items():
            self.fetch_fixture(name, fixture_zip(members), *self.current)
        for row in rows:
            row["archive_sha256"] = self.origins[row["archive_name"]]["sha256"]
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

    def fetch_fixture(self, name, archive_bytes, run, attempt):
        # The simulated provider's original run and attempt travel with the
        # downloaded bytes, rather than being inferred from the controller.
        (self.transports / name).write_bytes(archive_bytes)
        self.origins[name] = {"runId": run, "runAttempt": attempt, "sha256": sha(archive_bytes)}

    def replace_download_and_pins(self, archive_bytes):
        # Keep raw transport identity valid to exercise member validation alone.
        name = self.transport.name
        self.fetch_fixture(name, archive_bytes, *self.current)
        for row, offered in zip(self.expected["assets"], self.inventory["rows"]):
            if row["archive_name"] == name:
                row["archive_sha256"] = self.origins[name]["sha256"]
                offered["transportArchive"]["sha256"] = row["archive_sha256"]
        self.save()

    def save(self):
        for path, value in ((self.independent, self.expected), (self.offer, self.inventory),
                            (self.receipts, self.origins)):
            path.write_text(json.dumps(value), encoding="utf-8")
        self.expectation_pin = sha(self.independent.read_bytes())
        self.origin_pin = sha(self.receipts.read_bytes())

    def readback(self, *, attempt=None, contract=None):
        return subprocess.run(
            [sys.executable, "-B", str(HERE / "verify_release_bytes.py"),
             "--contract", str(contract or HERE / "client_release_formats.v1.json"),
             "--expected", str(self.independent), "--expected-sha256", self.expectation_pin,
             "--inventory", str(self.offer), "--origins", str(self.receipts),
             "--origins-sha256", self.origin_pin,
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
        self.assertIn("8 packages and 3 transports", result.stdout)
        self.assertIn("run 9101/2", result.stdout)
        self.assertIn("no release authorization", result.stdout)

    def test_streamed_zip_with_data_descriptor(self):
        self.replace_download_and_pins(fixture_zip(self.uploads[self.transport.name], streaming=True))
        result = self.readback()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("8 packages and 3 transports", result.stdout)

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

    def test_previous_attempt_download_refused_with_identical_zip_bytes(self):
        name = self.transport.name
        earlier_zip = fixture_zip(self.uploads[name])
        self.assertEqual(earlier_zip, self.transport.read_bytes())
        self.fetch_fixture(name, earlier_zip, self.current[0], self.current[1] - 1)
        self.save()
        self.refuses("transport origin run/attempt mismatch")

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

    def test_receipt_must_bind_the_measured_transport_digest(self):
        self.origins[self.transport.name]["sha256"] = sha(b"different transport")
        self.save()
        self.refuses("transport origin digest mismatch")

    def test_missing_origin_receipt(self):
        self.origins.pop(self.transport.name)
        self.save()
        self.refuses("transport origin set mismatch")

    def test_inventory_and_expectations_cannot_be_a_coherent_old_attempt(self):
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
        self.independent.write_bytes(self.independent.read_bytes() + b"\n")
        self.refuses("expectation digest mismatch")
        self.save()
        self.receipts.write_bytes(self.receipts.read_bytes() + b"\n")
        self.refuses("origin digest mismatch")

    def test_contract_bytes_must_match_the_independent_pin(self):
        other = self.offer.parent / "changed-contract.json"
        other.write_bytes((HERE / "client_release_formats.v1.json").read_bytes() + b"\n")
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
