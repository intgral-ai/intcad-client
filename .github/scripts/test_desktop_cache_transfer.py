import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import desktop_cache_transfer as transfer


KEY = "a2f" + "9" * 61
SUFFIX = f"a/2/f/{KEY}"
PRIVATE = f"client-private/d2/sccache/int1501/{'2' * 64}/run-42-1/"
WORKFLOW = "3" * 40
DATA = b"public cache object"
SHA = hashlib.sha256(DATA).hexdigest()
REV = "bf8988db47105666e33d29a5fad32d4d95d857db"
BUILD = {
    "platform_revision": REV, "lock_sha256": "4" * 64,
    "compile": {"package_id": f"git+https://github.com/intgral-ai/intcad-platform?rev={REV}#solidcraft-geom@0.1.3",
                "features": [], "profile": "release", "target": "x86_64-unknown-linux-gnu",
                "invocation_sha256": "5" * 64},
}
CONTEXT = hashlib.sha256(json.dumps(BUILD, separators=(",", ":"), sort_keys=True).encode()).hexdigest()
SHARED = f"shared/d2/sccache/int1501/{CONTEXT}/run-41-1/"


class Store:
    """Minimal S3-compatible object operations; no credentials or network."""

    def __init__(self):
        self.objects = {SHARED + SUFFIX: DATA}
        self.calls = []
        self.race = False
        self.corrupt_readback = False
        self.truncated_listing = False
        self.insert_during_readback = False
        self.fail_put_number = None
        self.page_size = None

    def list_objects_v2(self, **params):
        self.calls.append(("list", params))
        if self.truncated_listing:
            return {"IsTruncated": True, "Contents": []}
        items = [
            {"Key": key, "Size": len(data), "ETag": f'"{hashlib.md5(data).hexdigest()}"'}
            for key, data in sorted(self.objects.items()) if key.startswith(params["Prefix"])
        ]
        if self.page_size:
            start = int(params.get("ContinuationToken", "0"))
            end = start + self.page_size
            if end < len(items):
                return {"IsTruncated": True, "Contents": items[start:end], "NextContinuationToken": str(end)}
            items = items[start:]
        return {"IsTruncated": False, "Contents": items}

    def get_object(self, **params):
        self.calls.append(("get", params))
        key = params["Key"]
        data = self.objects[key]
        if self.insert_during_readback and key.startswith(PRIVATE):
            self.objects[PRIVATE + "unadmitted"] = b"unadmitted"
        if params["IfMatch"] != f'"{hashlib.md5(data).hexdigest()}"':
            raise RuntimeError("source changed")
        return {"Body": io.BytesIO(b"!" * len(data) if self.corrupt_readback and key.startswith(PRIVATE) else data),
                "ContentLength": len(data), "ServerSideEncryption": "AES256"}

    def put_object(self, **params):
        self.calls.append(("put", params))
        key = params["Key"]
        if sum(op == "put" for op, _ in self.calls) == self.fail_put_number:
            raise RuntimeError("write failed")
        if self.race:
            self.objects[key] = b"concurrent writer"
        if params["IfNoneMatch"] != "*" or key in self.objects:
            raise RuntimeError("conditional write rejected")
        self.objects[key] = params["Body"]
        return {"ETag": f'"{hashlib.md5(params["Body"]).hexdigest()}"'}


