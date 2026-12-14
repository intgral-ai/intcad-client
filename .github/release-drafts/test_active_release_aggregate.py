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


ALL_CHECKS = sorted(gate.REQUIRED_CHECKS)
HANDS_ON = ["agent", "login", "upgrade"]


class DeferredAcceptanceTests(unittest.TestCase):
    """Owner-approved post-release acceptance: NOT_RUN stays NOT_RUN, never PASS."""

    inputs = ActiveAggregateTests.inputs

    def entry(self, **changes):
        entry = {"format": "dmg", "notRun": list(HANDS_ON),
                 "reason": "No macOS machine is available before publication.",
                 "approvedOn": "2026-12-14", "approvedBy": "release-owner",
                 "scope": {"version": "0.1.4", "sourceRevision": "b" * 40}}
        entry.update(changes)
        return entry

    def record(self, *entries):
        return json.dumps({"schemaVersion": 1, "kind": gate.DEFERRALS_KIND,
                           "deferrals": list(entries)}).encode()

    def defer(self, acceptance, format_name="dmg", not_run=HANDS_ON):
        row = acceptance["formats"][format_name]
        row["status"] = "DEFERRED"
        row["checks"] = {name: "NOT_RUN" if name in not_run else "PASS" for name in ALL_CHECKS}
        return row

    def test_shipped_record_is_valid_and_approves_nothing(self):
        self.assertEqual(gate.load_deferrals(gate.DEFERRALS_PATH.read_bytes()), [])

    def test_empty_record_keeps_the_all_pass_rule_and_its_refusal(self):
        rows, scope, acceptance = self.inputs()
        empty = gate.load_deferrals(self.record())
        self.assertEqual(gate.check_formats(rows, scope, acceptance, empty),
                         gate.check_formats(rows, scope, acceptance))
        self.assertEqual(gate.deferred_formats(acceptance), {})
        self.assertEqual(gate.readiness_lines({}),
                         ["PASS: eight accepted primary packages read back; no publication authorization."])
        self.defer(acceptance)
        for deferrals in ((), empty):
            with self.assertRaisesRegex(gate.Blocked, "macos_dmg acceptance deferral is not approved"):
                gate.check_formats(rows, scope, acceptance, deferrals)
        partial = self.inputs()[2]
        partial["formats"]["dmg"]["checks"]["login"] = "NOT_RUN"
        with self.assertRaisesRegex(gate.Blocked, "macos_dmg product acceptance is missing or partial"):
            gate.check_formats(rows, scope, partial, empty)

    def test_approved_deferral_is_accepted_and_reported_as_not_run(self):
        rows, scope, acceptance = self.inputs()
        deferrals = gate.load_deferrals(self.record(self.entry()))
        self.defer(acceptance)
        self.assertEqual(len(gate.check_formats(rows, scope, acceptance, deferrals)), 8)
        self.assertEqual(gate.deferred_formats(acceptance), {"dmg": HANDS_ON})
        lines = gate.readiness_lines(gate.deferred_formats(acceptance))
        self.assertEqual(lines, [
            "DEFERRED: 7 accepted primary packages and 1 with owner-deferred acceptance read back; "
            "no publication authorization.",
            "NOT_RUN dmg: agent, login, upgrade",
        ])
        self.assertFalse(any(line.startswith("PASS") for line in lines))
        # Fewer unverified checks than approved is still inside the approval.
        self.defer(acceptance, not_run=["login"])
        gate.check_formats(rows, scope, acceptance, deferrals)
        self.assertEqual(gate.deferred_formats(acceptance), {"dmg": ["login"]})
        # An unused approval changes nothing for a row that is PASS.
        self.assertEqual(gate.check_formats(rows, scope, self.inputs()[2], deferrals),
                         gate.check_formats(rows, scope, self.inputs()[2]))

    def test_deferred_row_stays_bound_to_bytes_and_its_evidence_record(self):
        rows, scope, acceptance = self.inputs()
        deferrals = gate.load_deferrals(self.record(self.entry()))
        row = self.defer(acceptance)
        row["packageBytes"] = 56
        with self.assertRaisesRegex(gate.Blocked, "does not match accepted bytes"):
            gate.check_formats(rows, scope, acceptance, deferrals)
        row["packageBytes"] = 55
        artifacts = {}
        for name, item in acceptance["formats"].items():
            artifacts[name] = json.dumps({
                "schemaVersion": 1, "kind": "intcad-client-package-product-evidence", "format": name,
                "scope": scope, "status": item["status"], "checks": item["checks"],
                "packageSha256": item["packageSha256"], "packageBytes": item["packageBytes"]}).encode()
            item["evidenceSha256"] = gate.intake._sha(artifacts[name])
        gate.check_formats(rows, scope, acceptance, deferrals)
        gate.check_product_records(scope, acceptance, artifacts)
        claimed = json.loads(artifacts["dmg"])
        claimed["status"], claimed["checks"] = "PASS", dict.fromkeys(ALL_CHECKS, "PASS")
        artifacts["dmg"] = json.dumps(claimed).encode()
        row["evidenceSha256"] = gate.intake._sha(artifacts["dmg"])
        with self.assertRaisesRegex(gate.Blocked, "record does not match"):
            gate.check_product_records(scope, acceptance, artifacts)

    def test_refused_deferred_rows(self):
        rows, scope, base = self.inputs()
        deferrals = gate.load_deferrals(self.record(self.entry()))

        def other_format(a):
            self.defer(a, "msi")

        def outside_set(a):
            self.defer(a, not_run=["login", "install"])

        def failed(a):
            self.defer(a)["checks"]["install"] = "FAIL"

        def nothing_deferred(a):
            self.defer(a, not_run=[])

        def pass_with_not_run(a):
            self.defer(a)["status"] = "PASS"

        def unknown_value(a):
            self.defer(a)["checks"]["login"] = "SKIPPED"

        def unhashable_value(a):
            self.defer(a)["checks"]["login"] = ["NOT_RUN"]

        def missing_check(a):
            self.defer(a)["checks"].pop("recovery")

        def unknown_status(a):
            self.defer(a)["status"] = "NOT_RUN"

        for change in (other_format, outside_set, failed, nothing_deferred, pass_with_not_run,
                       unknown_value, unhashable_value, missing_check, unknown_status):
            with self.subTest(change=change.__name__):
                acceptance = copy.deepcopy(base)
                change(acceptance)
                with self.assertRaises(gate.Blocked):
                    gate.check_formats(rows, scope, acceptance, deferrals)

    def test_deferral_scope_cannot_be_reused_for_another_release(self):
        rows, scope, acceptance = self.inputs()
        self.defer(acceptance)
        for name, value in (("version", "0.1.5"), ("sourceRevision", "9" * 40)):
            with self.subTest(scope=name):
                wrong = self.entry(scope=self.entry()["scope"] | {name: value})
                with self.assertRaisesRegex(gate.Blocked, "deferral is not approved"):
                    gate.check_formats(rows, scope, acceptance, gate.load_deferrals(self.record(wrong)))
        # A second release may carry its own approval beside this one.
        both = gate.load_deferrals(self.record(
            self.entry(scope={"version": "0.1.5", "sourceRevision": "9" * 40}), self.entry()))
        gate.check_formats(rows, scope, acceptance, both)

    def test_every_check_not_run_needs_each_check_named(self):
        rows, scope, acceptance = self.inputs()
        self.defer(acceptance, not_run=ALL_CHECKS)
        with self.assertRaises(gate.Blocked):
            gate.check_formats(rows, scope, acceptance, gate.load_deferrals(self.record(self.entry())))
        named = gate.load_deferrals(self.record(self.entry(notRun=ALL_CHECKS)))
        gate.check_formats(rows, scope, acceptance, named)
        self.assertEqual(gate.deferred_formats(acceptance), {"dmg": ALL_CHECKS})
        for wildcard in ("*", "all", ["*"], ["all"], [], None, True):
            with self.subTest(wildcard=wildcard):
                with self.assertRaises(gate.Blocked):
                    gate.load_deferrals(self.record(self.entry(notRun=wildcard)))

    def test_record_cannot_defer_every_check_of_every_format(self):
        formats = [fmt for fmt, _ in gate.JOBS.values()]
        blanket = [self.entry(format=fmt, notRun=ALL_CHECKS) for fmt in formats]
        with self.assertRaisesRegex(gate.Blocked, "every check of every format"):
            gate.load_deferrals(self.record(*blanket))
        self.assertEqual(len(gate.load_deferrals(self.record(*blanket[:-1]))), 7)
        blanket[-1]["notRun"] = ALL_CHECKS[:-1]
        self.assertEqual(len(gate.load_deferrals(self.record(*blanket))), 8)

    def test_refused_records(self):
        entry = self.entry
        scenarios = {
            "unknown format": self.record(entry(format="pkg")),
            "job key instead of format": self.record(entry(format="macos_dmg")),
            "unknown check": self.record(entry(notRun=["login", "notarize"])),
            "repeated check": self.record(entry(notRun=["login", "login"])),
            "duplicate entry": self.record(entry(), entry(notRun=["login"])),
            "empty reason": self.record(entry(reason=" ")),
            "multi-line reason": self.record(entry(reason="none\nPASS")),
            "impossible date": self.record(entry(approvedOn="2026-02-30")),
            "loose date": self.record(entry(approvedOn="2026-12-14T00:00:00Z")),
            "missing approver": self.record(entry(approvedBy="")),
            "version only": self.record(entry(scope={"version": "0.1.4"})),
            "short revision": self.record(entry(scope={"version": "0.1.4", "sourceRevision": "b" * 7})),
            "unstable version": self.record(entry(scope={"version": "0.1", "sourceRevision": "b" * 40})),
            "extra entry field": self.record(entry() | {"status": "PASS"}),
            "missing entry field": self.record({k: v for k, v in entry().items() if k != "reason"}),
            "entry not an object": self.record("dmg"),
            "wrong kind": json.dumps({"schemaVersion": 1, "kind": "other", "deferrals": []}).encode(),
            "wrong version": json.dumps({"schemaVersion": 2, "kind": gate.DEFERRALS_KIND,
                                         "deferrals": []}).encode(),
            "boolean version": json.dumps({"schemaVersion": True, "kind": gate.DEFERRALS_KIND,
                                           "deferrals": []}).encode(),
            "extra field": json.dumps({"schemaVersion": 1, "kind": gate.DEFERRALS_KIND,
                                       "deferrals": [], "default": "NOT_RUN"}).encode(),
            "not a list": json.dumps({"schemaVersion": 1, "kind": gate.DEFERRALS_KIND,
                                      "deferrals": {}}).encode(),
            "duplicate key": b'{"schemaVersion":1,"kind":"%s","deferrals":[],"deferrals":[]}'
                             % gate.DEFERRALS_KIND.encode(),
            "not json": b"deferrals: []",
        }
        for name, raw in scenarios.items():
            with self.subTest(scenario=name):
                with self.assertRaises(gate.Blocked):
                    gate.load_deferrals(raw)

    def test_summary_is_written_only_when_something_was_deferred(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as directory:
            summary = Path(directory) / "summary.md"
            gate.write_summary({"GITHUB_STEP_SUMMARY": str(summary)}, {})
            self.assertFalse(summary.exists())
            gate.write_summary({}, {"dmg": HANDS_ON})
            gate.write_summary({"GITHUB_STEP_SUMMARY": str(summary)}, {"dmg": HANDS_ON})
            text = summary.read_text()
            self.assertIn("NOT_RUN dmg: agent, login, upgrade", text)
            self.assertNotIn("PASS", text)


if __name__ == "__main__":
    unittest.main()
