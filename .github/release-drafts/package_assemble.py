"""Assemble the inputs of the four Linux package lanes: tar, DEB, RPM, AppImage.

``assemble`` turns the verified release inputs (``package_inputs.load_release``),
the admitted source tree (``package_inputs.export_candidate``) and the built
agent (``package_tools.build_agent``) into what one lane reads today, in the
exact shape its validator accepts. Nothing here is written by a person and no
validator is changed: every run-bound value comes from ``ReleaseInputs``.

Everything lands in the new directory ``work/<kind>``:

* ``stage/``: the complete installed tree below ``usr/`` (``bin``, ``lib``,
  ``share``). The two programs are read back from the verified Linux payload;
  the agent folder is copied to ``lib/intcad/mastra-agent``, where the
  application looks for it (``<program folder>/../lib/intcad/mastra-agent``:
  ``desktop/crates/ui-egui/src/agent_chat/packaged_runtime.rs`` ``roots_named``,
  called from ``agent_chat/agents.rs`` ``packaged_builtin``; an AppImage runs
  ``$APPDIR/usr/bin/intcad``, so the same rule finds ``usr/lib/intcad``); the
  desktop entry, MIME type, AppStream metadata, icons, licences and notices
  come from the admitted tree.
* ``kit/``: ``approval.json``, the lane's input document, and beside it the
  lane's pinned tools and recipes under the names the lane reads.
* ``approval.zip`` and ``auxiliary.zip``: the two archives the lane's intake
  reads (``linux_tarball_workflow.acquire_from_environment``): the kit, and the
  staged tree without ``bin/``.

The four lanes install the same files. ``stage`` writes ``stage/`` and
``auxiliary.zip`` once; ``assemble(kind, ..., staged=...)`` then writes only
that lane's kit, document and evidence beside them. A staged tree is bound to
its release and agent and is read back in full, with its archive, each time a
lane uses it, and every lane still runs its own acceptance below.
* ``evidence/``: the five evidence documents whose SHA-256 the document
  carries, and ``inventory.json``, every staged file with its origin.
* ``tools/``: the downloaded tool archives; scratch, not an output.

The result is checked with the lane's own code before it is returned:
``linux_tarball_workflow._validate_approval``, ``_read_zip_entries`` and
``_check_auxiliary``.

Output is deterministic. Members are written in sorted order with explicit
modes (never the caller's umask), every staged, kit and evidence entry has
modification time 0, archive members carry the fixed ZIP epoch, and no
document holds a local path or a clock reading. An agent file keeps its built
mode unless the lane fixes it (``_installed_mode``); each change is listed in
``agent-disposition.json``. The two ZIP archives are deflated by the host's
zlib, so their bytes, and so their digests, are reproducible on one runner
image only: another zlib build (zlib-ng, another version) may compress the
same members to other bytes. The staged tree, the documents and the inventory
do not depend on it. The AppStream release date is
the release run's creation date. File owners are not part of the output: the
lanes rebuild the tree themselves and the packagers write owner 0.

The source directory is bound to the release: ``stage`` and ``assemble`` each
re-hash it to the binding's admitted Git tree, a staged tree carries that tree
in its identity, every file read from the source is verified against the tree
again as it is read, and the evidence names the tree and each file's Git blob.

Refused: a source that is not the admitted tree, an agent that is not for
Linux x86-64, an agent folder that differs
from its ``AgentBuild``, a staged path that collides with another (also by
case, or a file where a directory is needed), a source file reached through a
link or outside the admitted tree, a missing or empty licence, notice or
recipe, a product licence or notice that is not the reviewed bytes
(``PRODUCT_NOTICES``), and tools that differ from the lane's pins.

This module downloads the pinned kit tools, and nothing else. It does not run
a packager, upload, approve or accept anything.
"""

from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
from types import MappingProxyType
from typing import Mapping
from urllib.parse import urlsplit
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

import agent_inputs
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import native_package_readback as native
import package_inputs
import package_tools


Refused = intake.Refused

TARGET = producer.payload.TARGET
# kind -> the format name the lane code uses.
KINDS = MappingProxyType({
    "tar": producer.TARBALL_FORMAT, "deb": "deb", "rpm": "rpm",
    "appimage": "appimage",
})
# The lanes that repackage the produced tarball (package_assemble_fanout.py).
FANOUT_KINDS = ("arch", "flatpak")
# The Windows and macOS lanes (package_assemble_native.py).
NATIVE_KINDS = ("msi", "dmg")
AGENT = producer.AGENT
APP_ID = "ai.intgral.intcad"
DOC = "share/doc/intcad/"
DESKTOP = "desktop/"
ICON_SIZES = (16, 24, 32, 48, 64, 128, 256, 512)
EVIDENCE_KIND = "intcad-client-package-evidence"
INVENTORY_KIND = "intcad-client-linux-package-inventory"
EVIDENCE_FILES = MappingProxyType({
    "releasePlatform": "release-platform.json",
    "clientValidation": "client-validation.json",
    "noticeDisposition": "notice-disposition.json",
    "agentDisposition": "agent-disposition.json",
    "toolchain": "toolchain.json",
})
MAX_SOURCE_FILE_BYTES = 64 * 1024 * 1024
ZIP_EPOCH = (1980, 1, 1, 0, 0, 0)
BLOCK = 1024 * 1024
LANE_PLATFORMS = MappingProxyType({
    "linux": ("linux-x64", TARGET),
    "msi": ("windows-x64", "x86_64-pc-windows-msvc"),
    "dmg": ("macos-arm64", "aarch64-apple-darwin"),
})
AGENT_TREE_PREFIX = "intcad-agent-tree-"
AGENT_SMOKE_PREFIX = "intcad-agent-smoke-"

