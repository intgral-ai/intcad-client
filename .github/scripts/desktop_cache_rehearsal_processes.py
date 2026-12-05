"""Bounded, diagnostic-only exit observations from the retained host trace."""

import ast
from collections import defaultdict
import re
import signal

from desktop_build_policy import DESKTOP_RELEASE_ARGV
from desktop_cache_live_trace import CARGO, FORK, SCCACHE
from desktop_cache_release_worker import WRAPPER

_PID = re.compile(rb"^([0-9]{1,20})\s+(.*)$")
_RESUME = re.compile(rb"^<\.\.\. ([a-z0-9_]+) resumed>")
_EXIT = re.compile(rb"^\+\+\+ exited with ([0-9]{1,3}) \+\+\+$")
_KILLED = re.compile(rb"^\+\+\+ killed by (SIG[A-Z0-9]+)(?: \(core dumped\))? \+\+\+$")
_UNFINISHED = b" <unfinished ...>"
_PENDING_LIMIT = 8 * 1024 * 1024
_RECORD_LIMIT = 250_000
_SYSCALLS = (b"clone(", b"clone3(", b"fork(", b"vfork(", b"connect(")
_EXECS = (b"execve(", b"execveat(")
_EXEC_SUCCESS = re.compile(rb"\)\s+= 0$")
_KNOWN_EXEC = re.compile(
    r'execve\("(' + "|".join(map(re.escape, (CARGO, SCCACHE, WRAPPER))) + r')", (\[.*\]), 0x.*\)\s+= 0$'
)
_WRITE_RESULT = re.compile(rb'", (\d{1,10})\)\s+= (\d{1,10})$')


def _matches_exec(body):
    try:
        call = _KNOWN_EXEC.fullmatch(body.decode("utf-8"))
        if call:
            argv = ast.literal_eval(call[2])
            if isinstance(argv, list) and all(isinstance(arg, str) for arg in argv):
                return call[1], tuple(argv)
    except (UnicodeError, ValueError, SyntaxError):
        pass
    return None


