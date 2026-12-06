from pathlib import Path
import unittest

from client_cache_pilot_environment import build_environments
from client_cache_pilot_policy import _BUCKET_ARN, _PREFIX


class CachePilotEnvironmentTest(unittest.TestCase):
    def setUp(self):
        self.base = {
            "PATH": "/tools/bin:/usr/bin:/bin",
            "HOME": "/runner/home",
            "RUSTUP_HOME": "/runner/rustup",
            "CARGO_HOME": "/runner/cargo",
            "AWS_ACCESS_KEY_ID": "ambient-stale-key",
            "AWS_PROFILE": "ambient-profile",
            "SCCACHE_BUCKET": "ambient-bucket",
            "SCCACHE_ENDPOINT": "ambient-endpoint",
            "SCCACHE_SKIP_CACHE_CHECK": "true",
            "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "ambient-oidc",
            "RUSTC_WRAPPER": "ambient-wrapper",
        }
        self.session = {
            "AWS_ACCESS_KEY_ID": "synthetic-key",
            "AWS_SECRET_ACCESS_KEY": "synthetic-secret",
            "AWS_SESSION_TOKEN": "synthetic-token",
        }
        self.runtime = Path("/runner/temp/cache-pilot")
        self.binary = Path("/runner/temp/tools/sccache")

    def setup_mode(self, mode, session=None):
        return build_environments(
            self.base, mode=mode, session=self.session if session is None else session,
            runtime=self.runtime, sccache=self.binary,
        )

    def test_only_the_daemon_receives_the_scoped_session(self):
        for mode, rw in (("reader", "READ_ONLY"), ("writer", "READ_WRITE")):
            with self.subTest(mode=mode):
                result = self.setup_mode(mode)
                for key, value in self.session.items():
                    self.assertEqual(result.daemon[key], value)
                    self.assertNotIn(key, result.compiler)
                    self.assertNotIn(key, result.uncached)
                    self.assertNotIn(value, repr(result))
                for env in (result.daemon, result.compiler, result.uncached):
                    for key in ("AWS_PROFILE", "SCCACHE_ENDPOINT", "SCCACHE_SKIP_CACHE_CHECK",
                                "ACTIONS_ID_TOKEN_REQUEST_TOKEN"):
                        self.assertNotIn(key, env)
                    self.assertEqual(env["AWS_EC2_METADATA_DISABLED"], "true")
                    self.assertEqual(env["AWS_CONFIG_FILE"], "/dev/null")
                    self.assertEqual(env["AWS_SHARED_CREDENTIALS_FILE"], "/dev/null")
                for env in (result.daemon, result.compiler):
                    self.assertEqual(env["SCCACHE_BUCKET"], _BUCKET_ARN.removeprefix("arn:aws:s3:::"))
                    self.assertEqual(env["SCCACHE_S3_KEY_PREFIX"], _PREFIX)
                    self.assertEqual(env["SCCACHE_S3_RW_MODE"], rw)
                    self.assertEqual(env["SCCACHE_SERVER_UDS"], str(self.runtime / "sccache.sock"))
                self.assertNotIn("RUSTC_WRAPPER", result.daemon)
                self.assertEqual(result.compiler["RUSTC_WRAPPER"], str(self.binary))
                self.assertFalse(any(name.startswith("SCCACHE_") for name in result.uncached))
                self.assertNotIn("RUSTC_WRAPPER", result.uncached)

    def test_rejects_ambiguous_mode_or_partial_credentials_without_echo(self):
        for mode, session in (
            ("Reader", self.session),
            ("reader", {"AWS_ACCESS_KEY_ID": "sentinel"}),
            ("writer", self.session | {"AWS_SESSION_TOKEN": "sentinel\n"}),
            ("writer", self.session | {"AWS_PROFILE": "sentinel"}),
        ):
            with self.subTest(mode=mode):
                with self.assertRaises(ValueError) as denial:
                    self.setup_mode(mode, session)
                self.assertNotIn("sentinel", str(denial.exception))
