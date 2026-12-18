"""Pinned packaging tools and the built-in agent build for the package inputs.

``package_tools.lock.json`` is the reviewed list of every third-party tool the
eight-format producer may use. ``load_tool_lock`` accepts only the exact
schema; ``fetch_tool`` downloads one entry from its pinned HTTPS address,
verifies the byte length and SHA-256 before anything is unpacked, and unpacks
with every member confined to a new directory. A Debian package is never
unpacked whole: only its pinned executable is taken out, because the stock
packages carry absolute links and hard links. The Jammy packages compress
their data with zstd and the release jobs run the runner's own ``python3``
(3.10 on ubuntu-22.04, which cannot read zstd), so that data is decompressed
by the host's ``/usr/bin/zstd``, used only when its bytes equal the lock's
``zstd`` executable pin. Nothing has to be decompressed to trust it, and
unpacking the pinned zstd package with it yields that same digest. An entry marked
``"measured": false`` records a tool whose bytes still have to be measured on
its runner; it loads, and every attempt to use it is refused.

The ``executable`` pin of an archive names the one member that is used, with
its SHA-256 and, where the lock records it, its byte length; ``fetch_tool``
checks both after unpacking.

A program of a runner image itself, such as Apple's ``hdiutil``, has no
download address: its entry names ``"origin": {"kind": "system", "path":
...}`` instead, ``fetch_tool`` refuses it, and ``take_system_tool`` copies it
from that path on its own runner image and accepts the copy at the pinned size
and digest.

``minisign`` is upstream's static Linux build of 0.12 from its GitHub
release: the pinned Ubuntu snapshot lists no ``minisign`` package for Jammy,
and a static program needs no library from the runner. The archive's
``.minisig`` was verified under the key in upstream's README when the entry
was measured, and 0.12 signs in the prehashed ``ED`` form by default. The 2.0
line appeared in December 2026 and was not evaluated.

Apple's own programs of the macOS image (``hdiutil``, ``codesign``) cannot be
pinned by bytes: GitHub replaces the hosted image about weekly, and a byte pin
would refuse every release after the next image. Their entries name
``"origin": {"kind": "apple-platform", "path": ..., "identifier": ...}`` and
state no version, length or digest. ``take_apple_tool`` trusts such a program
by rule, on its own runner image only. The lock accepts the kind for exactly
those two names, each at ``/usr/bin/<name>``, and only as ``"measured":
true``: nothing about such an entry is left to measure, so an unmeasured one
would only be an unusable entry.

* it is a regular file at its fixed path, opened without following a link;
* ``codesign --display --verbose=4`` reports the entry's identifier, checked
  first so that another identifier is named in the refusal, and a
  ``Platform identifier``, which Apple sets only in the operating system's
  own binaries;
* ``/usr/bin/codesign --verify --strict -R '=anchor apple and identifier
  "<identifier>"'`` passes for the program and for the private copy that will
  be run. ``anchor apple`` is satisfied only by Apple's own software-signing
  chain; ``anchor apple generic`` would also accept any Developer ID or App
  Store signer, so it is not used. Verification checks every page of the file
  against the signed code directory, so the digest recorded below is the
  digest of bytes Apple signed;
* the file has the same SHA-256 before and after the checks, and the copy has
  it too. That digest, the length and what ``codesign`` reported are returned
  as evidence, and the DMG lane is bound to the digest.

``codesign`` is itself the verifier, so the rule rests on the runner's
``/usr/bin/codesign`` being Apple's; its digest is recorded. None of this has
run on a Mac from this repository: the unit tests use a stand-in for
``codesign``, and the DMG rehearsal has to confirm it.

``build_agent`` builds the ``mastra-agent`` folder for one target from the tree
``package_inputs.export_candidate`` wrote. It runs the candidate's own
``agent-package.mjs build`` and ``check`` with the pinned Node and npm, a fixed
``PATH``, a private home, cache and npm configuration, npm lifecycle scripts
off and no variable inherited from the caller, so no ambient npm setting,
proxy or credential reaches the build. The smoke (``agent-smoke.mjs``) runs on
a disposable copy and only when the target is the host; otherwise it is
recorded as ``NOT_RUN``. ``stage-agent.sh`` is never called: it deletes its
destination. The smoke refuses to run from a system temporary folder, so
``work`` must be outside ``/tmp`` when the target is the host.

The Windows target is cross-built on a POSIX host. The Visual C++ runtime file
named by the candidate's ``desktop/packaging/windows/vc-runtime-files.json`` is
taken from the lock and placed as ``vc-runtime.ps1 -Action Stage`` places it:
beside each listed native module, with the receipt as
``vc-runtime-receipt.json``, ``VC-RUNTIME-TERMS.txt`` in the agent root and
``licenses/VC-RUNTIME-NOTICE.txt``. The file comes from Microsoft's Visual
Studio package server: the lock pins the redist package
``Microsoft.VC.14.52.CRT.Redist.X64.base`` (a ZIP) by address, length and
SHA-256, and its member ``.../x64/Microsoft.VC145.CRT/vcruntime140.dll`` by
length and SHA-256. The member digest and the lock version must equal the
receipt's, and before the file is placed its PE header must say AMD64 and its
version resource the receipt's file and product version, read here in Python.
``vc-runtime.ps1`` also requires a valid Authenticode signature by Microsoft;
that cannot be checked on a POSIX host. The check here is the digest: the
bytes are exactly those of the reviewed record, whose signer was verified on
Windows when it was recorded.

``build_agent`` records the Windows smoke as ``NOT_RUN``: it cannot run on the
building host. ``windows_smoke`` runs it on a Windows x64 runner: the
candidate's ``agent-smoke.mjs`` on a disposable copy, then a probe that loads
both native modules that import ``VCRUNTIME140.dll`` and lists the libraries
the Node process loaded. A hosted runner has the runtime in ``System32``, so
the smoke passes only if every Visual C++ runtime library was loaded from the
agent folder, at a place the receipt names. A clean-machine install test is
separate and comes after a release.

Each tool names the runner image whose programs it is (``runner``), and the
lock's ``runners`` table maps each label to the ``ImageOS`` and architecture
GitHub's runner environment reports. A tool that is executed here (the host
Node, the host zstd) is refused on any other image. ``imageVersion`` is the
exact ``ImageVersion`` when an owner pins it; ``null`` means it is not pinned,
because GitHub replaces its images about weekly and the value can only be
read on the runner. The observed value is always returned in ``HostImage``
for the toolchain evidence. ``REFERENCE_HOST`` stands for a machine that is no
runner image: it is for local reference builds and is recorded as such.

The built tree is inventoried and checked against the rules the native package
lanes apply to the agent folder (``native_package_workflow.py``): safe,
case-fold-unique relative paths, regular single-link files only, mode 0644 or
0755, and an empty file only at mode 0644. Commands run under umask 022 so
those modes do not depend on the caller's umask.

Empty directories are intentionally not carried. The inventory lists files
only, as the tar and native approvals do, and those lanes rebuild only the
parents of files. A built tree holds about 600 empty directories (emptied by
the builder's pruning, or shipped empty by a package); nothing in the agent's
own code looks for one, and the Linux smoke passes 28 of 28 on a copy with
every empty directory removed. Nothing here uploads, approves or accepts a
package.
"""

from dataclasses import dataclass, replace
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import platform
import posixpath
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import time
from types import MappingProxyType
from typing import Mapping
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener
from zipfile import BadZipFile, ZipFile

import linux_tarball_workflow as intake
import native_package_readback as native
import native_package_workflow as native_workflow


Refused = intake.Refused

LOCK_KIND = "intcad-client-package-tools-lock"
FORMATS = ("tar.xz", "tar.gz", "zip", "deb", "raw")
RUNNERS = ("ubuntu-22.04", "windows-2025", "macos-15")
# The official hosts the pinned addresses use, and where GitHub release
# downloads are redirected. www.kernel.org serves the Git release archive
# the Flatpak's Git is built from (flatpak_git.py).
SOURCE_HOSTS = frozenset({
    "nodejs.org", "registry.npmjs.org", "snapshot.ubuntu.com", "github.com",
    "api.nuget.org", "download.visualstudio.microsoft.com", "www.kernel.org",
})
REDIRECT_HOSTS = frozenset({
    "release-assets.githubusercontent.com", "objects.githubusercontent.com",
})
USER_AGENT = "intcad-client-package-tools"

MAX_LOCK_BYTES = 1024 * 1024
MAX_TOOLS = 200
MAX_TOOL_BYTES = 512 * 1024 * 1024
MAX_EXTRACT_BYTES = 2 * 1024 * 1024 * 1024
MAX_EXTRACT_MEMBERS = 100_000
READ_TIMEOUT = 900
READ_TIMEOUT_SECONDS = 30
BLOCK = 1024 * 1024

