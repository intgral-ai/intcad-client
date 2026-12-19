"""Redacted diagnostics for trace records still pending at strict verification."""

from collections import Counter, defaultdict
import re

from desktop_build_policy import DESKTOP_RELEASE_ARGV
from desktop_cache_live_trace import CARGO, SCCACHE, TracePositions, _events

_FAMILIES = {
    "undecoded": ("???", "????"),
    "exec": ("execve", "execveat"),
    "process": ("clone", "clone3", "fork", "vfork"),
    "socket": ("connect", "accept", "accept4"),
    "storage": ("write", "writev", "pwrite64", "rename", "renameat", "renameat2", "close", "utimensat"),
}
_SYSCALL_FAMILY = {call: family for family, calls in _FAMILIES.items() for call in calls}
_EXIT_STATUS = re.compile(r"\+\+\+ exited with ([0-9]{1,3}) \+\+\+")
_SIGNAL_STATUS = re.compile(r"\+\+\+ killed by SIG[A-Z0-9]+(?: \(core dumped\))? \+\+\+")


def _ancestry(pid, parents):
    chain = set()
    for _ in range(64):
        if pid in chain:
            break
        chain.add(pid)
        owners = parents.get(pid, ())
        if not owners:
            return chain
        if len(owners) != 1:
            break
        pid = owners[0]
    return None


def _terminal(rows, births, pending_at):
    later = [(at, status) for at, status in rows if at > pending_at]
    if not later:
        return "no-direct-terminal"
    if len(rows) != 1 or any(pending_at < began < later[0][0] for began, _ in births):
        return "ambiguous"
    _, status = later[0]
    if match := _EXIT_STATUS.fullmatch(status):
        return "exited-zero" if int(match[1]) == 0 else "exited-nonzero"
    if _SIGNAL_STATUS.fullmatch(status):
        return "signaled"
    return "unrecognized"


def _ordered_starter_path(starter, started, daemon, announced, parents, births):
    # A child can run before its parent's split fork line resumes. Compare
    # syscall entries, not resume positions, along the known ancestry.
    task, before = daemon, announced
    for _ in range(64):
        owners, forks = parents.get(task, ()), births.get(task, ())
        if len(owners) != 1 or len(forks) != 1:
            return False
        began, _ = forks[0]
        if not started < began < before:
            return False
        if owners[0] == starter:
            return True
        task, before = owners[0], began
    return False


def pending_trace_summary(trace, lanes):
    """Return only grouped fixed codes; this never qualifies or clears a pending syscall."""
    positions = TracePositions()
    parents, _, execs, _, _, logs, exits, pending, *_ = _events(trace, lanes, False, positions=positions)
    cargo = [(at, pid) for at, pid, path, argv in execs if path == CARGO and argv == DESKTOP_RELEASE_ARGV]
    build_at, build = cargo[0] if len(cargo) == 1 else (None, None)
    owners = parents.get(build, ())
    supervisor = owners[0] if len(owners) == 1 else None
    starts, stops = defaultdict(list), defaultdict(list)
    for at, pid, path, argv in execs:
        if path == SCCACHE and argv == (SCCACHE, "--start-server"):
            starts[pid].append(at)
        elif path == SCCACHE and argv == (SCCACHE, "--stop-server"):
            stops[pid].append(at)
    daemons = {}
    conflicts = set()
    for lane in lanes:
        marker = f"sccache::server] start_server: {lane.socket}"
        announcements = [(at, pid) for at, pid, message in logs.get(lane.daemon_log, ())
                         if message.endswith(marker)]
        if len(announcements) != 1:
            conflicts.update(pid for _, pid in announcements)
            continue
        born, daemon = announcements[0]
        ancestry = _ancestry(daemon, parents)
        chains = [] if ancestry is None else [
            (at, pid) for pid in ancestry - {daemon} for at in starts.get(pid, ())]
        if (daemon in daemons or len(chains) != 1
                or not _ordered_starter_path(chains[0][1], chains[0][0], daemon, born,
                                             parents, positions.births)
                or any(at < born for at, _ in exits.get(daemon, ()))):
            conflicts.add(daemon)
        else:
            daemons[daemon] = born

    def relationship(pid, pending_at):
        ancestry = _ancestry(pid, parents)
        if ancestry is None or ancestry & conflicts:
            return "ambiguous"
        cache = ancestry & daemons.keys()
        if (len(cache) > 1 or (cache and build in ancestry)
                or any(daemons[daemon] > pending_at for daemon in cache)):
            return "ambiguous"
        if cache:
            return "cache-tree"
        if build in ancestry:
            return "build-tree" if build_at <= pending_at else "ambiguous"
        if supervisor is not None and pid == supervisor:
            return "supervisor"
        if supervisor in ancestry:
            controls = starts.get(pid, ()) or stops.get(pid, ())
            if len(controls) == 1 and controls[0] < pending_at:
                return "cache-control"
            return "supervisor-tree"
        return "unattributed"

    counts = Counter()
    for pid, partial in pending.items():
        family = _SYSCALL_FAMILY.get(partial.partition("(")[0], "other")
        at = positions.pending[pid]
        terminal = _terminal(exits.get(pid, ()), positions.births.get(pid, ()), at)
        counts[family, terminal, relationship(pid, at)] += 1
    return [{"syscall_family": family, "terminal": terminal, "relationship": role, "count": count}
            for (family, terminal, role), count in sorted(counts.items())]
