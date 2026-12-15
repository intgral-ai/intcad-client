"""Build and measure the admitted Desktop/CLI, using only trusted control code."""
from __future__ import annotations

import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import desktop_build_policy as policy
import desktop_build_cache as desktop_cache
from desktop_build_fetch import dependency_proxy
from desktop_build_isolation import Sandbox, copy_regular, read_regular, write_seccomp

TARGET = policy.DESKTOP_TARGET
RUST = policy.RUST_TOOLCHAIN
GLIBC = "glibc 2.35"
PRODUCT_VERSION = policy.PRODUCT_VERSION
INTERPRETER = policy.INTERPRETER
APT_PACKAGES = (
    "build-essential", "pkg-config", "ca-certificates", "git",
    "libasound2-dev", "libudev-dev", "libxkbcommon-dev", "libxkbcommon-x11-dev",
    "libgtk-3-dev", "libwebkit2gtk-4.1-dev", "libsoup-3.0-dev",
    "libx11-dev", "libxcursor-dev", "libxi-dev", "libxrandr-dev", "libxrender-dev",
    "libxext-dev", "libxcb1-dev", "libwayland-dev", "libegl1-mesa-dev", "libvulkan-dev",
    "libdbus-1-dev", "libssl-dev", "cmake", "clang", "zlib1g-dev", "bubblewrap",
)
CARGO_ENV = {
    "PATH": "/tools/bin:/usr/bin:/bin",
    "CARGO_HOME": "/cargo", "CARGO_TARGET_DIR": "/target",
    "CARGO_REGISTRIES_CRATES_IO_PROTOCOL": "sparse",
    "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": "/dev/null",
    "GIT_TERMINAL_PROMPT": "0", "GIT_ALLOW_PROTOCOL": "https",
}
# The sandboxed `cargo build --release` limit, sized for a cold release build:
# design W, section 4 estimates about 60 minutes (a local cold build took
# 469 s of cargo build on 16 cores); the rehearsal (T12) measures it.
BUILD_TIMEOUT_SECONDS = 7200
# The two other sandbox phases. With the build they take up to 138 minutes;
# the build job's 180-minute timeout leaves the rest for setup, the smoke
# tests and the uploads.
FETCH_TIMEOUT_SECONDS = 900
METADATA_TIMEOUT_SECONDS = 180
TIMING_PREFIX = "INTCAD_BUILD_TIMING "
CACHE_BINARY_MOUNT = "/sccache-bin/sccache"
CACHE_DIRECTORY_MOUNT = "/sccache-data"
# The sccache server and its Unix socket live in the sandbox's own tmpfs. No
# host socket is bind-mounted, so a host loopback outage cannot silently disable
# the cache and candidate code cannot reach the host socket.
CACHE_SOCKET_MOUNT = "/tmp/intcad-sccache.sock"
MAX_PROBE_BYTES = 4096
MAX_SCCACHE_STATS_BYTES = 64 * 1024
SCCACHE_BUILD_STATS_PREFIX = "INTCAD_SCCACHE_BUILD_STATS "
# Compile exactly the admitted argv and preserve its exit code. The daemon
# socket only exists in this namespace, so sample it after Cargo returns and
# before the namespace tears down. Neither Cargo nor stats stdout is logged.
SCCACHE_BUILD_WITH_STATS = (
    '"$@" >/dev/null || exit $?; '
    'set -o pipefail; '
    # Encode before Bash captures the pipe so command substitution cannot
    # strip NULs or trailing bytes and turn invalid JSON into valid data.
    'encoded=$(/usr/bin/timeout --kill-after=1s 5s "$RUSTC_WRAPPER" --show-stats --stats-format=json '
    f'| /usr/bin/head -c {MAX_SCCACHE_STATS_BYTES + 1} | /usr/bin/base64 -w0) || exit 0; '
    'printf "%s" "$encoded" | /usr/bin/base64 --decode || :'
)
SCCACHE_PROBE = (
    'fail() { printf "%s\\n" "$1"; exit 0; }; '
    'p=$(mktemp "$SCCACHE_DIR/.probe.XXXXXXXX") || fail cache-write; '
    'printf x >"$p" || fail cache-write; rm -- "$p" || fail cache-write; '
    '"$RUSTC_WRAPPER" --start-server >/dev/null || fail daemon-start; '
    '"$RUSTC_WRAPPER" --stop-server >/dev/null || fail daemon-stop; '
    '"$RUSTC_WRAPPER" --version || fail version'
)
# Fixed controller phase IDs; producer text never names or fills a timing line.
PHASES = (
    "native-dependencies",
    "toolchain",
    "platform-verification",
    "dependency-fetch",
    "cargo-metadata",
    # `cargo build --release` compiles and links in one invocation. Report this
    # phase as combined, not as compile-only or an independent final link.
    "cargo-release-build",
    "binary-evidence",
    "cli-smoke",
    "staged-publish",
)


