"""Execute one admitted Client diagnostic arm on a disposable Linux runner.

The caller owns admission, session scoping, tool installation and pinning,
trusted Cargo configuration, and teardown of the runner and its private
scratch directory. Environment separation is not a same-user sandbox.

The pinned stock compiler client can attempt to auto-start a server if it
loses the socket. It has no session credentials. A replaced or lost socket
cannot qualify or fall back after unconfirmed shutdown. We only stop or reap
our owned foreground process; any detached replacement is the disposable
runner's teardown responsibility.
"""

from collections.abc import Mapping
import os
from pathlib import Path
import selectors
import signal
import socket
import stat
import struct
import subprocess
import time

from client_cache_pilot_environment import ChildEnvironments, build_environments
from client_cache_pilot_stats import RemoteCacheSummary, verify_remote_arm


_START_SECONDS = 60
_CLIENT_SECONDS = 30
_SHUTDOWN_SECONDS = 10
_SOCKET_PROBE_SECONDS = 0.1
_UNIX_PATH_BYTES = 107
_BUILD_SECONDS = 40 * 60
_SMOKE_SECONDS = 60
_STATS_BYTES = 1024 * 1024
_SELF_TEST_BYTES = 4096
_SELF_TEST_PASS = b"PASS design_save_formats_reopen_and_preserve_atomic_backups"


class PilotExecutionError(RuntimeError):
    """Fixed, redacted execution failure; no cache measurement was earned."""


def _run(
    argv: tuple[str, ...], *, cwd: Path, env: dict[str, str], timeout: float,
    output_limit: int | None = None,
) -> bytes:
    deadline = time.monotonic() + timeout
    try:
        child = subprocess.Popen(
            argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL if output_limit is None else subprocess.PIPE,
            start_new_session=True,
        )
    except (OSError, ValueError):
        raise PilotExecutionError("Pilot subprocess could not start.") from None

    completed = False
    output = bytearray()
    with child:
        try:
            if child.stdout is not None:
                assert output_limit is not None
                with selectors.DefaultSelector() as ready:
                    ready.register(child.stdout, selectors.EVENT_READ)
                    while True:
                        remaining = deadline - time.monotonic()
                        if remaining <= 0 or not ready.select(remaining):
                            raise PilotExecutionError("Pilot subprocess timed out.")
                        chunk = os.read(child.stdout.fileno(), min(65536, output_limit + 1 - len(output)))
                        if not chunk:
                            break
                        output.extend(chunk)
                        if len(output) > output_limit:
                            raise PilotExecutionError("Pilot subprocess output exceeded its limit.")
            code = child.wait(timeout=max(0, deadline - time.monotonic()))
            if code:
                raise PilotExecutionError("Pilot subprocess failed.")
            completed = True
        except (OSError, subprocess.TimeoutExpired):
            raise PilotExecutionError("Pilot subprocess I/O failed or timed out.") from None
        finally:
            if not completed:
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
    return bytes(output)


def _owned_socket(daemon: subprocess.Popen, address: Path, timeout: float) -> bool:
    if daemon.poll() is not None:
        return False
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
            client.settimeout(timeout)
            client.connect(str(address))
            peer = client.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i"))
    except (FileNotFoundError, ConnectionRefusedError, TimeoutError, BlockingIOError):
        return False
    except OSError:
        raise PilotExecutionError("Pilot could not verify its cache daemon socket.") from None
    pid, uid, _ = struct.unpack("3i", peer)
    if pid != daemon.pid or uid != os.geteuid():
        raise PilotExecutionError("Pilot cache socket is not owned by its foreground daemon.")
    return daemon.poll() is None


def _await_daemon(daemon: subprocess.Popen, address: Path) -> bool:
    deadline = time.monotonic() + _START_SECONDS
    while daemon.poll() is None:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            break
        if _owned_socket(daemon, address, min(remaining, _SOCKET_PROBE_SECONDS)):
            return True
        time.sleep(max(0, min(deadline - time.monotonic(), 0.025)))
    return False


