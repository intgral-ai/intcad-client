"""Protected MSI/DMG jobs: fixed-ID intake, no-token production, exact readback."""

import argparse
import json
import os
from pathlib import Path, PurePosixPath
import re
import sys
import time
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener
from zipfile import ZipFile

import linux_tarball_workflow as intake
import release_rehearsal as rehearsal
import native_package_readback as native
from make_linux_tarball import Refused, _regular, _measure, _validate_binding


LANES = {"msi": ("windows-2025", "windows-x64"), "dmg": ("macos-15", "macos-aarch64")}
ZIP_LIMIT = native.MAX_NATIVE_ARCHIVE_BYTES
NAME = re.compile(r"[A-Za-z0-9_.@+ -]+(?:/[A-Za-z0-9_.@+ -]+)*")
# The built-in agent tree keeps runtime files Node needs as shipped: empty
# modules and a '$' in a file name. Only that folder may carry them.
AGENT_PREFIXES = {"msi": "mastra-agent/",
                  "dmg": "Intcad.app/Contents/Resources/mastra-agent/"}
AGENT_NAME = re.compile(r"[A-Za-z0-9_.@+ $-]+(?:/[A-Za-z0-9_.@+ $-]+)*")
EMPTY_SHA256 = intake._sha(b"")
# The DMG kit: Apple's hdiutil builds the image, and codesign seals the
# approved bundle ad hoc before it (native_package_readback.seal_app_bundle).
DMG_KIT = {"hdiutil", "codesign"}
INPUT_PINS_ENV = "NATIVE_INPUT_PINS"
# Where package_tools._vc_place puts the candidate's runtime receipt in the
# agent folder.
VC_RUNTIME_RECEIPT = "vc-runtime-receipt.json"
TOKEN_ENV = "NATIVE_ARTIFACT_TOKEN"
# package_inputs MAX_RUN_BYTES/MAX_JOBS_BYTES/MAX_ARTIFACT_PAGE_BYTES.
_RUN_BYTES = 1024 * 1024
_JOBS_BYTES = 4 * 1024 * 1024
_LISTING_BYTES = 4 * 1024 * 1024
_RUN_ROUTE = re.compile(
    r"repos/intgral-ai/intcad-client/actions/runs/([1-9][0-9]{0,19})")
_JOBS_ROUTE = re.compile(
    r"repos/intgral-ai/intcad-client/actions/runs/([1-9][0-9]{0,19})/"
    r"attempts/1/jobs\?per_page=100")
_LISTING_ROUTE = re.compile(
    r"repos/intgral-ai/intcad-client/actions/runs/([1-9][0-9]{0,19})/"
    r"artifacts\?per_page=100&page=[1-5]"
)


class ClientArtifactRedirect(HTTPRedirectHandler):
    """Follow GitHub's signed Client artifact URLs without forwarding credentials."""

    def redirect_request(self, request, fp, code, msg, headers, newurl):
        target = urlsplit(newurl)
        host = target.hostname or ""
        intake._require(target.scheme == "https" and target.port in (None, 443) and
                        target.username is None and target.password is None and
                        (host == "pipelines.actions.githubusercontent.com" or
                         re.fullmatch(r"productionresultssa[0-9]{1,3}\.blob\.core\.windows\.net", host)),
                        "Client artifact redirect host is not permitted")
        return Request(newurl, headers={"Accept": "*/*", "User-Agent": "IntCAD-private-packaging"})


class Reader:
    def __init__(self, token, *, listing_run_id=None, reuse_run_id=None):
        intake._require(token and re.fullmatch(r"[!-~]+", token), "missing native artifact token")
        allowed_runs = set()
        for label, value in (("listing", listing_run_id),
                             ("reuse", reuse_run_id)):
            if value is not None:
                intake._require(type(value) is int
                                and 0 < value < 10**20,
                                f"invalid native artifact {label} run")
                allowed_runs.add(value)
        self.token = token
        self.listing_run_id = listing_run_id
        self.reuse_run_id = reuse_run_id
        self.allowed_run_ids = frozenset(allowed_runs)
        self.opener = build_opener(ProxyHandler({}), ClientArtifactRedirect())

    def _read(self, path, limit, sink):
        allowed = re.fullmatch(
            r"repos/intgral-ai/intcad-client/actions/artifacts/"
            r"[1-9][0-9]*(?:/zip)?", path) is not None
        if not allowed and self.allowed_run_ids:
            for route, limit_expected in (
                    (_LISTING_ROUTE, _LISTING_BYTES),
                    (_JOBS_ROUTE, _JOBS_BYTES),
                    (_RUN_ROUTE, _RUN_BYTES)):
                match = route.fullmatch(path)
                if match is not None:
                    allowed = (int(match.group(1)) in self.allowed_run_ids
                               and limit == limit_expected)
                    break
        intake._require(allowed, "invalid native artifact route")
        request = Request("https://api.github.com/" + path, headers={
            "Authorization": "Bearer " + self.token, "User-Agent": "IntCAD-private-packaging",
        })
        deadline = time.monotonic() + 180
        with self.opener.open(request, timeout=20) as response:
            size = 0
            while True:
                intake._require(time.monotonic() < deadline, "native artifact download timed out")
                chunk = response.read(min(1024 * 1024, limit - size + 1))
                if not chunk:
                    return
                size += len(chunk)
                intake._require(size <= limit, "native artifact exceeds byte limit")
                sink.write(chunk)

    def download(self, path, limit, sink):
        self._read(path, limit, sink)

    def fetch(self, path, limit):
        from io import BytesIO
        buffer = BytesIO()
        self._read(path, limit, buffer)
        return buffer.getvalue()


