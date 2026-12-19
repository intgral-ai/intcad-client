"""Control-only Flatpak runtime check and inputs jobs.

The candidate job ``flatpak_runtime_check`` first checks out trusted control
code and provisions the pinned Jammy prerequisites before it touches candidate
content.  A token-bearing ``prepare`` step downloads the exact same-run Linux
inputs, exports the admitted candidate as Git data, reconstructs the staged
Linux tree and the predicted tarball, requires them to match the trusted
``inputs_linux`` pins, and writes a bounded prepare handoff.  The following
credential-free ``runtime`` step verifies that handoff and staged tree, builds
Git in the pinned Sdk with ``build_git_tree``, and runs the staged Node, its
native add-ons and the verified Git binary (through a read-only tree mount)
inside the pinned runtime with ``check_flatpak_runtime``.  Its result is
self-attested: it uploads exactly ``runtime.json`` and ``extra.tar``, and only
the artifact locators leave the job as outputs.

The control job ``inputs_flatpak`` independently checks the successful job and
the unique live runtime artifact, verifies its exact members and record,
re-measures ``extra.tar`` with ``flatpak_git.read_git_archive``, reconstructs
the same staged tree and predicted tarball, validates the strict T7.3
``RuntimeCheck`` and assembles the Flatpak inputs.  It publishes the explicit
approval ZIP and evidence plus the T8 pins, and separately fetches the pinned
Git corresponding-source archive through ``package_tools.fetch_tool`` and
uploads its original bytes as ``git-2.56.1.tar.xz`` in ``intcad-git-source``.
Nothing runs candidate code or a host Git in this control job.

Exact downloaded ZIP bytes (the outer upload wrappers and the pinned inner
archives) are validated against the pins' member digests; reconstructed content
is compared by staged identity, predicted tarball and the measured JSON
approval digest.  Re-zipped bytes are never assumed equal across hosts.
"""

import argparse
from datetime import timedelta
import json
import os
from pathlib import Path
import platform
import re
import stat
import subprocess
import sys
import tempfile
from types import MappingProxyType
from zipfile import ZipFile

import agent_inputs
import flatpak_git
import linux_tar_formats as formats
import linux_tarball_workflow as intake
import release_rehearsal as rehearsal
import make_linux_tarball as producer
import package_assemble as assemble
import package_assemble_fanout as fanout
import package_inputs
import package_inputs_workflow as inputs_workflow
import package_tools


Refused = intake.Refused

# Display names of the jobs in .github/workflows/desktop-build.yml, as the
# protected release run reports them.
RUNTIME_JOB_NAME = package_inputs.CALLER_PREFIX + (
    "Check the staged Linux tree in the pinned Flatpak runtime")
INPUTS_JOB_NAME = package_inputs.CALLER_PREFIX + (
    "Assemble the same-run Flatpak inputs and Git source")
LINUX_INPUTS_JOB_NAME = package_inputs.CALLER_PREFIX + (
    "Assemble the same-run Linux package inputs")

ARTIFACT_NAME = "intcad-package-inputs-flatpak"
RUNTIME_ARTIFACT_NAME = "intcad-flatpak-runtime-check"
GIT_SOURCE_ARTIFACT_NAME = "intcad-git-source"
GIT_SOURCE_MEMBER = f"{flatpak_git.SOURCE_ROOT}.tar.xz"
RUNTIME_RECORD_MEMBER = "runtime.json"
RUNTIME_ARCHIVE_MEMBER = formats.EXTRA_MEMBER

FLATPAK_MEMBERS = frozenset({
    "approval-flatpak.zip",
    "evidence-flatpak-runtimeAbi.json",
    "evidence-flatpak-toolchain.json",
})
RUNTIME_MEMBERS = frozenset({RUNTIME_RECORD_MEMBER, RUNTIME_ARCHIVE_MEMBER})
GIT_SOURCE_MEMBERS = frozenset({GIT_SOURCE_MEMBER})

LINUX_PINS_ENV = "INTCAD_FLATPAK_LINUX_PINS"
PREPARE_SHA_ENV = "INTCAD_FLATPAK_PREPARE_SHA256"
RUNTIME_ARTIFACT_ID_ENV = "INTCAD_FLATPAK_RUNTIME_ARTIFACT_ID"
RUNTIME_ARTIFACT_DIGEST_ENV = "INTCAD_FLATPAK_RUNTIME_ARTIFACT_DIGEST"
GIT_UPLOAD_ID_ENV = "INTCAD_FLATPAK_GIT_SOURCE_UPLOAD_ARTIFACT_ID"
GIT_UPLOAD_DIGEST_ENV = "INTCAD_FLATPAK_GIT_SOURCE_UPLOAD_ARTIFACT_DIGEST"
TOKEN_ENV = inputs_workflow.TOKEN_ENV
CONTROL_ENV = inputs_workflow.CONTROL_ENV
REPOSITORY_ENV = inputs_workflow.REPOSITORY_ENV

REFUSED_MESSAGE = (
    "Flatpak inputs refused: invalid or mismatched release inputs.")
FAILED_MESSAGE = "Flatpak inputs failed: unexpected control error."
_FIXED_REASON = re.compile(r"[A-Za-z0-9][A-Za-z0-9 ,.:;()'_-]{0,240}")


def _refusal_message(error):
    if isinstance(error, inputs_workflow._ArgumentRefused):
        return REFUSED_MESSAGE
    reason = str(error)
    if (_FIXED_REASON.fullmatch(reason) is not None
            and "/" not in reason and "\\" not in reason
            and "://" not in reason and "@" not in reason):
        return f"{REFUSED_MESSAGE} {reason}"
    return REFUSED_MESSAGE

MAX_HANDOFF_BYTES = 1024 * 1024
MAX_PREPARE_HANDOFF_BYTES = 16 * 1024 * 1024
MAX_RUNTIME_RECORD_BYTES = 64 * 1024
MAX_RUNTIME_ARCHIVE_BYTES = fanout.MAX_TOOL_BYTES
MAX_RUNTIME_UPLOAD_BYTES = 256 * 1024 * 1024
MAX_PROGRAM_BYTES = 128 * 1024 * 1024

FLATPAK_BIN = Path("/usr/bin/flatpak")
OSTREE_BIN = Path("/usr/bin/ostree")
DBUS_RUN_SESSION = Path("/usr/bin/dbus-run-session")
BWRAP = Path("/usr/bin/bwrap")
FLATPAK_VALIDATOR = Path("/usr/libexec/flatpak-validate-icon")
SYSTEM_BUS = Path("/run/dbus/system_bus_socket")
SUDO = "/usr/bin/sudo"
APT_GET = "/usr/bin/apt-get"
JAMMY_SOURCES = (
    "deb https://archive.ubuntu.com/ubuntu jammy main universe\n"
    "deb https://archive.ubuntu.com/ubuntu jammy-updates main universe\n"
    "deb https://security.ubuntu.com/ubuntu jammy-security main universe\n"
)
HOST_RUN_ENVIRONMENT = {"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"}


def _require(condition, message):
    intake._require(condition, message)


# ---------------------------------------------------------------------------
# Host preflight / provisioning.  No candidate content exists when this runs.
# ---------------------------------------------------------------------------

def _os_release():
    return platform.freedesktop_os_release()


def _machine():
    return platform.machine()


def _measure_program(path):
    try:
        with producer._regular(Path(path)) as stream:
            _, digest = producer._measure(stream, byte_limit=MAX_PROGRAM_BYTES)
    except (OSError, producer.Refused):
        return None
    return digest


def _path_exists(path):
    return os.path.lexists(path)


def _path_is_socket(path):
    try:
        return stat.S_ISSOCK(Path(path).lstat().st_mode)
    except OSError:
        return False


def _run_probe(argv, *, timeout=600):
    try:
        done = subprocess.run(
            [str(part) for part in argv], stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            env=dict(HOST_RUN_ENVIRONMENT), timeout=timeout,
        )
    except (OSError, subprocess.SubprocessError):
        return 1
    return done.returncode


def _require_runner(tools_lock):
    release = _os_release()
    _require(release.get("ID") == "ubuntu"
             and release.get("VERSION_ID") == "22.04"
             and _machine() == "x86_64",
             "Flatpak runtime prerequisites require Ubuntu 22.04 x86_64")
    return tools_lock


