"""Provision the pinned official GitHub CLI for the Linux payload verifier.

The verifier needs a fixed GitHub CLI executable to read the exact Client
artifact IDs. This trusted control script downloads only the official Linux
amd64 CLI release, requires HTTPS, verifies the archive SHA-256 before opening
it, reads only the exact regular ``bin/gh`` member, verifies that member's
SHA-256, and writes it into a private runner-temp directory. The credentialed
verifier receives only that absolute path; there is no PATH fallback and no
token is used for the download itself.

This script does not authenticate a release, grant package rights, or publish
anything. The archive and binary pins below are public release identities, not
credentials.
"""

from hashlib import sha256
from io import BytesIO
import http.client
import os
from pathlib import Path
import re
import shutil
import stat
import sys
import tarfile
from urllib.error import HTTPError, URLError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener

REPOSITORY = "cli/cli"
VERSION = "2.102.0"
ASSET = "gh_2.102.0_linux_amd64.tar.gz"
URL = f"https://github.com/{REPOSITORY}/releases/download/v{VERSION}/{ASSET}"
ARCHIVE_SHA256 = "bb766f710eef8ede859c18578c72c327597cd4c8a85b06001b1f3843c6019386"
MEMBER = "gh_2.102.0_linux_amd64/bin/gh"
BINARY_SHA256 = "7469124f706944133d6a169691dd1c6c3511b12e85878d255e044e2948df4c9b"
MAX_ARCHIVE_BYTES = 32 * 1024 * 1024
MAX_BINARY_BYTES = 64 * 1024 * 1024
DIRECTORY = "intcad-gh-cli"
BINARY = "gh"
TIMEOUT_SECONDS = 120
_FAILURE = "Pinned GitHub CLI provisioning failed."
FAILED_MESSAGE = "Pinned GitHub CLI provisioning failed: unexpected control error."
_USER_AGENT = "intcad-client-gh-cli-provisioner"
_BARE_SHA256 = re.compile(r"[0-9a-f]{64}")


class GhCliError(ValueError):
    """The pinned official GitHub CLI could not be provisioned safely."""


def _require(condition, message=_FAILURE):
    if not condition:
        raise GhCliError(message)


def _approved_download_url(url):
    try:
        target = urlsplit(url)
        port = target.port
    except ValueError:
        return False
    return (target.scheme == "https" and port in (None, 443)
            and target.username is None and target.password is None
            and bool(target.hostname))


class _HttpsRedirect(HTTPRedirectHandler):
    """Follow only credential-free HTTPS redirects; the digest is the pin."""

    def redirect_request(self, request, fp, code, msg, headers, newurl):
        _require(_approved_download_url(newurl))
        return Request(newurl, headers={
            "Accept": "application/octet-stream", "User-Agent": _USER_AGENT,
        })


def _read_bounded(response, limit):
    raw = response.read(limit + 1)
    _require(type(raw) is bytes and 0 < len(raw) <= limit)
    return raw


def download_archive(opener=None):
    """Return the exact pinned official archive bytes without any credential."""
    if opener is None:
        # A fixed empty ProxyHandler prevents ambient proxy state from choosing
        # the release host. No Authorization header is ever added.
        opener = build_opener(ProxyHandler({}), _HttpsRedirect())
    request = Request(URL, headers={
        "Accept": "application/octet-stream", "User-Agent": _USER_AGENT,
    })
    try:
        with opener.open(request, timeout=TIMEOUT_SECONDS) as response:
            _require(response.status == 200)
            _require(_approved_download_url(response.geturl()))
            raw = _read_bounded(response, MAX_ARCHIVE_BYTES)
    except GhCliError:
        raise
    except (HTTPError, URLError, http.client.HTTPException, OSError, ValueError):
        raise GhCliError(_FAILURE) from None
    _require(sha256(raw).hexdigest() == ARCHIVE_SHA256)
    return raw


