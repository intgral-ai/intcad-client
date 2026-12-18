"""Control-only same-run package input jobs: inputs_linux/windows/macos.

The jobs run on Jammy control runners with ``actions: read`` and
``contents: read``. They validate the protected release context, load one
same-run desktop lane through ``package_inputs.load_inputs`` and its agent
through ``agent_inputs.load_agent_inputs``, export the admitted commit from
Git objects, and assemble the T7.3 package inputs from the trusted control
tool lock. No candidate program, script or smoke runs here. The programs
started are Git object reads (the admitted commit's objects); for the Linux
tar prediction, the measured Jammy ``tar`` and ``gzip``; and, when a pinned
packaging tool is distributed as a zstd-compressed ``.deb``, the host
``zstd`` after it is copied privately and its bytes are verified against the
lock's ``zstd`` executable pin (the existing ``package_tools`` bootstrap, run
with its minimal ``PATH``/``LANG`` environment). The GitHub artifact reader
(given the workflow read token in the step environment only) is separate from
the credential-free packaging tool downloads.

The assembled handoff raw bytes are measured into the trusted
``handoff_sha256`` step output. The pins step receives that digest explicitly
from ``steps.assemble.outputs`` and verifies the raw file before parsing or
validating any field; its pre-emission checks also require the handoff and
publish member sets to equal :func:`member_set` and cross-check the embedded
approval, evidence, inventory and manifest documents against the handoff's
binding, source and artifact pins.

One outer artifact per lane is uploaded with ``compression-level: 0`` from the
private ``publish`` directory. Its files are the inner members of the outer
ZIP; the existing ZIP archives are copied byte-for-byte with their POSIX modes
preserved:

* ``linux`` (``intcad-package-inputs-linux``): ``approval-tar.zip``,
  ``approval-deb.zip``, ``approval-rpm.zip``, ``approval-appimage.zip``,
  ``approval-arch.zip``; one shared ``auxiliary.zip``; for tar/deb/rpm/appimage
  the five ``evidence-<kind>-<document>.json`` files and
  ``inventory-<kind>.json``; for arch ``evidence-arch-toolchain.json``. The
  shared staged tree is also bound by its measured identity and the predicted
  tarball pin for T7.4c (Flatpak) to reconstruct it independently.
* ``msi`` (``intcad-package-inputs-msi``): ``approval-msi.zip``, the five
  ``evidence-msi-<document>.json`` files and ``inventory-msi.json``.
* ``dmg`` (``intcad-package-inputs-dmg``): only ``stage-manifest.json``.
  ``stage_dmg`` is called; Apple's tools are never planned or acquired.

The ``pins`` job output is compact deterministic JSON
(``intcad-client-package-inputs-pins``) carrying the run ID, attempt, workflow
SHA, binding digest, source/tool-lock/version/date, original artifact pins
(admission, payload, receipt, agent tree, optional native smoke), the exact
outer upload artifact ID and digest (distinct from every inner ZIP digest),
the exact inner member names and hashes, and per-format approval JSON digests
(or the DMG stage manifest digest). T8 lane consumers read this pins document,
verify the outer artifact bytes and every inner member hash, and unwrap the
named approval ZIP before feeding the lane's existing readers. T7.4c/d use the
Linux ``stage.identity``, ``stage.auxiliarySha256``, ``stage.predictedTarball``
and original artifact pins to reconstruct the identical stage and tar rather
than receiving loose executable files.
"""

import argparse
import json
import os
from pathlib import Path
import re
import stat
import sys
from types import MappingProxyType

import agent_inputs
import linux_build_payload as payload
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import package_assemble
import package_assemble_fanout
import package_assemble_native
import package_inputs
import package_tools
import release_rehearsal as rehearsal
import native_package_workflow as native_workflow
import build_info_record


Refused = intake.Refused


class _ArgumentRefused(Refused):
    """Invalid command-line arguments print only the fixed category."""


class _RefusingArgumentParser(argparse.ArgumentParser):
    """Argument errors become fixed refusals without usage or argv output.

    Help is deliberately converged with other argument errors: ``-h`` and
    ``--help`` are not registered, so they also produce the fixed refusal
    category and return 1 instead of printing usage or raising SystemExit.
    """

    def __init__(self, *args, **kwargs):
        kwargs["add_help"] = False
        super().__init__(*args, **kwargs)

    def error(self, message):
        raise _ArgumentRefused("invalid command line")

    def exit(self, status=0, message=None):
        raise _ArgumentRefused("invalid command line")


CALLER_WORKFLOW_REF = (
    f"{payload.REPOSITORY}/.github/workflows/"
    "desktop-release.yml@refs/heads/main")
LANES = ("linux", "msi", "dmg")
PINS_LANES = (*LANES, "flatpak")
LINUX_FORMATS = ("tar", "deb", "rpm", "appimage", "arch")
ARTIFACT_NAMES = MappingProxyType({
    "linux": "intcad-package-inputs-linux",
    "msi": "intcad-package-inputs-msi",
    "dmg": "intcad-package-inputs-dmg",
    "flatpak": "intcad-package-inputs-flatpak",
})
FLATPAK_EVIDENCE_KEYS = ("runtimeAbi", "toolchain")
FLATPAK_RUNTIME_ARTIFACT = "intcad-flatpak-runtime-check"
FLATPAK_GIT_SOURCE_ARTIFACT = "intcad-git-source"
FLATPAK_RUNTIME_MEMBERS = frozenset({"runtime.json", "extra.tar"})
AUXILIARY_MEMBER = "auxiliary.zip"
MANIFEST_MEMBER = "stage-manifest.json"
EVIDENCE_LIMIT = 64 * 1024 * 1024
MSI_APPROVAL_BYTES = 16 * 1024 * 1024
MAX_HANDOFF_BYTES = 1024 * 1024
MEMBER_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,127}")
DECIMAL = re.compile(r"[1-9][0-9]{0,19}")
STABLE = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+")
PLACEHOLDER = "intcad-client-package-inputs"
PINS_KIND = "intcad-client-package-inputs-pins"

TOKEN_ENV = "INTCAD_PACKAGE_INPUTS_TOKEN"
LANE_ENV = "INTCAD_PACKAGE_INPUTS_LANE"
CONTROL_ENV = "INTCAD_PACKAGE_INPUTS_CONTROL"
REPOSITORY_ENV = "INTCAD_PACKAGE_INPUTS_REPOSITORY"
POLICY_ENV = "INTCAD_PACKAGE_INPUTS_POLICY_ENABLED"
ADMIT_SOURCE_ENV = "INTCAD_PACKAGE_INPUTS_ADMIT_SOURCE_COMMIT"
UPLOAD_ID_ENV = "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_ID"
UPLOAD_DIGEST_ENV = "INTCAD_PACKAGE_INPUTS_UPLOAD_ARTIFACT_DIGEST"
HANDOFF_SHA_ENV = "INTCAD_PACKAGE_INPUTS_HANDOFF_SHA256"
REFUSED_MESSAGE = (
    "Package inputs refused: invalid or mismatched release inputs.")
FAILED_MESSAGE = "Package inputs failed: unexpected control error."
_FIXED_REASON = re.compile(r"[A-Za-z0-9][A-Za-z0-9 ,.:;()'_-]{0,240}")


def _refusal_message(error):
    if isinstance(error, _ArgumentRefused):
        return REFUSED_MESSAGE
    reason = str(error)
    if (_FIXED_REASON.fullmatch(reason) is not None
            and "/" not in reason and "\\" not in reason
            and "://" not in reason and "@" not in reason):
        return f"{REFUSED_MESSAGE} {reason}"
    return REFUSED_MESSAGE


