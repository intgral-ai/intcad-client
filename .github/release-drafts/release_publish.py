"""Control-only publication preflight, signing and release publication.

The protected ``publish_preflight`` job and the reusable ``release-publish.yml``
``publish`` job run this module. It never executes candidate code: the control
checkout is read through Git blobs at ``github.workflow_sha`` and the admitted
candidate checkout is only read as data. Tokens and signing secrets are removed
from both the supplied environment and ``os.environ`` before any subprocess.

Commands:
- ``preflight`` reads the public distribution repository anonymously
  (visibility, default branch, published releases, tags and a required
  ``releases/latest`` strictly older than the admitted version) and reads the
  Client's own ``release-signing`` branch policy with ``github.token``. It
  records immutable releases as ``unknown`` with a warning because that setting
  needs admin read.
- ``prepare`` downloads ``intcad-release-manifest`` and every file it lists by
  artifact ID and outer digest, verifies the manifest against the trusted
  admission and rebuilt bytes, and writes the private publication folder.
- ``sign`` signs ``SHA256SUMS.txt`` with the locked minisign 0.12 entry and
  validates the embedded candidate key, the control constant and the exact
  trusted comment.
- ``publish`` repeats the preflight including drafts, creates a draft from the
  Python-written JSON body, uploads the 18 assets, reads each back by metadata
  and bytes, verifies the signature again, publishes as latest, reads back the
  release, latest release and tag, and writes the release record.
- ``cleanup`` deletes only the draft recorded by this job and only while it is
  still a draft.
- ``probe`` signs a throwaway file with the locked minisign 0.12 entry, verifies
  it against the trusted control key and checks the exact probe comment.
- ``draft-rehearsal`` runs the publication preflight with drafts included,
  creates a draft release tagged ``rehearsal-<run_id>`` with a fixed small
  asset set whose checksum list is signed with the trusted comment
  ``Intcad rehearsal-<run_id>``, reads the draft and its assets back, verifies
  the signature again, and deletes the draft and its tag. It never publishes.
- ``draft-cleanup`` deletes only the rehearsal draft and tag recorded by this
  job, while the release is still a draft.

Network calls retry three times with backoff on timeouts and 5xx responses,
never on 4xx responses or digest mismatches.
"""

from __future__ import annotations

import argparse
import base64
from datetime import datetime, timezone
from dataclasses import dataclass
import hashlib
from io import BytesIO
import json
import os
from pathlib import Path
import re
import socket
import stat
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.parse import quote, urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener
from zipfile import BadZipFile, ZipFile

SCRIPTS = Path(__file__).resolve().parent.parent / "scripts"
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import build_info_record  # noqa: E402
import client_release_contract as contract_module  # noqa: E402
import control_git  # noqa: E402
import flatpak_git  # noqa: E402
import linux_build_payload as payload  # noqa: E402
import linux_tarball_workflow as intake  # noqa: E402
from native_package_workflow import ClientArtifactRedirect  # noqa: E402
import package_inputs  # noqa: E402
import package_inputs_workflow as inputs_flow  # noqa: E402
import package_tools  # noqa: E402
import release_rehearsal as rehearsal  # noqa: E402
import release_stage  # noqa: E402


Refused = intake.Refused
_require = intake._require
SHA = intake.SHA
BARE_SHA = intake.BARE_SHA
COMMIT = intake.COMMIT
POSITIVE = intake.POSITIVE

REPOSITORY = payload.REPOSITORY
REPOSITORY_ID = payload.REPOSITORY_ID
DIST_REPO = "intgral-ai/intcad-releases"
CALLER_WORKFLOW_REF = release_stage.CALLER_WORKFLOW_REF
VERIFY_WORKFLOW_REF = (
    f"{REPOSITORY}/.github/workflows/verify-release-secrets.yml@refs/heads/main")
CONTROL_ENV = "INTCAD_RELEASE_PUBLISH_CONTROL"
CANDIDATE_ENV = "INTCAD_RELEASE_PUBLISH_CANDIDATE"
CLIENT_TOKEN_ENV = "INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN"
ARTIFACT_TOKEN_ENV = "INTCAD_RELEASE_PUBLISH_ARTIFACT_TOKEN"
INSTALLATION_TOKEN_ENV = "INTCAD_RELEASE_PUBLISH_INSTALLATION_TOKEN"
WRITE_TOKEN_ENV = "INTCAD_RELEASE_PUBLISH_WRITE_TOKEN"
VERSION_ENV = "INTCAD_RELEASE_PUBLISH_VERSION"
SOURCE_REVISION_ENV = "INTCAD_RELEASE_PUBLISH_SOURCE_REVISION"
MANIFEST_ARTIFACT_ID_ENV = "INTCAD_RELEASE_PUBLISH_MANIFEST_ARTIFACT_ID"
MANIFEST_ARCHIVE_SHA256_ENV = "INTCAD_RELEASE_PUBLISH_MANIFEST_ARCHIVE_SHA256"
MANIFEST_SHA256_ENV = "INTCAD_RELEASE_PUBLISH_MANIFEST_SHA256"
DRAFT_REHEARSAL_ENV = "INTCAD_RELEASE_DRAFT_REHEARSAL"
MINISIGN_SECRET_KEY = "MINISIGN_SECRET_KEY"
MINISIGN_PASSWORD = "MINISIGN_PASSWORD"
_SENSITIVE_NAMES = (
    CLIENT_TOKEN_ENV, ARTIFACT_TOKEN_ENV, INSTALLATION_TOKEN_ENV,
    WRITE_TOKEN_ENV, MINISIGN_SECRET_KEY, MINISIGN_PASSWORD,
)

CONTRACT_RELATIVE = ".github/release-drafts/client_release_formats.v1.json"
TOOL_LOCK_RELATIVE = ".github/release-drafts/package_tools.lock.json"
VERIFY_RELATIVE = ".github/workflows/verify-release-secrets.yml"
TRUSTED_KEY_RELATIVE = "desktop/crates/ui-egui/src/update/trusted-release-key.pub"
CONTROL_CONSTANT = "TRUSTED_RELEASE_KEY"
MANIFEST_ARTIFACT_NAME = "intcad-release-manifest"
MANIFEST_NAME = "manifest.json"
SUMS_NAME = "SHA256SUMS"
SUMS_TXT_NAME = "SHA256SUMS.txt"
SIGNATURE_NAME = "SHA256SUMS.txt.minisig"
TAR_HANDOFF_NAME = "tar-handoff.json"
WORK_NAME = "intcad-release-publish"
PROBE_WORK_NAME = "intcad-release-probe"
DRAFT_REHEARSAL_WORK_NAME = "intcad-release-draft-rehearsal"
DRAFT_REHEARSAL_STATE_NAME = "rehearsal-draft.json"
DRAFT_REHEARSAL_KIND = "intcad-client-release-draft-rehearsal"
REHEARSAL_TAG_PREFIX = "rehearsal-"
REHEARSAL_TRUSTED_PREFIX = "Intcad rehearsal-"
PROBE_TRUSTED_PREFIX = "Intcad probe-"
REHEARSAL_PROBE_NAME = "rehearsal.txt"
REHEARSAL_ASSET_NAMES = (
    SUMS_TXT_NAME, SIGNATURE_NAME, REHEARSAL_PROBE_NAME)
REHEARSAL_DRAFT_BODY = (
    "Intcad draft release rehearsal; safe to delete.\n")
MAX_REHEARSAL_ASSET_BYTES = 1024 * 1024
TOOL_NAME = "minisign"
TOOL_VERSION = "0.12"

MAX_JSON_BYTES = 4 * 1024 * 1024
MAX_MANIFEST_BYTES = release_stage.MAX_MANIFEST_BYTES
MAX_SUMS_BYTES = release_stage.MAX_SUMS_BYTES
MAX_NOTES_BYTES = release_stage.MAX_NOTES_BYTES
MAX_MANIFEST_ARCHIVE_BYTES = 2 * 1024 * 1024
MAX_SIGNATURE_BYTES = 4096
MAX_STATE_BYTES = 512 * 1024
MAX_KEY_BYTES = 4096
MAX_PAGES = 20
MAX_RELEASES = 1000
MAX_ASSETS = 100
RELEASES_PAGE_SIZE = 100
RELEASES_RESPONSE_LIMIT = 4 * 1024 * 1024
U64_MAX = (1 << 64) - 1
MAX_ATTEMPTS = 4  # initial request plus three retries
BACKOFF_SECONDS = (1.0, 2.0, 4.0)
REQUEST_TIMEOUT = 30.0
UPLOAD_TIMEOUT = 300.0
DOWNLOAD_TIMEOUT = 60.0
MINISIGN_TIMEOUT = 60.0

PREFLIGHT_REFUSED = "Release preflight refused."
PREFLIGHT_FAILED = "Release preflight failed: unexpected control error."
PREFLIGHT_PASS = (
    "PASS: release preflight verified; no signing or publication.")
PREPARE_REFUSED = "Release publication refused."
PREPARE_FAILED = "Release publication failed: unexpected control error."
PREPARE_PASS = (
    "PASS: release files prepared and verified; no signing or publication.")
SIGN_REFUSED = "Release signing refused."
SIGN_FAILED = "Release signing failed: unexpected control error."
SIGN_PASS = "PASS: checksum list signed and verified."
PUBLISH_REFUSED = "Release publication refused."
PUBLISH_FAILED = "Release publication failed: unexpected control error."
PUBLISH_PASS = "PASS: release published and recorded."
CLEANUP_REFUSED = "Release cleanup refused."
CLEANUP_FAILED = "Release cleanup failed."
CLEANUP_PASS = "PASS: release cleanup complete."
PROBE_REFUSED = "Release key probe refused."
PROBE_FAILED = "Release key probe failed: unexpected control error."
PROBE_PASS = "PASS: the migrated key signs for the embedded release key."
DRAFT_REHEARSAL_REFUSED = "Draft rehearsal refused."
DRAFT_REHEARSAL_FAILED = "Draft rehearsal failed: unexpected control error."
DRAFT_REHEARSAL_PASS = "PASS: draft rehearsal created, verified and deleted."
DRAFT_REHEARSAL_CLEANUP_REFUSED = "Draft rehearsal cleanup refused."
DRAFT_REHEARSAL_CLEANUP_FAILED = "Draft rehearsal cleanup failed."
DRAFT_REHEARSAL_CLEANUP_PASS = (
    "PASS: draft rehearsal cleanup complete.")

_USER_AGENT = "intcad-client-release-publish"
_STABLE_VERSION = re.compile(
    r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)")
_SEMVER = re.compile(
    r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
    r"(?:-((?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*)"
    r"(?:\.(?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*))*))?"
    r"(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?")
_PUBLIC_KEY = re.compile(r"[A-Za-z0-9+/]{56}")
_TAG = re.compile(r"v[0-9A-Za-z.-]+")
_ID = r"[1-9][0-9]{0,19}"
_PAGE = r"[1-9][0-9]{0,2}"
_REHEARSAL_TAG = rf"rehearsal-{_ID}"
_ACTIONS_ROUTE = (
    rf"repos/{re.escape(REPOSITORY)}/actions/")
_CLIENT_ROUTE = rf"repos/{re.escape(REPOSITORY)}"
_DIST_ROUTE = rf"repos/{re.escape(DIST_REPO)}"
_DOWNLOAD_HOSTS = frozenset({
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
})
_DIRECT_HOSTS = frozenset({"api.github.com", "uploads.github.com"})

_GET_API_ROUTES = (
    re.compile(rf"{_ACTIONS_ROUTE}runs/{_ID}/artifacts\?per_page=100&page={_PAGE}"),
    re.compile(rf"{_ACTIONS_ROUTE}artifacts/{_ID}(?:/zip)?"),
    re.compile(_DIST_ROUTE),
    re.compile(rf"{_CLIENT_ROUTE}/environments/release-signing"),
    re.compile(
        rf"{_CLIENT_ROUTE}/environments/release-signing/"
        rf"deployment-branch-policies\?per_page=100&page={_PAGE}"),
    re.compile(rf"{_DIST_ROUTE}/git/ref/tags/(?:v[0-9A-Za-z.%-]+|{_REHEARSAL_TAG})"),
    re.compile(rf"{_DIST_ROUTE}/releases/latest"),
    re.compile(rf"{_DIST_ROUTE}/releases\?per_page={RELEASES_PAGE_SIZE}&page={_PAGE}"),
    re.compile(rf"{_DIST_ROUTE}/releases/{_ID}"),
    re.compile(rf"{_DIST_ROUTE}/releases/{_ID}/assets\?per_page=100&page={_PAGE}"),
    re.compile(rf"{_DIST_ROUTE}/releases/assets/{_ID}"),
    re.compile(rf"installation/repositories\?per_page=100&page={_PAGE}"),
)
_POST_API_ROUTES = (
    re.compile(rf"{_DIST_ROUTE}/releases"),
)
_PATCH_API_ROUTES = (
    re.compile(rf"{_DIST_ROUTE}/releases/{_ID}"),
)
_DELETE_API_ROUTES = (
    re.compile(rf"{_DIST_ROUTE}/releases/{_ID}"),
    re.compile(rf"{_DIST_ROUTE}/git/refs/tags/{_REHEARSAL_TAG}"),
)
_POST_UPLOAD_ROUTES = (
    re.compile(rf"{_DIST_ROUTE}/releases/{_ID}/assets\?name=[A-Za-z0-9%._~-]+"),
)


class ResponseTooLarge(Refused):
    """A GitHub response exceeded the byte limit its caller set."""


# The fixed category of an over-cap intcad-releases release listing. It names
# no route, token or response content, and both CLIs print it as it is.
RELEASE_LISTING_REFUSED = (
    "Release listing refused: the intcad-releases release listing exceeds "
    "its fixed response, page or entry cap; refusing to truncate.")


class ReleaseListingOverCap(Refused):
    """The release listing exceeded RELEASES_RESPONSE_LIMIT or its page cap."""

    def __init__(self):
        super().__init__(RELEASE_LISTING_REFUSED)


class StaleDraftRefused(Refused):
    """A stale draft blocks publication and its identity is safe to report."""


class DraftCreateRefused(Refused):
    """An uncertain draft creation could not be reconciled to one owned draft."""


class _DraftUncertain(Exception):
    """The draft create request may have reached GitHub without a response."""


class _UncertainRequest(Exception):
    """A transport failure where the server may have applied the request."""


@dataclass(frozen=True)
class TransportResponse:
    status: int
    body: bytes = b""


def sha256_bytes(raw):
    _require(type(raw) is bytes, "invalid bytes for digest")
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def _canonical(document):
    return json.dumps(
        document, sort_keys=True, separators=(",", ":")).encode("utf-8")


def _write_private_json(path, document):
    intake._write_private(Path(path), _canonical(document) + b"\n")


def _read_private_json(path, limit, label):
    raw = intake._read_regular(Path(path), limit, label)
    document = intake._json(raw, label)
    _require(raw == _canonical(document) + b"\n",
             f"{label} is not canonical JSON")
    return document


def _new_directory(path):
    try:
        path.mkdir(mode=0o700)
    except FileExistsError:
        raise Refused("release publish directory already exists") from None
    except OSError:
        raise Refused("release publish directory cannot be created") from None
    path.chmod(0o700)
    return path


