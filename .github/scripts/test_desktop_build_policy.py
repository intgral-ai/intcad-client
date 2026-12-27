"""Exercise the actual gates with synthetic provider facts and evidence files."""
import copy
import hashlib
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import desktop_build_policy as policy


SOURCE = "4bcdb87ff99abca300ca6abd54fc6eed49f52243"
TREE = "8ad07de755c26a7319300559864ee46d1ee5fbd0"
REF = "refs/heads/release-candidate/0.1.4"
CONTROL = "a" * 40
ENGINE = "git+https://github.com/intgral-ai/intcad-platform?rev=a8afbe1e4edaeecb3e6331c102b0e58996a3737a#a8afbe1e4edaeecb3e6331c102b0e58996a3737a"


class DesktopBuildPolicyTests(unittest.TestCase):
    def setUp(self):
        self.env = {
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_REPOSITORY": "intgral-ai/intcad-client",
            "GITHUB_REPOSITORY_ID": "1472230509",
            "GITHUB_ACTOR_ID": "61653609",
            "GITHUB_RUN_ID": "12345",
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_SHA": CONTROL,
            "GITHUB_WORKFLOW_SHA": CONTROL,
            "GITHUB_WORKFLOW_REF": "intgral-ai/intcad-client/.github/workflows/desktop-build.yml@refs/heads/main",
        }
        self.event = {
            "inputs": None,
            "repository": {
                "id": 1472230509, "full_name": "intgral-ai/intcad-client",
                "private": False, "default_branch": "main",
            },
            "sender": {"id": 61653609},
        }
        self.ref = {"ref": REF, "object": {"type": "commit", "sha": SOURCE}}
        self.metadata = {
            "packages": [{"name": "solidcraft-engine", "id": "engine-id", "source": ENGINE}],
            "resolve": {"nodes": [{"id": "engine-id"}]},
        }

    def test_admits_only_the_protected_first_dispatch(self):
        run = policy.admit_run(self.env, self.event)
        self.assertEqual((run["run_id"], run["run_attempt"], run["workflow_sha"]), (12345, 1, CONTROL))
        for field, value in {
            "GITHUB_EVENT_NAME": "pull_request",
            "GITHUB_REF": "refs/tags/main",
            "GITHUB_REF_PROTECTED": "false",
            "GITHUB_REPOSITORY": "fork/intcad-client",
            "GITHUB_REPOSITORY_ID": "42",
            "GITHUB_ACTOR_ID": "99",
            "GITHUB_RUN_ID": "0",
            "GITHUB_RUN_ATTEMPT": "2",
            "GITHUB_SHA": "a" * 39,
            "GITHUB_WORKFLOW_SHA": "b" * 40,
            "GITHUB_WORKFLOW_REF": "intgral-ai/intcad-client/.github/workflows/other.yml@refs/heads/main",
        }.items():
            with self.subTest(field=field), self.assertRaises(policy.PolicyError):
                policy.admit_run(self.env | {field: value}, self.event)
        with self.assertRaises(policy.PolicyError):
            policy.admit_run({}, self.event)
        with self.assertRaises(policy.PolicyError):
            policy.admit_run(self.env | {"GITHUB_RUN_ID": []}, self.event)

    def test_admission_requires_the_public_repository(self):
        self.assertEqual(
            policy.admit_run(self.env, self.event)["run_id"], 12345)
        for value in (True, 1, "false", None):
            event = self.event | {
                "repository": self.event["repository"] | {"private": value}}
            with self.subTest(value=value), self.assertRaises(policy.PolicyError):
                policy.admit_run(self.env, event)

    def test_admits_workflow_call_with_the_same_protected_facts(self):
        called = self.env | {"GITHUB_EVENT_NAME": "workflow_call"}
        run = policy.admit_run(called, self.event)
        self.assertEqual((run["run_id"], run["run_attempt"], run["workflow_sha"]),
                         (12345, 1, CONTROL))
        for field, value in {
            "GITHUB_EVENT_NAME": "push",
            "GITHUB_REF": "refs/tags/main",
            "GITHUB_REF_PROTECTED": "false",
            "GITHUB_REPOSITORY": "fork/intcad-client",
            "GITHUB_REPOSITORY_ID": "42",
            "GITHUB_ACTOR_ID": "99",
            "GITHUB_RUN_ATTEMPT": "2",
        }.items():
            with self.subTest(field=field), self.assertRaises(policy.PolicyError):
                policy.admit_run(called | {field: value}, self.event)
        for event in (
            self.event | {"inputs": {"source": SOURCE}},
            self.event | {"repository": self.event["repository"] | {"private": True}},
            self.event | {"repository": self.event["repository"] | {"id": 42}},
            self.event | {"sender": {"id": 99}},
        ):
            with self.subTest(event=event), self.assertRaises(policy.PolicyError):
                policy.admit_run(called, event)

    def test_reusable_caller_must_pin_the_reviewed_control_file(self):
        caller = "intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main"
        called = self.env | {
            "GITHUB_WORKFLOW_REF": caller,
            "CONTROL_WORKFLOW_REF": policy.WORKFLOW_REF,
            "CONTROL_WORKFLOW_SHA": CONTROL,
        }
        for event_name in ("workflow_dispatch", "workflow_call"):
            with self.subTest(event_name=event_name):
                self.assertEqual(
                    policy.admit_run(called | {"GITHUB_EVENT_NAME": event_name}, self.event)["workflow_ref"],
                    policy.WORKFLOW_REF,
                )
        context = {"workflow_ref": policy.WORKFLOW_REF, "workflow_sha": CONTROL}
        self.assertEqual(
            policy.admit_run(called | {"CONTROL_JOB_CONTEXT": json.dumps(context)}, self.event)["workflow_ref"],
            policy.WORKFLOW_REF,
        )
        with self.assertRaises(policy.PolicyError):
            policy.admit_run(called | {"CONTROL_JOB_CONTEXT": "{"}, self.event)
        for field, value in {
            "CONTROL_WORKFLOW_REF": caller,
            "CONTROL_WORKFLOW_SHA": "b" * 40,
            "GITHUB_WORKFLOW_REF": "intgral-ai/intcad-client/.github/workflows/other.yml@refs/heads/main",
            "GITHUB_WORKFLOW_REF": "intgral-ai/intcad-client/.github/workflows/other.yml@refs/heads/dev",
        }.items():
            with self.subTest(field=field), self.assertRaises(policy.PolicyError):
                policy.admit_run(called | {field: value}, self.event)
        with self.assertRaises(policy.PolicyError):
            policy.admit_run(called | {"CONTROL_WORKFLOW_REF": None}, self.event)
        direct = self.env | {"CONTROL_JOB_CONTEXT": json.dumps(context)}
        self.assertEqual(policy.admit_run(direct, self.event)["workflow_ref"], policy.WORKFLOW_REF)

    def test_rejects_wrong_or_malformed_event_facts(self):
        for key, value in [
            ("inputs", {"source": SOURCE}), ("repository", []),
            ("sender", None), ("sender", {"id": "61653609"}),
            ("sender", {"id": 99}),
        ]:
            with self.subTest(key=key, value=value), self.assertRaises(policy.PolicyError):
                policy.admit_run(self.env, self.event | {key: value})
        for key, value in [
            ("id", 1472230509.0), ("id", 42), ("private", 1), ("private", True),
            ("default_branch", "dev"),
        ]:
            event = self.event | {"repository": self.event["repository"] | {key: value}}
            with self.subTest(key=key, value=value), self.assertRaises(policy.PolicyError):
                policy.admit_run(self.env, event)

    def test_advertised_ref_requires_exact_branch_and_commit(self):
        self.assertEqual(policy.admit_source_ref(self.ref), SOURCE)
        for payload in [
            [], {"ref": REF, "object": []}, self.ref | {"ref": "refs/tags/main"},
            {"ref": "refs/heads/int1501/source-candidate-9f8fae9",
             "object": {"type": "commit", "sha": "de4f00bde2822508f973250de0ae39d163e3e154"}},
            self.ref | {"object": {"type": "tag", "sha": SOURCE}},
            self.ref | {"object": {"type": "commit", "sha": CONTROL}},
            self.ref | {"object": {"type": "commit", "sha": SOURCE[:7]}},
        ]:
            with self.subTest(payload=payload), self.assertRaises(policy.PolicyError):
                policy.admit_source_ref(payload)

    def test_checkout_requires_exact_commit_tree_and_lock_digest(self):
        lock = "2fca839509a241ffed1f33d7236f1123e718d8ba3bd3c4257cebbc285f1a6dd3"
        policy.require_source(SOURCE, TREE, lock)
        for facts in [(CONTROL, TREE, lock), (SOURCE, CONTROL, lock), (SOURCE, TREE, "c" * 64)]:
            with self.subTest(facts=facts), self.assertRaises(policy.PolicyError):
                policy.require_source(*facts)

    def test_engine_must_be_sole_and_in_resolve_graph_at_exact_pin(self):
        self.assertEqual(policy.resolved_engine(self.metadata), ENGINE)
        for change in [
            {"packages": []},
            {"packages": self.metadata["packages"] * 2},
            {"resolve": None},
            {"resolve": {"nodes": [{"id": "unrelated"}]}},
        ]:
            with self.subTest(change=change), self.assertRaises(policy.PolicyError):
                policy.resolved_engine(self.metadata | change)
        for source in [None, ENGINE.rsplit("#", 1)[0], ENGINE + "0", ENGINE.replace("https:", "ssh:")]:
            metadata = copy.deepcopy(self.metadata)
            metadata["packages"][0]["source"] = source
            with self.subTest(source=source), self.assertRaises(policy.PolicyError):
                policy.resolved_engine(metadata)

    def test_qualification_bytes_and_artifact_identity_are_pinned(self):
        record = Path(policy.__file__).with_name("desktop_build_qualification.json").read_bytes()
        policy.require_qualification(record)
        with self.assertRaises(policy.PolicyError):
            policy.require_qualification(record + b"\n")
        artifact = {
            "id": 17525412566,
            "name": "qualification-record-1bc8108080920c4447f2ad7844d1778edd4fe784aeb47bc7f52f33fd168e6746",
            "expired": False,
            "workflow_run": {
                "id": 51003201439, "repository_id": 1472230006,
                "head_sha": "a8afbe1e4edaeecb3e6331c102b0e58996a3737a",
            },
        }
        policy.require_qualification_artifact(artifact)
        for key, value in [("id", 17191465458), ("expired", True), ("name", ""), ("workflow_run", None)]:
            with self.subTest(key=key), self.assertRaises(policy.PolicyError):
                policy.require_qualification_artifact(artifact | {key: value})

    def test_qualification_attempt_is_a_positive_pin_equal_to_the_record(self):
        record = b'{"runAttempt": 2}\n'
        digest = hashlib.sha256(record).hexdigest()
        with patch.multiple(policy, QUALIFICATION_ATTEMPT=2,
                            QUALIFICATION_SHA256=digest):
            policy.require_qualification(record)
        mismatch = b'{"runAttempt": 1}\n'
        with patch.multiple(policy, QUALIFICATION_ATTEMPT=2,
                            QUALIFICATION_SHA256=hashlib.sha256(mismatch).hexdigest()):
            with self.assertRaisesRegex(policy.PolicyError, "attempt"):
                policy.require_qualification(mismatch)
        for attempt in (0, -1, True, "2"):
            with self.subTest(attempt=attempt), patch.multiple(
                    policy, QUALIFICATION_ATTEMPT=attempt,
                    QUALIFICATION_SHA256=digest):
                with self.assertRaisesRegex(policy.PolicyError, "attempt"):
                    policy.require_qualification(record)

    def test_upload_requires_exact_names_and_nonempty_regular_files(self):
        with tempfile.TemporaryDirectory() as temp:
            out = Path(temp)
            for name in ("intcad", "intcad-cli", "inventory.json"):
                (out / name).write_bytes(b"synthetic")
            policy.require_artifact(out)
            for name in (".hidden", "not-an-input.log", "IntCAD"):
                extra = out / name
                extra.touch()
                with self.subTest(extra=name), self.assertRaises(policy.PolicyError):
                    policy.require_artifact(out)
                extra.unlink()
            core = out / "intcad-cli"
            core.unlink()
            with self.assertRaises(policy.PolicyError):
                policy.require_artifact(out)
            core.symlink_to("intcad")
            with self.assertRaises(policy.PolicyError):
                policy.require_artifact(out)
            core.unlink()
            core.touch()
            with self.assertRaises(policy.PolicyError):
                policy.require_artifact(out)

    def test_cli_measurements_require_closed_bodies_with_the_expected_volumes(self):
        data = {"body_count": 1, "bodies": [{"closed": True, "volume_mm3": 6000.0}]}
        self.assertEqual(policy.measured_volumes(data, [6000.0]), [6000.0])
        for broken in [
            data | {"body_count": True}, data | {"body_count": 2}, data | {"bodies": []},
            data | {"bodies": [{"closed": False, "volume_mm3": 6000.0}]},
            data | {"bodies": [{"closed": True, "volume_mm3": 24.0}]},
        ]:
            with self.subTest(broken=broken), self.assertRaises(policy.PolicyError):
                policy.measured_volumes(broken, [6000.0])