ADMISSION_ENV = MappingProxyType({
    key: f"ADMISSION_{key.upper()}"
    for key in package_inputs.ADMISSION_OUTPUT_NAMES
})
BUILD_ENV = MappingProxyType({
    key: f"BUILD_{key.upper()}"
    for key in package_inputs.BUILD_OUTPUT_NAMES
})
LINUX_ENV = MappingProxyType({
    key: f"LINUX_{key.upper()}"
    for key in package_inputs.LINUX_OUTPUT_NAMES
})
NATIVE_ENV = MappingProxyType({
    key: f"NATIVE_{key.upper()}"
    for key in package_inputs.NATIVE_OUTPUT_NAMES
})
AGENT_ENV = MappingProxyType({
    key: f"AGENT_{key.upper()}"
    for key in agent_inputs.AGENT_OUTPUT_NAMES
})
SMOKE_ENV = MappingProxyType({
    "artifact_id": "SMOKE_ARTIFACT_ID",
    "artifact_digest": "SMOKE_ARTIFACT_DIGEST",
    "tree_sha256": "SMOKE_TREE_SHA256",
    "smoke_sha256": "SMOKE_SHA256",
})


def approval_member(kind):
    return f"approval-{kind}.zip"


def evidence_member(kind, key):
    _require(type(key) is str and MEMBER_NAME.fullmatch(key) is not None,
             "invalid evidence member name")
    return f"evidence-{kind}-{key}.json"


def inventory_member(kind):
    return f"inventory-{kind}.json"


LINUX_EVIDENCE_KEYS = ("releasePlatform", "clientValidation",
                       "noticeDisposition", "agentDisposition", "toolchain")


def _require(condition, message):
    intake._require(condition, message)


def member_set(lane):
    """Return the exact inner member allowlist for one lane's outer upload."""
    _require(lane in PINS_LANES, "invalid package input lane")
    if lane == "flatpak":
        return {approval_member("flatpak"),
                evidence_member("flatpak", "runtimeAbi"),
                evidence_member("flatpak", "toolchain")}
    if lane == "linux":
        members = {AUXILIARY_MEMBER}
        for kind in LINUX_FORMATS:
            members.add(approval_member(kind))
            keys = ("toolchain",) if kind == "arch" else LINUX_EVIDENCE_KEYS
            members |= {evidence_member(kind, key) for key in keys}
            if kind != "arch":
                members.add(inventory_member(kind))
        return members
    if lane == "msi":
        members = {approval_member("msi"), inventory_member("msi")}
        members |= {evidence_member("msi", key)
                    for key in LINUX_EVIDENCE_KEYS}
        return members
    return {MANIFEST_MEMBER}


def member_limits(lane):
    """Return the exact size limit of each inner member for one lane.

    This is the single source for the producer's copies and publish validation
    and for downstream consumers such as ``payload_record``.  Approval-archive
    ZIPs carry the complete native approval tree (up to the native payload ZIP
    limit for MSI and the Linux transport limit for Linux); the inner
    ``approval.json``, DMG manifest and evidence documents keep their own
    unchanged limits.
    """
    _require(lane in PINS_LANES, "invalid package input lane")
    limits = {}
    for name in member_set(lane):
        if name.startswith("approval-"):
            limits[name] = (
                native_workflow.ZIP_LIMIT if lane == "msi"
                else intake.MAX_APPROVAL_ARCHIVE_BYTES)
        elif name == AUXILIARY_MEMBER:
            limits[name] = intake.MAX_AUXILIARY_ARCHIVE_BYTES
        elif name == MANIFEST_MEMBER:
            limits[name] = package_assemble_native.MAX_STAGE_MANIFEST_BYTES
        else:
            limits[name] = EVIDENCE_LIMIT
    return limits


def upload_limit(lane):
    """Return the outer upload bound derived from the lane member limits."""
    limits = member_limits(lane)
    return sum(limits.values()) + 1024 * 1024


def _validate_flatpak_pins(document, tools_lock):
    import flatpak_git

    upload = document["upload"]
    source_tool = tools_lock.tool(flatpak_git.SOURCE_TOOL)
    _require(intake._matches(intake.SHA, document["bindingSha256"])
             and type(document["version"]) is str
             and STABLE.fullmatch(document["version"]) is not None
             and type(document["sourceDateEpoch"]) is str
             and DECIMAL.fullmatch(document["sourceDateEpoch"]) is not None
             and intake._matches(intake.SHA, document["toolLockSha256"]),
             "invalid Flatpak inputs pins version or digest")
    source = document["source"]
    _require(type(source) is dict
             and set(source) == {"revision", "tree", "lockSha256"}
             and intake._matches(intake.COMMIT, source["revision"])
             and intake._matches(intake.COMMIT, source["tree"])
             and intake._matches(intake.SHA, source["lockSha256"]),
             "invalid Flatpak inputs pins source")
    artifacts = document["artifacts"]
    _require(type(artifacts) is dict
             and set(artifacts) == {"admission", "payload", "receipt",
                                    "agentTree"},
             "invalid Flatpak inputs pins artifact pins")
    for label, pin in artifacts.items():
        _pin_dict(pin, label)
    if "reuse" in document:
        import payload_reuse
        reuse = payload_reuse.validate_reuse_document(document["reuse"])
        original = reuse["originalPins"]["lanes"]["linux"]
        _require(reuse["sourceRunId"] != document["run"]["id"]
                 and artifacts["payload"] == original["payload"]
                 and artifacts["receipt"] == original["receipt"],
                 "Flatpak inputs pins reuse differs from its original pins")
    agent = document["agent"]
    _require(type(agent) is dict
             and set(agent) == {"lane", "platform", "target", "treeSha256",
                                "recordSha256"}
             and agent["lane"] == "linux"
             and (agent["platform"], agent["target"])
             == package_assemble.LANE_PLATFORMS["linux"]
             and intake._matches(intake.SHA, agent["treeSha256"])
             and intake._matches(intake.SHA, agent["recordSha256"]),
             "invalid Flatpak inputs pins agent")
    members = document["members"]
    _require(type(members) is dict
             and set(members) == member_set("flatpak")
             and all(type(name) is str and intake._matches(intake.SHA, digest)
                     for name, digest in members.items()),
             "invalid Flatpak inputs pins members")
    formats = document["formats"]
    _require(type(formats) is dict and set(formats) == {"flatpak"},
             "invalid Flatpak inputs pins formats")
    record = formats["flatpak"]
    _require(type(record) is dict
             and set(record) == {
                 "approvalMember", "approvalArchiveSha256", "approvalSha256",
                 "approvalArtifact", "evidence"}
             and record["approvalMember"] == approval_member("flatpak")
             and record["approvalArchiveSha256"]
             == members.get(record["approvalMember"])
             and intake._matches(intake.SHA, record["approvalSha256"])
             and record["approvalArtifact"] == "intcad-flatpak-approval",
             "invalid Flatpak inputs pins format record")
    evidence = record["evidence"]
    _require(type(evidence) is dict
             and set(evidence) == set(FLATPAK_EVIDENCE_KEYS),
             "invalid Flatpak inputs pins evidence record")
    for key, row in evidence.items():
        _require(type(row) is dict and set(row) == {"member", "sha256"}
                 and row["member"] == evidence_member("flatpak", key)
                 and row["sha256"] == members.get(row["member"]),
                 "invalid Flatpak inputs pins evidence member")
    _require(({record["approvalMember"]}
              | {row["member"] for row in evidence.values()})
             == set(members),
             "Flatpak inputs pins members differ from their allowlist")
    linux = document["linux"]
    _require(type(linux) is dict
             and set(linux) == {"pinsSha256", "upload", "stage"}
             and intake._matches(intake.SHA, linux["pinsSha256"]),
             "invalid Flatpak inputs pins Linux identity")
    linux_upload = linux["upload"]
    _require(type(linux_upload) is dict
             and set(linux_upload) == {"artifactName", "artifactId", "digest"}
             and linux_upload["artifactName"] == ARTIFACT_NAMES["linux"]
             and type(linux_upload["artifactId"]) is int
             and 0 < linux_upload["artifactId"] < 10**20
             and intake._matches(intake.SHA, linux_upload["digest"]),
             "invalid Flatpak inputs pins Linux upload identity")
    stage = linux["stage"]
    _require(type(stage) is dict
             and set(stage) == {"identity", "auxiliaryMember",
                                "auxiliarySha256", "predictedTarball"}
             and intake._matches(intake.SHA, stage["identity"])
             and stage["auxiliaryMember"] == AUXILIARY_MEMBER
             and intake._matches(intake.SHA, stage["auxiliarySha256"]),
             "invalid Flatpak inputs pins Linux stage")
    predicted = stage["predictedTarball"]
    _require(type(predicted) is dict
             and set(predicted) == {"name", "sha256", "bytes"}
             and type(predicted["name"]) is str
             and predicted["name"]
             == f"intcad-{document['version']}-linux-x86_64.tar.gz"
             and intake._matches(intake.SHA, predicted["sha256"])
             and type(predicted["bytes"]) is int
             and 0 < predicted["bytes"] < 10**20,
             "invalid Flatpak inputs pins predicted tarball")
    runtime = document["runtimeCheck"]
    _require(type(runtime) is dict
             and set(runtime) == {"artifactName", "artifactId", "digest",
                                  "members"}
             and runtime["artifactName"] == FLATPAK_RUNTIME_ARTIFACT
             and type(runtime["artifactId"]) is int
             and 0 < runtime["artifactId"] < 10**20
             and intake._matches(intake.SHA, runtime["digest"])
             and type(runtime["members"]) is dict
             and set(runtime["members"]) == FLATPAK_RUNTIME_MEMBERS
             and all(intake._matches(intake.SHA, value)
                     for value in runtime["members"].values()),
             "invalid Flatpak inputs pins runtime check identity")
    git_source = document["gitSource"]
    _require(type(git_source) is dict
             and set(git_source) == {
                 "tool", "version", "member", "memberSha256", "bytes",
                 "upload"}
             and git_source["tool"] == flatpak_git.SOURCE_TOOL
             and git_source["version"] == flatpak_git.GIT_VERSION
             and git_source["version"] == source_tool.version
             and git_source["member"]
             == f"{flatpak_git.SOURCE_ROOT}.tar.xz"
             and git_source["memberSha256"] == source_tool.sha256
             and type(git_source["bytes"]) is int
             and git_source["bytes"] == source_tool.bytes,
             "invalid Flatpak inputs pins Git source")
    git_upload = git_source["upload"]
    _require(type(git_upload) is dict
             and set(git_upload) == {"artifactName", "artifactId", "digest"}
             and git_upload["artifactName"] == FLATPAK_GIT_SOURCE_ARTIFACT
             and type(git_upload["artifactId"]) is int
             and 0 < git_upload["artifactId"] < 10**20
             and intake._matches(intake.SHA, git_upload["digest"])
             and git_upload["artifactId"] != upload["artifactId"],
             "invalid Flatpak inputs pins Git source upload identity")
    return document


