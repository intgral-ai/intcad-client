"""Qualification-only observer for one controller-selected, isolated rustc replay.

This is not a live Cargo observer. A trusted controller supplies an admitted
recipe and runs only the pinned compiler/cache tools in a fresh offline
sandbox. Do not feed this module traces from the candidate build namespace.
"""

import json
from pathlib import Path
import re

from desktop_build_isolation import read_regular
from desktop_cache_transfer import MAX_OBJECT, import_seed, require, sha256, strict_json

TARGET = "x86_64-unknown-linux-gnu"
GEOM_DIR = "/cargo/git/checkouts/intcad-platform-8294e6339660c5b2/bf8988d/crates/geom"


def dependency_snapshot_sha256(root):
    """Digest a small, separately admitted public dependency snapshot."""
    root = Path(root)
    require(root.is_dir() and not root.is_symlink(), "invalid dependency snapshot directory")
    records = {}
    size = 0
    for index, entry in enumerate(root.rglob("*")):
        require(index < 256 and not entry.is_symlink(), "invalid dependency snapshot entry")
        if entry.is_dir():
            continue
        name = entry.relative_to(root).as_posix()
        content = read_regular(root, name, limit=32 * 1024 * 1024)
        size += len(content)
        require(size <= 256 * 1024 * 1024, "dependency snapshot exceeds budget")
        records[name] = sha256(content)
    require(bool(records), "empty dependency snapshot")
    return sha256(json.dumps(records, sort_keys=True, separators=(",", ":")).encode())


def isolated_replay(sandbox, *, request_file, sccache, source, toolchain, cargo,
                    trusted_dependencies, dependencies_sha256, output):
    """Adapt the existing Sandbox to the observer, without changing desktop build.

    Paths are independently admitted controller-owned snapshots. The dependency
    pin must name trusted executable closure bytes, not a candidate target.
    Mount dependencies read-only; output and cache are separate writable paths.
    """
    worker = Path(__file__).with_name("desktop_cache_replay.py")
    readonly = {request_file: "/request.json", sccache: "/inputs/sccache", worker: "/replay.py",
                source: "/src", toolchain: "/tools", cargo: "/cargo", trusted_dependencies: "/target"}

    def run(recipe, cache):
        require(dependency_snapshot_sha256(trusted_dependencies) == dependencies_sha256,
                "dependency snapshot identity mismatch")
        captured = sandbox.run(
            "independent cache replay", ["/usr/bin/python3", "-I", "-B", "/replay.py", sha256(recipe)],
            readonly=readonly, writable={output: "/replay-output", cache: "/cache"},
            limit=3 * 1024 * 1024, timeout=180,
        )
        streams = strict_json(captured)
        return streams["stats"].encode(), streams["trace"].encode()

    return run


def observe_seeded(store, ledger, ledger_sha256, client_run, private_prefix, cache_parent,
                   recipe, invocation_sha256, key, run_isolated):
    """Return one bound hit, or raise without crediting the invocation.

    `run_isolated(recipe, cache)` is a controller-owned execution adapter,
    not a data input. It must enforce read-only pinned inputs, an isolated
    offline namespace, a fresh daemon and no candidate scripts/processes.
    It returns bounded (JSON stats, stock daemon trace) bytes after that
    namespace exits, and raises if execution or capture fails.
    """
    require(type(recipe) is bytes and 0 < len(recipe) <= 64 * 1024 and sha256(recipe) == invocation_sha256,
            "rustc recipe is not the admitted bytes")
    require(isinstance(key, str) and re.fullmatch(r"[a-f0-9]{64}", key), "invalid observed cache key")
    request = strict_json(recipe)
    argv = request["argv"]
    require(request["cwd"] == GEOM_DIR and argv[0] == "/tools/bin/rustc"
            and argv[argv.index("--crate-name") + 1] == "solidcraft_geom"
            and argv[argv.index("--target") + 1] == TARGET
            and argv.count("--out-dir") == 1
            and argv[argv.index("--out-dir") + 1] == f"/target/{TARGET}/release/deps"
            and request["env"].get("CARGO_NET_OFFLINE") == "true"
            and "CARGO_PRIMARY_PACKAGE" not in request["env"], "unexpected rustc recipe")
    cache = import_seed(store, ledger, ledger_sha256, client_run, private_prefix, cache_parent)
    suffix = f"{key[0]}/{key[1]}/{key}"
    # Read from the controller-owned directory, not from a sandbox report.
    content = read_regular(cache, suffix, limit=MAX_OBJECT)
    object_sha256 = sha256(content)
    record, = [row for row in strict_json(ledger)["objects"]
               if row["suffix"] == f"{key[0]}/{key[1]}/{key[2]}/{key}"]
    require(len(content) == record["bytes"] and object_sha256 == record["sha256"], "local seed changed")
    raw_stats, trace = run_isolated(recipe, cache)
    require(type(raw_stats) is bytes and len(raw_stats) <= 64 * 1024
            and type(trace) is bytes and len(trace) <= 1024 * 1024, "unbounded observer capture")
    lookups = list(re.finditer(rb"DiskCache::get\(([0-9a-f]{64})\)\r?\n", trace))
    terminals = list(re.finditer(rb"sccache::server\] \[([^\]\n]+)\]: compile result: ([^\r\n]+)", trace))
    stats = strict_json(raw_stats)["stats"]
    require(len(lookups) == len(terminals) == 1 and lookups[0].group(1) == key.encode()
            and terminals[0].groups() == (b"solidcraft_geom", b"cache hit")
            and lookups[0].start() < terminals[0].start()
            and b"DiskCache::put(" not in trace and b"DiskCache::put_raw(" not in trace
            and stats["compile_requests"] == 1 and stats["cache_hits"]["counts"] == {"Rust": 1}
            and not stats["cache_misses"]["counts"] and not stats["cache_errors"]["counts"]
            and all(stats[field] == 0 for field in ("compilations", "cache_writes", "cache_read_errors",
                                                   "cache_write_errors", "cache_timeouts", "compile_fails")),
            "missing or conflicting terminal cache evidence")
    require(read_regular(cache, suffix, limit=MAX_OBJECT) == content, "seed changed during replay")
    return {"schema": 1, "scope": "isolated rustc replay", "client_run": client_run,
            "ledger_sha256": ledger_sha256, "target": TARGET, "unit": "solidcraft-geom",
            "invocation_sha256": invocation_sha256, "key": key, "object_sha256": object_sha256,
            "outcome": "cache hit", "compiler_runs": 0}
