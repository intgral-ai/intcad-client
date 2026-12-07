"""Offline tests for the private sccache snapshot lifecycle.

The signed HTTP client, restore, materialize, package, and save paths are
exercised with synthetic bytes and fake connections. No test opens a network
connection, reads a real credential, or invokes the AWS CLI.
"""

from __future__ import annotations

import base64
from contextlib import nullcontext, redirect_stdout
import hashlib
import io
import json
import os
from pathlib import Path
import re
import ssl
import stat
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import Mock, patch
import zipfile

import desktop_build_cache as cache
import desktop_build_native as native
import desktop_build_run as build

WORKFLOW = Path(__file__).resolve().parents[1] / "workflows/desktop-build.yml"
HERE = Path(__file__).resolve().parent
PLATFORMS = ("linux-x64", "windows-x64", "macos-arm64")
CLIENT_KEYS = {
    "RUSTC_WRAPPER", "SCCACHE_DIR", "SCCACHE_CACHE_SIZE", "SCCACHE_IGNORE_SERVER_IO_ERROR",
}
AWS_KEYS = {
    "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN", "AWS_REGION",
    "AWS_DEFAULT_REGION", "SCCACHE_BUCKET", "SCCACHE_REGION", "SCCACHE_S3_KEY_PREFIX",
    "SCCACHE_S3_USE_SSL", "SCCACHE_S3_RW_MODE", "SCCACHE_SERVER_UDS",
    "SCCACHE_SERVER_PORT", "SCCACHE_CLIENT_SIDE",
}
ROOT = {
    "linux-x64": "sccache-v0.18.0-x86_64-unknown-linux-musl",
    "windows-x64": "sccache-v0.18.0-x86_64-pc-windows-msvc",
    "macos-arm64": "sccache-v0.18.0-aarch64-apple-darwin",
}
CACHE_JOBS = {
    "linux-x64": {
        "restore": "cache_restore_linux_x64",
        "save": "cache_save_linux_x64",
        "build": "build",
        "switch": "INTCAD_DESKTOP_CACHE_LINUX",
        "runner": "ubuntu-22.04",
        "python": "python3",
    },
    "windows-x64": {
        "restore": "cache_restore_windows_x64",
        "save": "cache_save_windows_x64",
        "build": "windows",
        "switch": "INTCAD_DESKTOP_CACHE_WINDOWS",
        "runner": "windows-2025",
        "python": "python",
    },
    "macos-arm64": {
        "restore": "cache_restore_macos_arm64",
        "save": "cache_save_macos_arm64",
        "build": "macos",
        "switch": "INTCAD_DESKTOP_CACHE_MACOS",
        "runner": "macos-15",
        "python": "python3",
    },
}
# Step-level cache timeouts and the documented worst-case composition. Step
# limits keep a hung artifact action inside the job budget even though every
# cache step is continue-on-error (a job timeout is not). The build lanes use
# the observed 65-minute Linux compile.
CACHE_STEP_LIMITS = {
    "download_snapshot": 4,
    "materialize": 8,
    "package": 8,
    "upload_save": 4,
    "upload_restore": 8,
    "download_save": 8,
}
CACHE_STEP_NAMES = {
    "download_snapshot": "Download the verified sccache snapshot",
    "materialize": "Materialize the local sccache cache",
    "package": "Package the local sccache snapshot",
    "upload_save": "Upload the local sccache snapshot",
    "upload_restore": "Upload the verified sccache snapshot",
    "download_save": "Download the local sccache snapshot",
}
CACHE_STEP_JOBS = {
    "download_snapshot": "build",
    "materialize": "build",
    "package": "build",
    "upload_save": "build",
    "upload_restore": "restore",
    "download_save": "save",
}
BUILD_COMPILE_MINUTES = 65
CACHE_CONTROL_CHECKOUT_MINUTES = 5
DOC_ACCESS_KEY = "AKIAIOSFODNN7EXAMPLE"
DOC_SECRET_KEY = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"
DOC_SESSION_TOKEN = "documented-session-token"
CREDENTIALS = {
    "AWS_ACCESS_KEY_ID": "temporary-access",
    "AWS_SECRET_ACCESS_KEY": "temporary-secret",
    "AWS_SESSION_TOKEN": "temporary-session",
}
EMPTY_SHA256 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
DOC_GET_CANONICAL = (
    "GET\n"
    "/test.txt\n"
    "\n"
    "host:examplebucket.s3.amazonaws.com\n"
    "range:bytes=0-9\n"
    f"x-amz-content-sha256:{EMPTY_SHA256}\n"
    "x-amz-date:20130524T000000Z\n"
    "\n"
    "host;range;x-amz-content-sha256;x-amz-date\n"
    f"{EMPTY_SHA256}"
)
DOC_PUT_BODY = b"Welcome to Amazon S3."
DOC_PUT_HASH = "44ce7dd67c959e0d3524ffac1771dfbba87d2b6b4b4e99e42034a8b803f8b072"
DOC_PUT_CANONICAL = (
    "PUT\n"
    "/test%24file.text\n"
    "\n"
    "date:Fri, 24 May 2013 00:00:00 GMT\n"
    "host:examplebucket.s3.amazonaws.com\n"
    f"x-amz-content-sha256:{DOC_PUT_HASH}\n"
    "x-amz-date:20130524T000000Z\n"
    "x-amz-storage-class:REDUCED_REDUNDANCY\n"
    "\n"
    "date;host;x-amz-content-sha256;x-amz-date;x-amz-storage-class\n"
    f"{DOC_PUT_HASH}"
)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def tar_archive(members):
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
        for name, content, kind in members:
            info = tarfile.TarInfo(name)
            if kind == "symlink":
                info.type = tarfile.SYMTYPE
                info.linkname = "sccache"
                archive.addfile(info)
            elif kind == "hardlink":
                info.type = tarfile.LNKTYPE
                info.linkname = content if isinstance(content, str) else "target"
                archive.addfile(info)
            elif kind == "dir":
                info.type = tarfile.DIRTYPE
                archive.addfile(info)
            elif kind == "fifo":
                info.type = tarfile.FIFOTYPE
                archive.addfile(info)
            else:
                info.size = len(content)
                archive.addfile(info, io.BytesIO(content))
    return buffer.getvalue()


def zip_archive(members):
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for name, content, mode in members:
            info = zipfile.ZipInfo(name)
            info.external_attr = (mode & 0xFFFF) << 16
            archive.writestr(info, content)
    return buffer.getvalue()


def version_script(version="sccache 0.18.0", status=0):
    return f"#!/bin/sh\necho '{version}'\nexit {status}\n".encode()


def asset_with_digest(platform, raw):
    original = cache.ASSETS[platform]
    return patch.dict(cache.ASSETS, {
        platform: cache.Asset(original.url, digest(raw), original.member, original.kind),
    })


def real_tar(platform, payload=None):
    root = ROOT[platform]
    return tar_archive([
        (root, b"", "dir"),
        (f"{root}/sccache", version_script() if payload is None else payload, "file"),
        (f"{root}/README.md", b"readme", "file"),
        (f"{root}/LICENSE", b"license", "file"),
    ])


def real_zip(payload=b"MZ synthetic sccache image"):
    root = ROOT["windows-x64"]
    return zip_archive([
        (f"{root}/", b"", 0o40755),
        (f"{root}/sccache.exe", payload, 0o100755),
        (f"{root}/README.md", b"readme", 0o100644),
        (f"{root}/LICENSE-APACHE", b"license", 0o100644),
        (f"{root}/LICENSE-MIT", b"license", 0o100644),
    ])


def jwt(claims):
    def encode(value):
        return base64.urlsafe_b64encode(
            json.dumps(value, separators=(",", ":")).encode()
        ).decode().rstrip("=")
    return f"{encode({'alg': 'none'})}.{encode(claims)}.{encode('signature')}"


def oidc_claims(**overrides):
    claims = {
        "iss": "https://token.actions.githubusercontent.com",
        "aud": cache.AUDIENCE,
        "sub": cache.SUBJECT,
        "repository": cache.REPOSITORY,
        "repository_id": cache.REPOSITORY_ID,
        "ref": cache.MAIN_REF,
        "ref_protected": True,
        "sha": "a" * 40,
        "run_id": "42",
        "run_attempt": "1",
        "actor_id": "61653609",
        "event_name": "workflow_dispatch",
        "workflow_ref": cache.WORKFLOW_REF,
    }
    claims.update(overrides)
    return claims


def session_environ(**overrides):
    environ = {
        "GITHUB_RUN_ID": "42",
        "GITHUB_RUN_ATTEMPT": "1",
        "GITHUB_SHA": "a" * 40,
        "GITHUB_ACTOR_ID": "61653609",
    }
    environ.update(overrides)
    return environ


def write_executable(path, content):
    path.write_text(content, encoding="utf-8")
    path.chmod(0o700)
    return path


def make_cache(root):
    cache_dir = Path(root) / "cache"
    cache_dir.mkdir(mode=0o700)
    (cache_dir / "0" / "0").mkdir(parents=True)
    (cache_dir / "0" / "0" / "abc").write_bytes(b"compiled object")
    (cache_dir / "meta").write_bytes(b"metadata")
    return cache_dir


def write_snapshot(runner_temp, raw):
    directory = Path(runner_temp) / "intcad-sccache-snapshot"
    directory.mkdir(mode=0o700, exist_ok=True)
    target = directory / "snapshot.tar.gz"
    target.write_bytes(raw)
    return target


def read_output(path):
    values = {}
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        name, separator, value = line.partition("=")
        if separator:
            values[name] = value
    return values


def read_environment(path):
    return read_output(path)


def assert_no_secret(testcase, root, *secrets):
    for path in Path(root).rglob("*"):
        if not path.is_file() or path.stat().st_size > 32 * 1024 * 1024:
            continue
        try:
            raw = path.read_bytes()
        except OSError:
            continue
        for secret in secrets:
            testcase.assertNotIn(secret.encode(), raw, f"secret leaked into {path}")


class FakeResponse:
    def __init__(self, status, body=b"", headers=None):
        self.status = status
        self._body = io.BytesIO(body)
        self._headers = headers or {}

    def read(self, amount=-1):
        return self._body.read(amount)

    def getheader(self, name, default=None):
        for key, value in self._headers.items():
            if key.lower() == name.lower():
                return value
        return default

    def close(self):
        pass


class FakeConnection:
    def __init__(self, response=None):
        self.response = response if response is not None else FakeResponse(200)
        self.requests = []
        self.closed = False

    def request(self, method, path, body=None, headers=None):
        data = body.read() if hasattr(body, "read") else body
        self.requests.append({
            "method": method,
            "path": path,
            "body": data,
            "headers": dict(headers or {}),
        })

    def getresponse(self):
        return self.response

    def close(self):
        self.closed = True


def get_response(raw, *, status=206, **overrides):
    headers = {
        "Content-Range": f"bytes 0-{len(raw) - 1}/{len(raw)}",
        "Content-Length": str(len(raw)),
    }
    headers.update(overrides)
    return FakeResponse(status, raw, headers)


def snapshot_environ(runner_temp, output=None, env_file=None, platform="linux-x64", **overrides):
    values = {
        "RUNNER_TEMP": str(runner_temp),
        "INTCAD_CACHE_PLATFORM": platform,
        cache.SWITCHES[platform]: "true",
    }
    if output is not None:
        values["GITHUB_OUTPUT"] = str(output)
    if env_file is not None:
        values["GITHUB_ENV"] = str(env_file)
    values.update(overrides)
    return values


def fake_wrapper(root):
    directory = Path(tempfile.mkdtemp(prefix="intcad-sccache-bin-", dir=root))
    path = directory / "sccache"
    path.write_text("#!/bin/sh\necho sccache 0.18.0\n", encoding="utf-8")
    path.chmod(0o700)
    return path