_NAME = re.compile(r"[a-z0-9][a-z0-9._+-]{0,63}")
_VERSION = re.compile(r"[0-9A-Za-z][0-9A-Za-z._+~:-]{0,63}")
_IMAGE_OS = re.compile(r"(?=.{2,32}\Z)[a-z][a-z0-9]*(?:-[a-z0-9]+)*")
_IMAGE_VERSION = re.compile(r"[0-9A-Za-z][0-9A-Za-z._-]{0,63}")
ARCHITECTURES = ("X64", "ARM64")
ZSTD_TIMEOUT = 300
_ENTRY_KEYS = frozenset({
    "name", "version", "url", "sha256", "bytes", "format", "runner",
    "executable", "measured",
})
# An entry without a download address names where its bytes come from: only
# a program of the runner image itself.
ORIGIN_KINDS = ("system", "apple-platform")
APPLE_PLATFORM = "apple-platform"
# Apple's own software only. "anchor apple generic" would admit every
# Developer ID and App Store signer.
APPLE_REQUIREMENT = 'anchor apple and identifier "{identifier}"'
APPLE_CODESIGN = "/usr/bin/codesign"
APPLE_RUNNERS = ("macos-15",)
# The only programs the rule may be used for, each at /usr/bin/<name>.
APPLE_TOOLS = ("hdiutil", "codesign")
_APPLE_IDENTIFIER = re.compile(r"[A-Za-z0-9][A-Za-z0-9.-]{0,127}")
_CDHASH = re.compile(r"[0-9a-f]{40}")
CODESIGN_TIMEOUT = 120
MAX_CODESIGN_OUTPUT = 64 * 1024
# The system volume; a test points it at a stand-in tree.
_APPLE_ROOT = Path("/")

TARGETS = {
    "x86_64-unknown-linux-gnu": ("node-linux-x64", "node"),
    "x86_64-pc-windows-msvc": ("node-win-x64", "node.exe"),
    "aarch64-apple-darwin": ("node-darwin-arm64", "node"),
}
WINDOWS_TARGET = "x86_64-pc-windows-msvc"
NPM_TOOL = "npm"
SCRIPTS = PurePosixPath("desktop/packages/mastra-runtime/scripts")
VC_DIRECTORY = PurePosixPath("desktop/packaging/windows")
VC_RECEIPT = "vc-runtime-files.json"
VC_PREFIX = "mastra-agent/"
REGISTRY = "https://registry.npmjs.org/"
SYSTEM_PATH = "/usr/bin:/bin"

# The rules native_package_workflow.py applies to files inside the agent
# folder (extract_materials): '$' in a name, mode 0644 or 0755, and an empty
# file only as the empty digest at mode 0644. They are the lanes' own objects.
AGENT_NAME = native_workflow.AGENT_NAME
EMPTY_SHA256 = native_workflow.EMPTY_SHA256
_agent_empty = native_workflow._agent_empty
AGENT_MODES = ("0644", "0755")
# Beyond the lanes' rule: the Windows lane's os.path.isreserved exists only on
# Windows, so a cross-built tree is checked for those names here.
_RESERVED = re.compile(r"(?i)(?:con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\..*)?")
MAX_AGENT_FILE_BYTES = native.MAX_NATIVE_ARCHIVE_BYTES // 2
MAX_AGENT_BYTES = native.MAX_NATIVE_ARCHIVE_BYTES
# The reference builds hold 10,741 files for every target.
MIN_AGENT_FILES = 5_000
MAX_AGENT_FILES = 20_000
MAX_LOG_BYTES = 64 * 1024 * 1024
MAX_SOURCE_FILE_BYTES = 8 * 1024 * 1024
BUILD_TIMEOUT = 1800
CHECK_TIMEOUT = 900
SMOKE_TIMEOUT = 1800
WINDOWS_SMOKE = (
    "the target is not this host; the Windows smoke must pass on a Windows "
    "x64 host without the Visual C++ redistributable installed"
)


@dataclass(frozen=True)
class Tool:
    """One reviewed tool pin."""

    name: str
    version: str | None
    url: str | None
    sha256: str | None
    bytes: int | None
    format: str
    runner: str | None
    executable_path: str | None
    executable_sha256: str | None
    measured: bool
    reason: str | None
    # None: downloaded from ``url``. Otherwise {"kind": "system", "path"}.
    origin: Mapping | None = None
    # The byte length of the pinned member, where the lock records it.
    executable_bytes: int | None = None


@dataclass(frozen=True)
class AppleTool:
    """One Apple program of the runner image, verified and privately copied."""

    root: Path
    program: Path
    sha256: str
    bytes: int
    evidence: Mapping


@dataclass(frozen=True)
class ToolLock:
    """The reviewed tool pins and the digest of the lock file they came from."""

    tools: Mapping[str, Tool]
    sha256: str
    runners: Mapping[str, Mapping]

    def tool(self, name: str) -> Tool:
        """Return one usable pin; an unknown or unmeasured tool is refused."""
        tool = self.tools.get(name) if type(name) is str else None
        intake._require(tool is not None,
                        f"tool {name!r} is not in the tool lock")
        intake._require(tool.measured, f"tool {name!r} is not measured")
        return tool


@dataclass(frozen=True)
class HostImage:
    """The runner image this host is, as GitHub's runner environment names it."""

    label: str | None
    image_os: str | None
    image_version: str | None
    architecture: str | None


# A host that is no runner image: local reference builds only. Tools are then
# bound by their digests alone, and the result says so.
REFERENCE_HOST = HostImage(None, None, None, None)
ZSTD_TOOL = "zstd"
ZSTD_PROGRAM = Path("/usr/bin/zstd")


@dataclass(frozen=True)
class AgentBuild:
    """One built, checked and inventoried agent folder."""

    target: str
    root: Path
    agent_json: dict
    agent_json_sha256: str
    inventory: tuple
    file_count: int
    check: dict
    smoke: dict
    host_image: HostImage


class ToolRedirect(HTTPRedirectHandler):
    """Follow a release download only to GitHub's HTTPS asset hosts."""

    def redirect_request(self, request, fp, code, msg, headers, newurl):
        target = urlsplit(newurl)
        intake._require(
            target.scheme == "https" and target.port in (None, 443)
            and target.username is None and target.password is None
            and (target.hostname or "") in REDIRECT_HOSTS,
            "tool download redirect is not permitted")
        return Request(newurl, headers={"Accept": "*/*",
                                        "User-Agent": USER_AGENT})


def tool_opener():
    """Return the default opener: no proxy, pinned redirect hosts only."""
    return build_opener(ProxyHandler({}), ToolRedirect())


def load_tool_lock(path: Path, *, control=None, workflow_sha=None,
                   relative=None) -> ToolLock:
    """Load the reviewed tool lock, refusing anything outside its schema.

    When ``control``, ``workflow_sha`` and ``relative`` are given, the
    worktree bytes must equal the exact Git blob of the trusted workflow
    revision; this fails closed on line-ending conversion or tampering.
    """
    if control is not None or workflow_sha is not None or relative is not None:
        import control_git
        intake._require(isinstance(control, Path) and control.is_absolute()
                        and type(workflow_sha) is str
                        and type(relative) is str and bool(relative),
                        "invalid control tool lock verification context")
        try:
            raw = control_git.verified_control_file(
                path, control=control, workflow_sha=workflow_sha,
                relative=relative, limit=MAX_LOCK_BYTES)
        except control_git.ControlFileError as error:
            raise Refused(str(error)) from None
    else:
        try:
            raw = intake._read_regular(path, MAX_LOCK_BYTES, "tool lock")
        except FileNotFoundError:
            raise Refused("tool lock is missing") from None
    document = intake._json(raw, "tool lock")
    intake._require(
        type(document) is dict
        and set(document) == {"schemaVersion", "kind", "runners", "tools"}
        and type(document["schemaVersion"]) is int
        and document["schemaVersion"] == 1 and document["kind"] == LOCK_KIND
        and type(document["tools"]) is list
        and 0 < len(document["tools"]) <= MAX_TOOLS,
        "invalid tool lock")
    runners = _runners(document["runners"])
    tools = {}
    for row in document["tools"]:
        tool = _tool(row)
        intake._require(tool.name not in tools,
                        f"duplicate tool {tool.name!r} in the tool lock")
        intake._require(tool.runner is None or tool.runner in runners,
                        f"tool {tool.name!r} names a runner the lock does not "
                        "describe")
        tools[tool.name] = tool
    return ToolLock(tools=MappingProxyType(tools), sha256=intake._sha(raw),
                    runners=MappingProxyType(runners))


def _runners(value):
    """Validate the runner image table: label -> ImageOS, architecture, version."""
    intake._require(type(value) is dict and bool(value)
                    and set(value) <= set(RUNNERS), "invalid tool lock runners")
    seen, runners = set(), {}
    for label, row in value.items():
        intake._require(
            type(row) is dict
            and set(row) == {"imageOS", "architecture", "imageVersion"}
            and intake._matches(_IMAGE_OS, row["imageOS"])
            and row["architecture"] in ARCHITECTURES
            and (row["imageVersion"] is None
                 or intake._matches(_IMAGE_VERSION, row["imageVersion"]))
            and (row["imageOS"], row["architecture"]) not in seen,
            f"invalid tool lock runner {label!r}")
        seen.add((row["imageOS"], row["architecture"]))
        runners[label] = MappingProxyType(dict(row))
    return runners


def host_image(lock: ToolLock, environ=None) -> HostImage:
    """Return the locked runner image this host is, from the runner environment.

    GitHub-hosted runners export ``ImageOS``, ``ImageVersion`` and
    ``RUNNER_ARCH``. A host that matches no locked image, or whose version
    differs from a pinned ``imageVersion``, is refused.
    """
    intake._require(type(lock) is ToolLock, "invalid tool lock")
    environ = os.environ if environ is None else environ
    image_os, version, architecture = (
        environ.get(name) for name in ("ImageOS", "ImageVersion", "RUNNER_ARCH"))
    for label, row in lock.runners.items():
        if (row["imageOS"], row["architecture"]) != (image_os, architecture):
            continue
        intake._require(intake._matches(_IMAGE_VERSION, version),
                        "this runner reports no image version")
        intake._require(row["imageVersion"] in (None, version),
                        f"runner image drift: {label} is {version}, the lock "
                        f"pins {row['imageVersion']}")
        return HostImage(label, image_os, version, architecture)
    raise Refused("this host is not a runner image the tool lock describes")


