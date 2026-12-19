"""R4: the MSI lane's inputs as local files, in place of the artifacts its prepare step downloads.

admission.zip carries R1's binding.json (exact bytes) and its admission, as
release_admission's artifact does. The approval pin is a REHEARSAL value: a
real one comes from the owner (today) or inputs_windows (design W).
"""
import json
import shutil
import zipfile

import r4common as c

REHEARSAL_APPROVAL_ARTIFACT_ID = c.REHEARSAL_APPROVAL_ARTIFACT_ID
out = c.R4 / "transfer/lane"
out.mkdir(parents=True)
raw_binding = (c.state_path() / "binding.json").read_bytes()
binding = json.loads(raw_binding)
admission = json.loads((c.state_path() / "release.json").read_text())["admission"]
with zipfile.ZipFile(out / "admission.zip", "x", compression=zipfile.ZIP_DEFLATED) as zipped:
    for name, raw in (("admission.json", (json.dumps(admission, sort_keys=True, indent=1) + "\n").encode()),
                      ("binding.json", raw_binding)):
        info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        info.external_attr = 0o100644 << 16
        info.compress_type = zipfile.ZIP_DEFLATED
        zipped.writestr(info, raw)
assembled = json.loads((c.state_path() / "msi-assemble.json").read_text())
shutil.copyfile(assembled["archive"], out / "approval.zip")
shutil.copyfile(c.R4 / "payload/intcad-native-package-payload-windows-2025.zip", out / "payload.zip")
inputs = {
    "runId": binding["runId"], "workflowSha": binding["workflowSha"],
    "bindingSha256": c.sha(raw_binding),
    "admissionSha256": c.sha((out / "admission.zip").read_bytes()),
    "payloadSha256": assembled["payloadZipSha256"], "pins": assembled["payloadPins"],
    "pin": {"format": "msi", "runId": binding["runId"], "runAttempt": 1,
            "workflowSha": binding["workflowSha"], "bindingSha256": c.sha(raw_binding),
            "artifactId": REHEARSAL_APPROVAL_ARTIFACT_ID,
            "archiveSha256": assembled["archiveSha256"],
            "approvalSha256": assembled["approvalSha256"]},
}
assert c.sha((out / "approval.zip").read_bytes()) == assembled["archiveSha256"]
assert c.sha((out / "payload.zip").read_bytes()) == assembled["payloadZipSha256"]
(out / "inputs.json").write_text(json.dumps(inputs, indent=1, sort_keys=True))
print(json.dumps(inputs, indent=1, sort_keys=True))
