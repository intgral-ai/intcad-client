"""Private Windows/macOS compile-link-smoke evidence; not package qualification."""
from __future__ import annotations

import json
import hashlib
import os
import platform
import shutil
import stat
import subprocess
import sys
import time
import uuid
from pathlib import Path, PurePosixPath
from zipfile import ZipFile

import desktop_build_cache as desktop_cache
import desktop_build_policy as policy
import windows_crt_imports as crt


RUST = policy.RUST_TOOLCHAIN
NATIVE = {
    "windows-2025": ("Windows", "X64", "AMD64", "x86_64-pc-windows-msvc", ".exe"),
    "macos-15": ("macOS", "ARM64", "arm64", "aarch64-apple-darwin", ""),
}
WINDOWS_SDK = r"""
$ErrorActionPreference = 'Stop'
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$msvc = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if ($LASTEXITCODE -ne 0 -or -not $msvc) { throw 'Missing native MSVC tools' }
$rc = Get-ChildItem -Path "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\rc.exe" -File
if (-not $rc) { throw 'Missing Windows SDK resource compiler' }
"""


REGULAR_MODES = {b"100644", b"100755"}
# Link the C runtime statically on Windows so intcad.exe and intcad-cli.exe
# start on a machine without the VC++ redistributable, as v0.1.3 did
# (intgral-ai/intcad packaging/windows/package.ps1 at v0.1.3, lines 76-80).
# The flag is scoped to the target triple, so build scripts and proc macros
# keep the host's default runtime.
NATIVE_RUSTFLAGS = {
    "windows-x64": {"CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS": "-C target-feature=+crt-static"},
}


