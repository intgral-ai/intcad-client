#!/usr/bin/env bash
# Put the built-in agent's folder into a package tree, after checking it.
#
# The folder (`mastra-agent`: a Node program, the agent's entry files, Mastra Code's SDK without
# Mastra's enterprise-licensed content) is built beforehand by
#   node packages/mastra-runtime/scripts/agent-package.mjs build --target <triple> --out <dir>
# This script runs that script's `check` on it for the same target and copies it only when the
# check passes: whole, for this target, no enterprise content, no refused or unstated licence,
# nothing that looks like a secret or a stored sign-in. On a failure nothing is copied.
#
# This is not the admission gate of the Mastra workflow runtime (stage.sh, `mastra/`): the agent's
# folder goes through none of that gate's approvals and adds none.
#
# Usage:
#   packaging/mastra/stage-agent.sh --target <triple> --dest <dir> [--from <built folder>]
#
# Environment:
#   SOLIDCRAFT_MASTRA_AGENT_DIR   the built folder (default: $CARGO_TARGET_DIR/mastra-agent/<triple>)
#   SOLIDCRAFT_MASTRA_STAGE_TEST  TEST ONLY: allows --pin and --skills-root, a folder checked
#                                 against in place of packages/mastra-runtime/agent-package and of
#                                 the repository's skills
set -euo pipefail
unset CDPATH
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

TARGET=
DEST=
FROM="${SOLIDCRAFT_MASTRA_AGENT_DIR:-}"
PIN=
SKILLS_ROOT=
while [ $# -gt 0 ]; do
  case "$1" in
    --target) TARGET="${2:-}"; shift 2 ;;
    --dest) DEST="${2:-}"; shift 2 ;;
    --from) FROM="${2:-}"; shift 2 ;;
    --pin) PIN="${2:-}"; shift 2 ;;
    --skills-root) SKILLS_ROOT="${2:-}"; shift 2 ;;
    -h | --help) sed -n '2,27p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

die() {
  echo "error: $*" >&2
  exit 1
}

if [ -n "$PIN" ] && [ "${SOLIDCRAFT_MASTRA_STAGE_TEST:-0}" != 1 ]; then
  die "--pin is test-only; packaging always checks against packages/mastra-runtime/agent-package"
fi
if [ -n "$SKILLS_ROOT" ] && [ "${SOLIDCRAFT_MASTRA_STAGE_TEST:-0}" != 1 ]; then
  die "--skills-root is test-only; packaging always checks the skills against the repository"
fi
[ -n "$TARGET" ] || die "--target is required"
[ -n "$DEST" ] || die "--dest is required"
case "$DEST" in
  / | /*/.. | */../* | *'/..') die "--dest must be a concrete directory, not $DEST" ;;
esac
FROM="${FROM:-${CARGO_TARGET_DIR:-$ROOT/target}/mastra-agent/$TARGET}"
[ -d "$FROM" ] || die "no built agent folder at $FROM; build it first: node packages/mastra-runtime/scripts/agent-package.mjs build --target $TARGET --out $FROM"
command -v node >/dev/null || die "node is needed to check the agent folder"

# The removal below must not reach the built folder. Resolve both paths as the filesystem walks
# them (a `..` after a link leaves the link's target), refuse a --dest that is the built folder or
# its link, holds either, or lies inside the folder, and use the resolved paths from here on.
# --dest itself is not followed, as rm removes a link rather than what it points at. This runs
# before anything is created, so a refused request changes nothing.
resolved="$(node - "$FROM" "$DEST" <<'NODE'
const fs = require("fs");
const path = require("path");
const [from, dest] = process.argv.slice(2);
if (/\n/.test(from + dest)) { console.error("a path holds a line break"); process.exit(1); }
function walk(p, followLast) {
  let at = path.isAbsolute(p) ? "/" : fs.realpathSync(process.cwd());
  const parts = p.split("/").filter((part) => part !== "");
  // A path that ends in "/", "/." or "/.." names the folder itself, not an entry to replace.
  const follow = followLast || /(^|\/)(\.{1,2})?$/.test(p);
  parts.forEach((part, i) => {
    if (part === ".") return;
    if (part === "..") { at = path.dirname(at); return; }
    const next = path.join(at, part);
    let exists = true;
    try { fs.lstatSync(next); } catch { exists = false; }
    at = exists && (i < parts.length - 1 || follow) ? fs.realpathSync(next) : next;
  });
  return at;
}
const within = (inner, outer) => inner === outer || inner.startsWith(outer === "/" ? "/" : outer + "/");
const fromEntry = walk(from, false);
const fromFolder = walk(from, true);
const destEntry = walk(dest, false);
if (within(fromEntry, destEntry) || within(fromFolder, destEntry) || within(destEntry, fromFolder)) {
  console.error(`--dest ${dest} overlaps the built folder ${from}; nothing was staged`);
  process.exit(3);
}
console.log(`${fromFolder}\n${destEntry}`);
NODE
)" || die "the staging paths were refused"
FROM="${resolved%%$'\n'*}"
DEST="${resolved#*$'\n'}"

echo "==> checking the built-in agent's folder ($TARGET)"
check=(node "$ROOT/packages/mastra-runtime/scripts/agent-package.mjs" check --target "$TARGET")
if [ -n "$PIN" ]; then check+=(--pin "$PIN"); fi
if [ -n "$SKILLS_ROOT" ]; then check+=(--skills-root "$SKILLS_ROOT"); fi
"${check[@]}" "$FROM" || die "the built-in agent's folder did not pass its check; nothing was staged"

echo "==> staging the built-in agent in $DEST"
mkdir -p "$(dirname "$DEST")"
# A folder staged earlier may be one nothing may write.
if [ -d "$DEST" ]; then chmod -R u+w "$DEST"; fi
rm -rf "$DEST"
cp -R "$FROM" "$DEST"
echo "ok built-in agent staged: $(du -sh "$DEST" | cut -f1)"
