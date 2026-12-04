set -eu
umask 022
/inputs/node /inputs/gate.mjs "$1"
mkdir -p /tmp/bin /tmp/home /tmp/cache/_cacache /tmp/fixture
ln -s /inputs/cache/_cacache/content-v2 /tmp/cache/_cacache/content-v2
tar -xzf /inputs/npm.tgz -C /tmp
ln -s /inputs/node /tmp/bin/node
ln -s /tmp/package/bin/npm-cli.js /tmp/bin/npm
test "$(npm --version)" = 11.19.0
cd /tmp/fixture
# The fixture root's lifecycle command fails if npm runs it. Install a real,
# inert, standalone locked dependency via the same content-only offline cache.
node --input-type=module <<'JS'
import fs from "node:fs";
const entry = JSON.parse(fs.readFileSync("/inputs/src/packages/mastra-runtime/agent-package/package-lock.json")).packages["node_modules/ms"];
const root = {name:"fixture", version:"1.0.0", dependencies:{ms:entry.version}, scripts:{postinstall:"exit 73"}};
fs.writeFileSync("package.json", JSON.stringify(root));
fs.writeFileSync("package-lock.json", JSON.stringify({lockfileVersion:3, packages:{"":root,"node_modules/ms":entry}}));
JS
npm ci --offline --ignore-scripts --omit=dev --no-audit --no-fund --os=linux --cpu=x64 --libc=glibc
cp node_modules/ms/index.js /spool/probe-ms.js
printf '%s  %s\n' e5f0b6a946a9b2b356a28557728410717df54ea2f599edb619f9839df6b7b0e9 /spool/probe-ms.js | sha256sum --check --status
echo 'isolated offline fixture passed'
case "$2" in
  probe) exit 0 ;;
  build) exec node /inputs/src/packages/mastra-runtime/scripts/agent-package.mjs build \
    --target x86_64-unknown-linux-gnu --out /spool/mastra-agent --node /inputs/node ;;
  *) exit 78 ;;
esac
