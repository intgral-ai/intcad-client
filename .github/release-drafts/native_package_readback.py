"""Native packaging byte handoff and installer readback, without a rebuild."""

import ctypes
import ctypes.util
import errno
import functools
import mmap
import os
from pathlib import Path, PurePosixPath
import re
import stat
import struct
import subprocess
import sys
import tempfile
from xml.etree import ElementTree
from zipfile import BadZipFile, ZipFile

from make_linux_tarball import Refused, SHA, _matches, _measure, _regular, _require
from linux_format_readback import copy_pinned_tool
import msi_cab_directory as cabinet
from msi_database_readback import (SUMMARY_COMPRESSED, read_stream, read_summary_word_count,
                                   read_tables)
from verify_release_bytes import Blocked, check_zip_members

# The Windows import reader is shared with the native build lane. Append the
# scripts directory so none of its modules can shadow a release-drafts one.
_SCRIPTS = str(Path(__file__).resolve().parent.parent / "scripts")
if _SCRIPTS not in sys.path:
    sys.path.append(_SCRIPTS)
import windows_crt_imports as crt  # noqa: E402
import build_info_record  # noqa: E402
import desktop_build_policy  # noqa: E402


BINARY_LAYOUTS = {
    "msi": {"intcad.exe": "intcad.exe", "intcad-cli.exe": "intcad-cli.exe"},
    "dmg": {"intcad": "Intcad.app/Contents/MacOS/Intcad",
            "intcad-cli": "Intcad.app/Contents/MacOS/intcad-cli"},
}
MAX_NATIVE_ARCHIVE_BYTES = 2 * 1024 * 1024 * 1024
MAX_NATIVE_CABINET_BYTES = 1024 * 1024 * 1024
MSI_UPGRADE_CODE = "984E28EB-86EB-46BE-908D-738A48FE6432"
MSIDB_FILE_COMPRESSED = 0x4000
MSIDB_FILE_NONCOMPRESSED = 0x2000
MSI_RECIPE_INPUTS = {
    "WixToolset.UI.wixext.dll", "WixToolset.Util.wixext.dll",
    "solidcraft.en-us.wxl", "solidcraft.ico", "INTCAD-LICENSE.rtf",
}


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
                    if kind == "msi":
                        _require_static_crt(destination)
                    destination.chmod(0o755)
    except (Blocked, BadZipFile, OSError) as error:
        raise Refused("invalid native packaging payload") from error


def _require_static_crt(path):
    """Refuse an MSI executable that imports or delay-loads a VC runtime DLL.

    The MSI installs no VC++ redistributable, so such an executable fails to
    start on a clean machine. This reads the staged, pinned bytes in a job
    that has run no candidate code, so it is the static-runtime check that
    later jobs rely on; the build job's own check only fails a build early.
    """
    try:
        found = crt.vc_runtime_imports(path)
    except crt.MalformedImage as error:
        raise Refused(f"{path.name} is not a readable x64 Windows image: {error}") from None
    _require(not found, f"{path.name} loads {', '.join(found)}; the static C runtime is required")


_PE_MACHINE_AMD64 = 0x8664
_PE32_PLUS_MAGIC = 0x20B
_IMAGE_FILE_EXECUTABLE_IMAGE = 0x0002
_IMAGE_FILE_DLL = 0x2000
_MACHO_64 = {b"\xcf\xfa\xed\xfe": "<", b"\xfe\xed\xfa\xcf": ">"}
_ARM64_CPU_TYPE = 0x0100000C
_MH_EXECUTE = 2
_MACHO_HEADER_64 = 32
_MACHO_SEGMENT_64 = 72
_MACHO_SECTION_64 = 80
_MACHO_LC_SEGMENT_64 = 0x19
_MACHO_MAIN = 24
_MACHO_LC_MAIN = 0x80000028
_MACHO_VM_PROT_EXECUTE = 0x4
_MACHO_MAX_LOAD_COMMANDS = 4096
_UINT64 = 1 << 64