def _reap_daemon(daemon: subprocess.Popen) -> None:
    # Never signal a socket peer: the only signal target is our unreaped child.
    try:
        if daemon.poll() is None:
            daemon.kill()
            daemon.wait(timeout=_SHUTDOWN_SECONDS)
    except (OSError, subprocess.TimeoutExpired):
        raise PilotExecutionError("Pilot cache daemon teardown could not be confirmed.") from None


def _stop_daemon(
    daemon: subprocess.Popen, address: Path, sccache: str, workspace: Path, client: dict[str, str],
) -> None:
    try:
        if not _owned_socket(daemon, address, _SOCKET_PROBE_SECONDS):
            raise PilotExecutionError("Pilot cache daemon is no longer ready.")
        _run((sccache, "--stop-server"), cwd=workspace, env=client, timeout=_CLIENT_SECONDS)
        if daemon.wait(timeout=_SHUTDOWN_SECONDS) != 0:
            raise PilotExecutionError("Pilot cache daemon exited unsuccessfully.")
    except (PilotExecutionError, OSError, subprocess.SubprocessError):
        raise PilotExecutionError("Pilot cache daemon shutdown could not be confirmed.") from None


def _build(workspace: Path, target: Path, env: dict[str, str]) -> int:
    target.mkdir(mode=0o700)
    start = time.monotonic()
    _run(("cargo", "+1.99.1", "build", "--release", "--locked", "--target-dir", str(target)),
         cwd=workspace, env=env | {"RUSTC_WORKSPACE_WRAPPER": ""}, timeout=_BUILD_SECONDS)
    return int(time.monotonic() - start)


def _smoke(workspace: Path, target: Path, env: dict[str, str]) -> None:
    binary = target / "release/intcad-client-diagnostic"
    try:
        if binary.resolve(strict=True) != binary or not binary.is_file() or not os.access(binary, os.X_OK):
            raise PilotExecutionError("Pilot diagnostic binary is not the fresh build output.")
        _run((str(binary),), cwd=workspace, env=env, timeout=_SMOKE_SECONDS)
        output = _run((str(binary), "--self-test-save-reopen"),
                      cwd=workspace, env=env, timeout=_SMOKE_SECONDS, output_limit=_SELF_TEST_BYTES)
        if output.rstrip(b"\n") != _SELF_TEST_PASS:
            raise PilotExecutionError("Pilot diagnostic self-test did not report success.")
    except (OSError, RuntimeError, subprocess.SubprocessError):
        raise PilotExecutionError("Pilot diagnostic checks failed.") from None


def _read_stats(output: bytes, runtime: Path, mode: str) -> RemoteCacheSummary:
    if len(output) > _STATS_BYTES:
        raise PilotExecutionError("Pilot cache stats exceeded their limit.")
    path = runtime / "native-stats.json"
    with path.open("xb") as native:
        try:
            native.write(output)
            native.flush()
            return verify_remote_arm(path, mode)
        finally:
            path.unlink()


