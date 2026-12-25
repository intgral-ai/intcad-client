"""Admit the real narrowed Platform eligibility record for the pinned Client candidate.

The fixture bytes are the public Platform artifact
`platform-release-eligibility-51110723708-1` (artifact 17575620998) from run
`51110723708/1` at control `0c881a91f5114f8c51574a604abcd308cfd2a0e4`. This
test proves the offline Client admission accepts that exact record and binds it
to the reviewed Client candidate and its resolved Engine. It does not fetch
GitHub, build the desktop, qualify an installer, or authorize a release.
"""

from dataclasses import replace
from datetime import datetime, timezone
from hashlib import sha256
import json
from pathlib import Path
import unittest

import release_candidate_qualification as candidate
from platform_eligibility_artifact import PlatformEligibilityArtifactPins
from platform_release_eligibility import PlatformEligibilityPins


HERE = Path(__file__).resolve().parent
FIXTURES = HERE / "fixtures"
RECORD = FIXTURES / "platform-release-eligibility-51110723708.json"
ARCHIVE = FIXTURES / "platform-release-eligibility-51110723708.zip"
CLIENT_LOCK = FIXTURES / "client-304a54a-desktop-Cargo.lock"

CONTROL = "0c881a91f5114f8c51574a604abcd308cfd2a0e4"
RUN = 51110723708
GATE = 157876762597
ARTIFACT = 17575620998
ARCHIVE_SHA = "sha256:664b58bdb25dd87c1670f9db39bef80f9140befc4bfc219a26dca39b7c266c17"
POLICY = "bf95741a4a88ffcabb8ae264645e591d84d73c53d1eb52a6593c9387e97e7804"
SOURCE = "a8afbe1e4edaeecb3e6331c102b0e58996a3737a"
TREE = "05dda9e73b4cab6fb45feba8b3f1246df496e6b1"
PLATFORM_LOCK = "194a99fa3929a15b8bad1bd14f38192df0d9954fdaeba5d174c720e88263e0e1"

CLIENT_SHA = "304a54a364f0def819e770972299980ba034a5f7"
CLIENT_TREE = "05f51c0ff0793ad5ad871629fbd583a9f5485d51"
CLIENT_REF = "refs/heads/release-candidate/0.1.4"
CLIENT_LOCK_SHA = "sha256:86f5d9988988a258897e9dbd03e9d53d16fee5f3a1b3518d96fdd756fb94acc8"
ENGINE_URL = "git+https://github.com/intgral-ai/intcad-platform"
CHECKOUT = Path("/staging/reviewed-client")
NOW = datetime(2026, 12, 18, tzinfo=timezone.utc)


def digest(raw):
    return "sha256:" + sha256(raw).hexdigest()


def metadata(revision=SOURCE, root=CHECKOUT):
    source = f"{ENGINE_URL}?rev={revision}#{revision}"
    engine = {
        "name": "solidcraft-engine", "version": "0.1.3", "source": source,
        "id": f"{ENGINE_URL}?rev={revision}#solidcraft-engine@0.1.3",
    }
    desktop = {
        "name": "solidcraft", "version": "0.1.4", "source": None,
        "id": f"path+file://{root}/desktop#solidcraft@0.1.4",
    }
    return {
        "version": 1, "workspace_root": str(root / "desktop"),
        "workspace_members": [desktop["id"]], "packages": [desktop, engine],
        "resolve": {"root": desktop["id"], "nodes": [
            {"id": desktop["id"], "dependencies": [engine["id"]]},
            {"id": engine["id"], "dependencies": []},
        ]},
    }