def _target_member(raw_archive, member_name):
    target = None
    try:
        with tarfile.open(fileobj=BytesIO(raw_archive), mode="r:gz") as archive:
            for member in archive:
                if member.name != member_name:
                    continue
                _require(target is None)
                _require(member.isreg() and not member.isdir()
                         and not member.issym() and not member.islnk())
                _require(0 < member.size <= MAX_BINARY_BYTES)
                source = archive.extractfile(member)
                _require(source is not None)
                with source:
                    content = source.read(MAX_BINARY_BYTES + 1)
                _require(len(content) == member.size
                         and 0 < len(content) <= MAX_BINARY_BYTES)
                target = content
    except GhCliError:
        raise
    except (tarfile.TarError, EOFError, OSError, ValueError, UnicodeError):
        raise GhCliError(_FAILURE) from None
    _require(type(target) is bytes)
    return target


def provision_archive(raw_archive, root, *, archive_sha256=None,
                      member_name=None, binary_sha256=None):
    """Verify and write the exact binary member into a new private directory."""
    archive_sha256 = ARCHIVE_SHA256 if archive_sha256 is None else archive_sha256
    member_name = MEMBER if member_name is None else member_name
    binary_sha256 = BINARY_SHA256 if binary_sha256 is None else binary_sha256
    _require(_BARE_SHA256.fullmatch(archive_sha256) is not None
             and _BARE_SHA256.fullmatch(binary_sha256) is not None)
    _require(type(raw_archive) is bytes and 0 < len(raw_archive) <= MAX_ARCHIVE_BYTES)
    _require(sha256(raw_archive).hexdigest() == archive_sha256)
    path = Path(root)
    _require(path.is_absolute() and not path.exists())
    content = _target_member(raw_archive, member_name)
    _require(sha256(content).hexdigest() == binary_sha256)
    path.mkdir(mode=0o700)
    try:
        path.chmod(0o700)
        descriptor = os.open(path / BINARY, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o700)
        try:
            os.fchmod(descriptor, 0o700)
            with os.fdopen(descriptor, "wb") as output:
                descriptor = None
                output.write(content)
        finally:
            if descriptor is not None:
                os.close(descriptor)
        info = (path / BINARY).lstat()
        _require(stat.S_ISREG(info.st_mode)
                 and sha256((path / BINARY).read_bytes()).hexdigest()
                 == binary_sha256)
    except Exception:
        shutil.rmtree(path, ignore_errors=True)
        raise
    return path / BINARY


def _provision_from_environment(environ):
    runner_temp = environ.get("RUNNER_TEMP")
    output_path = environ.get("GITHUB_OUTPUT")
    _require(type(runner_temp) is str and os.path.isabs(runner_temp))
    _require(type(output_path) is str and os.path.isabs(output_path))
    _require(Path(runner_temp).is_dir())
    raw = download_archive()
    path = provision_archive(raw, Path(runner_temp) / DIRECTORY)
    with Path(output_path).open("a", encoding="utf-8") as output:
        print(f"path={path}", file=output)
    return path


def provision_from_environment(environ=None):
    """Download, verify, provision, and emit only the absolute executable path."""
    environ = os.environ if environ is None else environ
    try:
        return _provision_from_environment(environ)
    except GhCliError as error:
        if str(error) == _FAILURE:
            raise
        raise GhCliError(FAILED_MESSAGE) from None
    except Exception:
        raise GhCliError(FAILED_MESSAGE) from None


def main():
    try:
        provision_from_environment()
    except GhCliError as error:
        if str(error) == FAILED_MESSAGE:
            print(FAILED_MESSAGE, file=sys.stderr)
        elif str(error) == _FAILURE:
            print(_FAILURE, file=sys.stderr)
        else:
            print(FAILED_MESSAGE, file=sys.stderr)
        return 1
    except Exception:
        print(FAILED_MESSAGE, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
