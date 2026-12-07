"""Native packaging byte handoff and installer readback, without a rebuild."""

import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import tempfile
from zipfile import BadZipFile, ZipFile

from make_linux_tarball import Refused, SHA, _matches, _measure, _regular, _require
from linux_format_readback import copy_pinned_tool
from verify_release_bytes import Blocked, check_zip_members


BINARY_LAYOUTS = {
    "msi": {"intcad.exe": "intcad.exe", "intcad-cli.exe": "intcad-cli.exe"},
    "dmg": {"intcad": "Intcad.app/Contents/MacOS/Intcad",
            "intcad-cli": "Intcad.app/Contents/MacOS/intcad-cli"},
}
MAX_NATIVE_ARCHIVE_BYTES = 2 * 1024 * 1024 * 1024


def stage_native_payload(kind, path, digest, pins, stage):
    """Stage only the exact archive and binary pins from the native build."""
    _require(kind in BINARY_LAYOUTS and _matches(SHA, digest), "invalid native payload identity")
    layout = BINARY_LAYOUTS[kind]
    _require(set(pins) == set(layout), "invalid native binary pins")
    expected = {name: (pin["sha256"], pin["bytes"]) for name, pin in pins.items()}
    _require(all(_matches(SHA, digest) and type(size) is int and
                 0 < size <= MAX_NATIVE_ARCHIVE_BYTES // 2 for digest, size in expected.values()),
             "invalid native member pin")
    try:
        with _regular(path) as stream:
            _require(_measure(stream, byte_limit=MAX_NATIVE_ARCHIVE_BYTES)[1] == digest,
                     "native payload archive digest mismatch")
            stream.seek(0)
            check_zip_members(stream, expected)
            stream.seek(0)
            with ZipFile(stream) as archive:
                for name, relative in layout.items():
                    destination = stage / relative
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    with (archive.open(name) as source, destination.open("xb") as output):
                        size, measured = _measure(source, output, expected[name][1])
                    _require((measured, size) == expected[name], "staged native binary digest mismatch")
                    destination.chmod(0o755)
    except (Blocked, BadZipFile, OSError) as error:
        raise Refused("invalid native packaging payload") from error


def verify_installer_tree(root, inventory):
    """Verify every expected file in a private native install readback."""
    _require(stat.S_ISDIR(root.lstat().st_mode), "invalid installer readback directory")
    directories = {str(parent) for name in inventory for parent in PurePosixPath(name).parents} - {"."}
    observed = set()
    for current, dirs, files in os.walk(root):
        current = Path(current)
        for name in dirs:
            path = current / name
            key = path.relative_to(root).as_posix()
            _require(key in directories and stat.S_ISDIR(path.lstat().st_mode),
                     "unexpected installer directory")
        for name in files:
            path = current / name
            key = path.relative_to(root).as_posix()
            _require(key in inventory, "unexpected installer member")
            facts = inventory[key]
            with _regular(path) as stream:
                info = os.fstat(stream.fileno())
                _require(info.st_nlink == 1 and info.st_size == facts["size"] and
                         (os.name == "nt" or stat.S_IMODE(info.st_mode) == int(facts["mode"], 8)),
                         "installer member size, mode or link mismatch")
                _require(_measure(stream, byte_limit=facts["size"])[1] == facts["sha256"],
                         "installer member digest mismatch")
            observed.add(key)
    _require(observed == inventory.keys(), "missing installer members")


def _run_dmg_tool(argv, *, work):
    subprocess.run(argv, cwd=work, env={"HOME": str(work), "LC_ALL": "C", "TZ": "UTC"},
                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                   timeout=180, check=True)


def produce_dmg(stage, inventory, hdiutil, digest, output):
    """Create an unsigned private disk image, then mount it read-only and verify."""
    _require(output.is_absolute() and not os.path.lexists(output), "need new absolute DMG output")
    verify_installer_tree(stage, inventory)
    try:
        with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
            work = Path(temporary)
            tool = copy_pinned_tool(hdiutil, work / "hdiutil", digest, executable=True)
            image, mounted = work / output.name, work / "mounted"
            mounted.mkdir()
            _run_dmg_tool([tool, "create", "-format", "UDZO", "-fs", "HFS+",
                           "-volname", "Intcad", "-srcfolder", stage, image], work=work)
            _run_dmg_tool([tool, "attach", "-readonly", "-nobrowse", "-mountpoint", mounted, image],
                          work=work)
            try:
                # Check the bundle, not system-managed volume metadata.
                bundle = "Intcad.app"
                package_files = {name.removeprefix(f"{bundle}/"): facts
                                 for name, facts in inventory.items() if name.startswith(f"{bundle}/")}
                _require(len(package_files) == len(inventory), "DMG layout is not an Intcad app bundle")
                verify_installer_tree(mounted / bundle, package_files)
            finally:
                _run_dmg_tool([tool, "detach", mounted], work=work)
            os.link(image, output)
        return output
    except (OSError, subprocess.SubprocessError) as error:
        raise Refused("DMG production or readback failed") from error


def verify_msi_cabinet(extracted, inventory, file_ids):
    """Bind WiX's extracted cabinet file IDs to the approved install paths."""
    _require(type(file_ids) is dict and len(file_ids) == len(inventory) and
             set(file_ids.values()) == set(inventory) and
             len({name.casefold() for name in file_ids}) == len(file_ids) and
             all(re.fullmatch(r"[A-Za-z_][A-Za-z0-9_.]{0,71}", name) for name in file_ids),
             "invalid MSI member mapping")
    verify_installer_tree(extracted, {key: inventory[name] for key, name in file_ids.items()})


def _run_wix(argv, *, work):
    # The executable and its tool tree are explicitly pinned. Do not inherit
    # a global WiX extension home, runner tokens or workflow command files.
    system_root = os.environ.get("SystemRoot")
    _require(system_root and Path(system_root).is_absolute(), "missing Windows system root")
    env = {"SystemRoot": system_root, "WINDIR": system_root, "TEMP": str(work),
           "TMP": str(work), "USERPROFILE": str(work), "LOCALAPPDATA": str(work),
           "APPDATA": str(work), "WIX_EXTENSIONS": str(work / "extensions")}
    subprocess.run(argv, cwd=work, env=env, stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                   timeout=300, check=True)


def produce_msi(stage, inventory, file_ids, kit, kit_inventory, version, output):
    """Build from a separately approved WiX kit and read back without installation.

    The kit must contain wix.exe, package.wxs and every private tool or recipe
    dependency in its exact inventory. The caller supplies independent pins
    and separately authenticates the native build and material approval.
    """
    _require(output.is_absolute() and not os.path.lexists(output), "need new absolute MSI output")
    _require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version), "invalid stable MSI version")
    _require({"wix.exe", "package.wxs"} <= set(kit_inventory), "missing pinned WiX kit files")
    verify_installer_tree(stage, inventory)
    verify_installer_tree(kit, kit_inventory)
    try:
        with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
            work = Path(temporary)
            tools = work / "wix"
            tools.mkdir()
            for name, facts in kit_inventory.items():
                relative = PurePosixPath(name)
                _require(not relative.is_absolute() and not {"..", "."} & set(relative.parts)
                         and "\\" not in name and ":" not in name, "invalid WiX kit path")
                destination = tools / relative
                destination.parent.mkdir(parents=True, exist_ok=True)
                copy_pinned_tool(kit / relative, destination, facts["sha256"], executable=name == "wix.exe")
            wix, msi, extracted = tools / "wix.exe", work / output.name, work / "readback"
            _run_wix([wix, "build", tools / "package.wxs", "-arch", "x64",
                      "-d", f"BinDir={stage}", "-d", f"Version={version}",
                      "-d", f"DisplayVersion={version}", "-o", msi], work=work)
            with _regular(msi) as stream:
                _require(stream.read(8) == bytes.fromhex("d0cf11e0a1b11ae1"), "invalid MSI database header")
            _run_wix([wix, "msi", "decompile", "-x", extracted, "-o", work / "readback.wxs", msi],
                     work=work)
            verify_msi_cabinet(extracted / "File", inventory, file_ids)
            os.link(msi, output)
        return output
    except (OSError, subprocess.SubprocessError) as error:
        raise Refused("MSI production or readback failed") from error
