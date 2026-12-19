"""R4 Windows desktop build in a local Windows 11 VM, through desktop_build_native's own code.

As R3's build_windows.py, on origin/main 288df223 (#239): the phases run in
main()'s order with its functions unchanged. child_environment now sets the
target-scoped +crt-static flag itself (NATIVE_RUSTFLAGS) and require_rustflags
checks it; build_release and smoke_binaries (require_static_crt, versions,
check-icon.ps1) are main()'s own. This driver adds only the design section 4
release variables, as T3 will, and records every difference in the result.
Run from W:\\r5 with C:\\Python312\\python.exe -B.
"""
import json
import os
import platform
import shutil
import subprocess
import sys
import time
import zipfile
from pathlib import Path

ROOT = Path(r"W:\r6")
sys.path.insert(0, str(ROOT / "control/.github/scripts"))
import desktop_build_native as native  # noqa: E402
import desktop_build_policy as policy  # noqa: E402

SOURCE_COMMIT = "7ef3ad24d43fcb6eac1f9da1e132ddef3eaa2d2f"
SOURCE_TREE = "c03c9ef5a04b4f3c7ebc891ff3922d15acac7114"
LOCK_SHA256 = "070424355744486e9e0b0de34f245f0f97a1e024534ba64d404c6abddbf6e18e"
CONTROL_SHA = "288df2232939936a395aede9cedec58273bc52c8"  # the R4 binding's workflowSha
RUN_ID = 990000000061  # REHEARSAL (R4's rehearsal run)
LABEL = "windows-2025"
LANE = "windows-x64"
RELEASE_ENV = {
    "SOLIDCRAFT_RELEASE": "1",
    "SOLIDCRAFT_VERSION": "0.1.4",
    "SOLIDCRAFT_GIT_REVISION_OVERRIDE": SOURCE_COMMIT,
    "SOLIDCRAFT_WITH_MASTRA": "0",
    "INTCAD_WORKOS_PUBLIC_CLIENT_ID": "client_01M8205FBR6WS6BV934T7V0SSD",
    "INTCAD_AUTHKIT_VERIFICATION_ORIGIN": "https://cuddly-globe-52.authkit.app",
    "INTCAD_PRODUCT_HTTPS_ORIGIN": "https://api-production-02512b4a.up.railway.app",
    "SOURCE_DATE_EPOCH": "1797558846",  # R5_SOURCE_* placeholder: committer time of SOURCE_COMMIT
}
# REHEARSAL: runner_facts reads these from the GitHub runner environment.
RUNNER_ENV = {"RUNNER_OS": "Windows", "RUNNER_ARCH": "X64", "RUNNER_ENVIRONMENT": "github-hosted",
              "ImageOS": "REHEARSAL-local-win11-24h2-vm", "ImageVersion": "REHEARSAL-not-a-runner-image"}
OUT = ROOT / "out"
timings = {}


def phase(name, function, *args, **kwargs):
    started = time.monotonic()
    try:
        return function(*args, **kwargs)
    finally:
        timings[name] = round(time.monotonic() - started, 1)
        print(f"R4 phase {name}: {timings[name]} s", flush=True)


def capture(*argv, env=None, cwd=None):
    done = subprocess.run(argv, env=env, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          encoding="utf-8", errors="replace")
    return done.stdout.strip()


