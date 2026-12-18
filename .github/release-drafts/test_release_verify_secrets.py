"""Offline contract for the verify-release-secrets probe and draft rehearsal.

These tests use the synthetic GitHub transport, control checkout and fake
minisign program from ``test_release_publish``. No test opens a network
connection, reads a real credential or creates anything on GitHub.
"""

import base64
from contextlib import redirect_stderr, redirect_stdout
import inspect
import io
import json
import shutil
import stat
import unittest
from unittest.mock import patch

import release_publish
import release_stage
import linux_tarball_workflow as intake
from test_release_publish import (
    ACTOR_ID, CLIENT_TOKEN, DIST_REPO, REAL_KEY, REPOSITORY, REPOSITORY_ID,
    RUN_ID, SECRET_KEY, SECRET_PASSWORD, WRITE_TOKEN, ReleasePublishFixture,
    json_bytes, sha,
)


VERIFY_REF = (
    "intgral-ai/intcad-client/.github/workflows/"
    "verify-release-secrets.yml@refs/heads/main")
TAG = "rehearsal-" + str(RUN_ID)
TRUSTED = "Intcad rehearsal-" + str(RUN_ID)
PROBE_COMMENT = "Intcad probe-" + str(RUN_ID)
PROBE_NAME = "intcad-release-probe"
REHEARSAL_NAME = "intcad-release-draft-rehearsal"
STATE_NAME = "rehearsal-draft.json"
ASSET_NAMES = ["SHA256SUMS.txt", "SHA256SUMS.txt.minisig", "rehearsal.txt"]


class VerifySecretsFixture(ReleasePublishFixture):
    def verify_env(self):
        return {
            "GITHUB_RUN_ID": str(RUN_ID),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": self.workflow_sha,
            "GITHUB_WORKFLOW_REF": VERIFY_REF,
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "GITHUB_REPOSITORY": REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(REPOSITORY_ID),
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_ACTOR_ID": ACTOR_ID,
            "RUNNER_TEMP": str(self.runner_temp),
            "INTCAD_RELEASE_PUBLISH_CONTROL": str(self.control),
        }

    def probe_env(self):
        env = self.verify_env()
        env["MINISIGN_SECRET_KEY"] = SECRET_KEY
        env["MINISIGN_PASSWORD"] = SECRET_PASSWORD
        return env

    def rehearsal_env(self):
        env = self.probe_env()
        env["INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN"] = CLIENT_TOKEN
        env["INTCAD_RELEASE_PUBLISH_WRITE_TOKEN"] = WRITE_TOKEN
        env["INTCAD_RELEASE_DRAFT_REHEARSAL"] = "true"
        return env

    def cleanup_env(self):
        env = self.verify_env()
        env["INTCAD_RELEASE_PUBLISH_WRITE_TOKEN"] = WRITE_TOKEN
        env["INTCAD_RELEASE_DRAFT_REHEARSAL"] = "true"
        return env

    def probe_root(self):
        return self.runner_temp / PROBE_NAME

    def rehearsal_root(self):
        return self.runner_temp / REHEARSAL_NAME

    def run_probe(self):
        return release_publish.probe_from_environment(
            self.probe_env(), minisign_path=self.minisign,
            sleep=self.sleeps.append)

    def run_rehearsal(self):
        return release_publish.draft_rehearsal_from_environment(
            self.rehearsal_env(), transport=self.fake,
            minisign_path=self.minisign, sleep=self.sleeps.append)

    def run_cleanup(self):
        return release_publish.draft_rehearsal_cleanup_from_environment(
            self.cleanup_env(), transport=self.fake, sleep=self.sleeps.append)

    def minisign_entries(self):
        return json.loads(self.minisign_log.read_text(encoding="utf-8"))

    def _make_state(self, *, draft_id=7101, tag=TAG, run_id=RUN_ID,
                    workflow_sha=None):
        root = self.rehearsal_root()
        root.mkdir(mode=0o700, exist_ok=True)
        root.chmod(0o700)
        document = {
            "schemaVersion": 1,
            "kind": "intcad-client-release-draft-rehearsal",
            "id": draft_id,
            "tag": tag,
            "run": {
                "id": run_id, "attempt": 1,
                "workflowSha": workflow_sha or self.workflow_sha,
            },
        }
        intake._write_private(
            root / STATE_NAME, json_bytes(document) + b"\n")
        return root


