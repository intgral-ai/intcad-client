"""Bind one validated release lane to its built-in agent tree and smoke.

This module is the trusted, read-only interface between the same-run lane
loaded by :func:`package_inputs.load_inputs` (``LinuxInputs`` or
``NativeInputs``) and the agent-tree verifiers in ``agent_tree``. The lane
supplies the platform, admitted source binding and exact run identity; the
actual ``desktop-build.yml`` agent and native smoke job outputs are accepted
only as locators.

Every locator is matched against the unique live same-run artifact by name,
ID and upload digest, the bytes are downloaded and measured before the ZIP is
opened, and then the existing ``agent_tree`` readers verify every member and
the unpacked tree again. The tree record is checked for the exact run,
attempt 1, workflow SHA, admitted source revision and the tool lock read from
the trusted control commit; nullable reference-only identities are refused.
Linux requires the in-tree PASS in the tree record; native targets require a
separate smoke PASS whose record matches the run, target, tree, record and
the lock's runner image. Smoke outcomes remain self-attested and never replace
the independent tree measurement; the Windows smoke's self-reported runtime
load list and digest are cross-checked against the reviewed runtime plan and
the independently measured DLL bytes in the verified tree. The Windows
runtime plan is read only from an admitted candidate export that was re-hashed
by ``read_candidate``.

No candidate code is executed, nothing is uploaded or approved, and no
approval environment or waiting run is involved.
"""

from dataclasses import dataclass
from datetime import datetime, timedelta
from pathlib import Path
import tempfile
from typing import Mapping

import agent_tree
import linux_tarball_workflow as intake
import package_inputs as package
import package_tools as tools
import release_rehearsal as rehearsal


Refused = package.Refused

CONTROL_TOOL_LOCK = Path(".github/release-drafts/package_tools.lock.json")
MAX_SMOKE_ARTIFACT_BYTES = agent_tree.MAX_SMOKE_RECORD_BYTES + 64 * 1024

LANE_PLATFORMS = {
    "linux": "linux-x64",
    "msi": "windows-x64",
    "dmg": "macos-arm64",
}
NATIVE_SMOKE_RUNNERS = {"msi": "windows-2025", "dmg": "macos-15"}
BUILD_RUNNER = "ubuntu-22.04"
AGENT_OUTPUT_NAMES = frozenset({
    "artifact_id", "artifact_digest", "tree_sha256", "record_sha256",
})
SMOKE_OUTPUT_NAMES = frozenset({
    "artifact_id", "artifact_digest", "tree_sha256", "smoke_sha256",
})
AGENT_JOBS = {
    "linux": (
        package.CALLER_PREFIX + "Build, check and smoke the Linux agent",
    ),
    "msi": (
        package.CALLER_PREFIX + "Cross-build the Windows agent",
        package.CALLER_PREFIX
        + "Smoke the Windows agent and probe its Visual C++ runtime",
    ),
    "dmg": (
        package.CALLER_PREFIX + "Cross-build the macOS agent",
        package.CALLER_PREFIX + "Smoke the macOS agent",
    ),
}


@dataclass(frozen=True)
class AgentInputs:
    """One measured agent tree and its checked same-run artifact pins.

    ``agent`` is the independently unpacked and verified ``AgentBuild`` from
    ``agent_tree.load_tree`` (with the accepted separate smoke for native
    targets). ``tree_artifact`` and, for native lanes, ``smoke_artifact`` are
    the exact artifact pins measured from the same run. Linux has no separate
    smoke artifact; its in-tree smoke PASS is part of ``agent.smoke``.
    """

    lane: str
    platform: str
    target: str
    shared: package.SharedInputs
    agent: tools.AgentBuild
    tree_artifact: package.ArtifactPin
    smoke_artifact: package.ArtifactPin | None
    tree_sha256: str
    record_sha256: str
    smoke_sha256: str | None