def _require_pe_executable(path, name):
    try:
        with _regular(path) as stream:
            info = os.fstat(stream.fileno())
            _require(info.st_size >= 0x40 and info.st_size <= MAX_NATIVE_ARCHIVE_BYTES // 2,
                     f"{name} is not a Windows PE executable")
            header = stream.read(0x40)
            _require(len(header) == 0x40 and header[:2] == b"MZ",
                     f"{name} is not a Windows PE executable")
            pe = struct.unpack_from("<I", header, 0x3c)[0]
            _require(0x40 <= pe <= info.st_size - 24,
                     f"{name} is not a Windows PE executable")
            stream.seek(pe)
            raw = stream.read(24)
            _require(len(raw) == 24 and raw[:4] == b"PE\0\0",
                     f"{name} is not a Windows PE executable")
            (machine, _sections, _stamp, _symbols, _count, optional_size,
             characteristics) = struct.unpack_from("<HHIIIHH", raw, 4)
            _require(machine == _PE_MACHINE_AMD64,
                     f"{name} is not an AMD64 x64 PE executable")
            _require(bool(characteristics & _IMAGE_FILE_EXECUTABLE_IMAGE)
                     and not characteristics & _IMAGE_FILE_DLL,
                     f"{name} is not a Windows executable image")
            _require(optional_size >= 2 and pe + 24 + optional_size <= info.st_size,
                     f"{name} is not a PE32+ executable")
            stream.seek(pe + 24)
            magic = struct.unpack("<H", stream.read(2))[0]
            _require(magic == _PE32_PLUS_MAGIC,
                     f"{name} is not a PE32+ x64 executable")
    except OSError:
        raise Refused(f"{name} is not a Windows PE executable") from None


def _require_macho_executable_slice(view, start, end, name):
    size = end - start
    _require(size >= _MACHO_HEADER_64,
             f"{name} is not a 64-bit ARM64 Mach-O executable")
    magic = bytes(view[start:start + 4])
    order = _MACHO_64.get(magic)
    _require(order is not None,
             f"{name} is not a 64-bit ARM64 Mach-O executable")
    (cputype, _cpusubtype, filetype, ncmds, sizeofcmds, _flags,
     _reserved) = struct.unpack_from(order + "iiIIIII", view, start + 4)
    _require(cputype == _ARM64_CPU_TYPE,
             f"{name} is not an ARM64 Mach-O executable")
    _require(filetype == _MH_EXECUTE,
             f"{name} is not an executable Mach-O image")
    _require(0 < ncmds <= _MACHO_MAX_LOAD_COMMANDS and sizeofcmds >= 8,
             f"{name} has no valid Mach-O load commands")
    commands_start = start + _MACHO_HEADER_64
    commands_end = commands_start + sizeofcmds
    _require(commands_end <= end,
             f"{name} has truncated Mach-O load commands")
    segments, main_entries = [], []
    cursor = commands_start
    for _ in range(ncmds):
        _require(cursor + 8 <= commands_end,
                 f"{name} has unbounded Mach-O load commands")
        cmd, cmdsize = struct.unpack_from(order + "II", view, cursor)
        _require(cmdsize >= 8 and cmdsize % 8 == 0
                 and cursor + cmdsize <= commands_end,
                 f"{name} has an invalid Mach-O load command size")
        if cmd == _MACHO_LC_SEGMENT_64:
            _require(cmdsize >= _MACHO_SEGMENT_64,
                     f"{name} has an invalid Mach-O segment command")
            segname = bytes(view[cursor + 8:cursor + 24]).split(b"\0", 1)[0]
            (vmaddr, vmsize, fileoff, filesize, maxprot, initprot,
             nsects, _segflags) = struct.unpack_from(
                 order + "QQQQiiII", view, cursor + 24)
            _require(cmdsize >= _MACHO_SEGMENT_64
                     + nsects * _MACHO_SECTION_64,
                     f"{name} has Mach-O sections outside its segment command")
            _require(vmaddr + vmsize <= _UINT64 and fileoff <= size
                     and filesize <= size - fileoff and filesize <= vmsize,
                     f"{name} has a Mach-O segment outside the slice")
            segments.append((segname, vmaddr, vmsize, fileoff, filesize,
                             maxprot, initprot))
        elif cmd == _MACHO_LC_MAIN:
            _require(cmdsize == _MACHO_MAIN,
                     f"{name} has an invalid Mach-O LC_MAIN command")
            entryoff, _stacksize = struct.unpack_from(
                order + "QQ", view, cursor + 8)
            main_entries.append(entryoff)
        cursor += cmdsize
    _require(cursor == commands_end,
             f"{name} has unbounded Mach-O load commands")
    _require(len(main_entries) == 1,
             f"{name} has no unique Mach-O LC_MAIN entry point")
    headers = [segment for segment in segments
               if segment[3] == 0 and segment[4] > 0]
    _require(len(headers) == 1 and headers[0][0] == b"__TEXT",
             f"{name} has no unique __TEXT header mapping")
    header = headers[0]
    _require(header[4] >= _MACHO_HEADER_64 + sizeofcmds,
             f"{name} does not map its Mach-O headers in __TEXT")
    entryoff = main_entries[0]
    _require(entryoff >= _MACHO_HEADER_64 + sizeofcmds,
             f"{name} has an LC_MAIN entry point inside the Mach-O headers")
    _require(entryoff < _UINT64 - header[1],
             f"{name} has an LC_MAIN entry address overflow")
    entry_va = header[1] + entryoff
    executable = [
        segment for segment in segments
        if segment[5] & _MACHO_VM_PROT_EXECUTE
        and segment[6] & _MACHO_VM_PROT_EXECUTE and segment[4] > 0
    ]
    _require(bool(executable),
             f"{name} has no executable Mach-O segment")
    _require(any(segment[1] <= entry_va < segment[1] + segment[4]
                 for segment in executable),
             f"{name} has an LC_MAIN entry outside its executable "
             "file-backed mapping")


