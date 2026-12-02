#!/usr/bin/env python3
"""Verify a Platform qualification record against GitHub run facts.

The record is untrusted bytes downloaded from S3. Run identity, source revision,
workflow path and success are read from the GitHub API, not from the record.
The expected build context is recomputed here from the Client lock pin and the
runner toolchain. This does not grant release authority.
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from qualification import (  # noqa: E402
    ExpectedContext,
    QualificationError,
    TrustedRun,
    verify_qualification,
)

EXPECTED_REPOSITORY_ID = 1472230006
EXPECTED_WORKFLOW = ".github/workflows/qualification.yml"
TEST_ID = "solidcraft-engine::cmd::file::tests::design_save_formats_reopen_and_preserve_atomic_backups"
POLICY_VERSION = "int-1501-d2-v1"


def fail(message: str) -> "None":
    print(f"FAIL: {message}", file=sys.stderr)
    raise SystemExit(1)


def github_json(url: str) -> dict:
    request = urllib.request.Request(
        url,
        headers={"Accept": "application/vnd.github+json", "User-Agent": "intcad-client-qualification"},
    )
    token = os.environ.get("GITHUB_TOKEN")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return json.load(response)
    except (urllib.error.URLError, TimeoutError, json.JSONDecodeError) as error:
        fail(f"GitHub API request failed: {error}")
        raise AssertionError("unreachable")


def main() -> None:
    if len(sys.argv) != 4:
        fail("usage: verify_qualification_ci.py <record.json> <run_id> <run_attempt>")
    record_path = Path(sys.argv[1])
    run_id = int(sys.argv[2])
    run_attempt = int(sys.argv[3])
    if not record_path.is_file():
        fail("qualification record is missing")
    record = record_path.read_bytes()

    cargo = Path("Cargo.toml").read_text(encoding="utf-8")
    match = re.search(
        r'solidcraft-engine\s*=\s*\{[^}]*rev\s*=\s*"([0-9a-f]{40})"',
        cargo,
        re.DOTALL,
    )
    if match is None:
        fail("Cargo.toml does not pin solidcraft-engine to a full revision")
    source = match.group(1)

    run = github_json(f"https://api.github.com/repos/intgral-ai/intcad-platform/actions/runs/{run_id}")
    repository = run.get("repository") or {}
    if repository.get("id") != EXPECTED_REPOSITORY_ID:
        fail("GitHub run repository id differs from the approved Platform repository")
    if run.get("path") != EXPECTED_WORKFLOW:
        fail("GitHub run workflow path differs from the qualification workflow")
    if run.get("head_sha") != source:
        fail("GitHub run source differs from the Client lock pin")
    if run.get("id") != run_id or run.get("run_attempt") != run_attempt:
        fail("GitHub run identity differs from the supplied run/attempt")
    if run.get("event") != "workflow_dispatch":
        fail("qualification run was not a workflow_dispatch")
    if run.get("conclusion") != "success":
        fail("qualification run did not succeed")

    rustc = subprocess.check_output(["rustc", "-V"], text=True).strip()
    context = {
        "sourceRevision": source,
        "rustc": rustc,
        "target": "x86_64-unknown-linux-gnu",
        "profile": "test",
        "features": "default",
        "testIds": [TEST_ID],
    }
    canonical = json.dumps(context, sort_keys=True, separators=(",", ":")).encode()
    trusted = TrustedRun(
        repository_id=EXPECTED_REPOSITORY_ID,
        workflow=EXPECTED_WORKFLOW,
        source_sha=source,
        run_id=run_id,
        run_attempt=run_attempt,
        artifact_sha256="sha256:" + hashlib.sha256(record).hexdigest(),
        successful=True,
        revoked=False,
    )
    expected = ExpectedContext(
        source_sha=source,
        schema_version=1,
        policy_version=POLICY_VERSION,
        context_sha256="sha256:" + hashlib.sha256(canonical).hexdigest(),
        required_test_ids=(TEST_ID,),
    )
    try:
        verified = verify_qualification(record, trusted, expected)
    except QualificationError as error:
        fail(str(error))
        raise AssertionError("unreachable")
    print(f"PASS: Platform qualification verified (source={source[:7]} run={run_id}/{run_attempt} tests={','.join(verified)})")


if __name__ == "__main__":
    main()