PRODUCTION = {
    "INTCAD_WORKOS_PUBLIC_CLIENT_ID": "client_01M8205FBR6WS6BV934T7V0SSD",
    "INTCAD_AUTHKIT_VERIFICATION_ORIGIN": "https://cuddly-globe-52.authkit.app",
    "INTCAD_PRODUCT_HTTPS_ORIGIN": "https://api-production-02512b4a.up.railway.app",
}
COMMITTER_TIME = 1797316305


def commit_object(*, committer=f"committer Release Owner <owner@example.test> {COMMITTER_TIME} +0800",
                  extra=b""):
    header = (b"tree " + TREE.encode() + b"\n"
              b"parent " + b"1" * 40 + b"\n"
              b"author Release Owner <owner@example.test> 1700000000 +0000\n")
    if committer is not None:
        header += committer.encode() + b"\n"
    return header + extra + b"\nRelease 0.1.4\n\ncommitter 1 +0000 in the message is not the header\n"


def object_id(raw):
    return hashlib.sha1(b"commit %d\0" % len(raw) + raw).hexdigest()


def git(repo, *args, env=None):
    return subprocess.run(
        ["git", "-C", str(repo), "-c", "core.fsmonitor=false", *args], check=True,
        capture_output=True, text=True, env=env,
    ).stdout.strip()


