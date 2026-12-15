"""Bounded sccache snapshots for direct protected Client builds.

Only a direct dispatch of the protected ``desktop-build.yml`` uses a compiler
cache. A release run (``desktop-release.yml``, which calls that workflow)
restores none, saves none and builds cold on every platform (design W,
section 4):

* its ``cache_restore_*`` and ``cache_save_*`` jobs and the build jobs' cache
  steps are skipped;
* every command here refuses to act outside a direct dispatch
  (``cache_permitted``), and the OIDC claims must name ``desktop-build.yml``
  as the root, so the cache role cannot be used from a release run;
* the build controllers refuse a cache they are handed in any other run,
  before candidate code runs (``compiler_cache``), and record ``none`` in their
  evidence, which ``linux_build_payload`` and the native receipt check require
  of a release payload.

A direct build runs two kinds of jobs:

* Fresh trusted jobs (``cache_restore_*`` and ``cache_save_*``) check out only
  the pinned ``control`` revision, hold the Client OIDC identity, and speak to
  the same-repo S3 bucket through a small stdlib SigV4 client. Credentials live
  only in this process; they are never passed to a child process, argv, a file,
  ``GITHUB_ENV``, ``GITHUB_OUTPUT``, or a log line.
* Candidate build jobs (``build``, ``windows``, ``macos``) hold no OIDC
  identity, no AWS variable, and no cloud step. They receive a verified
  snapshot as a one-day private run artifact, materialize it on local disk,
  build, and package the local cache for the trusted save job.

Each snapshot has one exact key (``snapshot_key``): the platform, the admitted
source commit, the SHA-256 of ``desktop/Cargo.lock`` and the Rust toolchain,
all taken from control data. A build restores only the key of its own inputs.
A key is written once: only a build whose restore found it absent (``cold``)
saves, with ``If-None-Match: *``, so an existing snapshot is never replaced.
AWS enforces both rules: each role session carries a session policy
(``session_policy``) that allows a restore only ``s3:GetObject`` on that one
key and a save only ``s3:PutObject`` on that one key, with
``s3:if-none-match`` ``*`` and AES256 encryption.

The snapshot crosses jobs only as a run-scoped GitHub artifact in the private
repository. Repository artifact access requires repository read access, which
is the same boundary as the private source the cache derives from.

Threat model: a dependency or build script that runs during a build can still
poison the local cache and so the saved snapshot. The exact key confines that
snapshot to later direct builds of the same candidate, which run the same code
anyway, and no release build reads any snapshot. So one candidate cannot
poison another candidate's build or a signed release. A poisoned snapshot does
persist for its own candidate, across control revisions, until the owner
rotates ``SNAPSHOT_ROOT``.

Snapshot extraction and creation are bounded by byte budgets, member counts,
and wall-clock limits. The build itself uses only local disk: on Linux the
compiler and the sccache daemon run inside the existing bwrap sandbox with the
cache directory as a writable bind; no host socket is mounted.
"""

from __future__ import annotations

import base64
from dataclasses import dataclass
from hashlib import sha256
import hmac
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
import sys
import tarfile
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.parse import parse_qsl, quote, urlencode, urlsplit, urlunsplit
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
MAX_SNAPSHOT_MEMBERS = 250_000
MAX_MEMBER_BYTES = 2 * 1024 * 1024 * 1024
MAX_SNAPSHOT_BYTES = 3 * 1024 * 1024 * 1024
CACHE_SIZE = "2G"
CACHE_SIZE_BYTES = 2 * 1024 * 1024 * 1024
MAX_CACHE_BYTES = CACHE_SIZE_BYTES + 256 * 1024 * 1024
TIMEOUT_SECONDS = 30
TRANSFER_TIMEOUT_SECONDS = 600
# The snapshot extraction/creation/validation cap stays below the 8-minute
# materialize and package step timeouts, so a bounded snapshot phase reaches
# this helper's fixed fallback instead of a canceling step timeout. Byte and
# member budgets are unchanged.
SNAPSHOT_WALL_SECONDS = 300
# One command-wide budget for materialize, covering the fingerprint, the
# provision archive download, and extraction. It stays below the 8-minute
# materialize step timeout (480 s) even when every per-phase cap is hit; each
# phase keeps its own cap and also checks this shared deadline.
MATERIALIZE_WALL_SECONDS = 420
# One total wall-clock budget per helper invocation. It stays below the
# 60-minute cache-job timeout so this helper always reaches its fixed
# fallback line and exits 0 before GitHub can fail the job. The per-phase caps
# are composed with this deadline rather than replacing it.
HELPER_WALL_SECONDS = 50 * 60

