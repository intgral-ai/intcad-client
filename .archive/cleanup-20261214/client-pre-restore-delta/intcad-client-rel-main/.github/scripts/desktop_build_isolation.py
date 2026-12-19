"""Fail-closed Linux execution and file intake for the desktop workflow."""
from __future__ import annotations

import errno
import os
import shutil
import socket
import stat
import struct
import subprocess
import tempfile
from contextlib import ExitStack, contextmanager

from desktop_build_policy import PolicyError, require

SANDBOX_UID = "65532"
SYSTEM_MOUNTS = tuple((path, path) for path in (
    "/bin", "/lib", "/lib64", "/usr/bin", "/usr/lib", "/usr/include", "/usr/share",
    "/etc/alternatives", "/etc/ssl/certs", "/etc/ld.so.cache",
))
PATH = "/usr/bin:/bin"


def seccomp_bytes():
    """Linux x86-64 cBPF program accepted by Jammy's bubblewrap 0.6.1."""
    # Opcodes from linux/filter.h, offsets from struct seccomp_data. Refuse
    # non-native ABIs (including x32) so the syscall table below stays exact.
    load, equal, at_least, has_bits, ret = 0x20, 0x15, 0x35, 0x45, 0x06
    allow, kill, error = 0x7FFF0000, 0x80000000, 0x00050000
    table = [(load, 0, 0, 4), (equal, 1, 0, 0xC000003E), (ret, 0, 0, kill),
             (load, 0, 0, 0), (at_least, 0, 1, 0x40000000), (ret, 0, 0, kill)]
    # unshare, setns, io_uring_setup (which can otherwise create sockets).
    # ENOSYS for clone3 lets glibc fall back to flags-filtered clone.
    for number, failure in ((272, errno.EPERM), (308, errno.EPERM),
                            (425, errno.ENOSYS), (435, errno.ENOSYS)):
        table.extend(((equal, 0, 1, number), (ret, 0, 0, error | failure)))
    table.extend(((equal, 0, 4, 56), (load, 0, 0, 16),  # clone flags
                  (has_bits, 0, 1, 0x10000000),            # CLONE_NEWUSER
                  (ret, 0, 0, error | errno.EPERM), (ret, 0, 0, allow)))
    # socket/socketpair: allow only Unix sockets, IP confined to this netns,
    # and ordinary netns-local netlink. In particular no host-facing vsock.
    families = (socket.AF_UNIX, socket.AF_INET, socket.AF_INET6, socket.AF_NETLINK)
    table.extend(((equal, 1, 0, 41), (equal, 0, 2 * len(families) + 2, 53), (load, 0, 0, 16)))
    for family in families:
        table.extend(((equal, 0, 1, family), (ret, 0, 0, allow)))
    table.extend(((ret, 0, 0, error | errno.EAFNOSUPPORT), (ret, 0, 0, allow)))
    return b"".join(struct.pack("<HBBI", *instruction) for instruction in table)


def write_seccomp(path):
    with path.open("xb") as file:
        file.write(seccomp_bytes())
    path.chmod(0o444)


class Sandbox:
    def __init__(self, bwrap, seccomp, *, launcher=(), watchdog="/usr/bin/timeout", shell="/bin/sh", system=None):
        self.bwrap = bwrap
        self.seccomp = seccomp
        self.launcher = launcher
        self.watchdog = watchdog
        self.shell = shell
        self.system = SYSTEM_MOUNTS if system is None else system

    def bind_source_access(self, path):
        """Check traversal as the host launcher identity without exposing the path."""
        try:
            result = subprocess.run(
                [*self.launcher, self.shell, "-c",
                 'if [ -d "$1" ] && [ -x "$1" ]; then exit 0; else exit 42; fi',
                 "desktop-bind-probe", os.fspath(path)],
                cwd="/", env={"PATH": PATH}, stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5,
            )
        except (OSError, subprocess.SubprocessError):
            return "unchecked"
        return {0: "reachable", 42: "unreachable"}.get(result.returncode, "unchecked")

    def run(self, phase, argv, *, cwd="/", readonly=None, writable=None, env=None, limit=0, timeout=60):
        args = [
            *self.launcher, self.shell, "-c", 'filter=$1; shift; exec "$@" 3<"$filter"', "desktop-sandbox",
            self.seccomp, self.watchdog, "--foreground", "--kill-after=5s", str(timeout), self.bwrap,
            "--unshare-all", "--unshare-user", "--unshare-cgroup", "--seccomp", "3",
            "--uid", SANDBOX_UID, "--gid", SANDBOX_UID, "--cap-drop", "ALL",
            # PID 1 exit tears down every member of this PID namespace before
            # the launcher returns. No persistent producer survives file intake.
            "--as-pid-1", "--die-with-parent", "--new-session", "--clearenv",
            "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--dir", "/tmp/home",
        ]
        for source, dest in (*self.system, *(readonly or {}).items()):
            args.extend(("--ro-bind", source, dest))
        for source, dest in (writable or {}).items():
            args.extend(("--bind", source, dest))
        clean = {"PATH": PATH, "HOME": "/tmp/home", "LANG": "C.UTF-8", "TMPDIR": "/tmp"}
        for key, value in (clean | (env or {})).items():
            args.extend(("--setenv", key, value))

        # Candidate output must not reach the workflow command parser (including
        # on errors). Capture only the specific results the controller needs.
        with tempfile.TemporaryFile() as captured:
            result = subprocess.run(
                [*args, "--chdir", cwd, "--", *argv], cwd="/", env={"PATH": PATH},
                stdin=subprocess.DEVNULL, stdout=captured if limit else subprocess.DEVNULL,
                stderr=subprocess.DEVNULL, umask=0o022,
            )
            require(result.returncode == 0, f"{phase}: isolated command exited {result.returncode}")
            captured.seek(0)
            data = captured.read(limit + 1)
            require(len(data) <= limit, f"{phase}: isolated output exceeded its size limit")
            return data


@contextmanager
def regular_file(root, relative, limit):
    """Open a bounded regular file without following any producer-created link."""
    parts = relative.split("/")
    require(all(part not in ("", ".", "..") for part in parts), "invalid producer member path")
    with ExitStack() as stack:
        try:
            def directory(path, parent=None):
                fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=parent)
                stack.callback(os.close, fd)
                return fd

            parent = directory(root)
            for part in parts[:-1]:
                parent = directory(part, parent)
            fd = os.open(parts[-1], os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=parent)
            stream = stack.enter_context(os.fdopen(fd, "rb"))
        except OSError as error:
            raise PolicyError(f"cannot open producer member {relative}") from error
        info = os.fstat(stream.fileno())
        require(stat.S_ISREG(info.st_mode) and 0 < info.st_size <= limit, f"invalid producer member {relative}")
        yield stream


def copy_regular(root, relative, destination, *, limit=512 * 1024 * 1024):
    with regular_file(root, relative, limit) as source, destination.open("xb") as target:
        shutil.copyfileobj(source, target)


def read_regular(root, relative, *, limit=32 * 1024 * 1024):
    with regular_file(root, relative, limit) as source:
        return source.read(limit + 1)
