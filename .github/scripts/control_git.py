"""Read control files from the trusted workflow's Git blobs.

On Windows Git checkouts may rewrite line endings in the control worktree.
A control file whose bytes are digested against the Linux control side must
therefore equal the exact blob of the trusted workflow SHA.  The helper reads
the worktree bytes as a single-link regular file and compares them with
``git cat-file blob <sha>:<path>`` from a hardened Git invocation that disables
system/global configuration, replacement objects and prompt access.  Any
mismatch or Git failure is refused; callers never fall back to unverified
worktree bytes.
"""

import os
from pathlib import Path
import re
import stat
import subprocess
import tempfile


MAX_CONTROL_BYTES = 8 * 1024 * 1024
GIT_TIMEOUT = 30
_COMMIT = re.compile(r"[0-9a-f]{40}")
_REPARSE = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0)
# The Git child gets only the variables it needs to start on each OS. It must
# not inherit credentials, proxies, hooks or other caller state.
_GIT_ENVIRONMENT_KEYS = (
    "PATH",
    # Git for Windows needs its system directory, command shell and temp dirs.
    "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "PATHEXT",
    "TEMP", "TMP", "OS", "PROCESSOR_ARCHITECTURE", "NUMBER_OF_PROCESSORS",
    "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMDATA",
    # POSIX tools and locale.
    "TMPDIR", "LANG", "LC_ALL",
)


class ControlFileError(ValueError):
    """A control worktree file does not match the trusted Git blob."""


def _require(condition, message):
    if not condition:
        raise ControlFileError(message)


def _git_environment(home):
    environment = {key: os.environ[key] for key in _GIT_ENVIRONMENT_KEYS
                   if key in os.environ}
    environment.update({
        "GIT_NO_REPLACE_OBJECTS": "1",
        "GIT_TERMINAL_PROMPT": "0",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": os.devnull,
        "GIT_ATTR_NOSYSTEM": "1",
        "HOME": str(home),
        "XDG_CONFIG_HOME": str(home),
    })
    return environment


def _git_bytes(control, home, *arguments):
    try:
        result = subprocess.run(
            ["git", "--no-replace-objects", "-C", str(control),
             "-c", "core.fsmonitor=false", *arguments],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            stdin=subprocess.DEVNULL, env=_git_environment(home),
            timeout=GIT_TIMEOUT, check=False,
        )
    except (OSError, subprocess.SubprocessError):
        raise ControlFileError("control Git query is unavailable") from None
    _require(result.returncode == 0, "control Git query failed")
    return result.stdout


def _safe_relative(relative):
    parts = relative.split("/") if type(relative) is str else []
    _require(bool(parts) and all(
        part and part not in (".", "..") and "\\" not in part and "\x00" not in part
        for part in parts), "invalid control file path")
    return "/".join(parts)


def control_blob(control, workflow_sha, relative, limit=MAX_CONTROL_BYTES):
    """Return the exact blob bytes of one control file at ``workflow_sha``."""
    _require(isinstance(control, Path) and control.is_absolute()
             and control.is_dir() and not control.is_symlink(),
             "control checkout is missing")
    _require(type(workflow_sha) is str
             and _COMMIT.fullmatch(workflow_sha) is not None,
             "invalid trusted workflow SHA")
    relative = _safe_relative(relative)
    _require(type(limit) is int and limit > 0, "invalid control file limit")
    with tempfile.TemporaryDirectory(prefix="intcad-control-git-") as home:
        refs = _git_bytes(control, home, "for-each-ref", "--format=%(refname)",
                          "refs/replace/")
        _require(not refs.strip(), "control repository uses replace objects")
        resolved = _git_bytes(control, home, "rev-parse", "--verify",
                              f"{workflow_sha}^{{commit}}")
        _require(resolved.decode("ascii", "replace").strip() == workflow_sha,
                 "control commit is not the trusted revision")
        raw = _git_bytes(control, home, "cat-file", "blob",
                         f"{workflow_sha}:{relative}")
    _require(0 < len(raw) <= limit, "control blob is unavailable or too large")
    return raw


def read_worktree_file(path, limit=MAX_CONTROL_BYTES):
    """Read one control worktree file, refusing links and reparse points."""
    path = Path(path)
    try:
        info = os.lstat(path)
        _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1
                 and not (getattr(info, "st_file_attributes", 0) & _REPARSE),
                 "control worktree file is not a regular single-link file")
        flags = (os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0)
                 | getattr(os, "O_BINARY", 0))
        descriptor = os.open(path, flags)
        with os.fdopen(descriptor, "rb") as stream:
            opened = os.fstat(stream.fileno())
            _require(os.path.samestat(info, opened),
                     "control worktree file changed while opening")
            raw = stream.read(limit + 1)
    except ControlFileError:
        raise
    except OSError:
        raise ControlFileError("control worktree file is unreadable") from None
    _require(0 < len(raw) <= limit, "control worktree file is out of bounds")
    return raw


def verified_control_file(path, *, control, workflow_sha, relative,
                          limit=MAX_CONTROL_BYTES):
    """Return worktree bytes only when they equal the trusted Git blob."""
    raw = read_worktree_file(path, limit)
    expected = control_blob(control, workflow_sha, relative, limit)
    _require(raw == expected,
             "control worktree file differs from the trusted workflow Git blob")
    return raw
