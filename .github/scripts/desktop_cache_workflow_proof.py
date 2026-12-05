"""Bridge the Client copy ledger to the offline proof without creating early write authority."""

import io
import json
from pathlib import Path
import subprocess
import tarfile
import tempfile

from desktop_build_isolation import Sandbox, write_seccomp
import desktop_build_run as build
from desktop_cache_desktop_controller import DesktopBuildContext, qualify_traced_desktop
from desktop_cache_proof_sessions import proof_session_factories
from desktop_cache_release_launch import HOST_LAUNCHER, STOCK_SHA256
from desktop_cache_seed_volume import seed_volume
from desktop_cache_transfer import require, sha256

_STOCK_ASSET = "sccache-v0.18.0-x86_64-unknown-linux-musl"
_ARCHIVE_SHA256 = "45f1447fbe231e3037bde351ef70677dd212216c8d62ae7ca409fecc4d6acc89"
_ASSET_LIMIT = 32 * 1024 * 1024


def stage_stock_sccache(control):
    url = f"https://github.com/mozilla/sccache/releases/download/v0.18.0/{_STOCK_ASSET}.tar.gz"
    command = ["/usr/bin/curl", "--disable", "--fail", "--silent", "--location",
               "--proto", "=https", "--proto-redir", "=https", "--max-redirs", "4", "--max-time", "60",
               "--max-filesize", str(_ASSET_LIMIT), url]
    with subprocess.Popen(command, env={"PATH": "/usr/bin:/bin", "HOME": str(control)},
                          stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as download:
        # Jammy curl may not enforce --max-filesize on a response with no
        # advertised length. Consume at most one byte past our own limit.
        archive = download.stdout.read(_ASSET_LIMIT + 1)
        if len(archive) > _ASSET_LIMIT:
            download.kill()
            require(False, "stock sccache archive exceeds the download budget")
        require(download.wait(timeout=70) == 0, "stock sccache download failed")
    require(archive and sha256(archive) == _ARCHIVE_SHA256, "wrong stock sccache archive digest")
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as bundle:
        member = bundle.getmember(f"{_STOCK_ASSET}/sccache")
        require(member.isreg() and 0 < member.size <= _ASSET_LIMIT, "invalid stock sccache member")
        with bundle.extractfile(member) as source:
            data = source.read(_ASSET_LIMIT + 1)
    require(len(data) == member.size and sha256(data) == STOCK_SHA256, "wrong stock sccache payload")
    binary = control / "stock-sccache"
    with binary.open("xb") as stream:
        stream.write(data)
    binary.chmod(0o500)
    return binary


def prepare_desktop_context(candidate, run_facts):
    build.policy.verify_checkout(candidate)
    runner = build.runner_facts()
    scratch = Path(tempfile.mkdtemp(prefix="int1452-desktop-", dir="/tmp"))
    scratch.chmod(0o711)
    private = scratch / "preparation"
    private.mkdir(mode=0o700)
    native = build.install_native_dependencies(private)
    rust = scratch / "rust"
    rust.mkdir(mode=0o755)
    env, toolchain, facts = build.install_toolchain(rust)
    platform = build.verify_platform(candidate / "desktop", env)
    sccache = stage_stock_sccache(private)
    seccomp = scratch / "sandbox.bpf"
    write_seccomp(seccomp)
    return DesktopBuildContext(candidate, toolchain, Sandbox("/usr/bin/bwrap", seccomp, launcher=HOST_LAUNCHER),
                               scratch, run_facts, runner, facts, native, platform, sccache)


def run_desktop_proof(ledger, *, run, private, context, mint):
    raw = json.dumps(ledger, sort_keys=True, separators=(",", ":")).encode()
    read, write = proof_session_factories(private, run, mint)
    with seed_volume(context.scratch) as parent:
        return qualify_traced_desktop(
            make_reader=read, make_writer=write, ledger=raw, ledger_sha256=sha256(raw),
            run=run, prefix=private, cache_parent=parent, context=context,
        )
