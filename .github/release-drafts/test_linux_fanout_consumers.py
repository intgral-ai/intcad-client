"""Offline contract for the registered verified-tar fan-out consumers.

Every fixture is synthetic bytes in a private temporary directory. No test
opens a network connection, reads a real credential, uploads a package, starts
Arch or Flatpak tooling, or claims a lifecycle/package acceptance.
"""

from contextlib import redirect_stderr, redirect_stdout
import io
import json
import os
from pathlib import Path
import re
import shutil
import unittest
from unittest.mock import patch

import linux_build_payload as payload
import linux_tarball_workflow as consumer
import real_tools
import test_linux_tarball_workflow as base


WORKFLOW = base.WORKFLOW
DRAFT = base.DRAFT
REPOSITORY_ID = base.REPOSITORY_ID
RUN_ID = base.RUN_ID
WORKFLOW_SHA = base.WORKFLOW_SHA
TOKEN = base.TOKEN
ADMISSION_ARTIFACT = base.ADMISSION_ARTIFACT
UPLOAD_ARTIFACT = base.UPLOAD_ARTIFACT
CONSUMERS = ("tar", "arch", "flatpak")
JOBS = base.JOBS


def read_output(path):
    values = {}
    if Path(path).exists():
        for line in Path(path).read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            values[key] = value
    return values


class FanoutFixture(base.ConsumerFixture):
    def clear_fanout_work(self):
        for path in self.root.glob("intcad-linux-fanout*"):
            shutil.rmtree(path)

    def authenticated_upload(self, *, real_producer=False):
        if real_producer:
            environment, acquisition = self.successful_acquisition()
            status, stage_values = self.stage(self.stage_environment(acquisition))
            self.assertEqual(status, 0)
        else:
            stage_values = base.ReadbackTests.fake_stage(self)
        record, archive = self.make_upload(stage_values)
        self.install_upload(record, archive)
        status, readback = self.readback(
            self.readback_environment(stage_values, record),
        )
        self.assertEqual(status, 0)
        return stage_values, readback

    def intake_environment(self, name, readback, *, output=None, **changes):
        environment = self.environment()
        environment.update({
            "INTCAD_LINUX_TAR_CONSUMER": name,
            "INTCAD_LINUX_TAR_VERIFIED": readback["verified"],
            "INTCAD_LINUX_TAR_ARTIFACT_ID": readback["artifact_id"],
            "INTCAD_LINUX_TAR_ARCHIVE_SHA256": readback["archive_sha256"],
            "INTCAD_LINUX_TAR_ARCHIVE_BYTES": readback["archive_bytes"],
            "INTCAD_LINUX_TAR_TARBALL_NAME": readback["tarball_name"],
            "INTCAD_LINUX_TAR_TARBALL_SHA256": readback["tarball_sha256"],
            "INTCAD_LINUX_TAR_TARBALL_BYTES": readback["tarball_bytes"],
            "INTCAD_LINUX_TAR_HANDOFF_SHA256": readback["handoff_sha256"],
            "INTCAD_LINUX_TAR_HANDOFF_BYTES": readback["handoff_bytes"],
            "INTCAD_LINUX_TAR_RUN_ID": str(RUN_ID),
            "INTCAD_LINUX_TAR_RUN_ATTEMPT": "1",
            "INTCAD_LINUX_TAR_WORKFLOW_SHA": WORKFLOW_SHA,
            "INTCAD_LINUX_TAR_BINDING_SHA256": self.admission["bindingSha256"],
            "INTCAD_LINUX_TAR_OUTPUT": str(
                output or self.directory / f"intake-{name}.txt"
            ),
        })
        environment.update(changes)
        return environment

    def reset_requests(self):
        self.reader_log.unlink(missing_ok=True)

    def intake(self, environment):
        self.reset_requests()
        with patch.dict(os.environ, environment, clear=True):
            status = consumer.main(["intake"])
        return status, read_output(environment["INTCAD_LINUX_TAR_OUTPUT"])

    def track_environment(self, name, intake, *, output=None, **changes):
        environment = {
            "INTCAD_LINUX_TAR_CONSUMER": name,
            "INTCAD_LINUX_TAR_INTAKE": intake["receipt"],
            "INTCAD_LINUX_TAR_INTAKE_SHA256": intake["receipt_sha256"],
            "RELEASE_BINDING_SHA256": self.admission["bindingSha256"],
            "INTCAD_LINUX_TAR_BINDING_SHA256": self.admission["bindingSha256"],
            "INTCAD_LINUX_TAR_OUTPUT": str(
                output or self.directory / f"track-{name}.txt"
            ),
            "RUNNER_TEMP": str(self.root),
            "GITHUB_RUN_ID": str(RUN_ID),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": WORKFLOW_SHA,
            "GITHUB_REPOSITORY": payload.REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(REPOSITORY_ID),
        }
        environment.update(changes)
        return environment

    def track(self, environment):
        stdout, stderr = io.StringIO(), io.StringIO()
        with patch.dict(os.environ, environment, clear=True), \
                redirect_stdout(stdout), redirect_stderr(stderr):
            status = consumer.main(["track"])
        return (
            status,
            read_output(environment["INTCAD_LINUX_TAR_OUTPUT"]),
            stdout.getvalue() + stderr.getvalue(),
        )


