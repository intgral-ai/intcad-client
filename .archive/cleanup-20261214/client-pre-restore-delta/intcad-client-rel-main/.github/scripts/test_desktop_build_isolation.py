"""Boundary tests use only disposable files, a harmless command and no product."""
import hashlib
import os
import shutil
import socket
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import desktop_build_fetch as fetch
import desktop_build_isolation as isolation
import desktop_build_policy as policy
import desktop_build_run as build


class BindSourceAccessTests(unittest.TestCase):
    def test_access_check_only_interprets_the_host_probe_exit_codes(self):
        box = isolation.Sandbox("/usr/bin/bwrap", "/filter", launcher=("/usr/bin/sudo", "-n", "-u", "nobody", "--"))
        for code, expected in ((0, "reachable"), (42, "unreachable"), (1, "unchecked")):
            with self.subTest(code=code), patch.object(isolation.subprocess, "run", return_value=Mock(returncode=code)) as run:
                self.assertEqual(box.bind_source_access(Path("/trusted/cache")), expected)
                cmd = run.call_args.args[0]
                self.assertEqual(tuple(cmd[:len(box.launcher)]), box.launcher)
                self.assertEqual(cmd[-1], "/trusted/cache")
                self.assertNotIn("/trusted/cache", cmd[-3])
                self.assertEqual(run.call_args.kwargs["env"], {"PATH": isolation.PATH})
                self.assertEqual(run.call_args.kwargs["stdout"], isolation.subprocess.DEVNULL)
                self.assertEqual(run.call_args.kwargs["stderr"], isolation.subprocess.DEVNULL)


