"""Synthetic tests for the release-only Platform qualification boundary."""

from dataclasses import replace
from hashlib import sha256
import json
import unittest

from platform_release_eligibility import (
    PlatformEligibilityError,
    PlatformEligibilityPins,
    verify_platform_release_eligibility,
)


LINUX = "x86_64-unknown-linux-gnu"
WINDOWS = "x86_64-pc-windows-msvc"
MACOS = "aarch64-apple-darwin"
CONTROL = "a" * 40
SOURCE = "b" * 40
TREE = "c" * 40
LOCK = "d" * 64
POLICY = "e" * 64
RUN_ID = 2001


def aggregate():
    context = {"controlSha": CONTROL, "runId": RUN_ID, "runAttempt": 1}
    return {
        "schemaVersion": 1,
        "kind": "platform-release-eligibility",
        "repositoryId": 1472230006,
        "workflowRef": "intgral-ai/intcad-platform/.github/workflows/release-eligibility.yml@refs/heads/main",
        **context,
        "policySha256": POLICY,
        "source": {"revision": SOURCE, "tree": TREE, "lockSha256": LOCK},
        "lanes": {
            target: {
                **context, "target": target, "policySha256": POLICY, "conclusion": "success",
                "jobId": 300 + i, "artifactId": 400 + i,
                "artifactSha256": f"sha256:{i:064x}", "recordSha256": f"{i + 10:064x}",
            }
            for i, target in enumerate((LINUX, WINDOWS, MACOS), start=1)
        },
    }


def encode(record):
    return (json.dumps(record, indent=2, sort_keys=True) + "\n").encode("utf-8")


def digest(raw):
    return "sha256:" + sha256(raw).hexdigest()


