"""Private AppImage production from approved Linux bytes, without compilation."""

import os
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import tempfile

from linux_deb_producer import _run
from linux_format_readback import copy_pinned_tool
from make_linux_tarball import (
    FORMAT_TOOLS, Refused, _publish, _regular, _require, _snapshot, verified_format_stage,
)


APP_ID = "ai.intgral.intcad"
UPDATE_INFO = "gh-releases-zsync|intgral-ai|intcad-releases|latest|intcad-*-linux-x86_64.AppImage.zsync"


def check_image(path, runtime_size):
    with _regular(path) as stream:
        signature = stream.read(11)
        _require(signature[:4] == b"\x7fELF" and signature[8:] == b"AI\x02",
                 "invalid AppImage type 2 header")
        stream.seek(runtime_size)
        _require(stream.read(4) == b"hsqs", "SquashFS does not start after the approved runtime")


def verify_appdir(root, files, checked):
    directories = {str(parent) for name in files for parent in PurePosixPath(name).parents} - {"."}
    _snapshot(root, checked, files, directories)


def produce(*, assets, output, inputs):
    output = Path(output)
    _require(output.is_absolute() and not os.path.lexists(output), "need a new absolute output directory")
    _require(set(assets) == FORMAT_TOOLS["appimage"], "invalid AppImage assets")
    try:
        with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
            work = Path(temporary)
            with verified_format_stage("appimage", workspace=work, **inputs) as (stage, approval):
                tools = work / "tools"
                tools.mkdir()
                for name in sorted(assets):
                    copy_pinned_tool(assets[name], tools / name, approval["tools"][name],
                                     executable=name in {"appimagetool", "unsquashfs"})
                appdir = work / "Intcad.AppDir"
                appdir.mkdir()
                stage.rename(appdir / "usr")
                shutil.copyfile(tools / "AppRun", appdir / "AppRun")
                (appdir / "AppRun").chmod(0o755)
                desktop = f"share/applications/{APP_ID}.desktop"
                icon = f"share/icons/hicolor/256x256/apps/{APP_ID}.png"
                files = {"usr/" + name: info for name, info in approval["files"].items()}
                for name, source in ((f"{APP_ID}.desktop", desktop), (f"{APP_ID}.png", icon)):
                    shutil.copyfile(appdir / "usr" / source, appdir / name)
                    (appdir / name).chmod(0o644)
                    files[name] = approval["files"][source]
                files["AppRun"] = {"size": (tools / "AppRun").stat().st_size, "mode": "0755",
                                   "sha256": approval["tools"]["AppRun"]}
                (appdir / ".DirIcon").symlink_to(f"{APP_ID}.png")
                version = approval["binding"]["version"]
                package = work / f"intcad-{version}-linux-x86_64.AppImage"
                env = {"HOME": str(work), "LC_ALL": "C", "TZ": "UTC", "ARCH": "x86_64",
                       "PATH": "/usr/bin:/bin", "APPIMAGE_EXTRACT_AND_RUN": "1"}
                _run([tools / "appimagetool", "--no-appstream", "--runtime-file",
                      tools / "runtime", "-u", UPDATE_INFO, appdir, package],
                     cwd=work, env=env, stdout=subprocess.DEVNULL)
                runtime_size = (tools / "runtime").stat().st_size
                check_image(package, runtime_size)
                extracted = work / "readback"
                _run([tools / "unsquashfs", "-no-progress", "-o", str(runtime_size),
                      "-d", extracted, package], cwd=work, env=env, stdout=subprocess.DEVNULL)
                diricon = extracted / ".DirIcon"
                _require(diricon.is_symlink() and os.readlink(diricon) == f"{APP_ID}.png",
                         "AppImage icon link differs from approved layout")
                diricon.unlink()
                verify_appdir(extracted, files, work / "verified")
                result = work / "result"
                result.mkdir()
                # Leave any update sidecars private; they are not primary assets.
                package.rename(result / package.name)
                _publish(result, output)
                return output / package.name
    except (OSError, UnicodeError, subprocess.SubprocessError) as error:
        raise Refused("AppImage production or readback failed") from error
