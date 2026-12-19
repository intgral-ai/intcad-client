"""R3: run v0.1.3's own updater command for an MSI, as the v0.1.3 app starts it.

v0.1.3 (intgral-ai/intcad 48e51e0e) crates/ui-egui/src/update/install.rs:
Method::Msi -> Outcome::Installer("msiexec", ["/i", <package>, "/passive"]) (line 364), and
relaunch_after (lines 139-153):
  powershell -NoProfile -NonInteractive -WindowStyle Hidden -Command
    "Start-Process -FilePath 'msiexec' -ArgumentList '/i','<package>','/passive' -Wait;
     Start-Process -FilePath '<exe>'"
apps/solidcraft/src/main.rs (lines 382-395) spawns it with CREATE_NEW_PROCESS_GROUP |
CREATE_NO_WINDOW. The package is the release asset intcad-windows-x64.msi in a staging folder
of the user's temporary directory. The script ignores msiexec's exit code; the Windows Installer
policy log (voicewarmupx) and the event log carry it.
Run: python -B run_v013_updater.py OUT MSI
"""
import json
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

EXE = r"C:\Program Files\Intcad\intcad.exe"


def q(text):
    return "'" + text.replace("'", "''") + "'"


out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
staging = Path(tempfile.gettempdir()) / "solidcraft-update-r3"
staging.mkdir(exist_ok=True)
package = staging / "intcad-windows-x64.msi"
shutil.copyfile(sys.argv[2], package)
args = ["/i", str(package), "/passive"]
listed = ",".join(q(f'"{a}"') if " " in a else q(a) for a in args)
script = f"Start-Process -FilePath {q('msiexec')} -ArgumentList {listed} -Wait; Start-Process -FilePath {q(EXE)}"
argv = ["powershell", "-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script]
started = time.time()
process = subprocess.Popen(argv, creationflags=0x0000_0200 | 0x0800_0000)
code = process.wait(1800)
result = {"argv": argv, "commandLine": subprocess.list2cmdline(argv), "package": str(package),
          "powershellExit": code, "seconds": round(time.time() - started, 1)}
(out / "v013-updater.json").write_text(json.dumps(result, indent=1))
print(json.dumps(result, indent=1))
