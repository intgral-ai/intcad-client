#!/usr/bin/env bash
# Checks after merging #101 (with develop #152) into the actions branch. Serial, clean explicit commit.
set -euo pipefail
e="$(cd "$(dirname "$0")" && pwd -P)"
sha="${1:?full revision required}"
test "$PWD" = "$(realpath "$e/../../intcad-client-work-items-actions")"
export CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4
args=(--manifest-path desktop/Cargo.toml --locked --offline)
prefix="$e/sync-final-${sha:0:7}"
clean() {
  [[ $(git rev-parse HEAD) == "$sha" && -z $(git status --porcelain) ]] &&
    { [[ $(git branch --show-current) == feat/work-items-desktop-actions ]] ||
      [[ ${WI_TRIAL_DETACHED:-} == 1 && -z $(git branch --show-current) ]]; }
}
clean
git merge-base --is-ancestor 76ad7a912df28d42ea032ca170ccb263d8e332c0 "$sha"
# Since 2026-12-13 the #101 head carries develop c85706d; check it once present.
if git cat-file -e da21c3d6ec48fa7df0d5f8b4957cf386e3d18236^{commit} 2>/dev/null && [[ ${WI_REQUIRE_DEVELOP_SYNC:-} == 1 ]]; then git merge-base --is-ancestor da21c3d6ec48fa7df0d5f8b4957cf386e3d18236 "$sha"; fi
git merge-base --is-ancestor 1addb27c9c614af90f57b5afd3d2cdfdaee6ed83 "$sha"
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
  grep -E '^(test result:|test .* FAILED$|FAILED_RUNS=|INVENTORY|Ran [0-9]+ tests|error:)' "$log" | tail -10 || :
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
  tickets_ new_project_ record_ contribution_ requirement_ prefs_ assistant_ticket_writes \
  assistant_web::goal_tests assistant_web::work_items_record_tests assistant_web::work_items_read_tests
check mcp cargo test "${args[@]}" -p solidcraft-mcp --test ticket_write_hold
check ui-tests cargo test "${args[@]}" -p solidcraft-ui-egui --test locale_ids --test web_text_order --test account_entry --test notice_words --test dfm_review --test work_items_recovery_guard --test billing_log
check account-native cargo test "${args[@]}" -p solidcraft-account-native
check clippy cargo clippy "${args[@]}" -p intcad-project --tests -- -D warnings
check desktop-cli cargo check "${args[@]}" -p solidcraft -p solidcraft-cli
check wasm cargo check "${args[@]}" -p solidcraft-ui-egui --target wasm32-unknown-unknown
check solidcraft cargo test "${args[@]}" -p solidcraft
check bundle node desktop/packages/assistant-web/tools/build.mjs --check --mastra "$e/../work-items-tickets-evidence/mastra"
check browser "$e/run-browser.sh" "$PWD"
[[ $(grep -Ec '^EXIT .* run[123]=0$' "$prefix-browser.log") == 18 ]] || errors=1
check attribution python3 tests/test_product_attribution.py
check scripts python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'
check inventory python3 "$e/inventory-audit.py" "$PWD"
check diff git diff --check 0996a1b..HEAD
# Tripwire: the MCP write hold and the Tickets preference default change only through a
# reviewed task. Baseline a3130d1a = the security-reviewed sign-in guard (R22: hold driven by the
# shared classification) on top of the owner-approved "Tickets shown by default" port (#176).
# Before 2026-12-13 the baseline was 2b9bee8 (Tickets off by default, hand-kept hold list).
# Re-baselined to 5e9c2197 after R24's reviewed comment-only correction in prefs.rs
# (which builds could have stored `part_tickets: false`); document_guard.rs unchanged since a3130d1a.
check holds git diff --exit-code 5e9c2197..HEAD -- desktop/crates/mcp/src/document_guard.rs desktop/crates/ui-egui/src/prefs.rs
echo "ADDITIONAL_FAILURES=$errors"
exit "$errors"
