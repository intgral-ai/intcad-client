#!/usr/bin/env bash
# runmeasure.sh V : run one timed variant in this task's VM, sampling host load meanwhile.
# Independent of runvariant.sh; no Defender/exclusion changes.
set -uo pipefail
V=$1; W=$HOME/.cache/opencode-wintime; S=$W/scripts/vm.sh
HOSTLOAD=$W/logs/$V.hostload
( while :; do echo "$(date +%s) $(cut -d' ' -f1-3 /proc/loadavg) $(grep -c ' running' <(virsh -c qemu:///session list 2>/dev/null) || true)"; sleep 30; done ) > "$HOSTLOAD" &
L=$!
date +%s > $W/logs/$V.start
$S ssh "powershell -NoProfile -ExecutionPolicy Bypass -File W:\\t\\runmeasure.ps1 $V" > $W/logs/$V.ssh.log 2>&1
date +%s > $W/logs/$V.end
kill $L 2>/dev/null || true
echo "--- ssh tail ---"
tail -3 $W/logs/$V.ssh.log || true
echo "--- vm log tail ---"
$S ssh "Get-Content W:\\t\\logs\\$V.log -Tail 4; Get-Content W:\\t\\logs\\$V.defender.jsonl"
exit 0
