"""Build and measure the admitted Desktop/CLI, using only trusted control code."""
from __future__ import annotations

import json
import os
import platform
import re
import shutil
import subprocess
from pathlib import Path

import desktop_build_policy as policy

TARGET = "x86_64-unknown-linux-gnu"
RUST = "1.99.1"
GLIBC = "glibc 2.35"
PRODUCT_VERSION = "0.1.3"
INTERPRETER = "/lib64/ld-linux-x86-64.so.2"
APT_PACKAGES = (
    "build-essential", "pkg-config", "ca-certificates", "git",
    "libasound2-dev", "libudev-dev", "libxkbcommon-dev", "libxkbcommon-x11-dev",
    "libgtk-3-dev", "libwebkit2gtk-4.1-dev", "libsoup-3.0-dev",
    "libx11-dev", "libxcursor-dev", "libxi-dev", "libxrandr-dev", "libxrender-dev",
    "libxext-dev", "libxcb1-dev", "libwayland-dev", "libegl1-mesa-dev", "libvulkan-dev",
    "libdbus-1-dev", "libssl-dev", "cmake", "clang", "zlib1g-dev",
)


def output(*argv, **kwargs):
    return subprocess.check_output(argv, text=True, **kwargs).strip()


def runner_facts():
    host = platform.freedesktop_os_release()
    for key, value in {
        "RUNNER_OS": "Linux", "RUNNER_ARCH": "X64", "RUNNER_ENVIRONMENT": "github-hosted",
    }.items():
        policy.require(os.environ.get(key) == value, f"unexpected {key}")
    policy.require(host.get("ID") == "ubuntu" and host.get("VERSION_ID") == "22.04", "expected Ubuntu 22.04")
    policy.require(platform.machine() == "x86_64", "expected an x86_64 userland")
    policy.require(output("getconf", "GNU_LIBC_VERSION") == GLIBC, "unexpected glibc")
    policy.require(os.environ.get("ImageOS") and os.environ.get("ImageVersion"), "missing runner image identity")
    return {
        "label": "ubuntu-22.04", "environment": "github-hosted", "arch": "x86_64",
        "image_os": os.environ["ImageOS"], "image_version": os.environ["ImageVersion"], "glibc": GLIBC,
    }


def install_native_dependencies(scratch):
    sources = scratch / "jammy.list"
    sources.write_text(
        "deb https://archive.ubuntu.com/ubuntu jammy main universe\n"
        "deb https://archive.ubuntu.com/ubuntu jammy-updates main universe\n"
        "deb https://security.ubuntu.com/ubuntu jammy-security main universe\n",
        encoding="utf-8",
    )
    apt = ["sudo", "-n", "apt-get", "-o", f"Dir::Etc::sourcelist={sources}",
           "-o", "Dir::Etc::sourceparts=-", "-o", "Acquire::Retries=3"]
    subprocess.run([*apt, "-o", "APT::Update::Error-Mode=any", "update"], check=True)
    subprocess.run([*apt, "install", "-y", "--no-install-recommends", *APT_PACKAGES], check=True)
    versions = {}
    # Include libc and the actual C compiler/binutils as well as the requested dev packages.
    for package in (*APT_PACKAGES, "libc6", "libc6-dev", "gcc", "g++", "binutils"):
        record = output("dpkg-query", "-W", "-f=${db:Status-Abbrev}\t${Version}", package)
        status, version = record.split("\t", 1)
        policy.require(status.strip() == "ii" and version, f"native dependency not installed: {package}")
        versions[package] = version
    policy.require(output("getconf", "GNU_LIBC_VERSION") == GLIBC, "install changed glibc baseline")
    return versions


