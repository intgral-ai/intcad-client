"""Rehearsal bindings must be refused by every publication entry point."""

from pathlib import Path
import sys
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent / "scripts"
for path in (HERE, SCRIPTS):
    if str(path) not in sys.path:
        sys.path.insert(0, str(path))

import release_publish
import release_rehearsal
import verify_linux_fanout as fanout
import make_linux_tarball as producer


BASE_BINDING = {
    "repositoryId": 1472230509,
    "runId": 12345,
    "runAttempt": 1,
    "workflowSha": "a" * 40,
    "version": "0.1.4",
    "sourceRef": "refs/heads/main",
    "sourceRevision": "b" * 40,
    "sourceTree": "c" * 40,
    "lockSha256": "sha256:" + "d" * 64,
    "qualificationSha256": "sha256:" + "e" * 64,
    "contractSha256": "sha256:" + "f" * 64,
}


class PublicationRefusalTests(unittest.TestCase):
    def test_require_publication_binding_accepts_release_and_refuses_rehearsal(self):
        self.assertEqual(
            release_publish.require_publication_binding(BASE_BINDING),
            "release")
        for operation in ("publication", "repackaging", "signing"):
            with self.subTest(operation=operation), self.assertRaises(
                    release_publish.Refused):
                release_publish.require_publication_binding(
                    BASE_BINDING | {"purpose": "rehearsal"},
                    operation=operation)
        for bad in (
            BASE_BINDING | {"purpose": "release"},
            BASE_BINDING | {"purpose": "other"},
            BASE_BINDING | {"purpose": None},
            "binding",
        ):
            with self.subTest(bad=bad), self.assertRaises(release_publish.Refused):
                release_publish.require_publication_binding(bad)

    def test_load_trusted_release_refuses_a_rehearsal_binding_before_reading(self):
        rehearsal_binding = BASE_BINDING | {"purpose": "rehearsal"}
        with patch.object(
                release_publish.package_inputs, "_approved_release",
                return_value={"approved": object(), "binding": rehearsal_binding}):
            with self.assertRaises(release_publish.Refused) as raised:
                release_publish._load_trusted_release(
                    Path("/nonexistent-control"), "a" * 40, 12345)
        self.assertIn("rehearsal", str(raised.exception))

    def test_fanout_and_producer_accept_optional_rehearsal_purpose(self):
        release = dict(BASE_BINDING)
        rehearsal = dict(BASE_BINDING, purpose="rehearsal")
        fanout.check_binding(release, "release")
        fanout.check_binding(rehearsal, "rehearsal")
        producer._validate_binding(release)
        producer._validate_binding(rehearsal)
        for bad in (
            dict(BASE_BINDING, purpose="release"),
            dict(BASE_BINDING, purpose="other"),
            dict(BASE_BINDING, purpose=""),
            dict(BASE_BINDING, purpose=None),
        ):
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    fanout.check_binding(bad, "bad")
                with self.assertRaises(producer.Refused):
                    producer._validate_binding(bad)

    def test_all_release_publication_phases_refuse_the_rehearsal_caller_context(self):
        import json
        import os
        from pathlib import Path
        import tempfile
        with tempfile.TemporaryDirectory() as temporary:
            event = Path(temporary) / "event.json"
            event.write_text(json.dumps({"inputs": {"lane": "linux"}}),
                             encoding="utf-8")
            env = {
                "GITHUB_RUN_ID": "12345", "GITHUB_RUN_ATTEMPT": "1",
                "GITHUB_WORKFLOW_SHA": "a" * 40,
                "GITHUB_WORKFLOW_REF": release_rehearsal.REHEARSAL_CALLER_REF,
                "GITHUB_EVENT_NAME": "workflow_dispatch",
                "GITHUB_EVENT_PATH": str(event),
                "GITHUB_REPOSITORY": "intgral-ai/intcad-client",
                "GITHUB_REPOSITORY_ID": "1472230509",
                "GITHUB_REF": "refs/heads/main",
                "GITHUB_REF_PROTECTED": "true",
                "GITHUB_ACTOR_ID": "61653609",
                "MINISIGN_SECRET_KEY": "synthetic",
                "INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN": "synthetic",
                "INTCAD_RELEASE_PUBLISH_ARTIFACT_TOKEN": "synthetic",
                "INTCAD_RELEASE_PUBLISH_INSTALLATION_TOKEN": "synthetic",
                "INTCAD_RELEASE_PUBLISH_WRITE_TOKEN": "synthetic",
            }
            context = release_publish._trusted_context(env)
            self.assertEqual(context["purpose"], "rehearsal")
            with self.assertRaises(release_publish.Refused):
                release_publish._require_release_context(context, "signing")
            for phase in (
                release_publish.preflight_from_environment,
                release_publish.prepare_from_environment,
                release_publish.sign_from_environment,
                release_publish.publish_from_environment,
            ):
                with self.subTest(phase=phase.__name__), self.assertRaises(
                        release_publish.Refused):
                    phase(env)

    def test_release_listing_constants_and_truncation_refusal(self):
        import release_publish
        self.assertEqual(release_publish.RELEASES_PAGE_SIZE, 100)
        self.assertEqual(release_publish.RELEASES_RESPONSE_LIMIT,
                         4 * 1024 * 1024)
        measured = []
        class Api:
            def get_json_measured(self, method, route, *, allowed, limit):
                self.route = route
                self.limit = limit
                return 200, [{"id": 1, "tag_name": "v0.1.3", "draft": False,
                              "prerelease": False}], 123
        api = Api()
        rows = release_publish._list_releases(api, measured=measured)
        self.assertEqual(len(rows), 1)
        self.assertEqual(api.route,
                         "repos/intgral-ai/intcad-releases/releases?per_page=100&page=1")
        self.assertEqual(api.limit, 4 * 1024 * 1024)
        self.assertEqual(measured, [{"page": 1, "bytes": 123}])
        class Overflow:
            def get_json_measured(self, method, route, *, allowed, limit):
                raise release_publish.ResponseTooLarge(
                    "GitHub API response exceeds its byte limit")
        with self.assertRaises(release_publish.ReleaseListingOverCap) as raised:
            release_publish._list_releases(Overflow())
        self.assertEqual(str(raised.exception),
                         release_publish.RELEASE_LISTING_REFUSED)
        self.assertIn("refusing to truncate", str(raised.exception))
        class FullPages:
            def get_json_measured(self, method, route, *, allowed, limit):
                row = {"id": 1, "tag_name": "v0.1.3", "draft": False,
                       "prerelease": False}
                return 200, [row] * 100, 100
        # Full pages without a partial page hit the page cap and refuse rather
        # than silently truncating the listing.
        with self.assertRaises(release_publish.ReleaseListingOverCap) as raised:
            release_publish._list_releases(FullPages())
        self.assertRegex(
            str(raised.exception),
            "release listing .*(too large|refusing to truncate)")
        # Any other refusal keeps its own category.
        class Denied:
            def get_json_measured(self, method, route, *, allowed, limit):
                raise release_publish.Refused("GitHub API refused the request")
        with self.assertRaises(release_publish.Refused) as raised:
            release_publish._list_releases(Denied())
        self.assertNotIsInstance(raised.exception,
                                 release_publish.ReleaseListingOverCap)

    def test_an_oversized_response_is_a_typed_refusal_at_the_client(self):
        import release_publish

        class Transport:
            def __init__(self, body):
                self.body = body

            def request(self, method, url, headers, *, body=None,
                        body_file=None, sink=None, limit=None, timeout=None):
                return release_publish.TransportResponse(200, self.body)

        limit = release_publish.RELEASES_RESPONSE_LIMIT
        api = release_publish.ApiClient(Transport(b"[" + b" " * limit + b"]"), None)
        with self.assertRaises(release_publish.ResponseTooLarge):
            api.get_json_measured(
                "GET", "repos/intgral-ai/intcad-releases/releases"
                "?per_page=100&page=1", allowed=(200,), limit=limit)
        with self.assertRaises(release_publish.ReleaseListingOverCap):
            release_publish._list_releases(api)

    def test_cli_prints_the_fixed_listing_category_without_details(self):
        import contextlib
        import io
        import release_publish
        from unittest.mock import patch

        class Overflow:
            def get_json_measured(self, method, route, *, allowed, limit):
                raise release_publish.ResponseTooLarge(
                    "GitHub API response exceeds its byte limit")

        def listing(*args, **kwargs):
            release_publish._list_releases(Overflow())

        for phase, entry in (("preflight", "preflight_from_environment"),
                             ("publish", "publish_from_environment")):
            with self.subTest(phase=phase):
                stdout, stderr = io.StringIO(), io.StringIO()
                with patch.object(release_publish, entry, side_effect=listing), \
                        contextlib.redirect_stdout(stdout), \
                        contextlib.redirect_stderr(stderr):
                    code = release_publish.main(
                        [phase], environ={"GH_TOKEN": "synthetic-secret-token"})
                self.assertEqual(code, 1)
                self.assertEqual(stderr.getvalue(),
                                 release_publish.RELEASE_LISTING_REFUSED + "\n")
                self.assertEqual(stdout.getvalue(), "")
                for detail in ("synthetic-secret-token", "per_page", "https://",
                               "byte limit"):
                    self.assertNotIn(detail, stderr.getvalue())
        # Another refusal keeps the phase's generic message.
        stderr = io.StringIO()
        with patch.object(release_publish, "preflight_from_environment",
                          side_effect=release_publish.Refused("other")), \
                contextlib.redirect_stderr(stderr):
            self.assertEqual(release_publish.main(["preflight"], environ={}), 1)
        self.assertEqual(stderr.getvalue(),
                         release_publish.PREFLIGHT_REFUSED + "\n")


