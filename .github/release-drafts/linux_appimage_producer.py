"""Private AppImage production from approved Linux bytes, without compilation."""

import os
from pathlib import Path, PurePosixPath
import shutil
import struct
import subprocess
import tempfile

from linux_build_payload import (
    LinuxBuildPayloadError, _require_elf_x86_64_executable,
)
from linux_deb_producer import _run
from linux_format_readback import (
    APP_METAINFO, copy_pinned_tool, release_epoch, set_tree_times, verify_tree_times,
)
from make_linux_tarball import (
    FORMAT_TOOLS, Refused, _publish, _regular, _require, _snapshot, verified_format_stage,
)


APP_ID = "ai.intgral.intcad"
UPDATE_INFO = "gh-releases-zsync|intgral-ai|intcad-releases|latest|intcad-*-linux-x86_64.AppImage.zsync"
# The AppImage runtime reserves a fixed 1024-byte update-information section.
MAX_UPDATE_INFO_BYTES = 1024
MAX_SHSTRTAB_BYTES = 1024 * 1024
SHT_PROGBITS = 1
SHT_STRTAB = 3


def _section_name(table, index, label):
    if index >= len(table):
        raise Refused(f"{label} has an invalid ELF section name")
    end = table.find(b"\0", index)
    if end < 0:
        raise Refused(f"{label} has an invalid ELF section name")
    return table[index:end]


def read_update_info(raw):
    """Return the verified ELF ``.upd_info`` value without executing the file.

    The image must pass the shared x86_64 ELF executable structure checks.
    Its ELF64 section header table is parsed with strict bounds checks; the
    ``.upd_info`` section must occur exactly once, be a ``SHT_PROGBITS``
    section, be no larger than the runtime's fixed 1024-byte slot, and contain
    ``UPDATE_INFO`` followed only by NUL padding. Any malformed, missing,
    duplicated, truncated, oversized or wrong-type section is refused.
    """
    label = "AppImage"
    try:
        _require_elf_x86_64_executable(raw, label)
    except LinuxBuildPayloadError as error:
        raise Refused(str(error)) from error
    (_e_type, _e_machine, _e_version, _e_entry, _e_phoff, e_shoff,
     _e_flags, _e_ehsize, _e_phentsize, _e_phnum, e_shentsize, e_shnum,
     e_shstrndx) = struct.unpack_from("<HHIQQQIHHHHHH", raw, 16)
    _require(e_shentsize == 64 and e_shnum > 0 and e_shstrndx != 0xffff
             and 0 < e_shstrndx < e_shnum,
             f"{label} has invalid ELF section headers")
    _require(e_shoff >= 64 and e_shoff <= len(raw)
             and e_shnum <= (len(raw) - e_shoff) // e_shentsize,
             f"{label} has truncated ELF section headers")

    def header(index):
        return struct.unpack_from("<IIQQQQIIQQ", raw, e_shoff + index * e_shentsize)

    string_header = header(e_shstrndx)
    _require(string_header[1] == SHT_STRTAB
             and 0 < string_header[5] <= MAX_SHSTRTAB_BYTES
             and string_header[4] <= len(raw)
             and string_header[5] <= len(raw) - string_header[4],
             f"{label} has an invalid ELF section string table")
    names = raw[string_header[4]:string_header[4] + string_header[5]]
    found = []
    for index in range(e_shnum):
        row = header(index)
        if _section_name(names, row[0], label) == b".upd_info":
            found.append(row)
    _require(len(found) == 1, "AppImage has duplicate .upd_info sections"
             if found else "AppImage has no .upd_info section")
    row = found[0]
    _require(row[1] == SHT_PROGBITS,
             "AppImage .upd_info section is not SHT_PROGBITS")
    _require(row[4] <= len(raw) and row[5] <= len(raw) - row[4],
             "AppImage .upd_info section is truncated")
    _require(row[5] <= MAX_UPDATE_INFO_BYTES,
             "AppImage .upd_info section is oversized")
    expected = UPDATE_INFO.encode("ascii")
    _require(row[5] >= len(expected) + 1,
             "AppImage .upd_info section is truncated")
    data = raw[row[4]:row[4] + row[5]]
    _require(data[:len(expected)] == expected and not any(data[len(expected):]),
             "AppImage .upd_info content differs from UPDATE_INFO")
    return UPDATE_INFO


def check_image(path, runtime_size, epoch=None):
    """Check the type 2 header, the SquashFS start and, with ``epoch``, its time."""
    with _regular(path) as stream:
        signature = stream.read(11)
        _require(signature[:4] == b"\x7fELF" and signature[8:] == b"AI\x02",
                 "invalid AppImage type 2 header")
        stream.seek(runtime_size)
        superblock = stream.read(12)
        _require(superblock[:4] == b"hsqs", "SquashFS does not start after the approved runtime")
        # SquashFS superblock: magic, inode count, then the creation time.
        _require(epoch is None or (len(superblock) == 12
                                   and int.from_bytes(superblock[8:], "little") == epoch),
                 "SquashFS creation time is not the release time")


def verify_appdir(root, files, checked):
    directories = {str(parent) for name in files for parent in PurePosixPath(name).parents} - {"."}
    _snapshot(root, checked, files, directories)


def produce(*, assets, output, inputs):
    """Publish one AppImage locally only after exact readback.

    The image bytes depend on the approved inputs only: appimagetool gets the
    release date of the approved AppStream metadata as ``SOURCE_DATE_EPOCH``,
    which the mksquashfs inside the pinned 1.9.1 uses as the file system's
    creation time and as the time of every entry. The MD5 the tool embeds in
    the runtime then repeats too. The readback requires those times.
    """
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
                epoch = release_epoch((appdir / "usr" / APP_METAINFO).read_bytes(), version)
                set_tree_times(appdir, epoch)
                package = work / f"intcad-{version}-linux-x86_64.AppImage"
                env = {"HOME": str(work), "LC_ALL": "C", "TZ": "UTC", "ARCH": "x86_64",
                       "PATH": "/usr/bin:/bin", "APPIMAGE_EXTRACT_AND_RUN": "1",
                       "SOURCE_DATE_EPOCH": str(epoch)}
                _run([tools / "appimagetool", "--no-appstream", "--runtime-file",
                      tools / "runtime", "-u", UPDATE_INFO, appdir, package],
                     cwd=work, env=env, stdout=subprocess.DEVNULL)
                runtime_size = (tools / "runtime").stat().st_size
                check_image(package, runtime_size, epoch)
                extracted = work / "readback"
                _run([tools / "unsquashfs", "-no-progress", "-o", str(runtime_size),
                      "-d", extracted, package], cwd=work, env=env, stdout=subprocess.DEVNULL)
                verify_tree_times(extracted, epoch)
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