def download(reader, artifact, name, digest, destination, *, same_run=None):
    record = intake._artifact_record(reader, artifact, name, digest, ZIP_LIMIT, same_run=same_run)
    with destination.open("xb") as sink:
        reader.download(intake.transport._zip_path(artifact), record["size_in_bytes"], sink)
    with _regular(destination) as data:
        intake._require(_measure(data, byte_limit=ZIP_LIMIT) == (record["size_in_bytes"], digest),
                        "native artifact archive digest mismatch")


def _agent_member(kind, label, name):
    """Report whether a files entry lives in the lane's built-in agent folder."""
    return label == "files" and name.startswith(AGENT_PREFIXES[kind])


def _agent_empty(fact):
    """An agent file may be empty only as the empty digest in read-only mode."""
    return (type(fact["size"]) is int and fact["size"] == 0
            and fact["sha256"] == EMPTY_SHA256 and fact["mode"] == "0644")


def extract_materials(path, approval_digest, binding, kind, stage, kit):
    with ZipFile(path) as archive:
        info = archive.getinfo("approval.json")
        intake._require(0 < info.file_size <= 16 * 1024 * 1024, "native approval size invalid")
        raw = archive.read(info)
        intake._require(intake._sha(raw) == approval_digest, "native approval digest mismatch")
        approval = intake._json(raw, "native approval")
        intake._require(type(approval) is dict and set(approval) ==
                        {"format", "binding", "files", "kit", "fileIds"},
                        "invalid native approval")
        intake._require(approval["format"] == kind and approval["binding"] == binding,
                        "native approval format or binding mismatch")
        expected = {}
        for label in ("files", "kit"):
            inventory = approval[label]
            intake._require(type(inventory) is dict and 0 < len(inventory) <= 50_000,
                            "invalid native inventory")
            folded = set()
            for name, fact in inventory.items():
                relaxed = _agent_member(kind, label, name)
                parts = name.split("/")
                intake._require((AGENT_NAME if relaxed else NAME).fullmatch(name) and
                                all(part not in ("", ".", "..")
                                    and not part.endswith((" ", ".")) and
                                    not getattr(os.path, "isreserved", lambda _: False)(part)
                                    for part in parts)
                                and name.casefold() not in folded, "unsafe native member path")
                folded.add(name.casefold())
                intake._require(type(fact) is dict and set(fact) == {"sha256", "size", "mode"} and
                                intake._matches(intake.SHA, fact["sha256"]) and
                                (intake._positive(fact["size"]) or
                                 (relaxed and _agent_empty(fact))) and
                                fact["size"] <= ZIP_LIMIT // 2 and
                                fact["mode"] in ("0644", "0755"), "invalid native member pin")
                if label == "files" and name in native.BINARY_LAYOUTS[kind].values():
                    continue
                expected[f"{label}/{name}"] = (fact, (stage if label == "files" else kit) / PurePosixPath(name))
        intake._require(sum(fact["size"] for fact, _ in expected.values()) <= ZIP_LIMIT,
                        "native materials exceed staging limit")
        names = ["approval.json", *expected]
        intake._require(sorted(archive.namelist()) == sorted(names), "native material archive member set mismatch")
        for name, (fact, destination) in expected.items():
            entry = archive.getinfo(name)
            intake._require(not entry.is_dir() and entry.orig_filename == name and
                            entry.file_size == fact["size"], "native material member size mismatch")
            destination.parent.mkdir(parents=True, exist_ok=True)
            with archive.open(entry) as incoming, destination.open("xb") as outgoing:
                measured = _measure(incoming, outgoing, fact["size"])
            intake._require(measured == (fact["size"], fact["sha256"]), "native material member digest mismatch")
            destination.chmod(int(fact["mode"], 8))
    return approval


def _take_token(env, token=None):
    """Take the read token out of the process environment before any subprocess."""
    if token is None:
        token = env.get(TOKEN_ENV)
    if type(env) is dict and env is not os.environ:
        env.pop(TOKEN_ENV, None)
    os.environ.pop(TOKEN_ENV, None)
    return token


def _artifact(kind_name, context):
    return rehearsal.artifact_name(kind_name, context.get("purpose", "release"))


def _require_lane(kind, context):
    """Refuse a rehearsal of another lane before any read or write.

    The caller context carries the strictly validated rehearsal ``lane``; a
    release context carries none. MSI and DMG are checked the same way in
    every phase.
    """
    intake._require(kind in LANES, "unknown native package lane")
    purpose = context.get("purpose", "release")
    if purpose == rehearsal.PURPOSE_REHEARSAL:
        intake._require(context.get("lane") == kind,
                        f"{kind.upper()} rehearsal requires the {kind} lane")
    else:
        intake._require(purpose == rehearsal.PURPOSE_RELEASE
                        and context.get("lane") is None,
                        "a release run has no rehearsal lane")