class AccountConfigTests(unittest.TestCase):
    def test_the_committed_file_holds_exactly_the_production_values(self):
        path = Path(policy.__file__).resolve().parents[1] / "release-drafts/production_account_config.json"
        self.assertEqual(policy.ACCOUNT_CONFIG_PATH, path)
        values, digest = policy.account_config()
        self.assertEqual(values, PRODUCTION)
        self.assertEqual(digest, "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest())
        self.assertEqual(policy.ACCOUNT_KEYS, tuple(PRODUCTION))

    def test_the_validator_refuses_every_missing_or_malformed_value(self):
        client, authkit, product = policy.ACCOUNT_KEYS
        cases = {
            "missing key": {client: PRODUCTION[client], authkit: PRODUCTION[authkit]},
            "extra key": PRODUCTION | {"INTCAD_EXTRA": "x"},
            "empty client": PRODUCTION | {client: ""},
            "client shape": PRODUCTION | {client: "client-01M8205FBR6WS6BV934T7V0SSD"},
            "client prefix only": PRODUCTION | {client: "client_"},
            "client with space": PRODUCTION | {client: "client_01 M82"},
            "non-string": PRODUCTION | {product: None},
            "http origin": PRODUCTION | {product: "http://api-production-02512b4a.up.railway.app"},
            "path": PRODUCTION | {product: "https://api-production-02512b4a.up.railway.app/v1"},
            "trailing slash": PRODUCTION | {authkit: "https://cuddly-globe-52.authkit.app/"},
            "query": PRODUCTION | {product: "https://api-production-02512b4a.up.railway.app?x=1"},
            "fragment": PRODUCTION | {product: "https://api-production-02512b4a.up.railway.app#x"},
            "userinfo": PRODUCTION | {authkit: "https://user@cuddly-globe-52.authkit.app"},
            "port out of range": PRODUCTION | {product: "https://api.example.test:70000"},
            "empty label": PRODUCTION | {product: "https://api..example.test"},
            "NUL": PRODUCTION | {authkit: "https://cuddly-globe-52.authkit.app\0"},
            "non-ASCII host": PRODUCTION | {authkit: "https://cuddly-glöbe.authkit.app"},
            "not an object": [],
        }
        for label, values in cases.items():
            with self.subTest(label=label), self.assertRaises(policy.PolicyError):
                policy.validate_account_config(values)
        self.assertEqual(policy.validate_account_config(dict(PRODUCTION)), PRODUCTION)
        self.assertEqual(policy.validate_account_config(
            PRODUCTION | {product: "https://[::1]:8443"})[product], "https://[::1]:8443")

    def test_the_file_bytes_must_be_one_strict_json_object(self):
        good = json.dumps(PRODUCTION).encode()
        self.assertEqual(policy.parse_account_config(good), PRODUCTION)
        for label, raw in {
            "empty": b"",
            "not JSON": b"{",
            "duplicate key": good[:-1] + b', "INTCAD_PRODUCT_HTTPS_ORIGIN": "https://x.test"}',
            "array": b"[]",
            "not UTF-8": b"\xff" + good,
            "oversized": good + b" " * policy.MAX_ACCOUNT_CONFIG_BYTES,
            "constant": good[:-1] + b', "x": NaN}',
        }.items():
            with self.subTest(label=label), self.assertRaises(policy.PolicyError):
                policy.parse_account_config(raw)
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "account.json"
            path.write_bytes(good)
            self.assertEqual(policy.account_config(path),
                             (PRODUCTION, "sha256:" + hashlib.sha256(good).hexdigest()))
            path.unlink()
            path.symlink_to(policy.ACCOUNT_CONFIG_PATH)
            with self.assertRaises(policy.PolicyError):
                policy.account_config(path)
            path.unlink()
            with self.assertRaises(policy.PolicyError):
                policy.account_config(path)

    def test_control_blob_check_refuses_crlf_worktree_and_accepts_lf(self):
        raw = policy.ACCOUNT_CONFIG_PATH.read_bytes()
        self.assertIn(b"\n", raw)
        self.assertNotEqual(raw, raw.replace(b"\n", b"\r\n"))
        with tempfile.TemporaryDirectory() as temp:
            control = Path(temp) / "control"
            path = control / ".github/release-drafts/production_account_config.json"
            path.parent.mkdir(parents=True)
            path.write_bytes(raw)
            git(control, "init", "-q")
            git(control, "config", "user.name", "Test")
            git(control, "config", "user.email", "test@example.com")
            git(control, "add", "-A")
            git(control, "commit", "-qm", "fixture")
            sha = git(control, "rev-parse", "HEAD")
            digest = "sha256:" + hashlib.sha256(raw).hexdigest()
            for platform in ("nt", "darwin"):
                with self.subTest(platform=platform):
                    with patch.object(policy, "ACCOUNT_CONFIG_PATH", path), \
                            patch.object(policy, "_control_blob_required",
                                         return_value=True), \
                            patch.dict(os.environ, {"GITHUB_WORKFLOW_SHA": sha}):
                        self.assertEqual(policy.account_config(),
                                         (PRODUCTION, digest))
                        path.write_bytes(raw.replace(b"\n", b"\r\n"))
                        with self.assertRaisesRegex(
                                policy.PolicyError,
                                "differs from the trusted workflow Git blob"):
                            policy.account_config()
                        path.write_bytes(raw)
                        self.assertEqual(policy.account_config(),
                                         (PRODUCTION, digest))
                        for bad in ("b" * 40, "", "not-a-commit"):
                            with self.subTest(workflow_sha=bad), \
                                    patch.dict(os.environ,
                                               {"GITHUB_WORKFLOW_SHA": bad}):
                                with self.assertRaises(policy.PolicyError):
                                    policy.account_config()
                        with patch.dict(os.environ, {}, clear=True):
                            with self.assertRaises(policy.PolicyError):
                                policy.account_config()
        with patch.object(policy.os, "name", "posix"), \
                patch.object(policy.sys, "platform", "darwin"):
            self.assertTrue(policy._control_blob_required())
        with patch.object(policy.os, "name", "posix"), \
                patch.object(policy.sys, "platform", "linux"):
            self.assertFalse(policy._control_blob_required())


class SourceDateEpochTests(unittest.TestCase):
    def test_committer_time_comes_from_the_verified_commit_object(self):
        raw = commit_object()
        self.assertEqual(policy.commit_time(raw, object_id(raw)), COMMITTER_TIME)
        signed = commit_object(extra=b"gpgsig -----BEGIN PGP SIGNATURE-----\n committer 1 +0000\n"
                                     b" -----END PGP SIGNATURE-----\n")
        self.assertEqual(policy.commit_time(signed, object_id(signed)), COMMITTER_TIME)

    def test_a_commit_object_that_is_not_the_admitted_one_is_refused(self):
        raw = commit_object()
        with self.assertRaisesRegex(policy.PolicyError, "commit object"):
            policy.commit_time(raw, "0" * 40)
        with self.assertRaisesRegex(policy.PolicyError, "commit object"):
            policy.commit_time(raw + b"x", object_id(raw))

    def test_malformed_committer_headers_are_refused(self):
        for label, raw in {
            "missing": commit_object(committer=None),
            "two": commit_object(extra=f"committer Other <o@example.test> {COMMITTER_TIME} +0000\n".encode()),
            "no time": commit_object(committer="committer Release Owner <owner@example.test>"),
            "negative": commit_object(committer="committer A <a@example.test> -5 +0000"),
            "fraction": commit_object(committer="committer A <a@example.test> 1797316305.5 +0000"),
            "no zone": commit_object(committer="committer A <a@example.test> 1797316305"),
            "beyond year 9999": commit_object(committer="committer A <a@example.test> 253402300800 +0000"),
            "zero": commit_object(committer="committer A <a@example.test> 0 +0000"),
            "no header end": commit_object()[:commit_object().index(b"\n\n")],
        }.items():
            with self.subTest(label=label), self.assertRaises(policy.PolicyError):
                policy.commit_time(raw, object_id(raw))

    def test_source_date_epoch_reads_the_candidate_git_object(self):
        with tempfile.TemporaryDirectory() as temp:
            repo = Path(temp) / "candidate"
            repo.mkdir()
            env = dict(os.environ) | {
                "GIT_AUTHOR_NAME": "A", "GIT_AUTHOR_EMAIL": "a@example.test",
                "GIT_COMMITTER_NAME": "C", "GIT_COMMITTER_EMAIL": "c@example.test",
                "GIT_AUTHOR_DATE": "1700000000 +0000", "GIT_COMMITTER_DATE": f"{COMMITTER_TIME} -0700",
                "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull,
            }
            git(repo, "init", "-q", env=env)
            (repo / "file").write_text("x")
            git(repo, "add", "file", env=env)
            git(repo, "commit", "-qm", "candidate", env=env)
            head = git(repo, "rev-parse", "HEAD", env=env)
            self.assertEqual(policy.source_date_epoch(repo, head), COMMITTER_TIME)
            with self.assertRaises(policy.PolicyError):
                policy.source_date_epoch(repo, "0" * 40)

            # Git reads no system, global or XDG configuration of the runner.
            hostile = Path(temp) / "hostile"
            (hostile / ".config/git").mkdir(parents=True)
            bad = "[core]\n\tbare = notabool\n"
            for path in (hostile / ".gitconfig", hostile / ".config/git/config", hostile / "system"):
                path.write_text(bad)
            with patch.dict(os.environ, {"HOME": str(hostile), "XDG_CONFIG_HOME": str(hostile / ".config"),
                                         "GIT_CONFIG_SYSTEM": str(hostile / "system")}):
                for name in ("GIT_CONFIG_GLOBAL", "GIT_CONFIG_NOSYSTEM", "GIT_CONFIG_COUNT"):
                    os.environ.pop(name, None)
                self.assertEqual(policy.source_date_epoch(repo, head), COMMITTER_TIME)

    def test_the_commit_object_is_read_with_a_hardened_git_and_a_timeout(self):
        calls = []

        def run(argv, **options):
            calls.append((argv, options))
            home = Path(options["env"]["HOME"])
            self.assertTrue(home.is_dir())
            self.assertEqual(list(home.iterdir()), [])
            return subprocess.CompletedProcess(argv, 0, commit_object(), b"")

        with patch.object(policy.subprocess, "run", side_effect=run), \
                patch.dict(os.environ, {"HOME": "/runner/home", "GIT_CONFIG_GLOBAL": "/runner/gitconfig"}):
            self.assertEqual(policy.read_commit(Path("/candidate"), "a" * 40), commit_object())
        argv, options = calls[0]
        self.assertEqual(argv[:4], ["git", "--no-replace-objects", "-C", "/candidate"])
        self.assertEqual(argv[-3:], ["cat-file", "commit", "a" * 40])
        self.assertEqual(options["timeout"], 30)
        env = options["env"]
        self.assertEqual({key: env[key] for key in (
            "GIT_NO_REPLACE_OBJECTS", "GIT_TERMINAL_PROMPT", "GIT_CONFIG_NOSYSTEM",
            "GIT_CONFIG_GLOBAL", "GIT_ATTR_NOSYSTEM")},
            {"GIT_NO_REPLACE_OBJECTS": "1", "GIT_TERMINAL_PROMPT": "0", "GIT_CONFIG_NOSYSTEM": "1",
             "GIT_CONFIG_GLOBAL": os.devnull, "GIT_ATTR_NOSYSTEM": "1"})
        self.assertEqual(env["XDG_CONFIG_HOME"], env["HOME"])
        self.assertNotEqual(env["HOME"], "/runner/home")
        for failure in (subprocess.TimeoutExpired(["git"], 30), OSError("no git")):
            with self.subTest(failure=type(failure).__name__), \
                    patch.object(policy.subprocess, "run", side_effect=failure), \
                    self.assertRaisesRegex(policy.PolicyError, "commit object"):
                policy.read_commit(Path("/candidate"), "a" * 40)


class CargoEnvTableTests(unittest.TestCase):
    """A candidate Cargo configuration may not set the build's environment."""

    def tree(self, files):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        (root / "desktop/src").mkdir(parents=True)
        for relative, raw in files.items():
            path = root / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw.encode() if isinstance(raw, str) else raw)
        return root

    def test_configs_without_an_env_table_are_accepted(self):
        for label, files in {
            "none": {},
            "build and target settings": {
                "desktop/.cargo/config.toml": '[build]\ntarget-dir = "envy"\n'
                                              '[target.x86_64-unknown-linux-gnu]\nlinker = "cc"\n'
                                              '[alias]\nenv-check = "check"\n# [env] in a comment\n',
                ".cargo/config": '[net]\noffline = true\n'},
            "outside the search path": {"desktop/src/.cargo/config.toml": "[env]\nX = '1'\n",
                                        "other/.cargo/config.toml": "[env]\nX = '1'\n"},
        }.items():
            with self.subTest(label=label):
                policy.require_no_cargo_env(self.tree(files), "desktop")

    def test_an_env_table_on_the_cargo_search_path_is_refused(self):
        for place in ("desktop/.cargo/config.toml", "desktop/.cargo/config",
                      ".cargo/config.toml", ".cargo/config"):
            for label, text in {
                "table": '[env]\nSOLIDCRAFT_RELEASE = "0"\n',
                "spaced table": '[ env ]\nX = "1"\n',
                "quoted table": '["env"]\nX = "1"\n',
                "literal quoted table": "['env']\nX = '1'\n",
                "sub-table": '[env.SOURCE_DATE_EPOCH]\nvalue = "1"\nforce = true\n',
                "dotted key": 'env.SOLIDCRAFT_VERSION = "9.9.9"\n',
                "inline table": 'env = { INTCAD_PRODUCT_HTTPS_ORIGIN = "https://x.test" }\n',
                "escaped key": '"\\u0065nv".X = "1"\n',
                "after another table": '[build]\njobs = 2\n\n[env]\nX = "1"\n',
                "include": 'include = "elsewhere.toml"\n',
            }.items():
                with self.subTest(place=place, label=label), \
                        self.assertRaisesRegex(policy.PolicyError, "Cargo config"):
                    policy.require_no_cargo_env(self.tree({place: text}), "desktop")

    def test_a_byte_order_mark_does_not_hide_an_env_key(self):
        bom = b"\xef\xbb\xbf"
        for place in ("desktop/.cargo/config.toml", ".cargo/config"):
            for label, text in {
                "dotted key": b'env.SOLIDCRAFT_VERSION = { value = "9.9.9", force = true }\n',
                "inline table": b'env = { SOLIDCRAFT_VERSION = { value = "9.9.9", force = true } }\n',
                "include": b'include = "elsewhere.toml"\n',
                "table": b'[env]\nSOLIDCRAFT_VERSION = { value = "9.9.9", force = true }\n',
            }.items():
                with self.subTest(place=place, label=label), \
                        self.assertRaisesRegex(policy.PolicyError, "Cargo config"):
                    policy.require_no_cargo_env(self.tree({place: bom + text}), "desktop")
        # A leading mark alone is what Cargo accepts; the rest is still read.
        policy.require_no_cargo_env(self.tree({"desktop/.cargo/config.toml": bom + b"[net]\noffline = true\n"}),
                                    "desktop")
        for label, raw in {
            "second mark": bom + b"[net]\noffline = true\n" + bom + b"x = 1\n",
            "mark inside": b"[net]\n\xef\xbb\xbfoffline = true\n",
            "invalid after a mark": bom + b"[net]\n\xc3\x28 = 1\n",
            "invalid UTF-8": b"[build]\njobs = \xff\n",
            "truncated sequence": b"[build]\njobs = 1 # \xe2\x82\n",
        }.items():
            with self.subTest(label=label), self.assertRaisesRegex(policy.PolicyError, "Cargo config"):
                policy.require_no_cargo_env(self.tree({"desktop/.cargo/config.toml": raw}), "desktop")

    def test_unreadable_or_linked_configs_are_refused(self):
        root = self.tree({"desktop/.cargo/config.toml": b"\xff\xfe"})
        with self.assertRaisesRegex(policy.PolicyError, "Cargo config"):
            policy.require_no_cargo_env(root, "desktop")
        root = self.tree({"elsewhere.toml": "[env]\nX = '1'\n"})
        (root / "desktop/.cargo").mkdir()
        (root / "desktop/.cargo/config.toml").symlink_to(root / "elsewhere.toml")
        with self.assertRaisesRegex(policy.PolicyError, "Cargo config"):
            policy.require_no_cargo_env(root, "desktop")
        root = self.tree({"cargo-dir/config.toml": "[env]\nX = '1'\n"})
        (root / ".cargo").symlink_to(root / "cargo-dir")
        with self.assertRaisesRegex(policy.PolicyError, "Cargo config"):
            policy.require_no_cargo_env(root, "desktop")
        root = self.tree({"desktop/.cargo/config.toml/x": "directory"})
        with self.assertRaisesRegex(policy.PolicyError, "Cargo config"):
            policy.require_no_cargo_env(root, "desktop")
        root = self.tree({"desktop/.cargo/config.toml": "# " + "x" * policy.MAX_CARGO_CONFIG_BYTES})
        with self.assertRaisesRegex(policy.PolicyError, "Cargo config"):
            policy.require_no_cargo_env(root, "desktop")