def _measure(
    workspace: Path, sccache: str, runtime: Path, env: ChildEnvironments, mode: str,
) -> tuple[int, RemoteCacheSummary] | None:
    """Return no measurement only if the cache attempt failed and shutdown is confirmed."""
    client = {key: value for key, value in env.compiler.items() if key != "RUSTC_WRAPPER"}
    address = Path(env.daemon["SCCACHE_SERVER_UDS"])
    # The stock --start-server launcher can detach before probing S3 or
    # binding the service socket. Own the foreground child before either.
    try:
        daemon = subprocess.Popen(
            (sccache,), cwd=workspace,
            env=env.daemon | {"SCCACHE_START_SERVER": "1", "SCCACHE_NO_DAEMON": "1"},
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
    except (OSError, ValueError):
        return None
    try:
        if not _await_daemon(daemon, address):
            return None
        try:
            seconds = _build(workspace, runtime / "cache-target", env.compiler)
            if not _owned_socket(daemon, address, _SOCKET_PROBE_SECONDS):
                raise PilotExecutionError("Pilot cache daemon exited during the build.")
            output = _run((sccache, "--show-stats", "--stats-format=json"), cwd=workspace,
                          env=client, timeout=_CLIENT_SECONDS, output_limit=_STATS_BYTES)
            return seconds, _read_stats(output, runtime, mode)
        except (PilotExecutionError, OSError, ValueError, RecursionError, subprocess.SubprocessError):
            return None
        finally:
            _stop_daemon(daemon, address, sccache, workspace, client)
    finally:
        _reap_daemon(daemon)


def _prepare(workspace: Path, sccache: Path, runtime: Path, env: ChildEnvironments) -> None:
    try:
        if not workspace.is_absolute() or not workspace.is_dir() or not runtime.is_absolute():
            raise ValueError
        root = runtime.lstat()
        if (not stat.S_ISDIR(root.st_mode) or root.st_uid != os.geteuid() or root.st_mode & 0o077
                or runtime.resolve(strict=True) != runtime or runtime.is_relative_to(workspace.resolve())
                or any(runtime.iterdir())):
            raise ValueError
        if (sccache.name != "sccache" or sccache.resolve(strict=True).name != "sccache"
                or not sccache.is_file() or not os.access(sccache, os.X_OK)):
            raise ValueError
        tmp = runtime / "tmp"
        # sccache 0.18.0's compiler client uses a tempfile directory named
        # "sccache" plus six random bytes for its auto-start notification socket.
        if any(len(os.fsencode(path)) > _UNIX_PATH_BYTES
               for path in (env.daemon["SCCACHE_SERVER_UDS"], tmp / "sccacheXXXXXX" / "sock")):
            raise ValueError
        if (not Path(env.uncached["HOME"]).is_absolute()
                or not all(Path(p).is_absolute() for p in env.uncached["PATH"].split(os.pathsep))):
            raise ValueError
        if not hasattr(socket, "SO_PEERCRED"):
            raise ValueError
        # Exclusive creation also claims the otherwise-empty caller directory.
        (runtime / "config").mkdir(mode=0o700)
        tmp.mkdir(mode=0o700)
        for child_env in (env.daemon, env.compiler, env.uncached):
            child_env["TMPDIR"] = str(tmp)
    except (OSError, ValueError, TypeError, RuntimeError):
        raise ValueError("Pilot requires trusted tools and a fresh, private Linux runtime.") from None


def execute(
    *, workspace: Path, sccache: Path, runtime: Path, base: Mapping[str, str], mode: str,
    session: Mapping[str, str], allow_fallback: bool = False,
) -> dict[str, str | int]:
    """Return one fixed qualified or build-only fallback receipt, or raise.

    The workspace and tools must already be trusted. The private runtime must
    be pre-created, empty and caller-owned. Neither the scope nor the expiry
    of the supplied temporary session can be verified by this library.
    """
    if type(allow_fallback) is not bool:
        raise ValueError("Pilot fallback policy must be explicit.")
    if not isinstance(session, Mapping) or any(
        type(value) is not str or any(char.isspace() for char in value)
        for value in session.values()
    ):
        raise ValueError("Pilot requires an exact temporary AWS session.")
    env = build_environments(base, mode=mode, session=session, runtime=runtime, sccache=sccache)
    _prepare(workspace, sccache, runtime, env)
    measurement = _measure(workspace, str(sccache), runtime, env, mode)
    if measurement is not None:
        seconds, summary = measurement
        _smoke(workspace, runtime / "cache-target", env.uncached)
        return {
            "schema": 1, "status": "qualified", "arm": mode, "build_seconds": seconds,
            **{key: value for key, value in summary.items() if key != "mode"},
        }
    if not allow_fallback:
        raise PilotExecutionError("Pilot cache measurement failed.")

    target = runtime / "fallback-target"
    try:
        # Empty values explicitly disable configured Cargo wrappers, not just
        # inherited environment overrides.
        seconds = _build(workspace, target, env.uncached | {"RUSTC_WRAPPER": ""})
    except (OSError, PilotExecutionError, subprocess.SubprocessError):
        raise PilotExecutionError("Pilot fallback build failed.") from None
    _smoke(workspace, target, env.uncached)
    return {"schema": 1, "status": "fallback", "arm": mode, "build_seconds": seconds}
