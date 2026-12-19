from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import desktop_cache_live_trace as live
from desktop_cache_transfer import TransferError


KEY = "32d" + "a" * 61
CARGO = ["/tools/bin/cargo", "build", "--release", "--bin", "intcad", "--bin", "intcad-cli"]
RUSTC = ["/tools/bin/rustc", "--crate-name", "solidcraft_geom", "/src/lib.rs"]


def event(pid, text):
    return f"{pid} {text}\n"


def execve(pid, binary, args):
    import json
    return event(pid, f'execve("{binary}", {json.dumps(args)}, 0x100 /* vars */) = 0')


def daemon(pid, text):
    size = len(f"[date DEBUG {text}\n".encode())
    return event(pid, f'write(2</evidence/daemon.log>, "[date DEBUG {text}\\n", {size}) = {size}')


def disk_commit(pid, root, key, payload):
    temporary = f"{root}/.sccachetmpProbe"
    final = f"{root}/{key[0]}/{key[1]}/{key}"
    encoded = "".join(f"\\x{byte:02x}" for byte in payload)
    return [
        event(pid, f'write(14<{temporary}>, "{encoded}", {len(payload)}) = {len(payload)}'),
        event(pid, f'renameat(AT_FDCWD</>, "{temporary}", AT_FDCWD</>, "{final}") = 0'),
        event(pid, f'close(14<{final}>) = 0'),
    ]


def interleaved_store(lines, novel, payload):
    argv = ["/tools/bin/rustc", "--crate-name", "other", "/src/other.rs"]

    def other(pid, text):
        return daemon(pid, text).replace("/evidence/daemon.log", "/evidence/other.log")

    return lines[:4] + [
        execve(50, "/inputs/sccache", ["/inputs/sccache", "--start-server"]),
        event(50, "clone(child_stack=NULL) = 51"),
        other(51, "sccache::server] start_server: /tmp/other.sock"),
        event(51, "clone(flags=CLONE_THREAD|CLONE_VM) = 52"),
    ] + lines[4:8] + [
        event(20, "clone(child_stack=NULL) = 22"),
        execve(22, "/inputs/sccache", ["/inputs/sccache", *argv]),
        event(22, 'connect(8, {sa_family=AF_UNIX, sun_path="/tmp/other.sock"}, 20) = 0'),
        other(52, f"sccache::cache::disk] DiskCache::get({novel})"),
    ] + lines[8:-1] + [
        event(52, "clone(child_stack=NULL) = 53"),
        execve(53, "/tools/bin/rustc", argv),
        event(53, "+++ exited with 0 +++"),
        other(52, "sccache::server] [other]: compile result: cache miss"),
        other(52, f"sccache::cache::disk] DiskCache::put({novel})"),
        other(52, f"sccache::cache::disk] DiskCache::put_raw({novel}, {len(payload)} bytes)"),
        *disk_commit(52, "/cache-other", novel, payload),
        other(52, "sccache::compiler::compiler] [other]: Stored in cache successfully!"),
        other(52, "sccache::server] [other]: Cache write finished in 0.000 s"),
        event(22, "+++ exited with 0 +++"),
        event(20, "+++ exited with 0 +++"),
    ], argv


def launcher_rows(lines, novel_argv, *, daemon_failure=None):
    """Use the same process relationships and paths as the release launcher."""
    wrapper = live.WRAPPER
    rows = [event(1, "clone(child_stack=NULL) = 20")]
    for line in lines:
        for pid, argv in ((21, RUSTC), (22, novel_argv)):
            if line == execve(pid, "/inputs/sccache", ["/inputs/sccache", *argv]):
                rows.append(execve(pid, wrapper, [wrapper, *argv]))
        rows.append(line)
    for client, daemon_pid, socket in ((55, 51, "/tmp/other.sock"), (56, 11, "/tmp/cache.sock")):
        rows.extend((
            event(1, f"clone(child_stack=NULL) = {client}"),
            execve(client, "/inputs/sccache", ["/inputs/sccache", "--stop-server"]),
            event(client, f'connect(8, {{sa_family=AF_UNIX, sun_path="{socket}"}}, 20) = 0'),
            event(client, "+++ exited with 0 +++"),
        ))
        if daemon_failure == "killed" and daemon_pid == 51:
            rows.append(event(daemon_pid, "+++ killed by SIGKILL +++"))
        elif daemon_failure != "no-exit" or daemon_pid != 51:
            rows.append(event(daemon_pid, "+++ exited with 0 +++"))
    rows.append(event(1, "+++ exited with 0 +++"))
    return rows