# The product's own licence and notice files, as reviewed: byte-identical to
# the files at the root of the published v0.1.3 source. The admitted tree
# carries them in PRODUCT_NOTICE_DIRECTORY; any other bytes are refused.
PRODUCT_NOTICE_DIRECTORY = DESKTOP + "assets/render/notices/"
PRODUCT_NOTICES = MappingProxyType({
    "LICENSE-MIT":
        "sha256:1a26c1e94401d5d221896c74dd1c58d227edc64516da95aaac6f675567c8af63",
    "LICENSE-APACHE":
        "sha256:0d542e0c8804e39aa7f37eb00da5a762149dc682d7829451287e11b938e94594",
    "NOTICE":
        "sha256:5d30e1a5739a5f75f58f97e99735b51527e6eb3f621c25956b5694a081516d22",
})
# Installed documentation taken from the admitted tree: destination -> source.
SOURCE_DOCS = MappingProxyType({
    **{name: DESKTOP + name for name in (
        "ATTRIBUTION.md", "NOTICE-BUNDLE.md", "THIRD-PARTY-LICENSES.txt")},
    **{name: PRODUCT_NOTICE_DIRECTORY + name
       for name in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE")},
    "ASSISTANT-THIRD-PARTY-NOTICES.txt":
        DESKTOP + "packages/assistant-web/THIRD-PARTY-NOTICES.txt",
    "WEB-VIEW-PLATFORM-NOTICES.txt":
        DESKTOP + "packaging/notices/WEB-VIEW-PLATFORM-NOTICES.txt",
})
# Installed copies of the agent's own notices: destination -> agent file.
AGENT_DOCS = MappingProxyType({
    "MASTRA-AGENT-THIRD-PARTY-LICENSES.txt": "licenses/THIRD-PARTY-LICENSES.txt",
    "MASTRA-AGENT-NODE-LICENSE.txt": "licenses/NODE-LICENSE.txt",
})
PLATFORM = DESKTOP + "assets/platforms/linux/"
ICONS = DESKTOP + "assets/icons/app/linux/exports/hicolor/"
RECIPES = DESKTOP + "packaging/linux/"
METAINFO = f"share/metainfo/{APP_ID}.metainfo.xml"

# Kit members per kind: member -> (origin, name, mode, byte limit). A "tool"
# is a tool-lock entry; a "source" is a file of the admitted tree. The limits
# are the lane's own (linux_tarball_workflow.acquire_from_environment).
_MIB = 1024 * 1024
_NFPM = {
    "nfpm": ("tool", "nfpm", 0o755, 128 * _MIB),
    "nfpm.yaml": ("source", RECIPES + "nfpm.yaml", 0o644, 64 * 1024),
    "postinst.sh": ("source", RECIPES + "postinst.sh", 0o644, 64 * 1024),
}
KIT = MappingProxyType({
    "tar": {},
    "deb": {**_NFPM, "dpkg-deb": ("tool", "dpkg-deb", 0o755, 16 * _MIB)},
    "rpm": {**_NFPM, "rpm": ("tool", "rpm", 0o755, 16 * _MIB),
            "rpm2cpio": ("tool", "rpm2cpio", 0o755, 16 * _MIB)},
    "appimage": {
        "appimagetool": ("tool", "appimagetool", 0o755, 128 * _MIB),
        "runtime": ("tool", "type2-runtime", 0o644, 16 * _MIB),
        "unsquashfs": ("tool", "unsquashfs", 0o755, 16 * _MIB),
        "AppRun": ("source", RECIPES + "AppRun", 0o755, 64 * 1024),
    },
})
_CONTROL = re.compile(r"[\\\x00-\x1f\x7f]")


@dataclass(frozen=True)
class Artifacts:
    """The assembled inputs of one Linux package lane."""

    kind: str
    root: Path
    stage: Path
    kit: Path
    approval: Path
    approval_sha256: str
    approval_artifact: str
    kit_archive: Path
    kit_archive_sha256: str
    auxiliary_artifact: str
    auxiliary_archive: Path
    auxiliary_archive_sha256: str
    evidence: Mapping[str, Path]
    inventory: Path
    files: Mapping[str, Mapping[str, object]]
    file_count: int
    total_bytes: int


@dataclass(frozen=True)
class ReleaseContext:
    """The shared release identity normalized from ``ReleaseInputs`` or a lane.

    ``binding`` has been checked by the producer/control validator; the
    context also carries the measured admission pin and the optional
    same-run source date used for the build-info recheck. Linux facts stay
    outside this type: a native lane never has to invent them.
    """

    same_run: bool
    run_id: int
    run_attempt: int
    workflow_sha: str
    created_at: str
    binding: dict
    binding_sha256: str
    admission: dict
    version: str
    source_date_epoch: str | None
    shared: package_inputs.SharedInputs | None
    lane: package_inputs.LinuxInputs | package_inputs.NativeInputs | None
    legacy: package_inputs.ReleaseInputs | None


@dataclass(frozen=True)
class Staged:
    """One staged installed tree and its auxiliary archive, for any lane."""

    root: Path
    stage: Path
    auxiliary_archive: Path
    auxiliary_archive_sha256: str
    files: Mapping[str, Mapping[str, object]]
    origins: Mapping[str, str]
    source_blobs: Mapping[str, tuple]
    identity: str


def stage(release: package_inputs.ReleaseInputs
          | package_inputs.LinuxInputs,
          agent: package_tools.AgentBuild | agent_inputs.AgentInputs,
          work: Path, *, source: Path,
          local_reference: bool = False) -> Staged:
    """Stage the installed tree once, for ``assemble(..., staged=...)``.

    The four lanes install the same files, so one tree and one auxiliary
    archive serve them all. Everything is written to the new directory
    ``work``: ``stage/`` and ``auxiliary.zip``. ``release``/``agent`` may be
    the waiting-run ``ReleaseInputs``/``AgentBuild`` pair or the same-run
    verified ``LinuxInputs``/``AgentInputs`` pair. ``local_reference`` is as
    for ``assemble`` and is refused on the same-run path.
    """
    same_run = _arguments(release, agent, work, source)
    context = _context(release)
    _require_selected_lane(context, "linux")
    facts = _linux_facts(release, context)
    agent_build, pins = _prepare_agent(
        agent, context, lane="linux", local_reference=local_reference)
    candidate = package_inputs.read_candidate(source, release)
    rows = _agent(agent_build, local_reference)
    plan = _plan(context, context.binding, rows, candidate)
    _new_directory(work)
    return _stage_tree(
        plan, work, context, facts, agent_build, rows, candidate,
        local_reference, pins=pins,
        payload=_payload_path(release, context))


def assemble(kind: str, release: package_inputs.ReleaseInputs
             | package_inputs.LinuxInputs | package_inputs.NativeInputs,
             agent: package_tools.AgentBuild | agent_inputs.AgentInputs,
             tools: package_tools.ToolLock,
             work: Path, *, source: Path, staged: Staged | None = None,
             opener=None, image: package_tools.HostImage | None = None,
             zstd: Path | None = None,
             local_reference: bool = False, tarball=None, runtime_check=None,
             git_tree=None, dmg_manifest: Path | None = None):
    """Write one lane's document, kit and evidence for a staged package.

    ``release`` and ``agent`` are either the waiting-run ``ReleaseInputs``
    and ``AgentBuild`` pair, or the verified same-run ``LinuxInputs`` /
    ``NativeInputs`` and ``AgentInputs`` pair from T7a/T7.2. The same-run
    path requires the lane selected by ``kind``, the same shared binding and
    run, and the measured artifact pins; ``local_reference`` is refused there.
    The staged tree is compared with the re-hashed candidate source and the
    GUI build-info record is checked again from staged bytes before any
    approval is written.

    The fan-out kinds, ``arch`` and ``flatpak``, repackage the Linux tarball:
    they need ``staged`` and ``tarball``, what
    ``package_assemble_fanout.predict_tarball`` returned, and return its
    ``FanoutArtifacts``. The Flatpak also needs ``git_tree``, what
    ``package_assemble_fanout.build_git_tree`` returned. The native kinds,
    ``msi`` and ``dmg``, take the Windows or macOS agent and return
    ``package_assemble_native.NativeArtifacts``. A same-run DMG is split:
    ``package_assemble_native.stage_dmg`` runs on the Linux control host and
    writes a measured stage manifest; ``assemble(..., dmg_manifest=...)`` or
    ``package_assemble_native.assemble_dmg`` verifies it on the macOS host
    before acquiring Apple's tools and emitting the final approval.
    """
    if type(kind) is str and kind in NATIVE_KINDS:
        intake._require(staged is None and tarball is None and runtime_check is None
                        and git_tree is None,
                        "only a Linux lane takes a staged tree, a tarball, a runtime check "
                        "or a Git tree")
        if dmg_manifest is not None:
            intake._require(kind == "dmg",
                            "only the DMG lane takes a stage manifest")
        # Imported here: that module builds on this one.
        import package_assemble_native
        if dmg_manifest is not None:
            intake._require(type(local_reference) is bool,
                            "local_reference must be True or False")
            intake._require(
                local_reference is False,
                "local_reference is not allowed on the same-run DMG release path")
            return package_assemble_native.assemble_dmg(
                dmg_manifest, release, agent, tools, work, source=source,
                opener=opener, image=image)
        return package_assemble_native.assemble_native(
            kind, release, agent, tools, work, source=source, opener=opener, image=image,
            local_reference=local_reference)
    intake._require(dmg_manifest is None,
                    "only the DMG lane takes a stage manifest")
    if type(kind) is str and kind in FANOUT_KINDS:
        # Imported here: that module builds on this one.
        import package_assemble_fanout
        return package_assemble_fanout.assemble_fanout(
            kind, release, agent, tools, work, source=source, staged=staged,
            tarball=tarball, opener=opener, image=image, zstd=zstd,
            local_reference=local_reference, runtime_check=runtime_check,
            git_tree=git_tree)
    intake._require(type(kind) is str and kind in KINDS,
                    f"unknown package kind {kind!r}")
    intake._require(tarball is None and runtime_check is None and git_tree is None,
                    "only a fan-out lane takes a tarball, a runtime check or a Git tree")
    intake._require(type(tools) is package_tools.ToolLock, "invalid tool lock")
    same_run = _arguments(release, agent, work, source)
    context = _context(release)
    _require_selected_lane(context, "linux")
    intake._require(staged is None or type(staged) is Staged,
                    "invalid staged tree")
    facts = _linux_facts(release, context)
    agent_build, pins = _prepare_agent(
        agent, context, lane="linux", local_reference=local_reference)
    candidate = package_inputs.read_candidate(source, release)
    rows = _agent(agent_build, local_reference)
    # Resolve everything before anything is created or downloaded.
    plan = _plan(context, context.binding, rows, candidate) if staged is None else None
    members = _kit_plan(kind, candidate, tools)
    if members and image is None:
        # As build_agent: a host that is no locked runner image is refused
        # unless the caller names it a reference host.
        image = package_tools.host_image(tools)

    root = work / kind
    if staged is None:
        _new_directory(root)
        staged = _stage_tree(
            plan, root, context, facts, agent_build, rows, candidate,
            local_reference, pins=pins,
            payload=_payload_path(release, context))
    else:
        _verify_staged(staged, _identity(
            context, agent_build, rows, candidate, local_reference, pins,
            facts=facts))
        _new_directory(root)
    tree, files, origins = staged.stage, dict(staged.files), staged.origins
    _check_stage_build_info(context, "linux", tree)
    kit, evidence = root / "kit", root / "evidence"
    _fetch_kit(members, tools, root / "tools", opener, image, zstd)
    _mkdir(kit)
    for name, member in members.items():
        if "raw" in member:
            _write(kit / name, member["raw"], member["mode"])

    blobs = staged.source_blobs
    documents = _evidence(kind, context, context.binding, facts, agent_build,
                          rows, tools, members, files, origins, image, blobs,
                          candidate, local_reference, artifact_pins=pins)
    _mkdir(evidence)
    paths = {}
    for key, name in EVIDENCE_FILES.items():
        paths[key] = evidence / name
        _write(paths[key], _encode(documents[key]), 0o644)
    inventory = evidence / "inventory.json"
    _write(inventory, _encode({
        "schemaVersion": 1, "kind": INVENTORY_KIND, "format": KINDS[kind],
        "target": TARGET, "bindingSha256": context.binding_sha256,
        "source": _source_identity(context.binding, candidate),
        "files": {name: {**files[name], "origin": origins[name],
                         **dict(blobs.get(name, ()))}
                  for name in sorted(files)},
    }), 0o644)

    approval = _approval(kind, context.binding, files, members, {
        key: intake._sha(path.read_bytes()) for key, path in paths.items()})
    raw = (json.dumps(approval, sort_keys=True, separators=(",", ":"))
           + "\n").encode()
    intake._require(len(raw) <= intake.MAX_APPROVAL_BYTES,
                    "package document exceeds the lane's size limit")
    _write(kit / "approval.json", raw, 0o644)
    for written in (kit, evidence):
        _fix_times(written)

    kit_archive, auxiliary_archive = root / "approval.zip", staged.auxiliary_archive
    _zip(kit_archive, [(name, kit / name, 0o644 if name == "approval.json"
                        else members[name]["mode"])
                       for name in ("approval.json", *members)
                       if name == "approval.json" or "raw" in members[name]])
    digests = {}
    for path, limit in ((kit_archive, intake.MAX_APPROVAL_ARCHIVE_BYTES),
                        (auxiliary_archive, intake.MAX_AUXILIARY_ARCHIVE_BYTES)):
        size, digests[path] = intake._hash_path(path)
        intake._require(size <= limit,
                        f"{path.name} exceeds the lane's transport limit")

    # The lane's own acceptance of exactly what was written.
    pin = intake._sha(raw)
    entries = intake._read_zip_entries(kit_archive, {
        "approval.json": intake.MAX_APPROVAL_BYTES,
        **{name: member["limit"] for name, member in members.items()
           if "raw" in member}})
    accepted = intake._validate_approval(
        entries["approval.json"], pin=pin, binding=context.binding, facts=facts,
        format_name=KINDS[kind])
    intake._require(all(intake._sha(entries[name]) == accepted["tools"][name]
                        for name in entries if name != "approval.json"),
                    "kit member differs from the package document")
    intake._check_auxiliary(auxiliary_archive, accepted)

    tarball = kind == "tar"
    return Artifacts(
        kind=kind, root=root, stage=tree, kit=kit,
        approval=kit / "approval.json", approval_sha256=pin,
        approval_artifact=(intake.APPROVAL_ARTIFACT_NAME if tarball
                           else f"intcad-linux-{kind}-approval"),
        kit_archive=kit_archive, kit_archive_sha256=digests[kit_archive],
        auxiliary_artifact=(intake.AUXILIARY_ARTIFACT_NAME if tarball
                            else f"intcad-linux-{kind}-auxiliary"),
        auxiliary_archive=auxiliary_archive,
        auxiliary_archive_sha256=digests[auxiliary_archive],
        evidence=MappingProxyType(paths), inventory=inventory,
        files=MappingProxyType(files), file_count=len(files),
        total_bytes=sum(row["size"] for row in files.values()))


def _arguments(release, agent, work, source):
    if type(release) is package_inputs.ReleaseInputs:
        intake._require(type(agent) is package_tools.AgentBuild,
                        "invalid agent build")
        same_run = False
    elif type(release) in (package_inputs.LinuxInputs, package_inputs.NativeInputs):
        intake._require(type(agent) is agent_inputs.AgentInputs,
                        "invalid agent build: same-run assembly needs the "
                        "verified AgentInputs")
        same_run = True
    else:
        raise Refused("invalid release inputs")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "package work directory must be absolute")
    intake._require(isinstance(source, Path) and source.is_absolute()
                    and source.is_dir() and not source.is_symlink(),
                    "candidate source tree is missing")
    return same_run