class ConsumerIntakeTests(FanoutFixture):
    def test_all_three_consumers_stage_only_the_same_authenticated_bytes(self):
        stage_values, readback = self.authenticated_upload()
        expected_tar = Path(stage_values["tarball"]).read_bytes()
        expected_handoff = Path(stage_values["handoff"]).read_bytes()
        seen = []
        for name in CONSUMERS:
            with self.subTest(consumer=name):
                self.clear_fanout_work()
                status, values = self.intake(
                    self.intake_environment(name, readback),
                )
                self.assertEqual(status, 0)
                self.assertEqual(values["intake_verified"], "true")
                self.assertEqual(values["archive_sha256"], readback["archive_sha256"])
                self.assertEqual(values["archive_bytes"], readback["archive_bytes"])
                self.assertEqual(values["tarball_sha256"], readback["tarball_sha256"])
                self.assertEqual(values["tarball_name"], readback["tarball_name"])
                self.assertEqual(Path(values["tarball"]).read_bytes(), expected_tar)
                self.assertEqual(Path(values["handoff"]).read_bytes(), expected_handoff)
                receipt = json.loads(Path(values["receipt"]).read_text(encoding="utf-8"))
                self.assertEqual(receipt["kind"], consumer.INTAKE_KIND)
                self.assertIs(receipt["inputVerified"], True)
                self.assertIs(receipt["qualified"], False)
                self.assertEqual(receipt["lifecycle"], "NOT_RUN")
                self.assertEqual(receipt["productAcceptance"], "NOT_RUN")
                self.assertNotIn("package", receipt)
                self.assertNotIn("evidence", receipt)
                seen.append((
                    receipt["artifact"]["id"], receipt["artifact"]["archiveSha256"],
                    receipt["tarball"]["sha256"], receipt["handoff"]["sha256"],
                ))
                for value in values.values():
                    self.assertNotIn(TOKEN, value)
        self.assertEqual(len(set(seen)), 1)
        self.assertEqual(seen[0][1], readback["archive_sha256"])
        self.assertEqual(seen[0][2], readback["tarball_sha256"])

    def test_intake_stdout_never_claims_lifecycle_or_package_acceptance(self):
        _, readback = self.authenticated_upload()
        stdout = io.StringIO()
        environment = self.intake_environment("arch", readback)
        with patch.dict(os.environ, environment, clear=True), redirect_stdout(stdout):
            status = consumer.main(["intake"])
        self.assertEqual(status, 0)
        text = stdout.getvalue()
        self.assertEqual(text.strip(), consumer.INTAKE)
        self.assertIn("not qualified", text.lower())
        self.assertNotIn("qualified=true", text.lower())
        for claim in ("install", "login", "agent acceptance", "package built"):
            self.assertNotIn(claim, text.lower())

    def test_intake_uses_only_by_id_artifact_reads(self):
        _, readback = self.authenticated_upload()
        status, values = self.intake(self.intake_environment("arch", readback))
        self.assertEqual(status, 0)
        self.assertEqual(self.requests(), [
            f"repos/{payload.REPOSITORY}/actions/artifacts/{ADMISSION_ARTIFACT}",
            f"repos/{payload.REPOSITORY}/actions/artifacts/{ADMISSION_ARTIFACT}/zip",
            f"repos/{payload.REPOSITORY}/actions/artifacts/{UPLOAD_ARTIFACT}",
            f"repos/{payload.REPOSITORY}/actions/artifacts/{UPLOAD_ARTIFACT}/zip",
        ])

    def test_wrong_consumer_verified_attempt_workflow_or_binding_is_refused_first(self):
        _, readback = self.authenticated_upload()
        cases = (
            ("consumer", {"INTCAD_LINUX_TAR_CONSUMER": "deb"}),
            ("verified", {"INTCAD_LINUX_TAR_VERIFIED": "false"}),
            ("tar run", {"INTCAD_LINUX_TAR_RUN_ID": str(RUN_ID + 1)}),
            ("tar attempt", {"INTCAD_LINUX_TAR_RUN_ATTEMPT": "2"}),
            ("tar workflow", {"INTCAD_LINUX_TAR_WORKFLOW_SHA": "d" * 40}),
            ("tar binding", {"INTCAD_LINUX_TAR_BINDING_SHA256": base.sha(b"other")}),
            ("release approved", {"RELEASE_APPROVED": "false"}),
            ("release run", {"RELEASE_RUN_ID": str(RUN_ID + 1)}),
            ("release attempt", {"RELEASE_RUN_ATTEMPT": "2"}),
            ("release workflow", {"RELEASE_WORKFLOW_SHA": "d" * 40}),
            ("binding", {"RELEASE_BINDING_SHA256": base.sha(b"other")}),
        )
        for index, (label, change) in enumerate(cases):
            with self.subTest(case=label):
                self.clear_fanout_work()
                output = self.directory / f"refused-{index}.txt"
                environment = self.intake_environment(
                    "arch", readback, output=output,
                ) | change
                status, values = self.intake(environment)
                self.assertEqual(status, 1)
                self.assertEqual(values, {})
                self.assertFalse(output.exists())
                self.assertEqual(self.requests(), [])

    def test_wrong_remote_identity_digest_size_or_members_never_writes_a_receipt(self):
        _, readback = self.authenticated_upload()
        cases = (
            ("artifact id", {"INTCAD_LINUX_TAR_ARTIFACT_ID": str(ADMISSION_ARTIFACT)}),
            ("archive digest", {"INTCAD_LINUX_TAR_ARCHIVE_SHA256": base.sha(b"other")}),
            ("archive bytes", {"INTCAD_LINUX_TAR_ARCHIVE_BYTES": str(int(readback["archive_bytes"]) + 1)}),
            ("member name", {"INTCAD_LINUX_TAR_TARBALL_NAME": "intcad-0.1.4-linux-x86_64.other"}),
            ("member digest", {"INTCAD_LINUX_TAR_TARBALL_SHA256": base.sha(b"other")}),
            ("member bytes", {"INTCAD_LINUX_TAR_TARBALL_BYTES": str(int(readback["tarball_bytes"]) + 1)}),
            ("handoff digest", {"INTCAD_LINUX_TAR_HANDOFF_SHA256": base.sha(b"other")}),
            ("handoff bytes", {"INTCAD_LINUX_TAR_HANDOFF_BYTES": str(int(readback["handoff_bytes"]) + 1)}),
            ("admission id", {"ADMISSION_ARTIFACT_ID": str(UPLOAD_ARTIFACT + 1)}),
            ("admission digest", {"ADMISSION_ARCHIVE_SHA256": base.sha(b"other")}),
            ("release qualification", {"RELEASE_QUALIFICATION_SHA256": base.sha(b"other")}),
            ("release engine", {"RELEASE_ENGINE_REVISION": "d" * 40}),
            ("release source", {"RELEASE_SOURCE_REVISION": "d" * 40}),
            ("release lock", {"RELEASE_LOCK_SHA256": base.sha(b"other")}),
        )
        for index, (label, change) in enumerate(cases):
            with self.subTest(case=label):
                self.clear_fanout_work()
                output = self.directory / f"identity-{index}.txt"
                environment = self.intake_environment(
                    "flatpak", readback, output=output,
                ) | change
                status, values = self.intake(environment)
                self.assertEqual(status, 1)
                self.assertEqual(values, {})
                self.assertFalse(output.exists())

    def test_substituted_remote_bytes_are_refused_even_with_forged_metadata(self):
        stage_values, readback = self.authenticated_upload()
        forged_tar = b"synthetic substituted tar bytes\n"
        forged_handoff = Path(stage_values["handoff"]).read_bytes()
        from test_linux_tarball_workflow import zip_bytes

        forged_archive = zip_bytes({
            readback["tarball_name"]: forged_tar,
            "tar-handoff.json": forged_handoff,
        })
        forged = self.record(
            UPLOAD_ARTIFACT, consumer.TARBALL_ARTIFACT_NAME, forged_archive,
            run_id=RUN_ID, head_sha=WORKFLOW_SHA,
        )
        self.install_upload(forged, forged_archive)
        self.clear_fanout_work()
        output = self.directory / "substituted.txt"
        status, values = self.intake(
            self.intake_environment("arch", readback, output=output),
        )
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertFalse(output.exists())

    def test_release_admission_download_must_bind_the_same_remote_binding(self):
        _, readback = self.authenticated_upload()
        original = self.admission_zip
        original_record = self.artifacts[ADMISSION_ARTIFACT]
        changed = base.zip_bytes({
            "binding.json": b"{}",
            "admission.json": json.dumps(self.admission).encode(),
        })
        self.artifacts[ADMISSION_ARTIFACT] = self.record(
            ADMISSION_ARTIFACT, base.ADMISSION_NAME, changed,
            run_id=RUN_ID, head_sha=WORKFLOW_SHA,
        )
        self.install_reader()
        self.clear_fanout_work()
        status, values = self.intake(self.intake_environment("tar", readback))
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.artifacts[ADMISSION_ARTIFACT] = original_record
        self.admission_zip = original