def _require_macho_arm64_executable(path, name):
    try:
        with _regular(path) as stream:
            info = os.fstat(stream.fileno())
            _require(0 < info.st_size <= MAX_NATIVE_ARCHIVE_BYTES // 2,
                     f"{name} is not an ARM64 Mach-O executable")
            with mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as view:
                try:
                    parts = build_info_record.slices(view, "macho")
                except build_info_record.BuildInfoError as error:
                    raise Refused(
                        f"{name} is not an ARM64 Mach-O executable: {error}"
                    ) from None
                for _label, start, end in parts:
                    _require_macho_executable_slice(view, start, end, name)
    except OSError:
        raise Refused(f"{name} is not an ARM64 Mach-O executable") from None


def verify_native_binary_formats(kind, stage):
    """Require both staged native programs to be the lane's target executables."""
    _require(kind in BINARY_LAYOUTS, "invalid native package kind")
    for name, relative in BINARY_LAYOUTS[kind].items():
        path = stage / relative
        if kind == "msi":
            _require_pe_executable(path, name)
            _require_static_crt(path)
        else:
            _require_macho_arm64_executable(path, name)


# The desktop program of each lane and its executable format. intcad-cli
# links no build-info record (develop desktop/crates/ui-egui/src/build_info.rs).
DESKTOP_PROGRAMS = {"msi": ("intcad.exe", "pe"), "dmg": ("intcad", "macho")}
_EPOCH = re.compile(r"[1-9][0-9]{0,11}")


def release_build_info(binding, source_date_epoch):
    """The record a release of ``binding`` carries, from control data only.

    ``source_date_epoch`` is the release admission's ``source_date_epoch``
    output: the admitted commit's committer time, read from its Git object in
    that control-only job. The account digest is of the reviewed production
    account file at this workflow revision.
    """
    _require(type(source_date_epoch) is str and _EPOCH.fullmatch(source_date_epoch) is not None,
             "invalid admitted source date (RELEASE_SOURCE_DATE_EPOCH)")
    try:
        account, _ = desktop_build_policy.account_config()
        return build_info_record.expected(
            version=binding["version"], commit=binding["sourceRevision"],
            source_date_epoch=int(source_date_epoch), account_values=account)
    except (build_info_record.BuildInfoError, desktop_build_policy.PolicyError) as error:
        raise Refused(f"invalid build-info expectation: {error}") from None


def check_build_info(kind, stage, expected):
    """Require the staged desktop program to carry one ``expected`` record per slice.

    This reads the staged, pinned bytes in a job that has run no candidate
    code, so it is the build-info check later jobs rely on (design W,
    section 4). The current candidate pin (``acfca171``) predates develop #232
    and carries no record: it fails here by design until the pin moves.
    """
    _require(kind in DESKTOP_PROGRAMS, "invalid native package kind")
    name, executable = DESKTOP_PROGRAMS[kind]
    try:
        return build_info_record.check_file(stage / BINARY_LAYOUTS[kind][name], executable, expected)
    except build_info_record.BuildInfoError as error:
        raise Refused(f"{name} build-info: {error}") from None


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


# What hdiutil and codesign write to standard error is kept, bounded, in this
# file beside the lane's work folder, and repeated on a failure, so a real
# failure can be diagnosed from the job log.
TOOL_LOG = "native-tools.log"
TOOL_LOG_LIMIT = 1024 * 1024
TOOL_STDERR_LIMIT = 64 * 1024


