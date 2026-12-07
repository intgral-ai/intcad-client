from contextlib import contextmanager
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import linux_deb_producer as deb
import linux_deb_workflow as workflow
from test_linux_format_readback import pin


class DebProducerTests(unittest.TestCase):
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
            assets = {}
            for name in ("nfpm", "dpkg-deb", "nfpm.yaml", "postinst.sh"):
                assets[name] = root / name
                assets[name].write_text("layout: ${STAGE}/usr/bin/intcad" if name == "nfpm.yaml" else name)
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
                    Path(argv[-1]).write_bytes(b"!<arch>\nfixture")
                else:
                    self.assertEqual(argv[1], "--fsys-tarfile")

            output = root / "published"
            with patch.object(deb, "verified_format_stage", side_effect=stage), \
                    patch.object(deb, "_run", side_effect=command) as run, \
                    patch.object(deb, "verify_deb_data", side_effect=deb.Refused("digest mismatch")):
                with self.assertRaisesRegex(deb.Refused, "digest mismatch"):
                    deb.produce(assets=assets, output=output, inputs={})
                self.assertEqual(run.call_count, 2)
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