def main():
    candidate = ROOT / "candidate"
    desktop = candidate / "desktop"
    policy.require(policy.git(candidate, "rev-parse", "HEAD") == SOURCE_COMMIT, "wrong candidate commit")
    policy.require(policy.git(candidate, "rev-parse", "HEAD^{tree}") == SOURCE_TREE, "wrong candidate tree")
    policy.require(policy.sha256(desktop / "Cargo.lock") == LOCK_SHA256, "wrong candidate lock")
    phase("verify-raw-tree-before", native.verify_raw_tree, candidate)
    scratch = ROOT / "scratch"
    # R4: the first attempt was stopped to raise the VM pagefile; reuse its
    # finished crates in scratch/target with a fresh child environment.
    scratch.mkdir(exist_ok=True)
    for name in ("home", "tmp", "cargo", "rustup"):
        shutil.rmtree(scratch / name, ignore_errors=True)
    os.environ.update(RUNNER_ENV)
    env = native.child_environment(scratch, platform=LANE, receipt=None)
    rustflags = {k: v for k, v in env.items() if "RUSTFLAGS" in k.upper()}
    _, _, _, target, suffix = native.NATIVE[LABEL]
    runner = phase("native-environment", native.runner_facts, LABEL, scratch, env)

    def install_rust():  # desktop_build_native.main's install_rust, verbatim
        rustup = shutil.which("rustup")
        policy.require(rustup, "runner did not provide rustup")
        native.run(rustup, "toolchain", "install", native.RUST, "--profile", "minimal", "--no-self-update",
                   cwd=scratch, env=env)
        for tool in ("rustc", "cargo"):
            path = native.run(rustup, "which", "--toolchain", native.RUST, tool, cwd=scratch, env=env,
                              capture=True)
            policy.require(bool(path.strip()) and Path(path.strip()).is_file(), f"missing pinned {tool}")
            env[tool.upper()] = path.strip()
        version = native.run(env["RUSTC"], "-vV", cwd=scratch, env=env, capture=True)
        policy.require({f"release: {native.RUST}", f"host: {target}"} <= set(version.splitlines()),
                       "wrong pinned Rust host")
        return version

    rustc_version = phase("toolchain", install_rust)
    env.update(RELEASE_ENV)  # the only addition: design section 4, as T3 will
    target_dir = scratch / "target"
    binaries = native.release_binaries(target_dir, target, suffix)
    phase("cargo-release-build", native.build_release, env, LANE, target, target_dir, desktop)
    pins = {path.name: native.packaging_binary_facts(path) for path in binaries}
    phase("binary-smoke", native.smoke_binaries, binaries, suffix, desktop, scratch, env)
    versions = {name: capture(str(binary), "--version", env=env, cwd=scratch)
                for name, binary in zip(policy.BINARIES, binaries)}
    phase("verify-raw-tree-after", native.verify_raw_tree, candidate)
    facts = {"repository_id": policy.REPOSITORY_ID, "actor_id": policy.ACTOR_ID, "run_id": RUN_ID,
             "run_attempt": 1, "workflow_ref": policy.WORKFLOW_REF, "workflow_sha": CONTROL_SHA}
    durations = {k.replace("-", "_"): int(v * 1000) for k, v in timings.items()}
    receipt = native.receipt(facts, runner, target, durations)
    # The receipt names the policy's pinned candidate; this build is develop.
    receipt["candidate"] = {"ref": "refs/heads/develop", "commit": SOURCE_COMMIT, "tree": SOURCE_TREE,
                            "lock_sha256": LOCK_SHA256}
    OUT.mkdir(exist_ok=True)
    (OUT / "receipt.json").write_text(json.dumps(receipt, indent=2, sort_keys=True) + "\n")
    staged = native.stage_packaging_binaries(binaries, scratch / "package-payload")
    policy.require(staged == pins, "native package payload changed after smoke")
    archive = OUT / "intcad-native-package-payload-windows-2025.zip"
    with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as zipped:
        for name in sorted(staged):  # as upload-artifact: regular members at the root
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            with (scratch / "package-payload" / name).open("rb") as source, zipped.open(info, "w") as sink:
                shutil.copyfileobj(source, sink, 1024 * 1024)
    with archive.open("rb") as stream:
        native.verify_packaging_zip(stream, target, staged)
    vswhere = os.path.expandvars(r"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe")
    toolchain = {
        "rustc": rustc_version.splitlines(),
        "cargo": capture(env["CARGO"], "-V", env=env),
        "vs": capture(vswhere, "-latest", "-products", "*", "-format", "json"),
        "msvc": sorted(p.name for p in Path(capture(vswhere, "-latest", "-products", "*", "-property",
                                                     "installationPath")).joinpath("VC/Tools/MSVC").iterdir()),
        "windowsSdk": sorted(p.name for p in Path(os.path.expandvars(
            r"%ProgramFiles(x86)%\Windows Kits\10\bin")).iterdir() if p.name.startswith("10.")),
        "git": capture("git", "--version"), "pwsh": capture("pwsh", "-NoProfile", "-Command",
                                                           "$PSVersionTable.PSVersion.ToString()"),
        "python": sys.version, "os": platform.platform(), "windowsVersion": platform.version(),
        "cpu": os.cpu_count(),
    }
    (OUT / "build-result.json").write_text(json.dumps({
        "pins": staged, "payloadZipSha256": "sha256:" + policy.sha256(archive),
        "payloadZipBytes": archive.stat().st_size, "versions": versions, "timings_s": timings,
        "releaseEnv": RELEASE_ENV, "rustflagsFromChildEnvironment": rustflags, "runnerEnv": RUNNER_ENV,
        "runner": runner, "toolchain": toolchain, "receiptChecks": receipt["checks"],
    }, indent=1, sort_keys=True) + "\n")
    print(json.dumps({"pins": staged, "versions": versions, "rustflags": rustflags, "timings_s": timings},
                     indent=1), flush=True)


if __name__ == "__main__":
    main()