class _TimedPhase:
    """Emit one fixed timing line without changing stage outputs or errors."""

    def __init__(self, name):
        self.name = name

    def __enter__(self):
        self.started_ns = time.monotonic_ns()
        return self

    def __exit__(self, exc_type, exc, traceback):
        elapsed_ms = (time.monotonic_ns() - self.started_ns) // 1_000_000
        status = "failed" if exc_type is not None else "passed"
        line = TIMING_PREFIX + json.dumps(
            {"phase": self.name, "elapsed_ms": elapsed_ms, "status": status}, sort_keys=True,
        )
        try:
            # Write the short line directly to the real descriptor. Bypassing
            # the stdio buffer prevents CPython from retrying telemetry during
            # interpreter shutdown, which can otherwise change the exit status.
            os.write(sys.stdout.fileno(), (line + "\n").encode("utf-8"))
        except (OSError, ValueError):
            # A closed/broken descriptor or a stream without a real descriptor
            # is telemetry-only: never abort a successful stage, replace a
            # stage exception, or fall back to a buffered logging channel.
            pass
        # Preserve the stage's original exception and failure status.
        return False


def timed_phase(name):
    if name not in PHASES:
        raise ValueError("unknown build phase")
    return _TimedPhase(name)


def report_sccache_stats(raw):
    """Report bounded sandbox observations, never raw text or release evidence."""
    facts = {"status": "unavailable"}
    try:
        if not 0 < len(raw) <= MAX_SCCACHE_STATS_BYTES:
            raise ValueError("missing or oversized cache stats")
        stats = desktop_cache._json_unique(raw)["stats"]

        def counter(value):
            if type(value) is not int or not 0 <= value <= 10_000_000:
                raise ValueError("invalid cache counter")
            return value

        def total(name):
            counts = stats[name]["counts"]
            if type(counts) is not dict or len(counts) > 64:
                raise ValueError("invalid cache counter map")
            return counter(sum(counter(value) for value in counts.values()))

        facts = {"status": "observed", "requests": counter(stats["compile_requests"]),
                 "hits": total("cache_hits"), "misses": total("cache_misses"),
                 "errors": total("cache_errors")}
    except (ValueError, TypeError, KeyError, RecursionError):
        pass
    try:
        line = SCCACHE_BUILD_STATS_PREFIX + json.dumps(facts, sort_keys=True) + "\n"
        os.write(sys.stdout.fileno(), line.encode("utf-8"))
    except (OSError, ValueError):
        pass


