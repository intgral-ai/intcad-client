"""Offline snapshot primitives and the unwired restore/save helper.

The protected desktop workflow deliberately does not invoke this helper from
``build``, ``windows``, or ``macos``: those jobs execute candidate build
scripts, and a same-job OIDC/restore/save path is not approved. The offline
provisioning, extraction, and snapshot code below stays reusable for an
independently reviewed wiring in separate trusted jobs.

When that wiring exists, ``restore`` provisions the pinned official sccache
asset, assumes the Client cache role through GitHub OIDC, downloads one
bounded snapshot object with the AWS CLI, and extracts it into a fresh local
sccache directory. ``save`` re-assumes the role, writes one bounded tar.gz
snapshot, and uploads it with a single PutObject. Credentials live only in
this process and in the AWS CLI child environment; they are never written to
a file, ``GITHUB_ENV``, ``GITHUB_OUTPUT``, or argv, and no process outlives
either step.

The build itself uses only local disk. On Linux the compiler and the sccache
daemon both run inside the existing bwrap sandbox with the cache directory as
a writable bind. The sccache socket is created inside the sandbox's own tmpfs;
no host socket is mounted and no network access is needed. The role trusts the
protected ``main`` branch, not a specific workflow file.

Snapshot extraction and creation are bounded by both their byte budgets and a
wall-clock limit so a blocked or pathological archive cannot consume the whole
job budget.
"""

from __future__ import annotations

import base64
from dataclasses import dataclass
from hashlib import sha256
import http.client
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import ssl
import stat
import subprocess
import tarfile
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.parse import parse_qsl, urlencode, urlsplit, urlunsplit
from urllib.request import (
    HTTPRedirectHandler,
    HTTPSHandler,
    ProxyHandler,
    Request,
    build_opener,
)
from xml.etree import ElementTree
import zipfile

VERSION = "0.18.0"
MAX_ARCHIVE_BYTES = 64 * 1024 * 1024
MAX_BINARY_BYTES = 128 * 1024 * 1024
MAX_PROBE_BYTES = 4096
MAX_OIDC_BYTES = 32 * 1024
MAX_STS_BYTES = 64 * 1024
MAX_AWS_OUTPUT_BYTES = 64 * 1024
MAX_SNAPSHOT_MEMBERS = 250_000
MAX_MEMBER_BYTES = 2 * 1024 * 1024 * 1024
MAX_SNAPSHOT_BYTES = 3 * 1024 * 1024 * 1024
CACHE_SIZE = "2G"
CACHE_SIZE_BYTES = 2 * 1024 * 1024 * 1024
MAX_CACHE_BYTES = CACHE_SIZE_BYTES + 256 * 1024 * 1024
TIMEOUT_SECONDS = 30
TRANSFER_TIMEOUT_SECONDS = 600
SNAPSHOT_WALL_SECONDS = 600

BUCKET = "intgral-intcad-ci-cache-568714296605-eu-west-2"
REGION = "eu-west-2"
ROLE = "arn:aws:iam::568714296605:role/IntCAD-Client-CI-Cache"
ROLE_DURATION = 3600
STS_ENDPOINT = "https://sts.eu-west-2.amazonaws.com/"
AUDIENCE = "sts.amazonaws.com"
REPOSITORY = "intgral-ai/intcad-client"
SUBJECT = "repo:intgral-ai@317688259/intcad-client@1472230509:ref:refs/heads/main"
WORKFLOW_REF = "intgral-ai/intcad-client/.github/workflows/desktop-build.yml@refs/heads/main"
CALLER_WORKFLOW_REF = "intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main"
ALLOWED_WORKFLOW_REFS = (WORKFLOW_REF, CALLER_WORKFLOW_REF)
REPOSITORY_ID = "1472230509"
MAIN_REF = "refs/heads/main"
EVENTS = ("workflow_dispatch", "workflow_call")
FALLBACK_LINE = (
    "INTCAD_SCCACHE_FALLBACK sccache 0.18.0 cache unavailable; "
    "building without compiler cache"
)
SNAPSHOT_FALLBACK_LINE = (
    "INTCAD_SCCACHE_FALLBACK snapshot restore failed; "
    "continuing with an empty local cache"
)
SAVE_FALLBACK_LINE = (
    "INTCAD_SCCACHE_FALLBACK snapshot save skipped; this build stays local-only"
)
CLIENT_KEYS = (
    "RUSTC_WRAPPER",
    "SCCACHE_DIR",
    "SCCACHE_CACHE_SIZE",
    "SCCACHE_IGNORE_SERVER_IO_ERROR",
)
SWITCHES = {
    "linux-x64": "INTCAD_DESKTOP_CACHE_LINUX",
    "windows-x64": "INTCAD_DESKTOP_CACHE_WINDOWS",
    "macos-arm64": "INTCAD_DESKTOP_CACHE_MACOS",
}
_CREDENTIAL_KEYS = ("AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN")
_SAFE_ENV_KEYS = (
    "PATH", "SYSTEMROOT", "WINDIR", "TEMP", "TMP", "TMPDIR", "HOME", "USERPROFILE",
)
_SHA256 = re.compile(r"[0-9a-f]{64}")
_DECIMAL = re.compile(r"[1-9][0-9]{0,19}")
_WINDOWS_RESERVED_NAMES = frozenset(
    ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"]
    + [f"COM{number}" for number in range(1, 10)]
    + [f"LPT{number}" for number in range(1, 10)]
)
_SHA40 = re.compile(r"[0-9a-f]{40}")
_PRINTABLE = re.compile(r"[\x21-\x7e]{1,4096}")
_OIDC_HOST = re.compile(
    r"(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)*actions\.githubusercontent\.com",
    re.ASCII,
)
_CONTENT_RANGE = re.compile(r"bytes 0-([0-9]{1,20})/([0-9]{1,20})")
AWS_CLI = "aws"


