"""R3: write the rehearsal binding and admission for develop 8d701baa, then export_candidate.

As R1's prep.py, with R3's source and control. The Linux payload facts are a
REHEARSAL placeholder: R3 builds no Linux payload, and the native lanes do not
read it, but package_assemble._release cross-checks the facts against the
binding. They carry R1's Linux archive digests (9d647860's payload) with R3's
run, workflow and source values, and are marked as such in WINDOWS-R3.md.
"""
import json
import time

import r3common as c

import package_inputs

state = c.state_path()
state.mkdir(parents=True, exist_ok=True)
assert not (state / "binding.json").exists()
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
facts = json.loads((c.R1 / "state/facts.json").read_text())
facts.update({"runId": c.REHEARSAL_RUN_ID, "workflowSha": c.CONTROL_SHA,
              "sourceRevision": c.SOURCE_COMMIT, "sourceTree": c.SOURCE_TREE,
              "lockSha256": c.LOCK_SHA256, "artifactId": c.REHEARSAL_LINUX_ARTIFACT_ID})
(state / "facts.json").write_text(json.dumps(facts, indent=1, sort_keys=True))
release = c.release_inputs()
out = package_inputs.export_candidate(c.CONTROL, release, c.SOURCE)
tree = package_inputs.read_candidate(out, release)
print(json.dumps({"exported": str(out), "tree": tree.tree, "files": len(tree.blobs),
                  "createdAt": created, "bindingSha256": c.sha(raw_binding)}))
