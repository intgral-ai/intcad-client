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
# package_inputs.MAX_ARTIFACT_PAGE_BYTES; not imported here to avoid a cycle.
_LISTING_BYTES = 4 * 1024 * 1024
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
    def __init__(self, token, *, listing_run_id=None):
        intake._require(token and re.fullmatch(r"[!-~]+", token), "missing native artifact token")
        if listing_run_id is not None:
            intake._require(type(listing_run_id) is int
                            and 0 < listing_run_id < 10**20,
                            "invalid native artifact listing run")
        self.token = token
        self.listing_run_id = listing_run_id
        self.opener = build_opener(ProxyHandler({}), ClientArtifactRedirect())

    def _read(self, path, limit, sink):
        allowed = re.fullmatch(
            r"repos/intgral-ai/intcad-client/actions/artifacts/"
            r"[1-9][0-9]*(?:/zip)?", path) is not None
        if not allowed and self.listing_run_id is not None:
            listing = _LISTING_ROUTE.fullmatch(path)
            allowed = (listing is not None
                       and int(listing.group(1)) == self.listing_run_id
                       and limit == _LISTING_BYTES)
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


def select_approval(raw, kind, context, binding_sha):
    pin = intake._json(raw, "native approval pin")
    intake._require(type(pin) is dict and set(pin) == {
        "format", "runId", "runAttempt", "workflowSha", "bindingSha256",
        "artifactId", "archiveSha256", "approvalSha256",
    }, "invalid native approval pin")
    intake._require(pin["format"] == kind and pin["runId"] == context["run_id"]
                    and pin["runAttempt"] == context["attempt"]
                    and pin["workflowSha"] == context["workflow_sha"]
                    and pin["bindingSha256"] == binding_sha
                    and intake._positive(pin["artifactId"])
                    and all(intake._matches(intake.SHA, pin[key])
                            for key in ("archiveSha256", "approvalSha256")),
                    "native pin is not for this format and protected attempt")
    return pin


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


def _prepare_msi(env, work, context, *, now=None):
    import package_inputs
    import package_inputs_workflow as inputs_workflow
    import package_tools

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
        and admission["name"] == intake.ADMISSION_ARTIFACT_NAME,
        "MSI inputs pins admission differs from the release admission")
    payload_name = "intcad-native-package-payload-" + LANES["msi"][0]
    intake._require(
        payload["artifactId"] == payload_id
        and payload["digest"] == payload_digest
        and payload["name"] == payload_name,
        "MSI inputs pins payload differs from the windows job outputs")
    work.mkdir(mode=0o700)
    reader = Reader(env["NATIVE_ARTIFACT_TOKEN"],
                    listing_run_id=context["run_id"])
    sampled, min_lifetime = package_inputs._sampled_time(
        now, package_inputs.MIN_LIFETIME)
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
                 same_run=context)
    intake._write_output(env, {"approval_sha256": record["approvalSha256"]})


def prepare(kind, env, work, context, *, now=None):
    if kind == "msi":
        return _prepare_msi(env, work, context, now=now)
    pin = select_approval(env["NATIVE_APPROVAL_PIN"].encode(), kind, context, env["RELEASE_BINDING_SHA256"])
    reader = Reader(env["NATIVE_ARTIFACT_TOKEN"])
    work.mkdir(mode=0o700)
    for identifier, name, digest, filename, same_run in (
        (int(env["ADMISSION_ID"]), intake.ADMISSION_ARTIFACT_NAME, env["ADMISSION_SHA256"], "admission.zip", context),
        (int(env["PAYLOAD_ID"]), "intcad-native-package-payload-" + LANES[kind][0],
         env["PAYLOAD_SHA256"], "payload.zip", context),
        (pin["artifactId"], f"intcad-{kind}-approval", pin["archiveSha256"], "approval.zip", None),
    ):
        download(reader, identifier, name, digest, work / filename, same_run=same_run)
    intake._write_output(env, {"approval_sha256": pin["approvalSha256"]})


def stage(kind, env, work, context):
    archive = work / "admission.zip"
    with _regular(archive) as disk:
        _, actual = _measure(disk, byte_limit=ZIP_LIMIT)
    intake._require(actual == env["ADMISSION_SHA256"], "staged admission archive digest mismatch")
    members = intake._read_zip_entries(archive, {"binding.json": 16 * 1024, "admission.json": 64 * 1024})
    raw = members["binding.json"]
    intake._require(intake._sha(raw) == env["RELEASE_BINDING_SHA256"], "native binding digest mismatch")
    binding = intake._json(raw, "release binding")
    _validate_binding(binding)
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
    name = f"intcad-{binding['version']}-{LANES[kind][1]}.{kind}"
    package = work / name
    outputs = {}
    if kind == "msi":
        native.produce_msi(root, approval["files"], approval["fileIds"],
                           kit, approval["kit"], binding["version"], package)
    else:
        native.verify_installer_tree(kit, approval["kit"])
        intake._require(set(approval["kit"]) == DMG_KIT and not approval["fileIds"],
                        "invalid DMG tool layout")
        # The approval pins the bytes before signing. Sealing may change only
        # the Mach-O files it signs and add _CodeSignature/; the image is read
        # back against what sealing left, which is recorded here.
        sealed, signed = native.seal_app_bundle(root, approval["files"], kit / "codesign",
                                                approval["kit"]["codesign"]["sha256"])
        record = work / "sealed-inventory.json"
        record.write_bytes((json.dumps({
            "schemaVersion": 1, "kind": "intcad-client-dmg-sealed-inventory",
            "approvalSha256": env["NATIVE_APPROVAL_SHA256"], **signed, "files": sealed,
        }, sort_keys=True, indent=1) + "\n").encode())
        outputs = {"sealed_inventory": str(record),
                   "sealed_inventory_sha256": intake._sha(record.read_bytes())}
        native.produce_dmg(root, sealed, kit / "hdiutil",
                           approval["kit"]["hdiutil"]["sha256"], package)
    with _regular(package) as disk:
        size, digest = _measure(disk, byte_limit=ZIP_LIMIT)
    intake._write_output(env, {"package": str(package), "name": name, "bytes": size,
                               "sha256": digest, **outputs})


def readback(kind, env, work, context):
    path = work / "readback.zip"
    download(Reader(env["NATIVE_ARTIFACT_TOKEN"]), int(env["PACKAGE_ID"]),
             f"intcad-private-{kind}", env["PACKAGE_ARCHIVE_SHA256"], path, same_run=context)
    with _regular(path) as stream:
        intake.check_zip_members(stream, {env["PACKAGE_NAME"]: (env["PACKAGE_SHA256"], int(env["PACKAGE_BYTES"]))})
    intake._write_output(env, {"verified": "true"})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=LANES)
    parser.add_argument("phase", choices=("prepare", "stage", "readback"))
    args = parser.parse_args()
    env = os.environ
    try:
        intake._load_policy(env, require_enabled=True)
        context = intake._current_context(env)
        work = Path(env["RUNNER_TEMP"]) / f"intcad-native-{args.kind}"
        intake._require(work.is_absolute(), "invalid native temporary directory")
        {"prepare": prepare, "stage": stage, "readback": readback}[args.phase](args.kind, env, work, context)
    except Exception:
        print("Native package step refused. Check the approved inputs and fixed artifact identities.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
