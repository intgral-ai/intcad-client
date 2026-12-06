"""Launch one traced release in the existing offline desktop sandbox."""

from dataclasses import asdict, dataclass
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess

from desktop_build_isolation import SYSTEM_MOUNTS, Sandbox, read_regular, regular_file, seccomp_bytes
import desktop_build_policy as policy
from desktop_build_run import CARGO_ENV, RUST
from desktop_cache_live_trace import LINE_LIMIT, TRACE_LIMIT, TraceLane
import desktop_cache_release_pins as pins
from desktop_cache_release_worker import WRAPPER
from desktop_cache_seed_volume import seed_volume_parent
from desktop_cache_trace_probe import pid_option, tracer_launcher
from desktop_cache_transfer import MAX_OBJECT, require, sha256

STOCK_SHA256 = "973cb15f6a986d84ca334bbed3bbe2eb8f1ee8fd81bf9e115b8539a293bf8d59"
HOST_ENV = {"PATH": "/usr/bin:/bin", "LC_ALL": "C"}
HOST_LAUNCHER = ("/usr/bin/sudo", "-n", "-u", "nobody", "--")
BUILD_DISK_RESERVE = 4 * 1024**3
COLLECTOR_COMPLETION = "collector-complete.json"


def verify_collector_completion(trace, retained_bytes):
    completion = trace.with_name(COLLECTOR_COMPLETION)
    with regular_file(completion.parent, completion.name, 256) as stream:
        info = os.fstat(stream.fileno())
        require(stat.S_IMODE(info.st_mode) == 0o600 and info.st_nlink == 1,
                "unsafe trace collector completion")
        collected = json.loads(stream.read(257))
    require(type(collected) is dict and set(collected) == {"observed_bytes", "retained_bytes"}
            and type(collected["retained_bytes"]) is int and type(collected["observed_bytes"]) is int
            and 0 < retained_bytes == collected["retained_bytes"] <= collected["observed_bytes"],
            "unverified trace collector completion")


@dataclass(frozen=True)
class ReleaseInputs:
    """Pinned by the trusted controller, not read from the candidate."""

    sccache: Path
    hit: TraceLane
    novel: TraceLane


def pinned_release_inputs(sccache):
    require((policy.SOURCE_COMMIT, policy.SOURCE_TREE, policy.LOCK_SHA256, RUST)
            == (pins.CANDIDATE, pins.CANDIDATE_TREE, pins.CANDIDATE_LOCK, pins.RUST_RELEASE),
            "cache recipes do not match the pinned desktop candidate and toolchain")
    return ReleaseInputs(
        sccache,
        TraceLane("solidcraft_geom", pins.SEED_KEY, pins.SEED_ARGV, "/tmp/cache.sock",
                  "/evidence/seed.log", "/cache", "cache hit"),
        TraceLane("profiling", pins.NOVEL_KEY, pins.NOVEL_ARGV, "/tmp/novel.sock",
                  "/evidence/novel.log", "/cache-new", "cache miss", pins.NOVEL_CODEGEN_ARGV),
    )


def release_mounts(offline, seed, key):
    require(re.fullmatch(r"[0-9a-f]{64}", key), "invalid seed key")
    require(set(offline) == {"cwd", "env", "readonly", "writable"}
            and offline["cwd"] == "/src/desktop"
            and offline["env"] == CARGO_ENV | {"CARGO_NET_OFFLINE": "true"},
            "unapproved offline release environment")
    for kind, destinations in (("readonly", {"/src", "/tools"}), ("writable", {"/cargo", "/target"})):
        paths = offline[kind]
        require(len(paths) == 2 and set(paths.values()) == destinations
                and all(isinstance(path, Path) and path.is_absolute() for path in paths),
                "unapproved release mount")
    prefix = (key[0], key[1], key)
    expected = tuple((seed.cache.joinpath(*prefix[:n]), "/cache" + "".join(f"/{p}" for p in prefix[:n]))
                     for n in range(4))
    require(seed.mounts == expected and seed.cache.is_absolute(), "wrong parent-first sealed seed mount plan")
    for index, (path, _) in enumerate(expected):
        require(path.resolve() == path and (path.is_file() if index == 3 else path.is_dir()),
                "invalid sealed seed mount source")
    return offline | {"writable": offline["writable"] | dict(expected)}


def _stock(source, destination):
    content = read_regular(source.parent, source.name, limit=32 * 1024 * 1024)
    require(sha256(content) == STOCK_SHA256, "wrong stock sccache digest")
    with destination.open("xb") as file:
        file.write(content)
    destination.chmod(0o555)
    result = subprocess.run([destination, "--version"], env=HOST_ENV, check=True, capture_output=True, timeout=10)
    require(result.stdout == b"sccache 0.18.0\n", "wrong stock sccache version")


