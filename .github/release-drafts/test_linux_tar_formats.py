from copy import deepcopy
import hashlib
import io
import json
import os
from pathlib import Path
import sys
import shutil
import tarfile
import tempfile
import time
import unittest
from contextlib import redirect_stderr
from unittest.mock import patch

import flatpak_git
import linux_tar_formats as formats
import package_inputs_workflow as inputs_workflow
import test_linux_tarball_workflow as base


def pin(raw, mode="0755"):
    return {"size": len(raw), "sha256": "sha256:" + hashlib.sha256(raw).hexdigest(), "mode": mode}


class ArchPackageReadbackTests(unittest.TestCase):
    def test_arch_tar_requires_exact_package_metadata_and_binary_bytes(self):
        expected = {".PKGINFO": pin(b"pkgname = intcad\n", "0644"),
                    "usr/bin/intcad": pin(b"release binary")}
        for content, success in ((b"release binary", True), (b"changed binary", False)):
            with self.subTest(success=success):
                archive = io.BytesIO()
                with tarfile.open(fileobj=archive, mode="w") as output:
                    for name, raw in ((".PKGINFO", b"pkgname = intcad\n"),
                                      ("usr/bin/intcad", content)):
                        entry = tarfile.TarInfo(name)
                        entry.size = len(raw)
                        entry.mode = int(expected[name]["mode"], 8)
                        output.addfile(entry, io.BytesIO(raw))
                archive.seek(0)
                if success:
                    formats.verify_arch_payload(archive, expected)
                else:
                    with self.assertRaisesRegex(formats.Refused, "digest mismatch"):
                        formats.verify_arch_payload(archive, expected)


APPROVED_METADATA = (
    "[Application]\nname=ai.intgral.intcad\nruntime=org.gnome.Platform/x86_64/51\n"
    "sdk=org.gnome.Sdk/x86_64/51\ncommand=intcad\n\n[Context]\nshared=network;ipc;\n"
    "sockets=x11;wayland;\ndevices=dri;\nfilesystems=xdg-documents;~/old-one:ro;~/old-two:ro;\n")
EPOCH = 1797206400  # 2026-12-14T00:00:00Z
METAINFO = b'<component><releases><release version="0.1.4" date="2026-12-14"/></releases></component>\n'
COMMIT = hashlib.sha256(b"fixture commit").hexdigest()


def bundle(*stamps, commit=COMMIT):
    """Bytes shaped like a bundle: each delta time directly before the commit id."""
    return b"head" + b"".join(
        stamp.to_bytes(8, "big") + bytes.fromhex(commit) + b"parts" for stamp in stamps)


