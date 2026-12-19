from dataclasses import replace
import hashlib
import io
import json
import struct
import unittest
from zipfile import ZIP_DEFLATED, ZipFile

import desktop_cache_admission as admission
from desktop_cache_transfer import TransferError
from test_desktop_cache_transfer import BUILD, CONTEXT, DATA, PRIVATE, SHA, SHARED, SUFFIX, WORKFLOW, Store


class ProducerAdmissionTests(unittest.TestCase):
    def setUp(self):
        self.store = Store()
        self.sessions = 0
        self.scopes = []
        self.row = {"suffix": SUFFIX, "bytes": len(DATA), "sha256": SHA}
        self.prewarm = json.dumps(BUILD | {"schema": 1, "repository_id": 1472230006, "attempt": 1,
                                          "run_id": 41, "workflow_sha": WORKFLOW,
                                          "rust": "1.99.1", "sccache": "0.18.0",
                                          "objects": [self.row]}).encode()
        self.pending = {
            "schema": 1, "state": "pending-client-readback", "producer_run": 41,
            "producer_workflow_sha": WORKFLOW, "receipt_sha256": hashlib.sha256(self.prewarm).hexdigest(),
            "shared_prefix": SHARED, "public_context_sha256": CONTEXT, "object": self.row,
        }
        self.run = {"id": 41, "workflow_id": 55, "path": ".github/workflows/cache-publish.yml",
                    "head_sha": WORKFLOW, "head_branch": "main", "run_attempt": 1,
                    "event": "workflow_dispatch", "status": "completed", "conclusion": "success",
                    "repository": {"id": 1472230006}, "head_repository": {"id": 1472230006},
                    "actor": {"id": 1234}, "triggering_actor": {"id": 1234}}
        self.jobs = {"total_count": 2, "jobs": [
            {"run_id": 41, "run_attempt": 1, "head_sha": WORKFLOW, "status": "completed",
             "name": name, "conclusion": conclusion} for name, conclusion in
            (("admission", "skipped"), ("publish", "success"))]}

    def session(self, shared, private, suffix):
        self.sessions += 1
        self.scopes.append((shared, private, suffix))
        return self.store

    def package(self, *, extra=False):
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", ZIP_DEFLATED) as archive:
            archive.writestr("prewarm.json", self.prewarm)
            archive.writestr("publication.json", json.dumps(self.pending))
            if extra:
                archive.writestr("raw-object", DATA)
        raw = buffer.getvalue()
        digest = hashlib.sha256(raw).hexdigest()
        pin = admission.ProducerPin(workflow_id=55, workflow_sha=WORKFLOW, run_id=41, actor_id=1234,
                                    artifact_id=77, archive_sha256=digest, suffix=SUFFIX)
        metadata = {"id": 77, "name": "platform-cache-publication-41-1", "size_in_bytes": len(raw),
                    "digest": "sha256:" + digest, "expired": False,
                    "workflow_run": {"id": 41, "head_branch": "main", "head_sha": WORKFLOW,
                                     "repository_id": 1472230006, "head_repository_id": 1472230006}}
        return pin, metadata, raw

    def copy(self, package=None, private=PRIVATE):
        pin, artifact, raw = self.package() if package is None else package
        return admission.copy_pending_seed(self.session, pin, self.run, self.jobs, artifact, raw, 42, private)

    def test_independent_shared_read_precedes_private_conditional_put(self):
        ledger = self.copy()
        self.assertEqual(ledger["producer_artifact_id"], 77)
        self.assertEqual(self.scopes, [(SHARED, PRIVATE, SUFFIX)])
        self.assertEqual(ledger["objects"], [self.row])
        calls = [(op, params.get("Key") or params.get("Prefix")) for op, params in self.store.calls]
        self.assertLess(calls.index(("get", SHARED + SUFFIX)), calls.index(("put", PRIVATE + SUFFIX)))
        put, = [params for op, params in self.store.calls if op == "put"]
        self.assertEqual((put["IfNoneMatch"], put["Body"], put["Key"]), ("*", DATA, PRIVATE + SUFFIX))
        self.assertEqual(self.store.objects[SHARED + SUFFIX], self.store.objects[PRIVATE + SUFFIX])

    def test_wrong_run_job_artifact_archive_or_receipt_never_opens_storage(self):
        pin, artifact, raw = self.package()
        for field, value in (("id", 40), ("run_attempt", 2), ("workflow_id", 56),
                             ("actor", {"id": 42}), ("head_branch", "feature")):
            with self.subTest(field=field), self.assertRaises(TransferError):
                original = self.run[field]
                self.run[field] = value
                try:
                    self.copy()
                finally:
                    self.run[field] = original
        with self.assertRaises(TransferError):
            self.jobs["jobs"][1]["conclusion"] = "skipped"
            try:
                self.copy()
            finally:
                self.jobs["jobs"][1]["conclusion"] = "success"
        for package in ((pin, artifact | {"id": 78}, raw), (pin, artifact | {"expired": True}, raw),
                        (pin, artifact, b"?" + raw[1:]), self.package(extra=True),
                        (replace(pin, suffix="b/2/f/b2f" + "9"*61), artifact, raw)):
            with self.assertRaises(TransferError):
                self.copy(package)
        for field, value in (("state", "already-verified"), ("producer_run", 40),
                             ("receipt_sha256", "0" * 64), ("object", self.row | {"bytes": 1})):
            with self.subTest(field=field), self.assertRaises(TransferError):
                original = self.pending[field]
                self.pending[field] = value
                try:
                    self.copy()
                finally:
                    self.pending[field] = original
        with self.assertRaises(TransferError):
            self.copy(private=SHARED)
        self.assertEqual((self.sessions, self.store.calls), (0, []))

    def test_wrong_remote_stock_key_size_or_digest_never_writes_private(self):
        for key, value in ((SHARED + "other-key", DATA), (SHARED + SUFFIX, DATA + b"x"),
                           (SHARED + SUFFIX, b"!" * len(DATA))):
            with self.subTest(key=key, value=value):
                self.store = Store()
                self.store.objects = {key: value}
                with self.assertRaises(TransferError):
                    self.copy()
                self.assertFalse(any(op == "put" for op, _ in self.store.calls))

    def test_wrong_or_missing_toolchain_versions_fail_before_storage(self):
        original = json.loads(self.prewarm)
        for field in ("rust", "sccache"):
            for value in (None, "0.0.0"):
                with self.subTest(field=field, value=value), self.assertRaises(TransferError):
                    receipt = original.copy()
                    if value is None:
                        del receipt[field]
                    else:
                        receipt[field] = value
                    self.prewarm = json.dumps(receipt).encode()
                    self.pending["receipt_sha256"] = hashlib.sha256(self.prewarm).hexdigest()
                    self.copy()
        self.assertEqual((self.sessions, self.store.calls), (0, []))

    def test_corrupt_deflate_fails_before_storage_even_when_archive_hash_matches(self):
        pin, artifact, raw = self.package()
        broken = bytearray(raw)
        name_length, extra_length = struct.unpack_from("<HH", raw, 26)
        first_block = 30 + name_length + extra_length
        broken[first_block] = broken[first_block] | 0b111
        raw = bytes(broken)
        digest = hashlib.sha256(raw).hexdigest()
        with self.assertRaises(TransferError):
            self.copy((replace(pin, archive_sha256=digest), artifact | {"digest": "sha256:" + digest}, raw))
        self.assertEqual((self.sessions, self.store.calls), (0, []))