def load_agent_inputs(
    lane: package.LinuxInputs | package.NativeInputs,
    reader: package.Reader,
    work: Path,
    *,
    control: Path,
    trusted_control_sha: str,
    locators: Mapping[str, Mapping[str, str]],
    repository: Path | None = None,
    now: datetime | None = None,
    min_lifetime: timedelta | None = None,
) -> AgentInputs:
    """Load and independently verify the selected lane's agent tree.

    ``lane`` is the result of ``package_inputs.load_inputs`` for one lane.
    ``locators`` is ``{"agent": <agent_* job outputs>}`` for Linux and
    ``{"agent": ..., "smoke": <native smoke job outputs>}`` for MSI/DMG. All
    values are the actual string workflow outputs. ``repository`` must be the
    candidate Git repository for a Windows (MSI) lane so its admitted export
    can be re-hashed before ``load_tree`` reads the runtime plan. ``now`` and
    ``min_lifetime`` apply to the agent and smoke artifacts as in
    ``load_inputs``.
    """
    package._require_posix()
    lane_name, shared, target, platform = _lane_context(lane)
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "agent work directory must be absolute")
    intake._require(intake._matches(intake.COMMIT, trusted_control_sha),
                    "invalid trusted control SHA")
    intake._require(shared.workflow_sha == trusted_control_sha,
                    "release lane is not at the trusted control revision")
    purpose = shared.purpose
    if min_lifetime is None:
        now, min_lifetime = package._sampled_time_for_purpose(now, purpose)
    else:
        now, min_lifetime = package._sampled_time(now, min_lifetime)
    parsed = _parse_locators(locators, lane=lane_name)

    run_id = shared.run_id
    workflow_sha = shared.workflow_sha
    run = package._document(
        reader, package.RUN_ROUTE.format(run_id=run_id), package.MAX_RUN_BYTES,
        "release run record",
    )
    state = package._validate_same_run(run, run_id, purpose=purpose)
    intake._require(
        state["workflow_sha"] == workflow_sha
        and state["created_at"] == shared.created_at,
        "release lane and release run differ",
    )
    package._validate_selected_jobs(
        package._document(
            reader, package.JOBS_ROUTE.format(run_id=run_id),
            package.MAX_JOBS_BYTES, "release jobs record",
        ),
        AGENT_JOBS[lane_name], run_id=run_id, workflow_sha=workflow_sha,
    )
    lock = _control_tool_lock(control, trusted_control_sha)
    _require_agent_lock(lock, lane=lane_name, target=target)

    context = {"run_id": run_id, "workflow_sha": workflow_sha,
               "purpose": purpose}
    records = package._artifact_listing(reader, run_id)
    tree_record = package._located_artifact(
        records, agent_tree.ARTIFACT_PREFIX + platform,
        artifact_id=parsed["agent"]["artifact_id"],
        digest=parsed["agent"]["artifact_digest"], **context,
    )
    smoke_record = None
    if lane_name != "linux":
        smoke_record = package._located_artifact(
            records, "intcad-agent-smoke-" + platform,
            artifact_id=parsed["smoke"]["artifact_id"],
            digest=parsed["smoke"]["artifact_digest"], **context,
        )
    _require_artifact_independence(
        shared.admission_artifact, lane.payload_artifact, lane.receipt,
        tree_record, *(() if smoke_record is None else (smoke_record,)),
    )
    root = package._work_directory(work)
    tree_path = root / "agent-tree-artifact.zip"
    _, tree_actual = package._download_checked(
        reader, tree_record, tree_record["name"],
        agent_tree.MAX_ARTIFACT_BYTES, tree_path, context, now=now,
        min_lifetime=min_lifetime,
    )
    archive_path, record_path = agent_tree.read_handoff(
        tree_path, root / "agent-handoff",
    )
    raw_record = intake._read_regular(
        record_path, agent_tree.MAX_RECORD_BYTES, "agent tree record")
    intake._require(intake._sha(raw_record) == parsed["agent"]["record_sha256"],
                    "agent tree record digest mismatch")
    _require_tree_identity(
        raw_record, lane=lane_name, shared=shared, target=target, lock=lock,
    )

    source = None
    runtime_plan = None
    if target == tools.WINDOWS_TARGET:
        destination = root / "candidate"
        package.export_candidate(repository, shared, destination)
        candidate = package.read_candidate(destination, shared)
        source = candidate.root
        runtime_plan = tools._vc_plan(source, lock)
    agent = agent_tree.load_tree(
        archive_path, record_path, root / "tree",
        tree_sha256=parsed["agent"]["tree_sha256"],
        record_sha256=parsed["agent"]["record_sha256"],
        target=target, tools=lock, source=source,
    )

    smoke_pin = None
    smoke_sha256 = None
    if lane_name != "linux":
        smoke_path = root / "agent-smoke-artifact.zip"
        _, smoke_actual = package._download_checked(
            reader, smoke_record, smoke_record["name"],
            MAX_SMOKE_ARTIFACT_BYTES, smoke_path, context, now=now,
            min_lifetime=min_lifetime,
        )
        raw_smoke = intake._read_zip_entries(smoke_path, {
            agent_tree.SMOKE_RECORD_NAME: agent_tree.MAX_SMOKE_RECORD_BYTES,
        })[agent_tree.SMOKE_RECORD_NAME]
        intake._require(
            intake._sha(raw_smoke) == parsed["smoke"]["smoke_sha256"],
            "agent smoke record digest differs from its upstream locator",
        )
        agent = agent_tree.accept_smoke(
            agent, raw_smoke, tree_sha256=parsed["agent"]["tree_sha256"],
            record_sha256=parsed["agent"]["record_sha256"],
        )
        _require_smoke_identity(
            raw_smoke, lane=lane_name, target=target,
            tree_sha256=parsed["agent"]["tree_sha256"],
            record_sha256=parsed["agent"]["record_sha256"],
            shared=shared, lock=lock,
        )
        if target == tools.WINDOWS_TARGET:
            _require_windows_runtime_evidence(agent, plan=runtime_plan)
        smoke_pin = package._artifact_pin(smoke_actual)
        smoke_sha256 = parsed["smoke"]["smoke_sha256"]

    package._recheck_inputs_run(reader, run_id, state, purpose=purpose)
    return AgentInputs(
        lane=lane_name,
        platform=platform,
        target=target,
        shared=shared,
        agent=agent,
        tree_artifact=package._artifact_pin(tree_actual),
        smoke_artifact=smoke_pin,
        tree_sha256=parsed["agent"]["tree_sha256"],
        record_sha256=parsed["agent"]["record_sha256"],
        smoke_sha256=smoke_sha256,
    )


