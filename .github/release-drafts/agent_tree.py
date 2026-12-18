"""The built-in agent tree handoff of a release run: pack, verify, smoke.

The agent jobs run candidate code (``agent-package.mjs``, npm packages, the
smoke), so they hold no secret and nothing they report is trusted (design W,
rule R). A build job hands its tree over as one artifact with two files:

* ``agent-tree.zip``: every file of the ``mastra-agent`` folder, by its path
  in that folder. Members are sorted, deflated, dated 1980-01-01 and carry
  ``S_IFREG`` and the file's mode in the Unix attributes, so the bytes depend
  only on the tree (``package_assemble._zip`` writes it).
* ``agent-record.json``: the target, the ZIP's length and SHA-256, and for
  every file its SHA-256, size and mode, in the shape of a native approval's
  ``files`` inventory; then what the builder says about itself: the check
  report, the smoke outcome, its runner image, the tool lock and the run. It
  says ``"selfAttested": true``.

``load_tree`` is the verifier, for the smoke jobs now and for the trusted
input jobs later. Given the two files and the two digests it was told (job
outputs locate bytes; they prove nothing), it accepts a tree only if:

* the record and the ZIP have those digests, and the record names that ZIP;
* the record is exactly its schema, for the expected target and this tool
  lock, with a passed check and a smoke that passed or says why it did not
  run;
* the inventory passes the rules the native package lanes apply to the agent
  folder, through the lanes' own code (``package_tools._preflight``, which
  uses ``native_package_workflow.AGENT_NAME`` and ``_agent_empty``): safe,
  case-fold-unique relative paths, no reserved Windows name, mode 0644 or
  0755, an empty file only at mode 0644 with the empty digest, the file
  count and the per-file and total size limits, the required files, and the
  Node program at the lock's digest for the target;
* the ZIP holds exactly the listed members, each a plain stored or deflated
  regular file made on Unix with the listed size and mode. A link, directory,
  device, encrypted or otherwise compressed member, a repeated name or a name
  the record does not list is refused before one byte is unpacked, so no
  member can be written outside the new folder or through a link;
* every member unpacks to exactly its listed size and digest. A member is
  read up to its listed size and no further, so a ZIP cannot expand beyond
  the record's total, which the rules above bound;
* the unpacked folder then passes ``native_package_readback
  .verify_installer_tree`` against the inventory: the check the MSI and DMG
  lanes run on their own read-back trees.

Modes and links. The built tree holds no link: ``package_tools._inventory``
refuses one when the tree is built, when it is packed and when it is used.
So nothing has to be carried or rebuilt for links, and a link member is
always hostile. A file's mode is carried twice, in the record and in the ZIP
member, and both must agree; the verifier sets it from the record, which is
the form every later job uses. On Windows a file has no such mode, so the
record's modes stand and the tree is compared by path, size and digest, as
``package_tools.windows_smoke`` does. Empty directories are not carried, as
everywhere else in the packaging path.

``posix_smoke`` runs the candidate's ``agent-smoke.mjs`` with the verified
tree's own Node on a disposable copy; ``package_tools.windows_smoke`` does
that on Windows and adds the probe that requires every Visual C++ runtime
library to load from the agent folder. A smoke job writes ``agent-smoke.json``
(``smoke_record``), also self-attested: ``accept_smoke`` refuses a record
that did not pass or that names another tree, and proves nothing more.

Nothing here uploads, approves or accepts a package.
"""

import argparse
import contextlib
from dataclasses import dataclass, replace
import hashlib
import io
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import stat
import struct
import sys
import traceback
from zipfile import BadZipFile, ZIP_DEFLATED, ZIP_STORED, ZipFile
import zlib

import linux_tarball_workflow as intake
import make_linux_tarball as producer
import native_package_readback as native
import native_package_workflow as native_workflow
import package_tools


Refused = intake.Refused

ARCHIVE_NAME = "agent-tree.zip"
RECORD_NAME = "agent-record.json"
ARTIFACT_TOKEN_ENV = "INTCAD_AGENT_ARTIFACT_TOKEN"
SMOKE_RECORD_NAME = "agent-smoke.json"
RECORD_KIND = "intcad-client-agent-tree"
SMOKE_KIND = "intcad-client-agent-smoke"
PLATFORMS = {
    "linux-x64": "x86_64-unknown-linux-gnu",
    "windows-x64": package_tools.WINDOWS_TARGET,
    "macos-arm64": "aarch64-apple-darwin",
}
MAX_ARCHIVE_BYTES = native.MAX_NATIVE_ARCHIVE_BYTES
MAX_RECORD_BYTES = 16 * 1024 * 1024
# GitHub's ZIP of the two files, stored: their bytes and a little framing.
MAX_ARTIFACT_BYTES = MAX_ARCHIVE_BYTES + MAX_RECORD_BYTES + 64 * 1024
# 20,000 entries at 46 bytes and a path each stay well below this.
MAX_CENTRAL_BYTES = 8 * 1024 * 1024
ARTIFACT_PREFIX = "intcad-agent-tree-"
BLOCK = 1024 * 1024
# What package_assemble._zip writes for every member, in both headers: made
# on Unix, version 2.0, no flag, deflate, 1980-01-01 00:00:00, no extra field.
ZIP_UNIX, ZIP_VERSION, ZIP_TIME, ZIP_DATE = 3, 20, 0, 33
_END = struct.Struct("<4s4H2LH")
_CENTRAL = struct.Struct("<4s6H3L5H2L")
_LOCAL = struct.Struct("<4s5H3L2H")
MAX_SMOKE_RECORD_BYTES = 1024 * 1024
TOOL_LOCK = Path(__file__).resolve().parent / "package_tools.lock.json"

_RECORD_KEYS = frozenset({
    "schemaVersion", "kind", "selfAttested", "target", "archive", "agentJsonSha256",
    "fileCount", "totalBytes", "files", "check", "smoke", "hostImage",
    "toolLockSha256", "sourceRevision", "run"})
_SMOKE_KEYS = frozenset({
    "schemaVersion", "kind", "selfAttested", "target", "treeSha256", "recordSha256",
    "agentJsonSha256", "fileCount", "smoke", "hostImage", "run"})
