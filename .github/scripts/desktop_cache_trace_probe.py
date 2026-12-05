"""Controller-owned no-cloud probe for the hosted cache trace launcher."""

from collections import defaultdict
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import tempfile

from desktop_build_isolation import Sandbox, regular_file, write_seccomp
from desktop_cache_seed_guard import protect_seed
from desktop_cache_seed_volume import seed_volume
from desktop_cache_store_snapshot import MAX_TRACED_OBJECT
from desktop_cache_transfer import require, sha256

TRACE_LIMIT = 8 * 1024 * 1024
SYSCALLS = "execve,execveat,clone,clone3,fork,vfork,connect,accept,accept4,write,utimensat"
SOCKETS = ("/tmp/cache-hit.sock", "/tmp/cache-new.sock")
PROBE_KEY = "32d" + "a" * 61
SEED = b"synthetic fs-verity probe, not a transferable cache object\n"


def pid_option(help_text):
    if "--decode-pids=pidns" in help_text:
        return "--decode-pids=pidns"
    require("--pidns-translation" in help_text, "strace lacks PID namespace translation")
    return "--pidns-translation"


def verify_pid_sockets(lines, inner_pids):
    """Require each socket connection to originate from its own traced child."""
    require(len(inner_pids) == 2 and all(type(pid) is int and pid > 1 for pid in inner_pids)
            and inner_pids[0] != inner_pids[1], "invalid isolated probe child IDs")
    children, connects, unfinished, exits = {}, [], {}, defaultdict(list)
    for sequence, row in enumerate(lines):
        stamp = re.fullmatch(r"(\d+)\s+(.*)\n", row)
        require(stamp is not None, "malformed hosted probe trace")
        host, text = int(stamp[1]), stamp[2]
        if text.startswith(("+++ exited with ", "+++ killed by ")):
            exits[host].append((sequence, text))
        child = re.match(r"(?:(?:clone3?|fork|vfork)\(.*|<\.\.\. (?:clone3?|fork|vfork) resumed>.*)"
                         r"=\s+(\d+) /\* (\d+) in strace's PID NS \*/$", text)
        if child and int(child[1]) in inner_pids:
            inner, outer = map(int, child.groups())
            require(inner not in children and inner != outer, "ambiguous or non-translated probe task")
            children[inner] = (host, outer)
        if text.startswith("<... connect resumed>") and host in unfinished:
            require(text.endswith(" = 0"), "isolated probe socket connection failed")
            connects.append((host, unfinished.pop(host), sequence))
        if text.startswith("connect("):
            for socket in SOCKETS:
                if f'sun_path="{socket}"' in text:
                    if text.endswith("<unfinished ...>"):
                        require(host not in unfinished, "ambiguous unfinished probe connection")
                        unfinished[host] = socket
                        continue
                    require(text.endswith(" = 0"), "isolated probe socket connection failed")
                    connects.append((host, socket, sequence))
    require(not unfinished and set(children) == set(inner_pids)
            and len({parent for parent, _ in children.values()}) == 1
            and len({child for _, child in children.values()}) == 2
            and sorted((host, socket) for host, socket, _ in connects)
            == sorted((children[inner][1], socket) for inner, socket in zip(inner_pids, SOCKETS)),
            "tracer did not bind two separate socket clients to mapped child PIDs")
    for host, _socket, connected in connects:
        status = exits[host]
        require(len(status) == 1 and status[0][0] > connected and status[0][1] == "+++ exited with 0 +++",
                "tracer did not record a successful direct client exit after connect")


def tracer_launcher(strace, option, trace, *, record_store=False, collector=()):
    """Root-owned capture around a launcher that drops the worker to nobody."""
    require(strace == "/usr/bin/strace" and option in ("--decode-pids=pidns", "--pidns-translation"),
            "unapproved host tracer")
    require(trace.parent.is_dir() and not trace.parent.is_symlink()
            and trace.parent.stat().st_mode & 0o077 == 0, "trace directory is not private")
    require(not collector or record_store, "collector applies only to the full host trace")
    with trace.open("xb"):
        pass
    trace.chmod(0o600)
    # Keeping strace outside bwrap prevents workers from opening the capture.
    # Do not use -qq: full qualification needs direct task exit records.
    syscalls = SYSCALLS + (",writev,pwrite64,rename,renameat,renameat2,close" if record_store else "")
    string_limit = MAX_TRACED_OBJECT if record_store else 4096
    destination = "|" + shlex.join(collector) if collector else str(trace)
    return ("/usr/bin/sudo", "-n", "--", strace, "-f", "-yy", option, "-s", str(string_limit),
            "-e", f"trace={syscalls}", "-o", destination, "/usr/bin/sudo", "-n", "-u", "nobody", "--")


