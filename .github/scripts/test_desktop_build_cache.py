"""Offline tests for the pinned, credential-isolated sccache S3 wiring."""

from __future__ import annotations

import hashlib
import io
import json
import os
from pathlib import Path
import re
import socket
import stat
import subprocess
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
CLIENT_KEYS = {
    "RUSTC_WRAPPER", "SCCACHE_SERVER_UDS", "SCCACHE_SERVER_PORT", "SCCACHE_IDLE_TIMEOUT",
    "SCCACHE_CLIENT_SIDE",
}
AWS_KEYS = {
    "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN", "AWS_REGION",
    "AWS_DEFAULT_REGION", "SCCACHE_BUCKET", "SCCACHE_REGION", "SCCACHE_S3_KEY_PREFIX",
    "SCCACHE_S3_USE_SSL", "SCCACHE_S3_RW_MODE",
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
            elif kind == "dir":
                info.type = tarfile.DIRTYPE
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


class ProvisioningTests(unittest.TestCase):
    def test_platform_assets_prefixes_and_client_keys_are_exact(self):
        self.assertEqual(set(cache.PREFIXES), set(PLATFORMS))
        self.assertEqual(cache.PREFIXES, PREFIXES)
        self.assertEqual(tuple(cache.CLIENT_KEYS), (
            "RUSTC_WRAPPER", "SCCACHE_SERVER_UDS", "SCCACHE_SERVER_PORT",
            "SCCACHE_IDLE_TIMEOUT", "SCCACHE_CLIENT_SIDE",
        ))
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
        for platform, (url, sha, member) in expected.items():
            with self.subTest(platform=platform):
                asset = cache.ASSETS[platform]
                self.assertEqual((asset.url, asset.archive_sha256, asset.member), (url, sha, member))

    def test_digest_is_verified_before_any_archive_parsing(self):
        raw = tar_archive([(cache.ASSETS["linux-x64"].member, b"payload", "file")])
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "binary"
            with patch.object(cache.tarfile, "open", side_effect=AssertionError("parsed too early")):
                with self.assertRaises(cache.CacheError):
                    cache.provision_archive(raw, root, "linux-x64", archive_sha256="0" * 64)
            self.assertFalse(root.exists())

    def test_substituted_traversal_symlink_extra_and_duplicate_members_are_refused(self):
        expected = cache.ASSETS["linux-x64"].member
        cases = {
            "substituted": [(expected + ".other", b"payload", "file")],
            "traversal": [("../" + expected, b"payload", "file")],
            "absolute": [("/tmp/" + expected, b"payload", "file")],
            "symlink": [(expected, b"", "symlink")],
            "directory": [(expected, b"", "dir")],
            "extra": [(expected, b"payload", "file"), (expected + ".extra", b"extra", "file")],
            "duplicate": [(expected, b"payload", "file"), (expected, b"payload", "file")],
        }
        for label, members in cases.items():
            raw = tar_archive(members)
            with self.subTest(label=label), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary) / "binary"
                with self.assertRaises(cache.CacheError):
                    cache.provision_archive(
                        raw, root, "linux-x64", archive_sha256=digest(raw), version_probe=lambda _: None,
                    )
                self.assertFalse(root.exists())

    def test_windows_zip_refuses_extra_symlink_and_traversal_members(self):
        expected = cache.ASSETS["windows-x64"].member
        cases = {
            "extra": [(expected, b"payload", 0o100644), (expected + ".extra", b"x", 0o100644)],
            "symlink": [(expected, b"sccache.exe", 0o120777)],
            "traversal": [("../" + expected, b"payload", 0o100644)],
            "duplicate": [(expected, b"a", 0o100644), (expected, b"b", 0o100644)],
        }
        for label, members in cases.items():
            raw = zip_archive(members)
            with self.subTest(label=label), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary) / "binary"
                with self.assertRaises(cache.CacheError):
                    cache.provision_archive(
                        raw, root, "windows-x64", archive_sha256=digest(raw), version_probe=lambda _: None,
                    )
                self.assertFalse(root.exists())

    def test_windows_zip_extracts_the_exact_member(self):
        expected = cache.ASSETS["windows-x64"].member
        payload = b"MZ synthetic sccache image"
        raw = zip_archive([(expected, payload, 0o100755)])
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "binary"
            path = cache.provision_archive(
                raw, root, "windows-x64", archive_sha256=digest(raw),
                version_probe=lambda _: None,
            )
            self.assertEqual(path.name, "sccache.exe")
            self.assertEqual(path.read_bytes(), payload)
            if os.name == "posix":
                self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o700)

    def test_wrong_platform_asset_is_refused(self):
        raw = tar_archive([(cache.ASSETS["linux-x64"].member, b"payload", "file")])
        with tempfile.TemporaryDirectory() as temporary:
            with self.assertRaises(cache.CacheError):
                cache.provision_archive(
                    raw, Path(temporary) / "binary", "macos-arm64",
                    archive_sha256=digest(raw), version_probe=lambda _: None,
                )

    @unittest.skipIf(os.name == "nt", "POSIX executable fixture")
    def test_version_is_required_and_a_bad_binary_is_removed(self):
        member = cache.ASSETS["linux-x64"].member
        for script, accepted in ((version_script(), True), (version_script("sccache 0.18.1"), False),
                                 (version_script(status=9), False)):
            raw = tar_archive([(member, script, "file")])
            with self.subTest(accepted=accepted), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary) / "binary"
                if accepted:
                    path = cache.provision_archive(
                        raw, root, "linux-x64", archive_sha256=digest(raw),
                    )
                    self.assertEqual(path.read_bytes(), script)
                    self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o700)
                else:
                    with self.assertRaises(cache.CacheError):
                        cache.provision_archive(
                            raw, root, "linux-x64", archive_sha256=digest(raw),
                        )
                    self.assertFalse(root.exists())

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


