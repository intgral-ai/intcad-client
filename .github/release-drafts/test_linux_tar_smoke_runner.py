"""Offline boundary tests for the pinned tar smoke launcher (protocol 1).

The tests use only synthetic install trees and harmless fixture executables.
They do not build a candidate, run a package recipe, read a credential, use a
network, or claim install/lifecycle/acceptance evidence. The real Bubblewrap
tests are opt-in with ``INTCAD_TEST_BWRAP=/usr/bin/bwrap`` because the host
that runs the ordinary unit suite may not provide an unprivileged sandbox.
"""

import ast
from contextlib import redirect_stderr
import io
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import Mock, patch

import linux_build_payload as payload
import linux_tarball_workflow as consumer
import desktop_build_isolation as isolation
import linux_tar_smoke_runner as runner


HERE = Path(__file__).resolve().parent
LAUNCHER = HERE / "linux_tar_smoke_runner.py"
MODEL = b"fixture model\n"
SAVE_VOLUME = payload.CLI_VOLUMES["cli-native-save-reopen"][0]
ALLOWED_IMPORTS = {
    "os", "re", "select", "signal", "stat", "subprocess", "sys", "time",
}


class LauncherFixture(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.mkdtemp(prefix="intcad-launcher-")
        self.addCleanup(shutil.rmtree, self.temporary, ignore_errors=True)
        self.runner_temp = Path(self.temporary)
        self.runner_temp.chmod(0o755)
        self.root = self.runner_temp / consumer.INSTALL_NAME
        self.smoke = self.runner_temp / consumer.SMOKE_NAME
        self.work = self.smoke / "work"
        self.version_work = self.smoke / "version-work"
        self.root.mkdir(mode=0o755)
        (self.root / "bin").mkdir(mode=0o755)
        self.smoke.mkdir(mode=0o755)
        for work in (self.work, self.version_work):
            work.mkdir(mode=0o700)
            work.chmod(0o777)
            for scratch in ("home", "tmp"):
                (work / scratch).mkdir(mode=0o700)
                (work / scratch).chmod(0o777)
        self.failure_path = self.version_work / "probe-failure"
        self.host_sentinel = self.runner_temp / "host-sentinel"
        self.host_sentinel.write_text("host only\n", encoding="utf-8")
        self.sentinel_env = "INTCAD_LAUNCHER_SENTINEL"

    def install(self, desktop=None, cli=None):
        desktop = desktop if desktop is not None else b"#!/bin/sh\nexit 0\n"
        cli = cli if cli is not None else b"#!/bin/sh\nexit 0\n"
        for name, content in (("intcad", desktop), ("intcad-cli", cli)):
            if isinstance(content, str):
                content = content.encode("utf-8")
            path = self.root / "bin" / name
            path.write_bytes(content)
            path.chmod(0o755)
        return self.root

    def protocol(self, binary, *arguments, root=None, work=None, protocol="1"):
        return [
            "--protocol", protocol,
            "--root", str(self.root if root is None else root),
            "--work", str(self.work if work is None else work),
            "--", binary, *arguments,
        ]

    def main_status(self, argv):
        stderr = io.StringIO()
        with redirect_stderr(stderr):
            status = runner.main(argv)
        return status, stderr.getvalue()

    def fake_bwrap(self, *, version="bubblewrap 0.6.1\n", exit_code=0):
        log = self.runner_temp / "bwrap.log"
        script = f"""#!{sys.executable}
import json
import os
import sys

with open({str(log)!r}, "a", encoding="utf-8") as stream:
    stream.write(json.dumps({{
        "argv": sys.argv[1:],
        "env": dict(os.environ),
        "version": sys.argv[1:] == ["--version"],
    }}, sort_keys=True) + "\\n")
if sys.argv[1:] == ["--version"]:
    sys.stdout.write({version!r})
    sys.exit(0)
sys.exit({exit_code!r})
"""
        path = self.runner_temp / "fake-bwrap"
        path.write_text(script, encoding="utf-8")
        path.chmod(0o755)
        return path, log

    def boundary_probe(self, version, *, background=False, flood=0, sleep=0):
        host_sentinel = str(self.host_sentinel)
        background_code = f"""
if {background!r}:
    if os.fork() == 0:
        pathlib.Path("/work/started").write_text("started")
        time.sleep(1.5)
        pathlib.Path("/work/late").write_text("late")
        os._exit(0)
    start_deadline = time.monotonic() + 0.5
    while (not os.path.exists("/work/started")
           and time.monotonic() < start_deadline):
        time.sleep(0.01)
"""
        return f"""#!/usr/bin/python3
import os
import pathlib
import socket
import sys
import time

failures = []
def check(condition, message):
    if not condition:
        failures.append(message)

def guarded(label, function):
    try:
        return function()
    except BaseException as error:
        failures.append(label + ": " + repr(error))
        return None

status = guarded(
    "status",
    lambda: dict(
        field.split(":", 1)
        for field in pathlib.Path("/proc/self/status").read_text().splitlines()
        if ":" in field
    ),
)
check((os.getuid(), os.getgid()) == (65532, 65532), "wrong sandbox uid/gid")
check(status is not None and status.get("Seccomp", "").strip() == "2",
      "seccomp filter is not active")
check(status is not None and status.get("NoNewPrivs", "").strip() == "1",
      "no_new_privs is not active")
check(
    {{"PATH", "HOME", "TMPDIR", "LANG"}} <= set(os.environ)
    and set(os.environ) <= {{"PATH", "HOME", "TMPDIR", "LANG", "LC_CTYPE", "PWD"}},
    "unexpected environment: " + repr(sorted(os.environ)),
)
check("INTCAD_LAUNCHER_SENTINEL" not in os.environ, "inherited sentinel")
check(
    not any(name.startswith(("GITHUB_", "ACTIONS_", "AWS_")) for name in os.environ),
    "inherited credential name",
)
check(not os.path.exists({host_sentinel!r}), "host file is visible")
check(not os.path.exists("/etc/passwd"), "host /etc is visible")
check(os.path.isdir("/install") and os.path.isdir("/install/bin"), "install mount missing")
install_flags = guarded("install statvfs", lambda: os.statvfs("/install").f_flag)
check(install_flags is not None and bool(install_flags & os.ST_RDONLY),
      "install tree is writable")
install_write = "wrote"
try:
    pathlib.Path("/install/launcher-write").write_text("no")
except OSError:
    install_write = None
except BaseException as error:
    failures.append("install write: " + repr(error))
check(install_write is None, "install tree write succeeded")
work_flags = guarded("work statvfs", lambda: os.statvfs("/work").f_flag)
check(work_flags is not None and not (work_flags & os.ST_RDONLY),
      "work directory is read-only")
guarded("home write", lambda: pathlib.Path(os.environ["HOME"], "home-write").write_text("ok"))
guarded("tmp write", lambda: pathlib.Path(os.environ["TMPDIR"], "tmp-write").write_text("ok"))
stdin = guarded("stdin", sys.stdin.read)
check(stdin == "", "stdin was not closed")
names = guarded(
    "network interfaces",
    lambda: {{name for _, name in socket.if_nameindex()}},
)
check(names == {{"lo"}}, "unexpected network interface: " + repr(names))
def probe_network():
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    sock.settimeout(0.2)
    try:
        sock.connect(("192.0.2.1", 9))
        return "reachable"
    except OSError:
        return None
    finally:
        sock.close()
check(guarded("network connect", probe_network) is None, "external network is reachable")
{background_code}
if failures:
    try:
        pathlib.Path("/work/probe-failure").write_text("\\n".join(failures))
    except BaseException:
        pass
    sys.exit(41)
if {sleep!r}:
    time.sleep({sleep!r})
if {flood!r}:
    sys.stdout.write("x" * {flood!r})
    sys.stdout.flush()
print({version!r})
sys.stdout.flush()
"""

    def cli_probe(self, version):
        return f"""#!/usr/bin/python3
import json
import pathlib
import sys

command = sys.argv[1:]
model = pathlib.Path("part.solidcraft")
measurement = {{
    "body_count": 1,
    "bodies": [{{"closed": True, "volume_mm3": {SAVE_VOLUME}}}],
}}
if command == ["--version"]:
    print({version!r})
elif command == [
    "run", "box.json", "--save", "part.solidcraft", "--json-out", "first.json",
]:
    if not pathlib.Path("box.json").is_file():
        sys.exit(41)
    model.write_bytes({MODEL!r})
    pathlib.Path("first.json").write_text(json.dumps(measurement))
elif command == ["eval", "part.solidcraft", "--json-out", "reopened.json"]:
    if model.read_bytes() != {MODEL!r}:
        sys.exit(42)
    pathlib.Path("reopened.json").write_text(json.dumps(measurement))
else:
    sys.exit(43)
"""

    def copied_launcher(self):
        destination = self.smoke / "runner"
        consumer._write_runner_copy(destination, LAUNCHER.read_bytes())
        return destination

    def run_copied(self, launcher, binary, *arguments, work=None):
        environment = {
            "PATH": "/usr/bin:/bin",
            "HOME": str((self.work if work is None else work) / "home"),
            "TMPDIR": str((self.work if work is None else work) / "tmp"),
            "LANG": "C.UTF-8",
            self.sentinel_env: "host-only",
        }
        return subprocess.run(
            [
                str(launcher), "--protocol", "1", "--root", str(self.root),
                "--work", str(self.work if work is None else work),
                "--", binary, *arguments,
            ],
            cwd=str(self.work if work is None else work),
            env=environment, stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=90,
        )


class LauncherContractTests(LauncherFixture):
    def test_tracked_launcher_is_standalone_and_copyable(self):
        source = LAUNCHER.read_bytes()
        self.assertTrue(source.startswith(b"#!/usr/bin/python3 -I\n"))
        self.assertTrue(LAUNCHER.stat().st_mode & stat.S_IXUSR)
        tree = ast.parse(source.decode("utf-8"))
        modules = set()
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                modules.update(alias.name.split(".", 1)[0] for alias in node.names)
            elif isinstance(node, ast.ImportFrom):
                modules.add((node.module or "").split(".", 1)[0])
        self.assertLessEqual(modules, ALLOWED_IMPORTS)
        self.assertNotIn(b"os.environ", source)
        self.assertNotIn(b"getenv", source)
        self.install()
        destination = self.copied_launcher()
        self.assertEqual(destination.read_bytes(), source)
        self.assertEqual(destination.stat().st_mode & 0o777, 0o700)
        self.assertEqual(destination.stat().st_nlink, 1)

    def test_seccomp_and_limits_match_the_tracked_boundary(self):
        self.assertEqual(runner.BWRAP, "/usr/bin/bwrap")
        self.assertEqual(runner.SANDBOX_UID, isolation.SANDBOX_UID)
        self.assertEqual(runner.SYSTEM_MOUNTS, isolation.SYSTEM_MOUNTS)
        self.assertEqual(runner.SECCOMP_FILTER, isolation.seccomp_bytes())
        self.assertEqual(runner.VERSION_OUTPUT_LIMIT, consumer.MAX_VERSION_OUTPUT)
        self.assertEqual(runner.CLI_OUTPUT_LIMIT, consumer.MAX_CLI_OUTPUT)
        self.assertEqual(runner.TIMEOUT_SECONDS, consumer.SMOKE_TIMEOUT)
        self.assertEqual(
            runner.COMMANDS["bin/intcad"][("--version",)],
            consumer.MAX_VERSION_OUTPUT,
        )
        for command in (
            ("--version",),
            (
                "run", "box.json", "--save", "part.solidcraft",
                "--json-out", "first.json",
            ),
            ("eval", "part.solidcraft", "--json-out", "reopened.json"),
        ):
            self.assertEqual(
                runner.COMMANDS["bin/intcad-cli"][command],
                consumer.MAX_CLI_OUTPUT if command != ("--version",)
                else consumer.MAX_VERSION_OUTPUT,
            )

    @staticmethod
    def boundary_parts(argv):
        index = 1
        prefix = [argv[0]]
        mounts = []
        environment = {}
        chdir = None
        target = None
        valued = {
            "--seccomp", "--uid", "--gid", "--cap-drop", "--proc", "--dev",
            "--tmpfs",
        }
        while index < len(argv):
            token = argv[index]
            if token in ("--ro-bind", "--bind"):
                mounts.append((
                    token, os.fspath(argv[index + 1]),
                    os.fspath(argv[index + 2]),
                ))
                index += 3
            elif token == "--setenv":
                environment[argv[index + 1]] = argv[index + 2]
                index += 3
            elif token == "--chdir":
                chdir = argv[index + 1]
                index += 2
            elif token == "--":
                target = argv[index + 1:]
                break
            elif token in valued:
                prefix.extend((token, argv[index + 1]))
                index += 2
            else:
                prefix.append(token)
                index += 1
        return prefix, mounts, environment, chdir, target

    def test_boundary_args_match_build_isolation_except_smoke_specific(self):
        self.install()
        seccomp = self.runner_temp / "sandbox.bpf"
        isolation.write_seccomp(seccomp)
        system = tuple(
            (source, destination)
            for source, destination in isolation.SYSTEM_MOUNTS
            if os.path.exists(source)
        )
        sandbox = isolation.Sandbox("/usr/bin/bwrap", seccomp, system=system)
        with patch.object(
                isolation.subprocess, "run",
                return_value=Mock(returncode=0),
        ) as isolated:
            sandbox.run(
                "boundary", ["/install/bin/intcad", "--version"],
                readonly={str(self.root): "/install"},
                writable={str(self.work): "/work"},
                limit=0, timeout=consumer.SMOKE_TIMEOUT,
            )
        command = isolated.call_args.args[0]
        build = command[command.index("/usr/bin/bwrap"):]
        descriptor = os.open("/dev/null", os.O_RDONLY)
        try:
            smoke = runner._sandbox_command(
                self.root, self.work, "bin/intcad", ("--version",), descriptor,
            )
        finally:
            os.close(descriptor)
        build_prefix, build_mounts, build_env, build_chdir, build_target = (
            self.boundary_parts(build)
        )
        smoke_prefix, smoke_mounts, smoke_env, smoke_chdir, smoke_target = (
            self.boundary_parts(smoke)
        )
        self.assertIn("--seccomp", build_prefix)
        self.assertIn("--seccomp", smoke_prefix)
        build_prefix[build_prefix.index("--seccomp") + 1] = "<fd>"
        smoke_prefix[smoke_prefix.index("--seccomp") + 1] = "<fd>"
        # The build sandbox creates /tmp/home for its tmpfs HOME; the smoke
        # controller supplies HOME and TMPDIR inside the writable work bind.
        self.assertIn("--dir", build_prefix)
        directory = build_prefix.index("--dir")
        self.assertEqual(build_prefix[directory:directory + 2],
                         ["--dir", "/tmp/home"])
        del build_prefix[directory:directory + 2]
        self.assertNotIn("--dir", smoke_prefix)
        self.assertEqual(build_prefix, smoke_prefix)
        self.assertEqual(build_mounts, smoke_mounts)
        self.assertEqual(set(build_env), set(smoke_env))
        self.assertEqual(build_env["PATH"], smoke_env["PATH"])
        self.assertEqual(build_env["LANG"], smoke_env["LANG"])
        self.assertEqual(build_env["HOME"], "/tmp/home")
        self.assertEqual(smoke_env["HOME"], "/work/home")
        self.assertEqual(build_env["TMPDIR"], "/tmp")
        self.assertEqual(smoke_env["TMPDIR"], "/work/tmp")
        self.assertEqual(build_chdir, "/")
        self.assertEqual(smoke_chdir, "/work")
        self.assertEqual(build_target, smoke_target)

    def test_accepts_only_the_installed_smoke_commands(self):
        self.install()
        fake, log = self.fake_bwrap()
        commands = (
            ("bin/intcad", ("--version",)),
            ("bin/intcad-cli", ("--version",)),
            ("bin/intcad-cli", (
                "run", "box.json", "--save", "part.solidcraft",
                "--json-out", "first.json",
            )),
            ("bin/intcad-cli", (
                "eval", "part.solidcraft", "--json-out", "reopened.json",
            )),
        )
        for binary, arguments in commands:
            with self.subTest(binary=binary, arguments=arguments), \
                    patch.object(runner, "BWRAP", str(fake)):
                log.unlink(missing_ok=True)
                status, error = self.main_status(self.protocol(binary, *arguments))
                self.assertEqual(status, 0, error)
                records = [
                    json.loads(line)
                    for line in log.read_text(encoding="utf-8").splitlines()
                ]
                versions = [record for record in records if record["version"]]
                sandboxes = [
                    record for record in records if not record["version"]
                ]
                self.assertEqual(len(versions), 1)
                self.assertEqual(len(sandboxes), 1)
                record = sandboxes[0]
                self.assertLessEqual(set(record["env"]), {"PATH", "LC_CTYPE"})
                self.assertEqual(record["env"]["PATH"], "/usr/bin:/bin")
                self.assertNotIn(self.sentinel_env, record["env"])
                argv = record["argv"]
                self.assertIn("--clearenv", argv)
                self.assertIn("--unshare-all", argv)
                self.assertIn("--unshare-user", argv)
                self.assertIn("--unshare-cgroup", argv)
                self.assertIn("--as-pid-1", argv)
                self.assertIn("--die-with-parent", argv)
                self.assertIn("--new-session", argv)
                self.assertIn("--seccomp", argv)
                self.assertEqual(argv[argv.index("--uid") + 1], "65532")
                self.assertEqual(argv[argv.index("--gid") + 1], "65532")
                self.assertIn("--cap-drop", argv)
                readonly = [
                    (argv[index + 1], argv[index + 2])
                    for index, value in enumerate(argv)
                    if value == "--ro-bind"
                ]
                writable = [
                    (argv[index + 1], argv[index + 2])
                    for index, value in enumerate(argv)
                    if value == "--bind"
                ]
                self.assertIn((str(self.root), "/install"), readonly)
                self.assertEqual(writable, [(str(self.work), "/work")])
                self.assertEqual(argv[argv.index("--") + 1:], [
                    f"/install/{binary}", *arguments,
                ])
                environment = []
                for index, value in enumerate(argv):
                    if value == "--setenv":
                        environment.extend(argv[index + 1:index + 3])
                self.assertEqual(
                    environment,
                    ["PATH", "/usr/bin:/bin", "HOME", "/work/home",
                     "TMPDIR", "/work/tmp", "LANG", "C.UTF-8"],
                )

    def test_refuses_protocol_variants_before_starting_isolation(self):
        self.install()
        fake, log = self.fake_bwrap()
        valid = self.protocol("bin/intcad", "--version")
        invalid = [
            ["--protocol", "2"] + valid[2:],
            ["1"] + valid[2:],
            valid[:3] + ["install"] + valid[4:],
            valid[:5] + ["work"] + valid[6:],
            valid + ["--version"],
            valid[:-1] + ["--version", "--json-out", "first.json"],
            valid[:-2] + ["bin/other", "--version"],
            self.protocol("bin/intcad-cli", "--help"),
            self.protocol("bin/intcad-cli", "run", "box.json"),
            self.protocol("bin/intcad", "--version", work=self.version_work,
                          root=self.root / "bin"),
        ]
        for argv in invalid:
            with self.subTest(argv=argv), patch.object(
                    runner, "BWRAP", str(fake),
            ):
                log.unlink(missing_ok=True)
                status, _ = self.main_status(argv)
                self.assertNotEqual(status, 0)
                self.assertFalse(log.exists())

    def assert_refused_without_isolation(self, label, argv, fake, log):
        with self.subTest(label):
            log.unlink(missing_ok=True)
            with patch.object(runner, "BWRAP", str(fake)):
                status, _ = self.main_status(argv)
            self.assertNotEqual(status, 0)
            self.assertFalse(log.exists(), "isolation was contacted")

    def test_refuses_untrusted_root_work_and_installed_targets(self):
        self.install()
        fake, log = self.fake_bwrap()
        argv = self.protocol("bin/intcad", "--version")

        real_root = self.runner_temp / "real-install"
        self.root.rename(real_root)
        self.root.symlink_to(real_root.name, target_is_directory=True)
        self.assert_refused_without_isolation("root symlink", argv, fake, log)
        self.root.unlink()
        real_root.rename(self.root)

        real_work = self.runner_temp / "real-work"
        self.work.rename(real_work)
        self.work.symlink_to(real_work, target_is_directory=True)
        self.assert_refused_without_isolation("work symlink", argv, fake, log)
        self.work.unlink()
        real_work.rename(self.work)

        (self.work / "home").rmdir()
        self.assert_refused_without_isolation("missing work home", argv, fake, log)
        (self.work / "home").mkdir(mode=0o777)

        (self.root / "bin" / "intcad").chmod(0o644)
        self.assert_refused_without_isolation("wrong binary mode", argv, fake, log)
        (self.root / "bin" / "intcad").chmod(0o755)

        (self.root / "bin" / "intcad").unlink()
        (self.root / "bin" / "intcad").symlink_to("intcad-cli")
        self.assert_refused_without_isolation("binary symlink", argv, fake, log)

    def test_refuses_non_x86_64_architecture_before_isolation(self):
        self.install()
        fake, log = self.fake_bwrap()
        with patch.object(runner, "ARCH", "aarch64"), patch.object(
                runner, "BWRAP", str(fake),
        ):
            status, _ = self.main_status(
                self.protocol("bin/intcad", "--version"),
            )
        self.assertNotEqual(status, 0)
        self.assertFalse(log.exists())

    def test_refuses_missing_unsupported_or_broken_isolation(self):
        marker = self.runner_temp / "direct-execution"
        desktop = f"#!/bin/sh\necho executed > {marker}\n".encode()
        self.install(desktop=desktop)
        argv = self.protocol("bin/intcad", "--version")

        with patch.object(runner, "BWRAP", str(self.runner_temp / "absent")):
            status, _ = self.main_status(argv)
        self.assertNotEqual(status, 0)
        self.assertFalse(marker.exists())

        unsupported, log = self.fake_bwrap(version="bubblewrap 0.4.0\n")
        log.unlink(missing_ok=True)
        with patch.object(runner, "BWRAP", str(unsupported)):
            status, _ = self.main_status(argv)
        self.assertNotEqual(status, 0)
        self.assertTrue(log.exists())
        records = [
            json.loads(line)
            for line in log.read_text(encoding="utf-8").splitlines()
        ]
        self.assertEqual([record["version"] for record in records], [True])
        self.assertFalse(marker.exists())

        broken, log = self.fake_bwrap(exit_code=1)
        log.unlink(missing_ok=True)
        with patch.object(runner, "BWRAP", str(broken)):
            status, _ = self.main_status(argv)
        self.assertNotEqual(status, 0)
        self.assertTrue(log.exists())
        records = [
            json.loads(line)
            for line in log.read_text(encoding="utf-8").splitlines()
        ]
        self.assertEqual([record["version"] for record in records], [True, False])
        self.assertFalse(marker.exists())

    def test_does_not_change_installed_or_scratch_modes(self):
        self.install()
        fake, _ = self.fake_bwrap()
        before = {
            path: path.stat().st_mode & 0o777
            for path in (
                self.root, self.root / "bin", self.root / "bin" / "intcad",
                self.work, self.work / "home", self.work / "tmp",
            )
        }
        with patch.object(runner, "BWRAP", str(fake)):
            status, error = self.main_status(
                self.protocol("bin/intcad", "--version"),
            )
        self.assertEqual(status, 0, error)
        after = {
            path: path.stat().st_mode & 0o777
            for path in (
                self.root, self.root / "bin", self.root / "bin" / "intcad",
                self.work, self.work / "home", self.work / "tmp",
            )
        }
        self.assertEqual(after, before)


@unittest.skipUnless(
    os.environ.get("INTCAD_TEST_BWRAP") == "/usr/bin/bwrap"
    and Path("/usr/bin/bwrap").is_file(),
    "set INTCAD_TEST_BWRAP=/usr/bin/bwrap for real launcher boundary tests",
)
class ActualLauncherTests(LauncherFixture):
    def install_runnable(self, *, background=False, flood=0, sleep=0):
        self.install(
            desktop=self.boundary_probe(
                f"intcad {payload.PRODUCT_VERSION}",
                background=background, flood=flood, sleep=sleep,
            ),
            cli=self.cli_probe(f"intcad-cli {payload.PRODUCT_VERSION}"),
        )

    def fail_details_text(self):
        for path in (self.version_work / "probe-failure",
                     self.work / "probe-failure"):
            if path.exists():
                return path.read_text(encoding="utf-8")
        return ""

    def fail_details(self, error):
        self.fail(f"{error}: {self.fail_details_text()}")

    def assert_no_probe_failure(self):
        self.assertFalse((self.version_work / "probe-failure").exists())
        self.assertFalse((self.work / "probe-failure").exists())

    def test_controller_protocol_runs_versions_and_save_reopen(self):
        self.install_runnable()
        launcher = self.copied_launcher()
        try:
            desktop = consumer._installed_version(
                launcher, self.root, self.version_work, "bin/intcad",
                f"intcad {payload.PRODUCT_VERSION}",
            )
            cli = consumer._installed_version(
                launcher, self.root, self.version_work, "bin/intcad-cli",
                f"intcad-cli {payload.PRODUCT_VERSION}",
            )
            check = consumer._cli_save_reopen(
                launcher, self.root, self.work,
            )
        except (consumer.Refused, subprocess.SubprocessError) as error:
            self.fail_details(error)
        self.assertEqual(desktop, f"intcad {payload.PRODUCT_VERSION}")
        self.assertEqual(cli, f"intcad-cli {payload.PRODUCT_VERSION}")
        self.assertEqual(check["id"], "cli-save-reopen")
        self.assertEqual(check["saveVolumesMm3"], [SAVE_VOLUME])
        self.assertEqual(check["reopenVolumesMm3"], [SAVE_VOLUME])
        self.assert_no_probe_failure()

    def test_copied_launcher_clears_inherited_environment_and_host_files(self):
        self.install_runnable()
        launcher = self.copied_launcher()
        result = self.run_copied(launcher, "bin/intcad", "--version")
        self.assertEqual(
            result.returncode, 0,
            result.stderr.decode("utf-8", "replace") + self.fail_details_text(),
        )
        self.assertEqual(
            result.stdout.decode("utf-8"),
            f"intcad {payload.PRODUCT_VERSION}\n",
        )
        self.assert_no_probe_failure()

    def test_background_fixture_process_is_terminated_on_success(self):
        self.install_runnable(background=True)
        launcher = self.copied_launcher()
        try:
            consumer._installed_version(
                launcher, self.root, self.version_work, "bin/intcad",
                f"intcad {payload.PRODUCT_VERSION}",
            )
        except consumer.Refused as error:
            self.fail_details(error)
        self.assertTrue((self.version_work / "started").exists())
        time.sleep(2.0)
        self.assertFalse((self.version_work / "late").exists())

    def test_output_overflow_fails_and_stays_bounded(self):
        self.install_runnable(flood=4096)
        launcher = self.copied_launcher()
        result = self.run_copied(launcher, "bin/intcad", "--version")
        self.assertNotEqual(result.returncode, 0)
        self.assertLessEqual(len(result.stdout), runner.VERSION_OUTPUT_LIMIT)

    def test_wall_clock_timeout_kills_descendants(self):
        self.install_runnable(background=True, sleep=30)
        code = (
            "import sys; "
            f"sys.path.insert(0, {str(HERE)!r}); "
            "import linux_tar_smoke_runner as runner; "
            "sys.exit(runner.main(sys.argv[1:], timeout=1))"
        )
        environment = {
            "PATH": "/usr/bin:/bin",
            "HOME": str(self.version_work / "home"),
            "TMPDIR": str(self.version_work / "tmp"),
            "LANG": "C.UTF-8",
            self.sentinel_env: "host-only",
        }
        started = time.monotonic()
        result = subprocess.run(
            [
                sys.executable, "-c", code,
                "--protocol", "1", "--root", str(self.root),
                "--work", str(self.version_work),
                "--", "bin/intcad", "--version",
            ],
            cwd=str(self.version_work), env=environment,
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, timeout=20,
        )
        elapsed = time.monotonic() - started
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b"trusted runner timed out", result.stderr)
        self.assertLess(elapsed, 10)
        self.assertTrue((self.version_work / "started").exists())
        time.sleep(2.0)
        self.assertFalse((self.version_work / "late").exists())

    def test_controller_first_cutoff_kills_real_sandbox_and_descendants(self):
        self.install_runnable(background=True, sleep=30)
        launcher = self.copied_launcher()
        started_at = time.monotonic()
        with patch.object(consumer, "SMOKE_TIMEOUT", 1):
            with self.assertRaisesRegex(consumer.Refused, "^trusted runner timed out$"):
                consumer._bounded_runner(
                    launcher, self.root, self.version_work, "bin/intcad",
                    ("--version",), consumer.MAX_VERSION_OUTPUT,
                )
        elapsed = time.monotonic() - started_at
        self.assertLess(elapsed, 10)
        self.assertTrue((self.version_work / "started").exists())
        time.sleep(2.5)
        self.assertFalse((self.version_work / "late").exists())

    def test_copied_launcher_refuses_disallowed_arguments(self):
        self.install_runnable()
        launcher = self.copied_launcher()
        result = self.run_copied(launcher, "bin/intcad", "--help")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, b"")


if __name__ == "__main__":
    unittest.main()