def _validate_pin(pin, label):
    intake._require(
        type(pin) is package_inputs.ArtifactPin
        and type(pin.name) is str and bool(pin.name)
        and intake._positive(pin.artifact_id)
        and intake._matches(intake.SHA, pin.digest)
        and type(pin.size) is int and 0 < pin.size < 10**20,
        f"invalid {label}")
    return pin


def _pin_dict(pin, *, label="artifact pin"):
    _validate_pin(pin, label)
    return {"name": pin.name, "artifactId": pin.artifact_id,
            "digest": pin.digest, "size": pin.size}


def _verify_artifact_file(path, pin, label):
    _validate_pin(pin, label)
    intake._require(isinstance(path, Path) and path.is_absolute(),
                    f"{label} path is missing")
    try:
        size, digest = intake._hash_path(path)
    except (OSError, Refused):
        raise Refused(f"{label} is unreadable") from None
    intake._require(size == pin.size and digest == pin.digest,
                    f"{label} differs from the measured artifact pin")
    return pin


def _require_pin_independence(*pins):
    identifiers, names = set(), set()
    for pin in pins:
        _validate_pin(pin, "artifact pin")
        intake._require(pin.artifact_id not in identifiers
                        and pin.name not in names,
                        "selected release artifacts must be unique and "
                        "independent")
        identifiers.add(pin.artifact_id)
        names.add(pin.name)