class FlatpakProducerTests(unittest.TestCase):
    def produce(self, root, written, *, metainfo=METAINFO, commit=COMMIT + "\n",
                finish=None, extra=None, checked_out=None, timeouts=None):
        stage = root / "stage"
        files = {"bin/intcad": (b"same tar bytes", "0755"),
                 formats.APP_METAINFO: (metainfo, "0644")}
        inventory = {}
        for name, (raw, mode) in files.items():
            path = stage / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
            path.chmod(int(mode, 8))
            inventory[name] = pin(raw, mode)
        assets = {name: root / name for name in ("flatpak", "ostree", "metadata")}
        assets["flatpak"].write_bytes(b"tool fixture")
        assets["ostree"].write_bytes(b"tool fixture")
        assets["metadata"].write_text(APPROVED_METADATA)
        pins = {name: pin(path.read_bytes())["sha256"] for name, path in assets.items()}
        calls = []

        def runner(argv, *, cwd, stdout, **kwargs):
            calls.append([str(part) for part in argv])
            if timeouts is not None:
                timeouts.append(([str(part) for part in argv], kwargs["timeout"]))
            if argv[1] == "build-finish" and finish is not None:
                # build-finish replaces the metadata it is given.
                (cwd / "build/metadata").unlink()
                (cwd / "build/metadata").write_text(finish)
            if argv[1] == "build-bundle":
                Path(argv[-3]).write_bytes(written(int(time.time())))
            if "rev-parse" in argv:
                stdout.write(commit.encode())
                stdout.flush()
            if "checkout" in argv:
                shutil.copytree(cwd / "build", argv[-1])
                if checked_out is not None:
                    checked_out(Path(argv[-1]) / "files")

        output = root / "intcad-0.1.4-linux-x86_64.flatpak"
        options = {} if extra is None else {"extra": extra}
        with patch.object(formats.subprocess, "run", side_effect=runner):
            result = formats.produce_flatpak(stage, inventory, assets=assets, pins=pins,
                                             output=output, version="0.1.4", **options)
        return result, calls

    def test_export_import_and_exact_metadata_readback_return_a_bundle(self):
        with tempfile.TemporaryDirectory() as directory:
            result, calls = self.produce(Path(directory), bundle)
            # The delta's creation time, the one clock reading ostree leaves in
            # a bundle, is replaced by the release time.
            self.assertEqual(result.read_bytes(), bundle(EPOCH))
            self.assertEqual([argv[1] for argv in calls if Path(argv[0]).name == "flatpak"],
                             ["build-finish", "build-export", "build-bundle", "build-import-bundle"])
            self.assertTrue(any("checkout" in argv for argv in calls))
            export = next(argv for argv in calls if argv[1] == "build-export")
            self.assertIn("--timestamp=2026-12-14T00:00:00Z", export)
            # The rewritten bundle, not the first one, is what is read back.
            self.assertLess(
                next(index for index, argv in enumerate(calls) if "rev-parse" in argv),
                next(index for index, argv in enumerate(calls)
                     if argv[1] == "build-import-bundle"))

    def test_bundle_has_its_own_command_limit(self):
        # R1 (real 0.1.4 tree, 152 MB bundle): build-bundle took 205.8 s;
        # build-export 34.3 s and build-import-bundle 34.1 s.
        self.assertEqual((formats.FLATPAK_COMMAND_TIMEOUT, formats.FLATPAK_BUNDLE_TIMEOUT),
                         (180, 900))
        calls = []
        with tempfile.TemporaryDirectory() as directory:
            self.produce(Path(directory), bundle, timeouts=calls)
        limits = {(Path(argv[0]).name, argv[1]): timeout for argv, timeout in calls}
        self.assertEqual(limits.pop(("flatpak", "build-bundle")), 900)
        self.assertIn(("flatpak", "build-export"), limits)
        self.assertIn(("flatpak", "build-import-bundle"), limits)
        self.assertEqual(set(limits.values()), {180})

    def test_final_permissions_are_the_approved_permissions(self):
        # The pinned flatpak rewrites the metadata and reorders its lists.
        reordered = APPROVED_METADATA.replace(
            "xdg-documents;~/old-one:ro;~/old-two:ro;", "~/old-two:ro;xdg-documents;~/old-one:ro;")
        with tempfile.TemporaryDirectory() as directory:
            self.produce(Path(directory), bundle, finish=reordered)
        cases = {
            "added filesystem": APPROVED_METADATA.replace("~/old-two:ro;", "~/old-two:ro;home;"),
            "removed permission": APPROVED_METADATA.replace("network;ipc;", "ipc;"),
            "widened filesystem": APPROVED_METADATA.replace("~/old-one:ro;", "~/old-one;"),
            "repeated entry": APPROVED_METADATA.replace("devices=dri;", "devices=dri;dri;"),
            "added context key": APPROVED_METADATA + "persistent=.config;\n",
            "session bus": APPROVED_METADATA + "\n[Session Bus Policy]\norg.freedesktop.Flatpak=talk\n",
            "environment": APPROVED_METADATA + "\n[Environment]\nLD_PRELOAD=/app/lib/x.so\n",
            "another command": APPROVED_METADATA.replace("command=intcad", "command=sh"),
            "extension point": APPROVED_METADATA.replace(
                "command=intcad\n", "command=intcad\ntags=devel;\n"),
            "no context": APPROVED_METADATA[:APPROVED_METADATA.index("[Context]")],
            "not a keyfile": "permissions\n",
        }
        for label, final in cases.items():
            with self.subTest(label), tempfile.TemporaryDirectory() as directory:
                with self.assertRaisesRegex(formats.Refused, "Flatpak"):
                    self.produce(Path(directory), bundle, finish=final)
                self.assertFalse(
                    (Path(directory) / "intcad-0.1.4-linux-x86_64.flatpak").exists())
        formats.verify_flatpak_metadata(APPROVED_METADATA.encode(), reordered.encode())
        with self.assertRaisesRegex(formats.Refused, "approved metadata"):
            formats.verify_flatpak_metadata(APPROVED_METADATA.encode(),
                                            cases["added filesystem"].encode())

    def test_bundle_without_exactly_one_delta_time_is_refused(self):
        cases = {
            "no delta time": lambda now: b"head" + bytes.fromhex(COMMIT),
            "two delta times": lambda now: bundle(now, now),
            "an old time": lambda now: bundle(now - 3600),
            "another commit": lambda now: bundle(now, commit="0" * 64),
        }
        for label, written in cases.items():
            with self.subTest(label), tempfile.TemporaryDirectory() as directory:
                with self.assertRaisesRegex(formats.Refused, "Flatpak"):
                    self.produce(Path(directory), written)
                self.assertFalse(
                    (Path(directory) / "intcad-0.1.4-linux-x86_64.flatpak").exists())
        for label, options in {
            "commit id": {"commit": "not a commit\n"},
            "release date": {"metainfo": METAINFO.replace(b"0.1.4", b"0.1.5")},
        }.items():
            with self.subTest(label), tempfile.TemporaryDirectory() as directory:
                with self.assertRaises(formats.Refused):
                    self.produce(Path(directory), bundle, **options)

    def test_delta_time_is_found_only_directly_before_the_commit(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "bundle"
            now = 1_800_000_000
            # The same eight bytes elsewhere, and the commit id elsewhere, stay.
            raw = now.to_bytes(8, "big") + b"x" + bytes.fromhex(COMMIT) + bundle(now)
            path.write_bytes(raw)
            formats.fix_delta_time(path, COMMIT, EPOCH, now - 2, now + 2)
            self.assertEqual(path.read_bytes(),
                             now.to_bytes(8, "big") + b"x" + bytes.fromhex(COMMIT) + bundle(EPOCH))


# An approved extra tree, as the Flatpak inputs carry Git: path -> (bytes, mode).
EXTRA = {
    "bin/git": (b"\x7fELF fixture git\n", "0755"),
    "libexec/git-core/git-remote-https": (b"\x7fELF fixture remote\n", "0755"),
    "share/git-core/templates/description": (b"Unnamed repository\n", "0644"),
    "share/doc/intcad/GIT-COPYING.txt": (b"GPL v2\n", "0644"),
}
EXTRA_FILES = {name: pin(raw, mode) for name, (raw, mode) in EXTRA.items()}


def extra_tree(root, files=EXTRA):
    for name, (raw, mode) in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)
        path.chmod(int(mode, 8))
    return root