def _run_dmg_tool(argv, *, work):
    argv = [str(part) for part in argv]
    try:
        done = subprocess.run(argv, cwd=work, env={"HOME": str(work), "LC_ALL": "C", "TZ": "UTC"},
                              stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                              stderr=subprocess.PIPE, timeout=180)
    except subprocess.TimeoutExpired as error:
        _log_tool(work, argv, "timed out", error.stderr or b"")
        raise
    _log_tool(work, argv, f"exit {done.returncode}", done.stderr)
    if done.returncode:
        raise subprocess.CalledProcessError(done.returncode, argv)


def _log_tool(work, argv, outcome, stderr):
    tail = stderr[-TOOL_STDERR_LIMIT:].decode("utf-8", "replace")
    entry = f"$ {' '.join(argv)}\n{outcome}\n{tail}{'' if tail.endswith(chr(10)) else chr(10)}"
    if outcome != "exit 0":
        print(entry, file=sys.stderr, end="")
    log = Path(work).parent / TOOL_LOG
    try:
        if not log.exists() or log.stat().st_size < TOOL_LOG_LIMIT:
            with log.open("a", encoding="utf-8") as output:
                output.write(entry)
    except OSError:
        pass


# Extended attributes: none may be on any file or folder of the sealed bundle
# or of the mounted image. On macOS the file system is asked directly, for the
# path itself (XATTR_NOFOLLOW); elsewhere os.listxattr stands in.
XATTR_NOFOLLOW = 0x0001


@functools.lru_cache(maxsize=1)
def _darwin_listxattr():
    library = ctypes.CDLL(ctypes.util.find_library("c"), use_errno=True)
    function = library.listxattr
    function.argtypes = (ctypes.c_char_p, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_int)
    function.restype = ctypes.c_ssize_t
    return function


# A refusal names at most this many paths, and this many attributes of each.
ATTRIBUTE_REPORT_LIMIT = 10


def _attribute_names(path):
    """The names of ``path``'s own extended attributes, sorted."""
    if sys.platform == "darwin":
        listxattr, name = _darwin_listxattr(), os.fsencode(path)
        size = listxattr(name, None, 0, XATTR_NOFOLLOW)
        _require(size >= 0, f"cannot list the extended attributes of {path}")
        if size == 0:
            return []
        buffer = ctypes.create_string_buffer(size)
        length = listxattr(name, buffer, size, XATTR_NOFOLLOW)
        _require(0 <= length <= size, f"cannot list the extended attributes of {path}")
        return sorted(item.decode("utf-8", "replace")
                      for item in buffer.raw[:length].split(b"\0") if item)
    try:
        return sorted(os.listxattr(path, follow_symlinks=False))
    except OSError as error:
        _require(error.errno in (errno.ENOTSUP, errno.EOPNOTSUPP),
                 f"cannot list the extended attributes of {path}")
        return []


def require_no_extended_attributes(root, label):
    """Refuse any extended attribute on ``root`` or anything below it.

    The refusal says when it was found (``label``) and names the first
    ``ATTRIBUTE_REPORT_LIMIT`` paths, relative to the folder holding
    ``root``, with their attribute names.
    """
    root = Path(root)
    paths = [root]
    if root.is_dir():
        for current, directories, files in os.walk(root):
            paths += [Path(current) / name for name in directories + files]
    found = []
    for path in paths:
        names = _attribute_names(path)
        if names:
            found.append((path.relative_to(root.parent).as_posix(), names))
    if not found:
        return
    found.sort()
    shown = "; ".join(
        f"{path}: {', '.join(names[:ATTRIBUTE_REPORT_LIMIT])}"
        + (f" and {len(names) - ATTRIBUTE_REPORT_LIMIT} more" if len(names) >
           ATTRIBUTE_REPORT_LIMIT else "")
        for path, names in found[:ATTRIBUTE_REPORT_LIMIT])
    more = len(found) - ATTRIBUTE_REPORT_LIMIT
    raise Refused(f"extended attributes {label}: {shown}"
                  + (f"; and {more} more paths" if more > 0 else ""))


# Ad-hoc sealing of the approved bundle, as v0.1.3's packaging/macos/package.sh
# did without a signing identity (lines 38-49, 268-294): nested code first (the
# CLI, the agent's native libraries, the agent's Node), then the bundle, then
# a strict deep verification. No Developer ID, no hardened runtime, no
# entitlements (v0.1.3 passes them only with an identity), no timestamp.
SEAL_BUNDLE = "Intcad.app"
SEAL_AGENT = "Intcad.app/Contents/Resources/mastra-agent/"
SEAL_CLI = ("Intcad.app/Contents/MacOS/intcad-cli", "ai.intgral.intcad.cli")
SEAL_AGENT_NODE = "ai.intgral.intcad.mastra-agent-node"
SEAL_MAIN = "Intcad.app/Contents/MacOS/Intcad"
SEAL_SIGNATURE = "Intcad.app/Contents/_CodeSignature/"