class PrivateCopyTests(unittest.TestCase):
    def setUp(self):
        self.store = Store()
        self.receipt = BUILD | {"schema": 1, "repository_id": 1472230006, "attempt": 1, "run_id": 41,
                        "workflow_sha": WORKFLOW, "objects": [{"suffix": SUFFIX, "sha256": SHA, "bytes": len(DATA)}]}

    def copy(self, *, digest=None, shared=SHARED, private=PRIVATE):
        raw = json.dumps(self.receipt).encode()
        return transfer.copy_seed(self.store, raw, digest or hashlib.sha256(raw).hexdigest(),
                                  WORKFLOW, 41, 42, shared, private)

    def test_same_suffix_create_only_and_verified_readback(self):
        result = self.copy()
        self.assertEqual(result["objects"], self.receipt["objects"])
        self.assertEqual(self.store.objects[PRIVATE + SUFFIX], DATA)
        put, = [p for op, p in self.store.calls if op == "put"]
        self.assertEqual(put["Key"], PRIVATE + SUFFIX)
        self.assertEqual(put["IfNoneMatch"], "*")
        self.assertEqual(put["ChecksumSHA256"], "GrqZWAwSiOR1Vx/PtGwlSLDHWZ5zskMOMXgrYLortF4=")
        self.assertIn(PRIVATE + SUFFIX, [p["Key"] for op, p in self.store.calls if op == "get"])

    def test_tampered_receipt_and_wrong_prefix_fail_before_cloud_calls(self):
        for args in ({"digest": "0" * 64}, {"private": SHARED}, {"shared": SHARED.replace("run-41", "run-43")}):
            with self.subTest(args=args), self.assertRaises(transfer.TransferError):
                self.copy(**args)
        self.assertEqual(self.store.calls, [])

    def test_changed_source_same_size_is_never_written(self):
        self.store.objects[SHARED + SUFFIX] = b"!" * len(DATA)
        with self.assertRaises(transfer.TransferError):
            self.copy()
        self.assertFalse(any(op == "put" for op, _ in self.store.calls))

    def test_nonempty_destination_is_never_written(self):
        self.store.objects[PRIVATE + SUFFIX] = b"existing"
        with self.assertRaises(transfer.TransferError):
            self.copy()
        self.assertFalse(any(op == "put" for op, _ in self.store.calls))

    def test_racing_destination_is_not_overwritten(self):
        self.store.race = True
        with self.assertRaises(RuntimeError):
            self.copy()
        self.assertEqual(self.store.objects[PRIVATE + SUFFIX], b"concurrent writer")

    def test_private_byte_mismatch_returns_no_ledger(self):
        self.store.corrupt_readback = True
        with self.assertRaises(transfer.TransferError):
            self.copy()

    def test_identical_bytes_at_unadmitted_shared_prefix_are_rejected_before_requests(self):
        alternate = SHARED.replace(CONTEXT, "f" * 64)
        self.store.objects[alternate + SUFFIX] = DATA
        with self.assertRaises(transfer.TransferError):
            self.copy(shared=alternate)
        self.assertEqual(self.store.calls, [])

    def test_missing_build_context_is_rejected_before_requests(self):
        del self.receipt["compile"]
        with self.assertRaises(transfer.TransferError):
            self.copy()
        self.assertEqual(self.store.calls, [])

    def test_extra_private_key_inserted_during_readback_returns_no_ledger(self):
        self.store.insert_during_readback = True
        with self.assertRaises(transfer.TransferError):
            self.copy()

    def test_second_write_failure_keeps_first_object_but_returns_no_ledger(self):
        second = "b3e" + "8" * 61
        suffix = f"b/3/e/{second}"
        self.receipt["objects"].append({"suffix": suffix, "sha256": SHA, "bytes": len(DATA)})
        self.store.objects[SHARED + suffix] = DATA
        self.store.fail_put_number = 2
        with self.assertRaises(RuntimeError):
            self.copy()
        self.assertEqual(self.store.objects[PRIVATE + SUFFIX], DATA)
        self.assertNotIn(PRIVATE + suffix, self.store.objects)
        self.assertFalse(any(op == "get" and args["Key"].startswith(PRIVATE) for op, args in self.store.calls))

    def test_two_pages_are_verified_in_both_namespaces(self):
        second = "b3e" + "8" * 61
        suffix = f"b/3/e/{second}"
        self.receipt["objects"].append({"suffix": suffix, "sha256": SHA, "bytes": len(DATA)})
        self.store.objects[SHARED + suffix] = DATA
        self.store.page_size = 1
        result = self.copy()
        self.assertEqual(result["objects"], self.receipt["objects"])
        self.assertEqual(self.store.objects[PRIVATE + suffix], DATA)
        self.assertCountEqual([p["Prefix"] for op, p in self.store.calls
                               if op == "list" and p.get("ContinuationToken") == "1"],
                              [SHARED, SHARED, PRIVATE, PRIVATE])

    def test_source_set_must_not_include_unadmitted_objects(self):
        self.store.objects[SHARED + "extra"] = b"extra"
        with self.assertRaises(transfer.TransferError):
            self.copy()
        self.assertFalse(any(op == "put" for op, _ in self.store.calls))

    def test_truncated_listing_without_continuation_fails_closed(self):
        self.store.truncated_listing = True
        with self.assertRaises(transfer.TransferError):
            self.copy()

    def test_malformed_duplicate_and_oversize_entries_fail_before_requests(self):
        valid = self.receipt["objects"][0]
        for objects in ([valid | {"suffix": f"b/2/f/{KEY}"}], [valid, valid],
                        [valid | {"bytes": 8 * 1024 * 1024 + 1}]):
            self.receipt["objects"] = objects
            with self.subTest(objects=objects), self.assertRaises(transfer.TransferError):
                self.copy()
        self.assertEqual(self.store.calls, [])


class OfflineImportTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.parent = Path(self.temp.name)
        self.store = Store()
        self.store.objects[PRIVATE + SUFFIX] = DATA
        self.ledger = {"schema": 1, "receipt_sha256": "6" * 64, "producer_workflow_sha": WORKFLOW,
                       "producer_run": 41, "client_run": 42, "public_context_sha256": CONTEXT,
                       "shared_prefix": SHARED, "private_prefix": PRIVATE,
                       "objects": [{"suffix": SUFFIX, "sha256": SHA, "bytes": len(DATA)}]}

    def import_cache(self, *, digest=None, prefix=PRIVATE, parent=None):
        raw = json.dumps(self.ledger).encode()
        return transfer.import_seed(self.store, raw, digest or hashlib.sha256(raw).hexdigest(),
                                    42, prefix, parent or self.parent)

    def test_import_keeps_exact_key_and_uses_only_independent_private_reads(self):
        previous = self.parent / "existing-cache"
        previous.mkdir()
        (previous / "unrelated").write_bytes(b"keep")
        cache = self.import_cache()
        file = cache / "a" / "2" / KEY
        self.assertEqual(file.read_bytes(), DATA)
        self.assertEqual(list(cache.glob("*/*/*")), [file])
        self.assertNotEqual(cache, previous)
        self.assertEqual((previous / "unrelated").read_bytes(), b"keep")
        self.assertEqual([op for op, _ in self.store.calls], ["list", "get", "list"])
        self.assertTrue(all(args.get("Prefix", args.get("Key")).startswith(PRIVATE)
                            for _, args in self.store.calls))

    def test_invalid_pin_prefix_or_suffix_never_access_store_or_stage_cache(self):
        for args in ({"digest": "0" * 64}, {"prefix": SHARED},
                     {"prefix": PRIVATE.replace("run-42", "run-43")}):
            with self.subTest(args=args), self.assertRaises(transfer.TransferError):
                self.import_cache(**args)
        self.ledger["objects"][0]["suffix"] = "../wrong"
        with self.assertRaises(transfer.TransferError):
            self.import_cache()
        self.assertEqual(self.store.calls, [])
        self.assertEqual(list(self.parent.iterdir()), [])

    def test_changed_or_extra_private_object_does_not_create_cache(self):
        self.store.corrupt_readback = True
        with self.assertRaises(transfer.TransferError):
            self.import_cache()
        self.store.corrupt_readback = False
        self.store.insert_during_readback = True
        with self.assertRaises(transfer.TransferError):
            self.import_cache()
        self.assertEqual(list(self.parent.iterdir()), [])

    def test_linked_cache_parent_is_rejected_before_requests(self):
        real = self.parent / "dir"
        real.mkdir()
        linked = self.parent / "link"
        linked.symlink_to(real)
        with self.assertRaises(transfer.TransferError):
            self.import_cache(parent=linked)
        self.assertEqual(self.store.calls, [])
        self.assertEqual(list(real.iterdir()), [])