@dataclass(frozen=True)
class Asset:
    url: str
    archive_sha256: str
    member: str
    kind: str


_BASE = "https://github.com/mozilla/sccache/releases/download/v0.18.0/"
ASSETS = {
    "linux-x64": Asset(
        _BASE + "sccache-v0.18.0-x86_64-unknown-linux-musl.tar.gz",
        "45f1447fbe231e3037bde351ef70677dd212216c8d62ae7ca409fecc4d6acc89",
        "sccache-v0.18.0-x86_64-unknown-linux-musl/sccache",
        "tar.gz",
    ),
    "windows-x64": Asset(
        _BASE + "sccache-v0.18.0-x86_64-pc-windows-msvc.zip",
        "dc8513133bccbd4b799c9326e541f22673c5bb0e3c85700212a6a567895d3f55",
        "sccache-v0.18.0-x86_64-pc-windows-msvc/sccache.exe",
        "zip",
    ),
    "macos-arm64": Asset(
        _BASE + "sccache-v0.18.0-aarch64-apple-darwin.tar.gz",
        "308184519b646f5125289e8515b36f6ca65a13a041923994aebe702348674e8e",
        "sccache-v0.18.0-aarch64-apple-darwin/sccache",
        "tar.gz",
    ),
}
SNAPSHOT_ROOT = "client-private/d2/sccache/release-v1/"
SNAPSHOTS = {
    platform: f"{SNAPSHOT_ROOT}{platform}/snapshot.tar.gz" for platform in ASSETS
}


class CacheError(ValueError):
    """The pinned cache could not be provisioned, restored, or saved safely."""


def _require(condition, message="sccache cache unavailable"):
    if not condition:
        raise CacheError(message)


def _approved_download_url(url):
    try:
        target = urlsplit(url)
        port = target.port
    except ValueError:
        return False
    return (
        target.scheme == "https"
        and port in (None, 443)
        and target.username is None
        and target.password is None
        and bool(target.hostname)
        and not target.fragment
    )


class _HttpsRedirect(HTTPRedirectHandler):
    """Follow only credential-free HTTPS redirects; the archive digest is the pin."""

    def redirect_request(self, request, fp, code, msg, headers, newurl):
        _require(_approved_download_url(newurl))
        return Request(newurl, headers={
            "Accept": "application/octet-stream",
            "User-Agent": "intcad-client-sccache-provisioner",
        })


class _NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *_args, **_kwargs):
        return None


def _read_bounded(response, limit):
    raw = response.read(limit + 1)
    _require(type(raw) is bytes and 0 < len(raw) <= limit)
    return raw


def download_archive(platform, opener=None):
    """Return the exact public release archive without any credential."""
    asset = ASSETS.get(platform)
    _require(asset is not None)
    if opener is None:
        opener = build_opener(ProxyHandler({}), _HttpsRedirect())
    request = Request(asset.url, headers={
        "Accept": "application/octet-stream",
        "User-Agent": "intcad-client-sccache-provisioner",
    })
    try:
        with opener.open(request, timeout=TIMEOUT_SECONDS) as response:
            _require(response.status == 200)
            _require(_approved_download_url(response.geturl()))
            raw = _read_bounded(response, MAX_ARCHIVE_BYTES)
    except CacheError:
        raise
    except (HTTPError, URLError, http.client.HTTPException, OSError, ValueError):
        raise CacheError("sccache download failed") from None
    _require(sha256(raw).hexdigest() == asset.archive_sha256, "wrong sccache archive digest")
    return raw


def _windows_name_is_unsafe(part):
    # Windows resolves a device name even with an extension (CON.txt) and
    # silently strips trailing dots/spaces, so a snapshot must not contain one.
    if part.endswith((".", " ")):
        return True
    return part.split(".", 1)[0].upper() in _WINDOWS_RESERVED_NAMES


def _safe_member_name(name):
    if type(name) is not str or not name or "\\" in name or "\x00" in name:
        raise CacheError("invalid sccache member")
    _require(not name.startswith("/"), "unsafe sccache member")
    parts = name.split("/")
    _require(
        all(part not in ("", ".", "..") for part in parts)
        and all(":" not in part for part in parts)
        and not any(_windows_name_is_unsafe(part) for part in parts),
        "unsafe sccache member",
    )
    relative = PurePosixPath(name)
    _require(relative.parts and not relative.is_absolute(), "unsafe sccache member")


def _archive_root(asset):
    return asset.member.split("/", 1)[0]


def _benign_archive_member(asset, name):
    root = _archive_root(asset)
    prefix = root + "/"
    if not name.startswith(prefix):
        return False
    base = name[len(prefix):]
    if "/" in base:
        return False
    return base == "README.md" or base.startswith("LICENSE")


