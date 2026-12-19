"""Offline contract for the Flatpak runtime-check and inputs jobs.

The Linux inputs are the real T7a/T7.2/T7.3 synthetic same-run release built
by ``test_package_inputs_workflow`` (its Linux positive case needs the
measured Jammy tar and gzip).  The runtime itself is *simulated*: a stand-in
runner answers the pinned flatpak commands, and ``build_git_tree`` is replaced
by a fixture Git tree; no host Flatpak is installed, launched, downloaded or
measured here.  All other verification -- outer upload unwrapping, exact
member hashes, stage/tar reconstruction, Git tree re-measurement, strict
RuntimeCheck validation, assembly, Git source upload bytes and pins -- runs
through the production code.
"""

from contextlib import redirect_stderr, redirect_stdout
import dataclasses
import io
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZipFile

SCRIPTS = str(Path(__file__).resolve().parents[1] / "scripts")
if SCRIPTS not in sys.path:
    sys.path.append(SCRIPTS)
import flatpak_git  # noqa: E402
import flatpak_inputs_workflow as module  # noqa: E402
import linux_tarball_workflow as intake  # noqa: E402
import make_linux_tarball as producer  # noqa: E402
import package_assemble  # noqa: E402
import package_assemble_fanout as fanout  # noqa: E402
import package_inputs  # noqa: E402
import package_inputs_workflow as inputs_workflow  # noqa: E402
import real_tools  # noqa: E402
import test_package_assemble_same_run as same_run  # noqa: E402
from test_package_inputs import (  # noqa: E402
    FakeReader, NOW, RUN_ID, encode, sha,
)
from test_package_inputs_workflow import (  # noqa: E402
    JAMMY, JAMMY_READY, PackageInputsWorkflowFixture, read_outputs,
    SENTINEL,
)
from test_package_tools import Opener  # noqa: E402
from test_payload_reuse import ReuseFixture  # noqa: E402
from test_package_assemble import TOOL_BYTES, GIT_SOURCE  # noqa: E402
from test_package_assemble_fanout import FakeFlatpak  # noqa: E402


class SimulatedRuntimeFlatpak(FakeFlatpak):
    """Simulated flatpak stand-in for the runtime check (never a real host)."""


def outer_zip(directory):
    """Wrap publish files as one upload-artifact-like outer ZIP."""
    directory = Path(directory)
    buffer = io.BytesIO()
    with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
        for path in sorted(directory.iterdir(), key=lambda item: item.name):
            archive.writestr(path.name, path.read_bytes())
    return buffer.getvalue()


class FlatpakWorkflowFixture(PackageInputsWorkflowFixture):
    def setUp(self):
        original = same_run.lock_entries

        def lock_entries():
            rows, bodies = original()
            bodies = dict(bodies)
            for row in rows:
                if row["name"] == "git-source":
                    old = row["url"]
                    row["version"] = "2.56.1"
                    row["url"] = (
                        "https://www.kernel.org/pub/software/scm/git/"
                        "git-2.56.1.tar.xz")
                    if old in bodies:
                        bodies[row["url"]] = bodies.pop(old)
            return rows, bodies

        with patch.object(same_run, "lock_entries", lock_entries):
            super().setUp()

    # ----- shared fixture builders ------------------------------------------

    def ensure_new_jobs(self):
        names = {job["name"] for job in self.jobs}
        for name in (module.LINUX_INPUTS_JOB_NAME, module.RUNTIME_JOB_NAME):
            if name not in names:
                self.jobs.append({
                    "id": 149700000000 + len(self.jobs) + 1,
                    "run_id": RUN_ID, "run_attempt": 1,
                    "head_sha": self.head_sha, "name": name,
                    "status": "completed", "conclusion": "success",
                    "workflow_name": "Protected Client release qualification",
                })

    def make_linux_inputs(self):
        if not JAMMY_READY:
            real_tools.missing("requires the measured Jammy tar and gzip")
        handoff, env, outputs, runner, output = self.assemble(
            "linux", cache="missing")
        publish = Path(outputs["publish"])
        wrapped = outer_zip(publish)
        self.replace("intcad-package-inputs-linux", 920001, wrapped)
        pins_text, pins = self.emit(
            env, upload_id="920001", digest=sha(wrapped))
        self.linux_handoff = handoff
        self.linux_publish = publish
        self.linux_outer_bytes = wrapped
        self.linux_env = dict(env)
        self.linux_pins_text = pins_text
        self.linux_pins = pins
        self.ensure_new_jobs()
        return handoff, env, pins_text, pins

    def make_job_env(self, runner=None, output=None):
        env = dict(self.linux_env)
        env["INTCAD_FLATPAK_LINUX_PINS"] = self.linux_pins_text
        env["RUNNER_TEMP"] = str(
            self.new_runner() if runner is None else runner)
        env["GITHUB_OUTPUT"] = str(
            self.new_output() if output is None else output)
        env.pop(module.TOKEN_ENV, None)
        env.pop("INTCAD_PACKAGE_INPUTS_HANDOFF_SHA256", None)
        return env

    def fixture_flatpak(self):
        path = self.directory / "simulated-host-flatpak"
        path.write_bytes(TOOL_BYTES["flatpak"])
        path.chmod(0o755)
        return path

    def fixture_git_tree(self, name="runtime-git"):
        cache = getattr(self, "_fixture_git_trees", {})
        if name not in cache:
            cache[name] = self.git_tree(name=name)
            self._fixture_git_trees = cache
        return cache[name]

    def prepare(self, env=None, name=None):
        if env is None:
            env = self.make_job_env()
        handoff = module.prepare_from_environment(
            env, reader=FakeReader(self.routes()), image=JAMMY, now=NOW,
            token="fixture-read-token")
        outputs = read_outputs(Path(env["GITHUB_OUTPUT"]))
        root = Path(env["RUNNER_TEMP"]) / "intcad-flatpak-runtime-check"
        self.prepare_root = root
        self.prepare_env = env
        self.prepare_outputs = outputs
        self.assertEqual(
            outputs["handoff_sha256"],
            sha((root / "handoff.json").read_bytes()))
        return handoff, env, outputs, root

    def runtime(self, prepare_env, prepare_outputs, prepare_root, *,
                git_tree=None, runner=None, flatpak=None):
        env = dict(prepare_env)
        env["GITHUB_OUTPUT"] = str(self.new_output())
        env["INTCAD_FLATPAK_PREPARE_SHA256"] = prepare_outputs["handoff_sha256"]
        env.pop(module.TOKEN_ENV, None)
        git_tree = self.fixture_git_tree() if git_tree is None else git_tree
        runner = SimulatedRuntimeFlatpak(self) if runner is None else runner

        def build(_lock, _home, _work, **_options):
            return git_tree

        with patch.object(flatpak_git, "GIT_FILES", dict(git_tree.files)):
            record = module.runtime_from_environment(
                env, runner=runner, flatpak=flatpak or self.fixture_flatpak(),
                host_check=lambda _lock: None, build_git_tree=build)
        publish = Path(read_outputs(Path(env["GITHUB_OUTPUT"]))["publish"])
        self.runtime_env = env
        self.runtime_publish = publish
        return record, env, publish

    def register_runtime_artifact(self, publish, artifact_id=930001):
        wrapped = outer_zip(publish)
        self.replace(module.RUNTIME_ARTIFACT_NAME, artifact_id, wrapped)
        self.runtime_outer_bytes = wrapped
        self.runtime_artifact_id = artifact_id
        return wrapped

    def control_env(self, runner=None, output=None):
        env = self.make_job_env(runner=runner, output=output)
        env[module.RUNTIME_ARTIFACT_ID_ENV] = str(self.runtime_artifact_id)
        env[module.RUNTIME_ARTIFACT_DIGEST_ENV] = sha(self.runtime_outer_bytes)
        return env

    def control_assemble(self, env=None, name=None):
        env = self.control_env() if env is None else env
        with patch.object(flatpak_git, "GIT_FILES",
                          dict(self.fixture_git_tree().files)):
            handoff = module.assemble_from_environment(
                env, reader=FakeReader(self.routes()),
                opener=Opener(self.bodies_packaging), image=JAMMY, now=NOW)
        outputs = read_outputs(Path(env["GITHUB_OUTPUT"]))
        self.assertEqual(
            outputs["handoff_sha256"],
            sha((Path(env["RUNNER_TEMP"]) / "intcad-package-inputs-flatpak"
                 / "handoff.json").read_bytes()))
        return handoff, env, outputs

    def emit_pins(self, env, outputs, **changes):
        pin_env = dict(env)
        pin_env["GITHUB_OUTPUT"] = str(self.new_output())
        pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID"] = "940001"
        pin_env["INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST"] = sha(
            b"flatpak-inputs-outer-upload")
        pin_env[module.GIT_UPLOAD_ID_ENV] = "940002"
        pin_env[module.GIT_UPLOAD_DIGEST_ENV] = sha(b"git-source-outer-upload")
        pin_env["INTCAD_PACKAGE_INPUTS_HANDOFF_SHA256"] = outputs["handoff_sha256"]
        pin_env.update(changes)
        text = module.emit_pins_from_environment(pin_env)
        return text, json.loads(text), pin_env

    def refusal(self):
        return self.assertRaises(package_inputs.Refused)



