"""Offline admission tests for the Client diagnostic cache pilot."""

import unittest

from client_cache_pilot_admission import AdmissionError, PilotBinding, admit_run


SHA = "abcdef0123456789abcdef0123456789abcdef01"
OTHER_SHA = "1234567890abcdef1234567890abcdef12345678"
READER_RUN = "124"
WRITER_RUN = "125"


class ClientCachePilotAdmissionTests(unittest.TestCase):
    def setUp(self):
        self.env = {
            "GITHUB_REPOSITORY": "intgral-ai/intcad-client",
            "GITHUB_REPOSITORY_ID": "1472230509",
            "GITHUB_WORKFLOW_REF": "intgral-ai/intcad-client/.github/workflows/client-cache-pilot.yml@refs/heads/main",
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_SHA": SHA,
            "GITHUB_WORKFLOW_SHA": SHA,
            "GITHUB_ACTOR_ID": "123",
            "GITHUB_RUN_ID": READER_RUN,
        }
        self.approval = {
            "CLIENT_CACHE_PILOT_ENABLED": "true",
            "CLIENT_CACHE_PILOT_SHA": SHA,
            "CLIENT_CACHE_PILOT_ACTOR_ID": "123",
            "CLIENT_CACHE_PILOT_READER_ENABLED": "true",
            "CLIENT_CACHE_PILOT_READER_RUN_ID": READER_RUN,
            "CLIENT_CACHE_PILOT_WRITER_ENABLED": "true",
            "CLIENT_CACHE_PILOT_WRITER_RUN_ID": WRITER_RUN,
        }

    def test_binds_exact_reader_and_writer_runs(self):
        for mode, run_id, other in (
            ("reader", READER_RUN, "WRITER"),
            ("writer", WRITER_RUN, "READER"),
        ):
            with self.subTest(mode=mode):
                env = self.env | {"GITHUB_RUN_ID": run_id}
                approval = {k: v for k, v in self.approval.items() if f"_{other}_" not in k}
                self.assertEqual(admit_run(env, mode, approval), PilotBinding(mode, SHA, run_id))

    def test_no_approval_by_default_or_from_raw_environment(self):
        with self.assertRaises(AdmissionError):
            admit_run(self.env | self.approval, "reader")

    def test_requires_common_and_selected_mode_enable_and_pins(self):
        for mode, run_id in (("reader", READER_RUN), ("writer", WRITER_RUN)):
            env = self.env | {"GITHUB_RUN_ID": run_id}
            mode_key = f"CLIENT_CACHE_PILOT_{mode.upper()}"
            for key in (
                "CLIENT_CACHE_PILOT_ENABLED",
                "CLIENT_CACHE_PILOT_SHA",
                "CLIENT_CACHE_PILOT_ACTOR_ID",
                f"{mode_key}_ENABLED",
                f"{mode_key}_RUN_ID",
            ):
                with self.subTest(mode=mode, missing=key), self.assertRaises(AdmissionError):
                    admit_run(env, mode, {k: v for k, v in self.approval.items() if k != key})
            for key in ("CLIENT_CACHE_PILOT_ENABLED", f"{mode_key}_ENABLED"):
                for value in ("false", "TRUE", " true", True):
                    with self.subTest(mode=mode, key=key, value=value), self.assertRaises(AdmissionError):
                        admit_run(env, mode, self.approval | {key: value})

    def test_rejects_other_mode_or_run_even_with_same_sha_and_actor(self):
        for mode, run_id in (("writer", READER_RUN), ("reader", WRITER_RUN), ("writer", "126")):
            with self.subTest(mode=mode, run_id=run_id), self.assertRaises(AdmissionError):
                admit_run(self.env | {"GITHUB_RUN_ID": run_id}, mode, self.approval)
        for mode in ("Reader", " writer", "read", "cold-control", "", None):
            with self.subTest(mode=mode), self.assertRaises(AdmissionError):
                admit_run(self.env, mode, self.approval)

    def test_requires_each_github_field(self):
        for key in self.env:
            with self.subTest(missing=key), self.assertRaises(AdmissionError):
                admit_run({k: v for k, v in self.env.items() if k != key}, "reader", self.approval)

    def test_denial_does_not_echo_raw_values(self):
        sentinel = "raw-value-not-for-logs"
        for env, mode, approval in (
            (self.env | {"GITHUB_WORKFLOW_REF": sentinel}, "reader", self.approval),
            (self.env, sentinel, self.approval),
            (self.env, "reader", self.approval | {"CLIENT_CACHE_PILOT_READER_RUN_ID": sentinel}),
        ):
            with self.subTest():
                with self.assertRaises(AdmissionError) as caught:
                    admit_run(env, mode, approval)
                self.assertNotIn(sentinel, str(caught.exception))

    def test_rejects_mismatched_github_identity(self):
        for key, value in (
            ("GITHUB_REPOSITORY", "intgral-ai/intcad-platform"),
            ("GITHUB_REPOSITORY", "Intgral-ai/intcad-client"),
            ("GITHUB_REPOSITORY_ID", "1472230006"),
            ("GITHUB_WORKFLOW_REF", self.env["GITHUB_WORKFLOW_REF"].replace("main", "MAIN")),
            ("GITHUB_WORKFLOW_REF", self.env["GITHUB_WORKFLOW_REF"].replace("client-cache-pilot", "desktop-build")),
            ("GITHUB_REF", "refs/heads/MAIN"),
            ("GITHUB_REF", "refs/tags/main"),
            ("GITHUB_REF_PROTECTED", "false"),
            ("GITHUB_REF_PROTECTED", "TRUE"),
            ("GITHUB_EVENT_NAME", "push"),
            ("GITHUB_RUN_ATTEMPT", "2"),
            ("GITHUB_RUN_ATTEMPT", "01"),
            ("GITHUB_ACTOR_ID", "126"),
            ("GITHUB_SHA", OTHER_SHA),
            ("GITHUB_WORKFLOW_SHA", OTHER_SHA),
        ):
            with self.subTest(key=key, value=value), self.assertRaises(AdmissionError):
                admit_run(self.env | {key: value}, "reader", self.approval)
        with self.assertRaises(AdmissionError):
            admit_run(
                self.env | {"GITHUB_SHA": OTHER_SHA, "GITHUB_WORKFLOW_SHA": OTHER_SHA},
                "reader",
                self.approval,
            )

    def test_rejects_agreeing_but_malformed_sha_or_ids(self):
        for sha in (SHA.upper(), SHA[:7], SHA + "\n", "g" * 40, ""):
            with self.subTest(sha=sha), self.assertRaises(AdmissionError):
                admit_run(
                    self.env | {"GITHUB_SHA": sha, "GITHUB_WORKFLOW_SHA": sha},
                    "reader",
                    self.approval | {"CLIENT_CACHE_PILOT_SHA": sha},
                )
        for github_key, approval_key in (
            ("GITHUB_ACTOR_ID", "CLIENT_CACHE_PILOT_ACTOR_ID"),
            ("GITHUB_RUN_ID", "CLIENT_CACHE_PILOT_READER_RUN_ID"),
        ):
            for value in ("", "0", "0123", "+123", "-123", "123\n", "1٢3", 123, True):
                with self.subTest(key=github_key, value=value), self.assertRaises(AdmissionError):
                    admit_run(self.env | {github_key: value}, "reader", self.approval | {approval_key: value})


if __name__ == "__main__":
    unittest.main()