def _pinned_tool(tools_lock, name, path):
    tool = tools_lock.tool(name)
    _require(tool.executable_path is not None
             and intake._matches(intake.SHA, tool.executable_sha256),
             f"tool {name!r} pins no executable")
    digest = _measure_program(path)
    _require(digest is not None and digest == tool.executable_sha256,
             f"{name} prerequisite differs from the pinned tool lock")
    return digest


def _require_required_programs():
    for path, label in (
            (DBUS_RUN_SESSION, "dbus-run-session"),
            (BWRAP, "bwrap"),
            (FLATPAK_VALIDATOR, "flatpak-validate-icon")):
        _require(_path_exists(path), f"required prerequisite is missing: {label}")
    # The system bus must be present and reachable before flatpak is used.
    _require(_path_is_socket(SYSTEM_BUS), "system bus is unavailable")
    _require(_run_probe([DBUS_RUN_SESSION, "--", "/usr/bin/true"]) == 0,
             "dbus-run-session is unavailable")
    _require(_run_probe([
        BWRAP, "--unshare-ipc", "--unshare-net", "--unshare-pid",
        "--ro-bind", "/", "/", "--tmpfs", "/tmp", "--proc", "/proc",
        "--dev", "/dev", "/usr/bin/true"]) == 0,
        "user namespaces are unavailable to bwrap")


def _require_jammy_packaging_tools():
    for name, digest in sorted(producer.JAMMY_TOOLS.items()):
        measured = _measure_program(Path("/usr/bin") / name)
        _require(measured is not None and measured == digest,
                 f"required Jammy packaging tool differs: {name}")


def require_flatpak_host(tools_lock):
    """Fail closed unless the pinned Jammy Flatpak prerequisites are present."""
    _require(type(tools_lock) is package_tools.ToolLock, "invalid tool lock")
    _require_runner(tools_lock)
    _pinned_tool(tools_lock, "flatpak", FLATPAK_BIN)
    _pinned_tool(tools_lock, "ostree", OSTREE_BIN)
    _require_required_programs()
    _require_jammy_packaging_tools()
    return {"flatpak": tools_lock.tool("flatpak").executable_sha256,
            "ostree": tools_lock.tool("ostree").executable_sha256}


def provision_from_environment(environ=None):
    """Install missing pinned Flatpak/ostree packages, then require the host.

    Any existing program that differs from the lock is refused rather than
    silently replaced; missing programs are installed at the exact locked
    Ubuntu versions from an explicit Jammy source list.  Nothing runs after
    this step unless every prerequisite is measured.
    """
    env = os.environ if environ is None else environ
    _require(type(env.get(TOKEN_ENV)) is not str,
             "host provisioning must not receive a read token")
    context = inputs_workflow._trusted_context(env)
    control = inputs_workflow._path_env(env, CONTROL_ENV, "control checkout")
    tools_lock = agent_inputs._control_tool_lock(control, context["workflow_sha"])
    _require_runner(tools_lock)
    missing, packages = [], []
    for name, path in (("flatpak", FLATPAK_BIN), ("ostree", OSTREE_BIN)):
        tool = tools_lock.tool(name)
        _require(tool.executable_path is not None
                 and intake._matches(intake.SHA, tool.executable_sha256),
                 f"tool {name!r} pins no executable")
        digest = _measure_program(path)
        if _path_exists(path):
            _require(digest == tool.executable_sha256,
                     f"existing {name} differs from the pinned tool lock")
        else:
            missing.append(name)
            packages.append(f"{name}={tool.version}")
    if missing:
        runner_temp = inputs_workflow._path_env(
            env, "RUNNER_TEMP", "runner temporary")
        try:
            with tempfile.TemporaryDirectory(
                    dir=runner_temp, prefix="intcad-flatpak-host-") as scratch:
                sources = Path(scratch) / "jammy.list"
                sources.write_text(JAMMY_SOURCES, encoding="utf-8")
                apt = [SUDO, "-n", APT_GET,
                       "-o", f"Dir::Etc::sourcelist={sources}",
                       "-o", "Dir::Etc::sourceparts=-",
                       "-o", "Acquire::Retries=3"]
                _require(_run_probe([
                    *apt, "-o", "APT::Update::Error-Mode=any", "update"]) == 0,
                    "Flatpak runtime apt update failed")
                _require(_run_probe([
                    *apt, "install", "-y", "--no-install-recommends",
                    *packages]) == 0,
                    "Flatpak runtime dependency provisioning failed")
        except Refused:
            raise
        except OSError:
            raise Refused("Flatpak runtime provisioning cannot run") from None
        for name, path in (("flatpak", FLATPAK_BIN), ("ostree", OSTREE_BIN)):
            tool = tools_lock.tool(name)
            digest = _measure_program(path)
            _require(digest == tool.executable_sha256,
                     f"provisioned {name} differs from the pinned tool lock")
    return require_flatpak_host(tools_lock)


# ---------------------------------------------------------------------------
# Trusted Linux pins, exact outer uploads, and focused stage/tar reconstruction.
# ---------------------------------------------------------------------------

def _validate_stage_pin(stage, version, label="Linux stage pin"):
    _require(type(stage) is dict
             and set(stage) == {"identity", "auxiliaryMember",
                                "auxiliarySha256", "predictedTarball"},
             f"invalid {label}")
    _require(intake._matches(intake.SHA, stage["identity"])
             and stage["auxiliaryMember"] == inputs_workflow.AUXILIARY_MEMBER
             and intake._matches(intake.SHA, stage["auxiliarySha256"]),
             f"invalid {label}")
    predicted = stage["predictedTarball"]
    _require(type(predicted) is dict
             and set(predicted) == {"name", "sha256", "bytes"}
             and type(predicted["name"]) is str
             and predicted["name"] == f"intcad-{version}-linux-x86_64.tar.gz"
             and intake._matches(intake.SHA, predicted["sha256"])
             and type(predicted["bytes"]) is int
             and 0 < predicted["bytes"] < 10**20,
             f"invalid predicted tarball pin in {label}")
    return stage


def _validate_linux_pins_parts(pins, lane_input, agent):
    shared = lane_input.shared
    _require(pins["version"] == shared.version
             and pins["bindingSha256"] == shared.binding_sha256
             and pins["source"] == {
                 "revision": shared.binding["sourceRevision"],
                 "tree": shared.binding["sourceTree"],
                 "lockSha256": shared.binding["lockSha256"]}
             and pins["sourceDateEpoch"] == shared.source_date_epoch,
             "trusted Linux inputs pins differ from the loaded release lane")
    _require(pins["artifacts"] == inputs_workflow._artifact_pins(lane_input, agent)
             and pins["agent"] == inputs_workflow._agent_record(agent),
             "trusted Linux inputs pins differ from the measured payload or agent")


def _zip_approval_digest(archive_path, member, limit, label):
    """Hash only ``approval.json`` inside one pinned outer approval member."""
    try:
        with open(archive_path, "rb") as stream:
            with ZipFile(stream) as archive:
                entries = [entry for entry in archive.infolist()
                           if entry.filename == member]
                _require(len(entries) == 1 and not entries[0].is_dir()
                         and entries[0].file_size > 0,
                         f"{label} approval archive is missing or invalid")
                with archive.open(entries[0]) as nested_stream:
                    with ZipFile(nested_stream) as nested:
                        rows = [entry for entry in nested.infolist()
                                if entry.filename == "approval.json"]
                        _require(len(rows) == 1 and not rows[0].is_dir()
                                 and 0 < rows[0].file_size <= limit,
                                 f"{label} approval is missing or invalid")
                        with nested.open(rows[0]) as handle:
                            data = handle.read(limit + 1)
    except Refused:
        raise
    except Exception:
        raise Refused(f"{label} approval archive is invalid") from None
    _require(0 < len(data) <= limit, f"{label} approval is too large")
    return intake._sha(data)


def _verify_linux_outer_upload(reader, context, pins, destination, *, now):
    sampled, _ = package_inputs._sampled_time(now, timedelta(0))
    actual = inputs_workflow.verify_input_upload(
        reader, context, pins, destination,
        now=sampled, min_lifetime=timedelta(0))
    for kind in inputs_workflow.LINUX_FORMATS:
        record_pin = pins["formats"][kind]
        member = record_pin["approvalMember"]
        limit = (fanout.MAX_APPROVAL_BYTES if kind == "arch"
                 else intake.MAX_APPROVAL_BYTES)
        _require(_zip_approval_digest(destination, member, limit, kind)
                 == record_pin["approvalSha256"],
                 f"{kind} approval JSON differs from the trusted Linux pins")
    return actual


