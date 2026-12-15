"""Build a private DEB from a verified, approved Linux payload; never compile."""

import os
from pathlib import Path
import re
import subprocess
import tempfile

from linux_format_readback import (
    APP_METAINFO, BUILD_HOST, MAX_RPM_ANSWER_BYTES, RPM_QUERIES, copy_pinned_tool,
    recipe_declarations, release_epoch, set_tree_times, verify_deb_container,
    verify_deb_control, verify_deb_data, verify_rpm_data, verify_rpm_header,
)
from make_linux_tarball import FORMAT_TOOLS, Refused, _publish, _regular, _require, verified_format_stage


ASSETS = FORMAT_TOOLS["deb"]


def _run(argv, *, cwd, env, stdout):
    subprocess.run(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=stdout,
                   stderr=subprocess.DEVNULL, timeout=180, check=True)


def _run_status(argv, *, cwd, env, stdout):
    """Run one command to its end and return its exit status."""
    return subprocess.run(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=stdout,
                          stderr=subprocess.DEVNULL, timeout=180).returncode


def _rpm_query(tools, package, query, *, cwd, env):
    """Return what the pinned rpm prints for one header query of the package."""
    with tempfile.TemporaryFile(dir=cwd) as answer:
        _run([tools / "rpm", "-qp", "--qf", query, package], cwd=cwd, env=env, stdout=answer)
        _require(os.fstat(answer.fileno()).st_size <= MAX_RPM_ANSWER_BYTES,
                 "RPM header answer exceeds its size limit")
        answer.seek(0)
        return answer.read()


def _decode_rpm(tools, package, data, file_bytes, *, cwd, env):
    """Write the package's cpio payload to ``data`` with the pinned rpm2cpio.

    rpm2cpio 4.17 copies the whole decompressed payload and then exits 0 only
    if the number of bytes it copied equals the package's recorded archive size
    (rpm2cpio.c: ``ufdCopy(gzdi, fdo) == payload_size``); it prints nothing. The
    pinned nfpm 2.47 (rpmpack 0.7.1) records the sum of the file sizes there,
    not the size of the cpio archive, whatever compression the recipe names, so
    rpm2cpio exits 1 on every package nfpm writes. The exit status is therefore
    judged against the recorded size, read with the pinned rpm. Exit 0 is
    accepted with exactly that many bytes written. Exit 1 is accepted only for
    that one known cause: the recorded size is ``file_bytes``, the sum of the
    approved file sizes, and another number of bytes was written. Anything
    else is a decoder failure. A short or damaged stream can also give that
    exit 1; the caller's complete readback (every member and digest, the
    trailer, nothing after it) is what accepts the bytes.
    """
    recorded = _rpm_query(tools, package, "%{LONGARCHIVESIZE}", cwd=cwd, env=env)
    _require(re.fullmatch(rb"[1-9][0-9]{0,18}", recorded) is not None,
             "RPM records no archive size")
    recorded = int(recorded)
    status = _run_status([tools / "rpm2cpio", package], cwd=cwd, env=env, stdout=data)
    written = os.fstat(data.fileno()).st_size
    _require((status == 0 and written == recorded)
             or (status == 1 and recorded == file_bytes and written != recorded),
             "RPM payload decoder failed")


def produce(*, assets, output, inputs, format_name="deb"):
    """Publish one DEB or RPM locally only after exact readback.

    The package bytes depend on the approved inputs only. Every time in it is
    the release date of the approved AppStream metadata (``release_epoch``):
    nfpm gets it as ``SOURCE_DATE_EPOCH``, which the pinned 2.47 uses for the
    archive members, the control members and the RPM build time, and on every
    staged file and folder, whose own time nfpm copies for the files of a
    ``tree``. An RPM also records the build host, which the recipe written
    here fixes to ``BUILD_HOST`` instead of the runner's name. The readback
    requires those times and that host.
    """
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
                version = approval["binding"]["version"]
                epoch = release_epoch((work / "usr" / APP_METAINFO).read_bytes(), version)
                set_tree_times(work / "usr", epoch)
                template = (config / "nfpm.yaml").read_text(encoding="utf-8")
                # What the package must show: the recipe's own declarations
                # and the one hook file, both pinned by the approval.
                declared = recipe_declarations(template.encode("utf-8"))
                script = (config / "postinst.sh").read_bytes()
                files = approval["files"]
                _require("${STAGE}/usr/" in template, "invalid pinned DEB layout")
                recipe = config / "resolved.yaml"
                # The candidate recipe has no ``rpm`` section (recipe_declarations
                # refuses one), so this adds the key once.
                host = f"\nrpm:\n  buildhost: {BUILD_HOST}\n" if format_name == "rpm" else ""
                recipe.write_text(template.replace("${STAGE}/usr/", "./usr/") + host,
                                  encoding="utf-8")
                result = work / "result"
                result.mkdir()
                package = result / f"intcad-{version}-linux-x86_64.{format_name}"
                maintainer = "Intgral <https://github.com/intgral-ai/intcad>"
                env = {"HOME": str(work), "LC_ALL": "C", "TZ": "UTC",
                       "VERSION": version, "NFPM_ARCH": "amd64",
                       "SOURCE_DATE_EPOCH": str(epoch),
                       "SOLIDCRAFT_MAINTAINER": maintainer}
                _run([tools / "nfpm", "package", "-f", recipe, "-p", format_name, "-t", package],
                     cwd=work, env=env, stdout=subprocess.DEVNULL)
                if format_name == "deb":
                    with _regular(package) as archive:
                        _require(archive.read(8) == b"!<arch>\n", "invalid DEB container")
                    verify_deb_container(package, epoch)
                    with tempfile.TemporaryFile(dir=work) as control:
                        _run([tools / "dpkg-deb", "--ctrl-tarfile", package],
                             cwd=work, env=env, stdout=control)
                        control.seek(0)
                        sums = verify_deb_control(
                            control, files, version=version, recipe=declared,
                            script=script, maintainer=maintainer, epoch=epoch)
                    decoder = [tools / "dpkg-deb", "--fsys-tarfile"]

                    def verify(stream, approved):
                        verify_deb_data(stream, approved, epoch=epoch, md5sums=sums)
                else:
                    with _regular(package) as archive:
                        _require(archive.read(4) == b"\xed\xab\xee\xdb", "invalid RPM container")
                    with tempfile.TemporaryFile(dir=work) as header:
                        _run([tools / "rpm", "-qp", "--qf", "%{NAME} %{VERSION} %{ARCH}", package],
                             cwd=work, env=env, stdout=header)
                        header.seek(0)
                        _require(header.read(256) == f"intcad {version} x86_64".encode(),
                                 "RPM identity or architecture mismatch")
                    verify_rpm_header(
                        {name: _rpm_query(tools, package, query, cwd=work, env=env)
                         for name, query in RPM_QUERIES.items()},
                        files, version=version, recipe=declared, script=script,
                        epoch=epoch)
                    decoder, verify = None, verify_rpm_data
                with tempfile.TemporaryFile(dir=work) as data:
                    if decoder is None:
                        _decode_rpm(tools, package, data,
                                    sum(row["size"] for row in files.values()),
                                    cwd=work, env=env)
                    else:
                        _run([*decoder, package], cwd=work, env=env, stdout=data)
                    data.seek(0)
                    verify(data, files)
                _publish(result, output)
                return output / package.name
    except (OSError, UnicodeError, subprocess.SubprocessError) as error:
        raise Refused("Linux package production or readback failed") from error
