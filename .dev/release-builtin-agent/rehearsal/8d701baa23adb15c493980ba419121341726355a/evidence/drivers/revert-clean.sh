#!/usr/bin/env bash
# Return R3's clean VM to the offline snapshot r3-base (stop, apply, start).
set -euo pipefail
E2E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e
SRC=/home/hyjing/Code/intgral/.worktrees/client-204-r3-src
VM=$(cat "$HOME/.cache/opencode-r3/state/clean-vm-name")
D="$HOME/.local/state/intcad-e2e/windows/vms/$VM/disk.qcow2"
$E2E --platform windows --source $SRC --task r3-clean stop 2>&1 | tail -1 || true
for _ in $(seq 1 120); do [[ "$(virsh -c qemu:///session domstate "$VM" | head -1)" == "shut off" ]] && break; sleep 5; done
[[ "$(virsh -c qemu:///session domstate "$VM" | head -1)" == "shut off" ]]
qemu-img snapshot -a r3-base "$D"
$E2E --platform windows --source $SRC --task r3-clean up 2>&1 | tail -1
sleep 20  # let auto-logon finish so the interactive session exists