def _tar_binary(raw, asset):
    found = None
    seen = set()
    root = _archive_root(asset)
    try:
        with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as archive:
            members = archive.getmembers()
            _require(0 < len(members) <= 256, "unexpected sccache archive members")
            for member in members:
                _require(not member.issym() and not member.islnk() and not member.issparse(),
                         "sccache member is a link")
                if member.isdir():
                    name = member.name[:-1] if member.name.endswith("/") else member.name
                    _require(member.size == 0, "invalid sccache directory member")
                    kind = "dir"
                elif member.isreg():
                    name = member.name
                    kind = "file"
                else:
                    raise CacheError("sccache member is not a regular file")
                _safe_member_name(name)
                _require(name.casefold() not in seen, "duplicate sccache archive member")
                seen.add(name.casefold())
                if kind == "dir":
                    _require(name == root, "unexpected sccache archive directory")
                    continue
                _require(0 <= member.size <= MAX_ARCHIVE_BYTES, "invalid sccache member size")
                if name == asset.member:
                    _require(member.size <= MAX_BINARY_BYTES, "invalid sccache binary size")
                    found = member
                else:
                    _require(_benign_archive_member(asset, name),
                             "unexpected sccache archive member")
            _require(found is not None, "missing sccache binary member")
            source = archive.extractfile(found)
            _require(source is not None)
            with source:
                content = source.read(MAX_BINARY_BYTES + 1)
            _require(0 < len(content) == found.size <= MAX_BINARY_BYTES)
    except CacheError:
        raise
    except (tarfile.TarError, EOFError, OSError, ValueError, UnicodeError):
        raise CacheError("invalid sccache archive") from None
    return content


def _zip_binary(raw, asset):
    found = None
    seen = set()
    root = _archive_root(asset)
    try:
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            members = archive.infolist()
            _require(0 < len(members) <= 256, "unexpected sccache archive members")
            for member in members:
                _require(not member.flag_bits & 1, "encrypted sccache member")
                mode = member.external_attr >> 16
                file_type = stat.S_IFMT(mode)
                _require(file_type not in (stat.S_IFLNK, stat.S_IFCHR, stat.S_IFBLK,
                                           stat.S_IFIFO, stat.S_IFSOCK),
                         "sccache member is a link or special file")
                if member.is_dir():
                    name = member.filename[:-1] if member.filename.endswith("/") else member.filename
                    _require(file_type in (0, stat.S_IFDIR) and member.file_size == 0,
                             "invalid sccache directory member")
                    kind = "dir"
                else:
                    name = member.filename
                    _require(file_type in (0, stat.S_IFREG),
                             "sccache member is not a regular file")
                    kind = "file"
                _safe_member_name(name)
                _require(name.casefold() not in seen, "duplicate sccache archive member")
                seen.add(name.casefold())
                if kind == "dir":
                    _require(name == root, "unexpected sccache archive directory")
                    continue
                _require(0 <= member.file_size <= MAX_ARCHIVE_BYTES, "invalid sccache member size")
                if name == asset.member:
                    _require(member.file_size <= MAX_BINARY_BYTES, "invalid sccache binary size")
                    found = member
                else:
                    _require(_benign_archive_member(asset, name),
                             "unexpected sccache archive member")
            _require(found is not None, "missing sccache binary member")
            content = archive.read(found)
            _require(0 < len(content) == found.file_size <= MAX_BINARY_BYTES)
    except CacheError:
        raise
    except (zipfile.BadZipFile, EOFError, OSError, ValueError, UnicodeError):
        raise CacheError("invalid sccache archive") from None
    return content


def _archive_member(raw, platform):
    _require(platform in ASSETS)
    asset = ASSETS[platform]
    if asset.kind == "zip":
        return _zip_binary(raw, asset)
    return _tar_binary(raw, asset)


def _safe_environment():
    return {key: os.environ[key] for key in _SAFE_ENV_KEYS if key in os.environ}


def verify_version(path):
    """Require an existing wrapper to report exactly sccache 0.18.0."""
    _probe_version(Path(path))


def _probe_version(path):
    try:
        result = subprocess.run(
            [str(path), "--version"], cwd=path.parent, env=_safe_environment(),
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            timeout=TIMEOUT_SECONDS, check=False,
        )
    except (OSError, subprocess.SubprocessError):
        raise CacheError("sccache version probe failed") from None
    output = result.stdout
    _require(
        result.returncode == 0
        and 0 < len(output) <= MAX_PROBE_BYTES
        and output.decode("utf-8", "replace").strip() == f"sccache {VERSION}",
        "wrong sccache version",
    )


def provision_archive(raw, root, platform, *, archive_sha256=None, version_probe=None):
    """Verify one exact member and write it into a new private directory."""
    _require(platform in ASSETS)
    _require(type(raw) is bytes and 0 < len(raw) <= MAX_ARCHIVE_BYTES)
    expected_digest = ASSETS[platform].archive_sha256 if archive_sha256 is None else archive_sha256
    _require(type(expected_digest) is str and _SHA256.fullmatch(expected_digest) is not None)
    # Verify the complete archive before any parser sees it.
    _require(sha256(raw).hexdigest() == expected_digest, "wrong sccache archive digest")
    content = _archive_member(raw, platform)
    path = Path(root)
    _require(path.is_absolute() and not path.is_symlink())
    if os.path.lexists(path):
        _require(path.is_dir() and not path.is_symlink() and not any(path.iterdir()),
                 "sccache target is not a new private directory")
    else:
        path.mkdir(mode=0o700)
    try:
        path.chmod(0o700)
        binary = path / ("sccache.exe" if platform == "windows-x64" else "sccache")
        descriptor = os.open(binary, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o700)
        try:
            if os.name == "posix":
                os.fchmod(descriptor, 0o700)
            with os.fdopen(descriptor, "wb") as output:
                descriptor = None
                output.write(content)
        finally:
            if descriptor is not None:
                os.close(descriptor)
        info = binary.lstat()
        _require(stat.S_ISREG(info.st_mode) and info.st_size == len(content))
        _require(sha256(binary.read_bytes()).hexdigest() == sha256(content).hexdigest())
        probe = _probe_version if version_probe is None else version_probe
        probe(binary)
        return binary
    except Exception:
        shutil.rmtree(path, ignore_errors=True)
        raise