def _reuse_locator_for_pins(env, pins):
    """Validate the environment reuse locator against the Linux pins reuse."""
    env_reuse = intake.reuse_environment(env)
    if env_reuse is not None:
        import payload_reuse
        payload_reuse.validate_reuse_locator(env_reuse)
    pins_reuse = pins.get("reuse")
    if pins_reuse is not None:
        import payload_reuse
        payload_reuse.validate_reuse_document(pins_reuse)
        if env_reuse is None or not payload_reuse.matches_locator(
                pins_reuse, env_reuse):
            raise Refused(
                "Flatpak inputs pins reuse differs from the environment "
                "reuse locator")
    elif env_reuse is not None:
        raise Refused(
            "Flatpak inputs pins lack the environment reuse locator")
    return pins_reuse, env_reuse


def _flatpak_reader(token, context, reuse):
    """Construct the one scoped GitHub reader shared by both entries."""
    if reuse is None:
        return package_inputs.GitHubReader(token, run_id=context["run_id"])
    return package_inputs.GitHubReader(
        token, run_id=context["run_id"],
        reuse_run_id=reuse["sourceRunId"])


def _reconstruct_linux(env, root, *, reader, image, now, token=None):
    context = inputs_workflow._trusted_context(env)
    admit_source = inputs_workflow._pattern_env(
        env, inputs_workflow.ADMIT_SOURCE_ENV, re.compile(intake.COMMIT))
    control = inputs_workflow._path_env(env, CONTROL_ENV, "control checkout")
    repository = inputs_workflow._path_env(
        env, REPOSITORY_ENV, "candidate repository")
    locators = inputs_workflow._locators(env, "linux")
    agent_locators = inputs_workflow._agent_locators(env, "linux")
    tools_lock = agent_inputs._control_tool_lock(control, context["workflow_sha"])
    pins, pins_raw, pins_sha = inputs_workflow.parse_input_pins(
        env.get(LINUX_PINS_ENV), "linux", context, tools_lock)
    reuse, env_reuse = _reuse_locator_for_pins(env, pins)
    if reader is None:
        _require(type(token) is str and bool(token),
                 "missing artifact read token")
        reader = _flatpak_reader(token, context,
                                 reuse if reuse is not None else env_reuse)
    if context["purpose"] == "rehearsal" and context["lane"] != "linux":
        raise Refused("Flatpak rehearsal requires the linux lane")
    now, min_lifetime = package_inputs._sampled_time_for_purpose(
        now, context["purpose"])
    lane_input = package_inputs.load_inputs(
        context["run_id"], reader, root / "lane-inputs",
        control=control, trusted_control_sha=context["workflow_sha"],
        lane="linux", locators=locators, now=now,
        min_lifetime=min_lifetime, reuse=reuse,
        candidate=repository, purpose=context["purpose"])
    _require(lane_input.reuse == reuse,
             "loaded Linux reuse provenance differs from the request")
    binding = lane_input.shared.binding
    _require(binding.get("sourceRevision") == admit_source,
             "admitted source differs from the release admission")
    agent = agent_inputs.load_agent_inputs(
        lane_input, reader, root / "agent", control=control,
        trusted_control_sha=context["workflow_sha"], locators=agent_locators,
        repository=repository, now=now, min_lifetime=min_lifetime)
    candidate = package_inputs.export_candidate(
        repository, lane_input, root / "candidate")
    _validate_linux_pins_parts(pins, lane_input, agent)
    _verify_linux_outer_upload(
        reader, context, pins, root / "linux-inputs-upload.zip", now=now)
    if image is None:
        image = package_tools.host_image(tools_lock)
    staged = assemble.stage(
        lane_input, agent, root / "staged", source=candidate)
    _require(staged.identity == pins["stage"]["identity"],
             "reconstructed Linux staged tree differs from the trusted pins")
    tar_artifacts = assemble.assemble(
        "tar", lane_input, agent, tools_lock, root / "asm-tar",
        source=candidate, staged=staged, image=image)
    predicted = fanout.predict_tarball(
        tar_artifacts, lane_input, root / "predict-tarball")
    expected = pins["stage"]["predictedTarball"]
    _require(predicted.name == expected["name"]
             and predicted.sha256 == expected["sha256"]
             and predicted.bytes == expected["bytes"],
             "reconstructed Linux tarball differs from the trusted pins")
    return {
        "context": context, "control": control, "tools_lock": tools_lock,
        "pins": pins, "pins_raw": pins_raw, "pins_sha": pins_sha,
        "lane_input": lane_input, "agent": agent, "candidate": candidate,
        "staged": staged, "tar_artifacts": tar_artifacts,
        "predicted": predicted, "image": image, "reader": reader,
    }


def _write_handoff(path, document, limit, label):
    raw = (json.dumps(document, sort_keys=True, separators=(",", ":"))
           + "\n").encode("utf-8")
    _require(0 < len(raw) <= limit, f"{label} exceeds its size limit")
    intake._write_private(path, raw)
    return raw, intake._sha(raw)


# ---------------------------------------------------------------------------
# Candidate job: token-bearing prepare, credential-free runtime.
# ---------------------------------------------------------------------------

def _runtime_root(env, *, create):
    runner_temp = inputs_workflow._path_env(env, "RUNNER_TEMP", "runner temporary")
    root = runner_temp / "intcad-flatpak-runtime-check"
    _require(not root.is_symlink(), "Flatpak runtime work directory is a link")
    if create:
        try:
            root.mkdir(mode=0o700)
        except FileExistsError:
            raise Refused("Flatpak runtime work directory already exists") from None
        except OSError:
            raise Refused("Flatpak runtime work directory cannot be created") from None
        os.chmod(root, 0o700)
    else:
        _require(root.is_dir() and not root.is_symlink(),
                 "Flatpak runtime work directory is missing")
        info = root.lstat()
        _require(stat.S_ISDIR(info.st_mode)
                 and not (stat.S_IMODE(info.st_mode) & 0o077),
                 "Flatpak runtime work directory is not private")
    return root


def _take_token(environ, token):
    env = dict(os.environ if environ is None else environ)
    value = env.pop(TOKEN_ENV, None)
    if token is not None:
        value = token
    if value is not None and os.environ.get(TOKEN_ENV) == value:
        os.environ.pop(TOKEN_ENV, None)
    return env, value


def prepare_from_environment(environ=None, *, reader=None, image=None, now=None,
                             token=None):
    """Download and verify the Linux inputs, then stage the tree for runtime."""
    env, token_value = _take_token(environ, token)
    context = inputs_workflow._trusted_context(env)
    _require(reader is not None or (type(token_value) is str and bool(token_value)),
             "missing artifact read token")
    root = _runtime_root(env, create=True)
    parts = _reconstruct_linux(
        env, root, reader=reader, image=image, now=now, token=token_value)
    staged = parts["staged"]
    predicted = parts["predicted"]
    handoff = {
        "schemaVersion": 1,
        "kind": "intcad-client-flatpak-runtime-handoff",
        "run": {"id": context["run_id"], "attempt": context["attempt"],
                "workflowSha": context["workflow_sha"]},
        "version": parts["lane_input"].shared.version,
        "bindingSha256": parts["lane_input"].shared.binding_sha256,
        "source": parts["pins"]["source"],
        "sourceDateEpoch": parts["lane_input"].shared.source_date_epoch,
        "toolLockSha256": parts["tools_lock"].sha256,
        "linuxPinsSha256": parts["pins_sha"],
        "stage": {"identity": staged.identity,
                  "files": {name: dict(row)
                            for name, row in staged.files.items()}},
        "predictedTarball": {"name": predicted.name, "sha256": predicted.sha256,
                             "bytes": predicted.bytes},
        "runtime": {"ref": fanout.FLATPAK_RUNTIME,
                    "commit": fanout.FLATPAK_RUNTIME_COMMITS["runtime"]},
        "sdk": {"ref": fanout.FLATPAK_SDK,
                "commit": fanout.FLATPAK_RUNTIME_COMMITS["sdk"]},
    }
    _validate_prepare_handoff(handoff, context)
    raw, digest = _write_handoff(
        root / "handoff.json", handoff, MAX_PREPARE_HANDOFF_BYTES,
        "Flatpak runtime prepare handoff")
    inputs_workflow._write_outputs(env, {"handoff_sha256": digest})
    return handoff


