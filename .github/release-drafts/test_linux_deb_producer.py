from contextlib import contextmanager
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch

import linux_deb_producer as deb
from test_linux_format_readback import pin


class DebProducerTests(unittest.TestCase):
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
