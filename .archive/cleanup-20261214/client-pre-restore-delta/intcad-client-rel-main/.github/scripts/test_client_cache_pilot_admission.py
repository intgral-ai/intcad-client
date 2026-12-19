"""Offline admission tests for the Client diagnostic cache pilot."""

import unittest

from client_cache_pilot_admission import AdmissionError, PilotBinding, admit_run


SHA = "abcdef0123456789abcdef0123456789abcdef01"
OTHER_SHA = "1234567890abcdef1234567890abcdef12345678"
READER_RUN = "124"
WRITER_RUN = "125"
READER_LABEL = "0123456789abcdef0123456789abcdef"
WRITER_LABEL = "fedcba9876543210fedcba9876543210"
RUN_ID = "1234567890"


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
            "GITHUB_RUN_NUMBER": READER_RUN,
            "GITHUB_RUN_ID": RUN_ID,
        }
        self.approval = {
            "CLIENT_CACHE_PILOT_ENABLED": "true",
            "CLIENT_CACHE_PILOT_SHA": SHA,
            "CLIENT_CACHE_PILOT_ACTOR_ID": "123",
            "CLIENT_CACHE_PILOT_READER_ENABLED": "true",
            "CLIENT_CACHE_PILOT_READER_RUN_NUMBER": READER_RUN,
            "CLIENT_CACHE_PILOT_READER_REQUEST_LABEL": READER_LABEL,
            "CLIENT_CACHE_PILOT_WRITER_ENABLED": "true",
            "CLIENT_CACHE_PILOT_WRITER_RUN_NUMBER": WRITER_RUN,
            "CLIENT_CACHE_PILOT_WRITER_REQUEST_LABEL": WRITER_LABEL,
        }

    def test_binds_exact_reader_and_writer_slots_and_retains_actual_run_id(self):
        for mode, number, label, run_id, other in (
            ("reader", READER_RUN, READER_LABEL, RUN_ID, "WRITER"),
            ("writer", WRITER_RUN, WRITER_LABEL, "1234569890", "READER"),
        ):
            with self.subTest(mode=mode):
                env = self.env | {"GITHUB_RUN_NUMBER": number, "GITHUB_RUN_ID": run_id}
                approval = {k: v for k, v in self.approval.items() if f"_{other}_" not in k}
                self.assertEqual(
                    admit_run(env, mode, approval, requested_label=label),
                    PilotBinding(mode=mode, sha=SHA, run_id=run_id, run_number=number),
                )

    def test_no_approval_by_default_or_from_raw_environment(self):
        with self.assertRaises(AdmissionError):
            admit_run(self.env | self.approval, "reader", requested_label=READER_LABEL)

    def test_old_run_id_approval_is_not_a_fallback(self):
        approval = self.approval | {"CLIENT_CACHE_PILOT_READER_RUN_ID": RUN_ID}
        del approval["CLIENT_CACHE_PILOT_READER_RUN_NUMBER"]
        with self.assertRaises(AdmissionError):
            admit_run(self.env, "reader", approval, requested_label=READER_LABEL)

    def test_requires_common_and_selected_mode_enable_and_pins(self):
        for mode, number, label in (
            ("reader", READER_RUN, READER_LABEL),
            ("writer", WRITER_RUN, WRITER_LABEL),
        ):
            env = self.env | {"GITHUB_RUN_NUMBER": number}
            mode_key = f"CLIENT_CACHE_PILOT_{mode.upper()}"
            for key in (
                "CLIENT_CACHE_PILOT_ENABLED",
                "CLIENT_CACHE_PILOT_SHA",
                "CLIENT_CACHE_PILOT_ACTOR_ID",
                f"{mode_key}_ENABLED",
                f"{mode_key}_RUN_NUMBER",
                f"{mode_key}_REQUEST_LABEL",
            ):
                with self.subTest(mode=mode, missing=key), self.assertRaises(AdmissionError):
                    approval = {k: v for k, v in self.approval.items() if k != key}
                    admit_run(env, mode, approval, requested_label=label)
            for key in ("CLIENT_CACHE_PILOT_ENABLED", f"{mode_key}_ENABLED"):
                for value in ("false", "TRUE", " true", True):
                    with self.subTest(mode=mode, key=key, value=value), self.assertRaises(AdmissionError):
                        admit_run(env, mode, self.approval | {key: value}, requested_label=label)

    def test_rejects_adjacent_run_numbers_even_with_matching_label(self):
        for number in ("123", "125"):
            with self.subTest(number=number), self.assertRaises(AdmissionError):
                env = self.env | {"GITHUB_RUN_NUMBER": number}
                admit_run(env, "reader", self.approval, requested_label=READER_LABEL)

    def test_rejects_different_request_at_the_approved_run_number(self):
        with self.assertRaises(AdmissionError):
            admit_run(self.env, "reader", self.approval, requested_label=WRITER_LABEL)

    def test_rejects_other_arm_approval_even_when_its_slot_and_label_match(self):
        for mode, number, label, unapproved_arm in (
            ("reader", WRITER_RUN, WRITER_LABEL, "READER"),
            ("writer", READER_RUN, READER_LABEL, "WRITER"),
        ):
            with self.subTest(mode=mode), self.assertRaises(AdmissionError):
                env = self.env | {"GITHUB_RUN_NUMBER": number}
                approval = self.approval.copy()
                del approval[f"CLIENT_CACHE_PILOT_{unapproved_arm}_RUN_NUMBER"]
                del approval[f"CLIENT_CACHE_PILOT_{unapproved_arm}_REQUEST_LABEL"]
                admit_run(env, mode, approval, requested_label=label)

    def test_rejects_missing_or_malformed_request_labels(self):
        key = "CLIENT_CACHE_PILOT_READER_REQUEST_LABEL"
        with self.assertRaises(AdmissionError):
            admit_run(self.env, "reader", self.approval)
        for value in (
            None, "", READER_LABEL.upper(), READER_LABEL[:-1], READER_LABEL + "0",
            READER_LABEL + "\n", " " + READER_LABEL, "０" + READER_LABEL[1:],
            "g" + READER_LABEL[1:], 123, True,
        ):
            with self.subTest(requested_label=value), self.assertRaises(AdmissionError):
                admit_run(self.env, "reader", self.approval, requested_label=value)
            with self.subTest(agreeing_malformed_label=value), self.assertRaises(AdmissionError):
                admit_run(self.env, "reader", self.approval | {key: value}, requested_label=value)

    def test_rejects_invalid_modes(self):
        for mode in ("Reader", " writer", "read", "cold-control", "", None):
            with self.subTest(mode=mode), self.assertRaises(AdmissionError):
                admit_run(self.env, mode, self.approval, requested_label=READER_LABEL)

    def test_requires_each_github_field(self):
        for key in self.env:
            with self.subTest(missing=key), self.assertRaises(AdmissionError):
                env = {k: v for k, v in self.env.items() if k != key}
                admit_run(env, "reader", self.approval, requested_label=READER_LABEL)

    def test_denial_does_not_echo_raw_values(self):
        sentinel = "raw-value-not-for-logs"
        for env, mode, approval, label in (
            (self.env | {"GITHUB_WORKFLOW_REF": sentinel}, "reader", self.approval, READER_LABEL),
            (self.env | {"GITHUB_RUN_ID": sentinel}, "reader", self.approval, READER_LABEL),
            (self.env | {"GITHUB_RUN_NUMBER": sentinel}, "reader", self.approval, READER_LABEL),
            (self.env, sentinel, self.approval, READER_LABEL),
            (self.env, "reader", self.approval | {"CLIENT_CACHE_PILOT_READER_RUN_NUMBER": sentinel}, READER_LABEL),
            (self.env, "reader", self.approval | {"CLIENT_CACHE_PILOT_READER_REQUEST_LABEL": sentinel}, READER_LABEL),
            (self.env, "reader", self.approval, sentinel),
        ):
            with self.subTest():
                with self.assertRaises(AdmissionError) as caught:
                    admit_run(env, mode, approval, requested_label=label)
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
                admit_run(self.env | {key: value}, "reader", self.approval, requested_label=READER_LABEL)
        with self.assertRaises(AdmissionError):
            admit_run(
                self.env | {"GITHUB_SHA": OTHER_SHA, "GITHUB_WORKFLOW_SHA": OTHER_SHA},
                "reader",
                self.approval,
                requested_label=READER_LABEL,
            )

    def test_rejects_agreeing_but_malformed_sha_or_ids(self):
        for sha in (SHA.upper(), SHA[:7], SHA + "\n", "g" * 40, ""):
            with self.subTest(sha=sha), self.assertRaises(AdmissionError):
                admit_run(
                    self.env | {"GITHUB_SHA": sha, "GITHUB_WORKFLOW_SHA": sha},
                    "reader",
                    self.approval | {"CLIENT_CACHE_PILOT_SHA": sha},
                    requested_label=READER_LABEL,
                )
        for github_key, approval_key in (
            ("GITHUB_ACTOR_ID", "CLIENT_CACHE_PILOT_ACTOR_ID"),
            ("GITHUB_RUN_NUMBER", "CLIENT_CACHE_PILOT_READER_RUN_NUMBER"),
        ):
            for value in ("", "0", "0123", "+123", "-123", "123\n", "1٢3", 123, True):
                with self.subTest(key=github_key, value=value), self.assertRaises(AdmissionError):
                    admit_run(
                        self.env | {github_key: value},
                        "reader",
                        self.approval | {approval_key: value},
                        requested_label=READER_LABEL,
                    )

    def test_rejects_malformed_run_id_receipt(self):
        for value in ("", "0", "0123", "+123", "-123", "123\n", "1٢3", 123, True):
            with self.subTest(value=value), self.assertRaises(AdmissionError):
                admit_run(
                    self.env | {"GITHUB_RUN_ID": value},
                    "reader",
                    self.approval,
                    requested_label=READER_LABEL,
                )


if __name__ == "__main__":
    unittest.main()