def extra_archive(path, members):
    """A plain tar from (name, bytes, mode, changes) rows; changes set TarInfo fields."""
    with tarfile.open(path, "x", format=tarfile.USTAR_FORMAT) as archive:
        for name, raw, mode, changes in members:
            item = tarfile.TarInfo(name)
            item.size, item.mode = len(raw), int(mode, 8)
            for key, value in changes.items():
                setattr(item, key, value)
            archive.addfile(item, io.BytesIO(raw) if item.isreg() else None)
    return path


def rows(files=EXTRA, **changes):
    return [(name, raw, mode, changes.get(name, {})) for name, (raw, mode) in files.items()]


FORMAT_INPUT_PINS = "FORMAT_INPUT_PINS"
FLATPAK_UPLOAD_ID = 830001
FLATPAK_RUNTIME_ID = 830002
FLATPAK_GIT_UPLOAD_ID = 830003
FLATPAK_INPUTS_NAME = "intcad-package-inputs-flatpak"


class PrepareFixture(base.ConsumerFixture):
    """Real 7.4b Linux pins and 7.4c Flatpak pins for format preparation."""

    def setUp(self):
        super().setUp()
        self._prepare_counter = 0
        self.extra_tar = self.directory / "extra.tar"
        extra_archive(self.extra_tar, rows())
        self.extra_tar_bytes = self.extra_tar.read_bytes()
        self.flatpak_tool_members = {
            "flatpak": b"fixture flatpak tool\n",
            "ostree": b"fixture ostree tool\n",
            "metadata": b"[Application]\nname=ai.intgral.intcad\n",
            formats.EXTRA_MEMBER: self.extra_tar_bytes,
        }
        self.flatpak_runtime_abi = base.encode({"fixture": "runtimeAbi"})
        self.flatpak_toolchain = base.encode({"fixture": "toolchain"})
        self.flatpak_approval = {
            "format": "flatpak",
            "bindingSha256": base.sha(self.binding_raw),
            "tarballSha256": self.predicted_tarball_sha,
            "tools": {
                name: base.sha(raw)
                for name, raw in self.flatpak_tool_members.items()
            },
            "runtimeAbiSha256": base.sha(self.flatpak_runtime_abi),
            "extraFiles": EXTRA_FILES,
        }
        self._set_flatpak_artifact(
            approval=self.flatpak_approval,
            tool_members=self.flatpak_tool_members,
            runtime_abi=self.flatpak_runtime_abi,
            toolchain=self.flatpak_toolchain,
        )

    def _set_flatpak_artifact(self, *, approval, tool_members, runtime_abi,
                              toolchain):
        self.flatpak_approval = approval
        self.flatpak_tool_members = tool_members
        self.flatpak_runtime_abi = runtime_abi
        self.flatpak_toolchain = toolchain
        self.flatpak_approval_raw = base.encode(approval)
        self.flatpak_approval_zip = base.zip_bytes({
            "approval.json": self.flatpak_approval_raw, **tool_members,
        })
        self.flatpak_members = {
            "approval-flatpak.zip": self.flatpak_approval_zip,
            "evidence-flatpak-runtimeAbi.json": runtime_abi,
            "evidence-flatpak-toolchain.json": toolchain,
        }
        self.flatpak_outer_zip = base.zip_bytes(self.flatpak_members)
        self.artifacts[FLATPAK_UPLOAD_ID] = self.record(
            FLATPAK_UPLOAD_ID, FLATPAK_INPUTS_NAME, self.flatpak_outer_zip,
            run_id=base.RUN_ID, head_sha=base.WORKFLOW_SHA)
        member_pins = {
            name: base.sha(raw)
            for name, raw in self.flatpak_members.items()
        }
        source_tool = self.tools_lock.tool(flatpak_git.SOURCE_TOOL)
        self.flatpak_pins = {
            "schemaVersion": 1,
            "kind": inputs_workflow.PINS_KIND,
            "lane": "flatpak",
            "run": {"id": base.RUN_ID, "attempt": 1,
                    "workflowSha": base.WORKFLOW_SHA},
            "version": self.binding["version"],
            "bindingSha256": base.sha(self.binding_raw),
            "source": {
                "revision": base.SOURCE_REVISION,
                "tree": base.SOURCE_TREE,
                "lockSha256": self.binding["lockSha256"],
            },
            "sourceDateEpoch": "1797316305",
            "toolLockSha256": base.sha(self.tool_lock_raw),
            "artifacts": deepcopy(self.pins["artifacts"]),
            "agent": deepcopy(self.pins["agent"]),
            "members": member_pins,
            "formats": {"flatpak": {
                "approvalMember": "approval-flatpak.zip",
                "approvalArchiveSha256":
                    member_pins["approval-flatpak.zip"],
                "approvalSha256": base.sha(self.flatpak_approval_raw),
                "approvalArtifact": "intcad-flatpak-approval",
                "evidence": {
                    key: {
                        "member": f"evidence-flatpak-{key}.json",
                        "sha256": member_pins[
                            f"evidence-flatpak-{key}.json"],
                    }
                    for key in ("runtimeAbi", "toolchain")
                },
            }},
            "upload": {
                "artifactName": FLATPAK_INPUTS_NAME,
                "artifactId": FLATPAK_UPLOAD_ID,
                "digest": base.sha(self.flatpak_outer_zip),
            },
            "linux": {
                "pinsSha256": base.sha(self.pins_text.encode()),
                "upload": deepcopy(self.pins["upload"]),
                "stage": deepcopy(self.pins["stage"]),
            },
            "runtimeCheck": {
                "artifactName": "intcad-flatpak-runtime-check",
                "artifactId": FLATPAK_RUNTIME_ID,
                "digest": base.sha(b"runtime outer upload"),
                "members": {
                    "runtime.json": base.sha(b"runtime record"),
                    "extra.tar": base.sha(self.extra_tar_bytes),
                },
            },
            "gitSource": {
                "tool": flatpak_git.SOURCE_TOOL,
                "version": flatpak_git.GIT_VERSION,
                "member": f"{flatpak_git.SOURCE_ROOT}.tar.xz",
                "memberSha256": source_tool.sha256,
                "bytes": source_tool.bytes,
                "upload": {
                    "artifactName": "intcad-git-source",
                    "artifactId": FLATPAK_GIT_UPLOAD_ID,
                    "digest": base.sha(b"git source outer upload"),
                },
            },
        }
        self.flatpak_pins_text = json.dumps(
            self.flatpak_pins, sort_keys=True, separators=(",", ":"))
        self.install_reader(extra={
            self.zip_route(FLATPAK_UPLOAD_ID): self.flatpak_outer_zip,
        })

    def set_flatpak_approval(self, **changes):
        approval = deepcopy(self.flatpak_approval)
        approval.update(changes)
        self._set_flatpak_artifact(
            approval=approval,
            tool_members=dict(self.flatpak_tool_members),
            runtime_abi=self.flatpak_runtime_abi,
            toolchain=self.flatpak_toolchain,
        )

    def mutated_pins(self, kind, mutate):
        document = deepcopy(
            self.pins if kind == "arch" else self.flatpak_pins)
        mutate(document)
        return json.dumps(
            document, sort_keys=True, separators=(",", ":"))

    def replace_lane_outer(self, kind, members):
        outer = base.zip_bytes(members)
        if kind == "arch":
            self.outer_members = members
            self.outer_zip = outer
            artifact_id, name = base.INPUTS_ARTIFACT, base.INPUTS_NAME
        else:
            self.flatpak_members = members
            self.flatpak_outer_zip = outer
            artifact_id, name = FLATPAK_UPLOAD_ID, FLATPAK_INPUTS_NAME
        self.artifacts[artifact_id] = self.record(
            artifact_id, name, outer, run_id=base.RUN_ID,
            head_sha=base.WORKFLOW_SHA)
        self.install_reader(extra={self.zip_route(artifact_id): outer})
        return self.mutated_pins(
            kind, lambda d: d["upload"].__setitem__("digest", base.sha(outer)))

    def prepare_env(self, kind, pins_text=None, *, omit_pins=False, **changes):
        if pins_text is None:
            pins_text = self.pins_text if kind == "arch" else self.flatpak_pins_text
        env = self.environment(pins=self.pins_text)
        env.pop("INTCAD_LINUX_TAR_INPUT_PINS", None)
        if not omit_pins:
            env[FORMAT_INPUT_PINS] = pins_text
        env.update({
            "FORMAT_ARTIFACT_TOKEN": base.TOKEN,
            "INTCAD_LINUX_TAR_GH_PATH": str(self.reader),
            "INTCAD_LINUX_TAR_TARBALL_SHA256":
                self.predicted_tarball_sha,
            "INTCAD_LINUX_TAR_OUTPUT": str(
                self.directory / f"prepare-{kind}.txt"),
        })
        env.update(changes)
        return env

    def prepare(self, kind, pins_text=None, *, omit_pins=False, **changes):
        self._prepare_counter += 1
        work = self.root / f"intcad-format-{kind}-{self._prepare_counter}"
        env = self.prepare_env(
            kind, pins_text, omit_pins=omit_pins, **changes)
        self.reader_log.unlink(missing_ok=True)
        formats.prepare_format(kind, env, work)
        output = Path(env["INTCAD_LINUX_TAR_OUTPUT"])
        values = {}
        if output.exists():
            for line in output.read_text(encoding="utf-8").splitlines():
                key, _, value = line.partition("=")
                values[key] = value
        return work, values, env

    def assert_prepare_refused(self, kind, pins_text=None, **changes):
        self._prepare_counter += 1
        work = self.root / f"intcad-format-refused-{self._prepare_counter}"
        env = self.prepare_env(kind, pins_text, **changes)
        self.reader_log.unlink(missing_ok=True)
        with self.assertRaises(formats.Refused):
            formats.prepare_format(kind, env, work)


