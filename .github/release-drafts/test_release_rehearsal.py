"""Offline contract for the rehearsal purpose, artifact naming and lifetime.

No workflow runs, network request, secret or real artifact is used.
"""

from datetime import timedelta
import json
from pathlib import Path
import tempfile
import unittest

import release_rehearsal as rehearsal


class PurposeAndBindingTests(unittest.TestCase):
    def test_supported_purposes_and_lanes_are_exact(self):
        self.assertEqual(rehearsal.LANES, ("linux", "msi", "dmg"))
        self.assertEqual(rehearsal.PURPOSES, ("release", "rehearsal"))
        for value in ("release", "rehearsal"):
            self.assertEqual(rehearsal.validate_purpose(value), value)
        for value in ("", "Rehearsal", "publish", None, 1, True, ["rehearsal"]):
            with self.subTest(value=value), self.assertRaises(ValueError):
                rehearsal.validate_purpose(value)

    def test_binding_purpose_is_absent_for_release_and_explicit_for_rehearsal(self):
        release = {"repositoryId": 1472230509}
        self.assertEqual(rehearsal.binding_purpose(release), "release")
        self.assertFalse(rehearsal.is_rehearsal_binding(release))
        self.assertEqual(
            rehearsal.binding_purpose(release | {"purpose": "rehearsal"}),
            "rehearsal")
        self.assertTrue(rehearsal.is_rehearsal_binding(
            release | {"purpose": "rehearsal"}))
        for bad in ("release", "Rehearsal", "", None, True, 1):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                rehearsal.binding_purpose(release | {"purpose": bad})
        for bad in (None, [], "binding"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                rehearsal.binding_purpose(bad)

    def test_rehearsal_binding_digest_changes_with_purpose(self):
        import hashlib
        binding = {"repositoryId": 1472230509, "runId": 1}
        release_raw = json.dumps(binding, sort_keys=True, separators=(",", ":")).encode()
        rehearsal_doc = binding | {"purpose": "rehearsal"}
        rehearsal_raw = json.dumps(rehearsal_doc, sort_keys=True, separators=(",", ":")).encode()
        self.assertNotEqual(
            hashlib.sha256(release_raw).hexdigest(),
            hashlib.sha256(rehearsal_raw).hexdigest())


class ArtifactNameTests(unittest.TestCase):
    def test_release_names_are_unchanged_and_rehearsal_names_are_prefixed(self):
        for logical in (
            "intcad-release-admission", "intcad-desktop-build-jammy-x86_64",
            "intcad-agent-tree-linux-x64", "intcad-package-inputs-msi",
            "intcad-private-dmg", "intcad-release-manifest",
            "intcad-payload-record",
        ):
            with self.subTest(logical=logical):
                self.assertEqual(rehearsal.artifact_name(logical, "release"), logical)
                self.assertEqual(
                    rehearsal.artifact_name(logical, "rehearsal"),
                    "rehearsal-" + logical)
                self.assertTrue(
                    rehearsal.artifact_name(logical, "rehearsal").startswith("rehearsal-"))

    def test_rehearsal_evidence_name_is_already_prefixed_and_release_only_names_refuse(self):
        self.assertEqual(
            rehearsal.artifact_name("rehearsal-evidence", "rehearsal"),
            "rehearsal-evidence")
        for name in ("rehearsal-evidence", "rehearsal-intcad-release-admission"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                rehearsal.artifact_name(name, "release")

    def test_artifact_names_and_purpose_are_strictly_typed(self):
        for args in ((None, "release"), ("", "rehearsal"), (" intcad", "release"),
                     ("intcad-x", "other"), ("intcad-x", None), (1, "release")):
            with self.subTest(args=args), self.assertRaises(ValueError):
                rehearsal.artifact_name(*args)
        self.assertEqual(rehearsal.artifact_prefix("release"), "")
        self.assertEqual(rehearsal.artifact_prefix("rehearsal"), "rehearsal-")
        with self.assertRaises(ValueError):
            rehearsal.artifact_prefix("Rehearsal")


class RetentionAndLifetimeTests(unittest.TestCase):
    def test_rehearsal_retention_is_three_days_and_release_is_unchanged(self):
        self.assertEqual(rehearsal.REHEARSAL_RETENTION_DAYS, 3)
        self.assertEqual(rehearsal.retention_days(90, "release"), 90)
        self.assertEqual(rehearsal.retention_days(7, "release"), 7)
        self.assertEqual(rehearsal.retention_days(90, "rehearsal"), 3)
        self.assertEqual(rehearsal.retention_days(7, "rehearsal"), 3)
        for days in (0, -1, True, "90", 90.0, None):
            with self.subTest(days=days), self.assertRaises(ValueError):
                rehearsal.retention_days(days, "release")
        with self.assertRaises(ValueError):
            rehearsal.retention_days(90, "other")

    def test_lifetime_threshold_is_72h_release_and_48h_rehearsal(self):
        self.assertEqual(rehearsal.RELEASE_MIN_LIFETIME, timedelta(hours=72))
        self.assertEqual(rehearsal.REHEARSAL_MIN_LIFETIME, timedelta(hours=48))
        self.assertEqual(rehearsal.min_lifetime("release"), timedelta(hours=72))
        self.assertEqual(rehearsal.min_lifetime("rehearsal"), timedelta(hours=48))
        # The rehearsal threshold leaves 24 hours of the 3-day retention as
        # headroom, more than the chained job timeout bound of a lane.
        self.assertGreater(
            timedelta(days=rehearsal.REHEARSAL_RETENTION_DAYS)
            - rehearsal.REHEARSAL_MIN_LIFETIME,
            timedelta(hours=6))
        with self.assertRaises(ValueError):
            rehearsal.min_lifetime("other")


class EnvironmentPurposeTests(unittest.TestCase):
    def _event(self, inputs):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        path = Path(temporary.name) / "event.json"
        path.write_text(json.dumps({"inputs": inputs}), encoding="utf-8")
        return str(path)

    def test_release_caller_is_release_and_rehearsal_lane_is_strict(self):
        self.assertEqual(
            rehearsal.purpose_from_environ({
                "GITHUB_WORKFLOW_REF": rehearsal.RELEASE_CALLER_REF}),
            {"purpose": "release", "lane": None})
        self.assertEqual(
            rehearsal.purpose_from_environ({}),
            {"purpose": "release", "lane": None})
        for lane in ("linux", "msi", "dmg"):
            with self.subTest(lane=lane):
                self.assertEqual(
                    rehearsal.purpose_from_environ({
                        "GITHUB_WORKFLOW_REF": rehearsal.REHEARSAL_CALLER_REF,
                        "GITHUB_EVENT_PATH": self._event({"lane": lane}),
                    }),
                    {"purpose": "rehearsal", "lane": lane})

    def test_rehearsal_requires_the_exact_lane_input(self):
        for inputs in (
            {}, {"lane": ""}, {"lane": "Linux"}, {"lane": "all"},
            {"lane": "linux", "reuse_run_id": ""}, {"lane": 1},
            {"lane": "linux", "extra": "x"}, None, [],
        ):
            with self.subTest(inputs=inputs), self.assertRaises(ValueError):
                rehearsal.purpose_from_environ({
                    "GITHUB_WORKFLOW_REF": rehearsal.REHEARSAL_CALLER_REF,
                    "GITHUB_EVENT_PATH": self._event(inputs),
                })
        with self.assertRaises(ValueError):
            rehearsal.purpose_from_environ({
                "GITHUB_WORKFLOW_REF": rehearsal.REHEARSAL_CALLER_REF})
        # Another caller ref is refused, not silently treated as a release.
        with self.assertRaises(ValueError):
            rehearsal.purpose_from_environ({
                "GITHUB_WORKFLOW_REF":
                "intgral-ai/intcad-client/.github/workflows/other.yml@refs/heads/main"})

    def test_event_file_is_bounded_and_strict(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        path = Path(temporary.name) / "event.json"
        path.write_text("{" * (1024 * 1024 + 1), encoding="utf-8")
        with self.assertRaises(ValueError):
            rehearsal.purpose_from_environ({
                "GITHUB_WORKFLOW_REF": rehearsal.REHEARSAL_CALLER_REF,
                "GITHUB_EVENT_PATH": str(path),
            })
        path.write_text("{not json", encoding="utf-8")
        with self.assertRaises(ValueError):
            rehearsal.purpose_from_environ({
                "GITHUB_WORKFLOW_REF": rehearsal.REHEARSAL_CALLER_REF,
                "GITHUB_EVENT_PATH": str(path),
            })


class CoverageSwitchTests(unittest.TestCase):
    def test_rehearsal_enables_packaging_only_for_itself_without_changing_the_switch(self):
        import linux_tarball_workflow as intake
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            policy = root / "linux_tarball_policy.json"
            policy.write_text(json.dumps({
                "schemaVersion": 2,
                "kind": "intcad-client-linux-tarball-policy",
                "enabled": False,
            }), encoding="utf-8")
            event = root / "event.json"
            event.write_text(json.dumps({"inputs": {"lane": "linux"}}),
                             encoding="utf-8")
            output = root / "output"
            output.touch()
            base = {
                "INTCAD_LINUX_TAR_POLICY": str(policy),
                "INTCAD_LINUX_TAR_OUTPUT": str(output),
                "GITHUB_WORKFLOW_REF": rehearsal.REHEARSAL_CALLER_REF,
                "GITHUB_EVENT_PATH": str(event),
                "RELEASE_PURPOSE": "rehearsal",
            }
            self.assertIs(intake.policy_from_environment(base), True)
            self.assertIn("enabled=true", output.read_text())
            self.assertIs(json.loads(policy.read_text())["enabled"], False)
            release_output = root / "release-output"
            release_output.touch()
            self.assertIs(intake.policy_from_environment({
                "INTCAD_LINUX_TAR_POLICY": str(policy),
                "INTCAD_LINUX_TAR_OUTPUT": str(release_output),
                "GITHUB_WORKFLOW_REF": rehearsal.RELEASE_CALLER_REF,
                "RELEASE_PURPOSE": "release",
            }), False)
            self.assertIn("enabled=false", release_output.read_text())
            with self.assertRaises(intake.Held):
                intake._load_policy({
                    "INTCAD_LINUX_TAR_POLICY": str(policy),
                    "GITHUB_WORKFLOW_REF": rehearsal.RELEASE_CALLER_REF,
                }, require_enabled=True)
            self.assertIs(json.loads(policy.read_text())["enabled"], False)

    def test_local_enable_requires_the_admitted_rehearsal_purpose(self):
        import linux_tarball_workflow as intake
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            policy = root / "linux_tarball_policy.json"

            def write(enabled):
                policy.write_text(json.dumps({
                    "schemaVersion": 2,
                    "kind": "intcad-client-linux-tarball-policy",
                    "enabled": enabled,
                }), encoding="utf-8")

            event = root / "event.json"
            event.write_text(json.dumps({"inputs": {"lane": "msi"}}),
                             encoding="utf-8")
            callers = {
                "rehearsal": {"GITHUB_WORKFLOW_REF": rehearsal.REHEARSAL_CALLER_REF,
                              "GITHUB_EVENT_PATH": str(event)},
                "release": {"GITHUB_WORKFLOW_REF": rehearsal.RELEASE_CALLER_REF},
            }

            def environment(caller, admitted, output=None):
                env = {"INTCAD_LINUX_TAR_POLICY": str(policy), **callers[caller]}
                if admitted is not None:
                    env["RELEASE_PURPOSE"] = admitted
                if output is not None:
                    env["INTCAD_LINUX_TAR_OUTPUT"] = str(output)
                return env

            write(False)
            # The rehearsal caller alone does not enable packaging: the
            # admission output must say rehearsal too.
            for admitted in (None, "release", "", "Rehearsal", " rehearsal",
                             "rehearsal\n"):
                with self.subTest(step="policy", admitted=admitted):
                    output = root / f"out-{len(list(root.iterdir()))}"
                    output.touch()
                    with self.assertRaises(intake.Refused):
                        intake.policy_from_environment(
                            environment("rehearsal", admitted, output))
                    self.assertEqual(output.read_text(), "")
                with self.subTest(step="lane", admitted=admitted):
                    with self.assertRaises((intake.Refused, intake.Held)):
                        intake._load_policy(environment("rehearsal", admitted),
                                            require_enabled=True)
            intake._load_policy(environment("rehearsal", "rehearsal"),
                                require_enabled=True)
            # A release caller with a rehearsal admission is refused whether
            # or not the switch is on; a matching release is unchanged.
            for enabled in (False, True):
                write(enabled)
                with self.subTest(enabled=enabled):
                    output = root / f"out-{len(list(root.iterdir()))}"
                    output.touch()
                    with self.assertRaises(intake.Refused):
                        intake.policy_from_environment(
                            environment("release", "rehearsal", output))
                    with self.assertRaises(intake.Refused):
                        intake._load_policy(environment("release", "rehearsal"),
                                            require_enabled=True)
                    output = root / f"out-{len(list(root.iterdir()))}"
                    output.touch()
                    self.assertIs(intake.policy_from_environment(
                        environment("release", "release", output)), enabled)
            write(False)
            self.assertIs(json.loads(policy.read_text())["enabled"], False)


if __name__ == "__main__":
    unittest.main()