class PositiveWorkflowTests(FlatpakWorkflowFixture):
    def test_prepare_runtime_control_assemble_and_pins_round_trip(self):
        if not JAMMY_READY:
            real_tools.missing("requires the measured Jammy tar and gzip")
        handoff, linux_env, pins_text, pins = self.make_linux_inputs()
        self.assertEqual(pins["lane"], "linux")
        self.assertIn("stage", pins)

        prepared, prep_env, prep_out, prep_root = self.prepare()
        self.assertEqual(
            prepared["linuxPinsSha256"], sha(pins_text.encode()))
        self.assertEqual(
            prepared["stage"]["identity"], pins["stage"]["identity"])
        self.assertEqual(
            prepared["predictedTarball"], pins["stage"]["predictedTarball"])
        self.assertEqual(
            (prep_root / "staged" / "stage").is_dir(), True)

        # The runtime is simulated: the fixture supplies the Git tree and a
        # stand-in flatpak answers deployment/Node/add-on/Git commands.
        git_tree = self.fixture_git_tree()
        with patch.object(flatpak_git, "GIT_FILES", dict(git_tree.files)):
            record, runtime_env, publish = self.runtime(
                prep_env, prep_out, prep_root, git_tree=git_tree)
        self.assertEqual(record["kind"],
                         "intcad-client-flatpak-runtime-check")
        self.assertEqual(record["run"], {
            "id": RUN_ID, "attempt": 1, "workflowSha": self.head_sha})
        self.assertEqual(record["bindingSha256"], self.linux_pins["bindingSha256"])
        self.assertEqual(record["version"], self.linux_pins["version"])
        self.assertEqual(record["stage"], {"identity": pins["stage"]["identity"]})
        self.assertEqual(record["runtime"], {
            "ref": fanout.FLATPAK_RUNTIME,
            "commit": fanout.FLATPAK_RUNTIME_COMMITS["runtime"]})
        self.assertEqual(record["sdk"], {
            "ref": fanout.FLATPAK_SDK,
            "commit": fanout.FLATPAK_RUNTIME_COMMITS["sdk"]})
        self.assertEqual(record["git"], {
            "version": "2.56.1",
            "archiveSha256": git_tree.archive_sha256,
            "bytes": git_tree.archive_bytes})
        self.assertEqual(record["nodeVersion"], "v22.23.4")
        self.assertEqual(record["nativeAddons"], 1)
        self.assertEqual(record["flatpakSha256"],
                         self.tools_lock.tool("flatpak").executable_sha256)
        self.assertEqual(record["subject"], "staged-tree")
        self.assertIsNone(record["bundleSha256"])
        self.assertEqual(record["checks"], {
            "nodeRunsInRuntime": "PASS",
            "nativeAddonsLoadInRuntime": "PASS",
            "gitRunsInRuntime": "PASS",
            "agentSmokeInRuntime": "NOT_RUN"})
        self.assertEqual(
            {path.name for path in publish.iterdir()},
            {"runtime.json", "extra.tar"})
        self.assertEqual(
            (publish / "extra.tar").read_bytes(), git_tree.archive.read_bytes())
        self.assertNotIn(str(self.directory), (publish / "runtime.json").read_text())
        self.assertLessEqual(
            (publish / "runtime.json").stat().st_size,
            module.MAX_RUNTIME_RECORD_BYTES)

        self.register_runtime_artifact(publish)
        control_handoff, ctl_env, ctl_out = self.control_assemble()
        flatpak_publish = Path(ctl_out["publish"])
        git_publish = Path(ctl_out["publish_git_source"])
        self.assertEqual(
            {path.name for path in flatpak_publish.iterdir()},
            module.FLATPAK_MEMBERS)
        self.assertEqual(
            {path.name for path in git_publish.iterdir()},
            module.GIT_SOURCE_MEMBERS)
        self.assertEqual(
            (git_publish / module.GIT_SOURCE_MEMBER).read_bytes(), GIT_SOURCE)
        self.assertEqual(
            control_handoff["gitSource"]["memberSha256"], sha(GIT_SOURCE))
        self.assertEqual(
            control_handoff["gitSource"]["bytes"], len(GIT_SOURCE))
        self.assertEqual(control_handoff["linuxPinsSha256"], sha(pins_text.encode()))
        self.assertEqual(control_handoff["runtime"]["artifactId"], 930001)
        self.assertEqual(control_handoff["runtime"]["digest"],
                         sha(self.runtime_outer_bytes))
        record_pin = control_handoff["formats"]["flatpak"]
        self.assertEqual(record_pin["approvalMember"], "approval-flatpak.zip")
        self.assertEqual(record_pin["approvalArtifact"],
                         "intcad-flatpak-approval")
        with ZipFile(flatpak_publish / "approval-flatpak.zip") as archive:
            raw = archive.read("approval.json")
        self.assertEqual(sha(raw), record_pin["approvalSha256"])
        approval = json.loads(raw)
        self.assertEqual(approval["format"], "flatpak")
        self.assertEqual(approval["bindingSha256"],
                         control_handoff["bindingSha256"])
        self.assertEqual(approval["tarballSha256"],
                         pins["stage"]["predictedTarball"]["sha256"])
        self.assertEqual(approval["extraFiles"], dict(git_tree.files))
        self.assertEqual(
            approval["runtimeAbiSha256"],
            control_handoff["members"]["evidence-flatpak-runtimeAbi.json"])
        abi = json.loads(
            (flatpak_publish / "evidence-flatpak-runtimeAbi.json").read_bytes())
        self.assertEqual(abi["checks"], {
            "nodeRunsInRuntime": "PASS",
            "nativeAddonsLoadInRuntime": "PASS",
            "gitRunsInRuntime": "PASS",
            "agentSmokeInRuntime": "NOT_RUN"})
        self.assertEqual(abi["measured"], {
            "runtimeCommit": fanout.FLATPAK_RUNTIME_COMMITS["runtime"],
            "nodeVersion": "v22.23.4",
            "nativeAddons": 1,
            "flatpakSha256": self.tools_lock.tool("flatpak").executable_sha256,
            "sdkCommit": fanout.FLATPAK_RUNTIME_COMMITS["sdk"],
            "gitVersion": "2.56.1",
            "gitArchiveSha256": git_tree.archive_sha256})
        toolchain = json.loads(
            (flatpak_publish / "evidence-flatpak-toolchain.json").read_bytes())
        self.assertEqual(toolchain["artifactPins"], pins["artifacts"])
        self.assertEqual(toolchain["tarball"]["name"],
                         pins["stage"]["predictedTarball"]["name"])
        self.assertEqual(toolchain["tarball"]["bytes"],
                         pins["stage"]["predictedTarball"]["bytes"])
        self.assertEqual(toolchain["source"]["tree"], pins["source"]["tree"])

        pins_text_out, output_pins, pin_env = self.emit_pins(ctl_env, ctl_out)
        parsed, parsed_raw, parsed_sha = inputs_workflow.parse_input_pins(
            pins_text_out, "flatpak",
            inputs_workflow._trusted_context(ctl_env), self.tools_lock)
        self.assertEqual(parsed, output_pins)
        self.assertEqual(parsed_raw, pins_text_out.encode("utf-8"))
        self.assertEqual(parsed_sha, sha(parsed_raw))
        self.assertEqual(output_pins["lane"], "flatpak")
        self.assertEqual(output_pins["upload"], {
            "artifactName": module.ARTIFACT_NAME,
            "artifactId": 940001,
            "digest": sha(b"flatpak-inputs-outer-upload")})
        self.assertEqual(output_pins["members"], control_handoff["members"])
        self.assertEqual(output_pins["formats"], control_handoff["formats"])
        self.assertEqual(output_pins["artifacts"], pins["artifacts"])
        self.assertEqual(output_pins["agent"], pins["agent"])
        self.assertEqual(output_pins["linux"]["pinsSha256"],
                         sha(pins_text.encode()))
        self.assertEqual(output_pins["linux"]["stage"], pins["stage"])
        self.assertEqual(output_pins["runtimeCheck"]["artifactName"],
                         module.RUNTIME_ARTIFACT_NAME)
        self.assertEqual(output_pins["runtimeCheck"]["artifactId"], 930001)
        self.assertEqual(output_pins["runtimeCheck"]["members"]["extra.tar"],
                         git_tree.archive_sha256)
        source = output_pins["gitSource"]
        self.assertEqual(source["member"], "git-2.56.1.tar.xz")
        self.assertEqual(source["memberSha256"], sha(GIT_SOURCE))
        self.assertEqual(source["bytes"], len(GIT_SOURCE))
        self.assertEqual(source["upload"], {
            "artifactName": module.GIT_SOURCE_ARTIFACT_NAME,
            "artifactId": 940002,
            "digest": sha(b"git-source-outer-upload")})
        self.assertNotEqual(output_pins["upload"]["digest"],
                            source["upload"]["digest"])
        self.assertEqual(pins_text_out, json.dumps(
            output_pins, sort_keys=True, separators=(",", ":")))
        self.assertNotIn("\n", pins_text_out)
        self.assertNotIn(str(self.directory), pins_text_out)
        self.assertNotIn(module.TOKEN_ENV, pin_env)