class PrivateExportTests(unittest.TestCase):
    novel_key = "c8f" + "7" * 61
    novel_suffix = f"c/8/f/{novel_key}"
    novel_bytes = b"independently observed compile output"
    build = "7" * 64

    def setUp(self):
        self.store = Store()
        self.store.objects[PRIVATE + SUFFIX] = DATA
        self.ledger = json.dumps({"schema": 1, "client_run": 42, "private_prefix": PRIVATE,
                                  "objects": [{"suffix": SUFFIX, "sha256": SHA, "bytes": len(DATA)}]}).encode()
        self.ledger_sha = hashlib.sha256(self.ledger).hexdigest()
        self.novel_sha = hashlib.sha256(self.novel_bytes).hexdigest()
        self.attestation = {
            "schema": 1, "client_run": 42, "private_prefix": PRIVATE, "ledger_sha256": self.ledger_sha,
            "build_sha256": self.build,
            "stores": [{"request_id": "req-1", "invocation_sha256": "8" * 64, "outcome": "stored",
                        "suffix": self.novel_suffix, "sha256": self.novel_sha, "bytes": len(self.novel_bytes)}],
        }
        self.objects = {self.novel_suffix: self.novel_bytes}

    def export(self, *, pin=None, prefix=PRIVATE, build=None):
        raw = json.dumps(self.attestation).encode()
        return transfer.export_new(self.store, self.ledger, self.ledger_sha, raw,
                                   pin or hashlib.sha256(raw).hexdigest(), 42, prefix,
                                   build or self.build, self.objects)

    def test_creates_only_attributed_key_and_reads_back_seed_and_novel_objects(self):
        result = self.export()
        self.assertEqual(result["objects"], self.attestation["stores"])
        self.assertEqual(self.store.objects[PRIVATE + SUFFIX], DATA)
        self.assertEqual(self.store.objects[PRIVATE + self.novel_suffix], self.novel_bytes)
        put, = [args for op, args in self.store.calls if op == "put"]
        self.assertEqual((put["Key"], put["IfNoneMatch"]), (PRIVATE + self.novel_suffix, "*"))
        self.assertCountEqual([args["Key"] for op, args in self.store.calls if op == "get"],
                              [PRIVATE + SUFFIX, PRIVATE + SUFFIX, PRIVATE + self.novel_suffix])
        self.assertTrue(all(args.get("Prefix", args.get("Key")).startswith(PRIVATE)
                            for _, args in self.store.calls))

    def test_unpinned_or_wrong_build_attribution_does_not_access_store(self):
        for args in ({"pin": "0" * 64}, {"prefix": SHARED}, {"build": "0" * 64}):
            with self.subTest(args=args), self.assertRaises(transfer.TransferError):
                self.export(**args)
        self.assertEqual(self.store.calls, [])

    def test_conflicting_or_unknown_outcome_does_not_access_store(self):
        row = self.attestation["stores"][0]
        for records in ([row, row], [row | {"outcome": "unknown"}], [row | {"invocation_sha256": ""}]):
            self.attestation["stores"] = records
            with self.subTest(records=records), self.assertRaises(transfer.TransferError):
                self.export()
        self.assertEqual(self.store.calls, [])

    def test_cannot_export_seed_key_or_unattributed_bytes(self):
        self.objects[SUFFIX] = DATA
        with self.assertRaises(transfer.TransferError):
            self.export()
        self.attestation["stores"][0].update(suffix=SUFFIX, bytes=len(DATA), sha256=SHA)
        self.objects = {SUFFIX: DATA}
        with self.assertRaises(transfer.TransferError):
            self.export()
        self.assertEqual(self.store.calls, [])

    def test_mutated_novel_bytes_never_written(self):
        self.objects[self.novel_suffix] = b"!" * len(self.novel_bytes)
        with self.assertRaises(transfer.TransferError):
            self.export()
        self.assertEqual(self.store.calls, [])

    def test_preexisting_novel_key_never_overwritten(self):
        self.store.objects[PRIVATE + self.novel_suffix] = self.novel_bytes
        with self.assertRaises(transfer.TransferError):
            self.export()
        self.assertFalse(any(op == "put" for op, _ in self.store.calls))

    def test_corrupt_novel_readback_returns_no_receipt(self):
        get = self.store.get_object

        def corrupt_if_novel(**params):
            result = get(**params)
            if params["Key"] == PRIVATE + self.novel_suffix:
                result["Body"].close()
                result["Body"] = io.BytesIO(b"!" * len(self.novel_bytes))
            return result

        self.store.get_object = corrupt_if_novel
        with self.assertRaises(transfer.TransferError):
            self.export()
        self.assertEqual(self.store.objects[PRIVATE + SUFFIX], DATA)

    def test_seed_changes_during_export_returns_no_receipt(self):
        put = self.store.put_object

        def mutate_seed(**params):
            result = put(**params)
            self.store.objects[PRIVATE + SUFFIX] = b"!" * len(DATA)
            return result

        self.store.put_object = mutate_seed
        with self.assertRaises(transfer.TransferError):
            self.export()

    def test_upload_uses_validated_snapshot_when_caller_replaces_value(self):
        list_objects = self.store.list_objects_v2

        def replace_value(**params):
            self.objects[self.novel_suffix] = b"!" * len(self.novel_bytes)
            return list_objects(**params)

        self.store.list_objects_v2 = replace_value
        receipt = self.export()
        uploaded, = [args["Body"] for op, args in self.store.calls if op == "put"]
        self.assertEqual(uploaded, self.novel_bytes)
        self.assertEqual(receipt["objects"][0]["sha256"], self.novel_sha)

    def test_extra_object_inserted_during_novel_readback_returns_no_receipt(self):
        get = self.store.get_object

        def insert_after_read(**params):
            result = get(**params)
            if params["Key"] == PRIVATE + self.novel_suffix:
                self.store.objects[PRIVATE + "unattributed"] = b"extra"
            return result

        self.store.get_object = insert_after_read
        with self.assertRaisesRegex(transfer.TransferError, "changed during export readback"):
            self.export()

    def test_combined_seed_and_export_budget_checked_before_provider_calls(self):
        combined = len(DATA) + len(self.novel_bytes)
        with patch.object(transfer, "MAX_TOTAL", combined - 1):
            with self.assertRaisesRegex(transfer.TransferError, "private prefix would exceed object budget"):
                self.export()
        self.assertEqual(self.store.calls, [])