def parse_input_pins(raw_text, lane, context, tools_lock):
    """Parse and strictly validate one same-run lane inputs pins document.

    The pins text is compact deterministic JSON with the exact lane field set,
    the production ``PINS_KIND`` string, this protected run's identity, the
    committed control tool lock and an exact outer upload identity.  Linux,
    MSI and DMG handoff structure and member pins are validated through
    :func:`_validate_handoff`; the Flatpak lane validates its own exact fields
    and member set.  Lane semantics against measured release inputs stay in
    the consuming lane code.  Returns ``(document, raw, sha256)``.
    """
    _require(lane in PINS_LANES, "invalid package input lane")
    _require(type(tools_lock) is package_tools.ToolLock, "invalid tool lock")
    _require(type(raw_text) is str and bool(raw_text),
             f"missing trusted {lane} inputs pins")
    raw = raw_text.encode("utf-8")
    _require(0 < len(raw) <= MAX_HANDOFF_BYTES,
             f"trusted {lane} inputs pins exceed their size limit")
    document = intake._json(raw, f"trusted {lane} inputs pins")
    canonical = json.dumps(document, sort_keys=True, separators=(",", ":"))
    _require(raw_text == canonical,
             f"trusted {lane} inputs pins are not canonical compact JSON")
    if lane == "flatpak":
        keys = {
            "schemaVersion", "kind", "lane", "run", "version",
            "bindingSha256", "source", "sourceDateEpoch",
            "toolLockSha256", "artifacts", "agent", "members",
            "formats", "upload", "linux", "runtimeCheck", "gitSource",
        }
        if type(document) is dict and "reuse" in document:
            import payload_reuse
            payload_reuse.validate_reuse_document(document["reuse"])
            keys.add("reuse")
    else:
        keys = {"schemaVersion", "kind", "lane", "run", "version",
                "bindingSha256", "source", "sourceDateEpoch",
                "toolLockSha256", "artifacts", "agent", "members",
                "formats", "upload"}
        if lane == "linux":
            keys.add("stage")
        if type(document) is dict and "reuse" in document:
            keys.add("reuse")
    _require(type(document) is dict and set(document) == keys,
             f"invalid trusted {lane} inputs pins fields")
    _require(type(document["schemaVersion"]) is int
             and document["schemaVersion"] == 1
             and type(document["kind"]) is str
             and document["kind"] == PINS_KIND
             and document["lane"] == lane,
             f"trusted {lane} inputs pins identity is invalid")
    upload = document["upload"]
    _require(type(upload) is dict
             and set(upload) == {"artifactName", "artifactId", "digest"}
             and upload["artifactName"] == ARTIFACT_NAMES[lane]
             and type(upload["artifactId"]) is int
             and 0 < upload["artifactId"] < 10**20
             and intake._matches(intake.SHA, upload["digest"]),
             f"invalid trusted {lane} inputs upload identity")
    run = document["run"]
    _require(type(run) is dict
             and set(run) == {"id", "attempt", "workflowSha"}
             and type(run["id"]) is int and type(run["attempt"]) is int
             and type(run["workflowSha"]) is str
             and run["id"] == context["run_id"]
             and run["attempt"] == context["attempt"]
             and run["workflowSha"] == context["workflow_sha"],
             f"trusted {lane} inputs pins name another run")
    if lane == "flatpak":
        _validate_flatpak_pins(document, tools_lock)
    else:
        handoff = {key: value for key, value in document.items()
                   if key != "upload"}
        handoff["artifactName"] = upload["artifactName"]
        handoff["kind"] = PLACEHOLDER
        _validate_handoff(handoff, lane)
    _require(document["toolLockSha256"] == tools_lock.sha256,
             f"trusted {lane} inputs pins name another tool lock")
    return document, raw, intake._sha(raw)


def verify_input_upload(reader, context, document, destination, *, now,
                        min_lifetime):
    """Measure one pinned outer inputs upload by ID and match every member.

    The live listing record must uniquely match the pinned name, ID, digest
    and run.  The archive is downloaded by ID with :func:`upload_limit` and
    its exact inner members are streamed through
    :func:`intake._measure_zip_entries` under :func:`member_limits` and matched
    to the pinned member digests.  Returns the measured ``ArtifactPin``.
    """
    lane = document["lane"]
    _require(lane in PINS_LANES, "invalid package input lane")
    upload = document["upload"]
    _require(type(upload) is dict
             and set(upload) == {"artifactName", "artifactId", "digest"}
             and upload["artifactName"] == ARTIFACT_NAMES[lane]
             and type(upload["artifactId"]) is int
             and 0 < upload["artifactId"] < 10**20
             and intake._matches(intake.SHA, upload["digest"]),
             f"invalid trusted {lane} inputs upload identity")
    purpose = context.get("purpose", "release")
    records = package_inputs._artifact_listing(reader, context["run_id"])
    record = package_inputs._located_artifact(
        records, upload["artifactName"], artifact_id=upload["artifactId"],
        digest=upload["digest"], run_id=context["run_id"],
        workflow_sha=context["workflow_sha"], purpose=purpose)
    destination = Path(destination)
    destination.parent.mkdir(parents=True, exist_ok=True)
    _, actual = package_inputs._download_checked(
        reader, record, upload["artifactName"], upload_limit(lane),
        destination, context, now=now, min_lifetime=min_lifetime)
    limits = member_limits(lane)
    _require(type(document["members"]) is dict
             and set(document["members"]) == set(limits),
             f"trusted {lane} inputs members differ from their pins")
    measured = intake._measure_zip_entries(
        destination, limits, label=f"trusted {lane} inputs outer archive")
    _require(measured == document["members"],
             f"trusted {lane} inputs outer members differ from their pins")
    return package_inputs._artifact_pin(actual)