_HOST_KEYS = ("runner", "imageOS", "imageVersion", "architecture")
_REPORT_KEYS = ("status", "problemCount", "target", "files")
_SUMMARY_KEYS = ("summary", "cases", "system")
_RUNTIME_KEYS = ("status", "loaded", "sha256", "logSha256")
_TEXT = re.compile(r"[ -~]{1,400}")


@dataclass(frozen=True)
class Handoff:
    """The two files of one packed agent tree and their pins."""

    archive: Path
    record: Path
    tree_sha256: str
    tree_bytes: int
    record_sha256: str
    file_count: int
    total_bytes: int


# ---- The self-attested outcomes ----

def _plain(value, limit=400):
    return value if type(value) is str and len(value) <= limit else None


def _outcome(record, detail, keys):
    """One check or smoke outcome without any local path."""
    record = record if type(record) is dict else {}
    result = {"status": _plain(record.get("status")),
              "logSha256": record.get("logSha256")
              if intake._matches(intake.SHA, record.get("logSha256")) else None}
    if record.get("reason") is not None:
        result["reason"] = _plain(record["reason"], 2000)
    values = record.get(detail)
    if type(values) is dict:
        result[detail] = {key: values[key] for key in keys
                          if type(values.get(key)) in (str, int) and
                          (type(values[key]) is int or len(values[key]) <= 400)}
    runtime = record.get("vcRuntime")
    if type(runtime) is dict:
        loaded = runtime.get("loaded")
        result["vcRuntime"] = {
            "status": _plain(runtime.get("status")),
            "loaded": [item for item in loaded if _plain(item, 1000)]
            if type(loaded) is list else [],
            "sha256": runtime.get("sha256")
            if intake._matches(intake.SHA, runtime.get("sha256")) else None,
            "logSha256": runtime.get("logSha256")
            if intake._matches(intake.SHA, runtime.get("logSha256")) else None}
    return result


def _require_outcome(value, detail, keys, label):
    """Require a recorded outcome to be exactly what ``_outcome`` writes."""
    intake._require(type(value) is dict and value == _outcome(value, detail, keys)
                    and type(value["status"]) is str,
                    f"invalid agent {label} record")


def _require_outcomes(check, smoke):
    intake._require(type(check) is dict and check.get("status") == "PASS",
                    "the agent check did not pass")
    status = smoke.get("status") if type(smoke) is dict else None
    reason = smoke.get("reason") if type(smoke) is dict else None
    intake._require(
        status == "PASS"
        or (status == "NOT_RUN" and type(reason) is str and bool(reason.strip())),
        "the agent smoke neither passed nor says why it did not run")


def _require_runtime(target, smoke):
    """A passed Windows smoke must include the runtime probe's result."""
    runtime = smoke.get("vcRuntime") if type(smoke) is dict else None
    intake._require(
        target != package_tools.WINDOWS_TARGET or smoke.get("status") != "PASS"
        or (type(runtime) is dict and runtime.get("status") == "PASS"
            and type(runtime.get("loaded")) is list and bool(runtime["loaded"])),
        "the Windows smoke did not prove that VCRUNTIME140.dll loads from the agent "
        "folder")


def _host(image):
    return None if image is None else {
        "runner": image.label, "imageOS": image.image_os,
        "imageVersion": image.image_version, "architecture": image.architecture}


def _host_image(value):
    if value is None:
        return None
    intake._require(
        type(value) is dict and tuple(value) != () and set(value) == set(_HOST_KEYS)
        and (value["imageOS"] is None
             or intake._matches(package_tools._IMAGE_OS, value["imageOS"]))
        and all(value[key] is None or intake._matches(_TEXT, value[key])
                for key in _HOST_KEYS if key != "imageOS"),
        "invalid agent tree record host image")
    return package_tools.HostImage(*(value[key] for key in _HOST_KEYS))


def _require_run(run):
    intake._require(
        run is None or (
            type(run) is dict and set(run) == {"runId", "runAttempt", "workflowSha"}
            and intake._positive(run["runId"]) and intake._positive(run["runAttempt"])
            and intake._matches(intake.COMMIT, run["workflowSha"])),
        "invalid agent tree record run")


def _encode(document):
    return (json.dumps(document, sort_keys=True, indent=1, ensure_ascii=True)
            + "\n").encode("ascii")


# ---- The inventory rules ----

def _files(rows):
    return {row["path"]: {"sha256": row["sha256"], "size": row["size"],
                          "mode": row["mode"]} for row in rows}


def _rows(files):
    """Turn a record's ``files`` into inventory rows; refuse any other shape."""
    intake._require(type(files) is dict and bool(files),
                    "invalid agent tree record files")
    rows = []
    for path in sorted(files):
        fact = files[path]
        intake._require(
            type(fact) is dict and set(fact) == {"sha256", "size", "mode"}
            and intake._matches(intake.SHA, fact["sha256"])
            and type(fact["size"]) is int and fact["size"] >= 0
            and type(fact["mode"]) is str,
            f"invalid agent tree record entry: {path!r}")
        rows.append({"path": path, "size": fact["size"], "mode": fact["mode"],
                     "sha256": fact["sha256"]})
    return tuple(rows)


def _require_rules(rows, target, tools, agent_json_sha256):
    """Apply the native lanes' agent-folder rules and the lock's Node pin."""
    name, program = package_tools.TARGETS[target]
    package_tools._preflight(rows, program)
    by_path = {row["path"]: row for row in rows}
    intake._require(by_path[program]["sha256"] == tools.tool(name).executable_sha256,
                    "agent Node program differs from its pin")
    intake._require(by_path["agent.json"]["sha256"] == agent_json_sha256,
                    "agent.json differs from the agent tree record")


def _require_arguments(target, tools):
    intake._require(target in package_tools.TARGETS, f"unknown agent target {target!r}")
    intake._require(type(tools) is package_tools.ToolLock, "invalid tool lock")