BUCKET = "intgral-intcad-ci-cache-568714296605-eu-west-2"
REGION = "eu-west-2"
SERVICE = "s3"
S3_HOST = f"{BUCKET}.s3.{REGION}.amazonaws.com"
ROLE = "arn:aws:iam::568714296605:role/IntCAD-Client-CI-Cache"
ROLE_DURATION = 3600
STS_ENDPOINT = "https://sts.eu-west-2.amazonaws.com/"
AUDIENCE = "sts.amazonaws.com"
REPOSITORY = "intgral-ai/intcad-client"
SUBJECT = "repo:intgral-ai@317688259/intcad-client@1472230509:ref:refs/heads/main"
# The one root that may use a compiler cache: a direct dispatch of the
# protected build. A called run reports its caller's workflow_ref instead.
WORKFLOW_REF = "intgral-ai/intcad-client/.github/workflows/desktop-build.yml@refs/heads/main"
EVENT = "workflow_dispatch"
REPOSITORY_ID = "1472230509"
MAIN_REF = "refs/heads/main"
FALLBACK_LINE = (
    "::warning::INTCAD_SCCACHE_FALLBACK sccache 0.18.0 cache unavailable; "
    "building without compiler cache"
)
SNAPSHOT_FALLBACK_LINE = (
    "::warning::INTCAD_SCCACHE_FALLBACK snapshot restore failed; "
    "continuing with an empty local cache"
)
SAVE_FALLBACK_LINE = (
    "::warning::INTCAD_SCCACHE_FALLBACK snapshot save skipped; this build stays local-only"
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
_MAX_PRINTABLE_BYTES = 4096
_PRINTABLE = re.compile(rf"[\x21-\x7e]{{1,{_MAX_PRINTABLE_BYTES}}}")
# Match the Client cache pilot's separate bound on the runner-issued bearer.
_MAX_OIDC_BEARER_BYTES = 32 * 1024
_OIDC_BEARER = re.compile(rf"[\x21-\x7e]{{1,{_MAX_OIDC_BEARER_BYTES}}}")
_AMZ_DATE = re.compile(r"[0-9]{8}T[0-9]{6}Z")
_OIDC_HOST = re.compile(
    r"(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)*actions\.githubusercontent\.com",
    re.ASCII,
)
_CONTENT_RANGE = re.compile(r"bytes 0-([0-9]{1,20})/([0-9]{1,20})")
_EMPTY_SHA256 = sha256(b"").hexdigest()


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
        "8965c74d5e8a225244f741e18ad2f3f504f48228dc1bac948fc22761a348363d",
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
# STS caps the plaintext of a session policy at 2,048 characters.
MAX_SESSION_POLICY_BYTES = 2048
# Every snapshot key lives under this root; the owner rotates it to drop them
# all. It is apart from the diagnostic pilot's prefix (client_cache_pilot_policy).
SNAPSHOT_ROOT = "client-private/d2/sccache/candidate-v1/"
_TOOLCHAIN = re.compile(r"[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}")
_SNAPSHOT_KEY = re.compile(
    re.escape(SNAPSHOT_ROOT) + "(?:" + "|".join(re.escape(name) for name in ASSETS) + ")"
    r"/[0-9a-f]{40}/cargo-lock-[0-9a-f]{64}/rust-[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}/snapshot\.tar\.gz"
)
LINUX_SANDBOX_TEMP = Path("/tmp")
LINUX_SANDBOX_CACHE_PARENT = re.compile(r"intcad-sccache-cache-linux-x64-[a-z0-9_]{8}")
LINUX_SNAPSHOT_LAUNCHER = ("/usr/bin/sudo", "-n", "-u", "nobody", "--")


class CacheError(ValueError):
    """The pinned cache could not be provisioned, restored, or saved safely."""


class SnapshotNotReadable(CacheError):
    """The fixed snapshot key has no object yet; this is a normal cold start."""


class OidcRequestRefused(CacheError):
    """Local validation refused the OIDC request before any network call."""


class ColdBuildRequired(ValueError):
    """A run that must build cold was handed a compiler cache.

    Not a ``CacheError``: no helper falls back on it; it stops the build.
    """


def _require(condition, message="sccache cache unavailable"):
    if not condition:
        raise CacheError(message)


def snapshot_key(platform, source_commit, lock_sha256, toolchain):
    """Return the one object key of a snapshot built from exactly these inputs.

    ``source_commit`` is the admitted 40-hex commit, ``lock_sha256`` the bare
    SHA-256 of its ``desktop/Cargo.lock``, ``toolchain`` the Rust release.
    """
    _require(type(platform) is str and platform in ASSETS, "invalid snapshot platform")
    _require(type(source_commit) is str and _SHA40.fullmatch(source_commit) is not None,
             "invalid snapshot source commit")
    _require(type(lock_sha256) is str and _SHA256.fullmatch(lock_sha256) is not None,
             "invalid snapshot lock digest")
    _require(type(toolchain) is str and _TOOLCHAIN.fullmatch(toolchain) is not None,
             "invalid snapshot toolchain")
    key = (f"{SNAPSHOT_ROOT}{platform}/{source_commit}/cargo-lock-{lock_sha256}/"
           f"rust-{toolchain}/snapshot.tar.gz")
    _require(_SNAPSHOT_KEY.fullmatch(key) is not None, "invalid snapshot key")
    return key


def admitted_snapshot_key(environ, platform):
    """Return the key of this run's admitted candidate, from control data only.

    The workflow passes the commit that ``admit`` resolved; it must equal the
    policy pin. The lock digest and the toolchain come from the policy.
    """
    # Imported here, not at the top: the unprivileged Linux snapshot worker
    # runs a lone copy of this file and never derives a key.
    import desktop_build_policy as policy

    commit = environ.get("INTCAD_CACHE_SOURCE_COMMIT")
    _require(type(commit) is str and commit == policy.SOURCE_COMMIT,
             "the snapshot key names another candidate")
    return snapshot_key(platform, commit, policy.LOCK_SHA256, policy.RUST_TOOLCHAIN)


def session_policy(mode, key):
    """Return the session policy of one role session: ``restore`` or ``save`` of ``key``.

    It narrows the role, never widens it. A restore may only read the one
    key; without ``s3:ListBucket`` an absent key answers 403, which restore
    treats as cold. A save may only create the one key: S3 refuses its PUT
    unless it carries ``If-None-Match: *`` and AES256 encryption.
    """
    _require(type(key) is str and _SNAPSHOT_KEY.fullmatch(key) is not None, "invalid snapshot key")
    resource = f"arn:aws:s3:::{BUCKET}/{key}"
    if mode == "restore":
        statement = {"Effect": "Allow", "Action": "s3:GetObject", "Resource": resource}
    else:
        _require(mode == "save", "invalid session mode")
        statement = {"Effect": "Allow", "Action": "s3:PutObject", "Resource": resource,
                     "Condition": {"StringEquals": {"s3:if-none-match": "*",
                                                    "s3:x-amz-server-side-encryption": "AES256"}}}
    policy = json.dumps({"Version": "2012-10-17", "Statement": [statement]}, separators=(",", ":"))
    _require(len(policy) < MAX_SESSION_POLICY_BYTES, "session policy is too long")
    return policy


def cache_permitted(environ):
    """True only in a direct ``workflow_dispatch`` of ``desktop-build.yml``.

    A called run, such as a release run of ``desktop-release.yml``, reports the
    caller's ``GITHUB_WORKFLOW_REF`` and is refused, as is any other root.
    """
    return (environ.get("GITHUB_WORKFLOW_REF") == WORKFLOW_REF
            and environ.get("GITHUB_EVENT_NAME") == EVENT)


def compiler_cache(environ, receipt):
    """Name the compiler cache a protected build is offered: ``none`` or ``sccache``.

    The build controllers call this before any candidate code runs. Outside a
    direct dispatch the build must arrive with no materialization receipt and
    no cache client variable; otherwise this raises ``ColdBuildRequired``.
    ``sccache`` means a materialized cache was offered; the build may still
    fall back to none.
    """
    if cache_permitted(environ):
        return "sccache" if receipt else "none"
    if receipt or any(environ.get(key) for key in CLIENT_KEYS):
        raise ColdBuildRequired(
            "this run builds without a compiler cache, but a cache reached the build")
    return "none"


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


def _read_bounded(response, limit, check=None):
    chunks, total = [], 0
    while True:
        if check is not None:
            check()
        chunk = response.read(min(1024 * 1024, limit + 1 - total))
        if not chunk:
            break
        _require(type(chunk) is bytes, "bounded response returned non-bytes")
        chunks.append(chunk)
        total += len(chunk)
        _require(total <= limit)
    raw = b"".join(chunks)
    _require(type(raw) is bytes and 0 < len(raw) <= limit)
    return raw


def download_archive(platform, opener=None, check=None):
    """Return the exact public release archive without any credential."""
    asset = ASSETS.get(platform)
    _require(asset is not None)
    check = _phase_check(TRANSFER_TIMEOUT_SECONDS, check)
    if opener is None:
        opener = build_opener(ProxyHandler({}), _HttpsRedirect())
    request = Request(asset.url, headers={
        "Accept": "application/octet-stream",
        "User-Agent": "intcad-client-sccache-provisioner",
    })
    try:
        check()
        with opener.open(request, timeout=TIMEOUT_SECONDS) as response:
            _require(response.status == 200)
            _require(_approved_download_url(response.geturl()))
            raw = _read_bounded(response, MAX_ARCHIVE_BYTES, check)
            check()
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


def provision(platform, parent, check=None):
    """Download, verify, and extract one platform binary under ``parent``."""
    _require(platform in ASSETS)
    root = Path(tempfile.mkdtemp(prefix=f"intcad-sccache-{platform}-", dir=parent))
    try:
        return provision_archive(download_archive(platform, check=check), root, platform)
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


def _wall_clock(seconds):
    started = time.monotonic()

    def check():
        _require(time.monotonic() - started <= seconds,
                 "operation exceeded its wall-clock limit")

    return check


def _phase_check(seconds, total=None):
    """Bound one phase both by its own limit and the command-wide deadline."""
    phase = _wall_clock(seconds)
    if total is None:
        return phase

    def check():
        phase()
        total()

    return check


def _helper_deadline():
    return _wall_clock(HELPER_WALL_SECONDS)


def _snapshot_deadline():
    return _wall_clock(SNAPSHOT_WALL_SECONDS)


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


def _extract_snapshot_archive(archive, cache, check, *, private_entries=False):
    directories, files = _snapshot_paths(_snapshot_members(archive, check), check)
    directory_mode = 0o777 if not private_entries and cache.stat().st_mode & 0o002 else 0o700
    file_mode = 0o666 if directory_mode == 0o777 else 0o600
    for name in sorted(directories, key=lambda value: value.count("/")):
        check()
        path = cache.joinpath(*_snapshot_parts(name))
        path.mkdir(mode=directory_mode, parents=True, exist_ok=True)
        _require(path.is_dir() and not path.is_symlink())
        # mkdir applies the restore process's umask. The Linux compiler UID
        # needs to create and rename files inside existing shards, not just
        # write existing files. Keep private native-cache shards private.
        if os.name == "posix":
            path.chmod(directory_mode)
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


def extract_snapshot(raw, cache, check=None):
    """Extract one private cache snapshot with no links or unexpected entries."""
    _require(type(raw) is bytes and 0 < len(raw) <= MAX_SNAPSHOT_BYTES,
             "snapshot size outside limit")
    cache = Path(cache)
    _require(cache.is_absolute() and cache.is_dir() and not cache.is_symlink())
    _require(not any(cache.iterdir()), "cache directory is not empty")
    check = _phase_check(SNAPSHOT_WALL_SECONDS, check)
    try:
        with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as archive:
            _extract_snapshot_archive(archive, cache, check)
    except CacheError:
        raise
    except (tarfile.TarError, EOFError, OSError, ValueError, UnicodeError):
        raise CacheError("invalid snapshot archive") from None


def extract_snapshot_file(path, cache, check=None):
    """Stream one bounded snapshot file into an empty private cache directory."""
    path, cache = Path(path), Path(cache)
    info = path.lstat()
    _require(stat.S_ISREG(info.st_mode) and not stat.S_ISLNK(info.st_mode)
             and 0 < info.st_size <= MAX_SNAPSHOT_BYTES,
             "snapshot file is not a bounded regular file")
    _require(cache.is_absolute() and cache.is_dir() and not cache.is_symlink())
    _require(not any(cache.iterdir()), "cache directory is not empty")
    check = _phase_check(SNAPSHOT_WALL_SECONDS, check)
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
    """Check the wall clock whenever a transfer pulls another source block."""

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


def _write_snapshot_stream(cache, stream):
    check = _snapshot_deadline()
    entries = _cache_entries(cache, check)
    _require(any(kind == "file" for _, kind, _ in entries), "cache is empty")
    writer = _BoundedWriter(stream, MAX_SNAPSHOT_BYTES)
    with tarfile.open(fileobj=writer, mode="w:gz", format=tarfile.USTAR_FORMAT) as archive:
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


def create_snapshot(cache, parent):
    """Write one bounded tar.gz snapshot of the local cache directory."""
    cache, parent = Path(cache), Path(parent)
    _require(cache.is_absolute() and cache.is_dir() and not cache.is_symlink())
    _require(parent.is_absolute() and parent.is_dir() and not parent.is_symlink())
    root = Path(tempfile.mkdtemp(prefix="intcad-sccache-snapshot-", dir=parent))
    destination = root / "snapshot.tar.gz"
    try:
        descriptor = os.open(destination, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(descriptor, "wb") as stream:
            _write_snapshot_stream(cache, stream)
        info = destination.lstat()
        _require(stat.S_ISREG(info.st_mode) and 0 < info.st_size <= MAX_SNAPSHOT_BYTES,
                 "snapshot file is not a bounded regular file")
        return destination
    except Exception:
        shutil.rmtree(root, ignore_errors=True)
        raise


def validate_snapshot_file(path, check=None):
    """Validate a snapshot's bounds and members without extracting it."""
    path = Path(path)
    try:
        info = path.lstat()
    except OSError:
        raise CacheError("snapshot file is not a bounded regular file") from None
    _require(stat.S_ISREG(info.st_mode) and not stat.S_ISLNK(info.st_mode)
             and 0 < info.st_size <= MAX_SNAPSHOT_BYTES,
             "snapshot file is not a bounded regular file")
    check = _phase_check(SNAPSHOT_WALL_SECONDS, check)
    try:
        with tarfile.open(path, mode="r:gz") as archive:
            members = _snapshot_members(archive, check)
            _, files = _snapshot_paths(members, check)
            _require(bool(files), "snapshot has no files")
    except CacheError:
        raise
    except (tarfile.TarError, EOFError, OSError, ValueError, UnicodeError):
        raise CacheError("invalid snapshot archive") from None
    return path


def _file_fingerprint(path, check=None):
    path = Path(path)
    check = _phase_check(TRANSFER_TIMEOUT_SECONDS, check)
    try:
        info = path.lstat()
    except OSError:
        raise CacheError("snapshot file is not a bounded regular file") from None
    _require(stat.S_ISREG(info.st_mode) and not stat.S_ISLNK(info.st_mode)
             and 0 < info.st_size <= MAX_SNAPSHOT_BYTES,
             "snapshot file is not a bounded regular file")
    digest_value, total = sha256(), 0
    with path.open("rb") as source:
        while True:
            check()
            chunk = source.read(1024 * 1024)
            if not chunk:
                break
            total += len(chunk)
            _require(total <= MAX_SNAPSHOT_BYTES, "snapshot size outside limit")
            digest_value.update(chunk)
    _require(total == info.st_size, "snapshot changed while reading")
    return digest_value.hexdigest(), total


def _credentials(credentials):
    _require(type(credentials) is dict)
    required = {"AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY"}
    _require(required <= set(credentials) <= required | {"AWS_SESSION_TOKEN"})
    _require(all(type(value) is str and _PRINTABLE.fullmatch(value) is not None
                 for value in credentials.values()),
             "invalid temporary credentials")
    return credentials


def _uri_encode(value, *, keep_slash):
    _require(type(value) is str and "\r" not in value and "\n" not in value)
    return quote(value, safe="/-_.~" if keep_slash else "-_.~")


def _canonical_uri(key):
    _require(type(key) is str and key and not key.startswith("/"))
    return "/" + _uri_encode(key, keep_slash=True)


def _canonical_query(pairs):
    encoded = sorted(
        (_uri_encode(name, keep_slash=False), _uri_encode(value, keep_slash=False))
        for name, value in pairs
    )
    return "&".join(f"{name}={value}" for name, value in encoded)


def _canonical_header_value(value):
    _require(type(value) is str)
    return " ".join(value.split())


def _canonical_headers(headers):
    normalized = {}
    for name, value in headers:
        _require(type(name) is str)
        lower = name.lower()
        _require(re.fullmatch(r"[a-z0-9-]{1,256}", lower) is not None,
                 "invalid signed header name")
        _require(lower not in normalized, "duplicate signed header")
        value = _canonical_header_value(value)
        _require(value and "\r" not in value and "\n" not in value,
                 "invalid signed header value")
        normalized[lower] = value
    names = sorted(normalized)
    text = "".join(f"{name}:{normalized[name]}\n" for name in names)
    return text, ";".join(names)


def _canonical_request(method, canonical_uri, query, headers, payload_hash):
    _require(method in ("GET", "PUT"))
    _require(type(canonical_uri) is str and canonical_uri.startswith("/"))
    _require(payload_hash == "UNSIGNED-PAYLOAD"
             or _SHA256.fullmatch(payload_hash or "") is not None)
    header_text, signed = _canonical_headers(headers)
    request = (
        f"{method}\n{canonical_uri}\n{_canonical_query(query)}\n"
        f"{header_text}\n{signed}\n{payload_hash}"
    )
    return request, signed


def _signing_key(secret, date, region=REGION, service=SERVICE):
    key = hmac.new(f"AWS4{secret}".encode("utf-8"), date.encode("ascii"), sha256).digest()
    for value in (region, service, "aws4_request"):
        key = hmac.new(key, value.encode("ascii"), sha256).digest()
    return key


def _sign_v4(method, canonical_uri, query, headers, payload_hash, credentials,
             amz_date, *, region=REGION, service=SERVICE):
    credentials = _credentials(credentials)
    _require(_AMZ_DATE.fullmatch(amz_date or "") is not None, "invalid signing timestamp")
    _require(re.fullmatch(r"[a-z0-9-]{1,64}", region) is not None)
    _require(re.fullmatch(r"[a-z0-9-]{1,64}", service) is not None)
    canonical, signed = _canonical_request(
        method, canonical_uri, query, headers, payload_hash,
    )
    scope = f"{amz_date[:8]}/{region}/{service}/aws4_request"
    hashed = sha256(canonical.encode("utf-8")).hexdigest()
    string_to_sign = f"AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{hashed}"
    key = _signing_key(credentials["AWS_SECRET_ACCESS_KEY"], amz_date[:8], region, service)
    signature = hmac.new(key, string_to_sign.encode("utf-8"), sha256).hexdigest()
    authorization = (
        f"AWS4-HMAC-SHA256 Credential={credentials['AWS_ACCESS_KEY_ID']}/{scope}, "
        f"SignedHeaders={signed}, Signature={signature}"
    )
    return {
        "canonical_request": canonical,
        "hashed_canonical_request": hashed,
        "string_to_sign": string_to_sign,
        "signed_headers": signed,
        "signature": signature,
        "authorization": authorization,
    }


def _amz_date():
    return time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())


def _signed_request(method, key, credentials, payload_hash, extra_headers=None,
                    amz_date=None):
    credentials = _credentials(credentials)
    amz_date = _amz_date() if amz_date is None else amz_date
    uri = _canonical_uri(key)
    headers = [
        ("host", S3_HOST),
        ("x-amz-content-sha256", payload_hash),
        ("x-amz-date", amz_date),
    ]
    if "AWS_SESSION_TOKEN" in credentials:
        headers.append(("x-amz-security-token", credentials["AWS_SESSION_TOKEN"]))
    for name, value in (extra_headers or {}).items():
        headers.append((name, value))
    result = _sign_v4(
        method, uri, [], headers, payload_hash, credentials, amz_date,
    )
    sent = {name: value for name, value in headers}
    sent["Authorization"] = result["authorization"]
    return uri, sent


def _s3_connection():
    context = ssl.create_default_context()
    return http.client.HTTPSConnection(
        S3_HOST, timeout=TIMEOUT_SECONDS, context=context,
    )


def _snapshot_length(response):
    if response.status == 206:
        match = _CONTENT_RANGE.fullmatch(response.getheader("Content-Range") or "")
        _require(match is not None, "invalid snapshot content range")
        end, total = int(match.group(1)), int(match.group(2))
        _require(0 < total <= MAX_SNAPSHOT_BYTES,
                 "snapshot object exceeds its byte budget")
        _require(end + 1 == total, "snapshot object is incomplete")
        return total
    length = response.getheader("Content-Length")
    _require(type(length) is str and length.isdigit()
             and 0 < int(length) <= MAX_SNAPSHOT_BYTES,
             "invalid snapshot content length")
    return int(length)


def download_snapshot(key, destination, credentials, check=None):
    """Download exactly one bounded snapshot object with a signed range GET."""
    _require(type(key) is str and _SNAPSHOT_KEY.fullmatch(key) is not None, "invalid snapshot key")
    _require(set(credentials) == set(_CREDENTIAL_KEYS))
    destination = Path(destination)
    _require(destination.is_absolute() and destination.parent.is_dir()
             and not os.path.lexists(destination))
    uri, headers = _signed_request(
        "GET", key, credentials, _EMPTY_SHA256,
        extra_headers={"range": f"bytes=0-{MAX_SNAPSHOT_BYTES - 1}"},
    )
    check = _phase_check(TRANSFER_TIMEOUT_SECONDS, check)
    connection = _s3_connection()
    response = None
    completed = False
    try:
        connection.request("GET", uri, headers=headers)
        response = connection.getresponse()
        check()
        if response.status in (403, 404):
            # Without bucket listing permission a missing key may be indistinguishable from denial.
            raise SnapshotNotReadable("snapshot absent or inaccessible")
        _require(response.status in (200, 206), "snapshot transfer failed")
        expected = _snapshot_length(response)
        descriptor = os.open(destination, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        try:
            with os.fdopen(descriptor, "wb") as output:
                descriptor = None
                written = 0
                while written < expected:
                    check()
                    chunk = response.read(min(1024 * 1024, expected - written))
                    _require(type(chunk) is bytes and bool(chunk),
                             "snapshot download is truncated")
                    output.write(chunk)
                    written += len(chunk)
                _require(not response.read(1), "snapshot download has trailing bytes")
        finally:
            if descriptor is not None:
                os.close(descriptor)
        info = destination.lstat()
        _require(stat.S_ISREG(info.st_mode) and not stat.S_ISLNK(info.st_mode)
                 and info.st_size == expected,
                 "snapshot download is not a complete file")
        completed = True
        return destination
    except CacheError:
        raise
    except (http.client.HTTPException, OSError, ValueError):
        raise CacheError("snapshot transfer failed") from None
    finally:
        if response is not None:
            try:
                response.close()
            except Exception:
                pass
        try:
            connection.close()
        except Exception:
            pass
        if not completed and os.path.lexists(destination):
            try:
                if destination.is_file() and not destination.is_symlink():
                    destination.unlink()
            except OSError:
                pass


def upload_snapshot(snapshot, key, credentials, check=None):
    """Create one bounded snapshot object with a single conditional, signed PutObject.

    ``If-None-Match: *`` makes S3 refuse the PUT when the key already holds an
    object; the save session policy refuses an unconditional PUT as well.
    """
    _require(type(key) is str and _SNAPSHOT_KEY.fullmatch(key) is not None, "invalid snapshot key")
    _require(set(credentials) == set(_CREDENTIAL_KEYS))
    snapshot = Path(snapshot)
    check = _phase_check(TRANSFER_TIMEOUT_SECONDS, check)
    payload_hash, size = _file_fingerprint(snapshot, check)
    uri, headers = _signed_request(
        "PUT", key, credentials, payload_hash,
        extra_headers={"x-amz-server-side-encryption": "AES256", "if-none-match": "*"},
    )
    headers["content-length"] = str(size)
    connection = _s3_connection()
    response = None
    try:
        with snapshot.open("rb") as body:
            connection.request(
                "PUT", uri, body=_CheckedReader(body, check), headers=headers,
            )
        response = connection.getresponse()
        _require(response.status == 200, "snapshot upload failed")
    except CacheError:
        raise
    except (http.client.HTTPException, OSError, ValueError):
        raise CacheError("snapshot upload failed") from None
    finally:
        if response is not None:
            try:
                response.close()
            except Exception:
                pass
        try:
            connection.close()
        except Exception:
            pass


def _oidc_request(environ):
    endpoint = environ.get("ACTIONS_ID_TOKEN_REQUEST_URL")
    bearer = environ.get("ACTIONS_ID_TOKEN_REQUEST_TOKEN")
    if type(endpoint) is not str or not endpoint:
        raise OidcRequestRefused("endpoint-missing")
    if (len(endpoint) > 8192 or not endpoint.startswith("https://")
            or any(char in endpoint for char in "#\\;")
            or re.search(r"%(?![0-9a-fA-F]{2})", endpoint) is not None):
        raise OidcRequestRefused("endpoint-format")
    if type(bearer) is not str or not bearer:
        raise OidcRequestRefused("bearer-missing")
    if len(bearer) > _MAX_OIDC_BEARER_BYTES:
        raise OidcRequestRefused("bearer-length")
    if not _OIDC_BEARER.fullmatch(bearer):
        raise OidcRequestRefused("bearer-format")
    try:
        parts = urlsplit(endpoint)
    except ValueError:
        raise OidcRequestRefused("endpoint-origin") from None
    if (len(parts.netloc) > 253 or not _OIDC_HOST.fullmatch(parts.netloc)
            or not parts.path.startswith("/") or parts.fragment):
        raise OidcRequestRefused("endpoint-origin")
    try:
        query = parse_qsl(parts.query, keep_blank_values=True, strict_parsing=True, errors="strict")
    except ValueError:
        raise OidcRequestRefused("endpoint-query") from None
    if not all(name and name.lower() != "audience" for name, _ in query):
        raise OidcRequestRefused("endpoint-query")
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
    # Only a direct dispatch of the protected build holds the cache role: a
    # release run's claims name desktop-release.yml as the root and are refused.
    workflow_ref = claims.get("workflow_ref")
    _require(workflow_ref == WORKFLOW_REF, "unexpected workflow_ref claim")
    # A direct workflow_dispatch may omit job_workflow_ref; the reviewed pilot
    # treats an absent claim as the workflow_ref. The role itself trusts the
    # protected main branch, not one workflow file.
    job_workflow_ref = claims.get("job_workflow_ref", workflow_ref)
    _require(job_workflow_ref == WORKFLOW_REF, "unexpected job_workflow_ref claim")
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
    protected = claims.get("ref_protected")
    _require(
        "environment" not in claims
        and all(claims.get(name) == value for name, value in expected.items())
        # GitHub's JWT may serialize this flag as a string, unlike the Actions context.
        and (protected is True or protected == "true")
        and claims.get("event_name") == EVENT,
        "GitHub OIDC claims do not match the protected Client run",
    )


def _oidc_token(request, environ, *, mark_stage=None):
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
    if mark_stage is not None:
        mark_stage("oidc-claims")
    _validate_claims(claims, environ)
    return token


def _sts_credentials(token, environ, platform, *, policy):
    # Every session is narrowed to one key and one operation (session_policy).
    _require(type(policy) is str and 0 < len(policy) < MAX_SESSION_POLICY_BYTES,
             "missing or oversized session policy")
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
        "Policy": policy,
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


def _exchange_session(environ, platform, check=None, *, policy, mark_stage=None):
    if mark_stage is not None:
        mark_stage("oidc-request")
    request = _oidc_request(environ)
    if check is not None:
        check()
    if mark_stage is not None:
        mark_stage("oidc-token")
    token = _oidc_token(request, environ, mark_stage=mark_stage)
    if check is not None:
        check()
    if mark_stage is not None:
        mark_stage("sts")
    credentials = _sts_credentials(token, environ, platform, policy=policy)
    if check is not None:
        check()
    return credentials


def _switch_enabled(environ, platform):
    _require(platform in SWITCHES)
    return environ.get(SWITCHES[platform]) == "true"


def _absolute_directory(value, label):
    _require(type(value) is str and os.path.isabs(value))
    path = Path(value)
    _require(path.is_dir() and not path.is_symlink(), f"invalid {label}")
    return path


def _absolute_file(value, label):
    _require(type(value) is str and os.path.isabs(value))
    path = Path(value)
    try:
        info = path.lstat()
    except OSError:
        raise CacheError(f"invalid {label}") from None
    _require(stat.S_ISREG(info.st_mode) and not stat.S_ISLNK(info.st_mode),
             f"invalid {label}")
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


def _append_lines(path, lines):
    for line in lines:
        _require(type(line) is str and line and "\n" not in line and "\r" not in line)
    payload = ("\n".join(lines) + "\n").encode("utf-8")
    descriptor = os.open(path, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600)
    try:
        offset = 0
        while offset < len(payload):
            written = os.write(descriptor, payload[offset:])
            _require(written > 0)
            offset += written
    finally:
        os.close(descriptor)


def _require_cache_directory(platform, root, directory):
    _require(directory.is_absolute() and directory.resolve(strict=True) == directory
             and directory.is_dir())
    if root in directory.parents:
        return
    # The Linux sandbox launcher must traverse the host bind source. Only
    # allow our exact allocation shape in the hosted VM's fixed temp root.
    _require(platform == "linux-x64" and directory.name == "cache"
             and directory.parent.parent == LINUX_SANDBOX_TEMP
             and LINUX_SANDBOX_CACHE_PARENT.fullmatch(directory.parent.name))
    parent = directory.parent.stat()
    leaf = directory.stat()
    _require(parent.st_uid == leaf.st_uid == os.getuid()
             and stat.S_IMODE(parent.st_mode) == 0o711
             and stat.S_IMODE(leaf.st_mode) == 0o777,
             "invalid Linux sandbox cache directory ownership or mode")


def _materialization(platform, runner_temp, wrapper, directory, check=None):
    root = Path(runner_temp)
    _require(root.is_absolute() and root.resolve(strict=True) == root)
    _require(root in wrapper.parents and wrapper.resolve(strict=True) == wrapper
             and wrapper.is_file())
    _require_cache_directory(platform, root, directory)
    with wrapper.open("rb") as stream:
        binary = _read_bounded(stream, MAX_BINARY_BYTES, check)
    stat_dir = directory.stat()
    facts = {"platform": platform, "wrapper": str(wrapper),
             "sha256": sha256(binary).hexdigest(), "directory": str(directory),
             "identity": [stat_dir.st_dev, stat_dir.st_ino]}
    return json.dumps(facts, sort_keys=True, separators=(",", ":")), binary


def approved_local_cache(environ, platform, receipt):
    """Match trusted step output, not candidate-supplied environment alone."""
    if not receipt or platform not in ASSETS:
        return None
    try:
        cache, root = _valid_cache(environ, platform)
        wrapper = Path(environ["RUSTC_WRAPPER"])
        # Reject unrelated paths before opening the executable.
        facts = json.loads(receipt)
        _require(facts["wrapper"] == str(wrapper) and facts["directory"] == str(cache)
                 and facts["platform"] == platform)
        actual, binary = _materialization(platform, root, wrapper, cache)
        _require(actual == receipt)
        return _client_environment(platform, wrapper, cache), binary
    except (KeyError, TypeError, ValueError, OSError, RuntimeError, CacheError):
        return None


def _write_client_environment(env_file, client_env):
    _require(set(client_env) == set(CLIENT_KEYS))
    # Wrapper last: a partial write must leave the build unwrapped rather than
    # pointing it at a binary that the other client variables do not match.
    order = [key for key in CLIENT_KEYS if key != "RUSTC_WRAPPER"] + ["RUSTC_WRAPPER"]
    lines = []
    for key in order:
        value = client_env[key]
        _require(type(value) is str and value and not any(c in value for c in "\r\n\0"))
        lines.append(f"{key}={value}")
    _append_lines(env_file, lines)


def _fallback(output_path, line=FALLBACK_LINE, key="enabled"):
    print(line, flush=True)
    if output_path is not None:
        try:
            _append_line(output_path, f"{key}=false")
        except OSError:
            pass
    return False


def _valid_cache(environ, platform):
    _require(platform in ASSETS)
    cache = Path(environ.get("SCCACHE_DIR", ""))
    runner_temp = Path(environ.get("RUNNER_TEMP", ""))
    _require(runner_temp.is_absolute() and runner_temp.is_dir()
             and not runner_temp.is_symlink()
             and runner_temp.resolve(strict=True) == runner_temp)
    _require_cache_directory(platform, runner_temp, cache)
    _require(environ.get("SCCACHE_CACHE_SIZE") == CACHE_SIZE
             and environ.get("SCCACHE_IGNORE_SERVER_IO_ERROR") == "1")
    return cache, runner_temp


def _run_linux_snapshot_operation(operation, directory):
    """Worker entry point. Only inherited regular-file streams carry bytes."""
    import pwd

    _require(os.geteuid() == pwd.getpwnam("nobody").pw_uid and os.geteuid() != 0)
    directory = Path(directory)
    _require(directory.is_absolute() and directory.resolve(strict=True) == directory
             and directory.is_dir() and directory.name == "cache"
             and directory.parent.parent == LINUX_SANDBOX_TEMP
             and LINUX_SANDBOX_CACHE_PARENT.fullmatch(directory.parent.name))
    if operation == "extract":
        info = os.fstat(sys.stdin.fileno())
        _require(stat.S_ISREG(info.st_mode) and 0 < info.st_size <= MAX_SNAPSHOT_BYTES)
        _require(not any(directory.iterdir()))
        with tarfile.open(fileobj=sys.stdin.buffer, mode="r:gz") as archive:
            _extract_snapshot_archive(archive, directory, _snapshot_deadline(), private_entries=True)
    else:
        _require(operation == "pack" and stat.S_ISREG(os.fstat(sys.stdout.fileno()).st_mode))
        _write_snapshot_stream(directory, sys.stdout.buffer)


def _linux_snapshot_worker(operation, directory, *, stdin=None, stdout=None):
    # The checked-out control file lives under a private runner ancestor.
    # Expose only this stdlib helper in an owner-controlled sibling, not the
    # checkout, credentials, or the private snapshot/output path.
    with tempfile.TemporaryDirectory(prefix=".archive-helper-", dir=directory.parent) as temporary:
        work = Path(temporary)
        helper = work / "cache.py"
        shutil.copyfile(Path(__file__), helper)
        helper.chmod(0o444)
        work.chmod(0o711)
        # Time the worker under its own identity. Killing only sudo would
        # not prove that the worker stopped using the private descriptors.
        # The worker never spawns children; foreground timeout can reap it
        # even if it needs to escalate to KILL. The job bounds launcher setup.
        subprocess.run(
            [*LINUX_SNAPSHOT_LAUNCHER, "/usr/bin/timeout", "--foreground", "--kill-after=5s",
             f"{SNAPSHOT_WALL_SECONDS}s", "/usr/bin/python3", "-I", "-B", os.fspath(helper),
             "_linux-snapshot-worker", operation, os.fspath(directory)],
            cwd="/", env={"PATH": "/usr/bin:/bin"},
            stdin=subprocess.DEVNULL if stdin is None else stdin,
            stdout=subprocess.DEVNULL if stdout is None else stdout,
            stderr=subprocess.DEVNULL, check=True,
        )


def _pack_linux_sandbox_cache(cache, runner_temp):
    check = _snapshot_deadline()
    root = Path(tempfile.mkdtemp(prefix="intcad-sccache-snapshot-", dir=runner_temp))
    snapshot = root / "snapshot.tar.gz"
    try:
        descriptor = os.open(snapshot, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(descriptor, "wb") as output:
            _linux_snapshot_worker("pack", cache, stdout=output)
        check()
        validate_snapshot_file(snapshot, check)
        return snapshot
    except Exception:
        shutil.rmtree(root, ignore_errors=True)
        raise


def restore_from_environment(environ=None, platform=None):
    """Download one verified snapshot for a fresh trusted cache job."""
    environ = os.environ if environ is None else environ
    output_path = None
    directory = None
    stage = "local-setup"

    def mark_stage(value):
        nonlocal stage
        stage = value

    try:
        platform = environ.get("INTCAD_CACHE_PLATFORM") if platform is None else platform
        _require(platform in ASSETS)
        if not _switch_enabled(environ, platform):
            return False
        check = _helper_deadline()
        runner_temp = _absolute_directory(environ.get("RUNNER_TEMP"), "RUNNER_TEMP")
        output_path = _absolute_output(environ.get("GITHUB_OUTPUT"), "GITHUB_OUTPUT")
        # A release run restores nothing: refuse before any credential or network.
        _require(cache_permitted(environ), "only a direct desktop build restores a snapshot")
        key = admitted_snapshot_key(environ, platform)
        directory = Path(tempfile.mkdtemp(
            prefix=f"intcad-sccache-restore-{platform}-", dir=runner_temp,
        ))
        directory.chmod(0o700)
        destination = directory / "snapshot.tar.gz"
        stage = "session"
        credentials = _exchange_session(environ, platform, check, mark_stage=mark_stage,
                                        policy=session_policy("restore", key))
        stage = "s3-read"
        try:
            download_snapshot(key, destination, credentials, check)
        except SnapshotNotReadable:
            shutil.rmtree(directory)
            _append_line(output_path, "available=cold")
            return False
        del credentials
        stage = "local-readback"
        digest_value, size = _file_fingerprint(destination, check)
        _append_lines(output_path, [
            "available=true",
            f"snapshot={destination}",
            f"sha256={digest_value}",
            f"bytes={size}",
        ])
        return True
    except Exception as error:
        if directory is not None:
            shutil.rmtree(directory, ignore_errors=True)
        # Only source-owned labels; never print URLs, claims or exception data.
        print(f"INTCAD_SCCACHE_RESTORE_STAGE {stage}", flush=True)
        if (stage == "oidc-request" and type(error) is OidcRequestRefused
                and error.args in (("endpoint-missing",), ("endpoint-format",),
                                   ("bearer-missing",), ("bearer-length",), ("bearer-format",),
                                   ("endpoint-origin",), ("endpoint-query",))):
            print(f"INTCAD_SCCACHE_OIDC_REQUEST_REFUSED {error.args[0]}", flush=True)
        return _fallback(output_path, SNAPSHOT_FALLBACK_LINE, key="available")


def materialize_from_environment(environ=None, platform=None, *, sandbox_cache=False):
    """Verify a downloaded snapshot and install a fresh local compiler cache."""
    environ = os.environ if environ is None else environ
    output_path = None
    env_file = None
    env_size = None
    cache_root = wrapper_root = None
    try:
        platform = environ.get("INTCAD_CACHE_PLATFORM") if platform is None else platform
        _require(platform in ASSETS)
        _require(not sandbox_cache or platform == "linux-x64")
        if not _switch_enabled(environ, platform):
            return False
        check = _wall_clock(MATERIALIZE_WALL_SECONDS)
        runner_temp = _absolute_directory(environ.get("RUNNER_TEMP"), "RUNNER_TEMP")
        env_file = _absolute_output(environ.get("GITHUB_ENV"), "GITHUB_ENV")
        output_path = _absolute_output(environ.get("GITHUB_OUTPUT"), "GITHUB_OUTPUT")
        env_size = env_file.stat().st_size if env_file.exists() else 0
        # A release run builds cold: no wrapper or cache directory, not even an empty one.
        _require(cache_permitted(environ), "only a direct desktop build uses a compiler cache")
        _require(not environ.get("SCCACHE_DIR") and not environ.get("RUSTC_WRAPPER"),
                 "cache is not fresh")
        cold = environ.get("INTCAD_CACHE_RESTORE_STATE") == "cold"
        if not cold:
            snapshot = _absolute_file(
                environ.get("INTCAD_CACHE_SNAPSHOT"), "INTCAD_CACHE_SNAPSHOT",
            )
            _require(snapshot.is_relative_to(runner_temp.resolve(strict=True)),
                     "snapshot is outside the runner temp")
            expected_digest = environ.get("INTCAD_CACHE_SNAPSHOT_SHA256")
            _require(type(expected_digest) is str
                     and _SHA256.fullmatch(expected_digest) is not None,
                     "invalid snapshot digest")
            expected_bytes = environ.get("INTCAD_CACHE_SNAPSHOT_BYTES")
            _require(type(expected_bytes) is str
                     and _DECIMAL.fullmatch(expected_bytes) is not None,
                     "invalid snapshot size")
            expected = int(expected_bytes)
            _require(0 < expected <= MAX_SNAPSHOT_BYTES, "snapshot size outside limit")
            info = snapshot.lstat()
            _require(stat.S_ISREG(info.st_mode) and not stat.S_ISLNK(info.st_mode)
                     and info.st_size == expected,
                     "snapshot is not the complete downloaded file")
            digest_value, size = _file_fingerprint(snapshot, check)
            _require(digest_value == expected_digest and size == expected,
                     "snapshot does not match the restore facts")
        cache = _new_cache_directory(platform, LINUX_SANDBOX_TEMP if sandbox_cache else runner_temp)
        cache_root = cache.parent
        wrapper = provision(platform, runner_temp, check)
        wrapper_root = wrapper.parent
        _require(wrapper.is_relative_to(runner_temp.resolve(strict=True)),
                 "wrapper is outside the runner temp")
        if not cold:
            if sandbox_cache:
                check()
                with snapshot.open("rb") as stream:
                    _linux_snapshot_worker("extract", cache, stdin=stream)
                check()
            else:
                extract_snapshot_file(snapshot, cache, check)
        client_env = _client_environment(platform, wrapper, cache)
        receipt, _ = _materialization(platform, runner_temp, wrapper, cache, check)
        _write_client_environment(env_file, client_env)
        _append_line(output_path, "enabled=true")
        _append_line(output_path, f"materialization={receipt}")
        return True
    except Exception:
        for root in (cache_root, wrapper_root):
            if root is not None:
                shutil.rmtree(root, ignore_errors=True)
        if env_file is not None and env_size is not None:
            try:
                with env_file.open("r+b") as stream:
                    stream.truncate(env_size)
            except OSError:
                pass
        return _fallback(output_path, FALLBACK_LINE, key="enabled")


def package_from_environment(environ=None, platform=None):
    """Write one bounded tarball of the local cache for the trusted save job."""
    environ = os.environ if environ is None else environ
    output_path = None
    snapshot = None
    try:
        platform = environ.get("INTCAD_CACHE_PLATFORM") if platform is None else platform
        _require(platform in ASSETS)
        if not _switch_enabled(environ, platform):
            return False
        output_path = _absolute_output(environ.get("GITHUB_OUTPUT"), "GITHUB_OUTPUT")
        _require(cache_permitted(environ), "only a direct desktop build packages a snapshot")
        cache, runner_temp = _valid_cache(environ, platform)
        if platform == "linux-x64":
            _require(approved_local_cache(environ, platform, environ.get("INTCAD_CACHE_RECEIPT")) is not None,
                     "Linux sandbox cache does not match the materialization receipt")
        if runner_temp not in cache.parents:
            snapshot = _pack_linux_sandbox_cache(cache, runner_temp)
        else:
            snapshot = create_snapshot(cache, runner_temp)
        size = snapshot.lstat().st_size
        _append_lines(output_path, [
            "packed=true",
            f"path={snapshot}",
            f"bytes={size}",
        ])
        return True
    except Exception:
        if snapshot is not None:
            shutil.rmtree(snapshot.parent, ignore_errors=True)
        return _fallback(output_path, SAVE_FALLBACK_LINE, key="packed")


def save_from_environment(environ=None, platform=None):
    """Validate the build job's snapshot and upload it once after success."""
    environ = os.environ if environ is None else environ
    try:
        platform = environ.get("INTCAD_CACHE_PLATFORM") if platform is None else platform
        _require(platform in ASSETS)
        if not _switch_enabled(environ, platform):
            return False
        check = _helper_deadline()
        _require(cache_permitted(environ), "only a direct desktop build saves a snapshot")
        # A key is written once: save only after this run found it absent.
        _require(environ.get("INTCAD_CACHE_RESTORE_STATE") == "cold",
                 "the snapshot key already holds a snapshot")
        key = admitted_snapshot_key(environ, platform)
        artifact = _absolute_file(
            environ.get("INTCAD_CACHE_ARTIFACT"), "INTCAD_CACHE_ARTIFACT",
        )
        validate_snapshot_file(artifact, check)
        credentials = _exchange_session(environ, platform, check, policy=session_policy("save", key))
        # Create-only, also after a cold start that was an ambiguous 403: a
        # concurrent or existing object wins (S3 answers 412).
        upload_snapshot(artifact, key, credentials, check)
        del credentials
        return True
    except Exception:
        return _fallback(None, SAVE_FALLBACK_LINE)


def main(argv=None):
    import argparse

    argv = sys.argv[1:] if argv is None else argv
    if argv[:1] == ["_linux-snapshot-worker"]:
        if len(argv) != 3:
            return 1
        try:
            _run_linux_snapshot_operation(argv[1], argv[2])
        except Exception:
            return 1
        return 0

    parser = argparse.ArgumentParser(description="Private local sccache snapshot lifecycle")
    subparsers = parser.add_subparsers(dest="command", required=True)
    for command in ("restore", "materialize", "package", "save"):
        subparser = subparsers.add_parser(command)
        subparser.add_argument("--platform", choices=tuple(ASSETS), required=True)
        if command == "materialize":
            subparser.add_argument("--sandbox-cache", action="store_true")
    args = parser.parse_args(argv)
    handlers = {
        "restore": restore_from_environment,
        "materialize": materialize_from_environment,
        "package": package_from_environment,
        "save": save_from_environment,
    }
    options = {"sandbox_cache": args.sandbox_cache} if args.command == "materialize" else {}
    handlers[args.command](platform=args.platform, **options)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
