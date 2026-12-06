from dataclasses import replace
import json
import unittest

from release_qualification_readback import admit_from_provider, qualify_from_provider
from release_candidate_qualification import CandidateQualificationError
import test_release_candidate_qualification as candidate


PREFIX = "repos/intgral-ai/intcad-platform/actions/"
UPLOAD = (
    "2026-01-01T12:10:00.5287563Z Artifact {} has been successfully uploaded! "
    "Final size is {} bytes. Artifact ID is {}"
)


class ReleaseQualificationReadbackTests(unittest.TestCase):
    def setUp(self):
        fixture = candidate.ReleaseCandidateQualificationTests()
        fixture.setUp()
        provider = fixture.provider
        self.arguments = {
            "approved_binding": fixture.approved, "source_pins": fixture.pins,
            "checkout": fixture.checkout, "platform_pins": provider["platform_pins"],
            "now": provider["now"],
        }
        self.admissions = (fixture.client_admission(), fixture.second_client_admission())
        self.responses = {
            PREFIX + "runs/2001": json.dumps(provider["run"]).encode(),
            PREFIX + "runs/2001/attempts/1/jobs?per_page=10": json.dumps(provider["attempt_jobs"]).encode(),
            PREFIX + "artifacts/58": json.dumps(provider["artifact"]).encode(),
            PREFIX + "jobs/56/logs": (
                UPLOAD.format(provider["artifact"]["name"], len(provider["raw_archive"]), 58) + "\n"
            ).encode(),
            PREFIX + "artifacts/58/zip": provider["raw_archive"],
        }
        self.requested = []
        self.limits = []

    def fetch(self, path, limit):
        self.requested.append(path)
        self.limits.append(limit)
        return self.responses[path]

    def qualify(self, **changes):
        return qualify_from_provider(fetch=self.fetch, **(self.arguments | changes))

    def test_authenticates_exact_attempt_and_by_id_archive_before_admission(self):
        self.assertEqual(self.qualify(), self.arguments["approved_binding"])
        self.assertEqual(self.requested, list(self.responses))
        self.assertEqual(self.limits, [1024 * 1024] * 3 + [2 * 1024 * 1024, 64 * 1024])

    def test_two_client_admissions_reuse_one_authenticated_provider_readback(self):
        result = admit_from_provider(
            admissions=self.admissions, platform_pins=self.arguments["platform_pins"],
            now=self.arguments["now"], fetch=self.fetch,
        )
        self.assertEqual(result.qualification_sha256, self.arguments["approved_binding"]["qualificationSha256"])
        self.assertEqual(result.bindings, tuple(admission.binding for admission in self.admissions))
        self.assertEqual(self.requested, list(self.responses))
        self.assertEqual(self.limits, [1024 * 1024] * 3 + [2 * 1024 * 1024, 64 * 1024])

    def test_malformed_ids_never_become_provider_paths(self):
        for field, value in (("artifact_id", "../zip"), ("gate_job_id", True), ("workflow_id", 0)):
            with self.subTest(field=field), self.assertRaises(CandidateQualificationError):
                self.qualify(platform_pins=replace(self.arguments["platform_pins"], **{field: value}))
        self.assertEqual(self.requested, [])

    def test_missing_conflicting_or_duplicate_gate_receipt_blocks_download(self):
        log_route = PREFIX + "jobs/56/logs"
        receipt = self.responses[log_route]
        wrong_size = 1 + len(self.responses[PREFIX + "artifacts/58/zip"])
        for raw in (
            b"no artifact",
            b"Registry lookup: Artifact ID is 58.0",
            receipt.replace(b"ID is 58", b"ID is 580"),
            receipt.replace(b"eligibility-2001-1", b"eligibility-2001-2"),
            (UPLOAD.format("platform-release-eligibility-2001-1", wrong_size, 58) + "\n").encode(),
            receipt + receipt.replace(b"ID is 58", b"ID is 59"),
        ):
            with self.subTest(raw=raw):
                self.requested.clear()
                self.responses[log_route] = raw
                with self.assertRaises(CandidateQualificationError):
                    self.qualify()
                self.assertNotIn(PREFIX + "artifacts/58/zip", self.requested)

    def test_oversized_or_duplicate_json_does_not_reach_other_requests(self):
        for raw in (b"x" * (2 * 1024 * 1024 + 1), b'{"id":2001,"id":2001}'):
            with self.subTest(length=len(raw)):
                self.requested.clear()
                self.responses[PREFIX + "runs/2001"] = raw
                with self.assertRaises(CandidateQualificationError):
                    self.qualify()
                self.assertEqual(self.requested, [PREFIX + "runs/2001"])

    def test_checks_zip_bytes_after_authenticated_gate_receipt(self):
        self.responses[PREFIX + "artifacts/58/zip"] = b"wrong bytes"
        with self.assertRaises(CandidateQualificationError):
            self.qualify()
        self.assertEqual(self.requested[-1], PREFIX + "artifacts/58/zip")

    def test_rejects_oversized_log_and_zip_at_their_separate_limits(self):
        for route, limit in (("jobs/56/logs", 2 * 1024 * 1024), ("artifacts/58/zip", 64 * 1024)):
            with self.subTest(route=route):
                path = PREFIX + route
                original = self.responses[path]
                self.responses[path] = b"x" * (limit + 1)
                self.requested.clear()
                try:
                    with self.assertRaisesRegex(CandidateQualificationError, "bounded"):
                        self.qualify()
                    self.assertEqual(self.requested[-1], path)
                finally:
                    self.responses[path] = original
