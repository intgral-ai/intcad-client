#!/usr/bin/python3 -I
"""Pinned launcher for tar smoke protocol 1 (trusted executable).

The smoke controller copies these bytes into a private workspace and executes::

    RUNNER --protocol 1 --root INSTALL_ROOT --work WORK -- RELATIVE_BINARY ARG...

This file is deliberately self-contained: it imports only the Python standard
library so the copied executable does not depend on the checkout, ``PYTHONPATH``,
or any candidate file. The Bubblewrap flags and cBPF program mirror the reviewed
Jammy boundary in ``.github/scripts/desktop_build_isolation.py``; the launcher
test asserts the filter bytes and mount list stay identical.

Accepted invocations are only the installed commands used by the smoke
controller. Missing or unsupported isolation is refused; there is no direct
execution fallback. The sandbox uses a private PID namespace and ``--as-pid-1``
with ``--die-with-parent`` so descendants are torn down on success as well as
failure. A still-running outer process group is also killed before the launcher
returns.

``TIMEOUT_SECONDS`` is only the inner sandbox deadline. It starts after parsing,
the Bubblewrap probe and memfd creation, and it does not include launcher
startup, probe time or final teardown. The controller's outer deadline is the
end-to-end hard cutoff for the whole launcher process; it starts earlier and
covers those phases.

This launcher's control pins the launcher bytes, not the Python interpreter or
Bubblewrap provenance. ``/usr/bin/python3`` and the minimum Bubblewrap version
are compatibility checks, not runtime pins. The production smoke runs on the
GitHub-hosted ``ubuntu-22.04`` runner, where the controller refuses to start
this launcher unless ``linux_tar_smoke_host.py`` has measured the runner image,
the digest-pinned Bubblewrap bytes and working unprivileged user namespaces.
This launcher does not add a second authorization or configuration system.
"""

import os
import re
import select
import signal
import stat
import subprocess
import sys
import time


BWRAP = "/usr/bin/bwrap"
ARCH = os.uname().machine
SANDBOX_UID = "65532"
PROTOCOL = 1
# Inner sandbox deadline only. The controller's outer deadline is the
# end-to-end hard cutoff and starts before this launcher reaches _run().
TIMEOUT_SECONDS = 60
VERSION_OUTPUT_LIMIT = 1024
CLI_OUTPUT_LIMIT = 16 * 1024
MIN_BWRAP_VERSION = (0, 6, 0)

INSTALL_NAME = "intcad-linux-tar-install"
SMOKE_NAME = "intcad-linux-tar-smoke"
WORK_NAMES = ("work", "version-work")
SYSTEM_MOUNTS = tuple((path, path) for path in (
    "/bin", "/lib", "/lib64", "/usr/bin", "/usr/lib", "/usr/include",
    "/usr/share", "/etc/alternatives", "/etc/ssl/certs", "/etc/ld.so.cache",
))
ENVIRONMENT = (
    ("PATH", "/usr/bin:/bin"),
    ("HOME", "/work/home"),
    ("TMPDIR", "/work/tmp"),
    ("LANG", "C.UTF-8"),
)
BWRAP_VERSION = re.compile(r"bubblewrap ([0-9]+)\.([0-9]+)\.([0-9]+)\n")

# Same program as desktop_build_isolation.seccomp_bytes(). It refuses
# unshare/setns, makes io_uring/create clone3 fall back, rejects new user
# namespaces and allows only Unix, netns-local IP and ordinary netlink sockets.
SECCOMP_FILTER = bytes.fromhex(
    "2000000004000000150001003e0000c006000000000000802000000000000000"
    "3500000100000040060000000000008015000001100100000600000001000500"
    "1500000134010000060000000100050015000001a90100000600000026000500"
    "15000001b3010000060000002600050015000004380000002000000010000000"
    "45000001000000100600000001000500060000000000ff7f1500010029000000"
    "1500000a3500000020000000100000001500000101000000060000000000ff7f"
    "1500000102000000060000000000ff7f150000010a000000060000000000ff7f"
    "1500000110000000060000000000ff7f0600000061000500060000000000ff7f"
)