class RehearsalPositiveWorkflowTests(FlatpakWorkflowFixture):
    PURPOSE = "rehearsal"
    test_rehearsal_prepare_runtime_control_assemble_and_pins_round_trip = (
        PositiveWorkflowTests.test_prepare_runtime_control_assemble_and_pins_round_trip
    )


class ZlibDifferenceTests(FlatpakWorkflowFixture):
    def test_reconstructed_zip_bytes_may_differ_from_pinned_zlib_bytes(self):
        if not JAMMY_READY:
            real_tools.missing("requires the measured Jammy tar and gzip")
        handoff, env, pins_text, pins = self.make_linux_inputs()
        from zipfile import ZIP_STORED
        with patch.object(package_assemble, "ZIP_DEFLATED", ZIP_STORED):
            prepared, prep_env, prep_out, prep_root = self.prepare()
        reconstructed_aux = (prep_root / "staged" / "auxiliary.zip").read_bytes()
        self.assertNotEqual(sha(reconstructed_aux),
                            pins["stage"]["auxiliarySha256"])
        self.assertEqual(prepared["stage"]["identity"],
                         pins["stage"]["identity"])
        self.assertEqual(prepared["predictedTarball"],
                         pins["stage"]["predictedTarball"])
        self.assertEqual(prepared["linuxPinsSha256"], sha(pins_text.encode()))


class RuntimeArtifactGuardTests(FlatpakWorkflowFixture):
    def runtime_outer(self, members):
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
            for name, raw in sorted(members.items()):
                archive.writestr(name, raw)
        return buffer.getvalue()

    def verify(self, artifact_id, digest, *, routes=None):
        return module._verify_runtime_artifact(
            FakeReader(self.routes() if routes is None else routes),
            {"run_id": RUN_ID, "attempt": 1, "workflow_sha": self.head_sha},
            artifact_id, digest, self.new_runner() / "runtime.zip", now=NOW)

    def test_unique_live_metadata_identity_size_and_bytes_are_checked(self):
        wrapped = self.runtime_outer({
            "runtime.json": b"{}\n", "extra.tar": b"tar bytes"})
        self.replace(module.RUNTIME_ARTIFACT_NAME, 930001, wrapped)
        record, members = self.verify(930001, sha(wrapped))
        self.assertEqual(record["id"], 930001)
        self.assertEqual(members, {"runtime.json": b"{}\n",
                                   "extra.tar": b"tar bytes"})
        # Wrong ID and digest.
        for label, artifact_id, digest in (
                ("wrong ID", 930002, sha(wrapped)),
                ("wrong digest", 930001, sha(b"other"))):
            with self.subTest(label), self.refusal():
                self.verify(artifact_id, digest)
        # Duplicate live artifact name in the run listing.
        routes = self.routes()
        route = (f"{self.prefix()}/runs/{RUN_ID}/artifacts?per_page=100&page=1")
        listing = json.loads(routes[route])
        listing["artifacts"].append(dict(listing["artifacts"][-1]))
        listing["total_count"] = len(listing["artifacts"])
        routes[route] = encode(listing)
        with self.subTest("duplicate"), self.refusal():
            self.verify(930001, sha(wrapped), routes=routes)
        # Expired metadata.
        self.records[module.RUNTIME_ARTIFACT_NAME]["expired"] = True
        with self.subTest("expired"), self.refusal():
            self.verify(930001, sha(wrapped))
        self.records[module.RUNTIME_ARTIFACT_NAME]["expired"] = False
        # Metadata size differs from the listing.
        self.diverge_size(module.RUNTIME_ARTIFACT_NAME, 1)
        with self.subTest("metadata size"), self.refusal():
            self.verify(930001, sha(wrapped))
        self.metadata_overrides = {}
        # Received bytes differ from the metadata digest.
        self.blobs[module.RUNTIME_ARTIFACT_NAME] = wrapped + b"!"
        with self.subTest("received bytes"), self.refusal():
            self.verify(930001, sha(wrapped))
        self.blobs[module.RUNTIME_ARTIFACT_NAME] = wrapped
        # Exact member set and limits.
        for label, members in (
                ("extra member", {"runtime.json": b"{}\n",
                                  "extra.tar": b"x", "other.bin": b"x"}),
                ("missing member", {"runtime.json": b"{}\n"}),
                ("oversized record", {"runtime.json":
                                      b"x" * (module.MAX_RUNTIME_RECORD_BYTES + 1),
                                      "extra.tar": b"x"}),
        ):
            with self.subTest(label):
                bad = self.runtime_outer(members)
                self.replace(module.RUNTIME_ARTIFACT_NAME, 930001, bad)
                with self.refusal():
                    self.verify(930001, sha(bad))