def _require_image(tool, image):
    """Refuse to execute a tool on a runner image other than its own."""
    intake._require(type(image) is HostImage, "invalid host image")
    intake._require(image.label is None or tool.runner in (None, image.label),
                    f"tool {tool.name!r} is pinned for runner {tool.runner!r}, "
                    "not this host")


def _tool(row):
    intake._require(type(row) is dict, "invalid tool lock entry")
    name = row.get("name")
    intake._require(intake._matches(_NAME, name), "invalid tool name")
    label = f"tool {name!r}"
    measured = row.get("measured")
    intake._require(type(measured) is bool, f"{label} has no measured flag")
    keys = _ENTRY_KEYS if measured else _ENTRY_KEYS | {"reason"}
    intake._require(set(row) in (keys, keys | {"origin"}),
                    f"{label} has missing or unknown fields")
    origin = row.get("origin")
    reason = row.get("reason")
    intake._require(measured or (type(reason) is str and bool(reason.strip())),
                    f"{label} is unmeasured without a reason")

    by_signature = type(origin) is dict and origin.get("kind") == APPLE_PLATFORM

    def given(key):
        # A measured entry states every value; an unmeasured one may leave the
        # values it could not measure as null. An Apple platform program is
        # trusted by signature and states none: its bytes change with the image.
        intake._require(not by_signature or row[key] is None,
                        f"{label} is trusted by signature and pins no {key}")
        intake._require(row[key] is not None or not measured or by_signature,
                        f"{label} has no {key}")
        return row[key] is not None

    if given("version"):
        intake._require(intake._matches(_VERSION, row["version"]),
                        f"{label} has an invalid version")
    if origin is not None:
        intake._require(row["url"] is None,
                        f"{label} names an origin and a download address")
        _require_origin(origin, row, label)
    elif given("url"):
        _require_url(row["url"], label)
    if given("sha256"):
        intake._require(intake._matches(intake.SHA, row["sha256"]),
                        f"{label} has a malformed digest")
    if given("bytes"):
        intake._require(type(row["bytes"]) is int
                        and 0 < row["bytes"] <= MAX_TOOL_BYTES,
                        f"{label} has an invalid byte length")
    intake._require(row["format"] in FORMATS, f"{label} has an unknown format")
    intake._require(row["runner"] is None or row["runner"] in RUNNERS,
                    f"{label} names an unknown runner")
    executable = row["executable"]
    if executable is not None:
        size = executable.get("bytes") if type(executable) is dict else None
        intake._require(
            type(executable) is dict
            and set(executable) in ({"path", "sha256"}, {"path", "sha256", "bytes"})
            and intake._matches(intake.SHA, executable["sha256"])
            and type(executable["path"]) is str
            and bool(_member_parts(executable["path"]))
            and ("bytes" not in executable
                 or (type(size) is int and 0 < size <= MAX_EXTRACT_BYTES)),
            f"{label} has an invalid executable pin")
    intake._require(row["format"] != "deb" or executable is not None,
                    f"{label} is a package without an executable pin")
    return Tool(
        name=name, version=row["version"], url=row["url"], sha256=row["sha256"],
        bytes=row["bytes"], format=row["format"], runner=row["runner"],
        executable_path=None if executable is None else executable["path"],
        executable_sha256=None if executable is None else executable["sha256"],
        measured=measured, reason=reason,
        origin=None if origin is None else MappingProxyType(dict(origin)),
        executable_bytes=None if executable is None else executable.get("bytes"),
    )


def _require_origin(origin, row, label):
    """Validate a runner program's origin: its absolute path on its runner."""
    intake._require(type(origin) is dict and origin.get("kind") in ORIGIN_KINDS,
                    f"{label} has an invalid origin")
    intake._require(row["format"] == "raw" and row["executable"] is None,
                    f"{label}: a tool without a download address is one raw file")
    path = origin.get("path")
    parts = _member_parts(path[1:]) if type(path) is str and path.startswith("/") else None
    keys = {"kind", "path"}
    if origin["kind"] == APPLE_PLATFORM:
        keys = keys | {"identifier"}
        intake._require(row["name"] in APPLE_TOOLS
                        and path == "/usr/bin/" + row["name"]
                        and row["measured"] is True
                        and intake._matches(_APPLE_IDENTIFIER, origin.get("identifier"))
                        and row["runner"] in APPLE_RUNNERS,
                        f"{label} has an invalid Apple platform origin")
    intake._require(
        set(origin) == keys and bool(parts)
        and path == "/" + "/".join(parts) and row["runner"] is not None,
        f"{label} has an invalid system origin")


def _origin_text(tool):
    return f"it is {tool.origin['path']} of the {tool.runner} runner image"


def _require_url(url, label):
    intake._require(type(url) is str and re.fullmatch(r"[!-~]+", url) is not None,
                    f"{label} has an invalid address")
    try:
        parts = urlsplit(url)
        port = parts.port
    except ValueError:
        raise Refused(f"{label} has an invalid address") from None
    intake._require(
        parts.scheme == "https" and port is None and parts.username is None
        and parts.password is None and not parts.query and not parts.fragment
        and "?" not in url and "#" not in url
        and (parts.hostname or "") in SOURCE_HOSTS
        and parts.netloc == parts.hostname
        and _member_parts(parts.path.lstrip("/")) is not None,
        f"{label} address is not a pinned https source")


def _member_parts(name):
    """Return the safe relative components of an archive member, or None."""
    if type(name) is not str or not name or "\\" in name or "\x00" in name:
        return None
    if name.startswith("/"):
        return None
    while name.startswith("./"):
        name = name[2:]
    name = name.rstrip("/")
    if name in ("", "."):
        return ()
    parts = name.split("/")
    if any(part in ("", ".", "..") for part in parts):
        return None
    return tuple(parts)


def fetch_tool(lock: ToolLock, name: str, work: Path, opener, *,
               image: HostImage | None = None,
               zstd: Path | None = None) -> Path:
    """Download, verify and unpack one pinned tool; return the unpacked root.

    The archive lands in the new directory ``work/<name>``. Its length and
    SHA-256 are verified before it is opened as an archive, and a pinned
    executable is verified after unpacking. A ``raw`` tool is one file named
    by the last component of its address. ``image`` and ``zstd`` matter only
    for a zstd-compressed package: the host image (detected when omitted) and
    the host's zstd program (``/usr/bin/zstd`` when omitted).
    """
    intake._require(type(lock) is ToolLock, "invalid tool lock")
    tool = lock.tool(name)
    if tool.origin is not None:
        raise Refused(f"tool {name!r} has no download address: {_origin_text(tool)}")
    home = _tool_home(work, tool)
    filename = PurePosixPath(urlsplit(tool.url).path).name
    archive = home / "archive"
    _download(tool, archive, opener)
    root = home / "root"
    root.mkdir()
    try:
        if tool.format == "raw":
            shutil.copyfile(archive, root / filename)
            (root / filename).chmod(0o755 if tool.executable_path else 0o644)
        elif tool.format == "zip":
            _extract_zip(archive, root)
        elif tool.format == "deb":
            _extract_deb(archive, root, home,
                         _member_parts(tool.executable_path),
                         lambda source, plain: _unzstd(
                             lock, image, zstd or ZSTD_PROGRAM, source, plain,
                             home))
        else:
            _extract_tar(archive, root,
                         "r:xz" if tool.format == "tar.xz" else "r:gz")
        if tool.executable_path is not None:
            program = tool_executable(lock, name, root)
            info = program.lstat() if os.path.lexists(program) else None
            measured = (_file_digest(program, MAX_EXTRACT_BYTES)
                        if info is not None and stat.S_ISREG(info.st_mode) else None)
            intake._require(
                measured is not None and measured[1] == tool.executable_sha256
                and tool.executable_bytes in (None, measured[0]),
                f"tool {name!r} executable differs from its pin")
    except BaseException:
        shutil.rmtree(root, ignore_errors=True)
        raise
    return root


def _tool_home(work, tool):
    """Create the new private directory ``work/<tool>``."""
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "tool work directory must be absolute")
    home = work / tool.name
    try:
        work.mkdir(parents=True, exist_ok=True)
        home.mkdir(mode=0o700)
    except FileExistsError:
        raise Refused(f"tool {tool.name!r} directory already exists") from None
    except OSError:
        raise Refused(f"tool {tool.name!r} directory cannot be created") from None
    return home


def _copy_pinned(source, target, tool, label):
    """Copy one regular file, then accept it only at the tool's size and digest."""
    try:
        with target.open("xb") as output:
            size = 0
            for block in iter(lambda: source.read(BLOCK), b""):
                size += len(block)
                intake._require(size <= MAX_TOOL_BYTES, f"{label} is oversized")
                output.write(block)
    except OSError:
        raise Refused(f"{label} cannot be copied") from None
    intake._require(_file_digest(target, MAX_TOOL_BYTES) == (tool.bytes, tool.sha256),
                    f"{label} differs from its pin")


