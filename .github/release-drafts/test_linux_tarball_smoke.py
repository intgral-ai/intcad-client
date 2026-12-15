"""Offline contract for the bounded tar install and installed-binary smoke.

Every fixture is synthetic bytes in a private temporary directory. The tests do
not build a candidate, run a package recipe, read a credential, use a network or
claim GUI/login/Agent/update/recovery acceptance. A pinned fake runner is the
only execution boundary; the archive itself is staged by the real intake and,
on the measured Jammy image, by the real strict tar producer.
"""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tarfile
import time
import unittest
from unittest.mock import patch

import linux_build_payload as payload
import linux_tarball_workflow as consumer
import make_linux_tarball as producer
import real_tools
import test_linux_fanout_consumers as fanout
import test_linux_tarball_workflow as base


SHA = base.sha
encode = base.encode
DRAFTS = Path(__file__).resolve().parent


HOST = {
    "label": "ubuntu-22.04", "environment": "github-hosted",
    "imageOs": "ubuntu22", "imageVersion": "20261201.1.0",
}


def read_output(path):
    values = {}
    candidate = Path(path) if path else None
    if candidate is not None and candidate.is_file():
        for line in candidate.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            values[key] = value
    return values


class SmokeFixture(fanout.FanoutFixture):
    TAR_ROOT = f"intcad-{payload.PRODUCT_VERSION}-linux-x86_64"

    def setUp(self):
        super().setUp()
        self.tar_override = None
        self.runner_log = self.directory / "runner.log"
        # A stand-in for the trusted control checkout at the workflow SHA.
        self.control_root = (self.directory / "control").resolve()
        (self.control_root / ".git").mkdir(parents=True)
        (self.control_root / ".git/HEAD").write_text(
            base.WORKFLOW_SHA + "\n", encoding="ascii",
        )
        (self.control_root / ".github/release-drafts").mkdir(parents=True)

    def fanout_work(self):
        return self.root / f"{consumer.FANOUT_WORK_PREFIX}-tar"

    def evidence_path(self):
        return self.fanout_work() / "smoke-evidence.json"

    def smoke_root(self):
        return self.root / consumer.SMOKE_NAME

    def clean_smoke_paths(self):
        shutil.rmtree(self.root / consumer.INSTALL_NAME, ignore_errors=True)
        shutil.rmtree(self.smoke_root(), ignore_errors=True)
        shutil.rmtree(self.fanout_work() / "smoke", ignore_errors=True)
        self.evidence_path().unlink(missing_ok=True)
        (self.directory / "smoke.txt").unlink(missing_ok=True)

    def tar_bytes(self, *, root=None, files=None, dirs=None, extra=()):
        root = self.TAR_ROOT if root is None else root
        if files is None:
            files = {
                f"{root}/bin/intcad": (self.binaries["intcad"], 0o755),
                f"{root}/bin/intcad-cli": (self.binaries["intcad-cli"], 0o755),
                f"{root}/lib/intcad/mastra-agent/agent.json": (
                    b'{"fixture":"agent"}\n', 0o644,
                ),
                f"{root}/share/doc/intcad/NOTICE": (b"fixture notice\n", 0o644),
            }
        if dirs is None:
            dirs = [
                root,
                f"{root}/bin",
                f"{root}/lib",
                f"{root}/lib/intcad",
                f"{root}/lib/intcad/mastra-agent",
                f"{root}/share",
                f"{root}/share/doc",
                f"{root}/share/doc/intcad",
            ]
        stream = io.BytesIO()
        with tarfile.open(
                fileobj=stream, mode="w:gz", format=tarfile.GNU_FORMAT,
        ) as archive:
            for directory in dirs:
                info = tarfile.TarInfo(directory)
                info.type = tarfile.DIRTYPE
                info.mode = 0o755
                info.uid = info.gid = info.mtime = 0
                info.size = 0
                archive.addfile(info)
            for name, spec in files.items():
                content, mode = spec[0], spec[1]
                uid = spec[2] if len(spec) > 2 else 0
                gid = spec[3] if len(spec) > 3 else 0
                mtime = spec[4] if len(spec) > 4 else 0
                info = tarfile.TarInfo(name)
                info.type = tarfile.REGTYPE
                info.mode = mode
                info.uid, info.gid, info.mtime = uid, gid, mtime
                info.size = len(content)
                archive.addfile(info, io.BytesIO(content))
            for info, content in extra:
                archive.addfile(info, None if content is None else io.BytesIO(content))
        return stream.getvalue()

    def member(self, name, type_, *, mode=0o755, linkname="", content=b""):
        info = tarfile.TarInfo(name)
        info.type = type_
        info.mode = mode
        info.linkname = linkname
        info.uid = info.gid = info.mtime = 0
        info.size = 0 if type_ != tarfile.REGTYPE else len(content)
        return info, content

    def fake_stage(self):
        tar = self.tar_override if self.tar_override is not None else self.tar_bytes()

        def produce(**kwargs):
            output = kwargs["output"]
            output.mkdir()
            binding = json.loads(
                kwargs["expected_binding"].read_text(encoding="utf-8"),
            )
            name = f"intcad-{binding['version']}-linux-x86_64.tar.gz"
            tarball = output / name
            tarball.write_bytes(tar)
            handoff = output / "tar-handoff.json"
            handoff.write_text(json.dumps({
                "schemaVersion": 1,
                "kind": "intcad-client-linux-tarball-handoff",
                "binding": binding,
                "tarball": {"name": name, "sha256": SHA(tar)},
            }, sort_keys=True) + "\n", encoding="utf-8")
            return tarball, handoff

        environment, acquisition = self.successful_acquisition()
        with patch.object(
                producer, "produce_from_verified_payload", side_effect=produce,
        ):
            status, values = self.stage(self.stage_environment(acquisition))
        self.assertEqual(status, 0)
        return values

    def authenticated_upload(self, *, real_producer=False):
        if real_producer:
            return super().authenticated_upload(real_producer=True)
        stage_values = self.fake_stage()
        record, archive = self.make_upload(stage_values)
        self.install_upload(record, archive)
        status, readback = self.readback(
            self.readback_environment(stage_values, record),
        )
        self.assertEqual(status, 0)
        return stage_values, readback

    def intake_tar(self):
        _, readback = self.authenticated_upload()
        status, values = self.intake(self.intake_environment("tar", readback))
        self.assertEqual(status, 0)
        return values

    def make_runner(
            self, *, desktop_version=None, cli_version=None, save_volume=6000,
            reopen_volume=6000, exit_code=0, mutate_root=False, sleep=0,
            omit_reopen=False, stale_outputs=(), flood_stdout=False,
            flood_forever=False, spawn_orphan_marker=None, model_symlink=False,
            model_size=None, mutate_model_on_eval=False,
    ):
        self.runner_log.write_text("", encoding="utf-8")
        desktop_version = desktop_version or f"intcad {payload.PRODUCT_VERSION}"
        cli_version = cli_version or f"intcad-cli {payload.PRODUCT_VERSION}"
        orphan_code = (
            "import pathlib,time; time.sleep(0.6); "
            f"pathlib.Path({spawn_orphan_marker!r}).write_text('orphan')"
        ) if spawn_orphan_marker else ""
        script = f"""#!{sys.executable}
import hashlib, json, os, pathlib, subprocess, sys, time
log = pathlib.Path({str(self.runner_log)!r})
args = sys.argv[1:]
root = pathlib.Path(args[args.index("--root") + 1])
work = pathlib.Path(args[args.index("--work") + 1])
command = args[args.index("--") + 1:]
record = {{
    "runner": sys.argv[0],
    "argv": args,
    "cwd": os.getcwd(),
    "env": dict(os.environ),
    "binary": command[0],
    "binary_sha256": hashlib.sha256((root / command[0]).read_bytes()).hexdigest(),
}}
with log.open("a", encoding="utf-8") as stream:
    stream.write(json.dumps(record, sort_keys=True) + "\\n")
if {exit_code!r}:
    sys.exit({exit_code!r})
if {sleep!r}:
    time.sleep({sleep!r})
if {mutate_root!r}:
    (root / "bin/intcad").write_bytes(b"changed by fake runner\\n")
if command[0] == "bin/intcad":
    for name in {stale_outputs!r}:
        (work.parent / "work" / name).write_bytes(b"stale output\\n")
    if {spawn_orphan_marker!r}:
        subprocess.Popen([sys.executable, "-c", {orphan_code!r}])
        time.sleep(5)
    if {flood_forever!r}:
        while True:
            sys.stdout.write("x" * 4096)
            sys.stdout.flush()
            time.sleep(0.01)
    if {flood_stdout!r}:
        sys.stdout.write("x" * 4096)
        sys.stdout.flush()
        sys.exit(0)
    print({desktop_version!r})
elif command[0] == "bin/intcad-cli":
    if command[1:] == ["--version"]:
        print({cli_version!r})
    elif command[1:2] == ["run"]:
        if {model_symlink!r}:
            target = work / "model-target"
            target.write_bytes(b"fixture model\\n")
            (work / "part.solidcraft").symlink_to(target.name)
        elif {model_size!r} is not None:
            (work / "part.solidcraft").write_bytes(b"x" * {model_size!r})
        else:
            (work / "part.solidcraft").write_bytes(b"fixture model\\n")
        (work / "first.json").write_text(json.dumps({{
            "body_count": 1,
            "bodies": [{{"closed": True, "volume_mm3": {save_volume}}}],
        }}))
    elif command[1:2] == ["eval"]:
        if {mutate_model_on_eval!r}:
            (work / "part.solidcraft").write_bytes(b"changed during eval\\n")
        if not {omit_reopen!r}:
            (work / "reopened.json").write_text(json.dumps({{
                "body_count": 1,
                "bodies": [{{"closed": True, "volume_mm3": {reopen_volume}}}],
            }}))
    else:
        sys.exit(3)
else:
    sys.exit(3)
"""
        path = self.control_root / ".github/release-drafts/fake-runner"
        path.write_text(script, encoding="utf-8")
        path.chmod(0o700)
        return path

    def write_control(
            self, runner, *, target=None, protocol=1, runner_record=None,
            schema=None,
    ):
        document = {
            "schemaVersion": 2 if schema is None else schema,
            "kind": consumer.SMOKE_CONTROL_KIND,
            "target": payload.TARGET if target is None else target,
            "runnerProtocol": protocol,
            "runner": runner_record or {
                "path": self.relative(runner),
                "sha256": SHA(runner.read_bytes()),
                "bytes": runner.stat().st_size,
            },
        }
        raw = encode(document)
        path = self.control_root / consumer.SMOKE_CONTROL_RELATIVE
        path.unlink(missing_ok=True)
        path.write_bytes(raw)
        return path, raw

    def relative(self, path):
        return path.relative_to(self.control_root).as_posix()

    def smoke_environment(self, intake, control, control_raw, **changes):
        environment = {
            "INTCAD_LINUX_TAR_CONSUMER": "tar",
            "INTCAD_LINUX_TAR_INTAKE": intake["receipt"],
            "INTCAD_LINUX_TAR_INTAKE_SHA256": intake["receipt_sha256"],
            "RELEASE_BINDING_SHA256": self.admission["bindingSha256"],
            "INTCAD_LINUX_TAR_BINDING_SHA256": self.admission["bindingSha256"],
            "INTCAD_LINUX_TAR_SMOKE_CONTROL": str(control),
            "INTCAD_LINUX_TAR_SMOKE_CONTROL_SHA256": SHA(control_raw),
            "INTCAD_LINUX_TAR_INSTALL_ROOT": str(
                self.root / consumer.INSTALL_NAME,
            ),
            "INTCAD_LINUX_TAR_OUTPUT": str(self.directory / "smoke.txt"),
            "RUNNER_TEMP": str(self.root),
            "GITHUB_RUN_ID": str(base.RUN_ID),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": base.WORKFLOW_SHA,
            "GITHUB_REPOSITORY": payload.REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(base.REPOSITORY_ID),
        }
        environment.update(changes)
        return environment

    def smoke(self, environment):
        stdout, stderr = io.StringIO(), io.StringIO()
        with patch.dict(os.environ, environment, clear=True), \
                patch.object(consumer, "CONTROL_ROOT", self.control_root), \
                patch.object(
                    consumer.smoke_host, "facts",
                    side_effect=self.host_facts,
                ), \
                redirect_stdout(stdout), redirect_stderr(stderr):
            status = consumer.main(["smoke"])
        return (
            status,
            read_output(environment["INTCAD_LINUX_TAR_OUTPUT"]),
            stdout.getvalue() + stderr.getvalue(),
        )

    def host_facts(self, _environ):
        return dict(HOST)

    def runner_records(self):
        if not self.runner_log.exists():
            return []
        return [
            json.loads(line)
            for line in self.runner_log.read_text(encoding="utf-8").splitlines()
        ]

    def assert_no_evidence(self, environment):
        self.assertEqual(
            read_output(environment["INTCAD_LINUX_TAR_OUTPUT"]), {},
        )
        self.assertFalse(
            Path(environment["INTCAD_LINUX_TAR_OUTPUT"]).exists(),
        )
        self.assertFalse(self.evidence_path().exists())