# ---- The archive ----
#
# The archive is read here byte by byte, not through ``zipfile``: that module
# is lenient by design. It finds an end record anywhere near the end, adjusts
# for data before the first member, reads sizes and names from the central
# directory alone, follows ZIP64 records and stops inflating at the declared
# size whatever else the stream holds. An unpacker that reads the local
# headers instead (most do) would then see another tree than the one checked.
# So only the one form the packer writes is accepted:
#
# * the file ends with a 22-byte end record: one disk, no comment, no ZIP64
#   marker, a bounded entry count and central directory that ends exactly
#   where the end record starts;
# * every central header is the packer's: made on Unix, version 2.0, no flag
#   (so no encryption, no data descriptor, no UTF-8 name), deflate, the 1980
#   timestamp, no extra field (so no ZIP64 sizes), no comment, a regular file
#   with the listed mode and nothing else in the attributes, in sorted order;
# * the first member starts at byte 0 and each next one where the one before
#   ended, the last ending where the central directory starts, so there is
#   no byte the checks do not cover;
# * every local header repeats its central header field by field;
# * every member is one raw deflate stream that ends exactly at its
#   compressed size, with no input left over, and inflates to exactly its
#   declared size, CRC-32 and the record's SHA-256. Inflation is bounded by
#   the declared size, so nothing beyond it is ever produced or written.
#
# Re-packing the unpacked tree and comparing bytes would be a simpler rule,
# but deflate output is not a format guarantee: it differs between zlib
# versions and implementations (CPython for Windows ships zlib-ng from 3.14),
# and the tree is built on Jammy and verified on Windows and macOS runners.

def _read_exact(stream, offset, size):
    stream.seek(offset)
    raw = stream.read(size)
    intake._require(len(raw) == size, "agent tree archive is truncated")
    return raw


def _central(stream, size, files):
    """Read the end record and the central directory; return the entries."""
    intake._require(size >= _END.size, "agent tree archive has no end record")
    (mark, disk, start_disk, here, total, central_size, central_offset,
     comment) = _END.unpack(_read_exact(stream, size - _END.size, _END.size))
    intake._require(
        mark == b"PK\x05\x06" and disk == 0 and start_disk == 0 and comment == 0
        and here == total and total != 0xFFFF
        and central_size != 0xFFFFFFFF and central_offset != 0xFFFFFFFF,
        "agent tree archive end record is not at the end of the file, or names "
        "a comment, another disk or ZIP64")
    intake._require(
        0 < total <= package_tools.MAX_AGENT_FILES
        and 0 < central_size <= MAX_CENTRAL_BYTES
        and central_offset + central_size + _END.size == size,
        "agent tree archive central directory is out of bounds")
    raw = _read_exact(stream, central_offset, central_size)
    entries, at = [], 0
    while at < len(raw):
        intake._require(len(entries) < total and at + _CENTRAL.size <= len(raw),
                        "agent tree archive central directory is out of bounds")
        (mark, made, version, flags, method, time, date, crc, csize, usize, name_size,
         extra_size, comment_size, disk, internal, external, offset) = _CENTRAL.unpack_from(
             raw, at)
        end = at + _CENTRAL.size + name_size + extra_size + comment_size
        intake._require(mark == b"PK\x01\x02" and end <= len(raw),
                        "agent tree archive central directory is out of bounds")
        try:
            name = raw[at + _CENTRAL.size:at + _CENTRAL.size + name_size].decode("ascii")
        except UnicodeDecodeError:
            name = None
        entries.append({
            "name": name, "made": made, "version": version, "flags": flags,
            "method": method, "time": time, "date": date, "crc": crc, "csize": csize,
            "usize": usize, "extra": extra_size, "comment": comment_size, "disk": disk,
            "internal": internal, "external": external, "offset": offset})
        at = end
    names = [entry["name"] for entry in entries]
    intake._require(len(entries) == total,
                    "agent tree archive central directory is out of bounds")
    intake._require(len(names) == len(files) and set(names) == set(files),
                    "agent tree archive member set mismatch")
    expected = 0
    for entry, wanted in zip(entries, sorted(files)):
        name, fact = entry["name"], files[entry["name"]]
        attributes = entry["external"] >> 16
        intake._require(
            stat.S_IFMT(attributes) == stat.S_IFREG and entry["made"] >> 8 == ZIP_UNIX
            and not (entry["flags"] & 0x2041) and entry["method"] in (ZIP_STORED, ZIP_DEFLATED)
            and not (entry["external"] & 0x18),
            f"agent tree archive member is not a regular file: {name!r}")
        intake._require(attributes & 0o7777 == int(fact["mode"], 8),
                        f"agent tree archive member mode mismatch: {name!r}")
        intake._require(entry["usize"] == fact["size"],
                        f"agent tree archive member size mismatch: {name!r}")
        intake._require(
            entry["version"] == ZIP_VERSION and entry["made"] & 0xFF == ZIP_VERSION
            and entry["flags"] == 0 and entry["method"] == ZIP_DEFLATED
            and (entry["time"], entry["date"]) == (ZIP_TIME, ZIP_DATE)
            and entry["extra"] == 0 and entry["comment"] == 0 and entry["disk"] == 0
            and entry["internal"] == 0
            and entry["external"] == (stat.S_IFREG | int(fact["mode"], 8)) << 16
            and entry["csize"] != 0xFFFFFFFF and entry["usize"] != 0xFFFFFFFF,
            f"agent tree archive central header is not the packer's: {name!r}")
        intake._require(name == wanted,
                        f"agent tree archive members are not in order: {name!r}")
        intake._require(entry["offset"] == expected,
                        f"agent tree archive members are not contiguous: {name!r}")
        entry["data"] = expected + _LOCAL.size + len(name)
        expected = entry["data"] + entry["csize"]
    intake._require(expected == central_offset,
                    "agent tree archive members are not contiguous with the "
                    "central directory")
    return entries


def _local(stream, entry):
    """Require a member's local header to repeat its central header exactly."""
    name = entry["name"].encode("ascii")
    raw = _read_exact(stream, entry["offset"], _LOCAL.size + len(name))
    fields = _LOCAL.unpack_from(raw)
    intake._require(
        fields == (b"PK\x03\x04", entry["version"], entry["flags"], entry["method"],
                   entry["time"], entry["date"], entry["crc"], entry["csize"],
                   entry["usize"], len(name), 0)
        and raw[_LOCAL.size:] == name,
        f"agent tree archive local header differs from its central header: "
        f"{entry['name']!r}")


