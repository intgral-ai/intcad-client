"""Bind measured Desktop Client checkouts to verified Platform qualification.

The trusted caller supplies bindings authenticated against independent release
approval, separately approved Client source pins, and observations of clean,
isolated checkouts of that Client repo and ref. Measure HEAD and HEAD's tree,
read the raw ``desktop/Cargo.lock`` bytes, and obtain full format-version 1
Cargo metadata from a successful locked resolution in that same Desktop
workspace (not ``--no-deps``), or resolve the Engine from the same raw approved
lock when a trusted release-only caller supplies that observation. Keep the
checkout and observations unchanged through measurement and use. This adapter
cannot establish those facts itself.

``admit_release`` verifies one Platform record once and binds it to one or more
distinct applicable Client admissions. The Platform inputs must meet the
authenticated, attempt-scoped and by-ID readback contract of
``platform_eligibility_artifact``. In particular, the caller must independently
correlate the approved artifact with its gate job. The returned binding or
admission is not a scheduler grant or release authorization.
"""

from dataclasses import dataclass
from datetime import datetime
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path, PurePath
import re

from platform_eligibility_artifact import PlatformEligibilityArtifactPins, verify_platform_eligibility_artifact
from platform_release_eligibility import PlatformEligibilityError


# Load the one shared binding validator from the trusted controller checkout,
# not from the candidate checkout, and without changing module search paths.
_FANOUT_SPEC = spec_from_file_location(
    "_release_candidate_fanout", Path(__file__).resolve().parent.parent / "scripts" / "verify_linux_fanout.py",
)
_FANOUT = module_from_spec(_FANOUT_SPEC)
_FANOUT_SPEC.loader.exec_module(_FANOUT)

_REPOSITORY_ID = 1472230509
_ENGINE_SOURCE = re.compile(r"git\+https://github\.com/intgral-ai/intcad-platform\?rev=([0-9a-f]{40})#\1")
_GIT_REVISION = re.compile(r"[0-9a-f]{40}")


class CandidateQualificationError(ValueError):
    """Client candidate qualification was refused; no binding was issued."""


@dataclass(frozen=True, kw_only=True)
class ClientSourcePins:
    """Independent approval for the Client source, not derived from the binding."""

    ref: str
    revision: str
    tree: str
    lock_sha256: str


@dataclass(frozen=True, kw_only=True)
class ClientCheckoutFacts:
    """Trusted observations; root is the canonical absolute checkout path."""

    root: PurePath
    revision: str
    tree: str
    desktop_lock: bytes
    cargo_metadata: dict


@dataclass(frozen=True, kw_only=True)
class ClientLockFacts:
    """Trusted observations with an already resolved Engine revision.

    Use this only when the trusted caller resolved the Engine from the same
    raw, approved Desktop lock. It is not a substitute for caller-supplied
    Cargo metadata when that resolution has not been independently measured.
    """

    root: PurePath
    revision: str
    tree: str
    desktop_lock: bytes
    engine_revision: str


@dataclass(frozen=True, kw_only=True)
class ClientAdmission:
    """One independently approved Client source admission."""

    binding: dict
    source_pins: ClientSourcePins
    checkout: ClientCheckoutFacts | ClientLockFacts


@dataclass(frozen=True, kw_only=True)
class ReleaseAdmission:
    """One verified Platform record bound to distinct Client admissions.

    ``qualification_sha256`` is the verified raw Platform record digest. Each
    entry in ``bindings`` is an unchanged copy of its approved Client binding
    and carries the same digest. This value is not a scheduler grant.
    """

    qualification_sha256: str
    engine_revision: str
    bindings: tuple[dict, ...]


def _require(condition, message):
    if not condition:
        raise CandidateQualificationError(message)


def _resolved_engine(checkout):
    if type(checkout) is ClientLockFacts:
        revision = checkout.engine_revision
        _require(type(revision) is str and _GIT_REVISION.fullmatch(revision) is not None,
                 "invalid resolved Engine revision")
        return revision
    _require(type(checkout) is ClientCheckoutFacts, "invalid Client checkout facts")
    metadata, root = checkout.cargo_metadata, checkout.root
    _require(type(metadata) is dict and type(metadata.get("version")) is int and metadata["version"] == 1
             and metadata.get("workspace_root") == str(root / "desktop"),
             "expected Cargo metadata for the measured Desktop workspace")
    packages = metadata.get("packages")
    _require(type(packages) is list and all(type(package) is dict for package in packages),
             "invalid Cargo packages")
    engines = [package for package in packages if package.get("name") == "solidcraft-engine"]
    _require(len(engines) == 1, "expected exactly one Engine package")
    source, engine_id = engines[0].get("source"), engines[0].get("id")
    match = _ENGINE_SOURCE.fullmatch(source) if type(source) is str else None
    _require(match is not None, "Engine source does not use a canonical Platform revision")
    _require(type(engine_id) is str and bool(engine_id), "missing Engine package ID")
    resolve = metadata.get("resolve")
    nodes = resolve.get("nodes") if type(resolve) is dict else None
    _require(type(nodes) is list and all(type(node) is dict for node in nodes)
             and sum(node.get("id") == engine_id for node in nodes) == 1,
             "Engine is not uniquely linked to a Cargo resolve node")
    return match[1]