class ProbeTests(VerifySecretsFixture):
    def test_probe_signs_with_locked_minisign_and_verifies_control_key(self):
        env = self.probe_env()
        result = release_publish.probe_from_environment(
            env, minisign_path=self.minisign, sleep=self.sleeps.append)
        self.assertEqual(result["trustedComment"], PROBE_COMMENT)
        self.assertEqual(
            result["keyId"], base64.b64decode(REAL_KEY)[2:10].hex())
        entries = self.minisign_entries()
        sign_calls = [entry for entry in entries if "-S" in entry["args"]]
        verify_calls = [entry for entry in entries if "-V" in entry["args"]]
        self.assertEqual(len(sign_calls), 1)
        self.assertEqual(len(verify_calls), 1)
        sign_args = sign_calls[0]["args"]
        self.assertIn("-t", sign_args)
        self.assertEqual(sign_args[sign_args.index("-t") + 1], PROBE_COMMENT)
        verify_args = verify_calls[0]["args"]
        self.assertEqual(verify_args[verify_args.index("-P") + 1], REAL_KEY)
        for entry in entries:
            self.assertNotIn("MINISIGN_SECRET_KEY", entry["env"])
            self.assertNotIn("MINISIGN_PASSWORD", entry["env"])
            self.assertFalse(any("TOKEN" in key for key in entry["env"]))
        self.assertNotIn("MINISIGN_SECRET_KEY", env)
        self.assertNotIn("MINISIGN_PASSWORD", env)
        self.assertEqual(self.fake.requests, [])
        self.assertFalse(any(
            path.name in ("minisign.key", "secret.key")
            for path in self.probe_root().rglob("*")))
        probe = self.probe_root() / "probe.txt"
        self.assertEqual(probe.read_bytes(), (
            "intcad release secret probe " + str(RUN_ID) + "\n").encode())
        self.assertEqual(stat.S_IMODE(probe.lstat().st_mode) & 0o077, 0)

    def test_probe_refuses_bad_signatures_and_missing_key(self):
        for mode in ("bad_comment", "bad_keyid", "bad_length", "verify_fail",
                     "sign_fail"):
            with self.subTest(mode=mode):
                shutil.rmtree(self.probe_root(), ignore_errors=True)
                self.minisign_mode.write_text(mode + "\n", encoding="utf-8")
                with self.assertRaises(release_publish.Refused):
                    self.run_probe()
                shutil.rmtree(self.probe_root(), ignore_errors=True)
        self.minisign_mode.write_text("ok\n", encoding="utf-8")
        env = self.probe_env()
        del env["MINISIGN_SECRET_KEY"]
        with self.assertRaises(release_publish.Refused):
            release_publish.probe_from_environment(
                env, minisign_path=self.minisign, sleep=self.sleeps.append)

    def test_probe_refuses_unprotected_or_wrong_context(self):
        cases = {
            "event": {"GITHUB_EVENT_NAME": "push"},
            "caller": {"GITHUB_WORKFLOW_REF": (
                "intgral-ai/intcad-client/.github/workflows/"
                "desktop-release.yml@refs/heads/main")},
            "repository": {"GITHUB_REPOSITORY": "fork/intcad-client"},
            "repository id": {"GITHUB_REPOSITORY_ID": "42"},
            "ref": {"GITHUB_REF": "refs/heads/other"},
            "protected": {"GITHUB_REF_PROTECTED": "false"},
            "actor": {"GITHUB_ACTOR_ID": "99"},
            "attempt": {"GITHUB_RUN_ATTEMPT": "2"},
            "workflow sha": {"GITHUB_WORKFLOW_SHA": "not-a-commit"},
            "run id": {"GITHUB_RUN_ID": "01"},
            "run id zero": {"GITHUB_RUN_ID": "0"},
            "password": {"MINISIGN_PASSWORD": "bad\npassword"},
        }
        for label, changes in cases.items():
            with self.subTest(case=label):
                shutil.rmtree(self.probe_root(), ignore_errors=True)
                env = self.probe_env()
                env.update(changes)
                with self.assertRaises(release_publish.Refused):
                    release_publish.probe_from_environment(
                        env, minisign_path=self.minisign,
                        sleep=self.sleeps.append)

    def test_probe_refuses_control_constant_that_differs_from_signature(self):
        other_key = base64.b64encode(
            b"Ed" + b"x" * 8 + b"y" * 32).decode("ascii")
        verify = self.control / release_publish.VERIFY_RELATIVE
        verify.write_text(
            verify.read_text(encoding="ascii").replace(REAL_KEY, other_key),
            encoding="ascii")
        from test_release_publish import commit_all
        new_sha, _tree = commit_all(self.control, "different control key")
        env = self.probe_env()
        env["GITHUB_WORKFLOW_SHA"] = new_sha
        with self.assertRaises(release_publish.Refused):
            release_publish.probe_from_environment(
                env, minisign_path=self.minisign, sleep=self.sleeps.append)