class RepackagingInputTests(SmokeFixture):
    def test_arch_and_flatpak_materialize_the_same_tar_and_refuse_tampering(self):
        import linux_tar_formats as formats
        _, readback = self.authenticated_upload()
        identities = []
        for name in ("arch", "flatpak"):
            status, values = self.intake(self.intake_environment(name, readback))
            self.assertEqual(status, 0)
            env = self.track_environment(name, values)
            with patch.object(formats.subprocess, "run", side_effect=AssertionError("no compile")):
                receipt, files = formats.stage_for_format(name, env, self.root / f"stage-{name}")
                identities.append((receipt["artifact"]["id"], receipt["tarball"]["sha256"], files))
                tarball = Path(values["tarball"])
                raw = tarball.read_bytes()
                tarball.write_bytes(raw[:-1] + bytes([raw[-1] ^ 1]))
                with self.assertRaisesRegex(consumer.Refused, "tarball changed"):
                    formats.stage_for_format(name, env, self.root / f"changed-{name}")
        self.assertEqual(*identities)


class SmokeSuccessTests(SmokeFixture):
    def test_installs_exact_bytes_and_runs_version_and_save_reopen(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        status, values, text = self.smoke(environment)
        self.assertEqual(status, 0, text)
        self.assertEqual(text.strip(), consumer.SMOKE)
        self.assertEqual(values["install_verified"], "true")
        self.assertEqual(values["smoke_verified"], "true")
        self.assertEqual(values["qualified"], "false")
        self.assertEqual(values["lifecycle"], "PARTIAL")
        self.assertEqual(values["product_acceptance"], "NOT_RUN")

        install_root = Path(environment["INTCAD_LINUX_TAR_INSTALL_ROOT"])
        self.assertEqual(
            (install_root / "bin/intcad").read_bytes(), self.binaries["intcad"],
        )
        self.assertEqual(
            (install_root / "bin/intcad-cli").read_bytes(),
            self.binaries["intcad-cli"],
        )
        self.assertEqual((install_root / "bin/intcad").stat().st_mode & 0o777, 0o755)

        evidence = json.loads(
            Path(values["evidence"]).read_text(encoding="utf-8"),
        )
        self.assertEqual(evidence["kind"], consumer.SMOKE_EVIDENCE_KIND)
        self.assertIs(evidence["inputVerified"], True)
        self.assertIs(evidence["qualified"], False)
        self.assertEqual(evidence["lifecycle"], "PARTIAL")
        self.assertEqual(evidence["productAcceptance"], "NOT_RUN")
        self.assertEqual(evidence["controlSha256"], SHA(raw))
        self.assertEqual(evidence["host"], HOST)
        self.assertEqual(evidence["runner"]["path"], self.relative(runner))
        self.assertEqual(evidence["tarball"]["sha256"], intake["tarball_sha256"])
        self.assertEqual(evidence["runId"], base.RUN_ID)
        self.assertEqual(evidence["runAttempt"], 1)
        self.assertEqual(evidence["workflowSha"], base.WORKFLOW_SHA)
        self.assertEqual(evidence["install"]["files"], 4)
        self.assertEqual(evidence["install"]["directories"], 7)
        self.assertEqual(evidence["install"]["root"], self.TAR_ROOT)
        self.assertEqual(
            [check["id"] for check in evidence["checks"]],
            ["desktop-version", "cli-version", "cli-save-reopen"],
        )
        self.assertTrue(all(check["status"] == "PASS" for check in evidence["checks"]))
        self.assertEqual(evidence["notRun"], list(consumer.SMOKE_NOT_RUN))
        for forbidden in ("package", "eligible", "accepted", "complete"):
            self.assertNotIn(forbidden, json.dumps(evidence).lower())

    def test_runner_commands_are_bounded_and_isolated(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        real_popen = consumer.subprocess.Popen
        calls = []

        def capture(*args, **kwargs):
            calls.append((args, kwargs))
            return real_popen(*args, **kwargs)

        with patch.object(consumer.subprocess, "Popen", side_effect=capture):
            status, _, text = self.smoke(environment)
        self.assertEqual(status, 0, text)
        self.assertEqual(len(calls), 4)
        for args, kwargs in calls:
            command = args[0]
            self.assertIsInstance(command, list)
            self.assertTrue(command[0].startswith(
                str(self.smoke_root() / "runner"),
            ))
            self.assertFalse(kwargs.get("shell", False))
            self.assertIs(kwargs["stdin"], subprocess.DEVNULL)
            self.assertIs(kwargs["stdout"], subprocess.PIPE)
            self.assertIs(kwargs["stderr"], subprocess.DEVNULL)
            self.assertIs(kwargs["start_new_session"], True)

        records = [
            json.loads(line)
            for line in self.runner_log.read_text(encoding="utf-8").splitlines()
        ]
        self.assertEqual(
            [record["binary"] for record in records],
            ["bin/intcad", "bin/intcad-cli", "bin/intcad-cli", "bin/intcad-cli"],
        )
        self.assertEqual(
            records[0]["binary_sha256"],
            hashlib.sha256(self.binaries["intcad"]).hexdigest(),
        )
        self.assertEqual(
            records[1]["binary_sha256"],
            hashlib.sha256(self.binaries["intcad-cli"]).hexdigest(),
        )
        version_work = str(self.smoke_root() / "version-work")
        save_work = str(self.smoke_root() / "work")
        self.assertEqual(records[0]["cwd"], version_work)
        self.assertEqual(records[1]["cwd"], version_work)
        self.assertEqual(records[2]["cwd"], save_work)
        self.assertEqual(records[3]["cwd"], save_work)
        for name in ("first.json", "part.solidcraft", "reopened.json"):
            self.assertFalse((self.smoke_root() / "version-work" / name).exists())
        for record in records:
            self.assertEqual(record["argv"][0:2], ["--protocol", "1"])
            self.assertIn("--root", record["argv"])
            self.assertIn("--work", record["argv"])
            self.assertEqual(
                set(record["env"]), {"PATH", "HOME", "TMPDIR", "LANG"},
            )
            self.assertEqual(
                record["env"]["HOME"], record["cwd"] + "/home",
            )
            self.assertEqual(
                record["env"]["TMPDIR"], record["cwd"] + "/tmp",
            )
            for credential in (
                "INTCAD_LINUX_TAR_GH_TOKEN", "INTCAD_LINUX_TAR_GH_PATH",
                "GH_TOKEN", "GITHUB_TOKEN", "ACTIONS_RUNTIME_TOKEN",
                "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY",
                "AWS_SESSION_TOKEN",
            ):
                self.assertNotIn(credential, record["env"])

    def test_runner_cannot_mutate_the_installed_tree(self):
        intake = self.intake_tar()
        runner = self.make_runner(mutate_root=True)
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        status, values, text = self.smoke(environment)
        self.assertEqual(status, 1)
        self.assertIn("refused", text.lower())
        self.assert_no_evidence(environment)


class SmokeOutputTests(SmokeFixture):
    def test_output_path_is_validated_before_runner_or_install(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        existing = self.directory / "existing.txt"
        cases = (
            ("missing", {"INTCAD_LINUX_TAR_OUTPUT": ""}),
            ("relative", {"INTCAD_LINUX_TAR_OUTPUT": "smoke.txt"}),
            ("missing parent", {
                "INTCAD_LINUX_TAR_OUTPUT": str(
                    self.directory / "missing" / "smoke.txt",
                ),
            }),
            ("directory", {"INTCAD_LINUX_TAR_OUTPUT": str(self.directory)}),
            ("existing", {"INTCAD_LINUX_TAR_OUTPUT": str(existing)}),
        )
        for name, changes in cases:
            with self.subTest(case=name):
                self.clean_smoke_paths()
                existing.unlink(missing_ok=True)
                if name == "existing":
                    existing.write_text("stale output\n", encoding="utf-8")
                environment = self.smoke_environment(intake, control, raw)
                environment.update(changes)
                status, _, text = self.smoke(environment)
                self.assertEqual(status, 1, text)
                self.assertEqual(self.runner_records(), [])
                self.assertFalse((self.root / consumer.INSTALL_NAME).exists())
                self.assertFalse(self.evidence_path().exists())
                if name not in ("existing", "missing", "directory"):
                    self.assertFalse(Path(
                        environment["INTCAD_LINUX_TAR_OUTPUT"],
                    ).exists())
        existing.unlink(missing_ok=True)

    def test_output_write_failure_removes_pass_evidence(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        def partial_write(environ, _values):
            Path(environ["INTCAD_LINUX_TAR_OUTPUT"]).write_text(
                "smoke_verified=true\n", encoding="utf-8",
            )
            raise OSError("synthetic failure after writing")

        with patch.object(consumer, "_write_output", side_effect=partial_write):
            status, _, text = self.smoke(environment)
        self.assertEqual(status, 1, text)
        self.assertFalse(Path(environment["INTCAD_LINUX_TAR_OUTPUT"]).exists())
        self.assertFalse(self.evidence_path().exists())

    def test_evidence_write_failure_leaves_no_pass_evidence(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        real = consumer._write_private

        def fail_evidence(path, content):
            if Path(path).name == consumer.SMOKE_EVIDENCE_NAME:
                raise consumer.Refused("synthetic evidence failure")
            return real(path, content)

        with patch.object(consumer, "_write_private", side_effect=fail_evidence):
            status, _, text = self.smoke(environment)
        self.assertEqual(status, 1, text)
        self.assertFalse(Path(environment["INTCAD_LINUX_TAR_OUTPUT"]).exists())
        self.assertFalse(self.evidence_path().exists())


class SmokeStaleOutputTests(SmokeFixture):
    def test_stale_save_or_reopen_outputs_are_refused_at_the_operation_boundary(self):
        intake = self.intake_tar()
        for name in ("first.json", "part.solidcraft", "reopened.json"):
            with self.subTest(stale=name):
                self.clean_smoke_paths()
                runner = self.make_runner(stale_outputs=(name,))
                control, raw = self.write_control(runner)
                environment = self.smoke_environment(intake, control, raw)
                status, _, text = self.smoke(environment)
                self.assertEqual(status, 1, text)
                self.assertIn("refused", text.lower())
                self.assert_no_evidence(environment)
                binaries = [
                    record["binary"] for record in self.runner_records()
                ]
                if name == "reopened.json":
                    self.assertEqual(binaries, [
                        "bin/intcad", "bin/intcad-cli", "bin/intcad-cli",
                    ])
                else:
                    self.assertEqual(binaries, [
                        "bin/intcad", "bin/intcad-cli",
                    ])

    def test_symlinked_or_mutated_model_is_refused(self):
        intake = self.intake_tar()
        cases = (
            ("symlink", dict(model_symlink=True)),
            ("mutated during reopen", dict(mutate_model_on_eval=True)),
        )
        for name, options in cases:
            with self.subTest(case=name):
                self.clean_smoke_paths()
                runner = self.make_runner(**options)
                control, raw = self.write_control(runner)
                environment = self.smoke_environment(intake, control, raw)
                status, _, text = self.smoke(environment)
                self.assertEqual(status, 1, text)
                self.assertIn("refused", text.lower())
                self.assert_no_evidence(environment)

    def test_model_larger_than_the_bounded_limit_is_refused(self):
        intake = self.intake_tar()
        runner = self.make_runner(model_size=20)
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        with patch.object(consumer, "MAX_CLI_MODEL_BYTES", 10):
            status, _, text = self.smoke(environment)
        self.assertEqual(status, 1, text)
        self.assert_no_evidence(environment)


class SmokeRuntimeBoundaryTests(SmokeFixture):
    def test_private_intake_remains_private_while_runtime_is_traversable(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        status, _, text = self.smoke(environment)
        self.assertEqual(status, 0, text)

        work = self.fanout_work()
        self.assertEqual(stat.S_IMODE(work.stat().st_mode), 0o700)
        smoke_root = self.smoke_root()
        self.assertTrue(smoke_root.is_dir())
        self.assertFalse(consumer._beneath(smoke_root, work))
        self.assertEqual(stat.S_IMODE(smoke_root.stat().st_mode), 0o755)
        for name in ("work", "version-work"):
            with self.subTest(directory=name):
                self.assertEqual(
                    stat.S_IMODE((smoke_root / name).stat().st_mode), 0o777,
                )
                for scratch in ("home", "tmp"):
                    self.assertEqual(
                        stat.S_IMODE(
                            (smoke_root / name / scratch).stat().st_mode,
                        ),
                        0o777,
                    )
        self.assertEqual(stat.S_IMODE(work.stat().st_mode), 0o700)
        self.assertTrue((smoke_root / "runner").is_file())
        self.assertFalse((work / "runner").exists())

    def test_stdout_bound_is_enforced_while_reading(self):
        intake = self.intake_tar()
        runner = self.make_runner(flood_forever=True)
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        started = time.monotonic()
        with patch.object(consumer, "MAX_VERSION_OUTPUT", 64), \
                patch.object(consumer, "SMOKE_TIMEOUT", 1.0):
            status, _, text = self.smoke(environment)
        elapsed = time.monotonic() - started
        self.assertEqual(status, 1, text)
        self.assertLess(elapsed, 0.5)
        self.assert_no_evidence(environment)

    def test_timeout_cleans_up_the_runner_process_group(self):
        intake = self.intake_tar()
        marker = self.directory / "orphan-marker"
        runner = self.make_runner(spawn_orphan_marker=str(marker))
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        with patch.object(consumer, "SMOKE_TIMEOUT", 0.1):
            status, _, text = self.smoke(environment)
        self.assertEqual(status, 1, text)
        time.sleep(0.8)
        self.assertFalse(marker.exists())
        self.assert_no_evidence(environment)


class SmokeRefusalTests(SmokeFixture):
    def test_missing_or_wrong_local_invocation_inputs_are_refused_before_install(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        cases = (
            ("missing control", {"INTCAD_LINUX_TAR_SMOKE_CONTROL": ""}),
            ("control digest", {
                "INTCAD_LINUX_TAR_SMOKE_CONTROL_SHA256": SHA(b"other control"),
            }),
            ("missing install root", {"INTCAD_LINUX_TAR_INSTALL_ROOT": ""}),
            ("ambient install root", {
                "INTCAD_LINUX_TAR_INSTALL_ROOT": str(
                    self.directory / consumer.INSTALL_NAME,
                ),
            }),
            ("wrong consumer", {"INTCAD_LINUX_TAR_CONSUMER": "arch"}),
            ("remote token", {"GITHUB_TOKEN": "synthetic-token"}),
            ("remote reader", {
                "INTCAD_LINUX_TAR_GH_PATH": str(self.reader),
            }),
        )
        for name, changes in cases:
            with self.subTest(case=name):
                self.clean_smoke_paths()
                environment = self.smoke_environment(intake, control, raw)
                environment.update(changes)
                status, _, text = self.smoke(environment)
                self.assertEqual(status, 1, text)
                self.assertIn("refused", text.lower())
                self.assert_no_evidence(environment)
                self.assertFalse(
                    (self.root / consumer.INSTALL_NAME).exists(),
                )

        self.clean_smoke_paths()
        (self.root / consumer.INSTALL_NAME).mkdir()
        environment = self.smoke_environment(intake, control, raw)
        status, _, text = self.smoke(environment)
        self.assertEqual(status, 1, text)
        self.assert_no_evidence(environment)
        shutil.rmtree(self.root / consumer.INSTALL_NAME)

    def refused(self, environment):
        status, _, text = self.smoke(environment)
        self.assertEqual(status, 1, text)
        self.assertIn("refused", text.lower())
        self.assert_no_evidence(environment)
        self.assertFalse((self.root / consumer.INSTALL_NAME).exists())
        self.assertEqual(self.runner_records(), [])
        return text

    def test_control_is_read_only_from_the_trusted_control_checkout(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)

        # The same bytes and digest anywhere else are not the control.
        outside = self.directory / "smoke-control.json"
        outside.write_bytes(raw)
        other = self.control_root / ".github/release-drafts/other-control.json"
        other.write_bytes(raw)
        candidate = self.directory / "candidate" / consumer.SMOKE_CONTROL_RELATIVE
        candidate.parent.mkdir(parents=True)
        candidate.write_bytes(raw)
        for name, path in (
                ("outside the checkout", outside),
                ("another checkout", candidate),
                ("another control file", other),
                ("traversal", self.control_root / ".." / "smoke-control.json"),
                ("relative", Path(consumer.SMOKE_CONTROL_RELATIVE)),
        ):
            with self.subTest(case=name):
                self.clean_smoke_paths()
                text = self.refused(self.smoke_environment(intake, path, raw))
                self.assertIn("control", text)

        self.clean_smoke_paths()
        control.unlink()
        self.refused(self.smoke_environment(intake, control, raw))

        self.clean_smoke_paths()
        control.symlink_to(outside)
        self.refused(self.smoke_environment(intake, control, raw))
        control.unlink()

        self.clean_smoke_paths()
        control, raw = self.write_control(runner)
        text = self.refused(self.smoke_environment(
            intake, control, raw,
            INTCAD_LINUX_TAR_SMOKE_CONTROL_SHA256=SHA(b"other control"),
        ))
        self.assertIn("smoke control digest mismatch", text)

    def test_control_checkout_must_be_at_the_workflow_revision(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        head = self.control_root / ".git/HEAD"
        for name, content in (
                ("other commit", "f" * 40 + "\n"),
                ("branch", "ref: refs/heads/main\n"),
                ("no newline", base.WORKFLOW_SHA),
        ):
            with self.subTest(case=name):
                self.clean_smoke_paths()
                head.write_text(content, encoding="ascii")
                text = self.refused(self.smoke_environment(intake, control, raw))
                self.assertIn("workflow revision", text)
        self.clean_smoke_paths()
        head.unlink()
        self.refused(self.smoke_environment(intake, control, raw))

        # A link to a correct HEAD or to a whole correct .git is still refused:
        # the revision must be this checkout's own.
        real = self.directory / "other-git"
        real.mkdir()
        (real / "HEAD").write_text(base.WORKFLOW_SHA + "\n", encoding="ascii")
        self.clean_smoke_paths()
        head.symlink_to(real / "HEAD")
        text = self.refused(self.smoke_environment(intake, control, raw))
        self.assertIn("control checkout revision", text)
        head.unlink()
        self.clean_smoke_paths()
        head.parent.rmdir()
        head.parent.symlink_to(real, target_is_directory=True)
        text = self.refused(self.smoke_environment(intake, control, raw))
        self.assertIn("control checkout revision", text)
        head.parent.unlink()
        # A worktree-style .git file is not a checkout directory either.
        self.clean_smoke_paths()
        head.parent.write_text("gitdir: " + str(real) + "\n", encoding="ascii")
        text = self.refused(self.smoke_environment(intake, control, raw))
        self.assertIn("control checkout revision", text)

    def test_runner_is_read_only_from_the_trusted_control_checkout(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        outside = self.directory / "outside-runner"
        shutil.copyfile(runner, outside)
        outside.chmod(0o700)
        link = runner.with_name("linked-runner")
        link.symlink_to(outside)
        record = {
            "sha256": SHA(runner.read_bytes()), "bytes": runner.stat().st_size,
        }
        for name, path in (
                ("absolute", str(runner)),
                ("outside absolute", str(outside)),
                ("traversal", "../outside-runner"),
                ("inner traversal", ".github/../../outside-runner"),
                ("dot", "./.github/release-drafts/fake-runner"),
                ("empty segment", ".github//release-drafts/fake-runner"),
                ("empty", ""),
                ("symlink", self.relative(link)),
                ("missing", ".github/release-drafts/missing-runner"),
        ):
            with self.subTest(case=name):
                self.clean_smoke_paths()
                control, raw = self.write_control(
                    runner, runner_record={**record, "path": path},
                )
                self.refused(self.smoke_environment(intake, control, raw))

    def test_host_refusal_stops_before_install_and_any_runner(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)

        def refuse(_environ):
            raise consumer.smoke_host.Refused("expected Ubuntu 22.04")

        self.host_facts = refuse
        text = self.refused(environment)
        self.assertIn("expected Ubuntu 22.04", text)

    def test_committed_control_pins_the_tracked_launcher(self):
        path = consumer.CONTROL_ROOT / consumer.SMOKE_CONTROL_RELATIVE
        raw = path.read_bytes()
        document = consumer._smoke_control_document(raw)
        self.assertEqual(raw, encode(document) + b"\n")
        self.assertEqual(
            document["runner"]["path"],
            ".github/release-drafts/linux_tar_smoke_runner.py",
        )
        runner_path, runner_raw = consumer._trusted_runner(document)
        self.assertEqual(runner_path, DRAFTS / "linux_tar_smoke_runner.py")
        self.assertEqual(document["runner"]["sha256"], SHA(runner_raw))
        workflow = (
            consumer.CONTROL_ROOT / ".github/workflows/desktop-build.yml"
        ).read_text(encoding="utf-8")
        self.assertEqual(workflow.count("INTCAD_LINUX_TAR_SMOKE_CONTROL_SHA256: "), 1)
        self.assertIn(
            f"INTCAD_LINUX_TAR_SMOKE_CONTROL_SHA256: {SHA(raw)}\n", workflow,
        )

    def test_wrong_control_target_protocol_or_runner_pin_is_refused(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        variants = (
            ("target", {"target": "aarch64-unknown-linux-gnu"}),
            ("protocol", {"protocol": 2}),
            ("host-mount schema", {"schema": 1}),
            ("runner digest", {
                "runner_record": {
                    "path": self.relative(runner),
                    "sha256": SHA(b"other runner"),
                    "bytes": runner.stat().st_size,
                },
            }),
            ("runner bytes", {
                "runner_record": {
                    "path": self.relative(runner),
                    "sha256": SHA(runner.read_bytes()),
                    "bytes": runner.stat().st_size + 1,
                },
            }),
        )
        for name, changes in variants:
            with self.subTest(case=name):
                self.clean_smoke_paths()
                control, raw = self.write_control(runner, **changes)
                environment = self.smoke_environment(intake, control, raw)
                status, _, text = self.smoke(environment)
                self.assertEqual(status, 1, text)
                self.assert_no_evidence(environment)
                self.assertFalse((self.root / consumer.INSTALL_NAME).exists())

    def test_wrong_run_attempt_binding_receipt_or_tar_bytes_are_refused(self):
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        cases = (
            ("run", {"GITHUB_RUN_ID": str(base.RUN_ID + 1)}),
            ("attempt", {"GITHUB_RUN_ATTEMPT": "2"}),
            ("binding", {"RELEASE_BINDING_SHA256": SHA(b"other binding")}),
            ("receipt", {"INTCAD_LINUX_TAR_INTAKE_SHA256": SHA(b"other receipt")}),
        )
        for name, changes in cases:
            with self.subTest(case=name):
                self.clean_smoke_paths()
                environment = self.smoke_environment(intake, control, raw)
                environment.update(changes)
                status, _, text = self.smoke(environment)
                self.assertEqual(status, 1, text)
                self.assert_no_evidence(environment)
                self.assertFalse((self.root / consumer.INSTALL_NAME).exists())

        self.clean_smoke_paths()
        tarball = Path(intake["tarball"])
        original = tarball.read_bytes()
        tarball.write_bytes(original + b"changed\n")
        try:
            environment = self.smoke_environment(intake, control, raw)
            status, _, text = self.smoke(environment)
            self.assertEqual(status, 1, text)
            self.assert_no_evidence(environment)
            self.assertFalse((self.root / consumer.INSTALL_NAME).exists())
        finally:
            tarball.write_bytes(original)

    def test_version_or_cli_failure_never_writes_success_evidence(self):
        intake = self.intake_tar()
        variants = (
            ("desktop version", dict(desktop_version="intcad 9.9.9")),
            ("cli version", dict(cli_version="intcad-cli 9.9.9")),
            ("save volume", dict(save_volume=5999)),
            ("reopen volume", dict(reopen_volume=5999)),
            ("runner exit", dict(exit_code=1)),
            ("missing reopen output", dict(omit_reopen=True)),
        )
        for name, options in variants:
            with self.subTest(case=name):
                self.clean_smoke_paths()
                runner = self.make_runner(**options)
                control, raw = self.write_control(runner)
                environment = self.smoke_environment(intake, control, raw)
                status, _, text = self.smoke(environment)
                self.assertEqual(status, 1, text)
                self.assertIn("refused", text.lower())
                self.assert_no_evidence(environment)

    def test_runner_timeout_is_a_refusal_not_success(self):
        intake = self.intake_tar()
        runner = self.make_runner(sleep=2)
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        with patch.object(consumer, "SMOKE_TIMEOUT", 0.1):
            status, _, text = self.smoke(environment)
        self.assertEqual(status, 1, text)
        self.assert_no_evidence(environment)


class BoundedInstallTests(SmokeFixture):
    def install_fails(self, tar, root_name=None):
        tarball = self.directory / "direct.tar.gz"
        tarball.write_bytes(tar)
        root = self.directory / "direct-install"
        shutil.rmtree(root, ignore_errors=True)
        try:
            with self.assertRaises(consumer.Refused):
                consumer._install_tarball(
                    tarball, root, root_name or self.TAR_ROOT,
                )
        finally:
            shutil.rmtree(root, ignore_errors=True)

    def test_symlink_hardlink_absolute_and_traversal_members_are_refused(self):
        root = self.TAR_ROOT
        cases = {
            "symlink": self.tar_bytes(extra=[self.member(
                f"{root}/bin/link", tarfile.SYMTYPE, linkname="../../etc/passwd",
            )]),
            "hardlink": self.tar_bytes(extra=[self.member(
                f"{root}/bin/link", tarfile.LNKTYPE, linkname=f"{root}/bin/intcad",
            )]),
            "absolute": self.tar_bytes(extra=[self.member(
                "/etc/passwd", tarfile.REGTYPE, content=b"x",
            )]),
            "traversal": self.tar_bytes(extra=[self.member(
                f"{root}/../escape", tarfile.REGTYPE, content=b"x",
            )]),
            "backslash": self.tar_bytes(extra=[self.member(
                f"{root}/bin\\\\escape", tarfile.REGTYPE, content=b"x",
            )]),
        }
        for name, tar in cases.items():
            with self.subTest(case=name):
                self.install_fails(tar)

    def test_wrong_root_extra_top_level_and_unexpected_member_are_refused(self):
        wrong_root = f"intcad-{payload.PRODUCT_VERSION}-linux-aarch64"
        cases = {
            "wrong root": self.tar_bytes(root=wrong_root),
            "extra top level": self.tar_bytes(extra=[self.member(
                "other/file", tarfile.REGTYPE, content=b"x",
            )]),
            "unexpected branch": self.tar_bytes(extra=[self.member(
                f"{self.TAR_ROOT}/opt/tool", tarfile.REGTYPE, content=b"x",
            )]),
            "root file": self.tar_bytes(extra=[self.member(
                self.TAR_ROOT, tarfile.REGTYPE, content=b"x",
            )]),
        }
        for name, tar in cases.items():
            with self.subTest(case=name):
                self.install_fails(tar)

    def test_modes_ownership_times_duplicates_and_missing_binaries_are_refused(self):
        root = self.TAR_ROOT
        files = {
            f"{root}/bin/intcad": (self.binaries["intcad"], 0o600),
            f"{root}/bin/intcad-cli": (self.binaries["intcad-cli"], 0o755),
        }
        dirs = [root, f"{root}/bin"]
        cases = {
            "wrong mode": self.tar_bytes(files=files, dirs=dirs),
            "owner": self.tar_bytes(
                files={
                    f"{root}/bin/intcad": (self.binaries["intcad"], 0o755, 1),
                    f"{root}/bin/intcad-cli": (self.binaries["intcad-cli"], 0o755),
                },
                dirs=dirs,
            ),
            "mtime": self.tar_bytes(
                files={
                    f"{root}/bin/intcad": (self.binaries["intcad"], 0o755, 0, 0, 1),
                    f"{root}/bin/intcad-cli": (self.binaries["intcad-cli"], 0o755),
                },
                dirs=dirs,
            ),
            "duplicate": self.tar_bytes(extra=[self.member(
                f"{root}/bin/intcad", tarfile.REGTYPE, mode=0o755,
                content=b"duplicate\n",
            )]),
            "missing cli": self.tar_bytes(files={
                f"{root}/bin/intcad": (self.binaries["intcad"], 0o755),
            }, dirs=dirs),
            "undeclared directory": self.tar_bytes(
                files={
                    f"{root}/bin/intcad": (self.binaries["intcad"], 0o755),
                    f"{root}/bin/intcad-cli": (self.binaries["intcad-cli"], 0o755),
                    f"{root}/share/extra/file": (b"x\n", 0o644),
                },
                dirs=dirs + [f"{root}/share"],
            ),
        }
        for name, tar in cases.items():
            with self.subTest(case=name):
                self.install_fails(tar)

    def test_member_and_byte_bounds_are_enforced(self):
        with patch.object(consumer, "MAX_INSTALL_MEMBERS", 3):
            self.install_fails(self.tar_bytes())
        with patch.object(consumer, "MAX_INSTALL_BYTES", 10):
            self.install_fails(self.tar_bytes())

    def test_installer_refuses_bytes_that_differ_from_the_verified_receipt(self):
        tar = self.tar_bytes()
        tarball = self.directory / "direct.tar.gz"
        tarball.write_bytes(tar)
        for name, pin in (
            ("digest", {"expected_sha256": SHA(b"other"), "expected_bytes": len(tar)}),
            ("size", {"expected_sha256": SHA(tar), "expected_bytes": len(tar) + 1}),
        ):
            with self.subTest(case=name):
                root = self.directory / "direct-install"
                shutil.rmtree(root, ignore_errors=True)
                try:
                    with self.assertRaises(consumer.Refused):
                        consumer._install_tarball(
                            tarball, root, self.TAR_ROOT, **pin,
                        )
                finally:
                    shutil.rmtree(root, ignore_errors=True)

    def test_multibyte_path_bytes_over_the_limit_are_refused(self):
        root = self.TAR_ROOT
        components = ["\u00e9" * 100 for _ in range(6)]
        dirs = [root, f"{root}/bin", f"{root}/share"]
        prefix = f"{root}/share"
        for component in components:
            prefix += "/" + component
            dirs.append(prefix)
        long_name = prefix + "/file.txt"
        tar = self.tar_bytes(
            files={
                f"{root}/bin/intcad": (self.binaries["intcad"], 0o755),
                f"{root}/bin/intcad-cli": (self.binaries["intcad-cli"], 0o755),
                long_name: (b"long path\n", 0o644),
            },
            dirs=dirs,
        )
        self.assertLessEqual(len(long_name), consumer.MAX_INSTALL_PATH)
        self.assertGreater(
            len(long_name.encode("utf-8")), consumer.MAX_INSTALL_PATH,
        )
        self.install_fails(tar)

    def test_decompression_budget_covers_headers_and_metadata(self):
        root = self.TAR_ROOT
        files = {
            f"{root}/bin/intcad": (self.binaries["intcad"], 0o755),
            f"{root}/bin/intcad-cli": (self.binaries["intcad-cli"], 0o755),
        }
        for index in range(40):
            files[
                f"{root}/share/doc/intcad/{'a' * 200}-{index:02d}"
            ] = (b"x\n", 0o644)
        tar = self.tar_bytes(
            files=files,
            dirs=[
                root, f"{root}/bin", f"{root}/share",
                f"{root}/share/doc", f"{root}/share/doc/intcad",
            ],
        )
        with patch.object(
                consumer, "MAX_INSTALL_STREAM_BYTES", 2048, create=True,
        ):
            self.install_fails(tar)

    def test_full_smoke_refuses_an_unsafe_archive_without_evidence(self):
        self.tar_override = self.tar_bytes(extra=[self.member(
            f"{self.TAR_ROOT}/bin/link", tarfile.SYMTYPE,
            linkname="../../etc/passwd",
        )])
        intake = self.intake_tar()
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        status, _, text = self.smoke(environment)
        self.assertEqual(status, 1, text)
        self.assert_no_evidence(environment)


class JammyTarballSmokeTests(SmokeFixture):
    def require_jammy(self):
        if not all(
            Path(f"/usr/bin/{tool}").is_file()
            and SHA(Path(f"/usr/bin/{tool}").read_bytes()) == digest
            for tool, digest in producer.JAMMY_TOOLS.items()
        ):
            real_tools.missing("requires the previously measured Jammy image")

    def test_real_producer_tar_reaches_install_and_smoke(self):
        self.require_jammy()
        _, readback = self.authenticated_upload(real_producer=True)
        status, intake = self.intake(self.intake_environment("tar", readback))
        self.assertEqual(status, 0)
        runner = self.make_runner()
        control, raw = self.write_control(runner)
        environment = self.smoke_environment(intake, control, raw)
        status, values, text = self.smoke(environment)
        self.assertEqual(status, 0, text)
        install_root = Path(environment["INTCAD_LINUX_TAR_INSTALL_ROOT"])
        self.assertEqual(
            (install_root / "bin/intcad").read_bytes(), self.binaries["intcad"],
        )
        self.assertEqual(
            (install_root / "bin/intcad-cli").read_bytes(),
            self.binaries["intcad-cli"],
        )
        evidence = json.loads(
            Path(values["evidence"]).read_text(encoding="utf-8"),
        )
        self.assertIs(evidence["qualified"], False)
        self.assertEqual(evidence["lifecycle"], "PARTIAL")
        self.assertEqual(evidence["productAcceptance"], "NOT_RUN")
        self.assertEqual(evidence["notRun"], list(consumer.SMOKE_NOT_RUN))


if __name__ == "__main__":
    unittest.main()
