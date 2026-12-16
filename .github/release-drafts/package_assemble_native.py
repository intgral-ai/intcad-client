"""Assemble the inputs of the two native package lanes: MSI and DMG.

``package_assemble.assemble("msi" | "dmg", ...)`` calls ``assemble_native``.
It writes what ``native_package_workflow.py`` reads: ``approval.zip``
(artifact ``intcad-<kind>-approval``) with ``approval.json``
(``{format, binding, files, kit, fileIds}``), ``files/<path>`` for every
installed file except the two payload programs, and ``kit/<path>``. The
result is taken in with the lane's own ``extract_materials`` and read back
against the staged tree before it is returned.

MSI (installed below ``Program Files\\Intcad``):

* ``intcad.exe`` and ``intcad-cli.exe`` from the verified Windows payload;
  the Windows agent at ``mastra-agent/``; the six notices the admitted
  ``solidcraft.wxs`` installs (lines 153-168), from the sources and with the
  pins the Linux lanes use (``package_assemble.SOURCE_DOCS``,
  ``PRODUCT_NOTICES``); and ``vc-runtime-accepted.json``, the installer's
  assent record that ``desktop/crates/ui-egui/src/runtime_terms.rs`` reads:
  ``{"receipt":<files[0].sha256 of the agent's vc-runtime-receipt.json>,
  "channel":"msi"}``, compact UTF-8 (``carried_runtime``, lines 51-56, and
  ``record_names``, lines 59-63; the donor's contract is recorded in
  ``desktop/packaging/windows/SOURCE-INTAKE.md`` lines 137-142).
* The kit: the WiX 5.0.2 tool tree (``tools/net6.0/any/`` of the pinned
  ``wix`` package, ``wix.exe`` at its root), the two extension DLLs, the
  admitted ``solidcraft.en-us.wxl``, ``solidcraft.ico`` and
  ``INTCAD-LICENSE.rtf`` (never the page before PR #220), and
  ``package.wxs``: the admitted ``solidcraft.wxs`` with one element replaced.
  Its ``<Files Include="$(var.BinDir)\\mastra-agent\\**" />`` harvest gets
  File IDs only at build time, but the lane needs every ID in advance
  (``fileIds``). So that one line becomes one ``Component`` per agent file,
  with ``Subdirectory`` for its folder (WiX 5 creates the directories and the
  component GUIDs) and a File ID that is ``MastraAgent_`` and the first 32
  hex digits of the SHA-256 of its path in the agent folder: deterministic,
  44 characters, a valid WiX and MSI identifier, checked for collisions with
  each other and with the recipe's literal IDs. Every other byte of the
  recipe is unchanged.

DMG (an ``Intcad.app`` bundle):

* ``Contents/MacOS/Intcad`` and ``intcad-cli`` from the verified macOS
  payload; ``Contents/Info.plist`` rendered from the admitted
  ``Info.plist.in`` with the release version for both tokens, as v0.1.3's
  ``package.sh`` did; ``Contents/PkgInfo`` (``APPL????``);
  ``Contents/Resources/Intcad.icns``; the Linux lanes' notice set in
  ``Contents/Resources/Licenses/``; the macOS agent in
  ``Contents/Resources/mastra-agent/``.
* The kit: Apple's ``hdiutil`` and ``codesign``, taken from the macOS runner.
  The reviewed lock pins no bytes for them, because the hosted image changes
  about weekly: ``package_tools.take_apple_tool`` accepts each by Apple's
  platform signature and the approval binds the lane to the digest found
  (``toolchain.json`` records the check as ``trust``). The lane seals the bundle ad hoc before it builds
  the image (``native_package_readback.seal_app_bundle``), so the approved
  bytes are the bytes before signing. Every file the lane will sign
  (``seal_targets``) must already be Mach-O here.
* v0.1.3 also made the agent folder read-only (``chmod -R a-w``). That is
  not done: the agent writes only below ``MASTRA_APP_DATA_DIR``
  (``desktop/packages/mastra-runtime/agent/main.mjs`` lines 37-58), and the
  lane accepts no mode but 0644 and 0755.

Both: agent files keep their built mode, except the files every lane fixes
(``make_linux_tarball.AGENT_REQUIRED``: the agent's Node 0755, its entry,
manifests and licences 0644); changes are listed in ``agent-disposition.json``.
The agent's Node must be the lock's Node for the target. The refusals of the
Linux lanes hold: the agent must have passed its check, and its smoke unless
this is a local reference assembly; the source must be the admitted tree;
staged paths may not collide, also by case; the agent must be for the lane's
target. The Windows agent must carry the receipt, terms and notice of the
admitted tree and the reviewed ``VCRUNTIME140.dll`` at every place the
receipt names, and its smoke must have proved that the runtime loads from the
agent folder (``package_tools.windows_smoke``).

Output is deterministic, as for the Linux lanes: sorted members, explicit
modes, time 0, the fixed ZIP epoch. ``approval.zip`` is deflated by the
host's zlib, so its bytes are reproducible on one runner image. What the lanes
produce from it is not: WiX gives each MSI a new package code (and, as the
recipe sets none, a new product code) and records the build time in its
summary information; ``hdiutil`` records creation times in the HFS+ volume.
The ad-hoc signatures carry no timestamp (``--timestamp=none``); whether
they are byte-identical across runs has not been measured.
"""

from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import plistlib
import re
import shutil
import stat
from types import MappingProxyType
from typing import Mapping
from xml.etree import ElementTree
from xml.sax.saxutils import quoteattr
from zipfile import BadZipFile, ZipFile

import linux_tarball_workflow as intake
import make_linux_tarball as producer
import native_package_readback as native
import native_package_workflow as lane
import package_assemble as base
import package_inputs
import package_tools


Refused = intake.Refused

KINDS = ("msi", "dmg")
TARGETS = MappingProxyType({"msi": package_tools.WINDOWS_TARGET,
                            "dmg": "aarch64-apple-darwin"})
NODE = MappingProxyType({"msi": "node.exe", "dmg": "node"})
STAGE_MANIFEST_KIND = "intcad-client-dmg-stage-manifest"
STAGE_MANIFEST_NAME = "stage-manifest.json"
MAX_STAGE_MANIFEST_BYTES = 16 * 1024 * 1024
AGENT = lane.AGENT_PREFIXES
STABLE = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+")