def prepare_sandbox_cache(scratch, environ=None, receipt=None):
    """Bind the pinned wrapper and a local cache directory into bwrap.

    The sccache daemon and every compiler run inside the sandbox and use only
    local disk. The cache directory is a writable bind. The daemon's Unix
    socket is created under the sandbox's own ``/tmp`` tmpfs and is never
    mounted from the host, so no S3 endpoint, AWS variable, host socket, or TCP
    loopback dependency is visible to candidate code. Any malformed or
    unprovable setup returns ``None`` and the build runs without a wrapper.
    """
    environ = os.environ if environ is None else environ
    approved = desktop_cache.approved_local_cache(environ, "linux-x64", receipt)
    if approved is None:
        return None
    values, verified_bytes = approved
    cache = Path(values["SCCACHE_DIR"])
    try:
        binary_dir = scratch / "sccache-bin"
        binary_dir.mkdir(mode=0o755)
        binary_dir.chmod(0o755)
        binary = binary_dir / "sccache"
        with binary.open("xb") as stream:
            stream.write(verified_bytes)
        binary.chmod(0o555)
        # Bubblewrap creates this top-level destination in its fresh root.
        # Do not prepare mountpoints via the producer-writable Cargo tree.
        return {
            "env": {
                "RUSTC_WRAPPER": CACHE_BINARY_MOUNT,
                "SCCACHE_DIR": CACHE_DIRECTORY_MOUNT,
                "SCCACHE_CACHE_SIZE": desktop_cache.CACHE_SIZE,
                "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
                "SCCACHE_SERVER_UDS": CACHE_SOCKET_MOUNT,
            },
            "readonly": {binary: CACHE_BINARY_MOUNT},
            "writable": {cache: CACHE_DIRECTORY_MOUNT},
        }
    except Exception:
        print(desktop_cache.FALLBACK_LINE, flush=True)
        return None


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
    # This is trusted Rustup setup with no candidate input, checkout cwd, or
    # Cargo config. Candidate phases get only a read-only toolchain directory.
    home = scratch / "home"
    home.mkdir()
    env = {
        "PATH": "/usr/bin:/bin", "HOME": str(home), "LANG": "C.UTF-8",
        "RUSTUP_HOME": str(scratch / "rustup"), "CARGO_HOME": str(scratch / "cargo"),
        "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_TERMINAL_PROMPT": "0",
    }
    rustup = shutil.which("rustup")
    policy.require(rustup, "runner did not provide rustup")
    # The runner's Rustup is outside the private CARGO_HOME and must not self-update there.
    subprocess.run([rustup, "toolchain", "install", RUST, "--profile", "minimal", "--no-self-update"],
                   cwd=scratch, env=env, check=True)
    cargo = output(rustup, "which", "--toolchain", RUST, "cargo", cwd=scratch, env=env)
    env["PATH"] = f"{Path(cargo).parent}:{env['PATH']}"
    rustc = output("rustc", "--version", "--verbose", cwd=scratch, env=env)
    policy.require({f"release: {RUST}", f"host: {TARGET}"} <= set(rustc.splitlines()), "wrong Rust toolchain")
    return env, Path(cargo).parent.parent, {
        "rustc": rustc, "cargo": output("cargo", "--version", cwd=scratch, env=env), "target": TARGET,
    }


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


def binary_evidence(sandbox, tested, name):
    binary = f"/tested/{name}"
    view = {tested: "/tested"}
    version = sandbox.run("binary version", [binary, "--version"], readonly=view, limit=1024).decode().strip()
    policy.require(version == f"{name} {PRODUCT_VERSION}", f"wrong version: {name}")
    program_headers = sandbox.run(
        "ELF inspection", ["/usr/bin/readelf", "-lW", binary], readonly=view, limit=65536,
    ).decode()
    policy.require(f"[Requesting program interpreter: {INTERPRETER}]" in program_headers, "wrong ELF interpreter")
    # ldd can report unresolved relocations and still exit successfully.
    loader = sandbox.run(
        "loader inspection", ["/bin/sh", "-c", 'exec /usr/bin/ldd -r "$1" 2>&1', "ldd", binary],
        readonly=view, limit=65536,
    ).decode().strip()
    policy.require(loader and not re.search(r"not found|undefined symbol", loader), f"loader failed for {name}")
    return {
        "version": version, "interpreter": INTERPRETER,
        "loader": [re.sub(r" \(0x[0-9a-f]+\)$", "", line.strip()) for line in loader.splitlines()],
    }