class PrepareFormatTests(PrepareFixture):
    def test_arch_prepare_measures_shared_outer_and_stages_approval_and_tool(self):
        work, values, env = self.prepare("arch")
        self.assertEqual(values["approval_sha256"],
                         base.sha(self.format_approval_raws["arch"]))
        self.assertEqual((work / "approval.json").read_bytes(),
                         self.format_approval_raws["arch"])
        self.assertEqual((work / "zstd").read_bytes(),
                         self.arch_tool_raw)
        self.assertEqual(self.requests(), [
            self.listing_route(),
            self.metadata_route(base.INPUTS_ARTIFACT),
            self.zip_route(base.INPUTS_ARTIFACT),
        ])

    def test_flatpak_prepare_measures_outer_and_binds_runtime_git_identity(self):
        work, values, env = self.prepare("flatpak")
        self.assertEqual(values["approval_sha256"],
                         base.sha(self.flatpak_approval_raw))
        self.assertEqual((work / "approval.json").read_bytes(),
                         self.flatpak_approval_raw)
        for name, raw in self.flatpak_tool_members.items():
            self.assertEqual((work / name).read_bytes(), raw)
        self.assertEqual(self.requests(), [
            self.listing_route(),
            self.metadata_route(FLATPAK_UPLOAD_ID),
            self.zip_route(FLATPAK_UPLOAD_ID),
        ])
        requested = "\n".join(self.requests())
        self.assertNotIn("intcad-git-source", requested)
        self.assertNotIn(str(FLATPAK_RUNTIME_ID), requested)
        self.assertNotIn(str(FLATPAK_GIT_UPLOAD_ID), requested)

    def test_shared_parser_accepts_and_verifies_flatpak_pins(self):
        context = {"run_id": base.RUN_ID, "attempt": 1,
                   "workflow_sha": base.WORKFLOW_SHA}
        document, raw, digest = inputs_workflow.parse_input_pins(
            self.flatpak_pins_text, "flatpak", context, self.tools_lock)
        self.assertEqual(document, self.flatpak_pins)
        self.assertEqual(raw, self.flatpak_pins_text.encode("utf-8"))
        self.assertEqual(digest, base.sha(raw))
        self.assertEqual(
            inputs_workflow.member_limits("flatpak"),
            {"approval-flatpak.zip":
                inputs_workflow.intake.MAX_APPROVAL_ARCHIVE_BYTES,
             "evidence-flatpak-runtimeAbi.json":
                inputs_workflow.EVIDENCE_LIMIT,
             "evidence-flatpak-toolchain.json":
                inputs_workflow.EVIDENCE_LIMIT})
        self.assertEqual(
            inputs_workflow.upload_limit("flatpak"),
            sum(inputs_workflow.member_limits("flatpak").values())
            + 1024 * 1024)

    def test_absent_and_malformed_pins_are_refused(self):
        for kind in ("arch", "flatpak"):
            for label, kwargs in (
                ("absent", {"omit_pins": True}),
                ("empty", {"pins_text": ""}),
                ("non-canonical", {"pins_text": (
                    self.pins_text if kind == "arch"
                    else self.flatpak_pins_text) + " "}),
                ("wrong lane", {"pins_text": (
                    self.flatpak_pins_text if kind == "arch"
                    else self.pins_text)}),
            ):
                with self.subTest(kind=kind, label=label):
                    self.assert_prepare_refused(kind, **kwargs)

    def test_wrong_run_binding_source_tool_lock_and_upload_are_refused(self):
        mutations = {
            "run": lambda d: d["run"].__setitem__("id", base.RUN_ID + 1),
            "attempt": lambda d: d["run"].__setitem__("attempt", 2),
            "workflow": lambda d: d["run"].__setitem__(
                "workflowSha", "d" * 40),
            "binding": lambda d: d.__setitem__(
                "bindingSha256", base.sha(b"another binding")),
            "source revision": lambda d: d["source"].__setitem__(
                "revision", "d" * 40),
            "source tree": lambda d: d["source"].__setitem__(
                "tree", "e" * 40),
            "source lock": lambda d: d["source"].__setitem__(
                "lockSha256", base.sha(b"another lock")),
            "tool lock": lambda d: d.__setitem__(
                "toolLockSha256", base.sha(b"another tool lock")),
            "upload id": lambda d: d["upload"].__setitem__(
                "artifactId", d["upload"]["artifactId"] + 1),
            "upload digest": lambda d: d["upload"].__setitem__(
                "digest", base.sha(b"another outer upload")),
        }
        for kind in ("arch", "flatpak"):
            for label, mutate in mutations.items():
                with self.subTest(kind=kind, label=label):
                    pins = self.mutated_pins(kind, mutate)
                    self.assert_prepare_refused(kind, pins_text=pins)

    def test_inner_approval_and_json_digest_mismatches_are_refused(self):
        for kind in ("arch", "flatpak"):
            approval_kind = "arch" if kind == "arch" else "flatpak"
            member = f"approval-{approval_kind}.zip"
            mutations = {
                "approval archive": lambda d, m=member, k=approval_kind: (
                    d["formats"][k].__setitem__(
                        "approvalArchiveSha256", base.sha(b"other archive")),
                    d["members"].__setitem__(m, base.sha(b"other archive"))),
                "approval json": lambda d, k=approval_kind: (
                    d["formats"][k].__setitem__(
                        "approvalSha256", base.sha(b"other approval"))),
            }
            for label, mutate in mutations.items():
                with self.subTest(kind=kind, label=label):
                    pins = self.mutated_pins(kind, mutate)
                    self.assert_prepare_refused(kind, pins_text=pins)

    def test_tarball_prediction_and_readback_mismatches_are_refused(self):
        for kind in ("arch", "flatpak"):
            def mutate(d, kind=kind):
                stage = d["stage"] if kind == "arch" else d["linux"]["stage"]
                stage["predictedTarball"]["sha256"] = base.sha(
                    b"another predicted tarball")
            with self.subTest(kind=kind, label="prediction"):
                self.assert_prepare_refused(
                    kind, pins_text=self.mutated_pins(kind, mutate))
            with self.subTest(kind=kind, label="readback"):
                self.assert_prepare_refused(
                    kind, INTCAD_LINUX_TAR_TARBALL_SHA256=base.sha(
                        b"another readback tarball"))

    def test_missing_or_extra_outer_members_are_refused(self):
        for kind in ("arch", "flatpak"):
            members = (self.outer_members if kind == "arch"
                       else self.flatpak_members)
            missing = {name: raw for name, raw in members.items()
                       if name != (next(
                           name for name in members if name.startswith("evidence-")))}
            extra = members | {"extra.json": b"{}"}
            for label, changed in (("missing", missing), ("extra", extra)):
                with self.subTest(kind=kind, label=label):
                    self.setUp()
                    pins = self.replace_lane_outer(kind, changed)
                    self.assert_prepare_refused(kind, pins_text=pins)

    def test_flatpak_git_tree_runtime_and_source_mismatches_are_refused(self):
        mutations = {
            "runtime tree": lambda d: d["runtimeCheck"]["members"].__setitem__(
                "extra.tar", base.sha(b"another git tree")),
            "runtime artifact name": lambda d: d["runtimeCheck"].__setitem__(
                "artifactName", "other-runtime-check"),
            "runtime members": lambda d: d["runtimeCheck"]["members"].pop(
                "runtime.json"),
            "git source tool": lambda d: d["gitSource"].__setitem__(
                "tool", "other-source"),
            "git source version": lambda d: d["gitSource"].__setitem__(
                "version", "2.56.0"),
            "git source member": lambda d: d["gitSource"].__setitem__(
                "member", "git-2.56.0.tar.xz"),
            "git source digest": lambda d: d["gitSource"].__setitem__(
                "memberSha256", base.sha(b"another git source")),
            "git source bytes": lambda d: d["gitSource"].__setitem__(
                "bytes", d["gitSource"]["bytes"] + 1),
            "git upload id": lambda d: d["gitSource"]["upload"].__setitem__(
                "artifactId", d["upload"]["artifactId"]),
        }
        for label, mutate in mutations.items():
            with self.subTest(label=label):
                pins = self.mutated_pins("flatpak", mutate)
                self.assert_prepare_refused("flatpak", pins_text=pins)

    def test_flatpak_approval_runtime_abi_and_extra_tree_are_bound(self):
        self.setUp()
        self.set_flatpak_approval(runtimeAbiSha256=base.sha(b"another abi"))
        self.assert_prepare_refused(
            "flatpak", pins_text=self.flatpak_pins_text)
        self.setUp()
        partial = {name: row for name, row in EXTRA_FILES.items()
                   if name != "bin/git"}
        self.set_flatpak_approval(extraFiles=partial)
        self.assert_prepare_refused(
            "flatpak", pins_text=self.flatpak_pins_text)
        self.setUp()
        tools = dict(self.flatpak_approval["tools"])
        tools[formats.EXTRA_MEMBER] = base.sha(b"another extra archive")
        self.set_flatpak_approval(tools=tools)
        self.assert_prepare_refused(
            "flatpak", pins_text=self.flatpak_pins_text)


class ExtraTreeTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def install(self, members, inventory=EXTRA_FILES):
        name = f"case-{len(list(self.root.iterdir()))}"
        archive = extra_archive(self.root / f"{name}.tar", members)
        return formats.install_extra_tree(archive, self.root / name, inventory)

    def test_installs_exactly_the_approved_regular_files(self):
        self.install(rows())
        installed = self.root / "case-0"
        for name, (raw, mode) in EXTRA.items():
            self.assertEqual((installed / name).read_bytes(), raw)
            self.assertEqual(oct((installed / name).stat().st_mode & 0o777), oct(int(mode, 8)))
        self.assertEqual(sorted(str(path.relative_to(installed)) for path in installed.rglob("*")
                                if path.is_file()), sorted(EXTRA))

    def test_refuses_anything_but_the_approved_files(self):
        git = "bin/git"
        cases = {
            "an unapproved file": rows() + [("bin/sh", b"x", "0755", {})],
            "a missing file": rows()[1:],
            "a repeated file": rows() + rows()[:1],
            "other bytes": [(git, b"\x7fELF other git!!\n", "0755", {})] + rows()[1:],
            "another size": [(git, b"\x7fELF git\n", "0755", {})] + rows()[1:],
            "another mode": rows(**{git: {"mode": 0o775}}),
            "an owner": rows(**{git: {"uid": 1000}}),
            "a time": rows(**{git: {"mtime": 1}}),
            "a symbolic link": rows() + [("bin/git-upload-pack", b"", "0755",
                                          {"type": tarfile.SYMTYPE, "linkname": "git"})],
            "a hard link": rows() + [("bin/git-upload-pack", b"", "0755",
                                      {"type": tarfile.LNKTYPE, "linkname": git})],
            "a directory": [("bin", b"", "0755", {"type": tarfile.DIRTYPE})] + rows(),
            "an escaping path": rows() + [("../bin/git", b"x", "0755", {})],
        }
        for label, members in cases.items():
            with self.subTest(label), self.assertRaises(formats.Refused):
                self.install(members)

    def test_refuses_an_inventory_outside_the_rules(self):
        good = EXTRA_FILES["bin/git"]
        cases = {
            "empty": {},
            "absolute": {"/bin/git": good},
            "parent": {"bin/../git": good},
            "outside the app folders": {"etc/gitconfig": good},
            # /app/lib is on the loader path: a library there could shadow the runtime's.
            "a library folder": {"lib/libz.so.1": good},
            "the agent folder": {"lib/intcad/mastra-agent/node_modules/x.js": good},
            "a file where a folder is": {"libexec/git-core/x": good,
                                         "libexec/git-core/x/y": good},
            # Under /app/share these steer runtime libraries: Vulkan layers,
            # GSettings schemas, fontconfig.
            "a Vulkan layer": {"share/vulkan/implicit_layer.d/x.json": good},
            "a GSettings schema": {"share/glib-2.0/schemas/x.gschema.xml": good},
            "fontconfig data": {"share/fontconfig/conf.d/50-x.conf": good},
            "another program on PATH": {"bin/other": good},
            "another notice": {"share/doc/intcad/NOTICE": good},
            "an unshipped Git notice": {"share/doc/intcad/GIT-OTHER.txt": good},
            "below the notices": {"share/doc/intcad/git/COPYING": good},
            "other app data": {"share/metainfo/x.xml": good},
            "another libexec folder": {"libexec/other/x": good},
            "a mode": {"bin/git": {**good, "mode": "0775"}},
            "a digest": {"bin/git": {**good, "sha256": "sha256:12"}},
            "a size": {"bin/git": {**good, "size": -1}},
            "a field": {"bin/git": {**good, "origin": "x"}},
        }
        for label, inventory in cases.items():
            with self.subTest(label), self.assertRaises(formats.Refused):
                formats.check_extra_inventory(inventory)
        formats.check_extra_inventory(EXTRA_FILES)

    def test_accepts_exactly_the_git_allowlist(self):
        good = EXTRA_FILES["bin/git"]
        notices = ("GIT-COPYING.txt", "GIT-LGPL-2.1.txt", "GIT-SHA1DC-LICENSE.txt",
                   "GIT-REFTABLE-LICENSE.txt", "GIT-XHISTOGRAM-LICENSE.txt",
                   "GIT-KHASH-LICENSE.txt", "GIT-SOURCE.txt")
        self.assertEqual(formats.EXTRA_NOTICES,
                         frozenset("share/doc/intcad/" + name for name in notices))
        for name in ("bin/git", "libexec/git-core/git", "libexec/git-core/git-remote-https",
                     "libexec/git-core/mergetools/x", "share/git-core/templates/description",
                     "share/git-core/templates/hooks/pre-commit.sample",
                     *("share/doc/intcad/" + notice for notice in notices)):
            with self.subTest(name):
                formats.check_extra_inventory({name: good})


