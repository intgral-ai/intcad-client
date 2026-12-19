#!/usr/bin/env bash
# Checks after merging develop (#152, 0c62231) into PR #101's branch. Serial, clean explicit commit.
# Each log: full tested SHA first, the command, its output, EXIT=<n> last.
set -euo pipefail
sha="${1:?full revision required}"
cd /home/hyjing/Code/intgral/intcad-client-work-items
e=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence
export CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4
export CHROMIUM=/nix/store/3q2whqdxzr01w80alw7j0w67i8lxaqcv-playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell
args=(--manifest-path desktop/Cargo.toml --locked --offline)
prefix="$e/develop-merge3-${sha:0:7}"
clean() {
  [[ $(git rev-parse HEAD) == "$sha" && -z $(git status --porcelain) ]] &&
    [[ $(git branch --show-current) == feat/work-items-91 ]]
}
clean
git merge-base --is-ancestor 0c62231b0cfdf8442292baa37df50bf4f1a615cd "$sha"
git merge-base --is-ancestor 0996a1b24a2397c0518fa7f2b1bb167165338f2e "$sha"
errors=0
check() {
  local log="$prefix-$1.log" name=$1 rc=0
  shift
  clean
  test ! -e "$log"
  {
    echo "$sha"
    printf '%q ' "$@"; echo
    "$@" || rc=$?
    echo "EXIT=$rc"
  } >"$log" 2>&1
  clean
  echo "$name EXIT=$rc"
  grep -E '^(test result:|test .* FAILED$|PASS|Ran [0-9]+ tests|INVENTORY|error(\[|:))' "$log" | tail -12 || :
  if [[ $name == solidcraft && $rc == 101 ]]; then
    if ! diff -u <(grep -E '^test .* FAILED$' "$e/develop-merge2-desktop-full.log" | sort) \
                 <(grep -E '^test .* FAILED$' "$log" | sort); then
      errors=1
    fi
  elif [[ $rc != 0 ]]; then
    errors=1
  fi
}
inventory() {
  python3 - <<'PY'
import hashlib, pathlib, sys
d = pathlib.Path('desktop'); stale = []; n = 0
for line in (d / 'SOURCES.tsv').read_text().splitlines()[1:]:
    if not line.strip():
        continue
    c = line.split('\t')
    assert len(c) == 5, line[:80]
    f = d / c[0]
    if f.is_file():
        n += 1
        if hashlib.sha256(f.read_bytes()).hexdigest() != c[2]:
            stale.append(c[0])
print(f"INVENTORY checked={n} stale={len(stale)} {stale}")
sys.exit(1 if stale else 0)
PY
}
browser() {
  local rc=0
  for r in 1 2 3; do
    echo "== round $r"
    node "$e/browser/check-panel.mjs" "$PWD/desktop/packages/assistant-web/dist" || rc=1
  done
  return "$rc"
}
check attribution python3 -B tests/test_product_attribution.py
check scripts python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'
check inventory inventory
check diff git diff --check 0996a1b..HEAD
check desktop-cli cargo check "${args[@]}" -p solidcraft -p solidcraft-cli
check wasm cargo check "${args[@]}" -p solidcraft-ui-egui --target wasm32-unknown-unknown
check ui-tests cargo test "${args[@]}" -p solidcraft-ui-egui --test locale_ids --test web_text_order --test account_entry --test notice_words --test dfm_review
check account-native cargo test "${args[@]}" -p solidcraft-account-native
check project cargo test "${args[@]}" -p intcad-project
check clippy cargo clippy "${args[@]}" -p intcad-project --tests -- -D warnings
check mcp cargo test "${args[@]}" -p solidcraft-mcp --test ticket_write_hold
check solidcraft cargo test "${args[@]}" -p solidcraft
check bundle node desktop/packages/assistant-web/tools/build.mjs --check --mastra "$e/mastra"
check browser browser
check holds git diff --exit-code 0996a1b..HEAD -- desktop/crates/mcp/src/document_guard.rs
echo "ADDITIONAL_FAILURES=$errors"
exit "$errors"