def _lane(environ):
    lane = environ.get(LANE_ENV)
    _require(lane in LANES, "invalid package input lane")
    return lane


def _number_env(environ, name):
    value = environ.get(name)
    _require(type(value) is str and DECIMAL.fullmatch(value) is not None,
             f"invalid {name}")
    return int(value)


def _pattern_env(environ, name, pattern):
    value = environ.get(name)
    _require(type(value) is str and pattern.fullmatch(value) is not None,
             f"invalid {name}")
    return value


def _trusted_context(environ):
    """Validate the protected release caller, run workspace and policy switch."""
    run_id = _number_env(environ, "GITHUB_RUN_ID")
    attempt = _number_env(environ, "GITHUB_RUN_ATTEMPT")
    workflow_sha = _pattern_env(environ, "GITHUB_WORKFLOW_SHA", re.compile(
        intake.COMMIT))
    _require(attempt == 1, "package inputs require the first attempt")
    caller_ref = environ.get("GITHUB_WORKFLOW_REF")
    _require(caller_ref in (CALLER_WORKFLOW_REF, rehearsal.REHEARSAL_CALLER_REF),
             "package inputs require the protected release caller")
    try:
        caller = rehearsal.purpose_from_environ(environ)
    except ValueError as error:
        raise Refused(str(error)) from None
    lane_env = environ.get(LANE_ENV)
    if caller["purpose"] == "rehearsal" and lane_env:
        _require(lane_env in ("linux", "msi", "dmg")
                 and lane_env == caller["lane"],
                 "package inputs lane differs from the rehearsal lane")
    _require(environ.get("GITHUB_EVENT_NAME") in (
        "workflow_dispatch", "workflow_call"),
        "package inputs require a protected dispatch or call")
    _require(environ.get("GITHUB_REPOSITORY") == payload.REPOSITORY
             and _number_env(environ, "GITHUB_REPOSITORY_ID")
             == payload.REPOSITORY_ID,
             "wrong package input repository")
    _require(environ.get("GITHUB_REF") == "refs/heads/main"
             and environ.get("GITHUB_REF_PROTECTED") == "true",
             "package inputs require protected main")
    _require(_number_env(environ, "GITHUB_ACTOR_ID") == payload.ACTOR_ID,
             "wrong package input actor")
    _require(environ.get(POLICY_ENV) == "true",
             "the versioned packaging policy is not enabled")
    return {"run_id": run_id, "attempt": attempt,
            "workflow_sha": workflow_sha,
            "purpose": caller["purpose"], "lane": caller["lane"]}


def _path_env(environ, name, label):
    value = environ.get(name)
    _require(type(value) is str and os.path.isabs(value),
             f"{label} path must be absolute")
    path = Path(value)
    _require(path.exists() and path.is_dir() and not path.is_symlink(),
             f"{label} directory is missing")
    return path


def _work_root(environ, lane, *, create):
    runner_temp = _path_env(environ, "RUNNER_TEMP", "runner temporary")
    root = runner_temp / f"intcad-package-inputs-{lane}"
    _require(not root.is_symlink(), "package input work directory is a link")
    if create:
        try:
            root.mkdir(mode=0o700)
        except FileExistsError:
            raise Refused("package input work directory already exists") from None
        except OSError:
            raise Refused("package input work directory cannot be created") from None
        os.chmod(root, 0o700)
    else:
        _require(root.is_dir() and not root.is_symlink(),
                 "package input work directory is missing")
        info = root.lstat()
        _require(stat.S_ISDIR(info.st_mode)
                 and not (stat.S_IMODE(info.st_mode) & 0o077),
                 "package input work directory is not private")
    return root


def _write_outputs(environ, values):
    path = environ.get("GITHUB_OUTPUT")
    _require(type(path) is str and os.path.isabs(path),
             "missing step output path")
    lines = []
    for key, value in values.items():
        _require(type(key) is str and re.fullmatch(r"[a-z][a-z0-9_]*", key)
                 is not None, "invalid step output name")
        _require(type(value) is str and "\n" not in value
                 and "\r" not in value and "\x00" not in value,
                 "invalid step output value")
        lines.append(f"{key}={value}\n")
    with open(path, "a", encoding="utf-8") as output:
        output.writelines(lines)


def _collect_outputs(environ, mapping, label, *, allow_empty_missing=()):
    """Read one exact upstream output set; only cache_handoff may be absent/empty."""
    result = {}
    for key, name in mapping.items():
        if key in allow_empty_missing:
            value = environ.get(name, "")
            _require(type(value) is str, f"invalid {label} output {key}")
            _require(value == "",
                     f"{label} handed over a warm compiler cache")
            result[key] = ""
            continue
        _require(name in environ, f"{label} workflow output {key} is missing")
        value = environ[name]
        _require(type(value) is str and bool(value),
                 f"{label} workflow output {key} is empty")
        result[key] = value
    return result


def _locators(environ, lane):
    admission = _collect_outputs(environ, ADMISSION_ENV, "release admission")
    if lane == "linux":
        build = _collect_outputs(
            environ, BUILD_ENV, "Linux build",
            allow_empty_missing=("cache_handoff",))
        linux = _collect_outputs(environ, LINUX_ENV, "Linux payload")
        return {"admission": admission, "build": build, "linux": linux}
    native = _collect_outputs(
        environ, NATIVE_ENV, f"{lane} payload",
        allow_empty_missing=("cache_handoff",))
    return {"admission": admission, lane: native}


def _agent_locators(environ, lane):
    agent = _collect_outputs(environ, AGENT_ENV, "agent tree")
    if lane == "linux":
        return {"agent": agent}
    smoke = _collect_outputs(environ, SMOKE_ENV, "agent smoke")
    return {"agent": agent, "smoke": smoke}


def _copy_checked(source, destination, *, limit, expected=None,
                  label="package input file"):
    _require(isinstance(source, Path) and source.is_absolute(),
             f"{label} source must be absolute")
    _require(isinstance(destination, Path) and destination.is_absolute(),
             f"{label} destination must be absolute")
    descriptor = None
    try:
        with producer._regular(source) as stream:
            before = os.fstat(stream.fileno())
            _require(before.st_nlink == 1, f"{label} must be a single-link file")
            _require(0 < before.st_size <= limit,
                     f"{label} exceeds its size limit")
            descriptor = os.open(
                destination, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(descriptor, "wb") as output:
                descriptor = None
                size, digest = producer._measure(stream, output, limit)
                output.flush()
                os.fchmod(output.fileno(), 0o644)
            _require(size == before.st_size, f"{label} changed while copying")
    except Refused:
        raise
    except (OSError, producer.Refused):
        raise Refused(f"{label} is unavailable") from None
    _require(expected is None or digest == expected,
             f"{label} differs from its measured digest")
    return size, digest


class _Publisher:
    """The explicit allowlist of inner members uploaded for one lane."""

    def __init__(self, path):
        package_assemble._new_directory(path)
        os.chmod(path, 0o700)
        self.path = path
        self.members = {}

    def add_file(self, member, source, *, limit, expected=None, label):
        _require(type(member) is str
                 and MEMBER_NAME.fullmatch(member) is not None,
                 "invalid package input member name")
        _require(member not in self.members,
                 "duplicate package input member")
        destination = self.path / member
        size, digest = _copy_checked(
            source, destination, limit=limit, expected=expected, label=label)
        self.members[member] = digest
        return size, digest

    def finish(self):
        _require(set(os.listdir(self.path)) == set(self.members),
                 "package input publish directory differs from its allowlist")
        for name in self.members:
            path = self.path / name
            info = path.lstat()
            _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                     "package input member is not a regular file")
        return dict(sorted(self.members.items()))