def _validate_prepare_handoff(handoff, context):
    _require(type(handoff) is dict
             and set(handoff) == {
                 "schemaVersion", "kind", "run", "version", "bindingSha256",
                 "source", "sourceDateEpoch", "toolLockSha256",
                 "linuxPinsSha256", "stage", "predictedTarball",
                 "runtime", "sdk"},
             "invalid Flatpak runtime prepare handoff")
    _require(type(handoff["schemaVersion"]) is int
             and handoff["schemaVersion"] == 1
             and type(handoff["kind"]) is str
             and handoff["kind"] == "intcad-client-flatpak-runtime-handoff",
             "invalid Flatpak runtime prepare handoff identity")
    run = handoff["run"]
    _require(type(run) is dict
             and set(run) == {"id", "attempt", "workflowSha"}
             and type(run["id"]) is int
             and type(run["attempt"]) is int
             and type(run["workflowSha"]) is str
             and run == {
                 "id": context["run_id"], "attempt": context["attempt"],
                 "workflowSha": context["workflow_sha"]},
             "Flatpak runtime prepare handoff names another run")
    _require(intake._matches(intake.SHA, handoff["bindingSha256"])
             and intake._matches(intake.SHA, handoff["toolLockSha256"])
             and intake._matches(intake.SHA, handoff["linuxPinsSha256"]),
             "invalid Flatpak runtime prepare handoff digest")
    source = handoff["source"]
    _require(type(source) is dict
             and set(source) == {"revision", "tree", "lockSha256"}
             and intake._matches(intake.COMMIT, source["revision"])
             and intake._matches(intake.COMMIT, source["tree"])
             and intake._matches(intake.SHA, source["lockSha256"]),
             "invalid Flatpak runtime prepare handoff source")
    _require(type(handoff["version"]) is str
             and inputs_workflow.STABLE.fullmatch(handoff["version"]) is not None
             and type(handoff["sourceDateEpoch"]) is str
             and inputs_workflow.DECIMAL.fullmatch(
                 handoff["sourceDateEpoch"]) is not None,
             "invalid Flatpak runtime prepare handoff version or date")
    _require(type(handoff["stage"]) is dict
             and set(handoff["stage"]) == {"identity", "files"}
             and intake._matches(intake.SHA, handoff["stage"]["identity"])
             and type(handoff["stage"]["files"]) is dict
             and bool(handoff["stage"]["files"]),
             "invalid Flatpak runtime prepare stage")
    for name, row in handoff["stage"]["files"].items():
        _require(type(name) is str and name
                 and type(row) is dict
                 and set(row) == {"size", "mode", "sha256"}
                 and type(row["size"]) is int and row["size"] >= 0
                 and type(row["mode"]) is str
                 and re.fullmatch(r"[0-7]{4}", row["mode"]) is not None
                 and intake._matches(intake.SHA, row["sha256"]),
                 "invalid staged file row in prepare handoff")
    predicted = handoff["predictedTarball"]
    _require(type(predicted) is dict
             and set(predicted) == {"name", "sha256", "bytes"}
             and predicted["name"] ==
             f"intcad-{handoff['version']}-linux-x86_64.tar.gz"
             and intake._matches(intake.SHA, predicted["sha256"])
             and type(predicted["bytes"]) is int and predicted["bytes"] > 0,
             "invalid predicted tarball in prepare handoff")
    _require(handoff["runtime"] == {
        "ref": fanout.FLATPAK_RUNTIME,
        "commit": fanout.FLATPAK_RUNTIME_COMMITS["runtime"]},
        "prepare handoff names another runtime commit")
    _require(handoff["sdk"] == {
        "ref": fanout.FLATPAK_SDK,
        "commit": fanout.FLATPAK_RUNTIME_COMMITS["sdk"]},
        "prepare handoff names another Sdk commit")


def _runtime_document(record, *, handoff, git_tree):
    _require(type(record) is fanout.RuntimeCheck
             and record.subject == "staged-tree"
             and record.bundle_sha256 is None
             and record.sdk_commit == fanout.FLATPAK_RUNTIME_COMMITS["sdk"]
             and record.git_version == flatpak_git.GIT_VERSION
             and record.git_archive_sha256 == git_tree.archive_sha256
             and type(git_tree.archive_bytes) is int and git_tree.archive_bytes > 0,
             "runtime check did not bind the verified Git tree")
    return {
        "schemaVersion": 1,
        "kind": "intcad-client-flatpak-runtime-check",
        "run": handoff["run"],
        "bindingSha256": handoff["bindingSha256"],
        "version": handoff["version"],
        "stage": {"identity": record.staged_identity},
        "runtime": handoff["runtime"],
        "sdk": handoff["sdk"],
        "git": {"version": record.git_version,
                "archiveSha256": record.git_archive_sha256,
                "bytes": git_tree.archive_bytes},
        "nodeVersion": record.node_version,
        "nativeAddons": record.native_addons,
        "flatpakSha256": record.flatpak_sha256,
        "subject": record.subject,
        "bundleSha256": record.bundle_sha256,
        "checks": {
            "nodeRunsInRuntime": "PASS",
            "nativeAddonsLoadInRuntime": "PASS",
            "gitRunsInRuntime": "PASS",
            "agentSmokeInRuntime": "NOT_RUN",
        },
    }


def _load_runtime_handoff(env, root, context, tools_lock):
    expected = env.get(PREPARE_SHA_ENV)
    _require(intake._matches(intake.SHA, expected),
             "missing or invalid Flatpak prepare handoff digest")
    raw = intake._read_regular(
        root / "handoff.json", MAX_PREPARE_HANDOFF_BYTES,
        "Flatpak runtime prepare handoff")
    _require(intake._sha(raw) == expected,
             "Flatpak runtime prepare handoff differs from its measured digest")
    handoff = intake._json(raw, "Flatpak runtime prepare handoff")
    _validate_prepare_handoff(handoff, context)
    _require(handoff["toolLockSha256"] == tools_lock.sha256,
             "prepare handoff names another tool lock")
    prepared = root / "staged"
    stage = prepared / "stage"
    auxiliary = prepared / "auxiliary.zip"
    _require(stage.is_dir() and not stage.is_symlink()
             and prepared.is_dir() and not prepared.is_symlink(),
             "prepared staged tree is missing")
    try:
        auxiliary_digest = intake._hash_path(auxiliary)[1]
    except (OSError, Refused):
        raise Refused("prepared auxiliary archive is unreadable") from None
    staged = assemble.Staged(
        root=prepared, stage=stage, auxiliary_archive=auxiliary,
        auxiliary_archive_sha256=auxiliary_digest,
        files=MappingProxyType({
            name: dict(row) for name, row in handoff["stage"]["files"].items()}),
        origins=MappingProxyType({}), source_blobs=MappingProxyType({}),
        identity=handoff["stage"]["identity"])
    assemble._verify_staged(staged, staged.identity)
    return handoff, staged