class ProducerHandoffTests(unittest.TestCase):
    def test_copies_regular_bytes_without_sharing_the_producer_inode(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "release").mkdir()
            original = root / "release/intcad"
            original.write_bytes(b"reviewed build output")
            os.link(original, root / "cargo-hardlink")
            output = root / "tested"
            isolation.copy_regular(root, "release/intcad", output)
            self.assertEqual(output.read_bytes(), b"reviewed build output")
            self.assertNotEqual(original.stat().st_ino, output.stat().st_ino)
            original.write_bytes(b"new producer bytes")
            self.assertEqual(output.read_bytes(), b"reviewed build output")

    def test_rejects_linked_ancestors_nonregular_and_empty_output(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "parent").mkdir()
            (root / "parent/file").write_bytes(b"bytes")
            (root / "linked").symlink_to("parent", target_is_directory=True)
            (root / "link").symlink_to("parent/file")
            os.mkfifo(root / "pipe")
            (root / "empty").touch()
            for name in ("linked/file", "link", "pipe", "empty", "../file", "absent"):
                with self.subTest(name=name), self.assertRaises(policy.PolicyError):
                    isolation.copy_regular(root, name, root / "destination")
                self.assertFalse((root / "destination").exists())

    def test_refuses_artifact_if_any_binary_differs_from_tested_bytes(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            tested = root / "tested"
            tested.mkdir()
            expected = {}
            for name in ("intcad", "intcad-cli"):
                blob = name.encode()
                (tested / name).write_bytes(blob)
                expected[name] = {"sha256": hashlib.sha256(blob).hexdigest(), "bytes": len(blob)}
            out = root / "out"
            build.publish_binaries(tested, out, expected)
            self.assertEqual((out / "intcad-cli").read_bytes(), b"intcad-cli")
            (tested / "intcad-cli").write_bytes(b"other")
            with self.assertRaises(policy.PolicyError):
                build.publish_binaries(tested, root / "refused", expected)


class BinaryEvidenceTests(unittest.TestCase):
    def evidence(self, name, version):
        binary = f"/tested/{name}"
        # Stand in for the sandbox command outputs, not the evidence gate.
        responses = {
            "binary version": f"{name} {version}\n",
            "ELF inspection": "[Requesting program interpreter: /lib64/ld-linux-x86-64.so.2]\n",
            "loader inspection": "libc.so.6 => /lib/x86_64-linux-gnu/libc.so.6 (0x1234)\n",
        }

        def run(label, argv, **kwargs):
            if label == "binary version":
                self.assertEqual(argv, [binary, "--version"])
            return responses[label].encode()

        sandbox = Mock(spec=isolation.Sandbox)
        sandbox.run.side_effect = run
        return build.binary_evidence(sandbox, Path("/controller/tested"), name)

    def test_accepts_exact_0_1_4_for_each_binary(self):
        for name in ("intcad", "intcad-cli"):
            with self.subTest(name=name):
                self.assertEqual(self.evidence(name, "0.1.4")["version"], f"{name} 0.1.4")

    def test_rejects_0_1_3_and_non_exact_0_1_4_for_each_binary(self):
        for name in ("intcad", "intcad-cli"):
            for version in ("0.1.3", "0.1.40", "0.1.4-beta.1"):
                with self.subTest(name=name, version=version), self.assertRaisesRegex(
                    policy.PolicyError, f"wrong version: {name}$",
                ):
                    self.evidence(name, version)


class FetchPolicyTests(unittest.TestCase):
    def test_only_fixed_public_https_connect_targets_are_accepted(self):
        for host in ("github.com", "index.crates.io", "static.crates.io"):
            self.assertEqual(fetch.connect_host(f"CONNECT {host}:443 HTTP/1.1\r\n".encode()), host)
        for request in (
            b"GET https://github.com/ HTTP/1.1\r\n",
            b"CONNECT localhost:443 HTTP/1.1\r\n",
            b"CONNECT 169.254.169.254:443 HTTP/1.1\r\n",
            b"CONNECT github.com:80 HTTP/1.1\r\n",
            b"CONNECT github.com.example.com:443 HTTP/1.1\r\n",
        ):
            with self.subTest(request=request):
                self.assertIsNone(fetch.connect_host(request))


@unittest.skipUnless(os.environ.get("INTCAD_TEST_BWRAP"), "set INTCAD_TEST_BWRAP for real namespace tests")
class ActualSandboxTests(unittest.TestCase):
    def sandbox(self, root):
        system = [("/nix/store", "/nix/store")] if Path("/nix/store").exists() else None
        seccomp = root / "sandbox.bpf"
        isolation.write_seccomp(seccomp)
        return isolation.Sandbox(Path(os.environ["INTCAD_TEST_BWRAP"]), seccomp,
                                 shell=shutil.which("sh"), system=system,
                                 watchdog=shutil.which("timeout"))

    def test_mounts_identity_workflow_channels_network_and_descendant_lifetime(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            private = root / "runner-identity"
            private.write_bytes(b"local test marker")
            producer = root / "producer"
            producer.mkdir()
            binaries = root / "controller-bytes"
            binaries.mkdir()
            (binaries / "intcad").write_bytes(b"immutable")
            box = self.sandbox(root)
            python = Path(shutil.which("python3")).resolve()
            names = ("user", "mnt", "pid", "net", "ipc", "uts", "cgroup")
            host = [os.readlink(f"/proc/self/ns/{name}") for name in names]
            task = """
import os, socket, sys
assert os.getpid() == 1
assert (os.getuid(), os.getgid()) == (65532, 65532)
status = dict(field.split(":", 1) for field in open("/proc/self/status") if ":" in field)
assert status["Seccomp"].strip() == "2" and status["NoNewPrivs"].strip() == "1"
assert all(os.readlink(f"/proc/self/ns/{n}") != expected for n, expected in
           zip(("user", "mnt", "pid", "net", "ipc", "uts", "cgroup"), sys.argv[2:]))
assert not os.path.exists(sys.argv[1])
assert not any(k.startswith(("GITHUB_", "ACTIONS_")) or k == "GH_TOKEN" for k in os.environ)
assert {n for _, n in socket.if_nameindex()} == {"lo"}
assert os.path.exists("/tested/intcad")
assert os.statvfs("/tested").f_flag & os.ST_RDONLY
assert not os.statvfs("/work").f_flag & os.ST_RDONLY
assert os.listdir("/work") == []
assert os.access(os.environ["HOME"], os.W_OK)
assert os.getuid() != 0
print("namespace-probe-ok")
"""
            with patch.dict(os.environ, {"GITHUB_ENV": str(private), "GH_TOKEN": "test-marker"}):
                stdout = box.run("probe", [python, "-I", "-c", task, str(private), *host],
                                 readonly={binaries: "/tested"}, writable={producer: "/work"}, limit=128)
            self.assertEqual(stdout, b"namespace-probe-ok\n")
            self.assertEqual(private.read_bytes(), b"local test marker")
            desc = """
import os, time
if os.fork() == 0:
    open("/work/ready", "w").close()
    time.sleep(1)
    open("/work/late", "w").close()
else:
    while not os.path.exists("/work/ready"):
        time.sleep(.01)
"""
            box.run("lifetime probe", [python, "-I", "-c", desc], writable={producer: "/work"}, timeout=5)
            self.assertTrue((producer / "ready").exists())
            time.sleep(1.2)
            self.assertFalse((producer / "late").exists())

    def test_fetch_socket_is_opt_in_and_connects_to_benign_fixture(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            path = root / "broker.sock"
            python = Path(shutil.which("python3")).resolve()
            box = self.sandbox(root)
            forward, fixture = socket.socketpair()
            with forward, fixture, patch.object(fetch, "public_connection", return_value=forward) as connector:
                fixture.sendall(b"benign response")
                fixture.shutdown(socket.SHUT_WR)
                task = """
import socket
with socket.socket(socket.AF_UNIX) as proxy:
    proxy.connect("/fetch.sock")
    proxy.sendall(b"CONNECT github.com:443 HTTP/1.1\\r\\n\\r\\n")
    proxy.shutdown(socket.SHUT_WR)
    print(proxy.makefile("rb").read().decode("ascii"))
"""
                with fetch.dependency_proxy(path):
                    out = box.run("fetch socket probe", [python, "-I", "-c", task],
                                  readonly={path: "/fetch.sock"}, limit=256, timeout=5)
                    box.run("offline socket absence", [python, "-I", "-c",
                            "import os; assert not os.path.exists('/fetch.sock')"], timeout=5)
                self.assertEqual(out, b"HTTP/1.1 200 Connection Established\r\n\r\nbenign response\n")
                connector.assert_called_once_with("github.com")
                self.assertFalse(path.exists())


if __name__ == "__main__":
    unittest.main()