class FlatpakExtraTreeTests(unittest.TestCase):
    produce = FlatpakProducerTests.produce

    def test_extra_tree_is_added_under_app_and_read_back(self):
        seen = []
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            result, _ = self.produce(root, bundle, extra=(extra_tree(root / "extra"), EXTRA_FILES),
                                     checked_out=lambda files: seen.append(sorted(
                                         str(path.relative_to(files)) for path in files.rglob("*")
                                         if path.is_file())))
            self.assertEqual(result.read_bytes(), bundle(EPOCH))
        self.assertEqual(seen, [sorted(["bin/intcad", formats.APP_METAINFO, *EXTRA])])

    def test_readback_refuses_a_bundle_without_the_extra_tree(self):
        for label, change in {
            "missing": lambda files: (files / "bin/git").unlink(),
            "changed": lambda files: (files / "bin/git").write_bytes(b"\x7fELF fixture gix\n"),
        }.items():
            with self.subTest(label), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                with self.assertRaisesRegex(formats.Refused, "Flatpak"):
                    self.produce(root, bundle, extra=(extra_tree(root / "extra"), EXTRA_FILES),
                                 checked_out=change)
                self.assertFalse((root / "intcad-0.1.4-linux-x86_64.flatpak").exists())

    def test_only_allowlisted_paths_reach_the_bundle(self):
        refused = {
            "a folder below bin": {"bin/tools/git": (b"x", "0755")},
            "another program in bin": {"bin/other": (b"x", "0755")},
            "beside the tarball's metadata": {"share/metainfo/git.xml": (b"x", "0644")},
            "a Vulkan layer": {"share/vulkan/implicit_layer.d/git.json": (b"{}", "0644")},
        }
        for label, files in refused.items():
            with self.subTest(label), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                inventory = {name: pin(raw, mode) for name, (raw, mode) in files.items()}
                with self.assertRaisesRegex(formats.Refused, "allowlist"):
                    self.produce(root, bundle, extra=(extra_tree(root / "extra", files), inventory))
                self.assertFalse((root / "intcad-0.1.4-linux-x86_64.flatpak").exists())
        allowed = {"bin/git": (b"x", "0755"), "libexec/git-core/git": (b"x", "0755"),
                   "share/git-core/templates/description": (b"x", "0644"),
                   "share/doc/intcad/GIT-COPYING.txt": (b"x", "0644")}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            inventory = {name: pin(raw, mode) for name, (raw, mode) in allowed.items()}
            self.produce(root, bundle, extra=(extra_tree(root / "extra", allowed), inventory))

    def test_extra_tree_cannot_replace_or_differ_from_its_approval(self):
        cases = {
            "a tarball file": ({"bin/intcad": (b"same tar bytes", "0755")}, None),
            "below a tarball file": ({"bin/intcad/git": (b"x", "0755")}, None),
            "an unlisted file": (EXTRA, lambda tree: (tree / "bin/extra").write_bytes(b"x")),
            "other bytes": (EXTRA, lambda tree: (tree / "bin/git").write_bytes(b"\x7fELF fixture gix\n")),
            "a link": (EXTRA, lambda tree: os.link(tree / "bin/git", tree / "bin/git-upload-pack")),
        }
        for label, (files, change) in cases.items():
            with self.subTest(label), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                tree = extra_tree(root / "extra", files)
                if change:
                    change(tree)
                inventory = {name: pin(raw, mode) for name, (raw, mode) in files.items()}
                with self.assertRaises(formats.Refused):
                    self.produce(root, bundle, extra=(tree, inventory))
                self.assertFalse((root / "intcad-0.1.4-linux-x86_64.flatpak").exists())