# ---- MSI ----
WINDOWS = "desktop/assets/platforms/windows/"
WXS = WINDOWS + "solidcraft.wxs"
VC = "desktop/packaging/windows/"
LICENCE_PAGE = VC + "INTCAD-LICENSE.rtf"
# Pages that may never be shown again: the one before PR #220 summarised the
# runtime terms instead of presenting VC-RUNTIME-TERMS.txt and rendered its
# receipt path wrongly (desktop/packaging/windows/SOURCE-INTAKE.md).
REFUSED_LICENCE_PAGES = MappingProxyType({
    "sha256:879d8aaedecdc173c64bd056982d4a959ab97c41fb1c0176ae91dc32fb4b2b69":
        "the licence page before PR #220 (desktop/SOURCES.tsv)",
})
MSI_KIT_SOURCES = MappingProxyType({
    "solidcraft.en-us.wxl": WINDOWS + "solidcraft.en-us.wxl",
    "solidcraft.ico": "desktop/assets/icons/app/windows/exports/solidcraft.ico",
    "INTCAD-LICENSE.rtf": LICENCE_PAGE,
})
WIX_TOOL_TREE = "tools/net6.0/any/"
WIX_EXTENSIONS = MappingProxyType({
    "WixToolset.UI.wixext.dll": "wixtoolset.ui.wixext",
    "WixToolset.Util.wixext.dll": "wixtoolset.util.wixext",
})
ASSENT = "vc-runtime-accepted.json"
# The notices solidcraft.wxs installs beside the program.
MSI_NOTICES = ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "THIRD-PARTY-LICENSES.txt",
               "ASSISTANT-THIRD-PARTY-NOTICES.txt", "WEB-VIEW-PLATFORM-NOTICES.txt")
# Every File the admitted recipe names itself: File Id -> installed path.
MSI_LITERAL_FILES = MappingProxyType({
    "SolidcraftExe": "intcad.exe", "SolidcraftCliExe": "intcad-cli.exe",
    "LicenseMit": "LICENSE-MIT", "LicenseApache": "LICENSE-APACHE", "Notice": "NOTICE",
    "ThirdParty": "THIRD-PARTY-LICENSES.txt",
    "AssistantNotices": "ASSISTANT-THIRD-PARTY-NOTICES.txt",
    "WebViewNotices": "WEB-VIEW-PLATFORM-NOTICES.txt", "RuntimeAssentFile": ASSENT,
})
WIX_NS = "{http://wixtoolset.org/schemas/v4/wxs}"
AGENT_INCLUDE = "$(var.BinDir)\\mastra-agent\\**"
# Behind HasMastra, which the lane sets to 0 (no mastra/runtime.json is staged).
MASTRA_INCLUDE = "$(var.BinDir)\\mastra\\**"
HARVEST = f'<Files Include="{AGENT_INCLUDE}" />'
FILE_ID_PREFIX = "MastraAgent_"
FILE_ID = re.compile(r"[A-Za-z_][A-Za-z0-9_.]{0,71}")

# ---- DMG ----
APP = "Intcad.app/Contents/"
BUNDLE_ID = "ai.intgral.intcad"
PLIST_TEMPLATE = "desktop/assets/platforms/macos/Info.plist.in"
ICNS = "desktop/assets/icons/app/macos/exports/icon.icns"
LICENCES = APP + "Resources/Licenses/"


@dataclass(frozen=True)
class DmgStage:
    """The measured Linux-side DMG stage and manifest for macOS finalization."""

    kind: str
    root: Path
    stage: Path
    manifest: Path
    manifest_sha256: str
    files: Mapping[str, Mapping[str, object]]
    origins: Mapping[str, str]


@dataclass(frozen=True)
class NativeArtifacts:
    """The assembled inputs of one native package lane."""

    kind: str
    root: Path
    stage: Path
    kit: Path
    approval: Path
    approval_sha256: str
    approval_artifact: str
    archive: Path
    archive_sha256: str
    evidence: Mapping[str, Path]
    inventory: Path
    files: Mapping[str, Mapping[str, object]]
    file_ids: Mapping[str, str]
    kit_files: Mapping[str, Mapping[str, object]]
    file_count: int
    total_bytes: int


def assemble_native(kind, release, agent, tools, work, *, source, opener=None,
                    image=None, local_reference=False):
    """Write one native lane's approval archive, staged tree, kit and evidence.

    Called by ``package_assemble.assemble`` for ``msi`` and ``dmg``, with its
    arguments. ``release``/``agent`` are either the waiting-run
    ``ReleaseInputs``/``AgentBuild`` pair or, for the same-run MSI lane, the
    verified ``NativeInputs``/``AgentInputs`` pair. The same-run DMG lane is
    explicitly split: stage on Linux with ``stage_dmg`` and finalize on macOS
    with ``assemble_dmg`` after verifying the measured stage manifest.
    """
    intake._require(kind in KINDS, f"unknown native package kind {kind!r}")
    intake._require(type(tools) is package_tools.ToolLock, "invalid tool lock")
    same_run = base._arguments(release, agent, work, source)
    context = base._context(release)
    base._require_selected_lane(context, kind)
    if same_run:
        intake._require(type(local_reference) is bool,
                        "local_reference must be True or False")
        intake._require(
            local_reference is False,
            "local_reference is not allowed on the same-run release path")
        intake._require(kind != "dmg",
                        "same-run DMG assembly is split: stage_dmg on the "
                        "Linux control host and assemble_dmg on macOS")
    else:
        base._linux_facts(release, context)
    binding = context.binding
    version = binding["version"]
    intake._require(intake._matches(STABLE, version),
                    "release version is not the stable X.Y.Z the native lanes build")
    agent_build, agent_pins = base._prepare_agent(
        agent, context, lane=kind, local_reference=local_reference)
    candidate = package_inputs.read_candidate(source, release)
    rows = _agent(kind, agent_build, local_reference, tools, candidate)
    payload, payload_sha256, pins = _payload(kind, release)
    # Resolve everything before anything is created or downloaded.
    plan = _plan(kind, context, binding, rows, candidate)
    if image is None:
        image = package_tools.host_image(tools)
    members = _kit_plan(kind, candidate, tools, image)
    if kind == "msi":
        recipe, file_ids = package_wxs(base._source_bytes(candidate, WXS),
                                       [row["path"] for row in rows])
        members["package.wxs"] = {"origin": "generated", "raw": recipe, "mode": 0o644}
    else:
        file_ids = {}

    root = work / kind
    base._new_directory(root)
    stage, kit, evidence = root / "stage", root / "kit", root / "evidence"
    files, origins = _stage(kind, plan, stage, agent_build.root, payload,
                            payload_sha256, pins)
    if kind == "dmg":
        # The lane signs these; codesign would put a signature for anything
        # else into extended attributes, which the lane refuses.
        _lane(native.require_macho, stage, native.seal_targets(files))
    base._check_stage_build_info(context, kind, stage)
    _fetch_kit(kind, members, tools, root / "tools", opener, image)
    return _finish_native(
        kind, root, context, binding, agent_build, rows, tools, image,
        files, origins, plan.blobs, candidate, members, payload, payload_sha256,
        pins, file_ids, local_reference, artifact_pins=agent_pins)


