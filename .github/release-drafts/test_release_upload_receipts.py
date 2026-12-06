"""Exercise the producer interface using only synthetic Actions outputs."""

import json
from pathlib import Path
import subprocess
import sys
import unittest


EMITTER = Path(__file__).with_name("release_upload_receipts.py").resolve()


def emitter_env(name, artifact_id, digest, repository_id, run_id, attempt):
    return {
        "RELEASE_ARCHIVE_NAME": name,
        "RELEASE_ARTIFACT_ID": str(artifact_id),
        "RELEASE_ARTIFACT_DIGEST": digest,
        "GITHUB_REPOSITORY_ID": str(repository_id),
        "GITHUB_RUN_ID": str(run_id),
        "GITHUB_RUN_ATTEMPT": str(attempt),
    }


def emit(env):
    return subprocess.run(
        [sys.executable, "-B", str(EMITTER)], env=env, capture_output=True, text=True, timeout=5,
    )


class UploadReceiptTests(unittest.TestCase):
    def setUp(self):
        self.env = emitter_env("fixture.zip", 1234, "a" * 64, 5678, 9101, 1)

    def test_emit_from_actual_job_defaults_not_verifier_attempt(self):
        result = emit(self.env | {"RELEASE_RUN_ATTEMPT": "2", "RELEASE_RUN_ID": "9999"})
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), {
            "schemaVersion": 1,
            "kind": "intcad-client-release-upload-receipt",
            "archiveName": "fixture.zip",
            "artifactId": 1234,
            "repositoryId": 5678,
            "runId": 9101,
            "runAttempt": 1,
            "sha256": "sha256:" + "a" * 64,
        })

    def test_empty_or_invalid_output_does_not_emit_a_receipt(self):
        for key, value in (
            ("RELEASE_ARCHIVE_NAME", "nested/fixture.zip"),
            ("RELEASE_ARTIFACT_ID", "0"),
            ("RELEASE_ARTIFACT_ID", ""),
            ("RELEASE_ARTIFACT_DIGEST", "bad"),
            ("GITHUB_REPOSITORY_ID", ""),
            ("GITHUB_RUN_ID", "0"),
            ("GITHUB_RUN_ATTEMPT", "01"),
        ):
            with self.subTest(key=key, value=value):
                result = emit(self.env | {key: value})
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(f"invalid {key}", result.stderr)
                self.assertEqual(result.stdout, "")