def take_system_tool(lock: ToolLock, name: str, work: Path, *,
                     image: HostImage | None = None) -> Path:
    """Copy a program of this runner image; return its new directory.

    The program is read from its pinned path on its own runner image
    (``image``, detected when omitted), without following a link, and the
    copy is accepted only at the pinned size and SHA-256.
    """
    intake._require(type(lock) is ToolLock, "invalid tool lock")
    tool = lock.tool(name)
    intake._require(tool.origin is not None and tool.origin["kind"] == "system",
                    f"tool {name!r} is not a program of the runner image")
    _require_image(tool, host_image(lock) if image is None else image)
    path = PurePosixPath(tool.origin["path"])
    home = _tool_home(work, tool)
    root = home / "root"
    root.mkdir()
    try:
        descriptor = os.open(str(path), os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
        with os.fdopen(descriptor, "rb") as stream:
            intake._require(stat.S_ISREG(os.fstat(stream.fileno()).st_mode),
                            f"runner program {path} is not a regular file")
            _copy_pinned(stream, root / path.name, tool, f"runner program {path}")
    except OSError:
        shutil.rmtree(home, ignore_errors=True)
        raise Refused(f"runner program {path} is missing or not a regular file") from None
    except Refused:
        shutil.rmtree(home, ignore_errors=True)
        raise
    (root / path.name).chmod(0o755)
    return root


def apple_requirement(identifier: str) -> str:
    """Return the code requirement an Apple platform program must satisfy."""
    intake._require(intake._matches(_APPLE_IDENTIFIER, identifier),
                    "invalid Apple code identifier")
    return APPLE_REQUIREMENT.format(identifier=identifier)


def _codesign(argv):
    """Run Apple's codesign; return (exit code or None, its bounded output).

    Nothing of the caller's environment reaches it, so no ``DYLD_*`` variable
    can change what the verifier loads.
    """
    try:
        done = subprocess.run(
            [str(part) for part in argv], stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=CODESIGN_TIMEOUT,
            env={"PATH": SYSTEM_PATH, "LC_ALL": "C"}, check=False)
    except (OSError, subprocess.SubprocessError):
        return None, ""
    return done.returncode, done.stdout[:MAX_CODESIGN_OUTPUT].decode("utf-8", "replace")


def _signature_facts(text, label):
    """Read the ``key=value`` lines ``codesign --display --verbose=4`` wrote."""
    facts, authorities = {}, []
    for line in text.splitlines():
        key, mark, value = line.partition("=")
        if not mark:
            continue
        if key == "Authority":
            authorities.append(value)
        elif key in ("Identifier", "Platform identifier", "TeamIdentifier", "CDHash"):
            intake._require(key not in facts, f"{label}: its signature cannot be read")
            facts[key] = value
    intake._require("Identifier" in facts, f"{label}: its signature cannot be read")
    return facts, authorities


def take_apple_tool(lock: ToolLock, name: str, work: Path, *,
                    image: HostImage | None = None) -> AppleTool:
    """Verify and copy one Apple program of this macOS runner image.

    The entry pins no bytes. The program at its fixed path, and the private
    copy returned here, must satisfy ``apple_requirement`` under Apple's
    ``codesign``, and the program must be a platform binary with the entry's
    identifier; the identifier is read first, so another one is named. The SHA-256 measured here is the same before and after the
    checks; it and what ``codesign`` reported are returned as evidence. A
    host that is not the tool's own runner image, a local machine included,
    is refused.
    """
    intake._require(type(lock) is ToolLock, "invalid tool lock")
    tool = lock.tool(name)
    intake._require(tool.origin is not None and tool.origin["kind"] == APPLE_PLATFORM,
                    f"tool {name!r} is not an Apple platform program")
    image = host_image(lock) if image is None else image
    intake._require(type(image) is HostImage and image.label == tool.runner,
                    f"tool {name!r} is trusted only on runner {tool.runner!r}, "
                    "not this host")
    fixed = tool.origin["path"]
    label = f"runner program {fixed}"
    path = _APPLE_ROOT / fixed[1:]
    verifier = _APPLE_ROOT / APPLE_CODESIGN[1:]
    requirement = apple_requirement(tool.origin["identifier"])
    try:
        verifier_sha256 = _file_digest(verifier, MAX_TOOL_BYTES)[1]
    except OSError:
        raise Refused(f"{APPLE_CODESIGN} is missing or not a regular file; "
                      f"{label} cannot be verified") from None
    home = _tool_home(work, tool)
    root = home / "root"
    root.mkdir()
    copy = root / PurePosixPath(fixed).name
    try:
        try:
            size, digest = _file_digest(path, MAX_TOOL_BYTES)
            descriptor = os.open(str(path), os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
            with os.fdopen(descriptor, "rb") as stream:
                intake._require(stat.S_ISREG(os.fstat(stream.fileno()).st_mode),
                                f"{label} is not a regular file")
                _copy_pinned(stream, copy, replace(tool, bytes=size, sha256=digest),
                             label)
        except OSError:
            raise Refused(f"{label} is missing or not a regular file") from None
        copy.chmod(0o755)
        code, text = _codesign([verifier, "--display", "--verbose=4", path])
        intake._require(code == 0, f"{label}: its signature cannot be read")
        facts, authorities = _signature_facts(text, label)
        intake._require(
            facts["Identifier"] == tool.origin["identifier"],
            f"{label} is signed as {facts['Identifier']!r}, expected "
            f"{tool.origin['identifier']!r}")
        platform_identifier = facts.get("Platform identifier", "")
        intake._require(
            re.fullmatch(r"[1-9][0-9]{0,5}", platform_identifier) is not None,
            f"{label} is not an Apple platform binary")
        for target in (path, copy):
            code, _ = _codesign([verifier, "--verify", "--strict", "-R",
                                 "=" + requirement, target])
            intake._require(
                code == 0,
                f"{label} does not carry the Apple platform signature "
                f"({requirement})")
        try:
            unchanged = (_file_digest(path, MAX_TOOL_BYTES) == (size, digest)
                         and _file_digest(copy, MAX_TOOL_BYTES) == (size, digest))
        except OSError:
            unchanged = False
        intake._require(unchanged, f"{label} changed while it was checked")
    except BaseException:
        shutil.rmtree(home, ignore_errors=True)
        raise
    cdhash = facts.get("CDHash")
    evidence = {
        "rule": APPLE_PLATFORM, "path": fixed, "requirement": requirement,
        "sha256": digest, "bytes": size, "identifier": facts["Identifier"],
        "platformIdentifier": int(platform_identifier),
        "cdhash": cdhash if intake._matches(_CDHASH, cdhash) else None,
        "teamIdentifier": facts.get("TeamIdentifier"),
        "authorities": authorities[:8],
        "verifier": {"path": APPLE_CODESIGN, "sha256": verifier_sha256},
    }
    return AppleTool(root=root, program=copy, sha256=digest, bytes=size,
                     evidence=MappingProxyType(evidence))


def tool_executable(lock: ToolLock, name: str, root: Path) -> Path:
    """Return the pinned executable of an unpacked tool."""
    tool = lock.tool(name)
    intake._require(tool.executable_path is not None,
                    f"tool {name!r} pins no executable")
    return root.joinpath(*_member_parts(tool.executable_path))


def _download(tool, destination, opener):
    request = Request(tool.url, headers={"Accept": "*/*",
                                         "User-Agent": USER_AGENT})
    digest, total = hashlib.sha256(), 0
    deadline = time.monotonic() + READ_TIMEOUT
    try:
        with opener.open(request, timeout=READ_TIMEOUT_SECONDS) as response, \
                destination.open("xb") as sink:
            while total <= tool.bytes:
                intake._require(time.monotonic() < deadline,
                                f"tool {tool.name!r} download timed out")
                chunk = response.read(min(BLOCK, tool.bytes - total + 1))
                if not chunk:
                    break
                total += len(chunk)
                digest.update(chunk)
                sink.write(chunk)
    except Refused:
        destination.unlink(missing_ok=True)
        raise
    except Exception:
        destination.unlink(missing_ok=True)
        raise Refused(f"tool {tool.name!r} download is unavailable") from None
    if total != tool.bytes or "sha256:" + digest.hexdigest() != tool.sha256:
        destination.unlink(missing_ok=True)
        raise Refused(f"tool {tool.name!r} length or digest mismatch")


def _file_digest(path, limit):
    """Return (size, sha256) of one regular file opened without following links."""
    digest, size = hashlib.sha256(), 0
    # O_BINARY: Windows' C runtime otherwise opens a descriptor in text mode,
    # which translates line ends and stops at Ctrl-Z.
    fd = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0)
                 | getattr(os, "O_BINARY", 0))
    with os.fdopen(fd, "rb") as stream:
        intake._require(stat.S_ISREG(os.fstat(stream.fileno()).st_mode),
                        "non-regular file")
        for block in iter(lambda: stream.read(BLOCK), b""):
            size += len(block)
            intake._require(size <= limit, "file exceeds its size limit")
            digest.update(block)
    return size, "sha256:" + digest.hexdigest()


class _Budget:
    """Count unpacked members and bytes against the extraction limits."""

    def __init__(self):
        self.members = self.bytes = 0

    def member(self, size=0):
        self.members += 1
        self.bytes += size
        intake._require(type(size) is int and size >= 0
                        and self.members <= MAX_EXTRACT_MEMBERS
                        and self.bytes <= MAX_EXTRACT_BYTES,
                        "tool archive exceeds the extraction limits")


def _copy_member(source, target, size, executable):
    target.parent.mkdir(parents=True, exist_ok=True)
    written = 0
    with target.open("xb") as output:
        for block in iter(lambda: source.read(BLOCK), b""):
            written += len(block)
            intake._require(written <= size, "tool archive member is oversized")
            output.write(block)
    intake._require(written == size, "tool archive member is truncated")
    target.chmod(0o755 if executable else 0o644)


