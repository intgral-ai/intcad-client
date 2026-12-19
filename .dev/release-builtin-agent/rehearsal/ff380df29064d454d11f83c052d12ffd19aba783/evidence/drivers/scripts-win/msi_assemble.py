"""R4: package_assemble.assemble("msi", ...) on this Linux host.

Inputs: R4's rehearsal release (binding, admission, the real R4 Linux payload
facts), the Windows payload ZIP and pins from the build VM, and the Windows
agent built here from the same exported source. R4 ran no clean-VM smoke (the
R3 installer scenarios are not repeated), so the agent's smoke is NOT_RUN with
its reason and the assembly is a local reference assembly: local_reference=True,
recorded in the lane evidence. R5 ran package_tools.windows_smoke in the build
VM; when it passed, the assembly is no longer a local reference assembly.
"""
import json
import time
from pathlib import Path

import r4common as c

import package_assemble as pa
import package_tools as tools
import native_package_readback as native

lock = tools.load_tool_lock(c.LOCK)
build = json.loads((c.R4 / "payload/build-result.json").read_text())
pins = build["pins"]
payload = c.R4 / "payload/intcad-native-package-payload-windows-2025.zip"
release = c.release_inputs(native_payloads={"msi": payload}, native_facts={"msi": pins})
record = json.loads((c.state_path() / "agent-win.json").read_text())
check = dict(record["check"], log=Path(record["check"]["log"]))
smoke = dict(record["smoke"])
if smoke.get("status") == "PASS":
    local_reference = False
else:
    assert smoke.get("status") == "NOT_RUN" and smoke.get("reason"), smoke
    local_reference = True
agent = tools.AgentBuild(
    target=record["target"], root=Path(record["root"]), agent_json=record["agentJson"],
    agent_json_sha256=record["agentJsonSha256"], inventory=tuple(record["inventory"]),
    file_count=record["fileCount"], check=check, smoke=smoke, host_image=tools.REFERENCE_HOST)
work = c.R4 / "msi"
started = time.monotonic()
art = pa.assemble("msi", release, agent, lock, work, source=c.SOURCE, image=tools.REFERENCE_HOST,
                  local_reference=local_reference)
elapsed = round(time.monotonic() - started, 1)
result = {
    "localReference": local_reference,
    **({} if not local_reference else {
        "localReferenceReason": "the Windows agent smoke did not run: R4 has no clean Windows VM; "
                                "the R3 installer scenarios are not repeated"}),
    **({} if local_reference else {
        "windowsAgentSmoke": {"status": smoke["status"], "cases": smoke["summary"]["cases"],
                              "vcRuntime": smoke["vcRuntime"]["status"],
                              "loaded": smoke["vcRuntime"]["loaded"]}}),
    "approvalSha256": art.approval_sha256, "archive": str(art.archive),
    "archiveSha256": art.archive_sha256, "fileCount": art.file_count, "totalBytes": art.total_bytes,
    "kitFiles": len(art.kit_files), "fileIds": len(art.file_ids), "elapsedSeconds": elapsed,
    "evidence": {k: str(v) for k, v in art.evidence.items()}, "inventory": str(art.inventory),
    "lockSha256": lock.sha256, "payloadPins": pins,
    "payloadZipSha256": c.sha(payload.read_bytes()),
    "recipeInputs": sorted(native.MSI_RECIPE_INPUTS),
}
(c.state_path() / "msi-assemble.json").write_text(json.dumps(result, indent=1, sort_keys=True))
print(json.dumps(result, indent=1, sort_keys=True))