def writable_directory(path):
    # The scratch parent is only traversable. Outputs must be created by the
    # dedicated UID; the controller rejects unreadable/invalid results.
    path.mkdir()
    path.chmod(0o777)
    return path


def test_native_save(sandbox, tested, scratch):
    fixture = scratch / "native-smoke"
    fixture.mkdir()
    work = writable_directory(scratch / "native-work")

    def call(*args):
        sandbox.run("native save/reopen", ["/tested/intcad-cli", *args], cwd="/work",
                    readonly={tested: "/tested", fixture: "/fixture"}, writable={work: "/work"})

    def measure(model, result, expected):
        call("eval", model, "--json-out", result)
        return policy.measured_volumes(json.loads(read_regular(work, result)), expected)

    (fixture / "box.json").write_text(
        '{"commands":[{"command":"solid.box","params":{"length":10,"width":20,"height":30}}]}',
        encoding="utf-8",
    )
    (fixture / "update.json").write_text(
        '{"commands":[{"command":"solid.box","params":{"length":2,"width":3,"height":4,"corner":[30,0,0]}},'
        '{"command":"file.save","params":{"path":"part.solidcraft"}}]}',
        encoding="utf-8",
    )
    call("run", "/fixture/box.json", "--save", "part.solidcraft", "--json-out", "first.json")
    first = read_regular(work, "part.solidcraft")
    reopened = measure("part.solidcraft", "reopened.json", policy.CLI_VOLUMES["cli-native-save-reopen"])
    call("run", "/fixture/update.json", "--in", "part.solidcraft", "--json-out", "updated.json")
    updated = measure("part.solidcraft", "after-write.json", policy.CLI_VOLUMES["cli-native-update-reopen"])
    after = read_regular(work, "part.solidcraft")
    backup = read_regular(work, "part.solidcraft.bak")
    policy.require(backup == first and after != first, "backup/updated bytes differ from contract")
    with (work / "backup.solidcraft").open("xb") as file:
        file.write(backup)
    previous = measure("backup.solidcraft", "backup.json", policy.CLI_VOLUMES["cli-native-backup-exact-reopen"])
    return [{"id": test_id, "status": "passed", "volumes_mm3": volumes, "sha256": hashlib.sha256(content).hexdigest()}
            for test_id, volumes, content in (
                ("cli-native-save-reopen", reopened, first),
                ("cli-native-update-reopen", updated, after),
                ("cli-native-backup-exact-reopen", previous, backup),
            )]


def binary_hashes(directory):
    policy.require_artifact(directory, policy.BINARIES)
    return {name: {"sha256": policy.sha256(directory / name), "bytes": (directory / name).stat().st_size}
            for name in policy.BINARIES}


def publish_binaries(tested, out, expected):
    policy.require(binary_hashes(tested) == expected, "tested binaries changed")
    out.mkdir(mode=0o700)
    for name in policy.BINARIES:
        copy_regular(tested, name, out / name)
        (out / name).chmod(0o500)
    policy.require(binary_hashes(out) == expected, "upload binaries differ from tested bytes")