def _work_root(environ, *, create, name=WORK_NAME):
    runner_temp = inputs_flow._path_env(
        environ, "RUNNER_TEMP", "runner temporary")
    root = runner_temp / name
    _require(not root.is_symlink(), "release publish work directory is a link")
    if create:
        try:
            root.mkdir(mode=0o700)
        except FileExistsError:
            raise Refused("release publish work directory already exists") from None
        except OSError:
            raise Refused("release publish work directory cannot be created") from None
        root.chmod(0o700)
    else:
        _require(root.is_dir() and not root.is_symlink(),
                 "release publish work directory is missing")
        info = root.lstat()
        _require(stat.S_ISDIR(info.st_mode)
                 and not (stat.S_IMODE(info.st_mode) & 0o077),
                 "release publish work directory is not private")
    return root


def _optional_work_root(environ, *, name=WORK_NAME):
    runner_temp = inputs_flow._path_env(
        environ, "RUNNER_TEMP", "runner temporary")
    root = runner_temp / name
    if not os.path.lexists(root):
        return None
    _require(root.is_dir() and not root.is_symlink(),
             "release publish work directory is invalid")
    info = root.lstat()
    _require(stat.S_ISDIR(info.st_mode)
             and not (stat.S_IMODE(info.st_mode) & 0o077),
             "release publish work directory is not private")
    return root


def _take_sensitive(environ):
    source = os.environ if environ is None else environ
    env = dict(source)
    values = {name: None for name in _SENSITIVE_NAMES}
    sensitive = []
    for name in env:
        upper = name.upper()
        if name in _SENSITIVE_NAMES or upper.endswith((
                "_TOKEN", "_SECRET", "_SECRET_KEY", "_PASSWORD",
                "_PRIVATE_KEY")):
            sensitive.append(name)
    for name in sensitive:
        value = env.pop(name, None)
        if name in values:
            values[name] = value
        if environ is not None and environ is not os.environ:
            environ.pop(name, None)
        os.environ.pop(name, None)
    return env, values


def _env_text(environ, name, pattern=None):
    value = environ.get(name)
    _require(type(value) is str and bool(value), f"missing {name}")
    if pattern is not None:
        _require(intake._matches(pattern, value), f"invalid {name}")
    return value


def _env_number(environ, name):
    return int(_env_text(environ, name, POSITIVE))


def _trusted_context(environ):
    run_id = _env_number(environ, "GITHUB_RUN_ID")
    attempt = _env_number(environ, "GITHUB_RUN_ATTEMPT")
    workflow_sha = _env_text(environ, "GITHUB_WORKFLOW_SHA", COMMIT)
    _require(attempt == 1, "release publication requires the first attempt")
    caller_ref = environ.get("GITHUB_WORKFLOW_REF")
    _require(caller_ref in (CALLER_WORKFLOW_REF, rehearsal.REHEARSAL_CALLER_REF),
             "release publication requires the protected release caller")
    try:
        caller = rehearsal.purpose_from_environ(environ)
    except ValueError as error:
        raise Refused(str(error)) from None
    _require(environ.get("GITHUB_EVENT_NAME") in (
        "workflow_dispatch", "workflow_call"),
        "release publication requires a protected dispatch or call")
    _require(environ.get("GITHUB_REPOSITORY") == REPOSITORY
             and _env_number(environ, "GITHUB_REPOSITORY_ID") == REPOSITORY_ID,
             "wrong release publication repository")
    _require(environ.get("GITHUB_REF") == "refs/heads/main"
             and environ.get("GITHUB_REF_PROTECTED") == "true",
             "release publication requires protected main")
    _require(_env_number(environ, "GITHUB_ACTOR_ID") == payload.ACTOR_ID,
             "wrong release publication actor")
    return {
        "run_id": run_id, "attempt": attempt,
        "workflow_sha": workflow_sha,
        "purpose": caller["purpose"], "lane": caller["lane"],
    }


def _require_release_context(context, operation="publication"):
    _require(context.get("purpose", "release") != "rehearsal",
             f"release {operation} refuses a rehearsal binding")
    return context


def _verify_context(environ):
    run_id = _env_number(environ, "GITHUB_RUN_ID")
    attempt = _env_number(environ, "GITHUB_RUN_ATTEMPT")
    workflow_sha = _env_text(environ, "GITHUB_WORKFLOW_SHA", COMMIT)
    _require(attempt == 1, "release verification requires the first attempt")
    _require(environ.get("GITHUB_WORKFLOW_REF") == VERIFY_WORKFLOW_REF,
             "release verification requires the protected verify caller")
    _require(environ.get("GITHUB_EVENT_NAME") == "workflow_dispatch",
             "release verification requires a protected manual dispatch")
    _require(environ.get("GITHUB_REPOSITORY") == REPOSITORY
             and _env_number(environ, "GITHUB_REPOSITORY_ID") == REPOSITORY_ID,
             "wrong release verification repository")
    _require(environ.get("GITHUB_REF") == "refs/heads/main"
             and environ.get("GITHUB_REF_PROTECTED") == "true",
             "release verification requires protected main")
    _require(_env_number(environ, "GITHUB_ACTOR_ID") == payload.ACTOR_ID,
             "wrong release verification actor")
    return {
        "run_id": run_id, "attempt": attempt, "workflow_sha": workflow_sha,
    }


def _draft_rehearsal_context(environ):
    context = _verify_context(environ)
    _require(environ.get(DRAFT_REHEARSAL_ENV) == "true",
             "draft rehearsal requires the explicit manual input")
    return context


def _stable_version(value):
    if type(value) is not str or _STABLE_VERSION.fullmatch(value) is None:
        return False
    parsed = _parse_version(value)
    return (parsed is not None and not parsed[3] and not parsed[4]
            and value == value.strip() and not value.startswith("v"))


def _parse_u64(text):
    if type(text) is not str or not text or len(text) > 20:
        return None
    if len(text) > 1 and text.startswith("0"):
        return None
    value = int(text)
    return value if 0 <= value <= U64_MAX else None


def _parse_version(value):
    if type(value) is not str:
        return None
    text = value.strip()
    if text.startswith("v"):
        text = text[1:]
    match = _SEMVER.fullmatch(text)
    if match is None:
        return None
    major = _parse_u64(match.group(1))
    minor = _parse_u64(match.group(2))
    patch = _parse_u64(match.group(3))
    if major is None or minor is None or patch is None:
        return None
    prerelease = tuple(match.group(4).split(".")) if match.group(4) else ()
    build = tuple(match.group(5).split(".")) if match.group(5) else ()
    return (major, minor, patch, prerelease, build)


def _comparable(version):
    major, minor, patch, prerelease, _build = version
    if prerelease and prerelease[0].startswith("nightly"):
        prerelease = ()
    return (major, minor, patch, prerelease, ())


def _all_digits(value):
    return bool(value) and all("0" <= char <= "9" for char in value)


def _compare_prerelease(left, right):
    if not left and not right:
        return 0
    if not left:
        return 1
    if not right:
        return -1
    for index in range(max(len(left), len(right))):
        if index >= len(left):
            return -1
        if index >= len(right):
            return 1
        first, second = left[index], right[index]
        first_num, second_num = _all_digits(first), _all_digits(second)
        if first_num and second_num:
            if len(first) != len(second):
                return -1 if len(first) < len(second) else 1
            if first != second:
                return -1 if first < second else 1
        elif first_num != second_num:
            return -1 if first_num else 1
        elif first != second:
            return -1 if first < second else 1
    return 0


def _compare_build(left, right):
    if not left and not right:
        return 0
    if not left:
        return -1
    if not right:
        return 1
    for index in range(max(len(left), len(right))):
        if index >= len(left):
            return -1
        if index >= len(right):
            return 1
        first, second = left[index], right[index]
        first_num, second_num = _all_digits(first), _all_digits(second)
        if first_num and second_num:
            first_trimmed = first.lstrip("0")
            second_trimmed = second.lstrip("0")
            if len(first_trimmed) != len(second_trimmed):
                return -1 if len(first_trimmed) < len(second_trimmed) else 1
            if first_trimmed != second_trimmed:
                return -1 if first_trimmed < second_trimmed else 1
            if len(first) != len(second):
                return -1 if len(first) < len(second) else 1
        elif first_num != second_num:
            return -1 if first_num else 1
        elif first != second:
            return -1 if first < second else 1
    return 0


def _compare_versions(left, right):
    if left[:3] != right[:3]:
        return -1 if left[:3] < right[:3] else 1
    ordering = _compare_prerelease(left[3], right[3])
    if ordering:
        return ordering
    return _compare_build(left[4], right[4])


def is_newer(latest, current):
    """Match desktop update.rs is_newer with semver 1.0.28 ordering.

    The core components are limited to u64; prerelease identifiers use the
    semver numeric/lexical rules; Version Ord compares build metadata after the
    prerelease. comparable(current) clears the current build metadata and maps
    a nightly prerelease to the stable version, as update.rs does.
    """
    latest_version = _parse_version(latest)
    current_version = _parse_version(current)
    if latest_version is None or current_version is None:
        return False
    if latest_version[3]:
        return False
    return _compare_versions(latest_version, _comparable(current_version)) > 0


def _parse_public_key(value, label="release public key"):
    _require(type(value) is str and _PUBLIC_KEY.fullmatch(value) is not None,
             f"invalid {label}")
    try:
        decoded = base64.b64decode(value.encode("ascii"), validate=True)
    except (ValueError, UnicodeEncodeError):
        raise Refused(f"invalid {label}") from None
    _require(len(decoded) == 42 and decoded[:2] == b"Ed",
             f"invalid {label}")
    return decoded[2:10]


def validate_signature(signature, *, public_key, version=None,
                       trusted_comment=None):
    """Validate minisign format, key ID and trusted comment in pure Python."""
    _require(type(signature) is bytes and 0 < len(signature) <= MAX_SIGNATURE_BYTES,
             "invalid release signature")
    if trusted_comment is None:
        _require(version is not None, "invalid release version")
        _require(_stable_version(version), "invalid release version")
        trusted = f"Intcad v{version}"
    else:
        _require(version is None, "invalid release version")
        _require(type(trusted_comment) is str and bool(trusted_comment)
                 and "\n" not in trusted_comment
                 and "\r" not in trusted_comment,
                 "invalid release signature trusted comment")
        trusted = trusted_comment
    key_id = _parse_public_key(public_key)
    _require(b"\r" not in signature and signature.endswith(b"\n"),
             "invalid release signature encoding")
    try:
        text = signature.decode("ascii")
    except UnicodeDecodeError:
        raise Refused("invalid release signature encoding") from None
    lines = text.split("\n")
    _require(lines and lines[-1] == "" and len(lines) == 5,
             "invalid release signature lines")
    lines = lines[:4]
    _require(lines[0].startswith("untrusted comment: ")
             and len(lines[0]) > len("untrusted comment: "),
             "invalid release signature comment")
    _require(lines[2] == f"trusted comment: {trusted}",
             "release signature trusted comment differs")
    try:
        body = base64.b64decode(lines[1].encode("ascii"), validate=True)
        global_signature = base64.b64decode(
            lines[3].encode("ascii"), validate=True)
    except (ValueError, UnicodeEncodeError):
        raise Refused("invalid release signature base64") from None
    _require(len(body) == 74 and body[:2] == b"ED",
             "release signature is not a 74-byte prehashed ED signature")
    _require(body[2:10] == key_id,
             "release signature key ID differs from the embedded key")
    _require(len(global_signature) == 64,
             "release signature global signature length differs")
    return {
        "keyId": key_id.hex(), "trustedComment": trusted,
        "keyIdBytes": key_id,
    }


# ---------------------------------------------------------------------------
# HTTP transport and fixed-route client


class _ArtifactRedirect(ClientArtifactRedirect):
    """Follow GitHub signed Client artifact URLs without forwarding credentials.

    Production uses the exact native_package_workflow.ClientArtifactRedirect
    policy; the optional constructor arguments exist only for offline local
    HTTP redirect tests.
    """

    def __init__(self, *, allowed_hosts=None, https_only=True):
        self.allowed_hosts = (None if allowed_hosts is None
                              else frozenset(allowed_hosts))
        self.https_only = https_only

    def redirect_request(self, request, fp, code, msg, headers, newurl):
        if self.allowed_hosts is None and self.https_only:
            return super().redirect_request(
                request, fp, code, msg, headers, newurl)
        target = urlsplit(newurl)
        host = target.hostname or ""
        scheme_ok = (target.scheme == "https" if self.https_only
                     else target.scheme in ("http", "https"))
        port_ok = (target.port in (None, 443) if self.https_only
                   else target.port is not None)
        _require(scheme_ok and port_ok
                 and target.username is None and target.password is None
                 and host in (self.allowed_hosts or ()),
                 "Client artifact redirect host is not permitted")
        _require(request.get_method() in ("GET", "HEAD"),
                 "GitHub redirect changed a non-download request")
        accept = request.get_header("Accept") or "*/*"
        return Request(newurl, headers={
            "Accept": accept, "User-Agent": _USER_AGENT})


class _ReleaseAssetRedirect(HTTPRedirectHandler):
    """Follow GitHub signed release-asset downloads without forwarding auth."""

    def __init__(self, *, allowed_hosts=None, https_only=True):
        self.allowed_hosts = (_DOWNLOAD_HOSTS if allowed_hosts is None
                              else frozenset(allowed_hosts))
        self.https_only = https_only

    def redirect_request(self, request, fp, code, msg, headers, newurl):
        target = urlsplit(newurl)
        host = target.hostname or ""
        scheme_ok = (target.scheme == "https" if self.https_only
                     else target.scheme in ("http", "https"))
        port_ok = (target.port in (None, 443) if self.https_only
                   else target.port is not None)
        _require(scheme_ok and port_ok
                 and target.username is None and target.password is None
                 and host in self.allowed_hosts,
                 "GitHub download redirect is not permitted")
        _require(request.get_method() in ("GET", "HEAD"),
                 "GitHub redirect changed a non-download request")
        accept = request.get_header("Accept") or "*/*"
        return Request(newurl, headers={
            "Accept": accept, "User-Agent": _USER_AGENT})


class _RefuseRedirect(HTTPRedirectHandler):
    """No redirects are allowed for API metadata or upload requests."""

    def redirect_request(self, request, fp, code, msg, headers, newurl):
        raise Refused("GitHub API redirect is not permitted")


def _redirect_kind_for_url(url):
    path = urlsplit(url).path
    if "/actions/artifacts/" in path:
        return "artifact"
    if "/releases/assets/" in path:
        return "release"
    return "refuse"


def _redirect_handler_for_url(url):
    kind = _redirect_kind_for_url(url)
    if kind == "artifact":
        return _ArtifactRedirect()
    if kind == "release":
        return _ReleaseAssetRedirect()
    return _RefuseRedirect()


