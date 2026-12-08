import copy
import json
import unittest

import active_release_aggregate as gate


class ActiveAggregateTests(unittest.TestCase):
    def inputs(self):
        scope = {"runId": 42, "runAttempt": 1, "workflowSha": "a" * 40,
                 "sourceRevision": "b" * 40, "version": "0.1.4", "bindingSha256": "sha256:" + "c" * 64}
        rows = {}
        for i, (key, (fmt, _)) in enumerate(gate.JOBS.items(), 71):
            rows[key] = {"result": "success", "outputs": {
                "artifact_id": str(i), "archive_sha256": "sha256:" + "a" * 64,
                "package_sha256": "sha256:" + "b" * 64, "package_bytes": "55",
                "binding_sha256": scope["bindingSha256"], "verified": "true",
            }}
        rows["linux_tar"]["outputs"]["smoke_verified"] = "true"
        acceptance = {"scope": scope.copy(), "formats": {
            fmt: {"status": "PASS", "checks": dict.fromkeys(gate.REQUIRED_CHECKS, "PASS"),
                  "packageSha256": "sha256:" + "b" * 64, "packageBytes": 55,
                  "evidenceSha256": "sha256:" + "d" * 64}
            for fmt, _ in gate.JOBS.values()
        }}
        return rows, scope, acceptance

    def test_exact_eight_required_and_no_partial_or_wrong_release(self):
        rows, scope, acceptance = self.inputs()
        self.assertEqual(len(gate.check_formats(rows, scope, acceptance)), 8)
        for scenario in ("missing", "digest", "candidate", "partial", "duplicate"):
            with self.subTest(scenario=scenario):
                need, decision = copy.deepcopy((rows, acceptance))
                if scenario == "missing":
                    need.pop("linux_rpm")
                elif scenario == "digest":
                    need["linux_rpm"]["outputs"]["package_sha256"] = "sha256:" + "0" * 64
                elif scenario == "candidate":
                    decision["scope"]["sourceRevision"] = "9" * 40
                elif scenario == "partial":
                    decision["formats"]["tar.gz"]["checks"]["upgrade"] = "NOT_RUN"
                else:
                    need["linux_rpm"]["outputs"]["artifact_id"] = need["linux_deb"]["outputs"]["artifact_id"]
                with self.assertRaises(gate.Blocked):
                    gate.check_formats(need, scope, decision)

    def test_product_records_are_read_and_bound_not_just_digest_shaped(self):
        rows, scope, acceptance = self.inputs()
        artifacts = {}
        for name, row in acceptance["formats"].items():
            record = {"schemaVersion": 1, "kind": "intcad-client-package-product-evidence",
                      "format": name, "scope": scope, "status": "PASS", "checks": row["checks"],
                      "packageSha256": row["packageSha256"], "packageBytes": row["packageBytes"]}
            raw = json.dumps(record).encode()
            artifacts[name] = raw
            row["evidenceSha256"] = gate.intake._sha(raw)
        gate.check_product_records(scope, acceptance, artifacts)
        acceptance["formats"]["tar.gz"]["evidenceSha256"] = "sha256:" + "0" * 64
        with self.assertRaisesRegex(gate.Blocked, "record digest"):
            gate.check_product_records(scope, acceptance, artifacts)
        record = json.loads(artifacts["tar.gz"])
        record["checks"]["agent"] = "NOT_RUN"
        artifacts["tar.gz"] = json.dumps(record).encode()
        acceptance["formats"]["tar.gz"]["evidenceSha256"] = gate.intake._sha(artifacts["tar.gz"])
        with self.assertRaisesRegex(gate.Blocked, "record does not match"):
            gate.check_product_records(scope, acceptance, artifacts)

    def test_boolean_attempt_never_matches_the_trusted_integer_scope(self):
        rows, scope, acceptance = self.inputs()
        acceptance["scope"]["runAttempt"] = True
        with self.assertRaisesRegex(gate.Blocked, "different release scope"):
            gate.check_formats(rows, scope, acceptance)