class EnvironmentSplitTests(unittest.TestCase):
    def test_server_receives_credentials_but_client_environment_does_not(self):
        credentials = {
            "AWS_ACCESS_KEY_ID": "temporary-access",
            "AWS_SECRET_ACCESS_KEY": "temporary-secret",
            "AWS_SESSION_TOKEN": "temporary-session",
        }
        runtime = Path("/tmp/intcad-cache-runtime")
        wrapper = Path("/tmp/intcad-cache-bin/sccache")
        for platform in PLATFORMS:
            with self.subTest(platform=platform):
                server = cache.server_environment(platform, credentials, wrapper, runtime)
                client = cache.client_environment(platform, wrapper, runtime)
                self.assertEqual(server["SCCACHE_BUCKET"], cache.BUCKET)
                self.assertEqual(server["SCCACHE_REGION"], cache.REGION)
                self.assertEqual(server["SCCACHE_S3_USE_SSL"], "true")
                self.assertEqual(server["SCCACHE_S3_KEY_PREFIX"], PREFIXES[platform])
                self.assertEqual(server["SCCACHE_IDLE_TIMEOUT"], "0")
                self.assertEqual(server["SCCACHE_CACHE_SIZE"], "2G")
                self.assertTrue(set(credentials) <= set(server))
                self.assertFalse(set(client) & AWS_KEYS)
                self.assertEqual(client["RUSTC_WRAPPER"], str(wrapper))
                self.assertEqual(client["SCCACHE_IDLE_TIMEOUT"], "0")
                self.assertEqual(client["SCCACHE_CLIENT_SIDE"], "1")
                location = "SCCACHE_SERVER_PORT" if platform == "windows-x64" else "SCCACHE_SERVER_UDS"
                self.assertIn(location, client)
                self.assertEqual(set(client) & CLIENT_KEYS, {
                    "RUSTC_WRAPPER", "SCCACHE_IDLE_TIMEOUT", "SCCACHE_CLIENT_SIDE", location,
                })
        linux = cache.client_environment("linux-x64", wrapper, runtime)
        windows = cache.client_environment("windows-x64", wrapper, runtime)
        self.assertEqual(linux["SCCACHE_SERVER_UDS"], str(runtime / "sccache.sock"))
        self.assertEqual(windows["SCCACHE_SERVER_PORT"], "4226")


    def test_stats_subprocess_never_inherits_ambient_aws_or_oidc_state(self):
        result = subprocess.CompletedProcess([], 0, stdout=b'{"stats": {}}', stderr=b"")
        with patch.dict(os.environ, {
            "AWS_SECRET_ACCESS_KEY": "ambient-secret", "AWS_SESSION_TOKEN": "ambient-session",
            "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "ambient-oidc",
        }, clear=False), patch.object(cache.subprocess, "run", return_value=result) as run:
            self.assertEqual(cache._stats_payload({
                "RUSTC_WRAPPER": "/cache/sccache", "SCCACHE_SERVER_UDS": "/cache/s.sock",
            }), {"stats": {}})
        passed = run.call_args.kwargs["env"]
        self.assertFalse(set(passed) & (AWS_KEYS | {"ACTIONS_ID_TOKEN_REQUEST_TOKEN"}))


