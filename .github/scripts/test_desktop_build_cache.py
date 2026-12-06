"""Offline tests for the private local sccache snapshot lifecycle."""

from __future__ import annotations

import base64
from contextlib import nullcontext, redirect_stdout
import hashlib
import io
import json
import os
from pathlib import Path
import re
import stat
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
    return f"{encode({'alg': 'none'})}.{encode(claims)}.{encode("signature")}"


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


FAKE_AWS = """#!{python}
import base64
import json
import os
import sys
from pathlib import Path

log = Path({log!r})
Path({pidlog!r}).write_text(str(os.getpid()))
payload = base64.b64decode({payload!r})
mode = {mode!r}
args = sys.argv[1:]
log.write_text("\\n".join(args) + "\\n" + json.dumps(sorted(os.environ.items())))
if mode == "get":
    destination = Path(args[-1])
    destination.write_bytes(payload)
    print(json.dumps({{"ContentLength": len(payload), "ContentRange": {content_range!r}}}))
elif mode == "put":
    body = Path(args[args.index("--body") + 1]).read_bytes()
    if not body:
        raise SystemExit(3)
    print(json.dumps({{"ETag": "\\"synthetic\\""}}))
else:
    raise SystemExit(4)
"""


def fake_aws(root, *, mode, payload=b"", content_range=""):
    log = root / f"aws-{mode}.log"
    pidlog = root / f"aws-{mode}.pid"
    script = root / f"aws-{mode}"
    write_executable(script, FAKE_AWS.format(
        python=sys.executable, log=str(log), pidlog=str(pidlog),
        payload=base64.b64encode(payload).decode(),
        mode=mode, content_range=content_range,
    ))
    return script, log


def make_cache(root):
    cache_dir = Path(root) / "cache"
    cache_dir.mkdir(mode=0o700)
    (cache_dir / "0" / "0").mkdir(parents=True)
    (cache_dir / "0" / "0" / "abc").write_bytes(b"compiled object")
    (cache_dir / "meta").write_bytes(b"metadata")
    return cache_dir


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


