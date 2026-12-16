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
RELEASE_CALLER = "intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main"
SIGNED_HOST = "productionresultssa19.blob.core.windows.net"


def release_event():
    return {
        "inputs": None,
        "repository": {
            "id": 1472230509, "full_name": "intgral-ai/intcad-client",
            "private": True, "default_branch": "main",
        },
        "sender": {"id": 61653609},
    }


def release_env():
    return {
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
        "GITHUB_WORKFLOW_REF": RELEASE_CALLER,
        "CONTROL_JOB_CONTEXT": json.dumps({
            "workflow_ref": policy.WORKFLOW_REF, "workflow_sha": CONTROL,
        }),
    }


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


class FakeResponse:
    def __init__(self, url, payload):
        self.url = url
        self.payload = payload
        self.status = 200

    def __enter__(self):
        return self

    def __exit__(self, *_):
        return False

    def geturl(self):
        return self.url

    def read(self, _limit):
        return self.payload


class FakeOpener:
    def __init__(self, final_url, payload):
        self.final_url = final_url
        self.payload = payload
        self.request = None
        self.timeout = None
        self.redirect = None

    def open(self, request, timeout):
        self.request = request
        self.timeout = timeout
        self.redirect = admission._BoundedGitHubRedirect().redirect_request(
            request, None, 302, "Found", {}, self.final_url,
        )
        return FakeResponse(self.final_url, self.payload)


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

    def test_unapproved_source_fails_closed_before_any_provider_read(self):
        script = Path(__file__).resolve().parent / "release_admission.py"
        approvals = Path(__file__).resolve().parent / "platform_eligibility_approvals.json"
        output = self.root / "output"
        event_path = self.root / "event.json"
        event_path.write_text(json.dumps(release_event()), encoding="utf-8")
        result = subprocess.run(
            [sys.executable, "-B", str(script)],
            env=release_env() | {
                "GITHUB_EVENT_PATH": str(event_path),
                "RELEASE_SOURCE_COMMIT": SOURCE, "RELEASE_CANDIDATE": str(self.root),
                "RELEASE_APPROVALS": str(approvals), "RUNNER_TEMP": str(self.root),
                "GITHUB_OUTPUT": str(output),
            },
            capture_output=True, text=True, timeout=5,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("no approved release admission", result.stderr)
        self.assertFalse(output.exists())

    def test_release_caller_requires_the_exact_protected_release_root(self):
        env, event = release_env(), release_event()
        for event_name in ("workflow_dispatch", "workflow_call"):
            with self.subTest(event_name=event_name):
                facts = admission.require_release_caller(
                    env | {"GITHUB_EVENT_NAME": event_name}, event, policy,
                )
                self.assertEqual(
                    (facts["run_id"], facts["run_attempt"], facts["workflow_sha"]),
                    (12345, 1, CONTROL),
                )
        for label, change in {
            "ordinary desktop-build root": {"GITHUB_WORKFLOW_REF": policy.WORKFLOW_REF},
            "wrong actor": {"GITHUB_ACTOR_ID": "99"},
            "second attempt": {"GITHUB_RUN_ATTEMPT": "2"},
            "unprotected ref": {"GITHUB_REF": "refs/tags/main"},
            "wrong control sha": {"CONTROL_JOB_CONTEXT": json.dumps({
                "workflow_ref": policy.WORKFLOW_REF, "workflow_sha": "b" * 40,
            })},
            "wrong event": {"GITHUB_EVENT_NAME": "push"},
        }.items():
            with self.subTest(label=label), self.assertRaises(admission.AdmissionError):
                admission.require_release_caller(env | change, event, policy)
        with self.assertRaises(admission.AdmissionError):
            admission.require_release_caller(env, release_event() | {"inputs": {"source": SOURCE}}, policy)

    def test_provider_redirects_are_limited_and_drop_the_bearer_token(self):
        handler = admission._BoundedGitHubRedirect()
        for host in (
            "pipelines.actions.githubusercontent.com",
            "productionresultssa0.blob.core.windows.net",
            SIGNED_HOST,
            "productionresultssa123.blob.core.windows.net",
        ):
            with self.subTest(host=host):
                followed = handler.redirect_request(
                    None, None, 302, "Found", {}, f"https://{host}/signed/download",
                )
                self.assertIsNone(followed.get_header("Authorization"))
                self.assertEqual(followed.get_header("User-agent"), admission._USER_AGENT)
        for url in (
            "https://example.test/signed/download",
            "http://productionresultssa19.blob.core.windows.net/signed/download",
            "https://user:secret@productionresultssa19.blob.core.windows.net/signed/download",
            "https://productionresultssa19.blob.core.windows.net:8443/signed/download",
            "https://productionresultssa1234.blob.core.windows.net/signed/download",
            "https://productionresultssa.blob.core.windows.net/signed/download",
            "https://xproductionresultssa1.blob.core.windows.net/signed/download",
            "https://productionresultssa1.blob.core.windows.net.evil.test/signed/download",
        ):
            with self.subTest(url=url), self.assertRaises(admission.AdmissionError):
                handler.redirect_request(None, None, 302, "Found", {}, url)

    def test_provider_fetch_accepts_the_observed_signed_host_for_both_routes(self):
        for route, limit in (
            ("artifacts/16469545983/zip", 64 * 1024),
            ("jobs/149609126882/logs", 2 * 1024 * 1024),
        ):
            with self.subTest(route=route):
                opener = FakeOpener(f"https://{SIGNED_HOST}/signed/{route}", b"bounded payload")
                with patch.object(admission, "build_opener", return_value=opener):
                    self.assertEqual(
                        admission.provider_fetch(admission._API + route, limit, token="secret"),
                        b"bounded payload",
                    )
                self.assertTrue(opener.request.full_url.startswith("https://api.github.com/"))
                self.assertEqual(opener.request.get_header("Authorization"), "Bearer secret")
                self.assertIsNone(opener.redirect.get_header("Authorization"))
                self.assertLessEqual(opener.timeout, 30)

    def test_provider_fetch_bounds_bytes_and_refuses_a_late_response(self):
        route = admission._API + "artifacts/16469545983/zip"
        opener = FakeOpener(f"https://{SIGNED_HOST}/signed/zip", b"x" * (64 * 1024 + 1))
        with patch.object(admission, "build_opener", return_value=opener):
            with self.assertRaises(admission.AdmissionError):
                admission.provider_fetch(route, 64 * 1024, token="secret")
        opener = FakeOpener(f"https://{SIGNED_HOST}/signed/zip", b"ok")
        with patch.object(admission, "build_opener", return_value=opener), \
                patch.object(admission.time, "monotonic", side_effect=[0.0, 31.0]):
            with self.assertRaises(admission.AdmissionError):
                admission.provider_fetch(route, 64 * 1024, token="secret")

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
        self.assertEqual(record["source"], {
            "ref": CLIENT_REF, "revision": SOURCE, "tree": CLIENT_TREE,
            "lockSha256": CLIENT_LOCK,
        })
        self.assertEqual(record["engineRevision"], SOURCE)
        self.assertEqual(record["workflowSha"], "a" * 40)
        self.assertEqual(record["platform"]["artifactId"], 58)
        self.assertNotIn("log", json.dumps(record).lower())

    def test_outputs_carry_the_release_version_and_the_admitted_source_date(self):
        approved = self.load(control([approval()]))
        binding = admission.build_release_binding(
            approved, repository_id=1472230509, run_id=1234, run_attempt=1, workflow_sha="a" * 40,
        )
        raw = json.dumps(binding, sort_keys=True, separators=(",", ":")).encode()
        record = admission.admission_record(
            approved, binding, raw, run_id=1234, run_attempt=1, workflow_sha="a" * 40,
        )
        outputs = admission.admission_outputs(record, binding, source_date_epoch=1797316305)
        self.assertEqual(outputs, {
            "approved": "true",
            "purpose": "release",
            "artifact_prefix": "",
            "retention_90": "90",
            "retention_7": "7",
            "binding_sha256": record["bindingSha256"],
            "qualification_sha256": record["qualificationSha256"],
            "engine_revision": record["engineRevision"],
            "source_revision": SOURCE,
            "source_tree": CLIENT_TREE,
            "lock_sha256": CLIENT_LOCK,
            "workflow_sha": "a" * 40,
            "run_id": 1234,
            "run_attempt": 1,
            "version": binding["version"],
            "source_date_epoch": "1797316305",
        })
        for epoch in (0, -1, 253402300800, True, "1797316305", 1.5):
            with self.subTest(epoch=epoch), self.assertRaises(admission.AdmissionError):
                admission.admission_outputs(record, binding, source_date_epoch=epoch)
        with self.assertRaises(admission.AdmissionError):
            admission.admission_outputs(record, binding | {"runId": 99}, source_date_epoch=1797316305)


if __name__ == "__main__":
    unittest.main()
