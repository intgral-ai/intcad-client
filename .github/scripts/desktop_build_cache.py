"""Provision pinned sccache and isolate its S3 credentials from build steps.

The helper runs in two dedicated workflow steps. ``start`` downloads and
verifies the official sccache 0.18.0 asset, obtains a short-lived GitHub OIDC
session for the Client cache role, starts the cache server with that session
only in the server process, and writes only client-side server location
variables to ``GITHUB_ENV``. Clients run in client-side mode, so the compiler
stays in the build (and Linux bwrap) process while the daemon is only an S3
storage gateway. ``report`` uses those client variables to print JSON
statistics and stop the server. No credential is ever written to a file,
``GITHUB_OUTPUT``, ``GITHUB_ENV``, or a build child environment.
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
import sys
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
MAX_STATS_BYTES = 1024 * 1024
MAX_OIDC_BYTES = 32 * 1024
MAX_STS_BYTES = 64 * 1024
TIMEOUT_SECONDS = 30
SERVER_READY_SECONDS = 15
CACHE_SIZE = "2G"
SERVER_PORT = "4226"

BUCKET = "intgral-intcad-ci-cache-568714296605-eu-west-2"
REGION = "eu-west-2"
ROLE = "arn:aws:iam::568714296605:role/IntCAD-Client-CI-Cache"
ROLE_DURATION = 3600
STS_ENDPOINT = "https://sts.eu-west-2.amazonaws.com/"
AUDIENCE = "sts.amazonaws.com"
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
STATS_PREFIX = "INTCAD_SCCACHE_STATS "
CLIENT_KEYS = (
    "RUSTC_WRAPPER",
    "SCCACHE_SERVER_UDS",
    "SCCACHE_SERVER_PORT",
    "SCCACHE_IDLE_TIMEOUT",
    # Client-side mode runs the compiler in the build (and Linux sandbox)
    # process; the credentialed daemon is only an S3 storage gateway.
    "SCCACHE_CLIENT_SIDE",
)
_CREDENTIAL_KEYS = ("AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN")
_SAFE_ENV_KEYS = (
    "PATH", "SYSTEMROOT", "WINDIR", "TEMP", "TMP", "TMPDIR", "HOME", "USERPROFILE",
)
_SHA256 = re.compile(r"[0-9a-f]{64}")
_DECIMAL = re.compile(r"[1-9][0-9]{0,19}")
_SHA40 = re.compile(r"[0-9a-f]{40}")
_PRINTABLE = re.compile(r"[\x21-\x7e]{1,4096}")
_OIDC_HOST = re.compile(
    r"(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)*actions\.githubusercontent\.com",
    re.ASCII,
)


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
PREFIXES = {
    "linux-x64": (
        "client-private/d2/sccache/release-v1/"
        "linux-x86_64-ubuntu2204-rust1.99.1-sccache0.18.0/"
    ),
    "windows-x64": (
        "client-private/d2/sccache/release-v1/"
        "windows-x86_64-windows2025-rust1.99.1-sccache0.18.0/"
    ),
    "macos-arm64": (
        "client-private/d2/sccache/release-v1/"
        "macos-aarch64-macos15-rust1.99.1-sccache0.18.0/"
    ),
}


class CacheError(ValueError):
    """The pinned cache could not be provisioned or started safely."""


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


def _safe_member_name(name):
    if type(name) is not str or not name or "\\" in name or "\x00" in name:
        raise CacheError("invalid sccache member")
    relative = PurePosixPath(name)
    _require(
        relative.parts
        and not relative.is_absolute()
        and all(part not in ("", ".", "..") for part in relative.parts),
        "unsafe sccache member",
    )


def _tar_member(raw, member_name):
    _safe_member_name(member_name)
    found = None
    try:
        with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as archive:
            members = archive.getmembers()
            _require(len(members) == 1, "sccache archive must contain exactly one member")
            member = members[0]
            _require(member.name == member_name, "sccache archive member differs")
            _safe_member_name(member.name)
            _require(
                member.isreg()
                and not member.isdir()
                and not member.issym()
                and not member.islnk(),
                "sccache member is not a regular file",
            )
            _require(0 < member.size <= MAX_BINARY_BYTES, "invalid sccache member size")
            source = archive.extractfile(member)
            _require(source is not None)
            with source:
                content = source.read(MAX_BINARY_BYTES + 1)
            _require(0 < len(content) == member.size <= MAX_BINARY_BYTES)
            found = content
    except CacheError:
        raise
    except (tarfile.TarError, EOFError, OSError, ValueError, UnicodeError):
        raise CacheError("invalid sccache archive") from None
    _require(found is not None)
    return found


def _zip_member(raw, member_name):
    _safe_member_name(member_name)
    found = None
    try:
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            members = archive.infolist()
            _require(len(members) == 1, "sccache archive must contain exactly one member")
            member = members[0]
            _require(member.filename == member_name, "sccache archive member differs")
            _safe_member_name(member.filename)
            mode = member.external_attr >> 16
            _require(not member.is_dir(), "sccache member is a directory")
            _require(stat.S_IFMT(mode) not in (stat.S_IFLNK, stat.S_IFDIR),
                     "sccache member is not a regular file")
            _require(not member.flag_bits & 1, "encrypted sccache member")
            _require(0 < member.file_size <= MAX_BINARY_BYTES, "invalid sccache member size")
            content = archive.read(member)
            _require(0 < len(content) == member.file_size <= MAX_BINARY_BYTES)
            found = content
    except CacheError:
        raise
    except (zipfile.BadZipFile, EOFError, OSError, ValueError, UnicodeError):
        raise CacheError("invalid sccache archive") from None
    _require(found is not None)
    return found


def _archive_member(raw, platform, member_name=None):
    _require(platform in ASSETS)
    asset = ASSETS[platform]
    expected = asset.member if member_name is None else member_name
    if asset.kind == "zip":
        return _zip_member(raw, expected)
    return _tar_member(raw, expected)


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


def provision_archive(raw, root, platform, *, archive_sha256=None, member_name=None,
                      version_probe=None):
    """Verify one exact member and write it into a new private directory."""
    _require(platform in ASSETS)
    _require(type(raw) is bytes and 0 < len(raw) <= MAX_ARCHIVE_BYTES)
    expected_digest = ASSETS[platform].archive_sha256 if archive_sha256 is None else archive_sha256
    _require(type(expected_digest) is str and _SHA256.fullmatch(expected_digest) is not None)
    # Verify the complete archive before any parser sees it.
    _require(sha256(raw).hexdigest() == expected_digest, "wrong sccache archive digest")
    content = _archive_member(raw, platform, member_name)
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


def _runtime_directory(platform, runner_temp):
    if platform == "windows-x64":
        return Path(tempfile.mkdtemp(prefix=f"intcad-sccache-run-{platform}-", dir=runner_temp))
    # The Linux sandbox source path must be traversable by the unprivileged
    # bwrap process; a private RUNNER_TEMP parent is not.
    return Path(tempfile.mkdtemp(prefix=f"intcad-sccache-run-{platform}-", dir="/tmp"))


def _location(platform, runtime):
    if platform == "windows-x64":
        return {"SCCACHE_SERVER_PORT": SERVER_PORT}
    return {"SCCACHE_SERVER_UDS": str(Path(runtime) / "sccache.sock")}


def server_environment(platform, credentials, wrapper, runtime):
    """Build the server-only environment; this is the only credential holder."""
    _require(platform in ASSETS)
    _require(set(credentials) == set(_CREDENTIAL_KEYS))
    _require(all(_PRINTABLE.fullmatch(value) for value in credentials.values()))
    runtime = Path(runtime)
    wrapper = Path(wrapper)
    _require(runtime.is_absolute() and wrapper.is_absolute())
    return _safe_environment() | {
        "HOME": str(runtime / "home"),
        "USERPROFILE": str(runtime / "home"),
        "TMPDIR": str(runtime / "tmp"),
        "TEMP": str(runtime / "tmp"),
        "TMP": str(runtime / "tmp"),
        "AWS_ACCESS_KEY_ID": credentials["AWS_ACCESS_KEY_ID"],
        "AWS_SECRET_ACCESS_KEY": credentials["AWS_SECRET_ACCESS_KEY"],
        "AWS_SESSION_TOKEN": credentials["AWS_SESSION_TOKEN"],
        "AWS_REGION": REGION,
        "AWS_DEFAULT_REGION": REGION,
        "AWS_CONFIG_FILE": os.devnull,
        "AWS_SHARED_CREDENTIALS_FILE": os.devnull,
        "AWS_EC2_METADATA_DISABLED": "true",
        "SCCACHE_BUCKET": BUCKET,
        "SCCACHE_REGION": REGION,
        "SCCACHE_S3_USE_SSL": "true",
        "SCCACHE_S3_KEY_PREFIX": PREFIXES[platform],
        "SCCACHE_S3_RW_MODE": "READ_WRITE",
        "SCCACHE_DIR": str(runtime / "cache"),
        "SCCACHE_CACHE_SIZE": CACHE_SIZE,
        "SCCACHE_IDLE_TIMEOUT": "0",
        "RUSTC_WRAPPER": str(wrapper),
    } | _location(platform, runtime)


def client_environment(platform, wrapper, runtime):
    """Build the credential-free environment that later steps may receive."""
    _require(platform in ASSETS)
    runtime = Path(runtime)
    _require(runtime.is_absolute() and Path(wrapper).is_absolute())
    return {
        "RUSTC_WRAPPER": str(wrapper),
        "SCCACHE_IDLE_TIMEOUT": "0",
        "SCCACHE_CLIENT_SIDE": "1",
    } | _location(platform, runtime)


def _subprocess_environment(extra):
    return _safe_environment() | dict(extra)


def _stats_payload(client_env, cwd=None):
    wrapper = client_env.get("RUSTC_WRAPPER")
    _require(type(wrapper) is str and Path(wrapper).is_absolute())
    env = _subprocess_environment(client_env) | {"SCCACHE_NO_DAEMON": "1"}
    try:
        result = subprocess.run(
            [wrapper, "--show-stats", "--stats-format=json"],
            cwd=cwd or tempfile.gettempdir(), env=env, stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            timeout=TIMEOUT_SECONDS, check=False,
        )
    except (OSError, subprocess.SubprocessError):
        raise CacheError("sccache stats unavailable") from None
    _require(result.returncode == 0 and 0 < len(result.stdout) <= MAX_STATS_BYTES)
    try:
        payload = json.loads(result.stdout.decode("utf-8"))
    except (UnicodeDecodeError, ValueError):
        raise CacheError("invalid sccache stats") from None
    _require(type(payload) is dict)
    return payload


def _stop_server(client_env):
    wrapper = client_env.get("RUSTC_WRAPPER")
    if type(wrapper) is not str:
        return
    try:
        subprocess.run(
            [wrapper, "--stop-server"],
            cwd=tempfile.gettempdir(),
            env=_subprocess_environment(client_env) | {"SCCACHE_NO_DAEMON": "1"},
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            timeout=TIMEOUT_SECONDS, check=False,
        )
    except (OSError, subprocess.SubprocessError):
        pass


def _prepare_socket(runtime, platform):
    if platform == "windows-x64":
        return
    runtime = Path(runtime)
    socket_path = runtime / "sccache.sock"
    info = socket_path.lstat()
    _require(stat.S_ISSOCK(info.st_mode), "missing sccache server socket")
    # The outer server stays outside the bwrap sandbox. The sandbox reaches
    # only this local socket; it never receives S3 credentials.
    runtime.chmod(0o755)
    socket_path.chmod(0o666)


def _start_server(wrapper, server_env, client_env, runtime):
    try:
        result = subprocess.run(
            [str(wrapper), "--start-server"], cwd=Path(runtime), env=server_env,
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            timeout=TIMEOUT_SECONDS, check=False,
        )
    except (OSError, subprocess.SubprocessError):
        raise CacheError("sccache server did not start") from None
    _require(result.returncode == 0, "sccache server did not start")
    deadline = time.monotonic() + SERVER_READY_SECONDS
    while True:
        try:
            _stats_payload(client_env, cwd=runtime)
            return
        except CacheError:
            if time.monotonic() >= deadline:
                raise CacheError("sccache server did not answer") from None
            time.sleep(0.2)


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
    run_id = environ.get("GITHUB_RUN_ID")
    sha = environ.get("GITHUB_SHA")
    actor = environ.get("GITHUB_ACTOR_ID")
    attempt = environ.get("GITHUB_RUN_ATTEMPT")
    _require(_DECIMAL.fullmatch(run_id or "") is not None
             and _SHA40.fullmatch(sha or "") is not None
             and _DECIMAL.fullmatch(actor or "") is not None
             and attempt == "1")
    expected = {
        "iss": "https://token.actions.githubusercontent.com",
        "aud": AUDIENCE,
        "sub": SUBJECT,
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
        and claims.get("event_name") in EVENTS
        and claims.get("workflow_ref") in ALLOWED_WORKFLOW_REFS
        and claims.get("job_workflow_ref") in ALLOWED_WORKFLOW_REFS,
        "GitHub OIDC claims do not match the protected Client run",
    )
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
    _require(set(client_env) <= set(CLIENT_KEYS))
    lines = []
    # Wrapper last: a partial write must leave the build unwrapped rather than
    # pointing it at an unreachable server.
    order = [key for key in CLIENT_KEYS if key != "RUSTC_WRAPPER"] + ["RUSTC_WRAPPER"]
    for key in order:
        if key in client_env:
            value = client_env[key]
            _require(type(value) is str and value and not any(c in value for c in "\r\n\0"))
            lines.append(f"{key}={value}")
    _require(lines)
    with env_file.open("a", encoding="utf-8") as output:
        for line in lines:
            print(line, file=output)


def _fallback(output_path):
    print(FALLBACK_LINE, flush=True)
    if output_path is not None:
        try:
            _append_line(output_path, "enabled=false")
        except OSError:
            pass
    return False


def start_from_environment(environ=None, platform=None):
    """Provision, assume the fixed role, and start one credential-held server.

    Any failure is a fallback: the build step receives no wrapper and runs
    normally. The function never raises for an expected cache failure.
    """
    environ = os.environ if environ is None else environ
    output_path = None
    try:
        platform = environ.get("INTCAD_CACHE_PLATFORM") if platform is None else platform
        _require(platform in ASSETS)
        runner_temp = _absolute_directory(environ.get("RUNNER_TEMP"), "RUNNER_TEMP")
        env_file = _absolute_output(environ.get("GITHUB_ENV"), "GITHUB_ENV")
        output_path = _absolute_output(environ.get("GITHUB_OUTPUT"), "GITHUB_OUTPUT")
        wrapper = provision(platform, runner_temp)
        runtime = _runtime_directory(platform, runner_temp)
        for name in ("cache", "home", "tmp"):
            (runtime / name).mkdir(mode=0o700)
        client_env = None
        try:
            credentials = _exchange_session(environ, platform)
            client_env = client_environment(platform, wrapper, runtime)
            server_env = server_environment(platform, credentials, wrapper, runtime)
            _start_server(wrapper, server_env, client_env, runtime)
            _prepare_socket(runtime, platform)
            _append_line(output_path, "enabled=true")
            _write_client_environment(env_file, client_env)
            return True
        except Exception:
            if client_env is not None:
                _stop_server(client_env)
            shutil.rmtree(runtime, ignore_errors=True)
            raise
    except Exception:
        return _fallback(output_path)


def report_from_environment(environ=None):
    """Print one JSON stats line, then stop the server, with no credentials."""
    environ = os.environ if environ is None else environ
    client_env = {key: environ[key] for key in CLIENT_KEYS if key in environ}
    if (
        type(client_env.get("RUSTC_WRAPPER")) is not str
        or not Path(client_env["RUSTC_WRAPPER"]).is_absolute()
        or not ({"SCCACHE_SERVER_UDS", "SCCACHE_SERVER_PORT"} & set(client_env))
    ):
        return True
    try:
        payload = _stats_payload(client_env)
        print(STATS_PREFIX + json.dumps(payload, separators=(",", ":"), sort_keys=True), flush=True)
    except Exception:
        pass
    finally:
        _stop_server(client_env)
    return True


def main(argv=None):
    import argparse

    parser = argparse.ArgumentParser(description="Pinned isolated sccache cache lifecycle")
    subparsers = parser.add_subparsers(dest="command", required=True)
    for command in ("start", "report"):
        subparser = subparsers.add_parser(command)
        subparser.add_argument("--platform", choices=tuple(ASSETS), required=True)
    args = parser.parse_args(argv)
    if args.command == "start":
        start_from_environment(platform=args.platform)
    else:
        report_from_environment()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