def _lane_context(lane):
    """Return (lane, shared, target, platform) from a validated lane result."""
    if type(lane) is package.LinuxInputs:
        lane_name, shared = "linux", lane.shared
    elif type(lane) is package.NativeInputs:
        lane_name = lane.kind
        intake._require(lane_name in ("msi", "dmg"),
                        "invalid release input lane")
        shared = lane.shared
    else:
        raise Refused("expected a validated LinuxInputs or NativeInputs lane")
    intake._require(type(shared) is package.SharedInputs,
                    "invalid release lane shared inputs")
    intake._require(intake._positive(shared.run_id)
                    and type(shared.run_attempt) is int
                    and shared.run_attempt == 1
                    and intake._matches(intake.COMMIT, shared.workflow_sha),
                    "invalid release lane run identity")
    intake._require(type(shared.created_at) is str
                    and package._TIMESTAMP.fullmatch(shared.created_at)
                    is not None,
                    "invalid release lane creation time")
    intake._require(type(shared.version) is str and bool(shared.version),
                    "invalid release lane version")
    binding = shared.binding
    intake._require(type(binding) is dict,
                    "invalid release lane binding")
    try:
        intake._require(rehearsal.binding_purpose(binding) == shared.purpose,
                        "release lane purpose differs from its binding")
    except ValueError as error:
        raise Refused(str(error)) from None
    intake._require(
        type(binding.get("runId")) is int
        and binding["runId"] == shared.run_id
        and type(binding.get("runAttempt")) is int
        and binding["runAttempt"] == 1
        and binding.get("workflowSha") == shared.workflow_sha,
        "release lane binding does not name this run or attempt",
    )
    revision = binding.get("sourceRevision")
    tree = binding.get("sourceTree")
    lock_sha = binding.get("lockSha256")
    intake._require(intake._matches(intake.COMMIT, revision)
                    and intake._matches(intake.COMMIT, tree)
                    and intake._matches(intake.SHA, lock_sha),
                    "invalid release lane source binding")
    admission = shared.admission
    intake._require(
        type(admission) is dict
        and type(admission.get("runId")) is int
        and admission["runId"] == shared.run_id
        and type(admission.get("runAttempt")) is int
        and admission["runAttempt"] == 1
        and admission.get("workflowSha") == shared.workflow_sha,
        "release lane admission does not name this run or attempt",
    )
    source = admission.get("source")
    intake._require(
        type(source) is dict and source.get("revision") == revision
        and source.get("tree") == tree and source.get("lockSha256") == lock_sha,
        "release lane admission names another source",
    )
    for pin in (shared.admission_artifact,
                getattr(lane, "payload_artifact", None),
                getattr(lane, "receipt", None)):
        intake._require(type(pin) is package.ArtifactPin,
                        "invalid release lane artifact pin")
    platform = LANE_PLATFORMS[lane_name]
    target = agent_tree.PLATFORMS[platform]
    return lane_name, shared, target, platform


