"""Assemble the inputs of the two Linux fan-out lanes: Arch and Flatpak.

Both lanes repackage the release's own Linux tarball (``linux_tar_formats.py``):
they install the tarball the tar lane produced and uploaded, and build from
that tree. So they need no staged files of their own. Each needs one small
document, ``approval.json``, that names the release binding, the tarball's
SHA-256 and the lane's tools, and beside it the tools themselves:

* Arch: the pinned ``zstd``; the document lists the package dependencies.
* Flatpak: the pinned ``flatpak`` and ``ostree`` and the ``metadata`` file
  written here; the document carries the digest of ``runtime-abi.json``.

The tarball does not exist when the inputs are assembled, so its digest is
predicted: ``predict_tarball`` runs the tar lane's own producer
(``make_linux_tarball.produce_from_verified_payload``) on the tar inputs
``package_assemble.assemble("tar", ...)`` wrote. That producer is
deterministic and uses the measured Jammy ``tar`` and ``gzip`` of the release
runner, so the tar lane later produces the same bytes; if it did not, the
fan-out lanes would refuse their documents. ``assemble`` for these kinds reads
the predicted tarball back against the staged inventory before it names it.

Where the application finds the agent: the lanes install the tarball's ``lib``
unchanged, under ``/usr`` in the Arch package and under ``/app`` in the
Flatpak, and the application looks in ``<program folder>/../lib/intcad``
(``packaged_runtime.rs`` ``roots_named``), so ``/usr/lib/intcad/mastra-agent``
and ``/app/lib/intcad/mastra-agent``.

Reviewed values that the admitted tree does not carry are constants here:
the Arch dependencies and the Flatpak permissions of the published v0.1.3
packages, with network access added for the built-in agent, and the GNOME 51
runtime and SDK commits the Flatpak was checked against. The lane itself fixes
the runtime branch (``linux_tar_formats.produce_flatpak``); a bundle cannot
pin a runtime commit, so the commits are evidence of what was checked, not a
constraint on what a user's Flatpak installs.

Everything lands in the new directory ``work/<kind>``: ``kit/``,
``approval.zip`` (artifact ``intcad-<kind>-approval``) and ``evidence/``. The
result is checked with the lane's own ``_approval`` before it is returned. The
refusals of the other lanes hold: the source must be the admitted tree, the
agent must have passed its check and its smoke, and the staged tree must be
this release's.
"""

import configparser
from dataclasses import dataclass
import json
from pathlib import Path, PurePosixPath
import re
import tarfile
from types import MappingProxyType
from typing import Mapping

import linux_tar_formats as formats
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import package_assemble as base
import package_inputs
import package_tools


Refused = intake.Refused

# The dependencies of the published v0.1.3 Arch package: the fixed list of the
# packaging action it was built with, plus GTK 3 and WebKitGTK 4.1 for the
# Assistant's web view.
ARCH_DEPENDENCIES = (
    "glibc", "gcc-libs", "hicolor-icon-theme", "libxkbcommon", "vulkan-icd-loader",
    "gtk3", "webkit2gtk-4.1",
)
# The finish-args of the v0.1.3 manifest
# (packaging/linux/flatpak/ai.intgral.intcad.bundle.yml), and network access,
# which v0.1.3 withheld: the built-in agent has to reach the model service.
FLATPAK_FINISH_ARGS = (
    "--socket=wayland", "--socket=x11", "--share=ipc", "--device=dri",
    "--filesystem=xdg-documents",
    "--filesystem=~/.var/app/ai.storyteller.solidcraft:ro",
    "--filesystem=~/.var/app/ai.storyteller.solvecraft:ro",
    "--share=network",
)
# The same permissions as Flatpak writes them in an application's metadata.
FLATPAK_CONTEXT = (
    ("shared", ("network", "ipc")),
    ("sockets", ("x11", "wayland")),
    ("devices", ("dri",)),
    ("filesystems", ("xdg-documents", "~/.var/app/ai.storyteller.solidcraft:ro",
                     "~/.var/app/ai.storyteller.solvecraft:ro")),
)
FLATPAK_RUNTIME = "org.gnome.Platform/x86_64/51"
FLATPAK_SDK = "org.gnome.Sdk/x86_64/51"
# Flathub's commits of the two refs on 2026-12-14 (GNOME 51.2, built
# 2026-12-12), read with ``flatpak remote-info --show-commit`` from the
# GPG-verified remote. The bundled Node was run inside this runtime commit.
FLATPAK_RUNTIME_COMMITS = MappingProxyType({
    "runtime": "18d6cb3c63a9e3578f1ae8607f67c8889bce00df7d7b57b60b282a9947a3bc1a",
    "sdk": "a85a0c893626c65b93e03268a8e869fc179315687d179f8d6807660f1cadc23f",
})
FLATPAK_REMOTE = MappingProxyType({
    "url": "https://dl.flathub.org/repo/", "collection": "org.flathub.Stable"})