def provision(platform, parent):
    """Download, verify, and extract one platform binary under ``parent``."""
    _require(platform in ASSETS)
    root = Path(tempfile.mkdtemp(prefix=f"intcad-sccache-{platform}-", dir=parent))
    try:
        return provision_archive(download_archive(platform), root, platform)
    except Exception:
        shutil.rmtree(root, ignore_errors=True)
        raise


def _new_cache_directory(platform, runner_temp):
    root = Path(tempfile.mkdtemp(prefix=f"intcad-sccache-cache-{platform}-", dir=runner_temp))
    root.chmod(0o711)
    cache = root / "cache"
    cache.mkdir(mode=0o700)
    # The unprivileged bwrap user must read and write the Linux cache bind.
    cache.chmod(0o777 if platform == "linux-x64" else 0o700)
    return cache


def _empty_directory(path):
    path = Path(path)
    _require(path.is_dir() and not path.is_symlink())
    for child in path.iterdir():
        if child.is_symlink() or child.is_file():
            child.unlink()
        else:
            shutil.rmtree(child)
    _require(not any(path.iterdir()))


def _client_environment(platform, wrapper, cache):
    _require(platform in ASSETS)
    wrapper, cache = Path(wrapper), Path(cache)
    _require(wrapper.is_absolute() and cache.is_absolute())
    _require(wrapper.is_file() and not wrapper.is_symlink() and cache.is_dir()
             and not cache.is_symlink())
    return {
        "RUSTC_WRAPPER": str(wrapper),
        "SCCACHE_DIR": str(cache),
        "SCCACHE_CACHE_SIZE": CACHE_SIZE,
        "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
    }


def _snapshot_parts(name):
    _safe_member_name(name)
    return name.split("/")


def _snapshot_deadline():
    started = time.monotonic()

    def check():
        _require(time.monotonic() - started <= SNAPSHOT_WALL_SECONDS,
                 "snapshot operation exceeded its wall-clock limit")

    return check


def _validate_snapshot_member(member):
    _require(not member.issym() and not member.islnk() and not member.issparse(),
             "snapshot member is a link")
    if member.isdir():
        _require(member.size == 0, "invalid snapshot directory member")
        return "dir"
    _require(member.isreg(), "snapshot member is not a regular file")
    _require(0 <= member.size <= MAX_MEMBER_BYTES, "snapshot member size outside limit")
    return "file"


def _snapshot_members(archive, check):
    members = []
    for member in archive:
        check()
        members.append(member)
        _require(len(members) <= MAX_SNAPSHOT_MEMBERS,
                 "snapshot member count outside limit")
    _require(members, "snapshot has no members")
    return members


def _snapshot_paths(members, check):
    seen, directories, files, total = set(), set(), {}, 0
    for member in members:
        check()
        name = member.name
        kind = _validate_snapshot_member(member)
        _snapshot_parts(name)
        _require(name.casefold() not in seen, "duplicate snapshot member")
        seen.add(name.casefold())
        if kind == "dir":
            directories.add(name)
            continue
        total += member.size
        _require(total <= MAX_CACHE_BYTES, "snapshot expands beyond the cache budget")
        files[name] = member
    for name in files:
        check()
        parts = name.split("/")
        for parent in ("/".join(parts[:index]) for index in range(1, len(parts))):
            _require(parent not in files, "snapshot file is used as a directory")
    return directories, files


def _extract_snapshot_archive(archive, cache, check):
    directories, files = _snapshot_paths(_snapshot_members(archive, check), check)
    directory_mode = 0o777 if cache.stat().st_mode & 0o002 else 0o700
    file_mode = 0o666 if directory_mode == 0o777 else 0o600
    for name in sorted(directories, key=lambda value: value.count("/")):
        check()
        path = cache.joinpath(*_snapshot_parts(name))
        path.mkdir(mode=directory_mode, parents=True, exist_ok=True)
        _require(path.is_dir() and not path.is_symlink())
    for name, member in sorted(files.items()):
        check()
        path = cache.joinpath(*_snapshot_parts(name))
        path.parent.mkdir(mode=directory_mode, parents=True, exist_ok=True)
        _require(path.parent.is_dir() and not path.parent.is_symlink())
        descriptor = os.open(
            path, os.O_WRONLY | os.O_CREAT | os.O_EXCL
            | getattr(os, "O_NOFOLLOW", 0), file_mode,
        )
        try:
            with os.fdopen(descriptor, "wb") as output:
                descriptor = None
                source = archive.extractfile(member)
                _require(source is not None)
                written = 0
                with source:
                    while written < member.size:
                        check()
                        chunk = source.read(min(1024 * 1024, member.size - written))
                        _require(bool(chunk), "truncated snapshot member")
                        output.write(chunk)
                        written += len(chunk)
                    _require(not source.read(1), "snapshot member has trailing bytes")
        finally:
            if descriptor is not None:
                os.close(descriptor)
        if os.name == "posix":
            path.chmod(file_mode)
    expected = directories | set(files)
    actual = set()
    for path in cache.rglob("*"):
        check()
        _require(not path.is_symlink(), "snapshot created a link")
        actual.add(path.relative_to(cache).as_posix())
    _require(actual == expected, "snapshot contains unexpected entries")