class LifetimeThresholdTests(unittest.TestCase):
    def test_release_uses_72h_and_rehearsal_uses_48h(self):
        from datetime import datetime, timedelta, timezone
        import package_inputs
        now = datetime(2026, 12, 15, 12, 0, tzinfo=timezone.utc)
        self.assertEqual(
            package_inputs.lifetime_for_purpose("release"), timedelta(hours=72))
        self.assertEqual(
            package_inputs.lifetime_for_purpose("rehearsal"), timedelta(hours=48))
        for purpose, remaining, accepted in (
            ("release", 72, True), ("release", 71, False),
            ("release", 60, False), ("release", 48, False),
            ("rehearsal", 60, True), ("rehearsal", 48, True),
            ("rehearsal", 47, False),
        ):
            with self.subTest(purpose=purpose, remaining=remaining):
                record = {"expires_at": (
                    now + timedelta(hours=remaining)).strftime(
                        "%Y-%m-%dT%H:%M:%SZ")}
                minimum = package_inputs.lifetime_for_purpose(purpose)
                if accepted:
                    package_inputs._remaining_lifetime(
                        record, "fixture", now, minimum)
                else:
                    with self.assertRaises(package_inputs.Refused):
                        package_inputs._remaining_lifetime(
                            record, "fixture", now, minimum)

    def test_sampled_time_derives_the_threshold_from_the_purpose(self):
        import package_inputs
        from datetime import datetime, timedelta, timezone
        now = datetime(2026, 12, 15, 12, 0, tzinfo=timezone.utc)
        sampled, release = package_inputs._sampled_time_for_purpose(
            now, "release")
        self.assertEqual((sampled, release), (now, timedelta(hours=72)))
        sampled, rehearsal = package_inputs._sampled_time_for_purpose(
            now, "rehearsal")
        self.assertEqual((sampled, rehearsal), (now, timedelta(hours=48)))
        with self.assertRaises(package_inputs.Refused):
            package_inputs._sampled_time_for_purpose(now, "other")


if __name__ == "__main__":
    unittest.main()