def _require_binding_purpose(binding, context):
    try:
        intake._require(rehearsal.binding_purpose(binding)
                        == context.get("purpose", "release"),
                        "native binding purpose differs from the caller")
    except ValueError as error:
        raise Refused(str(error)) from None


def _prepare_msi(env, work, context, *, now=None, token=None):
    import package_inputs
    import package_inputs_workflow as inputs_workflow
    import package_tools

    token = _take_token(env, token)
    _require_lane("msi", context)

    policy_path = Path(intake._environment_text(
        env, "INTCAD_LINUX_TAR_POLICY")).resolve()
    intake._require(
        policy_path.parts[-3:] == (
            ".github", "release-drafts", "linux_tarball_policy.json"),
        "invalid tarball policy control path")
    control = policy_path.parents[2]
    relative = ".github/release-drafts/package_tools.lock.json"
    tools_lock = package_tools.load_tool_lock(
        control / relative, control=control,
        workflow_sha=context["workflow_sha"], relative=relative)
    pins, pins_raw, pins_sha = inputs_workflow.parse_input_pins(
        env.get(INPUT_PINS_ENV), "msi", context, tools_lock)
    binding_sha256 = intake._environment_text(
        env, "RELEASE_BINDING_SHA256", intake.SHA)
    intake._require(pins["bindingSha256"] == binding_sha256,
                    "MSI inputs pins binding differs from the release admission")
    admission_id = intake._environment_number(env, "ADMISSION_ID")
    admission_digest = intake._environment_text(
        env, "ADMISSION_SHA256", intake.SHA)
    payload_id = intake._environment_number(env, "PAYLOAD_ID")
    payload_digest = intake._environment_text(
        env, "PAYLOAD_SHA256", intake.SHA)
    admission = pins["artifacts"]["admission"]
    payload = pins["artifacts"]["payload"]
    intake._require(
        admission["artifactId"] == admission_id
        and admission["digest"] == admission_digest
        and admission["name"] == _artifact(intake.ADMISSION_ARTIFACT_NAME, context),
        "MSI inputs pins admission differs from the release admission")
    payload_name = "intcad-native-package-payload-" + LANES["msi"][0]
    intake._require(
        payload["artifactId"] == payload_id
        and payload["digest"] == payload_digest
        and payload["name"] == _artifact(payload_name, context),
        "MSI inputs pins payload differs from the windows job outputs")
    work.mkdir(mode=0o700)
    reuse = pins.get("reuse")
    reader_context = dict(context)
    if reuse is not None:
        import payload_reuse
        payload_reuse.validate_reuse_document(reuse)
        reader_context["reuse"] = {
            "run_id": reuse["sourceRunId"],
            "workflow_sha": reuse["workflowSha"],
        }
    reader = (Reader(token, listing_run_id=context["run_id"])
              if reuse is None else
              Reader(token, listing_run_id=context["run_id"],
                     reuse_run_id=reuse["sourceRunId"]))
    sampled, min_lifetime = package_inputs._sampled_time_for_purpose(
        now, context.get("purpose", "release"))
    outer = work / "inputs-upload.zip"
    inputs_workflow.verify_input_upload(
        reader, context, pins, outer, now=sampled, min_lifetime=min_lifetime)
    limits = inputs_workflow.member_limits("msi")
    record = pins["formats"]["msi"]
    member = record["approvalMember"]
    archive = work / "approval.zip"
    intake._extract_outer_member(
        outer, member, record["approvalArchiveSha256"], limits[member],
        archive)
    raw = intake._read_zip_member(
        archive, "approval.json", inputs_workflow.MSI_APPROVAL_BYTES)
    intake._require(intake._sha(raw) == record["approvalSha256"],
                    "MSI approval JSON digest mismatch")
    for identifier, name, digest, filename in (
        (admission["artifactId"], admission["name"], admission["digest"],
         "admission.zip"),
        (payload["artifactId"], payload["name"], payload["digest"],
         "payload.zip"),
    ):
        download(reader, identifier, name, digest, work / filename,
                 same_run=reader_context)
    intake._write_output(env, {"approval_sha256": record["approvalSha256"]})


def _control_directory(env):
    for name in ("INTCAD_NATIVE_CONTROL", "INTCAD_PACKAGE_INPUTS_CONTROL"):
        if name in env:
            path = Path(intake._environment_text(env, name))
            intake._require(path.is_absolute() and path.is_dir()
                            and not path.is_symlink(),
                            "native control checkout is missing")
            return path
    policy_path = Path(intake._environment_text(
        env, "INTCAD_LINUX_TAR_POLICY")).resolve()
    intake._require(
        policy_path.parts[-3:] == (
            ".github", "release-drafts", "linux_tarball_policy.json"),
        "invalid tarball policy control path")
    return policy_path.parents[2]


