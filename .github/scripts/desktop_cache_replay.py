"""Trusted worker for a single rustc request; run only inside the offline sandbox."""

import hashlib
import json
from pathlib import Path
import resource
import subprocess
import sys
import tempfile


def run(expected_sha256):
    with open("/request.json", "rb") as source:
        raw = source.read(64 * 1024 + 1)
    if len(raw) > 64 * 1024 or hashlib.sha256(raw).hexdigest() != expected_sha256:
        raise ValueError("request changed after controller admission")
    request = json.loads(raw)
    argv = request["argv"]
    if argv[0] != "/tools/bin/rustc":
        raise ValueError("unexpected compiler")
    out = argv.index("--out-dir") + 1
    if argv[out] != "/target/x86_64-unknown-linux-gnu/release/deps":
        raise ValueError("unexpected recorded output directory")
    # The stock Rust key excludes --out-dir, not the dependency bytes.
    argv[out] = "/replay-output"
    file_limit = 16 * 1024 * 1024
    resource.setrlimit(resource.RLIMIT_FSIZE, (file_limit, file_limit))
    cache = "/inputs/sccache"
    trace = Path("/tmp/sccache-daemon.log")
    env = {k: v for k, v in request["env"].items() if k.startswith("CARGO_")}
    env.update(PATH="/tools/bin:/usr/bin:/bin", HOME="/tmp", LC_ALL="C",
               SCCACHE_DIR="/cache", SCCACHE_CACHE_SIZE="64M", SCCACHE_LOG="trace",
               SCCACHE_SERVER_UDS="/tmp/sccache.sock", SCCACHE_ERROR_LOG=str(trace),
               LD_LIBRARY_PATH="/target/release/deps")
    subprocess.run([cache, "--start-server"], env=env, check=True, stdout=subprocess.DEVNULL)
    try:
        subprocess.run([cache, *argv], env=env, cwd=request["cwd"], check=True, stdout=subprocess.DEVNULL)
        with tempfile.TemporaryFile() as capture:
            subprocess.run([cache, "--show-stats", "--stats-format", "json"], env=env, check=True,
                           stdout=capture)
            capture.seek(0)
            stats = capture.read(64 * 1024 + 1)
    finally:
        subprocess.run([cache, "--stop-server"], env=env, check=True, stdout=subprocess.DEVNULL)
    with trace.open("rb") as stream:
        log = stream.read(1024 * 1024 + 1)
    if len(stats) > 64 * 1024 or len(log) > 1024 * 1024:
        raise ValueError("observer output exceeded limit")
    return {"stats": stats.decode(), "trace": log.decode()}


if __name__ == "__main__":
    print(json.dumps(run(sys.argv[1]), ensure_ascii=False))