def runtime_from_environment(environ=None, *, runner=None, flatpak=FLATPAK_BIN,
                             host_check=None, build_git_tree=None,
                             check_runtime=None):
    """Credential-free runtime check; publish only the record and Git archive."""
    env = dict(os.environ if environ is None else environ)
    _require(TOKEN_ENV not in env,
             "credential-free runtime step received a read token")
    context = inputs_workflow._trusted_context(env)
    control = inputs_workflow._path_env(env, CONTROL_ENV, "control checkout")
    tools_lock = agent_inputs._control_tool_lock(control, context["workflow_sha"])
    root = _runtime_root(env, create=False)
    handoff, staged = _load_runtime_handoff(env, root, context, tools_lock)
    if host_check is None:
        require_flatpak_host(tools_lock)
    else:
        host_check(tools_lock)
    home = root / "flatpak-home"
    _require(not home.exists(), "Flatpak runtime home already exists")
    build = build_git_tree or fanout.build_git_tree
    check = check_runtime or fanout.check_flatpak_runtime
    git_tree = build(
        tools_lock, home, root / "git-build",
        runner=fanout._host_run if runner is None else runner,
        flatpak=flatpak)
    record = check(
        staged, tools_lock, home,
        runner=fanout._host_run if runner is None else runner,
        flatpak=flatpak, git_tree=git_tree)
    document = _runtime_document(record, handoff=handoff, git_tree=git_tree)
    record_raw = (json.dumps(document, sort_keys=True, separators=(",", ":"))
                  + "\n").encode("utf-8")
    _require(0 < len(record_raw) <= MAX_RUNTIME_RECORD_BYTES,
             "runtime record exceeds its size limit")
    record_path = root / "runtime.json"
    intake._write_private(record_path, record_raw)
    partial = root / "publish.partial"
    publisher = inputs_workflow._Publisher(partial)
    publisher.add_file(
        RUNTIME_RECORD_MEMBER, record_path, expected=intake._sha(record_raw),
        limit=MAX_RUNTIME_RECORD_BYTES, label="runtime record")
    publisher.add_file(
        RUNTIME_ARCHIVE_MEMBER, git_tree.archive,
        expected=git_tree.archive_sha256, limit=MAX_RUNTIME_ARCHIVE_BYTES,
        label="Git tree archive")
    members = publisher.finish()
    _require(set(members) == RUNTIME_MEMBERS,
             "runtime publish members differ from their allowlist")
    publish = root / "publish"
    _require(not os.path.lexists(publish),
             "runtime publish directory already exists")
    os.rename(partial, publish)
    inputs_workflow._write_outputs(env, {"publish": str(publish)})
    return document


# ---------------------------------------------------------------------------
# Control job: independent runtime artifact check and Flatpak assembly.
# ---------------------------------------------------------------------------

def _verify_runtime_artifact(reader, context, artifact_id, digest, destination,
                             *, now):
    run_id = context["run_id"]
    workflow_sha = context["workflow_sha"]
    records = package_inputs._artifact_listing(reader, run_id)
    purpose = context.get("purpose", "release")
    record = package_inputs._located_artifact(
        records, RUNTIME_ARTIFACT_NAME, artifact_id=artifact_id,
        digest=digest, run_id=run_id, workflow_sha=workflow_sha,
        purpose=purpose)
    sampled, _ = package_inputs._sampled_time(now, timedelta(0))
    package_inputs._remaining_lifetime(
        record, RUNTIME_ARTIFACT_NAME, sampled, timedelta(0))
    size = record["size_in_bytes"]
    _require(type(size) is int and 0 < size <= MAX_RUNTIME_UPLOAD_BYTES,
             "runtime check artifact size is out of bounds")
    destination.parent.mkdir(parents=True, exist_ok=True)
    intake._download_artifact(
        reader, artifact_id, RUNTIME_ARTIFACT_NAME, digest,
        MAX_RUNTIME_UPLOAD_BYTES, destination,
        same_run={"run_id": run_id, "workflow_sha": workflow_sha,
                  "purpose": purpose},
        expected_size=size)
    members = intake._read_zip_entries(destination, {
        RUNTIME_RECORD_MEMBER: MAX_RUNTIME_RECORD_BYTES,
        RUNTIME_ARCHIVE_MEMBER: MAX_RUNTIME_ARCHIVE_BYTES,
    })
    _require(set(members) == RUNTIME_MEMBERS,
             "runtime check artifact members differ from their allowlist")
    return record, members


def _validate_runtime_record(raw, *, context, lane_input, staged, git_tree,
                             tools_lock):
    document = intake._json(raw, "Flatpak runtime record")
    canonical = (json.dumps(document, sort_keys=True, separators=(",", ":"))
                 + "\n").encode("utf-8")
    _require(raw == canonical, "Flatpak runtime record is not canonical")
    _require(type(document) is dict
             and set(document) == {
                 "schemaVersion", "kind", "run", "bindingSha256", "version",
                 "stage", "runtime", "sdk", "git", "nodeVersion",
                 "nativeAddons", "flatpakSha256", "subject", "bundleSha256",
                 "checks"},
             "invalid Flatpak runtime record fields")
    _require(type(document["schemaVersion"]) is int
             and document["schemaVersion"] == 1,
             "invalid Flatpak runtime record schemaVersion")
    _require(type(document["kind"]) is str
             and document["kind"] == "intcad-client-flatpak-runtime-check",
             "invalid Flatpak runtime record kind")
    _require(type(document["subject"]) is str
             and document["subject"] == "staged-tree",
             "invalid Flatpak runtime record subject")
    _require(document["bundleSha256"] is None,
             "invalid Flatpak runtime record bundle digest")
    run = document["run"]
    _require(type(run) is dict
             and set(run) == {"id", "attempt", "workflowSha"},
             "invalid Flatpak runtime record run structure")
    _require(type(run["id"]) is int and run["id"] == context["run_id"],
             "Flatpak runtime record names another run ID")
    _require(type(run["attempt"]) is int
             and run["attempt"] == context["attempt"],
             "Flatpak runtime record names another attempt")
    _require(type(run["workflowSha"]) is str
             and run["workflowSha"] == context["workflow_sha"],
             "Flatpak runtime record names another workflow SHA")
    _require(type(document["bindingSha256"]) is str
             and intake._matches(intake.SHA, document["bindingSha256"])
             and document["bindingSha256"] == lane_input.shared.binding_sha256,
             "Flatpak runtime record names another binding")
    _require(type(document["version"]) is str
             and document["version"] == lane_input.shared.version,
             "Flatpak runtime record names another version")
    stage = document["stage"]
    _require(type(stage) is dict and set(stage) == {"identity"}
             and type(stage["identity"]) is str
             and intake._matches(intake.SHA, stage["identity"])
             and stage["identity"] == staged.identity,
             "Flatpak runtime record is for another staged tree")
    runtime = document["runtime"]
    _require(type(runtime) is dict
             and set(runtime) == {"ref", "commit"}
             and type(runtime["ref"]) is str
             and runtime["ref"] == fanout.FLATPAK_RUNTIME
             and type(runtime["commit"]) is str
             and runtime["commit"] == fanout.FLATPAK_RUNTIME_COMMITS["runtime"],
             "Flatpak runtime record names another runtime commit")
    sdk = document["sdk"]
    _require(type(sdk) is dict and set(sdk) == {"ref", "commit"}
             and type(sdk["ref"]) is str
             and sdk["ref"] == fanout.FLATPAK_SDK
             and type(sdk["commit"]) is str
             and sdk["commit"] == fanout.FLATPAK_RUNTIME_COMMITS["sdk"],
             "Flatpak runtime record names another Sdk commit")
    git = document["git"]
    _require(type(git) is dict
             and set(git) == {"version", "archiveSha256", "bytes"}
             and type(git["version"]) is str
             and git["version"] == flatpak_git.GIT_VERSION
             and type(git["archiveSha256"]) is str
             and intake._matches(intake.SHA, git["archiveSha256"])
             and git["archiveSha256"] == git_tree.archive_sha256
             and type(git["bytes"]) is int
             and git["bytes"] == git_tree.archive_bytes,
             "Flatpak runtime record Git result differs from the verified tree")
    agent = staged.stage / assemble.AGENT.rstrip("/")
    try:
        with producer._regular(agent / "agent.json") as stream:
            raw_agent = stream.read(1024 * 1024)
        manifest = json.loads(raw_agent)
    except (OSError, ValueError, producer.Refused):
        raise Refused("runtime record cannot read the staged agent manifest") from None
    _require(intake._sha(raw_agent)
             == staged.files[assemble.AGENT + "agent.json"]["sha256"]
             and type(manifest) is dict
             and type(manifest.get("node")) is str and bool(manifest["node"]),
             "staged agent manifest differs from its inventory")
    addons = sum(
        1 for name in staged.files
        if name.startswith(assemble.AGENT + "node_modules/")
        and name.endswith(".node"))
    _require(type(document["nodeVersion"]) is str
             and document["nodeVersion"] == "v" + manifest["node"]
             and type(document["nativeAddons"]) is int
             and addons > 0 and document["nativeAddons"] == addons,
             "Flatpak runtime record Node or add-on result differs from the staged tree")
    locked = tools_lock.tool("flatpak").executable_sha256
    _require(type(document["flatpakSha256"]) is str
             and intake._matches(intake.SHA, document["flatpakSha256"])
             and document["flatpakSha256"] == locked,
             "Flatpak runtime record does not name the locked flatpak program")
    checks = document["checks"]
    expected_checks = {
        "nodeRunsInRuntime": "PASS",
        "nativeAddonsLoadInRuntime": "PASS",
        "gitRunsInRuntime": "PASS",
        "agentSmokeInRuntime": "NOT_RUN",
    }
    _require(type(checks) is dict
             and set(checks) == set(expected_checks)
             and all(type(key) is str and type(value) is str
                     and checks[key] == expected_checks[key]
                     for key, value in checks.items()),
             "Flatpak runtime record does not report the expected check results")
    return fanout.RuntimeCheck(
        subject="staged-tree", staged_identity=staged.identity,
        runtime_commit=document["runtime"]["commit"],
        node_version=document["nodeVersion"],
        native_addons=document["nativeAddons"],
        flatpak_sha256=document["flatpakSha256"], bundle_sha256=None,
        sdk_commit=document["sdk"]["commit"],
        git_version=document["git"]["version"],
        git_archive_sha256=document["git"]["archiveSha256"])