def _inflate(stream, entry, fact, output=None):
    """Inflate one member; require exactly its declared sizes, CRC and digest.

    At most the declared size is ever produced. The stream must end exactly
    at the compressed size: no input left over, none missing.
    """
    name = entry["name"]
    problem = f"agent tree archive member stream does not end at its declared sizes: {name!r}"
    stream.seek(entry["data"])
    inflater = zlib.decompressobj(-15)
    digest, crc, total, remaining = hashlib.sha256(), 0, 0, entry["csize"]
    while remaining and not inflater.eof:
        chunk = stream.read(min(BLOCK, remaining))
        intake._require(bool(chunk), "agent tree archive is truncated")
        remaining -= len(chunk)
        while chunk and not inflater.eof:
            # One more byte than is still allowed: enough to see an overrun,
            # and never more than a block.
            block = inflater.decompress(chunk, min(BLOCK, fact["size"] - total + 1))
            total += len(block)
            intake._require(total <= fact["size"],
                            f"agent tree archive member size mismatch: {name!r}")
            digest.update(block)
            crc = zlib.crc32(block, crc)
            if output is not None:
                output.write(block)
            chunk = inflater.unconsumed_tail
            intake._require(bool(block) or not chunk or inflater.eof, problem)
    intake._require(inflater.eof and remaining == 0 and not inflater.unused_data
                    and not inflater.unconsumed_tail, problem)
    intake._require(total == fact["size"],
                    f"agent tree archive member size mismatch: {name!r}")
    intake._require(crc == entry["crc"],
                    f"agent tree archive member checksum mismatch: {name!r}")
    intake._require("sha256:" + digest.hexdigest() == fact["sha256"],
                    f"agent tree archive member digest mismatch: {name!r}")


def _apply_mode(path, mode):
    path.chmod(mode)


def _open_archive(path, sha256, size, files, visit=None):
    """Check the archive whose bytes are ``sha256``; inflate every member.

    The digest is measured on the descriptor the members are then read from,
    so the checked bytes are the read bytes. Every header is checked before
    the first member is inflated; ``visit(entry, fact)`` returns where a
    member's bytes go (None: they are only measured).
    """
    try:
        with producer._regular(path) as stream:
            try:
                measured = producer._measure(stream, byte_limit=MAX_ARCHIVE_BYTES)
            except producer.Refused:
                raise Refused("agent tree archive size is out of bounds") from None
            intake._require(measured == (size, sha256),
                            "agent tree archive digest mismatch")
            entries = _central(stream, size, files)
            for entry in entries:
                _local(stream, entry)
            for entry in entries:
                fact = files[entry["name"]]
                if visit is None:
                    _inflate(stream, entry, fact)
                else:
                    visit(stream, entry, fact)
    except Refused:
        raise
    except (OSError, EOFError, ValueError, struct.error, zlib.error, producer.Refused):
        raise Refused("agent tree archive cannot be read") from None


# ---- The Visual C++ runtime of a Windows tree ----

def _require_runtime_files(rows, target, tools, source):
    """Require a Windows tree to carry the lock's runtime, exactly where placed.

    The builder is candidate code, and it runs after ``build_agent`` placed
    the runtime. So this decides from the tool lock and the admitted source
    alone (``package_tools._vc_plan``: the receipt's placements, with the
    lock's digest and length, which must be the receipt's): every placement
    must hold those bytes, the tree's receipt must be the source's, and no
    other file named as a runtime file, in any case, may exist in the tree.
    """
    if target != package_tools.WINDOWS_TARGET:
        return
    intake._require(isinstance(source, Path) and source.is_absolute()
                    and source.is_dir() and not source.is_symlink(),
                    "a Windows agent tree needs the admitted source tree for its "
                    "Visual C++ runtime plan")
    plan = package_tools._vc_plan(source, tools)
    by_path = {row["path"]: row for row in rows}
    placed, names = set(), set()
    for file in plan["files"]:
        names.add(file["name"].casefold())
        for within in file["targets"]:
            row = by_path.get(within)
            intake._require(row is not None,
                            f"Visual C++ runtime file is missing at {within!r}")
            intake._require(
                row["sha256"] == file["sha256"]
                and file["bytes"] in (None, row["size"]),
                f"Visual C++ runtime file at {within!r} differs from the tool lock")
            placed.add(within)
    for path in by_path:
        intake._require(
            path in placed or path.rsplit("/", 1)[-1].casefold() not in names,
            f"Visual C++ runtime file outside its placements: {path!r}")
    intake._require(
        by_path.get("vc-runtime-receipt.json", {}).get("sha256")
        == intake._sha(plan["receipt"]),
        "Visual C++ runtime receipt of the tree is not the admitted source's")