def probe_runtime():
    require(not any(name in os.environ for name in (
        "ACTIONS_ID_TOKEN_REQUEST_URL", "ACTIONS_ID_TOKEN_REQUEST_TOKEN", "AWS_ACCESS_KEY_ID",
        "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN", "AWS_WEB_IDENTITY_TOKEN_FILE",
    )), "host probe must run without cloud or OIDC capability")
    strace = "/usr/bin/strace"
    env = {"PATH": "/usr/bin:/bin", "LC_ALL": "C"}
    help_text = subprocess.run([strace, "--help"], env=env, check=True, capture_output=True,
                               text=True, timeout=10).stdout
    version = subprocess.run([strace, "-V"], env=env, check=True, capture_output=True,
                             text=True, timeout=10).stdout.splitlines()[0]
    require(re.fullmatch(r"strace -- version [0-9A-Za-z.+~-]+", version), "unexpected strace version output")
    option = pid_option(help_text)
    # The runner's default /tmp backing may lack fs-verity. Qualify the
    # dedicated seed volume, not the enclosing scratch filesystem.
    scratch = Path(tempfile.mkdtemp(prefix="int1452-probe-", dir="/tmp"))
    scratch.chmod(0o711)
    with seed_volume(scratch) as seed_parent:
        return probe_volume(scratch, seed_parent, env, strace, version, option)


def probe_volume(scratch, seed_parent, env, strace, version, option):
    controller = scratch / "controller"
    controller.mkdir(mode=0o700)
    cache = seed_parent / "cache"
    seed = cache / "3" / "2" / PROBE_KEY
    seed.parent.mkdir(parents=True)
    cache.chmod(0o777)
    seed.parent.parent.chmod(0o777)
    seed.parent.chmod(0o777)
    seed.write_bytes(SEED)
    seed.chmod(0o666)
    subprocess.run(["/usr/bin/sudo", "-n", "/usr/bin/chown", "65534:65534", str(seed)],
                   env=env, check=True, timeout=10)
    mounts = protect_seed(cache, {PROBE_KEY: sha256(SEED)})
    seccomp = scratch / "sandbox.bpf"
    write_seccomp(seccomp)
    worker = scratch / "worker.py"
    worker.write_bytes(Path(__file__).with_name("desktop_cache_trace_probe_worker.py").read_bytes())
    worker.chmod(0o444)
    trace = controller / "probe.trace"
    sandbox = Sandbox("/usr/bin/bwrap", seccomp, launcher=tracer_launcher(strace, option, trace))
    output = sandbox.run("trace and fs-verity host probe",
                         ["/usr/bin/python3", "-IB", "/probe.py", PROBE_KEY, sha256(SEED)],
                         readonly={worker: "/probe.py"}, writable=mounts, timeout=30, limit=4096)
    result = json.loads(output)
    require(result.get("seed") == "unchanged" and result.get("negative_controls") == 5
            and result.get("positive_controls") == 3,
            "isolated seed protection was not proved")
    with regular_file(controller, "probe.trace", TRACE_LIMIT) as stream:
        verify_pid_sockets((line.decode("utf-8") for line in stream), tuple(result["socket_child_pids"]))
    require(seed.read_bytes() == SEED, "host seed changed after the probe")
    return {"strace": version, "pid_translation": "passed", "fs_verity_nested_mount": "passed",
            "seed_volume": "ext4-verity-loop",
            "two_socket_lanes": "passed", "cloud_access": "not requested"}


if __name__ == "__main__":
    print(json.dumps(probe_runtime(), sort_keys=True))
