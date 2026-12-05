"""Retain host trace evidence before it reaches disk; no candidate output."""

import json
import os
import re
import stat
import sys

_PID = re.compile(rb"^([1-9][0-9]{0,19})\s+(.*)$")
_CALL = re.compile(rb"^([a-z0-9_?]+)\(")
_WRITE = re.compile(rb"^(write|writev|pwrite64)\([0-9]+<[^>]+>,")
_RESUME = re.compile(rb"^<\.\.\. ([a-z0-9_?]+) resumed>")
_RESULT = re.compile(rb"\)\s+=\s+-?[0-9]+(?: [A-Z][A-Z0-9_]+ \([^\r\n]*\))?$")
_UNFINISHED = b" <unfinished ...>"
_PROTECTED = (b"/evidence/", b"/cache")
_MAX_PENDING = 4096


def collect(raw, destination, *, line_limit, file_limit):
    seen = retained = 0
    pending = {}
    for line in iter(lambda: raw.readline(line_limit + 1), b""):
        if len(line) > line_limit or not line.endswith(b"\n"):
            raise ValueError("unbounded or incomplete host trace line")
        seen += len(line)
        if entry := _PID.fullmatch(line[:-1]):
            pid, body = entry.groups()
            if resume := _RESUME.match(body):
                previous = pending.pop(pid, None)
                if previous:
                    syscall, omit = previous
                    if resume[1] != syscall or body.endswith(_UNFINISHED):
                        raise ValueError("ambiguous host trace syscall pair")
                    if omit:
                        tail = body[resume.end():]
                        if not _RESULT.search(tail) or any(marker in tail for marker in _PROTECTED):
                            raise ValueError("incomplete resumed host trace write")
                        continue
            elif call := _CALL.match(body):
                if pid in pending:
                    raise ValueError("overlapping host trace syscalls")
                omit = _WRITE.match(body) is not None and not any(marker in body for marker in _PROTECTED)
                if body.endswith(_UNFINISHED):
                    if len(pending) >= _MAX_PENDING:
                        raise ValueError("too many unfinished host trace syscalls")
                    pending[pid] = (call[1], omit)
                elif omit and not _RESULT.search(body):
                    raise ValueError("incomplete host trace write")
                if omit:
                    continue
        if retained + len(line) >= file_limit:
            raise ValueError("retained host trace exceeds its disk budget")
        destination.write(line)
        retained += len(line)
    # Retained partials remain visible to the existing parser (including
    # historical -qq's special case); omitted partials never admit a trace.
    if any(omit for _, omit in pending.values()) or not retained:
        raise ValueError("missing end of host trace capture")
    return {"observed_bytes": seen, "retained_bytes": retained}


def _empty_private_file(path):
    handle = os.fdopen(os.open(path, os.O_WRONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "wb")
    info = os.fstat(handle.fileno())
    if not stat.S_ISREG(info.st_mode) or stat.S_IMODE(info.st_mode) != 0o600 or info.st_nlink != 1 or info.st_size != 0:
        handle.close()
        raise ValueError("unapproved trace collector output")
    return handle


def main():
    trace, completion, line_limit, file_limit = sys.argv[1:]
    with _empty_private_file(trace) as destination:
        result = collect(sys.stdin.buffer, destination, line_limit=int(line_limit), file_limit=int(file_limit))
    # Neither a successful tracee nor strace exit is a collector receipt.
    # Publish only after the retained file is closed and all input was drained.
    with _empty_private_file(completion) as destination:
        destination.write(json.dumps(result, sort_keys=True, separators=(",", ":")).encode("ascii"))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError):
        # Do not print input, pathnames or low-level system errors.
        raise SystemExit(1)