def _parse_locators(locators, *, lane):
    intake._require(isinstance(locators, Mapping),
                    "upstream agent workflow outputs are missing")
    expected = {"agent"} if lane == "linux" else {"agent", "smoke"}
    intake._require(set(locators) == expected,
                    "upstream agent locators do not name this lane")
    agent = _parse_agent_outputs(locators["agent"], "agent tree")
    if lane == "linux":
        return {"agent": agent}
    smoke = _parse_smoke_outputs(locators["smoke"], "agent smoke")
    intake._require(smoke["tree_sha256"] == agent["tree_sha256"],
                    "agent smoke locator names another tree")
    return {"agent": agent, "smoke": smoke}


def _parse_agent_outputs(value, label):
    outputs = package._workflow_outputs(value, AGENT_OUTPUT_NAMES, label)
    return {
        "artifact_id": package._output_number(outputs, "artifact_id", label),
        "artifact_digest": package._output_pattern(
            outputs, "artifact_digest", intake.SHA, label),
        "tree_sha256": package._output_pattern(
            outputs, "tree_sha256", intake.SHA, label),
        "record_sha256": package._output_pattern(
            outputs, "record_sha256", intake.SHA, label),
    }


def _parse_smoke_outputs(value, label):
    outputs = package._workflow_outputs(value, SMOKE_OUTPUT_NAMES, label)
    return {
        "artifact_id": package._output_number(outputs, "artifact_id", label),
        "artifact_digest": package._output_pattern(
            outputs, "artifact_digest", intake.SHA, label),
        "tree_sha256": package._output_pattern(
            outputs, "tree_sha256", intake.SHA, label),
        "smoke_sha256": package._output_pattern(
            outputs, "smoke_sha256", intake.SHA, label),
    }


def _control_tool_lock(control, trusted_control_sha):
    intake._require(isinstance(control, Path) and control.is_absolute()
                    and control.is_dir(), "control checkout is missing")
    with tempfile.TemporaryDirectory(prefix="intcad-control-git-") as home:
        package._require_no_replace_refs(control, home)
        package._require_control_commit(control, trusted_control_sha, home)
        raw = package._control_blob(
            control, trusted_control_sha, CONTROL_TOOL_LOCK, home)
        path = Path(home) / "package_tools.lock.json"
        intake._write_private(path, raw)
        return tools.load_tool_lock(path)


def _require_agent_lock(lock, *, lane, target):
    expected = BUILD_RUNNER if lane == "linux" else NATIVE_SMOKE_RUNNERS[lane]
    tool = lock.tool(tools.TARGETS[target][0])
    intake._require(tool.runner == expected,
                    "the tool lock does not pin this target's Node for its "
                    "agent runner")
    intake._require(expected in lock.runners,
                    "the tool lock does not describe the agent runner image")


def _require_runner_image(value, lock, *, label, expected_label):
    keys = {"runner", "imageOS", "imageVersion", "architecture"}
    intake._require(type(value) is dict and set(value) == keys,
                    f"invalid {label}")
    runner = value["runner"]
    image_os = value["imageOS"]
    version = value["imageVersion"]
    architecture = value["architecture"]
    intake._require(
        all(type(part) is str and bool(part)
            for part in (runner, image_os, version, architecture)),
        f"{label} is not a runner image",
    )
    intake._require(runner == expected_label,
                    f"{label} names another runner")
    intake._require(runner in lock.runners,
                    f"{label} names a runner the tool lock does not describe")
    row = lock.runners[runner]
    intake._require(
        intake._matches(tools._IMAGE_OS, image_os)
        and image_os == row["imageOS"] and architecture == row["architecture"],
        f"{label} differs from the tool lock runner",
    )
    intake._require(intake._matches(tools._IMAGE_VERSION, version),
                    f"invalid {label}")
    intake._require(row["imageVersion"] in (None, version),
                    f"{label} differs from the locked image version")


def _expected_run(shared):
    return {
        "runId": shared.run_id,
        "runAttempt": 1,
        "workflowSha": shared.workflow_sha,
    }


def _require_record_run(value, shared, label):
    expected = _expected_run(shared)
    intake._require(
        type(value) is dict and set(value) == set(expected)
        and type(value["runId"]) is int
        and type(value["runAttempt"]) is int
        and value == expected,
        f"{label} run is missing or not this release run",
    )


def _require_tree_identity(raw, *, lane, shared, target, lock):
    document = intake._json(raw, "agent tree record")
    intake._require(type(document) is dict, "invalid agent tree record")
    _require_record_run(document.get("run"), shared, "agent tree record")
    revision = document.get("sourceRevision")
    intake._require(
        type(revision) is str
        and revision == shared.binding["sourceRevision"],
        "agent tree record source revision is missing or differs from the "
        "admitted source",
    )
    intake._require(document.get("toolLockSha256") == lock.sha256,
                    "agent tree record tool lock differs from the trusted "
                    "control tool lock")
    intake._require(document.get("target") == target,
                    "agent tree record is for another target")
    _require_runner_image(
        document.get("hostImage"), lock,
        label="agent tree record host image", expected_label=BUILD_RUNNER,
    )
    if lane == "linux":
        smoke = document.get("smoke")
        intake._require(
            type(smoke) is dict and smoke.get("status") == "PASS",
            "the Linux agent tree record has no in-tree PASS smoke",
        )