class UrllibTransport:
    """Fixed-host HTTPS transport for the publication API routes."""

    def __init__(self):
        self.openers = {
            "artifact": build_opener(
                ProxyHandler({}), _ArtifactRedirect()),
            "release": build_opener(
                ProxyHandler({}), _ReleaseAssetRedirect()),
            "refuse": build_opener(ProxyHandler({}), _RefuseRedirect()),
        }

    def request(self, method, url, headers, *, body=None, body_file=None,
                sink=None, limit=None, timeout=None):
        target = urlsplit(url)
        _require(target.scheme == "https" and target.hostname in _DIRECT_HOSTS
                 and target.username is None and target.password is None
                 and target.port in (None, 443),
                 "GitHub API URL is not permitted")
        request_headers = dict(headers)
        timeout = REQUEST_TIMEOUT if timeout is None else timeout
        _require(isinstance(timeout, (int, float)) and timeout > 0,
                 "invalid GitHub timeout")
        if body_file is not None:
            path = Path(body_file)
            try:
                info = path.lstat()
            except OSError:
                raise Refused("GitHub request body is missing") from None
            _require(stat.S_ISREG(info.st_mode),
                     "GitHub request body is not a regular file")
            request_headers.setdefault("Content-Length", str(info.st_size))
        if sink is not None:
            _require(callable(getattr(sink, "write", None)),
                     "invalid GitHub download sink")

        opener = self.openers[_redirect_kind_for_url(url)]

        def open_request():
            if body_file is not None:
                with open(body_file, "rb") as stream:
                    request = Request(
                        url, data=stream, headers=request_headers,
                        method=method)
                    return opener.open(request, timeout=timeout)
            request = Request(
                url, data=body, headers=request_headers, method=method)
            return opener.open(request, timeout=timeout)

        try:
            response = open_request()
        except HTTPError as error:
            status = error.code
            try:
                error.read(65536)
            except Exception:
                pass
            finally:
                error.close()
            return TransportResponse(status, b"")
        except (socket.timeout, TimeoutError):
            raise TimeoutError("GitHub request timed out") from None
        except URLError as error:
            if isinstance(error.reason, (socket.timeout, TimeoutError)):
                raise TimeoutError("GitHub request timed out") from None
            raise
        try:
            with response:
                if sink is None:
                    chunks = []
                    total = 0
                    while True:
                        read_limit = 1024 * 1024
                        if limit is not None:
                            read_limit = min(read_limit, limit - total + 1)
                        if read_limit <= 0:
                            raise ResponseTooLarge(
                                "GitHub response exceeds its byte limit")
                        chunk = response.read(read_limit)
                        if not chunk:
                            break
                        total += len(chunk)
                        if limit is not None and total > limit:
                            raise ResponseTooLarge(
                                "GitHub response exceeds its byte limit")
                        chunks.append(chunk)
                    return TransportResponse(response.status, b"".join(chunks))
                total = 0
                while True:
                    chunk = response.read(1024 * 1024)
                    if not chunk:
                        break
                    total += len(chunk)
                    if limit is not None and total > limit:
                        raise ResponseTooLarge(
                            "GitHub response exceeds its byte limit")
                    sink.write(chunk)
                return TransportResponse(response.status, b"")
        except Refused:
            raise
        except (socket.timeout, TimeoutError):
            raise TimeoutError("GitHub download timed out") from None
        except Exception:
            raise OSError("GitHub transport read failed") from None


class _LimitedSink:
    def __init__(self, sink, limit):
        self.sink = sink
        self.limit = limit
        self.count = 0

    def write(self, chunk):
        _require(type(chunk) in (bytes, bytearray),
                 "invalid GitHub response chunk")
        self.count += len(chunk)
        if self.count > self.limit:
            raise ResponseTooLarge("GitHub response exceeds its byte limit")
        return self.sink.write(chunk)


class _HashSink:
    def __init__(self, capture_limit=0):
        self.digest = hashlib.sha256()
        self.size = 0
        self.capture_limit = capture_limit
        self.captured = bytearray()

    def write(self, chunk):
        self.size += len(chunk)
        self.digest.update(chunk)
        if self.capture_limit and self.size <= self.capture_limit:
            self.captured.extend(chunk)
        return len(chunk)

    def sha256(self):
        return "sha256:" + self.digest.hexdigest()


def _route_allowed(method, host, route):
    _require(type(route) is str and "\n" not in route and "\r" not in route,
             "invalid GitHub API route")
    key = host
    if method == "GET" and key == "api":
        patterns = _GET_API_ROUTES
    elif method == "POST" and key == "api":
        patterns = _POST_API_ROUTES
    elif method == "PATCH" and key == "api":
        patterns = _PATCH_API_ROUTES
    elif method == "DELETE" and key == "api":
        patterns = _DELETE_API_ROUTES
    elif method == "POST" and key == "uploads":
        patterns = _POST_UPLOAD_ROUTES
    else:
        patterns = ()
    _require(any(pattern.fullmatch(route) for pattern in patterns),
             "invalid GitHub API route")


class ApiClient:
    """Bounded GitHub API client with timeout/5xx retries and fixed routes."""

    def __init__(self, transport, token, *, sleep=None,
                 max_attempts=MAX_ATTEMPTS):
        _require(token is None or (
            type(token) is str and re.fullmatch(r"[!-~]+", token) is not None),
                 "invalid GitHub token")
        _require(max_attempts == MAX_ATTEMPTS, "invalid retry policy")
        self.transport = transport
        self.token = token
        self.sleep = sleep if sleep is not None else time.sleep

    def _backoff(self, attempt):
        index = min(attempt, len(BACKOFF_SECONDS) - 1)
        self.sleep(BACKOFF_SECONDS[index])

    def _send(self, method, route, *, host="api", token=None, body=None,
              body_file=None, sink=None, limit=MAX_JSON_BYTES, timeout=None,
              content_type=None, accept=None, raw_errors=False):
        _route_allowed(method, host, route)
        base = ("https://api.github.com/" if host == "api"
                else "https://uploads.github.com/")
        headers = {
            "Accept": accept or "application/vnd.github+json",
            "User-Agent": _USER_AGENT,
        }
        effective_token = self.token if token is None else token
        if effective_token is not None:
            headers["Authorization"] = "Bearer " + effective_token
        if content_type is not None:
            headers["Content-Type"] = content_type
        try:
            response = self.transport.request(
                method, base + route, headers, body=body,
                body_file=body_file, sink=sink, limit=limit,
                timeout=timeout)
        except Refused:
            raise
        except TimeoutError:
            raise
        except Exception:
            if raw_errors:
                raise _UncertainRequest() from None
            raise Refused("GitHub API request failed") from None
        _require(type(getattr(response, "status", None)) is int,
                 "invalid GitHub API response")
        return response

    def request_bytes(self, method, route, *, host="api", body=None,
                      body_file=None, allowed=(200,), limit=MAX_JSON_BYTES,
                      timeout=None, content_type=None, accept=None):
        _route_allowed(method, host, route)
        for attempt in range(MAX_ATTEMPTS):
            try:
                response = self._send(
                    method, route, host=host, body=body,
                    body_file=body_file, limit=limit, timeout=timeout,
                    content_type=content_type, accept=accept)
            except TimeoutError:
                if attempt + 1 < MAX_ATTEMPTS:
                    self._backoff(attempt)
                    continue
                raise Refused("GitHub API timed out") from None
            status = response.status
            if 500 <= status <= 599:
                if attempt + 1 < MAX_ATTEMPTS:
                    self._backoff(attempt)
                    continue
                raise Refused("GitHub API server error") from None
            if status not in allowed:
                raise Refused("GitHub API refused the request") from None
            raw = getattr(response, "body", b"")
            _require(type(raw) is bytes,
                     "invalid GitHub API response body")
            if len(raw) > limit:
                raise ResponseTooLarge(
                    "GitHub API response exceeds its byte limit")
            return status, raw
        raise Refused("GitHub API request failed")

    def get_json(self, method, route, *, allowed=(200,),
                 limit=MAX_JSON_BYTES, timeout=None):
        _require(method == "GET", "invalid GitHub API method")
        status, raw = self.request_bytes(
            method, route, allowed=allowed, limit=limit, timeout=timeout)
        if status != 200:
            return status, None
        return status, intake._json(raw, "GitHub API response")

    def get_json_measured(self, method, route, *, allowed=(200,),
                          limit=MAX_JSON_BYTES, timeout=None):
        """Like get_json but return the exact response byte length too."""
        _require(method == "GET", "invalid GitHub API method")
        status, raw = self.request_bytes(
            method, route, allowed=allowed, limit=limit, timeout=timeout)
        if status != 200:
            return status, None, len(raw)
        return status, intake._json(raw, "GitHub API response"), len(raw)

    def request_json(self, method, route, *, body=None, body_file=None,
                     allowed=(200,), limit=MAX_JSON_BYTES, timeout=None,
                     host="api", content_type=None):
        status, raw = self.request_bytes(
            method, route, host=host, body=body, body_file=body_file,
            allowed=allowed, limit=limit, timeout=timeout,
            content_type=content_type)
        if status not in allowed or not raw:
            return status, None
        return status, intake._json(raw, "GitHub API response")

    def _stream(self, route, limit, make_sink, *, token=None,
                allowed=(200,), accept=None):
        _route_allowed("GET", "api", route)
        for attempt in range(MAX_ATTEMPTS):
            sink = _LimitedSink(make_sink(), limit)
            try:
                response = self._send(
                    "GET", route, token=token, sink=sink, limit=limit,
                    timeout=DOWNLOAD_TIMEOUT, accept=accept)
            except TimeoutError:
                if attempt + 1 < MAX_ATTEMPTS:
                    self._backoff(attempt)
                    continue
                raise Refused("GitHub API download timed out") from None
            except Refused:
                raise
            status = response.status
            if 500 <= status <= 599:
                if attempt + 1 < MAX_ATTEMPTS:
                    self._backoff(attempt)
                    continue
                raise Refused("GitHub API server error") from None
            if status not in allowed:
                raise Refused("GitHub API download refused") from None
            return sink.sink
        raise Refused("GitHub API download failed")

    def download_to_sink(self, route, limit, sink, *, allowed=(200,),
                         accept=None):
        state = {"attempts": 0}

        def make():
            if state["attempts"]:
                try:
                    sink.seek(0)
                    sink.truncate(0)
                except (AttributeError, OSError):
                    raise Refused("GitHub download sink cannot be reset") from None
            state["attempts"] += 1
            return sink

        self._stream(route, limit, make, allowed=allowed, accept=accept)

    def download_hash(self, route, limit, *, capture_limit=0,
                      accept="application/octet-stream"):
        result = self._stream(
            route, limit, lambda: _HashSink(capture_limit), accept=accept)
        return {
            "size": result.size,
            "digest": result.sha256(),
            "data": bytes(result.captured) if capture_limit else b"",
        }

    def create_draft_once(self, route, body_file):
        """Create one draft with no automatic retry; ambiguity is raised."""
        _route_allowed("POST", "api", route)
        try:
            response = self._send(
                "POST", route, body_file=body_file, timeout=REQUEST_TIMEOUT,
                content_type="application/json", raw_errors=True)
        except (TimeoutError, _UncertainRequest):
            raise _DraftUncertain() from None
        except Refused:
            raise
        status = response.status
        if 500 <= status <= 599:
            raise _DraftUncertain()
        if status != 201:
            raise Refused("GitHub API refused the request") from None
        raw = getattr(response, "body", b"")
        _require(type(raw) is bytes and len(raw) <= MAX_JSON_BYTES,
                 "invalid GitHub API response body")
        return intake._json(raw, "release draft")


class _ArtifactReader:
    """package_inputs.Reader adapter over the fixed-route API client."""

    def __init__(self, api):
        self.api = api

    def fetch(self, path, limit):
        _status, raw = self.api.request_bytes(
            "GET", path, allowed=(200,), limit=limit, timeout=REQUEST_TIMEOUT)
        _require(type(raw) is bytes and 0 < len(raw) <= limit,
                 "GitHub API response is out of bounds")
        return raw

    def download(self, path, limit, sink):
        self.api.download_to_sink(path, limit, sink, allowed=(200,))


# ---------------------------------------------------------------------------
# Trusted admission, keys and artifact helpers


def _control_blob(control, workflow_sha, relative, limit):
    try:
        return control_git.control_blob(
            control, workflow_sha, relative, limit)
    except control_git.ControlFileError as error:
        raise Refused(str(error)) from None


def _load_tools_lock(control, workflow_sha):
    try:
        return package_tools.load_tool_lock(
            control / TOOL_LOCK_RELATIVE, control=control,
            workflow_sha=workflow_sha, relative=TOOL_LOCK_RELATIVE)
    except control_git.ControlFileError as error:
        raise Refused(str(error)) from None


def require_publication_binding(binding, *, operation="publication"):
    """Return the binding purpose only for a publishable release binding.

    T13 repackaging and the publication phases use this single guard; a
    rehearsal binding is refused before any signing, upload or publication
    step. Rehearsal evidence is built by a separate draft-only path.
    """
    try:
        purpose = rehearsal.binding_purpose(binding)
    except ValueError:
        raise Refused("trusted release binding is invalid") from None
    if purpose == "rehearsal":
        raise Refused(
            f"release {operation} refuses a rehearsal binding")
    return purpose


def _load_trusted_release(control, workflow_sha, run_id, *, purpose="release"):
    try:
        result = package_inputs._approved_release(
            control, workflow_sha, run_id=run_id, workflow_sha=workflow_sha,
            purpose=purpose)
    except Refused:
        raise
    except Exception:
        raise Refused("trusted release admission is unavailable") from None
    approved = result.get("approved") if type(result) is dict else None
    binding = result.get("binding") if type(result) is dict else None
    require_publication_binding(binding)
    _require(type(binding) is dict and set(binding) == {
        "repositoryId", "runId", "runAttempt", "workflowSha", "version",
        "sourceRef", "sourceRevision", "sourceTree", "lockSha256",
        "qualificationSha256", "contractSha256",
    }, "trusted release binding is invalid")
    _require(type(binding["repositoryId"]) is int
             and binding["repositoryId"] == REPOSITORY_ID
             and type(binding["runId"]) is int and binding["runId"] == run_id
             and type(binding["runAttempt"]) is int and binding["runAttempt"] == 1
             and type(binding["workflowSha"]) is str
             and binding["workflowSha"] == workflow_sha
             and _stable_version(binding["version"])
             and type(binding["sourceRef"]) is str
             and type(binding["sourceRevision"]) is str
             and COMMIT.fullmatch(binding["sourceRevision"]) is not None
             and type(binding["sourceTree"]) is str
             and COMMIT.fullmatch(binding["sourceTree"]) is not None
             and type(binding["lockSha256"]) is str
             and SHA.fullmatch(binding["lockSha256"]) is not None
             and type(binding["qualificationSha256"]) is str
             and SHA.fullmatch(binding["qualificationSha256"]) is not None
             and type(binding["contractSha256"]) is str
             and SHA.fullmatch(binding["contractSha256"]) is not None,
             "trusted release binding is invalid")
    binding_sha = sha256_bytes(_canonical(binding))
    return approved, binding, binding_sha


def _control_constant(control, workflow_sha):
    raw = _control_blob(control, workflow_sha, VERIFY_RELATIVE, 64 * 1024)
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        raise Refused("control release key constant is invalid") from None
    matches = re.findall(
        rf"(?m)^\s*{CONTROL_CONSTANT}:\s*([A-Za-z0-9+/=]+)\s*$", text)
    _require(len(matches) == 1, "control release key constant is missing")
    key = matches[0]
    _parse_public_key(key, "control release key")
    return key


