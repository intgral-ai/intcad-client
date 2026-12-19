"""Read a bounded, controller-owned full-build strace capture.

This parser does not launch the trace or trust a candidate-owned log. The
caller must mount the stock tools read-only, isolate each tracked unit in
its own daemon/socket lane, provision an initially empty novel cache, keep
the trace outside the sandbox, and only invoke this parser after the full
Cargo command and its namespace finish. It verifies traced argv/lineage,
not unobserved environment variables or checkout identity.
"""

import ast
from collections import defaultdict
from dataclasses import dataclass, field
import json
from pathlib import Path
import posixpath
import re

from desktop_build_isolation import regular_file
from desktop_cache_release_worker import WRAPPER
from desktop_cache_store_snapshot import MAX_ESCAPED_WRITE_LINE, MAX_TRACED_OBJECT, StoreSnapshot
from desktop_cache_transfer import TransferError, require, sha256

TRACE_LIMIT = 2 * 1024**3
LINE_LIMIT = max(1024 * 1024, MAX_ESCAPED_WRITE_LINE)
MAX_RECORDS = 250_000
CARGO = "/tools/bin/cargo"
RUSTC = "/tools/bin/rustc"
SCCACHE = "/inputs/sccache"
FORK = re.compile(r"(?:clone3?|fork|vfork)\(.*=\s+(\d+)(?: /\* (\d+) in strace's PID NS \*/)?$")
EXEC = re.compile(r'execve\("(/tools/bin/(?:cargo|rustc)|/inputs/sccache)", (\[.*\]), 0x.*\)\s+= 0$')
EXEC_PATH = re.compile(r'^execve\(("(?:[^"\\]|\\.)*"), ')
WRITE = re.compile(r'write\(2<([^>]+)>, ("(?:[^"\\]|\\.)*"), (\d+)\) = (\d+)$')
SIGCHLD = re.compile(r"CLD_EXITED, si_pid=(\d+)(?: /\* (\d+) in strace's PID NS \*/)?"
                     r", si_uid=\d+, si_status=(\d+)")


@dataclass(frozen=True)
class TraceLane:
    crate: str
    key: str
    rustc_argv: tuple
    socket: str
    daemon_log: str
    cache_directory: str
    outcome: str
    codegen_argv: tuple = ()


@dataclass
class TracePositions:
    """Optional private ordering observations for the read-only diagnostic."""

    pending: dict = field(default_factory=dict)
    births: dict = field(default_factory=lambda: defaultdict(list))


def _one(items, reason):
    require(len(items) == 1, reason)
    return items[0]


def _in_lineage(pid, expected, parent):
    seen = set()
    while pid not in seen:
        if pid == expected:
            return True
        seen.add(pid)
        relating = parent.get(pid, ())
        if len(relating) != 1:
            return False
        pid = relating[0]
    return False


def _options(argv, name):
    return tuple(argv[index + 1] if value == name and index + 1 < len(argv) else value.removeprefix(name + "=")
                 for index, value in enumerate(argv) if value == name or value.startswith(name + "="))


def _is_key_probe(argv):
    """Stock sccache runs rustc for dep-info and output names before lookup."""
    emitted, printed = _options(argv, "--emit"), _options(argv, "--print")
    return (emitted == ("dep-info",) and not printed) or printed == ("file-names",)


def _unselected_probe(argv, daemon_probe):
    args = argv[1:]
    if args in (("-vV",), ("-V",), ("--version",), ("--version", "--verbose"),
                ("--verbose", "--version"), ("--print=sysroot",), ("--print", "sysroot")):
        return True
    if (len(args) == 7 and args[:5] == ("--crate-type=rlib", "--emit=metadata", "--target",
                                       "x86_64-unknown-linux-gnu", "-o") and args[6] == "-"):
        return args[5] == "-" or re.fullmatch(
            r"/target/x86_64-unknown-linux-gnu/release/build/[a-zA-Z0-9_-]+/out/[a-zA-Z0-9_-]+", args[5])
    if daemon_probe:
        probe_file = r"/tmp/sccache-rlibreader[A-Za-z0-9]+/x\.rlib"
        return (args == ("+stable",)
                or len(args) == 4 and args[:2] == ("--crate-type=rlib", "-o") and args[3] == "-"
                and re.fullmatch(probe_file, args[2])
                or len(args) == 3 and args[:2] == ("-Z", "ls=root") and re.fullmatch(probe_file, args[2]))
    return False


