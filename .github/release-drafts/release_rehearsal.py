"""Single-platform rehearsal purpose, artifact names, retention and lifetime.

A rehearsal run is selected only by the protected ``desktop-rehearsal.yml``
caller and an exact ``lane`` dispatch input. Its admission binding carries the
explicit ``"purpose": "rehearsal"`` field, so the purpose is part of the
binding digest; a release binding has no ``purpose`` field. Every artifact
uploaded under a rehearsal binding is named ``rehearsal-*`` and kept for three
days. Self-attested records stay labelled self-attested in the collected
rehearsal evidence.

This module is standard-library only and never reads the network or a secret.
"""

from __future__ import annotations

from datetime import timedelta
import json
import os
from pathlib import Path
import re


REPOSITORY = "intgral-ai/intcad-client"
RELEASE_WORKFLOW_PATH = ".github/workflows/desktop-release.yml"
REHEARSAL_WORKFLOW_PATH = ".github/workflows/desktop-rehearsal.yml"
BUILD_WORKFLOW_PATH = ".github/workflows/desktop-build.yml"
RELEASE_CALLER_REF = f"{REPOSITORY}/{RELEASE_WORKFLOW_PATH}@refs/heads/main"
REHEARSAL_CALLER_REF = f"{REPOSITORY}/{REHEARSAL_WORKFLOW_PATH}@refs/heads/main"
BUILD_WORKFLOW_REF = f"{REPOSITORY}/{BUILD_WORKFLOW_PATH}@refs/heads/main"
LANES = ("linux", "msi", "dmg")
PURPOSE_RELEASE = "release"
PURPOSE_REHEARSAL = "rehearsal"
PURPOSES = (PURPOSE_RELEASE, PURPOSE_REHEARSAL)
REHEARSAL_PREFIX = "rehearsal-"
REHEARSAL_RETENTION_DAYS = 3
REHEARSAL_EVIDENCE_ARTIFACT = "rehearsal-evidence"
RELEASE_MIN_LIFETIME = timedelta(hours=72)
# Rehearsal artifacts are retained for three days (72 h). The longest single
# rehearsal lane's chained job timeouts sum to under 6.5 h, and the longest
# measured rehearsal is far shorter, so a 48 h minimum leaves 24 h of the
# retention window as headroom while still refusing artifacts that would
# expire before a lane's last consumer finishes.
REHEARSAL_MIN_LIFETIME = timedelta(hours=48)
MAX_EVENT_BYTES = 1024 * 1024
_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*")


def _require(condition, message):
    if not condition:
        raise ValueError(message)


def validate_purpose(purpose):
    _require(type(purpose) is str and purpose in PURPOSES, "invalid rehearsal purpose")
    return purpose


def binding_purpose(binding):
    """Return the binding's purpose; absence means the ordinary release."""
    _require(type(binding) is dict, "invalid release binding")
    if "purpose" not in binding:
        return PURPOSE_RELEASE
    value = binding["purpose"]
    _require(value == PURPOSE_REHEARSAL and type(value) is str,
             "invalid release binding purpose")
    return PURPOSE_REHEARSAL


def is_rehearsal_binding(binding):
    return binding_purpose(binding) == PURPOSE_REHEARSAL


def valid_lane(value):
    return type(value) is str and value in LANES


def _validate_name(name):
    _require(type(name) is str and bool(name) and _NAME.fullmatch(name) is not None,
             "invalid artifact name")
    return name


def artifact_prefix(purpose="release"):
    validate_purpose(purpose)
    return REHEARSAL_PREFIX if purpose == PURPOSE_REHEARSAL else ""


def artifact_name(name, purpose="release"):
    """Return the exact uploaded name for a logical artifact name and purpose."""
    _validate_name(name)
    validate_purpose(purpose)
    if purpose == PURPOSE_REHEARSAL:
        return name if name.startswith(REHEARSAL_PREFIX) else REHEARSAL_PREFIX + name
    _require(not name.startswith(REHEARSAL_PREFIX),
             "rehearsal artifact name in a release run")
    return name


def retention_days(release_days, purpose="release"):
    _require(type(release_days) is int and not isinstance(release_days, bool)
             and release_days > 0 and release_days <= 90,
             "invalid retention days")
    validate_purpose(purpose)
    return REHEARSAL_RETENTION_DAYS if purpose == PURPOSE_REHEARSAL else release_days


def min_lifetime(purpose="release"):
    validate_purpose(purpose)
    return (REHEARSAL_MIN_LIFETIME if purpose == PURPOSE_REHEARSAL
            else RELEASE_MIN_LIFETIME)


def _unique_object(pairs):
    value = dict(pairs)
    _require(len(value) == len(pairs), "duplicate event key")
    return value


def _reject_constant(_):
    raise ValueError("non-finite event number")


def purpose_from_event_inputs(inputs):
    """Return the strict rehearsal lane from a workflow_dispatch inputs mapping."""
    _require(type(inputs) is dict and set(inputs) == {"lane"},
             "rehearsal requires exactly the lane input")
    lane = inputs["lane"]
    _require(valid_lane(lane), "invalid rehearsal lane")
    return lane


def rehearsal_lane_from_environ(environ):
    _require(isinstance(environ, dict) or hasattr(environ, "get"),
             "invalid environment")
    path = environ.get("GITHUB_EVENT_PATH")
    _require(type(path) is str and os.path.isabs(path), "missing event path")
    try:
        # O_BINARY: the MSI lane reads this on Windows, whose C runtime would
        # otherwise translate the bytes read.
        descriptor = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0)
                             | getattr(os, "O_BINARY", 0))
        with os.fdopen(descriptor, "rb") as stream:
            raw = stream.read(MAX_EVENT_BYTES + 1)
    except OSError:
        raise ValueError("event file is unreadable") from None
    _require(0 < len(raw) <= MAX_EVENT_BYTES, "invalid event size")
    try:
        event = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique_object,
                           parse_constant=_reject_constant)
    except (UnicodeDecodeError, ValueError, RecursionError):
        raise ValueError("invalid event JSON") from None
    _require(type(event) is dict, "invalid event")
    return purpose_from_event_inputs(event.get("inputs"))


def purpose_from_environ(environ):
    """Return ``{"purpose", "lane"}`` for a protected release or rehearsal caller.

    A missing workflow-ref keeps the release default for isolated unit tests;
    an unrelated explicit ref is refused.
    """
    _require(hasattr(environ, "get"), "invalid environment")
    ref = environ.get("GITHUB_WORKFLOW_REF")
    if ref is None or ref == RELEASE_CALLER_REF:
        return {"purpose": PURPOSE_RELEASE, "lane": None}
    if ref == REHEARSAL_CALLER_REF:
        return {"purpose": PURPOSE_REHEARSAL,
                "lane": rehearsal_lane_from_environ(environ)}
    raise ValueError("wrong protected caller")
