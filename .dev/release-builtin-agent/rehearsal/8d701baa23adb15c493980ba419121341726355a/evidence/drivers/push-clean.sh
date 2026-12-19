#!/usr/bin/env bash
# Push the current in-VM drivers (the base snapshot holds older copies) and the extra MSIs.
set -euo pipefail
S="$HOME/.cache/opencode-r3/scripts/r3vm.sh"; R="$HOME/.cache/opencode-r3"
$S clean put "$R"/scripts/vm/*.ps1 "$R"/scripts/vm/*.py C:/r3/
$S clean ssh 'New-Item -ItemType Directory -Force C:\r3\msi\prime,C:\r3\gui,C:\r3\logs,C:\r3\results | Out-Null'
$S clean put "$R/out/prime/intcad-0.1.4-windows-x64.msi" C:/r3/msi/prime/
$S clean ssh 'Get-FileHash C:\r3\msi\prime\*.msi,C:\r3\msi\*.msi | ForEach-Object { $_.Hash.Substring(0,12) + " " + $_.Path }'