def seal_plan(inventory):
    """The ordered (path, identifier) signing steps for an approved bundle.

    The same files v0.1.3 signed: ``intcad-cli``; every ``*.node`` or
    ``*.dylib`` below the agent's ``node_modules``; every file named ``node``
    in the agent folder; then the bundle, which also signs the main
    executable.
    """
    plan = [SEAL_CLI] if SEAL_CLI[0] in inventory else []
    plan += [(name, None) for name in sorted(inventory)
             if name.startswith(SEAL_AGENT) and "/node_modules/" in name[len(SEAL_AGENT) - 1:]
             and name.endswith((".node", ".dylib"))]
    plan += [(name, SEAL_AGENT_NODE) for name in sorted(inventory)
             if name.startswith(SEAL_AGENT) and PurePosixPath(name).name == "node"]
    return plan + [(SEAL_BUNDLE, None)]


# Mach-O magic numbers, both byte orders, 32 and 64 bit, and universal (fat).
MACHO_MAGICS = frozenset(bytes.fromhex(value) for value in (
    "feedface", "feedfacf", "cefaedfe", "cffaedfe", "cafebabe", "bebafeca"))


def seal_targets(inventory):
    """Every file sealing signs: the planned nested code and the main executable."""
    return [name for name, _ in seal_plan(inventory)[:-1]] + [SEAL_MAIN]


def require_macho(stage, names):
    """Refuse a planned signing target that is not a Mach-O file.

    ``codesign`` signs any other file by writing its signature into extended
    attributes, which neither the approval nor the image may carry.
    """
    for name in names:
        with _regular(stage / name) as stream:
            magic = stream.read(4)
        _require(magic in MACHO_MAGICS,
                 f"planned signing target {name} is not a Mach-O file")


def seal_app_bundle(stage, inventory, codesign, digest):
    """Seal the approved bundle ad hoc; return its sealed inventory and record.

    Every staged file is first verified against the approved pre-signing
    inventory. A private copy of the pinned ``codesign`` then signs with fixed
    arguments and verifies the bundle. Afterwards the tree may differ from the
    approval only in the files it signed (same mode, any bytes) and in new
    files below ``Intcad.app/Contents/_CodeSignature/`` (0644); anything else
    is refused. Every file it signs must be Mach-O, and no file or folder may
    carry an extended attribute, before sealing or after it; the refusal says
    which, and names the attributes. The returned inventory is what the disk
    image must hold.
    """
    verify_installer_tree(stage, inventory)
    plan = seal_plan(inventory)
    _require(all(name in inventory for name, _ in plan[:-1]) and SEAL_MAIN in inventory,
             "the approved bundle has no executable to seal")
    signed = set(seal_targets(inventory))
    require_macho(stage, sorted(signed))
    # Found here, an attribute came with the approved tree; found after
    # sealing, codesign wrote it.
    require_no_extended_attributes(stage, "before sealing")
    try:
        with tempfile.TemporaryDirectory(dir=stage.parent) as temporary:
            work = Path(temporary)
            tool = copy_pinned_tool(codesign, work / "codesign", digest, executable=True)
            for name, identifier in plan:
                _run_dmg_tool([tool, "--force", "--sign", "-", "--timestamp=none",
                               *(["--identifier", identifier] if identifier else []),
                               stage / name], work=work)
            _run_dmg_tool([tool, "--verify", "--strict", "--deep", "--verbose=2",
                           stage / SEAL_BUNDLE], work=work)
        sealed = _sealed_inventory(stage, inventory, signed)
        require_no_extended_attributes(stage, "after sealing")
    except (OSError, subprocess.SubprocessError) as error:
        raise Refused("bundle sealing failed") from error
    record = {
        "signed": [{"path": name, "identifier": identifier,
                    "before": inventory[name]["sha256"], "after": sealed[name]["sha256"]}
                   for name, identifier in plan[:-1]]
        + [{"path": SEAL_MAIN, "identifier": None, "before": inventory[SEAL_MAIN]["sha256"],
            "after": sealed[SEAL_MAIN]["sha256"]}],
        "added": {name: sealed[name] for name in sorted(set(sealed) - set(inventory))},
    }
    return sealed, record


