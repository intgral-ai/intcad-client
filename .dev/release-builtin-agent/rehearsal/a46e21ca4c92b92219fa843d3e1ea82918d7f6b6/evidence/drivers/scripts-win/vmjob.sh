#!/usr/bin/env bash
# vmjob.sh NAME TIMEOUT < body.ps1 : run a PowerShell body in the VM's logon session and print its output.
set -euo pipefail
name="$1"; timeout="$2"
S="$HOME/.cache/opencode-r8/scripts-win/r4vm.sh"
tmp="$(mktemp -d "$HOME/.cache/opencode-r8/transfer/job.XXXX")"
{ echo '$ErrorActionPreference = "Continue"'; echo '& {'; cat; echo "} *> C:\\r5\\jobs\\$name.out"; } > "$tmp/$name.ps1"
$S ssh 'New-Item -ItemType Directory -Force C:\r8\jobs | Out-Null'
$S put "$tmp/$name.ps1" C:/r8/jobs/
rm -rf "$tmp"
$S ssh "powershell -NoProfile -ExecutionPolicy Bypass -File C:\\r5\\task.ps1 -Name $name -Execute powershell.exe -Arguments '-NoProfile -ExecutionPolicy Bypass -File C:\\r5\\jobs\\$name.ps1' -TimeoutSec $timeout; Get-Content C:\\r5\\jobs\\$name.out -ErrorAction SilentlyContinue"