class ReleaseEnvironmentTests(unittest.TestCase):
    def release_env(self, **environ):
        raw = commit_object()
        with patch.object(policy, "SOURCE_COMMIT", object_id(raw)), \
                patch.object(policy, "read_commit", return_value=raw) as read, \
                patch.dict(os.environ, environ):
            env = policy.release_env(Path("/candidate"))
        read.assert_called_once_with(Path("/candidate"), object_id(raw))
        return env, object_id(raw)

    def test_values_come_only_from_the_policy_the_git_object_and_the_account_file(self):
        env, commit = self.release_env()
        self.assertEqual(env, {
            "SOLIDCRAFT_RELEASE": "1",
            "SOLIDCRAFT_VERSION": policy.PRODUCT_VERSION,
            "SOLIDCRAFT_GIT_REVISION_OVERRIDE": commit,
            "SOLIDCRAFT_WITH_MASTRA": "0",
            "SOURCE_DATE_EPOCH": str(COMMITTER_TIME),
            **PRODUCTION,
        })
        self.assertEqual(tuple(env), policy.RELEASE_ENV_KEYS)

    def test_the_values_are_deterministic_and_ignore_the_ambient_environment(self):
        first, _ = self.release_env()
        second, _ = self.release_env(
            SOURCE_DATE_EPOCH="315532800", SOLIDCRAFT_VERSION="9.9.9", SOLIDCRAFT_RELEASE="0",
            INTCAD_PRODUCT_HTTPS_ORIGIN="https://attacker.example.test",
        )
        self.assertEqual(first, second)

    def test_validation_refuses_anything_but_the_admitted_values(self):
        env, commit = self.release_env()
        self.assertEqual(policy.validate_release_env(env, commit=commit), COMMITTER_TIME)
        for label, broken in {
            "release": env | {"SOLIDCRAFT_RELEASE": "0"},
            "version": env | {"SOLIDCRAFT_VERSION": "0.1.3"},
            "commit": env | {"SOLIDCRAFT_GIT_REVISION_OVERRIDE": "0" * 40},
            "mastra": env | {"SOLIDCRAFT_WITH_MASTRA": "1"},
            "epoch": env | {"SOURCE_DATE_EPOCH": "1.5"},
            "epoch zero padded": env | {"SOURCE_DATE_EPOCH": "0" + str(COMMITTER_TIME)},
            "account": env | {"INTCAD_PRODUCT_HTTPS_ORIGIN": "https://other.example.test"},
            "missing": {key: value for key, value in env.items() if key != "SOURCE_DATE_EPOCH"},
            "extra": env | {"SOLIDCRAFT_DISTRIBUTION": "mastra-agent"},
            "non-string": env | {"SOLIDCRAFT_RELEASE": 1},
        }.items():
            with self.subTest(label=label), self.assertRaises(policy.PolicyError):
                policy.validate_release_env(broken, commit=commit)

    def test_merge_adds_the_values_without_overriding_the_allowlist(self):
        env, commit = self.release_env()
        base = {"PATH": "/tools/bin:/usr/bin:/bin", "CARGO_HOME": "/cargo"}
        with patch.object(policy, "SOURCE_COMMIT", commit):
            merged = policy.merge_release_env(base, env)
            self.assertEqual(merged, base | env)
            for key in ("PATH", "CARGO_HOME"):
                with self.subTest(key=key), self.assertRaisesRegex(policy.PolicyError, "override"):
                    policy.merge_release_env(base, env | {key: "/candidate"})
            with self.assertRaisesRegex(policy.PolicyError, "override"):
                policy.merge_release_env(base | {"SOURCE_DATE_EPOCH": "315532800"}, env)
            with self.assertRaises(policy.PolicyError):
                policy.merge_release_env(base, env | {"SOLIDCRAFT_RELEASE": "0"})

    def test_evidence_records_the_values_and_the_account_file_digest(self):
        env, commit = self.release_env()
        with patch.object(policy, "SOURCE_COMMIT", commit):
            evidence = policy.release_evidence(env)
        canonical = json.dumps(env, sort_keys=True, separators=(",", ":")).encode()
        self.assertEqual(evidence, {
            "environment": env,
            "environmentSha256": "sha256:" + hashlib.sha256(canonical).hexdigest(),
            "accountConfigSha256": "sha256:" + hashlib.sha256(
                policy.ACCOUNT_CONFIG_PATH.read_bytes()).hexdigest(),
        })


if __name__ == "__main__":
    unittest.main()