class RehearsalProcesses:
    def __init__(self, lanes):
        self.lanes = lanes
        self.pending = {}
        self.pending_bytes = self.count = 0
        self.parents = defaultdict(list)
        self.exits = defaultdict(list)
        self.execs = {}
        self.exec_counts = defaultdict(int)
        self.stock_reexecs = {}
        self.cargo = []
        self.supervisors = []
        self.starts = defaultdict(list)
        self.stops = defaultdict(list)
        self.lane_stops = [dict() for _ in lanes]
        self.lane_daemons = [[] for _ in lanes]

    def observe(self, raw):
        entry = _PID.fullmatch(raw.rstrip(b"\n"))
        if not entry:
            return
        pid, body = int(entry[1]), entry[2]
        if call := _RESUME.match(body):
            old = self.pending.pop(pid, None)
            if old is None:
                return
            self.pending_bytes -= len(old[1])
            if call[1] != old[0]:
                raise ValueError("ambiguous process observation")
            body = old[1] + body[call.end():]
        elif body.endswith(_UNFINISHED):
            if (body.startswith(_SYSCALLS + _EXECS)
                    or any(body.startswith(f"write(2<{lane.daemon_log}>,".encode()) for lane in self.lanes)):
                part = body.removesuffix(_UNFINISHED)
                self.pending_bytes += len(part)
                if pid in self.pending or self.pending_bytes > _PENDING_LIMIT or len(self.pending) >= 512:
                    raise ValueError("unbounded process observations")
                self.pending[pid] = (part.split(b"(", 1)[0], part)
            return
        if body.startswith(_SYSCALLS + _EXECS + (b'write(', b'+++ ')):
            self._record(pid, body)

    def _record(self, pid, body):
        daemon_lanes = ()
        if body.startswith(b"write("):
            daemon_lanes = tuple(index for index, lane in enumerate(self.lanes)
                                 if body.startswith(f"write(2<{lane.daemon_log}>,".encode())
                                 and f'sccache::server] start_server: {lane.socket}\\n"'.encode() in body)
            if not daemon_lanes:
                return
        self.count += 1
        if self.count > _RECORD_LIMIT:
            raise ValueError("too many process observations")
        if daemon_lanes:
            match = _WRITE_RESULT.search(body)
            if match and int(match[1]) == int(match[2]) > 0:
                for index in daemon_lanes:
                    self.lane_daemons[index].append((pid, self.count))
        elif match := _EXIT.fullmatch(body):
            self.exits[pid].append((self.count, int(match[1])))
        elif match := _KILLED.fullmatch(body):
            known = signal.Signals.__members__.get(match[1].decode("ascii"))
            self.exits[pid].append((self.count, -int(known) if known is not None else None))
        elif body.startswith(_SYSCALLS[:-1]):
            if match := FORK.fullmatch(body.decode("utf-8", errors="replace")):
                self.parents[int(match[2] or match[1])].append((pid, self.count))
        elif body.startswith(b"connect(") and pid in self.stops:
            for index, lane in enumerate(self.lanes):
                if f'{{sa_family=AF_UNIX, sun_path="{lane.socket}"}}'.encode() in body:
                    self.lane_stops[index].setdefault(pid, self.count)
        elif body.startswith(_EXECS) and _EXEC_SUCCESS.search(body):
            self.execs[pid] = self.count
            self.exec_counts[pid] += 1
            item = _matches_exec(body)
            if item is None:
                return
            path, argv = item
            if path == CARGO and argv == DESKTOP_RELEASE_ARGV:
                self.cargo.append((pid, self.count))
            elif path == WRAPPER and argv == (WRAPPER, "--supervise", *DESKTOP_RELEASE_ARGV):
                self.supervisors.append((pid, self.count))
            elif path == SCCACHE and argv == (SCCACHE,):
                self.stock_reexecs[pid] = self.count
            elif path == SCCACHE and argv == (SCCACHE, "--start-server"):
                self.starts[pid].append(self.count)
            elif path == SCCACHE and argv == (SCCACHE, "--stop-server"):
                self.stops[pid].append(self.count)

    def summary(self):
        def unique_exit(observations):
            if len(observations) != 1:
                return None
            pid, observed = observations[0]
            events = self.exits.get(pid, ())
            if (len(events) == 1 and observed < events[0][0] and pid not in self.pending
                    and self.execs.get(pid, 0) <= observed):
                return events[0][1]
            return None

        def unique_starter(pid, observed):
            daemon = pid
            visited = {pid}
            found = False
            for _ in range(64):
                parents = self.parents.get(pid, ())
                if not parents:
                    return found
                if len(parents) != 1:
                    return False
                parent, forked = parents[0]
                if parent in visited or forked >= observed or pid in self.pending:
                    return False
                if not found and self.execs.get(pid, 0) > forked:
                    if (pid == daemon or self.exec_counts[pid] != 1
                            or self.stock_reexecs.get(pid) != self.execs[pid]):
                        return False
                if starts := self.starts.get(parent):
                    if found or len(starts) != 1 or self.execs.get(parent) != starts[0] or starts[0] >= forked:
                        return False
                    found = True
                visited.add(parent)
                # A blocked parent can report its fork return after the child runs.
                pid = parent
            return False

        pending_cargo = any(part.startswith(f'execve("{CARGO}",'.encode())
                            for _, part in self.pending.values())
        cargo_exit = None if pending_cargo else unique_exit(self.cargo)
        supervisor = None
        if len(self.supervisors) == 1:
            pid, started = self.supervisors[0]
            if pid not in self.pending and self.execs.get(pid) == started:
                supervisor = (pid, started)

        def is_cleanup(pid, contacted):
            if supervisor is None or pending_cargo:
                return False
            owner, owner_started = supervisor
            stop_starts = self.stops[pid]
            if len(stop_starts) != 1 or self.execs[pid] != stop_starts[0]:
                return False
            started = stop_starts[0]
            parents = self.parents.get(pid, ())
            if (len(parents) != 1 or parents[0][0] != owner
                    or not owner_started < parents[0][1] < contacted or started >= contacted):
                return False
            if self.cargo:
                if cargo_exit is None:
                    return False
                cargo_pid, _ = self.cargo[0]
                cargo_parents = self.parents.get(cargo_pid, ())
                if (len(cargo_parents) != 1 or cargo_parents[0][0] != owner
                        or self.exits[cargo_pid][0][0] >= started):
                    return False
            return True

        lanes = []
        for daemons, sockets in zip(self.lane_daemons, self.lane_stops):
            daemon_exit = None
            if len(daemons) == 1:
                pid, seen = daemons[0]
                if (unique_starter(pid, seen)
                        and sum(any(row[0] == pid for row in lane) for lane in self.lane_daemons) == 1):
                    daemon_exit = unique_exit([(pid, seen)])
            stops = []
            if len(sockets) == 1:
                pid, contacted = next(iter(sockets.items()))
                if sum(pid in lane for lane in self.lane_stops) == 1 and is_cleanup(pid, contacted):
                    stops.append((pid, contacted))
            lanes.append({"daemon_exit": daemon_exit, "stop_exit": unique_exit(stops)})
        return {"cargo_exit": cargo_exit, "lane_exits": lanes}