def _sealed_inventory(stage, inventory, signed):
    """Measure the sealed tree; refuse every change sealing may not make."""
    sealed, folder = {}, SEAL_SIGNATURE.rstrip("/")
    for current, directories, files in os.walk(stage):
        current = Path(current)
        for name in directories:
            path = current / name
            key = path.relative_to(stage).as_posix()
            _require(stat.S_ISDIR(path.lstat().st_mode) and
                     (key == folder or any(other.startswith(key + "/") for other in inventory)),
                     "sealing added an unexpected directory")
        for name in files:
            path = current / name
            key = path.relative_to(stage).as_posix()
            with _regular(path) as stream:
                info = os.fstat(stream.fileno())
                size, digest = _measure(stream, byte_limit=MAX_NATIVE_ARCHIVE_BYTES)
            mode = f"{stat.S_IMODE(info.st_mode):04o}"
            _require(info.st_nlink == 1, "sealing left a linked file")
            if key in inventory and key not in signed:
                _require({"sha256": digest, "size": size, "mode": mode} == inventory[key],
                         "sealing changed a file it may not change")
            elif key in inventory:
                _require(mode == inventory[key]["mode"] and size > 0,
                         "sealing changed a signed file's mode or emptied it")
            else:
                _require(key.startswith(SEAL_SIGNATURE) and mode == "0644" and size > 0,
                         "sealing added a file it may not add")
            sealed[key] = {"sha256": digest, "size": size, "mode": mode}
    _require(set(inventory) <= set(sealed), "sealing removed an approved file")
    _require(SEAL_SIGNATURE + "CodeResources" in sealed,
             "sealing wrote no bundle signature (_CodeSignature/CodeResources)")
    return sealed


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
                require_no_extended_attributes(mounted / bundle, "on the image")
            finally:
                _run_dmg_tool([tool, "detach", mounted], work=work)
            os.link(image, output)
        return output
    except (OSError, subprocess.SubprocessError) as error:
        raise Refused("DMG production or readback failed") from error


def msi_media_plan(media, rows, compressed):
    """Validate the Media table and bind every File row to its embedded cabinet.

    ``compressed`` is the package default from the Summary Information Word
    Count; per-file Attributes may override it. Returns the embedded cabinet
    names in Media order, a File ID to cabinet mapping, and each cabinet's
    File IDs in File.Sequence order.
    """
    _require(type(compressed) is bool, "invalid MSI package compression")
    _require(type(media) is list and bool(media) and
             all(type(row) is tuple and len(row) == 3 and
                 all(type(value) is str for value in row) for row in media),
             "invalid MSI media table")
    _require(all(re.fullmatch(r"#[A-Za-z0-9_.-]{1,64}", row[2]) for row in media),
             "MSI media is not an embedded cabinet")
    disks = [row[0] for row in media]
    lasts = [row[1] for row in media]
    _require(all(value.isdecimal() for value in (*disks, *lasts)) and
             all(int(a) < int(b) for a, b in zip(disks, disks[1:])) and
             all(int(a) < int(b) for a, b in zip(lasts, lasts[1:])),
             "invalid MSI media order")
    _require(type(rows) is list and bool(rows) and
             all(type(row) is tuple and len(row) == 5 and
                 type(row[3]) is str and row[3].isdecimal() and int(row[3]) > 0 and
                 type(row[4]) is str and row[4].isdecimal() for row in rows),
             "invalid MSI file sequence and attributes")
    _require(len({int(row[3]) for row in rows}) == len(rows), "duplicate MSI file sequence")
    conflict = MSIDB_FILE_COMPRESSED | MSIDB_FILE_NONCOMPRESSED
    lasts = [int(value) for value in lasts]
    placement, ordered = {}, [[] for _ in media]
    for row in sorted(rows, key=lambda row: int(row[3])):
        name, sequence, attributes = row[0], int(row[3]), int(row[4])
        _require(attributes & conflict != conflict, "MSI file compression attributes conflict")
        _require(bool(attributes & MSIDB_FILE_COMPRESSED) or
                 (not attributes & MSIDB_FILE_NONCOMPRESSED and compressed),
                 "MSI file source is not compressed into a cabinet")
        index = next((index for index, last in enumerate(lasts) if sequence <= last), None)
        _require(index is not None, "MSI file sequence is not covered by the media table")
        placement[name] = index
        ordered[index].append(name)
    _require(max(int(row[3]) for row in rows) <= lasts[-1],
             "MSI media does not cover the last file")
    return [row[2][1:] for row in media], placement, ordered