COMMANDS = {
    "bin/intcad": {
        ("--version",): VERSION_OUTPUT_LIMIT,
    },
    "bin/intcad-cli": {
        ("--version",): VERSION_OUTPUT_LIMIT,
        (
            "run", "box.json", "--save", "part.solidcraft",
            "--json-out", "first.json",
        ): CLI_OUTPUT_LIMIT,
        (
            "eval", "part.solidcraft", "--json-out", "reopened.json",
        ): CLI_OUTPUT_LIMIT,
    },
}


class Refused(Exception):
    pass


def _require(condition, message):
    if not condition:
        raise Refused(message)


def _error(message):
    try:
        sys.stderr.write(message + "\n")
        sys.stderr.flush()
    except (OSError, ValueError):
        pass


def _canonical_directory(path, label):
    _require(type(path) is str and os.path.isabs(path),
             f"invalid {label} path")
    _require(os.path.realpath(path) == path, f"{label} path is not canonical")
    try:
        info = os.lstat(path)
    except OSError:
        raise Refused(f"{label} is missing") from None
    _require(stat.S_ISDIR(info.st_mode), f"{label} is not a directory")


def _installed_executable(path, label):
    _require(os.path.realpath(path) == path, f"{label} is not canonical")
    try:
        info = os.lstat(path)
    except OSError:
        raise Refused(f"{label} is missing") from None
    _require(
        stat.S_ISREG(info.st_mode)
        and info.st_mode & 0o777 == 0o755
        and info.st_nlink == 1
        and info.st_size > 0,
        f"invalid {label}",
    )


def _parse(arguments):
    _require(len(arguments) >= 8, "invalid smoke protocol")
    _require(
        arguments[0] == "--protocol" and arguments[1] == str(PROTOCOL),
        "unsupported smoke protocol",
    )
    _require(
        arguments[2] == "--root"
        and arguments[4] == "--work"
        and arguments[6] == "--",
        "invalid smoke protocol",
    )
    root, work = arguments[3], arguments[5]
    binary, command = arguments[7], tuple(arguments[8:])
    _canonical_directory(root, "install root")
    _canonical_directory(work, "work directory")
    _require(os.path.basename(root) == INSTALL_NAME,
             "install root is not the disposable smoke prefix")
    _require(os.path.basename(work) in WORK_NAMES,
             "work directory is not a smoke scratch directory")
    _require(os.path.basename(os.path.dirname(work)) == SMOKE_NAME,
             "work directory is not inside the smoke workspace")
    _require(os.path.dirname(root) == os.path.dirname(os.path.dirname(work)),
             "install root and work directory are not one smoke workspace")
    _canonical_directory(os.path.join(root, "bin"), "install bin directory")
    for name in ("intcad", "intcad-cli"):
        _installed_executable(
            os.path.join(root, "bin", name), f"installed {name}",
        )
    for name in ("home", "tmp"):
        _canonical_directory(os.path.join(work, name), f"work {name}")
    _require(binary in COMMANDS, "unsupported installed target")
    _require(command in COMMANDS[binary], "unsupported smoke arguments")
    return root, work, binary, command, COMMANDS[binary][command]


def _probe_isolator():
    # The cBPF syscall numbers and the archived target are x86-64 specific.
    _require(ARCH == "x86_64", "unsupported isolation architecture")
    try:
        info = os.stat(BWRAP, follow_symlinks=False)
    except OSError:
        raise Refused("trusted isolation is unavailable") from None
    _require(
        stat.S_ISREG(info.st_mode) and info.st_mode & 0o111,
        "trusted isolation is unavailable",
    )
    try:
        result = subprocess.run(
            [BWRAP, "--version"], cwd="/",
            env={"PATH": "/usr/bin:/bin"},
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, timeout=10,
        )
    except (OSError, subprocess.TimeoutExpired):
        raise Refused("trusted isolation is unavailable") from None
    _require(result.returncode == 0, "trusted isolation is unavailable")
    try:
        match = BWRAP_VERSION.fullmatch(result.stdout.decode("ascii"))
    except UnicodeDecodeError:
        match = None
    _require(match is not None, "unsupported isolation")
    version = tuple(int(value) for value in match.groups())
    _require(version >= MIN_BWRAP_VERSION, "unsupported isolation")