def _fresh_directory(directory, mode):
    directory.mkdir(mode=mode)
    directory.chmod(mode)
    return directory


def _verified_seed_digest(cache, leaf):
    return sha256(read_regular(cache, leaf, limit=MAX_OBJECT))


def _hand_back_novel(cache, key):
    """Give the controller access after the sandbox exits, without links."""
    owner = f"{os.getuid()}:{os.getegid()}"
    current = Path(cache)
    for part in (key[0], key[1]):
        current = current / part
        try:
            info = current.lstat()
        except FileNotFoundError:
            return
        if not stat.S_ISDIR(info.st_mode) or stat.S_ISLNK(info.st_mode):
            return
        # The daemon creates cache parents 0750 as its own user. Root chown
        # makes the next component reachable by the controller.
        subprocess.run(["/usr/bin/sudo", "-n", "/usr/bin/chown", owner, "--", str(current)],
                       env=HOST_ENV, check=True, timeout=10, capture_output=True)
        subprocess.run(["/usr/bin/sudo", "-n", "/usr/bin/chmod", "700", "--", str(current)],
                       env=HOST_ENV, check=True, timeout=10, capture_output=True)
    current = current / key
    try:
        info = current.lstat()
    except FileNotFoundError:
        return
    if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
        return
    # No sandbox process remains, so this final lstat is stable. The verifier
    # later repeats it with O_NOFOLLOW before accepting the bytes.
    subprocess.run(["/usr/bin/sudo", "-n", "/usr/bin/chown", owner, "--", str(current)],
                   env=HOST_ENV, check=True, timeout=10, capture_output=True)
    subprocess.run(["/usr/bin/sudo", "-n", "/usr/bin/chmod", "600", "--", str(current)],
                   env=HOST_ENV, check=True, timeout=10, capture_output=True)


def _allow_worker(seed):
    # Enabling fs-verity and using the ordered mounts is mandatory regardless
    # of DAC. Give only the actual worker access, not other host users.
    paths = [str(path) for path, _ in seed.mounts]
    subprocess.run(["/usr/bin/setfacl", "-m", "u:65534:rwx", "--", *paths[:-1]],
                   env=HOST_ENV, check=True, timeout=10, capture_output=True)
    # An extended leaf ACL would mask the controller's group read after chmod.
    subprocess.run(["/usr/bin/setfacl", "-b", "--", paths[-1]],
                   env=HOST_ENV, check=True, timeout=10, capture_output=True)
    # The host launcher runs as nobody (65534); bwrap maps it to SANDBOX_UID
    # inside, so host ownership 65534 is the worker's ownership.
    # Stock sccache updates a cache entry's timestamps before reading it.
    # utimensat with explicit times requires ownership, not just write access.
    # Do not add a leaf ACL: its mask would hide the controller's group read.
    # The owner is the worker; 640 leaves group read for controller readback.
    subprocess.run(["/usr/bin/sudo", "-n", "/usr/bin/chown", f"65534:{os.getegid()}", paths[-1]],
                   env=HOST_ENV, check=True, timeout=10, capture_output=True)
    subprocess.run(["/usr/bin/sudo", "-n", "/usr/bin/chmod", "640", paths[-1]],
                   env=HOST_ENV, check=True, timeout=10, capture_output=True)


def verify_release_sandbox(sandbox, scratch):
    require(type(sandbox) is Sandbox and sandbox.bwrap == "/usr/bin/bwrap"
            and sandbox.launcher == HOST_LAUNCHER and sandbox.system == SYSTEM_MOUNTS
            and sandbox.watchdog == "/usr/bin/timeout" and sandbox.shell == "/bin/sh",
            "unapproved desktop sandbox boundary")
    info = scratch.stat()
    require(scratch.resolve() == scratch and info.st_uid == os.getuid() and info.st_mode & 0o022 == 0
            and sandbox.seccomp == scratch / "sandbox.bpf", "unapproved desktop sandbox filter path")
    expected = seccomp_bytes()
    with regular_file(scratch, "sandbox.bpf", len(expected)) as stream:
        info = os.fstat(stream.fileno())
        require(info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == 0o444 and info.st_nlink == 1
                and stream.read(len(expected) + 1) == expected, "unapproved desktop seccomp program")


