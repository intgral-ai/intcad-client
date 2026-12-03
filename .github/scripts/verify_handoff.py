#!/usr/bin/env python3
"""Verify a Client diagnostic handoff against its artifact and the current run.

This is a local artifact-integrity check, not release authorization. It checks
the handoff schema, source/run identity, the exact Client self-test result,
artifact basename/size/SHA-256, the tested binary digest, and that the tarball
contains exactly one regular top-level binary whose bytes are the ones the
self-test executed. Platform metadata is pinned for provenance only; it cannot
substitute for the Client behavioral result.
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import sys
import tarfile
from pathlib import Path

BINARY = "intcad-client-diagnostic"
TEST_ID = "design_save_formats_reopen_and_preserve_atomic_backups"
TEST_OUTPUT = f"PASS {TEST_ID}"
SELF_TEST_MODE = "--self-test-save-reopen"
SMOKE_PREFIX = "client diagnostic ok: features=1"
SCHEMA = "intcad-client-diagnostic-handoff/2"
_HEX40 = re.compile(r"[0-9a-f]{40}")
_HEX64 = re.compile(r"[0-9a-f]{64}")


def fail(message: str) -> "None":
    print(f"FAIL: {message}", file=sys.stderr)
    raise SystemExit(1)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> None:
    if len(sys.argv) != 3:
        fail("usage: verify_handoff.py <handoff.json> <artifact.tar.gz>")
    handoff_path, artifact_path = Path(sys.argv[1]), Path(sys.argv[2])
    if not handoff_path.is_file() or not artifact_path.is_file():
        fail("handoff or artifact missing")
    try:
        handoff = json.loads(handoff_path.read_text())
    except (OSError, json.JSONDecodeError) as error:
        fail(f"handoff is not valid JSON: {error}")
    if not isinstance(handoff, dict) or handoff.get("schema") != SCHEMA:
        fail("handoff schema is not supported")
    artifact = handoff.get("artifact")
    if not isinstance(artifact, dict):
        fail("handoff artifact is missing")
    for key in ("name", "size", "sha256"):
        if key not in artifact:
            fail(f"handoff artifact.{key} is missing")
    name = artifact["name"]
    if not isinstance(name, str) or Path(name).name != name or not name.endswith(".tar.gz"):
        fail("handoff artifact name is not a plain tar.gz basename")
    if name != artifact_path.name:
        fail(f"artifact basename mismatch: {name} != {artifact_path.name}")
    size = artifact["size"]
    if not isinstance(size, int) or size != artifact_path.stat().st_size:
        fail("artifact size mismatch")
    digest = artifact["sha256"]
    if not isinstance(digest, str) or _HEX64.fullmatch(digest) is None:
        fail("artifact sha256 is not a 64-character lowercase hex digest")
    if sha256(artifact_path) != digest:
        fail("artifact sha256 mismatch")

    source = handoff.get("source_sha")
    if not isinstance(source, str) or _HEX40.fullmatch(source) is None:
        fail("source_sha is not a full lowercase commit SHA")
    if source != os.environ.get("EXPECTED_SOURCE_SHA"):
        fail("source_sha does not match the checked-out commit")
    if handoff.get("run_id") != int(os.environ.get("EXPECTED_RUN_ID", "0")):
        fail("run_id mismatch")
    if handoff.get("run_attempt") != int(os.environ.get("EXPECTED_RUN_ATTEMPT", "0")):
        fail("run_attempt mismatch")
    match = re.search(
        r'solidcraft-engine\s*=\s*\{[^}]*rev\s*=\s*"([0-9a-f]{40})"',
        Path("Cargo.toml").read_text(encoding="utf-8"),
        re.DOTALL,
    )
    if match is None:
        fail("Cargo.toml does not pin the Platform revision")
    if handoff.get("platform_rev") != match.group(1):
        fail("handoff platform revision does not match the Cargo.toml pin")

    test = handoff.get("test")
    if not isinstance(test, dict):
        fail("behavioral test result is missing")
    for key in ("id", "mode", "status", "output"):
        if key not in test:
            fail(f"behavioral test result.{key} is missing")
    if test["id"] != TEST_ID:
        fail("behavioral test identity is not the required Client self-test")
    if test["mode"] != SELF_TEST_MODE:
        fail(f"behavioral test mode is not {SELF_TEST_MODE}")
    if test["status"] != "passed":
        fail("behavioral test result did not pass")
    if test["output"] != TEST_OUTPUT:
        fail("behavioral test output does not match the required Client self-test record")

    smoke = handoff.get("smoke")
    if not isinstance(smoke, dict):
        fail("smoke test result is missing")
    if smoke.get("status") != "passed":
        fail("smoke test result did not pass")
    smoke_output = smoke.get("output")
    if not isinstance(smoke_output, str) or not smoke_output.startswith(SMOKE_PREFIX):
        fail("smoke test output does not match the Client diagnostic smoke record")

    binary = handoff.get("binary")
    if not isinstance(binary, dict):
        fail("handoff binary is missing")
    for key in ("size", "sha256"):
        if key not in binary:
            fail(f"handoff binary.{key} is missing")
    binary_size = binary["size"]
    binary_digest = binary["sha256"]
    if not isinstance(binary_size, int) or binary_size <= 0:
        fail("handoff binary size is not a positive integer")
    if not isinstance(binary_digest, str) or _HEX64.fullmatch(binary_digest) is None:
        fail("binary sha256 is not a 64-character lowercase hex digest")

    try:
        with tarfile.open(artifact_path, "r:gz") as archive:
            members = archive.getmembers()
            if len(members) != 1 or members[0].name != BINARY or not members[0].isfile():
                fail("artifact must contain exactly the top-level diagnostic binary")
            stream = archive.extractfile(members[0])
            if stream is None:
                fail("artifact binary is empty")
            measured = hashlib.sha256()
            measured_size = 0
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                measured.update(chunk)
                measured_size += len(chunk)
    except (OSError, tarfile.TarError) as error:
        fail(f"artifact is not a readable tar.gz: {error}")

    if measured_size == 0:
        fail("artifact binary is empty")
    if measured_size != binary_size:
        fail("extracted binary size does not match the tested binary")
    if measured.hexdigest() != binary_digest:
        fail("extracted binary does not match the tested binary")

    print(
        "PASS: handoff verified "
        f"(source={source[:7]} run={handoff['run_id']}/{handoff['run_attempt']} "
        f"test={TEST_ID} artifact={name} sha256={digest[:12]}…)"
    )


if __name__ == "__main__":
    main()