def verify_msi_cabinet(extracted, inventory, file_ids, rows, plan, directories):
    """Bind WiX's extracted cabinet file IDs to the approved install paths.

    The extracted tree is compared member by member, including empty files.
    The parsed cabinet directories must then carry exactly the approved File
    IDs in the cabinet the Media table assigns each File.Sequence to.
    """
    _require(type(file_ids) is dict and len(file_ids) == len(inventory) and
             set(file_ids.values()) == set(inventory) and
             len({name.casefold() for name in file_ids}) == len(file_ids) and
             all(re.fullmatch(r"[A-Za-z_][A-Za-z0-9_.]{0,71}", name) for name in file_ids),
             "invalid MSI member mapping")
    _require(type(rows) is list and len(rows) == len(file_ids) and
             all(type(row) is tuple and len(row) == 5 for row in rows),
             "invalid MSI file table")
    ids = [row[0] for row in rows]
    _require(len(set(ids)) == len(ids) and set(ids) == set(file_ids),
             "MSI file table differs from the approval")
    sizes = {row[0]: row[2] for row in rows}
    expected = {key: inventory[name] for key, name in file_ids.items()}
    for key, facts in expected.items():
        recorded = sizes[key]
        _require(type(recorded) is str and recorded.isdecimal() and
                 int(recorded) == facts["size"], "MSI file size mismatch")
    verify_installer_tree(extracted, expected)
    names, placement, ordered = plan
    _require(len(names) == len(directories), "MSI cabinet set differs from the media table")
    members, folded = {}, set()
    for directory in directories:
        for key, (size, _) in directory.items():
            _require(key.casefold() not in folded, "duplicate MSI cabinet member")
            folded.add(key.casefold())
            members[key] = size
    _require(set(members) == set(expected) and
             all(members[key] == facts["size"] for key, facts in expected.items()),
             "MSI cabinet members differ from the approval")
    _require(set(placement) == set(expected) and
             all(0 <= index < len(directories) and key in directories[index]
                 for key, index in placement.items()),
             "MSI cabinet placement differs from the media table")
    _require([list(directory) for directory in directories] == ordered,
             "MSI cabinet member order differs from the File table")


def embedded_cabinet_directories(path, names):
    """Parse the directory of every embedded cabinet the media table names."""
    directories = []
    for name in names:
        try:
            directories.append(cabinet.parse(
                read_stream(path, name, MAX_NATIVE_CABINET_BYTES)))
        except cabinet.CabinetError as error:
            raise Refused("invalid MSI cabinet directory") from error
    return directories


def msi_recipe_arguments(tools, stage, inventory, version):
    return [
        "-ext", str(tools / "WixToolset.UI.wixext.dll"),
        "-ext", str(tools / "WixToolset.Util.wixext.dll"),
        "-culture", "en-US", "-loc", str(tools / "solidcraft.en-us.wxl"),
        "-d", f"Version={version}", "-d", f"DisplayVersion={version}", "-d", f"BinDir={stage}",
        "-d", f"IconPath={tools / 'solidcraft.ico'}",
        "-d", f"HasMastra={int('mastra/runtime.json' in inventory)}",
        "-d", f"HasMastraAgent={int('mastra-agent/agent.json' in inventory)}",
        "-d", f"LicenseRtf={tools / 'INTCAD-LICENSE.rtf'}",
        "-d", f"AssentPath={stage / 'vc-runtime-accepted.json'}",
    ]


def verify_msi_identity(raw, file_ids):
    """Read decompiled MSI metadata, never run an installation/custom action."""
    _require(b"<!DOCTYPE" not in raw and b"<!ENTITY" not in raw, "unexpected MSI XML declaration")
    try:
        root = ElementTree.fromstring(raw)
    except ElementTree.ParseError as error:
        raise Refused("invalid MSI metadata") from error
    ns = "{http://wixtoolset.org/schemas/v4/wxs}"
    package = root.find(f"{ns}Package")
    _require(package is not None and package.get("UpgradeCode", "").strip("{}").upper() ==
             MSI_UPGRADE_CODE, "MSI upgrade identity mismatch")
    folders = {entry.get("Id"): entry for entry in root.iter(f"{ns}Directory")}
    parents = {child: parent for parent in root.iter() for child in parent}
    install = folders.get("INSTALLFOLDER")
    _require(install is not None and install.get("Name") == "Intcad" and
             parents.get(install) is not None and
             parents[install].get("Id") in {"ProgramFiles64Folder", "ProgramFiles6432Folder"},
             "MSI install mapping mismatch")
    found = {}
    def destination(directory):
        parts, seen = [], set()
        while directory is not install:
            _require(directory is not None and directory not in seen, "MSI install mapping mismatch")
            seen.add(directory)
            if directory.tag == f"{ns}DirectoryRef":
                directory = folders.get(directory.get("Id"))
                continue
            if directory.tag == f"{ns}Directory":
                name = directory.get("Name")
                _require(bool(name), "MSI install mapping mismatch")
                parts.append(name)
            directory = parents.get(directory)
        return list(reversed(parts))

    for item in root.iter(f"{ns}File"):
        identity = item.get("Id")
        _require(identity not in found and identity in file_ids, "MSI file mapping mismatch")
        name = item.get("Name")
        _require(bool(name), "MSI install mapping mismatch")
        component = parents.get(item)
        directory = folders.get(component.get("Directory")) if component is not None else None
        if directory is None:
            directory = parents.get(component)
        found[identity] = "/".join([*destination(directory), name])
    _require(found == file_ids, "MSI install mapping mismatch")