def _executed_tool(text, crate_flags):
    """Reject a noncanonical spelling before it can disappear from the census."""
    if not text.endswith(" = 0"):
        return None
    require(not text.startswith("execveat("), "ambiguous executable loaded by execveat")
    stamp = EXEC_PATH.match(text)
    require(stamp is not None, "unreadable path of successful execve")
    try:
        path = ast.literal_eval(stamp[1])
    except (SyntaxError, ValueError) as error:
        raise TransferError("malformed successful execve path") from error
    if path in (CARGO, RUSTC, SCCACHE):
        return path
    # POSIX normpath preserves exactly two leading slashes; Linux resolves
    # them as one. Collapse first so descriptor aliases cannot escape.
    canonical = posixpath.normpath("/" + path.lstrip("/") if path.startswith("/") else path)
    require(posixpath.basename(canonical) not in ("cargo", "rustc", "sccache")
            and not canonical.startswith(("/proc/", "/dev/")),
            "noncanonical or descriptor-based cache control executable")
    require(path == WRAPPER or not any(flag in text[stamp.end():] for flag in crate_flags),
            "unidentified executable for a tracked crate")
    return None


def _events(path, lanes, legacy, *, positions=None):
    parents, threads, pending = defaultdict(list), defaultdict(list), {}
    execs, connections, touches, logs = [], [], [], defaultdict(list)
    exits, namespace_children, notices = defaultdict(list), defaultdict(list), defaultdict(list)
    store_witnesses = {lane.key: StoreSnapshot(lane.cache_directory, lane.key)
                       for lane in lanes if lane.outcome == "cache miss"}
    tracked_logs = {lane.daemon_log for lane in lanes}
    seed_paths = {f"{lane.cache_directory}/{lane.key[0]}/{lane.key[1]}/{lane.key}" for lane in lanes}
    sockets = {lane.socket for lane in lanes}
    crate_flags = [flag for lane in lanes
                   for flag in (f'"--crate-name", "{lane.crate}"', f'"--crate-name={lane.crate}"')]
    count = 0

    def reserve(amount=1):
        nonlocal count
        count += amount
        require(count <= MAX_RECORDS, "controller trace exceeds record budget")

    with regular_file(path.parent, path.name, TRACE_LIMIT) as trace:
        for sequence, raw in enumerate(iter(lambda: trace.readline(LINE_LIMIT + 1), b"")):
            require(len(raw) <= LINE_LIMIT and raw.endswith(b"\n"), "truncated or unbounded controller trace")
            try:
                line = raw.decode("utf-8")
            except UnicodeError as error:
                raise TransferError("malformed controller trace encoding") from error
            stamp = re.match(r"(\d+)\s+(.*)", line)
            if not stamp:
                continue
            pid, text = int(stamp[1]), stamp[2]
            entered = sequence
            if text.endswith(" <unfinished ...>"):
                require(pid not in pending, "ambiguous unfinished trace syscall")
                reserve()
                pending[pid] = text.removesuffix("<unfinished ...>")
                if positions is not None:
                    positions.pending[pid] = sequence
                continue
            if text.startswith("<... ") and " resumed>" in text:
                require(pid in pending, "unpaired resumed trace syscall")
                text = pending.pop(pid) + text.split(" resumed>", 1)[1]
                if positions is not None:
                    entered = positions.pending.pop(pid)
            for witness in store_witnesses.values():
                witness.observe(sequence, pid, text)
            fork = FORK.match(text)
            if fork:
                child = int(fork[2] or fork[1])
                reserve()
                parents[child].append(pid)
                if positions is not None:
                    positions.births[child].append((entered, sequence))
                if legacy:
                    reserve()
                    namespace_children[pid, int(fork[1])].append(child)
                if "CLONE_THREAD" in text:
                    reserve()
                    threads[child].append(pid)
            if text.startswith(("execve(", "execveat(")) and _executed_tool(text, crate_flags):
                call = EXEC.match(text)
                require(call is not None, "unreadable control-tool invocation")
                try:
                    argv = ast.literal_eval(call[2])
                except (SyntaxError, ValueError) as error:
                    raise TransferError("malformed control-tool argv") from error
                require(isinstance(argv, list) and all(isinstance(arg, str) for arg in argv),
                        "malformed control-tool argv")
                reserve()
                execs.append((sequence, pid, call[1], tuple(argv)))
            if text.startswith("connect("):
                for socket in sockets:
                    if f'sun_path="{socket}"' in text:
                        reserve()
                        connections.append((sequence, pid, socket, text.endswith(" = 0")))
            if text.startswith("utimensat(") and text.endswith(" = 0"):
                for seed in seed_paths:
                    if f'"{seed}"' in text:
                        reserve()
                        touches.append((sequence, pid, seed))
            if text.startswith(("+++ exited with ", "+++ killed by ")):
                reserve()
                exits[pid].append((sequence, text))
            if legacy and text.startswith("--- SIGCHLD "):
                notice = SIGCHLD.search(text)
                if notice:
                    reserve()
                    notices[pid, int(notice[1])].append((sequence, int(notice[2]) if notice[2] else None,
                                                         int(notice[3])))
            if text.startswith("write(2<") and any(text.startswith(f"write(2<{name}>,") for name in tracked_logs):
                call = WRITE.fullmatch(text)
                if call:
                    try:
                        message = ast.literal_eval(call[2])
                    except (SyntaxError, ValueError) as error:
                        raise TransferError("malformed daemon write") from error
                    require(int(call[3]) == int(call[4]) == len(message.encode()), "partial daemon write")
                    reserve()
                    logs[call[1]].append((sequence, pid, message.rstrip("\n")))
                elif any(marker in text for marker in
                         ("start_server:", "DiskCache::get(", "DiskCache::put", "compile result:",
                          "Stored in cache successfully", "Cache write finished")):
                    raise TransferError("incomplete daemon cache event")
    return parents, threads, execs, connections, touches, logs, exits, pending, namespace_children, notices, store_witnesses


