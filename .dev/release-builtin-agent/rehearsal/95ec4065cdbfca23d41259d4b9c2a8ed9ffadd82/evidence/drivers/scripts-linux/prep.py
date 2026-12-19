"""Write the R4 rehearsal binding and admission, then export the source with export_candidate.

R4's source is Client develop 95ec4065 (Work Items packaged lane, #256); the
control plane is origin/main 288df223. Both lanes share this one binding.
"""
import json
import time
from pathlib import Path

import r4common as c

import package_inputs

state = c.state_path()
state.mkdir(parents=True, exist_ok=False)
approvals = json.loads((c.CONTROL / ".github/release-drafts/platform_eligibility_approvals.json").read_text())
approved = approvals["approvals"][0]
contract = c.sha((c.CONTROL / ".github/release-drafts/client_release_formats.v1.json").read_bytes())
assert contract == approved["release"]["contractSha256"]
binding = {
    "repositoryId": 1472230509,
    "workflowSha": c.CONTROL_SHA,
    "runId": c.REHEARSAL_RUN_ID,
    "runAttempt": 1,
    "version": "0.1.4",
    "sourceRef": c.SOURCE_REF,
    "sourceRevision": c.SOURCE_COMMIT,
    "sourceTree": c.SOURCE_TREE,
    "lockSha256": c.LOCK_SHA256,
    "qualificationSha256": approved["platform"]["record"]["recordSha256"],
    "contractSha256": contract,
}
raw_binding = (json.dumps(binding, sort_keys=True, separators=(",", ":")) + "\n").encode()
(state / "binding.json").write_bytes(raw_binding)
platform = approved["platform"]
admission = {
    "schemaVersion": 1,
    "kind": "intcad-client-release-admission",
    "rehearsal": "REHEARSAL: not emitted by release_admission; source differs from the approved Platform source",
    "repositoryId": 1472230509, "runId": c.REHEARSAL_RUN_ID, "runAttempt": 1,
    "workflowSha": c.CONTROL_SHA, "bindingSha256": c.sha(raw_binding),
    "qualificationSha256": platform["record"]["recordSha256"],
    "engineRevision": platform["record"]["sourceRevision"],
    "source": {"ref": c.SOURCE_REF, "revision": c.SOURCE_COMMIT, "tree": c.SOURCE_TREE,
               "lockSha256": c.LOCK_SHA256},
    "platform": {"workflowId": platform["workflowId"], "runId": platform["record"]["runId"],
                 "gateJobId": platform["gateJobId"], "artifactId": platform["artifactId"],
                 "archiveSha256": platform["archiveSha256"]},
}
created = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
(state / "release.json").write_text(json.dumps({"createdAt": created, "admission": admission}, indent=1))
release = c.release_inputs()
out = package_inputs.export_candidate(c.CONTROL, release, c.SOURCE)
tree = package_inputs.read_candidate(out, release)
print(json.dumps({"exported": str(out), "tree": tree.tree, "files": len(tree.blobs),
                  "createdAt": created, "bindingSha256": c.sha(raw_binding)}))