def launch_traced_release(sandbox, argv, offline, *, seed, inputs, trace, novel_cache):
    require(argv == policy.DESKTOP_RELEASE_ARGV, "unapproved desktop release argv")
    require(isinstance(inputs, ReleaseInputs) and inputs == pinned_release_inputs(inputs.sccache),
            "release inputs differ from the pinned stock cache recipes")
    scratch = novel_cache.parent
    verify_release_sandbox(sandbox, scratch)
    hit, novel = inputs.hit, inputs.novel
    mounts = release_mounts(offline, seed, hit.key)
    trace_parent_info = trace.parent.stat()
    require(trace.parent.parent == scratch and trace.parent.resolve() == trace.parent
            and trace_parent_info.st_mode & 0o077 == 0 and trace_parent_info.st_uid == os.getuid()
            and trace_parent_info.st_dev == scratch.stat().st_dev
            and seed.cache.parent == seed_volume_parent(scratch),
            "unsafe qualification paths")
    _, _, available = shutil.disk_usage(trace.parent)
    require(available >= TRACE_LIMIT + BUILD_DISK_RESERVE, "insufficient disk headroom for traced desktop release")
    controls = _fresh_directory(scratch / "release-controls", 0o755)
    _fresh_directory(novel_cache, 0o777)
    logdir = _fresh_directory(scratch / "release-daemon-logs", 0o777)
    sccache = controls / "sccache"
    _stock(inputs.sccache, sccache)
    staged = {}
    for name, member, mode in ((Path(WRAPPER).name, "desktop_cache_release_worker.py", 0o555),
                               ("seed-probe.py", "desktop_cache_trace_probe_worker.py", 0o444)):
        path = controls / name
        with path.open("xb") as stream:
            stream.write(Path(__file__).with_name(member).read_bytes())
        path.chmod(mode)
        staged[path] = f"/inputs/{name}"
    recipes = controls / "cache-recipes.json"
    with recipes.open("x", encoding="utf-8") as stream:
        json.dump([asdict(lane) for lane in (hit, novel)], stream)
    recipes.chmod(0o444)

    _, leaf_target = seed.mounts[-1]
    leaf = leaf_target.removeprefix("/cache/")
    digest = _verified_seed_digest(seed.cache, leaf)
    _allow_worker(seed)
    require(_verified_seed_digest(seed.cache, leaf) == digest,
            "controller lost verified seed read access after worker handoff")
    # Use the exact seed mount plan and worker identity before the traced
    # invocation; these control touches aren't allowed to count as cache hits.
    probe = sandbox.run("sealed release seed mount check",
                        ("/usr/bin/python3", "-IB", "/inputs/seed-probe.py", hit.key, digest),
                        readonly={controls / "seed-probe.py": "/inputs/seed-probe.py"},
                        writable=dict(seed.mounts), limit=4096, timeout=30)
    report = json.loads(probe)
    require(report.get("seed") == "unchanged" and report.get("positive_controls") == 3
            and report.get("negative_controls") == 6, "effective seed mounts not verified")
    strace = "/usr/bin/strace"
    option = pid_option(subprocess.run([strace, "--help"], env=HOST_ENV, check=True, capture_output=True,
                                       text=True, timeout=10).stdout)
    collector_script = trace.parent / "collector.py"
    with collector_script.open("xb") as stream:
        stream.write(Path(__file__).with_name("desktop_cache_trace_filter.py").read_bytes())
    collector_script.chmod(0o400)
    completion = trace.with_name(COLLECTOR_COMPLETION)
    with completion.open("xb"):
        pass
    completion.chmod(0o600)
    collector = ("/usr/bin/python3", "-IB", str(collector_script), str(trace), str(completion),
                 str(LINE_LIMIT), str(TRACE_LIMIT))
    launcher = tracer_launcher(strace, option, trace, record_store=True, collector=collector)
    # The tracer inherits the hard file limit, even if the controller stops.
    # The traced build inherits it too and fails closed on oversized output.
    launcher = (*launcher[:3], "/usr/bin/prlimit", f"--fsize={TRACE_LIMIT}:{TRACE_LIMIT}", "--", *launcher[3:])
    traced = Sandbox(sandbox.bwrap, sandbox.seccomp, launcher=launcher, watchdog=sandbox.watchdog,
                     shell=sandbox.shell, system=sandbox.system)
    traced.run("traced desktop release", (WRAPPER, "--supervise", *argv), timeout=3900,
               **(mounts | {
                   "readonly": mounts["readonly"] | staged | {sccache: "/inputs/sccache", recipes: "/inputs/cache-recipes.json"},
                   "writable": mounts["writable"] | {novel_cache: "/cache-new", logdir: "/evidence"},
               }))
    with regular_file(trace.parent, trace.name, TRACE_LIMIT) as captured:
        info = os.fstat(captured.fileno())
        require(info.st_size < TRACE_LIMIT and stat.S_IMODE(info.st_mode) == 0o600 and info.st_nlink == 1,
                "overflow or invalid private release trace")
    verify_collector_completion(trace, info.st_size)
    _hand_back_novel(novel_cache, novel.key)