def _require_smoke_identity(raw, *, lane, target, tree_sha256, record_sha256,
                            shared, lock):
    document = intake._json(raw, "agent smoke record")
    intake._require(type(document) is dict, "invalid agent smoke record")
    _require_record_run(document.get("run"), shared, "agent smoke record")
    intake._require(document.get("target") == target,
                    "agent smoke record is for another target")
    intake._require(
        document.get("treeSha256") == tree_sha256
        and document.get("recordSha256") == record_sha256,
        "agent smoke record names another tree",
    )
    _require_runner_image(
        document.get("hostImage"), lock,
        label="agent smoke record host image",
        expected_label=NATIVE_SMOKE_RUNNERS[lane],
    )


def _require_windows_runtime_evidence(agent, *, plan):
    """Cross-check the Windows smoke's self-reported runtime load evidence.

    ``agent_tree.accept_smoke`` validates the record shape and keeps the
    outcome self-attested. Its reported ``vcRuntime`` remains a statement by
    the candidate smoke job, so compare it with the reviewed plan resolved
    from the trusted tool lock and admitted candidate receipt, and with the
    independently measured bytes at those locations in the verified tree.
    One or both planned runtime copies may have loaded, as the production
    ``check_vc_runtime_loaded`` accepts; every reported path must be a
    standard relative planned location and every reported digest must be the
    measured, planned VCRUNTIME bytes. The smoke outcome is not relabelled.
    """
    intake._require(agent.target == tools.WINDOWS_TARGET,
                    "Windows runtime evidence belongs to another target")
    smoke = agent.smoke
    runtime = smoke.get("vcRuntime") if type(smoke) is dict else None
    intake._require(type(runtime) is dict and runtime.get("status") == "PASS",
                    "the Windows smoke did not report a passed runtime probe")
    loaded = runtime.get("loaded")
    intake._require(
        type(loaded) is list and bool(loaded)
        and all(type(item) is str and bool(item) for item in loaded),
        "the Windows smoke runtime probe listed no loaded runtime files",
    )
    intake._require(len(set(loaded)) == len(loaded),
                    "the Windows smoke runtime probe listed a runtime file more than once")
    reported = runtime.get("sha256")
    intake._require(intake._matches(intake.SHA, reported),
                    "the Windows smoke runtime probe reported no runtime digest")
    targets = {}
    for file in plan["files"]:
        pin = (file["sha256"], file["bytes"])
        for within in file["targets"]:
            intake._require(within not in targets,
                            "the reviewed runtime plan lists a path more than once")
            targets[within] = pin
    rows = {row["path"]: row for row in agent.inventory}
    digests = set()
    for within in loaded:
        pin = targets.get(within)
        intake._require(
            pin is not None,
            f"the Windows smoke reported a runtime load outside the reviewed "
            f"plan: {within!r}",
        )
        row = rows.get(within)
        intake._require(
            row is not None,
            f"the Windows smoke reported a runtime file not in the verified "
            f"tree: {within!r}",
        )
        path = agent.root.joinpath(*within.split("/"))
        try:
            size, digest = tools._file_digest(path, tools.MAX_TOOL_BYTES)
        except (OSError, tools.Refused):
            raise Refused(
                f"the Windows runtime file {within!r} cannot be measured") from None
        intake._require(
            digest == pin[0] and pin[1] in (None, size)
            and digest == row["sha256"] and size == row["size"],
            f"the Windows runtime file {within!r} differs from the reviewed "
            "runtime plan or the verified tree",
        )
        digests.add(digest)
    intake._require(
        len(digests) == 1 and digests == {reported},
        "the Windows smoke runtime digest does not match the measured runtime files",
    )


def _require_artifact_independence(*records):
    identifiers, names = set(), set()
    for record in records:
        if type(record) is package.ArtifactPin:
            identifier, name = record.artifact_id, record.name
        else:
            identifier, name = record.get("id"), record.get("name")
        intake._require(intake._positive(identifier)
                        and type(name) is str and bool(name),
                        "invalid agent artifact identity")
        intake._require(identifier not in identifiers and name not in names,
                        "selected agent artifacts must be unique and independent")
        identifiers.add(identifier)
        names.add(name)