def pack_tree(agent, out: Path, *, tools, source=None, source_revision=None,
              run=None) -> Handoff:
    """Write ``agent-tree.zip`` and ``agent-record.json`` into the new ``out``.

    ``agent`` is a ``package_tools.AgentBuild`` whose folder is still exactly
    its inventory. ``source`` is the admitted source tree; a Windows tree
    needs it for the runtime plan. The ZIP is read back against the record,
    under the verifier's own rules, before it is returned.
    """
    intake._require(type(agent) is package_tools.AgentBuild, "invalid agent build")
    _require_arguments(agent.target, tools)
    intake._require(isinstance(out, Path) and out.is_absolute(),
                    "agent handoff directory must be absolute")
    intake._require(source_revision is None
                    or intake._matches(intake.COMMIT, source_revision),
                    "invalid agent source revision")
    _require_run(run)
    _require_outcomes(agent.check, agent.smoke)
    _require_runtime(agent.target, agent.smoke)
    rows = agent.inventory
    intake._require(type(rows) is tuple and len(rows) == agent.file_count,
                    "invalid agent inventory")
    try:
        current = package_tools._inventory(agent.root)
    except Refused as error:
        raise Refused(f"agent tree differs from its build: {error}") from None
    intake._require(current == rows, "agent tree differs from its build")
    _require_rules(rows, agent.target, tools, agent.agent_json_sha256)
    _require_runtime_files(rows, agent.target, tools, source)
    intake._require(type(agent.agent_json) is dict
                    and agent.agent_json.get("target") == agent.target,
                    "agent.json names another target")
    files = _files(rows)
    package_tools._new_directory(out)
    archive, record = out / ARCHIVE_NAME, out / RECORD_NAME
    import package_assemble  # The one deterministic ZIP writer; POSIX only.
    try:
        package_assemble._zip(archive, [
            (row["path"], agent.root.joinpath(*row["path"].split("/")), int(row["mode"], 8))
            for row in rows])
        size, digest = package_tools._file_digest(archive, MAX_ARCHIVE_BYTES)
    except (OSError, ValueError):
        raise Refused("agent tree archive cannot be written") from None
    _open_archive(archive, digest, size, files)
    raw = _encode({
        "schemaVersion": 1, "kind": RECORD_KIND, "selfAttested": True,
        "target": agent.target,
        "archive": {"name": ARCHIVE_NAME, "sha256": digest, "bytes": size},
        "agentJsonSha256": agent.agent_json_sha256, "fileCount": len(rows),
        "totalBytes": sum(row["size"] for row in rows), "files": files,
        "check": _outcome(agent.check, "report", _REPORT_KEYS),
        "smoke": _outcome(agent.smoke, "summary", _SUMMARY_KEYS),
        "hostImage": _host(agent.host_image), "toolLockSha256": tools.sha256,
        "sourceRevision": source_revision, "run": run,
    })
    intake._require(len(raw) <= MAX_RECORD_BYTES, "agent tree record is oversized")
    with record.open("xb") as output:
        output.write(raw)
    record.chmod(0o644)
    return Handoff(archive=archive, record=record, tree_sha256=digest, tree_bytes=size,
                   record_sha256=intake._sha(raw), file_count=len(rows),
                   total_bytes=sum(row["size"] for row in rows))


def _read_record(path, sha256, limit, label):
    try:
        raw = intake._read_regular(path, limit, label)
    except FileNotFoundError:
        raise Refused(f"{label} is missing") from None
    intake._require(intake._sha(raw) == sha256, f"{label} digest mismatch")
    return raw


def _document(raw, target, tools):
    """Validate a tree record; return (document, rows)."""
    try:
        document = intake._json(raw, "agent tree record")
    except Refused:
        raise Refused("agent tree record is not valid JSON") from None
    intake._require(
        type(document) is dict and set(document) == _RECORD_KEYS
        and type(document["schemaVersion"]) is int and document["schemaVersion"] == 1
        and document["kind"] == RECORD_KIND and document["selfAttested"] is True
        and type(document["target"]) is str
        and intake._matches(intake.SHA, document["agentJsonSha256"])
        and intake._matches(intake.SHA, document["toolLockSha256"])
        and (document["sourceRevision"] is None
             or intake._matches(intake.COMMIT, document["sourceRevision"])),
        "invalid agent tree record")
    intake._require(document["target"] == target,
                    "agent tree record is for another target")
    intake._require(document["toolLockSha256"] == tools.sha256,
                    "agent tree record was built with another tool lock")
    _require_run(document["run"])
    archive = document["archive"]
    intake._require(
        type(archive) is dict and set(archive) == {"name", "sha256", "bytes"}
        and archive["name"] == ARCHIVE_NAME
        and intake._matches(intake.SHA, archive["sha256"])
        and intake._positive(archive["bytes"]),
        "invalid agent tree record archive")
    intake._require(archive["bytes"] <= MAX_ARCHIVE_BYTES,
                    "agent tree archive size is out of bounds")
    _require_outcome(document["check"], "report", _REPORT_KEYS, "check")
    _require_outcome(document["smoke"], "summary", _SUMMARY_KEYS, "smoke")
    _require_outcomes(document["check"], document["smoke"])
    _require_runtime(target, document["smoke"])
    rows = _rows(document["files"])
    _require_rules(rows, target, tools, document["agentJsonSha256"])
    intake._require(type(document["fileCount"]) is int
                    and document["fileCount"] == len(rows),
                    "agent tree record file count mismatch")
    intake._require(type(document["totalBytes"]) is int
                    and document["totalBytes"] == sum(row["size"] for row in rows),
                    "agent tree record total size mismatch")
    return document, rows


def load_tree(archive: Path, record: Path, work: Path, *, tree_sha256: str,
              record_sha256: str, target: str, tools,
              source=None) -> package_tools.AgentBuild:
    """Verify a handed-over tree and unpack it to ``work/mastra-agent``.

    ``work`` is new or empty. ``source`` is the admitted source tree; a
    Windows tree needs it for the runtime plan. Nothing is unpacked until the record, the
    archive digest and every member's listing have passed; a tree that is
    refused afterwards is removed. The returned check and smoke outcomes are
    the builder's own statements (``"selfAttested": True``).
    """
    _require_arguments(target, tools)
    intake._require(intake._matches(intake.SHA, tree_sha256)
                    and intake._matches(intake.SHA, record_sha256),
                    "malformed agent tree digest")
    intake._require(all(isinstance(path, Path) and path.is_absolute()
                        for path in (archive, record, work)),
                    "agent tree paths must be absolute")
    raw = _read_record(record, record_sha256, MAX_RECORD_BYTES, "agent tree record")
    document, rows = _document(raw, target, tools)
    _require_runtime_files(rows, target, tools, source)
    intake._require(document["archive"]["sha256"] == tree_sha256,
                    "agent tree archive digest mismatch")
    files = document["files"]
    package_tools._new_directory(work)
    root = work / "mastra-agent"

    def unpack(stream, entry, fact):
        destination = root.joinpath(*entry["name"].split("/"))
        destination.parent.mkdir(parents=True, exist_ok=True)
        with destination.open("xb") as output:
            _inflate(stream, entry, fact, output)
        _apply_mode(destination, int(fact["mode"], 8))

    try:
        root.mkdir()
        _open_archive(archive, tree_sha256, document["archive"]["bytes"], files, unpack)
        try:
            native.verify_installer_tree(root, files)
        except (producer.Refused, OSError) as error:
            raise Refused(f"unpacked agent tree differs from its record: {error}") from None
        manifest_raw = intake._read_regular(root / "agent.json",
                                            package_tools.MAX_SOURCE_FILE_BYTES, "agent.json")
        manifest = intake._json(manifest_raw, "agent.json")
        intake._require(intake._sha(manifest_raw) == document["agentJsonSha256"]
                        and type(manifest) is dict and manifest.get("target") == target,
                        "agent.json names another target")
    except BaseException:
        shutil.rmtree(root, ignore_errors=True)
        raise
    return package_tools.AgentBuild(
        target=target, root=root, agent_json=manifest,
        agent_json_sha256=document["agentJsonSha256"], inventory=rows,
        file_count=len(rows),
        check={**document["check"], "log": None, "selfAttested": True},
        smoke={**document["smoke"], "log": None, "selfAttested": True},
        host_image=_host_image(document["hostImage"]))


