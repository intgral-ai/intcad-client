"""R3: package_tools.windows_smoke on the exact Linux-built agent tree, in the clean Windows VM.

Run with the embeddable Python: C:\\r3\\python\\python.exe -B C:\\r3\\win_smoke.py
"""
import json
import sys
from pathlib import Path

ROOT = Path(r"C:\r3")
sys.path.insert(0, str(ROOT / "control/.github/scripts"))
sys.path.insert(0, str(ROOT / "control/.github/release-drafts"))
import package_tools as tools  # noqa: E402

record = json.loads((ROOT / "agent-linux-build.json").read_text())
agent = tools.AgentBuild(
    target=record["target"], root=ROOT / "a" / "mastra-agent", agent_json=record["agentJson"],
    agent_json_sha256=record["agentJsonSha256"], inventory=tuple(record["inventory"]),
    file_count=record["fileCount"], check=record["check"], smoke=record["smoke"],
    host_image=tools.REFERENCE_HOST)
work = ROOT / "ws"
try:
    result = tools.windows_smoke(agent, ROOT / "source", work)
    smoke = result.smoke
    outcome = "PASS"
except Exception as error:  # recorded with its message; the logs stay in work/logs
    smoke, outcome = {"status": "FAIL", "error": f"{type(error).__name__}: {error}"}, "FAIL"


def plain(value):
    if isinstance(value, dict):
        return {k: plain(v) for k, v in value.items()}
    if isinstance(value, Path):
        return str(value)
    return value


(ROOT / "win-smoke-result.json").write_text(json.dumps({"outcome": outcome, "smoke": plain(smoke)},
                                                       indent=1, sort_keys=True))
print(json.dumps({"outcome": outcome, "smoke": plain(smoke)}, indent=1, sort_keys=True)[:4000])
sys.exit(0 if outcome == "PASS" else 1)