class RuntimeRefusalTests(FlatpakWorkflowFixture):
    def test_valid_runtime_record_and_wrong_runtime_sdk_git_identity(self):
        lane, agent = self.inputs("linux")
        staged = self.stage(lane, agent, "runtime-record-stage")
        git_tree = self.fixture_git_tree("record-git")
        context = {"run_id": RUN_ID, "attempt": 1,
                   "workflow_sha": self.head_sha}
        base = {
            "schemaVersion": 1,
            "kind": "intcad-client-flatpak-runtime-check",
            "run": {"id": RUN_ID, "attempt": 1,
                    "workflowSha": self.head_sha},
            "bindingSha256": lane.shared.binding_sha256,
            "version": lane.shared.version,
            "stage": {"identity": staged.identity},
            "runtime": {"ref": fanout.FLATPAK_RUNTIME,
                        "commit": fanout.FLATPAK_RUNTIME_COMMITS["runtime"]},
            "sdk": {"ref": fanout.FLATPAK_SDK,
                    "commit": fanout.FLATPAK_RUNTIME_COMMITS["sdk"]},
            "git": {"version": "2.56.1",
                    "archiveSha256": git_tree.archive_sha256,
                    "bytes": git_tree.archive_bytes},
            "nodeVersion": "v22.23.4",
            "nativeAddons": 1,
            "flatpakSha256": self.tools_lock.tool("flatpak").executable_sha256,
            "subject": "staged-tree",
            "bundleSha256": None,
            "checks": {
                "nodeRunsInRuntime": "PASS",
                "nativeAddonsLoadInRuntime": "PASS",
                "gitRunsInRuntime": "PASS",
                "agentSmokeInRuntime": "NOT_RUN"},
        }
        raw = (json.dumps(base, sort_keys=True, separators=(",", ":")) + "\n").encode()
        record = module._validate_runtime_record(
            raw, context=context, lane_input=lane, staged=staged,
            git_tree=git_tree, tools_lock=self.tools_lock)
        self.assertEqual(record.git_version, "2.56.1")
        cases = {
            "runtime commit": lambda doc: doc["runtime"].__setitem__(
                "commit", "0" * 64),
            "sdk commit": lambda doc: doc["sdk"].__setitem__("commit", "0" * 64),
            "git version": lambda doc: doc["git"].__setitem__("version", "2.56.0"),
            "git archive": lambda doc: doc["git"].__setitem__(
                "archiveSha256", sha(b"other")),
            "git bytes": lambda doc: doc["git"].__setitem__("bytes", 1),
            "flatpak tool": lambda doc: doc.__setitem__(
                "flatpakSha256", "sha256:" + "0" * 64),
            "node": lambda doc: doc.__setitem__("nodeVersion", "v0.0.0"),
            "addons": lambda doc: doc.__setitem__("nativeAddons", 2),
            "stage": lambda doc: doc["stage"].__setitem__(
                "identity", sha(b"other stage")),
            "binding": lambda doc: doc.__setitem__(
                "bindingSha256", sha(b"other binding")),
            "run": lambda doc: doc["run"].__setitem__("attempt", 2),
            "checks": lambda doc: doc["checks"].__setitem__(
                "gitRunsInRuntime", "NOT_RUN"),
            "subject": lambda doc: doc.__setitem__("subject", "bundle"),
            "bundle": lambda doc: doc.__setitem__("bundleSha256", sha(b"x")),
        }
        for label, mutate in cases.items():
            with self.subTest(label):
                doc = json.loads(json.dumps(base))
                mutate(doc)
                payload = (json.dumps(doc, sort_keys=True, separators=(",", ":"))
                           + "\n").encode()
                with self.refusal():
                    module._validate_runtime_record(
                        payload, context=context, lane_input=lane,
                        staged=staged, git_tree=git_tree,
                        tools_lock=self.tools_lock)
        with patch.object(flatpak_git, "GIT_FILES", dict(git_tree.files)):
            archive = git_tree.archive
            raw_archive = bytearray(archive.read_bytes())
            index = raw_archive.find(b"fixture git")
            self.assertGreater(index, 0)
            raw_archive[index] ^= 1
            tampered = self.directory / "tampered-extra.tar"
            tampered.write_bytes(bytes(raw_archive))
            with self.refusal():
                flatpak_git.read_git_archive(
                    tampered, self.directory / "tampered-tree")
        with self.subTest("altered record JSON"):
            bad = base | {"git": {**base["git"], "version": "2.56.1"}}
            bad["extra"] = True
            with self.refusal():
                module._validate_runtime_record(
                    (json.dumps(bad, sort_keys=True, indent=1) + "\n").encode(),
                    context=context, lane_input=lane, staged=staged,
                    git_tree=git_tree, tools_lock=self.tools_lock)

    def test_runtime_record_types_are_strict_for_every_candidate_field(self):
        lane, agent = self.inputs("linux")
        staged = self.stage(lane, agent, "strict-type-stage")
        git_tree = dataclasses.replace(
            self.fixture_git_tree("strict-type-git"), archive_bytes=1)
        context = {"run_id": 1, "attempt": 1,
                   "workflow_sha": self.head_sha}
        base = {
            "schemaVersion": 1,
            "kind": "intcad-client-flatpak-runtime-check",
            "run": {"id": 1, "attempt": 1,
                    "workflowSha": self.head_sha},
            "bindingSha256": lane.shared.binding_sha256,
            "version": lane.shared.version,
            "stage": {"identity": staged.identity},
            "runtime": {"ref": fanout.FLATPAK_RUNTIME,
                        "commit": fanout.FLATPAK_RUNTIME_COMMITS["runtime"]},
            "sdk": {"ref": fanout.FLATPAK_SDK,
                    "commit": fanout.FLATPAK_RUNTIME_COMMITS["sdk"]},
            "git": {"version": "2.56.1",
                    "archiveSha256": git_tree.archive_sha256,
                    "bytes": 1},
            "nodeVersion": "v22.23.4",
            "nativeAddons": 1,
            "flatpakSha256": self.tools_lock.tool("flatpak").executable_sha256,
            "subject": "staged-tree",
            "bundleSha256": None,
            "checks": {
                "nodeRunsInRuntime": "PASS",
                "nativeAddonsLoadInRuntime": "PASS",
                "gitRunsInRuntime": "PASS",
                "agentSmokeInRuntime": "NOT_RUN"},
        }
        raw = (json.dumps(base, sort_keys=True, separators=(",", ":")) + "\n").encode()
        record = module._validate_runtime_record(
            raw, context=context, lane_input=lane, staged=staged,
            git_tree=git_tree, tools_lock=self.tools_lock)
        self.assertEqual((record.node_version, record.native_addons,
                          record.git_archive_sha256),
                         ("v22.23.4", 1, git_tree.archive_sha256))
        true_cases = {
            "schemaVersion": lambda d: d.__setitem__("schemaVersion", True),
            "run.id": lambda d: d["run"].__setitem__("id", True),
            "run.attempt": lambda d: d["run"].__setitem__("attempt", True),
            "git.bytes": lambda d: d["git"].__setitem__("bytes", True),
            "nativeAddons": lambda d: d.__setitem__("nativeAddons", True),
        }
        float_cases = {
            "schemaVersion": lambda d: d.__setitem__("schemaVersion", 1.0),
            "run.id": lambda d: d["run"].__setitem__("id", 1.0),
            "run.attempt": lambda d: d["run"].__setitem__("attempt", 1.0),
            "git.bytes": lambda d: d["git"].__setitem__("bytes", 1.0),
            "nativeAddons": lambda d: d.__setitem__("nativeAddons", 1.0),
        }
        string_cases = {
            "schemaVersion": lambda d: d.__setitem__("schemaVersion", "1"),
            "run.id": lambda d: d["run"].__setitem__("id", "1"),
            "run.attempt": lambda d: d["run"].__setitem__("attempt", "1"),
            "git.bytes": lambda d: d["git"].__setitem__("bytes", "1"),
            "nativeAddons": lambda d: d.__setitem__("nativeAddons", "1"),
        }
        other_cases = {
            "kind": lambda d: d.__setitem__("kind", 1),
            "run missing id": lambda d: d["run"].pop("id"),
            "run extra field": lambda d: d["run"].__setitem__("extra", 1),
            "run.workflowSha": lambda d: d["run"].__setitem__("workflowSha", 1),
            "bindingSha256": lambda d: d.__setitem__("bindingSha256", 1),
            "version": lambda d: d.__setitem__("version", 1),
            "stage": lambda d: d.__setitem__("stage", 1),
            "stage extra field": lambda d: d["stage"].__setitem__("extra", 1),
            "stage.identity": lambda d: d["stage"].__setitem__("identity", 1),
            "runtime": lambda d: d.__setitem__("runtime", 1),
            "runtime.ref": lambda d: d["runtime"].__setitem__("ref", 1),
            "runtime.commit": lambda d: d["runtime"].__setitem__("commit", 1),
            "sdk": lambda d: d.__setitem__("sdk", 1),
            "sdk.ref": lambda d: d["sdk"].__setitem__("ref", 1),
            "sdk.commit": lambda d: d["sdk"].__setitem__("commit", 1),
            "git": lambda d: d.__setitem__("git", 1),
            "git.version": lambda d: d["git"].__setitem__("version", 1),
            "git.archiveSha256": lambda d: d["git"].__setitem__("archiveSha256", 1),
            "nodeVersion": lambda d: d.__setitem__("nodeVersion", 1),
            "flatpakSha256": lambda d: d.__setitem__("flatpakSha256", 1),
            "subject": lambda d: d.__setitem__("subject", 1),
            "bundleSha256": lambda d: d.__setitem__("bundleSha256", "none"),
            "checks": lambda d: d.__setitem__("checks", "PASS"),
            "checks missing key": lambda d: d["checks"].pop(
                "agentSmokeInRuntime"),
            "checks extra key": lambda d: d["checks"].__setitem__("extra", "PASS"),
            "checks value type": lambda d: d["checks"].__setitem__(
                "nodeRunsInRuntime", 1),
            "checks value wrong": lambda d: d["checks"].__setitem__(
                "nodeRunsInRuntime", "NOT_RUN"),
        }
        for label, collection in (("true", true_cases), ("float", float_cases),
                                  ("string", string_cases), ("other", other_cases)):
            for field, mutate in collection.items():
                with self.subTest(case=label, field=field):
                    doc = json.loads(json.dumps(base))
                    mutate(doc)
                    payload = (
                        json.dumps(doc, sort_keys=True, separators=(",", ":"))
                        + "\n").encode()
                    with self.refusal():
                        module._validate_runtime_record(
                            payload, context=context, lane_input=lane,
                            staged=staged, git_tree=git_tree,
                            tools_lock=self.tools_lock)

    def test_prepare_runtime_requires_matching_linux_pins_and_unaltered_tree(self):
        if not JAMMY_READY:
            real_tools.missing("requires the measured Jammy tar and gzip")
        self.make_linux_inputs()
        # Wrong Linux pin source/member/stage is refused before staging.
        for label, mutate in (
                ("source", lambda pins: pins["source"].__setitem__(
                    "tree", "0" * 40)),
                ("member", lambda pins: pins["members"].__setitem__(
                    "approval-tar.zip", sha(b"other"))),
                ("stage", lambda pins: pins["stage"].__setitem__(
                    "identity", sha(b"other"))),
        ):
            with self.subTest(pins=label):
                bad = json.loads(self.linux_pins_text)
                mutate(bad)
                env = self.make_job_env()
                env[module.LINUX_PINS_ENV] = json.dumps(
                    bad, sort_keys=True, separators=(",", ":"))
                with self.refusal():
                    module.prepare_from_environment(
                        env, reader=FakeReader(self.routes()), image=JAMMY,
                        now=NOW, token="fixture-read-token")
        # Altered downloaded Linux outer member: update both the outer record
        # and the upload digest, but the pinned member hash must still refuse.
        prepared, prep_env, prep_out, prep_root = self.prepare()
        # Tamper the prepared staged tree and handoff before the runtime step.
        stage_file = prep_root / "staged" / "stage" / "bin" / "intcad"
        original = stage_file.read_bytes()
        stage_file.write_bytes(original + b"!")
        env = dict(prep_env)
        env["INTCAD_FLATPAK_PREPARE_SHA256"] = prep_out["handoff_sha256"]
        env.pop(module.TOKEN_ENV, None)
        with self.refusal():
            module.runtime_from_environment(
                env, host_check=lambda _lock: None,
                build_git_tree=lambda *a, **k: self.fail("runtime must not run"),
                check_runtime=lambda *a, **k: self.fail("runtime must not run"))
        stage_file.write_bytes(original)
        # A tampered prepare handoff is refused before parsing.
        handoff_path = prep_root / "handoff.json"
        original_handoff = handoff_path.read_bytes()
        handoff_path.write_bytes(original_handoff + b" ")
        with self.refusal():
            module.runtime_from_environment(
                env, host_check=lambda _lock: None,
                build_git_tree=lambda *a, **k: self.fail("runtime must not run"),
                check_runtime=lambda *a, **k: self.fail("runtime must not run"))
        handoff_path.write_bytes(original_handoff)

    def test_runtime_step_is_credential_free_and_cli_prints_fixed_categories(self):
        env = self.linux_env if hasattr(self, "linux_env") else self.make_env("msi")[0]
        env = dict(env)
        env["RUNNER_TEMP"] = str(self.new_runner())
        env["GITHUB_OUTPUT"] = str(self.new_output())
        env[module.TOKEN_ENV] = "fixture-read-token"
        for phase in ("provision", "runtime", "pins"):
            stdout, stderr = io.StringIO(), io.StringIO()
            with redirect_stdout(stdout), redirect_stderr(stderr):
                code = module.main([phase], environ=env)
            self.assertEqual(code, 1)
            self.assertEqual(stdout.getvalue(), "")
            self.assertIn("refused", stderr.getvalue().lower())
            self.assertNotIn("fixture-read-token", stderr.getvalue())
        for phase, target, error in (
                ("provision", "provision_from_environment",
                 package_inputs.Refused(f"{SENTINEL} /secret/path")),
                ("prepare", "prepare_from_environment",
                 package_inputs.Refused(f"{SENTINEL} candidate/desktop")),
                ("assemble", "assemble_from_environment",
                 producer.Refused(f"{SENTINEL} /secret/path")),
                ("runtime", "runtime_from_environment",
                 RuntimeError(f"{SENTINEL} /secret/token")),
                ("assemble", "assemble_from_environment",
                 package_inputs.Refused(f"{SENTINEL} /secret/path")),
                ("pins", "emit_pins_from_environment",
                 ValueError(f"{SENTINEL} handoff/path")),
        ):
            clean = {key: value for key, value in env.items()
                     if key != module.TOKEN_ENV}
            stdout, stderr = io.StringIO(), io.StringIO()
            with patch.object(module, target, side_effect=error), \
                    redirect_stdout(stdout), redirect_stderr(stderr):
                code = module.main([phase], environ=clean)
            self.assertEqual(code, 1)
            output = stdout.getvalue() + stderr.getvalue()
            self.assertNotIn(SENTINEL, output)
            self.assertNotIn(str(self.directory), output)
            expected = (module.REFUSED_MESSAGE
                        if isinstance(error, (package_inputs.Refused,
                                              module.producer.Refused))
                        else module.FAILED_MESSAGE)
            self.assertEqual(stdout.getvalue(), "")
            self.assertEqual(stderr.getvalue().strip(), expected)

    def test_cli_surfaces_fixed_refusal_reason_without_input_echo(self):
        env = self.make_env("msi")[0]
        env = dict(env)
        env[module.TOKEN_ENV] = "fixture-read-token"
        reason = "existing flatpak differs from the pinned tool lock"
        cases = (
            ("provision", "provision_from_environment", module.Refused(reason),
             f"{module.REFUSED_MESSAGE} {reason}"),
            ("assemble", "assemble_from_environment",
             module.producer.Refused(reason), f"{module.REFUSED_MESSAGE} {reason}"),
            ("prepare", "prepare_from_environment",
             module.Refused(f"{SENTINEL} /secret/path"), module.REFUSED_MESSAGE),
            ("runtime", "runtime_from_environment",
             RuntimeError(f"{SENTINEL} https://example.test/api"),
             module.FAILED_MESSAGE),
        )
        for phase, target, error, expected in cases:
            clean = {key: value for key, value in env.items()
                     if key != module.TOKEN_ENV}
            stdout, stderr = io.StringIO(), io.StringIO()
            with patch.object(module, target, side_effect=error), \
                    redirect_stdout(stdout), redirect_stderr(stderr):
                code = module.main([phase], environ=clean)
            self.assertEqual(code, 1)
            self.assertEqual(stdout.getvalue(), "")
            self.assertEqual(stderr.getvalue().strip(), expected)
            output = stdout.getvalue() + stderr.getvalue()
            self.assertNotIn(SENTINEL, output)
            self.assertNotIn("example.test", output)
            self.assertNotIn(str(self.directory), output)

    def test_cli_argument_errors_print_only_fixed_category(self):
        env = self.make_env("msi")[0]
        env = dict(env)
        env[module.TOKEN_ENV] = "fixture-read-token"
        cases = (
            ["invalid-" + SENTINEL],
            ["invalid-" + SENTINEL, "assemble"],
            ["assemble", "extra-" + SENTINEL],
            ["assemble", "pins", "--" + SENTINEL],
            ["--" + SENTINEL],
            ["-h"],
            ["--help"],
            [],
        )
        for argv in cases:
            with self.subTest(argv=argv):
                stdout, stderr = io.StringIO(), io.StringIO()
                with redirect_stdout(stdout), redirect_stderr(stderr):
                    code = module.main(argv, environ=env)
                self.assertEqual(code, 1)
                self.assertEqual(stdout.getvalue(), "")
                self.assertEqual(stderr.getvalue().strip(),
                                 module.REFUSED_MESSAGE)
                output = stdout.getvalue() + stderr.getvalue()
                self.assertNotIn(SENTINEL, output)
                self.assertNotIn("usage", output.lower())
                self.assertNotIn("fixture-read-token", output)
                self.assertNotIn(str(self.directory), output)

    def test_runtime_from_environment_refuses_a_token(self):
        env = self.make_env("msi")[0]
        env[module.TOKEN_ENV] = "fixture-read-token"
        with self.refusal():
            module.runtime_from_environment(env)


