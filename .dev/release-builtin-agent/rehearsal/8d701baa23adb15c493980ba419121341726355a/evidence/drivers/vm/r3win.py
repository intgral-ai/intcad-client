"""R3 clean-VM driver: msiexec runs, log facts, install state and the installed-copy checks.

Runs with the embeddable Python over SSH (an elevated session of user intcad):
  python -B C:\\r3\\r3win.py msi NAME ARG...      msiexec ARG... /l*v C:\\r3\\logs\\NAME.log
  python -B C:\\r3\\r3win.py state NAME           install state -> C:\\r3\\results\\state-NAME.json
  python -B C:\\r3\\r3win.py checks NAME MSI      tree, versions, record, agent check, smoke, probe
  python -B C:\\r3\\r3win.py logfacts LOG
  python -B C:\\r3\\r3win.py events NAME SINCE    MsiInstaller events since an ISO time
Nothing here decides a scenario's outcome; the host reads the JSON.
"""
import hashlib
import json
import re
import subprocess
import sys
import time
import winreg
from pathlib import Path

ROOT = Path(r"C:\r3")
LOGS = ROOT / "logs"
RESULTS = ROOT / "results"
INSTALLED = Path(r"C:\Program Files\Intcad")
AGENT = INSTALLED / "mastra-agent"
UPGRADE_CODE = "{984E28EB-86EB-46BE-908D-738A48FE6432}"
for folder in (LOGS, RESULTS):
    folder.mkdir(parents=True, exist_ok=True)


def read_log(path):
    raw = Path(path).read_bytes()
    if raw[:2] in (b"\xff\xfe", b"\xfe\xff"):
        return raw.decode("utf-16", "replace")
    return raw.decode("utf-8", "replace") if raw[:3] == b"\xef\xbb\xbf" else raw.decode("mbcs", "replace")


def log_facts(path):
    text = read_log(path)
    def props(name):
        return sorted(set(re.findall(rf"Property\(([CSN])\): {name} = ([^\r\n]*)", text)))
    facts = {
        "log": str(path),
        "uiLevel": props("UILevel"),
        "wixUpgradeDetected": props("WIX_UPGRADE_DETECTED"),
        "intcadRuntimeTerms": props("INTCAD_RUNTIME_TERMS"),
        "installed": props("Installed"),
        "productCode": props("ProductCode"),
        "productVersion": props("ProductVersion"),
        "remove": props("REMOVE"),
        "reinstall": props("REINSTALL"),
        "upgradingProductCode": props("UPGRADINGPRODUCTCODE"),
        "mainEngineReturns": [int(v) for v in re.findall(r"MainEngineThread is returning (\d+)", text)],
        "launchConditionRefused": "This package includes the Microsoft Visual C++ Runtime" in text,
        "productLines": sorted(set(re.findall(r"(Product: Intcad[^\r\n]*)", text)))[:20],
        "statusLines": sorted(set(re.findall(r"((?:Installation|Removal|Configuration) success or error status: \d+)", text))),
        "removeExistingProducts": len(re.findall(r"Action start [^:]*: RemoveExistingProducts\.", text)),
        "runtimeAssent": sorted(set(re.findall(r"Component: RuntimeAssent; Installed: (\w+);\s+Request: (\w+);\s+Action: (\w+)", text))),
        "assentFileLines": sorted(set(re.findall(r"[^\r\n]*vc-runtime-accepted\.json[^\r\n]*", text)))[:8],
        "returnValue3": len(re.findall(r"Return value 3\.", text)),
        "errors": sorted(set(re.findall(r"(Note: 1: (?:1708|1729|2803|1725)[^\r\n]*|Error \d{4}\.[^\r\n]*)", text)))[:10],
    }
    return facts


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def arp_entries():
    found = []
    for view in (winreg.KEY_WOW64_64KEY, winreg.KEY_WOW64_32KEY):
        base = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, base, 0, winreg.KEY_READ | view) as key:
            for index in range(winreg.QueryInfoKey(key)[0]):
                name = winreg.EnumKey(key, index)
                try:
                    with winreg.OpenKey(key, name) as entry:
                        values = {}
                        for value in ("DisplayName", "DisplayVersion", "InstallLocation", "UninstallString",
                                      "WindowsInstaller", "NoModify"):
                            try:
                                values[value] = winreg.QueryValueEx(entry, value)[0]
                            except OSError:
                                pass
                except OSError:
                    continue
                if "intcad" in str(values.get("DisplayName", "")).lower():
                    found.append({"key": name, **values})
    return list({e["key"]: e for e in found}.values())


