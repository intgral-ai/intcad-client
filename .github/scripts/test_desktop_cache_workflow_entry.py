import hashlib
import io
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import desktop_cache_copy_runner as runner
import desktop_cache_workflow_proof as workflow
from desktop_cache_transfer import TransferError


class WorkflowEntryTests(unittest.TestCase):
    def test_full_proof_requires_fresh_explicit_host_scope(self):
        sha = "b" * 40
        env = {
            "GITHUB_REPOSITORY": "intgral-ai/intcad-client", "GITHUB_REPOSITORY_ID": "1472230509",
            "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true", "GITHUB_RUN_ID": "42", "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_SHA": sha, "GITHUB_WORKFLOW_SHA": sha, "GITHUB_ACTOR_ID": "1234",
            "GITHUB_WORKFLOW_REF": runner.WORKFLOW_REF, "CACHE_COPY_ENABLED": "true",
            "CACHE_COPY_APPROVED_SHA": sha, "CACHE_COPY_APPROVED_ACTOR_ID": "1234",
            "CACHE_COPY_HOST_OIDC_BOUNDARY": "trusted-desktop-v2",
            "CACHE_COPY_PLATFORM_SHA": "c" * 40, "CACHE_COPY_PLATFORM_RUN": "41",
            "CACHE_COPY_PLATFORM_ACTOR": "1234", "CACHE_COPY_ARTIFACT_ID": "77",
            "CACHE_COPY_ARCHIVE_SHA256": "d" * 64,
        }

        def signed(boundary):
            bits = (boundary, sha, "1234", runner.ROLE, "c" * 40, "41", "1234", "77", "d" * 64, "")
            return env | {"CACHE_COPY_HOST_OIDC_BOUNDARY": boundary,
                          "CACHE_COPY_AUTHORITY_DIGEST": hashlib.sha256("\n".join(bits).encode()).hexdigest()}

        with self.assertRaises(TransferError):
            runner.authorize(signed("trusted-setup-v1"), proof=True)
        pin, run = runner.authorize(signed("trusted-desktop-v2"), proof=True)
        self.assertEqual((pin.artifact_id, run), (77, 42))

    def test_no_cloud_gate_unchanged_and_desktop_receipt_is_only_extra_upload(self):
        content = Path(__file__).resolve().parents[1].joinpath("workflows/cache-private-copy.yml").read_text()
        qualify, proof = content.split("\n  copy:\n", 1)
        self.assertNotIn("id-token", qualify)
        self.assertIn("CACHE_COPY_ENABLED != 'true'", qualify)
        self.assertIn("CACHE_COPY_QUALIFY_ENABLED != 'true'", proof)
        self.assertIn("trusted-desktop-v2", proof)
        self.assertLess(proof.index("--check-admission"), proof.index("Check out the pinned desktop candidate"))
        self.assertIn("persist-credentials: false", proof.split("Check out the pinned desktop candidate", 1)[1])
        paths = proof.split("path: |\n", 1)[1].split("if-no-files-found:", 1)[0]
        self.assertEqual({line.strip() for line in paths.splitlines() if line.strip()}, {
            "${{ runner.temp }}/cache-copy-evidence/copy-ledger.json",
            "${{ runner.temp }}/cache-copy-evidence/desktop-proof.json",
        })

    def test_cli_writes_only_private_receipts_on_success(self):
        pin = SimpleNamespace(archive_sha256="d" * 64)
        copied = {"schema": 1, "client_run": 42, "verified": True}
        verified = {"schema": 1, "client_run": 42, "hit": {}, "export": {}}
        for succeeds in (True, False):
            with self.subTest(succeeds=succeeds), TemporaryDirectory() as directory:
                root = Path(directory)
                ledger = root / "copy-ledger.json"
                receipt = root / "desktop-proof.json"
                context = object()
                args = ["runner", "--desktop-proof", "--ledger", str(ledger)]
                with (patch.object(sys, "argv", args),
                      patch.dict(os.environ, {"GITHUB_WORKSPACE": directory, "GITHUB_SHA": "b" * 40,
                                             "GITHUB_ACTOR_ID": "33"}, clear=True),
                      patch.object(runner, "authorize", return_value=(pin, 42)) as authorize,
                      patch.object(runner, "copy_from_github", return_value=copied),
                      patch.object(workflow, "prepare_desktop_context", return_value=context) as prepare,
                      patch.object(workflow, "run_desktop_proof", return_value=verified,
                                   side_effect=None if succeeds else TransferError("ungated output")) as proof):
                    if succeeds:
                        runner.main()
                    else:
                        with self.assertRaises(SystemExit) as failure:
                            runner.main()
                        self.assertEqual(failure.exception.code, 1)
                    authorize.assert_called_once_with(os.environ, proof=True)
                self.assertEqual(prepare.call_args.args[0], root / "candidate")
                self.assertEqual(proof.call_args.args, (copied,))
                self.assertEqual(json.loads(ledger.read_bytes()), copied)
                self.assertEqual(ledger.stat().st_mode & 0o777, 0o600)
                if succeeds:
                    self.assertEqual(json.loads(receipt.read_bytes()), verified)
                    self.assertEqual(receipt.stat().st_mode & 0o777, 0o600)
                else:
                    self.assertFalse(receipt.exists())

    def test_stock_download_stops_at_limit_without_content_length(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            # No HTTP metadata reaches this consumer, only curl's byte stream.
            with (patch.object(workflow, "_ASSET_LIMIT", 8),
                  patch.object(workflow.subprocess, "Popen") as popen):
                child = popen.return_value.__enter__.return_value
                child.stdout = io.BytesIO(b"0123456789" * 100)
                with self.assertRaisesRegex(TransferError, "exceeds"):
                    workflow.stage_stock_sccache(root)
                self.assertEqual(child.stdout.tell(), 9)
                child.kill.assert_called_once_with()
            self.assertEqual(list(root.iterdir()), [])
