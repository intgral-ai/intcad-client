"""Offline controls; no provider, credentials, or activation values."""

import copy
import hashlib
import importlib.util
import json
import unittest


FORMATS = (
    "windows_msi", "macos_dmg", "linux_deb", "linux_rpm", "linux_appimage",
    "linux_tar", "linux_arch", "linux_flatpak",
)
ROLE_KINDS = {
    "client": "client-product-acceptance",
    "platform": "platform-release-eligibility",
    "agent": "agent-product-admission",
    "notices": "notices-rights-disposition",
    **{f"{role}/{fmt}": role for fmt in FORMATS
       for role in ("tools", "predecessor", "plan")},
}


def encoded(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode()


def sha(value):
    return "sha256:" + hashlib.sha256(value).hexdigest()


def pin(raw, *, origin="offline-independent"):
    return {"origin": origin, "sha256": sha(raw)}


class AdmissionFixture:
    def __init__(self):
        self.source = {
            "ref": "refs/heads/fixture-candidate",
            "revision": "628ad5cf3336213f5859f098e184078a6e1da869",
            "tree": "2" * 40, "lockSha256": sha(b"lock"),
        }
        self.workflow = {
            "repositoryId": 19, "workflowPath": ".github/workflows/never-register.yml",
            "workflowRef": "refs/heads/main", "workflowSha": "3" * 40,
            "controllerSha256": sha(b"controller"),
        }
        self.contract = b"offline contract bytes"
        self.policy = {
            "source": copy.deepcopy(self.source), "workflow": copy.deepcopy(self.workflow),
            "contractSha256": sha(self.contract),
            "clientPayloads": {target: sha(f"v0.1.4-payload/{target}".encode()) for target in
                               ("linux_x64", "windows_x64", "macos_arm64")},
        }
        self.provider = dict(self.workflow, runId=9010, runAttempt=1, actorId=71)
        self.records = {}
        self.roles = {}
        for index, (role, kind) in enumerate(ROLE_KINDS.items(), start=1):
            receipt = {
                "issuer": f"fixture-{role}", "repositoryId": 21,
                "workflowSha": "4" * 40, "runId": 100 + index, "runAttempt": 2,
                "artifactId": 200 + index,
            }
            body = {"schemaVersion": 1, "kind": kind, "status": "PASS"}
            if not role.startswith("predecessor/"):
                body["source"] = self.source
            if role.startswith("predecessor/"):
                body["packageSha256"] = sha(f"old/{role}".encode())
                body["version"] = "0.1.3"
                body["packageIdentity"] = f"fixture-{role}-0.1.3"
            if role.startswith("tools/"):
                body.update(recipeSha256=sha(b"recipe"), toolsSha256=sha(b"tool archive"),
                            environmentSha256=sha(b"environment"))
            if role == "client":
                body["targetOutcomes"] = {
                    target: {"status": "PASS", "testedPayloadSha256": digest}
                    for target, digest in self.policy["clientPayloads"].items()
                }
            if role == "platform":
                body["scope"] = "release-eligibility"
                body["fullWorkspaceSuite"] = "excluded"
            if role == "agent":
                body["agentSourceSha256"] = sha(b"agent source")
                body["targets"] = {"linux_x64": {
                    "dependenciesSha256": sha(b"runtime and native dependencies"),
                    "payloadSha256": sha(b"agent payload"),
                    "productAcceptance": "PASS", "distributionAuthority": "APPROVED",
                }}
            if role == "notices":
                body["rightsDisposition"] = "APPROVED"
                body["noticeInputsSha256"] = sha(b"actual notice input manifest")
                body["packagedNoticeSha256"] = {fmt: sha(fmt.encode()) for fmt in FORMATS}
            if role.startswith("plan/"):
                body["checks"] = {step: "PASS" for step in
                                  ("install", "launch", "upgrade", "retention", "rollback")}
            raw = encoded(body)
            self.records[role] = (raw, receipt)
            self.roles[role] = {"sha256": sha(raw), "receipt": copy.deepcopy(receipt)}
        self.prerequisites = {
            "schemaVersion": 1, "kind": "intcad-client-stage0-prerequisites",
            "purpose": "private-first-attempt-baseline", "version": "0.1.4",
            "source": self.source, "workflow": self.workflow,
            "contractSha256": sha(self.contract), "evidence": self.roles,
            "clientPayloads": self.policy["clientPayloads"].copy(),
        }
        self.admission = {
            "schemaVersion": 1, "kind": "intcad-client-stage0-run-admission",
            "approvalId": "fixture-owner-grant",
            "prerequisitesSha256": sha(encoded(self.prerequisites)), "context": dict(self.provider),
        }

    def resolve(self, role, _descriptor):
        return self.records[role]

    def replace_evidence(self, role, **fields):
        raw, receipt = self.records[role]
        body = json.loads(raw)
        body.update(fields)
        raw = encoded(body)
        self.records[role] = (raw, receipt)
        self.roles[role]["sha256"] = sha(raw)

    def decision(self):
        return {
            "status": "CURRENT", "approvalId": self.admission["approvalId"],
            "runId": self.provider["runId"],
            "prerequisitesSha256": self.admission["prerequisitesSha256"],
            "admissionSha256": sha(encoded(self.admission)),
        }


class AdmissionTests(unittest.TestCase):
    def setUp(self):
        if importlib.util.find_spec("stage0_admission") is None:
            self.fail("offline Stage-0 validator is not implemented")
        import stage0_admission as validator
        self.v = validator
        self.f = AdmissionFixture()

    def prerequisites(self, *, raw=None, trusted_pin="default"):
        value = encoded(self.f.prerequisites) if raw is None else raw
        if trusted_pin == "default":
            trusted_pin = pin(value)
        return self.v.verify_prerequisites(value, trusted_pin, self.f.resolve, self.f.policy)

    def admit(self, *, resolved=None, trusted_pin="default", decision="default"):
        if resolved is None:
            resolved = self.prerequisites()
        raw = encoded(self.f.admission)
        if trusted_pin == "default":
            trusted_pin = pin(raw)
        if decision == "default":
            decision = self.f.decision()
        return self.v.bind_first_attempt(
            resolved, raw, trusted_pin, self.f.provider, lambda _a, _r: decision,
        )

    def test_s01_accept_prerequisites_only_for_offline_validation(self):
        accepted = self.prerequisites()
        self.assertEqual(accepted.status, "OFFLINE_ONLY")
        self.assertEqual(dict(accepted.client_payloads), self.f.policy["clientPayloads"])
        self.assertEqual(accepted.predecessors["linux_tar"], sha(b"old/predecessor/linux_tar"))
        self.assertEqual(accepted.checks["linux_tar"]["upgrade"], "PASS")

    def test_s02_no_prerequisite_authority_from_offer(self):
        raw = encoded(self.f.prerequisites)
        for bad in (None, pin(raw, origin="producer")):
            with self.subTest(pin=bad), self.assertRaises(self.v.Blocked):
                self.prerequisites(trusted_pin=bad)

    def test_s03_evidence_must_be_positive(self):
        for status in (None, "WITHDRAWN", "EXPIRED", "REVOKED", "FAIL", "NOT_RUN", "UNKNOWN"):
            with self.subTest(status=status), self.assertRaises(self.v.Blocked):
                self.f.replace_evidence("notices", status=status)
                self.prerequisites()

    def test_s04_build_receipt_or_synthetic_is_not_product(self):
        for kind in ("scope-only-build", "synthetic"):
            with self.subTest(kind=kind), self.assertRaises(self.v.Blocked):
                self.f.replace_evidence("client", kind=kind)
                self.prerequisites()

    def test_s05_agent_and_notice_roles_are_mandatory(self):
        for role in ("agent", "notices"):
            with self.subTest(role=role):
                before = self.f.roles.pop(role)
                with self.assertRaises(self.v.Blocked):
                    self.prerequisites()
                self.f.roles[role] = before

    def test_s05_incomplete_agent_and_open_rights_are_denied(self):
        self.f.replace_evidence("agent", targets={"linux_x64": {"productAcceptance": "PASS"}})
        with self.assertRaises(self.v.Blocked):
            self.prerequisites()
        self.f = AdmissionFixture()
        self.f.replace_evidence("notices", rightsDisposition="OPEN")
        with self.assertRaises(self.v.Blocked):
            self.prerequisites()
        self.f = AdmissionFixture()
        self.f.replace_evidence("notices", packagedNoticeSha256={"linux_tar": sha(b"only one format")})
        with self.assertRaises(self.v.Blocked):
            self.prerequisites()

    def test_s05_actual_notice_inputs_are_required_even_when_outputs_are_pinned(self):
        raw, receipt = self.f.records["notices"]
        body = json.loads(raw)
        del body["noticeInputsSha256"]
        raw = encoded(body)
        self.f.records["notices"] = (raw, receipt)
        self.f.roles["notices"]["sha256"] = sha(raw)
        with self.assertRaises(self.v.Blocked):
            self.prerequisites()

    def test_s06_wrong_ref_tree_revision_lock_or_platform_provenance(self):
        for key in self.f.source:
            before = self.f.source[key]
            self.f.source[key] = "not-the-pinned-value"
            with self.subTest(key=key), self.assertRaises(self.v.Blocked):
                self.prerequisites()
            self.f.source[key] = before
        self.f.records["platform"][1]["artifactId"] += 1
        with self.assertRaises(self.v.Blocked):
            self.prerequisites()

    def test_s07_authoritative_earlier_prerequisite_runs_are_distinct(self):
        accepted = self.prerequisites()
        for role in ("client", "platform", "agent", "predecessor/linux_tar"):
            with self.subTest(role=role):
                self.assertNotEqual(self.f.records[role][1]["runId"], self.f.provider["runId"])
        self.assertEqual(accepted.status, "OFFLINE_ONLY")

    def test_s07_earlier_client_acceptance_must_match_each_selected_payload(self):
        baseline = json.loads(self.f.records["client"][0])["targetOutcomes"]
        for target in baseline:
            for changed in ({"status": "PASS"}, {"status": "PASS", "testedPayloadSha256": sha(b"other payload")}):
                with self.subTest(target=target, changed=changed):
                    self.f.replace_evidence("client", targetOutcomes=dict(baseline, **{target: changed}))
                    with self.assertRaises(self.v.Blocked):
                        self.prerequisites()

    def test_s07_record_and_evidence_cannot_reselect_the_trusted_payload(self):
        target = "windows_x64"
        substitute = sha(b"alternate product package")
        self.f.prerequisites["clientPayloads"][target] = substitute
        outcomes = json.loads(self.f.records["client"][0])["targetOutcomes"]
        outcomes[target]["testedPayloadSha256"] = substitute
        self.f.replace_evidence("client", targetOutcomes=outcomes)
        with self.assertRaises(self.v.Blocked):
            self.prerequisites()

    def test_s08_evidence_must_match_exact_approved_bytes(self):
        for role in ("tools/linux_tar", "predecessor/linux_tar"):
            raw, receipt = self.f.records[role]
            self.f.records[role] = (raw + b" ", receipt)
            with self.subTest(role=role), self.assertRaises(self.v.Blocked):
                self.prerequisites()
            self.f.records[role] = (raw, receipt)

    def test_s08_tool_and_predecessor_identity_fields_must_be_pinned(self):
        for role, changes in (
            ("tools/linux_tar", {"recipeSha256": None}),
            ("tools/linux_tar", {"environmentSha256": "mutable-tag"}),
            ("predecessor/linux_tar", {"packageIdentity": ""}),
        ):
            self.f = AdmissionFixture()
            self.f.replace_evidence(role, **changes)
            with self.subTest(role=role, changes=changes), self.assertRaises(self.v.Blocked):
                self.prerequisites()

    def test_s08_lifecycle_waiver_requires_a_reason_and_cannot_waive_a_format(self):
        role = "plan/linux_tar"
        checks = json.loads(self.f.records[role][0])["checks"]
        reason = {"outcome": "NOT_APPLICABLE", "reason": "Fixture-specific documented exception"}
        for changes in (dict(checks, rollback="NOT_APPLICABLE"),
                        {step: reason for step in checks}):
            self.f.replace_evidence(role, checks=changes)
            with self.subTest(changes=changes), self.assertRaises(self.v.Blocked):
                self.prerequisites()
        self.f.replace_evidence(role, checks=dict(checks, rollback=reason))
        self.assertEqual(dict(self.prerequisites().checks["linux_tar"]["rollback"]), reason)

    def test_s08_resolver_cannot_rewrite_its_expected_receipt(self):
        raw = encoded(self.f.prerequisites)

        def resolve(role, descriptor):
            offered, receipt = self.f.resolve(role, descriptor)
            if role == "client":
                descriptor["receipt"]["artifactId"] += 1
                return offered, descriptor["receipt"]
            return offered, receipt

        with self.assertRaises(self.v.Blocked):
            self.v.verify_prerequisites(raw, pin(raw), resolve, self.f.policy)

    def test_s09_strict_schema_duplicate_unknown_and_wrong_types(self):
        raw = encoded(self.f.prerequisites)
        malformed = (
            b'{"schemaVersion":1,' + raw[1:],
            encoded(dict(self.f.prerequisites, schemaVersion=True)),
            encoded(dict(self.f.prerequisites, unexpected=True)),
        )
        for offered in malformed:
            with self.subTest(offered=offered[:80]), self.assertRaises(self.v.Blocked):
                self.prerequisites(raw=offered)

    def test_s10_earlier_receipt_requires_independent_provenance(self):
        for role in ("client", "agent"):
            raw, receipt = self.f.records[role]
            self.f.records[role] = (raw, dict(receipt, issuer="unverified"))
            with self.subTest(role=role), self.assertRaises(self.v.Blocked):
                self.prerequisites()
            self.f.records[role] = (raw, receipt)

    def test_s10_matching_malformed_provenance_is_still_rejected(self):
        role = "platform"
        self.f.records[role][1]["workflowSha"] = "not-a-commit"
        self.f.roles[role]["receipt"]["workflowSha"] = "not-a-commit"
        with self.assertRaises(self.v.Blocked):
            self.prerequisites()

    def test_s11_format_contract_digest_is_independently_fixed(self):
        self.f.prerequisites["contractSha256"] = sha(b"other valid contract")
        with self.assertRaises(self.v.Blocked):
            self.prerequisites()

    def test_r01_exact_first_attempt_of_allocated_run_is_fixture_only(self):
        self.assertEqual(self.admit().status, "OFFLINE_ONLY")

    def test_r02_workflow_path_and_ref_are_independent_pins(self):
        for field in ("workflowPath", "workflowRef"):
            before = self.f.provider[field]
            self.f.provider[field] = "substituted"
            self.f.admission["context"][field] = "substituted"
            with self.subTest(field=field), self.assertRaises(self.v.Blocked):
                self.admit()
            self.f.provider[field] = self.f.admission["context"][field] = before

    def test_r03_attempt_two_refused_even_if_records_agree(self):
        self.f.admission["context"]["runAttempt"] = 2
        for actual in (1, 2):
            self.f.provider["runAttempt"] = actual
            with self.subTest(actual=actual), self.assertRaises(self.v.Blocked):
                self.admit()

    def test_r04_approval_does_not_authorize_a_new_run(self):
        self.f.provider["runId"] += 1
        with self.assertRaises(self.v.Blocked):
            self.admit()

    def test_r05_wrong_actor_repository_or_controller_denied(self):
        for field, wrong in (("actorId", 72), ("repositoryId", 20), ("controllerSha256", sha(b"other"))):
            before = self.f.provider[field]
            self.f.provider[field] = wrong
            with self.subTest(field=field), self.assertRaises(self.v.Blocked):
                self.admit()
            self.f.provider[field] = before

    def test_r05_missing_independent_provider_context(self):
        accepted = self.prerequisites()
        raw = encoded(self.f.admission)
        with self.assertRaises(self.v.Blocked):
            self.v.bind_first_attempt(accepted, raw, pin(raw), None, lambda _a, _r: self.f.decision())

    def test_r06_fresh_authority_is_required_at_permit_boundary(self):
        self.assertEqual(self.admit().status, "OFFLINE_ONLY")
        current = self.f.decision()
        for updated in (None, dict(current, status="WITHDRAWN"), dict(current, status="STALE"),
                        dict(current, admissionSha256=sha(b"replaced"))):
            with self.subTest(updated=updated), self.assertRaises(self.v.Blocked):
                self.admit(decision=updated)

    def test_r07_no_admission_authority_from_offer(self):
        for bad in (None, pin(encoded(self.f.admission), origin="needs")):
            with self.subTest(pin=bad), self.assertRaises(self.v.Blocked):
                self.admit(trusted_pin=bad)

    def test_r08_authority_must_bind_the_verified_prerequisites(self):
        self.f.admission["prerequisitesSha256"] = sha(b"different prerequisites")
        with self.assertRaises(self.v.Blocked):
            self.admit()