def _repository_directory(env):
    for name in ("INTCAD_NATIVE_REPOSITORY",
                 "INTCAD_PACKAGE_INPUTS_REPOSITORY"):
        if name in env:
            path = Path(intake._environment_text(env, name))
            intake._require(path.is_absolute() and path.is_dir()
                            and not path.is_symlink(),
                            "candidate repository is missing")
            return path
    raise Refused("candidate repository is missing")


def _locator_number(value, label):
    intake._require(type(value) is str
                    and intake._matches(intake.POSITIVE, value),
                    f"invalid {label}")
    return int(value)


def _require_pin(pin, *, name, artifact_id, digest, label):
    intake._require(pin["name"] == name and pin["artifactId"] == artifact_id
                    and pin["digest"] == digest,
                    f"DMG inputs pins {label} differs from upstream outputs")


def _prepare_dmg(env, work, context, *, now=None, image=None, token=None):
    import agent_inputs
    import package_assemble
    import package_assemble_native
    import package_inputs
    import package_inputs_workflow as inputs_workflow
    import package_tools

    token = _take_token(env, token)
    _require_lane("dmg", context)
    control = _control_directory(env)
    relative = ".github/release-drafts/package_tools.lock.json"
    tools_lock = package_tools.load_tool_lock(
        control / relative, control=control,
        workflow_sha=context["workflow_sha"], relative=relative)
    pins, pins_raw, pins_sha = inputs_workflow.parse_input_pins(
        env.get(INPUT_PINS_ENV), "dmg", context, tools_lock)
    admission = inputs_workflow._collect_outputs(
        env, inputs_workflow.ADMISSION_ENV, "release admission")
    native_outputs = inputs_workflow._collect_outputs(
        env, inputs_workflow.NATIVE_ENV, "dmg payload",
        allow_empty_missing=("cache_handoff",))
    agent_outputs = inputs_workflow._collect_outputs(
        env, inputs_workflow.AGENT_ENV, "agent tree")
    smoke_outputs = inputs_workflow._collect_outputs(
        env, inputs_workflow.SMOKE_ENV, "agent smoke")
    intake._require(pins["bindingSha256"] == admission["binding_sha256"],
                    "DMG inputs pins binding differs from the release admission")
    if "RELEASE_BINDING_SHA256" in env:
        intake._require(
            pins["bindingSha256"] == env["RELEASE_BINDING_SHA256"],
            "DMG inputs pins binding differs from the release admission")
    intake._require(
        type(admission["artifact_digest"]) is str
        and re.fullmatch(r"[0-9a-f]{64}", admission["artifact_digest"]) is not None,
        "invalid release admission output artifact_digest")
    artifacts = pins["artifacts"]
    purpose = context.get("purpose", "release")
    _require_pin(
        artifacts["admission"], name=_artifact(intake.ADMISSION_ARTIFACT_NAME, context),
        artifact_id=_locator_number(
            admission["artifact_id"], "release admission output artifact_id"),
        digest="sha256:" + admission["artifact_digest"],
        label="admission")
    _require_pin(
        artifacts["payload"],
        name=_artifact("intcad-native-package-payload-" + LANES["dmg"][0], context),
        artifact_id=_locator_number(
            native_outputs["package_payload_id"], "dmg payload output package_payload_id"),
        digest=native_outputs["package_payload_sha256"], label="payload")
    _require_pin(
        artifacts["receipt"],
        name=_artifact("intcad-desktop-native-" + LANES["dmg"][0], context),
        artifact_id=_locator_number(
            native_outputs["receipt_artifact_id"], "dmg payload output receipt_artifact_id"),
        digest=native_outputs["receipt_artifact_digest"], label="receipt")
    _require_pin(
        artifacts["agentTree"],
        name=_artifact(package_assemble.AGENT_TREE_PREFIX
                       + package_assemble.LANE_PLATFORMS["dmg"][0], context),
        artifact_id=_locator_number(
            agent_outputs["artifact_id"], "agent tree output artifact_id"),
        digest=agent_outputs["artifact_digest"], label="agent tree")
    _require_pin(
        artifacts["agentSmoke"],
        name=_artifact(package_assemble.AGENT_SMOKE_PREFIX
                       + package_assemble.LANE_PLATFORMS["dmg"][0], context),
        artifact_id=_locator_number(
            smoke_outputs["artifact_id"], "agent smoke output artifact_id"),
        digest=smoke_outputs["artifact_digest"], label="agent smoke")
    for label, digest in (
            ("payload", artifacts["payload"]["digest"]),
            ("receipt", artifacts["receipt"]["digest"]),
            ("agent tree", artifacts["agentTree"]["digest"]),
            ("agent smoke", artifacts["agentSmoke"]["digest"])):
        intake._require(intake._matches(intake.SHA, digest),
                        f"invalid DMG inputs pins {label} digest")
    work.mkdir(mode=0o700)
    reuse = pins.get("reuse")
    if reuse is not None:
        import payload_reuse
        payload_reuse.validate_reuse_document(reuse)
    reader = (Reader(token, listing_run_id=context["run_id"])
              if reuse is None else
              Reader(token, listing_run_id=context["run_id"],
                     reuse_run_id=reuse["sourceRunId"]))
    sampled, min_lifetime = package_inputs._sampled_time_for_purpose(
        now, context.get("purpose", "release"))
    outer = work / "inputs-upload.zip"
    inputs_workflow.verify_input_upload(
        reader, context, pins, outer, now=sampled, min_lifetime=min_lifetime)
    record = pins["formats"]["dmg"]
    member = record["manifestMember"]
    limits = inputs_workflow.member_limits("dmg")
    manifest_path = work / "stage-manifest.json"
    intake._extract_outer_member(
        outer, member, record["manifestSha256"], limits[member], manifest_path)
    raw_manifest = intake._read_regular(
        manifest_path, limits[member], "DMG stage manifest")
    intake._require(
        intake._sha(raw_manifest) == record["manifestSha256"]
        and len(raw_manifest) == record["manifestBytes"],
        "DMG stage manifest digest or size mismatch")
    locators = {"admission": admission, "dmg": native_outputs}
    agent_locators = {"agent": agent_outputs, "smoke": smoke_outputs}
    lane_input = package_inputs.load_inputs(
        context["run_id"], reader, work / "lane-inputs",
        control=control, trusted_control_sha=context["workflow_sha"],
        lane="dmg", locators=locators, now=sampled,
        min_lifetime=min_lifetime, reuse=reuse,
        candidate=_repository_directory(env),
        purpose=context.get("purpose", "release"))
    intake._require(lane_input.reuse == reuse,
                    "loaded DMG reuse provenance differs from the request")
    agent_inputs_value = agent_inputs.load_agent_inputs(
        lane_input, reader, work / "agent", control=control,
        trusted_control_sha=context["workflow_sha"],
        locators=agent_locators, now=sampled, min_lifetime=min_lifetime)
    for label, measured in (
            ("admission", lane_input.shared.admission_artifact),
            ("payload", lane_input.payload_artifact),
            ("receipt", lane_input.receipt),
            ("agentTree", agent_inputs_value.tree_artifact),
            ("agentSmoke", agent_inputs_value.smoke_artifact)):
        intake._require(artifacts[label] == {
            "name": measured.name, "artifactId": measured.artifact_id,
            "digest": measured.digest, "size": measured.size,
        }, f"DMG inputs pins {label} differs from loaded inputs")
    repository = _repository_directory(env)
    candidate = package_inputs.export_candidate(
        repository, lane_input, work / "candidate")
    assembled = package_assemble_native.assemble_dmg(
        manifest_path, lane_input, agent_inputs_value, tools_lock, work,
        source=candidate, image=image)
    intake._write_output(
        env, {"approval_sha256": assembled.approval_sha256})


