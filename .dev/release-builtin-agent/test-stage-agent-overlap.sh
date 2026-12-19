#!/usr/bin/env bash
# Overlap guard for packaging/mastra/stage-agent.sh: a --dest equal to, above, or inside the
# built folder (also through a link) must be refused before anything is removed.
# Usage: test-stage-agent-overlap.sh <desktop dir>
set -u
DESKTOP="${1:?desktop dir}"
STAGE="$DESKTOP/packaging/mastra/stage-agent.sh"
work="$(mktemp -d)"
trap 'chmod -R u+w "$work" 2>/dev/null; rm -rf "$work"' EXIT
fail=0
# A stand-in node that makes `agent-package.mjs check` pass, so only the guard decides.
mkdir -p "$work/bin"
printf '#!/bin/sh\nexit 0\n' > "$work/bin/node"; chmod +x "$work/bin/node"
stage() { PATH="$work/bin:$PATH" bash "$STAGE" --target x86_64-unknown-linux-gnu --from "$1" --dest "$2" >/dev/null 2>"$work/err"; }
refused() {
  local name="$1" from="$2" dest="$3"
  stage "$from" "$dest"; local rc=$?
  if [ $rc -ne 0 ] && [ -f "$from/marker" ] && grep -q "overlaps" "$work/err"; then echo "PASS $name"
  else echo "FAIL $name (rc=$rc, marker $([ -f "$from/marker" ] && echo kept || echo GONE))"; fail=1; fi
}
prep() { mkdir -p "$1"; echo keep > "$1/marker"; }

prep "$work/a/built";   refused "same folder"           "$work/a/built"   "$work/a/built"
prep "$work/b/x/built"; refused "dest above the built"  "$work/b/x/built" "$work/b"
prep "$work/c/built";   refused "dest inside the built" "$work/c/built"   "$work/c/built/sub"
# rm -rf removes a link, not what it points at, so a --dest link to the built folder is replaced.
prep "$work/d/built"; ln -s "$work/d/built" "$work/d/link"; stage "$work/d/built" "$work/d/link"; rc=$?
if [ $rc -eq 0 ] && [ ! -L "$work/d/link" ] && [ -f "$work/d/link/marker" ] && [ -f "$work/d/built/marker" ]; then echo "PASS link replaced, built kept"
else echo "FAIL link replaced, built kept (rc=$rc)"; fail=1; fi
prep "$work/f/real/built"; ln -s "$work/f/real" "$work/f/alias"
                        refused "dest above through a link" "$work/f/real/built" "$work/f/alias/."
prep "$work/e/built"; stage "$work/e/built" "$work/e/stage/mastra-agent"; rc=$?
if [ $rc -eq 0 ] && [ -f "$work/e/stage/mastra-agent/marker" ] && [ -f "$work/e/built/marker" ]; then echo "PASS separate folders"
else echo "FAIL separate folders (rc=$rc)"; cat "$work/err"; fail=1; fi
echo "RESULT fail=$fail"
exit $fail