def _finish_native(kind, root, context, binding, agent_build, rows, tools,
                   image, files, origins, blobs, candidate, members, payload,
                   payload_sha256, pins, file_ids, local_reference, *,
                   artifact_pins=None, stage_manifest_sha256=None):
    """Write kit, evidence and approval, then take the result in by lane code."""
    stage, kit, evidence = root / "stage", root / "kit", root / "evidence"
    _require_unique(members, "kit")
    base._mkdir(kit)
    kit_files = {}
    for name in sorted(members):
        member = members[name]
        path = kit / name
        for parent in reversed(PurePosixPath(name).parents[:-1]):
            if not (kit / parent).exists():
                base._mkdir(kit / parent)
        base._write(path, member["raw"], member["mode"])
        kit_files[name] = {"sha256": intake._sha(member["raw"]),
                           "size": len(member["raw"]),
                           "mode": f"{member['mode']:04o}"}
    if kind == "msi":
        intake._require(sorted(file_ids.values()) == sorted(files),
                        "WiX File IDs do not map to the staged files one to one")

    documents = _evidence(
        kind, context, binding, agent_build, rows, tools, image, files,
        origins, blobs, candidate, members, payload_sha256, pins,
        local_reference, artifact_pins=artifact_pins,
        stage_manifest_sha256=stage_manifest_sha256)
    base._mkdir(evidence)
    paths = {}
    for key, name in base.EVIDENCE_FILES.items():
        paths[key] = evidence / name
        base._write(paths[key], base._encode(documents[key]), 0o644)
    inventory = evidence / "inventory.json"
    base._write(inventory, base._encode({
        "schemaVersion": 1, "kind": f"intcad-client-{kind}-package-inventory",
        "format": kind, "target": TARGETS[kind],
        "bindingSha256": context.binding_sha256,
        "source": base._source_identity(binding, candidate),
        "files": {name: {**files[name], "origin": origins[name],
                         **dict(blobs.get(name, ()))}
                  for name in sorted(files)},
        "kit": {name: {**kit_files[name], "origin": _kit_origin(members[name])}
                for name in sorted(kit_files)},
        **({"artifactPins": artifact_pins}
           if artifact_pins is not None else {}),
        **({"stageManifestSha256": stage_manifest_sha256}
           if stage_manifest_sha256 is not None else {}),
    }), 0o644)

    approval = {"format": kind, "binding": binding, "files": files,
                "kit": kit_files, "fileIds": file_ids}
    raw = (json.dumps(approval, sort_keys=True, separators=(",", ":")) + "\n").encode()
    intake._require(len(raw) <= 16 * 1024 * 1024,
                    "native approval exceeds the lane's 16 MiB limit")
    approval_path = root / "approval.json"
    base._write(approval_path, raw, 0o644)
    for written in (kit, evidence):
        base._fix_times(written)
    os.utime(approval_path, (0, 0))
    archive = root / "approval.zip"
    payload_names = set(native.BINARY_LAYOUTS[kind].values())
    base._zip(archive, [("approval.json", approval_path, 0o644)]
              + [(f"files/{name}", stage / name, int(row["mode"], 8))
                 for name, row in files.items() if name not in payload_names]
              + [(f"kit/{name}", kit / name, int(row["mode"], 8))
                 for name, row in kit_files.items()])
    size, archive_sha256 = intake._hash_path(archive)
    intake._require(size <= lane.ZIP_LIMIT,
                    "approval.zip exceeds the native transport limit")
    pin = intake._sha(raw)
    _accept(kind, archive, pin, binding, files, kit_files, file_ids, payload,
            payload_sha256, pins, root / "lane")
    return NativeArtifacts(
        kind=kind, root=root, stage=stage, kit=kit, approval=approval_path,
        approval_sha256=pin, approval_artifact=f"intcad-{kind}-approval",
        archive=archive, archive_sha256=archive_sha256,
        evidence=MappingProxyType(paths), inventory=inventory,
        files=MappingProxyType(files), file_ids=MappingProxyType(file_ids),
        kit_files=MappingProxyType(kit_files), file_count=len(files),
        total_bytes=sum(row["size"] for row in files.values()))


def _prepare_dmg(lane, agent, tools, work, source):
    """Validate the split same-run DMG inputs without acquiring any Apple kit."""
    intake._require(type(tools) is package_tools.ToolLock, "invalid tool lock")
    same_run = base._arguments(lane, agent, work, source)
    intake._require(same_run,
                    "DMG stage assembly needs the verified DMG lane and agent inputs")
    context = base._context(lane)
    base._require_selected_lane(context, "dmg")
    binding = context.binding
    intake._require(intake._matches(STABLE, binding["version"]),
                    "release version is not the stable X.Y.Z the native lanes build")
    agent_build, agent_pins = base._prepare_agent(
        agent, context, lane="dmg", local_reference=False)
    candidate = package_inputs.read_candidate(source, lane)
    rows = _agent("dmg", agent_build, False, tools, candidate)
    payload, payload_sha256, pins = _payload("dmg", lane)
    plan = _plan("dmg", context, binding, rows, candidate)
    return (context, binding, agent_build, agent_pins, candidate, rows,
            payload, payload_sha256, pins, plan, agent)


def _stage_manifest_document(context, lane, agent_inputs, tools, candidate,
                             rows, files):
    binding = context.binding
    shared = context.shared
    return {
        "schemaVersion": 1,
        "kind": STAGE_MANIFEST_KIND,
        "format": "dmg",
        "target": TARGETS["dmg"],
        "binding": binding,
        "bindingSha256": context.binding_sha256,
        "admission": context.admission,
        "admissionArtifact": base._pin_dict(
            shared.admission_artifact, label="admission artifact pin"),
        "run": {"id": context.run_id, "attempt": context.run_attempt,
                "workflowSha": context.workflow_sha,
                "createdAt": context.created_at},
        "sourceDateEpoch": context.source_date_epoch,
        "source": {"revision": binding["sourceRevision"], "tree": candidate.tree},
        "payload": base._pin_dict(lane.payload_artifact,
                                  label="payload artifact pin"),
        "receipt": base._pin_dict(lane.receipt, label="receipt artifact pin"),
        "agent": {
            "lane": agent_inputs.lane, "platform": agent_inputs.platform,
            "target": agent_inputs.target,
            "tree": base._pin_dict(agent_inputs.tree_artifact,
                                   label="agent tree artifact pin"),
            "smoke": base._pin_dict(agent_inputs.smoke_artifact,
                                    label="agent smoke artifact pin"),
            "treeSha256": agent_inputs.tree_sha256,
            "recordSha256": agent_inputs.record_sha256,
            "smokeSha256": agent_inputs.smoke_sha256,
            "agentJsonSha256": agent_inputs.agent.agent_json_sha256,
            "inventorySha256": intake._sha(base._encode(list(rows))),
            "toolLockSha256": tools.sha256,
        },
        "files": {name: {"sha256": row["sha256"], "size": row["size"],
                         "mode": row["mode"]}
                  for name, row in sorted(files.items())},
    }