class FlatpakArchiveLimitTests(FlatpakWorkflowFixture):
    def test_linux_outer_uses_shared_limits_and_streams_members(self):
        if not JAMMY_READY:
            real_tools.missing("requires the measured Jammy tar and gzip")
        self.make_linux_inputs()
        real_members = inputs_workflow.member_limits

        def tight(lane):
            limits = dict(real_members(lane))
            if lane == "linux":
                limits["auxiliary.zip"] = 1
            return limits

        with patch.object(inputs_workflow, "member_limits", side_effect=tight):
            with self.refusal():
                module.prepare_from_environment(
                    self.make_job_env(), reader=FakeReader(self.routes()),
                    image=JAMMY, now=NOW, token="fixture-read-token")
        with patch.object(inputs_workflow, "upload_limit", return_value=1):
            with self.refusal():
                module.prepare_from_environment(
                    self.make_job_env(), reader=FakeReader(self.routes()),
                    image=JAMMY, now=NOW, token="fixture-read-token")

        real_read = intake._read_zip_entries

        def guarded(path, limits):
            if Path(path).name == "linux-inputs-upload.zip":
                raise AssertionError(
                    "the Linux outer upload was read as whole members")
            return real_read(path, limits)

        env = self.make_job_env()
        with patch.object(intake, "_read_zip_entries", side_effect=guarded):
            module.prepare_from_environment(
                env, reader=FakeReader(self.routes()), image=JAMMY,
                now=NOW, token="fixture-read-token")