class WorkflowWiringTests(unittest.TestCase):
    def setUp(self):
        self.text = WORKFLOW.read_text(encoding="utf-8")

    def job(self, name):
        start = self.text.index(f"\n  {name}:\n")
        match = re.search(r"\n  [a-z_]+:\n", self.text[start + 1:])
        end = start + 1 + match.start() if match else len(self.text)
        return self.text[start:end]

    def step(self, job, name):
        if name.startswith("*"):
            marker = job.index(f"- {name}")
            start = marker
            end = job.find("\n      - ", marker + 1)
            return job[start:end if end != -1 else len(job)]
        marker = job.index(f"name: {name}")
        start = job.rfind("\n      -", 0, marker)
        self.assertNotEqual(start, -1)
        end = job.find("\n      - ", marker)
        return job[start:end if end != -1 else len(job)]

    def test_no_actions_cache_and_no_cache_env_on_the_build_steps(self):
        self.assertNotIn("actions/cache", self.text)
        for platform, job_name, controller_step in (
            ("LINUX", "build", "Build and verify the exact staged Desktop and CLI"),
            ("WINDOWS", "windows", "Compile, link, and smoke both native release binaries"),
            ("MACOS", "macos", "*native-build"),
        ):
            with self.subTest(platform=platform):
                job = self.job(job_name)
                start = self.step(job, "Start the isolated sccache S3 server")
                build = self.step(job, controller_step)
                self.assertIn(f"if: vars.INTCAD_DESKTOP_CACHE_{platform} == 'true'", start)
                self.assertIn("desktop_build_cache.py start", start)
                self.assertIn("continue-on-error: true", start)
                for forbidden in ("AWS_", "SCCACHE_BUCKET", "SCCACHE_REGION", "SCCACHE_S3",
                                  "SCCACHE_DIR", "RUSTC_WRAPPER", "SCCACHE_CLIENT_SIDE",
                                  "SCCACHE_SERVER", "ACTIONS_ID_TOKEN", "id-token"):
                    self.assertNotIn(forbidden, build)
                report = self.step(job, "Report and stop the sccache server")
                self.assertIn("always()", report)
                self.assertIn("steps.cache.outcome == 'success' || steps.cache.outcome == 'failure'", report)
                self.assertIn("desktop_build_cache.py report", report)
                self.assertIn("continue-on-error: true", report)
                for forbidden in ("AWS_", "SCCACHE_BUCKET", "SCCACHE_REGION", "SCCACHE_S3"):
                    self.assertNotIn(forbidden, report)

    def test_each_cache_lane_gains_only_the_job_local_oidc_permission(self):
        for job_name in ("build", "windows", "macos"):
            with self.subTest(job=job_name):
                job = self.job(job_name)
                self.assertIn("permissions:\n      contents: read\n      id-token: write", job)
        for job_name in ("admit", "release_admission", "linux_build_payload",
                         "linux_tar_policy", "linux_tar_input", "linux_tar"):
            with self.subTest(job=job_name):
                self.assertNotIn("id-token: write", self.job(job_name))

    def test_artifact_contract_and_single_linux_compile_are_unchanged(self):
        self.assertEqual(self.text.count("control/.github/scripts/desktop_build_run.py"), 1)
        for name in (
            "intcad-desktop-build-jammy-x86_64",
            "intcad-desktop-build-jammy-x86_64-upload-receipt",
            "intcad-desktop-native-${{ env.INTCAD_NATIVE_LABEL }}",
        ):
            self.assertEqual(self.text.count(f"          name: {name}\n"), 1)
        self.assertEqual(self.text.count("retention-days: 7"), 5)
        self.assertNotIn("SCCACHE_S3_KEY_PREFIX", self.text)
        self.assertNotIn("desktop_build_cache.py provision", self.text)