def stage_dmg(lane, agent, tools, work, *, source):
    """Stage the DMG payload on Linux and write its measured stage manifest.

    Apple's ``hdiutil`` and ``codesign`` are not planned, fetched or named
    here: this runs in the Linux ``inputs_macos`` control job. The result
    carries only the freshly staged tree and its manifest; the final approval
    is produced by ``assemble_dmg`` on the macOS host.
    """
    (context, binding, agent_build, agent_pins, candidate, rows, payload,
     payload_sha256, pins, plan, agent_inputs) = _prepare_dmg(
         lane, agent, tools, work, source)
    root = work / "dmg"
    base._new_directory(root)
    stage = root / "stage"
    files, origins = _stage("dmg", plan, stage, agent_build.root, payload,
                            payload_sha256, pins)
    _lane(native.verify_installer_tree, stage, files)
    _lane(native.require_macho, stage, native.seal_targets(files))
    base._check_stage_build_info(context, "dmg", stage)
    raw = base._encode(_stage_manifest_document(
        context, lane, agent_inputs, tools, candidate, rows, files))
    intake._require(len(raw) <= MAX_STAGE_MANIFEST_BYTES,
                    "DMG stage manifest exceeds its size limit")
    manifest = root / STAGE_MANIFEST_NAME
    base._write(manifest, raw, 0o644)
    os.utime(manifest, (0, 0))
    return DmgStage(
        kind="dmg", root=root, stage=stage, manifest=manifest,
        manifest_sha256=intake._sha(raw),
        files=MappingProxyType(files), origins=MappingProxyType(origins))


def assemble_dmg(manifest, lane, agent, tools, work, *, source, opener=None,
                 image=None):
    """Verify the Linux stage manifest and emit the final DMG approval on macOS.

    The stage is reconstructed freshly from the verified DMG lane, agent and
    candidate; its measured manifest must byte-equal the supplied Linux
    manifest. Only after that check does this acquire the real Apple
    ``hdiutil`` and ``codesign`` through the pinned authorizer for the macOS
    runner image, bind their measured digests into the final approval and
    toolchain evidence, and retain the lane's seal/readback intake.
    """
    intake._require(type(tools) is package_tools.ToolLock, "invalid tool lock")
    intake._require(isinstance(manifest, Path) and manifest.is_absolute(),
                    "DMG stage manifest path must be absolute")
    (context, binding, agent_build, agent_pins, candidate, rows, payload,
     payload_sha256, pins, plan, agent_inputs) = _prepare_dmg(
         lane, agent, tools, work, source)
    try:
        known = intake._read_regular(manifest, MAX_STAGE_MANIFEST_BYTES,
                                     "DMG stage manifest")
    except FileNotFoundError:
        raise Refused("DMG stage manifest is missing") from None
    root = work / "dmg"
    base._new_directory(root)
    stage = root / "stage"
    files, origins = _stage("dmg", plan, stage, agent_build.root, payload,
                            payload_sha256, pins)
    _lane(native.verify_installer_tree, stage, files)
    _lane(native.require_macho, stage, native.seal_targets(files))
    base._check_stage_build_info(context, "dmg", stage)
    expected = base._encode(_stage_manifest_document(
        context, lane, agent_inputs, tools, candidate, rows, files))
    intake._require(known == expected,
                    "DMG stage manifest differs from the freshly reconstructed "
                    "stage")
    # Only now may the real macOS-host Apple tools be planned and acquired.
    if image is None:
        image = package_tools.host_image(tools)
    members = _kit_plan("dmg", candidate, tools, image)
    _fetch_kit("dmg", members, tools, root / "tools", opener, image)
    return _finish_native(
        "dmg", root, context, binding, agent_build, rows, tools, image,
        files, origins, plan.blobs, candidate, members, payload, payload_sha256,
        pins, {}, False, artifact_pins=agent_pins,
        stage_manifest_sha256=intake._sha(known))


def _lane(call, *args, **kwargs):
    """Run lane code; its own refusals become this module's."""
    try:
        return call(*args, **kwargs)
    except producer.Refused as error:
        raise Refused(str(error)) from None


def _required(kind):
    """The agent files every lane fixes, as paths in the agent folder -> mode."""
    rows = {name[len(base.AGENT):]: mode for name, mode in producer.AGENT_REQUIRED.items()}
    rows[NODE[kind]] = rows.pop("node")
    return rows


def _agent(kind, agent, local_reference, tools, candidate):
    """Return the inventory rows of a checked agent of the lane's target."""
    target = TARGETS[kind]
    rows = base._agent(agent, local_reference, target=target, required=set(_required(kind)),
                       executable="node" if kind == "dmg" else None)
    by_path = {row["path"]: row for row in rows}
    intake._require(by_path[NODE[kind]]["sha256"]
                    == tools.tool(package_tools.TARGETS[target][0]).executable_sha256,
                    "agent Node program differs from the lock's Node for "
                    f"{target}")
    if kind == "msi":
        smoke = agent.smoke if type(agent.smoke) is dict else {}
        runtime = smoke.get("vcRuntime")
        intake._require(
            smoke.get("status") != "PASS"
            or (type(runtime) is dict and runtime.get("status") == "PASS"),
            "the Windows smoke did not prove that VCRUNTIME140.dll loads from the agent "
            "folder (package_tools.windows_smoke)")
        _vc_runtime(by_path, tools, candidate)
    return rows