def read_handoff(artifact: Path, work: Path):
    """Take the two files out of a downloaded tree artifact; return their paths.

    ``artifact`` is GitHub's ZIP of the artifact, already checked against its
    digest by the caller (``fetch_handoff``). It must hold exactly the archive
    and the record, as regular members within their size limits, and nothing
    else is written. GitHub's upload action writes this ZIP, not the packer,
    so its layout cannot be held to the packer's byte rules; what comes out
    of it is trusted only after ``load_tree`` has checked both files against
    their digests and the archive against those rules.
    """
    limits = {ARCHIVE_NAME: MAX_ARCHIVE_BYTES, RECORD_NAME: MAX_RECORD_BYTES}
    package_tools._new_directory(work)
    try:
        with producer._regular(artifact) as stream, ZipFile(stream) as outer:
            entries = outer.infolist()
            intake._require(len(entries) == len(limits)
                            and {entry.filename for entry in entries} == set(limits),
                            "agent tree artifact member set mismatch")
            for entry in entries:
                name = entry.filename
                intake._require(
                    entry.orig_filename == name and not entry.is_dir()
                    and not (entry.flag_bits & 0x2041)
                    and entry.compress_type in (ZIP_STORED, ZIP_DEFLATED)
                    and not (entry.external_attr & 0x18)
                    and stat.S_IFMT(entry.external_attr >> 16) in (0, stat.S_IFREG)
                    and 0 < entry.file_size <= limits[name],
                    "agent tree artifact member is not a regular file within its limit")
                with outer.open(entry) as incoming, (work / name).open("xb") as output:
                    size, _ = producer._measure(incoming, output, entry.file_size)
                intake._require(size == entry.file_size,
                                "agent tree artifact member size mismatch")
    except Refused:
        shutil.rmtree(work, ignore_errors=True)
        raise
    except (BadZipFile, OSError, EOFError, ValueError, NotImplementedError,
            RuntimeError, producer.Refused):
        shutil.rmtree(work, ignore_errors=True)
        raise Refused("agent tree artifact cannot be read") from None
    return work / ARCHIVE_NAME, work / RECORD_NAME


def fetch_handoff(reader, artifact_id, digest, platform, work: Path, context):
    """Download one tree artifact by ID and digest; return its two files.

    ``reader`` reads this repository's artifact routes
    (``native_package_workflow.Reader``), as the packaging lanes do. The
    artifact must be this run's, unexpired, named for ``platform``, and its
    metadata and its downloaded bytes must both carry ``digest``, the upload
    step's own, before the ZIP is opened. Then it must hold exactly the two
    files (``read_handoff``). The raw ZIP is removed; a refused artifact
    leaves nothing in ``work``.
    """
    intake._require(platform in PLATFORMS, "unknown agent platform")
    intake._require(intake._positive(artifact_id), "invalid agent tree artifact ID")
    intake._require(intake._matches(intake.SHA, digest),
                    "malformed agent tree artifact digest")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "agent handoff directory must be absolute")
    package_tools._new_directory(work)
    raw = work.with_name(work.name + ".download")
    package_tools._new_directory(raw)
    try:
        record = intake._artifact_record(reader, artifact_id, ARTIFACT_PREFIX + platform,
                                         digest, MAX_ARTIFACT_BYTES, same_run=context)
        with (raw / "artifact.zip").open("xb") as sink:
            reader.download(intake.transport._zip_path(artifact_id),
                            record["size_in_bytes"], sink)
        with producer._regular(raw / "artifact.zip") as stream:
            intake._require(
                producer._measure(stream, byte_limit=MAX_ARTIFACT_BYTES)
                == (record["size_in_bytes"], digest),
                "agent tree artifact digest mismatch")
        return read_handoff(raw / "artifact.zip", work)
    except Refused:
        raise
    except producer.Refused as error:
        raise Refused(f"agent tree artifact cannot be read: {error}") from None
    except Exception:
        raise Refused("agent tree artifact is unavailable") from None
    finally:
        shutil.rmtree(raw, ignore_errors=True)


# ---- The smoke of a handed-over tree ----

def posix_smoke(agent, source: Path, work: Path, *,
                runner=package_tools.subprocess_runner, host=None):
    """Smoke a verified tree on its own host with its own Node; return it.

    Runs the candidate's ``agent-smoke.mjs`` on a disposable copy, with a
    private home and temporary folder and nothing inherited from the caller.
    The tree must be its inventory before and after. Everything is written to
    the new directory ``work``, which must be outside the system temporary
    folder: the smoke refuses to run from there.
    """
    host = package_tools.host_target() if host is None else host
    intake._require(type(agent) is package_tools.AgentBuild
                    and host == agent.target and host in package_tools.TARGETS
                    and host != package_tools.WINDOWS_TARGET and os.name == "posix",
                    "the agent smoke runs only on the tree's own POSIX host")
    intake._require(isinstance(source, Path) and source.is_absolute()
                    and source.is_dir() and not source.is_symlink(),
                    "candidate source tree is missing")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "smoke work directory must be absolute")
    script = package_tools._source_file(source, package_tools.SCRIPTS / "agent-smoke.mjs")
    package_tools._same_files(agent.root, agent.inventory)
    package_tools._new_directory(work)
    private = {name: work / name for name in ("home", "tmp", "logs")}
    for path in private.values():
        path.mkdir(mode=0o700)
    environment = {"PATH": package_tools.SYSTEM_PATH, "HOME": str(private["home"]),
                   "TMPDIR": str(private["tmp"]), "LANG": "C.UTF-8"}
    copy = package_tools._disposable(agent.root, work / "smoke")
    log = private["logs"] / "smoke.log"
    code = runner([str(copy / package_tools.TARGETS[host][1]), str(script), str(copy)],
                  env=dict(environment), cwd=work / "smoke", log=log,
                  timeout=package_tools.SMOKE_TIMEOUT)
    summary = package_tools._last_json(log)
    intake._require(code == 0 and summary is not None
                    and summary.get("summary") == "all passed", "agent smoke failed")
    shutil.rmtree(copy, ignore_errors=True)
    package_tools._same_files(agent.root, agent.inventory)
    return replace(agent, smoke={"status": "PASS", "summary": summary,
                                 **package_tools._log_record(log)})