def prepare(kind, env, work, context, *, now=None, image=None, token=None):
    token = _take_token(env, token)
    _require_lane(kind, context)
    if kind == "msi":
        return _prepare_msi(env, work, context, now=now, token=token)
    return _prepare_dmg(env, work, context, now=now, image=image,
                        token=token)


def _finish_dmg_stage(env, work, binding, approval, root, kit, approval_sha):
    intake._require(set(approval["kit"]) == DMG_KIT and not approval["fileIds"],
                    "invalid DMG tool layout")
    native.verify_installer_tree(kit, approval["kit"])
    # The approval pins the bytes before signing. Sealing may change only the
    # Mach-O files it signs and add _CodeSignature/; the image is read back
    # against what sealing left, which is recorded here.
    sealed, signed = native.seal_app_bundle(
        root, approval["files"], kit / "codesign",
        approval["kit"]["codesign"]["sha256"])
    record = work / "sealed-inventory.json"
    record.write_bytes((json.dumps({
        "schemaVersion": 1, "kind": "intcad-client-dmg-sealed-inventory",
        "approvalSha256": approval_sha, **signed, "files": sealed,
    }, sort_keys=True, indent=1) + "\n").encode())
    name = f"intcad-{binding['version']}-{LANES['dmg'][1]}.dmg"
    package = work / name
    native.produce_dmg(root, sealed, kit / "hdiutil",
                       approval["kit"]["hdiutil"]["sha256"], package)
    with _regular(package) as disk:
        size, digest = _measure(disk, byte_limit=ZIP_LIMIT)
    outputs = {
        "package": str(package), "name": name, "bytes": size,
        "sha256": digest, "sealed_inventory": str(record),
        "sealed_inventory_sha256": intake._sha(record.read_bytes())}
    if _rehearsal_binding(binding):
        outputs["readback_record"] = str(_write_record(
            work / "dmg-readback.json", {
                "schemaVersion": 1,
                "kind": "intcad-client-rehearsal-dmg-record",
                "purpose": "rehearsal",
                "version": binding["version"],
                "buildInfo": "PASS",
                "tools": {
                    "hdiutil": dict(approval["kit"]["hdiutil"]),
                    "codesign": dict(approval["kit"]["codesign"]),
                },
                "sealing": {
                    "signed": signed["signed"],
                    "added": sorted(signed["added"]),
                },
                "readback": {
                    "sealedFiles": len(sealed),
                    "sealedInventorySha256": intake._sha(record.read_bytes()),
                    "packageSha256": digest,
                    "packageBytes": size,
                    "mountedReadback": "PASS",
                },
            }))
    intake._write_output(env, outputs)