def _extract_tar(path, root, mode, only=None):
    """Unpack regular files, directories and links that stay inside ``root``.

    With ``only``, nothing but that one regular member is written.
    """
    links, budget = {}, _Budget()
    try:
        with tarfile.open(path, mode) as archive:
            for member in archive:
                parts = _member_parts(member.name)
                if only is not None:
                    if parts == only:
                        intake._require(member.isreg(),
                                        "tool package executable is not a "
                                        "regular member")
                        budget.member(member.size)
                        _copy_member(archive.extractfile(member),
                                     root.joinpath(*parts), member.size, True)
                    continue
                intake._require(parts is not None,
                                "tool archive member path is unsafe")
                if not parts:
                    intake._require(member.isdir(),
                                    "tool archive member path is unsafe")
                    continue
                intake._require(
                    not any("/".join(parts[:end]) in links
                            for end in range(1, len(parts))),
                    "tool archive member passes through a link")
                target = root.joinpath(*parts)
                if member.isdir():
                    budget.member()
                    target.mkdir(parents=True, exist_ok=True)
                elif member.isreg():
                    budget.member(member.size)
                    _copy_member(archive.extractfile(member), target,
                                 member.size, member.mode & 0o111)
                elif member.issym():
                    budget.member()
                    key = "/".join(parts)
                    intake._require(key not in links,
                                    "tool archive repeats a link")
                    links[key] = member.linkname
                else:
                    raise Refused("tool archive holds a hard link, device or "
                                  "other special member")
        _place_links(root, links)
    except Refused:
        raise
    except (tarfile.TarError, OSError, EOFError, ValueError):
        raise Refused("tool archive cannot be unpacked") from None
    except Exception as error:  # lzma, zlib and zstd raise their own classes.
        raise Refused("tool archive cannot be unpacked") from error


def _place_links(root, links):
    """Create the archive's links last, then prove none resolves outside."""
    for key, target in links.items():
        intake._require(
            type(target) is str and bool(target) and "\x00" not in target
            and not target.startswith("/"),
            "tool archive link leaves the root")
        lexical = posixpath.normpath(
            posixpath.join(posixpath.dirname(key), target))
        intake._require(lexical != ".." and not lexical.startswith("../"),
                        "tool archive link leaves the root")
        path = root / key
        path.parent.mkdir(parents=True, exist_ok=True)
        os.symlink(target, path)
    inside = os.path.realpath(root)
    for key in links:
        resolved = os.path.realpath(root / key)
        intake._require(resolved == inside
                        or resolved.startswith(inside + os.sep),
                        "tool archive link leaves the root")


def _extract_zip(path, root):
    budget = _Budget()
    try:
        with ZipFile(path) as archive:
            for info in archive.infolist():
                parts = _member_parts(info.filename)
                intake._require(bool(parts), "tool archive member path is unsafe")
                kind = stat.S_IFMT(info.external_attr >> 16)
                intake._require(kind in (0, stat.S_IFREG, stat.S_IFDIR),
                                "tool archive holds a link or special member")
                target = root.joinpath(*parts)
                if info.is_dir():
                    budget.member()
                    target.mkdir(parents=True, exist_ok=True)
                    continue
                budget.member(info.file_size)
                with archive.open(info) as source:
                    _copy_member(source, target, info.file_size,
                                 (info.external_attr >> 16) & 0o111)
    except Refused:
        raise
    except (BadZipFile, OSError, EOFError, ValueError, NotImplementedError):
        raise Refused("tool archive cannot be unpacked") from None
    except Exception as error:
        raise Refused("tool archive cannot be unpacked") from error


def _unzstd(lock, image, program, source, destination, home):
    """Decompress with the host zstd, which must be the lock's pinned bytes."""
    tool = lock.tool(ZSTD_TOOL)
    intake._require(tool.executable_sha256 is not None,
                    f"tool {ZSTD_TOOL!r} pins no executable")
    _require_image(tool, host_image(lock) if image is None else image)
    # Hash and run one private copy, so the checked bytes are the run bytes.
    private = home / "host-zstd"
    try:
        shutil.copyfile(program, private)
        private.chmod(0o700)
        digest = _file_digest(private, MAX_TOOL_BYTES)[1]
    except (OSError, Refused):
        raise Refused("host zstd is missing or unreadable") from None
    intake._require(digest == tool.executable_sha256,
                    "host zstd differs from its pin")
    deadline, total, over = time.monotonic() + ZSTD_TIMEOUT, 0, False
    try:
        with destination.open("xb") as output, subprocess.Popen(
            [str(private), "-d", "-c", "--", str(source)],
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, umask=0o022,
            env={"PATH": SYSTEM_PATH, "LANG": "C"},
        ) as process:
            for block in iter(lambda: process.stdout.read(BLOCK), b""):
                total += len(block)
                if total > MAX_EXTRACT_BYTES or time.monotonic() > deadline:
                    over = True
                    process.kill()
                    break
                output.write(block)
            code = process.wait(timeout=ZSTD_TIMEOUT)
    except (OSError, subprocess.SubprocessError):
        raise Refused("tool package data could not be decompressed") from None
    intake._require(not over, "tool archive exceeds the extraction limits")
    intake._require(code == 0, "tool package data could not be decompressed")


def _extract_deb(path, root, home, only, unzstd):
    """Take the one pinned executable out of a Debian package's ``data.tar``."""
    modes = {"": "r:", ".gz": "r:gz", ".xz": "r:xz", ".zst": "r:"}
    data = None
    try:
        with path.open("rb") as stream:
            intake._require(stream.read(8) == b"!<arch>\n",
                            "tool package is not a Debian archive")
            while data is None:
                header = stream.read(60)
                if not header:
                    break
                intake._require(len(header) == 60 and header[58:] == b"`\n",
                                "tool package has a malformed member")
                name = header[:16].decode("ascii").strip().rstrip("/")
                size = int(header[48:58].decode("ascii").strip())
                if not name.startswith("data.tar"):
                    stream.seek(size + size % 2, os.SEEK_CUR)
                    continue
                suffix = name[len("data.tar"):]
                intake._require(suffix in modes,
                                "tool package data compression is unknown")
                data = home / ("data.tar" + suffix)
                with data.open("xb") as output:
                    remaining = size
                    while remaining:
                        block = stream.read(min(BLOCK, remaining))
                        intake._require(bool(block),
                                        "tool package data is truncated")
                        output.write(block)
                        remaining -= len(block)
    except Refused:
        raise
    except (OSError, ValueError):
        raise Refused("tool package cannot be read") from None
    intake._require(data is not None, "tool package has no data member")
    if suffix == ".zst":
        plain = home / "data.tar"
        unzstd(data, plain)
        data = plain
    _extract_tar(data, root, modes[suffix], only)


def subprocess_runner(argv, *, env, cwd, log, timeout):
    """Run one command with exactly ``env``; write its output to ``log``.

    The command runs under umask 022, so the modes of what it writes do not
    depend on the caller's umask.
    """
    try:
        with log.open("xb") as output:
            done = subprocess.run(
                argv, env=env, cwd=cwd, stdin=subprocess.DEVNULL,
                stdout=output, stderr=subprocess.STDOUT, timeout=timeout,
                umask=0o022,
            )
    except (OSError, subprocess.SubprocessError):
        raise Refused(f"{Path(argv[0]).name} could not run or timed out") from None
    return done.returncode


def host_target():
    """Return the target triple this host can run, or None."""
    machine = platform.machine().lower()
    if sys.platform == "linux" and machine in ("x86_64", "amd64"):
        return "x86_64-unknown-linux-gnu"
    if sys.platform == "darwin" and machine in ("arm64", "aarch64"):
        return "aarch64-apple-darwin"
    if sys.platform == "win32" and machine in ("amd64", "x86_64"):
        return WINDOWS_TARGET
    return None