def _exit(pid, exits, children, notices):
    direct = exits.get(pid, [])
    if direct:
        sequence, status = _one(direct, "ambiguous direct task exit")
        require(status == "+++ exited with 0 +++", "tracked task exited unsuccessfully")
        return sequence
    # Old -qq captures suppressed direct exits. A successful SIGCHLD is
    # usable only when tied to a unique child in the parent's PID namespace.
    related = [item for key, values in children.items() if values == [pid] for item in notices.get(key, ())]
    sequence, announced_pid, status = _one(related, "missing unique successful task exit")
    require(announced_pid in (None, pid) and status == 0, "tracked task exited unsuccessfully")
    return sequence


def _connections(rows, execs, parents, cargo_pid, cargo_end, client_at, client_pid, daemon_at, starter, owners):
    controls = {}
    for at, pid, socket, success in rows:
        if at == client_at and pid == client_pid:
            require(success, "cache client connection failed")
            continue
        if at < daemon_at and pid == starter:
            require(not success and owners.setdefault(pid, socket) == socket,
                    "startup is not an admitted cache request")
            continue
        # Only the controller shell's explicit post-build stats and shutdown
        # children may connect after Cargo, never a client from either lane.
        command = [call for call in execs if call[1] == pid and call[0] < at and call[2] == SCCACHE]
        require(at > cargo_end and success and len(command) == 1
                and command[0][0] > cargo_end and command[0][3][1:] in (
                    ("--show-stats",), ("--show-stats", "--stats-format", "json"), ("--stop-server",))
                and len(parents.get(cargo_pid, ())) == 1 and parents.get(pid) == parents[cargo_pid]
                and command[0][3][1] not in controls, "unattributed or cross-lane cache socket connection")
        require(owners.setdefault(pid, socket) == socket, "one controller process connected to multiple cache lanes")
        controls[command[0][3][1]] = (at, pid)
    return controls


