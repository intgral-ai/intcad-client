"""R1 packages: stage/assemble, then each lane's own producer and readback.

Runs in the Jammy packaging container (Python 3.10, the lock's snapshot
programs). Nothing in the control plane is changed or patched: the lanes'
GitHub plumbing (owner pins, artifact downloads and uploads) is replaced by
calling the same functions their steps call, on local files.
"""
import json
import os
import shutil
import sys
import time
from pathlib import Path

import r1common as c

import linux_appimage_producer as appimage
import linux_deb_producer as deb
import linux_tar_formats as formats
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import package_assemble as pa
import package_assemble_fanout as fan
import package_tools as tools

WORK = c.R1 / "pkg"
RESULT = {"timings_s": {}, "lanes": {}}
LOCK = tools.load_tool_lock(c.CONTROL / ".github/release-drafts/package_tools.lock.json")
SOURCE = c.R1 / "source"
IMAGE = tools.REFERENCE_HOST  # a local container is no GitHub runner image


def timed(name, function, *args, **kwargs):
    started = time.monotonic()
    try:
        return function(*args, **kwargs)
    finally:
        RESULT["timings_s"][name] = round(time.monotonic() - started, 1)
        print(f"R1 {name}: {RESULT['timings_s'][name]} s", flush=True)


def agent_build():
    record = json.loads((c.state_path() / "agent.json").read_text())

    def paths(outcome):
        return {k: (Path(v) if k == "log" and v else v) for k, v in outcome.items()}

    return tools.AgentBuild(
        target=record["target"], root=Path(record["root"]), agent_json=record["agentJson"],
        agent_json_sha256=record["agentJsonSha256"], inventory=tuple(record["inventory"]),
        file_count=record["fileCount"], check=paths(record["check"]),
        smoke=paths(record["smoke"]), host_image=tools.REFERENCE_HOST)


def lane_inputs(release, art, kind):
    """Take the document, kit and auxiliary archive in as the lane's acquire step does."""
    name = producer.TARBALL_FORMAT if kind == "tar" else kind
    members = {"approval.json": intake.MAX_APPROVAL_BYTES} | {
        tool: 256 * 1024 * 1024 for tool in producer.FORMAT_TOOLS.get(name, ())}
    raw = intake._read_zip_entries(art.kit_archive, members)
    approval = intake._validate_approval(
        raw["approval.json"], pin=art.approval_sha256, binding=release.binding,
        facts=release.linux_facts, format_name=name)
    staging = WORK / "lanes" / kind
    staging.mkdir(parents=True)
    for tool in members:
        if tool != "approval.json":
            intake._require(c.sha(raw[tool]) == approval["tools"][tool], f"{tool} differs")
        intake._write_input(staging, tool, raw[tool])
    intake._check_auxiliary(art.auxiliary_archive, approval)
    auxiliary = intake._extract_auxiliary(art.auxiliary_archive, approval, staging / "auxiliary")
    binding, facts = staging / "binding.json", staging / "facts.json"
    binding.write_text(json.dumps(release.binding))
    facts.write_text(json.dumps(release.linux_facts))
    return staging, {"payload_zip": release.linux_payload, "verified_facts": facts,
                     "expected_binding": binding, "approval_path": staging / "approval.json",
                     "approval_sha256": art.approval_sha256, "auxiliary_snapshot": auxiliary}


def record(kind, package, **extra):
    size, digest = intake._hash_path(package)
    RESULT["lanes"][kind] = {"package": str(package), "name": package.name, "bytes": size,
                             "sha256": digest, **extra}
    print(f"R1 lane {kind}: {package.name} {size} {digest}", flush=True)


def run_tar(release, art):
    staging, inputs = lane_inputs(release, art, "tar")
    published = WORK / "out" / "tar"
    published.parent.mkdir(exist_ok=True)
    tarball, handoff = producer.produce_from_verified_payload(output=published, **inputs)
    # linux_tarball_workflow.stage_from_environment's readback of the published pair.
    name, digest, size = intake._readback(published, inputs["expected_binding"])
    intake._require(tarball.name == name and handoff == published / "tar-handoff.json",
                    "producer returned an unexpected result")
    record("tar", tarball, readback="PASS (linux_tarball_workflow._readback)",
           handoffSha256=intake._hash_path(handoff)[1])
    return tarball


def run_nfpm_or_appimage(release, art, kind):
    staging, inputs = lane_inputs(release, art, kind)
    assets = {name: staging / name for name in producer.FORMAT_TOOLS[kind]}
    output = WORK / "out" / kind
    if kind == "appimage":
        package = appimage.produce(assets=assets, output=output, inputs=inputs)
        note = "PASS (in-lane: runtime/epoch check, unsquashfs readback, AppDir inventory)"
    else:
        package = deb.produce(assets=assets, output=output, inputs=inputs, format_name=kind)
        note = ("PASS (in-lane: dpkg-deb control and data readback)" if kind == "deb" else
                "PASS (in-lane: rpm header queries and rpm2cpio data readback)")
    record(kind, package, readback=note)


