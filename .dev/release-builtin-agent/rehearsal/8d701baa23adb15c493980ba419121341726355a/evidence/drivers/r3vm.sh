#!/usr/bin/env bash
# r3vm.sh build|clean ssh CMD...   |   r3vm.sh build|clean put SRC... DEST   |   get SRC DEST
# Talks only to R3's own VMs, with the E2E tool's key and each VM's own known_hosts.
set -euo pipefail
case "$1" in
  build) VM=intcad-win-client-204-r3-src-098386be3089-r3-build ;;
  clean) VM="$(cat "$HOME/.cache/opencode-r3/state/clean-vm-name")" ;;
  *) echo "unknown VM role $1" >&2; exit 2 ;;
esac
shift
DIR="$HOME/.local/state/intcad-e2e/windows/vms/$VM"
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