class ProvisioningTests(unittest.TestCase):
    def test_platform_assets_snapshots_and_client_keys_are_exact(self):
        self.assertEqual(set(cache.ASSETS), set(PLATFORMS))
        self.assertEqual(set(cache.SNAPSHOTS), set(PLATFORMS))
        for platform in PLATFORMS:
            self.assertEqual(
                cache.SNAPSHOTS[platform],
                f"client-private/d2/sccache/release-v1/{platform}/snapshot.tar.gz",
            )
        self.assertEqual(tuple(cache.CLIENT_KEYS), (
            "RUSTC_WRAPPER", "SCCACHE_DIR", "SCCACHE_CACHE_SIZE",
            "SCCACHE_IGNORE_SERVER_IO_ERROR",
        ))
        self.assertEqual(cache.CACHE_SIZE, "2G")
        self.assertEqual(cache.BUCKET, "intgral-intcad-ci-cache-568714296605-eu-west-2")
        self.assertEqual(cache.REGION, "eu-west-2")
        self.assertEqual(cache.ROLE, "arn:aws:iam::568714296605:role/IntCAD-Client-CI-Cache")
        self.assertEqual(cache.ROLE_DURATION, 3600)
        expected = {
            "linux-x64": (
                "https://github.com/mozilla/sccache/releases/download/v0.18.0/"
                "sccache-v0.18.0-x86_64-unknown-linux-musl.tar.gz",
                "45f1447fbe231e3037bde351ef70677dd212216c8d62ae7ca409fecc4d6acc89",
                "sccache-v0.18.0-x86_64-unknown-linux-musl/sccache",
            ),
            "windows-x64": (
                "https://github.com/mozilla/sccache/releases/download/v0.18.0/"
                "sccache-v0.18.0-x86_64-pc-windows-msvc.zip",
                "dc8513133bccbd4b799c9326e541f22673c5bb0e3c85700212a6a567895d3f55",
                "sccache-v0.18.0-x86_64-pc-windows-msvc/sccache.exe",
            ),
            "macos-arm64": (
                "https://github.com/mozilla/sccache/releases/download/v0.18.0/"
                "sccache-v0.18.0-aarch64-apple-darwin.tar.gz",
                "308184519b646f5125289e8515b36f6ca65a13a041923994aebe702348674e8e",
                "sccache-v0.18.0-aarch64-apple-darwin/sccache",
            ),
        }
        for platform, values in expected.items():
            with self.subTest(platform=platform):
                asset = cache.ASSETS[platform]
                self.assertEqual(
                    (asset.url, asset.archive_sha256, asset.member), values,
                )
        self.assertNotIn("SCCACHE_SERVER_UDS", cache.CLIENT_KEYS)
        self.assertNotIn("SCCACHE_CLIENT_SIDE", cache.CLIENT_KEYS)

    def test_digest_is_verified_before_any_archive_parsing(self):
        raw = real_tar("linux-x64")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "binary"
            with patch.object(cache.tarfile, "open",
                              side_effect=AssertionError("parsed too early")):
                with self.assertRaises(cache.CacheError):
                    cache.provision_archive(raw, root, "linux-x64", archive_sha256="0" * 64)
            self.assertFalse(root.exists())

    def test_real_tar_layout_is_accepted(self):
        for platform in ("linux-x64", "macos-arm64"):
            raw = real_tar(platform)
            with self.subTest(platform=platform), asset_with_digest(platform, raw), \
                    tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary) / "binary"
                path = cache.provision_archive(
                    raw, root, platform, version_probe=lambda _: None,
                )
                self.assertEqual(path.name, "sccache")
                self.assertEqual(path.read_bytes(), version_script())
                self.assertEqual(
                    sorted(item.name for item in root.iterdir()), ["sccache"],
                )
                if os.name == "posix":
                    self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o700)

    def test_real_windows_zip_layout_is_accepted(self):
        raw = real_zip()
        with asset_with_digest("windows-x64", raw), tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "binary"
            path = cache.provision_archive(
                raw, root, "windows-x64", version_probe=lambda _: None,
            )
            self.assertEqual(path.name, "sccache.exe")
            self.assertEqual(path.read_bytes(), b"MZ synthetic sccache image")
            self.assertEqual(sorted(item.name for item in root.iterdir()), ["sccache.exe"])

    def test_substituted_or_malicious_tar_layouts_are_refused(self):
        root = ROOT["linux-x64"]
        binary = f"{root}/sccache"
        cases = {
            "missing-binary": [(root, b"", "dir"), (f"{root}/README.md", b"r", "file")],
            "wrong-binary": [(binary + ".exe", b"payload", "file")],
            "wrong-platform-binary": [(f"{root}/sccache.exe", b"payload", "file")],
            "extra-file": [(binary, b"payload", "file"), (f"{root}/extra.txt", b"x", "file")],
            "nested-license": [(binary, b"payload", "file"),
                               (f"{root}/docs/LICENSE", b"x", "file")],
            "traversal": [("../" + binary, b"payload", "file")],
            "absolute": [("/tmp/" + binary, b"payload", "file")],
            "symlink": [(binary, b"", "symlink")],
            "hardlink": [(binary, binary, "hardlink")],
            "fifo": [(binary, b"", "fifo")],
            "directory": [(binary, b"", "dir")],
            "duplicate": [(binary, b"a", "file"), (binary, b"b", "file")],
            "duplicate-case": [(binary, b"a", "file"), (binary.upper(), b"b", "file")],
        }
        for label, members in cases.items():
            raw = tar_archive(members)
            with self.subTest(label=label), asset_with_digest("linux-x64", raw), \
                    tempfile.TemporaryDirectory() as temporary:
                root_path = Path(temporary) / "binary"
                with self.assertRaises(cache.CacheError):
                    cache.provision_archive(
                        raw, root_path, "linux-x64", version_probe=lambda _: None,
                    )
                self.assertFalse(root_path.exists())

    def test_substituted_or_malicious_windows_zip_layouts_are_refused(self):
        root = ROOT["windows-x64"]
        binary = f"{root}/sccache.exe"
        cases = {
            "missing-binary": [(f"{root}/", b"", 0o40755),
                               (f"{root}/README.md", b"r", 0o100644)],
            "wrong-binary": [(f"{root}/sccache", b"payload", 0o100755)],
            "extra": [(binary, b"payload", 0o100755),
                      (f"{root}/extra.txt", b"x", 0o100644)],
            "traversal": [("../" + binary, b"payload", 0o100644)],
            "absolute": [("/tmp/" + binary, b"payload", 0o100644)],
            "symlink": [(binary, b"sccache.exe", 0o120777)],
            "duplicate": [(binary, b"a", 0o100644), (binary, b"b", 0o100644)],
        }
        for label, members in cases.items():
            raw = zip_archive(members)
            with self.subTest(label=label), asset_with_digest("windows-x64", raw), \
                    tempfile.TemporaryDirectory() as temporary:
                root_path = Path(temporary) / "binary"
                with self.assertRaises(cache.CacheError):
                    cache.provision_archive(
                        raw, root_path, "windows-x64", version_probe=lambda _: None,
                    )
                self.assertFalse(root_path.exists())

    def test_encrypted_zip_member_is_refused(self):
        root = ROOT["windows-x64"]

        class Entry:
            filename = f"{root}/sccache.exe"
            flag_bits = 1
            external_attr = 0o100755 << 16
            file_size = 7

            def is_dir(self):
                return False

        class Archive:
            def __enter__(self):
                return self

            def __exit__(self, *args):
                return False

            def infolist(self):
                return [Entry()]

        raw = b"fake zip bytes"
        with asset_with_digest("windows-x64", raw), \
                patch.object(cache.zipfile, "ZipFile", return_value=Archive()), \
                tempfile.TemporaryDirectory() as temporary:
            with self.assertRaises(cache.CacheError):
                cache.provision_archive(
                    raw, Path(temporary) / "binary", "windows-x64",
                    version_probe=lambda _: None,
                )

    def test_wrong_platform_asset_is_refused(self):
        raw = real_tar("linux-x64")
        with asset_with_digest("linux-x64", raw), tempfile.TemporaryDirectory() as temporary:
            with self.assertRaises(cache.CacheError):
                cache.provision_archive(
                    raw, Path(temporary) / "binary", "macos-arm64",
                    archive_sha256=digest(raw), version_probe=lambda _: None,
                )

    @unittest.skipIf(os.name == "nt", "POSIX executable fixture")
    def test_version_is_required_and_a_bad_binary_is_removed(self):
        member = cache.ASSETS["linux-x64"].member
        for script, accepted in (
            (version_script(), True),
            (version_script("sccache 0.18.1"), False),
            (version_script(status=9), False),
        ):
            root = ROOT["linux-x64"]
            raw = tar_archive([
                (root, b"", "dir"), (member, script, "file"),
                (f"{root}/README.md", b"r", "file"), (f"{root}/LICENSE", b"l", "file"),
            ])
            with self.subTest(accepted=accepted), asset_with_digest("linux-x64", raw), \
                    tempfile.TemporaryDirectory() as temporary:
                path = Path(temporary) / "binary"
                if accepted:
                    result = cache.provision_archive(raw, path, "linux-x64")
                    self.assertEqual(result.read_bytes(), script)
                    self.assertEqual(stat.S_IMODE(result.stat().st_mode), 0o700)
                else:
                    with self.assertRaises(cache.CacheError):
                        cache.provision_archive(raw, path, "linux-x64")
                    self.assertFalse(path.exists())

    def test_download_is_bounded_https_only_and_never_adds_credentials(self):
        class Response(io.BytesIO):
            status = 200

            def geturl(self):
                return cache.ASSETS["linux-x64"].url

        opener = Mock()
        opener.open.return_value.__enter__ = lambda self: Response(b"archive")
        opener.open.return_value.__exit__ = lambda *args: None
        original = cache.ASSETS["linux-x64"]
        with patch.dict(cache.ASSETS, {"linux-x64": cache.Asset(
                original.url, digest(b"archive"), original.member, original.kind)}):
            self.assertEqual(cache.download_archive("linux-x64", opener=opener), b"archive")
            request = opener.open.call_args.args[0]
            self.assertEqual(request.full_url, original.url)
            self.assertIsNone(request.get_header("Authorization"))
            with patch.object(cache, "MAX_ARCHIVE_BYTES", 2):
                with self.assertRaises(cache.CacheError):
                    cache.download_archive("linux-x64", opener=opener)
        with patch.dict(cache.ASSETS, {"linux-x64": cache.Asset(
                original.url, "0" * 64, original.member, original.kind)}):
            with self.assertRaises(cache.CacheError):
                cache.download_archive("linux-x64", opener=opener)
        for url in ("http://example.invalid/asset", "https://user:pass@example.invalid/asset"):
            with self.subTest(url=url):
                self.assertFalse(cache._approved_download_url(url))