class HandoffIdentityTests(unittest.TestCase):
    """Strict handoff schema and run identities reject bool/float/string ints."""

    def setUp(self):
        digest = "sha256:" + "b" * 64
        commit = "c" * 40
        self.context = {"run_id": 1, "attempt": 1, "workflow_sha": "a" * 40}
        self.prepare = {
            "schemaVersion": 1,
            "kind": "intcad-client-flatpak-runtime-handoff",
            "run": {"id": 1, "attempt": 1,
                    "workflowSha": self.context["workflow_sha"]},
            "version": "0.1.4",
            "bindingSha256": digest,
            "source": {"revision": commit, "tree": "d" * 40,
                       "lockSha256": digest},
            "sourceDateEpoch": "1797316305",
            "toolLockSha256": digest,
            "linuxPinsSha256": digest,
            "stage": {
                "identity": digest,
                "files": {"bin/intcad": {
                    "size": 1, "mode": "0755", "sha256": digest}},
            },
            "predictedTarball": {
                "name": "intcad-0.1.4-linux-x86_64.tar.gz",
                "sha256": digest, "bytes": 1},
            "runtime": {
                "ref": fanout.FLATPAK_RUNTIME,
                "commit": fanout.FLATPAK_RUNTIME_COMMITS["runtime"]},
            "sdk": {
                "ref": fanout.FLATPAK_SDK,
                "commit": fanout.FLATPAK_RUNTIME_COMMITS["sdk"]},
        }
        pin = {"name": "intcad-release-admission", "artifactId": 1,
               "digest": digest, "size": 1}
        members = {
            name: digest for name in module.FLATPAK_MEMBERS
        }
        platform, target = package_assemble.LANE_PLATFORMS["linux"]
        self.inputs = {
            "schemaVersion": 1,
            "kind": "intcad-client-flatpak-inputs-handoff",
            "run": {"id": 1, "attempt": 1,
                    "workflowSha": self.context["workflow_sha"]},
            "version": "0.1.4",
            "bindingSha256": digest,
            "source": {"revision": commit, "tree": "d" * 40,
                       "lockSha256": digest},
            "sourceDateEpoch": "1797316305",
            "toolLockSha256": digest,
            "linuxPinsSha256": digest,
            "linux": {
                "upload": {
                    "artifactName": "intcad-package-inputs-linux",
                    "artifactId": 920001, "digest": digest},
                "stage": {
                    "identity": digest,
                    "auxiliaryMember": "auxiliary.zip",
                    "auxiliarySha256": digest,
                    "predictedTarball": {
                        "name": "intcad-0.1.4-linux-x86_64.tar.gz",
                        "sha256": digest, "bytes": 1},
                },
            },
            "artifacts": {
                label: dict(pin, name=f"intcad-{label}-artifact")
                for label in ("admission", "payload", "receipt", "agentTree")
            },
            "agent": {
                "lane": "linux", "platform": platform, "target": target,
                "treeSha256": digest, "recordSha256": digest,
            },
            "runtime": {
                "artifactName": module.RUNTIME_ARTIFACT_NAME,
                "artifactId": 930001, "digest": digest,
                "members": {
                    "runtime.json": digest, "extra.tar": digest},
            },
            "members": members,
            "formats": {"flatpak": {
                "approvalMember": "approval-flatpak.zip",
                "approvalArchiveSha256": members["approval-flatpak.zip"],
                "approvalSha256": digest,
                "approvalArtifact": "intcad-flatpak-approval",
                "evidence": {
                    key: {"member": f"evidence-flatpak-{key}.json",
                          "sha256": digest}
                    for key in ("runtimeAbi", "toolchain")
                },
            }},
            "gitSource": {
                "tool": flatpak_git.SOURCE_TOOL,
                "version": flatpak_git.GIT_VERSION,
                "member": module.GIT_SOURCE_MEMBER,
                "memberSha256": digest, "bytes": 1,
            },
        }

    def test_prepare_handoff_schema_and_run_identity_are_strict_ints(self):
        module._validate_prepare_handoff(self.prepare, self.context)
        mutations = {
            "schemaVersion": lambda d, v: d.__setitem__("schemaVersion", v),
            "run.id": lambda d, v: d["run"].__setitem__("id", v),
            "run.attempt": lambda d, v: d["run"].__setitem__("attempt", v),
        }
        for field, mutate in mutations.items():
            for value in (True, 1.0, "1"):
                with self.subTest(field=field, value=value):
                    document = json.loads(json.dumps(self.prepare))
                    mutate(document, value)
                    with self.assertRaises(package_inputs.Refused):
                        module._validate_prepare_handoff(document, self.context)

    def test_inputs_handoff_schema_and_run_identity_are_strict_ints(self):
        module._validate_flatpak_handoff(self.inputs)
        mutations = {
            "schemaVersion": lambda d, v: d.__setitem__("schemaVersion", v),
            "run.id": lambda d, v: d["run"].__setitem__("id", v),
            "run.attempt": lambda d, v: d["run"].__setitem__("attempt", v),
        }
        for field, mutate in mutations.items():
            for value in (True, 1.0, "1"):
                with self.subTest(field=field, value=value):
                    document = json.loads(json.dumps(self.inputs))
                    mutate(document, value)
                    with self.assertRaises(package_inputs.Refused):
                        module._validate_flatpak_handoff(document)


