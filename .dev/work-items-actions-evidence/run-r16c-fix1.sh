#!/usr/bin/env bash
# r16c fix round 1 final checks. Every log starts with the commit and ends with its EXIT status.
set -u
cd /home/hyjing/Code/intgral/intcad-client-work-items-actions
e=/home/hyjing/Code/intgral/.dev/work-items-actions-evidence
t=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence
export CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4
m="--manifest-path desktop/Cargo.toml --locked --offline"
pin() { git rev-parse HEAD; git status --short; }
{ pin; cargo test $m -p intcad-project 2>&1; echo "EXIT=$?"; } >"$e/r16c-fix1-final-project.log" 2>&1
{ pin; cargo test $m -p intcad-project --features test-support 2>&1; echo "EXIT=$?"; } >"$e/r16c-fix1-final-project-support.log" 2>&1
{ pin; cargo test $m -p solidcraft --bin intcad -- tickets_ new_project_ record_ contribution_ requirement_ prefs_ a_real_file a_publication_keeps a_deferred_delivery a_failed_checkout a_publication_completes an_uncertain_publication a_disconnected_publication a_save_waits_for_the_queued the_always_run_path a_direct_file_tree 2>&1; echo "EXIT=$?"; } >"$e/r16c-fix1-final-host.log" 2>&1
{ pin; cargo test $m -p solidcraft-mcp --test ticket_write_hold 2>&1; echo "EXIT=$?"; } >"$e/r16c-fix1-final-mcp.log" 2>&1
{ pin; cargo test $m -p solidcraft-ui-egui --test locale_ids --test web_text_order 2>&1; echo "EXIT=$?"; } >"$e/r16c-fix1-final-locale.log" 2>&1
{ pin; cargo clippy $m -p intcad-project --tests -- -D warnings 2>&1; echo "EXIT=$?"; } >"$e/r16c-fix1-final-clippy.log" 2>&1
{ pin; cargo check $m -p solidcraft -p solidcraft-cli 2>&1; echo "EXIT=$?"; } >"$e/r16c-fix1-final-desktop-cli.log" 2>&1
{ pin; cargo check $m -p solidcraft-ui-egui --target wasm32-unknown-unknown 2>&1; echo "EXIT=$?"; } >"$e/r16c-fix1-final-wasm.log" 2>&1
{ pin; cargo test $m -p solidcraft 2>&1; echo "EXIT=$?"; } >"$e/r16c-fix1-final-solidcraft.log" 2>&1
{ pin; "$e/run-browser.sh" "$PWD" 2>&1; echo "EXIT=$?"; } >"$e/r16c-fix1-final-browser.log" 2>&1
{ pin; node desktop/packages/assistant-web/tools/build.mjs --check --mastra "$t/mastra" 2>&1; build=$?; git diff --check 2aebc4f..HEAD; diff=$?; echo "DIFFCHECK=$diff"; [ "$build" -eq 0 ] && [ "$diff" -eq 0 ] && echo "EXIT=0" || echo "EXIT=1"; } >"$e/r16c-fix1-final-hygiene.log" 2>&1
for f in project project-support host mcp locale clippy desktop-cli wasm solidcraft browser hygiene; do
  echo "$f: $(grep -E '^(EXIT|DIFFCHECK)=' "$e/r16c-fix1-final-$f.log" | sort | uniq -c | tr -s ' ' | tr '\n' ';')"
done
grep -E '^test .* FAILED$' "$e/r16c-fix1-final-project.log" "$e/r16c-fix1-final-project-support.log" "$e/r16c-fix1-final-solidcraft.log" || true