def _vc_runtime(by_path, tools, candidate):
    """Require the Windows agent to carry the admitted runtime materials."""
    raw = base._source_bytes(candidate, VC + "vc-runtime-files.json")
    for name, origin, label in (
            ("vc-runtime-receipt.json", "vc-runtime-files.json", "receipt"),
            ("VC-RUNTIME-TERMS.txt", "VC-RUNTIME-TERMS.txt", "terms"),
            ("licenses/VC-RUNTIME-NOTICE.txt", "VC-RUNTIME-NOTICE.txt", "notice")):
        expected = raw if label == "receipt" else base._source_bytes(candidate, VC + origin)
        intake._require(by_path.get(name, {}).get("sha256") == intake._sha(expected),
                        f"the agent's Visual C++ runtime {label} ({name}) is not the "
                        "admitted tree's")
    receipt = intake._json(raw, "Visual C++ runtime receipt")
    files = receipt.get("files") if type(receipt) is dict else None
    intake._require(type(files) is list and bool(files) and all(
        type(file) is dict and type(file.get("name")) is str
        and intake._matches(re.compile(r"[0-9a-f]{64}"), file.get("sha256"))
        and type(file.get("targets")) is list and bool(file["targets"])
        for file in files), "invalid Visual C++ runtime receipt")
    for file in files:
        tool = tools.tool(file["name"].lower())
        digest, size = package_tools._runtime_pin(tool)
        intake._require(digest == "sha256:" + file["sha256"]
                        and tool.version == file.get("version"),
                        "tool lock and the Visual C++ runtime receipt name different "
                        f"{file['name']} bytes")
        for target in file["targets"]:
            within = target.removeprefix(package_tools.VC_PREFIX)
            row = by_path.get(within, {})
            intake._require(row.get("sha256") == digest and size in (None, row.get("size")),
                            f"{file['name']} at {within} is missing or not the reviewed "
                            "bytes")


def _payload(kind, release):
    """Return the native payload archive, its measured digest and binary pins."""
    if type(release) is package_inputs.NativeInputs:
        intake._require(release.kind == kind,
                        "native payload lane does not match the requested package")
        path, pins = release.payload, release.facts
        intake._require(
            isinstance(path, Path) and path.is_absolute()
            and type(pins) is dict
            and set(pins) == set(native.BINARY_LAYOUTS[kind])
            and all(type(pin) is dict and set(pin) == {"sha256", "bytes"}
                    and intake._matches(intake.SHA, pin["sha256"])
                    and type(pin["bytes"]) is int and pin["bytes"] > 0
                    for pin in pins.values()),
            f"release has no verified native payload for {kind}")
        base._verify_artifact_file(path, release.payload_artifact,
                                   "native payload")
        return path, release.payload_artifact.digest, pins
    payloads, facts = release.native_payloads, release.native_facts
    path = payloads.get(kind) if type(payloads) is dict else None
    pins = facts.get(kind) if type(facts) is dict else None
    intake._require(isinstance(path, Path) and type(pins) is dict
                    and set(pins) == set(native.BINARY_LAYOUTS[kind])
                    and all(type(pin) is dict and set(pin) == {"sha256", "bytes"}
                            for pin in pins.values()),
                    f"release has no verified native payload for {kind}")
    try:
        return path, intake._hash_path(path)[1], pins
    except (OSError, Refused):
        raise Refused(f"native payload for {kind} is unreadable") from None


class _Plan:
    """Every staged path once: destination -> (source kind, value, mode)."""

    def __init__(self, kind):
        self.kind, self.entries, self.origins, self.blobs = kind, {}, {}, {}
        self._folded = set()

    def add(self, name, kind, value, mode, origin):
        relaxed = name.startswith(AGENT[self.kind])
        parts = name.split("/")
        intake._require(
            (lane.AGENT_NAME if relaxed else lane.NAME).fullmatch(name) is not None
            and all(part not in ("", ".", "..") and not part.endswith((" ", "."))
                    and package_tools._RESERVED.fullmatch(part) is None for part in parts)
            and (self.kind == "msi" or name.startswith(APP)),
            f"staged path is unsafe or outside the package: {name!r}")
        intake._require(name.casefold() not in self._folded,
                        f"staged path collides with another: {name!r}")
        self._folded.add(name.casefold())
        self.entries[name] = (kind, value, mode)
        self.origins[name] = origin

    def source(self, candidate, name, origin):
        self.add(name, "bytes", base._source_bytes(candidate, origin), 0o644,
                 f"source:{origin}")
        self.blobs[name] = (("gitBlob", candidate.blobs[origin][1]),)

    def finish(self):
        directories = {str(parent).casefold() for name in self.entries
                       for parent in PurePosixPath(name).parents} - {"."}
        clash = sorted(directories & self._folded)
        intake._require(not clash, f"staged path collides with a directory: {clash[:1]}")
        intake._require(len(self.entries) <= 50_000, "staged tree has too many files")


def _plan(kind, release, binding, rows, candidate):
    """Plan every staged path of the lane; nothing is created."""
    plan = _Plan(kind)
    for name, path in native.BINARY_LAYOUTS[kind].items():
        plan.add(path, "payload", name, 0o755, f"payload:{name}")
    required = _required(kind)
    for row in rows:
        plan.add(AGENT[kind] + row["path"], "agent", row,
                 int(required.get(row["path"], row["mode"]), 8), f"agent:{row['path']}")
    notices = MSI_NOTICES if kind == "msi" else tuple(base.SOURCE_DOCS)
    folder = "" if kind == "msi" else LICENCES
    for name in notices:
        origin = base.SOURCE_DOCS[name]
        plan.source(candidate, folder + name, origin)
        intake._require(
            name not in base.PRODUCT_NOTICES
            or intake._sha(plan.entries[folder + name][1]) == base.PRODUCT_NOTICES[name],
            f"candidate file {origin} is not the reviewed product notice")
    if kind == "msi":
        receipt = intake._json(base._source_bytes(candidate, VC + "vc-runtime-files.json"),
                               "Visual C++ runtime receipt")
        plan.add(ASSENT, "bytes", assent_record(receipt), 0o644,
                 "generated:runtime-assent")
    else:
        for name, origin in base.AGENT_DOCS.items():
            row = next(row for row in rows if row["path"] == origin)
            plan.add(LICENCES + name, "agent", row, 0o644, f"agent:{origin}")
        plan.add(APP + "Info.plist", "bytes",
                 render_info_plist(base._source_bytes(candidate, PLIST_TEMPLATE),
                                   binding["version"]), 0o644,
                 f"rendered:{PLIST_TEMPLATE}")
        plan.blobs[APP + "Info.plist"] = (("templateGitBlob",
                                           candidate.blobs[PLIST_TEMPLATE][1]),)
        plan.add(APP + "PkgInfo", "bytes", b"APPL????", 0o644, "generated:PkgInfo")
        plan.source(candidate, APP + "Resources/Intcad.icns", ICNS)
    plan.finish()
    return plan