def run_fanout(release, art, tarball, kind):
    """linux_tar_formats.prepare_format, stage_for_format and build_format, locally."""
    lane = WORK / "lanes" / kind
    lane.mkdir(parents=True)
    entries = intake._read_zip_entries(art.kit_archive, {"approval.json": 64 * 1024} | {
        name: 64 * 1024 if name == "metadata" else 128 * 1024 * 1024
        for name in formats.TOOLS[kind]})
    approval_path = intake._write_input(lane, "approval.json", entries["approval.json"])
    env = {"RELEASE_BINDING_SHA256": release.binding_sha256,
           "INTCAD_LINUX_TAR_TARBALL_SHA256": tarball["sha256"]}
    pins = formats._approval(kind, approval_path, art.approval_sha256, env)
    for name in formats.TOOLS[kind]:
        intake._require(intake._sha(entries[name]) == pins["tools"][name], "format tool digest mismatch")
        intake._write_input(lane, name, entries[name])
    stage = lane / "stage"
    installed = intake._install_tarball(
        Path(tarball["path"]), stage, tarball["name"].removesuffix(".tar.gz"),
        expected_sha256=tarball["sha256"], expected_bytes=tarball["bytes"])
    inventory = {row["path"]: {k: v for k, v in row.items() if k != "path"}
                 for row in installed["files"]}
    version = intake.payload.PRODUCT_VERSION
    suffix = "pkg.tar.zst" if kind == "arch" else "flatpak"
    out = WORK / "out" / kind
    out.mkdir(parents=True)
    package = out / f"intcad-{version}-linux-x86_64.{suffix}"
    if kind == "arch":
        formats.produce_arch(stage, inventory, version=version, dependencies=pins["dependencies"],
                             zstd=lane / "zstd", zstd_digest=pins["tools"]["zstd"], output=package)
        note = "PASS (in-lane: pinned zstd decode and tar member readback)"
    else:
        formats.produce_flatpak(stage, inventory, assets={n: lane / n for n in formats.TOOLS[kind]},
                                pins=pins["tools"], output=package, version=version)
        note = "PASS (in-lane: build-import-bundle, ostree checkout, tree and metadata readback)"
    record(kind, package, readback=note)
    return package


def main():
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir()
    release = c.release_inputs()
    agent = agent_build()
    staged = timed("stage", pa.stage, release, agent, WORK / "shared", source=SOURCE)
    RESULT["staged"] = {"files": len(staged.files), "identity": staged.identity,
                        "auxiliarySha256": staged.auxiliary_archive_sha256}
    arts = {}
    for kind in ("tar", "deb", "rpm", "appimage"):
        arts[kind] = timed(f"assemble-{kind}", pa.assemble, kind, release, agent, LOCK,
                           WORK / "assemble", source=SOURCE, staged=staged, image=IMAGE)
    tar_path = timed("lane-tar", run_tar, release, arts["tar"])
    for kind in ("deb", "rpm", "appimage"):
        timed(f"lane-{kind}", run_nfpm_or_appimage, release, arts[kind], kind)
    predicted = timed("predict-tarball", fan.predict_tarball, arts["tar"], release, WORK / "predict")
    intake._require(predicted.sha256 == RESULT["lanes"]["tar"]["sha256"],
                    "predicted tarball differs from the tar lane's tarball")
    RESULT["predictedTarballEqualsTarLane"] = True
    runtime_check = None
    if os.environ.get("R1_FLATPAK_RUNTIME_CHECK") == "1":
        try:
            runtime_check = timed("flatpak-runtime-check", fan.check_flatpak_runtime,
                                  staged, LOCK, c.R1 / "flatpak-home")
            RESULT["flatpakRuntimeCheck"] = {k: str(v) for k, v in vars(runtime_check).items()}
        except Exception as error:  # recorded; the lane still runs with NOT_RUN evidence
            RESULT["flatpakRuntimeCheck"] = f"FAIL: {error}"
            print(f"R1 flatpak runtime check failed: {error}", flush=True)
    else:
        RESULT["flatpakRuntimeCheck"] = "NOT_RUN"
    fan_arts = {}
    for kind in ("arch", "flatpak"):
        fan_arts[kind] = timed(f"assemble-{kind}", pa.assemble, kind, release, agent, LOCK,
                               WORK / "assemble", source=SOURCE, staged=staged, tarball=predicted,
                               image=IMAGE, runtime_check=runtime_check if kind == "flatpak" else None)
    tar = dict(RESULT["lanes"]["tar"], path=str(tar_path))
    for kind in ("arch", "flatpak"):
        package = timed(f"lane-{kind}", run_fanout, release, fan_arts[kind], tar, kind)
        if kind == "flatpak" and runtime_check is not None:
            try:
                bundle = timed("flatpak-bundle-runtime-check", fan.check_flatpak_runtime,
                               staged, LOCK, c.R1 / "flatpak-home", bundle=package)
                RESULT["flatpakBundleRuntimeCheck"] = {k: str(v) for k, v in vars(bundle).items()}
            except Exception as error:
                RESULT["flatpakBundleRuntimeCheck"] = f"FAIL: {error}"
    RESULT["assembled"] = {
        kind: {"approvalSha256": art.approval_sha256, "kitArchiveSha256": art.kit_archive_sha256,
               "evidence": {k: str(v) for k, v in art.evidence.items()},
               "fileCount": art.file_count, "totalBytes": art.total_bytes}
        for kind, art in {**arts, **fan_arts}.items()}
    (c.R1 / "packages.json").write_text(json.dumps(RESULT, indent=1, sort_keys=True))
    print("R1 packages done", flush=True)


if __name__ == "__main__":
    sys.exit(main())