MAX_APPROVAL_BYTES = 64 * 1024
MAX_METADATA_BYTES = 64 * 1024
MAX_TOOL_BYTES = 128 * 1024 * 1024
# Kit members per kind: member -> tool lock entry (None: written here). The
# limits above are linux_tar_formats.prepare_format's.
KIT = MappingProxyType({
    "arch": {"zstd": "zstd"},
    "flatpak": {"flatpak": "flatpak", "ostree": "ostree", "metadata": None},
})


@dataclass(frozen=True)
class Tarball:
    """The Linux tarball the fan-out lanes will install, by name and digest."""

    path: Path
    name: str
    sha256: str
    bytes: int


@dataclass(frozen=True)
class FanoutArtifacts:
    """The assembled inputs of one fan-out lane."""

    kind: str
    root: Path
    kit: Path
    approval: Path
    approval_sha256: str
    approval_artifact: str
    kit_archive: Path
    kit_archive_sha256: str
    evidence: Mapping[str, Path]
    tarball: Tarball
    files: Mapping[str, Mapping[str, object]]
    file_count: int
    total_bytes: int


def predict_tarball(artifacts: base.Artifacts, release: package_inputs.ReleaseInputs,
                    work: Path) -> Tarball:
    """Produce the tarball the tar lane will produce, from its assembled inputs.

    ``artifacts`` is what ``package_assemble.assemble("tar", ...)`` returned
    for ``release``. The lane's own code takes the document and the auxiliary
    archive in and runs the deterministic producer in the new directory
    ``work``; it refuses unless ``/usr/bin/tar`` and ``/usr/bin/gzip`` are the
    measured Jammy programs.
    """
    intake._require(type(artifacts) is base.Artifacts and artifacts.kind == "tar",
                    "predicting the tarball needs the tar lane's assembled inputs")
    intake._require(type(release) is package_inputs.ReleaseInputs,
                    "invalid release inputs")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "package work directory must be absolute")
    base._new_directory(work)
    raw = intake._read_zip_entries(
        artifacts.kit_archive, {"approval.json": intake.MAX_APPROVAL_BYTES})["approval.json"]
    approval = intake._validate_approval(
        raw, pin=artifacts.approval_sha256, binding=release.binding,
        facts=release.linux_facts)
    intake._check_auxiliary(artifacts.auxiliary_archive, approval)
    auxiliary = intake._extract_auxiliary(artifacts.auxiliary_archive, approval,
                                          work / "auxiliary")
    paths = {name: work / name for name in ("approval.json", "binding.json", "facts.json")}
    base._write(paths["approval.json"], raw, 0o644)
    base._write(paths["binding.json"], json.dumps(release.binding).encode(), 0o644)
    base._write(paths["facts.json"], json.dumps(release.linux_facts).encode(), 0o644)
    try:
        tarball, _ = producer.produce_from_verified_payload(
            payload_zip=release.linux_payload, verified_facts=paths["facts.json"],
            expected_binding=paths["binding.json"], approval_path=paths["approval.json"],
            approval_sha256=artifacts.approval_sha256, auxiliary_snapshot=auxiliary,
            output=work / "tarball")
    except producer.Refused as error:
        raise Refused(f"the tar lane's producer refused: {error}; predicting the "
                      "tarball needs the measured Jammy tar and gzip") from None
    size, digest = intake._hash_path(tarball)
    return Tarball(path=tarball, name=tarball.name, sha256=digest, bytes=size)