def _context(release):
    """Validate the shared binding context without looking at Linux facts."""
    if type(release) is package_inputs.ReleaseInputs:
        binding = release.binding
        intake._require(type(binding) is dict, "invalid release inputs")
        try:
            producer._validate_binding(binding)
        except producer.Refused as error:
            raise Refused(f"release binding is refused: {error}") from None
        intake._require(
            (release.run_id, release.run_attempt, release.workflow_sha)
            == (binding["runId"], binding["runAttempt"], binding["workflowSha"]),
            "release binding names another run")
        intake._require(intake._matches(intake.SHA, release.binding_sha256),
                        "invalid release binding digest")
        intake._require(intake._matches(package_inputs._TIMESTAMP,
                                       release.created_at),
                        "invalid release run creation time")
        intake._require(type(release.admission) is dict,
                        "invalid release admission")
        return ReleaseContext(
            same_run=False, run_id=release.run_id,
            run_attempt=release.run_attempt,
            workflow_sha=release.workflow_sha,
            created_at=release.created_at, binding=binding,
            binding_sha256=release.binding_sha256,
            admission=release.admission, version=binding["version"],
            source_date_epoch=None, shared=None, lane=None, legacy=release)
    if type(release) not in (package_inputs.LinuxInputs,
                             package_inputs.NativeInputs):
        raise Refused("invalid release inputs")
    shared = release.shared
    intake._require(type(shared) is package_inputs.SharedInputs,
                    "invalid release lane shared inputs")
    intake._require(
        intake._positive(shared.run_id)
        and type(shared.run_attempt) is int and shared.run_attempt == 1
        and intake._matches(intake.COMMIT, shared.workflow_sha),
        "invalid release lane run identity")
    intake._require(
        intake._matches(package_inputs._TIMESTAMP, shared.created_at),
        "invalid release run creation time")
    intake._require(type(shared.version) is str and bool(shared.version),
                    "invalid release lane version")
    intake._require(intake._matches(intake.SHA, shared.binding_sha256),
                    "invalid release binding digest")
    binding = shared.binding
    intake._require(type(binding) is dict, "invalid release inputs")
    try:
        producer._validate_binding(binding)
    except producer.Refused as error:
        raise Refused(f"release binding is refused: {error}") from None
    intake._require(
        (shared.run_id, shared.run_attempt, shared.workflow_sha)
        == (binding["runId"], binding["runAttempt"], binding["workflowSha"]),
        "release binding names another run")
    intake._require(shared.version == binding["version"],
                    "release lane version differs from binding")
    epoch = shared.source_date_epoch
    intake._require(
        type(epoch) is str and re.fullmatch(r"[1-9][0-9]{0,11}", epoch)
        is not None and 0 < int(epoch)
        <= native.build_info_record.LAST_FOUR_DIGIT_YEAR,
        "invalid release source date")
    admission = shared.admission
    intake._require(
        type(admission) is dict
        and type(admission.get("runId")) is int
        and admission["runId"] == shared.run_id
        and type(admission.get("runAttempt")) is int
        and admission["runAttempt"] == 1
        and admission.get("workflowSha") == shared.workflow_sha,
        "release lane admission does not name this run or attempt")
    source = admission.get("source")
    revision = binding["sourceRevision"]
    tree = binding["sourceTree"]
    lock_sha = binding["lockSha256"]
    intake._require(
        type(source) is dict and source.get("revision") == revision
        and source.get("tree") == tree and source.get("lockSha256") == lock_sha,
        "release lane admission names another source")
    intake._require(
        admission.get("bindingSha256") == shared.binding_sha256
        and admission.get("qualificationSha256")
        == binding["qualificationSha256"],
        "release lane admission does not match the release binding")
    _validate_pin(shared.admission_artifact, "admission artifact pin")
    _require_pin_independence(
        shared.admission_artifact,
        getattr(release, "payload_artifact", None),
        getattr(release, "receipt", None))
    return ReleaseContext(
        same_run=True, run_id=shared.run_id,
        run_attempt=shared.run_attempt,
        workflow_sha=shared.workflow_sha, created_at=shared.created_at,
        binding=binding, binding_sha256=shared.binding_sha256,
        admission=admission, version=shared.version,
        source_date_epoch=epoch, shared=shared, lane=release, legacy=None)