def load_release_key(control, candidate, workflow_sha, source_revision):
    """Require the candidate's embedded key to equal the control constant."""
    _require(isinstance(candidate, Path) and candidate.is_absolute()
             and candidate.is_dir() and not candidate.is_symlink(),
             "candidate checkout is missing")
    control_key = _control_constant(control, workflow_sha)
    relative = TRUSTED_KEY_RELATIVE
    try:
        raw = control_git.verified_control_file(
            candidate / relative, control=candidate,
            workflow_sha=source_revision, relative=relative,
            limit=MAX_KEY_BYTES)
    except control_git.ControlFileError as error:
        raise Refused(str(error)) from None
    try:
        text = raw.decode("ascii")
    except UnicodeDecodeError:
        raise Refused("embedded release key is not ASCII") from None
    if text.endswith("\n"):
        text = text[:-1]
    _require("\n" not in text and "\r" not in text,
             "embedded release key is malformed")
    _parse_public_key(text, "embedded release key")
    _require(text == control_key,
             "embedded release key differs from the control constant")
    key_id = _parse_public_key(control_key, "control release key")
    return {"key": control_key, "keyId": key_id.hex(), "keyIdBytes": key_id}


def _expected_release_map(contract_raw, tools_lock, version):
    try:
        contract = contract_module.load_contract(contract_raw)
    except contract_module.ReleaseContractError as error:
        raise Refused(str(error)) from None
    _require(len(contract.rows) == 8, "release contract format count differs")
    formats = {}
    expected = {}
    for row in contract.rows:
        name = row.asset.replace("{version}", version)
        _require(release_stage.PLAIN_NAME.fullmatch(name) is not None
                 and name not in expected,
                 "release contract asset name is invalid")
        formats[row.format] = name
        expected[name] = {"role": "package", "member": name,
                          "format": row.format}
    _require(set(formats) == {spec["format"]
                              for spec in release_stage.PACKAGE_LANES},
             "release contract formats differ from the eight lanes")
    for alias, format_name in release_stage.CANONICAL_ALIASES.items():
        _require(alias not in expected, "duplicate release alias")
        expected[alias] = {
            "role": "alias", "member": formats[format_name],
            "format": format_name,
        }
    appimage = formats["appimage"]
    zsync = appimage + ".zsync"
    _require(zsync not in expected, "duplicate zsync name")
    expected[zsync] = {"role": "zsync", "member": zsync}
    tool = tools_lock.tool(flatpak_git.SOURCE_TOOL)
    _require(tool.name == flatpak_git.SOURCE_TOOL
             and tool.version == flatpak_git.GIT_VERSION
             and tool.version == flatpak_git.GIT_VERSION == "2.56.1",
             "Git source tool differs from the release lock")
    git_name = f"{flatpak_git.SOURCE_ROOT}.tar.xz"
    _require(git_name not in expected, "duplicate Git source name")
    expected[git_name] = {"role": "source", "member": git_name}
    _require(len(expected) == 15, "release expected file set is not 15")
    return expected


def _validate_manifest_roles(document, expected_map):
    by_name = {row["name"]: row for row in document["files"]}
    _require(set(by_name) == set(expected_map),
             "release manifest files differ from the expected release set")
    for name, spec in expected_map.items():
        row = by_name[name]
        _require(row["role"] == spec["role"],
                 "release manifest file role differs")
        source = row["sourceArtifact"]
        _require(source["member"] == spec["member"],
                 "release manifest source member differs")
        if spec["role"] == "alias":
            canonical = by_name[spec["member"]]
            _require(canonical["role"] == "package"
                     and canonical["sha256"] == row["sha256"]
                     and canonical["bytes"] == row["bytes"]
                     and canonical["sourceArtifact"] == source,
                     "release alias differs from its package")


def _verify_candidate_facts(candidate, source_revision, source_tree):
    _require(isinstance(candidate, Path) and candidate.is_absolute()
             and candidate.is_dir() and not candidate.is_symlink(),
             "candidate checkout is missing")
    with tempfile.TemporaryDirectory(
            prefix="intcad-release-publish-git-") as home:
        try:
            refs = control_git._git_bytes(
                candidate, home, "for-each-ref", "--format=%(refname)",
                "refs/replace/")
            _require(not refs.strip(),
                     "candidate repository uses replace objects")
            resolved = control_git._git_bytes(
                candidate, home, "rev-parse", "--verify",
                f"{source_revision}^{{commit}}").decode(
                    "ascii", "replace").strip()
            _require(resolved == source_revision,
                     "admitted candidate commit is unavailable")
            actual_tree = control_git._git_bytes(
                candidate, home, "rev-parse", "--verify",
                f"{source_revision}^{{tree}}").decode(
                    "ascii", "replace").strip()
            _require(actual_tree == source_tree,
                     "admitted candidate tree differs from the admission")
            epoch_raw = control_git._git_bytes(
                candidate, home, "show", "-s", "--format=%ct",
                source_revision).decode("ascii", "replace").strip()
        except control_git.ControlFileError as error:
            raise Refused(str(error)) from None
    _require(epoch_raw.isdigit(), "admitted candidate date is invalid")
    epoch = int(epoch_raw)
    _require(0 < epoch <= build_info_record.LAST_FOUR_DIGIT_YEAR,
             "admitted candidate date is invalid")
    return epoch


def _read_measured_members(archive, limits, label):
    measured = intake._measure_zip_entries(archive, limits, label=label)
    members = {}
    for name, limit in limits.items():
        raw = intake._read_zip_member(archive, name, limit)
        _require(0 < len(raw) <= limit
                 and sha256_bytes(raw) == measured[name],
                 f"{label} member changed while reading")
        members[name] = raw
    return measured, members


def _validate_state_files(files):
    _require(type(files) is list and len(files) == 15,
             "release publish state files are invalid")
    names = []
    roles = set()
    for row in files:
        _require(type(row) is dict and set(row) == {
            "name", "bytes", "sha256", "role", "sourceArtifact"},
            "release publish state file entry is invalid")
        _require(type(row["name"]) is str
                 and release_stage.PLAIN_NAME.fullmatch(row["name"]) is not None
                 and type(row["bytes"]) is int and row["bytes"] > 0
                 and type(row["sha256"]) is str
                 and SHA.fullmatch(row["sha256"]) is not None
                 and row["role"] in release_stage.ROLES,
                 "release publish state file entry is invalid")
        roles.add(row["role"])
        source = row["sourceArtifact"]
        _require(type(source) is dict and set(source) == {
            "name", "artifactId", "outerDigest", "member"},
            "release publish state source artifact is invalid")
        _require(type(source["name"]) is str
                 and release_stage.PLAIN_NAME.fullmatch(source["name"]) is not None
                 and type(source["artifactId"]) is int
                 and 0 < source["artifactId"] < 10 ** 20
                 and type(source["outerDigest"]) is str
                 and SHA.fullmatch(source["outerDigest"]) is not None
                 and type(source["member"]) is str
                 and release_stage.PLAIN_NAME.fullmatch(source["member"]) is not None,
                 "release publish state source artifact is invalid")
        names.append(row["name"])
    _require(len(set(names)) == len(names) and names == sorted(names)
             and roles == set(release_stage.ROLES),
             "release publish state files are invalid")
    return {row["name"]: row for row in files}


def _load_state(root, context):
    path = root / "state.json"
    document = _read_private_json(path, MAX_STATE_BYTES, "release publish state")
    _require(type(document) is dict and set(document) == {
        "schemaVersion", "kind", "run", "version", "bindingSha256",
        "source", "sourceDateEpoch", "manifestArtifact", "manifestSha256",
        "notesSha256", "checksumSha256", "files",
    }, "release publish state fields differ")
    _require(type(document["schemaVersion"]) is int
             and document["schemaVersion"] == 1
             and type(document["kind"]) is str
             and document["kind"] == "intcad-client-release-publish-state",
             "release publish state header is invalid")
    run = document["run"]
    _require(type(run) is dict and set(run) == {"id", "attempt", "workflowSha"},
             "release publish state run is invalid")
    _require(type(run["id"]) is int and run["id"] == context["run_id"]
             and type(run["attempt"]) is int and run["attempt"] == 1
             and type(run["workflowSha"]) is str
             and run["workflowSha"] == context["workflow_sha"],
             "release publish state names another run")
    _require(_stable_version(document["version"]),
             "release publish state version is invalid")
    _require(type(document["bindingSha256"]) is str
             and SHA.fullmatch(document["bindingSha256"]) is not None,
             "release publish state binding is invalid")
    source = document["source"]
    _require(type(source) is dict and set(source) == {
        "revision", "tree", "lockSha256"},
        "release publish state source is invalid")
    _require(type(source["revision"]) is str
             and COMMIT.fullmatch(source["revision"]) is not None
             and type(source["tree"]) is str
             and COMMIT.fullmatch(source["tree"]) is not None
             and type(source["lockSha256"]) is str
             and SHA.fullmatch(source["lockSha256"]) is not None,
             "release publish state source is invalid")
    _require(type(document["sourceDateEpoch"]) is int
             and 0 < document["sourceDateEpoch"]
             <= build_info_record.LAST_FOUR_DIGIT_YEAR,
             "release publish state date is invalid")
    artifact = document["manifestArtifact"]
    _require(type(artifact) is dict and set(artifact) == {
        "name", "artifactId", "digest"},
        "release publish state manifest artifact is invalid")
    _require(type(artifact["name"]) is str
             and artifact["name"] == MANIFEST_ARTIFACT_NAME
             and type(artifact["artifactId"]) is int
             and 0 < artifact["artifactId"] < 10 ** 20
             and type(artifact["digest"]) is str
             and SHA.fullmatch(artifact["digest"]) is not None,
             "release publish state manifest artifact is invalid")
    for key in ("manifestSha256", "notesSha256", "checksumSha256"):
        _require(type(document[key]) is str
                 and SHA.fullmatch(document[key]) is not None,
                 f"release publish state {key} is invalid")
    _validate_state_files(document["files"])
    return document


def _load_draft_state(root):
    path = root / "draft.json"
    if not os.path.lexists(path):
        return None
    document = _read_private_json(path, 4096, "release publish draft state")
    _require(type(document) is dict and set(document) == {
        "schemaVersion", "kind", "id", "tag"},
        "release publish draft state fields differ")
    _require(type(document["schemaVersion"]) is int
             and document["schemaVersion"] == 1
             and type(document["kind"]) is str
             and document["kind"] == "intcad-client-release-draft",
             "release publish draft state header is invalid")
    _require(type(document["id"]) is int
             and 0 < document["id"] < 10 ** 20
             and type(document["tag"]) is str
             and _TAG.fullmatch(document["tag"]) is not None,
             "release publish draft state is invalid")
    return document


def _private_files(directory, expected_names):
    _require(isinstance(directory, Path) and directory.is_dir()
             and not directory.is_symlink(),
             "release publish directory is missing")
    names = set()
    for path in directory.iterdir():
        info = path.lstat()
        _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1
                 and not (stat.S_IMODE(info.st_mode) & 0o077),
                 "release publish directory contains a non-private file")
        names.add(path.name)
    _require(names == set(expected_names),
             "release publish directory member set differs")
    return {name: directory / name for name in names}


def _hash_verify(path, expected_size, expected_digest, label):
    size, digest = intake._hash_path(path)
    _require(size == expected_size and digest == expected_digest,
             f"{label} bytes differ from their expected identity")
    return size, digest


# ---------------------------------------------------------------------------
# Distribution repository checks


def _verify_installation(api):
    repositories = []
    total = None
    complete = False
    for page in range(1, MAX_PAGES + 1):
        _status, document = api.get_json(
            "GET", f"installation/repositories?per_page=100&page={page}",
            allowed=(200,))
        _require(type(document) is dict
                 and type(document.get("total_count")) is int
                 and document["total_count"] >= 0
                 and type(document.get("repositories")) is list,
                 "publisher App installation listing is invalid")
        page_total = document["total_count"]
        if total is None:
            total = page_total
        else:
            _require(page_total == total,
                     "publisher App installation count changed")
        rows = document["repositories"]
        _require(len(rows) <= 100,
                 "publisher App installation page is oversized")
        for row in rows:
            _require(type(row) is dict
                     and type(row.get("full_name")) is str,
                     "publisher App installation repository is invalid")
            repositories.append(row["full_name"])
        if len(repositories) >= total:
            complete = True
            break
        if not rows:
            raise Refused("publisher App installation listing is incomplete")
    _require(complete and total is not None
             and len(repositories) == total,
             "publisher App installation listing is incomplete")
    _require(repositories == [DIST_REPO],
             "publisher App installation lists unexpected repositories")


def _check_repository(api):
    _status, document = api.get_json(
        "GET", f"repos/{DIST_REPO}", allowed=(200,))
    _require(type(document) is dict
             and type(document.get("full_name")) is str
             and document["full_name"] == DIST_REPO
             and type(document.get("visibility")) is str
             and document["visibility"] == "public"
             and document.get("private") is False
             and type(document.get("default_branch")) is str
             and document["default_branch"] == "main",
             "distribution repository is not public main")


def _check_branch_policy(api):
    _status, environment = api.get_json(
        "GET", f"repos/{REPOSITORY}/environments/release-signing",
        allowed=(200,))
    _require(type(environment) is dict
             and type(environment.get("name")) is str
             and environment["name"] == "release-signing",
             "Client release-signing environment is unavailable")
    policy = environment.get("deployment_branch_policy")
    _require(type(policy) is dict
             and policy.get("protected_branches") is False
             and policy.get("custom_branch_policies") is True,
             "Client release-signing branch policy is not custom branches")
    policies = []
    total = None
    complete = False
    for page in range(1, MAX_PAGES + 1):
        _status, document = api.get_json(
            "GET",
            f"repos/{REPOSITORY}/environments/release-signing/"
            f"deployment-branch-policies?per_page=100&page={page}",
            allowed=(200,))
        _require(type(document) is dict
                 and type(document.get("total_count")) is int
                 and document["total_count"] >= 0
                 and type(document.get("branch_policies")) is list,
                 "Client release-signing branch policy listing is invalid")
        page_total = document["total_count"]
        if total is None:
            total = page_total
        else:
            _require(page_total == total,
                     "Client release-signing branch policy count changed")
        rows = document["branch_policies"]
        _require(len(rows) <= 100, "branch policy page is oversized")
        for row in rows:
            _require(type(row) is dict
                     and type(row.get("name")) is str
                     and type(row.get("type")) is str,
                     "Client release-signing branch policy row is invalid")
            policies.append((row["name"], row["type"]))
        if len(policies) >= total:
            complete = True
            break
        if not rows:
            raise Refused("Client release-signing branch policy listing is incomplete")
    _require(complete and total is not None and len(policies) == total,
             "Client release-signing branch policy listing is incomplete")
    _require(policies == [("main", "branch")],
             "Client release-signing branch policy is not exactly main")


def _tag_exists(api, tag):
    _status, document = api.get_json(
        "GET", f"repos/{DIST_REPO}/git/ref/tags/{quote(tag, safe='')}",
        allowed=(200, 404))
    if document is None:
        return False
    _require(type(document) is dict, "distribution tag response is invalid")
    return True


