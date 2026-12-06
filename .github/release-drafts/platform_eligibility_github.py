"""Bounded GitHub CLI transport for the dormant Platform qualification draft."""

import os
from pathlib import Path
import re
import selectors
import subprocess
import tempfile
import time


_PREFIX = "repos/intgral-ai/intcad-platform/actions/"
_ID = r"[1-9][0-9]{0,19}"
_ROUTES = tuple((re.compile(_PREFIX + route), limit) for route, limit in (
    (rf"runs/{_ID}", 1024 * 1024),
    (rf"runs/{_ID}/attempts/1/jobs\?per_page=10", 1024 * 1024),
    (rf"artifacts/{_ID}", 1024 * 1024),
    (rf"jobs/{_ID}/logs", 2 * 1024 * 1024),
    (rf"artifacts/{_ID}/zip", 64 * 1024),
))
_TIMEOUT_SECONDS = 30
_REAP_SECONDS = 5
_FAILURE = "Platform eligibility GitHub read failed."


def make_fetch(*, gh_path, token):
    """Return a private ``fetch(path, limit)`` for ``qualify_from_provider``.

    The trusted Linux controller must supply an absolute path to an approved,
    compatible GitHub CLI binary in a trusted filesystem and an explicit token
    scoped to read-only Platform Actions access. It must keep this process and
    child environment inaccessible to candidate code and never log the token or
    the returned bytes. This helper does not verify token scope or qualify IDs.
    Approve only a single-process invocation with no child command or pager.
    The read deadline starts before process launch, and cleanup waits at most
    five more seconds for the direct child. This assumes a responsive local
    executable filesystem and kernel. If the process cannot be reaped, no
    evidence is returned; the disposable runner must finish teardown.

    The initial request is HTTPS to api.github.com. GitHub can redirect Actions
    log and artifact downloads to signed storage URLs, which gh follows. The
    controller must approve that egress and the pinned CLI's TLS and credential
    handling on redirects; this helper does not impose a redirect host policy.
    """
    try:
        executable = Path(gh_path)
        if (executable.is_absolute() and executable.is_file()
                and os.access(executable, os.X_OK)
                and type(token) is str and re.fullmatch(r"[!-~]+", token)):
            return lambda path, limit: _fetch(str(executable), token, path, limit)
    except (OSError, TypeError, ValueError):
        pass
    raise RuntimeError(_FAILURE)


def _fetch(executable, token, path, limit):
    if (type(path) is not str or type(limit) is not int
            or not any(limit == cap and route.fullmatch(path) for route, cap in _ROUTES)):
        raise RuntimeError(_FAILURE)
    try:
        # Neither the controller's GitHub config nor candidate cwd/env is used.
        with tempfile.TemporaryDirectory(dir="/tmp") as home:
            env = {
                "HOME": home, "GH_TOKEN": token, "GH_PROMPT_DISABLED": "1",
                "GH_NO_UPDATE_NOTIFIER": "1", "GH_NO_EXTENSION_UPDATE_NOTIFIER": "1",
            }
            return _read_cli(executable, path, limit, home, env)
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    raise RuntimeError(_FAILURE)


def _read_cli(executable, path, limit, home, env):
    deadline = time.monotonic() + _TIMEOUT_SECONDS
    child = subprocess.Popen(
        [executable, "api", "--hostname", "github.com", "--method", "GET",
         "--allow-escape-sequences", path],
        cwd=home, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    try:
        data = bytearray()
        with selectors.DefaultSelector() as ready:
            ready.register(child.stdout, selectors.EVENT_READ)
            while True:
                if not ready.select(max(0, deadline - time.monotonic())) or time.monotonic() >= deadline:
                    break
                # Read at most one extra byte to distinguish overflow from
                # an exact-limit response. Only EOF permits success.
                chunk = os.read(child.stdout.fileno(), min(65536, limit - len(data) + 1))
                if not chunk:
                    if (data and child.wait(timeout=max(0, deadline - time.monotonic())) == 0
                            and time.monotonic() < deadline):
                        return bytes(data)
                    break
                if len(data) + len(chunk) > limit:
                    break
                data.extend(chunk)
    finally:
        try:
            if child.poll() is None:
                child.kill()
            child.wait(timeout=_REAP_SECONDS)
        finally:
            child.stdout.close()
    raise RuntimeError(_FAILURE)