class DraftRehearsalTests(VerifySecretsFixture):
    def test_rehearsal_path_source_has_no_publish_call_or_patch(self):
        names = (
            "draft_rehearsal_from_environment",
            "draft_rehearsal_cleanup_from_environment",
            "_run_draft_rehearsal_preflight",
            "_delete_rehearsal_draft",
            "_validate_rehearsal_release",
            "_write_rehearsal_state",
            "_load_rehearsal_draft_state",
            "probe_from_environment",
        )
        for name in names:
            with self.subTest(function=name):
                source = inspect.getsource(getattr(release_publish, name))
                for forbidden in (
                        "publish_from_environment(",
                        "prepare_from_environment(",
                        "sign_from_environment(",
                        '"PATCH"', "'PATCH'", '"draft": False',
                        "'draft': False"):
                    self.assertNotIn(forbidden, source)
        source = inspect.getsource(
            release_publish.draft_rehearsal_from_environment)
        self.assertNotIn("preflight_from_environment(", source)

    def test_creates_reads_back_verifies_and_deletes_draft_and_tag(self):
        self.fake.draft_creates_tag = True
        env = self.rehearsal_env()
        result = release_publish.draft_rehearsal_from_environment(
            env, transport=self.fake, minisign_path=self.minisign,
            sleep=self.sleeps.append)
        draft_id = result["draftId"]
        self.assertEqual(result["tag"], TAG)
        self.assertEqual(result["trustedComment"], TRUSTED)
        self.assertEqual(
            result["keyId"], base64.b64decode(REAL_KEY)[2:10].hex())
        self.assertEqual(
            [row["name"] for row in result["assets"]], ASSET_NAMES)
        for row in result["assets"]:
            self.assertEqual(type(row["id"]), int)
            self.assertGreater(row["size"], 0)
            self.assertTrue(row["sha256"].startswith("sha256:"))
        preflight = result["preflight"]
        self.assertEqual(preflight["latest_release_tag"], "v0.1.3")
        self.assertEqual(preflight["immutable_releases"], "unknown")
        self.assertEqual(preflight["release_listing_page_size"], 100)
        self.assertEqual(
            preflight["release_listing_response_limit"], 4 * 1024 * 1024)
        self.assertGreater(preflight["release_listing_response_bytes"], 0)
        self.assertTrue(preflight["release_listing_pages"])
        self.assertEqual(result["deleted"]["draftId"], draft_id)
        self.assertEqual(result["deleted"]["tag"], TAG)
        self.assertIs(result["deleted"]["confirmed"], True)

        # The draft and its tag are gone; the existing published release stays.
        self.assertEqual(self.fake.deleted, [draft_id])
        self.assertIn(TAG, self.fake.deleted_tags)
        self.assertNotIn(TAG, self.fake.tags)
        self.assertIn("v0.1.3", self.fake.tags)
        self.assertEqual(
            [release["id"] for release in self.fake.releases], [6001])
        self.assertEqual(len(self.fake.assets), 3)

        # No publish call, no draft:false, ever.
        self.assertFalse(any(
            request["method"] == "PATCH" for request in self.fake.requests))
        for request in self.fake.requests:
            if "json" in request and isinstance(request["json"], dict):
                if "draft" in request["json"]:
                    self.assertIs(request["json"]["draft"], True)
        create = next(
            request for request in self.fake.requests
            if request["method"] == "POST"
            and request["route"] == "repos/" + DIST_REPO + "/releases")
        document = create["json"]
        self.assertEqual(document["tag_name"], TAG)
        self.assertEqual(document["name"], TAG)
        self.assertEqual(document["target_commitish"], "main")
        self.assertIs(document["draft"], True)
        self.assertIs(document["prerelease"], False)
        self.assertIn(
            "<!-- intcad-release-publish run=" + str(RUN_ID)
            + " workflow=" + self.workflow_sha + " -->", document["body"])

        # Preflight distribution reads including the drafts-included listing
        # use the App write token (mirroring publish), the Client branch policy
        # uses github.token, and writes/uploads use the App write token.
        create_index = self.fake.requests.index(create)
        dist_reads = [
            request for request in self.fake.requests[:create_index]
            if request["method"] == "GET"
            and request["route"].startswith("repos/" + DIST_REPO)
        ]
        self.assertTrue(dist_reads)
        self.assertTrue(all(
            request["headers"].get("Authorization") == "Bearer " + WRITE_TOKEN
            for request in dist_reads))
        listing_reads = [
            request for request in dist_reads
            if request["route"].startswith(
                "repos/" + DIST_REPO + "/releases?per_page=100&page=")
        ]
        self.assertTrue(listing_reads)
        self.assertTrue(all(
            request["headers"].get("Authorization") == "Bearer " + WRITE_TOKEN
            for request in listing_reads))
        self.assertIn(
            "repos/" + DIST_REPO + "/releases/latest",
            [request["route"] for request in dist_reads])
        self.assertIn(
            "repos/" + DIST_REPO + "/git/ref/tags/" + TAG,
            [request["route"] for request in dist_reads])
        branch_reads = [
            request for request in self.fake.requests
            if request["route"].startswith(
                "repos/" + REPOSITORY + "/environments/")
        ]
        self.assertTrue(branch_reads)
        self.assertTrue(all(
            request["headers"].get("Authorization") == "Bearer " + CLIENT_TOKEN
            for request in branch_reads))
        uploads = [
            request for request in self.fake.requests
            if request["method"] == "POST" and request["host"] == "uploads.github.com"]
        self.assertEqual(len(uploads), 3)
        self.assertTrue(all(
            request["headers"].get("Authorization") == "Bearer " + WRITE_TOKEN
            for request in uploads))
        self.assertEqual(
            sorted(request["route"].split("name=", 1)[1]
                   for request in uploads), ASSET_NAMES)
        deletes = [
            request for request in self.fake.requests
            if request["method"] == "DELETE"]
        self.assertEqual(
            [request["route"] for request in deletes], [
                "repos/" + DIST_REPO + "/releases/" + str(draft_id),
                "repos/" + DIST_REPO + "/git/refs/tags/" + TAG,
            ])
        self.assertTrue(all(
            request["headers"].get("Authorization") == "Bearer " + WRITE_TOKEN
            for request in deletes))

        # Uploaded bytes: a probe file, a one-entry checksum list and signature.
        by_name = {
            asset["name"]: asset for asset in self.fake.assets.values()}
        self.assertEqual(sorted(by_name), ASSET_NAMES)
        probe_bytes = by_name["rehearsal.txt"]["bytes"]
        self.assertIn(str(RUN_ID).encode(), probe_bytes)
        sums = "sha256:" + by_name["rehearsal.txt"]["digest"].removeprefix(
            "sha256:")
        self.assertEqual(by_name["SHA256SUMS.txt"]["bytes"],
                         (sums.removeprefix("sha256:") + "  rehearsal.txt\n")
                         .encode("ascii"))
        self.assertTrue(by_name["SHA256SUMS.txt.minisig"]["bytes"].startswith(
            b"untrusted comment: "))

        # The trusted comment is the rehearsal comment, never a v<version>.
        entries = self.minisign_entries()
        sign_calls = [entry for entry in entries if "-S" in entry["args"]]
        self.assertEqual(len(sign_calls), 1)
        args = sign_calls[0]["args"]
        self.assertEqual(args[args.index("-t") + 1], TRUSTED)
        self.assertTrue(any("-V" in entry["args"] for entry in entries))
        for entry in entries:
            self.assertFalse(any(
                arg.startswith("Intcad v") for arg in entry["args"]))
            self.assertNotIn("MINISIGN_SECRET_KEY", entry["env"])
            self.assertNotIn("MINISIGN_PASSWORD", entry["env"])
            self.assertFalse(any("TOKEN" in key for key in entry["env"]))
        self.assertNotIn("MINISIGN_SECRET_KEY", env)
        self.assertNotIn("MINISIGN_PASSWORD", env)
        self.assertNotIn("INTCAD_RELEASE_PUBLISH_WRITE_TOKEN", env)
        self.assertNotIn("INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN", env)
        self.assertTrue((self.rehearsal_root() / STATE_NAME).is_file())
        self.assertFalse(any(
            path.name in ("minisign.key", "secret.key")
            for path in self.rehearsal_root().rglob("*")))

    def test_without_server_created_tag_confirms_absent_tag_without_delete(self):
        result = self.run_rehearsal()
        draft_id = result["draftId"]
        self.assertEqual(self.fake.deleted, [draft_id])
        self.assertEqual(self.fake.deleted_tags, [])
        self.assertFalse(any(
            request["method"] == "DELETE"
            and "/git/refs/tags/" in request["route"]
            for request in self.fake.requests))
        tag_gets = [
            request for request in self.fake.requests
            if request["method"] == "GET"
            and request["route"] == (
                "repos/" + DIST_REPO + "/git/ref/tags/" + TAG)]
        self.assertEqual(len(tag_gets), 2)
        self.assertEqual(tag_gets[0]["headers"].get("Authorization"),
                         "Bearer " + WRITE_TOKEN)
        self.assertEqual(tag_gets[1]["headers"].get("Authorization"),
                         "Bearer " + WRITE_TOKEN)
        self.assertNotIn(TAG, self.fake.tags)
        self.assertEqual(result["deleted"]["tag"], TAG)
        self.assertIs(result["deleted"]["confirmed"], True)

    def test_preflight_refuses_stale_draft_before_any_creation(self):
        stale = {
            "id": 7101, "tag_name": "rehearsal-999", "target_commitish": "main",
            "name": "rehearsal-999", "body": "stale",
            "draft": True, "prerelease": False,
        }
        self.fake.releases.append(stale)
        self.fake.assets_by_release[7101] = []
        with self.assertRaises(release_publish.StaleDraftRefused) as caught:
            self.run_rehearsal()
        message = str(caught.exception)
        self.assertIn("7101", message)
        self.assertIn("rehearsal-999", message)
        self.assertIn("Draft rehearsal refused", message)
        self.assertNotIn("Release publication refused", message)
        self.assertFalse(any(
            request["method"] in ("POST", "DELETE")
            for request in self.fake.requests))
        self.assertIn(stale, self.fake.releases)

    def test_preflight_refuses_bad_distribution_and_branch_policy(self):
        original_repo = dict(self.fake.repo)
        for label, changes in {
            "private": {"private": True},
            "visibility": {"visibility": "internal"},
            "default branch": {"default_branch": "develop"},
            "other repository": {"full_name": "intgral-ai/other"},
        }.items():
            with self.subTest(case=label):
                self.fake.repo = dict(original_repo)
                self.fake.repo.update(changes)
                self.fake.requests.clear()
                with self.assertRaises(release_publish.Refused):
                    self.run_rehearsal()
                self.assertFalse(any(
                    request["method"] in ("POST", "DELETE")
                    for request in self.fake.requests))
        self.fake.repo = original_repo
        policies = self.fake.branch_policies
        environment = self.fake.environment
        for label, (changed_env, changed_policies) in {
            "protected branches": (
                {"name": "release-signing",
                 "deployment_branch_policy": {
                     "protected_branches": True,
                     "custom_branch_policies": False}},
                policies),
            "extra branch": (
                environment,
                [{"id": 11, "name": "main", "type": "branch"},
                 {"id": 12, "name": "release", "type": "branch"}]),
        }.items():
            with self.subTest(case=label):
                self.fake.environment = changed_env
                self.fake.branch_policies = changed_policies
                self.fake.requests.clear()
                with self.assertRaises(release_publish.Refused):
                    self.run_rehearsal()
                self.assertFalse(any(
                    request["method"] in ("POST", "DELETE")
                    for request in self.fake.requests))

    def test_preflight_refuses_existing_rehearsal_tag_and_missing_latest(self):
        self.fake.tags[TAG] = {"type": "commit", "sha": "d" * 40}
        with self.assertRaises(release_publish.Refused):
            self.run_rehearsal()
        self.assertFalse(any(
            request["method"] in ("POST", "DELETE")
            for request in self.fake.requests))
        del self.fake.tags[TAG]
        self.fake.requests.clear()
        self.fake.releases = []
        self.fake.tags = {}
        self.fake.latest_release_id = None
        with self.assertRaises(release_publish.Refused):
            self.run_rehearsal()
        self.assertFalse(any(
            request["method"] in ("POST", "DELETE")
            for request in self.fake.requests))

    def test_uncertain_draft_creation_reconciles_unique_owned_draft(self):
        route = "repos/" + DIST_REPO + "/releases"
        self.fake.script("POST", route, "after_create_timeout")
        # The POST creates the draft and loses the response; the request is not
        # retried because create_draft_once is single-shot, and reconcile adopts it.
        result = self.run_rehearsal()
        self.assertEqual(result["draftId"], 7001)
        self.assertEqual(self.fake.deleted, [7001])

    def test_uncertain_draft_creation_without_unique_draft_refuses(self):
        route = "repos/" + DIST_REPO + "/releases"
        self.fake.script("POST", route, "timeout")
        with self.assertRaises(release_publish.DraftCreateRefused):
            self.run_rehearsal()
        self.assertFalse(any(
            request["method"] in ("DELETE", "PATCH")
            for request in self.fake.requests))

    def test_upload_readback_failure_still_deletes_draft_and_tag(self):
        self.fake.draft_creates_tag = True
        self.fake.corrupt_asset_bytes["SHA256SUMS.txt"] = b"corrupt"
        with self.assertRaises(release_publish.Refused):
            self.run_rehearsal()
        created = next(
            request for request in self.fake.requests
            if request["method"] == "POST"
            and request["route"] == "repos/" + DIST_REPO + "/releases")
        self.assertTrue(created)
        self.assertEqual(len(self.fake.deleted), 1)
        self.assertNotIn(TAG, self.fake.tags)
        self.assertEqual(self.fake.deleted_tags, [TAG])
        self.assertFalse(any(
            request["method"] == "PATCH" for request in self.fake.requests))

    def test_local_sign_or_verify_failure_creates_no_draft(self):
        for mode in ("bad_comment", "bad_keyid", "bad_length", "verify_fail",
                     "sign_fail"):
            with self.subTest(mode=mode):
                shutil.rmtree(self.rehearsal_root(), ignore_errors=True)
                self.minisign_mode.write_text(mode + "\n", encoding="utf-8")
                self.fake.requests.clear()
                with self.assertRaises(release_publish.Refused):
                    self.run_rehearsal()
                self.assertFalse(any(
                    request["method"] in ("POST", "DELETE", "PATCH")
                    for request in self.fake.requests))
                self.assertEqual(
                    [release["id"] for release in self.fake.releases], [6001])
        self.minisign_mode.write_text("ok\n", encoding="utf-8")

    def test_rehearsal_requires_explicit_input_and_verified_context(self):
        for value in (None, "", "false", "False", "True", "1", "yes"):
            with self.subTest(input=value):
                env = self.rehearsal_env()
                if value is None:
                    del env["INTCAD_RELEASE_DRAFT_REHEARSAL"]
                else:
                    env["INTCAD_RELEASE_DRAFT_REHEARSAL"] = value
                with self.assertRaises(release_publish.Refused):
                    release_publish.draft_rehearsal_from_environment(
                        env, transport=self.fake, minisign_path=self.minisign,
                        sleep=self.sleeps.append)
        self.assertEqual(self.fake.requests, [])
        cases = {
            "caller": {"GITHUB_WORKFLOW_REF": (
                "intgral-ai/intcad-client/.github/workflows/"
                "desktop-rehearsal.yml@refs/heads/main")},
            "event": {"GITHUB_EVENT_NAME": "workflow_call"},
            "repository": {"GITHUB_REPOSITORY": "fork/intcad-client"},
            "repository id": {"GITHUB_REPOSITORY_ID": "42"},
            "ref": {"GITHUB_REF": "refs/heads/other"},
            "protected": {"GITHUB_REF_PROTECTED": "false"},
            "actor": {"GITHUB_ACTOR_ID": "99"},
            "attempt": {"GITHUB_RUN_ATTEMPT": "2"},
            "workflow sha": {"GITHUB_WORKFLOW_SHA": "x" * 40},
            "run id": {"GITHUB_RUN_ID": "0"},
            "client token": {"INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN": ""},
            "write token": {"INTCAD_RELEASE_PUBLISH_WRITE_TOKEN": ""},
            "secret key": {"MINISIGN_SECRET_KEY": ""},
            "password": {"MINISIGN_PASSWORD": "bad\npassword"},
        }
        for label, changes in cases.items():
            with self.subTest(case=label):
                env = self.rehearsal_env()
                env.update(changes)
                with self.assertRaises(release_publish.Refused):
                    release_publish.draft_rehearsal_from_environment(
                        env, transport=self.fake, minisign_path=self.minisign,
                        sleep=self.sleeps.append)
        self.assertEqual(self.fake.requests, [])
        self.assertFalse(self.rehearsal_root().exists())

    def test_rehearsal_comment_and_tag_routes_are_exact(self):
        key_id = base64.b64decode(REAL_KEY)[2:10]
        body = b"ED" + key_id + b"S" * 64
        signature = (
            "untrusted comment: signature from minisign secret key\n"
            + base64.b64encode(body).decode("ascii") + "\n"
            + "trusted comment: Intcad rehearsal-123\n"
            + base64.b64encode(b"G" * 64).decode("ascii") + "\n"
        ).encode("ascii")
        parsed = release_publish.validate_signature(
            signature, public_key=REAL_KEY,
            trusted_comment="Intcad rehearsal-123")
        self.assertEqual(parsed["trustedComment"], "Intcad rehearsal-123")
        for wrong in (
                "Intcad v0.1.4", "Intcad rehearsal-124", "Intcad rehearsal-123 ",
                "Intcad rehearsal-123\n", ""):
            with self.subTest(comment=wrong):
                with self.assertRaises(release_publish.Refused):
                    release_publish.validate_signature(
                        signature, public_key=REAL_KEY, trusted_comment=wrong)
        with self.assertRaises(release_publish.Refused):
            release_publish.validate_signature(
                signature, public_key=REAL_KEY, trusted_comment="Intcad rehearsal-123",
                version="0.1.4")
        for method, host, route in (
                ("GET", "api", "repos/" + DIST_REPO + "/git/ref/tags/" + TAG),
                ("DELETE", "api",
                 "repos/" + DIST_REPO + "/git/refs/tags/" + TAG)):
            release_publish._route_allowed(method, host, route)
        for method, host, route in (
                ("DELETE", "api", "repos/" + DIST_REPO + "/git/refs/tags/v0.1.4"),
                ("DELETE", "api",
                 "repos/" + DIST_REPO + "/git/refs/tags/rehearsal-0"),
                ("DELETE", "api",
                 "repos/" + DIST_REPO + "/git/refs/tags/rehearsal-abc"),
                ("GET", "api", "repos/" + DIST_REPO + "/git/ref/tags/rehearsal-0"),
                ("POST", "api", "repos/" + DIST_REPO + "/git/refs/tags/" + TAG)):
            with self.subTest(route=route):
                with self.assertRaises(release_publish.Refused):
                    release_publish._route_allowed(method, host, route)