def _list_releases(api, *, measured=None):
    releases = []
    complete = False
    for page in range(1, MAX_PAGES + 1):
        route = (f"repos/{DIST_REPO}/releases"
                 f"?per_page={RELEASES_PAGE_SIZE}&page={page}")
        try:
            if hasattr(api, "get_json_measured"):
                _status, document, response_bytes = api.get_json_measured(
                    "GET", route, allowed=(200,),
                    limit=RELEASES_RESPONSE_LIMIT)
            else:
                _status, document = api.get_json(
                    "GET", route, allowed=(200,),
                    limit=RELEASES_RESPONSE_LIMIT)
                response_bytes = None
        except ResponseTooLarge:
            raise ReleaseListingOverCap() from None
        if measured is not None and type(response_bytes) is int:
            measured.append({"page": page, "bytes": response_bytes})
        _require(type(document) is list, "distribution release listing is invalid")
        _require(len(document) <= RELEASES_PAGE_SIZE,
                 "distribution release page is oversized")
        for row in document:
            _require(type(row) is dict
                     and type(row.get("id")) is int
                     and 0 < row["id"] < 10 ** 20
                     and type(row.get("tag_name")) is str
                     and "\n" not in row["tag_name"]
                     and "\r" not in row["tag_name"]
                     and type(row.get("draft")) is bool
                     and type(row.get("prerelease")) is bool,
                     "distribution release entry is invalid")
            releases.append(row)
            if len(releases) > MAX_RELEASES:
                raise ReleaseListingOverCap()
        if len(document) < RELEASES_PAGE_SIZE:
            complete = True
            break
        if page == MAX_PAGES:
            raise ReleaseListingOverCap()
    _require(complete, "distribution release listing is incomplete")
    return releases


def _latest_release(api, *, required=True):
    _status, document = api.get_json(
        "GET", f"repos/{DIST_REPO}/releases/latest", allowed=(200, 404))
    if document is None:
        if required:
            raise Refused("distribution latest release is missing")
        return None
    _require(type(document) is dict
             and type(document.get("id")) is int
             and 0 < document["id"] < 10 ** 20
             and type(document.get("tag_name")) is str
             and type(document.get("draft")) is bool
             and document["draft"] is False
             and type(document.get("prerelease")) is bool
             and document["prerelease"] is False,
             "distribution latest release is invalid")
    return document


def _preflight_release_listing(dist_api, *, include_drafts):
    release_pages = []
    releases = _list_releases(dist_api, measured=release_pages)
    drafts = [row for row in releases if row["draft"]] if include_drafts else []
    return releases, release_pages, drafts


def _refuse_stale_drafts(drafts, *, operation="Release publication"):
    if drafts:
        named = ", ".join(
            f"{row['id']} (tag {row['tag_name']})" for row in drafts)
        raise StaleDraftRefused(
            f"{operation} refused: stale draft release {named} exists.")


def _run_preflight(dist_api, client_api, version, *, include_drafts):
    _require(_stable_version(version), "invalid release version")
    _check_repository(dist_api)
    _check_branch_policy(client_api)
    tag = "v" + version
    _require(not _tag_exists(dist_api, tag),
             "distribution tag already exists")
    releases, release_pages, drafts = _preflight_release_listing(
        dist_api, include_drafts=include_drafts)
    for row in releases:
        if row["draft"]:
            continue
        _require(row["tag_name"] != tag,
                 "distribution release already exists")
    _refuse_stale_drafts(drafts)
    latest = _latest_release(dist_api, required=True)
    _require(is_newer("v" + version, latest["tag_name"]),
             "release version is not newer than releases/latest")
    return {
        "latest_release_tag": latest["tag_name"],
        "immutable_releases": "unknown",
        "release_listing_pages": release_pages,
        "release_listing_response_bytes": sum(
            row["bytes"] for row in release_pages),
        "release_listing_page_size": RELEASES_PAGE_SIZE,
        "release_listing_response_limit": RELEASES_RESPONSE_LIMIT,
    }


def _run_draft_rehearsal_preflight(dist_api, client_api, run_id):
    _require(type(run_id) is int and 0 < run_id < 10 ** 20,
             "invalid draft rehearsal run")
    tag = f"{REHEARSAL_TAG_PREFIX}{run_id}"
    _check_repository(dist_api)
    _check_branch_policy(client_api)
    _require(not _tag_exists(dist_api, tag),
             "distribution rehearsal tag already exists")
    releases, release_pages, drafts = _preflight_release_listing(
        dist_api, include_drafts=True)
    for row in releases:
        if row["draft"]:
            continue
        _require(row["tag_name"] != tag,
                 "distribution rehearsal release already exists")
    _refuse_stale_drafts(drafts, operation="Draft rehearsal")
    latest = _latest_release(dist_api, required=True)
    return {
        "tag": tag,
        "latest_release_tag": latest["tag_name"],
        "immutable_releases": "unknown",
        "release_listing_pages": release_pages,
        "release_listing_response_bytes": sum(
            row["bytes"] for row in release_pages),
        "release_listing_page_size": RELEASES_PAGE_SIZE,
        "release_listing_response_limit": RELEASES_RESPONSE_LIMIT,
    }


# ---------------------------------------------------------------------------
# Preflight command


def preflight_from_environment(environ=None, *, transport=None, sleep=None):
    env, secrets = _take_sensitive(environ)
    token = secrets.get(CLIENT_TOKEN_ENV)
    _require(type(token) is str and bool(token),
             "missing release client token")
    context = _require_release_context(
        _trusted_context(env), "preflight")
    control = inputs_flow._path_env(env, CONTROL_ENV, "control checkout")
    _approved, binding, _binding_sha = _load_trusted_release(
        control, context["workflow_sha"], context["run_id"],
        purpose=context["purpose"])
    version = binding["version"]
    _require(_stable_version(version), "invalid release version")
    transport_object = UrllibTransport() if transport is None else transport
    client_api = ApiClient(transport_object, token, sleep=sleep)
    dist_api = ApiClient(transport_object, None, sleep=sleep)
    checks = _run_preflight(
        dist_api, client_api, version, include_drafts=False)
    result = {
        "passed": True,
        "version": version,
        "latest_release_tag": checks["latest_release_tag"],
        "immutable_releases": "unknown",
        "immutable_warning": True,
        "release_listing_pages": checks["release_listing_pages"],
        "release_listing_response_bytes":
            checks["release_listing_response_bytes"],
        "release_listing_page_size": RELEASES_PAGE_SIZE,
        "release_listing_response_limit": RELEASES_RESPONSE_LIMIT,
    }
    inputs_flow._write_outputs(env, {
        "passed": "true",
        "version": version,
        "latest_release_tag": result["latest_release_tag"],
        "immutable_releases": "unknown",
        "release_listing_response_bytes":
            str(result["release_listing_response_bytes"]),
    })
    return result


# ---------------------------------------------------------------------------
# Prepare command


def _allowed_manifest_limits(version):
    return {
        MANIFEST_NAME: MAX_MANIFEST_BYTES,
        SUMS_NAME: MAX_SUMS_BYTES,
        SUMS_TXT_NAME: MAX_SUMS_BYTES,
        f"release-notes-{version}.md": MAX_NOTES_BYTES,
    }


def prepare_from_environment(environ=None, *, transport=None, sleep=None,
                             now=None):
    env, secrets = _take_sensitive(environ)
    token = secrets.get(ARTIFACT_TOKEN_ENV)
    _require(type(token) is str and bool(token),
             "missing release artifact token")
    context = _require_release_context(
        _trusted_context(env), "preparation")
    version = _env_text(env, VERSION_ENV)
    _require(_stable_version(version), "invalid release version")
    source_revision = _env_text(env, SOURCE_REVISION_ENV, COMMIT)
    manifest_artifact_id = _env_number(env, MANIFEST_ARTIFACT_ID_ENV)
    manifest_archive_sha = _env_text(env, MANIFEST_ARCHIVE_SHA256_ENV, SHA)
    manifest_sha = _env_text(env, MANIFEST_SHA256_ENV, SHA)
    control = inputs_flow._path_env(env, CONTROL_ENV, "control checkout")
    candidate = inputs_flow._path_env(
        env, CANDIDATE_ENV, "candidate checkout")
    _approved, binding, binding_sha = _load_trusted_release(
        control, context["workflow_sha"], context["run_id"],
        purpose=context["purpose"])
    _require(binding["version"] == version
             and binding["sourceRevision"] == source_revision,
             "release inputs differ from the trusted admission")
    candidate_epoch = _verify_candidate_facts(
        candidate, source_revision, binding["sourceTree"])
    try:
        candidate_notes = release_stage.read_release_notes(
            candidate, source_revision, version)
    except Refused:
        raise
    except Exception:
        raise Refused("admitted candidate release notes are unavailable") from None
    contract_raw = _control_blob(
        control, context["workflow_sha"], CONTRACT_RELATIVE, 64 * 1024)
    tools_lock = _load_tools_lock(control, context["workflow_sha"])
    expected_map = _expected_release_map(contract_raw, tools_lock, version)
    root = _work_root(env, create=True)
    downloads = _new_directory(root / "downloads")
    publish = _new_directory(root / "publish")
    api = ApiClient(
        UrllibTransport() if transport is None else transport,
        token, sleep=sleep)
    reader = _ArtifactReader(api)
    now, min_lifetime = package_inputs._sampled_time(
        now, package_inputs.MIN_LIFETIME)
    same_run = {
        "run_id": context["run_id"], "workflow_sha": context["workflow_sha"],
    }
    records = package_inputs._artifact_listing(reader, context["run_id"])
    manifest_record = package_inputs._located_artifact(
        records, MANIFEST_ARTIFACT_NAME,
        artifact_id=manifest_artifact_id, digest=manifest_archive_sha,
        run_id=context["run_id"], workflow_sha=context["workflow_sha"])
    manifest_archive = downloads / "manifest.zip"
    package_inputs._download_checked(
        reader, manifest_record, MANIFEST_ARTIFACT_NAME,
        MAX_MANIFEST_ARCHIVE_BYTES, manifest_archive, same_run,
        now=now, min_lifetime=min_lifetime)
    notes_name = f"release-notes-{version}.md"
    limits = _allowed_manifest_limits(version)
    _measured, members = _read_measured_members(
        manifest_archive, limits, "intcad-release-manifest archive")
    release_stage._discard_download(manifest_archive)
    manifest_raw = members[MANIFEST_NAME]
    _require(sha256_bytes(manifest_raw) == manifest_sha,
             "release manifest digest differs from the staged digest")
    manifest_doc = intake._json(manifest_raw, "release manifest")
    _require(manifest_raw == _canonical(manifest_doc) + b"\n",
             "release manifest is not canonical JSON")
    admission = {
        "binding": binding_sha, "version": version,
        "source_revision": binding["sourceRevision"],
        "source_tree": binding["sourceTree"],
        "lock_sha256": binding["lockSha256"],
        "epoch": candidate_epoch,
    }
    try:
        release_stage._validate_manifest(
            manifest_doc, {
                "run_id": context["run_id"], "attempt": 1,
                "workflow_sha": context["workflow_sha"],
            }, admission, set(expected_map))
    except Refused:
        raise
    _validate_manifest_roles(manifest_doc, expected_map)
    notes_raw = members[notes_name]
    _require(notes_raw == candidate_notes,
             "staged release notes differ from the admitted Git blob")
    staged_sums = members[SUMS_NAME]
    staged_sums_txt = members[SUMS_TXT_NAME]
    _require(staged_sums == staged_sums_txt,
             "staged checksum lists differ")
    entries = {row["name"]: row["sha256"] for row in manifest_doc["files"]}
    release_stage._validate_checksum_lists(staged_sums, entries)
    _require(release_stage._build_checksum_list(entries) == staged_sums,
             "staged checksum list differs from the manifest entries")

    by_name = {row["name"]: row for row in manifest_doc["files"]}
    groups = {}
    for row in manifest_doc["files"]:
        source = row["sourceArtifact"]
        artifact_id = source["artifactId"]
        group = groups.setdefault(artifact_id, {
            "name": source["name"], "digest": source["outerDigest"],
            "entries": [],
        })
        _require(group["name"] == source["name"]
                 and group["digest"] == source["outerDigest"],
                 "release manifest source artifact differs across entries")
        group["entries"].append(row)
    _require(len({group["name"] for group in groups.values()}) == len(groups),
             "release manifest source artifact names are not unique")
    tar_artifact = next(
        spec["artifact"] for spec in release_stage.PACKAGE_LANES
        if spec["tar"])
    for artifact_id, group in sorted(groups.items()):
        record = package_inputs._located_artifact(
            records, group["name"], artifact_id=artifact_id,
            digest=group["digest"], run_id=context["run_id"],
            workflow_sha=context["workflow_sha"])
        members_used = {entry["sourceArtifact"]["member"]
                        for entry in group["entries"]}
        _require(len(members_used) == 1,
                 "release manifest source artifact has multiple members")
        member = next(iter(members_used))
        canonical = by_name.get(member)
        _require(canonical is not None and canonical["role"] in (
            "package", "zsync", "source"),
            "release manifest source member is not a canonical file")
        for entry in group["entries"]:
            _require(entry["sha256"] == canonical["sha256"]
                     and entry["bytes"] == canonical["bytes"],
                     "release manifest alias bytes differ from the source member")
        limits = {member: canonical["bytes"]}
        expected_outer = canonical["bytes"]
        if group["name"] == tar_artifact:
            expected_outer += release_stage.MAX_TAR_HANDOFF_BYTES
        outer_limit = release_stage._outer_limit(expected_outer)
        archive = downloads / f"{artifact_id}.zip"
        package_inputs._download_checked(
            reader, record, group["name"], outer_limit, archive, same_run,
            now=now, min_lifetime=min_lifetime)
        if group["name"] == tar_artifact:
            try:
                with ZipFile(archive) as zipped:
                    member_names = [entry.filename for entry in zipped.infolist()]
            except (OSError, BadZipFile, RuntimeError, ValueError):
                raise Refused("release tar archive is invalid") from None
            if TAR_HANDOFF_NAME in member_names:
                limits[TAR_HANDOFF_NAME] = release_stage.MAX_TAR_HANDOFF_BYTES
        measured = intake._measure_zip_entries(
            archive, limits, label=f"{group['name']} archive")
        _require(measured.get(member) == canonical["sha256"],
                 "release archive member digest differs from the manifest")
        if TAR_HANDOFF_NAME in limits:
            _require(measured.get(TAR_HANDOFF_NAME) is not None
                     and SHA.fullmatch(measured[TAR_HANDOFF_NAME]) is not None,
                     "release tar handoff member is invalid")
        destination = publish / member
        _require(not os.path.lexists(destination),
                 "duplicate release member extraction")
        intake._extract_outer_member(
            archive, member, canonical["sha256"], canonical["bytes"],
            destination)
        destination.chmod(0o600)
        _hash_verify(destination, canonical["bytes"], canonical["sha256"],
                     f"release file {member}")
        release_stage._discard_download(archive)
        for entry in group["entries"]:
            if entry["name"] == member:
                continue
            release_stage._write_alias_copy(
                destination, publish / entry["name"], entry["bytes"],
                entry["sha256"], entry["name"])
    expected_names = set(expected_map)
    _require({path.name for path in publish.iterdir()} == expected_names,
             "rebuilt release folder differs from the exact 15 files")
    for name, row in by_name.items():
        _hash_verify(publish / name, row["bytes"], row["sha256"],
                     f"release file {name}")
    release_stage._write_checksum_lists(publish, staged_sums, entries)
    _require((publish / SUMS_NAME).read_bytes() == staged_sums
             and (publish / SUMS_TXT_NAME).read_bytes() == staged_sums,
             "rebuilt checksum lists differ from the staged lists")
    try:
        downloads.rmdir()
    except OSError:
        pass
    notes_path = root / "notes.bin"
    manifest_path = root / "manifest.json"
    intake._write_private(notes_path, notes_raw)
    intake._write_private(manifest_path, manifest_raw)
    state = {
        "schemaVersion": 1,
        "kind": "intcad-client-release-publish-state",
        "run": {
            "id": context["run_id"], "attempt": 1,
            "workflowSha": context["workflow_sha"],
        },
        "version": version,
        "bindingSha256": binding_sha,
        "source": {
            "revision": binding["sourceRevision"],
            "tree": binding["sourceTree"],
            "lockSha256": binding["lockSha256"],
        },
        "sourceDateEpoch": candidate_epoch,
        "manifestArtifact": {
            "name": MANIFEST_ARTIFACT_NAME,
            "artifactId": manifest_artifact_id,
            "digest": manifest_archive_sha,
        },
        "manifestSha256": manifest_sha,
        "notesSha256": sha256_bytes(notes_raw),
        "checksumSha256": sha256_bytes(staged_sums),
        "files": manifest_doc["files"],
    }
    _write_private_json(root / "state.json", state)
    return state