def attribute_trace(trace_path, expected_cargo_argv, lanes, *, legacy_undecoded_exit=False,
                    require_daemon_shutdown=False):
    """Return one trace-bound record per selected full-build lane or fail closed.

    Novel export bytes come from successful daemon syscalls in this capture.
    A separate cache read is allowed only to check equality after the build.
    For a hit the caller independently validates the sealed seed bytes.
    `legacy_undecoded_exit` is only for readback of archived local strace
    captures with undecoded, non-observer exits, not for live qualification.
    Full desktop export requires direct daemon and supervisor exits after stop.
    """
    require(not (legacy_undecoded_exit and require_daemon_shutdown), "live shutdown requires direct trace exits")
    require(1 <= len(lanes) <= 2 and all(isinstance(lane, TraceLane)
            and re.fullmatch(r"[A-Za-z0-9_]{1,128}", lane.crate)
            and re.fullmatch(r"[0-9a-f]{64}", lane.key)
            and lane.outcome in ("cache hit", "cache miss")
            and lane.rustc_argv[:1] == (RUSTC,) and "--crate-name" in lane.rustc_argv
            and (lane.codegen_argv[:1] == (RUSTC,) if lane.outcome == "cache miss" else not lane.codegen_argv)
            and re.fullmatch(r"/tmp/[A-Za-z0-9_.-]+", lane.socket)
            and re.fullmatch(r"/evidence/[A-Za-z0-9_.-]+", lane.daemon_log)
            and re.fullmatch(r"/cache(?:-[A-Za-z0-9_-]+)?", lane.cache_directory)
            for lane in lanes), "invalid traced cache lane")
    for field in ("crate", "key", "socket", "daemon_log", "cache_directory"):
        require(len({getattr(lane, field) for lane in lanes}) == len(lanes), "cache lanes overlap")
    parents, threads, execs, connections, touches, logs, exits, pending, children, notices, witnesses = _events(
        Path(trace_path), lanes, legacy_undecoded_exit,
    )
    require(not pending or (legacy_undecoded_exit and all(text.strip() == "???(" for text in pending.values())),
            "controller trace ended inside a syscall")
    cargo = [row for row in execs if row[2] == CARGO and "build" in row[3]]
    c_at, c_pid, _, c_args = _one(cargo, "ambiguous full desktop Cargo invocation")
    require(c_args == expected_cargo_argv and c_args[:2] == (CARGO, "build")
            and "intcad" in c_args and "intcad-cli" in c_args, "unexpected dual-binary Cargo argv")
    c_end = _exit(c_pid, exits, children, notices)
    require(c_at < c_end, "Cargo exited before its tracked build")
    clients = [row for row in execs if row[2] == SCCACHE and row[3][1:2] == (RUSTC,)
               and _options(row[3], "--crate-name")]
    require(len(clients) == len(lanes), "ambiguous compiler cache clients")
    for at, _pid, path, argv in execs:
        if c_at < at < c_end and path in (RUSTC, SCCACHE):
            require(not any(arg.startswith("@") for arg in argv), "opaque compiler response file")
    evidence = []
    daemon_pids = set()
    key_probe_windows = []
    control_owners = {}
    for lane in lanes:
        messages = logs[lane.daemon_log]
        d_at, d_pid, _ = _one([row for row in messages
            if row[2].endswith(f"sccache::server] start_server: {lane.socket}")], "missing unique daemon start")
        require(d_pid not in daemon_pids, "cache lanes share a daemon")
        _, starter, _, _ = _one([call for call in execs if
            call[2] == SCCACHE and call[3] == (SCCACHE, "--start-server") and call[0] < d_at
            and _in_lineage(d_pid, call[1], parents)], "daemon is not a separate controller-started process")
        daemon_pids.add(d_pid)
        i_at, i_pid, _, _ = _one([row for row in clients if row[3][1:] == lane.rustc_argv],
                                "unadmitted or duplicate rustc cache request")
        require(_in_lineage(i_pid, c_pid, parents), "cache request was not launched by Cargo")
        l_at, l_pid, lookup = _one([row for row in messages if re.search(r"DiskCache::get\([0-9a-f]{64}\)$", row[2])],
                                  "missing unique daemon lookup")
        t_at, t_pid, terminal = _one([row for row in messages if "]: compile result:" in row[2]],
                                    "missing unique daemon terminal result")
        require(lookup.endswith(f"DiskCache::get({lane.key})")
                and terminal.endswith(f"sccache::server] [{lane.crate}]: compile result: {lane.outcome}"),
                "lookup or terminal result does not match lane")
        lane_connections = [row for row in connections if row[2] == lane.socket]
        s_at, _, _, _ = _one([row for row in lane_connections if row[1] == i_pid and row[3]],
                              "ambiguous daemon socket connection")
        i_end = _exit(i_pid, exits, children, notices)
        controls = _connections(lane_connections, execs, parents, c_pid, c_end, s_at, i_pid, d_at,
                                starter, control_owners)
        if require_daemon_shutdown:
            require("--stop-server" in controls, "missing traced daemon stop")
            stop_at, stop_pid = controls["--stop-server"]
            supervisor, = parents[c_pid]
            supervisor_end = _exit(supervisor, exits, {}, {})
            require(stop_at < _exit(d_pid, exits, {}, {}) < supervisor_end
                    and stop_at < _exit(stop_pid, exits, {}, {}) < supervisor_end,
                    "daemon or stop client outlived its supervisor")
        require(d_at < c_at < i_at < s_at < l_at < t_at < i_end < c_end
                and all(_in_lineage(pid, d_pid, threads) for pid in (l_pid, t_pid)),
                "cache daemon or request lineage/order mismatch")
        key_probe_windows.append((s_at, l_at, d_pid))
        compiles = [row for row in execs if row[2] == RUSTC
                    and lane.crate in _options(row[3], "--crate-name")
                    and not (s_at < row[0] < l_at and _in_lineage(row[1], d_pid, parents)
                             and _options(row[3], "--crate-name") == (lane.crate,) and _is_key_probe(row[3]))]
        writes = [row for row in messages if "DiskCache::put" in row[2] or "Stored in cache" in row[2]
                  or "Cache write finished" in row[2]]
        result = {"terminal": lane.outcome, "key": lane.key, "request_id": f"rustc-{i_pid}",
                  "invocation_sha256": sha256(json.dumps(lane.rustc_argv, separators=(",", ":")).encode()),
                  "compiler_runs": len(compiles)}
        if lane.outcome == "cache hit":
            flush_at, flush_pid, _ = _one([row for row in touches if row[2] ==
                f"{lane.cache_directory}/{lane.key[0]}/{lane.key[1]}/{lane.key}"],
                "missing unique successful seed consumption")
            require(not compiles and not writes and l_at < flush_at < t_at
                    and _in_lineage(flush_pid, d_pid, threads), "seed consumption was not a compiler-free hit")
        else:
            code_at, code_pid, _, actual = _one(compiles, "missing unique actual rustc compilation")
            exit_at = _exit(code_pid, exits, children, notices)
            require(actual == lane.codegen_argv and _in_lineage(code_pid, d_pid, parents)
                    and l_at < code_at < exit_at < t_at, "compiler execution does not match the admitted cache miss")
            require(len(writes) == 4, "missing or conflicting daemon store completion")
            put = re.search(rf"DiskCache::put_raw\({lane.key}, ([1-9][0-9]{{0,7}}) bytes\)$", writes[1][2])
            require(put is not None and int(put[1]) <= MAX_TRACED_OBJECT, "daemon store exceeds trace capture limit")
            size = int(put[1])
            expected = (
                f"DiskCache::put({lane.key})", f"DiskCache::put_raw({lane.key}, {size} bytes)",
                f"[{lane.crate}]: Stored in cache successfully!", f"[{lane.crate}]: Cache write finished in ",
            )
            require(len(writes) == len(expected)
                    and t_at < writes[0][0] < writes[1][0] < writes[2][0] < writes[3][0] < c_end
                    and all(marker in row[2] and _in_lineage(row[1], d_pid, threads)
                            for row, marker in zip(writes, expected)), "missing or conflicting daemon store completion")
            content = witnesses[lane.key].detach(expected_bytes=size, opened_after=writes[1][0],
                                                 sealed_before=writes[2][0],
                                                 is_daemon_thread=lambda pid: _in_lineage(pid, d_pid, threads))
            result.update(outcome="stored", bytes=len(content), sha256=sha256(content), detached_bytes=content)
        evidence.append(result)
        require(all(pid not in (c_pid, i_pid) and not _in_lineage(pid, d_pid, parents)
                    and not _in_lineage(d_pid, pid, parents) for pid in pending),
                "trace did not complete a tracked task or daemon syscall")
    for at, pid, path, argv in execs:
        if c_at < at < c_end and path == RUSTC and not _options(argv, "--crate-name"):
            daemon_probe = any(start < at < end and _in_lineage(pid, owner, parents)
                               for start, end, owner in key_probe_windows)
            require(_unselected_probe(argv, daemon_probe), "unclassified rustc invocation during the full desktop build")
    return tuple(evidence)