class ConsumerTrackTests(FanoutFixture):
    def test_each_track_holds_with_a_distinct_truthful_blocker_after_verified_intake(self):
        _, readback = self.authenticated_upload()
        blockers = []
        for name in CONSUMERS:
            with self.subTest(consumer=name):
                self.clear_fanout_work()
                status, intake = self.intake(
                    self.intake_environment(name, readback),
                )
                self.assertEqual(status, 0)
                track_output = self.directory / f"track-{name}.txt"
                status, values, message = self.track(
                    self.track_environment(name, intake, output=track_output),
                )
                self.assertEqual(status, 78)
                self.assertEqual(values, {})
                self.assertFalse(track_output.exists())
                self.assertIn("BLOCKED", message)
                self.assertIn(name, message.lower())
                blockers.append(message)
                receipt = json.loads(Path(intake["receipt"]).read_text(encoding="utf-8"))
                acceptance_path = Path(intake["receipt"]).with_name(
                    consumer.ACCEPTANCE_NAME,
                )
                acceptance = json.loads(acceptance_path.read_text(encoding="utf-8"))
                self.assertEqual(acceptance["kind"], consumer.ACCEPTANCE_KIND)
                self.assertEqual(set(acceptance), consumer.ACCEPTANCE_FIELDS)
                self.assertEqual(acceptance["consumer"], name)
                self.assertEqual(acceptance["status"], "BLOCKED")
                self.assertIs(acceptance["qualified"], False)
                self.assertIs(acceptance["inputVerified"], True)
                self.assertEqual(acceptance["lifecycle"], "NOT_RUN")
                self.assertEqual(acceptance["package"], "NOT_RUN")
                self.assertEqual(
                    acceptance["notAccepted"],
                    ["install", "run", "update", "login", "agent"],
                )
                self.assertNotIn("packageSha256", acceptance)
                self.assertNotIn("evidence", acceptance)
                self.assertEqual(acceptance["bindingSha256"], receipt["bindingSha256"])
        self.assertEqual(len(set(blockers)), len(CONSUMERS))

    def test_track_refuses_changed_intake_bytes_without_an_acceptance_record(self):
        _, readback = self.authenticated_upload()
        status, intake = self.intake(self.intake_environment("tar", readback))
        self.assertEqual(status, 0)
        Path(intake["tarball"]).write_bytes(b"changed after intake\n")
        acceptance_path = Path(intake["receipt"]).with_name(
            consumer.ACCEPTANCE_NAME,
        )
        acceptance_path.unlink(missing_ok=True)
        status, values, _ = self.track(self.track_environment("tar", intake))
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertFalse(acceptance_path.exists())

    def test_track_refuses_unexpected_workspace_members(self):
        _, readback = self.authenticated_upload()
        status, intake = self.intake(self.intake_environment("arch", readback))
        self.assertEqual(status, 0)
        extra = Path(intake["tarball"]).with_name("unexpected.bin")
        extra.write_bytes(b"not part of the verified input\n")
        acceptance_path = Path(intake["receipt"]).with_name(
            consumer.ACCEPTANCE_NAME,
        )
        status, values, _ = self.track(self.track_environment("arch", intake))
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertFalse(acceptance_path.exists())

    def test_track_requires_the_private_intake_receipt(self):
        missing = self.directory / "missing-intake.json"
        status, values, _ = self.track(self.track_environment(
            "tar",
            {
                "receipt": str(missing),
                "receipt_sha256": base.sha(b"missing intake receipt"),
            },
        ))
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertFalse(missing.exists())

    def test_track_refuses_a_receipt_bound_to_another_release(self):
        _, readback = self.authenticated_upload()
        status, intake = self.intake(self.intake_environment("tar", readback))
        self.assertEqual(status, 0)
        acceptance_path = Path(intake["receipt"]).with_name(
            consumer.ACCEPTANCE_NAME,
        )
        other = base.sha(b"another release binding")
        cases = (
            (
                "both bindings",
                {
                    "RELEASE_BINDING_SHA256": other,
                    "INTCAD_LINUX_TAR_BINDING_SHA256": other,
                },
                "intake receipt binds another release",
            ),
            (
                "release only",
                {"RELEASE_BINDING_SHA256": other},
                "tar and release bindings differ",
            ),
            (
                "tar input only",
                {"INTCAD_LINUX_TAR_BINDING_SHA256": other},
                "tar and release bindings differ",
            ),
        )
        for label, change, reason in cases:
            with self.subTest(case=label):
                acceptance_path.unlink(missing_ok=True)
                status, values, message = self.track(
                    self.track_environment("tar", intake, **change),
                )
                self.assertEqual(status, 1)
                self.assertEqual(values, {})
                self.assertIn(reason, message)
                self.assertFalse(acceptance_path.exists())

    def test_track_refuses_a_substituted_intake_digest(self):
        _, readback = self.authenticated_upload()
        status, intake = self.intake(self.intake_environment("arch", readback))
        self.assertEqual(status, 0)
        acceptance_path = Path(intake["receipt"]).with_name(
            consumer.ACCEPTANCE_NAME,
        )
        environment = self.track_environment("arch", intake)
        environment["INTCAD_LINUX_TAR_INTAKE_SHA256"] = base.sha(
            b"substituted intake receipt",
        )
        status, values, message = self.track(environment)
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertIn("receipt digest does not match", message)
        self.assertFalse(acceptance_path.exists())

    def test_track_requires_the_emitted_intake_digest(self):
        _, readback = self.authenticated_upload()
        status, intake = self.intake(self.intake_environment("flatpak", readback))
        self.assertEqual(status, 0)
        acceptance_path = Path(intake["receipt"]).with_name(
            consumer.ACCEPTANCE_NAME,
        )
        environment = self.track_environment("flatpak", intake)
        environment.pop("INTCAD_LINUX_TAR_INTAKE_SHA256")
        status, values, message = self.track(environment)
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertIn("missing INTCAD_LINUX_TAR_INTAKE_SHA256", message)
        self.assertFalse(acceptance_path.exists())

    def test_self_consistent_forged_receipt_cannot_bind_another_release(self):
        _, readback = self.authenticated_upload()
        status, intake = self.intake(self.intake_environment("arch", readback))
        self.assertEqual(status, 0)
        receipt_path = Path(intake["receipt"])
        receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
        receipt["bindingSha256"] = base.sha(b"forged release binding")
        forged = (
            json.dumps(receipt, separators=(",", ":"), sort_keys=True) + "\n"
        ).encode()
        receipt_path.write_bytes(forged)
        acceptance_path = receipt_path.with_name(consumer.ACCEPTANCE_NAME)
        environment = self.track_environment("arch", intake)
        environment["INTCAD_LINUX_TAR_INTAKE_SHA256"] = base.sha(forged)
        status, values, message = self.track(environment)
        self.assertEqual(status, 1)
        self.assertEqual(values, {})
        self.assertIn("intake receipt binds another release", message)
        self.assertFalse(acceptance_path.exists())

    def test_track_refuses_a_missing_environment_binding(self):
        _, readback = self.authenticated_upload()
        status, intake = self.intake(self.intake_environment("tar", readback))
        self.assertEqual(status, 0)
        acceptance_path = Path(intake["receipt"]).with_name(
            consumer.ACCEPTANCE_NAME,
        )
        for name in ("RELEASE_BINDING_SHA256", "INTCAD_LINUX_TAR_BINDING_SHA256"):
            with self.subTest(binding=name):
                environment = self.track_environment("tar", intake)
                environment.pop(name)
                status, values, message = self.track(environment)
                self.assertEqual(status, 1)
                self.assertEqual(values, {})
                self.assertIn(f"missing {name}", message)
                self.assertFalse(acceptance_path.exists())

    def test_track_refuses_a_receipt_for_another_consumer(self):
        _, readback = self.authenticated_upload()
        status, intake = self.intake(self.intake_environment("arch", readback))
        self.assertEqual(status, 0)
        status, values, _ = self.track(self.track_environment("flatpak", intake))
        self.assertEqual(status, 1)
        self.assertEqual(values, {})