class DraftCleanupTests(VerifySecretsFixture):
    def _add_draft(self, release_id=7101, tag=TAG, draft=True):
        release = {
            "id": release_id, "tag_name": tag, "target_commitish": "main",
            "name": tag, "body": "rehearsal",
            "draft": draft, "prerelease": False,
        }
        self.fake.releases.append(release)
        self.fake.assets_by_release[release_id] = []
        return release

    def test_cleanup_deletes_only_own_draft_and_tag_while_still_draft(self):
        own = self._add_draft(7101, TAG)
        other = self._add_draft(7102, "rehearsal-999")
        self.fake.tags[TAG] = {"type": "commit", "sha": "d" * 40}
        self.fake.tags["rehearsal-999"] = {"type": "commit", "sha": "e" * 40}
        self._make_state(draft_id=7101, tag=TAG)
        result = self.run_cleanup()
        self.assertTrue(result["deleted"])
        self.assertEqual(result["draft"], 7101)
        self.assertEqual(result["tag"], TAG)
        self.assertEqual(self.fake.deleted, [7101])
        self.assertEqual(self.fake.deleted_tags, [TAG])
        self.assertNotIn(own, self.fake.releases)
        self.assertIn(other, self.fake.releases)
        self.assertNotIn(TAG, self.fake.tags)
        self.assertIn("rehearsal-999", self.fake.tags)
        self.assertFalse(any(
            request["method"] == "PATCH" for request in self.fake.requests))
        for request in self.fake.requests:
            self.assertEqual(request["headers"].get("Authorization"),
                             "Bearer " + WRITE_TOKEN)

    def test_cleanup_noop_without_root_state_or_token(self):
        env = self.cleanup_env()
        del env["INTCAD_RELEASE_PUBLISH_WRITE_TOKEN"]
        result = release_publish.draft_rehearsal_cleanup_from_environment(
            env, transport=self.fake, sleep=self.sleeps.append)
        self.assertFalse(result["deleted"])
        self.assertEqual(self.fake.requests, [])
        self.rehearsal_root().mkdir(mode=0o700)
        self.rehearsal_root().chmod(0o700)
        result = self.run_cleanup()
        self.assertFalse(result["deleted"])
        self.assertEqual(self.fake.requests, [])
        env = self.cleanup_env()
        env["INTCAD_RELEASE_DRAFT_REHEARSAL"] = "false"
        with self.assertRaises(release_publish.Refused):
            release_publish.draft_rehearsal_cleanup_from_environment(
                env, transport=self.fake, sleep=self.sleeps.append)
        self.assertEqual(self.fake.requests, [])

    def test_cleanup_refuses_foreign_state_and_published_release(self):
        self._add_draft(7101, TAG)
        self._make_state(run_id=RUN_ID + 1)
        with self.assertRaises(release_publish.Refused):
            self.run_cleanup()
        self.assertEqual(self.fake.requests, [])
        shutil.rmtree(self.rehearsal_root())
        self._make_state(tag="rehearsal-999")
        with self.assertRaises(release_publish.Refused):
            self.run_cleanup()
        self.assertEqual(self.fake.requests, [])
        shutil.rmtree(self.rehearsal_root())
        self._make_state(draft_id=7101, tag=TAG,
                         workflow_sha="a" * 40)
        with self.assertRaises(release_publish.Refused):
            self.run_cleanup()
        self.assertEqual(self.fake.requests, [])
        shutil.rmtree(self.rehearsal_root())
        self.fake.releases.clear()
        self.fake.assets_by_release.clear()
        published = self._add_draft(7101, TAG, draft=False)
        self._make_state(draft_id=7101, tag=TAG)
        with self.assertRaises(release_publish.Refused):
            self.run_cleanup()
        self.assertIn(published, self.fake.releases)
        self.assertFalse(any(
            request["method"] == "DELETE"
            for request in self.fake.requests))

    def test_cleanup_refuses_missing_write_token_and_ineffective_delete(self):
        self._add_draft(7101, TAG)
        self._make_state(draft_id=7101, tag=TAG)
        env = self.cleanup_env()
        del env["INTCAD_RELEASE_PUBLISH_WRITE_TOKEN"]
        with self.assertRaises(release_publish.Refused):
            release_publish.draft_rehearsal_cleanup_from_environment(
                env, transport=self.fake, sleep=self.sleeps.append)
        route = "repos/" + DIST_REPO + "/releases/7101"
        self.fake.script("DELETE", route, 204)
        with self.assertRaises(release_publish.Refused):
            self.run_cleanup()
        self.assertEqual(self.fake.deleted, [])
        self.assertEqual(
            [release["id"] for release in self.fake.releases], [6001, 7101])