class HostProvisionTests(FlatpakWorkflowFixture):
    def healthy_state(self):
        lock = self.tools_lock
        return {
            "exe": {
                "/usr/bin/flatpak": lock.tool("flatpak").executable_sha256,
                "/usr/bin/ostree": lock.tool("ostree").executable_sha256,
                "/usr/bin/tar": producer.JAMMY_TOOLS["tar"],
                "/usr/bin/gzip": producer.JAMMY_TOOLS["gzip"],
            },
            "present": {str(module.FLATPAK_BIN), str(module.OSTREE_BIN),
                        str(module.DBUS_RUN_SESSION), str(module.BWRAP),
                        str(module.FLATPAK_VALIDATOR)},
            "socket": True,
            "probe": 0,
            "calls": [],
        }

    def run_provision(self, state, env=None):
        env = self.make_env("msi")[0] if env is None else env
        env["RUNNER_TEMP"] = str(self.new_runner())
        env.pop(module.TOKEN_ENV, None)

        def measure(path):
            return state["exe"].get(str(path))

        def present(path):
            return str(path) in state["present"] or str(path) in state["exe"]

        def probe(argv, *, timeout=600):
            argv = [str(part) for part in argv]
            state["calls"].append(argv)
            if any("apt-get" in part for part in argv):
                if state["probe"]:
                    return state["probe"]
                if "install" in argv:
                    for path in ("/usr/bin/flatpak", "/usr/bin/ostree"):
                        name = Path(path).name
                        state["exe"][path] = self.tools_lock.tool(
                            name).executable_sha256
                return 0
            if any("bwrap" in part for part in argv):
                return state["bwrap_probe"]
            if any("dbus-run-session" in part for part in argv):
                return state["dbus_probe"]
            return 0

        state.setdefault("bwrap_probe", 0)
        state.setdefault("dbus_probe", 0)
        with patch.object(module, "_os_release", return_value={
                "ID": "ubuntu", "VERSION_ID": "22.04"}), \
                patch.object(module, "_machine", return_value="x86_64"), \
                patch.object(module, "_measure_program", side_effect=measure), \
                patch.object(module, "_path_exists", side_effect=present), \
                patch.object(module, "_path_is_socket",
                             side_effect=lambda _path: state["socket"]), \
                patch.object(module, "_run_probe", side_effect=probe):
            return module.provision_from_environment(env), state

    def test_already_provisioned_host_is_measured_without_apt(self):
        state = self.healthy_state()
        facts, state = self.run_provision(state)
        self.assertEqual(facts["flatpak"],
                         self.tools_lock.tool("flatpak").executable_sha256)
        self.assertFalse(any("apt-get" in argv for argv in state["calls"]))
        self.assertTrue(any("bwrap" in " ".join(argv) for argv in state["calls"]))

    def test_missing_flatpak_is_installed_at_pinned_version_then_verified(self):
        state = self.healthy_state()
        state["exe"].pop("/usr/bin/flatpak")
        state["present"].discard(str(module.FLATPAK_BIN))
        facts, state = self.run_provision(state)
        self.assertEqual(facts["flatpak"],
                         self.tools_lock.tool("flatpak").executable_sha256)
        apt = [argv for argv in state["calls"]
               if any("apt-get" in part for part in argv)]
        self.assertEqual(len(apt), 2)
        self.assertIn("update", apt[0])
        install = " ".join(apt[1])
        self.assertIn("install", install)
        self.assertIn("flatpak=" + self.tools_lock.tool("flatpak").version,
                      install)
        self.assertIn("Dir::Etc::sourcelist=", install)

    def test_provisioning_failure_and_drift_fail_closed(self):
        state = self.healthy_state()
        state["exe"].pop("/usr/bin/flatpak")
        state["present"].discard(str(module.FLATPAK_BIN))
        state["probe"] = 1
        with self.assertRaisesRegex(package_inputs.Refused, "apt update|provision"):
            self.run_provision(state)
        drift = self.healthy_state()
        drift["exe"]["/usr/bin/flatpak"] = sha(b"drifted flatpak")
        with self.assertRaisesRegex(package_inputs.Refused, "differs"):
            self.run_provision(drift)

    def test_every_missing_host_prerequisite_fails_closed(self):
        cases = {
            "dbus-run-session": lambda state: (
                state["present"].discard(str(module.DBUS_RUN_SESSION))),
            "bwrap": lambda state: state["present"].discard(str(module.BWRAP)),
            "flatpak-validate-icon": lambda state: state["present"].discard(
                str(module.FLATPAK_VALIDATOR)),
            "system bus": lambda state: state.__setitem__("socket", False),
            "dbus probe": lambda state: state.__setitem__("dbus_probe", 1),
            "user namespaces": lambda state: state.__setitem__("bwrap_probe", 1),
            "tar": lambda state: state["exe"].__setitem__(
                "/usr/bin/tar", sha(b"other tar")),
            "gzip": lambda state: state["exe"].__setitem__(
                "/usr/bin/gzip", sha(b"other gzip")),
            "ostree": lambda state: state["exe"].__setitem__(
                "/usr/bin/ostree", sha(b"other ostree")),
        }
        for label, change in cases.items():
            with self.subTest(label):
                state = self.healthy_state()
                change(state)
                with self.assertRaises(package_inputs.Refused):
                    self.run_provision(state)


class PinsRefusalTests(FlatpakWorkflowFixture):
    def test_control_assemble_refuses_altered_linux_source_runtime_tree_and_record(self):
        if not JAMMY_READY:
            real_tools.missing("requires the measured Jammy tar and gzip")
        self.make_linux_inputs()
        prepared, prep_env, prep_out, prep_root = self.prepare()
        git_tree = self.fixture_git_tree()
        with patch.object(flatpak_git, "GIT_FILES", dict(git_tree.files)):
            record, runtime_env, publish = self.runtime(
                prep_env, prep_out, prep_root, git_tree=git_tree)
        # Altered source: the Linux outer upload's member differs from pins.
        # Rebuild with one altered inner member while keeping exact names.
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", compression=ZIP_DEFLATED) as archive:
            for path in sorted(self.linux_publish.iterdir(),
                               key=lambda item: item.name):
                raw = path.read_bytes()
                if path.name == "approval-tar.zip":
                    raw = raw + b"!"
                archive.writestr(path.name, raw)
        altered_outer = buffer.getvalue()
        self.replace("intcad-package-inputs-linux", 920001, altered_outer)
        env = self.make_job_env()
        with self.refusal():
            module.prepare_from_environment(
                env, reader=FakeReader(self.routes()), image=JAMMY, now=NOW,
                token="fixture-read-token")
        # Restore the trusted Linux upload.
        self.replace("intcad-package-inputs-linux", 920001,
                     self.linux_outer_bytes)

        # Altered runtime tree: flip a byte in extra.tar while the outer
        # upload metadata and digest are honestly updated.
        bad_bytes = bytearray(git_tree.archive.read_bytes())
        index = bad_bytes.find(b"fixture git")
        self.assertGreater(index, 0)
        bad_bytes[index] ^= 1
        runtime_tree = bytes(bad_bytes)
        bad_publish = publish.parent / "bad-publish"
        bad_publish.mkdir(mode=0o700)
        (bad_publish / "runtime.json").write_bytes(
            (publish / "runtime.json").read_bytes())
        (bad_publish / "extra.tar").write_bytes(runtime_tree)
        wrapped = outer_zip(bad_publish)
        self.replace(module.RUNTIME_ARTIFACT_NAME, 930001, wrapped)
        self.runtime_outer_bytes = wrapped
        self.runtime_artifact_id = 930001
        with patch.object(flatpak_git, "GIT_FILES", dict(git_tree.files)):
            with self.refusal():
                self.control_assemble()
        # Altered record: a changed runtime field in an honestly uploaded
        # member is refused by the record validation.
        doc = json.loads((publish / "runtime.json").read_bytes())
        doc["git"]["version"] = "2.56.0"
        bad_record = publish.parent / "bad-record-publish"
        bad_record.mkdir(mode=0o700)
        (bad_record / "runtime.json").write_bytes(
            (json.dumps(doc, sort_keys=True, separators=(",", ":")) + "\n").encode())
        (bad_record / "extra.tar").write_bytes(git_tree.archive.read_bytes())
        wrapped = outer_zip(bad_record)
        self.replace(module.RUNTIME_ARTIFACT_NAME, 930001, wrapped)
        self.runtime_outer_bytes = wrapped
        self.runtime_artifact_id = 930001
        with patch.object(flatpak_git, "GIT_FILES", dict(git_tree.files)):
            with self.refusal():
                self.control_assemble()
        # Restore a valid runtime upload and check tampered publish/handoff at pins.
        self.replace(module.RUNTIME_ARTIFACT_NAME, 930001,
                     outer_zip(publish))
        self.runtime_outer_bytes = outer_zip(publish)
        self.runtime_artifact_id = 930001
        handoff, ctl_env, ctl_out = self.control_assemble()
        git_file = Path(ctl_out["publish_git_source"]) / module.GIT_SOURCE_MEMBER
        original_git = git_file.read_bytes()
        git_file.write_bytes(original_git + b"!")
        with self.subTest("tampered git source publish"):
            with self.refusal():
                self.emit_pins(ctl_env, ctl_out)
        git_file.write_bytes(original_git)
        with self.subTest("tampered handoff digest"):
            with self.refusal():
                self.emit_pins(ctl_env, ctl_out,
                               **{"INTCAD_PACKAGE_INPUTS_HANDOFF_SHA256": sha(b"x")})
        with self.subTest("same upload IDs"):
            with self.refusal():
                self.emit_pins(ctl_env, ctl_out,
                               **{module.GIT_UPLOAD_ID_ENV: "940001"})
        # The control job independently requires the runtime job to have
        # succeeded and the Linux inputs job to be present.
        runtime_job = next(job for job in self.jobs
                           if job["name"] == module.RUNTIME_JOB_NAME)
        runtime_job["conclusion"] = "failure"
        with self.subTest("runtime job failed"):
            with self.refusal():
                self.control_assemble()
        runtime_job["conclusion"] = "success"
        # The intact state still emits the exact pins.
        text, pins, _ = self.emit_pins(ctl_env, ctl_out)
        self.assertEqual(pins["gitSource"]["memberSha256"], sha(GIT_SOURCE))
        self.assertEqual(text, json.dumps(
            pins, sort_keys=True, separators=(",", ":")))