def _stage_prepared_dmg(env, work, context):
    archive = work / "lane-inputs" / "admission.zip"
    intake._require(archive.is_file(), "staged admission archive is missing")
    with _regular(archive) as disk:
        _, actual = _measure(disk, byte_limit=ZIP_LIMIT)
    intake._require(actual == env["ADMISSION_SHA256"],
                    "staged admission archive digest mismatch")
    members = intake._read_zip_entries(
        archive, {"binding.json": 16 * 1024, "admission.json": 64 * 1024})
    raw = members["binding.json"]
    intake._require(intake._sha(raw) == env["RELEASE_BINDING_SHA256"],
                    "native binding digest mismatch")
    binding = intake._json(raw, "release binding")
    _validate_binding(binding)
    _require_binding_purpose(binding, context)
    intake._require(
        (binding["runId"], binding["runAttempt"], binding["workflowSha"]) ==
        (context["run_id"], context["attempt"], context["workflow_sha"]),
        "native binding is not for this attempt")
    root = work / "dmg" / "stage"
    kit = work / "dmg" / "kit"
    approval_path = work / "dmg" / "approval.json"
    intake._require(approval_path.is_file(), "staged DMG approval is missing")
    intake._require(root.is_dir() and not root.is_symlink(),
                    "staged DMG tree is missing")
    intake._require(kit.is_dir() and not kit.is_symlink(),
                    "staged DMG kit is missing")
    raw_approval = intake._read_regular(
        approval_path, 16 * 1024 * 1024, "native approval")
    intake._require(
        intake._sha(raw_approval) == env["NATIVE_APPROVAL_SHA256"],
        "native approval digest mismatch")
    approval = intake._json(raw_approval, "native approval")
    intake._require(
        type(approval) is dict
        and set(approval) == {"format", "binding", "files", "kit", "fileIds"}
        and approval["format"] == "dmg"
        and approval["binding"] == binding,
        "native approval format or binding mismatch")
    intake._require(set(approval["kit"]) == DMG_KIT and not approval["fileIds"],
                    "invalid DMG tool layout")
    native.verify_installer_tree(root, approval["files"])
    native.verify_installer_tree(kit, approval["kit"])
    payload = work / "lane-inputs" / "native-payload-dmg.zip"
    intake._require(payload.is_file(), "staged native payload archive is missing")
    with _regular(payload) as disk:
        _, payload_digest = _measure(disk, byte_limit=ZIP_LIMIT)
    intake._require(payload_digest == env["PAYLOAD_SHA256"],
                    "staged native payload archive digest mismatch")
    pins = intake._json(env["PAYLOAD_BINARY_PINS"].encode(),
                        "native binary pins")
    intake._require(
        type(pins) is dict and set(pins) == set(native.BINARY_LAYOUTS["dmg"]),
        "invalid native binary pins")
    for name, relative in native.BINARY_LAYOUTS["dmg"].items():
        fact = approval["files"].get(relative)
        intake._require(
            type(fact) is dict
            and pins[name] == {"sha256": fact["sha256"], "bytes": fact["size"]},
            "staged native payload differs from its binary pin")
    # The staged desktop program must carry this release's build-info record.
    native.check_build_info("dmg", root, native.release_build_info(
        binding, env.get("RELEASE_SOURCE_DATE_EPOCH")))
    _finish_dmg_stage(env, work, binding, approval, root, kit,
                      env["NATIVE_APPROVAL_SHA256"])


def _rehearsal_binding(binding):
    """Report whether an already validated binding is a rehearsal binding.

    The lane writes its readback record for rehearsal evidence only under a
    rehearsal binding; a release run writes no extra file.
    """
    try:
        return rehearsal.binding_purpose(binding) == rehearsal.PURPOSE_REHEARSAL
    except ValueError as error:
        raise Refused(str(error)) from None