class ActualPlatformEligibilityTest(unittest.TestCase):
    def setUp(self):
        self.record = RECORD.read_bytes()
        self.archive = ARCHIVE.read_bytes()
        self.lock = CLIENT_LOCK.read_bytes()
        self.assertEqual(digest(self.record), "sha256:be3d8369cfabe312ed7e259007afd07e748e5a5b5c5602e0145e05d4452fe6ea")
        self.assertEqual(digest(self.archive), ARCHIVE_SHA)
        self.assertEqual(digest(self.lock), CLIENT_LOCK_SHA)
        self.assertEqual(json.loads(self.record)["source"]["revision"], SOURCE)
        self.assertEqual(json.loads(self.record)["controlSha"], CONTROL)
        self.binding = {
            "repositoryId": 1472230509, "runId": 1, "runAttempt": 1,
            "workflowSha": "a" * 40, "version": "0.1.4", "sourceRef": CLIENT_REF,
            "sourceRevision": CLIENT_SHA, "sourceTree": CLIENT_TREE,
            "lockSha256": CLIENT_LOCK_SHA, "qualificationSha256": digest(self.record),
            "contractSha256": "sha256:" + "c" * 64,
        }
        self.source_pins = candidate.ClientSourcePins(
            ref=CLIENT_REF, revision=CLIENT_SHA, tree=CLIENT_TREE, lock_sha256=CLIENT_LOCK_SHA,
        )
        self.checkout = candidate.ClientCheckoutFacts(
            root=CHECKOUT, revision=CLIENT_SHA, tree=CLIENT_TREE, desktop_lock=self.lock,
            cargo_metadata=metadata(),
        )
        second_root = Path("/staging/second-reviewed-client")
        second_lock = b"# a second synthetic desktop Cargo.lock\nversion = 4\n"
        second_sha, second_tree = "7" * 40, "6" * 40
        self.second_pins = candidate.ClientSourcePins(
            ref="refs/heads/int1501/desktop-test-0.1.5", revision=second_sha, tree=second_tree,
            lock_sha256=digest(second_lock),
        )
        self.second_checkout = candidate.ClientCheckoutFacts(
            root=second_root, revision=second_sha, tree=second_tree, desktop_lock=second_lock,
            cargo_metadata=metadata(root=second_root),
        )
        self.second_binding = self.binding | {
            "sourceRef": self.second_pins.ref, "sourceRevision": second_sha,
            "sourceTree": second_tree, "lockSha256": self.second_pins.lock_sha256,
        }
        self.record_pins = PlatformEligibilityPins(
            control_sha=CONTROL, run_id=RUN, policy_sha256=POLICY, source_revision=SOURCE,
            source_tree=TREE, source_lock_sha256=PLATFORM_LOCK, record_sha256=digest(self.record),
        )
        self.platform_pins = PlatformEligibilityArtifactPins(
            record=self.record_pins, workflow_id=442788727, gate_job_id=GATE,
            artifact_id=ARTIFACT, archive_sha256=ARCHIVE_SHA,
        )
        self.run = {
            "id": RUN, "workflow_id": 442788727, "path": ".github/workflows/release-eligibility.yml",
            "event": "workflow_dispatch", "head_branch": "main", "head_sha": CONTROL, "run_attempt": 1,
            "status": "completed", "conclusion": "success",
            "repository": {"id": 1472230006}, "head_repository": {"id": 1472230006},
        }
        self.gate = {
            "id": GATE, "name": "Bind three native results", "run_id": RUN, "head_sha": CONTROL,
            "status": "completed", "conclusion": "success",
        }
        self.jobs = {"total_count": 4, "jobs": [
            self.gate | {"id": 154850899971, "name": "Native regression (x86_64-unknown-linux-gnu)"},
            self.gate | {"id": 154850899824, "name": "Native regression (x86_64-pc-windows-msvc)"},
            self.gate | {"id": 154850899640, "name": "Native regression (aarch64-apple-darwin)"},
            self.gate,
        ]}
        self.artifact = {
            "id": ARTIFACT, "name": f"platform-release-eligibility-{RUN}-1", "expired": False,
            "expires_at": "2026-12-25T03:15:37Z", "size_in_bytes": len(self.archive),
            "digest": ARCHIVE_SHA,
            "workflow_run": {"id": RUN, "repository_id": 1472230006,
                             "head_repository_id": 1472230006, "head_branch": "main",
                             "head_sha": CONTROL},
        }

    def qualify(self, **changes):
        arguments = {
            "approved_binding": self.binding, "source_pins": self.source_pins,
            "checkout": self.checkout, "run": self.run, "attempt_jobs": self.jobs,
            "artifact": self.artifact, "raw_archive": self.archive,
            "platform_pins": self.platform_pins, "now": NOW,
        }
        return candidate.qualify_release_candidate(**(arguments | changes))

    def test_actual_platform_record_binds_the_pinned_client_candidate(self):
        self.assertEqual(self.qualify(), self.binding)

    def test_actual_record_is_reusable_for_two_distinct_client_admissions(self):
        # Offline fixture proof of applicability, not live reuse acceptance.
        first = candidate.ClientAdmission(
            binding=self.binding, source_pins=self.source_pins, checkout=self.checkout,
        )
        second = candidate.ClientAdmission(
            binding=self.second_binding, source_pins=self.second_pins, checkout=self.second_checkout,
        )
        admission = candidate.admit_release(
            admissions=(first, second), run=self.run, attempt_jobs=self.jobs,
            artifact=self.artifact, raw_archive=self.archive, platform_pins=self.platform_pins,
            now=NOW,
        )
        self.assertEqual(admission.qualification_sha256, digest(self.record))
        self.assertEqual(admission.engine_revision, SOURCE)
        self.assertEqual(admission.bindings, (self.binding, self.second_binding))

    def test_wrong_engine_or_lock_is_refused(self):
        for field, value in (
            ("cargo_metadata", metadata("2" * 40)),
            ("desktop_lock", self.lock.replace(b"\n", b"\r\n")),
        ):
            with self.subTest(field=field), self.assertRaises(candidate.CandidateQualificationError):
                self.qualify(checkout=replace(self.checkout, **{field: value}))

    def test_swapped_record_or_archive_is_refused(self):
        for changes in (
            {"raw_archive": self.archive[:-1] + bytes([self.archive[-1] ^ 1])},
            {"platform_pins": replace(self.platform_pins, artifact_id=1)},
            {"run": self.run | {"run_attempt": 2}},
        ):
            with self.subTest(changes=list(changes)), self.assertRaises(candidate.CandidateQualificationError):
                self.qualify(**changes)


if __name__ == "__main__":
    unittest.main()