def key_exists(path):
    try:
        winreg.CloseKey(winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, path, 0, winreg.KEY_READ | winreg.KEY_WOW64_64KEY))
        return True
    except OSError:
        return False


def user_records():
    found = {}
    for base in (Path.home() / "AppData/Roaming", Path.home() / "AppData/Local"):
        for path in list(base.glob("*/runtime-terms.json")) + list(base.glob("*/*/runtime-terms.json")):
            try:
                found[str(path)] = json.loads(path.read_text(encoding="utf-8"))
            except (OSError, ValueError) as error:
                found[str(path)] = f"unreadable: {error}"
    return found


def state(name):
    record = INSTALLED / "vc-runtime-accepted.json"
    temp = Path.home() / "AppData/Local/Temp/intcad-update-installer.json"
    result = {
        "time": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "arp": arp_entries(),
        "folderExists": INSTALLED.exists(),
        "fileCount": sum(1 for p in INSTALLED.rglob("*") if p.is_file()) if INSTALLED.exists() else 0,
        "intcadExeSha256": sha256(INSTALLED / "intcad.exe") if (INSTALLED / "intcad.exe").exists() else None,
        "installerRecord": record.read_text(encoding="utf-8") if record.exists() else None,
        "userRecords": user_records(),
        "updaterReport": temp.read_text(encoding="ascii", errors="replace") if temp.exists() else None,
        "registryKeys": [k for k in (r"Software\Intcad", r"Software\Classes\.solidcraft",
                                     r"Software\Classes\Intcad.Model",
                                     r"Software\Microsoft\Windows\CurrentVersion\App Paths\intcad.exe")
                         if key_exists(k)],
        "shortcuts": [str(p) for p in Path(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs").rglob("*Intcad*")],
        "intcadProcesses": subprocess.run(["tasklist", "/FI", "IMAGENAME eq intcad.exe", "/NH"],
                                          capture_output=True, text=True).stdout.strip(),
        "vcRuntimeSystem32": (Path(r"C:\Windows\System32\vcruntime140.dll")).exists(),
    }
    (RESULTS / f"state-{name}.json").write_text(json.dumps(result, indent=1))
    print(json.dumps(result, indent=1))


def msi(name, args):
    log = LOGS / f"{name}.log"
    started = time.time()
    done = subprocess.run(["msiexec.exe", *args, "/l*v", str(log)])
    result = {"name": name, "args": args, "exitCode": done.returncode,
              "seconds": round(time.time() - started, 1)}
    if log.exists():
        result["facts"] = log_facts(log)
    (RESULTS / f"msi-{name}.json").write_text(json.dumps(result, indent=1))
    print(json.dumps(result, indent=1))


def events(name, since):
    script = ("Get-WinEvent -FilterHashtable @{LogName='Application'; ProviderName='MsiInstaller'; "
              f"StartTime=[datetime]::Parse('{since}').ToLocalTime()}} -ErrorAction SilentlyContinue | "
              "Sort-Object TimeCreated | ForEach-Object { [ordered]@{ time = $_.TimeCreated.ToUniversalTime().ToString('o'); "
              "id = $_.Id; message = $_.Message } } | ConvertTo-Json -Depth 3")
    done = subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True, text=True)
    out = done.stdout.strip() or "[]"
    rows = json.loads(out)
    rows = rows if isinstance(rows, list) else [rows]
    (RESULTS / f"events-{name}.json").write_text(json.dumps(rows, indent=1))
    for row in rows:
        print(row["time"], row["id"], row["message"].replace("\r\n", " ")[:300])


def checks(name, msi_path):
    sys.path.insert(0, str(ROOT / "control/.github/scripts"))
    sys.path.insert(0, str(ROOT / "control/.github/release-drafts"))
    import native_package_readback as native
    import package_assemble_native as assemble
    import package_tools as tools
    approval = json.loads((ROOT / "lane/approval.json").read_bytes())
    receipt = json.loads((ROOT / "source/desktop/packaging/windows/vc-runtime-files.json").read_bytes())
    record = json.loads((ROOT / "agent-linux-build.json").read_text())
    result = {"msi": msi_path, "checks": {}}

    def check(label, function):
        started = time.monotonic()
        try:
            value = function()
            result["checks"][label] = {"status": "PASS", **({"detail": value} if value is not None else {})}
        except Exception as error:
            result["checks"][label] = {"status": "FAIL", "error": f"{type(error).__name__}: {str(error)[:600]}"}
        result["checks"][label]["seconds"] = round(time.monotonic() - started, 1)
        print(label, result["checks"][label]["status"], flush=True)

    def run(argv, **kwargs):
        done = subprocess.run([str(part) for part in argv], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              encoding="utf-8", errors="replace", **kwargs)
        return done.returncode, done.stdout.strip()

    def tree():
        native.verify_installer_tree(INSTALLED, approval["files"])
        return {"files": len(approval["files"]), "bytes": sum(f["size"] for f in approval["files"].values())}

    def versions():
        found = {}
        for program in ("intcad", "intcad-cli"):
            code, out = run([INSTALLED / f"{program}.exe", "--version"], cwd=ROOT)
            assert code == 0 and out == f"{program} 0.1.4", f"{program}: exit {code}, {out!r}"
            found[program] = out
        return found

    def assent():
        raw = (INSTALLED / "vc-runtime-accepted.json").read_bytes()
        assert raw == assemble.assent_record(receipt), raw
        return json.loads(raw)

    def agent_check():
        code, out = run([AGENT / "node.exe", ROOT / "source/desktop/packages/mastra-runtime/scripts/agent-package.mjs",
                         "check", "--target", tools.WINDOWS_TARGET, "--read-only", AGENT], cwd=ROOT)
        report = json.loads([line for line in out.splitlines() if line.strip()][-1])
        assert code == 0 and report.get("status") == "ok" and report.get("problemCount") == 0, out[-600:]
        return {k: report.get(k) for k in ("status", "problemCount", "target")}

    def smoke():
        agent = tools.AgentBuild(
            target=record["target"], root=AGENT, agent_json=record["agentJson"],
            agent_json_sha256=record["agentJsonSha256"], inventory=tuple(record["inventory"]),
            file_count=record["fileCount"], check=record["check"], smoke=record["smoke"],
            host_image=tools.REFERENCE_HOST)
        work = ROOT / f"ws-{name}"
        smoked = tools.windows_smoke(agent, ROOT / "source", work)
        return {"summary": smoked.smoke["summary"], "vcRuntime": {
            k: str(smoked.smoke["vcRuntime"][k]) for k in ("status", "loaded", "sha256", "logSha256")}}

    def probe():
        script = ROOT / "vc-runtime-probe.cjs"
        script.write_text(tools.VC_RUNTIME_PROBE, encoding="utf-8")
        code, out = run([AGENT / "node.exe", script, AGENT], cwd=AGENT)
        report = json.loads([line for line in out.splitlines() if line.strip()][-1])
        (RESULTS / f"probe-{name}.json").write_text(json.dumps(report, indent=1))
        assert code == 0, out[-600:]
        loaded = tools.check_vc_runtime_loaded(report, str(AGENT), receipt)
        family = [item for item in report["sharedObjects"] if "vcruntime" in item.lower()]
        return {**{k: str(v) for k, v in loaded.items()}, "vcruntimePaths": family}

    for label, function in (("installedTreeEqualsStagedInventory", tree), ("versions", versions),
                            ("runtimeAssentRecord", assent), ("agentCheckInstalled", agent_check),
                            ("agentSmokeInstalled", smoke), ("vcRuntimeProbeInstalled", probe)):
        check(label, function)
    result["outcome"] = "PASS" if all(v["status"] == "PASS" for v in result["checks"].values()) else "FAIL"
    (RESULTS / f"checks-{name}.json").write_text(json.dumps(result, indent=1, default=str))
    print(json.dumps(result, indent=1, default=str)[:5000])


if __name__ == "__main__":
    verb = sys.argv[1]
    if verb == "msi":
        msi(sys.argv[2], sys.argv[3:])
    elif verb == "state":
        state(sys.argv[2])
    elif verb == "checks":
        checks(sys.argv[2], sys.argv[3])
    elif verb == "logfacts":
        print(json.dumps(log_facts(sys.argv[2]), indent=1))
    elif verb == "events":
        events(sys.argv[2], sys.argv[3])
    else:
        raise SystemExit(f"unknown verb {verb}")
