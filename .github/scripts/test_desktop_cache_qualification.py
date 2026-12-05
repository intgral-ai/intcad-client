import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import desktop_build_policy as policy
import desktop_cache_qualification as qualification
from desktop_cache_transfer import TransferError, sha256
from test_desktop_cache_transfer import DATA, PRIVATE, SHA, SUFFIX, Store


NEW_KEY = "bcd" + "a" * 61
NEW_SUFFIX = f"b/c/d/{NEW_KEY}"
NEW = b"new cache object"


class ScopedStore:
    def __init__(self, backing, prefix, reads, writes=()):
        self.backing = backing
        self.prefix = prefix
        self.reads = {prefix + name for name in reads}
        self.writes = {prefix + name for name in writes}

    def list_objects_v2(self, **params):
        if params["Prefix"] != self.prefix:
            raise AssertionError("out-of-scope listing")
        return self.backing.list_objects_v2(**params)

    def get_object(self, **params):
        if params["Key"] not in self.reads:
            raise AssertionError("out-of-scope GET")
        return self.backing.get_object(**params)

    def put_object(self, **params):
        if params["Key"] not in self.writes or params["IfNoneMatch"] != "*":
            raise AssertionError("out-of-scope PUT")
        return self.backing.put_object(**params)


class QualificationTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.parent = Path(temp.name)
        self.store = Store()
        self.store.objects = {PRIVATE + SUFFIX: DATA}
        self.row = {"suffix": SUFFIX, "bytes": len(DATA), "sha256": SHA}
        self.ledger = json.dumps({"schema": 1, "client_run": 42, "private_prefix": PRIVATE,
                                  "objects": [self.row], "producer_artifact_id": 77,
                                  "producer_archive_sha256": "f" * 64}).encode()
        self.build = {
            "schema": "intcad-desktop-build/1", "run": {"run_id": 42, "run_attempt": 1},
            "candidate": {"commit": policy.SOURCE_COMMIT, "tree": policy.SOURCE_TREE,
                          "lock_sha256": policy.LOCK_SHA256},
            "binaries": {name: {"sha256": digest * 64, "bytes": 4096, "version": f"{name} 0.1.4",
                                "interpreter": "/lib64/ld-linux-x86-64.so.2",
                                "loader": ["libc.so.6 => /lib/x86_64-linux-gnu/libc.so.6"]}
                         for name, digest in (("intcad", "a"), ("intcad-cli", "b"))},
            "tests": [{"id": name, "status": "passed", "volumes_mm3": volumes, "sha256": digest * 64}
                      for name, volumes, digest in (
                          ("cli-native-save-reopen", [6000], "c"),
                          ("cli-native-update-reopen", [6000, 24], "d"),
                          ("cli-native-backup-exact-reopen", [6000], "c"),
                      )],
        }
        self.observed = {
            "schema": 1, "scope": "full-desktop-build", "client_run": 42, "private_prefix": PRIVATE,
            "ledger_sha256": sha256(self.ledger),
            "hits": [self.row | {"terminal": "cache hit", "compiler_runs": 0, "request_id": "hit-1",
                                 "invocation_sha256": "1" * 64}],
            "stores": [{"request_id": "miss-1", "invocation_sha256": "2" * 64, "outcome": "stored",
                        "suffix": NEW_SUFFIX, "bytes": len(NEW), "sha256": sha256(NEW)}],
        }
        self.writers = []
        self.readers = []
        self.objects = {NEW_SUFFIX: NEW}
        self.mutate_seed = False

    def offline(self, seed):
        self.assertEqual(tuple(seed.mounts)[0], (seed.cache, "/cache"))
        self.assertEqual((seed.cache / SUFFIX.replace("/f/", "/")).read_bytes(), DATA)
        if self.mutate_seed:
            (seed.cache / SUFFIX.replace("/f/", "/")).write_bytes(b"!" * len(DATA))
        inventory = json.dumps(self.build).encode()
        observed = json.dumps(self.observed | {"build_sha256": sha256(inventory)}).encode()
        return qualification.FullDesktopResult(inventory, observed, self.objects)

    def writer(self, prefix, seeds, novel):
        self.writers.append((prefix, seeds, novel))
        return ScopedStore(self.store, prefix, (*seeds, *novel), novel)

    def reader(self, prefix, suffixes):
        self.readers.append((prefix, suffixes))
        return ScopedStore(self.store, prefix, suffixes)

    def run_qualification(self):
        with patch.object(qualification, "protect_seed", side_effect=lambda cache, _rows: {cache: "/cache"}):
            return qualification.qualify_and_export(self.reader, self.writer, self.ledger, sha256(self.ledger),
                                                     42, PRIVATE, self.parent, self.offline)

    def test_full_build_bound_hit_and_novel_store_export_only_after_seal_check(self):
        result = self.run_qualification()
        self.assertEqual(result["export"]["objects"][0]["suffix"], NEW_SUFFIX)
        self.assertEqual(self.readers, [(PRIVATE, (SUFFIX,))])
        self.assertEqual(self.writers, [(PRIVATE, (SUFFIX,), (NEW_SUFFIX,))])
        self.assertEqual(self.store.objects[PRIVATE + SUFFIX], DATA)
        self.assertEqual(self.store.objects[PRIVATE + NEW_SUFFIX], NEW)
        put, = [args for op, args in self.store.calls if op == "put"]
        self.assertEqual((put["Key"], put["IfNoneMatch"]), (PRIVATE + NEW_SUFFIX, "*"))

    def test_failed_seed_storage_capability_never_runs_desktop_or_export(self):
        with patch.object(qualification, "protect_seed", side_effect=qualification.VerityUnsupported("no verity")):
            with self.assertRaises(qualification.VerityUnsupported):
                qualification.qualify_and_export(self.reader, self.writer, self.ledger, sha256(self.ledger),
                                                  42, PRIVATE, self.parent, lambda *_: self.fail("ran desktop"))
        self.assertEqual(self.writers, [])

    def test_replay_unknown_hit_changed_seed_or_unattributed_bytes_never_open_writer(self):
        for scenario in ("replay", "unknown", "changed-seed", "unattributed", "no-cli"):
            with self.subTest(scenario=scenario), TemporaryDirectory() as scratch:
                self.setUp()
                self.parent = Path(scratch)
                if scenario == "replay":
                    self.observed["scope"] = "isolated rustc replay"
                if scenario == "unknown":
                    self.observed["hits"][0]["terminal"] = "UNKNOWN"
                if scenario == "changed-seed":
                    self.mutate_seed = True
                if scenario == "unattributed":
                    self.objects[SUFFIX] = DATA
                if scenario == "no-cli":
                    self.build["tests"] = []
                with self.assertRaises(TransferError):
                    self.run_qualification()
                self.assertEqual(self.writers, [])
                self.assertFalse(any(op == "put" for op, _ in self.store.calls))

    def test_incomplete_or_contradictory_elf_and_cli_evidence_denies_writer(self):
        mutations = (
            ("binary-size", lambda: self.build["binaries"]["intcad"].pop("bytes")),
            ("binary-version", lambda: self.build["binaries"]["intcad-cli"].update(version="intcad-cli 0.1.3")),
            ("interpreter", lambda: self.build["binaries"]["intcad"].update(interpreter="/wrong")),
            ("loader", lambda: self.build["binaries"]["intcad"].update(loader=["libx.so => not found"])),
            ("missing-cli-digest", lambda: self.build["tests"][0].pop("sha256")),
            ("wrong-cli-volumes", lambda: self.build["tests"][1].update(volumes_mm3=[6000, 23])),
            ("backup-digest", lambda: self.build["tests"][2].update(sha256="e" * 64)),
        )
        for name, mutate in mutations:
            with self.subTest(name=name):
                self.setUp()
                mutate()
                with self.assertRaises(TransferError):
                    self.run_qualification()
                self.assertEqual(self.writers, [])