def build_and_test(sandbox, candidate, toolchain, scratch, out, *, release_runner=None, cache_receipt=None,
                   release_env=None):
    # ``release_env`` is policy.release_env(), merged into the offline Cargo
    # environment as control data; it may not override an allowlisted value.
    # Only main(), the protected build whose payload is verified and packaged,
    # passes it. The two other callers, the cache qualification controller
    # (desktop_cache_desktop_controller) and the read-only cache rehearsal
    # (desktop_cache_readonly_rehearsal), pass out=None and a release_runner:
    # they publish no binary, and they compare traced compiler invocations with
    # recipes pinned for exactly CARGO_ENV plus CARGO_NET_OFFLINE
    # (desktop_cache_release_launch.release_mounts), so release values would
    # only change what they measure.
    # Copy only source bytes into an explicit, read-only mount. The `.git`
    # checkout (including configuration), runner home and control are absent.
    source = scratch / "src"
    shutil.copytree(candidate, source, symlinks=True, ignore=shutil.ignore_patterns(".git"))
    source.chmod(0o755)
    # Cargo runs in /src/desktop: no candidate config on its search path may
    # set the environment. Checked on the exact bytes the sandbox mounts.
    policy.require_no_cargo_env(source, "desktop")
    fetch_script = scratch / "fetch.py"
    shutil.copyfile(Path(__file__).with_name("desktop_build_fetch.py"), fetch_script)
    public = {source: "/src", toolchain: "/tools"}
    cache = writable_directory(scratch / "cache")
    target = writable_directory(scratch / "target")
    proxy_socket = scratch / "fetch.sock"
    with dependency_proxy(proxy_socket):
        with timed_phase("dependency-fetch"):
            sandbox.run(
                "dependency fetch", ["/usr/bin/python3", "-I", "-B", "/fetch.py"], cwd="/tmp/home",
                timeout=FETCH_TIMEOUT_SECONDS,
                readonly=public | {fetch_script: "/fetch.py", proxy_socket: "/fetch.sock"},
                writable={cache: "/cargo"}, env=CARGO_ENV | {"CARGO_TARGET_DIR": "/tmp/target"},
            )
    offline_env = CARGO_ENV | {"CARGO_NET_OFFLINE": "true"}
    if release_env is not None:
        offline_env = policy.merge_release_env(offline_env, release_env)
    offline = {"cwd": "/src/desktop", "readonly": public, "writable": {cache: "/cargo", target: "/target"},
               "env": offline_env}
    with timed_phase("cargo-metadata"):
        metadata = sandbox.run(
            "cargo metadata", ["/tools/bin/cargo", "metadata", "--format-version", "1",
                              "--filter-platform", TARGET, "--locked", "--offline"],
            limit=32 * 1024 * 1024, timeout=METADATA_TIMEOUT_SECONDS, **offline,
        )
    engine = policy.resolved_engine(json.loads(metadata))
    sandbox_cache = prepare_sandbox_cache(scratch, receipt=cache_receipt)
    with timed_phase("cargo-release-build"):
        argv = policy.DESKTOP_RELEASE_ARGV
        if release_runner is not None:
            # Controller-only seam: this is not a candidate setting. The
            # native binary and CLI checks below still run for traced builds.
            release_runner(sandbox, argv, offline)
        else:
            if sandbox_cache is not None:
                cached = offline | {
                    "readonly": public | sandbox_cache["readonly"],
                    "writable": offline["writable"] | sandbox_cache["writable"],
                    "env": policy.merge_disjoint(offline["env"], sandbox_cache["env"],
                                                 "sandbox cache values"),
                }
                try:
                    probe = sandbox.run(
                        "sccache wrapper probe",
                        ["/bin/sh", "-ec", SCCACHE_PROBE],
                        limit=MAX_PROBE_BYTES, timeout=30, **cached,
                    ).strip()
                except Exception:
                    stage = "sandbox-launch"
                    source = next(path for path, target in sandbox_cache["writable"].items()
                                  if target == CACHE_DIRECTORY_MOUNT)
                    access = sandbox.bind_source_access(source)
                    print(f"INTCAD_SCCACHE_CACHE_BIND_SOURCE {access}", flush=True)
                else:
                    stage = {
                        f"sccache {desktop_cache.VERSION}".encode(): None,
                        b"cache-write": "cache-write",
                        b"daemon-start": "daemon-start",
                        b"daemon-stop": "daemon-stop",
                    }.get(probe, "version")
                if stage is not None:
                    print(f"INTCAD_SCCACHE_SANDBOX_PROBE_FAILED {stage}", flush=True)
                    print(desktop_cache.FALLBACK_LINE, flush=True)
                    sandbox_cache = None
            if sandbox_cache is None:
                sandbox.run("desktop build", argv, timeout=BUILD_TIMEOUT_SECONDS, **offline)
            else:
                # The wrapper and daemon both run inside this sandbox. The
                # cache directory is the writable local-disk bind; no socket,
                # bucket, region, prefix, or AWS/session variable is mounted.
                # The extra seconds cover the bounded stats read.
                stats = sandbox.run(
                    "desktop build", ["/bin/bash", "-c", SCCACHE_BUILD_WITH_STATS, "cached-build", *argv],
                    limit=MAX_SCCACHE_STATS_BYTES + 1, timeout=BUILD_TIMEOUT_SECONDS + 8, **cached,
                )
                report_sccache_stats(stats)

    # The producer namespace is gone. Only the controller opens its output,
    # copies regular bytes, and later publishes the independently tested copy.
    tested = scratch / "tested"
    with timed_phase("binary-evidence"):
        tested.mkdir(mode=0o755)
        for name in policy.BINARIES:
            copy_regular(target, f"{TARGET}/release/{name}", tested / name)
            (tested / name).chmod(0o555)
        measured = binary_hashes(tested)
        binaries = {name: facts | binary_evidence(sandbox, tested, name) for name, facts in measured.items()}
    with timed_phase("cli-smoke"):
        tests = test_native_save(sandbox, tested, scratch)
    if out is not None:
        with timed_phase("staged-publish"):
            publish_binaries(tested, out, measured)
    return engine, hashlib.sha256(metadata).hexdigest(), binaries, tests


