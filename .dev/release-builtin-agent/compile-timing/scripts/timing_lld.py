r"""Independent timed cold release build of IntCAD for Windows (measurement only).

Written to take over the cancelled session's timing work without touching the old
driver or any security setting. Environment reconstruction mirrors the proven
timing_build.py (desktop_build_native allowlist rebuilt by hand + release env for
develop 95ec4065), so a variant differs from baseline A (2502 s) only where stated:

  L   : identical to A, except the MSVC linker is Rust's bundled rust-lld.
  D4  : identical to A, with the default linker and `-j 4` (parallelism control).

No Defender exclusions are added or removed. Each variant gets its own empty
target dir, home and temp; CARGO_HOME/RUSTUP_HOME are shared and already filled.
"""
import json, os, shutil, subprocess, sys, time, hashlib
from pathlib import Path

ROOT = Path(r"W:\t")
RUST = "1.99.1"
TARGET = "x86_64-pc-windows-msvc"
COMMIT = "95ec4065cdbfca23d41259d4b9c2a8ed9ffadd82"
TOOLLIB = ROOT / "rustup" / "toolchains" / "1.99.1-x86_64-pc-windows-msvc" / "lib" / "rustlib" / TARGET / "bin"
RUST_LLD = TOOLLIB / "rust-lld.exe"
RELEASE = {
    "SOLIDCRAFT_RELEASE": "1", "SOLIDCRAFT_VERSION": "0.1.4",
    "SOLIDCRAFT_GIT_REVISION_OVERRIDE": COMMIT, "SOLIDCRAFT_WITH_MASTRA": "0",
    "SOURCE_DATE_EPOCH": "1797347099",
    "INTCAD_WORKOS_PUBLIC_CLIENT_ID": "client_01M8205FBR6WS6BV934T7V0SSD",
    "INTCAD_AUTHKIT_VERIFICATION_ORIGIN": "https://cuddly-globe-52.authkit.app",
    "INTCAD_PRODUCT_HTTPS_ORIGIN": "https://api-production-02512b4a.up.railway.app",
}
NATIVE_KEYS = ("PATH", "PATHEXT", "COMSPEC", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "OS",
               "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "PROGRAMDATA",
               "COMMONPROGRAMFILES", "COMMONPROGRAMFILES(X86)", "PROCESSOR_ARCHITECTURE")
EXTRA = {"L": {"CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER": str(RUST_LLD)}}
JOBS = {"D4": ["-j", "4"]}
PATH_PREPEND = {"L": str(TOOLLIB)}  # so rustc can locate the bundled rust-lld


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def environment(scratch):
    home, tmp = scratch / "home", scratch / "tmp"
    for d in (home, tmp, home / "appdata", home / "localappdata"):
        d.mkdir(parents=True, exist_ok=True)
    env = {k: os.environ[k] for k in NATIVE_KEYS if k in os.environ} | {
        "HOME": str(home), "USERPROFILE": str(home), "APPDATA": str(home / "appdata"),
        "LOCALAPPDATA": str(home / "localappdata"), "TEMP": str(tmp), "TMP": str(tmp), "TMPDIR": str(tmp),
        "CARGO_HOME": str(ROOT / "cargo"), "RUSTUP_HOME": str(ROOT / "rustup"),
        "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": str(home / "empty.gitconfig"),
        "GIT_TERMINAL_PROMPT": "0", "GIT_ALLOW_PROTOCOL": "https",
        "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS": "-C target-feature=+crt-static",
    }
    return env | RELEASE


def out(*argv, env, cwd):
    return subprocess.run(argv, env=env, cwd=cwd, check=True, stdout=subprocess.PIPE, encoding="utf-8",
                          errors="replace").stdout.strip()


def tools(env, scratch):
    for tool in ("rustc", "cargo"):
        env[tool.upper()] = out("rustup", "which", "--toolchain", RUST, tool, env=env, cwd=scratch)
    return out(env["RUSTC"], "-vV", env=env, cwd=scratch)


def main(variant):
    desktop = ROOT / "candidate" / "desktop"
    scratch = ROOT / ("s-" + variant)
    scratch.mkdir()
    env = environment(scratch)
    if variant in PATH_PREPEND:
        env["PATH"] = PATH_PREPEND[variant] + os.pathsep + env["PATH"]
    version = tools(env, scratch)
    env |= EXTRA.get(variant, {})
    target_dir = scratch / "target"
    argv = [env["CARGO"], "build", "--release", "--locked", "--target", TARGET, "--target-dir", str(target_dir),
            "-p", "solidcraft", "-p", "solidcraft-cli", "--bin", "intcad", "--bin", "intcad-cli", "--timings",
            *JOBS.get(variant, [])]
    print("ARGV", json.dumps(argv), flush=True)
    print("ENV", json.dumps({k: v for k, v in env.items() if k != "PATH"}, sort_keys=True), flush=True)
    print("PATH", env["PATH"], flush=True)
    if variant == "L":
        print("RUST_LLD", str(RUST_LLD), "exists", RUST_LLD.exists(), "sha256", sha256(RUST_LLD), flush=True)
    started, wall = time.monotonic(), time.time()
    done = subprocess.run(argv, env=env, cwd=desktop)
    elapsed = round(time.monotonic() - started, 1)
    result = {"variant": variant, "argv": argv, "exit": done.returncode, "cargo_wall_s": elapsed,
              "started_unix": wall, "cpus": os.cpu_count(), "rustc": version.splitlines(),
              "extra_env": EXTRA.get(variant, {}), "jobs": JOBS.get(variant, []),
              "path_prepend": PATH_PREPEND.get(variant)}
    if variant == "L":
        result["linker"] = {"name": "rust-lld", "path": str(RUST_LLD), "sha256": sha256(RUST_LLD)}
    else:
        result["linker"] = {"name": "default (link.exe)", "path": None}
    keep = ROOT / "out" / variant
    keep.mkdir(parents=True)
    release = target_dir / TARGET / "release"
    if done.returncode == 0:
        result["binaries"] = {}
        for name in ("intcad.exe", "intcad-cli.exe"):
            shutil.copy2(release / name, keep / name)
            result["binaries"][name] = (release / name).stat().st_size
        result["versions"] = {n: subprocess.run([str(keep / (n + ".exe")), "--version"], env=env, cwd=scratch,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf-8",
                              errors="replace", timeout=120).stdout.strip() for n in ("intcad", "intcad-cli")}
    timings = target_dir / "cargo-timings"
    if timings.is_dir():
        shutil.copytree(timings, keep / "cargo-timings")
    result["target_bytes"] = sum(f.stat().st_size for f in target_dir.rglob("*") if f.is_file())
    (keep / "result.json").write_text(json.dumps(result, indent=1) + "\n")
    print("RESULT", json.dumps(result), flush=True)
    sys.exit(done.returncode)


if __name__ == "__main__":
    main(sys.argv[1])
