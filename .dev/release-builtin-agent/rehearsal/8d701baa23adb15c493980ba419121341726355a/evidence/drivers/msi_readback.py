"""R3: the MSI lane's readback on the produced MSI, after msi_lane.py's stage.

The MSI is stored in a ZIP as upload-artifact stores one file (deflated, no
ZIP64 below 4 GiB), and the lane's readback check (check_zip_members) is run
on it. The GitHub download by artifact ID is not reproduced.
"""
import json
import sys
import time
import zipfile
from pathlib import Path

ROOT = Path(r"W:\r3\lane")
sys.path.insert(0, r"W:\r3\control\.github\scripts")
sys.path.insert(0, r"W:\r3\control\.github\release-drafts")
import linux_tarball_workflow as intake  # noqa: E402
from make_linux_tarball import _regular  # noqa: E402

result = json.loads((ROOT / "lane-result.json").read_text())
staged = result["stageOutput"]
started = time.monotonic()
artifact = ROOT / "intcad-private-msi.zip"
artifact.unlink(missing_ok=True)
with zipfile.ZipFile(artifact, "x", compression=zipfile.ZIP_DEFLATED) as zipped:
    info = zipfile.ZipInfo(staged["name"], date_time=(1980, 1, 1, 0, 0, 0))
    info.external_attr = 0o100644 << 16
    info.compress_type = zipfile.ZIP_DEFLATED
    zipped.writestr(info, Path(staged["package"]).read_bytes())
with _regular(artifact) as stream:
    intake.check_zip_members(stream, {staged["name"]: (staged["sha256"], int(staged["bytes"]))})
result["timings_s"]["readback"] = round(time.monotonic() - started, 1)
result["readback"] = "PASS (check_zip_members on the upload-artifact-shaped ZIP)"
result["firstReadbackAttempt"] = result.pop("outcome")
result["outcome"] = "PASS"
(ROOT / "lane-result.json").write_text(json.dumps(result, indent=1, sort_keys=True))
print(json.dumps(result, indent=1, sort_keys=True))
