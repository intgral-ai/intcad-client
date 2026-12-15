"""Tests for the tar smoke host check and its pinned provisioning."""

import hashlib
import io
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import linux_tar_smoke_host as host


ENVIRONMENT = {
    "RUNNER_OS": "Linux", "RUNNER_ARCH": "X64",
    "RUNNER_ENVIRONMENT": "github-hosted",
    "ImageOS": "ubuntu22", "ImageVersion": "20261201.1.0",
}
PYTHON = {"sha256": "sha256:" + "1" * 64, "bytes": 5_900_000, "mode": 0o755,
          "uid": 0, "gid": 0}
BWRAP = {"sha256": host.BWRAP_SHA256, "bytes": host.BWRAP_BYTES, "mode": 0o755,
         "uid": 0, "gid": 0}


class HostFixture(unittest.TestCase):
    def setUp(self):
        self.files = {host.PYTHON: dict(PYTHON), host.BWRAP: dict(BWRAP)}
        self.versions = {name: "1.0-1" for name in host.RUNTIME_LIBRARIES}
        self.versions[host.BWRAP_PACKAGE] = host.BWRAP_VERSION
        self.release = {"ID": "ubuntu", "VERSION_ID": "22.04"}
        self.probe = None
        for name, value in (
                ("_os_release", lambda: dict(self.release)),
                ("_machine", lambda: "x86_64"),
                ("_glibc", lambda: host.GLIBC),
                ("_kernel", lambda: "6.8.0-1044-azure"),
                ("_installed_version", self.installed_version),
                ("_measure", self.measure),
                ("_present", lambda path: path in self.files),
                ("_user_namespace_probe", self.user_namespace_probe),
        ):
            patcher = patch.object(host, name, side_effect=value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def installed_version(self, name):
        return self.versions.get(name)

    def measure(self, path):
        if path not in self.files:
            raise host.Refused(f"missing {path}")
        return dict(self.files[path])

    def user_namespace_probe(self):
        if self.probe:
            raise host.Refused(self.probe)

    def refused(self, environment=None):
        with self.assertRaises(host.Refused) as caught:
            host.facts(ENVIRONMENT if environment is None else environment)
        return str(caught.exception)


class HostFactsTests(HostFixture):
    def test_hosted_jammy_with_the_pinned_sandbox_is_recorded(self):
        facts = host.facts(ENVIRONMENT)
        self.assertEqual(facts["label"], "ubuntu-22.04")
        self.assertEqual(facts["environment"], "github-hosted")
        self.assertEqual(facts["imageOs"], "ubuntu22")
        self.assertEqual(facts["imageVersion"], "20261201.1.0")
        self.assertEqual(facts["os"], {"id": "ubuntu", "versionId": "22.04"})
        self.assertEqual(facts["arch"], "x86_64")
        self.assertEqual(facts["glibc"], host.GLIBC)
        self.assertEqual(facts["kernel"], "6.8.0-1044-azure")
        self.assertEqual(facts["python"], {
            "path": "/usr/bin/python3", "sha256": PYTHON["sha256"],
        })
        self.assertEqual(facts["bubblewrap"], {
            "path": "/usr/bin/bwrap", "version": host.BWRAP_VERSION,
            "sha256": host.BWRAP_SHA256,
        })
        self.assertEqual(facts["userNamespaces"], "PASS")
        self.assertEqual(set(facts["libraries"]), set(host.RUNTIME_LIBRARIES))
        # The smoke evidence forbids words that read as a release verdict.
        for forbidden in ("package", "eligible", "accepted", "complete"):
            self.assertNotIn(forbidden, repr(facts).lower())

    def test_runner_that_is_not_the_hosted_jammy_image_is_refused(self):
        for name, value in (
                ("RUNNER_ENVIRONMENT", "self-hosted"), ("RUNNER_ENVIRONMENT", None),
                ("RUNNER_OS", "Windows"), ("RUNNER_ARCH", "ARM64"),
                ("ImageOS", "ubuntu24"), ("ImageOS", None),
                ("ImageVersion", None), ("ImageVersion", "bad version\n"),
        ):
            with self.subTest(name=name, value=value):
                environment = dict(ENVIRONMENT)
                if value is None:
                    del environment[name]
                else:
                    environment[name] = value
                self.refused(environment)
        for release in ({"ID": "ubuntu", "VERSION_ID": "24.04"},
                        {"ID": "debian", "VERSION_ID": "22.04"}, {}):
            with self.subTest(release=release):
                self.release = release
                self.assertIn("Ubuntu 22.04", self.refused())
        self.release = {"ID": "ubuntu", "VERSION_ID": "22.04"}
        with patch.object(host, "_machine", return_value="aarch64"):
            self.refused()
        with patch.object(host, "_glibc", return_value="glibc 2.39"):
            self.assertIn("glibc", self.refused())

    def test_sandbox_that_is_not_the_pinned_bytes_is_refused(self):
        for name, change in (
                ("bytes", {"sha256": "sha256:" + "2" * 64}),
                ("size", {"bytes": host.BWRAP_BYTES + 1}),
                ("setuid", {"mode": 0o4755}),
                ("writable", {"mode": 0o757}),
                ("owner", {"uid": 1001}),
        ):
            with self.subTest(case=name):
                self.files[host.BWRAP] = {**BWRAP, **change}
                self.assertIn("Bubblewrap", self.refused())
        self.files[host.BWRAP] = dict(BWRAP)
        del self.files[host.BWRAP]
        self.refused()
        self.files[host.BWRAP] = dict(BWRAP)
        for version in ("0.6.1-1", "0.6.1-1ubuntu0.4", None):
            with self.subTest(version=version):
                self.versions[host.BWRAP_PACKAGE] = version
                self.assertIn("Bubblewrap", self.refused())

    def test_missing_user_namespaces_library_or_interpreter_is_refused(self):
        self.probe = "unprivileged user namespaces are unavailable"
        self.assertIn("user namespaces", self.refused())
        self.probe = None
        self.versions[host.RUNTIME_LIBRARIES[0]] = None
        self.assertIn(host.RUNTIME_LIBRARIES[0], self.refused())
        self.versions[host.RUNTIME_LIBRARIES[0]] = "1.0-1"
        self.files[host.PYTHON] = {**PYTHON, "mode": 0o777}
        self.assertIn("interpreter", self.refused())
        self.files[host.PYTHON] = dict(PYTHON)
        host.facts(ENVIRONMENT)


class PinTests(unittest.TestCase):
    def test_download_is_the_permanent_snapshot_of_the_pinned_file(self):
        self.assertEqual(
            host.BWRAP_DEB_URL,
            "https://snapshot.ubuntu.com/ubuntu/20261201T000000Z/pool/main/b/"
            "bubblewrap/bubblewrap_0.6.1-1ubuntu0.3_amd64.deb",
        )
        self.assertEqual(
            host.BWRAP_DEB_SHA256,
            "sha256:706763714e5d19fc7ab2572a6418506e3a4a5d5960e99309707b58117e6b40cb",
        )
        self.assertEqual(host.BWRAP_DEB_BYTES, 46314)


class ProvisionTests(HostFixture):
    def setUp(self):
        super().setUp()
        self.deb = b"pinned deb bytes"
        self.commands = []
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.environment = {**ENVIRONMENT, "RUNNER_TEMP": self.temp.name}
        for name, value in (
                ("BWRAP_DEB_SHA256",
                 "sha256:" + hashlib.sha256(self.deb).hexdigest()),
                ("BWRAP_DEB_BYTES", len(self.deb)),
        ):
            patcher = patch.object(host, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        for name, value in (("_fetch", self.fetch), ("_run", self.run_command)):
            patcher = patch.object(host, name, side_effect=value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def fetch(self, url, limit):
        self.assertEqual(url, host.BWRAP_DEB_URL)
        self.assertEqual(limit, len(self.deb))
        return self.deb

    def run_command(self, argv):
        self.commands.append(list(argv))

    def test_installs_only_the_digest_pinned_sandbox_then_measures_the_host(self):
        self.versions[host.BWRAP_PACKAGE] = None
        installed = self.files.pop(host.BWRAP)
        original = self.run_command

        def run_command(argv):
            original(argv)
            if "dpkg" in argv:
                self.assertEqual(Path(argv[-1]).read_bytes(), self.deb)
                self.versions[host.BWRAP_PACKAGE] = host.BWRAP_VERSION
                self.files[host.BWRAP] = installed

        self.run_command = run_command
        with patch.object(host, "_run", side_effect=run_command):
            facts = host.provision(self.environment)
        self.assertEqual(facts["bubblewrap"]["sha256"], host.BWRAP_SHA256)
        dpkg = [argv for argv in self.commands if "dpkg" in argv]
        self.assertEqual(len(dpkg), 1)
        self.assertEqual(dpkg[0][:4], ["sudo", "-n", "dpkg", "--install"])
        installs = [argv for argv in self.commands if "install" in argv]
        self.assertEqual(len(installs), 1)
        self.assertEqual(
            installs[0][installs[0].index("install") + 1:],
            ["-y", "--no-install-recommends", *host.RUNTIME_LIBRARIES],
        )
        for argv in self.commands:
            if "apt-get" in argv:
                self.assertIn("Dir::Etc::sourceparts=-", argv)
        self.assertNotIn(host.BWRAP_PACKAGE, installs[0])

    def test_wrong_download_is_refused_before_any_privileged_command(self):
        self.versions[host.BWRAP_PACKAGE] = None
        del self.files[host.BWRAP]
        self.deb = b"other deb bytes!"
        with self.assertRaises(host.Refused) as caught:
            host.provision(self.environment)
        self.assertIn("digest", str(caught.exception))
        self.assertEqual(self.commands, [])

    def test_wrong_runner_is_refused_before_download_or_install(self):
        with patch.object(host, "_fetch", side_effect=AssertionError("no fetch")):
            with self.assertRaises(host.Refused):
                host.provision({**self.environment, "RUNNER_ENVIRONMENT": "self-hosted"})
        self.assertEqual(self.commands, [])

    def test_present_pinned_sandbox_is_not_downloaded_again(self):
        with patch.object(host, "_fetch", side_effect=AssertionError("no fetch")):
            host.provision(self.environment)
        self.assertFalse([argv for argv in self.commands if "dpkg" in argv])

    def test_a_different_installed_sandbox_is_refused_not_replaced(self):
        cases = (
            ("older", "0.6.1-1", dict(BWRAP, sha256="sha256:" + "3" * 64)),
            ("newer", "0.6.1-1ubuntu0.4", dict(BWRAP, sha256="sha256:" + "4" * 64)),
            ("pinned version, other bytes", host.BWRAP_VERSION,
             dict(BWRAP, sha256="sha256:" + "5" * 64)),
            ("unowned binary", None, dict(BWRAP)),
            ("half-removed", "0.6.1-1", None),
        )
        for name, version, record in cases:
            with self.subTest(case=name):
                self.commands.clear()
                self.versions[host.BWRAP_PACKAGE] = version
                if record is None:
                    self.files.pop(host.BWRAP, None)
                else:
                    self.files[host.BWRAP] = record
                with patch.object(host, "_fetch", side_effect=AssertionError("no fetch")):
                    with self.assertRaises(host.Refused) as caught:
                        host.provision(self.environment)
                text = str(caught.exception)
                self.assertIn("will not be replaced", text)
                self.assertIn(f"pinned {host.BWRAP_VERSION}", text)
                self.assertIn(f"installed {version or 'none'}", text)
                self.assertEqual(self.commands, [])

    def test_main_reports_a_refusal_without_a_traceback(self):
        stdout, stderr = io.StringIO(), io.StringIO()
        with patch.dict(host.os.environ, {"RUNNER_OS": "Windows"}, clear=True), \
                redirect_stdout(stdout), redirect_stderr(stderr):
            status = host.main(["provision"])
        self.assertEqual(status, 1)
        self.assertIn("refused", stderr.getvalue())
        self.assertNotIn("Traceback", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