def _validate_flatpak_format(record, members):
    _require(type(record) is dict
             and set(record) == {"approvalMember", "approvalArchiveSha256",
                                 "approvalSha256", "approvalArtifact",
                                 "evidence"},
             "invalid flatpak package input record")
    _require(record["approvalMember"] == "approval-flatpak.zip"
             and record["approvalArchiveSha256"]
             == members.get("approval-flatpak.zip")
             and intake._matches(intake.SHA, record["approvalSha256"])
             and record["approvalArtifact"] == "intcad-flatpak-approval",
             "invalid flatpak approval record")
    _require(type(record["evidence"]) is dict
             and set(record["evidence"]) == {"runtimeAbi", "toolchain"},
             "invalid flatpak evidence record")
    for key, row in record["evidence"].items():
        _require(type(row) is dict and set(row) == {"member", "sha256"}
                 and row["member"] == inputs_workflow.evidence_member("flatpak", key)
                 and row["sha256"] == members.get(row["member"]),
                 "invalid flatpak evidence member")
    referenced = {record["approvalMember"]} | {
        row["member"] for row in record["evidence"].values()}
    _require(referenced == set(members),
             "flatpak input members differ from their allowlist")


def _validate_flatpak_handoff(handoff):
    keys = {
        "schemaVersion", "kind", "run", "version", "bindingSha256",
        "source", "sourceDateEpoch", "toolLockSha256",
        "linuxPinsSha256", "linux", "artifacts", "agent", "runtime",
        "members", "formats", "gitSource"}
    reuse = None
    if type(handoff) is dict and "reuse" in handoff:
        import payload_reuse
        keys.add("reuse")
        reuse = payload_reuse.validate_reuse_document(handoff["reuse"])
    _require(type(handoff) is dict and set(handoff) == keys,
             "invalid Flatpak inputs handoff fields")
    _require(type(handoff["schemaVersion"]) is int
             and handoff["schemaVersion"] == 1
             and type(handoff["kind"]) is str
             and handoff["kind"] == "intcad-client-flatpak-inputs-handoff",
             "invalid Flatpak inputs handoff identity")
    run = handoff["run"]
    _require(type(run) is dict
             and set(run) == {"id", "attempt", "workflowSha"}
             and type(run["id"]) is int and run["id"] > 0
             and type(run["attempt"]) is int and run["attempt"] == 1
             and intake._matches(intake.COMMIT, run["workflowSha"]),
             "invalid Flatpak inputs handoff run")
    _require(type(handoff["version"]) is str
             and inputs_workflow.STABLE.fullmatch(handoff["version"]) is not None
             and intake._matches(intake.SHA, handoff["bindingSha256"])
             and intake._matches(intake.SHA, handoff["toolLockSha256"])
             and intake._matches(intake.SHA, handoff["linuxPinsSha256"]),
             "invalid Flatpak inputs handoff digest or version")
    source = handoff["source"]
    _require(type(source) is dict
             and set(source) == {"revision", "tree", "lockSha256"}
             and intake._matches(intake.COMMIT, source["revision"])
             and intake._matches(intake.COMMIT, source["tree"])
             and intake._matches(intake.SHA, source["lockSha256"])
             and type(handoff["sourceDateEpoch"]) is str
             and inputs_workflow.DECIMAL.fullmatch(
                 handoff["sourceDateEpoch"]) is not None,
             "invalid Flatpak inputs handoff source")
    artifacts = handoff["artifacts"]
    _require(type(artifacts) is dict
             and set(artifacts) == {"admission", "payload", "receipt", "agentTree"},
             "invalid Flatpak inputs handoff artifact pins")
    for label, pin in artifacts.items():
        inputs_workflow._pin_dict(pin, label)
    if reuse is not None:
        original = reuse["originalPins"]["lanes"]["linux"]
        _require(reuse["sourceRunId"] != handoff["run"]["id"]
                 and artifacts["payload"] == original["payload"]
                 and artifacts["receipt"] == original["receipt"],
                 "Flatpak inputs handoff reuse differs from its original pins")
    agent = handoff["agent"]
    _require(type(agent) is dict
             and set(agent) == {"lane", "platform", "target", "treeSha256",
                                "recordSha256"}
             and agent["lane"] == "linux"
             and (agent["platform"], agent["target"])
             == assemble.LANE_PLATFORMS["linux"]
             and intake._matches(intake.SHA, agent["treeSha256"])
             and intake._matches(intake.SHA, agent["recordSha256"]),
             "invalid Flatpak inputs handoff agent")
    linux = handoff["linux"]
    _require(type(linux) is dict and set(linux) == {"upload", "stage"}
             and type(linux["upload"]) is dict
             and set(linux["upload"]) == {"artifactName", "artifactId", "digest"}
             and linux["upload"]["artifactName"] == "intcad-package-inputs-linux"
             and type(linux["upload"]["artifactId"]) is int
             and linux["upload"]["artifactId"] > 0
             and intake._matches(intake.SHA, linux["upload"]["digest"]),
             "invalid Flatpak inputs handoff Linux identity")
    _validate_stage_pin(linux["stage"], handoff["version"])
    runtime = handoff["runtime"]
    _require(type(runtime) is dict
             and set(runtime) == {"artifactName", "artifactId", "digest",
                                  "members"}
             and runtime["artifactName"] == RUNTIME_ARTIFACT_NAME
             and type(runtime["artifactId"]) is int and runtime["artifactId"] > 0
             and intake._matches(intake.SHA, runtime["digest"])
             and type(runtime["members"]) is dict
             and set(runtime["members"]) == RUNTIME_MEMBERS
             and all(intake._matches(intake.SHA, value)
                     for value in runtime["members"].values()),
             "invalid Flatpak inputs handoff runtime check identity")
    members = handoff["members"]
    _require(type(members) is dict
             and set(members) == set(FLATPAK_MEMBERS)
             and all(intake._matches(intake.SHA, value)
                     for value in members.values()),
             "invalid Flatpak inputs handoff members")
    formats = handoff["formats"]
    _require(type(formats) is dict and set(formats) == {"flatpak"},
             "invalid Flatpak inputs handoff formats")
    _validate_flatpak_format(formats["flatpak"], members)
    git_source = handoff["gitSource"]
    tool = flatpak_git.SOURCE_TOOL
    _require(type(git_source) is dict
             and set(git_source) == {
                 "tool", "version", "member", "memberSha256", "bytes"}
             and git_source["tool"] == tool
             and git_source["version"] == flatpak_git.GIT_VERSION
             and git_source["member"] == GIT_SOURCE_MEMBER
             and intake._matches(intake.SHA, git_source["memberSha256"])
             and type(git_source["bytes"]) is int and git_source["bytes"] > 0,
             "invalid Flatpak inputs handoff Git source")
    return handoff


def _publish_directory(path, expected):
    _require(isinstance(path, Path) and path.is_absolute()
             and path.is_dir() and not path.is_symlink(),
             "Flatpak input publish directory is missing")
    entries = list(path.iterdir())
    _require({entry.name for entry in entries} == set(expected),
             "Flatpak input publish members differ from their allowlist")
    hashes, sizes = {}, {}
    for entry in entries:
        info = entry.lstat()
        _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                 "Flatpak input publish member is not a regular file")
        size, digest = intake._hash_path(entry)
        hashes[entry.name] = digest
        sizes[entry.name] = size
    return hashes, sizes


