"""Copy the six packages and the small evidence documents to the hand-off folder."""
import hashlib
import json
import shutil
from pathlib import Path

import r1common as c

DEST = Path("/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal") / c.SOURCE_COMMIT
result = json.loads((c.R1 / "packages.json").read_text())
DEST.mkdir(parents=True, exist_ok=False)
evidence = DEST / "evidence"
evidence.mkdir()
rows = []
for kind in ("tar", "deb", "rpm", "appimage", "arch", "flatpak"):
    lane = result["lanes"][kind]
    source = Path(lane["package"])
    target = DEST / source.name
    shutil.copyfile(source, target)
    raw_digest = hashlib.sha256(target.read_bytes()).hexdigest()
    assert "sha256:" + raw_digest == lane["sha256"]
    rows.append((target.name, target.stat().st_size, raw_digest))
    for key, path in result["assembled"][kind]["evidence"].items():
        shutil.copyfile(path, evidence / f"{kind}-{Path(path).name}")
    kit = Path(path).parent.parent / "kit" / "approval.json"
    shutil.copyfile(kit, evidence / f"{kind}-approval.json")
for name in ("binding.json", "facts.json", "release.json"):
    shutil.copyfile(c.state_path() / name, evidence / name)
shutil.copyfile(c.R1 / "payload/inventory.json", evidence / "linux-build-inventory.json")
shutil.copyfile(c.R1 / "payload-build.json", evidence / "payload-build.json")
shutil.copyfile(c.R1 / "packages.json", evidence / "packages.json")
agent = json.loads((c.state_path() / "agent.json").read_text())
(evidence / "agent.json").write_text(json.dumps(agent["agentJson"], indent=1, sort_keys=True) + "\n")
(evidence / "agent-build.json").write_text(json.dumps(
    {k: agent[k] for k in ("agentJsonSha256", "fileCount", "check", "smoke", "hostImage",
                           "lockSha256", "elapsedSeconds")}, indent=1, sort_keys=True) + "\n")
(DEST / "SHA256SUMS").write_text("".join(f"{digest}  {name}\n" for name, _, digest in rows))
print(json.dumps(rows, indent=1))
