"""R3 agent: package_tools.build_agent for Windows x64 with the real lock, on this Linux host."""
import json
import time

import r3common as c

import package_tools as tools

lock = tools.load_tool_lock(c.LOCK)
started = time.monotonic()
# This host is no GitHub runner image: tools are bound by digest alone.
build = tools.build_agent(tools.WINDOWS_TARGET, c.SOURCE, lock, c.R3 / "agent",
                          image=tools.REFERENCE_HOST)
elapsed = round(time.monotonic() - started, 1)


def plain(value):
    return {k: (str(v) if hasattr(v, "parts") else v) for k, v in value.items()}


record = {
    "target": build.target, "root": str(build.root), "agentJson": build.agent_json,
    "agentJsonSha256": build.agent_json_sha256, "fileCount": build.file_count,
    "inventory": list(build.inventory), "check": plain(build.check), "smoke": plain(build.smoke),
    "hostImage": [build.host_image.label, build.host_image.image_os,
                  build.host_image.image_version, build.host_image.architecture],
    "lockSha256": lock.sha256, "elapsedSeconds": elapsed,
}
(c.state_path() / "agent-linux-build.json").write_text(json.dumps(record, indent=1, sort_keys=True))
vc = sorted(row["path"] for row in build.inventory if row["path"].lower().endswith("vcruntime140.dll"))
print(json.dumps({k: record[k] for k in ("agentJsonSha256", "fileCount", "elapsedSeconds")}))
print(json.dumps({"vcruntime": vc, "check": record["check"], "smoke": record["smoke"]},
                 indent=1, default=str)[:3000])
