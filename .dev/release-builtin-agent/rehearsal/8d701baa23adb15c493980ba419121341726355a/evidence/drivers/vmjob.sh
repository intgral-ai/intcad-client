#!/usr/bin/env bash
# vmjob.sh NAME LEVEL TIMEOUT < body.ps1 : run a PowerShell body in the clean VM's desktop session
# (scheduled task, Interactive principal, RunLevel LEVEL) and print its output.
set -euo pipefail
name="$1"; level="$2"; timeout="$3"
S="$HOME/.cache/opencode-r3/scripts/r3vm.sh"
tmp="$(mktemp -d "$HOME/.cache/opencode-r3/transfer/job.XXXX")"
{ echo '$ErrorActionPreference = "Continue"'; echo '& {'; cat; echo "} *> C:\\r3\\jobs\\$name.out"; } > "$tmp/$name.ps1"
$S clean ssh 'New-Item -ItemType Directory -Force C:\r3\jobs | Out-Null'
$S clean put "$tmp/$name.ps1" C:/r3/jobs/
rm -rf "$tmp"
$S clean ssh "powershell -NoProfile -ExecutionPolicy Bypass -File C:\\r3\\task.ps1 -Name $name -Execute powershell.exe -Arguments '-NoProfile -ExecutionPolicy Bypass -File C:\\r3\\jobs\\$name.ps1' -Level $level -TimeoutSec $timeout; Get-Content C:\\r3\\jobs\\$name.out -ErrorAction SilentlyContinue"