class JammyRealVerifierToConsumersTests(FanoutFixture):
    def require_jammy(self):
        import make_linux_tarball as producer

        if not all(
            Path(f"/usr/bin/{tool}").is_file()
            and base.sha(Path(f"/usr/bin/{tool}").read_bytes()) == digest
            for tool, digest in producer.JAMMY_TOOLS.items()
        ):
            real_tools.missing("requires the previously measured Jammy image")

    def test_real_tar_bytes_reach_all_three_consumers_unchanged(self):
        self.require_jammy()
        stage_values, readback = self.authenticated_upload(real_producer=True)
        original = Path(stage_values["tarball"]).read_bytes()
        results = {}
        for name in CONSUMERS:
            with self.subTest(consumer=name):
                self.clear_fanout_work()
                status, values = self.intake(
                    self.intake_environment(name, readback),
                )
                self.assertEqual(status, 0)
                self.assertEqual(Path(values["tarball"]).read_bytes(), original)
                receipt = json.loads(
                    Path(values["receipt"]).read_text(encoding="utf-8"),
                )
                self.assertEqual(receipt["tarball"]["sha256"], readback["tarball_sha256"])
                self.assertIs(receipt["qualified"], False)
                results[name] = (
                    values["archive_sha256"], values["tarball_sha256"],
                    values["handoff_sha256"],
                )
                status, _, message = self.track(
                    self.track_environment(name, values),
                )
                self.assertEqual(status, 78)
                self.assertIn("BLOCKED", message)
        self.assertEqual(len(set(results.values())), 1)
        self.assertEqual(results["tar"][0], readback["archive_sha256"])


