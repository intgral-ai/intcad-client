"""Exercise the actual gates with synthetic provider facts and evidence files."""
import copy
import json
import tempfile
import unittest
from pathlib import Path

import desktop_build_policy as policy


SOURCE = "acfca17121591acb2c7096188ce6679698c72783"
TREE = "25a3fefd1be320602141a02a2ab0597013385756"
REF = "refs/heads/int1501/desktop-test-0.1.4"
CONTROL = "a" * 40
ENGINE = "git+https://github.com/intgral-ai/intcad-platform?rev=e8c576e144d40e69d2875eac7c4b4da5d28adede#e8c576e144d40e69d2875eac7c4b4da5d28adede"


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
                "private": True, "default_branch": "main",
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
            self.event | {"repository": self.event["repository"] | {"private": False}},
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
            ("id", 1472230509.0), ("id", 42), ("private", 1), ("private", False),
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
        lock = "a9e9ef08ee106f0095ed8923d48e1f21b386dd779ee715f3dd2e39462c8b5dcd"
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
            "id": 16444314125,
            "name": "qualification-record-cd54ed9b651976f84a18bb4d5d7176607f8fd38672e5ea8a36db80ea6750c769",
            "expired": False,
            "workflow_run": {
                "id": 48622176063, "repository_id": 1472230006,
                "head_sha": "e8c576e144d40e69d2875eac7c4b4da5d28adede",
            },
        }
        policy.require_qualification_artifact(artifact)
        for key, value in [("id", 16444314126), ("expired", True), ("name", ""), ("workflow_run", None)]:
            with self.subTest(key=key), self.assertRaises(policy.PolicyError):
                policy.require_qualification_artifact(artifact | {key: value})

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


if __name__ == "__main__":
    unittest.main()