def extract_snapshot(raw, cache):
    """Extract one private cache snapshot with no links or unexpected entries."""
    _require(type(raw) is bytes and 0 < len(raw) <= MAX_SNAPSHOT_BYTES,
             "snapshot size outside limit")
    cache = Path(cache)
    _require(cache.is_absolute() and cache.is_dir() and not cache.is_symlink())
    _require(not any(cache.iterdir()), "cache directory is not empty")
    check = _snapshot_deadline()
    try:
        with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as archive:
            _extract_snapshot_archive(archive, cache, check)
    except CacheError:
        raise
    except (tarfile.TarError, EOFError, OSError, ValueError, UnicodeError):
        raise CacheError("invalid snapshot archive") from None


def extract_snapshot_file(path, cache):
    """Stream one bounded snapshot file into an empty private cache directory."""
    path, cache = Path(path), Path(cache)
    info = path.lstat()
    _require(stat.S_ISREG(info.st_mode) and not stat.S_ISLNK(info.st_mode)
             and 0 < info.st_size <= MAX_SNAPSHOT_BYTES,
             "snapshot file is not a bounded regular file")
    _require(cache.is_absolute() and cache.is_dir() and not cache.is_symlink())
    _require(not any(cache.iterdir()), "cache directory is not empty")
    check = _snapshot_deadline()
    try:
        with tarfile.open(path, mode="r:gz") as archive:
            _extract_snapshot_archive(archive, cache, check)
    except CacheError:
        raise
    except (tarfile.TarError, EOFError, OSError, ValueError, UnicodeError):
        raise CacheError("invalid snapshot archive") from None


class _BoundedWriter:
    def __init__(self, stream, limit):
        self._stream = stream
        self._limit = limit
        self.bytes = 0

    def write(self, data):
        if self.bytes + len(data) > self._limit:
            raise CacheError("snapshot exceeds its byte budget")
        self.bytes += len(data)
        return self._stream.write(data)

    def __getattr__(self, name):
        return getattr(self._stream, name)


class _CheckedReader:
    """Check the wall clock whenever tarfile pulls another source block."""

    def __init__(self, stream, check):
        self._stream = stream
        self._check = check

    def read(self, size=-1):
        self._check()
        return self._stream.read(size)

    def __getattr__(self, name):
        return getattr(self._stream, name)


def _cache_entries(cache, check):
    cache = Path(cache)
    _require(cache.is_absolute() and cache.is_dir() and not cache.is_symlink())
    entries, total = [], 0
    for path in sorted(cache.rglob("*")):
        check()
        relative = path.relative_to(cache).as_posix()
        _snapshot_parts(relative)
        info = path.lstat()
        _require(not stat.S_ISLNK(info.st_mode), "cache contains a link")
        if stat.S_ISDIR(info.st_mode):
            entries.append((relative, "dir", 0))
        elif stat.S_ISREG(info.st_mode):
            _require(0 <= info.st_size <= MAX_MEMBER_BYTES, "cache member size outside limit")
            total += info.st_size
            _require(total <= MAX_CACHE_BYTES, "cache exceeds its byte budget")
            entries.append((relative, "file", info.st_size))
        else:
            raise CacheError("cache contains a special file")
        _require(len(entries) <= MAX_SNAPSHOT_MEMBERS, "cache member count outside limit")
    return entries


