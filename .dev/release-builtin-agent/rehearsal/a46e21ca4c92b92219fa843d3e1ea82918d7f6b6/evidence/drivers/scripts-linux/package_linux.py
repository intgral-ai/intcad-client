"""R4 Linux packages: stage/assemble, then the tar and DEB producers and readbacks.

Runs in the Jammy packaging container (Python 3.10, the lock's snapshot
programs). R4 produces only the tarball and the DEB (the acceptance installs the
DEB); the RPM, AppImage, Arch and Flatpak lanes of R1 were not produced and are
recorded as such. Nothing in the control plane is changed or patched: the
lanes' GitHub plumbing (owner pins, artifact downloads and uploads) is replaced
by calling the same functions their steps call, on local files.
"""
import json
import shutil
import sys
import time
from pathlib import Path

import r4common as c

import linux_deb_producer as deb
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import package_assemble as pa
import package_assemble_fanout as fan
import package_tools as tools

WORK = c.R4 / "pkg"
RESULT = {"timings_s": {}, "lanes": {}}
LOCK = tools.load_tool_lock(c.CONTROL / ".github/release-drafts/package_tools.lock.json")
SOURCE = c.SOURCE
IMAGE = tools.REFERENCE_HOST  # a local container is no GitHub runner image


def timed(name, function, *args, **kwargs):
    started = time.monotonic()
    try:
        return function(*args, **kwargs)
    finally:
        RESULT["timings_s"][name] = round(time.monotonic() - started, 1)
        print(f"R4 {name}: {RESULT['timings_s'][name]} s", flush=True)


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
    print(f"R4 lane {kind}: {package.name} {size} {digest}", flush=True)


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


def run_deb(release, art):
    staging, inputs = lane_inputs(release, art, "deb")
    assets = {name: staging / name for name in producer.FORMAT_TOOLS["deb"]}
    output = WORK / "out" / "deb"
    package = deb.produce(assets=assets, output=output, inputs=inputs, format_name="deb")
    record("deb", package, readback="PASS (in-lane: dpkg-deb control and data readback)")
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
    for kind in ("tar", "deb"):
        arts[kind] = timed(f"assemble-{kind}", pa.assemble, kind, release, agent, LOCK,
                           WORK / "assemble", source=SOURCE, staged=staged, image=IMAGE)
    tar_path = timed("lane-tar", run_tar, release, arts["tar"])
    timed("lane-deb", run_deb, release, arts["deb"])
    predicted = timed("predict-tarball", fan.predict_tarball, arts["tar"], release, WORK / "predict")
    intake._require(predicted.sha256 == RESULT["lanes"]["tar"]["sha256"],
                    "predicted tarball differs from the tar lane's tarball")
    RESULT["predictedTarballEqualsTarLane"] = True
    RESULT["notProduced"] = {
        "rpm": "NOT_PRODUCED (R4 produces the tar and DEB only; acceptance installs the DEB)",
        "appimage": "NOT_PRODUCED", "arch": "NOT_PRODUCED", "flatpak": "NOT_PRODUCED"}
    RESULT["assembled"] = {
        kind: {"approvalSha256": art.approval_sha256, "kitArchiveSha256": art.kit_archive_sha256,
               "evidence": {k: str(v) for k, v in art.evidence.items()},
               "fileCount": art.file_count, "totalBytes": art.total_bytes}
        for kind, art in arts.items()}
    (c.R4 / "packages.json").write_text(json.dumps(RESULT, indent=1, sort_keys=True))
    print("R4 packages done", flush=True)


if __name__ == "__main__":
    sys.exit(main())