def _approval_document(archive, expected_sha256, *, limit, label):
    raw = intake._read_zip_member(archive, "approval.json", limit)
    _require(intake._sha(raw) == expected_sha256,
             f"{label} approval JSON digest mismatch")
    return intake._json(raw, f"{label} approval")


def _agent_record(agent):
    record = {
        "lane": agent.lane,
        "platform": agent.platform,
        "target": agent.target,
        "treeSha256": agent.tree_sha256,
        "recordSha256": agent.record_sha256,
    }
    if agent.smoke_sha256 is not None:
        record["smokeSha256"] = agent.smoke_sha256
    return record


def _artifact_pins(lane_input, agent):
    pins = {
        "admission": package_assemble._pin_dict(
            lane_input.shared.admission_artifact, label="admission artifact"),
        "payload": package_assemble._pin_dict(
            lane_input.payload_artifact, label="payload artifact"),
        "receipt": package_assemble._pin_dict(
            lane_input.receipt, label="receipt artifact"),
        "agentTree": package_assemble._pin_dict(
            agent.tree_artifact, label="agent tree artifact"),
    }
    if agent.smoke_artifact is not None:
        pins["agentSmoke"] = package_assemble._pin_dict(
            agent.smoke_artifact, label="agent smoke artifact")
    return pins


def _format_record(publisher, kind, artifacts, *, approval_limit):
    member = approval_member(kind)
    limits = None if kind == "flatpak" else member_limits(
        "msi" if kind == "msi" else "linux")
    if hasattr(artifacts, "kit_archive"):
        archive, archive_expected = (
            artifacts.kit_archive, artifacts.kit_archive_sha256)
    else:
        archive, archive_expected = (
            artifacts.archive, artifacts.archive_sha256)
    archive_limit = (
        limits[member] if limits is not None
        else intake.MAX_APPROVAL_ARCHIVE_BYTES)
    _, archive_digest = publisher.add_file(
        member, archive, expected=archive_expected,
        limit=archive_limit, label=f"{kind} approval archive")
    approval = _approval_document(
        publisher.path / member, artifacts.approval_sha256,
        limit=approval_limit, label=kind)
    record = {
        "approvalMember": member,
        "approvalArchiveSha256": archive_digest,
        "approvalSha256": artifacts.approval_sha256,
        "approvalArtifact": artifacts.approval_artifact,
        "evidence": {},
    }
    for key in sorted(artifacts.evidence):
        path = artifacts.evidence[key]
        evidence_key = evidence_member(kind, key)
        _, digest = publisher.add_file(
            evidence_key, path,
            limit=(limits[evidence_key] if limits is not None
                   else EVIDENCE_LIMIT),
            label=f"{kind} evidence {key}")
        record["evidence"][key] = {"member": evidence_key, "sha256": digest}
        if kind in ("tar", "deb", "rpm", "appimage"):
            _require(approval.get("evidence", {}).get(key) == digest,
                     f"{kind} evidence differs from its approval")
    if hasattr(artifacts, "inventory"):
        inventory_key = inventory_member(kind)
        _, digest = publisher.add_file(
            inventory_key, artifacts.inventory,
            limit=(limits[inventory_key] if limits is not None
                   else EVIDENCE_LIMIT),
            label=f"{kind} inventory")
        record["inventory"] = {"member": inventory_key, "sha256": digest}
    return record


def _assemble_linux(lane_input, agent, tools_lock, candidate, root,
                    publisher, *, opener, image):
    staged = package_assemble.stage(
        lane_input, agent, root / "stage", source=candidate)
    artifacts_by_kind = {}
    for kind in ("tar", "deb", "rpm", "appimage"):
        artifacts = package_assemble.assemble(
            kind, lane_input, agent, tools_lock, root / f"asm-{kind}",
            source=candidate, staged=staged, opener=opener, image=image)
        _require(
            artifacts.auxiliary_archive == staged.auxiliary_archive
            and artifacts.auxiliary_archive_sha256
            == staged.auxiliary_archive_sha256,
            "Linux lane used another auxiliary archive")
        artifacts_by_kind[kind] = artifacts
    predicted = package_assemble_fanout.predict_tarball(
        artifacts_by_kind["tar"], lane_input, root / "predict-tarball")
    _require(intake._matches(intake.SHA, predicted.sha256)
             and type(predicted.bytes) is int and predicted.bytes > 0,
             "invalid predicted Linux tarball identity")
    artifacts_by_kind["arch"] = package_assemble.assemble(
        "arch", lane_input, agent, tools_lock, root / "asm-arch",
        source=candidate, staged=staged, tarball=predicted, opener=opener,
        image=image)
    _, auxiliary_digest = publisher.add_file(
        AUXILIARY_MEMBER, staged.auxiliary_archive,
        expected=staged.auxiliary_archive_sha256,
        limit=member_limits("linux")[AUXILIARY_MEMBER],
        label="Linux shared auxiliary archive")
    formats = {}
    for kind in LINUX_FORMATS:
        formats[kind] = _format_record(
            publisher, kind, artifacts_by_kind[kind], approval_limit=(
                package_assemble_fanout.MAX_APPROVAL_BYTES
                if kind == "arch" else intake.MAX_APPROVAL_BYTES))
    arch_approval = _approval_document(
        publisher.path / approval_member("arch"),
        artifacts_by_kind["arch"].approval_sha256,
        limit=package_assemble_fanout.MAX_APPROVAL_BYTES, label="arch")
    _require(arch_approval.get("tarballSha256") == predicted.sha256,
             "arch approval names another predicted tarball")
    stage = {
        "identity": staged.identity,
        "auxiliaryMember": AUXILIARY_MEMBER,
        "auxiliarySha256": auxiliary_digest,
        "predictedTarball": {
            "name": predicted.name, "sha256": predicted.sha256,
            "bytes": predicted.bytes,
        },
    }
    return formats, stage


def _assemble_msi(lane_input, agent, tools_lock, candidate, root, publisher, *,
                  opener, image):
    artifacts = package_assemble.assemble(
        "msi", lane_input, agent, tools_lock, root / "asm-msi",
        source=candidate, opener=opener, image=image)
    record = _format_record(
        publisher, "msi", artifacts, approval_limit=MSI_APPROVAL_BYTES)
    return {"msi": record}


def _assemble_dmg(lane_input, agent, tools_lock, candidate, root, publisher):
    staged = package_assemble_native.stage_dmg(
        lane_input, agent, tools_lock, root / "dmg-stage", source=candidate)
    dmg_root = root / "dmg-stage" / "dmg"
    _require(not (dmg_root / "kit").exists()
             and not (dmg_root / "tools").exists(),
             "DMG staging acquired Apple tools")
    manifest_limit = member_limits("dmg")[MANIFEST_MEMBER]
    size, digest = publisher.add_file(
        MANIFEST_MEMBER, staged.manifest,
        expected=staged.manifest_sha256,
        limit=manifest_limit, label="DMG stage manifest")
    raw = intake._read_regular(
        publisher.path / MANIFEST_MEMBER, manifest_limit,
        "DMG stage manifest")
    document = intake._json(raw, "DMG stage manifest")
    _require(type(document) is dict and document.get("format") == "dmg"
             and document.get("bindingSha256")
             == lane_input.shared.binding_sha256,
             "DMG stage manifest is not bound to this release")
    return {"dmg": {
        "manifestMember": MANIFEST_MEMBER,
        "manifestSha256": digest,
        "manifestBytes": size,
    }}