def _validate_publish_dirs(handoff, flatpak_publish, git_publish):
    flatpak_hashes, _ = _publish_directory(flatpak_publish, FLATPAK_MEMBERS)
    _require(flatpak_hashes == handoff["members"],
             "Flatpak input publish members differ from their pins")
    git_hashes, git_sizes = _publish_directory(git_publish, GIT_SOURCE_MEMBERS)
    _require(git_hashes == {
        GIT_SOURCE_MEMBER: handoff["gitSource"]["memberSha256"]}
        and git_sizes[GIT_SOURCE_MEMBER] == handoff["gitSource"]["bytes"],
        "Git source publish member differs from its pin")
    approval = intake._read_zip_member(
        flatpak_publish / "approval-flatpak.zip", "approval.json",
        fanout.MAX_APPROVAL_BYTES)
    record = handoff["formats"]["flatpak"]
    _require(intake._sha(approval) == record["approvalSha256"],
             "flatpak approval JSON differs from its pin")
    document = intake._json(approval, "flatpak approval")
    _require(type(document) is dict
             and document.get("format") == "flatpak"
             and document.get("bindingSha256") == handoff["bindingSha256"]
             and document.get("tarballSha256")
             == handoff["linux"]["stage"]["predictedTarball"]["sha256"],
             "flatpak approval binding or tarball differs from the handoff")
    runtime_abi = intake._read_regular(
        flatpak_publish / "evidence-flatpak-runtimeAbi.json",
        inputs_workflow.EVIDENCE_LIMIT, "flatpak runtime ABI evidence")
    _require(intake._sha(runtime_abi) == document.get("runtimeAbiSha256")
             and handoff["members"]["evidence-flatpak-runtimeAbi.json"]
             == intake._sha(runtime_abi),
             "flatpak runtime ABI evidence differs from its approval")
    for key in ("runtimeAbi", "toolchain"):
        row = record["evidence"][key]
        raw = intake._read_regular(
            flatpak_publish / row["member"], inputs_workflow.EVIDENCE_LIMIT,
            f"flatpak evidence {key}")
        _require(intake._sha(raw) == row["sha256"],
                 f"flatpak evidence {key} differs from its pin")
        evidence = intake._json(raw, f"flatpak evidence {key}")
        _require(type(evidence) is dict
                 and evidence.get("bindingSha256") == handoff["bindingSha256"]
                 and evidence.get("source") == {
                     "revision": handoff["source"]["revision"],
                     "tree": handoff["source"]["tree"]}
                 and ("artifactPins" not in evidence
                      or evidence["artifactPins"] == handoff["artifacts"]),
                 f"flatpak evidence {key} binding differs from the handoff")
        if key == "toolchain":
            _require(evidence.get("artifactPins") == handoff["artifacts"]
                     and evidence.get("tarballSha256")
                     == handoff["linux"]["stage"]["predictedTarball"]["sha256"],
                     "flatpak toolchain evidence differs from the handoff")
    abi = intake._json(runtime_abi, "flatpak runtime ABI evidence")
    measured = abi.get("measured", {})
    _require(abi.get("checks", {}).get("gitRunsInRuntime") == "PASS"
             and measured.get("gitVersion") == flatpak_git.GIT_VERSION
             and measured.get("sdkCommit")
             == fanout.FLATPAK_RUNTIME_COMMITS["sdk"]
             and measured.get("gitArchiveSha256")
             == handoff["runtime"]["members"][RUNTIME_ARCHIVE_MEMBER],
             "flatpak runtime ABI evidence lacks the measured Git result")


def assemble_from_environment(environ=None, *, reader=None, opener=None,
                              image=None, now=None, token=None):
    """Independently verify the runtime check and build the Flatpak inputs."""
    env, token_value = _take_token(environ, token)
    context = inputs_workflow._trusted_context(env)
    runtime_id = inputs_workflow._number_env(env, RUNTIME_ARTIFACT_ID_ENV)
    runtime_digest = inputs_workflow._pattern_env(
        env, RUNTIME_ARTIFACT_DIGEST_ENV, re.compile(intake.SHA))
    _require(reader is not None or (type(token_value) is str and bool(token_value)),
             "missing artifact read token")
    root = inputs_workflow._work_root(env, "flatpak", create=True)
    parts = _reconstruct_linux(
        env, root, reader=reader, image=image, now=now, token=token_value)
    reader = parts["reader"]
    # Independently require the selected control jobs to have succeeded.
    jobs_document = package_inputs._document(
        reader, package_inputs.JOBS_ROUTE.format(run_id=context["run_id"]),
        package_inputs.MAX_JOBS_BYTES, "release jobs record")
    package_inputs._validate_selected_jobs(
        jobs_document, (LINUX_INPUTS_JOB_NAME, RUNTIME_JOB_NAME),
        run_id=context["run_id"], workflow_sha=context["workflow_sha"])
    runtime_record, runtime_members = _verify_runtime_artifact(
        reader, context, runtime_id, runtime_digest,
        root / "runtime-check-artifact.zip", now=now)
    extra = root / "runtime-check" / RUNTIME_ARCHIVE_MEMBER
    extra.parent.mkdir(mode=0o700)
    intake._write_private(extra, runtime_members[RUNTIME_ARCHIVE_MEMBER])
    git_work = root / "git-tree"
    git_tree = flatpak_git.read_git_archive(extra, git_work)
    runtime_check = _validate_runtime_record(
        runtime_members[RUNTIME_RECORD_MEMBER], context=context,
        lane_input=parts["lane_input"], staged=parts["staged"],
        git_tree=git_tree, tools_lock=parts["tools_lock"])
    if opener is None:
        opener = package_tools.tool_opener()
    artifacts = assemble.assemble(
        "flatpak", parts["lane_input"], parts["agent"], parts["tools_lock"],
        root / "asm-flatpak", source=parts["candidate"], staged=parts["staged"],
        tarball=parts["predicted"], runtime_check=runtime_check,
        git_tree=git_tree, opener=opener, image=parts["image"])
    partial = root / "publish.partial"
    publisher = inputs_workflow._Publisher(partial)
    record = inputs_workflow._format_record(
        publisher, "flatpak", artifacts,
        approval_limit=fanout.MAX_APPROVAL_BYTES)
    _require(set(record["evidence"]) == {"runtimeAbi", "toolchain"},
             "Flatpak inputs did not produce both evidence documents")
    members = publisher.finish()
    _require(set(members) == FLATPAK_MEMBERS,
             "Flatpak input publish members differ from their allowlist")
    approval = intake._read_zip_member(
        partial / "approval-flatpak.zip", "approval.json",
        fanout.MAX_APPROVAL_BYTES)
    approval_document = intake._json(approval, "flatpak approval")
    _require(intake._sha(approval) == record["approvalSha256"]
             and approval_document.get("runtimeAbiSha256")
             == members["evidence-flatpak-runtimeAbi.json"],
             "flatpak approval evidence differs from the published evidence")
    publish = root / "publish"
    _require(not os.path.lexists(publish),
             "Flatpak input publish directory already exists")
    os.rename(partial, publish)

    source_root = package_tools.fetch_tool(
        parts["tools_lock"], flatpak_git.SOURCE_TOOL, root, opener)
    source_tool = parts["tools_lock"].tool(flatpak_git.SOURCE_TOOL)
    _require(source_tool.version == flatpak_git.GIT_VERSION
             and source_tool.url.endswith("/" + GIT_SOURCE_MEMBER)
             and intake._matches(intake.SHA, source_tool.sha256)
             and type(source_tool.bytes) is int and source_tool.bytes > 0,
             "invalid Git source archive pin")
    _require((source_root / flatpak_git.SOURCE_ROOT / "COPYING").is_file(),
             "Git source archive has no COPYING")
    archive = root / flatpak_git.SOURCE_TOOL / "archive"
    git_partial = root / "publish-git-source.partial"
    git_publisher = inputs_workflow._Publisher(git_partial)
    git_size, git_digest = git_publisher.add_file(
        GIT_SOURCE_MEMBER, archive, expected=source_tool.sha256,
        limit=source_tool.bytes, label="Git source archive")
    _require(git_size == source_tool.bytes
             and git_digest == source_tool.sha256,
             "Git source archive differs from the pinned tool")
    git_members = git_publisher.finish()
    _require(set(git_members) == GIT_SOURCE_MEMBERS,
             "Git source publish members differ from their allowlist")
    git_publish = root / "publish-git-source"
    _require(not os.path.lexists(git_publish),
             "Git source publish directory already exists")
    os.rename(git_partial, git_publish)

    handoff = {
        "schemaVersion": 1,
        "kind": "intcad-client-flatpak-inputs-handoff",
        "run": {"id": context["run_id"], "attempt": context["attempt"],
                "workflowSha": context["workflow_sha"]},
        "version": parts["lane_input"].shared.version,
        "bindingSha256": parts["lane_input"].shared.binding_sha256,
        "source": parts["pins"]["source"],
        "sourceDateEpoch": parts["lane_input"].shared.source_date_epoch,
        "toolLockSha256": parts["tools_lock"].sha256,
        "linuxPinsSha256": parts["pins_sha"],
        "linux": {"upload": parts["pins"]["upload"],
                  "stage": parts["pins"]["stage"]},
        "artifacts": inputs_workflow._artifact_pins(
            parts["lane_input"], parts["agent"]),
        "agent": inputs_workflow._agent_record(parts["agent"]),
        "runtime": {
            "artifactName": RUNTIME_ARTIFACT_NAME,
            "artifactId": runtime_id,
            "digest": runtime_digest,
            "members": {
                RUNTIME_RECORD_MEMBER: intake._sha(
                    runtime_members[RUNTIME_RECORD_MEMBER]),
                RUNTIME_ARCHIVE_MEMBER: intake._sha(
                    runtime_members[RUNTIME_ARCHIVE_MEMBER]),
            },
        },
        "members": members,
        "formats": {"flatpak": record},
        "gitSource": {
            "tool": flatpak_git.SOURCE_TOOL,
            "version": flatpak_git.GIT_VERSION,
            "member": GIT_SOURCE_MEMBER,
            "memberSha256": git_digest,
            "bytes": git_size,
        },
    }
    if parts["lane_input"].reuse is not None:
        handoff["reuse"] = parts["lane_input"].reuse
    _validate_flatpak_handoff(handoff)
    _validate_publish_dirs(handoff, publish, git_publish)
    _, digest = _write_handoff(
        root / "handoff.json", handoff, MAX_HANDOFF_BYTES,
        "Flatpak inputs handoff")
    inputs_workflow._write_outputs(env, {
        "publish": str(publish),
        "publish_git_source": str(git_publish),
        "handoff_sha256": digest,
    })
    return handoff


