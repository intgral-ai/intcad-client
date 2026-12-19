"""Exercise the trusted bootstrap with a runner Rustup outside private homes."""
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from desktop_build_run import install_toolchain


# Stand in only for the networked Rustup distribution. Model the self-update
# check after installation; the controller still launches real subprocesses.
RUSTUP_FIXTURE = r"""
import os
import sys
from pathlib import Path

scratch = Path.cwd()
assert Path(os.environ["HOME"]) == scratch / "home"
assert Path(os.environ["CARGO_HOME"]) == scratch / "cargo"
assert Path(os.environ["RUSTUP_HOME"]) == scratch / "rustup"
assert "GH_TOKEN" not in os.environ
cargo_home = Path(os.environ["CARGO_HOME"])
bin_dir = scratch / "rustup/toolchains/1.99.1-x86_64-unknown-linux-gnu/bin"
args = sys.argv[1:]
if args[:2] == ["toolchain", "install"]:
    assert args[2:5] == ["1.99.1", "--profile", "minimal"]
    assert not bin_dir.exists()
    if Path(sys.argv[0]).with_name("fail-install").exists():
        sys.exit(37)
    bin_dir.mkdir(parents=True)
    for name, version in (
        ("rustc", "rustc 1.99.1\nrelease: 1.99.1\nhost: x86_64-unknown-linux-gnu"),
        ("cargo", "cargo 1.99.1"),
    ):
        tool = bin_dir / name
        tool.write_text(f"#!{sys.executable}\nprint({version!r})\n")
        tool.chmod(0o755)
    if "--no-self-update" not in args and not (cargo_home / "bin/rustup").exists():
        sys.exit(f"rustup is not installed at '{cargo_home}'")
elif args == ["which", "--toolchain", "1.99.1", "cargo"] and (bin_dir / "cargo").is_file():
    print(bin_dir / "cargo")
else:
    sys.exit(66)
"""


class TrustedBootstrapTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.scratch = root / "private"
        self.scratch.mkdir()
        self.hosted_bin = root / "runner/.cargo/bin"
        self.hosted_bin.mkdir(parents=True)
        rustup = self.hosted_bin / "rustup"
        rustup.write_text(f"#!{sys.executable}\n" + RUSTUP_FIXTURE, encoding="utf-8")
        rustup.chmod(0o755)
        env = patch.dict(os.environ, {"PATH": str(self.hosted_bin), "GH_TOKEN": "not-for-bootstrap"})
        env.start()
        self.addCleanup(env.stop)

    def test_runner_rustup_installs_and_reports_from_clean_private_homes(self):
        try:
            env, toolchain, facts = install_toolchain(self.scratch)
        except subprocess.CalledProcessError as error:
            self.fail(f"trusted Rustup bootstrap exited {error.returncode}")
        self.assertEqual(toolchain, self.scratch / "rustup/toolchains/1.99.1-x86_64-unknown-linux-gnu")
        self.assertEqual(env["PATH"].split(":")[0], str(toolchain / "bin"))
        self.assertEqual(facts["cargo"], "cargo 1.99.1")
        self.assertFalse((self.scratch / "cargo/bin/rustup").exists())

    def test_install_failure_is_propagated_without_using_a_policy_fallback(self):
        (self.hosted_bin / "fail-install").touch()
        with self.assertRaises(subprocess.CalledProcessError) as failed:
            install_toolchain(self.scratch)
        self.assertEqual(failed.exception.returncode, 37)


if __name__ == "__main__":
    unittest.main()