def smoke_record(agent, *, tree_sha256: str, record_sha256: str, run=None,
                 image=None) -> bytes:
    """Return the self-attested record of a smoke that passed on ``agent``."""
    intake._require(type(agent) is package_tools.AgentBuild, "invalid agent build")
    intake._require(intake._matches(intake.SHA, tree_sha256)
                    and intake._matches(intake.SHA, record_sha256),
                    "malformed agent tree digest")
    _require_run(run)
    smoke = agent.smoke
    intake._require(type(smoke) is dict and smoke.get("status") == "PASS",
                    "the agent smoke did not pass")
    _require_runtime(agent.target, smoke)
    return _encode({
        "schemaVersion": 1, "kind": SMOKE_KIND, "selfAttested": True,
        "target": agent.target, "treeSha256": tree_sha256, "recordSha256": record_sha256,
        "agentJsonSha256": agent.agent_json_sha256, "fileCount": agent.file_count,
        "smoke": _outcome(smoke, "summary", _SUMMARY_KEYS), "hostImage": _host(image),
        "run": run,
    })


def accept_smoke(agent, raw: bytes, *, tree_sha256: str, record_sha256: str):
    """Return ``agent`` with a smoke record's outcome, if it is for this tree.

    The record is self-attested: this refuses one that did not pass or that
    names another tree, and proves nothing more.
    """
    intake._require(type(agent) is package_tools.AgentBuild, "invalid agent build")
    intake._require(type(raw) is bytes and 0 < len(raw) <= MAX_SMOKE_RECORD_BYTES,
                    "invalid agent smoke record")
    try:
        document = intake._json(raw, "agent smoke record")
    except Refused:
        raise Refused("agent smoke record is not valid JSON") from None
    intake._require(
        type(document) is dict and set(document) == _SMOKE_KEYS
        and type(document["schemaVersion"]) is int and document["schemaVersion"] == 1
        and document["kind"] == SMOKE_KIND and document["selfAttested"] is True,
        "invalid agent smoke record")
    _require_run(document["run"])
    _host_image(document["hostImage"])
    intake._require(
        (document["target"], document["treeSha256"], document["recordSha256"],
         document["agentJsonSha256"], document["fileCount"])
        == (agent.target, tree_sha256, record_sha256, agent.agent_json_sha256,
            agent.file_count),
        "agent smoke record names another tree")
    smoke = document["smoke"]
    _require_outcome(smoke, "summary", _SUMMARY_KEYS, "smoke")
    intake._require(smoke["status"] == "PASS", "the agent smoke did not pass")
    _require_runtime(agent.target, smoke)
    return replace(agent, smoke={**smoke, "log": None, "selfAttested": True})


# ---- The job entry points ----

def _run_context(environ):
    def number(name):
        value = environ.get(name, "")
        intake._require(intake._matches(intake.POSITIVE, value), f"invalid {name}")
        return int(value)

    run = {"runId": number("GITHUB_RUN_ID"), "runAttempt": number("GITHUB_RUN_ATTEMPT"),
           "workflowSha": environ.get("GITHUB_WORKFLOW_SHA")}
    _require_run(run)
    return run


def _job_paths(environ):
    temp, workspace = environ.get("RUNNER_TEMP"), environ.get("GITHUB_WORKSPACE")
    intake._require(type(temp) is str and os.path.isabs(temp)
                    and type(workspace) is str and os.path.isabs(workspace),
                    "invalid runner directories")
    revision = environ.get("INTCAD_AGENT_SOURCE_COMMIT")
    intake._require(intake._matches(intake.COMMIT, revision),
                    "invalid INTCAD_AGENT_SOURCE_COMMIT")
    lock_path = Path(environ.get("INTCAD_AGENT_TOOL_LOCK") or TOOL_LOCK).resolve()
    relative = ".github/release-drafts/package_tools.lock.json"
    intake._require(
        lock_path.parts[-3:] == (".github", "release-drafts", "package_tools.lock.json"),
        "invalid agent tool lock control path")
    control = lock_path.parents[2]
    lock = package_tools.load_tool_lock(
        lock_path, control=control,
        workflow_sha=environ.get("GITHUB_WORKFLOW_SHA"), relative=relative)
    return Path(temp), Path(workspace) / "candidate", revision, lock


def _take_token(environ):
    """Remove the artifact read token from both environments before any child."""
    token = environ.get(ARTIFACT_TOKEN_ENV)
    if token is None:
        token = os.environ.get(ARTIFACT_TOKEN_ENV)
    if environ is not os.environ:
        environ.pop(ARTIFACT_TOKEN_ENV, None)
    os.environ.pop(ARTIFACT_TOKEN_ENV, None)
    return token


def _write_outputs(environ, values):
    path = environ.get("GITHUB_OUTPUT")
    intake._require(type(path) is str and os.path.isabs(path), "missing step output path")
    intake._write_output({"INTCAD_LINUX_TAR_OUTPUT": path}, values)