class FlatpakApprovalTests(unittest.TestCase):
    ENV = {"RELEASE_BINDING_SHA256": "sha256:" + "1" * 64,
           "INTCAD_LINUX_TAR_TARBALL_SHA256": "sha256:" + "2" * 64}

    def approval(self, root, **changes):
        document = {"format": "flatpak", "bindingSha256": self.ENV["RELEASE_BINDING_SHA256"],
                    "tarballSha256": self.ENV["INTCAD_LINUX_TAR_TARBALL_SHA256"],
                    "tools": {name: "sha256:" + "3" * 64 for name in formats.TOOLS["flatpak"]},
                    "runtimeAbiSha256": "sha256:" + "4" * 64, "extraFiles": EXTRA_FILES}
        document.update(changes)
        document = {key: value for key, value in document.items() if value is not None}
        raw = json.dumps(document).encode()
        path = root / f"approval-{len(list(root.iterdir()))}.json"
        path.write_bytes(raw)
        return formats._approval("flatpak", path, "sha256:" + hashlib.sha256(raw).hexdigest(),
                                 self.ENV)

    def test_flatpak_approval_carries_the_extra_tree_and_its_archive(self):
        self.assertIn(formats.EXTRA_MEMBER, formats.TOOLS["flatpak"])
        self.assertEqual(formats.TOOLS["arch"], ("zstd",))
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.assertEqual(self.approval(root)["extraFiles"], EXTRA_FILES)
            for label, changes in {
                "no extra tree": {"extraFiles": None},
                "an empty extra tree": {"extraFiles": {}},
                "an unsafe extra path": {"extraFiles": {"../bin/git": EXTRA_FILES["bin/git"]}},
                "no archive digest": {"tools": {name: "sha256:" + "3" * 64
                                                for name in ("flatpak", "ostree", "metadata")}},
            }.items():
                with self.subTest(label), self.assertRaises(formats.Refused):
                    self.approval(root, **changes)