def install_toolchain(scratch):
    # Deliberately do not inherit Actions command files, tokens, git credentials or Cargo caches.
    home = scratch / "home"
    home.mkdir()
    env = {
        "PATH": "/usr/bin:/bin", "HOME": str(home), "LANG": "C.UTF-8",
        "RUSTUP_HOME": str(scratch / "rustup"), "CARGO_HOME": str(scratch / "cargo"),
        "CARGO_TARGET_DIR": str(scratch / "target"),
        "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_TERMINAL_PROMPT": "0",
    }
    rustup = shutil.which("rustup")
    policy.require(rustup, "runner did not provide rustup")
    subprocess.run([rustup, "toolchain", "install", RUST, "--profile", "minimal"],
                   cwd=scratch, env=env, check=True)
    cargo = output(rustup, "which", "--toolchain", RUST, "cargo", cwd=scratch, env=env)
    env["PATH"] = f"{Path(cargo).parent}:{env['PATH']}"
    rustc = output("rustc", "--version", "--verbose", cwd=scratch, env=env)
    policy.require({f"release: {RUST}", f"host: {TARGET}"} <= set(rustc.splitlines()), "wrong Rust toolchain")
    return env, {"rustc": rustc, "cargo": output("cargo", "--version", env=env), "target": TARGET}


def verify_platform(desktop, env):
    policy.require_qualification(policy.QUALIFICATION_PATH.read_bytes())
    policy.require_qualification_artifact(policy.api_get(
        f"/repos/{policy.PLATFORM}/actions/artifacts/{policy.QUALIFICATION_ARTIFACT}",
    ))
    verifier = Path(__file__).with_name("verify_qualification_ci.py").resolve()
    result = output(
        "/usr/bin/python3", "-B", verifier, policy.QUALIFICATION_PATH,
        str(policy.QUALIFICATION_RUN), str(policy.QUALIFICATION_ATTEMPT),
        cwd=desktop, env=env,
    )
    print(result, flush=True)
    return {
        "commit": policy.ENGINE_REV, "repository": policy.PLATFORM,
        "run_id": policy.QUALIFICATION_RUN, "run_attempt": policy.QUALIFICATION_ATTEMPT,
        "artifact_id": policy.QUALIFICATION_ARTIFACT, "record_sha256": policy.QUALIFICATION_SHA256,
    }


def binary_evidence(binary, env, scratch):
    version = output(binary, "--version", cwd=scratch, env=env, timeout=30)
    policy.require(version == f"{binary.name} {PRODUCT_VERSION}", f"wrong version: {binary.name}")
    program_headers = output("readelf", "-lW", binary, env=env)
    policy.require(f"[Requesting program interpreter: {INTERPRETER}]" in program_headers, "wrong ELF interpreter")
    # ldd can report unresolved relocations and still exit successfully.
    loader = output("ldd", "-r", binary, env=env, stderr=subprocess.STDOUT, timeout=30)
    policy.require(loader and not re.search(r"not found|undefined symbol", loader), f"loader failed for {binary.name}")
    return {
        "version": version, "interpreter": INTERPRETER,
        "loader": [re.sub(r" \(0x[0-9a-f]+\)$", "", line.strip()) for line in loader.splitlines()],
    }


def test_native_save(cli, scratch, env):
    fixture = scratch / "native-smoke"
    fixture.mkdir()

    def call(*args):
        subprocess.run([cli, *args], cwd=fixture, env=env, check=True, timeout=60)

    def measure(model, result, expected):
        call("eval", model, "--json-out", result)
        return policy.measured_volumes(json.loads((fixture / result).read_bytes()), expected)

    (fixture / "box.json").write_text(
        '{"commands":[{"command":"solid.box","params":{"length":10,"width":20,"height":30}}]}',
        encoding="utf-8",
    )
    (fixture / "update.json").write_text(
        '{"commands":[{"command":"solid.box","params":{"length":2,"width":3,"height":4,"corner":[30,0,0]}},'
        '{"command":"file.save","params":{"path":"part.solidcraft"}}]}',
        encoding="utf-8",
    )
    call("run", "box.json", "--save", "part.solidcraft", "--json-out", "first.json")
    part = fixture / "part.solidcraft"
    first = part.read_bytes()
    first_sha = policy.sha256(part)
    reopened = measure("part.solidcraft", "reopened.json", [6000])
    call("run", "update.json", "--in", "part.solidcraft", "--json-out", "updated.json")
    updated = measure("part.solidcraft", "after-write.json", [6000, 24])
    backup = fixture / "part.solidcraft.bak"
    policy.require(backup.read_bytes() == first and part.read_bytes() != first, "backup/updated bytes differ from contract")
    shutil.copyfile(backup, fixture / "backup.solidcraft")
    previous = measure("backup.solidcraft", "backup.json", [6000])
    return [
        {"id": "cli-native-save-reopen", "status": "passed", "volumes_mm3": reopened, "sha256": first_sha},
        {"id": "cli-native-update-reopen", "status": "passed", "volumes_mm3": updated, "sha256": policy.sha256(part)},
        {"id": "cli-native-backup-exact-reopen", "status": "passed", "volumes_mm3": previous,
         "sha256": policy.sha256(backup)},
    ]