def build_agent(target: str, source: Path, tools: ToolLock, work: Path,
                runner=subprocess_runner, *, opener=None,
                host: str | None = None,
                image: HostImage | None = None) -> AgentBuild:
    """Build, check, inventory and (on the host's own target) smoke the agent.

    ``source`` is the exported candidate tree. Everything is written under the
    new or empty directory ``work/<target>``; the agent folder is
    ``work/<target>/mastra-agent``. ``runner`` runs one command with the given
    environment and log; ``opener`` downloads the pinned tools. ``host`` names
    the triple this machine runs and defaults to the detected one. ``image``
    is the runner image of this host, detected from the runner environment
    when omitted; only a local reference build passes ``REFERENCE_HOST``.
    """
    intake._require(os.name == "posix", "the agent build requires a POSIX host")
    intake._require(target in TARGETS, f"unknown agent target {target!r}")
    host = host_target() if host is None else host
    intake._require(host in TARGETS and host != WINDOWS_TARGET,
                    "no pinned Node runs on this host")
    intake._require(type(tools) is ToolLock, "invalid tool lock")
    intake._require(isinstance(source, Path) and source.is_absolute()
                    and source.is_dir() and not source.is_symlink(),
                    "candidate source tree is missing")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "agent work directory must be absolute")
    package_script = _source_file(source, SCRIPTS / "agent-package.mjs")
    smoke_script = _source_file(source, SCRIPTS / "agent-smoke.mjs")
    on_host = host == target

    # Resolve every pin before anything is created, downloaded or run.
    names = list(dict.fromkeys((TARGETS[host][0], TARGETS[target][0], NPM_TOOL)))
    for name in names:
        intake._require(tools.tool(name).executable_path is not None,
                        f"tool {name!r} pins no executable")
    image = host_image(tools) if image is None else image
    _require_image(tools.tool(TARGETS[host][0]), image)
    runtime = _vc_plan(source, tools) if target == WINDOWS_TARGET else None

    state = work / target
    _new_directory(state)
    opener = tool_opener() if opener is None else opener
    programs = {
        name: tool_executable(
            tools, name,
            fetch_tool(tools, name, state / "tools", opener, image=image))
        for name in names
    }
    if runtime is not None:
        _vc_fetch(runtime, tools, state / "tools", opener, image)
    node = programs[TARGETS[host][0]]
    target_node = programs[TARGETS[target][0]]
    environment = _environment(state, node, programs[NPM_TOOL])
    logs = state / "logs"
    logs.mkdir()
    out = state / "mastra-agent"

    def run(name, argv, cwd, timeout):
        log = logs / f"{name}.log"
        code = runner([str(part) for part in argv], env=dict(environment),
                      cwd=cwd, log=log, timeout=timeout)
        return code, log

    code, _ = run("build", [node, package_script, "build", "--target", target,
                            "--out", out, "--node", target_node],
                  state, BUILD_TIMEOUT)
    intake._require(code == 0 and out.is_dir() and not out.is_symlink(),
                    "agent build failed")
    if runtime is not None:
        _vc_place(runtime, source, out)

    code, log = run("check", [node, package_script, "check", "--target", target,
                              out], state, CHECK_TIMEOUT)
    report = _last_json(log)
    intake._require(code == 0 and report is not None
                    and report.get("status") == "ok"
                    and report.get("problemCount") == 0
                    and report.get("target") == target,
                    "agent check failed")
    check = {"status": "PASS", "report": report, **_log_record(log)}

    inventory = _inventory(out)
    _preflight(inventory, TARGETS[target][1])
    raw_manifest = intake._read_regular(out / "agent.json",
                                        MAX_SOURCE_FILE_BYTES, "agent.json")
    manifest = intake._json(raw_manifest, "agent.json")
    intake._require(type(manifest) is dict and manifest.get("target") == target,
                    "agent.json names another target")
    intake._require(report.get("files") == len(inventory),
                    "agent file count differs from the check report")
    # The shipped Node is the pinned Node of the target, whatever was built.
    program = TARGETS[target][1]
    intake._require(
        next(row for row in inventory if row["path"] == program)["sha256"]
        == tools.tool(TARGETS[target][0]).executable_sha256,
        "agent Node program differs from its pin")

    if on_host:
        smoke = _smoke(run, node, smoke_script, out, state / "smoke")
        intake._require(_inventory(out) == inventory,
                        "agent tree changed during the smoke")
    else:
        reason = (WINDOWS_SMOKE if target == WINDOWS_TARGET
                  else "the target is not this host")
        smoke = {"status": "NOT_RUN", "reason": reason, "log": None,
                 "logSha256": None}
    return AgentBuild(
        target=target, root=out, agent_json=manifest,
        agent_json_sha256=intake._sha(raw_manifest), inventory=inventory,
        file_count=len(inventory), check=check, smoke=smoke,
        host_image=image,
    )


def _source_file(source, relative):
    path = source.joinpath(*relative.parts)
    try:
        info = path.lstat()
    except OSError:
        raise Refused(f"candidate file {relative} is missing") from None
    intake._require(stat.S_ISREG(info.st_mode),
                    f"candidate file {relative} is not a regular file")
    return path


def _new_directory(path):
    intake._require(not path.is_symlink(), "agent output directory is a link")
    try:
        path.mkdir(parents=True, mode=0o700)
    except FileExistsError:
        intake._require(path.is_dir(), "agent output is not a directory")
        intake._require(not any(path.iterdir()),
                        "agent output directory is not empty")
    except OSError:
        raise Refused("agent output directory cannot be created") from None


def _environment(state, node, npm):
    """Return the whole environment of every command; nothing is inherited."""
    private = {name: state / name for name in ("bin", "home", "tmp", "npm-cache")}
    for path in private.values():
        path.mkdir(mode=0o700)
    # agent-package.mjs starts ``npm`` by name, and npm's entry file starts
    # ``node`` by name: both resolve to the pinned programs first.
    os.symlink(node, private["bin"] / "node")
    os.symlink(npm, private["bin"] / "npm")
    user, shared = private["home"] / "npmrc", private["home"] / "global-npmrc"
    for path in (user, shared):
        path.write_bytes(b"")
    return {
        "PATH": f"{private['bin']}:{SYSTEM_PATH}",
        "HOME": str(private["home"]),
        "TMPDIR": str(private["tmp"]),
        "LANG": "C.UTF-8",
        "npm_config_userconfig": str(user),
        "npm_config_globalconfig": str(shared),
        "npm_config_cache": str(private["npm-cache"]),
        "npm_config_ignore_scripts": "true",
        "npm_config_registry": REGISTRY,
        "npm_config_audit": "false",
        "npm_config_fund": "false",
        "npm_config_update_notifier": "false",
    }


def _log_record(log):
    try:
        size, digest = _file_digest(log, MAX_LOG_BYTES)
    except OSError:
        raise Refused(f"{log.name} is missing") from None
    return {"log": log, "logSha256": digest}


def _last_json(log):
    """Return the object on the last non-empty line of a log, or None."""
    try:
        raw = intake._read_regular(log, MAX_LOG_BYTES, log.name)
    except (FileNotFoundError, Refused):
        return None
    lines = [line for line in raw.splitlines() if line.strip()]
    if not lines:
        return None
    try:
        value = json.loads(lines[-1].decode("utf-8"))
    except (UnicodeDecodeError, ValueError, RecursionError):
        return None
    return value if type(value) is dict else None


def _smoke(run, node, script, out, scratch):
    """Run the candidate's smoke on a disposable copy of the built folder."""
    scratch.mkdir()
    copy = scratch / "mastra-agent"
    try:
        shutil.copytree(out, copy, symlinks=True)
    except (OSError, shutil.Error):
        raise Refused("agent smoke copy cannot be made") from None
    code, log = run("smoke", [node, script, copy], scratch, SMOKE_TIMEOUT)
    summary = _last_json(log)
    intake._require(code == 0 and summary is not None
                    and summary.get("summary") == "all passed",
                    "agent smoke failed")
    shutil.rmtree(copy, ignore_errors=True)
    return {"status": "PASS", "summary": summary, **_log_record(log)}


def _inventory(root):
    """Return the sorted (path, size, mode, sha256) rows of a real file tree."""
    inside = os.path.realpath(root)
    rows = []

    def refuse_link(path):
        resolved = os.path.realpath(path)
        intake._require(resolved == inside
                        or resolved.startswith(inside + os.sep),
                        "agent link leaves the agent root")
        raise Refused("agent tree holds a link")

    def fail(error):
        raise error

    try:
        intake._require(stat.S_ISDIR(os.lstat(root).st_mode),
                        "agent root is not a directory")
        for current, directories, files in os.walk(root, onerror=fail):
            for name in directories + files:
                path = Path(current) / name
                info = path.lstat()
                if stat.S_ISLNK(info.st_mode):
                    refuse_link(path)
                if name in directories:
                    intake._require(stat.S_ISDIR(info.st_mode),
                                    "agent tree holds a non-regular entry")
                    continue
                intake._require(
                    stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                    "agent tree holds a non-regular or multiply linked file")
                size, digest = _file_digest(path, MAX_AGENT_FILE_BYTES)
                intake._require(size == info.st_size,
                                "agent file changed while it was read")
                rows.append({
                    "path": path.relative_to(root).as_posix(), "size": size,
                    "mode": f"{stat.S_IMODE(info.st_mode):04o}",
                    "sha256": digest,
                })
    except OSError:
        raise Refused("agent tree cannot be read") from None
    return tuple(sorted(rows, key=lambda row: row["path"]))


def _safe_agent_path(name):
    parts = name.split("/")
    return (AGENT_NAME.fullmatch(name) is not None
            and all(part not in ("", ".", "..")
                    and not part.endswith((" ", "."))
                    and _RESERVED.fullmatch(part) is None for part in parts))


def _preflight(inventory, program):
    """Apply the native lanes' agent-folder rules to a built inventory."""
    intake._require(MIN_AGENT_FILES <= len(inventory) <= MAX_AGENT_FILES,
                    "agent file count is out of bounds")
    folded, rows = set(), {}
    for row in inventory:
        name = row["path"]
        intake._require(_safe_agent_path(name) and name.casefold() not in folded,
                        f"agent path is unsafe or collides: {name!r}")
        folded.add(name.casefold())
        intake._require(
            row["size"] > 0 or _agent_empty(row),
            f"agent file is empty outside the agent rules: {name!r}")
        intake._require(row["size"] <= MAX_AGENT_FILE_BYTES
                        and row["mode"] in AGENT_MODES,
                        f"agent file mode is not 0644 or 0755: {name!r}")
        rows[name] = row
    intake._require(sum(row["size"] for row in inventory) <= MAX_AGENT_BYTES,
                    "agent tree exceeds the native package limit")
    for name in (program, "agent.json", "agent/main.mjs",
                 "licenses/THIRD-PARTY-LICENSES.txt", "licenses/NODE-LICENSE.txt",
                 "node_modules/@mastra/code-sdk/package.json",
                 "node_modules/@agentclientprotocol/sdk/package.json"):
        intake._require(name in rows and rows[name]["size"] > 0,
                        f"required agent file is missing or empty: {name!r}")
    # agent-package.mjs sets the mode itself except for node.exe, whose mode
    # means nothing on Windows.
    intake._require(program.endswith(".exe")
                    or int(rows[program]["mode"], 8) & 0o100,
                    "agent Node program is not executable")


