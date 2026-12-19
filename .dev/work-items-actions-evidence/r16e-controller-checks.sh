#!/usr/bin/env bash
# Run from the actions checkout, serially, on a clean and explicit commit.
set -euo pipefail
e="$(cd "$(dirname "$0")" && pwd -P)"
sha="${1:?full revision required}"
test "$PWD" = "$(realpath "$e/../../intcad-client-work-items-actions")"
export CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4
args=(--manifest-path desktop/Cargo.toml --locked --offline)
prefix="$e/r16e-final-${sha:0:7}"
clean() {
  [[ $(git rev-parse HEAD) == "$sha" && -z $(git status --porcelain) ]] &&
    [[ $(git branch --show-current) == feat/work-items-desktop-actions ]]
}
clean
git merge-base --is-ancestor 2b9bee80500593a01f78dfa9c6fc39d2d3819da2 "$sha"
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
  grep -E '^(test result:|test .* FAILED$|FAILED_RUNS=|HASH_AUDIT=|Ran [0-9]+ tests|error:)' "$log" | tail -10 || :
  if [[ $name == solidcraft && $rc == 101 ]]; then
    # Preserve the nonzero result; identify any extra failures against the last reviewed base.
    if ! diff -u <(grep -E '^test .* FAILED$' "$e/r16c-fix1b-final-solidcraft.log" | sort) \
                 <(grep -E '^test .* FAILED$' "$log" | sort); then
      errors=1
    fi
  elif [[ $rc != 0 ]]; then
    errors=1
  fi
}
check project cargo test "${args[@]}" -p intcad-project
check project-support cargo test "${args[@]}" -p intcad-project --features test-support
check host cargo test "${args[@]}" -p solidcraft --bin intcad -- \
  tickets_ new_project_ record_ contribution_ requirement_ prefs_ \
  assistant_web::goal_tests assistant_web::work_items_record_tests assistant_web::work_items_read_tests
check mcp cargo test "${args[@]}" -p solidcraft-mcp --test ticket_write_hold
check locale cargo test "${args[@]}" -p solidcraft-ui-egui --test locale_ids --test web_text_order
check clippy cargo clippy "${args[@]}" -p intcad-project --tests -- -D warnings
check desktop-cli cargo check "${args[@]}" -p solidcraft -p solidcraft-cli
check wasm cargo check "${args[@]}" -p solidcraft-ui-egui --target wasm32-unknown-unknown
check solidcraft cargo test "${args[@]}" -p solidcraft
check bundle node desktop/packages/assistant-web/tools/build.mjs --check --mastra "$e/../work-items-tickets-evidence/mastra"
check browser "$e/run-browser.sh" "$PWD"
[[ $(grep -Ec '^EXIT .* run[123]=0$' "$prefix-browser.log") == 18 ]] || errors=1
check attribution python3 tests/test_product_attribution.py
check provenance python3 "$e/r16c-fix1b-hash-audit.py"
check diff git diff --check 0996a1b..HEAD
check holds git diff --exit-code 2b9bee8..HEAD -- desktop/crates/mcp/src/document_guard.rs desktop/crates/ui-egui/src/prefs.rs
echo "ADDITIONAL_FAILURES=$errors"
exit "$errors"
