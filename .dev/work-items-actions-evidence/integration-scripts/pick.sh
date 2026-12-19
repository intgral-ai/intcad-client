#!/usr/bin/env bash
# Cherry-pick a list of commits (argv) in order. Generated files (SOURCES.tsv, the page bundle,
# inventory.json) take "ours" and are regenerated afterwards; a conflict that rerere has already
# resolved (no markers left) is accepted; anything else stops with the conflicted files listed.
set -u
generated() { case "$1" in desktop/SOURCES.tsv|desktop/packages/assistant-web/dist/*|desktop/packages/assistant-web/inventory.json) return 0;; esac; return 1; }
for c in "$@"; do
  s=$(git log -1 --format=%s "$c" | cut -c1-58)
  if git cherry-pick -x "$c" >/dev/null 2>&1; then echo "picked ${c:0:8} $s"; continue; fi
  open=""
  for f in $(git diff --name-only --diff-filter=U); do
    if generated "$f"; then git checkout --ours -- "$f" 2>/dev/null || git rm -q --cached "$f" 2>/dev/null; git add -- "$f" 2>/dev/null
    elif ! grep -q '^<<<<<<< ' "$f"; then git add -- "$f"; echo "   rerere resolved $f"
    else open="$open $f"; fi
  done
  if [ -n "$open" ]; then
    echo "CONFLICT at ${c:0:8} $s"
    for f in $open; do echo "   $(grep -c '^<<<<<<< ' "$f") hunks in $f"; done
    exit 1
  fi
  if git diff --cached --quiet; then git cherry-pick --skip >/dev/null 2>&1; echo "skipped ${c:0:8} (nothing but generated files) $s"
  else GIT_EDITOR=true git cherry-pick --continue >/dev/null 2>&1 && echo "picked ${c:0:8} (resolved) $s" || { echo "CONTINUE FAILED at ${c:0:8}"; exit 1; }; fi
done
echo ALL_PICKED
