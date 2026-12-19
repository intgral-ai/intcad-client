#!/usr/bin/env bash
# Copy the clean VM's logs, results and GUI evidence to evidence/runs/<label> (before any revert).
set -euo pipefail
label="$1"; dest="$HOME/.cache/opencode-r3/evidence/runs/$label"; mkdir -p "$dest"
S="$HOME/.cache/opencode-r3/scripts/r3vm.sh"
$S clean ssh 'Get-ChildItem $env:TEMP -Filter MSI*.LOG -ErrorAction SilentlyContinue | ForEach-Object { Copy-Item $_.FullName (Join-Path C:\r3\logs ("policy-" + $_.Name)) -Force }; New-Item -ItemType Directory -Force C:\r3\gui | Out-Null'
for d in logs results gui; do $S clean get "C:/r3/$d" "$dest/" ; done
find "$dest" -type f | wc -l