def _require_selected_lane(context, kind):
    """Require exactly the lane selected by the package ``kind``."""
    if not context.same_run:
        return None
    if kind == "linux":
        intake._require(type(context.lane) is package_inputs.LinuxInputs,
                        "the package lane needs the verified LinuxInputs lane")
        return context.lane
    if kind in ("msi", "dmg"):
        intake._require(
            type(context.lane) is package_inputs.NativeInputs
            and context.lane.kind == kind,
            f"the {kind} package lane needs the verified {kind} NativeInputs lane")
        return context.lane
    raise Refused("unknown package lane")


def _linux_facts(release, context=None):
    """Return the verified Linux facts; never fabricate them for native lanes."""
    if type(release) is package_inputs.ReleaseInputs:
        binding, facts = release.binding, release.linux_facts
        try:
            producer._validate_facts(facts)
            producer._facts_match_binding(facts, binding)
        except producer.Refused as error:
            raise Refused(str(error)) from None
        return facts
    if type(release) is not package_inputs.LinuxInputs:
        raise Refused("the lane does not carry verified Linux facts")
    context = _context(release) if context is None else context
    lane = release
    intake._require(type(lane) is package_inputs.LinuxInputs
                    and type(context.lane) is package_inputs.LinuxInputs,
                    "the lane does not carry verified Linux facts")
    facts = lane.facts
    try:
        producer._validate_facts(facts)
        producer._facts_match_binding(facts, context.binding)
    except producer.Refused as error:
        raise Refused(str(error)) from None
    _validate_pin(lane.payload_artifact, "payload artifact pin")
    _validate_pin(lane.receipt, "receipt artifact pin")
    intake._require(
        facts.get("runId") == context.run_id
        and facts.get("runAttempt") == context.run_attempt
        and facts.get("workflowSha") == context.workflow_sha,
        "verified payload run mismatch")
    intake._require(
        facts.get("artifactId") == lane.payload_artifact.artifact_id
        and facts.get("artifactName") == lane.payload_artifact.name,
        "payload facts differ from the measured artifact pin")
    intake._require(
        facts.get("archiveSha256") == lane.payload_artifact.digest
        and facts.get("archiveBytes") == lane.payload_artifact.size,
        "verified payload facts differ from the measured artifact pin")
    _verify_artifact_file(lane.payload, lane.payload_artifact,
                          "payload archive")
    intake._require(
        type(lane.build_info) is tuple
        and all(type(row) is dict for row in lane.build_info)
        and bool(lane.build_info),
        "invalid verified Linux build-info")
    _require_pin_independence(
        context.shared.admission_artifact, lane.payload_artifact,
        lane.receipt)
    return facts


def _payload_path(release, context):
    if context.same_run:
        return context.lane.payload
    return release.linux_payload


def _artifact_pins(context, agent=None):
    if not context.same_run:
        return None
    pins = {
        "admission": _pin_dict(context.shared.admission_artifact,
                               label="admission artifact pin"),
        "payload": _pin_dict(context.lane.payload_artifact,
                             label="payload artifact pin"),
        "receipt": _pin_dict(context.lane.receipt,
                             label="receipt artifact pin"),
    }
    if agent is not None:
        pins["agentTree"] = _pin_dict(agent.tree_artifact,
                                      label="agent tree artifact pin")
        if agent.smoke_artifact is not None:
            pins["agentSmoke"] = _pin_dict(
                agent.smoke_artifact, label="agent smoke artifact pin")
    return pins


def _prepare_agent(agent, context, *, lane, local_reference):
    """Validate the agent input pair and return (AgentBuild, artifact pins)."""
    if not context.same_run:
        intake._require(type(agent) is package_tools.AgentBuild,
                        "invalid agent build")
        intake._require(type(local_reference) is bool,
                        "local_reference must be True or False")
        return agent, None
    intake._require(type(agent) is agent_inputs.AgentInputs,
                    "invalid agent build: same-run assembly needs AgentInputs")
    intake._require(type(local_reference) is bool,
                    "local_reference must be True or False")
    intake._require(local_reference is False,
                    "local_reference is not allowed on the same-run release path")
    platform, target = LANE_PLATFORMS[lane]
    intake._require(agent.lane == lane
                    and agent.platform == platform
                    and agent.target == target,
                    "agent inputs are for another package lane or target")
    intake._require(
        type(agent.shared) is package_inputs.SharedInputs
        and agent.shared == context.shared,
        "agent inputs name another release or binding")
    intake._require(type(agent.agent) is package_tools.AgentBuild
                    and agent.agent.target == target,
                    "agent inputs carry an invalid agent build")
    _validate_pin(agent.tree_artifact, "agent tree artifact pin")
    intake._require(agent.tree_artifact.name == AGENT_TREE_PREFIX + platform,
                    "agent tree artifact pin names another lane")
    intake._require(intake._matches(intake.SHA, agent.tree_sha256)
                    and intake._matches(intake.SHA, agent.record_sha256),
                    "invalid agent tree digests")
    if lane == "linux":
        intake._require(agent.smoke_artifact is None
                        and agent.smoke_sha256 is None,
                        "the Linux agent lane has no separate smoke artifact")
    else:
        _validate_pin(agent.smoke_artifact, "agent smoke artifact pin")
        intake._require(agent.smoke_artifact.name == AGENT_SMOKE_PREFIX + platform,
                        "agent smoke artifact pin names another lane")
        intake._require(intake._matches(intake.SHA, agent.smoke_sha256),
                        "invalid agent smoke digest")
    pins = [context.shared.admission_artifact,
            context.lane.payload_artifact, context.lane.receipt,
            agent.tree_artifact]
    if agent.smoke_artifact is not None:
        pins.append(agent.smoke_artifact)
    _require_pin_independence(*pins)
    return agent.agent, _artifact_pins(context, agent)


def _check_stage_build_info(context, kind, stage):
    """Recheck the shipped GUI record from staged bytes with committed identity."""
    if not context.same_run:
        return None
    try:
        expected = native.release_build_info(
            context.binding, context.source_date_epoch)
    except producer.Refused as error:
        raise Refused(f"staged GUI build-info expectation refused: {error}") from None
    if kind == "linux":
        try:
            return native.build_info_record.check_file(
                stage / "bin/intcad", "elf", expected)
        except native.build_info_record.BuildInfoError as error:
            raise Refused(f"staged GUI build-info differs: {error}") from None
    if kind in ("msi", "dmg"):
        try:
            return native.check_build_info(kind, stage, expected)
        except producer.Refused as error:
            raise Refused(f"staged GUI build-info differs: {error}") from None
    raise Refused(f"stage build-info check does not apply to {kind!r}")


def _source_identity(binding, candidate):
    return {"revision": binding["sourceRevision"], "tree": candidate.tree}