def verify_msi_tables(tables, version):
    """Enforce the frozen install/upgrade behavior from the produced database."""
    upgrades = tables["Upgrade"]
    _require(any(code.strip("{}").upper() == MSI_UPGRADE_CODE and minimum == "" and maximum == version and
                 flags.isdecimal() and int(flags) & 512 and not int(flags) & 2 and
                 action == "WIX_UPGRADE_DETECTED"
                 for code, minimum, maximum, flags, action in upgrades),
             "MSI same-version upgrade removal is missing")
    _require(("INSTALLFOLDER", "PreviousInstallFolder") in tables["AppSearch"] and
             ("PreviousInstallFolder", "2", r"Software\Intcad", "InstallDir", "18") in tables["RegLocator"],
             "MSI install-directory registry lookup is missing")
    # WiX MajorUpgrade's default is afterInstallValidate. The frozen
    # recipe does not narrow these actions with conditions.
    sequence = {action: int(value) for action, condition, value in tables["InstallExecuteSequence"]
                if condition == "" and value.isdecimal()}
    _require(0 < sequence.get("FindRelatedProducts", 0) < sequence.get("InstallValidate", 0) <
             sequence.get("RemoveExistingProducts", 0) < sequence.get("InstallInitialize", 0) and
             0 < sequence.get("AppSearch", 0) < sequence.get("CostFinalize", 0) <
             sequence.get("InstallValidate", 0),
             "MSI upgrade or install-directory search is not scheduled")
    files = {name: component for name, component, _, _, _ in tables["File"]}
    _require(("Main", "1") in tables["Feature"] and all(
             name in files and ("Main", files[name]) in tables["FeatureComponents"]
             for name in ("SolidcraftExe", "SolidcraftCliExe")), "MSI main feature omits an executable")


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


def produce_msi(stage, inventory, file_ids, kit, kit_inventory, version, output,
                 stats=None):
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
    _require(MSI_RECIPE_INPUTS <= set(kit_inventory), "missing frozen MSI recipe inputs")
    if "mastra-agent/agent.json" in inventory:
        _require("vc-runtime-accepted.json" in inventory, "missing approved runtime assent")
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
                      *msi_recipe_arguments(tools, stage, inventory, version), "-o", msi], work=work)
            with _regular(msi) as stream:
                _require(stream.read(8) == bytes.fromhex("d0cf11e0a1b11ae1"), "invalid MSI database header")
            tables = read_tables(msi)
            verify_msi_tables(tables, version)
            plan = msi_media_plan(tables["Media"], tables["File"],
                                  bool(read_summary_word_count(msi) & SUMMARY_COMPRESSED))
            directories = embedded_cabinet_directories(msi, plan[0])
            decompiled = work / "readback.wxs"
            _run_wix([wix, "msi", "decompile", "-x", extracted, "-o", decompiled, msi],
                     work=work)
            with _regular(decompiled) as stream:
                raw = stream.read(16 * 1024 * 1024 + 1)
            _require(len(raw) <= 16 * 1024 * 1024, "MSI metadata exceeds byte limit")
            if stats is not None:
                _require(type(stats) is dict, "invalid MSI production stats")
                stats["decompileBytes"] = len(raw)
                stats["fileIdCount"] = len(file_ids)
            verify_msi_identity(raw, file_ids)
            verify_msi_cabinet(extracted / "File", inventory, file_ids, tables["File"],
                               plan, directories)
            os.link(msi, output)
        return output
    except (OSError, subprocess.SubprocessError) as error:
        raise Refused("MSI production or readback failed") from error
