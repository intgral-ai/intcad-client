"""Wrap the built payload as the upload artifact would and verify it with linux_build_payload."""
import json
import zipfile
from pathlib import Path

import r4common as c

import linux_build_payload as payload
import linux_build_payload_github as transport

out = c.R4 / "payload"
archive = out / "linux-payload.zip"
members = {name: (out / name).read_bytes() for name in payload.MEMBERS}
with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as zipped:
    for name in payload.MEMBERS:  # as upload-artifact: regular 0644 root members
        info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        info.external_attr = 0o100644 << 16
        info.compress_type = zipfile.ZIP_DEFLATED
        zipped.writestr(info, members[name])
raw = archive.read_bytes()
digest = c.sha(raw)
binding = json.loads((c.state_path() / "binding.json").read_text())
inventory = members["inventory.json"]
# REHEARSAL: the artifact metadata and receipt a protected run's upload step
# and REST API would supply, with the rehearsal run and artifact IDs.
artifact = {"id": c.REHEARSAL_ARTIFACT_ID, "name": payload.ARTIFACT_NAME, "expired": False,
            "size_in_bytes": len(raw), "digest": digest,
            "workflow_run": {"id": c.REHEARSAL_RUN_ID, "repository_id": payload.REPOSITORY_ID,
                             "head_repository_id": payload.REPOSITORY_ID, "head_branch": "main",
                             "head_sha": c.CONTROL_SHA}}
receipt = {"schemaVersion": 1, "kind": payload.PRODUCER_KIND, "repositoryId": payload.REPOSITORY_ID,
           "runId": c.REHEARSAL_RUN_ID, "runAttempt": 1, "workflowSha": c.CONTROL_SHA,
           "artifactId": c.REHEARSAL_ARTIFACT_ID, "archiveSha256": digest}
document = {
    "artifact_id": c.REHEARSAL_ARTIFACT_ID, "run_id": c.REHEARSAL_RUN_ID, "run_attempt": 1,
    "workflow_sha": c.CONTROL_SHA, "engine_revision": payload.ENGINE_REVISION,
    "source_revision": binding["sourceRevision"], "source_tree": binding["sourceTree"],
    "lock_sha256": binding["lockSha256"], "archive_sha256": digest,
    "inventory_sha256": c.sha(inventory), "inventory_bytes": len(inventory),
    "binaries": [{"name": name, "sha256": c.sha(members[name]), "bytes": len(members[name])}
                 for name in payload.BINARIES],
}
pins = transport._pins_from_document(document)
facts = payload.verify_linux_build_payload(artifact=artifact, producer=receipt, raw_archive=raw,
                                           inventory_raw=inventory, pins=pins)
import make_linux_tarball as producer  # noqa: E402
producer._validate_facts(facts)
producer._facts_match_binding(facts, binding)
(c.state_path() / "facts.json").write_text(json.dumps(facts, indent=1, sort_keys=True))
print(json.dumps(facts, indent=1))