class ControllerAllowlistTests(unittest.TestCase):
    def test_native_child_environment_forwards_only_client_cache_variables(self):
        with tempfile.TemporaryDirectory() as temporary, patch.dict(os.environ, {
            "RUSTC_WRAPPER": "/cache/sccache", "SCCACHE_SERVER_UDS": "/cache/sccache.sock",
            "SCCACHE_SERVER_PORT": "4226", "SCCACHE_IDLE_TIMEOUT": "0",
            "SCCACHE_CLIENT_SIDE": "1", "SCCACHE_BUCKET": "bucket", "SCCACHE_S3_KEY_PREFIX": "prefix",
            "AWS_SECRET_ACCESS_KEY": "secret", "AWS_SESSION_TOKEN": "session",
            "GH_TOKEN": "token",
        }, clear=False):
            env = native.child_environment(Path(temporary))
            self.assertEqual(
                {key: env[key] for key in CLIENT_KEYS if key in env},
                {"RUSTC_WRAPPER": "/cache/sccache", "SCCACHE_SERVER_UDS": "/cache/sccache.sock",
                 "SCCACHE_SERVER_PORT": "4226", "SCCACHE_IDLE_TIMEOUT": "0",
                 "SCCACHE_CLIENT_SIDE": "1"},
            )
            self.assertFalse(set(env) & (AWS_KEYS - CLIENT_KEYS))
            self.assertNotIn("GH_TOKEN", env)

    def test_run_controller_allowlist_is_exact_and_sandbox_mapping_hides_host_paths(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            runner_temp = root / "runner-temp"
            runner_temp.mkdir()
            wrapper = runner_temp / "intcad-sccache-bin" / "sccache"
            wrapper.parent.mkdir()
            wrapper.write_text("#!/bin/sh\necho sccache 0.18.0\n")
            wrapper.chmod(0o700)
            socket_dir = root / "run"
            socket_dir.mkdir()
            socket_path = socket_dir / "sccache.sock"
            listener = socket.socket(socket.AF_UNIX)
            listener.bind(str(socket_path))
            listener.listen()
            self.addCleanup(listener.close)
            environ = {
                "RUNNER_TEMP": str(runner_temp), "RUSTC_WRAPPER": str(wrapper),
                "SCCACHE_SERVER_UDS": str(socket_path), "SCCACHE_IDLE_TIMEOUT": "0",
                "SCCACHE_CLIENT_SIDE": "1", "SCCACHE_BUCKET": "bucket",
                "AWS_SECRET_ACCESS_KEY": "secret",
            }
            self.assertEqual(
                build.cache_environment(environ),
                {"RUSTC_WRAPPER": str(wrapper), "SCCACHE_SERVER_UDS": str(socket_path),
                 "SCCACHE_IDLE_TIMEOUT": "0", "SCCACHE_CLIENT_SIDE": "1"},
            )
            scratch = root / "scratch"
            scratch.mkdir()
            prepared = build.prepare_sandbox_cache(scratch, environ=environ)
            self.assertIsNotNone(prepared)
            self.assertEqual(prepared["env"], {
                "RUSTC_WRAPPER": "/sccache/bin/sccache",
                "SCCACHE_SERVER_UDS": "/sccache/run/sccache.sock",
                "SCCACHE_IDLE_TIMEOUT": "0",
                "SCCACHE_CLIENT_SIDE": "1",
            })
            self.assertFalse(set(prepared["env"]) & (AWS_KEYS - CLIENT_KEYS))
            self.assertEqual(prepared["readonly"][socket_dir], "/sccache/run")
            self.assertEqual(stat.S_IMODE((scratch / "sccache-bin/sccache").stat().st_mode), 0o555)

    def test_sandbox_preparation_fails_closed_without_socket_or_version(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            runner_temp = root / "runner-temp"
            runner_temp.mkdir()
            wrapper = runner_temp / "sccache"
            wrapper.write_text("#!/bin/sh\necho sccache 0.18.1\n")
            wrapper.chmod(0o700)
            scratch = root / "scratch"
            scratch.mkdir()
            for environ in (
                {"RUNNER_TEMP": str(runner_temp), "RUSTC_WRAPPER": str(wrapper),
                 "SCCACHE_IDLE_TIMEOUT": "0", "SCCACHE_CLIENT_SIDE": "1"},
                {"RUNNER_TEMP": str(runner_temp), "RUSTC_WRAPPER": str(wrapper),
                 "SCCACHE_SERVER_UDS": str(root / "missing.sock"),
                 "SCCACHE_IDLE_TIMEOUT": "0", "SCCACHE_CLIENT_SIDE": "1"},
            ):
                with self.subTest(environ=environ):
                    self.assertIsNone(build.prepare_sandbox_cache(scratch, environ=environ))


class FallbackTests(unittest.TestCase):
    def environment(self, root):
        env_file = root / "env"
        output = root / "output"
        env_file.write_text("")
        output.write_text("")
        return env_file, output, {
            "RUNNER_TEMP": str(root), "GITHUB_ENV": str(env_file),
            "GITHUB_OUTPUT": str(output), "GITHUB_RUN_ID": "42",
            "GITHUB_RUN_ATTEMPT": "1", "GITHUB_SHA": "a" * 40,
            "GITHUB_ACTOR_ID": "61653609",
        }

    def test_download_and_version_failures_print_one_line_and_never_expose_a_wrapper(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            env_file, output, environ = self.environment(root)
            for failure in (cache.CacheError("download"), cache.CacheError("version")):
                with self.subTest(failure=failure), \
                        patch.object(cache, "download_archive", side_effect=failure), \
                        patch.object(cache, "_exchange_session", side_effect=AssertionError("must not assume")), \
                        patch("sys.stdout", new_callable=io.StringIO) as stdout:
                    self.assertFalse(cache.start_from_environment(environ, "linux-x64"))
                    self.assertEqual(stdout.getvalue().splitlines(), [cache.FALLBACK_LINE])
                self.assertFalse(env_file.read_text())
                self.assertIn("enabled=false", output.read_text())

    def test_assumption_and_server_failures_are_fallbacks_and_stop_partial_servers(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            env_file, output, environ = self.environment(root)
            wrapper = root / "sccache"
            wrapper.write_text("")
            credentials = {"AWS_ACCESS_KEY_ID": "a", "AWS_SECRET_ACCESS_KEY": "b",
                           "AWS_SESSION_TOKEN": "c"}
            cases = (
                ("assume", cache.CacheError("assume"), credentials, False),
                ("start", cache.CacheError("start"), credentials, True),
            )
            for label, failure, session, stop in cases:
                with self.subTest(label=label), \
                        patch.object(cache, "provision", return_value=wrapper), \
                        patch.object(cache, "_exchange_session", return_value=session) as assume, \
                        patch.object(cache, "_stop_server") as stop_server, \
                        patch.object(cache, "_start_server", side_effect=failure) as start, \
                        patch.object(cache, "_prepare_socket"), \
                        patch("sys.stdout", new_callable=io.StringIO) as stdout:
                    if label == "assume":
                        assume.side_effect = failure
                    self.assertFalse(cache.start_from_environment(environ, "linux-x64"))
                    self.assertEqual(stdout.getvalue().splitlines(), [cache.FALLBACK_LINE])
                    self.assertEqual(stop_server.called, stop)
                self.assertFalse(env_file.read_text())
                self.assertIn("enabled=false", output.read_text())

    def test_success_writes_only_client_variables_and_report_stops_without_credentials(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            env_file, output, environ = self.environment(root)
            wrapper = root / "sccache"
            wrapper.write_text("")
            credentials = {"AWS_ACCESS_KEY_ID": "a", "AWS_SECRET_ACCESS_KEY": "b",
                           "AWS_SESSION_TOKEN": "c"}
            with patch.object(cache, "provision", return_value=wrapper), \
                    patch.object(cache, "_exchange_session", return_value=credentials), \
                    patch.object(cache, "_start_server"), \
                    patch.object(cache, "_prepare_socket"):
                self.assertTrue(cache.start_from_environment(environ, "linux-x64"))
            written = dict(line.split("=", 1) for line in env_file.read_text().splitlines())
            self.assertEqual(set(written), {
                "RUSTC_WRAPPER", "SCCACHE_SERVER_UDS", "SCCACHE_IDLE_TIMEOUT",
                "SCCACHE_CLIENT_SIDE",
            })
            self.assertFalse(set(written) & AWS_KEYS)
            self.assertNotIn("temporary", env_file.read_text())
            self.assertIn("enabled=true", output.read_text())

            client_env = {
                "RUSTC_WRAPPER": str(wrapper),
                "SCCACHE_SERVER_UDS": "/tmp/intcad-cache/sccache.sock",
                "SCCACHE_IDLE_TIMEOUT": "0", "SCCACHE_CLIENT_SIDE": "1",
            }
            with patch.object(cache, "_stats_payload", return_value={"stats": {"cache_hits": 2}}), \
                    patch.object(cache, "_stop_server") as stop, \
                    patch("sys.stdout", new_callable=io.StringIO) as stdout:
                self.assertTrue(cache.report_from_environment(client_env))
                stop.assert_called_once()
                line = stdout.getvalue().strip()
                self.assertTrue(line.startswith("INTCAD_SCCACHE_STATS "))
                self.assertEqual(json.loads(line.split(" ", 1)[1]), {"stats": {"cache_hits": 2}})

    def test_missing_and_invalid_client_location_never_starts_or_stops_anything(self):
        with patch.object(cache, "_stats_payload", side_effect=AssertionError("must not run")), \
                patch.object(cache, "_stop_server", side_effect=AssertionError("must not run")):
            self.assertTrue(cache.report_from_environment({}))
            self.assertTrue(cache.report_from_environment({
                "RUSTC_WRAPPER": "/cache/sccache", "SCCACHE_IDLE_TIMEOUT": "0",
            }))


class SandboxBuildCacheTests(unittest.TestCase):
    def run_build(self, probe_fails=False):
        from contextlib import nullcontext

        class FakeSandbox:
            def __init__(self, release):
                self.release = release
                self.calls = []

            def run(self, phase, argv, **kwargs):
                self.calls.append((phase, argv, kwargs))
                if phase == "sccache wrapper probe" and probe_fails:
                    raise build.policy.PolicyError("probe failed")
                if phase == "desktop build":
                    self.release.mkdir(parents=True)
                    for name in build.policy.BINARIES:
                        (self.release / name).write_bytes(b"trusted fixture")
                if phase == "cargo metadata":
                    return b'{"version": "1"}'
                if phase == "sccache wrapper probe":
                    return b'{"version": "0.18.0"}'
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
                "env": {"RUSTC_WRAPPER": "/sccache/bin/sccache",
                        "SCCACHE_SERVER_UDS": "/sccache/run/sccache.sock",
                        "SCCACHE_IDLE_TIMEOUT": "0", "SCCACHE_CLIENT_SIDE": "1"},
                "readonly": {root / "wrapper": "/sccache/bin/sccache",
                             root / "socket": "/sccache/run"},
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
        calls = {phase: kwargs for phase, _, kwargs in sandbox.calls}
        for phase in ("dependency fetch", "cargo metadata"):
            with self.subTest(phase=phase):
                self.assertFalse(set(calls[phase]["env"]) & set(CLIENT_KEYS))
        for phase in ("sccache wrapper probe", "desktop build"):
            with self.subTest(phase=phase):
                self.assertEqual(calls[phase]["env"]["RUSTC_WRAPPER"], "/sccache/bin/sccache")
                self.assertFalse(set(calls[phase]["env"]) & AWS_KEYS)
        self.assertEqual(calls["sccache wrapper probe"]["env"]["SCCACHE_NO_DAEMON"], "1")
        self.assertNotIn("SCCACHE_NO_DAEMON", calls["desktop build"]["env"])
        self.assertIn("/sccache/bin/sccache", calls["desktop build"]["readonly"].values())

    def test_failed_probe_runs_the_build_without_any_cache_environment(self):
        sandbox = self.run_build(probe_fails=True)
        calls = {phase: kwargs for phase, _, kwargs in sandbox.calls}
        self.assertFalse(set(calls["desktop build"]["env"]) & set(CLIENT_KEYS))
        self.assertEqual({phase for phase, _, _ in sandbox.calls},
                         {"dependency fetch", "cargo metadata", "sccache wrapper probe", "desktop build"})


@unittest.skipUnless(os.environ.get("INTCAD_TEST_BWRAP"), "set INTCAD_TEST_BWRAP for real namespace tests")
class ActualLinuxSandboxSocketTests(unittest.TestCase):
    def test_pinned_wrapper_reaches_the_outside_server_over_a_bound_socket(self):
        sccache = Path(os.environ["INTCAD_TEST_SCCACHE"])
        self.assertTrue(sccache.is_file())
        from desktop_build_isolation import Sandbox, write_seccomp
        with tempfile.TemporaryDirectory(dir="/tmp") as temporary:
            root = Path(temporary)
            root.chmod(0o755)
            run, cache_dir, binary = root / "run", root / "cache", root / "bin/sccache"
            run.mkdir()
            cache_dir.mkdir()
            binary.parent.mkdir()
            run.chmod(0o755)
            cache_dir.chmod(0o700)
            binary.write_bytes(sccache.read_bytes())
            binary.chmod(0o555)
            server_env = {
                "PATH": os.environ["PATH"], "HOME": str(root),
                "SCCACHE_DIR": str(cache_dir), "SCCACHE_SERVER_UDS": str(run / "sccache.sock"),
                "SCCACHE_IDLE_TIMEOUT": "0",
            }
            subprocess.run([binary, "--start-server"], env=server_env, check=True,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=30)

            def stop_server():
                if binary.exists():
                    subprocess.run([binary, "--stop-server"], env=server_env, check=False,
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                   timeout=30)

            self.addCleanup(stop_server)
            (run / "sccache.sock").chmod(0o666)
            seccomp = root / "sandbox.bpf"
            write_seccomp(seccomp)
            sandbox = Sandbox(
                Path(os.environ["INTCAD_TEST_BWRAP"]), seccomp,
                shell=os.environ.get("INTCAD_TEST_SHELL", "/bin/sh"),
                watchdog=os.environ.get("INTCAD_TEST_TIMEOUT", "/usr/bin/timeout"),
                system=([("/nix/store", "/nix/store")] if Path("/nix/store").exists() else None),
            )
            result = sandbox.run(
                "sccache socket probe",
                ["/sccache/bin/sccache", "--show-stats", "--stats-format=json"],
                readonly={run: "/sccache/run", binary.parent: "/sccache/bin"},
                env={"SCCACHE_SERVER_UDS": "/sccache/run/sccache.sock", "SCCACHE_NO_DAEMON": "1",
                     "SCCACHE_CLIENT_SIDE": "1"},
                limit=65536, timeout=30,
            )
            stats = json.loads(result)
            self.assertEqual(stats["version"], "0.18.0")


class RepositoryHygieneTests(unittest.TestCase):
    def test_helper_does_not_use_actions_cache_listing_or_short_lived_prefixes(self):
        helper = (HERE / "desktop_build_cache.py").read_text(encoding="utf-8")
        for forbidden in ("actions/cache", "boto", "ListBucket", "list_objects",
                          "shared/", "SSE-KMS", "aws:kms"):
            self.assertNotIn(forbidden, helper)

    def test_workflow_uses_the_fixed_role_and_bucket_only_through_the_helper(self):
        workflow = WORKFLOW.read_text(encoding="utf-8")
        for forbidden in ("AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN",
                          "SCCACHE_BUCKET", "SCCACHE_S3_KEY_PREFIX", "client-private/"):
            self.assertNotIn(forbidden, workflow)


if __name__ == "__main__":
    unittest.main()