def _plan(release, binding, rows, source):
    """Plan every staged path; nothing is created."""
    plan = _Plan()
    for name in producer.payload.BINARIES:
        plan.add(f"bin/{name}", "payload", None, 0o755, f"payload:{name}")
    for row in rows:
        plan.add(AGENT + row["path"], "agent", row,
                 int(_installed_mode(row), 8), f"agent:{row['path']}")
    for name, origin in SOURCE_DOCS.items():
        plan.source(source, DOC + name, origin)
        intake._require(
            name not in PRODUCT_NOTICES
            or intake._sha(plan.entries[DOC + name][1]) == PRODUCT_NOTICES[name],
            f"candidate file {origin} is not the reviewed product notice")
    for name, origin in AGENT_DOCS.items():
        row = next(row for row in rows if row["path"] == origin)
        plan.add(DOC + name, "agent", row, 0o644, f"agent:{origin}")
    plan.source(source, f"share/applications/{APP_ID}.desktop",
                PLATFORM + f"{APP_ID}.desktop")
    plan.source(source, f"share/mime/packages/{APP_ID}.xml",
                PLATFORM + f"{APP_ID}.mime.xml")
    template = PLATFORM + f"{APP_ID}.metainfo.xml.in"
    plan.add(METAINFO, "bytes",
             _metainfo(_source_bytes(source, template), binding, release),
             0o644, f"rendered:{template}")
    plan.blobs[METAINFO] = (("templateGitBlob", source.blobs[template][1]),)
    for size in ICON_SIZES:
        name = f"{size}x{size}/apps/{APP_ID}.png"
        plan.source(source, "share/icons/hicolor/" + name, ICONS + name)
    plan.finish()
    return plan


def _identity(context, agent, rows, candidate, local_reference, pins=None,
              facts=None):
    """Digest of everything a staged tree is derived from.

    ``candidate`` is the source after it hashed to the admitted Git tree, so
    a staged tree is bound to that tree and can only be used with it.
    """
    if facts is None and context.legacy is not None:
        facts = context.legacy.linux_facts
    document = {
        "sourceTree": candidate.tree, "localReference": local_reference,
        "binding": context.binding, "bindingSha256": context.binding_sha256,
        "createdAt": context.created_at, "linuxFacts": facts,
        "agentJsonSha256": agent.agent_json_sha256,
        "inventory": list(rows),
    }
    if context.same_run:
        document["sourceDateEpoch"] = context.source_date_epoch
        document["artifactPins"] = pins
    return intake._sha(_encode(document))


def _stage_tree(plan, root, context, facts, agent, rows, candidate,
                local_reference, *, pins=None, payload=None):
    """Write ``root/stage`` and ``root/auxiliary.zip`` from a finished plan."""
    tree, archive = root / "stage", root / "auxiliary.zip"
    if payload is None:
        payload = context.legacy.linux_payload if context.legacy else None
    files, origins = _stage(plan, tree, agent.root, payload, facts)
    _check_stage_build_info(context, "linux", tree)
    _fix_times(tree)
    _zip(archive, [(name, tree / name, int(row["mode"], 8))
                   for name, row in files.items()
                   if name not in producer.BINARIES])
    return Staged(
        root=root, stage=tree, auxiliary_archive=archive,
        auxiliary_archive_sha256=intake._hash_path(archive)[1],
        files=MappingProxyType(files), origins=MappingProxyType(origins),
        source_blobs=MappingProxyType(dict(plan.blobs)),
        identity=_identity(context, agent, rows, candidate, local_reference,
                           pins=pins, facts=facts))


def _verify_staged(staged, identity):
    """Read a staged tree and its archive back before another lane uses them."""
    intake._require(staged.identity == identity,
                    "staged tree is for another release or agent")
    seen = set()
    try:
        for current, _, names in os.walk(staged.stage):
            for name in names:
                path = Path(current) / name
                relative = path.relative_to(staged.stage).as_posix()
                row = staged.files.get(relative)
                with producer._regular(path) as stream:
                    info = os.fstat(stream.fileno())
                    intake._require(
                        row is not None and info.st_nlink == 1
                        and f"{stat.S_IMODE(info.st_mode):04o}" == row["mode"]
                        and producer._measure(stream)
                        == (row["size"], row["sha256"]),
                        "staged tree differs from its inventory")
                seen.add(relative)
    except (OSError, producer.Refused):
        raise Refused("staged tree differs from its inventory") from None
    intake._require(seen == set(staged.files),
                    "staged tree differs from its inventory")
    try:
        digest = intake._hash_path(staged.auxiliary_archive)[1]
    except (OSError, Refused):
        raise Refused("auxiliary archive differs from the staged tree") from None
    intake._require(digest == staged.auxiliary_archive_sha256,
                    "auxiliary archive differs from the staged tree")


def _release(release):
    """Return the binding and Linux facts after the lanes' own validation."""
    context = _context(release)
    facts = _linux_facts(release, context)
    return context.binding, facts


LOCAL_REFERENCE_NOTICE = (
    "local reference assembly: the agent smoke may not have run; not a "
    "release build")


def _agent_outcomes(agent, local_reference):
    """Refuse an agent that was not checked or not smoked."""
    intake._require(type(local_reference) is bool,
                    "local_reference must be True or False")
    check, smoke = agent.check, agent.smoke
    intake._require(type(check) is dict and check.get("status") == "PASS",
                    "agent check did not pass")
    status = smoke.get("status") if type(smoke) is dict else None
    reason = smoke.get("reason") if type(smoke) is dict else None
    intake._require(
        status == "PASS"
        or (status == "NOT_RUN" and type(reason) is str and bool(reason.strip())),
        "agent smoke neither passed nor says why it did not run")
    # Whatever host assembles them, these are the inputs of a Linux x86-64
    # package, and the release job runs where that agent's smoke runs.
    intake._require(
        status == "PASS" or local_reference,
        "agent smoke did not run; only a local reference assembly "
        "(local_reference=True) may accept that")


def _agent(agent, local_reference=False, *, target=TARGET, required=None,
           executable="node"):
    """Return the inventory rows of an agent that is exactly its build.

    ``target`` is the lane's target; ``required`` the agent paths that must
    be present and non-empty (default: the Linux lanes' required files) and
    ``executable`` the one that must be built executable (None: mode means
    nothing on the target).
    """
    _agent_outcomes(agent, local_reference)
    intake._require(
        agent.target == target and type(agent.agent_json) is dict
        and agent.agent_json.get("target") == target,
        "agent target is not Linux x86-64" if target == TARGET
        else f"agent target is not {target}")
    rows = agent.inventory
    intake._require(type(rows) is tuple and bool(rows),
                    "invalid agent inventory")
    for row in rows:
        intake._require(
            type(row) is dict and set(row) == {"path", "size", "mode", "sha256"}
            and type(row["path"]) is str and type(row["size"]) is int
            and row["size"] >= 0 and row["mode"] in package_tools.AGENT_MODES
            and intake._matches(intake.SHA, row["sha256"]),
            "invalid agent inventory row")
        intake._require(package_tools._safe_agent_path(row["path"]),
                        f"unsafe agent path {row['path']!r}")
    intake._require(
        len(rows) == agent.file_count
        and package_tools._inventory(agent.root) == rows,
        "agent tree differs from its build")
    by_path = {row["path"]: row for row in rows}
    intake._require(by_path.get("agent.json", {}).get("sha256")
                    == agent.agent_json_sha256,
                    "agent tree differs from its build")
    if required is None:
        required = {name[len(producer.AGENT):] for name in producer.AGENT_REQUIRED}
    for name in sorted(required):
        row = by_path.get(name)
        intake._require(row is not None and row["size"] > 0,
                        f"required agent file is missing or empty: {name!r}")
    intake._require(executable is None or by_path[executable]["mode"] == "0755",
                    "agent Node program is not executable")
    return rows


