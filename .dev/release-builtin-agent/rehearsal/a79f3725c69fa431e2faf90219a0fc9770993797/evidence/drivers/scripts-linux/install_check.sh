#!/bin/sh
# R1 headless install check in a fresh ubuntu:22.04 container.
# /pkgs: the hand-off packages (ro); /src: the exported source (ro); /control: control plane (ro).
set -u
export DEBIAN_FRONTEND=noninteractive
V=0.1.4
DEB=/pkgs/intcad-$V-linux-x86_64.deb
TGZ=/pkgs/intcad-$V-linux-x86_64.tar.gz
SCRIPTS=/src/desktop/packages/mastra-runtime/scripts
step() { name=$1; shift; echo "=== $name"; "$@"; rc=$?; echo "STEP $name rc=$rc"; }
check_agent() {  # $1 = installed mastra-agent folder
  "$1/node" "$SCRIPTS/agent-package.mjs" check --target x86_64-unknown-linux-gnu --read-only "$1" | tail -c 600
}
smoke_copy() {  # the smoke writes into its folder: run it on a copy, outside /tmp
  rm -rf /root/smoke && mkdir -p /root/smoke && cp -a "$1" /root/smoke/mastra-agent && cd /root/smoke &&
  "$1/node" "$SCRIPTS/agent-smoke.mjs" /root/smoke/mastra-agent | tail -n 1
}
cli_save_reopen() {  # $1 = intcad-cli
  rm -rf /root/cli && mkdir /root/cli && cd /root/cli &&
  printf '%s\n' '{"commands":[{"command":"solid.box","params":{"length":10,"width":20,"height":30}}]}' > box.json &&
  "$1" run box.json --save part.solidcraft --json-out first.json >/dev/null &&
  "$1" eval part.solidcraft --json-out reopened.json >/dev/null &&
  python3 -c 'import json,sys; v=[json.load(open(f))["bodies"][0]["volume_mm3"] for f in ("first.json","reopened.json")]; print(v); sys.exit(0 if v==[6000.0,6000.0] else 1)'
}

step apt-update apt-get update -qq
cd /pkgs
step deb-install apt-get install -y -qq ./intcad-$V-linux-x86_64.deb
cd /
step deb-status sh -c 'dpkg-query -W -f="\${Package} \${Version} \${Status}\n" intcad; dpkg -L intcad | wc -l'
step deb-intcad-version sh -c 'command -v intcad; intcad --version'
step deb-cli-version sh -c 'command -v intcad-cli; intcad-cli --version'
step deb-agent-json sh -c 'ls -l /usr/lib/intcad/mastra-agent/agent.json /usr/lib/intcad/mastra-agent/node /usr/lib/intcad/mastra-agent/agent/main.mjs /usr/lib/intcad/mastra-agent/node_modules/@mastra/code-sdk/package.json /usr/lib/intcad/mastra-agent/node_modules/@agentclientprotocol/sdk/package.json && sha256sum /usr/lib/intcad/mastra-agent/agent.json && /usr/lib/intcad/mastra-agent/node --version'
step deb-agent-check check_agent /usr/lib/intcad/mastra-agent
apt-get install -y -qq --no-install-recommends python3 >/dev/null 2>&1
step deb-agent-smoke smoke_copy /usr/lib/intcad/mastra-agent
step deb-cli-save-reopen cli_save_reopen /usr/bin/intcad-cli
step tgz-extract sh -c "mkdir -p /opt/tgz && tar -xzf $TGZ -C /opt/tgz && ls /opt/tgz && find /opt/tgz -type f | wc -l"
T=/opt/tgz/intcad-$V-linux-x86_64
step tgz-intcad-version $T/bin/intcad --version
step tgz-cli-version $T/bin/intcad-cli --version
step tgz-agent-json sh -c "ls -l $T/lib/intcad/mastra-agent/agent.json && sha256sum $T/lib/intcad/mastra-agent/agent.json"
step tgz-agent-check check_agent $T/lib/intcad/mastra-agent
step tgz-cli-save-reopen cli_save_reopen $T/bin/intcad-cli
echo DONE