class LiveTraceTests(unittest.TestCase):
    def setUp(self):
        self.lines = [
            execve(10, "/inputs/sccache", ["/inputs/sccache", "--start-server"]),
            event(10, "clone(child_stack=NULL) = 11"),
            daemon(11, "sccache::server] start_server: /tmp/cache.sock"),
            event(11, "clone(flags=CLONE_THREAD|CLONE_VM) = 12"),
            execve(20, "/tools/bin/cargo", CARGO),
            event(20, "clone(child_stack=NULL) = 21"),
            execve(21, "/inputs/sccache", ["/inputs/sccache", *RUSTC]),
            event(21, 'connect(8, {sa_family=AF_UNIX, sun_path="/tmp/cache.sock"}, 20) = 0'),
            daemon(12, f"sccache::cache::disk] DiskCache::get({KEY})"),
            event(12, f'utimensat(AT_FDCWD, "/cache/3/2/{KEY}", NULL, 0) = 0'),
            daemon(12, "sccache::server] [solidcraft_geom]: compile result: cache hit"),
            event(21, "+++ exited with 0 +++"),
            event(20, "+++ exited with 0 +++"),
        ]

    def observe(self, *, outcome="cache hit", legacy_undecoded_exit=False):
        with TemporaryDirectory() as directory:
            trace = Path(directory) / "host.trace"
            trace.write_text("".join(self.lines))
            lane = live.TraceLane("solidcraft_geom", KEY, tuple(RUSTC), "/tmp/cache.sock", "/evidence/daemon.log",
                                  "/cache", outcome, codegen_argv=tuple(RUSTC) if outcome == "cache miss" else ())
            return live.attribute_trace(trace, tuple(CARGO), (lane,),
                                        legacy_undecoded_exit=legacy_undecoded_exit)[0]

    def test_consumed_hit_is_traced_to_daemon_and_cargo_not_stdout(self):
        hit = self.observe()
        self.assertEqual((hit["terminal"], hit["compiler_runs"], hit["key"]), ("cache hit", 0, KEY))
        self.assertEqual(hit["request_id"], "rustc-21")

    def test_only_daemon_prelookup_dependency_and_file_name_probes_are_not_compiles(self):
        before, after = self.lines[:8], self.lines[8:]
        self.lines = before + [
            event(12, "clone(child_stack=NULL) = 30"),
            execve(30, "/tools/bin/rustc", [*RUSTC, "--emit", "dep-info"]),
            event(12, "clone(child_stack=NULL) = 31"),
            execve(31, "/tools/bin/rustc", [*RUSTC, "--emit=dep-info,metadata,link", "--print", "file-names"]),
        ] + after
        self.assertEqual(self.observe()["compiler_runs"], 0)
        self.lines[9] = execve(30, "/tools/bin/rustc", [*RUSTC, "--emit", "dep-info,metadata"])
        with self.assertRaises(TransferError):
            self.observe()

    def test_wrong_lineage_ambiguous_rpc_and_truncated_terminal_are_unknown(self):
        original = self.lines[:]
        for variant in (
            original[:10] + [daemon(99, "sccache::server] [solidcraft_geom]: compile result: cache hit")] + original[11:],
            original[:8] + [event(99, 'connect(7, {sa_family=AF_UNIX, sun_path="/tmp/cache.sock"}, 20) = 0')]
            + original[8:],
            original[:-1] + [original[-1][:-1]],
            original + [execve(22, "/inputs/sccache", ["/inputs/sccache", *RUSTC])],
        ):
            self.lines = variant
            with self.assertRaises(TransferError):
                self.observe()

    def test_nonzero_or_missing_client_and_cargo_exit_fail_closed(self):
        original = self.lines[:]
        for end in ([], original[-2:-1], [event(21, "+++ exited with 1 +++"), original[-1]],
                    [original[-2], event(20, "+++ exited with 101 +++")]):
            with self.subTest(end=end), self.assertRaises(TransferError):
                self.lines = original[:-2] + end
                self.observe()

    def test_opaque_rustc_response_file_before_cargo_exit_fails_closed(self):
        self.lines.insert(-1, execve(41, "/tools/bin/rustc", ["/tools/bin/rustc", "@/tmp/codegen.rsp"]))
        with self.assertRaises(TransferError):
            self.observe()

    def test_noncanonical_compiler_execution_never_qualifies_as_zero_codegen(self):
        original = self.lines[:]
        for alternate in ("/tools/bin/../bin/rustc", "/tools//bin/rustc", "rustc", "/tmp/tool-copy"):
            with self.subTest(path=alternate), self.assertRaises(TransferError):
                self.lines = original[:-1] + [execve(41, alternate, RUSTC), original[-1]]
                self.observe()
        for alternate in ("/proc/self/fd/8", "//proc/self/fd/8", "/dev/fd/8", "//dev/fd/8", "/dev/stdin"):
            with self.subTest(path=alternate), self.assertRaises(TransferError):
                self.lines = original[:-1] + [execve(41, alternate, ["opaque-compiler"]), original[-1]]
                self.observe()
        self.lines = original[:-1] + [
            event(41, 'execveat(8, "", ["compiler"], 0x100, AT_EMPTY_PATH) = 0'), original[-1],
        ]
        with self.assertRaises(TransferError):
            self.observe()

    def test_repeated_touch_records_count_toward_budget(self):
        self.lines[-2:-2] = [event(12, f'utimensat(AT_FDCWD, "/cache/3/2/{KEY}", NULL, 0) = 0')] * 25
        with patch.object(live, "MAX_RECORDS", 20), self.assertRaisesRegex(TransferError, "record budget"):
            self.observe()

    def test_store_needs_daemon_miss_compiler_exit_and_exact_snapshot(self):
        self.lines = self.lines[:9] + [
            event(12, "clone(child_stack=NULL) = 30"),
            execve(30, "/tools/bin/rustc", RUSTC),
            event(30, "+++ exited with 0 +++"),
            daemon(12, "sccache::server] [solidcraft_geom]: compile result: cache miss"),
            daemon(12, f"sccache::cache::disk] DiskCache::put({KEY})"),
            daemon(12, f"sccache::cache::disk] DiskCache::put_raw({KEY}, 4 bytes)"),
            *disk_commit(12, "/cache", KEY, b"seed"),
            daemon(12, "sccache::compiler::compiler] [solidcraft_geom]: Stored in cache successfully!"),
            daemon(12, "sccache::server] [solidcraft_geom]: Cache write finished in 0.000 s"),
            event(21, "+++ exited with 0 +++"),
            event(20, "+++ exited with 0 +++"),
        ]
        record = self.observe(outcome="cache miss")
        self.assertEqual((record["outcome"], record["compiler_runs"], record["bytes"]), ("stored", 1, 4))
        self.assertEqual(record["detached_bytes"], b"seed")
        write, = [i for i, text in enumerate(self.lines) if "write(14</cache/.sccachetmpProbe>" in text]
        original = self.lines[write]
        self.lines[write] = original.replace(" = 4", " = 3")
        with self.assertRaises(TransferError):
            self.observe(outcome="cache miss")
        self.lines[write] = original
        self.lines[10] = execve(30, "/tools/bin/rustc", [*RUSTC[:-1], "/different/lib.rs"])
        with self.assertRaises(TransferError):
            self.observe(outcome="cache miss")
        self.lines[10] = execve(30, "/tools/bin/rustc", RUSTC)
        del self.lines[-3]
        with self.assertRaises(TransferError):
            self.observe(outcome="cache miss")

    def test_only_legacy_readback_allows_unknown_exit_of_untracked_task(self):
        self.lines.append(event(99, "???( <unfinished ...>"))
        with self.assertRaises(TransferError):
            self.observe()
        self.assertEqual(self.observe(legacy_undecoded_exit=True)["terminal"], "cache hit")
        self.lines[-1] = event(12, "???( <unfinished ...>")
        with self.assertRaises(TransferError):
            self.observe(legacy_undecoded_exit=True)

    def test_two_interleaved_lanes_never_allow_a_cross_lane_connection(self):
        novel = "bcd" + "0" * 61
        self.lines, argv = interleaved_store(self.lines, novel, b"novel")
        with TemporaryDirectory() as directory:
            path = Path(directory) / "two-lane.trace"
            path.write_text("".join(self.lines))
            hit = live.TraceLane("solidcraft_geom", KEY, tuple(RUSTC), "/tmp/cache.sock",
                                 "/evidence/daemon.log", "/cache", "cache hit")
            miss = live.TraceLane("other", novel, tuple(argv), "/tmp/other.sock",
                                  "/evidence/other.log", "/cache-other", "cache miss", codegen_argv=tuple(argv))
            rows = live.attribute_trace(path, tuple(CARGO), (hit, miss))
            self.assertEqual([row["terminal"] for row in rows], ["cache hit", "cache miss"])
            original = self.lines[:]
            self.lines.insert(-2, event(22, 'connect(9, {sa_family=AF_UNIX, sun_path="/tmp/cache.sock"}, 20) = 0'))
            path.write_text("".join(self.lines))
            with self.assertRaises(TransferError):
                live.attribute_trace(path, tuple(CARGO), (hit, miss))
            self.lines = [event(1, "clone(child_stack=NULL) = 20"), *original,
                          event(1, "clone(child_stack=NULL) = 55"),
                          execve(55, "/inputs/sccache", ["/inputs/sccache", "--show-stats"]),
                          event(55, 'connect(8, {sa_family=AF_UNIX, sun_path="/tmp/cache.sock"}, 20) = 0')]
            path.write_text("".join(self.lines))
            self.assertEqual(len(live.attribute_trace(path, tuple(CARGO), (hit, miss))), 2)
            self.lines.append(event(55, 'connect(9, {sa_family=AF_UNIX, sun_path="/tmp/other.sock"}, 20) = 0'))
            path.write_text("".join(self.lines))
            with self.assertRaises(TransferError):
                live.attribute_trace(path, tuple(CARGO), (hit, miss))

    def test_quoted_unfinished_marker_is_not_a_syscall_boundary(self):
        novel = "bcd" + "0" * 61
        payload = b"<unfinished ...>"
        lines, argv = interleaved_store(self.lines, novel, payload)
        escaped = "".join(f"\\x{byte:02x}" for byte in payload)
        with TemporaryDirectory() as directory:
            path = Path(directory) / "two-lane.trace"
            path.write_text("".join(lines).replace(escaped, payload.decode()))
            hit = live.TraceLane("solidcraft_geom", KEY, tuple(RUSTC), "/tmp/cache.sock",
                                 "/evidence/daemon.log", "/cache", "cache hit")
            miss = live.TraceLane("other", novel, tuple(argv), "/tmp/other.sock",
                                  "/evidence/other.log", "/cache-other", "cache miss", codegen_argv=tuple(argv))
            _, store = live.attribute_trace(path, tuple(CARGO), (hit, miss))
            self.assertEqual(store["detached_bytes"], payload)