def _msi_runtime_evidence(root, approval, tools_lock):
    """Measure the agent's Visual C++ runtime in the staged MSI tree.

    No Windows job exports the runtime (design W, section 5): ``build_agent``
    takes ``VCRUNTIME140.dll`` from the Visual Studio package the tool lock
    pins and places it beside the native modules its receipt names. This
    reads that approved receipt from the staged tree, resolves every file in
    the trusted tool lock (version, length, digest and source package) and
    measures each placement in the tree the MSI is built from. The result
    names the MSI File ID of each placement; ``produce_msi`` reads the
    cabinet back against the same approval.
    """
    import package_tools

    prefix = AGENT_PREFIXES["msi"]
    files = approval["files"]
    receipt_name = prefix + VC_RUNTIME_RECEIPT
    pinned = files.get(receipt_name)
    intake._require(type(pinned) is dict,
                    "the staged agent carries no Visual C++ runtime receipt")
    raw = intake._read_regular(
        root.joinpath(*receipt_name.split("/")), 1024 * 1024,
        "staged Visual C++ runtime receipt")
    intake._require(intake._sha(raw) == pinned["sha256"]
                    and len(raw) == pinned["size"],
                    "staged Visual C++ runtime receipt differs from its approval")
    receipt = intake._json(raw, "staged Visual C++ runtime receipt")
    intake._require(type(receipt) is dict and type(receipt.get("files")) is list
                    and bool(receipt["files"]),
                    "invalid staged Visual C++ runtime receipt")
    file_ids = {path: identity for identity, path in approval["fileIds"].items()}
    rows = []
    for file in receipt["files"]:
        intake._require(
            type(file) is dict
            and all(type(file.get(key)) is str and bool(file[key])
                    for key in ("name", "version", "productVersion", "sha256"))
            and type(file.get("targets")) is list and bool(file["targets"]),
            "invalid staged Visual C++ runtime receipt")
        tool = tools_lock.tool(file["name"].lower())
        digest, size = package_tools._runtime_pin(tool)
        intake._require(
            digest == "sha256:" + file["sha256"] and tool.version == file["version"]
            and type(size) is int and size > 0,
            "the trusted tool lock and the staged runtime receipt name "
            "different runtime bytes or versions")
        url = tool.url
        intake._require(
            type(url) is str and urlsplit(url).scheme == "https"
            and PurePosixPath(urlsplit(url).path).suffix == ".vsix"
            and type(tool.executable_path) is str
            and intake._matches(intake.SHA, tool.sha256)
            and type(tool.bytes) is int and tool.bytes > 0,
            "the trusted tool lock names no Visual Studio package for the runtime")
        deployments = []
        for target in file["targets"]:
            intake._require(
                type(target) is str and target.startswith(prefix)
                and target in files and target in file_ids,
                "a runtime placement is not an approved MSI member")
            intake._require(
                files[target]["sha256"] == digest and files[target]["size"] == size,
                "an approved runtime placement differs from the tool lock")
            try:
                measured_size, measured = package_tools._file_digest(
                    root.joinpath(*target.split("/")), package_tools.MAX_TOOL_BYTES)
            except (OSError, intake.Refused):
                raise Refused("a staged runtime placement cannot be measured") from None
            intake._require((measured, measured_size) == (digest, size),
                            "a staged runtime placement differs from the tool lock")
            directory = target.rsplit("/", 1)[0] + "/"
            modules = sorted(
                name for name in files
                if name.startswith(directory) and name.endswith(".node")
                and "/" not in name[len(directory):])
            intake._require(bool(modules),
                            "a runtime placement is not beside a native module")
            deployments.append({
                "path": target, "fileId": file_ids[target],
                "besideNativeModules": modules,
                "measured": {"sha256": measured, "bytes": measured_size},
                "result": "MATCH",
            })
        rows.append({
            "name": file["name"], "version": tool.version,
            "productVersion": file["productVersion"],
            "sha256": digest, "bytes": size,
            "source": {
                "package": PurePosixPath(urlsplit(url).path).name, "url": url,
                "packageSha256": tool.sha256, "packageBytes": tool.bytes,
                "member": tool.executable_path,
            },
            "deployments": sorted(deployments, key=lambda row: row["path"]),
        })
    return {"receiptSha256": intake._sha(raw), "files": rows}


def _trusted_tool_lock(env, context):
    import package_tools

    control = _control_directory(env)
    relative = ".github/release-drafts/package_tools.lock.json"
    return package_tools.load_tool_lock(
        control / relative, control=control,
        workflow_sha=context["workflow_sha"], relative=relative)


def _write_record(path, document):
    raw = (json.dumps(document, sort_keys=True, separators=(",", ":"))
           + "\n").encode("utf-8")
    intake._require(0 < len(raw) <= 1024 * 1024,
                    "native rehearsal record exceeds its size limit")
    intake._write_private(path, raw)
    intake._require(intake._sha(raw) == intake._sha(path.read_bytes()),
                    "native rehearsal record changed after writing")
    return path


