#!/usr/bin/env python3
"""Fail-closed tests for the Client self-test package handoff.

These tests exercise the local verifier as a subprocess so they check the same
argv and environment contract the packaging workflow uses. Fixture packages are
synthetic unit-test data; they do not prove a CI run or authorize a release.
"""
from __future__ import annotations

import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve()
ROOT = SCRIPT.parents[2]
VERIFY = SCRIPT.with_name("verify_handoff.py")
BINARY = "intcad-client-diagnostic"
TEST_ID = "design_save_formats_reopen_and_preserve_atomic_backups"
TEST_OUTPUT = f"PASS {TEST_ID}"
SCHEMA = "intcad-client-diagnostic-handoff/2"
SOURCE_SHA = "a" * 40
RUN_ID = 46180271707
RUN_ATTEMPT = 3
WORKFLOW_REF = "intgral-ai/intcad-client/.github/workflows/diagnostic-package.yml@refs/heads/main"
PACKAGE_NAME = f"intcad-client-diagnostic-{RUN_ID}-{RUN_ATTEMPT}-linux-x86_64.tar.gz"
ORIGINAL_BINARY = b"\x7fELF-fixture-tested-client-binary"
ALTERED_BINARY = ORIGINAL_BINARY[:-1] + b"X"  # same size, different tested bytes
SMOKE_OUTPUT = "client diagnostic ok: features=1 bytes=3868"


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def platform_rev() -> str:
    """Read the actual Platform pin; a fixture must not invent this metadata."""
    match = re.search(
        r'solidcraft-engine\s*=\s*\{[^}]*rev\s*=\s*"([0-9a-f]{40})"',
        (ROOT / "Cargo.toml").read_text(encoding="utf-8"),
        re.DOTALL,
    )
    if match is None:
        raise AssertionError("Cargo.toml does not pin the Platform revision")
    return match.group(1)


def write_package(path: Path, binary: bytes) -> None:
    with tarfile.open(path, "w:gz") as archive:
        member = tarfile.TarInfo(BINARY)
        member.size = len(binary)
        member.mode = 0o755
        member.mtime = 0
        archive.addfile(member, io.BytesIO(binary))


def write_fixture(
    directory: Path,
    *,
    handoff_binary: bytes = ORIGINAL_BINARY,
    packaged_binary: bytes = ORIGINAL_BINARY,
    mutate_handoff=None,
) -> tuple[Path, Path]:
    package = directory / PACKAGE_NAME
    write_package(package, packaged_binary)
    handoff = {
        "schema": SCHEMA,
        "source_sha": SOURCE_SHA,
        "workflow_ref": WORKFLOW_REF,
        "run_id": RUN_ID,
        "run_attempt": RUN_ATTEMPT,
        "platform_rev": platform_rev(),
        "test": {
            "id": TEST_ID,
            "mode": "--self-test-save-reopen",
            "status": "passed",
            "output": TEST_OUTPUT,
        },
        "smoke": {"status": "passed", "output": SMOKE_OUTPUT},
        "artifact": {
            "name": package.name,
            "size": package.stat().st_size,
            "sha256": sha256_file(package),
        },
        "binary": {"size": len(handoff_binary), "sha256": sha256_bytes(handoff_binary)},
    }
    if mutate_handoff is not None:
        mutate_handoff(handoff)
    path = directory / "handoff.json"
    path.write_text(json.dumps(handoff, sort_keys=True, indent=2) + "\n", encoding="utf-8")
    return path, package


class HandoffVerifierTests(unittest.TestCase):
    maxDiff = None

    def verify(self, handoff: Path, package: Path) -> subprocess.CompletedProcess[str]:
        env = os.environ.copy()
        env.update(
            {
                "EXPECTED_SOURCE_SHA": SOURCE_SHA,
                "EXPECTED_RUN_ID": str(RUN_ID),
                "EXPECTED_RUN_ATTEMPT": str(RUN_ATTEMPT),
            }
        )
        return subprocess.run(
            [sys.executable, str(VERIFY), str(handoff), str(package)],
            cwd=ROOT,
            env=env,
            text=True,
            capture_output=True,
            timeout=60,
        )

    def assert_rejected(self, result: subprocess.CompletedProcess[str], message: str) -> None:
        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn(message, result.stderr)

    def test_valid_handoff_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            handoff, package = write_fixture(Path(tmp))
            result = self.verify(handoff, package)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("PASS: handoff verified", result.stdout)
        self.assertIn(TEST_ID, result.stdout)

    def test_missing_behavioral_result_is_rejected_even_with_valid_platform_metadata(self) -> None:
        def remove_test(handoff: dict) -> None:
            del handoff["test"]

        with tempfile.TemporaryDirectory() as tmp:
            handoff, package = write_fixture(Path(tmp), mutate_handoff=remove_test)
            result = self.verify(handoff, package)
        self.assert_rejected(result, "behavioral test result is missing")

    def test_failed_behavioral_result_is_rejected_even_with_valid_platform_metadata(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            handoff, package = write_fixture(
                Path(tmp),
                mutate_handoff=lambda handoff: handoff["test"].update(status="failed"),
            )
            result = self.verify(handoff, package)
        self.assert_rejected(result, "behavioral test result did not pass")

    def test_wrong_client_source_sha_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            handoff, package = write_fixture(
                Path(tmp),
                mutate_handoff=lambda handoff: handoff.update(source_sha="b" * 40),
            )
            result = self.verify(handoff, package)
        self.assert_rejected(result, "source_sha does not match")

    def test_changed_package_bytes_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            handoff, package = write_fixture(Path(tmp))
            data = package.read_bytes()
            replacement = b"\x00" if data[-1:] != b"\x00" else b"\x01"
            package.write_bytes(data[:-1] + replacement)
            result = self.verify(handoff, package)
        self.assert_rejected(result, "artifact sha256 mismatch")

    def test_changed_binary_bytes_are_rejected(self) -> None:
        # The package and handoff package digest stay consistent here; only the
        # extracted bytes differ from the bytes the Client self-test executed.
        with tempfile.TemporaryDirectory() as tmp:
            handoff, package = write_fixture(
                Path(tmp),
                handoff_binary=ORIGINAL_BINARY,
                packaged_binary=ALTERED_BINARY,
            )
            result = self.verify(handoff, package)
        self.assert_rejected(result, "extracted binary does not match the tested binary")

    def test_stale_run_id_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            handoff, package = write_fixture(
                Path(tmp),
                mutate_handoff=lambda handoff: handoff.update(run_id=RUN_ID - 1),
            )
            result = self.verify(handoff, package)
        self.assert_rejected(result, "run_id mismatch")

    def test_stale_run_attempt_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            handoff, package = write_fixture(
                Path(tmp),
                mutate_handoff=lambda handoff: handoff.update(run_attempt=RUN_ATTEMPT + 1),
            )
            result = self.verify(handoff, package)
        self.assert_rejected(result, "run_attempt mismatch")

    def test_mismatched_platform_revision_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            handoff, package = write_fixture(
                Path(tmp),
                mutate_handoff=lambda handoff: handoff.update(platform_rev="c" * 40),
            )
            result = self.verify(handoff, package)
        self.assert_rejected(result, "handoff platform revision does not match the Cargo.toml pin")


if __name__ == "__main__":
    unittest.main()