def _pin_dict(value, label):
    _require(type(value) is dict
             and set(value) == {"name", "artifactId", "digest", "size"},
             f"invalid {label} pin")
    _require(type(value["name"]) is str and bool(value["name"])
             and type(value["artifactId"]) is int and value["artifactId"] > 0
             and intake._matches(intake.SHA, value["digest"])
             and type(value["size"]) is int and 0 < value["size"] < 10**20,
             f"invalid {label} pin")
    return value


def _validate_handoff(handoff, lane):
    """Validate the measured handoff structure and every inner reference."""
    _require(type(handoff) is dict, "invalid package input handoff")
    keys = {"schemaVersion", "kind", "lane", "run", "version",
            "bindingSha256", "source", "sourceDateEpoch", "toolLockSha256",
            "artifactName", "artifacts", "agent", "members", "formats"}
    if lane == "linux":
        keys.add("stage")
    import payload_reuse
    reuse = None
    if "reuse" in handoff:
        keys.add("reuse")
        reuse = payload_reuse.validate_reuse_document(handoff["reuse"])
    _require(set(handoff) == keys, "invalid package input handoff fields")
    _require(type(handoff["schemaVersion"]) is int
             and handoff["schemaVersion"] == 1
             and handoff["kind"] == PLACEHOLDER
             and handoff["lane"] == lane,
             "invalid package input handoff identity")
    run = handoff["run"]
    _require(type(run) is dict
             and set(run) == {"id", "attempt", "workflowSha"}
             and type(run["id"]) is int and run["id"] > 0
             and type(run["attempt"]) is int and run["attempt"] == 1
             and intake._matches(intake.COMMIT, run["workflowSha"]),
             "invalid package input handoff run")
    _require(type(handoff["version"]) is str
             and STABLE.fullmatch(handoff["version"]) is not None,
             "invalid package input handoff version")
    _require(intake._matches(intake.SHA, handoff["bindingSha256"])
             and intake._matches(intake.SHA, handoff["toolLockSha256"]),
             "invalid package input handoff digest")
    source = handoff["source"]
    _require(type(source) is dict
             and set(source) == {"revision", "tree", "lockSha256"}
             and intake._matches(intake.COMMIT, source["revision"])
             and intake._matches(intake.COMMIT, source["tree"])
             and intake._matches(intake.SHA, source["lockSha256"]),
             "invalid package input handoff source")
    epoch = handoff["sourceDateEpoch"]
    _require(type(epoch) is str and DECIMAL.fullmatch(epoch) is not None
             and 0 < int(epoch)
             <= build_info_record.LAST_FOUR_DIGIT_YEAR,
             "invalid package input handoff source date")
    _require(handoff["artifactName"] == ARTIFACT_NAMES[lane],
             "invalid package input handoff artifact name")
    artifacts = handoff["artifacts"]
    _require(type(artifacts) is dict
             and set(artifacts) in (
                 {"admission", "payload", "receipt", "agentTree"},
                 {"admission", "payload", "receipt", "agentTree",
                  "agentSmoke"}),
             "invalid package input handoff artifact pins")
    _require((lane == "linux") == ("agentSmoke" not in artifacts),
             "package input handoff artifact pins do not name this lane")
    for label, pin in artifacts.items():
        _pin_dict(pin, label)
    if reuse is not None:
        original = reuse["originalPins"]["lanes"][lane]
        _require(reuse["sourceRunId"] != handoff["run"]["id"]
                 and artifacts["payload"] == original["payload"]
                 and artifacts["receipt"] == original["receipt"],
                 "package input handoff reuse differs from its original pins")
    agent_record = handoff["agent"]
    agent_keys = {"lane", "platform", "target", "treeSha256",
                  "recordSha256"} | (
        set() if lane == "linux" else {"smokeSha256"})
    _require(type(agent_record) is dict
             and set(agent_record) == agent_keys
             and agent_record["lane"] == lane
             and (agent_record["platform"], agent_record["target"])
             == package_assemble.LANE_PLATFORMS[lane]
             and intake._matches(intake.SHA, agent_record["treeSha256"])
             and intake._matches(intake.SHA, agent_record["recordSha256"])
             and (lane == "linux"
                  or intake._matches(intake.SHA, agent_record["smokeSha256"])),
             "invalid package input handoff agent")
    members = handoff["members"]
    _require(type(members) is dict and bool(members),
             "invalid package input handoff members")
    for name, digest in members.items():
        _require(type(name) is str and MEMBER_NAME.fullmatch(name) is not None
                 and intake._matches(intake.SHA, digest),
                 "invalid package input handoff member")
    _require(set(members) == member_set(lane),
             "package input handoff members differ from the lane allowlist")
    formats = handoff["formats"]
    expected_kinds = (set(LINUX_FORMATS) if lane == "linux"
                      else {lane})
    _require(type(formats) is dict and set(formats) == expected_kinds,
             "package input handoff formats do not name this lane")
    referenced = set()
    for kind, record in formats.items():
        _require(type(record) is dict, "invalid package input format record")
        if lane == "dmg":
            _require(set(record) == {
                "manifestMember", "manifestSha256", "manifestBytes"},
                "invalid DMG manifest record")
            _require(record["manifestMember"] == MANIFEST_MEMBER
                     and record["manifestSha256"]
                     == members.get(MANIFEST_MEMBER)
                     and type(record["manifestBytes"]) is int
                     and record["manifestBytes"] > 0,
                     "invalid DMG manifest record")
            referenced.add(MANIFEST_MEMBER)
            continue
        expected_keys = {"approvalMember", "approvalArchiveSha256",
                         "approvalSha256", "approvalArtifact", "evidence"}
        if kind != "arch":
            expected_keys.add("inventory")
        _require(set(record) == expected_keys,
                 f"invalid {kind} package input record")
        member = approval_member(kind)
        expected_artifact = {
            "tar": "intcad-client-linux-tarball-approval",
            "deb": "intcad-linux-deb-approval",
            "rpm": "intcad-linux-rpm-approval",
            "appimage": "intcad-linux-appimage-approval",
            "arch": "intcad-arch-approval",
            "msi": "intcad-msi-approval",
        }[kind]
        _require(record["approvalMember"] == member
                 and record["approvalArchiveSha256"] == members.get(member)
                 and intake._matches(intake.SHA, record["approvalSha256"])
                 and record["approvalArtifact"] == expected_artifact,
                 f"invalid {kind} approval record")
        referenced.add(member)
        _require(type(record["evidence"]) is dict and bool(record["evidence"]),
                 f"invalid {kind} evidence record")
        for key, row in record["evidence"].items():
            _require(type(row) is dict and set(row) == {"member", "sha256"}
                     and row["member"] == evidence_member(kind, key)
                     and row["sha256"] == members.get(row["member"]),
                     f"invalid {kind} evidence member")
            referenced.add(row["member"])
        if kind != "arch":
            row = record["inventory"]
            _require(type(row) is dict and set(row) == {"member", "sha256"}
                     and row["member"] == inventory_member(kind)
                     and row["sha256"] == members.get(row["member"]),
                     f"invalid {kind} inventory member")
            referenced.add(row["member"])
    if lane == "linux":
        stage = handoff["stage"]
        _require(type(stage) is dict
                 and set(stage) == {"identity", "auxiliaryMember",
                                    "auxiliarySha256", "predictedTarball"},
                 "invalid Linux stage pin")
        _require(intake._matches(intake.SHA, stage["identity"])
                 and stage["auxiliaryMember"] == AUXILIARY_MEMBER
                 and stage["auxiliarySha256"] == members.get(AUXILIARY_MEMBER),
                 "invalid Linux auxiliary pin")
        predicted = stage["predictedTarball"]
        _require(type(predicted) is dict
                 and set(predicted) == {"name", "sha256", "bytes"}
                 and type(predicted["name"]) is str
                 and predicted["name"] == (
                     f"intcad-{handoff['version']}-linux-x86_64.tar.gz")
                 and intake._matches(intake.SHA, predicted["sha256"])
                 and type(predicted["bytes"]) is int
                 and 0 < predicted["bytes"] < 10**20,
                 "invalid predicted Linux tarball pin")
        referenced.add(AUXILIARY_MEMBER)
    _require(set(members) == referenced,
             "package input handoff members differ from its allowlist")