def main():
    run = policy.run_facts()
    candidate = Path(os.environ["GITHUB_WORKSPACE"]) / "candidate"
    desktop = candidate / "desktop"
    policy.verify_checkout(candidate)
    runner = runner_facts()
    temp = Path(os.environ["RUNNER_TEMP"])
    scratch = temp / "intcad-desktop-build"
    out = temp / "intcad-desktop-evidence"
    scratch.mkdir(mode=0o700)
    env, toolchain = install_toolchain(scratch)
    qualification = verify_platform(desktop, env)
    native_dependencies = install_native_dependencies(scratch)

    subprocess.run(["cargo", "fetch", "--locked", "--target", TARGET], cwd=desktop, env=env, check=True)
    metadata = scratch / "cargo-metadata.json"
    with metadata.open("xb") as file:
        subprocess.run(["cargo", "metadata", "--format-version", "1", "--filter-platform", TARGET,
                        "--locked", "--offline"], cwd=desktop, env=env, check=True, stdout=file)
    engine = policy.resolved_engine(json.loads(metadata.read_bytes()))
    subprocess.run(
        ["cargo", "build", "--release", "--target", TARGET, "--locked", "--offline",
         "-p", "solidcraft", "-p", "solidcraft-cli", "--bin", "intcad", "--bin", "intcad-cli"],
        cwd=desktop, env=env, check=True,
    )
    policy.verify_checkout(candidate)

    out.mkdir(mode=0o700)
    for name in policy.BINARIES:
        shutil.copyfile(Path(env["CARGO_TARGET_DIR"]) / TARGET / "release" / name, out / name)
        (out / name).chmod(0o700)
    policy.require_artifact(out, policy.BINARIES)
    binaries = {}
    for name in policy.BINARIES:
        binary = out / name
        binaries[name] = {
            "sha256": policy.sha256(binary), "bytes": binary.stat().st_size,
            **binary_evidence(binary, env, scratch),
        }
    tests = test_native_save(out / "intcad-cli", scratch, env)
    for name, info in binaries.items():
        policy.require(policy.sha256(out / name) == info["sha256"], f"staged binary changed: {name}")
    inventory = {
        "schema": "intcad-desktop-build/1", "run": run,
        "candidate": {"ref": policy.SOURCE_REF, "commit": policy.SOURCE_COMMIT,
                      "tree": policy.SOURCE_TREE, "lock_sha256": policy.LOCK_SHA256},
        "qualification": qualification,
        "build": {"runner": runner, "toolchain": toolchain, "apt_packages": native_dependencies,
                  "profile": "release", "features": "default", "engine_source": engine,
                  "cargo_metadata_sha256": policy.sha256(metadata)},
        "binaries": binaries, "tests": tests,
        "artifact": {"name": policy.ARTIFACT_NAME, "members": list(policy.MEMBERS)},
    }
    with (out / "inventory.json").open("x", encoding="utf-8") as file:
        json.dump(inventory, file, indent=2, sort_keys=True)
        file.write("\n")
    policy.require_artifact(out)


if __name__ == "__main__":
    main()