def _upload_identity_from(environ, id_name, digest_name, label):
    raw_id = environ.get(id_name)
    _require(type(raw_id) is str and inputs_workflow.DECIMAL.fullmatch(raw_id)
             is not None, f"invalid {label} upload artifact ID")
    raw_digest = environ.get(digest_name)
    _require(intake._matches(intake.SHA, raw_digest),
             f"invalid {label} upload artifact digest")
    return int(raw_id), raw_digest


def emit_pins_from_environment(environ=None):
    """Validate both upload identities and emit compact Flatpak pins."""
    env = os.environ if environ is None else environ
    _require(TOKEN_ENV not in env,
             "credential-free pins step received a read token")
    context = inputs_workflow._trusted_context(env)
    root = inputs_workflow._work_root(env, "flatpak", create=False)
    expected_handoff = env.get(inputs_workflow.HANDOFF_SHA_ENV)
    _require(intake._matches(intake.SHA, expected_handoff),
             "missing or invalid Flatpak inputs handoff digest")
    raw = intake._read_regular(
        root / "handoff.json", MAX_HANDOFF_BYTES, "Flatpak inputs handoff")
    _require(intake._sha(raw) == expected_handoff,
             "Flatpak inputs handoff differs from its measured digest")
    handoff = intake._json(raw, "Flatpak inputs handoff")
    _validate_flatpak_handoff(handoff)
    _require(handoff["run"] == {
        "id": context["run_id"], "attempt": context["attempt"],
        "workflowSha": context["workflow_sha"]},
        "Flatpak inputs handoff names another run")
    env_reuse = intake.reuse_environment(env)
    if "reuse" in handoff:
        if env_reuse is None:
            raise Refused(
                "Flatpak inputs handoff lacks the environment reuse locator")
        import payload_reuse
        payload_reuse.validate_reuse_locator(env_reuse)
        _require(payload_reuse.matches_locator(
                     handoff["reuse"], env_reuse),
                 "Flatpak inputs handoff reuse differs from the environment "
                 "reuse locator")
    elif env_reuse is not None:
        raise Refused(
            "Flatpak inputs handoff has no environment reuse locator")
    control = inputs_workflow._path_env(env, CONTROL_ENV, "control checkout")
    tools_lock = agent_inputs._control_tool_lock(control, context["workflow_sha"])
    _require(handoff["toolLockSha256"] == tools_lock.sha256,
             "Flatpak inputs handoff names another tool lock")
    source_tool = tools_lock.tool(flatpak_git.SOURCE_TOOL)
    _require(handoff["gitSource"]["tool"] == source_tool.name
             and handoff["gitSource"]["version"] == source_tool.version
             and handoff["gitSource"]["memberSha256"] == source_tool.sha256
             and handoff["gitSource"]["bytes"] == source_tool.bytes,
             "Git source pin differs from the control tool lock")
    publish = root / "publish"
    git_publish = root / "publish-git-source"
    _validate_publish_dirs(handoff, publish, git_publish)
    upload_id, upload_digest = _upload_identity_from(
        env, inputs_workflow.UPLOAD_ID_ENV,
        inputs_workflow.UPLOAD_DIGEST_ENV, "Flatpak inputs")
    git_id, git_digest = _upload_identity_from(
        env, GIT_UPLOAD_ID_ENV, GIT_UPLOAD_DIGEST_ENV, "Git source")
    _require(upload_id != git_id,
             "Flatpak inputs and Git source uploads must be independent artifacts")
    pins = {
        "schemaVersion": 1,
        "kind": "intcad-client-package-inputs-pins",
        "lane": "flatpak",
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
            "artifactName": ARTIFACT_NAME,
            "artifactId": upload_id,
            "digest": upload_digest,
        },
        "linux": {
            "pinsSha256": handoff["linuxPinsSha256"],
            "upload": handoff["linux"]["upload"],
            "stage": handoff["linux"]["stage"],
        },
        "runtimeCheck": handoff["runtime"],
        "gitSource": {
            "tool": handoff["gitSource"]["tool"],
            "version": handoff["gitSource"]["version"],
            "member": handoff["gitSource"]["member"],
            "memberSha256": handoff["gitSource"]["memberSha256"],
            "bytes": handoff["gitSource"]["bytes"],
            "upload": {
                "artifactName": GIT_SOURCE_ARTIFACT_NAME,
                "artifactId": git_id,
                "digest": git_digest,
            },
        },
    }
    if "reuse" in handoff:
        pins["reuse"] = handoff["reuse"]
    text = json.dumps(pins, sort_keys=True, separators=(",", ":"))
    _require(not any(char in text for char in "\r\n\x00"),
             "invalid pins output")
    inputs_workflow._write_outputs(env, {"pins": text})
    return text


def main(argv=None, environ=None):
    parser = inputs_workflow._RefusingArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=(
        "provision", "prepare", "runtime", "assemble", "pins"))
    source = os.environ if environ is None else environ
    env = dict(source)
    token = env.pop(TOKEN_ENV, None)
    # Remove the token before any child program can inherit the environment.
    os.environ.pop(TOKEN_ENV, None)
    try:
        arguments = parser.parse_args(argv)
        if arguments.phase == "provision":
            if token is not None:
                raise Refused("credential-free step received a read token")
            provision_from_environment(env)
        elif arguments.phase == "prepare":
            prepare_from_environment(env, token=token)
        elif arguments.phase == "runtime":
            if token is not None:
                raise Refused("credential-free step received a read token")
            runtime_from_environment(env)
        elif arguments.phase == "assemble":
            assemble_from_environment(env, token=token)
        else:
            if token is not None:
                raise Refused("credential-free step received a read token")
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
    messages = {
        "provision": "PASS: Flatpak runtime host prerequisites measured.",
        "prepare": "PASS: Flatpak runtime inputs prepared and matched.",
        "runtime": "PASS: Flatpak runtime check record published.",
        "assemble": "PASS: Flatpak inputs assembled, measured and published.",
        "pins": "PASS: Flatpak inputs upload identities validated; pins emitted.",
    }
    print(messages[arguments.phase])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
