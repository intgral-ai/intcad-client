"""Opt-in INT-1497 replay. No provisioning, installed application, or retries of the probe."""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import socket
import stat
import struct
import subprocess
import sys
import time
import uuid
import xml.etree.ElementTree as ET
import zipfile


HERE = Path(__file__).resolve().parent
RECEIPT = Path("/home/hyjing/.local/state/intcad-e2e/windows/int1497-route1/receipt-static-crt")
SOURCE_SHA = "22f427c8c0de3aec42299edc8c70056d8c86a870"
TREE_SHA = "35480adef89428463fcd8b2c384926b48d343f5c"
HELPER_SHA = "68465cf9e328742c9752c91c6b90846e69850dbf899708728bb7dc2360740082"
PE_SHA = "8934a941e43610776a1880a1d0eb3c3a13a720b54840025e74d12f7216af3f6f"
BUILD_SHA = "3a99681d3e0a1f3c85e6bfd2d98de642b0391320acc1c5ab4221f82f8cecd8f1"
ARCHIVE_SHA = "8cbcf36279a48d5fec57d4bc00f174f3d825b0ff530990fd04ac1a5f09f34c7f"
SEAL_SHA = "615d60cde6c84624c24cfa8736b1b974baa6163bea8e7b5fd1541b747ed9e0f3"
GOLDEN_NAME = "win11-24h2-755a90d43e82-golden.qcow2"
GOLDEN_SHA = "ac1bccc2a5e0611d34eb2addbf8f88dc5634e584d5add8750cbbc2456cd7fba2"
RUNTIME_NAME = "PowerShell-7.6.6-win-x64.zip"
RUNTIME_SIZE = 106328873
RUNTIME_SHA = "02fe458be20493fbdf43f61ea20610b811ee6c738ab1676c61b9cfcd1a33c860"
RUNTIME_RELEASE = "PowerShell/PowerShell v7.6.6 asset 551207033"
PE_SIZE = 239767040
RUN = 45254039288
ARTIFACT = 14860825838
Q = "{http://libvirt.org/schemas/domain/qemu/1.0}"
DEVICES = {"disk", "graphics", "emulator", "controller", "input", "video", "memballoon", "audio"}
ZIP_LIMIT = 512 << 20
GIB = 1 << 30
# Pre-handoff guest calls are bounded but generous: the first Windows
# PowerShell start plus the protected staging-directory/ACL setup can take
# well over 25 s on a freshly booted image.  These are upper bounds, never
# deadlines that may grow: Start stays short because the interactive handoff
# deadline (HANDOFF_SECONDS) and the 2,000 ms probe remain unchanged.
STAGE_SECONDS = 180
PREPARE_SECONDS = 120
START_SECONDS = 30
RELEASE_SECONDS = 15
# The scheduled task's own limit is 480 s (guest helper), covering ~60 s of
# handler setup plus the probe's 180 s window wait and its resize work.  The
# host deadline is slightly shorter so the driver names the handoff timeout
# itself instead of being masked by a task kill or a truncated final poll.
HANDOFF_SECONDS = 450
# A freshly booted image can still be initialising the interop, identity and
# C:\ProgramData surface that Stage depends on.  Before the one mutating Stage
# call the host repeats one minimal, read-only labelled probe: a fixed attempt
# count (six) inside one overall cap of 180 s.  Each attempt is its own recorded
# guest mode.  Nothing here creates the staging root, changes an ACL, touches
# the app, or retries a mutating call.
READY_SECONDS = 180
READY_ATTEMPT_SECONDS = 30
READY_ATTEMPTS = 6
READY_BACKOFF_SECONDS = 3
GUEST_BOUNDS = {"Ready": READY_ATTEMPT_SECONDS, "Stage": STAGE_SECONDS,
                "Prepare": PREPARE_SECONDS, "Start": START_SECONDS,
                "Poll": 10, "Release": RELEASE_SECONDS}
# The guest helper is delivered as a file, never through ssh stdin: a stalled
# or never-closed stdin pipe is a known post-boot hang, and a bootstrap that
# reads stdin cannot run any guest code while it waits.  The upload is one
# bounded attempt; the bootstrap verifies this pinned file in-guest, then runs
# the verified bytes as an in-memory scriptblock, so a missing, short or
# mismatched file fails closed and no execution policy can refuse the load.
HELPER_FILE = "windows-resize-replay-guest.ps1"
GUEST_SCRIPT_SIZE = 52743
GUEST_SCRIPT_SHA = "47d5852b74983dfaeb2acd1a91e2cba105094e2b8d66373c521d4d66d26b6b4e"
UPLOAD_SECONDS = 45
# Cold-boot transport readiness for the one authorized upload.  A fresh
# Windows image starts sshd when it starts, which can be well after the fixed
# boot grace; the host waits for the SSH identification before uploading so a
# cold boot cannot consume the attempt before Ready ever runs.
BANNER_SECONDS = 300
# A failed guest call keeps a small, sanitized excerpt for diagnosis.  Raw
# output is read up to a fixed cap, secrets/environment dumps are redacted,
# and each excerpt is truncated; nothing unbounded or credential-bearing is
# written to the run evidence.
DIAGNOSTIC_RAW_LIMIT = 4096
DIAGNOSTIC_EXCERPT_LIMIT = 600
# A failed guest check reports one bounded, sanitized line after this fixed
# prefix.  The guest only emits messages it authored, so the reason identifies
# the failed check without exposing arbitrary OS exception text or paths.
GUEST_REASON_PREFIX = "replay check: "
GUEST_REASON_LIMIT = 160
GUEST_CALL_LOG_LIMIT = 64
DIAGNOSTIC_SECRETS = (
    re.compile(r"(?i)\bauthorization\b\s*[:=]\s*[^\n]+"),
    re.compile(r"(?i)\b(?:password|passwd|passphrase|token|secret|api[-_]?key|"
               r"credential)\b\s*[:=]\s*\S+"),
    re.compile(r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]+"),
    re.compile(r"-----BEGIN [A-Z ]+-----.*?(?:-----END [A-Z ]+-----|$)", re.S),
    re.compile(r"(?im)^\s*[A-Z][A-Z0-9_]{2,}\s*=.*$"),
    re.compile(r"(?i)\b(?:ssh|ecdsa|rsa)-[a-z0-9-]+\s+[A-Za-z0-9+/=]{16,}"),
)


def diagnostic_excerpt(data):
    if isinstance(data, bytes):
        data = data[:DIAGNOSTIC_RAW_LIMIT].decode("utf-8", "replace")
    elif not isinstance(data, str):
        data = ""
    data = data[:DIAGNOSTIC_RAW_LIMIT]
    for pattern in DIAGNOSTIC_SECRETS:
        data = pattern.sub("[redacted]", data)
    data = "".join(ch if ch in "\n\t" or 32 <= ord(ch) < 127 else " " for ch in data)
    return data[:DIAGNOSTIC_EXCERPT_LIMIT]


def guest_reason(stdout, stderr):
    # Prefer the guest's own stderr line.  Only the fixed marker qualifies:
    # redaction and printable/one-line normalisation run first, then the short
    # cap.  Text without the marker never becomes a reason.
    for data in (stderr, stdout):
        for line in diagnostic_excerpt(data).splitlines():
            line = line.strip()
            if line.startswith(GUEST_REASON_PREFIX):
                reason = line[len(GUEST_REASON_PREFIX):]
                reason = "".join(ch if 32 <= ord(ch) < 127 else " " for ch in reason).strip()
                return reason[:GUEST_REASON_LIMIT]
    return ""


def update_json(path, value):
    with path.open("w", encoding="utf-8") as f:
        json.dump(value, f, sort_keys=True, indent=2)
        f.write("\n")
        f.flush()
        os.fsync(f.fileno())


class Blocked(Exception):
    pass


def require(condition, message):
    if not condition:
        raise Blocked(message)


def clean_path(path):
    p = Path(path)
    require(p.is_absolute() and not any(ord(c) < 32 for c in str(path)), "absolute path required")
    require(str(p) == str(path) and p.resolve(strict=True) == p, "noncanonical or linked path")
    return p