class SignatureTests(unittest.TestCase):
    """The literal worked examples from the Amazon S3 API reference."""

    def test_get_object_documentation_vector(self):
        headers = [
            ("Host", "examplebucket.s3.amazonaws.com"),
            ("Range", "bytes=0-9"),
            ("x-amz-content-sha256", EMPTY_SHA256),
            ("x-amz-date", "20130524T000000Z"),
        ]
        canonical, signed = cache._canonical_request(
            "GET", "/test.txt", [], headers, EMPTY_SHA256,
        )
        self.assertEqual(canonical, DOC_GET_CANONICAL)
        self.assertEqual(signed, "host;range;x-amz-content-sha256;x-amz-date")
        result = cache._sign_v4(
            "GET", "/test.txt", [], headers, EMPTY_SHA256,
            {"AWS_ACCESS_KEY_ID": DOC_ACCESS_KEY, "AWS_SECRET_ACCESS_KEY": DOC_SECRET_KEY},
            "20130524T000000Z", region="us-east-1",
        )
        self.assertEqual(
            hashlib.sha256(canonical.encode()).hexdigest(),
            "7344ae5b7ee6c3e7e6b0fe0640412a37625d1fbfff95c48bbb2dc43964946972",
        )
        self.assertEqual(
            result["signature"],
            "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41",
        )
        self.assertIn(
            "Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request",
            result["authorization"],
        )
        self.assertIn(
            "SignedHeaders=host;range;x-amz-content-sha256;x-amz-date",
            result["authorization"],
        )
        self.assertTrue(result["authorization"].endswith(
            "Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        ))

    def test_put_object_documentation_vector(self):
        self.assertEqual(digest(DOC_PUT_BODY), DOC_PUT_HASH)
        headers = [
            ("Host", "examplebucket.s3.amazonaws.com"),
            ("Date", "Fri, 24 May 2013 00:00:00 GMT"),
            ("x-amz-content-sha256", DOC_PUT_HASH),
            ("x-amz-date", "20130524T000000Z"),
            ("x-amz-storage-class", "REDUCED_REDUNDANCY"),
        ]
        canonical, signed = cache._canonical_request(
            "PUT", "/test%24file.text", [], headers, DOC_PUT_HASH,
        )
        self.assertEqual(canonical, DOC_PUT_CANONICAL)
        self.assertEqual(
            signed, "date;host;x-amz-content-sha256;x-amz-date;x-amz-storage-class",
        )
        result = cache._sign_v4(
            "PUT", "/test%24file.text", [], headers, DOC_PUT_HASH,
            {"AWS_ACCESS_KEY_ID": DOC_ACCESS_KEY, "AWS_SECRET_ACCESS_KEY": DOC_SECRET_KEY},
            "20130524T000000Z", region="us-east-1",
        )
        self.assertEqual(
            hashlib.sha256(canonical.encode()).hexdigest(),
            "9e0e90d9c76de8fa5b200d8c849cd5b8dc7a3be3951ddb7f6a76b4158342019d",
        )
        self.assertEqual(
            result["signature"],
            "98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd",
        )
        self.assertTrue(result["authorization"].endswith(
            "Signature=98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"
        ))

    def test_changed_header_or_body_changes_the_signature(self):
        base_headers = [
            ("Host", "examplebucket.s3.amazonaws.com"),
            ("Range", "bytes=0-9"),
            ("x-amz-content-sha256", EMPTY_SHA256),
            ("x-amz-date", "20130524T000000Z"),
        ]
        credentials = {
            "AWS_ACCESS_KEY_ID": DOC_ACCESS_KEY,
            "AWS_SECRET_ACCESS_KEY": DOC_SECRET_KEY,
        }
        original = cache._sign_v4(
            "GET", "/test.txt", [], base_headers, EMPTY_SHA256, credentials,
            "20130524T000000Z", region="us-east-1",
        )["signature"]
        changed = list(base_headers)
        changed[1] = ("Range", "bytes=0-10")
        self.assertNotEqual(
            cache._sign_v4(
                "GET", "/test.txt", [], changed, EMPTY_SHA256, credentials,
                "20130524T000000Z", region="us-east-1",
            )["signature"],
            original,
        )
        put_headers = [
            ("Host", "examplebucket.s3.amazonaws.com"),
            ("x-amz-content-sha256", DOC_PUT_HASH),
            ("x-amz-date", "20130524T000000Z"),
        ]
        put_original = cache._sign_v4(
            "PUT", "/test%24file.text", [], put_headers, DOC_PUT_HASH, credentials,
            "20130524T000000Z", region="us-east-1",
        )["signature"]
        other = b"Other body"
        other_headers = list(put_headers)
        other_headers[1] = ("x-amz-content-sha256", digest(other))
        self.assertNotEqual(
            cache._sign_v4(
                "PUT", "/test%24file.text", [], other_headers, digest(other), credentials,
                "20130524T000000Z", region="us-east-1",
            )["signature"],
            put_original,
        )

    def test_session_token_is_sent_and_signed(self):
        credentials = {
            "AWS_ACCESS_KEY_ID": DOC_ACCESS_KEY,
            "AWS_SECRET_ACCESS_KEY": DOC_SECRET_KEY,
            "AWS_SESSION_TOKEN": DOC_SESSION_TOKEN,
        }
        uri, headers = cache._signed_request(
            "GET", "client-private/d2/sccache/release-v1/linux-x64/snapshot.tar.gz",
            credentials, EMPTY_SHA256,
            extra_headers={"range": f"bytes=0-{cache.MAX_SNAPSHOT_BYTES - 1}"},
            amz_date="20130524T000000Z",
        )
        self.assertEqual(
            uri, "/client-private/d2/sccache/release-v1/linux-x64/snapshot.tar.gz",
        )
        self.assertEqual(headers["x-amz-security-token"], DOC_SESSION_TOKEN)
        self.assertIn(
            "SignedHeaders=host;range;x-amz-content-sha256;x-amz-date;x-amz-security-token",
            headers["Authorization"],
        )
        without = dict(credentials)
        without.pop("AWS_SESSION_TOKEN")
        _, plain = cache._signed_request(
            "GET", "client-private/d2/sccache/release-v1/linux-x64/snapshot.tar.gz",
            without, EMPTY_SHA256,
            extra_headers={"range": f"bytes=0-{cache.MAX_SNAPSHOT_BYTES - 1}"},
            amz_date="20130524T000000Z",
        )
        self.assertNotIn(headers["Authorization"].rsplit("Signature=", 1)[1],
                         plain["Authorization"])

    def test_uri_and_header_canonicalization(self):
        self.assertEqual(cache._canonical_uri("test$file.text"), "/test%24file.text")
        self.assertEqual(cache._uri_encode("a b/c~d.e_f-g", keep_slash=True),
                         "a%20b/c~d.e_f-g")
        self.assertEqual(cache._uri_encode("a/b", keep_slash=False), "a%2Fb")
        self.assertEqual(cache._canonical_header_value("  hello   world  "), "hello world")
        self.assertEqual(
            cache._canonical_query([("prefix", "a b"), ("list-type", "2")]),
            "list-type=2&prefix=a%20b",
        )

    def test_signature_rejects_unsafe_credentials(self):
        credentials = {
            "AWS_ACCESS_KEY_ID": "access\nkey",
            "AWS_SECRET_ACCESS_KEY": DOC_SECRET_KEY,
        }
        with self.assertRaises(cache.CacheError):
            cache._sign_v4(
                "GET", "/test.txt", [],
                [("host", "examplebucket.s3.amazonaws.com")],
                EMPTY_SHA256, credentials, "20130524T000000Z",
                region="us-east-1",
            )

    def test_s3_connection_uses_the_virtual_host_endpoint_and_verified_tls(self):
        with patch.object(cache.http.client, "HTTPSConnection") as connection:
            cache._s3_connection()
        args, kwargs = connection.call_args
        self.assertEqual(
            args[0], f"{cache.BUCKET}.s3.{cache.REGION}.amazonaws.com",
        )
        self.assertEqual(kwargs["timeout"], cache.TIMEOUT_SECONDS)
        self.assertIsInstance(kwargs["context"], ssl.SSLContext)
        self.assertEqual(kwargs["context"].verify_mode, ssl.CERT_REQUIRED)


class SessionProtocolTests(unittest.TestCase):
    def test_oidc_request_adds_the_fixed_audience_without_redirects(self):
        request = cache._oidc_request({
            "ACTIONS_ID_TOKEN_REQUEST_URL": (
                "https://pipelines.actions.githubusercontent.com/oidc?api-version=2.0"
            ),
            "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "fake-bearer",
        })
        self.assertEqual(
            request.full_url,
            "https://pipelines.actions.githubusercontent.com/oidc?api-version=2.0"
            "&audience=sts.amazonaws.com",
        )
        self.assertEqual(request.get_header("Authorization"), "Bearer fake-bearer")
        for endpoint in (
            "http://pipelines.actions.githubusercontent.com/oidc",
            "https://pipelines.actions.githubusercontent.com/oidc?audience=other",
            "https://localhost/oidc",
        ):
            with self.subTest(endpoint=endpoint), self.assertRaises(cache.CacheError):
                cache._oidc_request({
                    "ACTIONS_ID_TOKEN_REQUEST_URL": endpoint,
                    "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "fake-bearer",
                })

    def test_role_assumption_maps_only_the_three_temporary_credentials(self):
        xml = b"""<AssumeRoleWithWebIdentityResponse xmlns="https://sts.amazonaws.com/doc/2011-06-15/">
          <AssumeRoleWithWebIdentityResult>
            <Credentials>
              <AccessKeyId>temporary-access</AccessKeyId>
              <SecretAccessKey>temporary-secret</SecretAccessKey>
              <SessionToken>temporary-session</SessionToken>
            </Credentials>
          </AssumeRoleWithWebIdentityResult>
        </AssumeRoleWithWebIdentityResponse>"""

        class Response(io.BytesIO):
            status = 200

        opener = Mock()
        opener.open.return_value.__enter__ = lambda self: Response(xml)
        opener.open.return_value.__exit__ = lambda *args: None
        with patch.object(cache, "_https_opener", return_value=opener):
            credentials = cache._sts_credentials(
                "fake-token", {"GITHUB_RUN_ID": "42", "GITHUB_RUN_ATTEMPT": "1"}, "linux-x64",
            )
        self.assertEqual(credentials, {
            "AWS_ACCESS_KEY_ID": "temporary-access",
            "AWS_SECRET_ACCESS_KEY": "temporary-secret",
            "AWS_SESSION_TOKEN": "temporary-session",
        })
        request = opener.open.call_args.args[0]
        self.assertEqual(request.full_url, cache.STS_ENDPOINT)
        body = request.data.decode("ascii")
        for expected in (
            "Action=AssumeRoleWithWebIdentity", "DurationSeconds=3600",
            "RoleArn=arn%3Aaws%3Aiam%3A%3A568714296605%3Arole%2FIntCAD-Client-CI-Cache",
            "WebIdentityToken=fake-token",
        ):
            self.assertIn(expected, body)

    def test_direct_dispatch_may_omit_job_workflow_ref(self):
        token = jwt(oidc_claims())
        record = json.dumps({"value": token}).encode()

        class Response(io.BytesIO):
            status = 200

        opener = Mock()
        opener.open.return_value.__enter__ = lambda self: Response(record)
        opener.open.return_value.__exit__ = lambda *args: None
        with patch.object(cache, "_https_opener", return_value=opener):
            self.assertEqual(cache._oidc_token(Mock(), session_environ()), token)

    def test_matching_job_workflow_ref_is_accepted(self):
        token = jwt(oidc_claims(job_workflow_ref=cache.WORKFLOW_REF))
        record = json.dumps({"value": token}).encode()

        class Response(io.BytesIO):
            status = 200

        opener = Mock()
        opener.open.return_value.__enter__ = lambda self: Response(record)
        opener.open.return_value.__exit__ = lambda *args: None
        with patch.object(cache, "_https_opener", return_value=opener):
            self.assertEqual(cache._oidc_token(Mock(), session_environ()), token)

    def test_claim_mismatches_are_refused(self):
        cases = {
            "other-job-workflow": oidc_claims(
                job_workflow_ref=(
                    "intgral-ai/intcad-client/.github/workflows/other.yml@refs/heads/main"
                ),
            ),
            "other-workflow": oidc_claims(
                workflow_ref=(
                    "intgral-ai/intcad-client/.github/workflows/other.yml@refs/heads/main"
                ),
            ),
            "repository": oidc_claims(repository="intgral-ai/other"),
            "repository-id": oidc_claims(repository_id="1"),
            "ref": oidc_claims(ref="refs/heads/topic"),
            "unprotected": oidc_claims(ref_protected=False),
            "missing-protection": {key: value for key, value in oidc_claims().items()
                                   if key != "ref_protected"},
            "missing-workflow": {key: value for key, value in oidc_claims().items()
                                 if key != "workflow_ref"},
            "environment": oidc_claims(environment="release"),
            "wrong-event": oidc_claims(event_name="push"),
            "wrong-audience": oidc_claims(aud="other"),
            "wrong-sha": oidc_claims(sha="b" * 40),
            "wrong-run": oidc_claims(run_id="43"),
        }
        for label, claims in cases.items():
            token = jwt(claims)
            record = json.dumps({"value": token}).encode()

            class Response(io.BytesIO):
                status = 200

            opener = Mock()
            opener.open.return_value.__enter__ = lambda self: Response(record)
            opener.open.return_value.__exit__ = lambda *args: None
            with self.subTest(label=label), \
                    patch.object(cache, "_https_opener", return_value=opener), \
                    self.assertRaises(cache.CacheError):
                cache._oidc_token(Mock(), session_environ())


class SnapshotTests(unittest.TestCase):
    def test_snapshot_round_trip(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            snapshot = cache.create_snapshot(source, root)
            self.assertTrue(snapshot.is_file())
            destination = root / "restored"
            destination.mkdir()
            cache.extract_snapshot(snapshot.read_bytes(), destination)
            self.assertEqual((destination / "0/0/abc").read_bytes(), b"compiled object")
            self.assertEqual((destination / "meta").read_bytes(), b"metadata")

    def test_empty_cache_is_never_saved(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            empty = root / "empty"
            empty.mkdir()
            with self.assertRaises(cache.CacheError):
                cache.create_snapshot(empty, root)

    def test_truncated_snapshot_is_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            raw = cache.create_snapshot(source, root).read_bytes()
            destination = root / "restored"
            destination.mkdir()
            with self.assertRaises(cache.CacheError):
                cache.extract_snapshot(raw[:len(raw) // 2], destination)
            self.assertFalse(any(destination.iterdir()))

    def test_oversize_snapshot_is_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            raw = cache.create_snapshot(source, root).read_bytes()
            destination = root / "restored"
            destination.mkdir()
            with patch.object(cache, "MAX_SNAPSHOT_BYTES", len(raw) - 1):
                with self.assertRaises(cache.CacheError):
                    cache.extract_snapshot(raw, destination)
            self.assertFalse(any(destination.iterdir()))

    def test_malicious_snapshot_members_are_refused(self):
        cases = {
            "traversal": [("../outside", b"x", "file")],
            "absolute": [("/tmp/outside", b"x", "file")],
            "symlink": [("link", b"target", "symlink")],
            "hardlink": [("link", "target", "hardlink")],
            "fifo": [("pipe", b"", "fifo")],
            "duplicate": [("same", b"a", "file"), ("same", b"b", "file")],
            "file-parent": [("parent", b"a", "file"), ("parent/child", b"b", "file")],
            "reserved-device": [("CON", b"x", "file")],
            "reserved-device-extension": [("con.txt", b"x", "file")],
            "reserved-device-nested": [("dir/NUL.tar.gz", b"x", "file")],
            "reserved-serial-port": [("COM1", b"x", "file")],
            "reserved-printer-port": [("lpt9.log", b"x", "file")],
            "trailing-dot": [("name.", b"x", "file")],
            "trailing-space": [("name ", b"x", "file")],
            "trailing-dot-directory": [("dir./name", b"x", "file")],
            "trailing-space-directory": [("dir /name", b"x", "file")],
        }
        for label, members in cases.items():
            raw = tar_archive(members)
            with self.subTest(label=label), tempfile.TemporaryDirectory() as temporary:
                destination = Path(temporary) / "cache"
                destination.mkdir()
                with self.assertRaises(cache.CacheError):
                    cache.extract_snapshot(raw, destination)
                self.assertFalse(any(destination.iterdir()))

    def test_windows_safe_names_are_still_accepted(self):
        raw = tar_archive([
            ("dir", b"", "dir"),
            ("console", b"x", "file"),
            ("null", b"y", "file"),
            ("com10", b"z", "file"),
            ("dir/normal.txt", b"ok", "file"),
        ])
        with tempfile.TemporaryDirectory() as temporary:
            destination = Path(temporary) / "cache"
            destination.mkdir()
            cache.extract_snapshot(raw, destination)
            self.assertEqual((destination / "console").read_bytes(), b"x")
            self.assertEqual((destination / "dir/normal.txt").read_bytes(), b"ok")

    def test_snapshot_extraction_and_creation_have_a_wall_clock_limit(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            raw = cache.create_snapshot(source, root).read_bytes()
            destination = root / "restored"
            destination.mkdir()
            with patch.object(cache, "SNAPSHOT_WALL_SECONDS", -1):
                with self.assertRaises(cache.CacheError):
                    cache.extract_snapshot(raw, destination)
                with self.assertRaises(cache.CacheError):
                    cache.create_snapshot(source, root)
            self.assertFalse(any(destination.iterdir()))

    def test_member_and_total_budgets_are_enforced(self):
        raw = tar_archive([("big", b"x" * 16, "file")])
        with tempfile.TemporaryDirectory() as temporary:
            destination = Path(temporary) / "cache"
            destination.mkdir()
            with patch.object(cache, "MAX_MEMBER_BYTES", 8):
                with self.assertRaises(cache.CacheError):
                    cache.extract_snapshot(raw, destination)
            with patch.object(cache, "MAX_CACHE_BYTES", 8):
                with self.assertRaises(cache.CacheError):
                    cache.extract_snapshot(raw, destination)
            self.assertFalse(any(destination.iterdir()))

    def test_structure_validation_never_extracts(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            snapshot = cache.create_snapshot(source, root)
            with patch.object(cache, "_extract_snapshot_archive",
                              side_effect=AssertionError("extracted")):
                self.assertEqual(cache.validate_snapshot_file(snapshot), snapshot)
            with self.assertRaises(cache.CacheError):
                cache.validate_snapshot_file(root / "missing.tar.gz")


class ColdStartTests(unittest.TestCase):
    def test_first_successful_build_seeds_next_build_after_absent_object(self):
        for platform in CACHE_JOBS:
            for status in (403, 404):
                with self.subTest(platform=platform, status=status), \
                        tempfile.TemporaryDirectory() as temp, \
                        patch.object(cache, "_exchange_session", return_value=CREDENTIALS):
                    root = Path(temp)
                    out, envfile = root / "output", root / "env"
                    env = snapshot_environ(root, out, envfile, platform)
                    with patch.object(cache, "_s3_connection", return_value=FakeConnection(
                            FakeResponse(status, b"", {}))):
                        cache.restore_from_environment(env)
                    facts = read_output(out)
                    self.assertEqual(facts, {"available": "cold"})
                    with patch.object(cache, "provision", return_value=fake_wrapper(root)):
                        self.assertTrue(cache.materialize_from_environment(
                            env | {"INTCAD_CACHE_RESTORE_STATE": facts["available"]}))
                    local = read_environment(envfile)
                    directory = Path(local["SCCACHE_DIR"])
                    self.assertEqual(list(directory.iterdir()), [])
                    (directory / "compiler-entry").write_bytes(b"first-build-output")
                    self.assertTrue(cache.package_from_environment(env | local))
                    save_env = env | {"INTCAD_CACHE_ARTIFACT": read_output(out)["path"],
                                      "INTCAD_CACHE_RESTORE_STATE": facts["available"]}
                    put = FakeConnection(FakeResponse(200, b"", {}))
                    with patch.object(cache, "_s3_connection", return_value=put):
                        self.assertTrue(cache.save_from_environment(save_env))
                    request, = put.requests
                    self.assertEqual(request["headers"]["if-none-match"], "*")
                    self.assertIn("if-none-match", request["headers"]["Authorization"])
                    # Another build (or an inaccessible existing key) wins.
                    # Never retry a rejected conditional PUT unconditionally.
                    collision = FakeConnection(FakeResponse(412, b"", {}))
                    with patch.object(cache, "_s3_connection", return_value=collision), \
                            redirect_stdout(io.StringIO()):
                        self.assertFalse(cache.save_from_environment(save_env))
                    self.assertEqual(len(collision.requests), 1)
                    self.assertEqual(collision.requests[0]["headers"]["if-none-match"], "*")
                    next_job = root / "second"
                    next_job.mkdir()
                    env = snapshot_environ(next_job, next_job/"out", next_job/"env", platform)
                    conn = FakeConnection(get_response(request["body"]))
                    with patch.object(cache, "_s3_connection", return_value=conn):
                        self.assertTrue(cache.restore_from_environment(env))
                    self.assertEqual(conn.requests[0]["path"], request["path"])
                    hit = read_output(next_job/"out")
                    self.assertEqual(hit["available"], "true")
                    with patch.object(cache, "provision", return_value=fake_wrapper(next_job)):
                        self.assertTrue(cache.materialize_from_environment(env | {
                            "INTCAD_CACHE_SNAPSHOT": hit["snapshot"],
                            "INTCAD_CACHE_SNAPSHOT_BYTES": hit["bytes"],
                            "INTCAD_CACHE_SNAPSHOT_SHA256": hit["sha256"]}))
                    restored = Path(read_environment(next_job/"env")["SCCACHE_DIR"])
                    self.assertEqual((restored/"compiler-entry").read_bytes(), b"first-build-output")


class RestoreTests(unittest.TestCase):
    def restore(self, root, response, **extra):
        output = root / "output"
        output.write_text("", encoding="utf-8")
        environ = snapshot_environ(root, output=output, **extra)
        connection = FakeConnection(response)
        with patch.object(cache, "_exchange_session", return_value=CREDENTIALS), \
                patch.object(cache, "_s3_connection", return_value=connection), \
                redirect_stdout(io.StringIO()) as stdout:
            result = cache.restore_from_environment(environ, "linux-x64")
        return result, read_output(output), connection, stdout.getvalue(), output

    def test_success_writes_available_and_the_exact_snapshot_facts(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            raw = cache.create_snapshot(source, root).read_bytes()
            result, output, connection, stdout, output_file = self.restore(
                root, get_response(raw),
            )
            self.assertTrue(result)
            self.assertNotIn("FALLBACK", stdout)
            self.assertEqual(
                set(output), {"available", "snapshot", "sha256", "bytes"},
            )
            self.assertEqual(output["available"], "true")
            snapshot = Path(output["snapshot"])
            self.assertTrue(snapshot.is_file())
            self.assertTrue(snapshot.is_relative_to(root.resolve()))
            self.assertEqual(snapshot.read_bytes(), raw)
            self.assertEqual(output["sha256"], digest(raw))
            self.assertEqual(output["bytes"], str(len(raw)))
            self.assertEqual(len(connection.requests), 1)
            request = connection.requests[0]
            self.assertEqual(request["method"], "GET")
            self.assertEqual(
                request["path"],
                "/client-private/d2/sccache/release-v1/linux-x64/snapshot.tar.gz",
            )
            self.assertEqual(
                request["headers"]["range"], f"bytes=0-{cache.MAX_SNAPSHOT_BYTES - 1}",
            )
            self.assertEqual(request["headers"]["x-amz-content-sha256"], EMPTY_SHA256)
            self.assertEqual(
                request["headers"]["x-amz-security-token"], CREDENTIALS["AWS_SESSION_TOKEN"],
            )
            self.assertIn("Authorization", request["headers"])
            self.assertTrue(connection.closed)
            self.assertFalse((root / "GITHUB_ENV").exists())
            assert_no_secret(
                self, root, CREDENTIALS["AWS_SECRET_ACCESS_KEY"],
                CREDENTIALS["AWS_SESSION_TOKEN"], CREDENTIALS["AWS_ACCESS_KEY_ID"],
            )

    def test_missing_object_has_no_download_artifact(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            result, output, connection, stdout, _ = self.restore(
                root, FakeResponse(404, b"", {"Content-Length": "0"}),
            )
            self.assertFalse(result)
            self.assertEqual(output, {"available": "cold"})
            self.assertEqual(len(connection.requests), 1)
            self.assertFalse(any(root.glob("intcad-sccache-restore-*")))

    def test_oversize_truncated_and_short_bodies_are_refused(self):
        cases = (
            ("oversize", 8, "bytes 0-7/9", FakeResponse(
                206, b"x" * 8, {"Content-Range": "bytes 0-7/9", "Content-Length": "8"},
            )),
            ("range-truncated", 16, "bytes 0-15/16", FakeResponse(
                206, b"x" * 8, {"Content-Range": "bytes 0-15/16", "Content-Length": "16"},
            )),
            ("length-short", 16, None, FakeResponse(
                200, b"x" * 8, {"Content-Length": "16"},
            )),
            ("missing-length", None, None, FakeResponse(200, b"x" * 8, {})),
            ("wrong-range", None, None, FakeResponse(
                206, b"x" * 8, {"Content-Range": "bytes 1-8/16", "Content-Length": "8"},
            )),
        )
        for label, snapshot_cap, _range, response in cases:
            with self.subTest(label=label), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                patches = []
                if snapshot_cap is not None:
                    patches.append(patch.object(cache, "MAX_SNAPSHOT_BYTES", snapshot_cap))
                tail = patches[0] if patches else nullcontext()
                with tail:
                    result, output, _, stdout, _ = self.restore(root, response)
                self.assertFalse(result)
                self.assertEqual(stdout.strip(), cache.SNAPSHOT_FALLBACK_LINE)
                self.assertEqual(output, {"available": "false"})
                self.assertFalse(any(root.glob("intcad-sccache-restore-*")))

    def test_transfer_has_a_wall_clock_limit(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            with patch.object(cache, "TRANSFER_TIMEOUT_SECONDS", -1):
                result, output, _, stdout, _ = self.restore(
                    root, get_response(b"snapshot"),
                )
            self.assertFalse(result)
            self.assertEqual(stdout.strip(), cache.SNAPSHOT_FALLBACK_LINE)
            self.assertEqual(output, {"available": "false"})

    def test_restore_never_uses_a_subprocess_or_the_aws_cli(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            raw = cache.create_snapshot(source, root).read_bytes()
            output = root / "output"
            output.write_text("", encoding="utf-8")
            environ = snapshot_environ(root, output=output)
            with patch.object(cache, "_exchange_session", return_value=CREDENTIALS), \
                    patch.object(cache, "_s3_connection",
                                 return_value=FakeConnection(get_response(raw))), \
                    patch.object(cache.subprocess, "run",
                                 side_effect=AssertionError("subprocess")), \
                    patch.object(cache.subprocess, "Popen",
                                 side_effect=AssertionError("subprocess")), \
                    patch.object(cache.os, "system",
                                 side_effect=AssertionError("subprocess")), \
                    redirect_stdout(io.StringIO()):
                self.assertTrue(cache.restore_from_environment(environ, "linux-x64"))

    def test_main_returns_zero_and_writes_only_the_fallback_on_failure(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / "output"
            output.write_text("", encoding="utf-8")
            environ = snapshot_environ(root, output=output)
            with patch.dict(os.environ, environ, clear=True), \
                    patch.object(cache, "_exchange_session",
                                 side_effect=cache.CacheError("no session")), \
                    patch.object(cache, "_s3_connection",
                                 side_effect=AssertionError("must not connect")), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertEqual(cache.main(["restore", "--platform", "linux-x64"]), 0)
            self.assertEqual(stdout.getvalue().strip(), cache.SNAPSHOT_FALLBACK_LINE)
            self.assertEqual(read_output(output), {"available": "false"})


class MaterializeTests(unittest.TestCase):
    def materialize(self, root, snapshot, wrapper=None, **overrides):
        env_file = root / "env"
        env_file.write_text("", encoding="utf-8")
        output = root / "output"
        output.write_text("", encoding="utf-8")
        environ = snapshot_environ(root, output=output, env_file=env_file, **overrides)
        environ.update({
            "INTCAD_CACHE_SNAPSHOT": str(snapshot),
            "INTCAD_CACHE_SNAPSHOT_SHA256": digest(snapshot.read_bytes()),
            "INTCAD_CACHE_SNAPSHOT_BYTES": str(snapshot.stat().st_size),
        })
        environ.update(overrides)
        wrapper = fake_wrapper(root) if wrapper is None else wrapper
        with patch.object(cache, "provision", return_value=wrapper), \
                redirect_stdout(io.StringIO()) as stdout:
            result = cache.materialize_from_environment(environ, "linux-x64")
        return result, read_environment(env_file), read_output(output), stdout.getvalue()

    def test_success_writes_exactly_the_four_local_client_variables(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            raw = cache.create_snapshot(source, root).read_bytes()
            snapshot = write_snapshot(root, raw)
            result, environment, output, stdout = self.materialize(root, snapshot)
            self.assertTrue(result)
            self.assertNotIn("FALLBACK", stdout)
            self.assertEqual(set(environment), CLIENT_KEYS)
            self.assertEqual(output, {"enabled": "true"})
            self.assertEqual(environment["SCCACHE_CACHE_SIZE"], "2G")
            self.assertEqual(environment["SCCACHE_IGNORE_SERVER_IO_ERROR"], "1")
            cache_dir = Path(environment["SCCACHE_DIR"])
            self.assertTrue(cache_dir.is_dir())
            self.assertTrue(cache_dir.is_relative_to(root.resolve()))
            self.assertEqual((cache_dir / "0/0/abc").read_bytes(), b"compiled object")
            self.assertEqual((cache_dir / "meta").read_bytes(), b"metadata")
            self.assertEqual(stat.S_IMODE(Path(environment["RUSTC_WRAPPER"]).stat().st_mode), 0o700)
            self.assertFalse(set(environment) & AWS_KEYS)

    def test_bad_digest_oversize_and_swapped_snapshots_are_refused_before_provision(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            snapshot = write_snapshot(root, cache.create_snapshot(source, root).read_bytes())
            cases = {
                "bad-digest": {"INTCAD_CACHE_SNAPSHOT_SHA256": "0" * 64},
                "bad-bytes": {"INTCAD_CACHE_SNAPSHOT_BYTES": "1"},
                "oversize": {},
            }
            for label, overrides in cases.items():
                with self.subTest(label=label):
                    patches = []
                    if label == "oversize":
                        patches.append(patch.object(
                            cache, "MAX_SNAPSHOT_BYTES", snapshot.stat().st_size - 1,
                        ))
                    tail = patches[0] if patches else nullcontext()
                    with tail, \
                            patch.object(cache, "provision",
                                         side_effect=AssertionError("must not provision")):
                        env_file = root / "env"
                        env_file.write_text("", encoding="utf-8")
                        output = root / "output"
                        output.write_text("", encoding="utf-8")
                        environ = snapshot_environ(root, output=output, env_file=env_file)
                        environ.update({
                            "INTCAD_CACHE_SNAPSHOT": str(snapshot),
                            "INTCAD_CACHE_SNAPSHOT_SHA256": digest(snapshot.read_bytes()),
                            "INTCAD_CACHE_SNAPSHOT_BYTES": str(snapshot.stat().st_size),
                        })
                        environ.update(overrides)
                        with redirect_stdout(io.StringIO()) as stdout:
                            self.assertFalse(
                                cache.materialize_from_environment(environ, "linux-x64")
                            )
                        self.assertEqual(stdout.getvalue().strip(), cache.FALLBACK_LINE)
                        self.assertEqual(env_file.read_text(), "")
                        self.assertEqual(read_output(output), {"enabled": "false"})
                        self.assertFalse(any(root.glob("intcad-sccache-cache-*")))

    def test_truncated_and_unsafe_archives_leave_an_empty_cache_and_no_environment(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            raw = cache.create_snapshot(source, root).read_bytes()
            cases = {
                "truncated": raw[:len(raw) // 2],
                "unsafe-symlink": tar_archive([
                    ("safe", b"x", "file"), ("link", b"target", "symlink"),
                ]),
                "unsafe-traversal": tar_archive([("../outside", b"x", "file")]),
                "unsafe-duplicate": tar_archive([
                    ("same", b"a", "file"), ("same", b"b", "file"),
                ]),
            }
            for label, payload in cases.items():
                with self.subTest(label=label):
                    snapshot = write_snapshot(root, payload)
                    result, environment, output, stdout = self.materialize(root, snapshot)
                    self.assertFalse(result)
                    self.assertEqual(stdout.strip(), cache.FALLBACK_LINE)
                    self.assertEqual(environment, {})
                    self.assertEqual(output, {"enabled": "false"})
                    for candidate in root.glob("intcad-sccache-cache-*"):
                        self.assertFalse(any(candidate.iterdir()))

    def test_snapshot_outside_runner_temp_and_preexisting_cache_are_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            runner_temp = root / "runner"
            runner_temp.mkdir()
            source = make_cache(root)
            raw = cache.create_snapshot(source, root).read_bytes()
            outside = root / "outside.tar.gz"
            outside.write_bytes(raw)
            existing = root / "existing-cache"
            existing.mkdir()
            (existing / "keep").write_bytes(b"keep")
            cases = {
                "outside": (outside, {}),
                "preexisting-cache": (
                    write_snapshot(runner_temp, raw), {"SCCACHE_DIR": str(existing)},
                ),
            }
            for label, (snapshot, overrides) in cases.items():
                with self.subTest(label=label):
                    env_file = runner_temp / "env"
                    env_file.write_text("", encoding="utf-8")
                    output = runner_temp / "output"
                    output.write_text("", encoding="utf-8")
                    environ = snapshot_environ(runner_temp, output=output, env_file=env_file)
                    environ.update({
                        "INTCAD_CACHE_SNAPSHOT": str(snapshot),
                        "INTCAD_CACHE_SNAPSHOT_SHA256": digest(snapshot.read_bytes()),
                        "INTCAD_CACHE_SNAPSHOT_BYTES": str(snapshot.stat().st_size),
                    })
                    environ.update(overrides)
                    with patch.object(cache, "provision",
                                      side_effect=AssertionError("must not provision")), \
                            redirect_stdout(io.StringIO()) as stdout:
                        self.assertFalse(
                            cache.materialize_from_environment(environ, "linux-x64")
                        )
                    self.assertEqual(stdout.getvalue().strip(), cache.FALLBACK_LINE)
                    self.assertEqual(env_file.read_text(), "")
                    self.assertEqual(read_output(output), {"enabled": "false"})
            self.assertEqual((existing / "keep").read_bytes(), b"keep")

    def test_provision_failure_is_a_fixed_fallback_with_no_environment(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            snapshot = write_snapshot(root, cache.create_snapshot(source, root).read_bytes())
            env_file = root / "env"
            env_file.write_text("", encoding="utf-8")
            output = root / "output"
            output.write_text("", encoding="utf-8")
            environ = snapshot_environ(root, output=output, env_file=env_file)
            environ.update({
                "INTCAD_CACHE_SNAPSHOT": str(snapshot),
                "INTCAD_CACHE_SNAPSHOT_SHA256": digest(snapshot.read_bytes()),
                "INTCAD_CACHE_SNAPSHOT_BYTES": str(snapshot.stat().st_size),
            })
            with patch.object(cache, "provision",
                              side_effect=cache.CacheError("provision")), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertFalse(cache.materialize_from_environment(environ, "linux-x64"))
            self.assertEqual(stdout.getvalue().strip(), cache.FALLBACK_LINE)
            self.assertEqual(env_file.read_text(), "")
            self.assertEqual(read_output(output), {"enabled": "false"})

    def test_output_failure_after_environment_write_removes_the_environment(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            snapshot = write_snapshot(root, cache.create_snapshot(source, root).read_bytes())
            env_file = root / "env"
            env_file.write_text("", encoding="utf-8")
            output = root / "output"
            output.write_text("", encoding="utf-8")
            environ = snapshot_environ(root, output=output, env_file=env_file)
            environ.update({
                "INTCAD_CACHE_SNAPSHOT": str(snapshot),
                "INTCAD_CACHE_SNAPSHOT_SHA256": digest(snapshot.read_bytes()),
                "INTCAD_CACHE_SNAPSHOT_BYTES": str(snapshot.stat().st_size),
            })
            real_append = cache._append_line

            def append(path, line):
                if line == "enabled=true":
                    raise OSError("disk")
                real_append(path, line)

            with patch.object(cache, "provision", return_value=fake_wrapper(root)), \
                    patch.object(cache, "_append_line", side_effect=append), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertFalse(cache.materialize_from_environment(environ, "linux-x64"))
            self.assertEqual(stdout.getvalue().strip(), cache.FALLBACK_LINE)
            self.assertEqual(env_file.read_text(), "")
            self.assertEqual(read_output(output), {"enabled": "false"})
            for candidate in root.glob("intcad-sccache-cache-*"):
                self.assertFalse(any(candidate.iterdir()))

    def test_swapped_snapshot_is_refused_before_provision(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            first_root = root / "first"
            second_root = root / "second"
            first_root.mkdir()
            second_root.mkdir()
            first_cache = make_cache(first_root)
            second_cache = make_cache(second_root)
            (second_cache / "extra").write_bytes(b"different object")
            first_raw = cache.create_snapshot(first_cache, first_root).read_bytes()
            second_raw = cache.create_snapshot(second_cache, second_root).read_bytes()
            self.assertNotEqual(first_raw, second_raw)
            snapshot = write_snapshot(root, first_raw)
            env_file = root / "env"
            env_file.write_text("", encoding="utf-8")
            output = root / "output"
            output.write_text("", encoding="utf-8")
            environ = snapshot_environ(root, output=output, env_file=env_file)
            environ.update({
                "INTCAD_CACHE_SNAPSHOT": str(snapshot),
                "INTCAD_CACHE_SNAPSHOT_SHA256": digest(second_raw),
                "INTCAD_CACHE_SNAPSHOT_BYTES": str(len(second_raw)),
            })
            with patch.object(cache, "provision",
                              side_effect=AssertionError("must not provision")), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertFalse(cache.materialize_from_environment(environ, "linux-x64"))
            self.assertEqual(stdout.getvalue().strip(), cache.FALLBACK_LINE)
            self.assertEqual(env_file.read_text(), "")
            self.assertEqual(read_output(output), {"enabled": "false"})
            self.assertFalse(any(root.glob("intcad-sccache-cache-*")))

    def test_materialize_never_forwards_credentials(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            snapshot = write_snapshot(root, cache.create_snapshot(source, root).read_bytes())
            result, environment, _, _ = self.materialize(
                root, snapshot,
                # A credential in the step environment must not be forwarded.
                AWS_SECRET_ACCESS_KEY=CREDENTIALS["AWS_SECRET_ACCESS_KEY"],
                ACTIONS_ID_TOKEN_REQUEST_TOKEN="token",
            )
            self.assertTrue(result)
            self.assertFalse(environment.keys() & AWS_KEYS)
            self.assertNotIn("ACTIONS_ID_TOKEN", environment)
            assert_no_secret(
                self, root, CREDENTIALS["AWS_SECRET_ACCESS_KEY"], "token",
            )


class PackageTests(unittest.TestCase):
    def package(self, root, cache_dir, **overrides):
        output = root / "output"
        output.write_text("", encoding="utf-8")
        environ = {
            "RUNNER_TEMP": str(root),
            "GITHUB_OUTPUT": str(output),
            "SCCACHE_DIR": str(cache_dir),
            "SCCACHE_CACHE_SIZE": cache.CACHE_SIZE,
            "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
            "INTCAD_DESKTOP_CACHE_LINUX": "true",
        }
        environ.update(overrides)
        with redirect_stdout(io.StringIO()) as stdout:
            result = cache.package_from_environment(environ, "linux-x64")
        return result, read_output(output), stdout.getvalue()

    def test_package_writes_one_valid_bounded_snapshot(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            cache_dir = make_cache(root)
            with patch.object(cache, "_exchange_session",
                              side_effect=AssertionError("credentials")), \
                    patch.object(cache, "_s3_connection",
                                 side_effect=AssertionError("network")):
                result, output, stdout = self.package(root, cache_dir)
            self.assertTrue(result)
            self.assertNotIn("FALLBACK", stdout)
            self.assertEqual(set(output), {"packed", "path", "bytes"})
            self.assertEqual(output["packed"], "true")
            snapshot = Path(output["path"])
            self.assertTrue(snapshot.is_file())
            self.assertTrue(snapshot.is_relative_to(root.resolve()))
            self.assertEqual(output["bytes"], str(snapshot.stat().st_size))
            self.assertEqual(cache.validate_snapshot_file(snapshot), snapshot)
            destination = root / "round-trip"
            destination.mkdir()
            cache.extract_snapshot_file(snapshot, destination)
            self.assertEqual((destination / "0/0/abc").read_bytes(), b"compiled object")

    def test_empty_cache_and_caps_refuse_a_snapshot(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            empty = root / "empty"
            empty.mkdir()
            result, output, stdout = self.package(root, empty)
            self.assertFalse(result)
            self.assertEqual(output, {"packed": "false"})
            self.assertEqual(stdout.strip(), cache.SAVE_FALLBACK_LINE)

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            cache_dir = make_cache(root)
            with patch.object(cache, "MAX_CACHE_BYTES", 8):
                result, output, stdout = self.package(root, cache_dir)
            self.assertFalse(result)
            self.assertEqual(output, {"packed": "false"})
            self.assertEqual(stdout.strip(), cache.SAVE_FALLBACK_LINE)

    def test_package_refuses_a_cache_outside_the_runner_temp(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            outside = root / "outside"
            outside.mkdir()
            runner_temp = root / "runner"
            runner_temp.mkdir()
            result, output, stdout = self.package(runner_temp, outside)
            self.assertFalse(result)
            self.assertEqual(output, {"packed": "false"})
            self.assertEqual(stdout.strip(), cache.SAVE_FALLBACK_LINE)

    def test_main_returns_zero_on_package_failure(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / "output"
            output.write_text("", encoding="utf-8")
            environ = {
                "RUNNER_TEMP": str(root),
                "GITHUB_OUTPUT": str(output),
                "INTCAD_DESKTOP_CACHE_LINUX": "true",
            }
            with patch.dict(os.environ, environ, clear=True), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertEqual(cache.main(["package", "--platform", "linux-x64"]), 0)
            self.assertEqual(stdout.getvalue().strip(), cache.SAVE_FALLBACK_LINE)
            self.assertEqual(read_output(output), {"packed": "false"})


class SaveTests(unittest.TestCase):
    def save(self, root, artifact, response=None, credentials=CREDENTIALS):
        connection = FakeConnection(response or FakeResponse(200, b"", {"ETag": '"e"'}))
        environ = snapshot_environ(root)
        environ["INTCAD_CACHE_ARTIFACT"] = str(artifact)
        with patch.object(cache, "_exchange_session", return_value=credentials), \
                patch.object(cache, "_s3_connection", return_value=connection), \
                redirect_stdout(io.StringIO()) as stdout:
            result = cache.save_from_environment(environ, "linux-x64")
        return result, connection, stdout.getvalue()

    def test_success_sends_exactly_one_put_with_the_exact_body(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            raw = cache.create_snapshot(source, root).read_bytes()
            artifact = write_snapshot(root, raw)
            result, connection, stdout = self.save(root, artifact)
            self.assertTrue(result)
            self.assertNotIn("FALLBACK", stdout)
            self.assertEqual(len(connection.requests), 1)
            request = connection.requests[0]
            self.assertEqual(request["method"], "PUT")
            self.assertEqual(
                request["path"],
                "/client-private/d2/sccache/release-v1/linux-x64/snapshot.tar.gz",
            )
            self.assertEqual(request["body"], raw)
            self.assertEqual(request["headers"]["content-length"], str(len(raw)))
            self.assertEqual(
                request["headers"]["x-amz-server-side-encryption"], "AES256",
            )
            self.assertIn(
                "x-amz-server-side-encryption", request["headers"]["Authorization"],
            )
            self.assertEqual(
                request["headers"]["x-amz-security-token"], CREDENTIALS["AWS_SESSION_TOKEN"],
            )
            self.assertIn("Authorization", request["headers"])
            self.assertTrue(connection.closed)
            assert_no_secret(
                self, root, CREDENTIALS["AWS_SECRET_ACCESS_KEY"],
                CREDENTIALS["AWS_SESSION_TOKEN"],
            )

    def test_unsafe_or_oversize_artifacts_are_refused_before_any_request(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            raw = cache.create_snapshot(source, root).read_bytes()
            good = write_snapshot(root, raw)
            unsafe = {
                "traversal": tar_archive([("../outside", b"x", "file")]),
                "absolute": tar_archive([("/tmp/outside", b"x", "file")]),
                "symlink": tar_archive([("link", b"target", "symlink")]),
                "hardlink": tar_archive([("link", "target", "hardlink")]),
                "fifo": tar_archive([("pipe", b"", "fifo")]),
                "duplicate": tar_archive([("same", b"a", "file"), ("same", b"b", "file")]),
                "directory": None,
            }
            cases = {}
            for label, payload in unsafe.items():
                if payload is None:
                    cases[label] = root / "directory-artifact"
                    cases[label].mkdir()
                else:
                    path = root / f"{label}.tar.gz"
                    path.write_bytes(payload)
                    cases[label] = path
            link = root / "linked.tar.gz"
            link.symlink_to(good)
            cases["link"] = link
            cases["missing"] = root / "missing.tar.gz"
            for label, artifact in cases.items():
                with self.subTest(label=label), \
                        patch.object(cache, "_exchange_session",
                                     side_effect=AssertionError("must not assume")), \
                        patch.object(cache, "_s3_connection",
                                     side_effect=AssertionError("must not connect")), \
                        redirect_stdout(io.StringIO()) as stdout:
                    environ = snapshot_environ(root)
                    environ["INTCAD_CACHE_ARTIFACT"] = str(artifact)
                    self.assertFalse(cache.save_from_environment(environ, "linux-x64"))
                    self.assertEqual(stdout.getvalue().strip(), cache.SAVE_FALLBACK_LINE)

    def test_oversize_artifact_is_refused_before_any_request(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            raw = cache.create_snapshot(source, root).read_bytes()
            artifact = write_snapshot(root, raw)
            with patch.object(cache, "MAX_SNAPSHOT_BYTES", len(raw) - 1), \
                    patch.object(cache, "_exchange_session",
                                 side_effect=AssertionError("must not assume")), \
                    patch.object(cache, "_s3_connection",
                                 side_effect=AssertionError("must not connect")), \
                    redirect_stdout(io.StringIO()) as stdout:
                environ = snapshot_environ(root)
                environ["INTCAD_CACHE_ARTIFACT"] = str(artifact)
                self.assertFalse(cache.save_from_environment(environ, "linux-x64"))
            self.assertEqual(stdout.getvalue().strip(), cache.SAVE_FALLBACK_LINE)

    def test_failed_transfer_is_one_fixed_line_and_exit_zero(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            artifact = write_snapshot(root, cache.create_snapshot(source, root).read_bytes())
            environ = snapshot_environ(root)
            environ["INTCAD_CACHE_ARTIFACT"] = str(artifact)
            with patch.dict(os.environ, environ, clear=True), \
                    patch.object(cache, "_exchange_session", return_value=CREDENTIALS), \
                    patch.object(cache, "_s3_connection",
                                 return_value=FakeConnection(FakeResponse(500, b"error"))), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertEqual(cache.main(["save", "--platform", "linux-x64"]), 0)
            self.assertEqual(stdout.getvalue().strip(), cache.SAVE_FALLBACK_LINE)

    def test_save_never_uses_a_subprocess(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            artifact = write_snapshot(root, cache.create_snapshot(source, root).read_bytes())
            environ = snapshot_environ(root)
            environ["INTCAD_CACHE_ARTIFACT"] = str(artifact)
            with patch.object(cache, "_exchange_session", return_value=CREDENTIALS), \
                    patch.object(cache, "_s3_connection",
                                 return_value=FakeConnection(FakeResponse(200, b"{}"))), \
                    patch.object(cache.subprocess, "run",
                                 side_effect=AssertionError("subprocess")), \
                    patch.object(cache.subprocess, "Popen",
                                 side_effect=AssertionError("subprocess")), \
                    patch.object(cache.os, "system",
                                 side_effect=AssertionError("subprocess")), \
                    redirect_stdout(io.StringIO()):
                self.assertTrue(cache.save_from_environment(environ, "linux-x64"))

    def test_switch_is_literal_true_only(self):
        for platform, switch in cache.SWITCHES.items():
            with self.subTest(platform=platform):
                self.assertEqual(switch, CACHE_JOBS[platform]["switch"])
                for value in (None, "", "TRUE", "1", "yes"):
                    environ = dict(snapshot_environ(Path("/tmp"), platform=platform))
                    if value is None:
                        environ.pop(switch)
                    else:
                        environ[switch] = value
                    with patch.object(cache, "_exchange_session",
                                      side_effect=AssertionError("oidc")), \
                            patch.object(cache, "_s3_connection",
                                         side_effect=AssertionError("network")), \
                            redirect_stdout(io.StringIO()):
                        self.assertFalse(
                            cache.restore_from_environment(environ, platform)
                        )
                        self.assertFalse(
                            cache.save_from_environment(environ, platform)
                        )


class HelperTotalDeadlineTests(unittest.TestCase):
    """The helper must reach its fallback before the cache-job timeout."""

    def setUp(self):
        self.raw = tar_archive([("0/0/abc", b"compiled object", "file")])

    def assert_restore_fallback(self, output, stdout):
        self.assertEqual(stdout.getvalue().strip(), cache.SNAPSHOT_FALLBACK_LINE)
        self.assertEqual(read_output(output), {"available": "false"})

    def test_constant_stays_below_the_sixty_minute_job_timeout(self):
        self.assertLess(cache.HELPER_WALL_SECONDS, 60 * 60)
        self.assertGreater(cache.HELPER_WALL_SECONDS, cache.TRANSFER_TIMEOUT_SECONDS)

    def test_restore_total_deadline_stops_before_oidc_network(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / "output"
            output.write_text("", encoding="utf-8")
            environ = snapshot_environ(root, output=output)
            environ.update({
                "ACTIONS_ID_TOKEN_REQUEST_URL": (
                    "https://token.actions.githubusercontent.com/actions/"
                    "oidc?api-version=2.0"
                ),
                "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "oidc-request-token",
            })
            with patch.object(cache, "HELPER_WALL_SECONDS", -1), \
                    patch.object(cache, "_oidc_token",
                                 side_effect=AssertionError("OIDC network")), \
                    patch.object(cache, "_s3_connection",
                                 side_effect=AssertionError("network")), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertFalse(
                    cache.restore_from_environment(environ, "linux-x64")
                )
            self.assert_restore_fallback(output, stdout)
            self.assertFalse(list(root.glob("intcad-sccache-restore-*")))

    def test_restore_total_deadline_spans_the_download(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / "output"
            output.write_text("", encoding="utf-8")
            environ = snapshot_environ(root, output=output)
            connection = FakeConnection(get_response(self.raw))
            with patch.object(cache, "HELPER_WALL_SECONDS", -1), \
                    patch.object(cache, "_exchange_session",
                                 return_value=CREDENTIALS), \
                    patch.object(cache, "_s3_connection",
                                 return_value=connection), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertFalse(
                    cache.restore_from_environment(environ, "linux-x64")
                )
            self.assert_restore_fallback(output, stdout)
            self.assertFalse(list(root.glob("intcad-sccache-restore-*")))

    def test_late_403_or_404_never_enables_cold_bootstrap(self):
        for status in (403, 404):
            for total, transfer in ((5, 30), (30, 5)):
                with self.subTest(status=status, total=total, transfer=transfer), \
                        tempfile.TemporaryDirectory() as temporary:
                    root = Path(temporary)
                    output = root / "output"
                    connection = FakeConnection(FakeResponse(status))
                    with patch.object(cache.time, "monotonic", return_value=0) as clock, \
                            patch.object(cache, "HELPER_WALL_SECONDS", total), \
                            patch.object(cache, "TRANSFER_TIMEOUT_SECONDS", transfer), \
                            patch.object(cache, "_exchange_session", return_value=CREDENTIALS), \
                            patch.object(cache, "_s3_connection", return_value=connection), \
                            redirect_stdout(io.StringIO()) as stdout:
                        def delayed_headers():
                            clock.return_value = 6
                            return connection.response

                        with patch.object(connection, "getresponse", side_effect=delayed_headers):
                            cache.restore_from_environment(snapshot_environ(root, output=output))
                    self.assertEqual(read_output(output), {"available": "false"})
                    self.assert_restore_fallback(output, stdout)
                    self.assertTrue(connection.closed)
                    self.assertFalse(list(root.glob("intcad-sccache-restore-*")))

    def save_environ(self, root):
        artifact = write_snapshot(root, self.raw)
        environ = snapshot_environ(root)
        environ["INTCAD_CACHE_ARTIFACT"] = str(artifact)
        return artifact, environ

    def test_save_total_deadline_spans_validation(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            _, environ = self.save_environ(root)
            with patch.object(cache, "HELPER_WALL_SECONDS", -1), \
                    patch.object(cache, "_exchange_session",
                                 side_effect=AssertionError("OIDC")), \
                    patch.object(cache, "_s3_connection",
                                 side_effect=AssertionError("network")), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertFalse(
                    cache.save_from_environment(environ, "linux-x64")
                )
            self.assertEqual(stdout.getvalue().strip(), cache.SAVE_FALLBACK_LINE)

    def test_save_total_deadline_spans_the_fingerprint(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            _, environ = self.save_environ(root)
            with patch.object(cache, "HELPER_WALL_SECONDS", -1), \
                    patch.object(cache, "validate_snapshot_file",
                                 return_value=None), \
                    patch.object(cache, "_exchange_session",
                                 return_value=CREDENTIALS), \
                    patch.object(cache, "_s3_connection",
                                 side_effect=AssertionError("network")), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertFalse(
                    cache.save_from_environment(environ, "linux-x64")
                )
            self.assertEqual(stdout.getvalue().strip(), cache.SAVE_FALLBACK_LINE)

    def test_save_total_deadline_spans_the_put(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            _, environ = self.save_environ(root)
            connection = FakeConnection(FakeResponse(200, b""))
            with patch.object(cache, "HELPER_WALL_SECONDS", -1), \
                    patch.object(cache, "validate_snapshot_file",
                                 return_value=None), \
                    patch.object(cache, "_exchange_session",
                                 return_value=CREDENTIALS), \
                    patch.object(cache, "_file_fingerprint",
                                 return_value=(digest(self.raw), len(self.raw))), \
                    patch.object(cache, "_s3_connection",
                                 return_value=connection), \
                    redirect_stdout(io.StringIO()) as stdout:
                self.assertFalse(
                    cache.save_from_environment(environ, "linux-x64")
                )
            self.assertEqual(stdout.getvalue().strip(), cache.SAVE_FALLBACK_LINE)
            self.assertEqual(connection.requests, [])


class MaterializeDeadlineTests(unittest.TestCase):
    """One command-wide deadline covers every materialize phase."""

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        root = Path(self.temporary.name)
        self.root = root
        source = make_cache(root)
        self.snapshot = write_snapshot(
            root, cache.create_snapshot(source, root).read_bytes(),
        )
        self.output = root / "output"
        self.output.write_text("", encoding="utf-8")
        self.env_file = root / "env"
        self.env_file.write_text("", encoding="utf-8")
        self.environ = snapshot_environ(root, output=self.output, env_file=self.env_file)
        self.environ.update({
            "INTCAD_CACHE_SNAPSHOT": str(self.snapshot),
            "INTCAD_CACHE_SNAPSHOT_SHA256": digest(self.snapshot.read_bytes()),
            "INTCAD_CACHE_SNAPSHOT_BYTES": str(self.snapshot.stat().st_size),
        })

    def test_materialize_passes_one_deadline_to_every_phase(self):
        seen = []

        def deadline():
            pass

        expected = (digest(self.snapshot.read_bytes()), self.snapshot.stat().st_size)

        def fingerprint(path, check=None):
            seen.append(check)
            return expected

        def provision(platform, parent, check=None):
            seen.append(check)
            return fake_wrapper(self.root)

        def extract(path, destination, check=None):
            seen.append(check)

        with patch.object(cache, "_wall_clock", return_value=deadline) as clock, \
                patch.object(cache, "_file_fingerprint", side_effect=fingerprint), \
                patch.object(cache, "provision", side_effect=provision), \
                patch.object(cache, "extract_snapshot_file", side_effect=extract), \
                redirect_stdout(io.StringIO()):
            self.assertTrue(
                cache.materialize_from_environment(self.environ, "linux-x64"),
            )
        clock.assert_called_once_with(cache.MATERIALIZE_WALL_SECONDS)
        self.assertEqual(seen, [deadline, deadline, deadline])

    def test_archive_download_checks_the_shared_deadline_before_network(self):
        calls = []

        def check():
            calls.append(True)
            raise cache.CacheError("shared deadline expired")

        opener = Mock()
        with self.assertRaises(cache.CacheError):
            cache.download_archive("linux-x64", opener=opener, check=check)
        self.assertEqual(calls, [True])
        opener.open.assert_not_called()

    def test_extraction_checks_the_shared_deadline(self):
        destination = self.root / "extract"
        destination.mkdir(mode=0o700)

        def check():
            raise cache.CacheError("shared deadline expired")

        with self.assertRaises(cache.CacheError):
            cache.extract_snapshot_file(self.snapshot, destination, check)

    def test_fingerprint_checks_the_shared_deadline(self):
        def check():
            raise cache.CacheError("shared deadline expired")

        with self.assertRaises(cache.CacheError):
            cache._file_fingerprint(self.snapshot, check)


class WorkflowCacheBoundaryTests(unittest.TestCase):
    def setUp(self):
        self.text = WORKFLOW.read_text(encoding="utf-8")
        self.jobs = {}
        for name in re.findall(r"^  ([a-z][a-z0-9_]*):$", self.text, flags=re.M):
            self.jobs[name] = workflow_job(self.text, name)

    def test_every_platform_has_one_fresh_trusted_restore_and_save_job(self):
        for platform, values in CACHE_JOBS.items():
            restore = self.jobs[values["restore"]]
            save = self.jobs[values["save"]]
            with self.subTest(platform=platform):
                self.assertIn("needs: admit\n", restore)
                self.assertIn(f"needs: [{values['build']}, {values['restore']}]\n", save)
                self.assertIn(f"INTCAD_CACHE_RESTORE_STATE: ${{{{ needs.{values['restore']}.outputs.available }}}}", save)
                for job in (restore, save):
                    self.assertIn(f"runs-on: {values['runner']}", job)
                    self.assertIn(
                        "permissions:\n      contents: read\n      id-token: write\n",
                        job,
                    )
                    self.assertIn("steps:\n      - ", job)
                    self.assertNotIn("path: candidate", job)
                    self.assertNotIn("candidate/", job)
                    for forbidden in ("AWS_", "SCCACHE_BUCKET", "aws-actions/",
                                      "actions/cache", "SCCACHE_S3"):
                        self.assertNotIn(forbidden, job)
                for token in (
                    "github.workflow_ref == "
                    "'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main'",
                    "github.repository == 'intgral-ai/intcad-client'",
                    "github.repository_id == '1472230509'",
                    "github.ref == 'refs/heads/main'",
                    "github.ref_protected",
                    "github.actor_id == '61653609'",
                    "github.run_attempt == '1'",
                    f"vars.{values['switch']} == 'true'",
                ):
                    with self.subTest(platform=platform, token=token):
                        self.assertIn(token, restore)
                        self.assertIn(token, save)
                self.assertIn("!cancelled()", save)
                self.assertIn(f"needs.{values['build']}.result == 'success'", save)
                self.assertIn(
                    f"needs.{values['build']}.outputs.cache_materialized == 'true'", save,
                )

    def test_restore_and_save_steps_are_continue_on_error_and_bounded(self):
        for platform, values in CACHE_JOBS.items():
            restore = self.jobs[values["restore"]]
            save = self.jobs[values["save"]]
            with self.subTest(platform=platform):
                restore_step = workflow_step(restore, "Restore the private sccache snapshot")
                self.assertIn("        continue-on-error: true\n", restore_step)
                self.assertIn(
                    f"desktop_build_cache.py restore --platform {platform}", restore_step,
                )
                upload = workflow_step(restore, "Upload the verified sccache snapshot")
                self.assertIn("        continue-on-error: true\n", upload)
                self.assertIn(
                    "        if: steps.restore.outputs.available == 'true'\n", upload,
                )
                self.assertIn(
                    f"          name: intcad-sccache-snapshot-{platform}\n", upload,
                )
                self.assertIn(
                    "        uses: actions/upload-artifact@"
                    "ea165f8d65b6e75b540449e92b4886f43607fa02\n", upload,
                )
                self.assertIn("          retention-days: 1\n", upload)
                download = workflow_step(save, "Download the local sccache snapshot")
                self.assertIn(
                    "        uses: actions/download-artifact@"
                    "d3f86a106a0bac45b974a628896c90dbdf5c8093\n", download,
                )
                self.assertIn(
                    f"          name: intcad-sccache-save-{platform}\n", download,
                )
                self.assertIn("        continue-on-error: true\n", download)
                save_step = workflow_step(save, "Save the private sccache snapshot")
                self.assertIn("        continue-on-error: true\n", save_step)
                self.assertIn(
                    f"desktop_build_cache.py save --platform {platform}", save_step,
                )

    def test_trusted_cache_jobs_use_a_sixty_minute_timeout(self):
        for platform, values in CACHE_JOBS.items():
            for name in (values["restore"], values["save"]):
                job = self.jobs[name]
                with self.subTest(platform=platform, job=name):
                    self.assertIn("    timeout-minutes: 60\n", job)
                    self.assertNotIn("    timeout-minutes: 30\n", job)
        # The helper's total budget must expire before the hosted job timeout.
        self.assertLess(cache.HELPER_WALL_SECONDS, 60 * 60)
        self.assertGreater(cache.HELPER_WALL_SECONDS, 0)

    def test_every_cache_step_has_an_integer_timeout_below_its_job(self):
        for platform, values in CACHE_JOBS.items():
            for role, step_name in CACHE_STEP_NAMES.items():
                job = self.jobs[values[CACHE_STEP_JOBS[role]]]
                step = workflow_step(job, step_name)
                limit = CACHE_STEP_LIMITS[role]
                with self.subTest(platform=platform, step=step_name):
                    self.assertEqual(step.count("timeout-minutes:"), 1)
                    self.assertRegex(
                        step, rf"\n        timeout-minutes: {limit}\n",
                    )
                    self.assertEqual(workflow_step_timeout(step), limit)
                    self.assertLess(limit, workflow_job_timeout(job))

    def test_documented_cache_step_costs_fit_each_job_budget(self):
        self.assertEqual(cache.HELPER_WALL_SECONDS % 60, 0)
        helper_minutes = cache.HELPER_WALL_SECONDS // 60
        self.assertEqual(helper_minutes, 50)
        for lane in ("build", "windows", "macos"):
            job = self.jobs[lane]
            build_cache = sum(
                workflow_step_timeout(workflow_step(job, name))
                for role, name in CACHE_STEP_NAMES.items()
                if CACHE_STEP_JOBS[role] == "build"
            )
            with self.subTest(lane=lane):
                self.assertEqual(build_cache, 24)
                self.assertLessEqual(
                    BUILD_COMPILE_MINUTES + build_cache,
                    workflow_job_timeout(job),
                )
        for platform, values in CACHE_JOBS.items():
            with self.subTest(platform=platform, job=values["restore"]):
                job = self.jobs[values["restore"]]
                upload = workflow_step_timeout(
                    workflow_step(job, CACHE_STEP_NAMES["upload_restore"]),
                )
                self.assertLessEqual(
                    helper_minutes + upload, workflow_job_timeout(job),
                )
            with self.subTest(platform=platform, job=values["save"]):
                job = self.jobs[values["save"]]
                download = workflow_step_timeout(
                    workflow_step(job, CACHE_STEP_NAMES["download_save"]),
                )
                self.assertLessEqual(
                    download + helper_minutes, workflow_job_timeout(job),
                )

    def test_helper_snapshot_phase_cap_fits_materialize_and_package(self):
        self.assertEqual(cache.SNAPSHOT_WALL_SECONDS, 300)
        self.assertLess(cache.SNAPSHOT_WALL_SECONDS, cache.HELPER_WALL_SECONDS)
        for lane in ("build", "windows", "macos"):
            job = self.jobs[lane]
            for name in (
                "Materialize the local sccache cache",
                "Package the local sccache snapshot",
            ):
                with self.subTest(lane=lane, step=name):
                    self.assertLess(
                        cache.SNAPSHOT_WALL_SECONDS,
                        workflow_step_timeout(workflow_step(job, name)) * 60,
                    )

    def test_materialize_deadline_is_below_its_step_timeout(self):
        self.assertIs(type(cache.MATERIALIZE_WALL_SECONDS), int)
        self.assertGreater(cache.MATERIALIZE_WALL_SECONDS, 0)
        self.assertLess(cache.MATERIALIZE_WALL_SECONDS, cache.HELPER_WALL_SECONDS)
        for lane in ("build", "windows", "macos"):
            job = self.jobs[lane]
            step = workflow_step(job, "Materialize the local sccache cache")
            with self.subTest(lane=lane):
                self.assertLess(
                    cache.MATERIALIZE_WALL_SECONDS,
                    workflow_step_timeout(step) * 60,
                )

    def test_fail_soft_cache_checkout_has_an_integer_timeout_below_its_job(self):
        first = self.jobs["cache_restore_linux_x64"]
        anchor = "      - &control_failsoft\n"
        self.assertIn("steps:\n" + anchor, first)
        start = first.index(anchor)
        end = first.index("\n      - ", start + 1)
        checkout = first[start:end]
        self.assertEqual(checkout.count("timeout-minutes:"), 1)
        self.assertEqual(
            workflow_step_timeout(checkout), CACHE_CONTROL_CHECKOUT_MINUTES,
        )
        for platform, values in CACHE_JOBS.items():
            for job_name in (values["restore"], values["save"]):
                job = self.jobs[job_name]
                with self.subTest(platform=platform, job=job_name):
                    self.assertTrue(
                        "steps:\n      - *control_failsoft\n" in job
                        or "steps:\n      - &control_failsoft\n" in job,
                    )
                    self.assertLess(
                        CACHE_CONTROL_CHECKOUT_MINUTES, workflow_job_timeout(job),
                    )

    def test_strict_admit_and_build_checkouts_keep_no_step_timeout(self):
        admit = self.jobs["admit"]
        start = admit.index("      - &control\n")
        end = admit.index("\n      - ", start + 1)
        self.assertNotIn("timeout-minutes:", admit[start:end])
        for builder in ("build", "windows", "macos"):
            job = self.jobs[builder]
            start = job.index("      - *control\n")
            end = job.index("\n      - ", start + 1)
            with self.subTest(builder=builder):
                self.assertNotIn("timeout-minutes:", job[start:end])

    def test_cache_checkout_is_fail_soft_but_build_checkout_is_not(self):
        first = self.jobs["cache_restore_linux_x64"]
        self.assertIn("steps:\n      - &control_failsoft\n", first)
        anchor = "      - &control_failsoft\n"
        start = first.index(anchor)
        end = first.index("\n      - ", start + 1)
        checkout = first[start:end]
        self.assertIn("        name: Check out the trusted workflow revision\n", checkout)
        self.assertIn("        continue-on-error: true\n", checkout)
        self.assertIn(
            "        uses: actions/checkout@"
            "11d5960a326750d5838078e36cf38b85af677262\n", checkout,
        )
        self.assertIn("          path: control\n", checkout)
        self.assertIn("          persist-credentials: false", checkout)

        for platform, values in CACHE_JOBS.items():
            for name in (values["restore"], values["save"]):
                if name == "cache_restore_linux_x64":
                    continue
                with self.subTest(platform=platform, job=name):
                    self.assertIn("steps:\n      - *control_failsoft\n", self.jobs[name])
                    self.assertNotIn("steps:\n      - *control\n", self.jobs[name])

        admit = self.jobs["admit"]
        control_start = admit.index("      - &control\n")
        control_end = admit.index("\n      - ", control_start + 1)
        control = admit[control_start:control_end]
        self.assertIn("        name: Check out the trusted workflow revision\n", control)
        self.assertNotIn("continue-on-error", control)
        for builder in ("build", "windows", "macos"):
            with self.subTest(builder=builder):
                self.assertIn("steps:\n      - *control\n", self.jobs[builder])
                self.assertNotIn("*control_failsoft", self.jobs[builder])

    def test_candidate_build_lanes_have_no_cloud_identity_or_restore_save(self):
        for platform, values in CACHE_JOBS.items():
            job = self.jobs[values["build"]]
            with self.subTest(platform=platform):
                self.assertIn("permissions:\n      contents: read\n", job)
                for forbidden in (
                    "id-token", "ACTIONS_ID_TOKEN", "AWS_", "SCCACHE_",
                    "SCCACHE_BUCKET", "aws-actions/", "actions/cache",
                    "desktop_build_cache.py restore", "desktop_build_cache.py save",
                    "id: cache_restore", "id: cache_save",
                ):
                    self.assertNotIn(forbidden, job)
                self.assertIn(
                    f"needs: [admit, release_admission, {values['restore']}]\n", job,
                )
                self.assertIn(
                    f"      cache_materialized: "
                    f"${{{{ steps.cache_materialize.outputs.enabled }}}}\n", job,
                )
                download = workflow_step(job, "Download the verified sccache snapshot")
                self.assertIn(
                    f"        if: needs.{values['restore']}.outputs.available == 'true'\n",
                    download,
                )
                self.assertIn("        continue-on-error: true\n", download)
                self.assertIn(
                    "        uses: actions/download-artifact@"
                    "d3f86a106a0bac45b974a628896c90dbdf5c8093\n", download,
                )
                self.assertIn(
                    f"          name: intcad-sccache-snapshot-{platform}\n", download,
                )
                self.assertIn(
                    "          path: ${{ runner.temp }}/intcad-sccache-snapshot", download,
                )
                materialize = workflow_step(job, "Materialize the local sccache cache")
                self.assertIn(
                    f"        if: needs.{values['restore']}.outputs.available == 'true' || "
                    f"needs.{values['restore']}.outputs.available == 'cold'\n",
                    materialize,
                )
                self.assertIn("        continue-on-error: true\n", materialize)
                self.assertIn(
                    f"          INTCAD_CACHE_SNAPSHOT_SHA256: "
                    f"${{{{ needs.{values['restore']}.outputs.sha256 }}}}\n", materialize,
                )
                self.assertIn(
                    f"          INTCAD_CACHE_SNAPSHOT_BYTES: "
                    f"${{{{ needs.{values['restore']}.outputs.bytes }}}}\n", materialize,
                )
                self.assertIn(
                    f"desktop_build_cache.py materialize --platform {platform}",
                    materialize,
                )
                package = workflow_step(job, "Package the local sccache snapshot")
                self.assertIn("        continue-on-error: true\n", package)
                self.assertIn(
                    "        if: steps.cache_materialize.outputs.enabled == 'true' && "
                    "steps.build.outcome == 'success'\n", package,
                )
                self.assertIn(
                    f"desktop_build_cache.py package --platform {platform}", package,
                )
                upload = workflow_step(job, "Upload the local sccache snapshot")
                self.assertIn("        continue-on-error: true\n", upload)
                self.assertIn(
                    "        if: steps.cache_package.outputs.packed == 'true'\n", upload,
                )
                self.assertIn(
                    f"          name: intcad-sccache-save-{platform}\n", upload,
                )
                self.assertIn(
                    "          path: ${{ steps.cache_package.outputs.path }}\n", upload,
                )
                self.assertIn("          retention-days: 1\n", upload)
                self.assertIn(
                    "        uses: actions/upload-artifact@"
                    "ea165f8d65b6e75b540449e92b4886f43607fa02\n", upload,
                )

    def test_cache_artifacts_use_one_day_retention_and_no_credentials(self):
        self.assertEqual(
            self.text.count(
                "uses: actions/download-artifact@"
                "d3f86a106a0bac45b974a628896c90dbdf5c8093"
            ),
            6,
        )
        for platform in PLATFORMS:
            self.assertEqual(
                self.text.count(f"          name: intcad-sccache-snapshot-{platform}\n"), 2,
            )
            self.assertEqual(
                self.text.count(f"          name: intcad-sccache-save-{platform}\n"), 2,
            )
        self.assertEqual(self.text.count("          retention-days: 1\n"), 6)
        for job_name, job in self.jobs.items():
            for marker in re.finditer(r"      - name: [^\n]+\n", job):
                start = marker.start()
                end = job.find("\n      - ", marker.end())
                block = job[start:end if end != -1 else len(job)]
                if "actions/upload-artifact@" not in block:
                    continue
                with self.subTest(job=job_name, step=marker.group(0).strip()):
                    for forbidden in (
                        "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN",
                        "ACTIONS_ID_TOKEN_REQUEST", "id-token:", "SCCACHE_BUCKET",
                    ):
                        self.assertNotIn(forbidden, block)

    def test_platform_channels_never_reference_each_other(self):
        for platform, values in CACHE_JOBS.items():
            blocks = (self.jobs[values["restore"]], self.jobs[values["save"]])
            other_platforms = set(CACHE_JOBS) - {platform}
            for other in other_platforms:
                other_values = CACHE_JOBS[other]
                for block in blocks:
                    with self.subTest(platform=platform, other=other):
                        self.assertNotIn(other_values["switch"], block)
                        self.assertNotIn(other_values["restore"], block)
                        self.assertNotIn(other_values["save"], block)
                        self.assertNotIn(
                            f"intcad-sccache-snapshot-{other}", block,
                        )
                        self.assertNotIn(f"intcad-sccache-save-{other}", block)

    def test_default_off_direct_dispatch_and_shared_gate_are_intact(self):
        top = self.text.split("\njobs:\n", 1)[0]
        self.assertEqual(top.count("  queue: max\n"), 1)
        self.assertEqual(top.count("  cancel-in-progress: false\n"), 1)
        self.assertIn("int1501-protected-desktop-build", top)
        build = self.jobs["build"]
        self.assertIn("if: &build_gate >-", build)
        self.assertIn("!cancelled()", build)
        self.assertIn(
            "'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main'",
            build,
        )
        for platform, values in CACHE_JOBS.items():
            with self.subTest(platform=platform):
                if values["build"] != "build":
                    self.assertIn("if: *build_gate", self.jobs[values["build"]])
                restore = self.jobs[values["restore"]]
                save = self.jobs[values["save"]]
                self.assertIn(
                    f"vars.{values['switch']} == 'true'",
                    restore,
                )
                self.assertIn(
                    f"vars.{values['switch']} == 'true'",
                    save,
                )
                self.assertIn(
                    "      sha256: ${{ steps.restore.outputs.sha256 }}\n", restore,
                )
                self.assertIn(
                    "      bytes: ${{ steps.restore.outputs.bytes }}\n", restore,
                )
                self.assertIn(
                    "'intgral-ai/intcad-client/.github/workflows/desktop-release.yml"
                    "@refs/heads/main'",
                    restore,
                )
                self.assertIn(
                    "'intgral-ai/intcad-client/.github/workflows/desktop-release.yml"
                    "@refs/heads/main'",
                    save,
                )
        self.assertNotIn("actions/cache", self.text)
        self.assertNotIn("SCCACHE_S3", self.text)
        self.assertNotIn("client-private/", self.text)

    def test_existing_evidence_and_tar_paths_are_unchanged(self):
        self.assertEqual(self.text.count("scripts/desktop_build_run.py"), 1)
        for name in (
            "intcad-desktop-build-jammy-x86_64",
            "intcad-desktop-build-jammy-x86_64-upload-receipt",
            "intcad-desktop-native-${{ env.INTCAD_NATIVE_LABEL }}",
        ):
            self.assertEqual(self.text.count(f"          name: {name}\n"), 1)
        self.assertEqual(self.text.count("          retention-days: 7\n"), 5)
        self.assertEqual(
            self.text.count(
                "uses: actions/upload-artifact@"
                "ea165f8d65b6e75b540449e92b4886f43607fa02"
            ),
            11,
        )
        self.assertIn("needs: [build, release_admission]\n", self.jobs["linux_build_payload"])

    def test_native_python_is_supplied_by_the_job_environment(self):
        expected = {
            "windows": ("windows-2025", "python"),
            "macos": ("macos-15", "python3"),
        }
        for job_name, (label, python) in expected.items():
            job = self.jobs[job_name]
            environment = workflow_environment(job, "    ")
            with self.subTest(job=job_name):
                self.assertEqual(environment.get("INTCAD_NATIVE_LABEL"), label)
                self.assertEqual(environment.get("INTCAD_NATIVE_PYTHON"), python)
        windows = workflow_step(
            self.jobs["windows"],
            "Compile, link, and smoke both native release binaries",
        )
        self.assertIn(
            '"$INTCAD_NATIVE_PYTHON" -B control/.github/scripts/desktop_build_native.py',
            windows,
        )
        # macOS reuses the same anchored native step and therefore the same
        # job-provided interpreter contract.
        self.assertIn("      - &native-build\n", self.jobs["windows"])
        self.assertIn("      - *native-build\n", self.jobs["macos"])

    def test_helper_has_no_aws_cli_or_daemon_surface(self):
        helper = (HERE / "desktop_build_cache.py").read_text(encoding="utf-8")
        for forbidden in (
            "AWS_CLI", "def _aws(", "def _aws_environment(", "list-objects",
            "head-object", "delete-object", "ListBucket", "list_objects",
            "actions/cache", "boto", "SCCACHE_SERVER_UDS", "SCCACHE_SERVER_PORT",
            "SCCACHE_CLIENT_SIDE", "sccache.sock", "socket.socket",
            "--start-server", "--stop-server", "--show-stats", "Popen", "fork(",
        ):
            self.assertNotIn(forbidden, helper)
        for function in (
            "def _canonical_request(",
            "def _sign_v4(",
            "def download_snapshot(",
            "def upload_snapshot(",
            "def validate_snapshot_file(",
            "def restore_from_environment(",
            "def materialize_from_environment(",
            "def package_from_environment(",
            "def save_from_environment(",
            "def provision_archive(",
            "def verify_version(",
            "def extract_snapshot(",
            "def extract_snapshot_file(",
            "def create_snapshot(",
        ):
            self.assertIn(function, helper)
        self.assertEqual(helper.count("SNAPSHOT_ROOT = "), 1)
        self.assertIn("SNAPSHOTS = {", helper)
        self.assertIn("snapshot.tar.gz", helper)


class WorkflowHelperEnvironmentTests(unittest.TestCase):
    """Run each real helper invocation with only its declared step env.

    GitHub does not export job-level ``vars`` automatically, and the runner
    only adds its own ambient values. Each test reconstructs the step's
    literal ``env:`` mapping from ``desktop-build.yml``, resolves the
    expressions GitHub would resolve, and invokes the helper. A missing
    required value is therefore a test failure rather than an inert step.
    """

    def setUp(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        self.jobs = {
            name: workflow_job(text, name)
            for name in re.findall(r"^  ([a-z][a-z0-9_]*):$", text, flags=re.M)
        }

    def ambient(self, root, output, env_file, *, oidc):
        values = {
            # Values GitHub Actions itself provides to every step.
            "RUNNER_TEMP": str(root),
            "GITHUB_OUTPUT": str(output),
            "GITHUB_ENV": str(env_file),
            "GITHUB_RUN_ID": "42",
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_SHA": "a" * 40,
            "GITHUB_ACTOR_ID": "61653609",
        }
        if oidc:
            # Supplied only to the trusted restore/save jobs that declare
            # id-token: write. Build lanes must never need these.
            values.update({
                "ACTIONS_ID_TOKEN_REQUEST_URL": (
                    "https://token.actions.githubusercontent.com/actions/"
                    "oidc?api-version=2.0"
                ),
                "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "oidc-request-token",
            })
        return values

    def files(self, root, label):
        output = root / f"{label}-output"
        output.write_text("", encoding="utf-8")
        env_file = root / f"{label}-env"
        env_file.write_text("", encoding="utf-8")
        return output, env_file

    def environment(self, platform, job, step_name, root, output, env_file, *,
                    variables=None, needs=None, extra=None):
        if variables is None:
            variables = {cache.SWITCHES[platform]: "true"}
        job_block = workflow_environment(self.jobs[job], "    ")
        declared = workflow_environment(
            workflow_step(self.jobs[job], step_name), "        ",
        )
        job_environment = workflow_resolve_environment(
            job_block, variables=variables, needs=needs or {}, runner_temp=root,
        )
        resolved = workflow_resolve_environment(
            declared, variables=variables, needs=needs or {}, runner_temp=root,
        )
        oidc = "id-token: write" in self.jobs[job]
        environment = self.ambient(root, output, env_file, oidc=oidc)
        environment.update(job_environment)
        environment.update(extra or {})
        environment.update(resolved)
        return declared, environment

    def assert_switch_declared(self, declared, platform):
        switch = cache.SWITCHES[platform]
        self.assertIn(
            switch, declared,
            f"the workflow step does not pass {switch} to the helper",
        )
        self.assertEqual(
            declared[switch], "${{ vars." + switch + " }}",
            f"the workflow step does not source {switch} from vars",
        )

    def test_restore_step_environment_reaches_oidc_and_transfer(self):
        for platform, values in CACHE_JOBS.items():
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                output, env_file = self.files(root, "restore")
                declared, environment = self.environment(
                    platform, values["restore"],
                    "Restore the private sccache snapshot", root, output, env_file,
                )
                self.assert_switch_declared(declared, platform)
                seed = make_cache(root)
                raw = cache.create_snapshot(seed, root).read_bytes()

                def transfer(_platform, destination, _credentials, _check=None):
                    destination.write_bytes(raw)

                with patch.object(cache, "_exchange_session",
                                  return_value=CREDENTIALS) as exchange, \
                        patch.object(cache, "download_snapshot",
                                     side_effect=transfer) as download, \
                        patch.object(cache, "_s3_connection",
                                     side_effect=AssertionError("direct network")), \
                        redirect_stdout(io.StringIO()) as stdout:
                    self.assertTrue(
                        cache.restore_from_environment(environment, platform)
                    )
                exchange.assert_called_once()
                download.assert_called_once()
                self.assertNotIn("FALLBACK", stdout.getvalue())
                facts = read_output(output)
                self.assertEqual(facts["available"], "true")
                self.assertEqual(facts["sha256"], digest(raw))
                self.assertEqual(facts["bytes"], str(len(raw)))
                self.assertTrue(Path(facts["snapshot"]).is_file())

    def test_materialize_step_environment_writes_the_cache_environment(self):
        for platform, values in CACHE_JOBS.items():
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                output, env_file = self.files(root, "materialize")
                seed = make_cache(root)
                raw = cache.create_snapshot(seed, root).read_bytes()
                downloaded = root / "intcad-sccache-snapshot" / "snapshot.tar.gz"
                downloaded.parent.mkdir()
                downloaded.write_bytes(raw)
                needs = {values["restore"]: {"outputs": {
                    "available": "true", "sha256": digest(raw), "bytes": str(len(raw)),
                }}}
                declared, environment = self.environment(
                    platform, values["build"],
                    "Materialize the local sccache cache", root, output, env_file,
                    needs=needs,
                )
                self.assert_switch_declared(declared, platform)
                wrapper = fake_wrapper(root)
                with patch.object(cache, "provision", return_value=wrapper), \
                        patch.object(cache, "_exchange_session",
                                     side_effect=AssertionError("OIDC")), \
                        patch.object(cache, "_s3_connection",
                                     side_effect=AssertionError("network")), \
                        redirect_stdout(io.StringIO()) as stdout:
                    self.assertTrue(
                        cache.materialize_from_environment(environment, platform)
                    )
                self.assertEqual(stdout.getvalue(), "")
                self.assertEqual(set(read_environment(env_file)), CLIENT_KEYS)
                self.assertEqual(read_output(output), {"enabled": "true"})
                cache_dir = Path(read_environment(env_file)["SCCACHE_DIR"])
                self.assertEqual((cache_dir / "0/0/abc").read_bytes(), b"compiled object")

    def test_package_step_environment_packs_the_local_cache(self):
        for platform, values in CACHE_JOBS.items():
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                output, env_file = self.files(root, "package")
                cache_dir = make_cache(root)
                extra = {
                    "SCCACHE_DIR": str(cache_dir),
                    "SCCACHE_CACHE_SIZE": cache.CACHE_SIZE,
                    "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
                }
                declared, environment = self.environment(
                    platform, values["build"],
                    "Package the local sccache snapshot", root, output, env_file,
                    extra=extra,
                )
                self.assert_switch_declared(declared, platform)
                with patch.object(cache, "_exchange_session",
                                  side_effect=AssertionError("OIDC")), \
                        patch.object(cache, "_s3_connection",
                                     side_effect=AssertionError("network")), \
                        redirect_stdout(io.StringIO()) as stdout:
                    self.assertTrue(
                        cache.package_from_environment(environment, platform)
                    )
                self.assertEqual(stdout.getvalue(), "")
                packed = read_output(output)
                self.assertEqual(packed["packed"], "true")
                self.assertTrue(Path(packed["path"]).is_file())

    def test_save_step_environment_reaches_oidc_and_upload(self):
        for platform, values in CACHE_JOBS.items():
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                output, env_file = self.files(root, "save")
                seed = make_cache(root)
                raw = cache.create_snapshot(seed, root).read_bytes()
                artifact = root / f"intcad-sccache-save-{platform}" / "snapshot.tar.gz"
                artifact.parent.mkdir()
                artifact.write_bytes(raw)
                declared, environment = self.environment(
                    platform, values["save"],
                    "Save the private sccache snapshot", root, output, env_file,
                    needs={values["restore"]: {"outputs": {"available": "true"}}},
                )
                self.assert_switch_declared(declared, platform)
                with patch.object(cache, "_exchange_session",
                                  return_value=CREDENTIALS) as exchange, \
                        patch.object(cache, "upload_snapshot") as upload, \
                        patch.object(cache, "_s3_connection",
                                     side_effect=AssertionError("direct network")), \
                        redirect_stdout(io.StringIO()) as stdout:
                    self.assertTrue(cache.save_from_environment(environment, platform))
                exchange.assert_called_once()
                upload.assert_called_once()
                self.assertEqual(stdout.getvalue(), "")

    def test_switch_absent_or_not_literal_true_performs_nothing(self):
        invocations = {
            "restore": (
                "restore", "Restore the private sccache snapshot", {},
            ),
            "materialize": (
                "build", "Materialize the local sccache cache", {},
            ),
            "package": (
                "build", "Package the local sccache snapshot", {},
            ),
            "save": (
                "save", "Save the private sccache snapshot", {},
            ),
        }
        for platform, values in CACHE_JOBS.items():
            for command, (job_key, step_name, extra) in invocations.items():
                for label, variables, drop in (
                    ("missing-key", {values["switch"]: "true"}, True),
                    ("undefined-variable", {}, False),
                    ("uppercase", {values["switch"]: "TRUE"}, False),
                    ("false", {values["switch"]: "false"}, False),
                    ("one", {values["switch"]: "1"}, False),
                ):
                    with self.subTest(platform=platform, command=command, value=label), \
                            tempfile.TemporaryDirectory() as temporary:
                        root = Path(temporary)
                        output, env_file = self.files(root, command)
                        setup_extra = dict(extra)
                        if command == "materialize":
                            seed = make_cache(root)
                            raw = cache.create_snapshot(seed, root).read_bytes()
                            downloaded = (
                                root / "intcad-sccache-snapshot" / "snapshot.tar.gz"
                            )
                            downloaded.parent.mkdir()
                            downloaded.write_bytes(raw)
                            needs = {values["restore"]: {"outputs": {
                                "available": "true", "sha256": digest(raw), "bytes": str(len(raw)),
                            }}}
                        elif command == "package":
                            cache_dir = make_cache(root)
                            setup_extra.update({
                                "SCCACHE_DIR": str(cache_dir),
                                "SCCACHE_CACHE_SIZE": cache.CACHE_SIZE,
                                "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
                            })
                            needs = {}
                        elif command == "save":
                            seed = make_cache(root)
                            raw = cache.create_snapshot(seed, root).read_bytes()
                            artifact = (
                                root / f"intcad-sccache-save-{platform}"
                                / "snapshot.tar.gz"
                            )
                            artifact.parent.mkdir()
                            artifact.write_bytes(raw)
                            needs = {values["restore"]: {"outputs": {"available": "true"}}}
                        else:
                            needs = {}
                        declared, environment = self.environment(
                            platform, values[job_key], step_name, root, output,
                            env_file, variables=variables, needs=needs,
                            extra=setup_extra,
                        )
                        if drop:
                            declared.pop(values["switch"], None)
                            environment.pop(values["switch"], None)
                        with patch.object(cache, "_exchange_session",
                                          side_effect=AssertionError("OIDC")), \
                                patch.object(cache, "_s3_connection",
                                             side_effect=AssertionError("network")), \
                                patch.object(cache, "download_snapshot",
                                             side_effect=AssertionError("network")), \
                                patch.object(cache, "upload_snapshot",
                                             side_effect=AssertionError("network")), \
                                patch.object(cache, "provision",
                                             side_effect=AssertionError("provision")), \
                                patch.object(cache, "extract_snapshot_file",
                                             side_effect=AssertionError("extract")), \
                                patch.object(cache, "create_snapshot",
                                             side_effect=AssertionError("package")), \
                                redirect_stdout(io.StringIO()) as stdout:
                            result = getattr(
                                cache, f"{command}_from_environment",
                            )(environment, platform)
                        self.assertFalse(result)
                        self.assertEqual(stdout.getvalue(), "")
                        self.assertEqual(output.read_text(encoding="utf-8"), "")
                        self.assertEqual(env_file.read_text(encoding="utf-8"), "")


class ControllerAllowlistTests(unittest.TestCase):
    def test_native_child_environment_forwards_only_local_cache_variables(self):
        with tempfile.TemporaryDirectory() as temporary, patch.dict(os.environ, {
            "RUSTC_WRAPPER": "/cache/sccache", "SCCACHE_DIR": "/cache/data",
            "SCCACHE_CACHE_SIZE": "2G", "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
            "SCCACHE_SERVER_UDS": "/cache/sccache.sock", "SCCACHE_BUCKET": "bucket",
            "AWS_SECRET_ACCESS_KEY": "secret", "AWS_SESSION_TOKEN": "session",
            "GH_TOKEN": "token",
        }, clear=False):
            env = native.child_environment(Path(temporary))
            self.assertEqual(
                {key: env[key] for key in CLIENT_KEYS if key in env},
                {"RUSTC_WRAPPER": "/cache/sccache", "SCCACHE_DIR": "/cache/data",
                 "SCCACHE_CACHE_SIZE": "2G", "SCCACHE_IGNORE_SERVER_IO_ERROR": "1"},
            )
            self.assertFalse(set(env) & (AWS_KEYS - CLIENT_KEYS))
            self.assertNotIn("GH_TOKEN", env)

    def test_run_controller_uses_a_sandbox_local_socket_without_a_host_mount(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            runner_temp = root / "runner-temp"
            runner_temp.mkdir()
            wrapper = runner_temp / "intcad-sccache-bin" / "sccache"
            wrapper.parent.mkdir()
            wrapper.write_text("#!/bin/sh\necho sccache 0.18.0\n")
            wrapper.chmod(0o700)
            cache_dir = runner_temp / "cache"
            cache_dir.mkdir(mode=0o700)
            (cache_dir / "0").mkdir()
            environ = {
                "RUNNER_TEMP": str(runner_temp), "RUSTC_WRAPPER": str(wrapper),
                "SCCACHE_DIR": str(cache_dir), "SCCACHE_CACHE_SIZE": "2G",
                "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
                "SCCACHE_BUCKET": "bucket", "AWS_SECRET_ACCESS_KEY": "secret",
            }
            self.assertEqual(
                build.cache_environment(environ),
                {"RUSTC_WRAPPER": str(wrapper), "SCCACHE_DIR": str(cache_dir),
                 "SCCACHE_CACHE_SIZE": "2G", "SCCACHE_IGNORE_SERVER_IO_ERROR": "1"},
            )
            scratch = root / "scratch"
            scratch.mkdir()
            (scratch / "cache").mkdir()
            prepared = build.prepare_sandbox_cache(scratch, environ=environ)
            self.assertIsNotNone(prepared)
            self.assertEqual(prepared["env"], {
                "RUSTC_WRAPPER": "/sccache-bin/sccache",
                "SCCACHE_DIR": "/cargo/sccache",
                "SCCACHE_CACHE_SIZE": "2G",
                "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
                # The sccache socket lives in the sandbox's own /tmp tmpfs; no
                # host socket path is passed or bind-mounted.
                "SCCACHE_SERVER_UDS": "/tmp/intcad-sccache.sock",
            })
            self.assertTrue(prepared["env"]["SCCACHE_SERVER_UDS"].startswith("/tmp/"))
            self.assertFalse(
                set(prepared["env"]) & (AWS_KEYS - CLIENT_KEYS - {"SCCACHE_SERVER_UDS"})
            )
            self.assertEqual(prepared["writable"], {cache_dir: "/cargo/sccache"})
            self.assertNotIn("sccache.sock", str(prepared["readonly"]))
            self.assertNotIn("sccache.sock", str(prepared["writable"]))
            for host_path in (*prepared["readonly"], *prepared["writable"]):
                self.assertNotEqual(Path(host_path).name, "sccache.sock")
            self.assertEqual(stat.S_IMODE((scratch / "sccache-bin/sccache").stat().st_mode), 0o555)

    def test_sandbox_preparation_fails_closed_without_a_valid_local_cache(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            runner_temp = root / "runner-temp"
            runner_temp.mkdir()
            wrapper = runner_temp / "sccache"
            wrapper.write_text("#!/bin/sh\necho sccache 0.18.1\n")
            wrapper.chmod(0o700)
            scratch = root / "scratch"
            scratch.mkdir()
            (scratch / "cache").mkdir()
            for environ in (
                {"RUNNER_TEMP": str(runner_temp), "RUSTC_WRAPPER": str(wrapper),
                 "SCCACHE_DIR": str(runner_temp / "cache"), "SCCACHE_CACHE_SIZE": "2G",
                 "SCCACHE_IGNORE_SERVER_IO_ERROR": "1"},
                {"RUNNER_TEMP": str(runner_temp), "RUSTC_WRAPPER": str(wrapper),
                 "SCCACHE_DIR": str(root / "outside"), "SCCACHE_CACHE_SIZE": "2G",
                 "SCCACHE_IGNORE_SERVER_IO_ERROR": "1"},
            ):
                (runner_temp / "cache").mkdir(exist_ok=True)
                (root / "outside").mkdir(exist_ok=True)
                with self.subTest(environ=environ), \
                        redirect_stdout(io.StringIO()):
                    self.assertIsNone(build.prepare_sandbox_cache(scratch, environ=environ))


class SandboxBuildCacheTests(unittest.TestCase):
    def run_build(self, probe_fails=False):
        from contextlib import nullcontext

        class FakeSandbox:
            def __init__(self, release):
                self.release = release
                self.calls = []

            def run(self, phase, argv, **kwargs):
                self.calls.append((phase, argv, kwargs))
                if phase == "sccache wrapper probe":
                    if probe_fails:
                        raise build.policy.PolicyError("probe failed")
                    return b"sccache 0.18.0"
                if phase == "desktop build":
                    self.release.mkdir(parents=True)
                    for name in build.policy.BINARIES:
                        (self.release / name).write_bytes(b"trusted fixture")
                if phase == "cargo metadata":
                    return b'{"version": "1"}'
                return b"{}"

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            candidate = root / "candidate"
            candidate.mkdir()
            scratch = root / "scratch"
            scratch.mkdir()
            out = root / "out"
            sandbox = FakeSandbox(scratch / f"target/{build.TARGET}/release")
            context = {
                "env": {
                    "RUSTC_WRAPPER": "/sccache-bin/sccache",
                    "SCCACHE_DIR": "/cargo/sccache",
                    "SCCACHE_CACHE_SIZE": "2G",
                    "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
                    "SCCACHE_SERVER_UDS": "/tmp/intcad-sccache.sock",
                },
                "readonly": {root / "wrapper": "/sccache-bin/sccache"},
                "writable": {root / "restored": "/cargo/sccache"},
            }
            with patch.object(build.policy, "resolved_engine", return_value="test-engine"), \
                    patch.object(build, "dependency_proxy", return_value=nullcontext()), \
                    patch.object(build, "prepare_sandbox_cache", return_value=context), \
                    patch.object(build, "binary_evidence", return_value={}), \
                    patch.object(build, "test_native_save", return_value=[]):
                build.build_and_test(sandbox, candidate, root / "toolchain", scratch, out)
            return sandbox

    def test_cache_environment_reaches_only_the_probe_and_release_build(self):
        sandbox = self.run_build()
        calls = {phase: (argv, kwargs) for phase, argv, kwargs in sandbox.calls}
        for phase in ("dependency fetch", "cargo metadata"):
            with self.subTest(phase=phase):
                self.assertFalse(set(calls[phase][1]["env"]) & CLIENT_KEYS)
        for phase, (_, kwargs) in calls.items():
            with self.subTest(phase=phase):
                self.assertFalse(
                    set(kwargs.get("env", {}))
                    & (AWS_KEYS - CLIENT_KEYS - {"SCCACHE_SERVER_UDS"})
                )
        build_env = calls["desktop build"][1]["env"]
        self.assertEqual(build_env["RUSTC_WRAPPER"], "/sccache-bin/sccache")
        self.assertEqual(build_env["SCCACHE_DIR"], "/cargo/sccache")
        self.assertEqual(build_env["SCCACHE_SERVER_UDS"], "/tmp/intcad-sccache.sock")
        self.assertTrue(build_env["SCCACHE_SERVER_UDS"].startswith("/tmp/"))
        self.assertNotIn("SCCACHE_SERVER_UDS", calls["dependency fetch"][1]["env"])
        self.assertNotIn("SCCACHE_SERVER_UDS", calls["cargo metadata"][1]["env"])
        for path in (*calls["desktop build"][1]["readonly"], *calls["desktop build"][1]["writable"]):
            self.assertNotEqual(Path(path).name, "sccache.sock")
        self.assertNotIn("env", calls["sccache wrapper probe"][1])
        self.assertEqual(calls["sccache wrapper probe"][0], ["/sccache-bin/sccache", "--version"])
        self.assertNotIn("SCCACHE_NO_DAEMON", calls["desktop build"][1]["env"])
        self.assertIn("/cargo/sccache", calls["desktop build"][1]["writable"].values())
        self.assertNotIn("/cargo/sccache", calls["dependency fetch"][1].get("writable", {}).values())

    def test_failed_probe_runs_the_build_without_any_cache_environment(self):
        sandbox = self.run_build(probe_fails=True)
        calls = {phase: (argv, kwargs) for phase, argv, kwargs in sandbox.calls}
        self.assertFalse(set(calls["desktop build"][1]["env"]) & CLIENT_KEYS)
        self.assertEqual(
            {phase for phase, _, _ in sandbox.calls},
            {"dependency fetch", "cargo metadata", "sccache wrapper probe", "desktop build"},
        )


def workflow_scalar(value):
    if value.startswith("'"):
        if len(value) < 2 or not value.endswith("'"):
            raise AssertionError(f"unterminated YAML scalar: {value!r}")
        return value[1:-1].replace("''", "'")
    if value.startswith('"'):
        if len(value) < 2 or not value.endswith('"'):
            raise AssertionError(f"unterminated YAML scalar: {value!r}")
        return json.loads(value)
    return value


def workflow_environment(block, indent):
    """Parse one literal ``env:`` mapping at the given indentation."""
    lines = block.splitlines()
    marker = f"{indent}env:"
    for index, line in enumerate(lines):
        if line == marker:
            break
    else:
        return {}
    prefix = indent + "  "
    values = {}
    for line in lines[index + 1:]:
        if not line.startswith(prefix):
            break
        content = line.strip()
        if not content or content.startswith("#"):
            continue
        key, separator, value = content.partition(":")
        if not separator or not key.strip():
            raise AssertionError(f"invalid env entry: {line!r}")
        values[key.strip()] = workflow_scalar(value.strip())
    return values


def workflow_resolve_environment(values, *, variables, needs, runner_temp):
    """Resolve the GitHub expressions used by the cache helper step env."""
    expressions = re.compile(r"\$\{\{\s*(.*?)\s*\}\}")
    outputs = re.compile(
        r"needs\.([A-Za-z0-9_]+)\.outputs\.([A-Za-z0-9_-]+)",
    )

    def replace(match):
        expression = match.group(1).strip()
        if expression.startswith("vars."):
            return variables.get(expression.split(".", 1)[1], "")
        if expression == "runner.temp":
            return str(runner_temp)
        output = outputs.fullmatch(expression)
        if output is not None:
            return needs[output.group(1)]["outputs"][output.group(2)]
        raise AssertionError(f"unsupported workflow expression: {expression}")

    return {
        key: expressions.sub(replace, value) for key, value in values.items()
    }


def workflow_job(text, name):
    start = text.index(f"\n  {name}:\n")
    match = re.search(r"\n  [a-z][a-z0-9_]*:\n", text[start + 1:])
    end = start + 1 + match.start() if match else len(text)
    return text[start:end]


def workflow_job_timeout(job):
    match = re.search(r"^    timeout-minutes: ([0-9]+)$", job, flags=re.M)
    if match is None:
        raise AssertionError("job has no integer timeout-minutes")
    return int(match.group(1))


def workflow_step_timeout(step):
    match = re.search(r"^        timeout-minutes: ([0-9]+)$", step, flags=re.M)
    if match is None:
        raise AssertionError("step has no integer timeout-minutes")
    return int(match.group(1))


def workflow_step(job, name):
    marker = job.index(f"name: {name}")
    start = job.rfind("\n      -", 0, marker)
    if start == -1:
        raise AssertionError(f"missing step {name}")
    end = job.find("\n      - ", marker)
    return job[start:end if end != -1 else len(job)]


if __name__ == "__main__":
    unittest.main()
