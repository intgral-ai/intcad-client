#!/usr/bin/env bash
# r4vm.sh ssh CMD... | put SRC... DEST | get SRC DEST ; talks only to R5's own r7-build VM.
set -euo pipefail
STATE="$HOME/.local/state/intcad-e2e/windows/vms"
VM="$(basename "$(ls -d "$STATE"/*-r7-build 2>/dev/null | head -1)")"
[[ -n "$VM" ]] || { echo "no r7-build VM" >&2; exit 2; }
DIR="$STATE/$VM"
PORT="$(jq -r .ssh_port "$DIR/meta.json")"
KEY="$HOME/.local/state/intcad-e2e/keys/intcad_e2e_ed25519"
OPTS=(-i "$KEY" -o IdentitiesOnly=yes -o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=30
      -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile="$DIR/known_hosts" -o LogLevel=ERROR)
verb="$1"; shift
case "$verb" in
  ssh) exec ssh -p "$PORT" "${OPTS[@]}" intcad@127.0.0.1 "$@" ;;
  put) exec scp -q -r -P "$PORT" "${OPTS[@]}" "${@:1:$#-1}" "intcad@127.0.0.1:${@: -1}" ;;
  get) exec scp -q -r -P "$PORT" "${OPTS[@]}" "intcad@127.0.0.1:$1" "$2" ;;
  *) echo "unknown verb $verb" >&2; exit 2 ;;
esac