class RegisteredFanoutWorkflowTests(unittest.TestCase):
    def test_three_independent_consumer_jobs_are_registered(self):
        expected = {
            "linux_tar": ["linux_tar_input", "release_admission"],
            "linux_arch": ["linux_tar_input", "release_admission",
                           "inputs_linux"],
            "linux_flatpak": ["linux_tar_input", "release_admission",
                              "inputs_flatpak"],
        }
        for job, dependencies in expected.items():
            with self.subTest(job=job):
                self.assertIn(job, JOBS)
                self.assertEqual(base.needs(job), dependencies)

    def test_consumers_depend_only_on_the_verified_tar_and_release_binding(self):
        def closure(job, seen=None):
            seen = set() if seen is None else seen
            for dependency in base.needs(job):
                if dependency not in seen:
                    seen.add(dependency)
                    closure(dependency, seen)
            return seen

        for job in ("linux_tar", "linux_arch", "linux_flatpak"):
            with self.subTest(job=job):
                found = closure(job)
                self.assertTrue({"windows", "macos", "linux_deb", "linux_rpm",
                                 "linux_appimage"}.isdisjoint(found))
                self.assertTrue(
                    {"linux_tar", "linux_arch", "linux_flatpak"}.isdisjoint(
                        found - {job}
                    )
                )
                self.assertNotIn("build", base.needs(job))
                self.assertNotIn("desktop_build_run.py", JOBS[job])
                for command in ("cargo ", "dpkg-deb", "rpmbuild", "appimagetool",
                                "makepkg", "flatpak-builder"):
                    self.assertNotIn(command, JOBS[job])

    def test_each_consumer_gate_uses_the_same_run_tar_readback_identity(self):
        for job in ("linux_tar", "linux_arch", "linux_flatpak"):
            with self.subTest(job=job):
                body = base.JOBS[job]
                for token in (
                    "needs.linux_tar_input.result == 'success'",
                    "needs.linux_tar_input.outputs.verified == 'true'",
                    "needs.linux_tar_input.outputs.run_id == github.run_id",
                    "needs.linux_tar_input.outputs.run_attempt == github.run_attempt",
                    "needs.linux_tar_input.outputs.workflow_sha == github.workflow_sha",
                    "needs.linux_tar_input.outputs.binding_sha256 == "
                    "needs.release_admission.outputs.binding_sha256",
                    "needs.release_admission.result == 'success'",
                    "needs.release_admission.outputs.approved == 'true'",
                    "needs.release_admission.outputs.run_id == github.run_id",
                    "needs.release_admission.outputs.run_attempt == github.run_attempt",
                    "needs.linux_tar_input.outputs.artifact_id != ''",
                    "needs.linux_tar_input.outputs.archive_sha256 != ''",
                    "needs.linux_tar_input.outputs.archive_bytes != ''",
                    "needs.linux_tar_input.outputs.tarball_name != ''",
                    "needs.linux_tar_input.outputs.tarball_sha256 != ''",
                    "needs.linux_tar_input.outputs.tarball_bytes != ''",
                    "needs.linux_tar_input.outputs.handoff_sha256 != ''",
                    "needs.linux_tar_input.outputs.handoff_bytes != ''",
                ):
                    with self.subTest(token=token):
                        self.assertIn(token, body)
                self.assertIn(
                    "github.workflow_ref == 'intgral-ai/intcad-client/.github/"
                    "workflows/desktop-release.yml@refs/heads/main'", body,
                )
                if job == "linux_arch":
                    self.assertIn(
                        "needs.inputs_linux.result == 'success'", body)
                    self.assertIn(
                        "needs.inputs_linux.outputs.pins != ''", body)
                if job == "linux_flatpak":
                    self.assertIn(
                        "needs.inputs_flatpak.result == 'success'", body)
                    self.assertIn(
                        "needs.inputs_flatpak.outputs.pins != ''", body)

    FANOUT_COMMON_PREFIX = (
        "!cancelled()",
        "(github.event_name == 'workflow_dispatch' || github.event_name == 'workflow_call')",
        "(github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main' || github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/desktop-rehearsal.yml@refs/heads/main')",
        "github.repository == 'intgral-ai/intcad-client'",
        "github.repository_id == '1472230509'",
        "github.ref == 'refs/heads/main'",
        "github.ref_protected",
        "github.actor_id == '61653609'",
        "github.run_attempt == '1'",
        "(inputs.lane == '' || inputs.lane == 'linux')",
        "needs.linux_tar_input.result == 'success'",
        "needs.release_admission.result == 'success'",
        "needs.linux_tar_input.outputs.verified == 'true'",
        "needs.release_admission.outputs.approved == 'true'",
        "needs.linux_tar_input.outputs.run_id == github.run_id",
        "needs.linux_tar_input.outputs.run_attempt == github.run_attempt",
        "needs.linux_tar_input.outputs.workflow_sha == github.workflow_sha",
        "needs.release_admission.outputs.run_id == github.run_id",
        "needs.release_admission.outputs.run_attempt == github.run_attempt",
        "needs.release_admission.outputs.workflow_sha == github.workflow_sha",
        "needs.linux_tar_input.outputs.binding_sha256 == needs.release_admission.outputs.binding_sha256",
        "needs.linux_tar_input.outputs.artifact_id != ''",
        "needs.linux_tar_input.outputs.archive_sha256 != ''",
        "needs.linux_tar_input.outputs.archive_bytes != ''",
        "needs.linux_tar_input.outputs.tarball_name != ''",
        "needs.linux_tar_input.outputs.tarball_sha256 != ''",
        "needs.linux_tar_input.outputs.tarball_bytes != ''",
        "needs.linux_tar_input.outputs.handoff_sha256 != ''",
        "needs.linux_tar_input.outputs.handoff_bytes != ''",
        "needs.release_admission.outputs.artifact_id != ''",
        "needs.release_admission.outputs.artifact_digest != ''",
    )

    def fanout_gate(self, inputs_name):
        return self.FANOUT_COMMON_PREFIX + (
            f"needs.{inputs_name}.result == 'success'",
            f"needs.{inputs_name}.outputs.pins != ''",
        )

    def test_arch_and_flatpak_have_no_environment_or_secrets_and_explicit_pins(self):
        for job, inputs_name in (("linux_arch", "inputs_linux"),
                                 ("linux_flatpak", "inputs_flatpak")):
            with self.subTest(job=job):
                body = JOBS[job]
                self.assertEqual(base.gate_conditions(job),
                                 self.fanout_gate(inputs_name))
                for forbidden in (
                    "environment:", "secrets.", "secrets[", "FORMAT_PIN_NAME",
                    "FORMAT_RUNTIME_PIN", "ENVIRONMENT_PIN",
                    "ENVIRONMENT_SECRET", "RUNTIME_PIN", "toJSON(needs)",
                ):
                    self.assertNotIn(forbidden, body)
                self.assertEqual(
                    body.count(f"needs.{inputs_name}.outputs.pins"), 2)
                for line in body.splitlines():
                    if f"needs.{inputs_name}.outputs.pins" in line:
                        self.assertTrue(
                            re.fullmatch(
                                r"\s+FORMAT_INPUT_PINS: "
                                rf"\$\{{\{{ needs\.{inputs_name}\.outputs\.pins \}}\}}",
                                line)
                            or re.fullmatch(
                                rf"\s+needs\.{inputs_name}\.outputs\.pins != ''(?: &&)?",
                                line),
                            line,
                        )
                kit = base.step_block(
                    job, "Acquire approved format tools by ID and hash")
                self.assertIn(
                    f"          FORMAT_INPUT_PINS: "
                    f"${{{{ needs.{inputs_name}.outputs.pins }}}}", kit)
                self.assertEqual(
                    kit.count(f"needs.{inputs_name}.outputs.pins"), 1)
                self.assertNotIn(
                    f"needs.{inputs_name}.outputs.pins",
                    kit.split("run:", 1)[1])
                self.assertIn(
                    "          FORMAT_ARTIFACT_TOKEN: ${{ github.token }}", kit)
                self.assertIn(
                    "          INTCAD_LINUX_TAR_GH_PATH: "
                    "${{ steps.provision_gh.outputs.path }}", kit)
                self.assertIn("linux_tarball_policy.json", kit)
                produce = base.step_block(
                    job, "Produce and verify from the same Linux tar")
                self.assertNotIn("github.token", produce)
                self.assertNotIn("FORMAT_INPUT_PINS", produce)
                self.assertEqual(
                    base.needs(job),
                    ["linux_tar_input", "release_admission", inputs_name])

    def test_flatpak_job_provisions_pinned_jammy_flatpak_prerequisites_before_build(self):
        body = JOBS["linux_flatpak"]
        provision = base.step_block(
            "linux_flatpak",
            "Provision and verify the pinned Jammy Flatpak prerequisites",
        )
        self.assertIn(
            "run: python3 -B control/.github/release-drafts/"
            "flatpak_inputs_workflow.py provision\n", provision)
        self.assertIn(
            "          INTCAD_PACKAGE_INPUTS_CONTROL: "
            "${{ github.workspace }}/control\n", provision)
        self.assertIn(
            "          INTCAD_PACKAGE_INPUTS_POLICY_ENABLED: \"true\"\n", provision)
        for forbidden in ("github.token", "secrets.", "secrets[", "GH_TOKEN",
                          "candidate", "steps.", "FORMAT_INPUT_PINS"):
            self.assertNotIn(forbidden, provision)
        produce = base.step_block(
            "linux_flatpak", "Produce and verify from the same Linux tar")
        self.assertLess(body.index(provision), body.index(produce))

    def test_flatpak_job_outlasts_its_command_limits_and_transfers(self):
        import re
        import linux_tar_formats as formats
        found = re.findall(r"\n    timeout-minutes: (\d+)\n", JOBS["linux_flatpak"])
        self.assertEqual(len(found), 1)
        # produce_flatpak: build-finish, build-export, rev-parse, init,
        # build-import-bundle and checkout, and build-bundle with its own limit.
        commands = 6 * formats.FLATPAK_COMMAND_TIMEOUT + formats.FLATPAK_BUNDLE_TIMEOUT
        # Twenty minutes for the downloads, the tarball install, the upload and
        # its readback (R1: the whole lane took 289 s on a 16-core host).
        self.assertGreaterEqual(int(found[0]) * 60, commands + 20 * 60)

    def test_consumer_gates_keep_all_conditions_with_one_if_each(self):
        for job in ("linux_tar", "linux_arch", "linux_flatpak"):
            with self.subTest(job=job):
                body = JOBS[job]
                self.assertEqual(body.count("    if: "), 1)

    def test_consumer_intake_binds_remote_output_identities_and_local_inputs(self):
        common = JOBS["linux_tar"].split("    env: &fanout_inputs\n", 1)[1].split(
            "    timeout-minutes: 15", 1,
        )[0]
        for job, name in (("linux_tar", "tar"), ("linux_arch", "arch"),
                          ("linux_flatpak", "flatpak")):
            with self.subTest(job=job):
                intake = base.step_block(job, "Acquire and verify the exact tar input by ID")
                self.assertIn(
                    f"          INTCAD_LINUX_TAR_CONSUMER: {name}", intake,
                )
                if job != "linux_tar":
                    self.assertIn("    env: *fanout_inputs", JOBS[job])
                for name, source in (
                    ("INTCAD_LINUX_TAR_ARTIFACT_ID", "needs.linux_tar_input.outputs.artifact_id"),
                    ("INTCAD_LINUX_TAR_ARCHIVE_SHA256", "needs.linux_tar_input.outputs.archive_sha256"),
                    ("INTCAD_LINUX_TAR_ARCHIVE_BYTES", "needs.linux_tar_input.outputs.archive_bytes"),
                    ("INTCAD_LINUX_TAR_TARBALL_NAME", "needs.linux_tar_input.outputs.tarball_name"),
                    ("INTCAD_LINUX_TAR_TARBALL_SHA256", "needs.linux_tar_input.outputs.tarball_sha256"),
                    ("INTCAD_LINUX_TAR_TARBALL_BYTES", "needs.linux_tar_input.outputs.tarball_bytes"),
                    ("INTCAD_LINUX_TAR_HANDOFF_SHA256", "needs.linux_tar_input.outputs.handoff_sha256"),
                    ("INTCAD_LINUX_TAR_HANDOFF_BYTES", "needs.linux_tar_input.outputs.handoff_bytes"),
                    ("INTCAD_LINUX_TAR_RUN_ID", "needs.linux_tar_input.outputs.run_id"),
                    ("INTCAD_LINUX_TAR_RUN_ATTEMPT", "needs.linux_tar_input.outputs.run_attempt"),
                    ("INTCAD_LINUX_TAR_WORKFLOW_SHA", "needs.linux_tar_input.outputs.workflow_sha"),
                    ("INTCAD_LINUX_TAR_BINDING_SHA256", "needs.linux_tar_input.outputs.binding_sha256"),
                    ("RELEASE_BINDING_SHA256", "needs.release_admission.outputs.binding_sha256"),
                    ("ADMISSION_ARTIFACT_ID", "needs.release_admission.outputs.artifact_id"),
                ):
                    with self.subTest(name=name):
                        self.assertIn(f"      {name}: ${{{{ {source} }}}}", common)
                self.assertIn(
                    "      ADMISSION_ARCHIVE_SHA256: ${{ format('sha256:{0}', "
                    "needs.release_admission.outputs.artifact_digest) }}",
                    common,
                )
                self.assertIn("INTCAD_LINUX_TAR_GH_TOKEN: ${{ github.token }}", intake)
                self.assertIn("linux_tarball_workflow.py intake", intake)

    def test_token_and_track_are_split_and_no_consumer_claims_success(self):
        for job in ("linux_tar", "linux_arch", "linux_flatpak"):
            with self.subTest(job=job):
                body = JOBS[job]
                self.assertEqual(body.count("INTCAD_LINUX_TAR_GH_TOKEN"), 1)
                self.assertEqual(body.count("github.token"), 1 if job == "linux_tar" else 3)
                progress = base.step_block(
                    job, "Provision the pinned official GitHub CLI",
                )
                self.assertNotIn("github.token", progress)
                intake = base.step_block(
                    job, "Acquire and verify the exact tar input by ID",
                )
                self.assertIn("github.token", intake)
                track = base.step_block(job, "Verify the installed tar offline" if job == "linux_tar"
                                        else "Produce and verify from the same Linux tar")
                for forbidden in ("github.token", "INTCAD_LINUX_TAR_GH_TOKEN",
                                  "INTCAD_LINUX_TAR_GH_PATH",
                                  "secrets.", "secrets["):
                    self.assertNotIn(forbidden, track)
                self.assertIn("linux_tarball_workflow.py smoke" if job == "linux_tar"
                              else "linux_tar_formats.py " + job[6:] + " build", track)
                if job == "linux_tar":
                    self.assertIn("smoke_verified: ${{ steps.smoke.outputs.smoke_verified }}", body)
                    # GitHub-hosted only: no self-hosted label, host mount or
                    # container can stand in for the measured runner image.
                    self.assertIn("    runs-on: ubuntu-22.04\n", body)
                    for forbidden in ("self-hosted", "intcad-tar-smoke-jammy-v1",
                                      "container:", " /control/"):
                        self.assertNotIn(forbidden, body)
                    # The control is a fixed file of the trusted control
                    # checkout, pinned by digest; never a candidate, artifact
                    # or step-output path.
                    self.assertIn(
                        "          INTCAD_LINUX_TAR_SMOKE_CONTROL: ${{ github.workspace }}"
                        "/control/.github/release-drafts/linux_tar_smoke_control.json\n",
                        track,
                    )
                    self.assertRegex(
                        track,
                        r"\n          INTCAD_LINUX_TAR_SMOKE_CONTROL_SHA256: sha256:[0-9a-f]{64}\n",
                    )
                    self.assertNotIn(
                        "87a28503491ae4623154b9ae15a6c229e47d99373ad91efbe8250730c91210a5",
                        body,
                    )
                    host = base.step_block(
                        job, "Provision the pinned sandbox and Jammy runtime libraries",
                    )
                    self.assertIn(
                        "run: python3 -B control/.github/release-drafts/"
                        "linux_tar_smoke_host.py provision\n",
                        host,
                    )
                    for forbidden in ("github.token", "secrets.", "secrets[",
                                      "GH_TOKEN",
                                      "candidate", "steps."):
                        self.assertNotIn(forbidden, host)
                    self.assertLess(body.index(host), body.index(intake))
                    self.assertEqual(body.count("sudo"), 0)
                else:
                    self.assertIn("verified: ${{ steps.readback.outputs.verified }}", body)
                    self.assertIn("FORMAT_PACKAGE_ID: ${{ steps.upload.outputs.artifact-id }}", body)
                    self.assertIn(
                        "needs: [linux_tar_input, release_admission, "
                        + ("inputs_linux]" if job == "linux_arch"
                           else "inputs_flatpak]"), body)
                    self.assertNotIn("cargo", body)
                for forbidden in ("qualified:", "eligible:", "evidence_sha256:"):
                    self.assertNotIn(forbidden, body)
                self.assertNotIn("environment:", body)
                for forbidden in ("secrets.", "secrets["):
                    self.assertNotIn(forbidden, body)
                self.assertEqual(
                    "linux_tarball_policy.json" in body, job != "linux_tar")

    def test_track_receives_and_checks_the_intake_receipt_digest(self):
        for job in ("linux_tar", "linux_arch", "linux_flatpak"):
            with self.subTest(job=job):
                track = base.step_block(job, "Verify the installed tar offline" if job == "linux_tar"
                                        else "Produce and verify from the same Linux tar")
                self.assertIn(
                    "INTCAD_LINUX_TAR_INTAKE: ${{ steps.intake.outputs.receipt }}",
                    track,
                )
                self.assertIn(
                    "INTCAD_LINUX_TAR_INTAKE_SHA256: "
                    "${{ steps.intake.outputs.receipt_sha256 }}",
                    track,
                )
                self.assertIn("linux_tarball_workflow.py smoke" if job == "linux_tar"
                              else "linux_tar_formats.py " + job[6:] + " build", track)

    def test_ordinary_dispatch_remains_independent_and_dormant_aggregate_is_untouched(self):
        top = WORKFLOW.read_text(encoding="utf-8").split("\njobs:\n", 1)[0]
        self.assertIn("  workflow_dispatch:\n", top)
        for job in ("linux_tar", "linux_arch", "linux_flatpak"):
            with self.subTest(job=job):
                gate = base.JOBS["linux_tar"]
                self.assertIn("github.event_name == 'workflow_dispatch'", gate)
                self.assertIn("github.event_name == 'workflow_call'", gate)
                self.assertIn("github.ref_protected", gate)
                self.assertIn("github.actor_id == '61653609'", gate)
                self.assertIn("github.run_attempt == '1'", gate)
        for job in ("linux_tar", "linux_arch", "linux_flatpak"):
            self.assertNotIn(job, base.JOBS.get("aggregate", ""))
        draft = DRAFT.read_text(encoding="utf-8")
        self.assertIn("\non:\n  workflow_call:\n", draft)
        self.assertNotIn("workflow_dispatch", draft)

    def test_tar_readback_exposes_the_authenticated_remote_output_facts(self):
        job = JOBS["linux_tar_input"]
        outputs = job.split("    outputs:\n", 1)[1].split("    steps:\n", 1)[0]
        for key in ("archive_sha256", "archive_bytes", "tarball_name",
                    "tarball_bytes", "handoff_sha256", "handoff_bytes"):
            with self.subTest(key=key):
                self.assertIn(
                    f"{key}: ${{{{ steps.readback.outputs.{key} }}}}", outputs,
                )
        self.assertIn(
            "workflow_sha: ${{ (needs.linux_build_payload.outputs.workflow_sha"
            " || needs.reuse_payloads.outputs.linux_workflow_sha) }}",
            outputs,
        )


if __name__ == "__main__":
    unittest.main(verbosity=2)