def assemble_fanout(kind, release, agent, tools, work, *, source, staged, tarball,
                    opener, image, zstd, local_reference):
    """Write one fan-out lane's document, kit and evidence.

    Called by ``package_assemble.assemble`` for ``arch`` and ``flatpak``, with
    its arguments. ``staged`` is the tree ``package_assemble.stage`` wrote and
    ``tarball`` what ``predict_tarball`` returned; both are required.
    """
    intake._require(kind in KIT, f"unknown package kind {kind!r}")
    intake._require(type(tools) is package_tools.ToolLock, "invalid tool lock")
    base._arguments(release, agent, work, source)
    intake._require(type(staged) is base.Staged,
                    "a fan-out lane needs the staged tree its tarball was made from")
    intake._require(type(tarball) is Tarball,
                    "a fan-out lane needs the predicted tarball")
    binding, _ = base._release(release)
    candidate = package_inputs.read_candidate(source, release)
    rows = base._agent(agent, local_reference)
    version = binding["version"]
    # linux_tar_formats.stage_for_format looks for the policy version's name.
    intake._require(version == producer.payload.PRODUCT_VERSION,
                    "release version is not the build policy's product version, "
                    "whose tarball the fan-out lanes look for")
    members = _kit_plan(kind, tools)
    if image is None:
        image = package_tools.host_image(tools)
    base._verify_staged(staged, base._identity(release, agent, rows, candidate,
                                               local_reference))
    files = dict(staged.files)
    _verify_tarball(tarball, f"intcad-{version}-linux-x86_64", files)

    root = work / kind
    base._new_directory(root)
    kit, evidence = root / "kit", root / "evidence"
    base._fetch_kit(members, tools, root / "tools", opener, image, zstd)
    base._mkdir(kit)
    for name, member in members.items():
        base._write(kit / name, member["raw"], member["mode"])

    def document(name, **fields):
        return {"schemaVersion": 1, "kind": base.EVIDENCE_KIND, "document": name,
                "format": kind, "target": base.TARGET,
                "bindingSha256": release.binding_sha256,
                "source": base._source_identity(binding, candidate),
                "tarballSha256": tarball.sha256, **fields}

    digests = {name: intake._sha(member["raw"]) for name, member in members.items()}
    documents = {"toolchain": document(
        "toolchain", lockSha256=tools.sha256,
        hostImage={"runner": image.label, "imageOS": image.image_os,
                   "imageVersion": image.image_version,
                   "architecture": image.architecture},
        tarball={"name": tarball.name, "bytes": tarball.bytes},
        **({"dependencies": list(ARCH_DEPENDENCIES)} if kind == "arch" else {}),
        members=[{"member": name, "sha256": digests[name],
                  "bytes": len(member["raw"]), "mode": f"{member['mode']:04o}",
                  **({"origin": "generated"} if member["tool"] is None else
                     {"origin": "tool", "tool": member["tool"].name,
                      **base._tool_pin(member["tool"])})}
                 for name, member in members.items()])}
    if kind == "flatpak":
        documents["runtimeAbi"] = document(
            "runtime-abi", metadataSha256=digests["metadata"],
            finishArgs=list(FLATPAK_FINISH_ARGS),
            runtime={"ref": "runtime/" + FLATPAK_RUNTIME,
                     "commit": FLATPAK_RUNTIME_COMMITS["runtime"]},
            sdk={"ref": "runtime/" + FLATPAK_SDK,
                 "commit": FLATPAK_RUNTIME_COMMITS["sdk"]},
            remote=dict(FLATPAK_REMOTE),
            agentInstalledAt="/app/" + base.AGENT.rstrip("/"),
            # Nothing is run in a sandbox while the inputs are assembled.
            checks={"nodeRunsInRuntime": "NOT_RUN", "agentSmokeInRuntime": "NOT_RUN",
                    "libraryClosureInRuntime": "NOT_RUN"})
    base._mkdir(evidence)
    paths = {}
    for key, value in documents.items():
        paths[key] = evidence / ("runtime-abi.json" if key == "runtimeAbi"
                                 else "toolchain.json")
        base._write(paths[key], base._encode(value), 0o644)

    approval = {"format": kind, "bindingSha256": release.binding_sha256,
                "tarballSha256": tarball.sha256, "tools": digests}
    if kind == "arch":
        approval["dependencies"] = list(ARCH_DEPENDENCIES)
    else:
        approval["runtimeAbiSha256"] = intake._sha(paths["runtimeAbi"].read_bytes())
    raw = (json.dumps(approval, sort_keys=True, separators=(",", ":")) + "\n").encode()
    intake._require(len(raw) <= MAX_APPROVAL_BYTES,
                    "package document exceeds the lane's size limit")
    base._write(kit / "approval.json", raw, 0o644)
    for written in (kit, evidence):
        base._fix_times(written)
    kit_archive = root / "approval.zip"
    base._zip(kit_archive, [(name, kit / name, 0o644 if name == "approval.json"
                             else members[name]["mode"])
                            for name in ("approval.json", *members)])
    size, kit_digest = intake._hash_path(kit_archive)
    intake._require(size <= intake.MAX_APPROVAL_ARCHIVE_BYTES,
                    "approval.zip exceeds the lane's transport limit")

    # The lane's own acceptance of exactly what was written
    # (linux_tar_formats.prepare_format and _approval).
    pin = intake._sha(raw)
    entries = intake._read_zip_entries(kit_archive, {
        "approval.json": MAX_APPROVAL_BYTES,
        **{name: member["limit"] for name, member in members.items()}})
    accepted = formats._approval(kind, kit / "approval.json", pin, {
        "RELEASE_BINDING_SHA256": release.binding_sha256,
        "INTCAD_LINUX_TAR_TARBALL_SHA256": tarball.sha256})
    intake._require(set(members) == set(formats.TOOLS[kind])
                    and all(intake._sha(entries[name]) == accepted["tools"][name]
                            for name in members),
                    "kit member differs from the package document")
    return FanoutArtifacts(
        kind=kind, root=root, kit=kit, approval=kit / "approval.json",
        approval_sha256=pin, approval_artifact=f"intcad-{kind}-approval",
        kit_archive=kit_archive, kit_archive_sha256=kit_digest,
        evidence=MappingProxyType(paths), tarball=tarball,
        files=MappingProxyType(files), file_count=len(files),
        total_bytes=sum(row["size"] for row in files.values()))