def _vc_plan(source, tools):
    """Read the candidate's runtime receipt and resolve its files in the lock."""
    directory = source.joinpath(*VC_DIRECTORY.parts)
    for name in (VC_RECEIPT, "VC-RUNTIME-NOTICE.txt", "VC-RUNTIME-TERMS.txt"):
        _source_file(source, VC_DIRECTORY / name)
    raw = intake._read_regular(directory / VC_RECEIPT, MAX_SOURCE_FILE_BYTES,
                               "Visual C++ runtime receipt")
    try:
        receipt = intake._json(raw, "Visual C++ runtime receipt")
    except Refused:
        raise Refused("Visual C++ runtime receipt is not valid JSON") from None
    problem = "invalid Visual C++ runtime receipt"
    source_record = receipt.get("source") if type(receipt) is dict else None
    intake._require(
        type(receipt) is dict and type(receipt.get("schema")) is int
        and receipt["schema"] == 1 and type(source_record) is dict
        and bool(source_record.get("channel"))
        and bool(source_record.get("installer"))
        and type(receipt.get("files")) is list and bool(receipt["files"]),
        problem)
    plan, seen = [], set()
    for file in receipt["files"]:
        intake._require(
            type(file) is dict
            and all(type(file.get(key)) is str and file[key] for key in (
                "name", "version", "productVersion", "machine", "sha256",
                "usedBy"))
            and file["machine"] == "AMD64"
            and re.fullmatch(r"[0-9a-f]{64}", file["sha256"]) is not None
            and file.get("redistributable") is True
            and type(file.get("targets")) is list and bool(file["targets"]),
            problem)
        placements = []
        for target in file["targets"]:
            intake._require(type(target) is str, problem)
            within = target.removeprefix(VC_PREFIX)
            intake._require(_safe_agent_path(within)
                            and within.casefold() not in seen, problem)
            seen.add(within.casefold())
            placements.append(within)
        tool = tools.tool(file["name"].lower())
        digest, size = _runtime_pin(tool)
        intake._require(
            digest == "sha256:" + file["sha256"],
            f"tool lock and the Visual C++ runtime receipt name different "
            f"{file['name']} bytes")
        intake._require(
            tool.version == file["version"],
            f"tool lock and the Visual C++ runtime receipt name different "
            f"{file['name']} versions")
        plan.append({"tool": tool.name, "sha256": digest, "bytes": size,
                     "name": file["name"], "version": file["version"],
                     "productVersion": file["productVersion"], "targets": placements})
    return {"receipt": raw, "files": plan}


def _runtime_pin(tool):
    """The digest and length of the runtime file a lock entry pins."""
    if tool.executable_path is not None:
        return tool.executable_sha256, tool.executable_bytes
    intake._require(tool.format == "raw",
                    f"tool {tool.name!r} pins no single runtime file")
    return tool.sha256, tool.bytes


def _vc_fetch(runtime, tools, work, opener, image):
    """Fetch every runtime file and check it before the build starts."""
    for file in runtime["files"]:
        tool = tools.tool(file["tool"])
        root = fetch_tool(tools, file["tool"], work, opener, image=image)
        if tool.executable_path is not None:
            path = tool_executable(tools, tool.name, root)
        else:
            names = [path for path in root.iterdir()]
            intake._require(len(names) == 1, "Visual C++ runtime file is missing")
            path = names[0]
        file["path"] = path
        try:
            size, digest = _file_digest(path, MAX_TOOL_BYTES)
        except (OSError, Refused):
            size = digest = None
        intake._require(digest == file["sha256"] and file["bytes"] in (None, size),
                        f"{file['name']} differs from its pin")
        machine, version, product = _pe_info(path)
        intake._require(machine == 0x8664, f"{file['name']} is not an AMD64 PE file")
        intake._require(
            (version, product) == (file["version"], file["productVersion"]),
            f"{file['name']} is file version {version}, product version {product}; "
            f"the receipt names {file['version']} and {file['productVersion']}")


def _pe_info(path):
    """Return a PE file's (machine, file version, product version).

    The versions come from the fixed part of its ``VS_VERSIONINFO`` resource,
    as ``major.minor.build.revision``. Each value is None where the file
    does not have it.
    """
    try:
        with open(path, "rb") as stream:
            data = stream.read(MAX_TOOL_BYTES + 1)
    except OSError:
        return None, None, None
    if len(data) > MAX_TOOL_BYTES or data[:2] != b"MZ":
        return None, None, None

    def word(offset):
        return int.from_bytes(data[offset:offset + 2], "little") \
            if 0 <= offset and offset + 2 <= len(data) else None

    def dword(offset):
        return int.from_bytes(data[offset:offset + 4], "little") \
            if 0 <= offset and offset + 4 <= len(data) else None

    pe = dword(0x3C)
    if pe is None or data[pe:pe + 4] != b"PE\0\0":
        return None, None, None
    machine = word(pe + 4)
    try:
        return machine, *_pe_versions(data, pe, word, dword)
    except (TypeError, StopIteration, ValueError, IndexError):
        return machine, None, None


def _pe_versions(data, pe, word, dword):
    """Walk the resource tree to RT_VERSION and read VS_FIXEDFILEINFO."""
    sections, optional = word(pe + 6), pe + 24
    magic = word(optional)
    count_at, directories = (optional + 108, optional + 112) if magic == 0x20B \
        else (optional + 92, optional + 96)
    if magic not in (0x10B, 0x20B) or dword(count_at) <= 2:
        return None, None
    rva = dword(directories + 16)
    table = optional + word(pe + 20)
    spans = [(dword(entry + 12), max(dword(entry + 8), dword(entry + 16)), dword(entry + 20))
             for entry in range(table, table + 40 * sections, 40)]

    def offset(address):
        return next(start + address - base for base, size, start in spans
                    if base <= address < base + size)

    root = offset(rva)

    def entries(directory):
        total = word(directory + 12) + word(directory + 14)
        if total > 4096:
            raise ValueError("resource directory too large")
        return [(dword(directory + 16 + 8 * index), dword(directory + 20 + 8 * index))
                for index in range(total)]

    kind = next(value for name, value in entries(root) if name == 16)
    names = entries(root + (kind & 0x7FFFFFFF))
    languages = entries(root + (names[0][1] & 0x7FFFFFFF))
    data_entry = root + languages[0][1]
    info = offset(dword(data_entry))
    key = "VS_VERSION_INFO\0".encode("utf-16-le")
    if data[info + 6:info + 6 + len(key)] != key:
        return None, None
    fixed = info + ((6 + len(key) + 3) & ~3)
    if dword(fixed) != 0xFEEF04BD:
        return None, None

    def version(high, low):
        return f"{high >> 16}.{high & 0xFFFF}.{low >> 16}.{low & 0xFFFF}"

    return (version(dword(fixed + 8), dword(fixed + 12)),
            version(dword(fixed + 16), dword(fixed + 20)))


def _vc_place(runtime, source, out):
    """Place the runtime as ``vc-runtime.ps1 -Action Stage`` does."""
    directory = source.joinpath(*VC_DIRECTORY.parts)
    copies = []
    for file in runtime["files"]:
        # The script checks every file before the first copy; so does this.
        intake._require(
            _file_digest(file["path"], MAX_TOOL_BYTES)[1] == file["sha256"],
            f"{file['name']} changed after it was verified")
        for within in file["targets"]:
            target = out.joinpath(*within.split("/"))
            parent = target.parent
            intake._require(
                parent.is_dir() and not parent.is_symlink()
                and os.path.realpath(parent).startswith(
                    os.path.realpath(out) + os.sep)
                and any(parent.iterdir()),
                f"the built agent has no native module to carry "
                f"{file['name']} at {within!r}")
            copies.append((file["path"], target))
    licenses = out / "licenses"
    intake._require(licenses.is_dir() and not licenses.is_symlink(),
                    "the built agent has no licenses folder")
    copies.append((directory / "VC-RUNTIME-NOTICE.txt",
                   licenses / "VC-RUNTIME-NOTICE.txt"))
    copies.append((directory / "VC-RUNTIME-TERMS.txt",
                   out / "VC-RUNTIME-TERMS.txt"))
    try:
        for origin, target in copies:
            target.unlink(missing_ok=True)
            shutil.copyfile(origin, target, follow_symlinks=False)
            target.chmod(0o644)
        receipt = out / "vc-runtime-receipt.json"
        receipt.unlink(missing_ok=True)
        receipt.write_bytes(runtime["receipt"])
        receipt.chmod(0o644)
    except OSError:
        raise Refused("Visual C++ runtime files cannot be placed") from None


# ---- On the Windows runner: smoke the agent ----

