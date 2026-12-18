from contextlib import contextmanager, redirect_stderr
import io
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import linux_deb_producer as deb
import linux_deb_workflow as workflow
import linux_format_readback as readback
from test_linux_appimage_zsync import synthetic_appimage
from test_linux_format_readback import (
    EPOCH, METAINFO, RECIPE, SCRIPT, TRAILER, control_tar, deb_container, newc, pin,
    rpm_answers,
)


class DebProducerTests(unittest.TestCase):
    def test_main_refusals_print_only_fixed_category(self):
        sentinel = "intcad-deb-sentinel-token"
        for argv in (["bogus"], ["acquire", "--format", "x"], ["-h"],
                     ["--help"], ["acquire", "--" + sentinel],
                     ["zsync"], ["zsync", "--format", "deb"],
                     ["readback", "--format", "x"]):
            with self.subTest(argv=argv):
                stderr = io.StringIO()
                with patch.object(sys, "argv", ["linux_deb_workflow.py", *argv]), \
                        redirect_stderr(stderr):
                    status = workflow.main()
                self.assertEqual(status, 1)
                self.assertEqual(stderr.getvalue().strip(),
                                 workflow.REFUSED_MESSAGE)
                self.assertNotIn(sentinel, stderr.getvalue())
        stderr = io.StringIO()
        with patch.object(sys, "argv", ["linux_deb_workflow.py", "acquire"]), \
                patch.object(workflow.intake, "acquire_from_environment",
                             side_effect=workflow.intake.Refused(sentinel)), \
                redirect_stderr(stderr):
            status = workflow.main()
        self.assertEqual(status, 1)
        self.assertEqual(stderr.getvalue().strip(), workflow.REFUSED_MESSAGE)
        self.assertNotIn(sentinel, stderr.getvalue())
        stderr = io.StringIO()
        with patch.object(sys, "argv", ["linux_deb_workflow.py", "zsync",
                                        "--format", "appimage"]), \
                patch.object(workflow, "zsync", side_effect=RuntimeError(sentinel)), \
                redirect_stderr(stderr):
            status = workflow.main()
        self.assertEqual(status, 1)
        self.assertEqual(stderr.getvalue().strip(), workflow.FAILED_MESSAGE)
        self.assertNotIn(sentinel, stderr.getvalue())
        for argv, target, error in (
            (["stage", "--format", "deb"], "stage", deb.Refused(sentinel)),
            (["zsync", "--format", "appimage"], "zsync",
             workflow.appimage_zsync.Refused(sentinel)),
        ):
            stderr = io.StringIO()
            with patch.object(sys, "argv", ["linux_deb_workflow.py", *argv]), \
                    patch.object(workflow, target, side_effect=error), \
                    redirect_stderr(stderr):
                status = workflow.main()
            self.assertEqual(status, 1)
            self.assertEqual(stderr.getvalue().strip(),
                             workflow.REFUSED_MESSAGE)
            self.assertNotIn(sentinel, stderr.getvalue())

    def test_appimage_readback_stores_only_verified_uploaded_member_bytes(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            name = "intcad-0.1.4-linux-x86_64.AppImage"
            raw = synthetic_appimage()
            env = {"APPIMAGE_PACKAGE_NAME": name,
                   "APPIMAGE_PACKAGE_SHA256": pin(raw),
                   "APPIMAGE_PACKAGE_BYTES": str(len(raw)),
                   "APPIMAGE_ARTIFACT_ID": "713",
                   "APPIMAGE_ARTIFACT_SHA256": pin(b"provider zip")}
            context = {"run_id": 123, "attempt": 1}
            for index, content in enumerate((raw, raw + b"tampered")):
                work = root / f"work-{index}"
                work.mkdir()
                def download(reader, artifact_id, label, digest, limit, path, *, same_run):
                    self.assertEqual((artifact_id, label, digest, same_run),
                                     (713, "intcad-client-linux-appimage-x86_64",
                                      env["APPIMAGE_ARTIFACT_SHA256"], context))
                    with ZipFile(path, "w") as archive:
                        archive.writestr(name, content)

                with patch.multiple(workflow.intake, _load_policy=lambda *_a, **_k: None,
                                    _current_context=lambda _: context,
                                    _work=lambda *_a, **_k: work, _download_artifact=download), \
                        patch.object(workflow.intake.transport, "make_reader"), \
                        patch.object(workflow.intake, "_write_output") as write:
                    if content == raw:
                        workflow.readback(env, "appimage")
                        write.assert_called_once_with(env, {"verified": "true"})
                        stored = work / workflow.APPIMAGE_READBACK_DIR / name
                        self.assertEqual(stored.read_bytes(), raw)
                    else:
                        with self.assertRaisesRegex(workflow.intake.Refused, "differs"):
                            workflow.readback(env, "appimage")
                        write.assert_not_called()
                        self.assertFalse((work / workflow.APPIMAGE_READBACK_DIR).exists())

    def test_appimage_zsync_step_binds_readback_bytes_and_emits_member_outputs(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            name = "intcad-0.1.4-linux-x86_64.AppImage"
            raw = synthetic_appimage()
            readback_dir = root / workflow.APPIMAGE_READBACK_DIR
            readback_dir.mkdir()
            source = readback_dir / name
            source.write_bytes(raw)
            env = {"APPIMAGE_PACKAGE_NAME": name,
                   "APPIMAGE_PACKAGE_SHA256": pin(raw),
                   "APPIMAGE_PACKAGE_BYTES": str(len(raw)),
                   "APPIMAGE_SOURCE_DATE_EPOCH": str(1700000000)}
            captured = {}

            def produce(*, source, output, version, epoch, lock, **kwargs):
                captured.update(source=source, output=output, version=version,
                                epoch=epoch, lock=lock, kwargs=kwargs)
                output.mkdir()
                package = output / (name + ".zsync")
                package.write_bytes(b"zsync member")
                return package

            with patch.multiple(workflow.intake, _load_policy=lambda *_a, **_k: None,
                                _current_context=lambda _: {"run_id": 123, "attempt": 1},
                                _work=lambda *_a, **_k: root,
                                _load_tool_lock=lambda _: "tool-lock"), \
                    patch.object(workflow.appimage_zsync, "produce", side_effect=produce), \
                    patch.object(workflow.intake, "_write_output") as write:
                workflow.zsync(env)
            self.assertEqual(captured["source"], source)
            self.assertEqual(captured["output"], root / "appimage-zsync-result")
            self.assertEqual((captured["version"], captured["epoch"], captured["lock"]),
                             ("0.1.4", 1700000000, "tool-lock"))
            self.assertEqual(captured["kwargs"], {})
            write.assert_called_once_with(env, {
                "package": str(root / "appimage-zsync-result" / (name + ".zsync")),
                "name": name + ".zsync",
                "sha256": pin(b"zsync member"),
                "bytes": str(len(b"zsync member")),
            })

            # A changed readback file or malformed identity is refused before
            # any tool is prepared.
            bad = dict(env)
            bad["APPIMAGE_PACKAGE_SHA256"] = pin(b"other")
            with patch.multiple(workflow.intake, _load_policy=lambda *_a, **_k: None,
                                _current_context=lambda _: {"run_id": 123, "attempt": 1},
                                _work=lambda *_a, **_k: root,
                                _load_tool_lock=lambda _: "tool-lock"), \
                    patch.object(workflow.appimage_zsync, "produce") as produce:
                with self.assertRaisesRegex(workflow.intake.Refused, "readback"):
                    workflow.zsync(bad)
                produce.assert_not_called()
            bad = dict(env)
            bad["APPIMAGE_SOURCE_DATE_EPOCH"] = "+1700000000"
            with patch.multiple(workflow.intake, _load_policy=lambda *_a, **_k: None,
                                _current_context=lambda _: {"run_id": 123, "attempt": 1},
                                _work=lambda *_a, **_k: root,
                                _load_tool_lock=lambda _: "tool-lock"):
                with self.assertRaises(workflow.intake.Refused):
                    workflow.zsync(bad)

    def test_uploaded_deb_readback_binds_same_run_id_and_exact_member(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            name = "intcad-0.1.4-linux-x86_64.deb"
            env = {"DEB_PACKAGE_NAME": name, "DEB_PACKAGE_SHA256": pin(b"approved"),
                   "DEB_PACKAGE_BYTES": "8", "DEB_ARTIFACT_ID": "712",
                   "DEB_ARTIFACT_SHA256": pin(b"provider zip")}
            context = {"run_id": 123, "attempt": 1}
            for content in (b"approved", b"tampered"):
                def download(reader, artifact_id, label, digest, limit, path, *, same_run):
                    self.assertEqual((artifact_id, label, digest, same_run),
                                     (712, workflow.ARTIFACT, env["DEB_ARTIFACT_SHA256"], context))
                    with ZipFile(path, "w") as archive:
                        archive.writestr(name, content)

                with patch.multiple(workflow.intake, _load_policy=lambda *_a, **_k: None,
                                    _current_context=lambda _: context,
                                    _work=lambda *_a, **_k: root, _download_artifact=download), \
                        patch.object(workflow.intake.transport, "make_reader"), \
                        patch.object(workflow.intake, "_write_output") as write:
                    if content == b"approved":
                        workflow.readback(env)
                        write.assert_called_once_with(env, {"verified": "true"})
                    else:
                        with self.assertRaisesRegex(workflow.intake.Refused, "differs"):
                            workflow.readback(env)
                        write.assert_not_called()

    def test_producer_uses_approved_stage_and_does_not_expose_failed_readback(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            approved = root / "approved"
            (approved / "bin").mkdir(parents=True)
            (approved / "bin/intcad").write_bytes(b"verified")
            (approved / readback.APP_METAINFO).parent.mkdir(parents=True)
            (approved / readback.APP_METAINFO).write_bytes(METAINFO)
            assets = {}
            for name in ("nfpm", "dpkg-deb", "nfpm.yaml", "postinst.sh"):
                assets[name] = root / name
                assets[name].write_bytes({"nfpm.yaml": RECIPE, "postinst.sh": SCRIPT}.get(
                    name, name.encode()))
            approval = {"binding": {"version": "0.1.4"}, "files": {},
                        "tools": {name: pin(path.read_bytes()) for name, path in assets.items()}}

            @contextmanager
            def stage(*args, **kwargs):
                copy = Path(kwargs["workspace"]) / "input-tree"
                shutil.copytree(approved, copy)
                yield copy, approval

            def command(argv, *, cwd, env, stdout):
                self.assertTrue(Path(argv[0]).is_absolute())
                self.assertNotIn("GH_TOKEN", env)
                if Path(argv[0]).name == "nfpm":
                    self.assertEqual(argv[1], "package")
                    self.assertEqual((cwd / "usr/bin/intcad").read_bytes(), b"verified")
                    # One fixed time, the release date, reaches the packager:
                    # by its environment and on every staged file and folder.
                    self.assertEqual(env["SOURCE_DATE_EPOCH"], str(EPOCH))
                    self.assertEqual(
                        {int(path.lstat().st_mtime)
                         for path in [cwd / "usr", *(cwd / "usr").rglob("*")]}, {EPOCH})
                    self.assertNotIn("buildhost", Path(argv[argv.index("-f") + 1]).read_text())
                    Path(argv[-1]).write_bytes(deb_container())
                elif argv[1] == "--ctrl-tarfile":
                    stdout.write(control_tar(files={}))
                    stdout.flush()
                else:
                    self.assertEqual(argv[1], "--fsys-tarfile")

            output = root / "published"
            with patch.object(deb, "verified_format_stage", side_effect=stage), \
                    patch.object(deb, "_run", side_effect=command) as run, \
                    patch.object(deb, "verify_deb_data", side_effect=deb.Refused("digest mismatch")):
                with self.assertRaisesRegex(deb.Refused, "digest mismatch"):
                    deb.produce(assets=assets, output=output, inputs={})
                self.assertEqual(run.call_count, 3)
                self.assertFalse(output.exists())

                # The control archive is read back too: an added maintainer
                # script is refused before the data archive is looked at.
                with patch.object(deb, "verify_deb_data") as data, \
                        patch.object(readback, "DEB_CONTROL_FIELDS", frozenset()):
                    with self.assertRaisesRegex(deb.Refused, "DEB control"):
                        deb.produce(assets=assets, output=output, inputs={})
                    data.assert_not_called()
                self.assertFalse(output.exists())

                assets["nfpm"].write_bytes(b"substitution")
                run.reset_mock()
                with self.assertRaisesRegex(deb.Refused, "tool digest mismatch"):
                    deb.produce(assets=assets, output=output, inputs={})
                run.assert_not_called()

                assets["nfpm"].write_text("nfpm")
                with patch.object(deb, "verify_deb_data") as verify:
                    result = deb.produce(assets=assets, output=output, inputs={})
                    self.assertEqual(result.name, "intcad-0.1.4-linux-x86_64.deb")
                    self.assertTrue(result.is_file())

    def test_rpm_decoder_status_is_judged_against_the_recorded_archive_size(self):
        # nfpm 2.47 records the sum of the file sizes as the archive size, and
        # rpm2cpio 4.17 exits 1 whenever it copied another number of bytes.
        raw = b"verified"
        files = {"bin/intcad": {"sha256": pin(raw), "size": len(raw), "mode": "0755"}}
        cpio = newc("/usr/bin/intcad", raw, 0o100755) + TRAILER
        answers = rpm_answers(files)
        cases = {
            "nfpm size, complete stream": (1, cpio, str(len(raw)), None),
            "failed exit, a size that is not the file total":
                (1, cpio, str(len(raw) + 1), "decoder failed"),
            "header differs": (1, cpio, str(len(raw)), "RPM header"),
            "true size, clean exit": (0, cpio, str(len(cpio)), None),
            "true size, failed exit": (1, cpio, str(len(cpio)), "decoder failed"),
            "clean exit, other size": (0, cpio, str(len(raw)), "decoder failed"),
            "other failure": (2, cpio, str(len(raw)), "decoder failed"),
            "killed": (-9, cpio, str(len(raw)), "decoder failed"),
            "truncated stream": (1, cpio[:-8], str(len(raw)), "truncated"),
            "missing members": (1, TRAILER, str(len(raw)), "missing package members"),
            "no recorded size": (1, cpio, "(none)", "archive size"),
            "zero recorded size": (1, cpio, "0", "archive size"),
        }
        for label, (status, stream, recorded, error) in cases.items():
            with self.subTest(label), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                assets = {}
                for name in ("nfpm", "rpm", "rpm2cpio", "nfpm.yaml", "postinst.sh"):
                    assets[name] = root / name
                    assets[name].write_bytes({"nfpm.yaml": RECIPE, "postinst.sh": SCRIPT}.get(
                        name, name.encode()))
                approval = {"binding": {"version": "0.1.4"}, "files": files,
                            "tools": {name: pin(path.read_bytes())
                                      for name, path in assets.items()}}

                @contextmanager
                def stage(*args, **kwargs):
                    tree = Path(kwargs["workspace"]) / "input-tree"
                    (tree / "bin").mkdir(parents=True)
                    (tree / readback.APP_METAINFO).parent.mkdir(parents=True)
                    (tree / readback.APP_METAINFO).write_bytes(METAINFO)
                    yield tree, approval

                def command(argv, *, cwd, env, stdout):
                    if Path(argv[0]).name == "nfpm":
                        self.assertEqual(env["SOURCE_DATE_EPOCH"], str(EPOCH))
                        self.assertTrue(Path(argv[argv.index("-f") + 1]).read_text().endswith(
                            f"\nrpm:\n  buildhost: {readback.BUILD_HOST}\n"))
                        Path(argv[-1]).write_bytes(b"\xed\xab\xee\xdbfixture")
                    elif "%{LONGARCHIVESIZE}" in argv:
                        stdout.write(recorded.encode())
                    elif argv[3] in readback.RPM_QUERIES.values():
                        query = next(key for key, value in readback.RPM_QUERIES.items()
                                     if value == argv[3])
                        stdout.write(answers[query] + (
                            b"R\tcurl\n" if (label, query) == ("header differs", "relations")
                            else b""))
                    else:
                        stdout.write(b"intcad 0.1.4 x86_64")
                    if hasattr(stdout, "flush"):
                        stdout.flush()

                def decode(argv, *, cwd, env, stdout):
                    self.assertEqual(Path(argv[0]).name, "rpm2cpio")
                    stdout.write(stream)
                    stdout.flush()
                    return status

                output = root / "published"
                with patch.object(deb, "verified_format_stage", side_effect=stage), \
                        patch.object(deb, "_run", side_effect=command), \
                        patch.object(deb, "_run_status", side_effect=decode, create=True):
                    if error is None:
                        package = deb.produce(assets=assets, output=output,
                                              inputs={}, format_name="rpm")
                        self.assertEqual(package.name, "intcad-0.1.4-linux-x86_64.rpm")
                    else:
                        with self.assertRaisesRegex(deb.Refused, error):
                            deb.produce(assets=assets, output=output,
                                        inputs={}, format_name="rpm")
                        self.assertFalse(output.exists())