def _seccomp_descriptor():
    try:
        descriptor = os.memfd_create("intcad-smoke-seccomp", os.MFD_CLOEXEC)
    except (AttributeError, OSError):
        raise Refused("seccomp filter cannot be created") from None
    try:
        offset = 0
        while offset < len(SECCOMP_FILTER):
            written = os.write(descriptor, SECCOMP_FILTER[offset:])
            _require(written > 0, "seccomp filter cannot be written")
            offset += written
        _require(os.lseek(descriptor, 0, os.SEEK_SET) == 0,
                 "seccomp filter cannot be rewound")
    except BaseException:
        os.close(descriptor)
        raise
    return descriptor


def _sandbox_command(root, work, binary, arguments, seccomp_descriptor):
    command = [
        BWRAP,
        "--unshare-all", "--unshare-user", "--unshare-cgroup",
        "--seccomp", str(seccomp_descriptor),
        "--uid", SANDBOX_UID, "--gid", SANDBOX_UID, "--cap-drop", "ALL",
        "--as-pid-1", "--die-with-parent", "--new-session", "--clearenv",
        "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp",
    ]
    for source, destination in SYSTEM_MOUNTS:
        if os.path.exists(source):
            command.extend(("--ro-bind", source, destination))
    command.extend((
        "--ro-bind", root, "/install",
        "--bind", work, "/work",
    ))
    for name, value in ENVIRONMENT:
        command.extend(("--setenv", name, value))
    command.extend((
        "--chdir", "/work", "--", "/install/" + binary, *arguments,
    ))
    return command


def _write_all(descriptor, data):
    view = memoryview(data)
    while view:
        written = os.write(descriptor, view)
        _require(written > 0, "installed check output cannot be written")
        view = view[written:]


def _kill_group(identifier):
    try:
        os.killpg(identifier, signal.SIGKILL)
    except OSError:
        pass


def _reap(process):
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        try:
            process.kill()
        except OSError:
            pass
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            pass


def _run(command, work, seccomp_descriptor, limit, timeout):
    previous_umask = os.umask(0o022)
    process = None
    failure = None
    try:
        try:
            process = subprocess.Popen(
                command, cwd=work, env={"PATH": "/usr/bin:/bin"},
                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL, start_new_session=True,
                close_fds=True, pass_fds=(seccomp_descriptor,),
            )
        except OSError:
            raise Refused("trusted isolation cannot be started") from None
        _require(process.stdout is not None, "trusted isolation has no output pipe")
        descriptor = process.stdout.fileno()
        deadline = time.monotonic() + timeout
        emitted = 0
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                failure = "trusted runner timed out"
                break
            ready, _, _ = select.select([descriptor], [], [], remaining)
            if not ready:
                failure = "trusted runner timed out"
                break
            block = os.read(descriptor, min(65536, limit - emitted + 1))
            if not block:
                break
            capacity = limit - emitted
            if len(block) > capacity:
                if capacity:
                    _write_all(1, block[:capacity])
                failure = "installed check output exceeds its size limit"
                break
            _write_all(1, block)
            emitted += len(block)
        if failure is None:
            remaining = max(0.0, deadline - time.monotonic())
            try:
                returncode = process.wait(timeout=remaining)
            except subprocess.TimeoutExpired:
                failure = "trusted runner timed out"
            else:
                if returncode != 0:
                    failure = "installed check failed"
    finally:
        if process is not None:
            # --as-pid-1 tears down the namespace on every return. If the
            # sandbox is still alive after an error, kill its outer group first
            # so no member survives the refusal.
            if process.poll() is None:
                _kill_group(process.pid)
            _reap(process)
            if process.stdout is not None:
                process.stdout.close()
        os.umask(previous_umask)
    if failure is not None:
        raise Refused(failure)
    return 0


def main(arguments=None, timeout=None):
    try:
        arguments = list(sys.argv[1:] if arguments is None else arguments)
        root, work, binary, command, limit = _parse(arguments)
        _probe_isolator()
        descriptor = _seccomp_descriptor()
        try:
            sandbox = _sandbox_command(root, work, binary, command, descriptor)
            return _run(
                sandbox, work, descriptor, limit,
                TIMEOUT_SECONDS if timeout is None else timeout,
            )
        finally:
            try:
                os.close(descriptor)
            except OSError:
                pass
    except Refused as error:
        _error(f"smoke runner refused: {error}")
        return 2
    except Exception:
        _error("smoke runner refused: internal failure")
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