def assent_record(receipt):
    """The installer's assent record for the runtime build a receipt names.

    ``runtime_terms.rs`` takes the build from ``files[0].sha256`` of the
    agent's receipt, lowercased, and accepts a record whose ``receipt`` is
    that value. The donor runner wrote it compact, UTF-8 without BOM.
    """
    digest = receipt["files"][0]["sha256"].lower()
    return json.dumps({"receipt": digest, "channel": "msi"},
                      separators=(",", ":")).encode()


def render_info_plist(template, version):
    """Render Info.plist as v0.1.3's package.sh did, then check the bundle identity."""
    intake._require(b"@VERSION@" in template and b"@SHORT_VERSION@" in template,
                    "Info.plist template lacks its version tokens")
    rendered = (template.replace(b"@VERSION@", version.encode())
                .replace(b"@SHORT_VERSION@", version.encode()))
    intake._require(re.search(rb"@[A-Z_]+@", rendered) is None,
                    "Info.plist template has an unknown token")
    try:
        info = plistlib.loads(rendered)
    except Exception:  # plistlib raises several unrelated classes.
        raise Refused("Info.plist is not a property list") from None
    intake._require(
        type(info) is dict
        and info.get("CFBundleExecutable") == "Intcad"
        and info.get("CFBundleIdentifier") == BUNDLE_ID
        and info.get("CFBundleIconFile") == "Intcad"
        and info.get("CFBundlePackageType") == "APPL"
        and info.get("CFBundleSignature") == "????"
        and info.get("CFBundleShortVersionString") == version
        and info.get("CFBundleVersion") == version
        and "CFBundleIconName" not in info
        and type(info.get("LSMinimumSystemVersion")) is str,
        "Info.plist does not describe the Intcad bundle of this release")
    return rendered


def _parse_wxs(raw):
    intake._require(b"<!DOCTYPE" not in raw and b"<!ENTITY" not in raw,
                    "the admitted WiX recipe declares a document type")
    try:
        return ElementTree.fromstring(raw)
    except ElementTree.ParseError:
        raise Refused("the admitted WiX recipe is not well-formed XML") from None


def _literal_files(root):
    """File Id -> installed path for every File the recipe names itself."""
    parents = {child: parent for parent in root.iter() for child in parent}
    found = {}
    for item in root.iter(f"{WIX_NS}File"):
        component = parents.get(item)
        group = parents.get(component)
        source = item.get("Source") or ""
        intake._require(
            component is not None and component.tag == f"{WIX_NS}Component"
            and group is not None and group.tag == f"{WIX_NS}ComponentGroup"
            and group.get("Directory") == "INSTALLFOLDER"
            and component.get("Directory") is None and component.get("Subdirectory") is None
            and item.get("Name") is None and item.get("Id") not in found,
            "the admitted WiX recipe installs a file outside the install folder")
        if source == "$(var.AssentPath)":
            found[item.get("Id")] = ASSENT
            continue
        rest = source.removeprefix("$(var.BinDir)\\")
        intake._require(rest != source and rest and "\\" not in rest and "$" not in rest,
                        "the admitted WiX recipe takes a file from outside the stage")
        found[item.get("Id")] = rest
    return found


def _file_id(path):
    return FILE_ID_PREFIX + hashlib.sha256(path.encode("utf-8")).hexdigest()[:32]


def package_wxs(template, agent_paths):
    """Return the lane's ``package.wxs`` and its File ID -> installed path map.

    ``template`` is the admitted ``solidcraft.wxs``; ``agent_paths`` are the
    agent's files, relative to its folder. The one agent harvest line is
    replaced by one ``Component`` per file; everything else is unchanged.
    """
    root = _parse_wxs(template)
    try:
        text = template.decode("utf-8")
    except UnicodeDecodeError:
        raise Refused("the admitted WiX recipe is not UTF-8") from None
    harvests = sorted(element.get("Include") or "" for element in root.iter(f"{WIX_NS}Files"))
    intake._require(harvests == sorted([AGENT_INCLUDE, MASTRA_INCLUDE])
                    and text.count(HARVEST) == 1,
                    "the admitted WiX recipe does not harvest exactly the mastra-agent "
                    "folder (and mastra behind HasMastra)")
    literal = _literal_files(root)
    intake._require(literal == dict(MSI_LITERAL_FILES),
                    "the admitted WiX recipe installs other files than the lane expects: "
                    f"{sorted(set(literal.items()) ^ set(MSI_LITERAL_FILES.items()))}")
    paths = list(agent_paths)
    intake._require(bool(paths) and len(set(paths)) == len(paths),
                    "agent paths are empty or repeated")
    at = text.index(HARVEST)
    start = text.rfind("\n", 0, at) + 1
    indent, after = text[start:at], text[at + len(HARVEST):at + len(HARVEST) + 1]
    intake._require(indent.strip() == "" and after in ("\n", "\r"),
                    "the mastra-agent harvest is not on a line of its own")
    newline = "\r\n" if after == "\r" else "\n"
    ids = {identity: path for identity, path in literal.items()}
    folded = {identity.casefold() for identity in ids}
    lines = []
    for path in sorted(paths):
        intake._require(type(path) is str and "\\" not in path and "$(" not in path
                        and "!(" not in path,
                        f"agent path {path!r} would be read as a WiX variable")
        identity = _file_id(path)
        intake._require(FILE_ID.fullmatch(identity) is not None
                        and identity.casefold() not in folded,
                        f"WiX File IDs collide: {identity} for {path!r}")
        folded.add(identity.casefold())
        ids[identity] = AGENT["msi"] + path
        parts = path.split("/")
        folder = "\\".join(parts[:-1])
        source = "$(var.BinDir)\\mastra-agent\\" + "\\".join(parts)
        lines.append(f'{indent}<Component Id="{identity}"'
                     + (f" Subdirectory={quoteattr(folder)}" if folder else "")
                     + f'><File Id="{identity}" Source={quoteattr(source)} KeyPath="yes" />'
                     "</Component>")
    generated = (text[:start] + newline.join(lines) + text[at + len(HARVEST):]).encode()
    # The result must still be the recipe, with exactly these Files.
    files = {item.get("Id") for item in _parse_wxs(generated).iter(f"{WIX_NS}File")}
    intake._require(files == set(ids), "generated WiX recipe lost a File")
    return generated, ids