def _git_bytes(candidate, *args, input=None):
    result = subprocess.run(
        ("git", "-C", str(candidate), "-c", "core.fsmonitor=false", *args),
        input=input, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    policy.require(
        result.returncode == 0,
        "raw source Git query failed: " + result.stderr.decode("utf-8", "replace").strip(),
    )
    return result.stdout


def _tracked_path(path):
    # A NUL-delimited path may contain LF; hash-object's --stdin-paths cannot
    # represent it, so reject rather than guess. Git paths always use '/'.
    policy.require(b"\n" not in path and b"\r" not in path, "unsupported tracked source path")
    text = os.fsdecode(path)
    relative = PurePosixPath(text)
    policy.require(
        relative.parts and not relative.is_absolute()
        and not os.path.splitdrive(text)[0] and not text.startswith(("/", "\\"))
        and ".." not in relative.parts,
        "unsafe tracked source path",
    )
    return text


def _index_records(data):
    records = {}
    for record in data.split(b"\0"):
        if not record:
            continue
        header, separator, path = record.partition(b"\t")
        fields = header.split(b" ")
        policy.require(separator and len(fields) == 3 and fields[2] == b"0",
                       "invalid tracked source index record")
        mode, object_id = fields[0], fields[1]
        policy.require(mode in REGULAR_MODES, "non-regular tracked source")
        _tracked_path(path)
        policy.require(path not in records, "duplicate tracked source path")
        records[path] = (mode, object_id)
    return records


def _tree_records(data):
    records = {}
    for record in data.split(b"\0"):
        if not record:
            continue
        header, separator, path = record.partition(b"\t")
        fields = header.split(b" ")
        policy.require(separator and len(fields) == 3, "invalid tracked source tree record")
        mode, object_type, object_id = fields
        policy.require(mode in REGULAR_MODES and object_type == b"blob",
                       "non-regular tracked source")
        _tracked_path(path)
        policy.require(path not in records, "duplicate tracked source path")
        records[path] = (mode, object_id)
    return records


def verify_raw_tree(candidate):
    """Prove the checkout is exactly the HEAD tree, byte for byte.

    verify_checkout pins the commit, tree and lock, but Git's status and
    autocrlf filters can hide changed worktree bytes. Hash every index path
    without filters and permit no untracked path, including ignored outputs, so
    build products must stay outside the candidate checkout.
    """
    index = _index_records(_git_bytes(candidate, "ls-files", "--stage", "-z"))
    tree = _tree_records(_git_bytes(candidate, "ls-tree", "-r", "-z", "HEAD"))
    policy.require(index == tree, "tracked source index differs from HEAD tree")
    policy.require(not any(_git_bytes(candidate, "ls-files", "--others", "-z").split(b"\0")),
                   "unexpected untracked source path; build output must stay outside the checkout")
    paths = list(index)
    for path in paths:
        try:
            info = (candidate / _tracked_path(path)).lstat()
        except OSError as error:
            raise policy.PolicyError("missing tracked source file") from error
        policy.require(stat.S_ISREG(info.st_mode), "non-regular tracked source")
    payload = b"".join(path + b"\n" for path in paths)
    hashes = _git_bytes(candidate, "hash-object", "--stdin-paths", "--no-filters",
                        input=payload).splitlines()
    policy.require(len(hashes) == len(paths), "raw source hash count differs")
    for path, digest in zip(paths, hashes):
        policy.require(digest == index[path][1], "tracked source bytes differ from HEAD tree")


def verify_source(candidate, admitted):
    policy.require(admitted == policy.SOURCE_COMMIT, "wrong admitted source commit")
    policy.verify_checkout(candidate)
    verify_raw_tree(candidate)
    # Cargo runs in desktop/: no committed config on its search path may set
    # the environment. The raw tree check above makes these the HEAD bytes.
    policy.require_no_cargo_env(candidate, "desktop")


def child_environment(scratch, environ=None, *, platform=None, receipt=None, release):
    # Fresh local Cargo/Rustup state only; no runner tokens, workflow command
    # paths, inherited wrappers or credentials from the normal home directory.
    # The cache allowlist names only credential-free local-disk client values.
    # ``release`` is policy.release_env(): control data merged last, which may
    # neither override an allowlisted value nor be overridden by one.
    environ = os.environ if environ is None else environ
    policy.validate_release_env(release)
    home = scratch / "home"
    temporary = scratch / "tmp"
    home.mkdir()
    temporary.mkdir()
    native_keys = (
        "PATH", "PATHEXT", "COMSPEC", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "OS",
        "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "PROGRAMDATA",
        "COMMONPROGRAMFILES", "COMMONPROGRAMFILES(X86)", "PROCESSOR_ARCHITECTURE",
    )
    approved = desktop_cache.approved_local_cache(environ, platform, receipt)
    cache_env = approved[0] if approved else {}
    app_data, local_app_data = home / "appdata", home / "localappdata"
    if approved and platform == "windows-x64":
        # sccache resolves Windows known folders while building its default
        # config, even when the disk cache path has already been supplied.
        # Keep the standard profile directories present inside our fresh home;
        # explicit config paths also prevent loading any runner-profile config.
        app_data, local_app_data = home / "AppData/Roaming", home / "AppData/Local"
        app_data.mkdir(parents=True)
        local_app_data.mkdir()
        config = scratch / "sccache-config"
        config.mkdir()
        cache_env |= {
            "SCCACHE_CONF": str(config / "config.toml"),
            "SCCACHE_CACHED_CONF": str(config / "cached-config.toml"),
        }
    env = {key: environ[key] for key in native_keys if key in environ} | {
        "HOME": str(home), "USERPROFILE": str(home),
        "APPDATA": str(app_data), "LOCALAPPDATA": str(local_app_data),
        "TEMP": str(temporary), "TMP": str(temporary), "TMPDIR": str(temporary),
        "CARGO_HOME": str(scratch / "cargo"), "RUSTUP_HOME": str(scratch / "rustup"),
        "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": str(home / "empty.gitconfig"),
        "GIT_TERMINAL_PROMPT": "0", "GIT_ALLOW_PROTOCOL": "https",
    } | cache_env | NATIVE_RUSTFLAGS.get(platform, {})
    require_rustflags(env, platform)
    return policy.merge_release_env(env, release)


def require_rustflags(env, platform):
    """Require exactly this lane's target-scoped rustflags and no other source.

    Cargo uses only the first source it finds: CARGO_ENCODED_RUSTFLAGS,
    RUSTFLAGS, the target's rustflags, then build.rustflags
    (https://doc.rust-lang.org/cargo/reference/config.html#buildrustflags).
    Either of the first two would silently drop +crt-static. Windows
    variable names ignore case, so they are compared folded.
    """
    present = sorted((key.upper(), value) for key, value in env.items() if "RUSTFLAGS" in key.upper())
    policy.require(present == sorted(NATIVE_RUSTFLAGS.get(platform, {}).items()),
                   "unexpected rustflags in the native build environment")


def run(*args, cwd, env, capture=False):
    return subprocess.run(args, cwd=cwd, env=env, check=True,
                          stdout=subprocess.PIPE if capture else None,
                          encoding="utf-8", errors="replace").stdout


def runner_facts(label, scratch, env):
    runner_os, arch, machine, _, _ = NATIVE[label]
    for key, expected in {"RUNNER_OS": runner_os, "RUNNER_ARCH": arch,
                          "RUNNER_ENVIRONMENT": "github-hosted"}.items():
        policy.require(os.environ.get(key) == expected, f"unexpected {key}")
    policy.require(platform.machine() == machine, "unexpected native userland")
    image_os = os.environ.get("ImageOS")
    image_version = os.environ.get("ImageVersion")
    policy.require(image_os and image_version, "missing runner image identity")
    if runner_os == "Windows":
        policy.require(platform.version().split(".")[-1] == "26100", "expected Windows Server 2025")
        run("pwsh", "-NoProfile", "-NonInteractive", "-Command", WINDOWS_SDK, cwd=scratch, env=env)
    else:
        policy.require(platform.mac_ver()[0].partition(".")[0] == "15", "expected macOS 15")
        clang = run("xcrun", "--sdk", "macosx", "--find", "clang", cwd=scratch, env=env, capture=True)
        sdk = run("xcrun", "--sdk", "macosx", "--show-sdk-path", cwd=scratch, env=env, capture=True)
        policy.require(bool(clang.strip()) and Path(clang.strip()).is_file(), "missing Xcode SDK clang")
        policy.require(bool(sdk.strip()) and Path(sdk.strip()).is_dir(), "missing Xcode SDK")
    return {"label": label, "os": runner_os, "arch": arch, "environment": "github-hosted",
            "image_os": image_os, "image_version": image_version}


def release_command(cargo, target, target_dir):
    return [cargo, "build", "--release", "--locked", "--target", target, "--target-dir", target_dir,
            "-p", "solidcraft", "-p", "solidcraft-cli", "--bin", "intcad", "--bin", "intcad-cli"]


def release_binaries(target_dir, target, suffix):
    return tuple(target_dir / target / "release" / (name + suffix) for name in policy.BINARIES)


def build_release(env, platform, target, target_dir, desktop):
    require_rustflags(env, platform)
    run(*release_command(env["CARGO"], target, target_dir), cwd=desktop, env=env)


def require_static_crt(binary):
    """Refuse a Windows executable that imports or delay-loads a VC runtime DLL."""
    try:
        found = crt.vc_runtime_imports(binary)
    except (OSError, crt.MalformedImage) as error:
        raise policy.PolicyError(f"cannot read the imports of {binary.name}: {error}") from None
    policy.require(not found, f"{binary.name} loads {', '.join(found)}; "
                              "the static C runtime is required")


def smoke_binaries(binaries, suffix, desktop, scratch, env):
    if suffix == ".exe":
        # Fail a dynamic-runtime build early, before anything runs. This job
        # has already run candidate build scripts, so later jobs do not trust
        # this result; the control-only windows_msi stage reads the pinned
        # bytes again. The candidate's check-static-crt.ps1 is not run: it
        # would execute candidate code, and it checks neither the UCRT API
        # sets nor delay-loaded DLLs.
        for binary in binaries:
            require_static_crt(binary)
    for name, binary in zip(policy.BINARIES, binaries):
        version = run(binary, "--version", cwd=scratch, env=env, capture=True)
        policy.require(version.strip() == f"{name} {policy.PRODUCT_VERSION}", f"wrong version: {name}")
    if suffix == ".exe":
        run("pwsh", "-NoProfile", "-NonInteractive", "-File", desktop / "packaging/windows/check-icon.ps1",
            "-Path", binaries[0], cwd=scratch, env=env)


MAX_NATIVE_BINARY_BYTES = 1024 * 1024 * 1024


def packaging_binary_facts(path):
    info = path.lstat()
    policy.require(stat.S_ISREG(info.st_mode) and 0 < info.st_size <= MAX_NATIVE_BINARY_BYTES,
                   "invalid native package input")
    return {"sha256": "sha256:" + policy.sha256(path), "bytes": info.st_size}


def stage_packaging_binaries(binaries, output):
    """Copy the already-built binaries; never run Cargo or a packager."""
    output.mkdir(mode=0o700)
    pins = {}
    for source in binaries:
        expected = packaging_binary_facts(source)
        destination = output / source.name
        with source.open("rb") as incoming, destination.open("xb") as outgoing:
            shutil.copyfileobj(incoming, outgoing, length=1024 * 1024)
        policy.require(packaging_binary_facts(destination) == expected,
                       "native package payload changed while staging")
        destination.chmod(0o755)
        pins[source.name] = expected
    return pins


def verify_packaging_zip(stream, target, pins):
    """Verify the exact native payload member set and digests, without executing anything."""
    suffixes = {row[3]: row[4] for row in NATIVE.values()}
    policy.require(target in suffixes, "invalid native packaging target")
    names = {name + suffixes[target] for name in policy.BINARIES}
    policy.require(set(pins) == names, "invalid native payload pins")
    with ZipFile(stream) as archive:
        members = archive.infolist()
        policy.require(len(members) == len(names) and {entry.filename for entry in members} == names,
                       "native package payload member set mismatch")
        for entry in members:
            expected = pins[entry.filename]
            policy.require(not entry.is_dir() and entry.orig_filename == entry.filename and
                           stat.S_IFMT(entry.external_attr >> 16) in (0, stat.S_IFREG) and
                           0 < entry.file_size == expected["bytes"] <= MAX_NATIVE_BINARY_BYTES,
                           "native package payload type or size mismatch")
            with archive.open(entry) as content:
                digest = hashlib.sha256()
                for block in iter(lambda: content.read(1024 * 1024), b""):
                    digest.update(block)
            policy.require("sha256:" + digest.hexdigest() == expected["sha256"],
                           "native package payload digest mismatch")


def stop_compiler_cache(env):
    """Stop the local sccache daemon so the save step sees a complete cache."""
    wrapper = env.get("RUSTC_WRAPPER")
    if not wrapper:
        return
    try:
        subprocess.run(
            [wrapper, "--stop-server"], cwd=env["TEMP"], env=env | {"SCCACHE_NO_DAEMON": "1"},
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            timeout=30, check=False,
        )
    except (OSError, subprocess.SubprocessError):
        pass


def receipt(facts, runner, target, durations, release, cache,
            *, package_pins=None):
    document = {
        "schema": "intcad-desktop-native-smoke/1",
        "scope": "private-release-build-link-smoke",
        "run": facts,
        "candidate": {"ref": policy.SOURCE_REF, "commit": policy.SOURCE_COMMIT,
                      "tree": policy.SOURCE_TREE, "lock_sha256": policy.LOCK_SHA256},
        "runner": runner,
        # cache: "none" or "sccache". The release inputs check treats this as
        # a refusal veto only; a cold build is guaranteed by preceding policy
        # refusing any cache before candidate code runs.
        "build": {"profile": "release", "target": target, "rust": RUST, "cache": cache},
        "checks": ["release-build-link", "desktop-version", "cli-version"]
        + (["windows-static-crt", "windows-embedded-app-icon"]
           if runner["label"] == "windows-2025" else []),
        "durations_ms": durations,
        # The release values this build compiled with, and the account file's digest.
        "release": policy.release_evidence(release),
        "excluded": ["platform-qualification", "gui", "cli-save-reopen", "installer",
                     "signing-notarization", "updates", "binary-publication", "public-release"],
    }
    if package_pins is not None:
        document["package_binary_pins"] = package_pins
    return document


def main(cache_receipt=None):
    facts = policy.run_facts()
    # Before anything else: only a direct desktop-build.yml dispatch may build
    # with a compiler cache. A release run that was handed one stops here.
    if desktop_cache.compiler_cache(os.environ, cache_receipt) == "none":
        cache_receipt = None
    control = Path(__file__).resolve().parents[2]
    policy.require(policy.git(control, "rev-parse", "HEAD") == facts["workflow_sha"], "wrong control checkout")
    candidate = control.parent / "candidate"
    admitted = os.environ["INTCAD_ADMITTED_SOURCE"]
    verify_source(candidate, admitted)
    # Before any candidate code runs: the release values, from control data
    # and the admitted commit's Git object.
    release = policy.release_env(candidate)
    desktop = candidate / "desktop"
    label = os.environ["INTCAD_NATIVE_LABEL"]
    _, _, _, target, suffix = NATIVE[label]
    scratch = Path(os.environ["RUNNER_TEMP"]) / "intcad-desktop-native"
    scratch.mkdir()
    lane = "windows-x64" if suffix else "macos-arm64"
    env = child_environment(scratch, platform=lane, receipt=cache_receipt, release=release)
    cache = "sccache" if "RUSTC_WRAPPER" in env else "none"
    packaging = os.environ.get("INTCAD_NATIVE_PACKAGE_PAYLOAD") == "true"
    # A release payload is built cold; refuse before any candidate code runs.
    policy.require(not packaging or cache == "none",
                   "a release payload is built without a compiler cache")
    durations = {}

    def timed(phase, operation):
        start = time.monotonic_ns()
        try:
            return operation()
        finally:
            elapsed = (time.monotonic_ns() - start) // 1_000_000
            durations[phase] = elapsed
            print("INTCAD_NATIVE_BUILD_TIMING " + json.dumps({"phase": phase, "elapsed_ms": elapsed}), flush=True)

    runner = timed("native-environment", lambda: runner_facts(label, scratch, env))

    def install_rust():
        rustup = shutil.which("rustup")
        policy.require(rustup, "runner did not provide rustup")
        run(rustup, "toolchain", "install", RUST, "--profile", "minimal", "--no-self-update", cwd=scratch, env=env)
        for tool in ("rustc", "cargo"):
            path = run(rustup, "which", "--toolchain", RUST, tool, cwd=scratch, env=env, capture=True)
            policy.require(bool(path.strip()) and Path(path.strip()).is_file(), f"missing pinned {tool}")
            env[tool.upper()] = path.strip()
        version = run(env["RUSTC"], "-vV", cwd=scratch, env=env, capture=True)
        policy.require({f"release: {RUST}", f"host: {target}"} <= set(version.splitlines()), "wrong pinned Rust host")

    timed("toolchain", install_rust)
    target_dir = scratch / "target"
    binaries = release_binaries(target_dir, target, suffix)

    # Build scripts and the linked binaries are candidate code. Do not
    # interpret their stdout or stderr as runner workflow commands.
    marker = uuid.uuid4().hex
    print(f"::stop-commands::{marker}", flush=True)
    try:
        timed("cargo-release-build", lambda: build_release(env, lane, target, target_dir, desktop))
        pins = {path.name: packaging_binary_facts(path) for path in binaries} if packaging else {}
        timed("binary-smoke", lambda: smoke_binaries(binaries, suffix, desktop, scratch, env))
    finally:
        print(f"::{marker}::", flush=True)
        if "RUSTC_WRAPPER" in env and desktop_cache.approved_local_cache(
                os.environ, lane, cache_receipt):
            stop_compiler_cache(env)

    verify_source(candidate, admitted)
    with (scratch / "receipt.json").open("x", encoding="utf-8") as output:
        json.dump(receipt(facts, runner, target, durations, release, cache,
                          package_pins=pins if packaging else None),
                  output, indent=2, sort_keys=True)
        output.write("\n")
    if packaging:
        staged = stage_packaging_binaries(binaries, scratch / "package-payload")
        policy.require(staged == pins, "native package payload changed after smoke")
        with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as output:
            print("package_binary_pins=" + json.dumps(staged, sort_keys=True, separators=(",", ":")),
                  file=output)


if __name__ == "__main__":
    main(os.environ.get("INTCAD_CACHE_RECEIPT") if sys.argv[1:] == ["--materialized-cache"] else None)
