"""R3: package_assemble.assemble("msi", ...) on this Linux host, with the clean-VM smoke result.

Inputs: R1's rehearsal release (binding, admission, Linux facts), the Windows
payload ZIP and pins from the build VM, the Linux-built Windows agent and the
windows_smoke record from the clean VM. The smoke's log paths point at the
host copies of its logs; their digests must equal the record's.
"""
import json
import time
from pathlib import Path

import r3common as c

import package_assemble as pa
import package_tools as tools
import native_package_readback as native

lock = tools.load_tool_lock(c.LOCK)
build = json.loads((c.R3 / "payload/build-result.json").read_text())
pins = build["pins"]
payload = c.R3 / "payload/intcad-native-package-payload-windows-2025.zip"
release = c.release_inputs(native_payloads={"msi": payload}, native_facts={"msi": pins})
record = json.loads((c.state_path() / "agent-linux-build.json").read_text())
smoked = json.loads((c.R3 / "evidence/win-smoke-result.json").read_text())
assert smoked["outcome"] == "PASS"
smoke = smoked["smoke"]
logs = c.R3 / "evidence/win-smoke-logs"
smoke["log"] = logs / "smoke.log"
smoke["vcRuntime"]["log"] = logs / "vc-runtime-probe.log"
for entry in (smoke, smoke["vcRuntime"]):
    assert c.sha(entry["log"].read_bytes()) == entry["logSha256"], entry["log"]
check = dict(record["check"], log=Path(record["check"]["log"]))
agent = tools.AgentBuild(
    target=record["target"], root=Path(record["root"]), agent_json=record["agentJson"],
    agent_json_sha256=record["agentJsonSha256"], inventory=tuple(record["inventory"]),
    file_count=record["fileCount"], check=check, smoke=smoke, host_image=tools.REFERENCE_HOST)
work = c.R3 / "msi"
started = time.monotonic()
art = pa.assemble("msi", release, agent, lock, work, source=c.SOURCE, image=tools.REFERENCE_HOST)
elapsed = round(time.monotonic() - started, 1)
result = {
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
