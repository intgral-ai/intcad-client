"""Offline tests for the protected, default-closed release admission channel."""

from dataclasses import replace
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import release_admission as admission
from test_platform_release_eligibility import CONTROL, LOCK, POLICY, RUN_ID, SOURCE, TREE

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import desktop_build_policy as policy


CLIENT_REF = "refs/heads/int1501/desktop-test-0.1.4"
CLIENT_SHA = "1" * 40
CLIENT_TREE = "2" * 40
CLIENT_LOCK = "sha256:" + "3" * 64
CONTRACT = "sha256:" + "4" * 64
ARCHIVE = "sha256:" + "5" * 64
RECORD = "sha256:" + "6" * 64


def approval(source_revision=SOURCE, **changes):
    value = {
        "source": {
            "ref": CLIENT_REF, "revision": source_revision, "tree": CLIENT_TREE,
            "lockSha256": CLIENT_LOCK,
        },
        "release": {"version": "0.1.4", "contractSha256": CONTRACT},
        "platform": {
            "workflowId": 55, "gateJobId": 56, "artifactId": 58, "archiveSha256": ARCHIVE,
            "record": {
                "controlSha": CONTROL, "runId": RUN_ID, "policySha256": POLICY,
                "sourceRevision": SOURCE, "sourceTree": TREE, "sourceLockSha256": LOCK,
                "recordSha256": RECORD,
            },
        },
    }
    return value | changes


def control(approvals):
    return {
        "schemaVersion": 1, "kind": admission.KIND, "approvals": approvals,
    }


def cargo_toml(revision=SOURCE):
    return (
        '[dependencies]\n'
        f'solidcraft-engine = {{ git = "https://github.com/intgral-ai/intcad-platform", rev = "{revision}" }}\n'
    ).encode()


def cargo_lock(revision=SOURCE):
    return (
        'version = 4\n\n'
        '[[package]]\n'
        'name = "solidcraft-engine"\n'
        'version = "0.1.3"\n'
        f'source = "git+https://github.com/intgral-ai/intcad-platform?rev={revision}#{revision}"\n'
        'dependencies = []\n\n'
        '[[package]]\n'
        'name = "unrelated"\n'
        'version = "1.0.0"\n'
        'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
    ).encode()


class ReleaseAdmissionTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)

    def write(self, value):
        path = self.root / "approvals.json"
        path.write_text(json.dumps(value), encoding="utf-8")
        return path

    def load(self, value, source_revision=SOURCE):
        return admission.load_approved_admission(
            self.write(value), source_revision=source_revision,
        )

    def test_selects_exactly_one_independently_approved_source(self):
        first = approval(source_revision="7" * 40)
        second = approval(source_revision="8" * 40)
        path = self.write(control([first, second]))
        self.assertEqual(
            admission.load_approved_admission(path, source_revision="7" * 40).source.revision,
            "7" * 40,
        )
        self.assertEqual(
            admission.load_approved_admission(path, source_revision="8" * 40).source.revision,
            "8" * 40,
        )
        for approvals, reason in (
            ([], "no approved"),
            ([first, first | {"source": first["source"] | {"revision": "7" * 40}}], "exactly one"),
        ):
            with self.subTest(reason=reason), self.assertRaisesRegex(admission.AdmissionError, reason):
                self.load(control(approvals), source_revision="7" * 40)
        with self.assertRaisesRegex(admission.AdmissionError, "no approved"):
            admission.load_approved_admission(path, source_revision="9" * 40)

    def test_owner_approval_channel_rejects_missing_or_coerced_pins(self):
        good = approval()
        for value in (
            control([good | {"extra": "field"}]),
            control([good | {"source": good["source"] | {"extra": "field"}}]),
            control([good | {"release": good["release"] | {"contractSha256": "sha256:" + "A" * 64}}]),
            control([good | {"platform": good["platform"] | {"workflowId": True}}]),
            control([good | {"platform": good["platform"] | {"record": good["platform"]["record"] | {
                "runId": True}}}]),
            control([good | {"release": good["release"] | {"version": "0.1"}}]),
            control([good | {"source": good["source"] | {"revision": None}}]),
            control([good | {"platform": good["platform"] | {"record": good["platform"]["record"] | {
                "controlSha": None}}}]),
            {"schemaVersion": 1, "kind": admission.KIND, "approvals": {}},
            {"schemaVersion": True, "kind": admission.KIND, "approvals": []},
            {"schemaVersion": 1, "kind": "other", "approvals": []},
        ):
            with self.subTest(value=value), self.assertRaises(admission.AdmissionError):
                self.load(value)
        with self.assertRaises(admission.AdmissionError):
            self.write(control([good]))
            (self.root / "approvals.json").write_text('{"approvals":[],"approvals":[]}', encoding="utf-8")
            admission.load_approved_admission(self.root / "approvals.json", source_revision=SOURCE)

    def test_binding_uses_current_release_context_and_approved_digests(self):
        approved = self.load(control([approval()]))
        binding = admission.build_release_binding(
            approved, repository_id=1472230509, run_id=1234, run_attempt=1, workflow_sha="a" * 40,
        )
        self.assertEqual(binding, {
            "repositoryId": 1472230509, "runId": 1234, "runAttempt": 1, "workflowSha": "a" * 40,
            "version": "0.1.4", "sourceRef": CLIENT_REF, "sourceRevision": SOURCE,
            "sourceTree": CLIENT_TREE, "lockSha256": CLIENT_LOCK,
            "qualificationSha256": RECORD, "contractSha256": CONTRACT,
        })
        for changes in (
            {"run_attempt": 2}, {"repository_id": 1472230006}, {"run_id": 0},
            {"workflow_sha": "A" * 40},
        ):
            with self.subTest(changes=changes), self.assertRaises(admission.AdmissionError):
                admission.build_release_binding(approved, **(
                    {"repository_id": 1472230509, "run_id": 1234, "run_attempt": 1,
                     "workflow_sha": "a" * 40} | changes
                ))

    def test_engine_resolution_requires_the_same_exact_revision(self):
        for revision in (SOURCE, "9" * 40):
            with self.subTest(revision=revision):
                self.assertEqual(
                    admission.resolved_engine_from_sources(
                        cargo_toml(revision), cargo_lock(revision),
                    ), revision,
                )
        for manifest, lock in (
            (cargo_toml("9" * 40), cargo_lock(SOURCE)),
            (cargo_toml(SOURCE), cargo_lock("9" * 40)),
            (b"[dependencies]\n", cargo_lock(SOURCE)),
            (cargo_toml(SOURCE), cargo_lock(SOURCE) + cargo_lock(SOURCE)),
            (cargo_toml(SOURCE), cargo_lock(SOURCE).replace(b"git+https", b"git+ssh")),
        ):
            with self.subTest(manifest=manifest[:20], lock=lock[:40]), self.assertRaises(admission.AdmissionError):
                admission.resolved_engine_from_sources(manifest, lock)

    def test_checkout_facts_require_the_protected_source_and_raw_lock(self):
        candidate = self.root / "candidate"
        (candidate / "desktop").mkdir(parents=True)
        manifest, lock = cargo_toml(SOURCE), cargo_lock(SOURCE)
        (candidate / "desktop/Cargo.toml").write_bytes(manifest)
        (candidate / "desktop/Cargo.lock").write_bytes(lock)

        def git(*args):
            return subprocess.check_output(
                ["git", "-C", str(candidate), "-c", "user.name=Test",
                 "-c", "user.email=test@example.com", *args],
                text=True,
            ).strip()

        git("init", "-q")
        git("add", ".")
        git("commit", "-qm", "fixture")
        revision, tree = git("rev-parse", "HEAD"), git("rev-parse", "HEAD^{tree}")
        lock_digest = sha256(lock).hexdigest()
        source = approval(source_revision=revision) | {"source": {
            "ref": "refs/heads/fixture", "revision": revision, "tree": tree,
            "lockSha256": "sha256:" + lock_digest,
        }}
        approved = self.load(control([source]), source_revision=revision)
        with patch.multiple(policy, SOURCE_REF="refs/heads/fixture", SOURCE_COMMIT=revision,
                            SOURCE_TREE=tree, LOCK_SHA256=lock_digest):
            facts = admission.checkout_facts(candidate, approved, policy)
            self.assertEqual(facts.engine_revision, SOURCE)
            self.assertEqual(facts.desktop_lock, lock)
            for field, value in (
                ("ref", "refs/heads/other"), ("revision", "0" * 40), ("tree", "0" * 40),
                ("lock_sha256", "sha256:" + "0" * 64),
            ):
                with self.subTest(source=field), self.assertRaises(admission.AdmissionError):
                    admission.checkout_facts(
                        candidate, replace(approved, source=replace(approved.source, **{field: value})),
                        policy,
                    )

    def test_empty_owner_channel_fails_closed_before_any_provider_read(self):
        script = Path(__file__).resolve().parent / "release_admission.py"
        approvals = Path(__file__).resolve().parent / "platform_eligibility_approvals.json"
        output = self.root / "output"
        result = subprocess.run(
            [sys.executable, "-B", str(script)],
            env={
                "GITHUB_REPOSITORY_ID": "1472230509", "GITHUB_RUN_ID": "1234",
                "GITHUB_RUN_ATTEMPT": "1", "GITHUB_WORKFLOW_SHA": "a" * 40,
                "RELEASE_SOURCE_COMMIT": SOURCE, "RELEASE_CANDIDATE": str(self.root),
                "RELEASE_APPROVALS": str(approvals), "RUNNER_TEMP": str(self.root),
                "GITHUB_OUTPUT": str(output),
            },
            capture_output=True, text=True, timeout=5,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("no approved release admission", result.stderr)
        self.assertFalse(output.exists())

    def test_provider_redirects_are_limited_and_drop_the_bearer_token(self):
        handler = admission._BoundedGitHubRedirect()
        followed = handler.redirect_request(
            None, None, 302, "Found", {},
            "https://pipelines.actions.githubusercontent.com/signed/download",
        )
        self.assertIsNone(followed.get_header("Authorization"))
        self.assertEqual(followed.get_header("User-agent"), admission._USER_AGENT)
        for url in (
            "https://example.test/signed/download",
            "http://pipelines.actions.githubusercontent.com/signed/download",
            "https://user:secret@pipelines.actions.githubusercontent.com/signed/download",
            "https://pipelines.actions.githubusercontent.com:8443/signed/download",
        ):
            with self.subTest(url=url), self.assertRaises(admission.AdmissionError):
                handler.redirect_request(None, None, 302, "Found", {}, url)

    def test_admission_record_binds_the_binding_and_platform_identity(self):
        approved = self.load(control([approval()]))
        binding = admission.build_release_binding(
            approved, repository_id=1472230509, run_id=1234, run_attempt=1, workflow_sha="a" * 40,
        )
        raw = json.dumps(binding, sort_keys=True, separators=(",", ":")).encode()
        record = admission.admission_record(
            approved, binding, raw, run_id=1234, run_attempt=1, workflow_sha="a" * 40,
        )
        self.assertEqual(record["kind"], "intcad-client-release-admission")
        self.assertEqual(binding["qualificationSha256"], record["qualificationSha256"])
        self.assertEqual(record["qualificationSha256"], RECORD)
        self.assertEqual(record["bindingSha256"], admission.digest(raw))
        self.assertEqual(record["platform"]["artifactId"], 58)
        self.assertNotIn("log", json.dumps(record).lower())


if __name__ == "__main__":
    unittest.main()