class VerifyCliTests(VerifySecretsFixture):
    def test_probe_phase_prints_fixed_pass_message(self):
        with patch.object(
                release_publish, "probe_from_environment",
                return_value={"trustedComment": PROBE_COMMENT}) as patched:
            stdout, stderr = io.StringIO(), io.StringIO()
            with redirect_stdout(stdout), redirect_stderr(stderr):
                code = release_publish.main(
                    ["probe"], environ=self.probe_env())
        self.assertEqual(code, 0)
        self.assertEqual(stderr.getvalue(), "")
        self.assertEqual(stdout.getvalue(), release_publish.PROBE_PASS + "\n")
        self.assertEqual(patched.call_count, 1)

    def test_draft_rehearsal_and_cleanup_phases_print_fixed_messages(self):
        with patch.object(
                release_publish, "draft_rehearsal_from_environment",
                return_value={"tag": TAG}) as patched:
            stdout, stderr = io.StringIO(), io.StringIO()
            with redirect_stdout(stdout), redirect_stderr(stderr):
                code = release_publish.main(
                    ["draft-rehearsal"], environ=self.rehearsal_env())
        self.assertEqual(code, 0)
        self.assertEqual(stderr.getvalue(), "")
        self.assertEqual(
            stdout.getvalue(),
            release_publish.DRAFT_REHEARSAL_PASS + "\n")
        self.assertEqual(patched.call_count, 1)
        with patch.object(
                release_publish, "draft_rehearsal_cleanup_from_environment",
                return_value={"deleted": True}) as patched:
            stdout, stderr = io.StringIO(), io.StringIO()
            with redirect_stdout(stdout), redirect_stderr(stderr):
                code = release_publish.main(
                    ["draft-cleanup"], environ=self.cleanup_env())
        self.assertEqual(code, 0)
        self.assertEqual(stderr.getvalue(), "")
        self.assertEqual(
            stdout.getvalue(),
            release_publish.DRAFT_REHEARSAL_CLEANUP_PASS + "\n")
        self.assertEqual(patched.call_count, 1)

    def test_verify_phases_refuse_with_fixed_categories_and_no_secret_echo(self):
        cases = (
            (["probe"], {"MINISIGN_SECRET_KEY": "super-secret-key"},
             "PROBE_REFUSED"),
            (["draft-rehearsal"],
             {"INTCAD_RELEASE_PUBLISH_WRITE_TOKEN": "super-secret-token"},
             "DRAFT_REHEARSAL_REFUSED"),
            (["draft-cleanup"], {"GITHUB_RUN_ID": "1"},
             "DRAFT_REHEARSAL_CLEANUP_REFUSED"),
        )
        for argv, env, name in cases:
            with self.subTest(argv=argv):
                stdout, stderr = io.StringIO(), io.StringIO()
                with redirect_stdout(stdout), redirect_stderr(stderr):
                    code = release_publish.main(argv, environ=env)
                self.assertEqual(code, 1)
                self.assertEqual(stdout.getvalue(), "")
                self.assertEqual(
                    stderr.getvalue(),
                    getattr(release_publish, name) + "\n")
                self.assertNotIn("super-secret", stderr.getvalue())

    def test_unexpected_errors_use_fixed_failure_categories(self):
        cases = (
            (["probe"], "probe_from_environment", "PROBE_FAILED"),
            (["draft-rehearsal"], "draft_rehearsal_from_environment",
             "DRAFT_REHEARSAL_FAILED"),
            (["draft-cleanup"], "draft_rehearsal_cleanup_from_environment",
             "DRAFT_REHEARSAL_CLEANUP_FAILED"),
        )
        for argv, function, name in cases:
            with self.subTest(argv=argv):
                with patch.object(
                        release_publish, function,
                        side_effect=RuntimeError("unexpected secret detail")):
                    stdout, stderr = io.StringIO(), io.StringIO()
                    with redirect_stdout(stdout), redirect_stderr(stderr):
                        code = release_publish.main(argv, environ={})
                self.assertEqual(code, 1)
                self.assertEqual(stdout.getvalue(), "")
                self.assertEqual(
                    stderr.getvalue(),
                    getattr(release_publish, name) + "\n")
                self.assertNotIn("secret detail", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