class _OfflineResponse:
    def __init__(self, raw):
        self._raw = raw

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        return False

    def read(self, size=-1):
        if size is None or size < 0:
            data, self._raw = self._raw, b""
            return data
        data, self._raw = self._raw[:size], self._raw[size:]
        return data


class _OfflineOpener:
    def __init__(self, routes, *, third_run_id=None):
        self.reader = FakeReader(routes)
        self.third_run_id = third_run_id
        self.requests = []

    def open(self, request, timeout=None):
        path = request.full_url.removeprefix("https://api.github.com/")
        self.requests.append(path)
        if (self.third_run_id is not None
                and f"/runs/{self.third_run_id}" in path):
            raise AssertionError(f"third run route reached transport: {path}")
        return _OfflineResponse(self.reader.fetch(path, 64 * 1024 * 1024))


class ReuseFlatpakWorkflowTests(ReuseFixture, FlatpakWorkflowFixture):
    def ensure_flatpak_new_jobs(self):
        names = {row["name"] for row in self.new_jobs}
        for name in (module.LINUX_INPUTS_JOB_NAME, module.RUNTIME_JOB_NAME):
            if name not in names:
                self.new_jobs.append({
                    "id": 149700020000 + len(self.new_jobs),
                    "run_id": self._new_run_id(),
                    "run_attempt": 1, "head_sha": self.head_sha,
                    "name": name, "status": "completed",
                    "conclusion": "success",
                    "workflow_name":
                        "Protected Client release qualification",
                })

    def _new_run_id(self):
        return self.reuse["sourceRunId"] + 1000

    def new_flatpak_env(self, runtime_id, runtime_digest, *, runner=None,
                        output=None):
        runner = self.new_runner() if runner is None else runner
        output = self.new_output() if output is None else output
        env = self.new_input_env("linux", runner, output)
        env.pop("INTCAD_PACKAGE_INPUTS_LANE", None)
        env["INTCAD_FLATPAK_LINUX_PINS"] = self.new_linux_pins_text
        env[module.RUNTIME_ARTIFACT_ID_ENV] = str(runtime_id)
        env[module.RUNTIME_ARTIFACT_DIGEST_ENV] = runtime_digest
        return env

    def install_new_runtime(self, publish, artifact_id=1930001):
        wrapped = outer_zip(publish)
        name = module.RUNTIME_ARTIFACT_NAME
        self.new_records[name] = self.record(
            artifact_id, name, wrapped, run_id=self._new_run_id(),
            head_sha=self.head_sha)
        self.new_blobs[name] = wrapped
        return wrapped

    def test_prepare_and_assemble_without_injected_reader_reuse_old_run(self):
        if not JAMMY_READY:
            real_tools.missing("requires the measured Jammy tar and gzip")
        handoff, self.new_linux_pins, self.new_linux_pins_text = (
            self.assemble_new_inputs("linux"))
        self.assertEqual(handoff["run"]["id"], self._new_run_id())
        self.assertEqual(handoff["reuse"], self.reuse)
        self.ensure_flatpak_new_jobs()
        self.new_linux_stage = handoff["stage"]

        prepare_env = self.new_flatpak_env(0, "sha256:" + "0" * 64)
        opener = _OfflineOpener(self.routes(), third_run_id=RUN_ID + 777)
        with patch.object(package_inputs, "build_opener",
                          return_value=opener):
            prepared = module.prepare_from_environment(
                prepare_env, reader=None, image=JAMMY, now=NOW,
                token="fixture-read-token")
        prepare_outputs = read_outputs(Path(prepare_env["GITHUB_OUTPUT"]))
        self.assertEqual(prepared["linuxPinsSha256"],
                         sha(self.new_linux_pins_text.encode()))
        self.assertTrue(any(
            f"/runs/{RUN_ID}/" in path for path in opener.requests))

        runtime_env = dict(prepare_env)
        runtime_env["GITHUB_OUTPUT"] = str(self.new_output())
        runtime_env["INTCAD_FLATPAK_PREPARE_SHA256"] = (
            prepare_outputs["handoff_sha256"])
        runtime_env.pop(module.TOKEN_ENV, None)
        git_tree = self.fixture_git_tree(name="reuse-runtime-git")
        runner = SimulatedRuntimeFlatpak(self)

        def build(_lock, _home, _work, **_options):
            return git_tree

        with patch.object(flatpak_git, "GIT_FILES", dict(git_tree.files)):
            record = module.runtime_from_environment(
                runtime_env, runner=runner,
                flatpak=self.fixture_flatpak(),
                host_check=lambda _lock: None, build_git_tree=build)
        self.assertEqual(record["run"]["id"], self._new_run_id())
        publish = Path(read_outputs(
            Path(runtime_env["GITHUB_OUTPUT"]))["publish"])
        wrapped = self.install_new_runtime(publish)
        assemble_env = self.new_flatpak_env(
            self.new_records[module.RUNTIME_ARTIFACT_NAME]["id"], sha(wrapped))
        assemble_opener = _OfflineOpener(
            self.routes(), third_run_id=RUN_ID + 777)
        with patch.object(package_inputs, "build_opener",
                          return_value=assemble_opener), \
                patch.object(flatpak_git, "GIT_FILES",
                             dict(git_tree.files)):
            control = module.assemble_from_environment(
                assemble_env, reader=None,
                opener=Opener(self.bodies_packaging), image=JAMMY, now=NOW,
                token="fixture-read-token")
        self.assertEqual(control["reuse"], self.reuse)
        self.assertEqual(control["run"]["id"], self._new_run_id())
        self.assertEqual(control["reuse"]["sourceRunId"], RUN_ID)
        self.assertTrue(any(
            f"/runs/{RUN_ID}/" in path
            for path in assemble_opener.requests))
        self.assertNotIn(f"/runs/{RUN_ID + 777}/",
                         " ".join(assemble_opener.requests))

    def test_shared_reader_reads_old_run_and_refuses_third_run(self):
        context = {"run_id": self._new_run_id(),
                   "workflow_sha": self.head_sha}
        opener = _OfflineOpener(self.routes(), third_run_id=RUN_ID + 777)
        reuse = self.reuse
        with patch.object(package_inputs, "build_opener",
                          return_value=opener):
            reader = module._flatpak_reader(
                "fixture-token", context, reuse)
        self.assertEqual(reader.allowed_run_ids, frozenset({
            context["run_id"], reuse["sourceRunId"]}))
        old_path = (f"repos/{package_inputs.payload.REPOSITORY}/actions/"
                    f"runs/{RUN_ID}/artifacts?per_page=100&page=1")
        self.assertTrue(reader.fetch(old_path, 4 * 1024 * 1024))
        third_path = (f"repos/{package_inputs.payload.REPOSITORY}/actions/"
                      f"runs/{RUN_ID + 777}/artifacts?per_page=100&page=1")
        with self.assertRaises(package_inputs.Refused):
            reader.fetch(third_path, 4 * 1024 * 1024)
        self.assertEqual(opener.requests, [old_path])


if __name__ == "__main__":
    unittest.main()
