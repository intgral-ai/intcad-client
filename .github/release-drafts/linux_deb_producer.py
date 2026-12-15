"""Build a private DEB from a verified, approved Linux payload; never compile."""

import os
from pathlib import Path
import re
import subprocess
import tempfile

from linux_format_readback import copy_pinned_tool, verify_deb_data, verify_rpm_data
from make_linux_tarball import FORMAT_TOOLS, Refused, _publish, _regular, _require, verified_format_stage


ASSETS = FORMAT_TOOLS["deb"]


def _run(argv, *, cwd, env, stdout):
    subprocess.run(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=stdout,
                   stderr=subprocess.DEVNULL, timeout=180, check=True)


def _run_status(argv, *, cwd, env, stdout):
    """Run one command to its end and return its exit status."""
    return subprocess.run(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=stdout,
                          stderr=subprocess.DEVNULL, timeout=180).returncode


def _decode_rpm(tools, package, data, *, cwd, env):
    """Write the package's cpio payload to ``data`` with the pinned rpm2cpio.

    rpm2cpio 4.17 copies the whole decompressed payload and then exits 0 only
    if the number of bytes it copied equals the package's recorded archive size
    (rpm2cpio.c: ``ufdCopy(gzdi, fdo) == payload_size``); it prints nothing. The
    pinned nfpm 2.47 (rpmpack 0.7.1) records the sum of the file sizes there,
    not the size of the cpio archive, whatever compression the recipe names, so
    rpm2cpio exits 1 on every package nfpm writes. The exit status is therefore
    judged against the recorded size, read with the pinned rpm: 0 with that
    many bytes written, or 1 with another number. Anything else is a decoder
    failure. A short or damaged stream also gives 1 with another number; the
    caller's complete readback (every member and digest, the trailer, nothing
    after it) is what accepts the bytes.
    """
    with tempfile.TemporaryFile(dir=cwd) as header:
        _run([tools / "rpm", "-qp", "--qf", "%{LONGARCHIVESIZE}", package],
             cwd=cwd, env=env, stdout=header)
        header.seek(0)
        recorded = header.read(32)
    _require(re.fullmatch(rb"[1-9][0-9]{0,18}", recorded) is not None,
             "RPM records no archive size")
    status = _run_status([tools / "rpm2cpio", package], cwd=cwd, env=env, stdout=data)
    written = os.fstat(data.fileno()).st_size
    _require(status in (0, 1) and (status == 0) == (written == int(recorded)),
             "RPM payload decoder failed")


def produce(*, assets, output, inputs, format_name="deb"):
    """Publish one DEB or RPM locally only after exact readback."""
    output = Path(output)
    _require(format_name in ("deb", "rpm"), "unsupported nfpm format")
    _require(output.is_absolute() and not os.path.lexists(output), "need a new absolute output directory")
    _require(set(assets) == FORMAT_TOOLS[format_name], "invalid package tool and recipe assets")
    try:
        with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
            work = Path(temporary)
            with verified_format_stage(format_name, workspace=work, **inputs) as (stage, approval):
                pins = approval["tools"]
                tools = work / "tools"
                config = work / "packaging/linux"
                tools.mkdir()
                config.mkdir(parents=True)
                for key in sorted(assets):
                    executable = key not in {"nfpm.yaml", "postinst.sh"}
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
                package = result / f"intcad-{version}-linux-x86_64.{format_name}"
                env = {"HOME": str(work), "LC_ALL": "C", "TZ": "UTC",
                       "VERSION": version, "NFPM_ARCH": "amd64",
                       "SOLIDCRAFT_MAINTAINER": "Intgral <https://github.com/intgral-ai/intcad>"}
                _run([tools / "nfpm", "package", "-f", recipe, "-p", format_name, "-t", package],
                     cwd=work, env=env, stdout=subprocess.DEVNULL)
                if format_name == "deb":
                    with _regular(package) as archive:
                        _require(archive.read(8) == b"!<arch>\n", "invalid DEB container")
                    decoder, verify = [tools / "dpkg-deb", "--fsys-tarfile"], verify_deb_data
                else:
                    with _regular(package) as archive:
                        _require(archive.read(4) == b"\xed\xab\xee\xdb", "invalid RPM container")
                    with tempfile.TemporaryFile(dir=work) as header:
                        _run([tools / "rpm", "-qp", "--qf", "%{NAME} %{VERSION} %{ARCH}", package],
                             cwd=work, env=env, stdout=header)
                        header.seek(0)
                        _require(header.read(256) == f"intcad {version} x86_64".encode(),
                                 "RPM identity or architecture mismatch")
                    decoder, verify = None, verify_rpm_data
                with tempfile.TemporaryFile(dir=work) as data:
                    if decoder is None:
                        _decode_rpm(tools, package, data, cwd=work, env=env)
                    else:
                        _run([*decoder, package], cwd=work, env=env, stdout=data)
                    data.seek(0)
                    verify(data, approval["files"])
                _publish(result, output)
                return output / package.name
    except (OSError, UnicodeError, subprocess.SubprocessError) as error:
        raise Refused("Linux package production or readback failed") from error