PROBE_TIMEOUT = 300
# Loads the two native modules that import VCRUNTIME140.dll, as the donor
# desktop/packaging/windows/agent-runtime-probe.mjs does, then prints the
# libraries this Node process has loaded (Node's diagnostic report lists them
# with their full paths), so the caller sees where Windows took the runtime
# from. It runs inside the process it describes and needs no other tool.
VC_RUNTIME_PROBE = """\
'use strict';
// Loads the agent's native modules that import VCRUNTIME140.dll and prints the
// libraries this process loaded, with their paths. Writes nothing else.
const path = require('node:path');
const { createRequire } = require('node:module');
const root = path.resolve(process.argv[2]);
const load = createRequire(path.join(root, 'noop.cjs'));
const result = { node: process.version };
try {
  const libsql = load('@libsql/win32-x64-msvc');
  result.libsql = Object.keys(libsql).length > 0;
} catch (error) {
  result.libsql = false;
  result.libsqlError = String(error && error.message).slice(0, 160);
}
try {
  const { parse } = load('@ast-grep/napi');
  const found = parse('JavaScript', 'const answer = 42;')?.root()
    ?.findAll({ rule: { pattern: '42' } }) ?? [];
  result.astGrep = found.length === 1;
} catch (error) {
  result.astGrep = false;
  result.astGrepError = String(error && error.message).slice(0, 160);
}
result.sharedObjects = process.report.getReport().sharedObjects;
process.stdout.write(JSON.stringify(result) + '\\n');
"""
# The Visual C++ runtime library family: none may come from outside the agent.
VC_FAMILY = re.compile(
    r"(?:vcruntime|msvcp|concrt|vccorlib|vcomp|vcamp|mfc)140[a-z0-9_]*\.dll")


def _windows_environment(state, environ):
    """A private environment for a Windows command: nothing else is inherited."""
    system_root = environ.get("SystemRoot") or "C:\\Windows"
    private = {name: state / name for name in ("home", "tmp", "appdata", "localappdata")}
    for path in private.values():
        path.mkdir(mode=0o700)
    return {
        "SystemRoot": system_root, "WINDIR": system_root,
        "PATH": f"{system_root}\\System32;{system_root}",
        "TEMP": str(private["tmp"]), "TMP": str(private["tmp"]),
        "USERPROFILE": str(private["home"]), "HOME": str(private["home"]),
        "APPDATA": str(private["appdata"]),
        "LOCALAPPDATA": str(private["localappdata"]),
    }


def check_vc_runtime_loaded(report: dict, agent_root: str, receipt: dict) -> dict:
    """Require every Visual C++ runtime library a probe loaded to be the agent's.

    ``report`` is the probe's last line (``VC_RUNTIME_PROBE``) and
    ``agent_root`` the agent folder it loaded the modules from. Both native
    modules must have loaded; at least one receipt file must be loaded, every
    loaded copy must be one the receipt places, and no library of the runtime
    family may come from anywhere else, such as ``System32``. Paths compare
    as Windows compares them: separator- and case-insensitive, and without
    the Win32 file namespace prefix (``\\\\?\\C:\\...``, ``\\\\?\\UNC\\...``),
    which names the same file: Node lists a native module and the runtime
    it pulled in with that prefix, its own program without it.
    """
    shared = report.get("sharedObjects") if type(report) is dict else None
    intake._require(type(shared) is list and all(type(item) is str for item in shared),
                    "the runtime probe gave no list of loaded libraries")
    for key, label in (("libsql", "@libsql/win32-x64-msvc"), ("astGrep", "@ast-grep/napi")):
        intake._require(report.get(key) is True,
                        f"the agent's native module {label} did not load: "
                        f"{str(report.get(key + 'Error'))[:160]}")

    def norm(value):
        text = str(value).replace("\\", "/").casefold()
        if text.startswith("//?/unc/"):
            text = "//" + text[len("//?/unc/"):]
        elif text.startswith("//?/"):
            text = text[len("//?/"):]
        return text.rstrip("/")

    root = norm(agent_root)
    targets, names = {}, set()
    for file in receipt["files"]:
        names.add(file["name"].casefold())
        for target in file["targets"]:
            within = target.removeprefix(VC_PREFIX)
            targets[root + "/" + norm(within)] = within
    family = [item for item in shared
              if VC_FAMILY.fullmatch(norm(item).rsplit("/", 1)[-1])]
    outside = [item for item in family if not norm(item).startswith(root + "/")]
    intake._require(not outside, "Visual C++ runtime libraries were loaded from "
                                 f"outside the agent folder: {outside}")
    loaded = [item for item in family if norm(item).rsplit("/", 1)[-1] in names]
    intake._require(bool(loaded), f"no {receipt['files'][0]['name']} was loaded "
                                  "from the agent folder")
    misplaced = [item for item in family if norm(item) not in targets]
    intake._require(not misplaced, f"the agent loaded {misplaced}, not where the "
                                   "receipt places it")
    return {"status": "PASS", "loaded": sorted({targets[norm(item)] for item in loaded})}


def _same_files(root, inventory):
    """Require a tree to hold exactly its inventory (modes too, except on Windows)."""
    try:
        rows = _inventory(root)
    except Refused:
        rows = None

    def files(values):
        return [(row["path"], row["size"], row["sha256"]) for row in values]

    intake._require(rows is not None and files(rows) == files(inventory)
                    and (os.name == "nt" or rows == inventory),
                    "agent tree differs from its build")


def _disposable(root, scratch, name="mastra-agent"):
    """Copy the agent to ``scratch/name``; without a name, to ``scratch`` itself."""
    copy = scratch / name if name else scratch
    if name:
        scratch.mkdir()
    try:
        shutil.copytree(root, copy, symlinks=True)
    except (OSError, shutil.Error):
        raise Refused("agent smoke copy cannot be made") from None
    return copy


def windows_smoke(agent: AgentBuild, source: Path, work: Path, *,
                  tools: ToolLock, runner=subprocess_runner,
                  host: str | None = None, environ=None) -> AgentBuild:
    """Smoke the Windows agent on a Windows x64 runner; return it with the result.

    Runs the candidate's ``agent-smoke.mjs`` with the agent's own Node on a
    disposable copy, then ``VC_RUNTIME_PROBE`` on a second copy, and requires
    ``check_vc_runtime_loaded`` to pass for it. The agent tree must be its
    build before and after, and its receipt the candidate's. Every runtime
    file the probe loaded is then measured where it was loaded from and must
    be the bytes ``tools`` pins (``_vc_plan``): the recorded digest is that
    measurement, not the receipt's statement. Everything is written to the
    new directory ``work``.
    """
    host = host_target() if host is None else host
    intake._require(host == WINDOWS_TARGET,
                    "the Windows agent smoke runs on a Windows x64 host only")
    intake._require(type(agent) is AgentBuild and agent.target == WINDOWS_TARGET,
                    "the Windows smoke needs the Windows agent build")
    intake._require(isinstance(source, Path) and source.is_absolute()
                    and source.is_dir() and not source.is_symlink(),
                    "candidate source tree is missing")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "smoke work directory must be absolute")
    intake._require(type(tools) is ToolLock, "invalid tool lock")
    script = _source_file(source, SCRIPTS / "agent-smoke.mjs")
    plan = _vc_plan(source, tools)
    raw = plan["receipt"]
    pins = {within: file for file in plan["files"] for within in file["targets"]}
    _same_files(agent.root, agent.inventory)
    rows = {row["path"]: row for row in agent.inventory}
    intake._require(rows.get("vc-runtime-receipt.json", {}).get("sha256")
                    == intake._sha(raw),
                    "the agent's Visual C++ runtime receipt is not the candidate's")
    receipt = intake._json(raw, "Visual C++ runtime receipt")
    intake._require(type(receipt) is dict and type(receipt.get("files")) is list
                    and bool(receipt["files"]), "invalid Visual C++ runtime receipt")
    _new_directory(work)
    logs = work / "logs"
    logs.mkdir()
    env = _windows_environment(work, os.environ if environ is None else environ)

    def run(name, argv, cwd, timeout):
        log = logs / f"{name}.log"
        return runner([str(part) for part in argv], env=dict(env), cwd=cwd, log=log,
                      timeout=timeout), log

    copy = _disposable(agent.root, work / "smoke")
    code, log = run("smoke", [copy / "node.exe", script, copy], work / "smoke",
                    SMOKE_TIMEOUT)
    summary = _last_json(log)
    intake._require(code == 0 and summary is not None
                    and summary.get("summary") == "all passed", "agent smoke failed")
    probe = work / "vc-runtime-probe.cjs"
    probe.write_text(VC_RUNTIME_PROBE, encoding="utf-8")
    # A short root keeps the deepest node_modules paths as short as the work
    # folder allows; Windows' classic path limit is 260 characters.
    copy = _disposable(agent.root, work / "p", name=None)
    code, probe_log = run("vc-runtime-probe", [copy / "node.exe", probe, copy], copy,
                          PROBE_TIMEOUT)
    report = _last_json(probe_log)
    intake._require(code == 0 and report is not None, "the runtime probe failed")
    loaded = check_vc_runtime_loaded(report, str(copy), receipt)
    # The bytes Windows loaded, measured where it loaded them from.
    digests = set()
    for within in loaded["loaded"]:
        pin = pins.get(within)
        try:
            size, digest = _file_digest(copy.joinpath(*within.split("/")), MAX_TOOL_BYTES)
        except (OSError, Refused):
            size = digest = None
        intake._require(
            pin is not None and digest == pin["sha256"] and pin["bytes"] in (None, size),
            f"the Visual C++ runtime loaded from {within!r} is not the tool lock's")
        digests.add(digest)
    intake._require(len(digests) == 1, "the agent loaded different Visual C++ runtimes")
    _same_files(agent.root, agent.inventory)
    return replace(agent, smoke={
        "status": "PASS", "summary": summary, **_log_record(log),
        "vcRuntime": {**loaded, "sha256": digests.pop(), **_log_record(probe_log)}})
