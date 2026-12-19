"""R5: package_tools.windows_smoke on the Windows build VM (in place of the runner job).

The Windows agent is cross-built on the Linux host, where build_agent records
its smoke as NOT_RUN. This driver recovers that record, takes the same agent
tree copied to W:\\r5\\agent\\mastra-agent, and runs the candidate's own
agent-smoke.mjs and the VC runtime probe in the Windows VM.
"""
import json
import sys
import traceback
from pathlib import Path

ROOT = Path(r"W:\r5")
sys.path.insert(0, r"W:\r5\control\.github\scripts")
sys.path.insert(0, r"W:\r5\control\.github\release-drafts")
import package_tools as tools  # noqa: E402

result = {"outcome": "FAIL"}
try:
    record = json.loads((ROOT / "state/agent-win.json").read_text())
    check = dict(record["check"])
    agent = tools.AgentBuild(
        target=record["target"], root=Path(r"W:\r5\agent\mastra-agent"),
        agent_json=record["agentJson"], agent_json_sha256=record["agentJsonSha256"],
        inventory=tuple(record["inventory"]), file_count=record["fileCount"],
        check=check, smoke=record["smoke"], host_image=tools.REFERENCE_HOST)
    work = ROOT / "smoke-work"
    if work.exists():
        raise SystemExit("smoke work directory already exists: %s" % work)
    smoked = tools.windows_smoke(agent, ROOT / "candidate", work)
    result = {
        "outcome": "PASS",
        "smoke": smoked.smoke,
        "check": smoked.check,
        "fileCount": smoked.file_count,
        "agentJsonSha256": smoked.agent_json_sha256,
        "root": str(smoked.root),
        "hostImage": [smoked.host_image.label, smoked.host_image.image_os,
                      smoked.host_image.image_version, smoked.host_image.architecture],
    }
except BaseException as error:
    result["error"] = f"{type(error).__name__}: {error}"
    result["traceback"] = traceback.format_exc()
(ROOT / "state/agent-win-smoke.json").write_text(json.dumps(result, indent=1, sort_keys=True, default=str))
print(json.dumps(result, indent=1, sort_keys=True, default=str))
sys.exit(0 if result.get("outcome") == "PASS" else 1)