def directory(path, private=False):
    p = clean_path(path)
    s = p.stat()
    require(stat.S_ISDIR(s.st_mode) and s.st_uid == os.getuid(), "directory not owned")
    require(not s.st_mode & (0o077 if private else 0o022), "unsafe directory mode")
    return p


def file_open(path, private=False):
    p = clean_path(path)
    fd = os.open(p, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    f = os.fdopen(fd, "rb")
    s = os.fstat(f.fileno())
    if not (stat.S_ISREG(s.st_mode) and s.st_uid == os.getuid() and
            not s.st_mode & (0o077 if private else 0o022) and s.st_nlink == 1):
        f.close()
        raise Blocked("unsafe file target")
    return f


def pinned(path, digest, size=None, private=False):
    try:
        with file_open(path, private) as f:
            require(size is None or os.fstat(f.fileno()).st_size == size, "pinned size mismatch")
            require(hashlib.file_digest(f, "sha256").hexdigest() == digest, "pinned digest mismatch")
    except OSError as e:
        raise Blocked("pinned input unavailable") from e


def safe_zip_name(name):
    require(len(name) <= 192 and re.fullmatch(r"[A-Za-z0-9_.+/-]+", name), "unsafe ZIP path")
    parts = name.rstrip("/").split("/")
    require(all(x and not x.endswith(".") and not re.fullmatch(
        r"(?i:con|prn|aux|nul|com[0-9]|lpt[0-9])", x.split(".")[0]
    ) for x in parts) and not name.endswith("//"), "unsafe ZIP path")
    return parts


def zip_stream(z, entry):
    with z.open(entry) as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def check_zip(path, *, candidate=False, runtime=False):
    try:
        with file_open(path, private=True) as f, zipfile.ZipFile(f) as z:
            if candidate or runtime:
                digest, size = (ARCHIVE_SHA, 80666430) if candidate else (RUNTIME_SHA, RUNTIME_SIZE)
                f.seek(0)
                require(os.fstat(f.fileno()).st_size == size and
                        hashlib.file_digest(f, "sha256").hexdigest() == digest, "pinned ZIP bytes changed")
            records = z.infolist()
            require(0 < len(records) <= 4096 and not z.comment, "ZIP directory bounds")
            f.seek(-22, os.SEEK_END)
            sig, disk_no, dir_disk, count_here, count, length, offset, comment = struct.unpack("<4s4H2IH", f.read(22))
            require(sig == b"PK\x05\x06" and disk_no == dir_disk == comment == 0
                    and count_here == count == len(records) and offset == z.start_dir
                    and offset + length == os.fstat(f.fileno()).st_size - 22, "ZIP end or directory mismatch")
            seen = {}
            explicit = set()
            total = 0
            digests = {}
            ranges = []
            for e in records:
                name = e.orig_filename
                parts = safe_zip_name(name)
                folder = e.is_dir()
                require(name == e.filename and not e.flag_bits & ~(0x800 | 0x08 | 0x06)
                        and e.compress_type in (0, 8), "unsupported ZIP entry encoding")
                mode = (e.external_attr >> 16) & 0o170000
                require(mode in (0, 0o040000 if folder else 0o100000)
                        and not e.external_attr & 0x400 and not e.external_attr & 0x48
                        and (not folder or e.file_size == 0), "ZIP non-regular entry")
                for i in range(1, len(parts) + 1):
                    prefix = "/".join(parts[:i])
                    key = prefix.lower()
                    val = (prefix, i < len(parts) or folder)
                    require(seen.get(key, val) == val, "ZIP case or file/directory collision")
                    seen[key] = val
                require(key not in explicit, "duplicate ZIP member")
                explicit.add(key)
                total += e.file_size
                require(total <= ZIP_LIMIT, "ZIP expanded size bound")
                # Verify raw local header names too, not just interpreted central names.
                f.seek(e.header_offset)
                header = f.read(30)
                require(len(header) == 30 and header[:4] == b"PK\x03\x04", "ZIP local header")
                flags, method = struct.unpack_from("<HH", header, 6)
                n, extra = struct.unpack_from("<HH", header, 26)
                require(flags == e.flag_bits and method == e.compress_type
                        and f.read(n) == name.encode("ascii"), "ZIP local/central mismatch")
                end = e.header_offset + 30 + n + extra + e.compress_size
                require(end <= z.start_dir, "ZIP member outside data area")
                ranges.append((e.header_offset, end))
                digests[name] = zip_stream(z, e)  # includes CRC check
            ranges.sort()
            require(ranges[0][0] == 0 and all(a[1] <= b[0] for a, b in zip(ranges, ranges[1:])),
                    "ZIP overlapping or prepended records")
            if candidate:
                require(set(digests) == {"SHA256SUMS", "intcad.exe", "build.json"}
                        and digests["intcad.exe"] == PE_SHA and digests["build.json"] == BUILD_SHA
                        and z.getinfo("intcad.exe").file_size == PE_SIZE, "candidate ZIP member identity")
            else:
                require({"pwsh.exe", "pwsh.dll"} <= set(digests), "runtime ZIP required members")
                if runtime:
                    require({"pwsh.runtimeconfig.json", "pwsh.deps.json", "hostfxr.dll",
                             "hostpolicy.dll", "coreclr.dll"} <= set(digests), "runtime ZIP layout")
                    with z.open("pwsh.exe") as pe:
                        check_pe(pe)
            return digests
    except (OSError, zipfile.BadZipFile, ValueError, EOFError, NotImplementedError) as e:
        raise Blocked("ZIP integrity or archive access failure") from e


def check_pe(f):
    dos = f.read(64)
    require(len(dos) == 64 and dos[:2] == b"MZ", "missing Windows PE header")
    offset, = struct.unpack_from("<I", dos, 60)
    require(64 <= offset <= 1 << 20, "invalid PE header offset")
    f.seek(offset)
    pe = f.read(26)
    require(len(pe) == 26 and pe[:6] == b"PE\0\0\x64\x86"
            and pe[24:] == b"\x0b\x02", "expected Windows x64 PE")


def read_small(path, limit=32768):
    with file_open(path, True) as f:
        data = f.read(limit + 1)
    require(len(data) <= limit, "unexpected metadata size")
    return data


def check_static_crt(f):
    # The shipped Windows package links the C runtime statically, so a
    # diagnostic build must too: otherwise the app needs a VC++ redistributable
    # this image does not carry and cannot start at all (status 0xC0000135).
    # Walk the import directory of the PE this gate already opened.
    banned = {"vcruntime140.dll", "vcruntime140_1.dll", "mscp140.dll", "msvcp140.dll"}
    f.seek(0)
    data = f.read()
    require(len(data) > 64 and data[:2] == b"MZ", "missing DOS header")
    pe = int.from_bytes(data[60:64], "little")
    require(pe + 24 <= len(data) and data[pe:pe + 4] == b"PE\0\0", "missing PE signature")
    sections = int.from_bytes(data[pe + 6:pe + 8], "little")
    opt_size = int.from_bytes(data[pe + 20:pe + 22], "little")
    opt = pe + 24
    require(int.from_bytes(data[opt:opt + 2], "little") == 0x020B, "not a PE32+ image")
    import_rva = int.from_bytes(data[opt + 120:opt + 124], "little")
    import_size = int.from_bytes(data[opt + 124:opt + 128], "little")
    if not import_rva or not import_size:
        return
    table = opt + opt_size
    spans = []
    for i in range(sections):
        entry = table + i * 40
        require(entry + 40 <= len(data), "truncated section table")
        vsize = int.from_bytes(data[entry + 8:entry + 12], "little")
        vaddr = int.from_bytes(data[entry + 12:entry + 16], "little")
        raw_size = int.from_bytes(data[entry + 16:entry + 20], "little")
        raw_ptr = int.from_bytes(data[entry + 20:entry + 24], "little")
        spans.append((vaddr, vsize or raw_size, raw_ptr))

    def offset(rva):
        for vaddr, size, raw_ptr in spans:
            if vaddr <= rva < vaddr + size:
                return raw_ptr + (rva - vaddr)
        raise Blocked("import directory outside every section")

    walk = offset(import_rva)
    for index in range(4096):
        entry = walk + index * 20
        require(entry + 20 <= len(data), "truncated import directory")
        name_rva = int.from_bytes(data[entry + 12:entry + 16], "little")
        if name_rva == 0:
            return
        start = offset(name_rva)
        end = data.find(b"\0", start, min(start + 256, len(data)))
        require(end != -1, "unterminated import name")
        name = data[start:end].decode("ascii", "strict").lower()
        require(name not in banned, f"dynamic C runtime import: {name}")
    raise Blocked("import directory has no terminator")


def receipt_inputs(root):
    require(str(root) == str(RECEIPT), "receipt root is not allowlisted")
    directory(root, True)
    directory(root / "verified", True)
    seal = root / "hosted.SHA256SUMS"
    pinned(seal, SEAL_SHA, private=True)
    expected = {"artifact.json", "artifacts.json", "artifact.zip", "checked-at.txt", "job.log",
                "jobs.json", "run.json", "verification.exit", "verification.json",
                "verification.stderr", "verified/build.json", "verified/intcad.exe", "verified/SHA256SUMS"}
    seen = set()
    for line in read_small(seal).decode("ascii").splitlines():
        match = re.fullmatch(r"([0-9a-f]{64})  \./([A-Za-z.0-9_-]+(?:/[A-Za-z.0-9_-]+)?)", line)
        require(match, "malformed receipt seal")
        digest, name = match.groups()
        require(name in expected and name not in seen, "receipt seal member mismatch")
        pinned(root / name, digest, private=True)
        seen.add(name)
    require(seen == expected and read_small(root / "verification.exit") == b"0\n", "receipt not verified")
    v = json.loads(read_small(root / "verification.json"))
    require(all(v.get(k) == value and type(v[k]) is type(value) for k, value in {
        "status": "verified", "repository": "intgral-ai/intcad",
        "source_commit": SOURCE_SHA, "run_id": RUN, "run_attempt": 1, "artifact_id": ARTIFACT,
        "executable_sha256": PE_SHA, "executable_size": PE_SIZE,
        "archive_sha256": ARCHIVE_SHA, "archive_size": 80666430, "receipt_sha256": BUILD_SHA,
    }.items()), "receipt candidate identity mismatch")
    archive = root / "artifact.zip"
    pinned(archive, ARCHIVE_SHA, 80666430, True)
    check_zip(archive, candidate=True)
    exe = root / "verified/intcad.exe"
    pinned(exe, PE_SHA, PE_SIZE, True)
    with file_open(exe, True) as f:
        check_pe(f)
        check_static_crt(f)
    runtime = root / RUNTIME_NAME
    pinned(runtime, RUNTIME_SHA, RUNTIME_SIZE, True)
    check_zip(runtime, runtime=True)
    return exe, runtime


def cmd(args, seconds=15, *, data=None, stdin=None, env=None, label=None, notice=None):
    started = time.monotonic()
    try:
        extra = {} if data is not None or stdin is None else {"stdin": stdin}
        result = subprocess.run(args, input=data, capture_output=True, timeout=seconds,
                                env=env, check=False, **extra)
    except (subprocess.TimeoutExpired, OSError) as e:
        if notice is not None:
            notice("timeout", started, None, getattr(e, "stdout", None), getattr(e, "stderr", None))
        raise Blocked(f"{label or args[0]} timed out or unavailable") from e
    if result.returncode != 0:
        if notice is not None:
            notice("failed", started, result.returncode, result.stdout, result.stderr)
        raise Blocked(f"{label or args[0]} failed")
    return result.stdout.decode("utf-8", "strict")


def git(source, *args, seconds=30):
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(GIT_OPTIONAL_LOCKS="0", GIT_TERMINAL_PROMPT="0")
    return cmd(["git", "-c", "core.fsmonitor=false", "-c", "core.untrackedCache=false",
                "-C", str(source), *args], seconds, env=env, label="read-only source verification")


def source_inputs(source):
    source = directory(source)
    require(git(source, "rev-parse", "--show-toplevel").rstrip("\n") == str(source),
            "source is not the checkout root")
    require(git(source, "rev-parse", "HEAD", "HEAD^{tree}").splitlines() == [SOURCE_SHA, TREE_SHA],
            "stale source revision or tree")
    # The receipt is for the immutable app tree; only the separately pinned
    # diagnostic script may differ, and only as an unstaged edit.
    require(git(source, "status", "--porcelain=v1", "--untracked-files=all", "--ignore-submodules=none")
            in {"", " M tools/windows-resize-smoke.ps1\n"}, "source has changes outside the pinned probe")
    require(not any(s and (s[0].islower() or s[0] == "S") for s in
                    git(source, "ls-files", "-v", "-z").split("\0")), "source index hides working bytes")
    probe = source / "tools/windows-resize-smoke.ps1"
    pinned(probe, HELPER_SHA)
    return probe


def netargs(port):
    require(type(port) is int and 25000 <= port < 28000, "SSH lease range")
    return ["-netdev", f"user,id=intcadnet,restrict=on,ipv6=off,hostfwd=tcp:127.0.0.1:{port}-:22",
            "-device", "e1000e,netdev=intcadnet,addr=0x9"]


def xml_build(name, disk, backing, port, ident, vnc_password=None):
    ET.register_namespace("qemu", Q[1:-1])
    root = ET.fromstring("""<domain type="kvm">
  <memory unit="GiB">8</memory><currentMemory unit="GiB">8</currentMemory><vcpu placement="static">4</vcpu>
  <os><type arch="x86_64" machine="q35">hvm</type></os><features><acpi/><apic/></features>
  <cpu mode="host-passthrough" check="none" migratable="on"/><clock offset="localtime"/>
  <on_poweroff>destroy</on_poweroff><on_reboot>destroy</on_reboot><on_crash>destroy</on_crash>
  <devices>
    <disk type="file" device="disk">
      <driver name="qemu" type="qcow2" cache="writeback" discard="unmap"/>
      <target dev="sda" bus="sata"/><boot order="1"/>
    </disk>
    <controller type="sata" index="0"/><controller type="usb" model="qemu-xhci"/>
    <input type="tablet" bus="usb"/><input type="keyboard" bus="usb"/>
    <graphics type="vnc" port="-1" autoport="yes" listen="127.0.0.1">
      <listen type="address" address="127.0.0.1"/>
    </graphics>
    <video><model type="vga" vram="32768" heads="1" primary="yes"/></video>
    <audio id="1" type="none"/>
    <memballoon model="virtio"/>
  </devices>
</domain>""")
    for tag, value in (("name", name), ("uuid", ident)):
        ET.SubElement(root, tag).text = value
    if vnc_password is not None:
        root.find("devices/graphics").set("passwd", vnc_password)
    d = root.find("devices/disk")
    ET.SubElement(d, "source", file=disk)
    b = ET.SubElement(d, "backingStore", type="file")
    ET.SubElement(b, "format", type="qcow2")
    ET.SubElement(b, "source", file=backing)
    ET.SubElement(b, "backingStore")
    qemu = ET.SubElement(root, Q + "commandline")
    for arg in netargs(port):
        ET.SubElement(qemu, Q + "arg", value=arg)
    return ET.tostring(root, encoding="unicode")


def one(parent, label):
    matches = parent.findall(label)
    require(len(matches) == 1, f"invalid domain XML element: {label}")
    return matches[0]


def libvirt_index(value):
    # libvirt domaincommon.rng: diskSourceCommon and backingStore admit a
    # positive index. Live QEMU storage-node IDs are unsigned ints.
    return bool(re.fullmatch(r"[1-9][0-9]{0,9}", value)) and int(value) <= 4294967295


def disk_source(node, path, live):
    if node.get("file") != path or list(node) or (node.text or "").strip():
        return False
    if set(node.attrib) == {"file"}:
        return True
    return live and set(node.attrib) == {"file", "index"} and libvirt_index(node.get("index"))


def verify_watchdog(root, devices, live):
    watchdogs = list(root.iter("watchdog"))
    if not watchdogs:
        return
    # The proposed q35 XML has no watchdog. Accept only libvirt's observed
    # x86-64 q35 default, including its generated alias, on live readback.
    require(live and len(watchdogs) == 1 and devices.findall("watchdog") == watchdogs,
            "unexpected watchdog placement or count")
    os_type = one(one(root, "os"), "type")
    require(os_type.get("arch") == "x86_64" and os_type.text == "hvm"
            and re.fullmatch(r"(?:q35|pc-q35-[0-9]+\.[0-9]+(?:\.[0-9]+)?)", os_type.get("machine", "")),
            "watchdog outside replay q35 machine")
    watchdog = watchdogs[0]
    require(watchdog.attrib == {"model": "itco", "action": "reset"}
            and not (watchdog.text or "").strip() and len(watchdog) == 1,
            "unexpected watchdog configuration")
    alias = watchdog[0]
    require(alias.tag == "alias" and alias.attrib == {"name": "watchdog0"} and not list(alias)
            and not (alias.text or "").strip() and not (alias.tail or "").strip(),
            "unexpected watchdog alias")


def verify_xml(text, name, ident, disk, backing, port, *, backing_required, live):
    require(len(text) <= 131072 and "<!" not in text, "unexpected domain XML")
    try:
        root = ET.fromstring(text)
    except ET.ParseError as e:
        raise Blocked("malformed domain XML") from e
    require(root.tag == "domain" and root.get("type") == "kvm"
            and one(root, "name").text == name and one(root, "uuid").text == ident, "domain name or UUID mismatch")
    ns_nodes = [e for e in root.iter() if e.tag.startswith("{")]
    qemu = one(root, Q + "commandline")
    require(not qemu.attrib and ns_nodes == [qemu, *qemu]
            and all(e.tag == Q + "arg" and not list(e) and set(e.attrib) == {"value"} for e in qemu)
            and [e.get("value") for e in qemu] == netargs(port), "QEMU isolation arguments mismatch")
    devices = one(root, "devices")
    verify_watchdog(root, devices, live)
    require(all(e.tag in DEVICES or e.tag == "watchdog" for e in devices), "unexpected VM device")
    require(all(e.attrib == {"type": "none", "id": "1"} and not list(e)
                for e in devices.findall("audio")), "unexpected audio backend")
    require(not any(e.tag in {"network", "interface", "hostdev", "redirdev", "vsock", "shmem",
                             "filesystem", "channel", "filterref"} for e in root.iter()), "unexpected VM path")
    d = one(devices, "disk")
    require(d.get("type") == "file" and d.get("device") == "disk"
            and one(d, "driver").get("type") == "qcow2"
            and disk_source(one(d, "source"), disk, live)
            and one(d, "target").attrib == {"dev": "sda", "bus": "sata"}
            and all(e.tag in {"driver", "source", "target", "boot", "backingStore", "alias", "address"} for e in d),
            "overlay disk mismatch")
    if backing_required or d.find("backingStore") is not None:
        b = one(d, "backingStore")
        require(b.get("type") == "file" and (set(b.attrib) == {"type"} or
                    (live and set(b.attrib) == {"type", "index"} and libvirt_index(b.get("index"))))
                and one(b, "format").attrib == {"type": "qcow2"} and not list(one(b, "format"))
                and disk_source(one(b, "source"), backing, live)
                and not one(b, "backingStore").attrib and not list(one(b, "backingStore"))
                and len(b) == 3, "golden backing mismatch")
    v = one(devices, "graphics")
    listener = one(v, "listen")
    require(v.get("type") == "vnc" and v.get("listen") == "127.0.0.1"
            and v.get("autoport") == "yes" and not set(v.attrib) - {"type", "port", "autoport", "listen", "passwd"}
            and (v.get("passwd") is None if live else re.fullmatch(r"[0-9a-f]{8}", v.get("passwd", "")))
            and len(v) == 1 and listener.attrib == {"type": "address", "address": "127.0.0.1"},
            "nonloopback or unexpected graphics configuration")
    vnc = v.get("port", "")
    require((live and re.fullmatch(r"59[0-9]{2}", vnc)) or (not live and vnc == "-1"), "unexpected VNC port")
    return int(vnc)


def safe_dir_child(parent, name):
    p = parent / name
    p.mkdir(mode=0o700)
    return directory(p, True)


def ensure_unused(virsh, name, vm, lease, run_dir):
    require(name not in virsh("list", "--all", "--name").splitlines(), "domain already exists")
    require(not any(os.path.lexists(p) for p in (vm, lease, run_dir)), "task directory or lease already exists")


def owned_call(vm, operation, *args, **kwargs):
    vm.readback()
    return operation(*args, **kwargs)


def left(deadline, cap):
    seconds = min(cap, deadline - time.monotonic())
    require(seconds > 0, "operation exceeded deadline")
    return seconds


def worktrees(source):
    blocks, current = [], []
    for field in git(source, "worktree", "list", "--porcelain", "-z").split("\0"):
        if not field:
            if current:
                blocks.append(current)
                current = []
        elif field.startswith("worktree ") and current:
            blocks.append(current)
            current = [field]
        else:
            current.append(field)
    if current:
        blocks.append(current)
    require(blocks, "worktree list was empty")
    records = []
    for block in blocks:
        head = block[0]
        require(head.startswith("worktree ") and len(head) > 9, "malformed worktree record")
        path = Path(head[9:])
        require(path.is_absolute(), "malformed worktree record")
        records.append((path, block[1:]))
    return records


def disk_guard(source, state):
    roots, skipped = {Path(state), RECEIPT}, []
    for path, rest in worktrees(source):
        prunable = any(field == "prunable" or field.startswith("prunable ")
                       for field in rest)
        if prunable:
            # `Path.exists()` follows symlinks and can report False for a
            # dangling link, a link loop or a permission error. Only a path
            # whose own directory entry is gone (`lstat` FileNotFoundError) is
            # treated as absent; anything else stays in the budget or blocks.
            try:
                os.lstat(path)
            except FileNotFoundError:
                skipped.append(path)
                continue
            except OSError as e:
                raise Blocked("disk guard: worktree path unavailable") from e
        roots.add(path)
    if skipped:
        names = ", ".join(ascii(str(p)) for p in skipped)
        print(f"disk guard: ignoring {len(skipped)} prunable registration(s) "
              f"with no directory: {names[:512]}", file=sys.stderr)
    physical = {p.resolve(strict=True) for p in roots}
    roots = sorted(p for p in physical if not any(q in p.parents for q in physical))
    usage = None
    for attempt in range(3):
        try:
            usage = cmd(["du", "-sx", "--block-size=1", "--", *map(str, roots)], 120,
                        label="disk guard")
            break
        except (Blocked, OSError) as e:
            # du exits nonzero when a file vanishes under a concurrent build.
            # The measurement is read-only, so it is retried a bounded number
            # of times; a real problem still fails closed on the last attempt.
            if attempt == 2:
                raise Blocked("disk guard: du could not be read") from e
            time.sleep(2)
    reserve = 70 * GIB
    require(usage is not None
            and sum(int(row.split("\t", 1)[0]) for row in usage.splitlines()) + reserve < 500 * GIB
            and shutil.disk_usage(state).free >= 150 * GIB + reserve, "disk guard: insufficient safe headroom")


def copy_pin(src, dst, digest, size=None):
    with file_open(src) as src_fd, dst.open("xb") as dst_fd:
        shutil.copyfileobj(src_fd, dst_fd)
    pinned(dst, digest, size, True)


def backing_chain(path, backing=None):
    items = json.loads(cmd(["qemu-img", "info", "-f", "qcow2", "--output=json", "--backing-chain",
                            str(path)], 20, label="backing chain readback"))
    wanted = [path] if backing is None else [path, backing]
    require(len(items) == len(wanted), "backing chain length")
    for item, expected in zip(items, wanted):
        require(item.get("filename") == str(expected) and item.get("format") == "qcow2"
                and item.get("virtual-size") == 64 * GIB and item.get("dirty-flag") is False
                and item.get("format-specific", {}).get("data", {}).get("corrupt") is False
                and "data-file" not in item.get("format-specific", {}).get("data", {}),
                "unexpected or corrupt backing file")
    if backing is not None:
        require(items[0].get("backing-filename-format") == "qcow2"
                and items[0].get("full-backing-filename") == str(backing), "overlay backing mismatch")


def virsh(*args, seconds=15):
    return cmd(["virsh", "-c", "qemu:///session", *args], seconds, label=f"libvirt {args[0]}")


def listeners(ssh, vnc, seconds=5):
    return cmd(["ss", "-H", "-lntp", f"( sport = :{ssh} or sport = :{vnc} )"],
               seconds, label="owned listener readback")


def qemu_argv(pid):
    p = Path("/proc") / str(pid)
    require(p.stat().st_uid == os.getuid(), "listener process is not owned")
    require(re.fullmatch(r"qemu-system-x86_64(?:-wrapped)?", (p / "exe").resolve().name.lstrip(".")),
            "listener does not belong to QEMU")
    with (p / "cmdline").open("rb") as f:
        data = f.read(131073)
    require(data and len(data) <= 131072 and data.endswith(b"\0"), "QEMU command line unavailable")
    return [os.fsdecode(a) for a in data[:-1].split(b"\0")]


def verify_listeners(ssh, vnc, ident, deadline):
    rows = listeners(ssh, vnc, left(deadline, 5)).splitlines()
    require(len(rows) == 2, "expected only owned SSH and VNC listeners")
    pids = set()
    bindings = set()
    for row in rows:
        cols = row.split(None, 5)
        require(len(cols) == 6 and cols[0] == "LISTEN", "malformed loopback listener")
        bindings.add(cols[3])
        owners = re.findall(r"\bpid=([1-9][0-9]*),fd=", cols[5])
        require(len(owners) == 1, "listener owner is ambiguous")
        pids.add(int(owners[0]))
    require(bindings == {f"127.0.0.1:{p}" for p in (ssh, vnc)} and len(pids) == 1,
            "loopback listener bind or owner mismatch")
    args = qemu_argv(pids.pop())
    require(args.count("-uuid") == 1 and args[args.index("-uuid")+1:][:1] == [ident]
            and args.count("-netdev") == 1
            and args[args.index("-netdev") : args.index("-netdev")+4] == netargs(ssh)
            and not {"-net", "-nic", "-readconfig", "-set", "-add-fd"}.intersection(args),
            "live QEMU isolation or UUID mismatch")
    # The rest of the QEMU command line is produced by libvirt from the
    # validated devices. Do not retain or display it.


class Instance:
    def __init__(self, name, ident, disk, golden, port):
        self.name, self.ident, self.disk, self.golden, self.port = name, ident, disk, golden, port

    def readback(self, state="running", deadline=None):
        if deadline is None:
            deadline = time.monotonic() + 15
        def read_virsh(*args):
            return virsh(*args, seconds=left(deadline, 5))
        require(read_virsh("domuuid", self.name).strip() == self.ident
                and read_virsh("domname", self.ident).strip() == self.name
                and read_virsh("domstate", self.ident).strip() == state, "domain ownership or state changed")
        summary = verify_xml(read_virsh("dumpxml", self.ident), self.name, self.ident, str(self.disk),
                             str(self.golden), self.port, backing_required=True, live=True)
        # Exact raw backend was the only backend in the XML that started this
        # transient domain. Confirm QEMU's own forwarding table has the
        # expected single bound TCP rule before allowing transport.
        def monitor(data):
            return json.loads(read_virsh("qemu-monitor-command", self.ident,
                                        json.dumps(data, separators=(",", ":")))).get("return")
        table = monitor({"execute": "human-monitor-command", "arguments": {"command-line": "info usernet"}})
        require(isinstance(table, str), "missing QEMU forwarding readback")
        rules = re.findall(r"(?mi)^\s*(TCP|UDP)\[HOST_FORWARD\]\s+\S+\s+(\S+)\s+(\d+)\s+\S+\s+(\d+)\b", table)
        require(table.count("HOST_FORWARD") == 1 and rules == [("TCP", "127.0.0.1", str(self.port), "22")],
                "unexpected QEMU host forwarding")
        vnc = monitor({"execute": "query-vnc"})
        require(isinstance(vnc, dict) and vnc.get("enabled") is True and vnc.get("auth") == "vnc"
                and vnc.get("host") == "127.0.0.1" and vnc.get("service") == str(summary)
                and vnc.get("clients") == [], "VNC bind, authentication, or usage mismatch")
        verify_listeners(self.port, summary, self.ident, deadline)
        return summary


def owned_identity(path, folder=False):
    if folder:
        st = directory(path, True).stat()
    else:
        with file_open(path, True) as f:
            st = os.fstat(f.fileno())
    return st.st_dev, st.st_ino


def reclaim(vm, vm_dir, lease, run_dir, record, directories, files):
    def attest():
        require(tuple(owned_identity(p, True) for p in (vm_dir, lease, run_dir)) == directories,
                "replay resource directory ownership changed")
        require(json.loads(read_small(run_dir / "identity.json")) == record
                and read_small(lease / "port") == f"{vm.port}\n".encode(),
                "replay metadata or port ownership changed")
        require(set(lease.iterdir()) == {lease / "port"}
                and {p for p in vm_dir.iterdir() if p != vm_dir / "known_hosts"} == files,
                "unexpected files in replay resource directory")
        known_hosts = vm_dir / "known_hosts"
        owned = files | {known_hosts} if os.path.lexists(known_hosts) else files
        return {p: owned_identity(p) for p in owned}

    owned = attest()
    # Do not use the isolation validator to authorize teardown. A failed
    # device/network check prohibits resume/transport, not stopping an owned
    # transient instance whose lifecycle still permits reclamation.
    require(vm.ident in virsh("list", "--all", "--transient", "--uuid").splitlines()
            and virsh("domuuid", vm.name).strip() == vm.ident
            and virsh("domname", vm.ident).strip() == vm.name
            and virsh("domstate", vm.ident).strip() in {"running", "paused"},
            "cannot confirm owned transient domain state")
    virsh("destroy", vm.ident)
    # Destroy removes a transient domain; never undefine a persistent one.
    require(vm.ident not in virsh("list", "--all", "--uuid").splitlines()
            and vm.name not in virsh("list", "--all", "--name").splitlines(),
            "owned domain still present")
    require(attest() == owned, "owned replay files changed during teardown")
    for p in owned:
        p.unlink()
    vm_dir.rmdir()
    (lease / "port").unlink()
    lease.rmdir()


def lease_port(parent, lease):
    used = set()
    for entry in parent.iterdir():
        candidate = directory(entry) / "port"
        with file_open(candidate) as f:
            value = f.read(24)
        require(re.fullmatch(rb"[0-9]{1,5}\n", value), "malformed prior port lease")
        used.add(int(value))
    require(not os.path.lexists(lease), "port lease collision")
    first = int.from_bytes(os.urandom(2), "big") % 3000
    for i in range(3000):
        port = 25000 + (first + i) % 3000
        if port in used:
            continue
        with socket.socket() as s:
            try:
                s.bind(("127.0.0.1", port))
            except OSError:
                continue
        safe_dir_child(parent, lease.name)
        (lease / "port").write_text(f"{port}\n", encoding="ascii")
        return port
    raise Blocked("no unused loopback port")


def save_json(path, value):
    with path.open("x", encoding="utf-8") as f:
        json.dump(value, f, sort_keys=True, indent=2)
        f.write("\n")


def seal(run_dir):
    tmp = run_dir / "SHA256SUMS.pending"
    with tmp.open("x", encoding="ascii") as out:
        for p in sorted(run_dir.iterdir()):
            if p.name in {"SHA256SUMS", tmp.name}:
                continue
            with file_open(p, True) as f:
                out.write(f"{hashlib.file_digest(f, 'sha256').hexdigest()}  {p.name}\n")
        out.flush()
        os.fsync(out.fileno())
    tmp.replace(run_dir / "SHA256SUMS")


def guest_bootstrap(mode, ident, path, size, digest):
    # The bootstrap carries no guest script text and no caller data: only the
    # fixed mode from GUEST_BOUNDS, the driver-generated UUID, the pinned
    # helper path/size/digest and fixed fail-closed categories.  It opens the
    # uploaded file once, checks its length and SHA-256 against the pin, and
    # only then executes those exact verified bytes.  Execution is in-memory:
    # the bytes are decoded and compiled into a scriptblock which is
    # dot-sourced, so the path is never handed to the engine as a script file
    # (an execution policy that refuses .ps1 files, e.g. the Undefined/Restricted
    # inbox Windows PowerShell 5.1 default, cannot refuse this), and the text
    # that runs is the text that was hashed.  Every failure prints one fixed
    # marker line and exits 145 before Invoke-Replay can touch the guest.
    require(mode in GUEST_BOUNDS, "invalid guest command")
    require(re.fullmatch(r"[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}",
                         ident, re.ASCII), "guest identity")
    require(type(size) is int and 0 < size <= (1 << 20), "guest helper size")
    require(re.fullmatch(r"[0-9a-f]{64}", digest, re.ASCII), "guest helper digest")
    escaped = str(path).replace("'", "''")
    require(not any(ord(ch) < 32 for ch in escaped), "unsafe guest helper path")
    return (
        "$ErrorActionPreference='Stop';"
        "$reason='unexpected guest error';"
        f"$p='{escaped}';$n={size};$h='{digest}';"
        "try {"
        "if (-not (Test-Path -LiteralPath $p -PathType Leaf)) "
        "{ $reason='guest helper missing'; throw 'blocked' };"
        "$reason='guest helper unavailable';"
        "$fs=[IO.File]::Open($p,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read);"
        "try {"
        "if ($fs.Length -ne $n) { $reason='guest helper wrong size'; throw 'blocked' };"
        "$bytes=New-Object byte[] $n;"
        "$read=0;"
        "while ($read -lt $n) { $got=$fs.Read($bytes,$read,$n-$read);"
        "if ($got -le 0) { break }; $read+=$got };"
        "if ($read -ne $n) { $reason='guest helper wrong size'; throw 'blocked' };"
        "} finally { $fs.Dispose() };"
        "$sha=[Security.Cryptography.SHA256]::Create();"
        "try { $hex=([BitConverter]::ToString($sha.ComputeHash($bytes))).Replace('-','').ToLowerInvariant() } "
        "finally { $sha.Dispose() };"
        "if ($hex -cne $h) { $reason='guest helper hash mismatch'; throw 'blocked' };"
        "$reason='helper load';"
        # The exact bytes that were hashed are decoded once and compiled in
        # memory.  UTF-8 is strict; one leading BOM is dropped (it is an
        # encoding marker, not script text); CRLF/CR/LF are left untouched and
        # the parser treats all three as line terminators, so the executed text
        # stays identical to the verified bytes.
        "$text=[Text.UTF8Encoding]::new($False,$True).GetString($bytes);"
        "if ($text.Length -gt 0 -and [int]$text[0] -eq 0xFEFF) { $text=$text.Substring(1) };"
        "$sb=[ScriptBlock]::Create($text);"
        # New-ReplayAction and Get-ReplayProbeCommand embed the completed
        # source by this name, so publish the same verified text here.
        "$script:ReplaySource=$text;"
        ". $sb;"
        "$reason='helper dispatch';"
        f"Invoke-Replay '{mode}' '{ident}'"
        "} catch {"
        "[Console]::Error.WriteLine('Guest replay validation failed closed.');"
        "[Console]::Error.WriteLine('replay check: ' + $reason);"
        "exit 145"
        "}"
    )


class Guest:
    def __init__(self, vm, vm_dir, key, evidence=None):
        self.vm = vm
        self.path = f"C:/ProgramData/IntcadResize-{vm.ident}"
        known = vm_dir / "known_hosts"
        self.evidence = Path(evidence) if evidence is not None else None
        self.calls = []
        self.options = ["-F", "/dev/null", "-i", str(key), "-o", "IdentitiesOnly=yes", "-o", "IdentityAgent=none",
                        "-o", "BatchMode=yes", "-o", "ConnectTimeout=30", "-o", "GlobalKnownHostsFile=/dev/null",
                        "-o", f"UserKnownHostsFile={known}", "-o", "LogLevel=ERROR"]
        self.host = "intcad@127.0.0.1"
        script = (HERE / HELPER_FILE).read_bytes()
        require(len(script) == GUEST_SCRIPT_SIZE and
                hashlib.sha256(script).hexdigest() == GUEST_SCRIPT_SHA, "guest helper changed")
        self.helper = f"C:/ProgramData/IntcadReplay-{vm.ident}-guest.ps1"
        self.helper_size = GUEST_SCRIPT_SIZE
        self.helper_sha = GUEST_SCRIPT_SHA

    def record(self, mode, bound, started, outcome, exit_code=None, stdout=None, stderr=None):
        elapsed_ms = max(0, int(round((time.monotonic() - started) * 1000)))
        entry = {"mode": mode, "bound_ms": int(round(bound * 1000)),
                 "elapsed_ms": elapsed_ms, "outcome": outcome}
        self.calls = (self.calls + [entry])[-GUEST_CALL_LOG_LIMIT:]
        if self.evidence is None:
            return
        try:
            update_json(self.evidence / "guest-calls.json", {"calls": self.calls})
            if outcome != "ok":
                update_json(self.evidence / "guest-diagnostic.json", {
                    "mode": mode, "bound_ms": entry["bound_ms"],
                    "elapsed_ms": elapsed_ms, "outcome": outcome,
                    "exit_code": exit_code,
                    "stdout": diagnostic_excerpt(stdout),
                    "stderr": diagnostic_excerpt(stderr),
                    "reason": guest_reason(stdout, stderr),
                })
        except OSError:
            # Diagnosis must never replace the original bounded failure.
            pass

    def wait_for_banner(self, seconds):
        # Read-only, host-side transport readiness.  A guest cold boot can
        # still be starting sshd when the fixed boot grace expires, and a
        # single upload attempted into that window spends the one authorized
        # attempt on a transport race.  This opens the TCP connection, reads
        # the SSH identification line, and mutates nothing in the guest.
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            try:
                with socket.create_connection(("127.0.0.1", self.vm.port), timeout=5) as probe:
                    probe.settimeout(5)
                    data = b""
                    while b"\n" not in data and len(data) < 255:
                        chunk = probe.recv(255 - len(data))
                        if not chunk:
                            break
                        data += chunk
                    if data.startswith(b"SSH-"):
                        return True
            except OSError:
                pass
            time.sleep(2)
        return False

    def upload(self):
        # One bounded, single-attempt upload over the same owned loopback
        # transport.  It writes only an ident-namespaced file in the guest's
        # ProgramData area: not the staging root, not its ACLs, not the app.
        bound = UPLOAD_SECONDS
        started = time.monotonic()
        deadline = started + bound
        noted = False

        def notice(outcome, call_started, exit_code, stdout, stderr):
            nonlocal noted
            noted = True
            self.record("Upload", bound, call_started, outcome, exit_code, stdout, stderr)

        try:
            self.vm.readback(deadline=deadline)
            cmd(["scp", "-B", "-P", str(self.vm.port), *self.options,
                 "-o", "ClearAllForwardings=yes", "-o", "StrictHostKeyChecking=accept-new",
                 str(HERE / HELPER_FILE), self.host + ":" + self.helper],
                left(deadline, bound), label="owned helper upload", notice=notice,
                stdin=subprocess.DEVNULL)
        except (Blocked, ValueError, OSError) as e:
            if not noted:
                self.record("Upload", bound, started, "blocked", None, "", str(e))
            raise
        self.record("Upload", bound, started, "ok", None, "", "")

    def call(self, mode, seconds=None):
        import base64
        require(mode in GUEST_BOUNDS, "invalid guest command")
        bound = GUEST_BOUNDS[mode] if seconds is None else seconds
        require(type(bound) in (int, float) and 0 < bound <= STAGE_SECONDS,
                "guest call bound is invalid or unbounded")
        bootstrap = guest_bootstrap(mode, self.vm.ident, self.helper,
                                    self.helper_size, self.helper_sha)
        remote = ("powershell.exe -NoLogo -NoProfile -NonInteractive -EncodedCommand " +
                  base64.b64encode(bootstrap.encode("utf-16-le")).decode("ascii"))
        started = time.monotonic()
        deadline = started + bound
        text = ""
        noted = False

        def notice(outcome, call_started, exit_code, stdout, stderr):
            nonlocal noted
            noted = True
            self.record(mode, bound, call_started, outcome, exit_code, stdout, stderr)

        try:
            self.vm.readback(deadline=deadline)
            text = cmd(["ssh", "-T", "-p", str(self.vm.port), *self.options,
                              "-o", "ClearAllForwardings=yes", "-o", "StrictHostKeyChecking=" +
                              ("accept-new" if mode == "Stage" else "yes"), self.host, remote],
                              left(deadline, bound), stdin=subprocess.DEVNULL,
                              label=f"guest {mode}", notice=notice)
            require(len(text) <= 12000, "unexpected guest response length")
            value = json.loads(text)
            require(isinstance(value, dict) and value.get("id") == self.vm.ident,
                    "guest reply identity mismatch")
        except (Blocked, ValueError, OSError) as e:
            if not noted:
                self.record(mode, bound, started, "blocked", None, text, str(e))
            raise
        self.record(mode, bound, started, "ok", None, text, "")
        return value

    def ready(self):
        # One bounded, read-only readiness probe before the single mutating
        # Stage call.  Only this fixed mode is repeated, and only inside its
        # own cap and attempt count; any other guest call is never retried.
        # Each attempt is recorded as its own "Ready" guest-call entry.
        deadline = time.monotonic() + READY_SECONDS
        for attempt in range(READY_ATTEMPTS):
            if deadline - time.monotonic() < READY_ATTEMPT_SECONDS:
                return False
            try:
                reply = self.call("Ready", READY_ATTEMPT_SECONDS)
            except (Blocked, ValueError, OSError):
                reply = None
            if isinstance(reply, dict) and reply.get("stage") == "ready":
                return True
            if attempt + 1 < READY_ATTEMPTS and deadline - time.monotonic() > READY_BACKOFF_SECONDS:
                time.sleep(READY_BACKOFF_SECONDS)
        return False

    def transfer(self, files):
        owned_call(self.vm, cmd, ["scp", "-B", "-P", str(self.vm.port), *self.options,
                   "-o", "StrictHostKeyChecking=yes", *map(str, files), self.host + ":" + self.path + "/"],
                   110, label="owned loopback upload")


NATIVE_WITNESS = "native: probe observed its owned window"
NATIVE_PASS = {"PASS: resize border", "PASS: resize border (real-input drag skipped)"}
NATIVE_FAILURE = re.compile(
    r"native: probe reported resize failure"
    r"|WM_NCHITTEST failed \(Win32 error [0-9]+\) at \(-?[0-9]+, -?[0-9]+\) within the 2 s limit"
    r"|no control channel \(exited: (?:True|False)\)"
    r"|could not place the window \(SetWindowPos failed\)"
    r"|first sight : window placement did not settle within 5 s"
    r"|window placement did not reach -?[0-9]+,-?[0-9]+ with at least [0-9]+x[0-9]+ within 5 s"
    r" \(last bounds -?[0-9]+,-?[0-9]+ - -?[0-9]+,-?[0-9]+\)"
)
_PHASE = r"(?:first sight|restored|restored again)"
_BOUNDS = r"-?[0-9]+,-?[0-9]+ - -?[0-9]+,-?[0-9]+"
NATIVE_DETAIL = re.compile(
    rf"ok: (?:placed window at {_BOUNDS}|window became (?:restored|maximized)|WM_CLOSE exited with code 0)"
    rf"|{_PHASE} : window {_BOUNDS} at [0-9]+ DPI, border [0-9]+ px"
    rf"|FAIL: {_PHASE} hit test at \(-?[0-9]+, -?[0-9]+\): [a-z-]* \(-?[0-9]+\), want [a-z-]+"
    rf"|FAIL: {_PHASE} : (?:a resize border of [0-9]+ px|window rect changed during all 3 hit-test passes)"
    rf"|FAIL: maximized \({_BOUNDS}\), the screen's left edge is client area \([a-z-]*\)"
    r"|(?:(?:ok|FAIL): (?:Notepad control: )?|observed: Intcad: )dragging the bottom edge down [0-9]+ px"
    r" resizes the window \(height change -?[0-9]+;"
    r" fixed edges -?[0-9]+,-?[0-9]+,-?[0-9]+ -> -?[0-9]+,-?[0-9]+,-?[0-9]+\)"
    r"|FAIL: Notepad control: unavailable \((?:launch|owned window|placement|bottom hit test|input|cleanup)\); height change unknown"
    r"|skipped: the drag \(the control window (?:could not be dragged|was not requested)\); Intcad height change -?[0-9]+ px"
    r"|drag trace: (?:Intcad|Notepad) sample=[0-9] rect=-?[0-9]+,-?[0-9]+,-?[0-9]+,-?[0-9]+ zoomed=[01] iconic=[01]"
    r"|drag gui: (?:Intcad|Notepad) sample=[0-9] tid=[0-9]+ gui=[01] windows=(?:-1|[0-9]+)"
    r" movesize=(?:-1|[01]) menu=(?:-1|[01]) systemmenu=(?:-1|[01]) popupmenu=(?:-1|[01]) task16=(?:-1|[01])"
    r" capture=(?:-1|[012]) active=(?:-1|[012]) focus=(?:-1|[012]) menuowner=(?:-1|[012]) movesizehwnd=(?:-1|[012])"
    rf"|{_PHASE} : window rect changed during hit tests; retry [12] of 2"
    r"|screen: [0-9]+ x [0-9]+|skipped: the drag \(SetCursorPos denied access before mouse input\)"
)


def result(value, ident):
    require(value.get("id") == ident, "result identity mismatch")
    if value.get("stage") in {"pending", "running"}:
        return None
    if value.get("stage") == "blocked":
        raise Blocked("guest validation failed or native execution was not witnessed")
    log = value.get("log")
    require(value.get("stage") == "native" and type(value.get("exit")) is int and value["exit"] in (0, 1)
            and type(value.get("session")) is int and value["session"] > 0
            and value.get("pe") == PE_SHA and value.get("probe") == HELPER_SHA
            and value.get("runtime") == RUNTIME_SHA and value.get("idle") is True
            and value.get("witness") == "probe-owned-window"
            and isinstance(log, list) and 2 <= len(log) <= 64
            and all(isinstance(line, str) and len(line) <= 256 for line in log)
            and log[0] == NATIVE_WITNESS
            and all(NATIVE_DETAIL.fullmatch(line) for line in log[1:-1])
            and (log[-1] in NATIVE_PASS if value["exit"] == 0 else NATIVE_FAILURE.fullmatch(log[-1])),
            "missing or unowned native result")
    return dict({k: value[k] for k in ("id", "stage", "exit", "session", "pe", "probe", "runtime", "idle", "witness", "log")},
                verdict="PASS" if value["exit"] == 0 else "NATIVE_FAULT",
                handler_entry="UNKNOWN", handler_completion="UNKNOWN")


def replay(source, task, state, receipt):
    require(re.fullmatch(r"[a-z0-9][a-z0-9-]{0,13}", task, re.ASCII), "invalid explicit task ID")
    require(all(str(Path(p)) == p for p in (source, state, receipt)), "noncanonical replay path")
    source, state, receipt = map(Path, (source, state, receipt))
    require(source.is_absolute() and receipt.is_absolute(), "absolute source and allowlisted receipt required")
    probe = source_inputs(source)
    exe, runtime = receipt_inputs(receipt)
    state = directory(state)
    paths = [directory(state / p) for p in ("vms", "ports", "runs", "images")]
    vms, ports, runs, images = paths
    golden = images / GOLDEN_NAME
    with file_open(golden.with_suffix(".qcow2.ready")):
        pass
    pinned(golden, GOLDEN_SHA, 10554048512)
    backing_chain(golden)
    key = Path.home() / ".local/state/intcad-e2e/keys/intcad_e2e_ed25519"
    directory(key.parent, True)
    # Check metadata only. Never read or copy the fixture credential.
    require(clean_path(key).is_file() and key.stat().st_uid == os.getuid()
            and not key.stat().st_mode & 0o077 and key.stat().st_nlink == 1, "fixture key unavailable")
    base = re.sub(r"[^a-z0-9_.-]+", "-", source.name.lower(), flags=re.ASCII).strip("-")[:40]
    require(base, "empty source identity")
    srcid = hashlib.sha256(os.fsencode(source)).hexdigest()[:12]
    canonical = f"intcad-win-{base}-{srcid}-{task}"
    require(len(canonical) <= 60, "canonical task identity would truncate")
    name = f"intcad-win-replay-{srcid}-{task}"
    for candidate in (canonical, name):
        ensure_unused(virsh, candidate, vms / candidate, ports / candidate, runs / candidate)
    disk_guard(source, state)
    ident = str(uuid.uuid4())
    vm_dir = safe_dir_child(vms, name)
    run_dir = safe_dir_child(runs, name)
    vm_owner, run_owner = owned_identity(vm_dir, True), owned_identity(run_dir, True)
    lease = ports / name
    print(f"Replay evidence: {run_dir}", file=sys.stderr, flush=True)
    record = {"id": ident, "domain": name, "source": str(source), "commit": SOURCE_SHA,
              "tree": TREE_SHA, "task": task, "run": RUN, "attempt": 1, "artifact": ARTIFACT,
              "pe": PE_SHA, "probe": HELPER_SHA, "runtime": RUNTIME_SHA,
              "runtime_release": RUNTIME_RELEASE, "golden": GOLDEN_SHA}
    save_json(run_dir / "identity.json", record)
    active = handed = guest_busy = False
    vm = None
    files = []
    verdict = 1
    config = vm_dir / "domain.xml"
    config_owner = None

    def remove_config():
        # Proposed XML contains a per-replay VNC password. Never unlink a
        # replacement or a file in a directory we no longer own.
        require(owned_identity(vm_dir, True) == vm_owner
                and owned_identity(config) == config_owner, "replay XML ownership changed")
        config.unlink()

    try:
        port = lease_port(ports, lease)
        lease_owner = owned_identity(lease, True)
        disk = vm_dir / "disk.qcow2"
        vm = Instance(name, ident, disk, golden, port)
        cmd(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "qcow2", "-b", str(golden), str(disk)],
            label="replay overlay create")
        backing_chain(disk, golden)
        for src, leaf, sha, n in [(exe, "intcad.exe", PE_SHA, PE_SIZE),
                                  (probe, "windows-resize-smoke.ps1", HELPER_SHA, None),
                                  (runtime, RUNTIME_NAME, RUNTIME_SHA, RUNTIME_SIZE)]:
            p = vm_dir / leaf
            copy_pin(src, p, sha, n)
            files.append(p)
        cmd(["bash", "-c", 'win_domain_xml "$1" "$2" "$3" "" "$4" "" 0 replay "$5" "$6"', "replay",
             str(config), name, str(disk), str(port), ident, str(golden)],
            env={k: v for k, v in os.environ.items() if k not in {"BASH_ENV", "ENV", "SHELLOPTS"}},
            label="replay XML renderer")
        config_owner = owned_identity(config)
        verify_xml(config.read_text(), name, ident, str(disk), str(golden), port,
                   backing_required=True, live=False)
        cmd(["virt-xml-validate", str(config), "domain"], label="domain XML schema")
        require(not ({name, canonical} & set(virsh("list", "--all", "--name").splitlines())),
                "domain collision before boot")
        source_inputs(source)
        pinned(golden, GOLDEN_SHA, 10554048512)
        # Transient UUID-bound creation avoids redefining any persistent domain.
        virsh("create", str(config), "--paused", "--validate", seconds=45)
        active = True
        remove_config()
        config_owner = None
        vm.readback("paused")
        save_json(run_dir / "isolation.json", {"uuid": ident, "ssh_port": port,
                  "netdev": netargs(port), "phase": "paused", "vnc_bind": "127.0.0.1"})
        virsh("resume", ident)
        vm.readback()
        guest = Guest(vm, vm_dir, key, run_dir)
        # One bounded boot grace, one helper upload, one bounded read-only
        # readiness loop, then one Stage call.  Never retry a mutating guest
        # call.  The upload and the readiness probe stay outside the staging
        # root, which only Stage creates.
        # A guest cold boot can start sshd after this boot grace; wait for the
        # SSH identification with one bounded, read-only host-side loop before
        # the single upload attempt, then keep a short settle.
        time.sleep(45)
        require(guest.wait_for_banner(BANNER_SECONDS), "guest SSH never became reachable")
        time.sleep(5)
        guest_busy = True
        guest.upload()
        require(guest.ready(), "guest readiness timed out")
        require(guest.call("Stage", STAGE_SECONDS).get("stage") == "staged", "guest staging refused")
        guest.transfer(files)
        require(guest.call("Prepare", PREPARE_SECONDS).get("stage") == "prepared",
                "guest runtime or handoff refused")
        guest_busy = False
        deadline = time.monotonic() + HANDOFF_SECONDS
        handed = True  # transport loss here makes the lifecycle unproven
        try:
            started = guest.call("Start", START_SECONDS)
        except Blocked:
            # The task is registered before the reply travels back, so the
            # handoff may already have occurred and the guest may still finish
            # with a valid result.  Never retry the mutating call; read the
            # outcome under the same handoff deadline and let that deadline be
            # the single bound if nothing appears.
            started = None
        require(started is None or started.get("stage") == "started",
                "interactive handoff refused")
        native = None
        while time.monotonic() < deadline:
            left = deadline - time.monotonic()
            if left <= 3:
                break
            try:
                latest = guest.call("Poll", min(10, left - 1))
            except Blocked:
                # Poll is read-only, so a transport hiccup is retried only
                # while the single handoff deadline still holds; that deadline
                # stays the one bound and names itself when it expires.
                require(time.monotonic() < deadline,
                        f"interactive handoff exceeds {HANDOFF_SECONDS} seconds")
                time.sleep(1)
                continue
            require(time.monotonic() < deadline,
                    f"interactive handoff exceeds {HANDOFF_SECONDS} seconds")
            native = result(latest, ident)
            if native is not None:
                break
            time.sleep(1)
        require(native is not None, f"interactive handoff exceeds {HANDOFF_SECONDS} seconds")
        save_json(run_dir / "result.json", native)
        seal(run_dir)
        verdict = 0 if native["verdict"] == "PASS" else 2
        require(guest.call("Release", RELEASE_SECONDS).get("stage") == "released", "guest idle cleanup not proven")
        handed = False
    except (Blocked, ValueError, OSError, KeyError) as e:
        reason = str(e) if isinstance(e, Blocked) else "validation or I/O error"
        save_json(run_dir / "blocker.json", {"verdict": "BLOCKED", "reason": reason,
                  "probe_execution": "UNKNOWN" if handed else "NOT_RUN",
                  "handoff_may_have_occurred": handed, "handler_entry": "UNKNOWN", "handler_completion": "UNKNOWN"})
        seal(run_dir)
        print(f"BLOCKED: {reason}", file=sys.stderr)
        verdict = 1
    finally:
        if config_owner is not None:
            try:
                remove_config()
            except (Blocked, ValueError, OSError):
                print("BLOCKED: private XML ownership could not be proven; retain residuals", file=sys.stderr)
                verdict = 1
        if active and not (handed or guest_busy):
            try:
                reclaim(vm, vm_dir, lease, run_dir, record,
                        (vm_owner, lease_owner, run_owner), {*files, disk})
                save_json(run_dir / "resources.json", {"state": "reclaimed", "uuid": ident})
                seal(run_dir)
            except (Blocked, ValueError, OSError):
                print("BLOCKED: scoped reclamation could not be proven; retain residuals", file=sys.stderr)
                save_json(run_dir / "resources.json", {"state": "retained", "uuid": ident})
                seal(run_dir)
                verdict = 1
        else:
            save_json(run_dir / "resources.json", {"state": "retained", "uuid": ident})
            seal(run_dir)
    return verdict


def main():
    os.umask(0o077)
    os.environ["LC_ALL"] = "C"
    args = sys.argv[1:]
    try:
        if len(args) == 7 and args[0] == "xml":
            _, out, name, disk, port, ident, backing = args
            with Path(out).open("x", encoding="utf-8") as f:
                f.write(xml_build(name, disk, backing, int(port), ident, os.urandom(4).hex()) + "\n")
            return 0
        if len(args) == 5 and args[0] == "replay":
            return replay(*args[1:])
        raise Blocked("invalid replay helper invocation")
    except (Blocked, OSError, ValueError, KeyError, RuntimeError) as e:
        print(f"BLOCKED: {e if isinstance(e, Blocked) else 'validation or I/O error'}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