def create_snapshot(cache, parent):
    """Write one bounded tar.gz snapshot of the local cache directory."""
    cache, parent = Path(cache), Path(parent)
    _require(cache.is_absolute() and cache.is_dir() and not cache.is_symlink())
    _require(parent.is_absolute() and parent.is_dir() and not parent.is_symlink())
    check = _snapshot_deadline()
    entries = _cache_entries(cache, check)
    _require(any(kind == "file" for _, kind, _ in entries), "cache is empty")
    root = Path(tempfile.mkdtemp(prefix="intcad-sccache-snapshot-", dir=parent))
    destination = root / "snapshot.tar.gz"
    try:
        descriptor = os.open(destination, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(descriptor, "wb") as stream:
            writer = _BoundedWriter(stream, MAX_SNAPSHOT_BYTES)
            with tarfile.open(fileobj=writer, mode="w:gz",
                              format=tarfile.USTAR_FORMAT) as archive:
                for relative, kind, size in entries:
                    check()
                    info = tarfile.TarInfo(relative + ("/" if kind == "dir" else ""))
                    info.mode = 0o755 if kind == "dir" else 0o600
                    info.uid = info.gid = 0
                    info.uname = info.gname = ""
                    info.mtime = 0
                    if kind == "dir":
                        info.type = tarfile.DIRTYPE
                        archive.addfile(info)
                    else:
                        info.size = size
                        with (cache / relative).open("rb") as source:
                            archive.addfile(info, _CheckedReader(source, check))
        info = destination.lstat()
        _require(stat.S_ISREG(info.st_mode) and 0 < info.st_size <= MAX_SNAPSHOT_BYTES,
                 "snapshot file is not a bounded regular file")
        return destination
    except Exception:
        shutil.rmtree(root, ignore_errors=True)
        raise


def _oidc_request(environ):
    endpoint = environ.get("ACTIONS_ID_TOKEN_REQUEST_URL")
    bearer = environ.get("ACTIONS_ID_TOKEN_REQUEST_TOKEN")
    _require(type(endpoint) is str and 1 <= len(endpoint) <= 8192
             and endpoint.startswith("https://")
             and not any(char in endpoint for char in "#\\;")
             and re.search(r"%(?![0-9a-fA-F]{2})", endpoint) is None)
    _require(type(bearer) is str and _PRINTABLE.fullmatch(bearer))
    parts = urlsplit(endpoint)
    _require(len(parts.netloc) <= 253 and _OIDC_HOST.fullmatch(parts.netloc)
             and parts.path.startswith("/") and not parts.fragment)
    query = parse_qsl(parts.query, keep_blank_values=True, strict_parsing=True, errors="strict")
    _require(all(name and name.lower() != "audience" for name, _ in query))
    separator = "&" if parts.query else ""
    url = urlunsplit(parts._replace(query=f"{parts.query}{separator}audience={AUDIENCE}"))
    request = Request(url, headers={"Accept": "application/json"}, method="GET")
    request.add_unredirected_header("Authorization", f"Bearer {bearer}")
    return request


def _json_unique(raw):
    def unique(pairs):
        value = dict(pairs)
        if len(value) != len(pairs):
            raise ValueError
        return value

    def reject_constant(_value):
        raise ValueError

    value = json.loads(
        raw.decode("utf-8"), object_pairs_hook=unique, parse_constant=reject_constant,
    )
    _require(type(value) is dict)
    return value


def _https_opener():
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    context.load_default_certs()
    return build_opener(ProxyHandler({}), _NoRedirect(), HTTPSHandler(context=context))


def _validate_claims(claims, environ):
    run_id = environ.get("GITHUB_RUN_ID")
    sha = environ.get("GITHUB_SHA")
    actor = environ.get("GITHUB_ACTOR_ID")
    attempt = environ.get("GITHUB_RUN_ATTEMPT")
    _require(_DECIMAL.fullmatch(run_id or "") is not None
             and _SHA40.fullmatch(sha or "") is not None
             and _DECIMAL.fullmatch(actor or "") is not None
             and attempt == "1")
    workflow_ref = claims.get("workflow_ref")
    _require(workflow_ref in ALLOWED_WORKFLOW_REFS, "unexpected workflow_ref claim")
    # A direct workflow_dispatch may omit job_workflow_ref; the reviewed pilot
    # treats an absent claim as the workflow_ref. The role itself trusts the
    # protected main branch, not one workflow file.
    job_workflow_ref = claims.get("job_workflow_ref", workflow_ref)
    _require(job_workflow_ref in ALLOWED_WORKFLOW_REFS, "unexpected job_workflow_ref claim")
    expected = {
        "iss": "https://token.actions.githubusercontent.com",
        "aud": AUDIENCE,
        "sub": SUBJECT,
        "repository": REPOSITORY,
        "repository_id": REPOSITORY_ID,
        "ref": MAIN_REF,
        "sha": sha,
        "run_id": run_id,
        "run_attempt": attempt,
        "actor_id": actor,
    }
    _require(
        "environment" not in claims
        and all(claims.get(name) == value for name, value in expected.items())
        and claims.get("ref_protected") is True
        and claims.get("event_name") in EVENTS,
        "GitHub OIDC claims do not match the protected Client run",
    )


def _oidc_token(request, environ):
    opener = _https_opener()
    try:
        with opener.open(request, timeout=TIMEOUT_SECONDS) as response:
            _require(response.status == 200)
            record = _json_unique(_read_bounded(response, MAX_OIDC_BYTES))
    except CacheError:
        raise
    except (HTTPError, URLError, http.client.HTTPException, OSError, ValueError):
        raise CacheError("GitHub OIDC token unavailable") from None
    token = record.get("value")
    _require(type(token) is str and re.fullmatch(
        r"[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+", token,
    ) is not None)
    segments = []
    for segment in token.split("."):
        raw = base64.urlsafe_b64decode(segment + "=" * (-len(segment) % 4))
        _require(base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=") == segment)
        segments.append(raw)
    claims = _json_unique(segments[1])
    _validate_claims(claims, environ)
    return token


def _sts_credentials(token, environ, platform):
    run_id = environ["GITHUB_RUN_ID"]
    attempt = environ["GITHUB_RUN_ATTEMPT"]
    session_name = f"intcad-desktop-cache-{platform}-{run_id}-{attempt}"
    _require(re.fullmatch(r"[\w+=,.@-]{2,64}", session_name) is not None)
    body = urlencode({
        "Action": "AssumeRoleWithWebIdentity",
        "Version": "2011-06-15",
        "RoleArn": ROLE,
        "RoleSessionName": session_name,
        "WebIdentityToken": token,
        "DurationSeconds": str(ROLE_DURATION),
    }).encode("ascii")
    request = Request(
        STS_ENDPOINT, method="POST", data=body,
        headers={"Content-Type": "application/x-www-form-urlencoded; charset=utf-8"},
    )
    opener = _https_opener()
    try:
        with opener.open(request, timeout=TIMEOUT_SECONDS) as response:
            _require(response.status == 200)
            raw = _read_bounded(response, MAX_STS_BYTES)
    except CacheError:
        raise
    except (HTTPError, URLError, http.client.HTTPException, OSError, ValueError):
        raise CacheError("AWS role assumption failed") from None
    _require(b"<!DOCTYPE" not in raw and b"<!ENTITY" not in raw)
    try:
        root = ElementTree.fromstring(raw)
    except ElementTree.ParseError:
        raise CacheError("invalid AWS role response") from None
    credentials = [element for element in root.iter()
                   if element.tag.rsplit("}", 1)[-1] == "Credentials"]
    _require(len(credentials) == 1)
    fields = {}
    for element in credentials[0]:
        name = element.tag.rsplit("}", 1)[-1]
        if name in ("AccessKeyId", "SecretAccessKey", "SessionToken"):
            _require(len(element) == 0 and type(element.text) is str
                     and _PRINTABLE.fullmatch(element.text) is not None)
            fields[name] = element.text
    _require(set(fields) == {"AccessKeyId", "SecretAccessKey", "SessionToken"})
    return {
        "AWS_ACCESS_KEY_ID": fields["AccessKeyId"],
        "AWS_SECRET_ACCESS_KEY": fields["SecretAccessKey"],
        "AWS_SESSION_TOKEN": fields["SessionToken"],
    }


def _exchange_session(environ, platform):
    request = _oidc_request(environ)
    return _sts_credentials(_oidc_token(request, environ), environ, platform)


def _aws_environment(credentials):
    _require(set(credentials) == set(_CREDENTIAL_KEYS))
    _require(all(_PRINTABLE.fullmatch(value) for value in credentials.values()))
    return _safe_environment() | {
        "AWS_ACCESS_KEY_ID": credentials["AWS_ACCESS_KEY_ID"],
        "AWS_SECRET_ACCESS_KEY": credentials["AWS_SECRET_ACCESS_KEY"],
        "AWS_SESSION_TOKEN": credentials["AWS_SESSION_TOKEN"],
        "AWS_REGION": REGION,
        "AWS_DEFAULT_REGION": REGION,
        "AWS_CONFIG_FILE": os.devnull,
        "AWS_SHARED_CREDENTIALS_FILE": os.devnull,
        "AWS_EC2_METADATA_DISABLED": "true",
    }


def _aws(arguments, credentials, *, timeout):
    try:
        result = subprocess.run(
            [AWS_CLI, *arguments], env=_aws_environment(credentials),
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            timeout=timeout, check=False,
        )
    except (OSError, subprocess.SubprocessError):
        raise CacheError("AWS CLI invocation failed") from None
    _require(0 < len(result.stdout) <= MAX_AWS_OUTPUT_BYTES
             and len(result.stderr) <= MAX_AWS_OUTPUT_BYTES,
             "AWS CLI output outside limit")
    _require(result.returncode == 0, "AWS CLI command failed")
    return result.stdout


def download_snapshot(platform, destination, credentials):
    """Download exactly one bounded snapshot object through the AWS CLI."""
    _require(platform in SNAPSHOTS)
    destination = Path(destination)
    _require(destination.is_absolute() and destination.parent.is_dir()
             and not os.path.lexists(destination))
    try:
        output = _aws(
            (
                "s3api", "get-object", "--bucket", BUCKET, "--key", SNAPSHOTS[platform],
                "--range", f"bytes=0-{MAX_SNAPSHOT_BYTES - 1}", str(destination),
            ),
            credentials, timeout=TRANSFER_TIMEOUT_SECONDS,
        )
        payload = _json_unique(output)
        content_range = payload.get("ContentRange")
        if content_range is not None:
            match = _CONTENT_RANGE.fullmatch(content_range)
            _require(match is not None, "invalid snapshot content range")
            expected = int(match.group(1)) + 1
            _require(int(match.group(2)) <= MAX_SNAPSHOT_BYTES,
                     "snapshot object exceeds its byte budget")
        else:
            expected = payload.get("ContentLength")
        _require(type(expected) is int and 0 < expected <= MAX_SNAPSHOT_BYTES,
                 "invalid snapshot content length")
        info = destination.lstat()
        _require(stat.S_ISREG(info.st_mode) and not stat.S_ISLNK(info.st_mode)
                 and info.st_size == expected, "snapshot download is not a complete file")
        return destination
    except Exception:
        if os.path.lexists(destination):
            destination.unlink()
        raise


def upload_snapshot(snapshot, platform, credentials):
    """Upload one bounded snapshot object with a single PutObject."""
    _require(platform in SNAPSHOTS)
    snapshot = Path(snapshot)
    info = snapshot.lstat()
    _require(stat.S_ISREG(info.st_mode) and not stat.S_ISLNK(info.st_mode)
             and 0 < info.st_size <= MAX_SNAPSHOT_BYTES, "invalid snapshot file")
    output = _aws(
        (
            "s3api", "put-object", "--bucket", BUCKET, "--key", SNAPSHOTS[platform],
            "--body", str(snapshot), "--server-side-encryption", "AES256",
        ),
        credentials, timeout=TRANSFER_TIMEOUT_SECONDS,
    )
    payload = _json_unique(output)
    etag = payload.get("ETag")
    _require(type(etag) is str and bool(etag), "snapshot upload was not confirmed")


def _switch_enabled(environ, platform):
    _require(platform in SWITCHES)
    return environ.get(SWITCHES[platform]) == "true"


def _absolute_directory(value, label):
    _require(type(value) is str and os.path.isabs(value))
    path = Path(value)
    _require(path.is_dir() and not path.is_symlink(), f"invalid {label}")
    return path


def _absolute_output(value, label):
    _require(type(value) is str and os.path.isabs(value))
    path = Path(value)
    _require(not path.is_symlink() and path.parent.is_dir(), f"invalid {label}")
    return path


def _append_line(path, line):
    _require("\n" not in line and "\r" not in line)
    with path.open("a", encoding="utf-8") as output:
        print(line, file=output)


def _write_client_environment(env_file, client_env):
    _require(set(client_env) == set(CLIENT_KEYS))
    lines = []
    # Wrapper last: a partial write must leave the build unwrapped rather than
    # pointing it at a binary that the other client variables do not match.
    order = [key for key in CLIENT_KEYS if key != "RUSTC_WRAPPER"] + ["RUSTC_WRAPPER"]
    for key in order:
        value = client_env[key]
        _require(type(value) is str and value and not any(c in value for c in "\r\n\0"))
        lines.append(f"{key}={value}")
    with env_file.open("a", encoding="utf-8") as output:
        for line in lines:
            print(line, file=output)


def _fallback(output_path, line=FALLBACK_LINE):
    print(line, flush=True)
    if output_path is not None:
        try:
            _append_line(output_path, "enabled=false")
        except OSError:
            pass
    return False


def _valid_cache(environ, platform):
    cache = Path(environ.get("SCCACHE_DIR", ""))
    runner_temp = Path(environ.get("RUNNER_TEMP", ""))
    _require(cache.is_absolute() and cache.is_dir() and not cache.is_symlink()
             and cache.resolve(strict=True) == cache)
    _require(runner_temp.is_absolute() and runner_temp.is_dir()
             and not runner_temp.is_symlink()
             and cache.is_relative_to(runner_temp.resolve(strict=True)))
    _require(environ.get("SCCACHE_CACHE_SIZE") == CACHE_SIZE
             and environ.get("SCCACHE_IGNORE_SERVER_IO_ERROR") == "1")
    return cache, runner_temp


def restore_from_environment(environ=None, platform=None):
    """Provision the wrapper and restore one snapshot into an empty cache."""
    environ = os.environ if environ is None else environ
    output_path = None
    cache = None
    try:
        platform = environ.get("INTCAD_CACHE_PLATFORM") if platform is None else platform
        _require(platform in ASSETS)
        if not _switch_enabled(environ, platform):
            return False
        runner_temp = _absolute_directory(environ.get("RUNNER_TEMP"), "RUNNER_TEMP")
        env_file = _absolute_output(environ.get("GITHUB_ENV"), "GITHUB_ENV")
        output_path = _absolute_output(environ.get("GITHUB_OUTPUT"), "GITHUB_OUTPUT")
        wrapper = provision(platform, runner_temp)
        cache = _new_cache_directory(platform, runner_temp)
        snapshot = cache.parent / "snapshot.tar.gz"
        try:
            credentials = _exchange_session(environ, platform)
            download_snapshot(platform, snapshot, credentials)
            extract_snapshot_file(snapshot, cache)
        except Exception:
            _empty_directory(cache)
            print(SNAPSHOT_FALLBACK_LINE, flush=True)
        finally:
            if os.path.lexists(snapshot):
                snapshot.unlink()
        _write_client_environment(env_file, _client_environment(platform, wrapper, cache))
        _append_line(output_path, "enabled=true")
        return True
    except Exception:
        if cache is not None:
            try:
                _empty_directory(cache)
            except Exception:
                pass
        return _fallback(output_path)


def save_from_environment(environ=None, platform=None):
    """Snapshot the local cache and upload it after a successful build."""
    environ = os.environ if environ is None else environ
    snapshot = None
    try:
        platform = environ.get("INTCAD_CACHE_PLATFORM") if platform is None else platform
        _require(platform in ASSETS)
        if not _switch_enabled(environ, platform):
            return False
        cache, runner_temp = _valid_cache(environ, platform)
        wrapper = Path(environ.get("RUSTC_WRAPPER", ""))
        _require(wrapper.is_absolute() and wrapper.is_file() and not wrapper.is_symlink())
        credentials = _exchange_session(environ, platform)
        snapshot = create_snapshot(cache, runner_temp)
        upload_snapshot(snapshot, platform, credentials)
        return True
    except Exception:
        return _fallback(None, SAVE_FALLBACK_LINE)
    finally:
        if snapshot is not None:
            shutil.rmtree(snapshot.parent, ignore_errors=True)


def main(argv=None):
    import argparse

    parser = argparse.ArgumentParser(description="Private local sccache snapshot lifecycle")
    subparsers = parser.add_subparsers(dest="command", required=True)
    for command in ("restore", "save"):
        subparser = subparsers.add_parser(command)
        subparser.add_argument("--platform", choices=tuple(ASSETS), required=True)
    args = parser.parse_args(argv)
    if args.command == "restore":
        restore_from_environment(platform=args.platform)
    else:
        save_from_environment(platform=args.platform)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