def _check_binding_fields(handoff, binding, label):
    _require(type(binding) is dict
             and binding.get("version") == handoff["version"]
             and binding.get("workflowSha") == handoff["run"]["workflowSha"]
             and binding.get("runId") == handoff["run"]["id"]
             and binding.get("runAttempt") == handoff["run"]["attempt"]
             and binding.get("sourceRevision") == handoff["source"]["revision"]
             and binding.get("sourceTree") == handoff["source"]["tree"]
             and binding.get("lockSha256") == handoff["source"]["lockSha256"],
             f"{label} binding differs from the handoff")


def _check_evidence_binding(handoff, document, label):
    _require(type(document) is dict, f"{label} is not a JSON object")
    _require(document.get("bindingSha256") == handoff["bindingSha256"],
             f"{label} binding digest differs from the handoff")
    source = document.get("source")
    _require(type(source) is dict
             and source.get("revision") == handoff["source"]["revision"]
             and source.get("tree") == handoff["source"]["tree"],
             f"{label} source differs from the handoff")
    if "artifactPins" in document:
        _require(document["artifactPins"] == handoff["artifacts"],
                 f"{label} artifact pins differ from the handoff")
    if "binding" in document:
        _check_binding_fields(handoff, document["binding"], label)


def _check_dmg_manifest(handoff, manifest):
    label = "DMG stage manifest"
    _require(type(manifest) is dict and manifest.get("format") == "dmg",
             f"{label} is invalid")
    _check_binding_fields(handoff, manifest.get("binding"), label)
    _require(manifest.get("bindingSha256") == handoff["bindingSha256"]
             and manifest.get("sourceDateEpoch") == handoff["sourceDateEpoch"]
             and manifest.get("source") == {
                 "revision": handoff["source"]["revision"],
                 "tree": handoff["source"]["tree"]},
             f"{label} binding or source differs from the handoff")
    agent = manifest.get("agent")
    _require(type(agent) is dict
             and agent.get("tree") == handoff["artifacts"]["agentTree"]
             and agent.get("smoke") == handoff["artifacts"]["agentSmoke"]
             and agent.get("toolLockSha256") == handoff["toolLockSha256"],
             f"{label} agent pins differ from the handoff")
    _require(manifest.get("admissionArtifact")
             == handoff["artifacts"]["admission"]
             and manifest.get("payload") == handoff["artifacts"]["payload"]
             and manifest.get("receipt") == handoff["artifacts"]["receipt"],
             f"{label} artifact pins differ from the handoff")
    run = manifest.get("run")
    _require(type(run) is dict
             and run.get("id") == handoff["run"]["id"]
             and run.get("attempt") == handoff["run"]["attempt"]
             and run.get("workflowSha") == handoff["run"]["workflowSha"],
             f"{label} run differs from the handoff")


def _validate_publish(handoff, publish):
    lane = handoff["lane"]
    _require(isinstance(publish, Path) and publish.is_absolute()
             and publish.is_dir() and not publish.is_symlink(),
             "package input publish directory is missing")
    entries = list(publish.iterdir())
    expected_members = member_set(lane)
    _require(set(handoff["members"]) == expected_members,
             "package input handoff members differ from the lane allowlist")
    _require({path.name for path in entries} == expected_members,
             "package input publish members differ from the lane allowlist")
    limits = member_limits(lane)
    for path in entries:
        info = path.lstat()
        _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                 "package input publish member is not a regular file")
        size, digest = intake._hash_path(path)
        _require(size <= limits[path.name],
                 "package input publish member exceeds its size limit")
        _require(digest == handoff["members"][path.name],
                 "package input publish member differs from its pin")
    for kind, record in handoff["formats"].items():
        if lane == "dmg":
            raw = intake._read_regular(
                publish / record["manifestMember"],
                limits[record["manifestMember"]],
                "DMG stage manifest")
            _require(len(raw) == record["manifestBytes"]
                     and intake._sha(raw) == record["manifestSha256"],
                     "DMG stage manifest differs from its pin")
            _check_dmg_manifest(
                handoff, intake._json(raw, "DMG stage manifest"))
            continue
        limit = (package_assemble_fanout.MAX_APPROVAL_BYTES
                 if kind == "arch" else
                 MSI_APPROVAL_BYTES if kind == "msi"
                 else intake.MAX_APPROVAL_BYTES)
        raw = intake._read_zip_member(
            publish / record["approvalMember"], "approval.json", limit)
        _require(intake._sha(raw) == record["approvalSha256"],
                 f"{kind} approval JSON differs from its pin")
        approval = intake._json(raw, f"{kind} approval")
        expected_format = (
            "msi" if kind == "msi" else
            "arch" if kind == "arch" else
            "tar.gz" if kind == "tar" else kind)
        _require(type(approval) is dict
                 and approval.get("format") == expected_format,
                 f"{kind} approval format differs from its lane")
        if kind == "arch":
            _require(approval.get("bindingSha256") == handoff["bindingSha256"]
                     and approval.get("tarballSha256")
                     == handoff["stage"]["predictedTarball"]["sha256"],
                     "arch approval binding or tarball differs from the handoff")
        else:
            _check_binding_fields(
                handoff, approval.get("binding"), f"{kind} approval")
        for key, row in record["evidence"].items():
            raw_doc = intake._read_regular(
                publish / row["member"], EVIDENCE_LIMIT,
                f"{kind} evidence {key}")
            _require(intake._sha(raw_doc) == row["sha256"],
                     f"{kind} evidence {key} differs from its pin")
            _check_evidence_binding(
                handoff, intake._json(raw_doc, f"{kind} evidence {key}"),
                f"{kind} evidence {key}")
        if "inventory" in record:
            row = record["inventory"]
            raw_doc = intake._read_regular(
                publish / row["member"], EVIDENCE_LIMIT, f"{kind} inventory")
            _require(intake._sha(raw_doc) == row["sha256"],
                     f"{kind} inventory differs from its pin")
            _check_evidence_binding(
                handoff, intake._json(raw_doc, f"{kind} inventory"),
                f"{kind} inventory")


