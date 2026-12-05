"""CLI readback tests using only synthetic bytes and provenance."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_client_release_contract import EXPECTED, expected, inventory_rows


HERE = Path(__file__).resolve().parent


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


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

        release = expected()
        self.current = release.run_id, release.run_attempt
        # Shared Linux transports and distinct Windows/macOS transports.
        rows = []
        self.origins = {}
        for target, format_, name, digest, _, _, source in EXPECTED:
            content = f"package:{target}:{format_}".encode()
            self.assertEqual(sha(content), digest)
            (self.packages / name).write_bytes(content)
            transport_name = f"fixture-{target}.zip"
            transport_bytes = f"opaque synthetic transport:{target}".encode()
            (self.transports / transport_name).write_bytes(transport_bytes)
            archive_sha = sha(transport_bytes)
            self.origins[transport_name] = {
                "runId": self.current[0], "runAttempt": self.current[1], "sha256": archive_sha,
            }
            rows.append({
                "target": target, "format": format_, "name": name, "sha256": digest,
                "archive_name": transport_name, "archive_sha256": archive_sha,
                "source_binary_sha256": source,
            })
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
        self.assertIn("no release authorization", result.stdout)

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

    def test_cross_attempt_transport_refused_with_identical_bytes(self):
        self.origins[self.transport.name]["runAttempt"] += 1
        self.save()
        self.refuses("transport origin run/attempt mismatch")

    def test_receipt_must_bind_the_measured_transport_digest(self):
        self.origins[self.transport.name]["sha256"] = sha(b"different transport")
        self.save()
        self.refuses("transport origin digest mismatch")

    def test_missing_origin_receipt(self):
        self.origins.pop(self.transport.name)
        self.save()
        self.refuses("transport origin set mismatch")

    def test_inventory_and_expectations_cannot_be_a_coherent_old_attempt(self):
        self.refuses("expected run/attempt mismatch", attempt=2)
        self.inventory["runAttempt"] = 2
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
