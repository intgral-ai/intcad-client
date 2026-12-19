"""R3: start the 0.1.4 updater's waiting script exactly as the app does, in the desktop session.

The script is the one install.rs relaunch_after writes (develop 8d701baa,
desktop/crates/ui-egui/src/update/install.rs lines 207-247), for
Outcome::Installer("msiexec", ["/i", <msi>, "/passive"]) (line 458), the
installed exe and installer_report_path() (std::env::temp_dir() joined with
intcad-update-installer.json). It is started as main.rs (lines 431-447) starts
it: program "powershell" found on PATH (Windows PowerShell 5.1), the same
arguments, CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW. Python's
list2cmdline quotes arguments by the same rules as Rust's std for Windows.

--hold-mutex holds Global\\_MSIExecute while the script runs, so msiexec
finds another installation in progress (1618).
Run: C:\\r3\\python\\python.exe -B C:\\r3\\run_updater.py --out DIR --msi PATH --version V [--hold-mutex]
"""
import argparse
import ctypes
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

INSTALLER_NOT_STARTED = -1
EXE = r"C:\Program Files\Intcad\intcad.exe"


def q(text):
    """install.rs's PowerShell single-quoted literal: ' and U+2018-U+201B doubled."""
    out = ["'"]
    for c in text:
        if c == "'" or "\u2018" <= c <= "\u201b":
            out.append(c)
        out.append(c)
    out.append("'")
    return "".join(out)


def relaunch_after(installer, args, exe, version, report):
    listed = ",".join(q(f'"{a}"') if " " in a else q(a) for a in args)
    head = '{"version":' + json.dumps(version) + ',"code":'
    script = (
        f"$c = {INSTALLER_NOT_STARTED}; "
        f"try {{ $p = Start-Process -FilePath {q(installer)} -ArgumentList {listed} -Wait -PassThru -ErrorAction Stop; "
        f"if ($null -ne $p.ExitCode) {{ $c = $p.ExitCode }} }} catch {{}}; "
        f"try {{ Set-Content -LiteralPath {q(report)} -Value ({q(head)} + $c + '}}') -Encoding ascii -ErrorAction Stop }} catch {{}}; "
        f"if ($c -ne 1641) {{ Start-Process -FilePath {q(exe)} }}"
    )
    return "powershell", ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script]


def self_check():
    """The replica reproduces the strings update_installer.rs asserts on."""
    package = r"C:\Users\Ann O'Neil\AppData\Local\Temp\solidcraft-update-1-0\intcad-0.1.5-windows-x86_64.msi"
    _, argv = relaunch_after("msiexec", ["/i", package, "/passive"], r"C:\Program Files\Intcad\intcad.exe",
                             "0.1.5", r"C:\x\report.json")
    script = argv[-1]
    assert (r"""Start-Process -FilePath 'msiexec' -ArgumentList '/i','"C:\Users\Ann O''Neil\AppData\Local"""
            r"""\Temp\solidcraft-update-1-0\intcad-0.1.5-windows-x86_64.msi"','/passive' -Wait -PassThru""") in script
    assert "if ($c -ne 1641) { Start-Process -FilePath " in script
    assert "-Value ('{\"version\":\"0.1.5\",\"code\":' + $c + '}')" in script


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", required=True)
    parser.add_argument("--msi", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--hold-mutex", action="store_true")
    parser.add_argument("--timeout", type=int, default=900)
    a = parser.parse_args()
    self_check()
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    report = str(Path(tempfile.gettempdir()) / "intcad-update-installer.json")
    program, argv = relaunch_after("msiexec", ["/i", a.msi, "/passive"], EXE, a.version, report)
    result = {"program": program, "argv": argv, "commandLine": subprocess.list2cmdline([program, *argv]),
              "report": report, "reportBefore": os.path.exists(report), "msi": a.msi, "version": a.version,
              "elevated": bool(ctypes.windll.shell32.IsUserAnAdmin())}
    mutex = None
    if a.hold_mutex:
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel32.CreateMutexW.restype = ctypes.c_void_p
        mutex = kernel32.CreateMutexW(None, True, "Global\\_MSIExecute")
        result["mutex"] = {"handle": bool(mutex), "lastError": ctypes.get_last_error()}
    started = time.time()
    process = subprocess.Popen([program, *argv], creationflags=0x0000_0200 | 0x0800_0000)
    result["powershellPid"] = process.pid
    try:
        result["powershellExit"] = process.wait(a.timeout)
    except subprocess.TimeoutExpired:
        result["powershellExit"] = "timeout"
    result["seconds"] = round(time.time() - started, 1)
    if mutex:
        ctypes.WinDLL("kernel32").ReleaseMutex(ctypes.c_void_p(mutex))
        ctypes.WinDLL("kernel32").CloseHandle(ctypes.c_void_p(mutex))
    if os.path.exists(report):
        raw = Path(report).read_bytes()
        result["reportBytes"] = raw.decode("ascii", "replace")
        try:
            result["reportJson"] = json.loads(raw.decode("ascii").strip())
        except ValueError as error:
            result["reportJson"] = f"unreadable: {error}"
    (out / "updater.json").write_text(json.dumps(result, indent=1))
    print(json.dumps(result, indent=1))


if __name__ == "__main__":
    main()