def assemble_from_environment(environ=None, *, reader=None, opener=None,
                              image=None, now=None, token=None):
    """Assemble one lane's measured package inputs from explicit outputs."""
    given = os.environ if environ is None else environ
    env = dict(given)
    token_value = env.pop(TOKEN_ENV, None)
    if token is not None:
        token_value = token
    if token_value is not None and os.environ.get(TOKEN_ENV) == token_value:
        # Do not let Git or the tar producer inherit the artifact read token.
        os.environ.pop(TOKEN_ENV, None)
    lane = _lane(env)
    context = _trusted_context(env)
    workflow_sha = context["workflow_sha"]
    admit_source = _pattern_env(
        env, ADMIT_SOURCE_ENV, re.compile(intake.COMMIT))
    control = _path_env(env, CONTROL_ENV, "control checkout")
    repository = _path_env(env, REPOSITORY_ENV, "candidate repository")
    locators = _locators(env, lane)
    agent_locators = _agent_locators(env, lane)
    reuse = intake.reuse_environment(env)
    if reuse is not None:
        import payload_reuse
        payload_reuse.validate_reuse_locator(reuse)
    _require(reader is not None or (type(token_value) is str
                                    and bool(token_value)),
             "missing artifact read token")
    if reader is None:
        reader = package_inputs.GitHubReader(
            token_value, run_id=context["run_id"],
            reuse_run_id=None if reuse is None else reuse["sourceRunId"])
    root = _work_root(env, lane, create=True)
    if context["purpose"] == "rehearsal" and context["lane"] != lane:
        raise Refused("package inputs lane differs from the rehearsal lane")
    now, min_lifetime = package_inputs._sampled_time_for_purpose(
        now, context["purpose"])
    lane_input = package_inputs.load_inputs(
        context["run_id"], reader, root / "lane-inputs",
        control=control, trusted_control_sha=workflow_sha, lane=lane,
        locators=locators, now=now, min_lifetime=min_lifetime,
        reuse=reuse, candidate=repository, purpose=context["purpose"])
    if reuse is not None:
        import payload_reuse
        _require(payload_reuse.matches_locator(lane_input.reuse, reuse),
                 "loaded lane reuse provenance differs from the request")
    else:
        _require(lane_input.reuse is None,
                 "loaded lane unexpectedly names a reuse source")
    binding = lane_input.shared.binding
    _require(binding.get("sourceRevision") == admit_source,
             "admitted source differs from the release admission")
    agent = agent_inputs.load_agent_inputs(
        lane_input, reader, root / "agent", control=control,
        trusted_control_sha=workflow_sha, locators=agent_locators,
        repository=repository, now=now)
    candidate = package_inputs.export_candidate(
        repository, lane_input, root / "candidate")
    tools_lock = agent_inputs._control_tool_lock(control, workflow_sha)
    if image is None and lane in ("linux", "msi"):
        image = package_tools.host_image(tools_lock)
    if opener is None:
        opener = package_tools.tool_opener()
    partial = root / "publish.partial"
    publisher = _Publisher(partial)
    if lane == "linux":
        formats, stage = _assemble_linux(
            lane_input, agent, tools_lock, candidate, root, publisher,
            opener=opener, image=image)
    elif lane == "msi":
        formats, stage = _assemble_msi(
            lane_input, agent, tools_lock, candidate, root, publisher,
            opener=opener, image=image), None
    else:
        formats, stage = _assemble_dmg(
            lane_input, agent, tools_lock, candidate, root, publisher), None
    members = publisher.finish()
    _require(set(members) == member_set(lane),
             "package input publish members differ from the lane allowlist")
    publish = root / "publish"
    _require(not os.path.lexists(publish),
             "package input publish directory already exists")
    os.rename(partial, publish)
    handoff = {
        "schemaVersion": 1,
        "kind": PLACEHOLDER,
        "lane": lane,
        "run": {"id": context["run_id"], "attempt": context["attempt"],
                "workflowSha": workflow_sha},
        "version": lane_input.shared.version,
        "bindingSha256": lane_input.shared.binding_sha256,
        "source": {
            "revision": binding["sourceRevision"],
            "tree": binding["sourceTree"],
            "lockSha256": binding["lockSha256"],
        },
        "sourceDateEpoch": lane_input.shared.source_date_epoch,
        "toolLockSha256": tools_lock.sha256,
        "artifactName": ARTIFACT_NAMES[lane],
        "artifacts": _artifact_pins(lane_input, agent),
        "agent": _agent_record(agent),
        "members": members,
        "formats": formats,
    }
    if stage is not None:
        _require(lane == "linux", "only Linux carries a stage pin")
        handoff["stage"] = stage
    elif lane == "linux":
        raise Refused("Linux package inputs have no stage pin")
    if lane_input.reuse is not None:
        handoff["reuse"] = lane_input.reuse
    _validate_handoff(handoff, lane)
    _validate_publish(handoff, publish)
    raw = (json.dumps(handoff, sort_keys=True, separators=(",", ":"))
           + "\n").encode("utf-8")
    _require(len(raw) <= MAX_HANDOFF_BYTES,
             "package input handoff exceeds its size limit")
    intake._write_private(root / "handoff.json", raw)
    _write_outputs(env, {
        "publish": str(publish),
        "handoff_sha256": intake._sha(raw),
    })
    return handoff


def _upload_identity(environ):
    raw_id = environ.get(UPLOAD_ID_ENV)
    _require(type(raw_id) is str and DECIMAL.fullmatch(raw_id) is not None,
             "invalid upload artifact ID")
    raw_digest = environ.get(UPLOAD_DIGEST_ENV)
    _require(intake._matches(intake.SHA, raw_digest),
             "invalid upload artifact digest")
    return int(raw_id), raw_digest


def emit_pins_from_environment(environ=None):
    """Validate the outer upload identity and emit compact per-lane pins."""
    given = os.environ if environ is None else environ
    env = dict(given)
    lane = _lane(env)
    context = _trusted_context(env)
    root = _work_root(env, lane, create=False)
    handoff_path = root / "handoff.json"
    expected_handoff = env.get(HANDOFF_SHA_ENV)
    _require(intake._matches(intake.SHA, expected_handoff),
             "missing or invalid package input handoff digest")
    raw = intake._read_regular(
        handoff_path, MAX_HANDOFF_BYTES, "package input handoff")
    _require(intake._sha(raw) == expected_handoff,
             "package input handoff differs from its measured digest")
    handoff = intake._json(raw, "package input handoff")
    _validate_handoff(handoff, lane)
    _require(handoff["lane"] == lane
             and handoff["run"] == {
                 "id": context["run_id"], "attempt": context["attempt"],
                 "workflowSha": context["workflow_sha"]},
             "package input handoff names another run")
    publish = root / "publish"
    _validate_publish(handoff, publish)
    upload_id, upload_digest = _upload_identity(env)
    pins = {
        "schemaVersion": 1,
        "kind": PINS_KIND,
        "lane": lane,
        "run": handoff["run"],
        "version": handoff["version"],
        "bindingSha256": handoff["bindingSha256"],
        "source": handoff["source"],
        "sourceDateEpoch": handoff["sourceDateEpoch"],
        "toolLockSha256": handoff["toolLockSha256"],
        "artifacts": handoff["artifacts"],
        "agent": handoff["agent"],
        "members": handoff["members"],
        "formats": handoff["formats"],
        "upload": {
            "artifactName": handoff["artifactName"],
            "artifactId": upload_id,
            "digest": upload_digest,
        },
    }
    if lane == "linux":
        pins["stage"] = handoff["stage"]
    if "reuse" in handoff:
        pins["reuse"] = handoff["reuse"]
    text = json.dumps(pins, sort_keys=True, separators=(",", ":"))
    _require(not any(char in text for char in "\r\n\x00"),
             "invalid pins output")
    _write_outputs(env, {"pins": text})
    return text


def main(argv=None, environ=None):
    parser = _RefusingArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("assemble", "pins"))
    source = os.environ if environ is None else environ
    env = dict(source)
    token = env.pop(TOKEN_ENV, None)
    # Remove the token before any child program can inherit the environment.
    os.environ.pop(TOKEN_ENV, None)
    try:
        arguments = parser.parse_args(argv)
        if arguments.phase == "assemble":
            assemble_from_environment(env, token=token)
        else:
            emit_pins_from_environment(env)
    except (Refused, producer.Refused) as error:
        print(_refusal_message(error), file=sys.stderr)
        return 1
    except SystemExit:
        print(REFUSED_MESSAGE, file=sys.stderr)
        return 1
    except Exception:
        print(FAILED_MESSAGE, file=sys.stderr)
        return 1
    if arguments.phase == "assemble":
        print("PASS: same-run package inputs assembled and measured.")
    else:
        print("PASS: package input upload identity validated; pins emitted.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
