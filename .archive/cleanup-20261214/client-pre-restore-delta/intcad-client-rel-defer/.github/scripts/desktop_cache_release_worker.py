#!/usr/bin/python3 -I
"""Read-only supervisor and rustc wrapper for the offline cache sandbox."""

from contextlib import ExitStack
import json
import os
from pathlib import Path
import subprocess
import sys
import time

SCCACHE = "/inputs/sccache"
WRAPPER = "/inputs/wrapper"
RECIPES = "/inputs/cache-recipes.json"
RUSTC = "/tools/bin/rustc"


def _clean(env):
    return {name: value for name, value in env.items() if not name.startswith("SCCACHE_")}


def _lane_env(env, lane):
    return _clean(env) | {
        "SCCACHE_SERVER_UDS": lane["socket"],
        "SCCACHE_DIR": lane["cache_directory"],
        "SCCACHE_ERROR_LOG": lane["daemon_log"],
        "SCCACHE_LOG": "trace",
        "SCCACHE_CACHE_SIZE": "32M",
        # The bounded supervisor, not an idle timer, owns these daemons' shutdown.
        "SCCACHE_IDLE_TIMEOUT": "0",
    }


def compiler_command(argv, lanes, env):
    argv = tuple(argv)
    if argv[:1] != (RUSTC,) or any(arg.startswith("@") for arg in argv):
        raise RuntimeError("unexpected or opaque rustc invocation")
    for lane in lanes:
        if argv == tuple(lane["rustc_argv"]):
            return (SCCACHE, *argv), _lane_env(env, lane)
    names = {arg.split("=", 1)[1] for arg in argv if arg.startswith("--crate-name=")}
    names.update(value for arg, value in zip(argv, argv[1:]) if arg == "--crate-name")
    if names.intersection(lane["crate"] for lane in lanes):
        raise RuntimeError("tracked rustc invocation does not match its pinned recipe")
    return argv, _clean(env)


def supervise(argv, lanes, env, *, run=subprocess.run):
    if env.get("CARGO_NET_OFFLINE") != "true":
        raise RuntimeError("release worker requires offline Cargo")
    base = _clean(env)
    base.pop("RUSTC_WRAPPER", None)
    base.pop("RUSTC_WORKSPACE_WRAPPER", None)
    with ExitStack() as stop:
        for lane in lanes:
            lane_env = _lane_env(base, lane)
            # Register first: a start command can fail after spawning a
            # process. ExitStack attempts both stops even when one fails.
            stop.callback(run, (SCCACHE, "--stop-server"), env=lane_env, check=True, timeout=30)
            run((SCCACHE, "--start-server"), env=lane_env, check=True, timeout=30)
        run(tuple(argv), env=base | {"RUSTC": RUSTC, "RUSTC_WRAPPER": WRAPPER}, check=True)
    # This worker is PID 1. The daemon descendants left by the startup clients
    # are adopted here. Do not let namespace teardown turn a stop reply into
    # an apparent successful daemon shutdown.
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        try:
            pid, status = os.waitpid(-1, os.WNOHANG)
        except ChildProcessError:
            return
        if pid == 0:
            time.sleep(0.025)
        elif status != 0:
            raise RuntimeError("release child exited unsuccessfully")
    raise RuntimeError("release child did not exit after shutdown")


def main(argv):
    lanes = json.loads(Path(RECIPES).read_bytes())
    if argv[:1] == ["--supervise"]:
        if os.getpid() != 1:
            raise RuntimeError("release supervisor must run as namespace PID 1")
        supervise(argv[1:], lanes, os.environ)
    else:
        command, env = compiler_command(argv, lanes, os.environ)
        os.execve(command[0], command, env)


if __name__ == "__main__":
    main(sys.argv[1:])