def _kit_plan(kind, candidate, tools, image):
    """Resolve every kit member's pin or bytes before anything is fetched."""
    members = {}
    if kind == "dmg":
        for name in sorted(lane.DMG_KIT):
            tool = tools.tool(name)
            intake._require(tool.origin is not None,
                            f"tool {name!r} is not a program of the runner image")
            if tool.origin["kind"] == package_tools.APPLE_PLATFORM:
                intake._require(type(image) is package_tools.HostImage
                                and image.label == tool.runner,
                                f"tool {name!r} is trusted only on runner "
                                f"{tool.runner!r}, not this host")
            else:
                package_tools._require_image(tool, image)
            members[name] = {"origin": "system", "tool": tool, "mode": 0o755}
        return members
    for name, origin in MSI_KIT_SOURCES.items():
        raw = base._source_bytes(candidate, origin)
        members[name] = {"origin": "source", "path": origin, "raw": raw, "mode": 0o644,
                         "gitBlob": candidate.blobs[origin][1]}
    page = members["INTCAD-LICENSE.rtf"]["raw"]
    digest = intake._sha(page)
    intake._require(digest not in REFUSED_LICENCE_PAGES,
                    f"licence page {LICENCE_PAGE} is refused: "
                    f"{REFUSED_LICENCE_PAGES.get(digest)}")
    intake._require(page.startswith(b"{\\rtf1"), f"licence page {LICENCE_PAGE} is not RTF")
    for name in ("wix", *WIX_EXTENSIONS.values()):
        tool = tools.tool(name)
        intake._require(tool.origin is None and tool.format == "zip",
                        f"tool {name!r} is not the pinned NuGet package")
    return members


def _fetch_kit(kind, members, tools, work, opener, image):
    """Take the pinned tools into the kit members."""
    if kind == "dmg":
        for name, member in members.items():
            if member["tool"].origin["kind"] == package_tools.APPLE_PLATFORM:
                taken = package_tools.take_apple_tool(tools, name, work, image=image)
                member["raw"] = intake._read_regular(
                    taken.program, package_tools.MAX_TOOL_BYTES, f"tool {name}")
                intake._require(intake._sha(member["raw"]) == taken.sha256,
                                f"tool {name!r} changed after it was verified")
                member["trust"] = dict(taken.evidence)
                continue
            root = package_tools.take_system_tool(tools, name, work, image=image)
            path = root / PurePosixPath(member["tool"].origin["path"]).name
            member["raw"] = intake._read_regular(path, package_tools.MAX_TOOL_BYTES,
                                                 f"tool {name}")
            intake._require(intake._sha(member["raw"]) == member["tool"].sha256,
                            f"tool {name!r} differs from its pin")
        return
    opener = package_tools.tool_opener() if opener is None else opener
    for name in ("wix", *WIX_EXTENSIONS.values()):
        root = package_tools.fetch_tool(tools, name, work, opener, image=image)
        tool = tools.tool(name)
        if name == "wix":
            tree = root.joinpath(*WIX_TOOL_TREE.rstrip("/").split("/"))
            intake._require((tree / "wix.exe").is_file(), "the WiX package has no wix.exe")
            for path in sorted(tree.rglob("*")):
                if path.is_dir():
                    continue
                intake._require(path.is_file() and not path.is_symlink(),
                                "the WiX package holds a link")
                relative = path.relative_to(tree).as_posix()
                members[relative] = {"origin": "tool", "tool": tool,
                                     "member": WIX_TOOL_TREE + relative,
                                     "raw": path.read_bytes(),
                                     "mode": 0o755 if relative == "wix.exe" else 0o644}
            continue
        target = next(key for key, value in WIX_EXTENSIONS.items() if value == name)
        path = root / "wixext5" / target
        intake._require(path.is_file() and not path.is_symlink(),
                        f"the {name} package has no wixext5/{target}")
        members[target] = {"origin": "tool", "tool": tool, "member": f"wixext5/{target}",
                           "raw": path.read_bytes(), "mode": 0o644}


def _require_unique(members, label):
    folded = {}
    for name in members:
        intake._require(lane.NAME.fullmatch(name) is not None,
                        f"{label} member has an unsafe name: {name!r}")
        intake._require(name.casefold() not in folded,
                        f"{label} members collide: {name!r} and {folded.get(name.casefold())!r}")
        folded[name.casefold()] = name
    directories = {str(parent).casefold() for name in members
                   for parent in PurePosixPath(name).parents} - {"."}
    intake._require(not directories & set(folded), f"{label} member collides with a folder")


def _stage(kind, plan, stage, agent_root, payload, payload_sha256, pins):
    """Write the planned tree; return its inventory and each file's origin."""
    base._mkdir(stage)
    for name in sorted({str(parent) for name in plan.entries
                        for parent in PurePosixPath(name).parents} - {"."}):
        base._mkdir(stage / name)
    try:
        native.stage_native_payload(kind, payload, payload_sha256, pins, stage)
    except producer.Refused as error:
        raise Refused(f"native payload does not match the release's facts: {error}") from None
    files = {}
    for name in sorted(plan.entries):
        source, value, mode = plan.entries[name]
        if source == "payload":
            pin = pins[value]
            size, digest = pin["bytes"], pin["sha256"]
            os.chmod(stage / name, mode)
        elif source == "bytes":
            base._write(stage / name, value, mode)
            size, digest = len(value), intake._sha(value)
        else:
            size, digest = base._copy(agent_root.joinpath(*value["path"].split("/")),
                                      stage / name, mode)
            intake._require((size, digest) == (value["size"], value["sha256"]),
                            "agent tree differs from its build")
        files[name] = {"sha256": digest, "size": size, "mode": f"{mode:04o}"}
    seen = set()
    for current, _, names in os.walk(stage):
        for name in names:
            path = Path(current) / name
            info = path.lstat()
            intake._require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                            "staged tree holds a non-regular file")
            seen.add(path.relative_to(stage).as_posix())
    intake._require(seen == set(files), "staged tree differs from its plan")
    base._fix_times(stage)
    return files, dict(plan.origins)


def _accept(kind, archive, pin, binding, files, kit_files, file_ids, payload,
            payload_sha256, pins, work):
    """The lane's own intake of exactly what was written, then a full readback."""
    stage, kit = work / "stage", work / "kit"
    base._new_directory(work)
    try:
        stage.mkdir()
        kit.mkdir()
        approval = _lane(lane.extract_materials, archive, pin, binding, kind, stage, kit)
        _lane(native.stage_native_payload, kind, payload, payload_sha256, pins, stage)
        _lane(native.verify_installer_tree, stage, approval["files"])
        _lane(native.verify_installer_tree, kit, approval["kit"])
    except (BadZipFile, KeyError, OSError):
        raise Refused("the lane cannot take the assembled approval in") from None
    finally:
        shutil.rmtree(work, ignore_errors=True)
    intake._require((approval["files"], approval["kit"], approval["fileIds"])
                    == (files, kit_files, file_ids),
                    "the lane read another approval than the one written")
    if kind == "msi":
        intake._require({"wix.exe", "package.wxs"} | native.MSI_RECIPE_INPUTS <= set(kit_files)
                        and ASSENT in files and AGENT["msi"] + "agent.json" in files,
                        "the MSI kit lacks what produce_msi runs")
    else:
        intake._require(set(kit_files) == lane.DMG_KIT and not file_ids,
                        "the DMG kit is not exactly hdiutil and codesign")