def _kit_plan(kind, tools):
    """Resolve every kit member's pin or bytes before anything is fetched."""
    members = {}
    for name, entry in sorted(KIT[kind].items()):
        if entry is None:
            members[name] = {"origin": "generated", "tool": None, "mode": 0o644,
                             "limit": MAX_METADATA_BYTES, "raw": _flatpak_metadata()}
            continue
        tool = tools.tool(entry)
        intake._require(tool.executable_path is not None,
                        f"tool {entry!r} pins no executable")
        members[name] = {"origin": "tool", "tool": tool, "mode": 0o755,
                         "limit": MAX_TOOL_BYTES, "sha256": tool.executable_sha256}
    if kind == "arch":
        # The lane's own rule for a dependency (linux_tar_formats.produce_arch).
        intake._require(
            len(set(ARCH_DEPENDENCIES)) == len(ARCH_DEPENDENCIES) and all(
                re.fullmatch(r"[a-z0-9@_+.-]+(?:[<>=]{1,2}[a-zA-Z0-9:._+-]+)?", name)
                for name in ARCH_DEPENDENCIES), "invalid Arch dependency list")
    return members


def _flatpak_metadata():
    """Return the application metadata ``flatpak build-finish`` is given."""
    lines = ["[Application]", f"name={formats.APP_ID}", f"runtime={FLATPAK_RUNTIME}",
             f"sdk={FLATPAK_SDK}", "command=intcad", "", "[Context]"]
    lines += [f"{key}={''.join(value + ';' for value in values)}"
              for key, values in FLATPAK_CONTEXT]
    raw = ("\n".join(lines) + "\n").encode()
    # Every finish-arg is in the context and the context holds nothing else.
    keys = {"share": "shared", "socket": "sockets", "device": "devices",
            "filesystem": "filesystems"}
    declared = {(keys[name], value) for name, value in (
        argument[2:].split("=", 1) for argument in FLATPAK_FINISH_ARGS)}
    intake._require(
        declared == {(key, value) for key, values in FLATPAK_CONTEXT for value in values}
        and len(declared) == len(FLATPAK_FINISH_ARGS),
        "Flatpak permissions and finish-args disagree")
    # The lane's own check of the application group (produce_flatpak).
    parsed = configparser.ConfigParser(interpolation=None)
    parsed.read_string(raw.decode())
    application = parsed["Application"]
    intake._require(
        application["name"] == formats.APP_ID and application["runtime"] == FLATPAK_RUNTIME
        and application["sdk"] == FLATPAK_SDK and application["command"] == "intcad",
        "Flatpak metadata differs from the lane's runtime contract")
    return raw


def _verify_tarball(tarball, root, files):
    """Require the tarball to be the tar lane's archive of the staged tree."""
    intake._require(
        isinstance(tarball.path, Path) and tarball.name == f"{root}.tar.gz"
        and tarball.path.name == tarball.name
        and intake._matches(intake.SHA, tarball.sha256),
        "tarball name is not the one the fan-out lanes look for")
    directories = {str(parent) for name in files
                   for parent in PurePosixPath(name).parents} - {"."}
    try:
        size, digest = intake._hash_path(tarball.path)
        intake._require((size, digest) == (tarball.bytes, tarball.sha256),
                        "tarball differs from its record")
        # The tar lane's own readback: every member, mode, owner, time and byte.
        intake._require(producer._readback(tarball.path, root, files, directories)
                        == tarball.sha256, "tarball changed while it was read")
    except (producer.Refused, tarfile.TarError, OSError, EOFError):
        raise Refused("tarball is not the tar lane's archive of the staged tree") from None
