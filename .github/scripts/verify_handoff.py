#!/usr/bin/env python3
"""Verify a Client diagnostic handoff against its artifact and the current run.

This is a local artifact-integrity check, not release authorization. It checks
the handoff schema, source/run identity, artifact basename/size/SHA-256, and
that the tarball contains exactly one regular top-level binary.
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
    if not isinstance(handoff, dict) or handoff.get("schema") != "intcad-client-diagnostic-handoff/1":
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
    if not isinstance(digest, str) or len(digest) != 64:
        fail("artifact sha256 is not a 64-character hex digest")
    if sha256(artifact_path) != digest:
        fail("artifact sha256 mismatch")

    source = handoff.get("source_sha")
    if not isinstance(source, str) or source != os.environ.get("EXPECTED_SOURCE_SHA"):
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
    if handoff.get("test") != "save/reopen features=1":
        fail("unexpected diagnostic test result")

    try:
        with tarfile.open(artifact_path, "r:gz") as archive:
            members = archive.getmembers()
            if len(members) != 1 or members[0].name != BINARY or not members[0].isfile():
                fail("artifact must contain exactly the top-level diagnostic binary")
            stream = archive.extractfile(members[0])
            if stream is None or not stream.read(1):
                fail("artifact binary is empty")
    except (OSError, tarfile.TarError) as error:
        fail(f"artifact is not a readable tar.gz: {error}")

    print(
        "PASS: handoff verified "
        f"(source={source[:7]} run={handoff['run_id']}/{handoff['run_attempt']} "
        f"artifact={name} sha256={digest[:12]}…)"
    )


if __name__ == "__main__":
    main()