def _build(platform, environ):
    target = PLATFORMS[platform]
    temp, source, revision, lock = _job_paths(environ)
    run = _run_context(environ)
    agent = package_tools.build_agent(target, source, lock, temp / "intcad-agent-build")
    intake._require(platform != "linux-x64" or agent.smoke.get("status") == "PASS",
                    "the Linux agent must pass its smoke where it is built")
    handoff = pack_tree(agent, temp / "intcad-agent-tree", tools=lock, source=source,
                        source_revision=revision, run=run)
    _write_outputs(environ, {
        "tree_sha256": handoff.tree_sha256, "record_sha256": handoff.record_sha256,
        "target": target, "file_count": handoff.file_count,
        "total_bytes": handoff.total_bytes, "tree_bytes": handoff.tree_bytes})
    print(json.dumps({"target": target, "files": handoff.file_count,
                      "bytes": handoff.total_bytes, "archiveBytes": handoff.tree_bytes,
                      "treeSha256": handoff.tree_sha256,
                      "smoke": _outcome(agent.smoke, "summary", _SUMMARY_KEYS)},
                     sort_keys=True))


def _fetch(platform, environ):
    """Control code only: no candidate code has run in the job before this."""
    token = _take_token(environ)
    temp, _, _, _ = _job_paths(environ)
    context = intake._current_context(environ)
    identifier = environ.get("INTCAD_AGENT_ARTIFACT_ID", "")
    intake._require(intake._matches(intake.POSITIVE, identifier),
                    "invalid INTCAD_AGENT_ARTIFACT_ID")
    reader = native_workflow.Reader(token)
    archive, record = fetch_handoff(
        reader, int(identifier), environ.get("INTCAD_AGENT_ARTIFACT_SHA256"), platform,
        temp / "intcad-agent-handoff", context)
    print(json.dumps({"artifactId": int(identifier), "files": [archive.name, record.name]}))


def _smoke(platform, environ):
    target = PLATFORMS[platform]
    temp, source, _, lock = _job_paths(environ)
    run = _run_context(environ)
    pins = {name: environ.get(name) for name in ("INTCAD_AGENT_TREE_SHA256",
                                                 "INTCAD_AGENT_RECORD_SHA256")}
    image = package_tools.host_image(lock, environ)
    intake._require(image.label == lock.tool(package_tools.TARGETS[target][0]).runner,
                    "this runner is not the image the agent's Node is pinned for")
    handoff = temp / "intcad-agent-handoff"
    # A short folder: Windows' classic path limit is 260 characters.
    work = temp / "ia"
    package_tools._new_directory(work)
    agent = load_tree(handoff / ARCHIVE_NAME, handoff / RECORD_NAME, work / "t",
                      tree_sha256=pins["INTCAD_AGENT_TREE_SHA256"],
                      record_sha256=pins["INTCAD_AGENT_RECORD_SHA256"],
                      target=target, tools=lock, source=source)
    if target == package_tools.WINDOWS_TARGET:
        smoked = package_tools.windows_smoke(agent, source, work / "s", tools=lock)
    else:
        smoked = posix_smoke(agent, source, work / "s")
    raw = smoke_record(smoked, tree_sha256=pins["INTCAD_AGENT_TREE_SHA256"],
                       record_sha256=pins["INTCAD_AGENT_RECORD_SHA256"], run=run,
                       image=image)
    out = temp / "intcad-agent-smoke"
    package_tools._new_directory(out)
    with (out / SMOKE_RECORD_NAME).open("xb") as output:
        output.write(raw)
    _write_outputs(environ, {"smoke_sha256": intake._sha(raw), "status": "PASS",
                             "tree_sha256": pins["INTCAD_AGENT_TREE_SHA256"]})
    print(raw.decode("ascii"), end="")


def _log_tails(environ, limit=6000):
    """Print the end of every command log of a failed job; nothing is secret here."""
    temp = environ.get("RUNNER_TEMP")
    if type(temp) is not str or not os.path.isabs(temp):
        return
    for folder in ("intcad-agent-build", "ia"):
        for log in sorted(Path(temp, folder).glob("**/logs/*.log")):
            try:
                with log.open("rb") as stream:
                    stream.seek(max(0, log.stat().st_size - limit))
                    tail = stream.read(limit).decode("utf-8", "replace")
            except OSError:
                continue
            print(f"---- end of {log.name} ----\n{tail}")


def _emit(text, stream):
    """Write a job's whole output as text the runner does not interpret.

    A candidate's log, a refusal that quotes a path or an error it wrote, and
    the summaries of its smoke are candidate-controlled text. A line of it
    such as ``::add-mask::``, ``::error::`` or ``##[error]`` would otherwise
    be obeyed as a workflow command. Everything is therefore written inside
    one ``::stop-commands::`` region, on one stream, so no line can reach the
    runner ahead of the marker. The token is made here, after the candidate's
    last command returned, so no candidate output can contain its end marker;
    a line that happens to equal it is altered all the same.
    """
    token = secrets.token_hex(32)
    lines = [line if line.strip() != f"::{token}::" else line + " "
             for line in text.splitlines()]
    stream.write("\n".join([f"::stop-commands::{token}", *lines, f"::{token}::"]) + "\n")
    stream.flush()


def main(argv=None, environ=None):
    parser = argparse.ArgumentParser(description="Build, fetch or smoke one agent tree.")
    parser.add_argument("phase", choices=("build", "fetch", "smoke"))
    parser.add_argument("--platform", choices=sorted(PLATFORMS), required=True)
    args = parser.parse_args(argv)
    environ = os.environ if environ is None else environ
    if args.phase != "fetch":
        _take_token(environ)
    code, text, console = 0, io.StringIO(), sys.stdout
    # Nothing is written to the job log until every command has returned.
    with contextlib.redirect_stdout(text), contextlib.redirect_stderr(text):
        try:
            {"build": _build, "fetch": _fetch, "smoke": _smoke}[args.phase](
                args.platform, environ)
        except (Refused, producer.Refused) as error:
            print(f"Agent {args.phase} refused: {error}")
            _log_tails(environ)
            code = 1
        except Exception:
            print(f"Agent {args.phase} failed unexpectedly:\n{traceback.format_exc()}")
            _log_tails(environ)
            code = 1
    _emit(text.getvalue(), console)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