class CliCategoryTests(unittest.TestCase):
    def test_main_prints_fixed_refusal_and_unexpected_categories(self):
        sentinel = "intcad-format-sentinel-token"
        cases = (
            (formats.Refused(f"{sentinel} /secret/path"), formats.REFUSED_MESSAGE),
            (formats.intake.producer.Refused(f"{sentinel} /secret/path"),
             formats.REFUSED_MESSAGE),
            (RuntimeError(f"{sentinel} https://example.test/api"), formats.FAILED_MESSAGE),
        )
        for error, expected in cases:
            with self.subTest(error=type(error).__name__):
                stderr = io.StringIO()
                with patch.object(sys, "argv", ["linux_tar_formats.py", "arch", "prepare"]), \
                        patch.object(formats.intake, "_load_policy", side_effect=error), \
                        redirect_stderr(stderr):
                    status = formats.main()
                self.assertEqual(status, 1)
                self.assertEqual(stderr.getvalue().strip(), expected)
                self.assertNotIn(sentinel, stderr.getvalue())
                self.assertNotIn("example.test", stderr.getvalue())

    def test_main_surfaces_fixed_refusal_reason_without_input_echo(self):
        sentinel = "intcad-format-sentinel-token"
        reason = "Flatpak production or readback failed"
        cases = (
            (formats.Refused(reason),
             f"{formats.REFUSED_MESSAGE} {reason}"),
            (formats.intake.producer.Refused(reason),
             f"{formats.REFUSED_MESSAGE} {reason}"),
            (formats.Refused(f"{sentinel} /secret/path"), formats.REFUSED_MESSAGE),
            (formats.Refused(f"{sentinel} https://example.test/api"),
             formats.REFUSED_MESSAGE),
            (formats.Refused(f"{sentinel} @user"), formats.REFUSED_MESSAGE),
            (formats.Refused(f"bad\n{sentinel}"), formats.REFUSED_MESSAGE),
        )
        for error, expected in cases:
            with self.subTest(error=str(error)):
                stderr = io.StringIO()
                with patch.object(sys, "argv", ["linux_tar_formats.py", "arch", "prepare"]), \
                        patch.object(formats.intake, "_load_policy", side_effect=error), \
                        redirect_stderr(stderr):
                    status = formats.main()
                self.assertEqual(status, 1)
                self.assertEqual(stderr.getvalue().strip(), expected)
                self.assertNotIn(sentinel, stderr.getvalue())
                self.assertNotIn("example.test", stderr.getvalue())
