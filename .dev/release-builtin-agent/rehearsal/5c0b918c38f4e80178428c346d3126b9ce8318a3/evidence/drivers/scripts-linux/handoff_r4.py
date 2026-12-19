"""R4 hand-off: the three packages, SHA256SUMS and curated evidence (large logs gzip-compressed)."""
import gzip
import hashlib
import json
import shutil
from pathlib import Path

R4 = Path.home() / ".cache/opencode-r7"
HO = Path("/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/5c0b918c38f4e80178428c346d3126b9ce8318a3")
EV = HO / "evidence"
STATE = R4 / "state"
MSI = R4 / "out/intcad-0.1.4-windows-x64.msi"


def put(src, rel):
    src = Path(src)
    dst = EV / rel
    dst.parent.mkdir(parents=True, exist_ok=True)
    if not src.exists():
        raise SystemExit(f"missing evidence input: {src}")
    if src.is_dir():
        shutil.copytree(src, dst)
    elif src.suffix.lower() in (".log", ".txt") and src.stat().st_size > 256 * 1024:
        with src.open("rb") as i, gzip.open(str(dst) + ".gz", "wb", compresslevel=9) as o:
            shutil.copyfileobj(i, o)
    else:
        shutil.copy2(src, dst)


def glob(pattern, rel_prefix):
    for path in sorted(Path(R4).glob(pattern)):
        put(path, f"{rel_prefix}/{path.name}")


HO.mkdir(parents=True, exist_ok=False)
packages = json.loads((R4 / "packages.json").read_text())
rows = []
for kind in ("tar", "deb"):
    lane = packages["lanes"][kind]
    source = Path(lane["package"])
    shutil.copy2(source, HO / source.name)
    digest = hashlib.sha256((HO / source.name).read_bytes()).hexdigest()
    assert "sha256:" + digest == lane["sha256"], source
    rows.append((source.name, digest))
shutil.copy2(MSI, HO / MSI.name)
rows.append((MSI.name, hashlib.sha256((HO / MSI.name).read_bytes()).hexdigest()))
rows.sort()
(HO / "SHA256SUMS").write_text("".join(f"{digest}  {name}\n" for name, digest in rows))

# Release identity
for name in ("binding.json", "release.json", "facts.json"):
    put(STATE / name, f"release/{name}")
# Linux rebuild of the payload artifact, for cross-checking
(R4 / "evidence/payload.json").write_text(json.dumps({
    "runId": packages.get("runId"),
    "linuxPayloadZip": str(R4 / "payload/linux-payload.zip"),
    "linuxPayloadZipSha256": "sha256:" + hashlib.sha256((R4 / "payload/linux-payload.zip").read_bytes()).hexdigest(),
    "inventory.json": "sha256:" + hashlib.sha256((R4 / "payload/inventory.json").read_bytes()).hexdigest(),
}, indent=1) + "\n")
# Build
put(R4 / "logs/desktop-build.log", "build-linux/desktop-build.log")
put(R4 / "payload/inventory.json", "build-linux/inventory.json")
put(R4 / "payload-build.json", "build-linux/payload-build.json")
# Agent (Linux)
agent = json.loads((STATE / "agent.json").read_text())
(EV / "agent-linux/agent.json").parent.mkdir(parents=True, exist_ok=True)
(EV / "agent-linux/agent.json").write_text(json.dumps(agent["agentJson"], indent=1, sort_keys=True) + "\n")
(EV / "agent-linux/agent-build.json").write_text(json.dumps(
    {k: agent[k] for k in ("agentJsonSha256", "fileCount", "check", "smoke", "hostImage",
                           "lockSha256", "elapsedSeconds")}, indent=1, sort_keys=True) + "\n")
put(R4 / "agent/x86_64-unknown-linux-gnu/logs/check.log", "agent-linux/check.log")
put(R4 / "agent/x86_64-unknown-linux-gnu/logs/smoke.log", "agent-linux/smoke.log")
# Linux lanes
put(R4 / "packages.json", "linux/packages.json")
for kind in ("tar", "deb"):
    art = packages["assembled"][kind]
    for name, path in art["evidence"].items():
        put(path, f"linux/{kind}-{name}.json")
    put(R4 / "pkg/assemble" / kind / "kit/approval.json", f"linux/{kind}-approval.json")
put(R4 / "logs/install-check.log", "linux/install-check.log")
# Windows build
put(R4 / "logs/build.log", "windows/desktop-build.log")
put(R4 / "payload/build-result.json", "windows/build-result.json")
put(R4 / "payload/receipt.json", "windows/native-receipt.json")
put(R4 / "evidence/binary-checks.json", "windows/binary-checks.json")
put(R4 / "logs/lnk4098-control.txt", "windows/lnk4098-control.txt")
put(R4 / "logs/provision.log", "windows/provision.log")
put(R4 / "logs/vs-install.log", "windows/vs-install.log")
put(R4 / "logs/prepare-candidate.log", "windows/prepare-candidate.log")
# Agent (Windows)
win = json.loads((STATE / "agent-win.json").read_text())
(EV / "agent-windows").mkdir(parents=True, exist_ok=True)
(EV / "agent-windows/agent-build.json").write_text(json.dumps(
    {k: win[k] for k in ("agentJsonSha256", "fileCount", "check", "smoke", "hostImage",
                         "lockSha256", "elapsedSeconds")}, indent=1, sort_keys=True) + "\n")
put(R4 / "agent/x86_64-pc-windows-msvc/logs/check.log", "agent-windows/check.log")
put(R4 / "agent/x86_64-pc-windows-msvc/logs/smoke.log", "agent-windows/smoke.log")
put(R4 / "agent/x86_64-pc-windows-msvc/logs/vc-runtime-probe.log", "agent-windows/vc-runtime-probe.log")
put(STATE / "agent-win-smoke.json", "agent-windows/agent-win-smoke.json")
# MSI
put(STATE / "msi-assemble.json", "msi/msi-assemble.json")
put(R4 / "transfer/lane/inputs.json", "msi/msi-lane-inputs.json")
glob("msi/msi/evidence/*.json", "msi")
put(R4 / "msi/msi/approval.json", "msi/msi-approval.json")
put(R4 / "evidence/msi-lane.log", "msi/msi-lane.log")
put(R4 / "evidence/msi-lane-result.json", "msi/msi-lane-result.json")
put(R4 / "evidence/msi-stage-output.txt", "msi/msi-stage-output.txt")
# Environment and drivers
put(STATE / "build-domain.xml", "state/build-domain.xml")
put(STATE / "vm-meta.json", "state/vm-meta.json")
put(R4 / "dl/SHA256SUMS", "windows/tool-downloads-SHA256SUMS")
put(R4 / "scripts-linux", "drivers/scripts-linux")
put(R4 / "scripts-win", "drivers/scripts-win")
print(json.dumps(rows, indent=1))
total = sum(p.stat().st_size for p in EV.rglob("*") if p.is_file())
print("evidence files", sum(1 for p in EV.rglob("*") if p.is_file()), "bytes", total)