def build_inventory(*, run, runner, toolchain, native_dependencies, qualification, build_result,
                    release=None, cache=None):
    engine, metadata_hash, binaries, tests = build_result
    build = {"runner": runner, "toolchain": toolchain, "apt_packages": native_dependencies,
             "profile": "release", "features": "default", "engine_source": engine,
             "cargo_metadata_sha256": metadata_hash}
    if release is not None:
        # The release values and the account file digest; linux_build_payload
        # requires this record and checks it against control data.
        build["release"] = policy.release_evidence(release)
    if cache is not None:
        # desktop_build_cache.compiler_cache: "none" or "sccache".
        # linux_build_payload requires "none" of a release payload.
        build["cache"] = cache
    return {
        "schema": "intcad-desktop-build/1", "run": run,
        "candidate": {"ref": policy.SOURCE_REF, "commit": policy.SOURCE_COMMIT,
                      "tree": policy.SOURCE_TREE, "lock_sha256": policy.LOCK_SHA256},
        "qualification": qualification,
        "build": build,
        "binaries": binaries, "tests": tests,
        "artifact": {"name": policy.ARTIFACT_NAME, "members": list(policy.MEMBERS)},
    }


def staged_measurements(out):
    """Measure the exact staged evidence before any upload step consumes it.

    The returned values are job outputs, not a caller-provided pin or a
    re-reading of the later ZIP. They let the release-only verifier bind the
    downloaded inventory and both binaries to what this trusted controller
    actually staged.
    """
    policy.require_artifact(out)
    inventory_raw = (out / "inventory.json").read_bytes()
    try:
        inventory = json.loads(inventory_raw)
    except (UnicodeDecodeError, ValueError, RecursionError) as error:
        raise policy.PolicyError("invalid staged inventory") from error
    candidate, run, build = (
        inventory.get("candidate"), inventory.get("run"), inventory.get("build"),
    )
    policy.require(type(candidate) is dict and type(run) is dict and type(build) is dict,
                   "invalid staged inventory")
    policy.require(build.get("engine_source") == policy.ENGINE_SOURCE,
                   "invalid staged Engine source")
    sha40 = re.compile(r"[0-9a-f]{40}")
    sha256 = re.compile(r"[0-9a-f]{64}")
    policy.require(
        all(type(value) is str and sha40.fullmatch(value) is not None for value in (
            candidate.get("commit"), candidate.get("tree"), run.get("workflow_sha"),
        ))
        and type(candidate.get("lock_sha256")) is str
        and sha256.fullmatch(candidate["lock_sha256"]) is not None,
        "invalid staged inventory facts",
    )
    measurements = {
        "inventory_sha256": "sha256:" + hashlib.sha256(inventory_raw).hexdigest(),
        "inventory_bytes": len(inventory_raw),
        "source_revision": candidate["commit"],
        "source_tree": candidate["tree"],
        "lock_sha256": "sha256:" + candidate["lock_sha256"],
        "engine_revision": policy.ENGINE_REV,
        "run_id": run.get("run_id"),
        "run_attempt": run.get("run_attempt"),
        "workflow_sha": run["workflow_sha"],
    }
    policy.require(
        type(measurements["run_id"]) is int and measurements["run_id"] > 0
        and type(measurements["run_attempt"]) is int and measurements["run_attempt"] > 0,
        "invalid staged inventory facts",
    )
    for name in policy.BINARIES:
        path = out / name
        info = path.lstat()
        measurements[name.replace("-", "_") + "_sha256"] = (
            "sha256:" + policy.sha256(path)
        )
        measurements[name.replace("-", "_") + "_bytes"] = info.st_size
    return {key: str(value) for key, value in measurements.items()}