def stage(kind, env, work, context):
    _require_lane(kind, context)
    if kind == "dmg":
        return _stage_prepared_dmg(env, work, context)
    archive = work / "admission.zip"
    with _regular(archive) as disk:
        _, actual = _measure(disk, byte_limit=ZIP_LIMIT)
    intake._require(actual == env["ADMISSION_SHA256"], "staged admission archive digest mismatch")
    members = intake._read_zip_entries(archive, {"binding.json": 16 * 1024, "admission.json": 64 * 1024})
    raw = members["binding.json"]
    intake._require(intake._sha(raw) == env["RELEASE_BINDING_SHA256"], "native binding digest mismatch")
    binding = intake._json(raw, "release binding")
    _validate_binding(binding)
    _require_binding_purpose(binding, context)
    intake._require((binding["runId"], binding["runAttempt"], binding["workflowSha"]) ==
                    (context["run_id"], context["attempt"], context["workflow_sha"]),
                    "native binding is not for this attempt")
    root, kit = work / "stage", work / "kit"
    root.mkdir()
    kit.mkdir()
    approval = extract_materials(work / "approval.zip", env["NATIVE_APPROVAL_SHA256"],
                                 binding, kind, root, kit)
    pins = intake._json(env["PAYLOAD_BINARY_PINS"].encode(), "native binary pins")
    native.stage_native_payload(kind, work / "payload.zip", env["PAYLOAD_SHA256"], pins, root)
    # The staged desktop program must carry this release's build-info record.
    native.check_build_info(kind, root, native.release_build_info(
        binding, env.get("RELEASE_SOURCE_DATE_EPOCH")))
    runtime = None
    if _rehearsal_binding(binding):
        runtime = _msi_runtime_evidence(
            root, approval, _trusted_tool_lock(env, context))
    name = f"intcad-{binding['version']}-{LANES[kind][1]}.{kind}"
    package = work / name
    stats = {}
    native.produce_msi(root, approval["files"], approval["fileIds"],
                       kit, approval["kit"], binding["version"], package,
                       stats=stats)
    with _regular(package) as disk:
        size, digest = _measure(disk, byte_limit=ZIP_LIMIT)
    outputs = {"package": str(package), "name": name, "bytes": size,
               "sha256": digest}
    if runtime is not None:
        outputs["readback_record"] = str(_write_record(
            work / "msi-readback.json", {
                "schemaVersion": 1,
                "kind": "intcad-client-rehearsal-msi-record",
                "purpose": "rehearsal",
                "version": binding["version"],
                "buildInfo": "PASS",
                # stage_native_payload refused any desktop executable that
                # imports or delay-loads a Visual C++ runtime DLL.
                "desktopStaticCrt": {
                    "status": "PASS",
                    "executables": sorted(native.BINARY_LAYOUTS["msi"].values()),
                },
                "vcRuntime": runtime,
                "wix": {
                    "fileCount": len(approval["files"]),
                    "fileIdCount": len(approval["fileIds"]),
                    "decompileBytes": stats.get("decompileBytes"),
                    "decompileCapBytes": 16 * 1024 * 1024,
                },
                "readback": {
                    "tables": "PASS",
                    "cabinet": "PASS",
                    "packageSha256": digest,
                    "packageBytes": size,
                },
            }))
    intake._write_output(env, outputs)


def readback(kind, env, work, context, *, token=None):
    token = _take_token(env, token)
    _require_lane(kind, context)
    path = work / "readback.zip"
    download(Reader(token), int(env["PACKAGE_ID"]),
             f"intcad-private-{kind}", env["PACKAGE_ARCHIVE_SHA256"], path, same_run=context)
    with _regular(path) as stream:
        intake.check_zip_members(stream, {env["PACKAGE_NAME"]: (env["PACKAGE_SHA256"], int(env["PACKAGE_BYTES"]))})
    intake._write_output(env, {"verified": "true"})


REFUSED_MESSAGE = (
    "Native package step refused. Check the approved inputs and fixed "
    "artifact identities.")
FAILED_MESSAGE = "Native package failed: unexpected control error."
PHASE_CHOICES = ("prepare", "stage", "readback")


class _ArgumentRefused(Refused):
    """Invalid command-line arguments print only a fixed diagnostic."""


class _RefusingArgumentParser(argparse.ArgumentParser):
    def error(self, message):
        raise _ArgumentRefused("invalid command line")


def _refusal_category(error):
    if isinstance(error, intake.Held):
        return "policy-held"
    reason = str(error)
    if reason == "release run is not in progress":
        return "run-status"
    if reason.endswith(" is unavailable"):
        return "unavailable"
    return "refused"


def _diagnostic(message, *, kind, phase, category):
    """Return a fixed refusal/failure line with whitelisted fields only."""
    return (f"{message} phase={phase if phase in PHASE_CHOICES else 'unknown'} "
            f"lane={kind if kind in LANES else 'unknown'} "
            f"category={category}")


def main(argv=None, environ=None):
    source = os.environ if environ is None else environ
    env = dict(source)
    token = _take_token(env, None)
    parser = _RefusingArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=tuple(LANES))
    parser.add_argument("phase", choices=PHASE_CHOICES)
    try:
        args = parser.parse_args(argv)
    except _ArgumentRefused:
        print(_diagnostic(REFUSED_MESSAGE, kind=None, phase=None,
                          category="arguments"), file=sys.stderr)
        return 1
    try:
        intake._load_policy(env, require_enabled=True)
        context = intake._current_context(env)
        work = Path(env["RUNNER_TEMP"]) / f"intcad-native-{args.kind}"
        intake._require(work.is_absolute(), "invalid native temporary directory")
        if args.phase == "stage":
            stage(args.kind, env, work, context)
        else:
            {"prepare": prepare, "readback": readback}[args.phase](
                args.kind, env, work, context, token=token)
    except (intake.Refused, Refused, intake.Held) as error:
        print(_diagnostic(REFUSED_MESSAGE, kind=args.kind, phase=args.phase,
                          category=_refusal_category(error)),
              file=sys.stderr)
        return 1
    except Exception:
        print(_diagnostic(FAILED_MESSAGE, kind=args.kind, phase=args.phase,
                          category="unexpected"),
              file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