# ---------------------------------------------------------------------------
# Locked minisign and signature verification


def _minisign_environment(root):
    home = root / "minisign-env"
    home.mkdir(mode=0o700, exist_ok=True)
    tmp = home / "tmp"
    tmp.mkdir(mode=0o700, exist_ok=True)
    return {
        "PATH": "/usr/bin:/bin",
        "LC_ALL": "C",
        "HOME": str(home),
        "TMPDIR": str(tmp),
    }


def _run_minisign(argv, *, input_bytes, root, timeout=MINISIGN_TIMEOUT):
    environment = _minisign_environment(root)
    try:
        done = subprocess.run(
            [str(part) for part in argv], input=input_bytes,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            env=environment, timeout=timeout, check=False)
    except (OSError, subprocess.SubprocessError):
        raise Refused("minisign invocation failed") from None
    _require(done.returncode == 0, "minisign failed")
    return done


def _verify_executable(path, tool):
    _require(isinstance(path, Path) and path.is_file()
             and not path.is_symlink(),
             "locked minisign executable is missing")
    try:
        measured = package_tools._file_digest(
            path, package_tools.MAX_EXTRACT_BYTES)
    except (OSError, Refused, ValueError):
        raise Refused("locked minisign executable is unreadable") from None
    _require(measured == (tool.executable_bytes, tool.executable_sha256),
             "locked minisign executable differs from its pin")
    _require(os.access(path, os.X_OK),
             "locked minisign executable is not executable")
    return path


class _MemoryResponse:
    def __init__(self, status, raw):
        self.status = status
        self._raw = BytesIO(raw)

    def read(self, size=-1):
        return self._raw.read(size)

    def close(self):
        self._raw.close()

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        self.close()
        return False


class _RetryingToolOpener:
    """Retry the pinned public tool fetch on timeouts and 5xx only."""

    def __init__(self, sleep=None):
        self.opener = build_opener(
            ProxyHandler({}), package_tools.ToolRedirect())
        self.sleep = sleep if sleep is not None else time.sleep

    def open(self, request, timeout=20.0):
        for attempt in range(MAX_ATTEMPTS):
            try:
                response = self.opener.open(request, timeout=timeout)
                try:
                    raw = response.read(64 * 1024 * 1024 + 1)
                finally:
                    response.close()
                _require(len(raw) <= 64 * 1024 * 1024,
                         "locked minisign download exceeds its byte limit")
                return _MemoryResponse(200, raw)
            except Refused:
                raise
            except HTTPError as error:
                status = error.code
                error.close()
                if 500 <= status <= 599 and attempt + 1 < MAX_ATTEMPTS:
                    self._backoff(attempt)
                    continue
                raise
            except (socket.timeout, TimeoutError):
                if attempt + 1 < MAX_ATTEMPTS:
                    self._backoff(attempt)
                    continue
                raise
            except URLError as error:
                if isinstance(error.reason, (socket.timeout, TimeoutError)) \
                        and attempt + 1 < MAX_ATTEMPTS:
                    self._backoff(attempt)
                    continue
                raise
        raise Refused("locked minisign tool download failed")

    def _backoff(self, attempt):
        index = min(attempt, len(BACKOFF_SECONDS) - 1)
        self.sleep(BACKOFF_SECONDS[index])


def _minisign_program(tools_lock, root, injected=None, sleep=None):
    if injected is not None:
        path = Path(injected)
        _require(path.is_file() and not path.is_symlink()
                 and os.access(path, os.X_OK),
                 "injected minisign program is unavailable")
        return path
    tool = tools_lock.tool(TOOL_NAME)
    _require(tool.name == TOOL_NAME and tool.version == TOOL_VERSION
             and tool.measured is True
             and tool.runner == "ubuntu-22.04"
             and tool.format == "tar.gz"
             and tool.executable_path is not None
             and tool.executable_sha256 is not None
             and tool.executable_bytes is not None,
             "locked minisign tool entry is invalid")
    tools_root = root / "tools"
    home = tools_root / TOOL_NAME
    if home.is_dir() and not home.is_symlink():
        program = package_tools.tool_executable(
            tools_lock, TOOL_NAME, home / "root")
        return _verify_executable(program, tool)
    _require(not os.path.lexists(home),
             "locked minisign tool directory is invalid")
    try:
        extracted = package_tools.fetch_tool(
            tools_lock, TOOL_NAME, tools_root,
            _RetryingToolOpener(sleep))
    except Refused:
        raise
    except Exception:
        raise Refused("locked minisign tool download failed") from None
    program = package_tools.tool_executable(tools_lock, TOOL_NAME, extracted)
    return _verify_executable(program, tool)