def write_outputs(path, values):
    with Path(path).open("a", encoding="utf-8") as output:
        for key, value in values.items():
            policy.require("\n" not in value and "\r" not in value, "invalid build output")
            print(f"{key}={value}", file=output)


def main(cache_receipt=None):
    run = policy.run_facts()
    # Before anything else: only a direct desktop-build.yml dispatch may build
    # with a compiler cache. A release run that was handed one stops here.
    cache = desktop_cache.compiler_cache(os.environ, cache_receipt)
    cache_receipt = cache_receipt if cache == "sccache" else None
    candidate = Path(os.environ["GITHUB_WORKSPACE"]) / "candidate"
    policy.verify_checkout(candidate)
    # Before any candidate code runs: the release values, from control data
    # and the admitted commit's Git object (the sandbox gets no .git).
    release = policy.release_env(candidate)
    runner = runner_facts()
    private = Path(os.environ["RUNNER_TEMP"]) / "intcad-desktop-control"
    private.mkdir(mode=0o700)
    with timed_phase("native-dependencies"):
        native_dependencies = install_native_dependencies(private)
    out = private.parent / "intcad-desktop-evidence"
    # This fresh scratch is never reused. Leave it to hosted VM teardown on
    # both success and failure; the controller must not traverse producer files
    # for cleanup (Python 3.10 TemporaryDirectory can attempt to chmod them).
    scratch = Path(tempfile.mkdtemp(prefix="intcad-desktop-", dir="/tmp"))
    scratch.chmod(0o711)
    seccomp = scratch / "sandbox.bpf"
    write_seccomp(seccomp)
    sandbox = Sandbox("/usr/bin/bwrap", seccomp, launcher=("/usr/bin/sudo", "-n", "-u", "nobody", "--"))
    rust = scratch / "rust"
    rust.mkdir()
    with timed_phase("toolchain"):
        env, toolchain_dir, toolchain = install_toolchain(rust)
    with timed_phase("platform-verification"):
        qualification = verify_platform(candidate / "desktop", env)
    build_result = build_and_test(sandbox, candidate, toolchain_dir, scratch, out, cache_receipt=cache_receipt,
                                  release_env=release)
    policy.verify_checkout(candidate)
    inventory = build_inventory(run=run, runner=runner, toolchain=toolchain, native_dependencies=native_dependencies,
                                qualification=qualification, build_result=build_result, release=release,
                                cache=cache)
    with (out / "inventory.json").open("x", encoding="utf-8") as file:
        json.dump(inventory, file, indent=2, sort_keys=True)
        file.write("\n")
    policy.require_artifact(out)
    # Emit the exact staged facts before the evidence upload step runs. The
    # release-only verifier uses these as independent pins, not the later ZIP.
    write_outputs(os.environ["GITHUB_OUTPUT"], staged_measurements(out))


if __name__ == "__main__":
    main(os.environ.get("INTCAD_CACHE_RECEIPT") if sys.argv[1:] == ["--materialized-cache"] else None)
