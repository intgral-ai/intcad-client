"""Build child environments for the reviewed Client cache pilot."""

from collections.abc import Mapping
from dataclasses import dataclass, field
from pathlib import Path

from client_cache_pilot_policy import _BUCKET_ARN, _PREFIX


_AWS_SESSION_KEYS = frozenset(("AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN"))
_BASE_KEYS = ("PATH", "HOME", "RUSTUP_HOME", "CARGO_HOME", "TMPDIR", "LANG", "LC_ALL")
_REGION = "eu-west-2"


@dataclass(frozen=True)
class ChildEnvironments:
    daemon: dict[str, str] = field(repr=False)
    compiler: dict[str, str] = field(repr=False)
    uncached: dict[str, str] = field(repr=False)


def build_environments(
    base: Mapping[str, str], *, mode: str, session: Mapping[str, str],
    runtime: Path, sccache: Path,
) -> ChildEnvironments:
    """Use a caller-owned fresh runtime; only the daemon gets STS variables.

    This prevents accidental inheritance, not inspection by same-user code.
    The caller must run only the admitted, reviewed source.
    """
    if type(mode) is not str or mode not in ("reader", "writer"):
        raise ValueError("Cache pilot mode must be reader or writer.")
    if session.keys() != _AWS_SESSION_KEYS or any(
        type(value) is not str or not value or any(byte in value for byte in "\r\n\0")
        for value in session.values()
    ):
        raise ValueError("Cache pilot requires an exact temporary AWS session.")
    if not runtime.is_absolute() or not sccache.is_absolute():
        raise ValueError("Cache pilot runtime and compiler wrapper must use absolute paths.")
    if not all(base.get(name) for name in ("PATH", "HOME")):
        raise ValueError("Cache pilot requires its trusted tool path and home.")

    clean = {name: base[name] for name in _BASE_KEYS if name in base}
    clean.update({
        "AWS_CONFIG_FILE": "/dev/null",
        "AWS_SHARED_CREDENTIALS_FILE": "/dev/null",
        "AWS_EC2_METADATA_DISABLED": "true",
        "GIT_TERMINAL_PROMPT": "0",
        "XDG_CONFIG_HOME": str(runtime / "config"),
    })
    remote = clean | {
        "SCCACHE_BUCKET": _BUCKET_ARN.removeprefix("arn:aws:s3:::"),
        "SCCACHE_REGION": _REGION,
        "SCCACHE_S3_KEY_PREFIX": _PREFIX,
        "SCCACHE_S3_RW_MODE": "READ_ONLY" if mode == "reader" else "READ_WRITE",
        "SCCACHE_S3_USE_SSL": "true",
        "SCCACHE_SERVER_UDS": str(runtime / "sccache.sock"),
        "SCCACHE_IDLE_TIMEOUT": "0",
    }
    return ChildEnvironments(
        daemon=remote | dict(session),
        compiler=remote | {"RUSTC_WRAPPER": str(sccache)},
        uncached=clean,
    )