def _kit_origin(member):
    if member["origin"] == "source":
        return f"source:{member['path']}"
    if member["origin"] == "generated":
        return "generated:package.wxs"
    if member["origin"] == "system":
        return f"tool:{member['tool'].name}:{member['tool'].origin['path']}"
    return f"tool:{member['tool'].name}:{member['member']}"


def _evidence(kind, release, binding, agent, rows, tools, image, files, origins, blobs,
              candidate, members, payload_sha256, pins, local_reference, *,
              artifact_pins=None, stage_manifest_sha256=None):
    """Return the five evidence documents; none holds a path or a clock."""
    target = TARGETS[kind]

    def document(name, **fields):
        return {"schemaVersion": 1, "kind": base.EVIDENCE_KIND, "document": name,
                "format": kind, "target": target,
                "bindingSha256": release.binding_sha256,
                "source": base._source_identity(binding, candidate), **fields}

    def host(value):
        return None if value is None else {
            "runner": value.label, "imageOS": value.image_os,
            "imageVersion": value.image_version, "architecture": value.architecture}

    def outcome(record, *keys):
        record = record if type(record) is dict else {}
        result = {"status": record.get("status"), "logSha256": record.get("logSha256")}
        if record.get("reason") is not None:
            result["reason"] = record["reason"]
        detail = record.get("report") or record.get("summary") or {}
        result.update({key: detail.get(key) for key in keys})
        runtime = record.get("vcRuntime")
        if type(runtime) is dict:
            result["vcRuntime"] = {key: runtime.get(key) for key in (
                "status", "loaded", "sha256", "logSha256")}
        return result

    required = _required(kind)
    node = next(row for row in rows if row["path"] == NODE[kind])
    prefix = AGENT[kind]
    notice_names = [name for name in files if origins[name].startswith("source:")
                    and (kind == "msi" or name.startswith(LICENCES))]
    notices = {"notices": {name: {**files[name], "origin": origins[name],
                                  **dict(blobs.get(name, ()))} for name in sorted(notice_names)},
               "agentNotices": {name: files[name] for name in sorted(files)
                                if name.startswith(prefix + "licenses/")}}
    validation = {}
    agent_extra = {}
    if kind == "msi":
        page = members["INTCAD-LICENSE.rtf"]
        notices["licencePage"] = {"path": LICENCE_PAGE, "sha256": intake._sha(page["raw"]),
                                  "gitBlob": page["gitBlob"],
                                  "refused": sorted(REFUSED_LICENCE_PAGES)}
        notices["runtimeAssent"] = {
            "path": ASSENT, **files[ASSENT],
            "contract": "desktop/crates/ui-egui/src/runtime_terms.rs (carried_runtime, "
                        "record_names)"}
        recipe = members["package.wxs"]["raw"]
        validation["wixRecipe"] = {
            "template": WXS, "templateGitBlob": candidate.blobs[WXS][1],
            "packageWxsSha256": intake._sha(recipe), "replacedElement": HARVEST,
            "components": len(rows),
            "fileIdRule": "MastraAgent_ + the first 32 hex digits of the SHA-256 of the "
                          "file's path in mastra-agent/"}
    else:
        validation["infoPlist"] = {"template": PLIST_TEMPLATE,
                                   "templateGitBlob": candidate.blobs[PLIST_TEMPLATE][1],
                                   "version": binding["version"],
                                   "sha256": files[APP + "Info.plist"]["sha256"]}
        agent_extra["sealing"] = {
            "signedInTheLane": [name for name, _ in native.seal_plan(files)],
            "note": "the DMG lane seals the bundle ad hoc as v0.1.3 did; the approval "
                    "pins the bytes before signing and the lane records the inventory "
                    "after it (sealed-inventory.json)"}
    if stage_manifest_sha256 is not None:
        validation["stageManifestSha256"] = stage_manifest_sha256
    kit_rows = []
    for name in sorted(members):
        member = members[name]
        row = {"member": name, "sha256": intake._sha(member["raw"]),
               "bytes": len(member["raw"]), "mode": f"{member['mode']:04o}",
               "origin": _kit_origin(member)}
        if member["origin"] == "source":
            row["gitBlob"] = member["gitBlob"]
        elif member["origin"] in ("tool", "system"):
            row.update(base._tool_pin(member["tool"]))
            if "trust" in member:
                row["trust"] = member["trust"]
        kit_rows.append(row)
    platform_fields = {}
    toolchain_fields = {}
    if artifact_pins is not None:
        platform_fields["artifactPins"] = artifact_pins
        toolchain_fields["artifactPins"] = artifact_pins
    return {
        "releasePlatform": document(
            "release-platform", binding=binding, admission=release.admission,
            run={"id": release.run_id, "attempt": release.run_attempt,
                 "workflowSha": release.workflow_sha, "createdAt": release.created_at},
            **platform_fields),
        "clientValidation": document(
            "client-validation",
            nativePayload={"archiveSha256": payload_sha256, "binaries": pins},
            binaries={path: files[path] for path in sorted(
                native.BINARY_LAYOUTS[kind].values())},
            checks={"payloadReadback": "PASS", "laneIntake": "PASS",
                    "installerBuild": "NOT_RUN", "productAcceptance": "NOT_RUN"},
            **validation),
        "noticeDisposition": document("notice-disposition", **notices),
        "agentDisposition": document(
            "agent-disposition", installedAt=prefix.rstrip("/"),
            agentJsonSha256=agent.agent_json_sha256, fileCount=agent.file_count,
            bytes=sum(row["size"] for row in rows),
            inventorySha256=intake._sha(base._encode(list(rows))),
            nodeSha256=node["sha256"], lockSha256=tools.sha256,
            installedModeChanges=[
                {"path": row["path"], "built": row["mode"],
                 "installed": required.get(row["path"], row["mode"])}
                for row in rows if required.get(row["path"], row["mode"]) != row["mode"]],
            localReference=local_reference,
            **({"localReferenceNotice": base.LOCAL_REFERENCE_NOTICE}
               if local_reference else {}),
            check=outcome(agent.check, "files", "problemCount", "target"),
            smoke=outcome(agent.smoke, "summary"), hostImage=host(agent.host_image),
            **agent_extra),
        "toolchain": document("toolchain", lockSha256=tools.sha256, hostImage=host(image),
                              members=kit_rows, **toolchain_fields),
    }