def _client_binding(approved_binding, source_pins, checkout, *, qualification, expected_engine):
    _require(type(approved_binding) is dict, "invalid approved binding")
    binding = approved_binding.copy()
    try:
        _FANOUT.check_binding(binding, "approved")
    except _FANOUT.IntakeError as error:
        raise CandidateQualificationError(str(error)) from error
    _require(binding["repositoryId"] == _REPOSITORY_ID and binding["runAttempt"] == 1,
             "expected the first attempt of an approved Client release")
    _require(type(source_pins) is ClientSourcePins and all(
        type(pin) is str and binding[key] == pin for key, pin in (
            ("sourceRef", source_pins.ref), ("sourceRevision", source_pins.revision),
            ("sourceTree", source_pins.tree), ("lockSha256", source_pins.lock_sha256),
        )
    ), "binding does not match independent Client source pins")
    _require(type(checkout) in (ClientCheckoutFacts, ClientLockFacts)
             and isinstance(checkout.root, PurePath) and checkout.root.is_absolute()
             and type(checkout.revision) is str and checkout.revision == source_pins.revision
             and type(checkout.tree) is str and checkout.tree == source_pins.tree,
             "checkout does not match the approved Client commit and tree")
    _require(type(checkout.desktop_lock) is bytes and bool(checkout.desktop_lock)
             and "sha256:" + sha256(checkout.desktop_lock).hexdigest() == source_pins.lock_sha256,
             "raw Desktop lock digest does not match approval")
    _require(_resolved_engine(checkout) == expected_engine,
             "Client checkout resolves a different Engine revision")
    _require(qualification == binding["qualificationSha256"],
             "verified Platform qualification digest does not match the approved binding")
    return binding


def qualify_release_candidate(
    *, approved_binding: dict, source_pins: ClientSourcePins, checkout: ClientCheckoutFacts,
    run: dict, attempt_jobs: dict, artifact: dict, raw_archive: bytes,
    platform_pins: PlatformEligibilityArtifactPins, now: datetime,
) -> dict:
    """Return an unchanged copy of the approved binding, or raise on refusal."""
    _require(type(checkout) is ClientCheckoutFacts,
             "expected a checkout measured with full Cargo metadata")
    engine_revision = _resolved_engine(checkout)
    try:
        qualification = verify_platform_eligibility_artifact(
            run=run, attempt_jobs=attempt_jobs, artifact=artifact, raw_archive=raw_archive,
            pins=platform_pins, locked_engine_revision=engine_revision, now=now,
        )
    except PlatformEligibilityError as error:
        raise CandidateQualificationError(str(error)) from error
    return _client_binding(
        approved_binding, source_pins, checkout,
        qualification=qualification, expected_engine=engine_revision,
    )


def admit_release(
    *, admissions: tuple[ClientAdmission, ...], run: dict, attempt_jobs: dict, artifact: dict,
    raw_archive: bytes, platform_pins: PlatformEligibilityArtifactPins, now: datetime,
) -> ReleaseAdmission:
    """Verify one Platform record once for distinct, applicable Client admissions."""
    _require(type(admissions) is tuple and bool(admissions)
             and all(type(admission) is ClientAdmission for admission in admissions),
             "expected distinct Client admissions")
    revisions, engines = [], []
    for admission in admissions:
        pins = admission.source_pins
        _require(type(pins) is ClientSourcePins and type(pins.revision) is str
                 and _GIT_REVISION.fullmatch(pins.revision) is not None,
                 "invalid Client source pins")
        revisions.append(pins.revision)
        engines.append(_resolved_engine(admission.checkout))
    _require(len(set(revisions)) == len(revisions), "Client admissions must use distinct source revisions")
    _require(len(set(engines)) == 1, "Client admissions must resolve the same Engine revision")
    try:
        qualification = verify_platform_eligibility_artifact(
            run=run, attempt_jobs=attempt_jobs, artifact=artifact, raw_archive=raw_archive,
            pins=platform_pins, locked_engine_revision=engines[0], now=now,
        )
    except PlatformEligibilityError as error:
        raise CandidateQualificationError(str(error)) from error
    bindings = tuple(
        _client_binding(
            admission.binding, admission.source_pins, admission.checkout,
            qualification=qualification, expected_engine=engines[0],
        )
        for admission in admissions
    )
    return ReleaseAdmission(
        qualification_sha256=qualification, engine_revision=engines[0], bindings=bindings,
    )