class FakeAwsTests(unittest.TestCase):
    def restore_environment(self, root, platform="linux-x64", **extra):
        env_file = root / "env"
        output = root / "output"
        env_file.write_text("")
        output.write_text("")
        environ = {
            "RUNNER_TEMP": str(root),
            "GITHUB_ENV": str(env_file),
            "GITHUB_OUTPUT": str(output),
            cache.SWITCHES[platform]: "true",
        }
        environ.update(extra)
        return env_file, output, environ

    def test_restore_downloads_extracts_and_writes_only_client_variables(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            snapshot = cache.create_snapshot(source, root)
            raw = snapshot.read_bytes()
            aws, log = fake_aws(
                root, mode="get", payload=raw,
                content_range=f"bytes 0-{len(raw) - 1}/{len(raw)}",
            )
            wrapper = root / "wrapper"
            wrapper.write_text("#!/bin/sh\necho sccache 0.18.0\n")
            wrapper.chmod(0o700)
            env_file, output, environ = self.restore_environment(root)
            stdout = io.StringIO()
            with patch.object(cache, "AWS_CLI", str(aws)), \
                    patch.object(cache, "provision", return_value=wrapper), \
                    patch.object(cache, "_exchange_session", return_value={
                        "AWS_ACCESS_KEY_ID": "temporary-access",
                        "AWS_SECRET_ACCESS_KEY": "temporary-secret",
                        "AWS_SESSION_TOKEN": "temporary-session",
                    }), redirect_stdout(stdout):
                self.assertTrue(cache.restore_from_environment(environ, "linux-x64"))
            self.assertNotIn("FALLBACK", stdout.getvalue())
            written = dict(line.split("=", 1) for line in env_file.read_text().splitlines())
            self.assertEqual(set(written), CLIENT_KEYS)
            self.assertFalse(set(written) & AWS_KEYS)
            self.assertNotIn("temporary", env_file.read_text())
            self.assertEqual(Path(written["SCCACHE_DIR"], "0/0/abc").read_bytes(),
                             b"compiled object")
            self.assertIn("enabled=true", output.read_text())
            self.assertFalse((root / "snapshot.tar.gz").exists())
            log_text = log.read_text()
            self.assertIn("s3api", log_text)
            self.assertIn("get-object", log_text)
            self.assertNotIn("temporary-secret", env_file.read_text())
            self.assertIn("temporary-secret", log_text)
            self.assertNotIn("GITHUB_ENV", log_text.split("\n", 1)[1])
            self.assertNotIn("ACTIONS_ID_TOKEN_REQUEST_TOKEN", log_text.split("\n", 1)[1])
            # The only credential-bearing child has exited; no daemon or
            # background process can keep the temporary session alive.
            child = int((root / "aws-get.pid").read_text())
            with self.assertRaises(ProcessLookupError):
                os.kill(child, 0)

    def test_restore_failure_keeps_an_empty_local_cache(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            wrapper = root / "wrapper"
            wrapper.write_text("#!/bin/sh\necho sccache 0.18.0\n")
            wrapper.chmod(0o700)
            env_file, output, environ = self.restore_environment(root)
            stdout = io.StringIO()
            with patch.object(cache, "provision", return_value=wrapper), \
                    patch.object(cache, "_exchange_session",
                                 side_effect=cache.CacheError("no session")), \
                    redirect_stdout(stdout):
                self.assertTrue(cache.restore_from_environment(environ, "linux-x64"))
            self.assertEqual(stdout.getvalue().strip(), cache.SNAPSHOT_FALLBACK_LINE)
            written = dict(line.split("=", 1) for line in env_file.read_text().splitlines())
            self.assertEqual(set(written), CLIENT_KEYS)
            self.assertEqual(list(Path(written["SCCACHE_DIR"]).iterdir()), [])
            self.assertIn("enabled=true", output.read_text())

    def test_restore_provisioning_failure_exposes_no_wrapper(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            env_file, output, environ = self.restore_environment(root)
            stdout = io.StringIO()
            with patch.object(cache, "provision", side_effect=cache.CacheError("provision")), \
                    patch.object(cache, "_exchange_session",
                                 side_effect=AssertionError("must not assume")), \
                    redirect_stdout(stdout):
                self.assertFalse(cache.restore_from_environment(environ, "linux-x64"))
            self.assertEqual(stdout.getvalue().strip(), cache.FALLBACK_LINE)
            self.assertEqual(env_file.read_text(), "")
            self.assertIn("enabled=false", output.read_text())

    def test_oversize_truncated_and_mismatched_downloads_are_refused(self):
        cases = (
            ("oversize", b"x" * 16, "bytes 0-15/999999999999", 8, None),
            ("truncated", b"x" * 8, "bytes 0-15/16", None, None),
            ("missing-length", b"x" * 8, "", None, None),
        )
        for label, payload, content_range, snapshot_cap, _unused in cases:
            with self.subTest(label=label), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                aws, _ = fake_aws(
                    root, mode="get", payload=payload, content_range=content_range,
                )
                destination = root / "snapshot.tar.gz"
                credentials = {
                    "AWS_ACCESS_KEY_ID": "a", "AWS_SECRET_ACCESS_KEY": "b",
                    "AWS_SESSION_TOKEN": "c",
                }
                patches = [patch.object(cache, "AWS_CLI", str(aws))]
                if snapshot_cap is not None:
                    patches.append(patch.object(cache, "MAX_SNAPSHOT_BYTES", snapshot_cap))
                tail = patches[1] if len(patches) > 1 else nullcontext()
                with self.assertRaises(cache.CacheError), patches[0], tail:
                    cache.download_snapshot("linux-x64", destination, credentials)
                self.assertFalse(destination.exists())

    def test_save_uploads_one_bounded_snapshot_after_build(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            snapshot_bytes = cache.create_snapshot(source, root).read_bytes()
            aws, log = fake_aws(root, mode="put", payload=snapshot_bytes)
            wrapper = root / "wrapper"
            wrapper.write_text("#!/bin/sh\necho sccache 0.18.0\n")
            wrapper.chmod(0o700)
            env_file, output, environ = self.restore_environment(root)
            environ.update({
                "RUSTC_WRAPPER": str(wrapper),
                "SCCACHE_DIR": str(source),
                "SCCACHE_CACHE_SIZE": cache.CACHE_SIZE,
                "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
            })
            with patch.object(cache, "AWS_CLI", str(aws)), \
                    patch.object(cache, "_exchange_session", return_value={
                        "AWS_ACCESS_KEY_ID": "temporary-access",
                        "AWS_SECRET_ACCESS_KEY": "temporary-secret",
                        "AWS_SESSION_TOKEN": "temporary-session",
                    }):
                self.assertTrue(cache.save_from_environment(environ, "linux-x64"))
            log_text = log.read_text()
            self.assertIn("put-object", log_text)
            self.assertIn("--server-side-encryption", log_text)
            self.assertNotIn("list-objects", log_text)
            self.assertNotIn("head-object", log_text)
            self.assertNotIn("delete-object", log_text)
            self.assertIn("temporary-secret", log_text)
            self.assertEqual(env_file.read_text(), "")

    def test_save_failure_is_a_fixed_line(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = make_cache(root)
            wrapper = root / "wrapper"
            wrapper.write_text("#!/bin/sh\necho sccache 0.18.0\n")
            wrapper.chmod(0o700)
            _, _, environ = self.restore_environment(root)
            environ.update({
                "RUSTC_WRAPPER": str(wrapper),
                "SCCACHE_DIR": str(source),
                "SCCACHE_CACHE_SIZE": cache.CACHE_SIZE,
                "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
            })
            stdout = io.StringIO()
            with patch.object(cache, "_exchange_session",
                              side_effect=cache.CacheError("no session")), \
                    redirect_stdout(stdout):
                self.assertFalse(cache.save_from_environment(environ, "linux-x64"))
            self.assertEqual(stdout.getvalue().strip(), cache.SAVE_FALLBACK_LINE)


class DefaultOffTests(unittest.TestCase):
    def test_switches_are_literal_true_only(self):
        for platform, switch in cache.SWITCHES.items():
            with self.subTest(platform=platform):
                self.assertEqual(switch, {
                    "linux-x64": "INTCAD_DESKTOP_CACHE_LINUX",
                    "windows-x64": "INTCAD_DESKTOP_CACHE_WINDOWS",
                    "macos-arm64": "INTCAD_DESKTOP_CACHE_MACOS",
                }[platform])
                with patch.object(cache, "provision", side_effect=AssertionError("cloud")), \
                        patch.object(cache, "_exchange_session",
                                     side_effect=AssertionError("oidc")), \
                        patch.object(cache, "AWS_CLI",
                                     side_effect=AssertionError("aws")):
                    self.assertFalse(cache.restore_from_environment({}, platform))
                    self.assertFalse(cache.save_from_environment({}, platform))

    def test_workflow_gates_cloud_steps_and_keeps_them_out_of_the_build(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        for platform, switch, job_name, build_step in (
            ("linux", "INTCAD_DESKTOP_CACHE_LINUX", "build",
             "Build and verify the exact staged Desktop and CLI"),
            ("windows", "INTCAD_DESKTOP_CACHE_WINDOWS", "windows",
             "Compile, link, and smoke both native release binaries"),
            ("macos", "INTCAD_DESKTOP_CACHE_MACOS", "macos",
             "Compile, link, and smoke both native release binaries"),
        ):
            with self.subTest(platform=platform):
                job = workflow_job(text, job_name)
                restore = workflow_step(job, "Restore the private sccache snapshot")
                save = workflow_step(job, "Save the private sccache snapshot")
                try:
                    build = workflow_step(job, build_step)
                except (AssertionError, ValueError):
                    self.assertIn("- *native-build", job)
                    build = workflow_step(workflow_job(text, "windows"), build_step)
                self.assertIn(f"if: vars.{switch} == 'true'", restore)
                self.assertIn(f"vars.{switch} == 'true'", save)
                self.assertIn("desktop_build_cache.py restore", restore)
                self.assertIn("desktop_build_cache.py save", save)
                self.assertIn("steps.build.outcome == 'success'", save)
                self.assertIn("steps.cache_restore.outputs.enabled == 'true'", save)
                self.assertIn(f"{switch}: ${{{{ vars.{switch} }}}}", restore)
                self.assertIn(f"{switch}: ${{{{ vars.{switch} }}}}", save)
                self.assertIn("continue-on-error: true", restore)
                self.assertIn("continue-on-error: true", save)
                self.assertRegex(restore, r"\n        timeout-minutes: [1-9][0-9]*\n")
                self.assertRegex(save, r"\n        timeout-minutes: [1-9][0-9]*\n")
                for forbidden in ("AWS_", "SCCACHE_", "RUSTC_WRAPPER",
                                  "ACTIONS_ID_TOKEN", "id-token"):
                    self.assertNotIn(forbidden, build)

    def test_cache_save_runs_after_artifact_upload(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        for job_name, upload_name in (
            ("build", "Upload only the private Jammy upload receipt"),
            ("windows", "Upload only the private native scope receipt"),
            ("macos", "Upload only the private native scope receipt"),
        ):
            with self.subTest(job=job_name):
                job = workflow_job(text, job_name)
                upload = job.index(upload_name) if upload_name in job else job.index("- *native-receipt")
                self.assertLess(
                    upload,
                    job.index("name: Save the private sccache snapshot"),
                )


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


class FallbackWorkflowTests(unittest.TestCase):
    def test_no_start_server_stats_or_socket_architecture_remains(self):
        helper = (HERE / "desktop_build_cache.py").read_text(encoding="utf-8")
        for forbidden in ("--start-server", "--stop-server", "--show-stats",
                          "SCCACHE_SERVER_UDS", "SCCACHE_SERVER_PORT",
                          "SCCACHE_CLIENT_SIDE", "sccache.sock", "socket.socket",
                          "Popen", "fork("):
            self.assertNotIn(forbidden, helper)
        workflow = WORKFLOW.read_text(encoding="utf-8")
        for forbidden in ("--start-server", "--show-stats", "SCCACHE_SERVER",
                          "SCCACHE_CLIENT_SIDE", "desktop_build_cache.py start",
                          "desktop_build_cache.py report"):
            self.assertNotIn(forbidden, workflow)

    def test_workflow_keeps_artifacts_permissions_and_verification_gates(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        self.assertNotIn("actions/cache", text)
        self.assertNotIn("SCCACHE_S3", text)
        self.assertNotIn("client-private/", text)
        self.assertEqual(text.count("control/.github/scripts/desktop_build_run.py"), 1)
        for name in (
            "intcad-desktop-build-jammy-x86_64",
            "intcad-desktop-build-jammy-x86_64-upload-receipt",
            "intcad-desktop-native-${{ env.INTCAD_NATIVE_LABEL }}",
        ):
            self.assertEqual(text.count(f"          name: {name}\n"), 1)
        self.assertEqual(text.count("retention-days: 7"), 5)
        for job_name in ("build", "windows", "macos"):
            job = workflow_job(text, job_name)
            self.assertIn("permissions:\n      contents: read\n      id-token: write", job)
        for job_name in ("admit", "release_admission", "linux_build_payload",
                         "linux_tar_policy", "linux_tar_input", "linux_tar"):
            self.assertNotIn("id-token: write", workflow_job(text, job_name))

    def test_helper_keeps_one_snapshot_object_and_no_listing_or_head(self):
        helper = (HERE / "desktop_build_cache.py").read_text(encoding="utf-8")
        for forbidden in ("actions/cache", "boto", "ListBucket", "list_objects",
                          "list-objects", "head-object", "delete-object",
                          "shared/", "SSE-KMS", "aws:kms"):
            self.assertNotIn(forbidden, helper)
        self.assertEqual(helper.count("SNAPSHOT_ROOT = "), 1)
        self.assertIn('SNAPSHOTS = {', helper)
        self.assertIn('snapshot.tar.gz', helper)


def workflow_job(text, name):
    start = text.index(f"\n  {name}:\n")
    match = re.search(r"\n  [a-z_]+:\n", text[start + 1:])
    end = start + 1 + match.start() if match else len(text)
    return text[start:end]


def workflow_step(job, name):
    marker = job.index(f"name: {name}")
    start = job.rfind("\n      -", 0, marker)
    if start == -1:
        raise AssertionError(f"missing step {name}")
    end = job.find("\n      - ", marker)
    return job[start:end if end != -1 else len(job)]


if __name__ == "__main__":
    unittest.main()
