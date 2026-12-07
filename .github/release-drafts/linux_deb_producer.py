"""Build a private DEB from a verified, approved Linux payload; never compile."""

import os
from pathlib import Path
import subprocess
import tempfile

from linux_format_readback import copy_pinned_tool, verify_deb_data
from make_linux_tarball import Refused, _publish, _regular, _require, verified_format_stage


ASSETS = {"nfpm", "dpkg-deb", "nfpm.yaml", "postinst.sh"}


def _run(argv, *, cwd, env, stdout):
    subprocess.run(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=stdout,
                   stderr=subprocess.DEVNULL, timeout=180, check=True)


def produce(*, assets, output, inputs):
    """Publish one DEB locally only after exact readback; inputs come from protected intake."""
    output = Path(output)
    _require(output.is_absolute() and not os.path.lexists(output), "need a new absolute output directory")
    _require(set(assets) == ASSETS, "invalid DEB tool and recipe assets")
    try:
        with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
            work = Path(temporary)
            with verified_format_stage("deb", workspace=work, **inputs) as (stage, approval):
                pins = approval["tools"]
                tools = work / "tools"
                config = work / "packaging/linux"
                tools.mkdir()
                config.mkdir(parents=True)
                for key in sorted(ASSETS):
                    executable = key in {"nfpm", "dpkg-deb"}
                    copy_pinned_tool(assets[key], (tools if executable else config) / key,
                                     pins[key], executable=executable)
                # The version and logical usr/ tree come from approved inputs.
                # A relative src avoids interpolating the runner path into YAML.
                stage.rename(work / "usr")
                template = (config / "nfpm.yaml").read_text(encoding="utf-8")
                _require("${STAGE}/usr/" in template, "invalid pinned DEB layout")
                recipe = config / "resolved.yaml"
                recipe.write_text(template.replace("${STAGE}/usr/", "./usr/"), encoding="utf-8")
                version = approval["binding"]["version"]
                result = work / "result"
                result.mkdir()
                package = result / f"intcad-{version}-linux-x86_64.deb"
                env = {"HOME": str(work), "LC_ALL": "C", "TZ": "UTC",
                       "VERSION": version, "NFPM_ARCH": "amd64",
                       "SOLIDCRAFT_MAINTAINER": "Intgral <https://github.com/intgral-ai/intcad>"}
                _run([tools / "nfpm", "package", "-f", recipe, "-p", "deb", "-t", package],
                     cwd=work, env=env, stdout=subprocess.DEVNULL)
                with _regular(package) as archive:
                    _require(archive.read(8) == b"!<arch>\n", "invalid DEB container")
                with tempfile.TemporaryFile(dir=work) as data:
                    _run([tools / "dpkg-deb", "--fsys-tarfile", package], cwd=work, env=env, stdout=data)
                    data.seek(0)
                    verify_deb_data(data, approval["files"])
                _publish(result, output)
                return output / package.name
    except (OSError, UnicodeError, subprocess.SubprocessError) as error:
        raise Refused("DEB production or readback failed") from error