def _sign_file(sums_path, signature_path, trusted_comment, secret_key,
               password, program, root):
    _require(type(trusted_comment) is str and bool(trusted_comment)
             and "\n" not in trusted_comment
             and "\r" not in trusted_comment,
             "invalid minisign trusted comment")
    _require(type(secret_key) is str and bool(secret_key),
             "missing minisign secret key")
    _require(password is None or (
        type(password) is str and "\n" not in password
        and "\r" not in password), "invalid minisign password")
    key_path = root / "minisign.key"
    _require(not os.path.lexists(key_path),
             "minisign key file already exists")
    descriptor = os.open(
        key_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    os.fchmod(descriptor, 0o600)
    try:
        with os.fdopen(descriptor, "wb") as stream:
            stream.write((secret_key + "\n").encode("utf-8"))
            stream.flush()
            os.fsync(stream.fileno())
    except (OSError, UnicodeEncodeError):
        key_path.unlink(missing_ok=True)
        raise Refused("minisign key file cannot be written") from None
    try:
        stdin = (password + "\n").encode("utf-8") if password else b""
        _run_minisign([
            program, "-S", "-s", key_path, "-m", sums_path,
            "-x", signature_path, "-t", trusted_comment,
        ], input_bytes=stdin, root=root)
        signature_path.chmod(0o600)
    finally:
        try:
            key_path.unlink()
        except FileNotFoundError:
            pass
        except OSError:
            raise Refused("minisign key file cannot be removed") from None


def _sign_sums(sums_path, signature_path, version, secret_key, password,
               program, root):
    _require(_stable_version(version), "invalid release version")
    _sign_file(sums_path, signature_path, f"Intcad v{version}",
               secret_key, password, program, root)


def _verify_signature_files(program, sums_path, signature_path, *,
                            public_key, version=None, trusted_comment=None,
                            root):
    sums = intake._read_regular(sums_path, MAX_SUMS_BYTES, SUMS_TXT_NAME)
    try:
        raw_signature = intake._read_regular(
            signature_path, MAX_SIGNATURE_BYTES, "release signature")
    except FileNotFoundError:
        raise Refused("release signature is missing") from None
    info = validate_signature(
        raw_signature, public_key=public_key, version=version,
        trusted_comment=trusted_comment)
    _run_minisign([
        program, "-V", "-P", public_key, "-m", sums_path,
        "-x", signature_path,
    ], input_bytes=b"", root=root, timeout=30.0)
    return info, sums


# ---------------------------------------------------------------------------
# Sign command


def sign_from_environment(environ=None, *, minisign_path=None, sleep=None,
                          now=None):
    env, secrets = _take_sensitive(environ)
    context = _require_release_context(
        _trusted_context(env), "signing")
    secret_key = secrets.get(MINISIGN_SECRET_KEY)
    password = secrets.get(MINISIGN_PASSWORD)
    _require(type(secret_key) is str and bool(secret_key),
             "missing minisign secret key")
    _require(password is None or type(password) is str,
             "invalid minisign password")
    control = inputs_flow._path_env(env, CONTROL_ENV, "control checkout")
    candidate = inputs_flow._path_env(
        env, CANDIDATE_ENV, "candidate checkout")
    root = _work_root(env, create=False)
    state = _load_state(root, context)
    manifest_names = {row["name"] for row in state["files"]}
    expected_names = manifest_names | {SUMS_NAME, SUMS_TXT_NAME}
    files = _private_files(root / "publish", expected_names)
    sums = intake._read_regular(files[SUMS_NAME], MAX_SUMS_BYTES, SUMS_NAME)
    sums_txt = intake._read_regular(
        files[SUMS_TXT_NAME], MAX_SUMS_BYTES, SUMS_TXT_NAME)
    _require(sums == sums_txt
             and sha256_bytes(sums) == state["checksumSha256"],
             "staged checksum lists changed before signing")
    entries = {row["name"]: row["sha256"] for row in state["files"]}
    release_stage._validate_checksum_lists(sums_txt, entries)
    tools_lock = _load_tools_lock(control, context["workflow_sha"])
    key = load_release_key(
        control, candidate, context["workflow_sha"],
        state["source"]["revision"])
    program = _minisign_program(tools_lock, root, minisign_path, sleep)
    signature_path = root / "publish" / SIGNATURE_NAME
    _require(not os.path.lexists(signature_path),
             "release signature already exists")
    _sign_sums(files[SUMS_TXT_NAME], signature_path, state["version"],
               secret_key, password, program, root)
    try:
        info, _sums = _verify_signature_files(
            program, files[SUMS_TXT_NAME], signature_path,
            public_key=key["key"], version=state["version"], root=root)
    except Refused:
        signature_path.unlink(missing_ok=True)
        raise
    return {
        "version": state["version"],
        "signature": str(signature_path),
        "trustedComment": info["trustedComment"],
        "keyId": info["keyId"],
    }


# ---------------------------------------------------------------------------
# Publish command


def _list_release_assets(api, release_id):
    assets = []
    complete = False
    for page in range(1, MAX_PAGES + 1):
        _status, document = api.get_json(
            "GET",
            f"repos/{DIST_REPO}/releases/{release_id}/assets"
            f"?per_page=100&page={page}",
            allowed=(200,))
        _require(type(document) is list,
                 "release asset listing is invalid")
        _require(len(document) <= 100, "release asset page is oversized")
        for row in document:
            _require(type(row) is dict
                     and type(row.get("id")) is int
                     and 0 < row["id"] < 10 ** 20
                     and type(row.get("name")) is str
                     and type(row.get("state")) is str
                     and type(row.get("size")) is int
                     and row["size"] >= 0
                     and type(row.get("digest")) is str
                     and SHA.fullmatch(row["digest"]) is not None,
                     "release asset metadata is invalid")
            assets.append(row)
            _require(len(assets) <= MAX_ASSETS,
                     "release asset listing is too large")
        if len(document) < 100:
            complete = True
            break
    _require(complete, "release asset listing is incomplete")
    return assets


def marked_draft_body(notes_text, *, run_id, workflow_sha):
    """Return the draft body carrying this run's unique ownership marker."""
    _require(type(notes_text) is str
             and type(run_id) is int and 0 < run_id < 10 ** 20
             and type(workflow_sha) is str
             and COMMIT.fullmatch(workflow_sha) is not None,
             "invalid draft marker inputs")
    marker = (f"<!-- intcad-release-publish run={run_id} "
              f"workflow={workflow_sha} -->")
    separator = "" if notes_text.endswith("\n") else "\n"
    return notes_text + separator + marker + "\n"


def _safe_draft_text(value, limit=80):
    if type(value) is not str or any(ord(char) < 32 for char in value):
        return "<invalid>"
    return value[:limit]


def _draft_label(row):
    return (f"{row.get('id')} (tag {_safe_draft_text(row.get('tag_name'))}, "
            f"name {_safe_draft_text(row.get('name'))})")


def _reconcile_uncertain_draft(api, *, tag, expected_name, expected_body):
    rows = _list_releases(api)
    matching = []
    for row in rows:
        if row["draft"] is not True or row["tag_name"] != tag:
            continue
        name = row.get("name")
        if type(name) is str and name == expected_name:
            matching.append(row)
    if len(matching) != 1:
        labels = (", ".join(_draft_label(row) for row in matching)
                  if matching else "none")
        raise DraftCreateRefused(
            "Release publication refused: draft creation is uncertain; "
            f"matching drafts: {labels}.")
    row = matching[0]
    body = row.get("body")
    if type(body) is not str or body != expected_body:
        raise DraftCreateRefused(
            "Release publication refused: draft creation is uncertain; "
            f"draft {_draft_label(row)} is not proven to belong to this run.")
    return row["id"]


def _validate_release(document, *, release_id, tag, version, draft,
                      body=None):
    _require(type(document) is dict
             and type(document.get("id")) is int
             and document["id"] == release_id
             and type(document.get("tag_name")) is str
             and document["tag_name"] == tag
             and type(document.get("name")) is str
             and document["name"] == f"Intcad {version}"
             and type(document.get("target_commitish")) is str
             and document["target_commitish"] == "main"
             and type(document.get("draft")) is bool
             and document["draft"] is draft
             and type(document.get("prerelease")) is bool
             and document["prerelease"] is False,
             "release read-back differs from the expected release")
    if body is not None:
        _require(type(document.get("body")) is str
                 and document["body"] == body,
                 "release read-back body differs from the expected body")


def _upload_asset(api, draft_id, name, path, timeout):
    route = (f"repos/{DIST_REPO}/releases/{draft_id}/assets"
             f"?name={quote(name, safe='')}")
    status, raw = api.request_bytes(
        "POST", route, host="uploads", body_file=path,
        allowed=(201,), timeout=timeout,
        content_type="application/octet-stream",
        limit=1024 * 1024)
    document = intake._json(raw, "release asset upload")
    _require(status == 201 and type(document) is dict
             and type(document.get("id")) is int
             and 0 < document["id"] < 10 ** 20
             and type(document.get("name")) is str
             and document["name"] == name,
             "release asset upload response is invalid")
    return document["id"]


def publish_from_environment(environ=None, *, transport=None,
                             minisign_path=None, sleep=None, now=None):
    env, secrets = _take_sensitive(environ)
    client_token = secrets.get(CLIENT_TOKEN_ENV)
    installation_token = secrets.get(INSTALLATION_TOKEN_ENV)
    write_token = secrets.get(WRITE_TOKEN_ENV)
    _require(type(client_token) is str and bool(client_token),
             "missing release client token")
    _require(type(installation_token) is str and bool(installation_token),
             "missing release installation token")
    _require(type(write_token) is str and bool(write_token),
             "missing release write token")
    context = _require_release_context(
        _trusted_context(env), "publication")
    control = inputs_flow._path_env(env, CONTROL_ENV, "control checkout")
    candidate = inputs_flow._path_env(
        env, CANDIDATE_ENV, "candidate checkout")
    root = _work_root(env, create=False)
    state = _load_state(root, context)
    version = state["version"]
    _require(_env_text(env, VERSION_ENV) == version
             and _env_text(env, SOURCE_REVISION_ENV, COMMIT)
             == state["source"]["revision"]
             and _env_number(env, MANIFEST_ARTIFACT_ID_ENV)
             == state["manifestArtifact"]["artifactId"]
             and _env_text(env, MANIFEST_ARCHIVE_SHA256_ENV, SHA)
             == state["manifestArtifact"]["digest"]
             and _env_text(env, MANIFEST_SHA256_ENV, SHA)
             == state["manifestSha256"],
             "release publication inputs differ from the prepared state")
    expected_names = (
        {row["name"] for row in state["files"]}
        | {SUMS_NAME, SUMS_TXT_NAME, SIGNATURE_NAME})
    files = _private_files(root / "publish", expected_names)
    local = {}
    for row in state["files"]:
        local[row["name"]] = _hash_verify(
            files[row["name"]], row["bytes"], row["sha256"],
            f"release file {row['name']}")
    sums = intake._read_regular(files[SUMS_NAME], MAX_SUMS_BYTES, SUMS_NAME)
    sums_txt = intake._read_regular(
        files[SUMS_TXT_NAME], MAX_SUMS_BYTES, SUMS_TXT_NAME)
    _require(sums == sums_txt
             and sha256_bytes(sums) == state["checksumSha256"],
             "staged checksum lists changed before publication")
    entries = {row["name"]: row["sha256"] for row in state["files"]}
    release_stage._validate_checksum_lists(sums_txt, entries)
    _size, _digest = intake._hash_path(files[SUMS_NAME])
    local[SUMS_NAME] = (_size, _digest)
    _size, _digest = intake._hash_path(files[SUMS_TXT_NAME])
    local[SUMS_TXT_NAME] = (_size, _digest)
    signature_raw = intake._read_regular(
        files[SIGNATURE_NAME], MAX_SIGNATURE_BYTES, "release signature")
    local[SIGNATURE_NAME] = (len(signature_raw), sha256_bytes(signature_raw))
    notes = intake._read_regular(
        root / "notes.bin", MAX_NOTES_BYTES, "release notes")
    _require(sha256_bytes(notes) == state["notesSha256"],
             "release notes changed before publication")
    try:
        notes_text = notes.decode("utf-8")
    except UnicodeDecodeError:
        raise Refused("release notes are not UTF-8") from None
    manifest_raw = intake._read_regular(
        root / MANIFEST_NAME, MAX_MANIFEST_BYTES, "release manifest")
    _require(sha256_bytes(manifest_raw) == state["manifestSha256"],
             "release manifest changed before publication")
    tools_lock = _load_tools_lock(control, context["workflow_sha"])
    key = load_release_key(
        control, candidate, context["workflow_sha"],
        state["source"]["revision"])
    validate_signature(
        signature_raw, public_key=key["key"], version=version)
    program = _minisign_program(tools_lock, root, minisign_path, sleep)
    transport_object = UrllibTransport() if transport is None else transport
    installation_api = ApiClient(
        transport_object, installation_token, sleep=sleep)
    _verify_installation(installation_api)
    installation_api = None
    installation_token = None
    client_api = ApiClient(transport_object, client_token, sleep=sleep)
    api = ApiClient(transport_object, write_token, sleep=sleep)
    checks = _run_preflight(
        api, client_api, version, include_drafts=True)
    tag = "v" + version
    expected_name = f"Intcad {version}"
    marker_line = (f"<!-- intcad-release-publish run={context['run_id']} "
                   f"workflow={context['workflow_sha']} -->")
    _require(marker_line not in notes_text,
             "release notes contain the draft ownership marker")
    marked_body = marked_draft_body(
        notes_text, run_id=context["run_id"],
        workflow_sha=context["workflow_sha"])
    draft_request = root / "draft-request.json"
    _write_private_json(draft_request, {
        "tag_name": tag, "target_commitish": "main",
        "name": expected_name, "body": marked_body,
        "draft": True, "prerelease": False,
    })
    try:
        created = api.create_draft_once(
            f"repos/{DIST_REPO}/releases", draft_request)
    except _DraftUncertain:
        draft_id = _reconcile_uncertain_draft(
            api, tag=tag, expected_name=expected_name,
            expected_body=marked_body)
        _write_private_json(root / "draft.json", {
            "schemaVersion": 1, "kind": "intcad-client-release-draft",
            "id": draft_id, "tag": tag,
        })
        adopted = api.get_json(
            "GET", f"repos/{DIST_REPO}/releases/{draft_id}",
            allowed=(200,))[1]
        _validate_release(adopted, release_id=draft_id, tag=tag,
                          version=version, draft=True, body=marked_body)
    else:
        _require(type(created) is dict
                 and type(created.get("id")) is int
                 and 0 < created["id"] < 10 ** 20
                 and type(created.get("tag_name")) is str
                 and created["tag_name"] == tag,
                 "GitHub did not return the created draft")
        draft_id = created["id"]
        _write_private_json(root / "draft.json", {
            "schemaVersion": 1, "kind": "intcad-client-release-draft",
            "id": draft_id, "tag": tag,
        })
        _validate_release(created, release_id=draft_id, tag=tag,
                          version=version, draft=True, body=marked_body)
    for name in sorted(expected_names):
        _upload_asset(api, draft_id, name, files[name], UPLOAD_TIMEOUT)
    release_doc = api.get_json(
        "GET", f"repos/{DIST_REPO}/releases/{draft_id}", allowed=(200,))[1]
    _validate_release(release_doc, release_id=draft_id, tag=tag,
                      version=version, draft=True, body=marked_body)
    asset_rows = _list_release_assets(api, draft_id)
    _require(len(asset_rows) == len(expected_names),
             "release asset metadata count differs from 18")
    asset_by_name = {}
    seen_asset_ids = set()
    for row in asset_rows:
        name = row["name"]
        _require(name in expected_names and name not in asset_by_name
                 and row["id"] not in seen_asset_ids,
                 "release asset metadata names or IDs differ")
        seen_asset_ids.add(row["id"])
        size, digest = local[name]
        _require(row["state"] == "uploaded"
                 and row["size"] == size
                 and row["digest"] == digest,
                 f"release asset metadata differs for {name}")
        asset_by_name[name] = row
    _require(set(asset_by_name) == expected_names,
             "release asset metadata is incomplete")
    readback_sum = None
    readback_signature = None
    for name in sorted(expected_names):
        row = asset_by_name[name]
        size, digest = local[name]
        capture = 1024 * 1024 if name in (SUMS_TXT_NAME, SIGNATURE_NAME) else 0
        result = api.download_hash(
            f"repos/{DIST_REPO}/releases/assets/{row['id']}",
            max(size, 1), capture_limit=capture)
        _require(result["size"] == size and result["digest"] == digest,
                 f"release asset bytes differ for {name}")
        if name == SUMS_TXT_NAME:
            _require(result["data"] == sums_txt,
                     "read-back checksum list differs")
            readback_sum = result["data"]
        elif name == SIGNATURE_NAME:
            _require(result["data"] == signature_raw,
                     "read-back signature differs")
            readback_signature = result["data"]
    readback_dir = _new_directory(root / "readback")
    intake._write_private(readback_dir / SUMS_TXT_NAME, readback_sum)
    intake._write_private(readback_dir / SIGNATURE_NAME, readback_signature)
    info, verified_sums = _verify_signature_files(
        program, readback_dir / SUMS_TXT_NAME,
        readback_dir / SIGNATURE_NAME, public_key=key["key"],
        version=version, root=root)
    _require(verified_sums == sums_txt
             and sha256_bytes(verified_sums) == state["checksumSha256"],
             "verified read-back checksum list differs")
    patch_request = root / "patch-request.json"
    _write_private_json(patch_request, {
        "draft": False, "make_latest": "true", "body": notes_text,
    })
    status, raw = api.request_bytes(
        "PATCH", f"repos/{DIST_REPO}/releases/{draft_id}",
        body_file=patch_request, allowed=(200,),
        timeout=REQUEST_TIMEOUT, content_type="application/json")
    patched = intake._json(raw, "release publication")
    _require(status == 200, "release publication response is invalid")
    _validate_release(patched, release_id=draft_id, tag=tag,
                      version=version, draft=False, body=notes_text)
    published = api.get_json(
        "GET", f"repos/{DIST_REPO}/releases/{draft_id}", allowed=(200,))[1]
    _validate_release(published, release_id=draft_id, tag=tag,
                      version=version, draft=False, body=notes_text)
    latest = _latest_release(api, required=True)
    _validate_release(latest, release_id=draft_id, tag=tag,
                      version=version, draft=False, body=notes_text)
    _status, tag_doc = api.get_json(
        "GET", f"repos/{DIST_REPO}/git/ref/tags/{tag}", allowed=(200,))
    _require(type(tag_doc) is dict
             and type(tag_doc.get("ref")) is str
             and tag_doc["ref"] == f"refs/tags/{tag}"
             and type(tag_doc.get("object")) is dict
             and type(tag_doc["object"].get("type")) is str
             and tag_doc["object"]["type"] in ("commit", "tag")
             and type(tag_doc["object"].get("sha")) is str
             and COMMIT.fullmatch(tag_doc["object"]["sha"]) is not None,
             "distribution tag read-back is invalid")
    role_by_name = {row["name"]: row["role"] for row in state["files"]}
    assets_record = []
    for name in sorted(expected_names):
        row = asset_by_name[name]
        role = role_by_name.get(name)
        if name in (SUMS_NAME, SUMS_TXT_NAME):
            role = "checksum"
        elif name == SIGNATURE_NAME:
            role = "signature"
        assets_record.append({
            "name": name, "id": row["id"], "size": row["size"],
            "sha256": row["digest"], "role": role,
        })
    record = {
        "schemaVersion": 1,
        "kind": "intcad-client-release-record",
        "run": {
            "id": context["run_id"], "attempt": 1,
            "workflowSha": context["workflow_sha"],
        },
        "version": version,
        "bindingSha256": state["bindingSha256"],
        "source": {
            "revision": state["source"]["revision"],
            "tree": state["source"]["tree"],
            "lockSha256": state["source"]["lockSha256"],
            "sourceDateEpoch": state["sourceDateEpoch"],
        },
        "release": {
            "id": draft_id, "tag": tag, "name": f"Intcad {version}",
            "latest": True, "assets": assets_record,
        },
        "inputs": {
            "manifestArtifact": state["manifestArtifact"],
            "manifestSha256": state["manifestSha256"],
            "notesSha256": state["notesSha256"],
            "files": state["files"],
            "checksums": {
                SUMS_NAME: local[SUMS_NAME][1],
                SUMS_TXT_NAME: local[SUMS_TXT_NAME][1],
                SIGNATURE_NAME: local[SIGNATURE_NAME][1],
                "keyId": info["keyId"],
                "trustedComment": info["trustedComment"],
            },
            "preflight": {
                "latestReleaseTag": checks["latest_release_tag"],
                "immutableReleases": checks["immutable_releases"],
            },
        },
    }
    record_path = root / "release-record.json"
    _write_private_json(record_path, record)
    written = intake._read_regular(
        record_path, MAX_STATE_BYTES, "release record")
    _require(written == _canonical(record) + b"\n",
             "release record changed after writing")
    inputs_flow._write_outputs(env, {"record": str(record_path)})
    return record


# ---------------------------------------------------------------------------
# Cleanup command


def cleanup_from_environment(environ=None, *, transport=None, sleep=None):
    env, secrets = _take_sensitive(environ)
    context = _require_release_context(
        _trusted_context(env), "cleanup")
    root = _optional_work_root(env)
    if root is None:
        return {"deleted": False, "draft": None}
    draft = _load_draft_state(root)
    if draft is None:
        return {"deleted": False, "draft": None}
    token = secrets.get(WRITE_TOKEN_ENV)
    _require(type(token) is str and bool(token),
             "missing release write token")
    api = ApiClient(
        UrllibTransport() if transport is None else transport,
        token, sleep=sleep)
    route = f"repos/{DIST_REPO}/releases/{draft['id']}"
    _status, document = api.get_json(
        "GET", route, allowed=(200, 404))
    if document is None:
        return {"deleted": False, "draft": draft["id"], "already_gone": True}
    _require(type(document) is dict
             and type(document.get("id")) is int
             and document["id"] == draft["id"]
             and type(document.get("tag_name")) is str
             and document["tag_name"] == draft["tag"]
             and type(document.get("draft")) is bool,
             "release cleanup identity mismatch")
    if document["draft"] is not True:
        return {"deleted": False, "draft": draft["id"], "published": True}
    api.request_bytes("DELETE", route, allowed=(204,),
                      timeout=REQUEST_TIMEOUT)
    _status, remaining = api.get_json(
        "GET", route, allowed=(200, 404))
    _require(remaining is None, "draft release remains after deletion")
    return {"deleted": True, "draft": draft["id"]}


# ---------------------------------------------------------------------------
# Release-secret verification probe and draft rehearsal


def _validate_rehearsal_release(document, *, release_id, tag, draft,
                                body=None):
    _require(type(document) is dict
             and type(document.get("id")) is int
             and document["id"] == release_id
             and type(document.get("tag_name")) is str
             and document["tag_name"] == tag
             and type(document.get("name")) is str
             and document["name"] == tag
             and type(document.get("target_commitish")) is str
             and document["target_commitish"] == "main"
             and type(document.get("draft")) is bool
             and document["draft"] is draft
             and type(document.get("prerelease")) is bool
             and document["prerelease"] is False,
             "rehearsal release read-back differs from the expected draft")
    if body is not None:
        _require(type(document.get("body")) is str
                 and document["body"] == body,
                 "rehearsal release read-back body differs")


def _write_rehearsal_state(root, context, draft_id, tag):
    _write_private_json(root / DRAFT_REHEARSAL_STATE_NAME, {
        "schemaVersion": 1,
        "kind": DRAFT_REHEARSAL_KIND,
        "id": draft_id,
        "tag": tag,
        "run": {
            "id": context["run_id"], "attempt": 1,
            "workflowSha": context["workflow_sha"],
        },
    })


def _load_rehearsal_draft_state(root, context):
    path = root / DRAFT_REHEARSAL_STATE_NAME
    if not os.path.lexists(path):
        return None
    document = _read_private_json(
        path, 4096, "draft rehearsal state")
    _require(type(document) is dict and set(document) == {
        "schemaVersion", "kind", "id", "tag", "run"},
        "draft rehearsal state fields differ")
    _require(type(document["schemaVersion"]) is int
             and document["schemaVersion"] == 1
             and type(document["kind"]) is str
             and document["kind"] == DRAFT_REHEARSAL_KIND,
             "draft rehearsal state header is invalid")
    _require(type(document["id"]) is int
             and 0 < document["id"] < 10 ** 20
             and type(document["tag"]) is str
             and document["tag"] == (
                 f"{REHEARSAL_TAG_PREFIX}{context['run_id']}"),
             "draft rehearsal state is invalid")
    run = document["run"]
    _require(type(run) is dict and set(run) == {
        "id", "attempt", "workflowSha"},
        "draft rehearsal state run is invalid")
    _require(type(run["id"]) is int
             and run["id"] == context["run_id"]
             and type(run["attempt"]) is int and run["attempt"] == 1
             and type(run["workflowSha"]) is str
             and run["workflowSha"] == context["workflow_sha"],
             "draft rehearsal state names another run")
    return document


def _delete_rehearsal_draft(api, draft_id, tag):
    route = f"repos/{DIST_REPO}/releases/{draft_id}"
    _status, document = api.get_json("GET", route, allowed=(200, 404))
    release_deleted = False
    if document is not None:
        _require(type(document) is dict
                 and type(document.get("id")) is int
                 and document["id"] == draft_id
                 and type(document.get("tag_name")) is str
                 and document["tag_name"] == tag
                 and type(document.get("draft")) is bool,
                 "rehearsal cleanup identity mismatch")
        _require(document["draft"] is True,
                 "rehearsal release is not a draft")
        api.request_bytes(
            "DELETE", route, allowed=(204,), timeout=REQUEST_TIMEOUT)
        release_deleted = True
        _status, remaining = api.get_json(
            "GET", route, allowed=(200, 404))
        _require(remaining is None, "draft rehearsal remains after deletion")
    tag_route = (
        f"repos/{DIST_REPO}/git/ref/tags/{quote(tag, safe='')}")
    delete_tag_route = (
        f"repos/{DIST_REPO}/git/refs/tags/{quote(tag, safe='')}")
    _status, tag_document = api.get_json(
        "GET", tag_route, allowed=(200, 404))
    tag_deleted = False
    if tag_document is not None:
        _require(type(tag_document) is dict
                 and type(tag_document.get("ref")) is str
                 and tag_document["ref"] == f"refs/tags/{tag}",
                 "rehearsal tag read-back is invalid")
        api.request_bytes(
            "DELETE", delete_tag_route, allowed=(204,),
            timeout=REQUEST_TIMEOUT)
        tag_deleted = True
        _status, remaining_tag = api.get_json(
            "GET", tag_route, allowed=(200, 404))
        _require(remaining_tag is None, "rehearsal tag remains after deletion")
    return {"releaseDeleted": release_deleted, "tagDeleted": tag_deleted}


def probe_from_environment(environ=None, *, minisign_path=None, sleep=None):
    env, secrets = _take_sensitive(environ)
    secret_key = secrets.get(MINISIGN_SECRET_KEY)
    password = secrets.get(MINISIGN_PASSWORD)
    _require(type(secret_key) is str and bool(secret_key),
             "missing minisign secret key")
    _require(password is None or (
        type(password) is str and "\n" not in password
        and "\r" not in password), "invalid minisign password")
    context = _verify_context(env)
    control = inputs_flow._path_env(env, CONTROL_ENV, "control checkout")
    root = _work_root(env, create=True, name=PROBE_WORK_NAME)
    tools_lock = _load_tools_lock(control, context["workflow_sha"])
    public_key = _control_constant(control, context["workflow_sha"])
    program = _minisign_program(tools_lock, root, minisign_path, sleep)
    comment = f"{PROBE_TRUSTED_PREFIX}{context['run_id']}"
    probe = root / "probe.txt"
    intake._write_private(probe, (
        f"intcad release secret probe {context['run_id']}\n").encode("utf-8"))
    signature = root / "probe.txt.minisig"
    _sign_file(probe, signature, comment, secret_key, password, program, root)
    raw_signature = intake._read_regular(
        signature, MAX_SIGNATURE_BYTES, "release probe signature")
    info = validate_signature(
        raw_signature, public_key=public_key, trusted_comment=comment)
    _run_minisign([
        program, "-V", "-P", public_key, "-m", probe, "-x", signature,
    ], input_bytes=b"", root=root)
    return {
        "trustedComment": info["trustedComment"],
        "keyId": info["keyId"],
    }


def draft_rehearsal_from_environment(environ=None, *, transport=None,
                                     minisign_path=None, sleep=None):
    env, secrets = _take_sensitive(environ)
    client_token = secrets.get(CLIENT_TOKEN_ENV)
    write_token = secrets.get(WRITE_TOKEN_ENV)
    secret_key = secrets.get(MINISIGN_SECRET_KEY)
    password = secrets.get(MINISIGN_PASSWORD)
    _require(type(client_token) is str and bool(client_token),
             "missing release client token")
    _require(type(write_token) is str and bool(write_token),
             "missing release write token")
    _require(type(secret_key) is str and bool(secret_key),
             "missing minisign secret key")
    _require(password is None or (
        type(password) is str and "\n" not in password
        and "\r" not in password), "invalid minisign password")
    context = _draft_rehearsal_context(env)
    control = inputs_flow._path_env(env, CONTROL_ENV, "control checkout")
    root = _work_root(env, create=True, name=DRAFT_REHEARSAL_WORK_NAME)
    run_id = context["run_id"]
    workflow_sha = context["workflow_sha"]
    tag = f"{REHEARSAL_TAG_PREFIX}{run_id}"
    trusted_comment = f"{REHEARSAL_TRUSTED_PREFIX}{run_id}"
    tools_lock = _load_tools_lock(control, workflow_sha)
    public_key = _control_constant(control, workflow_sha)
    program = _minisign_program(tools_lock, root, minisign_path, sleep)
    transport_object = UrllibTransport() if transport is None else transport
    client_api = ApiClient(transport_object, client_token, sleep=sleep)
    api = ApiClient(transport_object, write_token, sleep=sleep)
    # Mirror publish: the drafts-included distribution preflight uses the
    # write-token client, because GitHub lists drafts only to push callers.
    checks = _run_draft_rehearsal_preflight(api, client_api, run_id)

    assets = _new_directory(root / "assets")
    probe_raw = (
        f"Intcad publication draft rehearsal run={run_id} "
        f"workflow={workflow_sha}\n").encode("utf-8")
    intake._write_private(assets / REHEARSAL_PROBE_NAME, probe_raw)
    entries = {REHEARSAL_PROBE_NAME: sha256_bytes(probe_raw)}
    sums_raw = release_stage._build_checksum_list(entries, expected_count=1)
    intake._write_private(assets / SUMS_TXT_NAME, sums_raw)
    _sign_file(assets / SUMS_TXT_NAME, assets / SIGNATURE_NAME,
               trusted_comment, secret_key, password, program, root)
    info, verified_sums = _verify_signature_files(
        program, assets / SUMS_TXT_NAME, assets / SIGNATURE_NAME,
        public_key=public_key, trusted_comment=trusted_comment, root=root)
    _require(verified_sums == sums_raw
             and info["trustedComment"] == trusted_comment,
             "rehearsal signature verification differs")
    asset_names = sorted(REHEARSAL_ASSET_NAMES)
    local = {}
    for name in asset_names:
        local[name] = intake._hash_path(assets / name)

    body = marked_draft_body(
        REHEARSAL_DRAFT_BODY, run_id=run_id, workflow_sha=workflow_sha)
    draft_request = root / "draft-request.json"
    _write_private_json(draft_request, {
        "tag_name": tag, "target_commitish": "main",
        "name": tag, "body": body, "draft": True, "prerelease": False,
    })
    draft_id = None
    cleaned = False
    try:
        try:
            created = api.create_draft_once(
                f"repos/{DIST_REPO}/releases", draft_request)
        except _DraftUncertain:
            draft_id = _reconcile_uncertain_draft(
                api, tag=tag, expected_name=tag, expected_body=body)
            _write_rehearsal_state(root, context, draft_id, tag)
            adopted = api.get_json(
                "GET", f"repos/{DIST_REPO}/releases/{draft_id}",
                allowed=(200,))[1]
            _validate_rehearsal_release(
                adopted, release_id=draft_id, tag=tag, draft=True, body=body)
        else:
            _require(type(created) is dict
                     and type(created.get("id")) is int
                     and 0 < created["id"] < 10 ** 20
                     and type(created.get("tag_name")) is str
                     and created["tag_name"] == tag,
                     "GitHub did not return the created rehearsal draft")
            draft_id = created["id"]
            _write_rehearsal_state(root, context, draft_id, tag)
            _validate_rehearsal_release(
                created, release_id=draft_id, tag=tag, draft=True, body=body)
        for name in asset_names:
            _upload_asset(
                api, draft_id, name, assets / name, UPLOAD_TIMEOUT)
        release_doc = api.get_json(
            "GET", f"repos/{DIST_REPO}/releases/{draft_id}",
            allowed=(200,))[1]
        _validate_rehearsal_release(
            release_doc, release_id=draft_id, tag=tag, draft=True, body=body)
        asset_rows = _list_release_assets(api, draft_id)
        _require(len(asset_rows) == len(asset_names),
                 "rehearsal asset metadata count differs")
        asset_by_name = {}
        seen_asset_ids = set()
        for row in asset_rows:
            name = row["name"]
            _require(name in local and name not in asset_by_name
                     and row["id"] not in seen_asset_ids,
                     "rehearsal asset metadata names or IDs differ")
            seen_asset_ids.add(row["id"])
            size, digest = local[name]
            _require(row["state"] == "uploaded"
                     and row["size"] == size
                     and row["digest"] == digest,
                     f"rehearsal asset metadata differs for {name}")
            asset_by_name[name] = row
        _require(sorted(asset_by_name) == asset_names,
                 "rehearsal asset metadata is incomplete")
        readback = {}
        for name in asset_names:
            row = asset_by_name[name]
            size, digest = local[name]
            result = api.download_hash(
                f"repos/{DIST_REPO}/releases/assets/{row['id']}",
                max(size, 1), capture_limit=MAX_REHEARSAL_ASSET_BYTES)
            _require(result["size"] == size and result["digest"] == digest,
                     f"rehearsal asset bytes differ for {name}")
            raw = intake._read_regular(
                assets / name, MAX_REHEARSAL_ASSET_BYTES,
                f"rehearsal asset {name}")
            _require(result["data"] == raw,
                     f"rehearsal asset read-back differs for {name}")
            readback[name] = result["data"]
        readback_dir = _new_directory(root / "readback")
        intake._write_private(
            readback_dir / SUMS_TXT_NAME, readback[SUMS_TXT_NAME])
        intake._write_private(
            readback_dir / SIGNATURE_NAME, readback[SIGNATURE_NAME])
        read_info, verified_readback = _verify_signature_files(
            program, readback_dir / SUMS_TXT_NAME,
            readback_dir / SIGNATURE_NAME, public_key=public_key,
            trusted_comment=trusted_comment, root=root)
        _require(
            verified_readback == readback[SUMS_TXT_NAME]
            and read_info["trustedComment"] == trusted_comment,
            "verified read-back rehearsal checksum list differs")
        deleted = _delete_rehearsal_draft(api, draft_id, tag)
        cleaned = True
        return {
            "schemaVersion": 1,
            "kind": DRAFT_REHEARSAL_KIND,
            "tag": tag,
            "draftId": draft_id,
            "trustedComment": read_info["trustedComment"],
            "keyId": read_info["keyId"],
            "assets": [{
                "name": name,
                "id": asset_by_name[name]["id"],
                "size": asset_by_name[name]["size"],
                "sha256": asset_by_name[name]["digest"],
            } for name in asset_names],
            "preflight": checks,
            "deleted": {
                "draftId": draft_id,
                "tag": tag,
                "confirmed": True,
                "releaseDeleted": deleted["releaseDeleted"],
                "tagDeleted": deleted["tagDeleted"],
            },
        }
    finally:
        if draft_id is not None and not cleaned:
            _delete_rehearsal_draft(api, draft_id, tag)


def draft_rehearsal_cleanup_from_environment(environ=None, *, transport=None,
                                              sleep=None):
    env, secrets = _take_sensitive(environ)
    context = _draft_rehearsal_context(env)
    root = _optional_work_root(env, name=DRAFT_REHEARSAL_WORK_NAME)
    if root is None:
        return {"deleted": False, "draft": None, "tag": None}
    draft = _load_rehearsal_draft_state(root, context)
    if draft is None:
        return {"deleted": False, "draft": None, "tag": None}
    token = secrets.get(WRITE_TOKEN_ENV)
    _require(type(token) is str and bool(token),
             "missing release write token")
    api = ApiClient(
        UrllibTransport() if transport is None else transport,
        token, sleep=sleep)
    deleted = _delete_rehearsal_draft(api, draft["id"], draft["tag"])
    return {
        "deleted": deleted["releaseDeleted"] or deleted["tagDeleted"],
        "draft": draft["id"],
        "tag": draft["tag"],
    }


# ---------------------------------------------------------------------------
# CLI


def _cli_main(argv, environ, *, transport=None, minisign_path=None):
    source = os.environ if environ is None else environ
    env = dict(source)
    parser = inputs_flow._RefusingArgumentParser(description=__doc__)
    parser.add_argument(
        "phase", choices=(
            "preflight", "prepare", "sign", "publish", "cleanup",
            "probe", "draft-rehearsal", "draft-cleanup"))
    phase = "publication"
    try:
        arguments = parser.parse_args(argv)
        phase = arguments.phase
        if phase == "preflight":
            result = preflight_from_environment(env, transport=transport)
            if result.get("immutable_warning"):
                print("::warning::immutable releases setting is unavailable.")
            print(PREFLIGHT_PASS)
        elif phase == "prepare":
            prepare_from_environment(env, transport=transport)
            print(PREPARE_PASS)
        elif phase == "sign":
            sign_from_environment(env, minisign_path=minisign_path)
            print(SIGN_PASS)
        elif phase == "publish":
            publish_from_environment(
                env, transport=transport, minisign_path=minisign_path)
            print(PUBLISH_PASS)
        elif phase == "cleanup":
            cleanup_from_environment(env, transport=transport)
            print(CLEANUP_PASS)
        elif phase == "probe":
            probe_from_environment(env, minisign_path=minisign_path)
            print(PROBE_PASS)
        elif phase == "draft-rehearsal":
            draft_rehearsal_from_environment(
                env, transport=transport, minisign_path=minisign_path)
            print(DRAFT_REHEARSAL_PASS)
        elif phase == "draft-cleanup":
            draft_rehearsal_cleanup_from_environment(
                env, transport=transport)
            print(DRAFT_REHEARSAL_CLEANUP_PASS)
        else:
            raise Refused("invalid release publish phase")
        return 0
    except (StaleDraftRefused, DraftCreateRefused) as error:
        print(str(error), file=sys.stderr)
        return 1
    except ReleaseListingOverCap:
        print(RELEASE_LISTING_REFUSED, file=sys.stderr)
        return 1
    except (Refused, SystemExit):
        messages = {
            "preflight": PREFLIGHT_REFUSED, "prepare": PREPARE_REFUSED,
            "sign": SIGN_REFUSED, "publish": PUBLISH_REFUSED,
            "cleanup": CLEANUP_REFUSED,
            "probe": PROBE_REFUSED,
            "draft-rehearsal": DRAFT_REHEARSAL_REFUSED,
            "draft-cleanup": DRAFT_REHEARSAL_CLEANUP_REFUSED,
        }
        print(messages.get(phase, "Release publication refused."),
              file=sys.stderr)
        return 1
    except Exception:
        messages = {
            "preflight": PREFLIGHT_FAILED, "prepare": PREPARE_FAILED,
            "sign": SIGN_FAILED, "publish": PUBLISH_FAILED,
            "cleanup": CLEANUP_FAILED,
            "probe": PROBE_FAILED,
            "draft-rehearsal": DRAFT_REHEARSAL_FAILED,
            "draft-cleanup": DRAFT_REHEARSAL_CLEANUP_FAILED,
        }
        print(messages.get(phase, "Release publication failed."),
              file=sys.stderr)
        return 1


def main(argv=None, environ=None):
    return _cli_main(argv, environ)


if __name__ == "__main__":
    raise SystemExit(main())
