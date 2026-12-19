import json
import unittest
from unittest.mock import Mock
from unittest.mock import patch
from contextlib import nullcontext
from pathlib import Path
from types import SimpleNamespace

from desktop_cache_transfer import sha256
from desktop_cache_transfer import TransferError
from test_desktop_cache_transfer import PRIVATE, SHARED

SEED = "3/2/d/32dad12969aa44dd19be21d397d58b4c37d0db0cb93a9b5bfcac5e90ce0691b1"
NOVEL = "4/2/c/42c7ea95b043777659864e919b89d95f8506e00a71bd8072ed627fda59762f8d"


class ProofSessionsTests(unittest.TestCase):
    def proof(self):
        try:
            import desktop_cache_proof_sessions as proof
        except ModuleNotFoundError:
            self.fail("missing private proof session policies")
        return proof

    def test_private_seed_read_and_novel_only_write(self):
        policy = self.proof().private_session_policy
        reader = json.loads(policy(PRIVATE, (SEED,), (), 42))["Statement"]
        writer = json.loads(policy(PRIVATE, (SEED,), (NOVEL,), 42))["Statement"]
        self.assertEqual({row["Resource"].split("/", 1)[1] for row in reader if row["Action"] == "s3:GetObject"},
                         {PRIVATE + SEED})
        self.assertEqual([row for row in reader if row["Action"] == "s3:PutObject"], [])
        self.assertEqual({row["Resource"].split("/", 1)[1] for row in writer if row["Action"] == "s3:GetObject"},
                         {PRIVATE + SEED, PRIVATE + NOVEL})
        put, = [row for row in writer if row["Action"] == "s3:PutObject"]
        self.assertEqual(put["Resource"].split("/", 1)[1], PRIVATE + NOVEL)
        self.assertEqual(put["Condition"], {"StringEquals": {"s3:if-none-match": "*",
                                                             "s3:x-amz-server-side-encryption": "AES256"}})
        for rows in (reader, writer):
            listed, = [row for row in rows if row["Action"] == "s3:ListBucket"]
            self.assertEqual(listed["Condition"], {"StringEquals": {"s3:prefix": PRIVATE}})

    def test_rejects_unadmitted_scope_before_creating_sessions(self):
        sessions = self.proof()
        mint = Mock(side_effect=[object(), object()])
        read, write = sessions.proof_session_factories(PRIVATE, 42, mint)
        with self.assertRaises(TransferError):
            write(PRIVATE, (SEED,), (NOVEL,))
        for prefix, seed in ((SHARED, (SEED,)), (PRIVATE, (NOVEL,)), (PRIVATE, (SEED, SEED))):
            with self.assertRaises(TransferError):
                read(prefix, seed)
        mint.assert_not_called()
        reader = read(PRIVATE, (SEED,))
        for novel in ((), (SEED,), (NOVEL, SEED)):
            with self.assertRaises(TransferError):
                write(PRIVATE, (SEED,), novel)
        self.assertEqual(mint.call_count, 1)
        writer = write(PRIVATE, (SEED,), (NOVEL,))
        self.assertIsNot(reader, writer)
        with self.assertRaises(TransferError):
            write(PRIVATE, (SEED,), (NOVEL,))
        self.assertEqual([call.args[0] for call in mint.call_args_list], ["seed-read", "novel-write"])

    def test_proof_bridge_scopes_volume_ledger_and_no_writer_on_failure(self):
        import desktop_cache_workflow_proof as workflow

        scratch = Path("/controller-scratch")
        ledger = {"schema": 1, "client_run": 42}
        raw = json.dumps(ledger, sort_keys=True, separators=(",", ":")).encode()
        mint = Mock()

        def controller(**kwargs):
            self.assertEqual(kwargs["cache_parent"], scratch / "volume" / "seeds")
            self.assertEqual(kwargs["ledger"], raw)
            self.assertEqual(kwargs["ledger_sha256"], sha256(raw))
            kwargs["make_reader"](PRIVATE, (SEED,))
            raise TransferError("no trusted hit")

        with (patch.object(workflow, "seed_volume", side_effect=lambda path: nullcontext(path / "volume" / "seeds")),
              patch.object(workflow, "qualify_traced_desktop", side_effect=controller),
              self.assertRaisesRegex(TransferError, "no trusted hit")):
            workflow.run_desktop_proof(ledger, run=42, private=PRIVATE,
                                       context=SimpleNamespace(scratch=scratch), mint=mint)
        self.assertEqual([call.args[0] for call in mint.call_args_list], ["seed-read"])