def _installed_mode(row):
    """Return the mode one agent file is installed with.

    The lanes fix the mode of the agent files they require
    (``make_linux_tarball.AGENT_REQUIRED``): Node 0755, the entry file, manifests
    and licences 0644. The builder keeps the entry file's source mode, 0755,
    and the application starts it through Node, so it is installed as data.
    Every other file keeps the mode it was built with.
    """
    return producer.AGENT_REQUIRED.get(producer.AGENT + row["path"], row["mode"])


class _Plan:
    """Every staged path once: destination -> (source kind, value, mode)."""

    def __init__(self):
        self.entries, self.origins, self._folded = {}, {}, set()
        self.blobs = {}

    def add(self, name, kind, value, mode, origin):
        parts = name.split("/")
        intake._require(
            _CONTROL.search(name) is None and parts[0] in ("bin", "lib", "share")
            and len(parts) > 1
            and all(part not in ("", ".", "..") for part in parts),
            f"staged path is unsafe or outside the staged root: {name!r}")
        intake._require(name.casefold() not in self._folded,
                        f"staged path collides with another: {name!r}")
        self._folded.add(name.casefold())
        self.entries[name] = (kind, value, mode)
        self.origins[name] = origin

    def source(self, source, name, origin):
        self.add(name, "bytes", _source_bytes(source, origin), 0o644,
                 f"source:{origin}")
        self.blobs[name] = (("gitBlob", source.blobs[origin][1]),)

    def finish(self):
        directories = {str(parent).casefold() for name in self.entries
                       for parent in PurePosixPath(name).parents} - {"."}
        clash = sorted(directories & self._folded)
        intake._require(not clash,
                        f"staged path collides with a directory: {clash[:1]}")
        intake._require(len(self.entries) <= 50_000,
                        "staged tree has too many files")


def _source_bytes(candidate, relative, limit=MAX_SOURCE_FILE_BYTES):
    """Read one non-empty file of the admitted tree, verified as it is read."""
    intake._require(relative in candidate.blobs,
                    f"candidate file {relative} is missing")
    raw = package_inputs.read_candidate_file(candidate, relative, limit)
    intake._require(bool(raw), f"candidate file {relative} is empty")
    return raw


def _metainfo(template, binding, release):
    """Render the AppStream metadata from the binding and the run's own date."""
    intake._require(b"@VERSION@" in template and b"@DATE@" in template,
                    "AppStream template lacks its version or date token")
    rendered = (template
                .replace(b"@VERSION@", binding["version"].encode())
                .replace(b"@DATE@", release.created_at[:10].encode()))
    intake._require(re.search(rb"@[A-Z_]+@", rendered) is None,
                    "AppStream template has an unknown token")
    return rendered


def _kit_plan(kind, source, tools):
    """Resolve every kit member's pin or bytes before anything is fetched."""
    if kind == "tar":
        for name, digest in producer.JAMMY_TOOLS.items():
            intake._require(tools.tool(name).executable_sha256 == digest,
                            f"tool lock {name} differs from the lane's "
                            "measured Jammy program")
        return {}
    members = {}
    for name in sorted(KIT[kind]):
        origin, value, mode, limit = KIT[kind][name]
        member = {"origin": origin, "name": value, "mode": mode, "limit": limit}
        if origin == "source":
            member["raw"] = _source_bytes(source, value, limit)
            member["gitBlob"] = source.blobs[value][1]
        else:
            tool = tools.tool(value)
            member["tool"] = tool
            member["sha256"] = tool.executable_sha256 or tool.sha256
            intake._require(tool.executable_path is not None
                            or tool.format == "raw",
                            f"tool {value!r} pins no executable")
        members[name] = member
    recipe = members.get("nfpm.yaml")
    # linux_deb_producer.produce rewrites exactly this prefix.
    intake._require(recipe is None or b"${STAGE}/usr/" in recipe["raw"],
                    "nfpm.yaml does not describe the staged layout")
    intake._require(set(members) == producer.FORMAT_TOOLS[kind],
                    "kit differs from the lane's tool set")
    return members


def _fetch_kit(members, tools, work, opener, image, zstd):
    """Download each pinned tool and take its exact, verified bytes."""
    pinned = [member for member in members.values() if member["origin"] == "tool"]
    if not pinned:
        return
    opener = package_tools.tool_opener() if opener is None else opener
    for member in pinned:
        tool = member["tool"]
        root = package_tools.fetch_tool(tools, tool.name, work, opener,
                                        image=image, zstd=zstd)
        path = (package_tools.tool_executable(tools, tool.name, root)
                if tool.executable_path is not None
                else root / PurePosixPath(urlsplit(tool.url).path).name)
        raw = intake._read_regular(path, member["limit"], f"tool {tool.name}")
        intake._require(intake._sha(raw) == member["sha256"],
                        f"tool {tool.name!r} differs from its pin")
        member["raw"] = raw


def _stage(plan, stage, agent_root, payload, facts):
    """Write the planned tree; return its inventory and each file's origin."""
    _mkdir(stage)
    for name in sorted({str(parent) for name in plan.entries
                        for parent in PurePosixPath(name).parents} - {"."}):
        _mkdir(stage / name)
    try:
        # Reads the payload archive back against the verified facts.
        producer._stage_payload(payload, stage, facts)
    except producer.Refused as error:
        raise Refused(str(error)) from None
    files = {}
    for name in sorted(plan.entries):
        kind, value, mode = plan.entries[name]
        if kind == "payload":
            pin = facts["binaries"][name[len("bin/"):]]
            size, digest = pin["bytes"], pin["sha256"]
            os.chmod(stage / name, mode)
        elif kind == "bytes":
            _write(stage / name, value, mode)
            size, digest = len(value), intake._sha(value)
        else:
            size, digest = _copy(agent_root.joinpath(*value["path"].split("/")),
                                 stage / name, mode)
            intake._require((size, digest) == (value["size"], value["sha256"]),
                            "agent tree differs from its build")
        files[name] = {"size": size, "mode": f"{mode:04o}", "sha256": digest}
    seen = set()
    for current, _, names in os.walk(stage):
        for name in names:
            path = Path(current) / name
            info = path.lstat()
            intake._require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                            "staged tree holds a non-regular file")
            seen.add(path.relative_to(stage).as_posix())
    intake._require(seen == set(files), "staged tree differs from its plan")
    return files, dict(plan.origins)