class PlatformReleaseEligibilityTests(unittest.TestCase):
    def setUp(self):
        self.raw = encode(aggregate())
        self.pins = PlatformEligibilityPins(
            control_sha=CONTROL, run_id=RUN_ID, policy_sha256=POLICY,
            source_revision=SOURCE, source_tree=TREE, source_lock_sha256=LOCK,
            record_sha256=digest(self.raw),
        )

    def verify(self, raw, *, pins=None, engine=SOURCE):
        return verify_platform_release_eligibility(
            raw, pins=self.pins if pins is None else pins, locked_engine_revision=engine,
        )

    def assert_rejected(self, raw):
        # Re-pin deliberately: this exercises the semantic checks, not just the hash.
        with self.assertRaises(PlatformEligibilityError):
            self.verify(raw, pins=replace(self.pins, record_sha256=digest(raw)))

    def test_returns_digest_of_exact_verified_bytes(self):
        self.assertEqual(self.verify(self.raw), digest(self.raw))
        alternate = self.raw.replace(b"\n", b"\r\n")
        self.assertNotEqual(digest(alternate), digest(self.raw))
        with self.assertRaises(PlatformEligibilityError):
            self.verify(alternate)
        self.assertEqual(
            self.verify(alternate, pins=replace(self.pins, record_sha256=digest(alternate))),
            digest(alternate),
        )

    def test_rejects_independently_mismatched_pins(self):
        for field, wrong in (
            ("control_sha", "0" * 40), ("run_id", RUN_ID + 1), ("policy_sha256", "0" * 64),
            ("source_revision", "0" * 40), ("source_tree", "0" * 40), ("source_lock_sha256", "0" * 64),
            ("record_sha256", "sha256:" + "0" * 64),
        ):
            with self.subTest(field=field), self.assertRaises(PlatformEligibilityError):
                self.verify(self.raw, pins=replace(self.pins, **{field: wrong}))

    def test_compares_locked_desktop_engine_to_source_not_controller(self):
        for wrong in (CONTROL, "0" * 40, SOURCE.upper(), None):
            with self.subTest(engine=wrong), self.assertRaises(PlatformEligibilityError):
                self.verify(self.raw, engine=wrong)

    def test_rejects_same_revision_for_controller_and_tested_source(self):
        record = aggregate()
        record["source"]["revision"] = CONTROL
        raw = encode(record)
        pins = replace(self.pins, source_revision=CONTROL, record_sha256=digest(raw))
        with self.assertRaisesRegex(PlatformEligibilityError, "distinct controller and source"):
            self.verify(raw, pins=pins, engine=CONTROL)

    def test_rejects_wrong_aggregate_fields_and_native_json_types(self):
        for changes in (
            {"kind": "platform-test-inventory"}, {"kind": "platform-native-regression"},
            {"schemaVersion": 2}, {"schemaVersion": True}, {"runAttempt": 1.0}, {"runAttempt": 2},
            {"runId": str(RUN_ID)}, {"runId": float(RUN_ID)}, {"repositoryId": 1472230006.0},
            {"repositoryId": 1}, {"workflowRef": aggregate()["workflowRef"].replace("/main", "/candidate")},
            {"extra": None}, {"source": {**aggregate()["source"], "extra": None}}, {"source": []},
            {"source": {"revision": SOURCE, "tree": TREE}},
        ):
            with self.subTest(changes=changes):
                self.assert_rejected(encode(aggregate() | changes))
        for field in aggregate():
            with self.subTest(missing=field):
                record = aggregate()
                del record[field]
                self.assert_rejected(encode(record))

    def test_rejects_missing_extra_and_misplaced_targets(self):
        record = aggregate()
        lanes = record["lanes"]
        for wrong in (
            [], {LINUX: lanes[LINUX], WINDOWS: lanes[WINDOWS]}, lanes | {"x86_64-apple-darwin": lanes[MACOS]},
            lanes | {LINUX: lanes[WINDOWS], WINDOWS: lanes[LINUX]},
            lanes | {LINUX: lanes[WINDOWS]},
        ):
            with self.subTest(lanes=wrong):
                self.assert_rejected(encode(record | {"lanes": wrong}))

    def test_rejects_receipts_with_wrong_context_shape_ids_or_digests(self):
        record = aggregate()
        lanes = record["lanes"]
        for changes in (
            {"controlSha": SOURCE}, {"runId": RUN_ID + 1}, {"runAttempt": 2}, {"runAttempt": True},
            {"runId": str(RUN_ID)}, {"policySha256": "0" * 64}, {"conclusion": "failure"},
            {"jobId": lanes[WINDOWS]["jobId"]}, {"artifactId": lanes[MACOS]["artifactId"]},
            {"jobId": True}, {"jobId": 0}, {"artifactId": "401"}, {"artifactId": -1},
            {"artifactSha256": "0" * 64}, {"artifactSha256": "sha256:" + "A" * 64},
            {"recordSha256": "sha256:" + "0" * 64}, {"recordSha256": "0" * 63},
            {"conclusion": ["success"]}, {"source": record["source"]},
        ):
            with self.subTest(changes=changes):
                self.assert_rejected(encode(record | {"lanes": lanes | {LINUX: lanes[LINUX] | changes}}))
        for field in lanes[LINUX]:
            with self.subTest(missing=field):
                wrong = dict(lanes[LINUX])
                del wrong[field]
                self.assert_rejected(encode(record | {"lanes": lanes | {LINUX: wrong}}))

    def test_independent_aggregate_digest_rejects_swapped_lane_ids(self):
        record = aggregate()
        linux, windows = (record["lanes"][key] for key in (LINUX, WINDOWS))
        for key in ("jobId", "artifactId"):
            linux[key], windows[key] = windows[key], linux[key]
        with self.assertRaises(PlatformEligibilityError):
            self.verify(encode(record))

    def test_rejects_invalid_duplicate_or_oversized_json(self):
        for label, wrong in (
            ("empty", b""),
            ("malformed", self.raw[:-3]),
            ("non-UTF8", self.raw + b"\xff"),
            ("UTF-16", self.raw.decode().encode("utf-16")),
            ("not an object", b"[]"),
            ("too deep", b"[" * 3000 + b"]" * 3000),
            ("nonfinite", self.raw.replace(b'"schemaVersion": 1', b'"schemaVersion": NaN')),
            ("duplicate top-level", b'{"schemaVersion":1,' + self.raw[1:]),
            ("duplicate nested", self.raw.replace(b'"jobId": 301,', b'"jobId": 301, "\\u006aobId": 301,')),
            ("duplicate target", self.raw.replace(b'"lanes": {', b'"lanes": {"' + LINUX.encode() + b'": {},')),
            ("oversized whitespace", self.raw + b" " * (64 * 1024)),
        ):
            with self.subTest(label=label):
                self.assert_rejected(wrong)
        with self.assertRaises(PlatformEligibilityError):
            self.verify(bytearray(self.raw))
