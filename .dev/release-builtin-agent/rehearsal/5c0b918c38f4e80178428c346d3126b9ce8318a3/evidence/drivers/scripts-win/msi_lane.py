"""R4: the MSI lane's own steps in the Windows build VM.

prepare: select_approval on the rehearsal pin, then each archive is measured
         against its digest as download() does (the GitHub artifact reads are
         replaced by local copies).
stage:   native_package_workflow.stage("msi", ...) unchanged: extract_materials,
         stage_native_payload, produce_msi (WiX build, table and cabinet
         readback, decompile, identity check).
readback: the MSI is zipped as upload-artifact stores it and checked with the
         same check_zip_members call the lane's readback makes.
WiX is timed by wrapping native_package_readback._run_wix; its 300 s limit is
unchanged unless R4_WIX_TIMEOUT is set (then subprocess.run's timeout is
replaced in this process only).
"""
import json
import os
import subprocess
import sys
import time
import zipfile
from pathlib import Path

ROOT = Path(r"W:\r7\lane")
sys.path.insert(0, r"W:\r7\control\.github\scripts")
sys.path.insert(0, r"W:\r7\control\.github\release-drafts")
import linux_tarball_workflow as intake  # noqa: E402
import native_package_readback as native  # noqa: E402
import native_package_workflow as lane  # noqa: E402
from make_linux_tarball import _measure, _regular  # noqa: E402

inputs = json.loads((ROOT / "inputs.json").read_text())
runs = []
original = native._run_wix
limit = os.environ.get("R4_WIX_TIMEOUT")
if limit:
    real_run = subprocess.run

    def raised(*args, **kwargs):
        if kwargs.get("timeout") == 300:
            kwargs["timeout"] = int(limit)
        return real_run(*args, **kwargs)

    native.subprocess.run = raised


def timed_wix(argv, *, work):
    started = time.monotonic()
    row = {"command": str(argv[1]) + (" " + str(argv[2]) if str(argv[1]) == "msi" else "")}
    try:
        return original(argv, work=work)
    except BaseException as error:
        row["error"] = f"{type(error).__name__}: {str(error)[:300]}"
        raise
    finally:
        row["seconds"] = round(time.monotonic() - started, 1)
        output = Path(argv[argv.index("-o") + 1])
        row["outputBytes"] = output.stat().st_size if output.exists() else None
        runs.append(row)
        print("R4 wix", json.dumps(row), flush=True)


native._run_wix = timed_wix
work = ROOT / "work"
context = {"run_id": inputs["runId"], "attempt": 1, "workflow_sha": inputs["workflowSha"]}
result = {"wixTimeoutSeconds": int(limit) if limit else 300, "wixRuns": runs, "timings_s": {}}
try:
    started = time.monotonic()
    pin = lane.select_approval(json.dumps(inputs["pin"]).encode(), "msi", context,
                               inputs["bindingSha256"])
    for name, digest in (("admission.zip", inputs["admissionSha256"]),
                         ("payload.zip", inputs["payloadSha256"]),
                         ("approval.zip", pin["archiveSha256"])):
        with _regular(work / name) as data:
            size, measured = _measure(data, byte_limit=lane.ZIP_LIMIT)
        intake._require(measured == digest, f"{name} digest mismatch")
    result["timings_s"]["prepare"] = round(time.monotonic() - started, 1)
    output = ROOT / "stage-output.txt"
    env = {"ADMISSION_SHA256": inputs["admissionSha256"],
           "RELEASE_BINDING_SHA256": inputs["bindingSha256"],
           "NATIVE_APPROVAL_SHA256": pin["approvalSha256"],
           "PAYLOAD_BINARY_PINS": json.dumps(inputs["pins"], sort_keys=True, separators=(",", ":")),
           "PAYLOAD_SHA256": inputs["payloadSha256"], "INTCAD_LINUX_TAR_OUTPUT": str(output)}
    started = time.monotonic()
    lane.stage("msi", env, work, context)
    result["timings_s"]["stage"] = round(time.monotonic() - started, 1)
    staged = dict(line.rstrip("\n").split("=", 1) for line in output.read_text().splitlines())
    result["stageOutput"] = staged
    started = time.monotonic()
    package = Path(staged["package"])
    artifact = ROOT / "intcad-private-msi.zip"
    with zipfile.ZipFile(artifact, "x", compression=zipfile.ZIP_DEFLATED) as zipped:
        info = zipfile.ZipInfo(staged["name"], date_time=(1980, 1, 1, 0, 0, 0))
        info.external_attr = 0o100644 << 16
        info.compress_type = zipfile.ZIP_DEFLATED
        # R2's corrected readback step: no forced ZIP64 (upload-artifact's shape).
        with package.open("rb") as source, zipped.open(info, "w") as sink:
            while block := source.read(1024 * 1024):
                sink.write(block)
    with _regular(artifact) as stream:
        intake.check_zip_members(stream, {staged["name"]: (staged["sha256"], int(staged["bytes"]))})
    result["timings_s"]["readback"] = round(time.monotonic() - started, 1)
    result["readback"] = "PASS (check_zip_members on the upload-artifact-shaped ZIP)"
    result["outcome"] = "PASS"
except Exception as error:
    result["outcome"] = f"FAIL: {type(error).__name__}: {error}"
    cause = error.__cause__
    if cause is not None:
        result["cause"] = f"{type(cause).__name__}: {str(cause)[:500]}"
(ROOT / "lane-result.json").write_text(json.dumps(result, indent=1, sort_keys=True))
print(json.dumps(result, indent=1, sort_keys=True))
sys.exit(0 if result["outcome"] == "PASS" else 1)