def _approval(kind, binding, files, members, evidence):
    tarball = kind == "tar"
    return {
        "schemaVersion": 1,
        "kind": ("intcad-client-linux-tarball-approval" if tarball
                 else f"intcad-client-linux-{kind}-approval"),
        "scope": "private-linux-tarball" if tarball else f"private-linux-{kind}",
        "format": KINDS[kind],
        "target": TARGET,
        "binding": binding,
        "evidence": evidence,
        "tools": (dict(producer.JAMMY_TOOLS) if tarball else
                  {name: intake._sha(member["raw"])
                   for name, member in members.items()}),
        "files": files,
    }


def _evidence(kind, release, binding, facts, agent, rows, tools, members,
              files, origins, image, blobs, candidate, local_reference,
              artifact_pins=None):
    """Return the five evidence documents; none holds a path or a clock."""
    def document(name, **fields):
        return {"schemaVersion": 1, "kind": EVIDENCE_KIND, "document": name,
                "format": KINDS[kind], "target": TARGET,
                "bindingSha256": release.binding_sha256,
                "source": _source_identity(binding, candidate), **fields}

    def host(value):
        return None if value is None else {
            "runner": value.label, "imageOS": value.image_os,
            "imageVersion": value.image_version,
            "architecture": value.architecture}

    def outcome(record, *keys):
        result = {"status": record.get("status"),
                  "logSha256": record.get("logSha256")}
        if record.get("reason") is not None:
            result["reason"] = record["reason"]
        detail = record.get("report") or record.get("summary") or {}
        result.update({key: detail.get(key) for key in keys})
        return result

    node = next(row for row in rows if row["path"] == "node")
    if kind == "tar":
        kit = [{"member": name, "origin": "tool-lock", "tool": name,
                "sha256": digest, "use": "the lane's own /usr/bin program",
                **_tool_pin(tools.tool(name))}
               for name, digest in sorted(producer.JAMMY_TOOLS.items())]
    else:
        kit = [{"member": name, "origin": member["origin"],
                "sha256": intake._sha(member["raw"]),
                "bytes": len(member["raw"]), "mode": f"{member['mode']:04o}",
                **({"path": member["name"], "gitBlob": member["gitBlob"]}
                   if member["origin"] == "source"
                   else {"tool": member["name"], **_tool_pin(member["tool"])})}
               for name, member in members.items()]
    platform_fields = {}
    if artifact_pins is not None:
        platform_fields["artifactPins"] = artifact_pins
    return {
        "releasePlatform": document(
            "release-platform", binding=binding, admission=release.admission,
            run={"id": release.run_id, "attempt": release.run_attempt,
                 "workflowSha": release.workflow_sha,
                 "createdAt": release.created_at},
            **platform_fields),
        "clientValidation": document(
            "client-validation", linuxPayload=facts,
            binaries={name: files[name] for name in sorted(producer.BINARIES)},
            checks={"payloadVerifier": "PASS", "payloadReadback": "PASS",
                    "productAcceptance": "NOT_RUN"}),
        "noticeDisposition": document(
            "notice-disposition",
            notices={name: {**files[name], "origin": origins[name],
                            **dict(blobs.get(name, ()))}
                     for name in sorted(files) if name.startswith(DOC)},
            agentNotices={name: files[name] for name in sorted(files)
                          if name.startswith(AGENT + "licenses/")}),
        "agentDisposition": document(
            "agent-disposition", installedAt=AGENT.rstrip("/"),
            agentJsonSha256=agent.agent_json_sha256,
            fileCount=agent.file_count,
            bytes=sum(row["size"] for row in rows),
            inventorySha256=intake._sha(_encode(list(rows))),
            nodeSha256=node["sha256"], lockSha256=tools.sha256,
            installedModeChanges=[
                {"path": row["path"], "built": row["mode"],
                 "installed": _installed_mode(row)}
                for row in rows if _installed_mode(row) != row["mode"]],
            localReference=local_reference,
            **({"localReferenceNotice": LOCAL_REFERENCE_NOTICE}
               if local_reference else {}),
            check=outcome(agent.check, "files", "problemCount", "target"),
            smoke=outcome(agent.smoke, "summary"),
            hostImage=host(agent.host_image)),
        "toolchain": document(
            "toolchain", lockSha256=tools.sha256, hostImage=host(image),
            members=kit),
    }


def _tool_pin(tool):
    return {"version": tool.version, "url": tool.url,
            "archiveSha256": tool.sha256, "archiveBytes": tool.bytes,
            "archiveFormat": tool.format, "runner": tool.runner,
            "executablePath": tool.executable_path}


def _encode(document):
    return (json.dumps(document, sort_keys=True, indent=1) + "\n").encode()


def _new_directory(path):
    intake._require(not path.is_symlink(), "package work directory is a link")
    try:
        path.mkdir(parents=True)
    except FileExistsError:
        raise Refused("package work directory already exists") from None
    except OSError:
        raise Refused("package work directory cannot be created") from None
    os.chmod(path, 0o755)


def _mkdir(path):
    os.mkdir(path)
    os.chmod(path, 0o755)


def _write(path, raw, mode):
    descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(descriptor, "wb") as output:
        output.write(raw)
        os.fchmod(output.fileno(), mode)


def _copy(source, destination, mode):
    """Copy one regular file, returning the size and digest of what was written."""
    digest, size = hashlib.sha256(), 0
    try:
        with producer._regular(source) as stream:
            descriptor = os.open(destination,
                                 os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(descriptor, "wb") as output:
                for block in iter(lambda: stream.read(BLOCK), b""):
                    size += len(block)
                    digest.update(block)
                    output.write(block)
                os.fchmod(output.fileno(), mode)
    except (OSError, producer.Refused):
        raise Refused("agent tree differs from its build") from None
    return size, "sha256:" + digest.hexdigest()


def _fix_times(root):
    for current, directories, names in os.walk(root, topdown=False):
        for name in names + directories:
            os.utime(os.path.join(current, name), (0, 0), follow_symlinks=False)
    os.utime(root, (0, 0))


def _zip(path, members):
    """Write a ZIP whose bytes depend only on the member names, modes and bytes."""
    with ZipFile(path, "x", compression=ZIP_DEFLATED) as archive:
        for name, source, mode in sorted(members):
            info = ZipInfo(name, date_time=ZIP_EPOCH)
            info.create_system = 3
            info.external_attr = (stat.S_IFREG | mode) << 16
            info.compress_type = ZIP_DEFLATED
            info.file_size = source.stat().st_size
            with source.open("rb") as stream, archive.open(info, "w") as output:
                for block in iter(lambda: stream.read(BLOCK), b""):
                    output.write(block)
    os.chmod(path, 0o644)
