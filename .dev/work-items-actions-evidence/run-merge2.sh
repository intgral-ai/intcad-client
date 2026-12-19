#!/usr/bin/env bash
# Full checks at the merge of the second T8 round into the desktop actions branch.
set -u
cd /home/hyjing/Code/intgral/intcad-client-work-items-actions
e=/home/hyjing/Code/intgral/.dev/work-items-actions-evidence
t=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence
export CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4
export CHROMIUM=/nix/store/3q2whqdxzr01w80alw7j0w67i8lxaqcv-playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell
m="--manifest-path desktop/Cargo.toml --locked --offline"
pin() { git rev-parse HEAD; git status --short; }
{ pin; cargo clippy $m -p intcad-project --tests -- -D warnings 2>&1; echo "EXIT=$?"; } >"$e/merge2-clippy.log" 2>&1
{ pin; cargo check $m -p solidcraft -p solidcraft-cli 2>&1; echo "EXIT=$?"; } >"$e/merge2-desktop-cli.log" 2>&1
{ pin; cargo test $m -p intcad-project 2>&1; echo "EXIT=$?"; } >"$e/merge2-project.log" 2>&1
{ pin; cargo test $m -p solidcraft --bin intcad -- tickets_ new_project_ record_ contribution_ requirement_ prefs_ delivery_ goal_ 2>&1; echo "EXIT=$?"; } >"$e/merge2-host.log" 2>&1
{ pin; cargo test $m -p solidcraft-mcp --test ticket_write_hold 2>&1; echo "EXIT=$?"; } >"$e/merge2-mcp.log" 2>&1
{ pin; cargo test $m -p solidcraft-ui-egui --test locale_ids --test web_text_order 2>&1; echo "EXIT=$?"; } >"$e/merge2-locale.log" 2>&1
{ pin; cargo test $m -p solidcraft 2>&1; echo "EXIT=$?"; } >"$e/merge2-desktop-full.log" 2>&1
{ pin; for r in 1 2 3; do for f in "$e"/browser/check-{panel,record,checkout,contribution,requirement}.mjs "$t/browser/check-panel.mjs"; do echo "== round $r $f"; timeout 300 node "$f" "$PWD/desktop/packages/assistant-web/dist"; echo "EXIT=$?"; done; done; } >"$e/merge2-browser.log" 2>&1
{ pin; node desktop/packages/assistant-web/tools/build.mjs --check --mastra "$t/mastra" 2>&1; echo "EXIT=$?"; python3 -B tests/test_product_attribution.py 2>&1 | tail -1; echo "EXIT=$?"; python3 -I /tmp/claude-1000/-home-hyjing-Code-intgral/bfb3ae38-23c7-4474-ace5-b6177e9eb47e/scratchpad/sources_stale.py "$PWD" HEAD; git diff --check dfc5b4c..HEAD; echo "DIFFCHECK=$?"; } >"$e/merge2-hygiene.log" 2>&1
for f in clippy desktop-cli project host mcp locale desktop-full browser hygiene; do
  echo "$f: $(grep -E '^(EXIT|DIFFCHECK)=' "$e/merge2-$f.log" | sort | uniq -c | tr -s ' ' | tr '\n' ';')"
done
grep -E '^test .* FAILED$' "$e/merge2-project.log" "$e/merge2-host.log" "$e/merge2-desktop-full.log" || true
