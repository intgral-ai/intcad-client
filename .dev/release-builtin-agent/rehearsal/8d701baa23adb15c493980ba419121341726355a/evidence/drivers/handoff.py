"""R3 hand-off: the MSI, SHA256SUMS and curated evidence (logs gzip-compressed) in the rehearsal folder."""
import gzip
import hashlib
import shutil
from pathlib import Path

R3 = Path.home() / ".cache/opencode-r3"
HO = Path("/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/8d701baa23adb15c493980ba419121341726355a")
EV = HO / "evidence"
RUNS = R3 / "evidence/runs"


def put(src, rel):
    src = Path(src)
    dst = EV / rel
    dst.parent.mkdir(parents=True, exist_ok=True)
    if src.is_dir():
        shutil.copytree(src, dst)
    elif src.suffix.lower() in (".log", ".txt") and src.stat().st_size > 256 * 1024:
        with src.open("rb") as i, gzip.open(str(dst) + ".gz", "wb", compresslevel=9) as o:
            shutil.copyfileobj(i, o)
    else:
        shutil.copy2(src, dst)


HO.mkdir(parents=True, exist_ok=False)
msi = R3 / "out/intcad-0.1.4-windows-x64.msi"
shutil.copy2(msi, HO / msi.name)
digest = hashlib.sha256((HO / msi.name).read_bytes()).hexdigest()
(HO / "SHA256SUMS").write_text(f"{digest}  {msi.name}\n")

# Identity and rehearsal release
for name in ("binding.json", "release.json", "facts.json", "msi-assemble.json"):
    put(R3 / "state" / name, f"release/{name}")
put(R3 / "transfer/lane/inputs.json", "release/msi-lane-inputs.json")
# Build
put(R3 / "logs/desktop-build.log", "build/desktop-build.log")
put(R3 / "payload/build-result.json", "build/build-result.json")
put(R3 / "payload/receipt.json", "build/native-receipt.json")
put(R3 / "evidence/binary-checks.json", "build/binary-checks.json")
put(R3 / "evidence/lnk4098-control.txt", "build/lnk4098-control.txt")
# Agent
put(R3 / "state/agent-linux-build.json", "agent/agent-linux-build.json")
put(R3 / "agent/x86_64-pc-windows-msvc/logs/check.log", "agent/check.log")
put(R3 / "evidence/win-smoke-result.json", "agent/clean-vm-smoke-result.json")
put(R3 / "evidence/win-smoke-logs", "agent/clean-vm-smoke-logs")
# MSI lane
for doc in sorted((R3 / "msi/msi/evidence").glob("*.json")):
    put(doc, f"msi/msi-{doc.name}")
put(R3 / "msi/msi/approval.json", "msi/msi-approval.json")
for name in ("msi-lane-result.json", "msi-lane2-result.json", "msi-stage-output.txt", "msi-lane.log", "msi-lane2.log"):
    put(R3 / "evidence" / name, f"msi/{name}")
# Clean VM
for name in ("clean-proof-before.json", "clean-proof-base.json", "clean-proof-after.json", "checks-s2.json"):
    put(R3 / "evidence" / name, f"clean/{name}")
put(R3 / "evidence/v013-minisign-verify.txt", "scenarios/s5-v013-minisign-verify.txt")
# Scenarios
rr = RUNS / "rerun-s1-s4a"
for name in ("s1a-qn-noterms", "s1b-qn-terms", "s3a-x-qn", "s3b-reinstall", "s4a-install", "s4a-repair-fa-qn"):
    put(rr / f"logs/{name}.log", f"scenarios/{name}.log")
    put(rr / f"results/msi-{name}.json", f"scenarios/{name}.json")
put(rr / "logs/s3c-settings-uninstall-policy.log", "scenarios/s3c-settings-uninstall-policy.log")
put(rr / "results/events-rerun.json", "scenarios/s1-s4a-events.json")
for name in ("s1b", "s3a", "s3c"):
    put(rr / f"results/state-{name}.json", f"scenarios/state-{name}.json")
put(rr / "gui/s2-start", "scenarios/s2-gui-start")
put(rr / "gui/s3-settings", "scenarios/s3c-settings-uninstall")
s5 = RUNS / "s5-upgrade-v013-passive"
put(s5 / "logs/s5-v013-fullui.log", "scenarios/s5-v013-fullui.log")
put(s5 / "logs/s5-v013-updater-passive-policy.log", "scenarios/s5-v013-updater-passive-policy.log")
put(s5 / "results/events-s5u.json", "scenarios/s5-events.json")
for name in ("s5-v013", "s5-after-upgrade"):
    put(s5 / f"results/state-{name}.json", f"scenarios/state-{name}.json")
for name in ("s5-v013-fullui", "s5-updater", "s5-after-failed-update"):
    put(s5 / f"gui/{name}", f"scenarios/{name}")
s6 = RUNS / "s6-upgrade-v013-fullui"
for name in ("s6-v013-fullui", "s6-v014-fullui-upgrade"):
    put(s6 / f"logs/{name}.log", f"scenarios/{name}.log")
    put(s6 / f"gui/{name}", f"scenarios/{name}")
put(s6 / "results/state-s6-after.json", "scenarios/state-s6-after.json")
s8 = RUNS / "s8-updater-failure"
for name in ("s7a-prime-passive", "s7b-qn-back", "s4b-fullui-repair-fa", "s4c-fullui-maintenance-repair",
             "s8f-concurrent-repair"):
    put(s8 / f"logs/{name}.log", f"scenarios/{name}.log")
for name in ("s7a", "s7b", "s4b", "s4c", "t1", "t2", "t3", "s8c"):
    put(s8 / f"results/state-{name}.json", f"scenarios/state-{name}.json")
for name in ("s4b-fullui-repair", "s4c-fullui-maintenance-repair", "t1-first-start-decline", "t2-second-start-accept",
             "t3-third-start", "s8a-1618", "s8b-corrupted", "s8c-cancel", "s8d-uac", "s8e-stale", "s8f-1618"):
    put(s8 / f"gui/{name}", f"scenarios/{name}")
policy = {"MSIa8044": "s8a-mutex-wait-success", "MSIfd34d": "s8b-corrupted-1620", "MSIc231": "s8c-cancel-try1",
          "MSIb3974": "s8c-cancel-try2-idcancel", "MSI10065": "s8d-uac-declined-1602",
          "MSI3660b": "s8e-stale-1620", "MSI58987": "s8f-concurrent-1618"}
for key, label in policy.items():
    put(s8 / f"logs/policy-{key}.LOG", f"scenarios/{label}-policy.log")
put(R3 / "evidence/vnc/screenshots/s8d-uac-prompt.png", "scenarios/s8d-uac/uac-prompt-vm-display-vnc.png")
put(R3 / "scripts", "drivers")
print(digest, (HO / msi.name).stat().st_size)
total = sum(p.stat().st_size for p in EV.rglob("*") if p.is_file())
print("evidence files", sum(1 for p in EV.rglob("*") if p.is_file()), "bytes", total)
