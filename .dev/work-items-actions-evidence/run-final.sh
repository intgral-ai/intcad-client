#!/usr/bin/env bash
# Final candidate checks for PR #145 at the current commit. Every log starts with the commit.
set -u
cd /home/hyjing/Code/intgral/intcad-client-work-items-actions
e=/home/hyjing/Code/intgral/.dev/work-items-actions-evidence
t=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence
export CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4
export CHROMIUM=/nix/store/3q2whqdxzr01w80alw7j0w67i8lxaqcv-playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell
m="--manifest-path desktop/Cargo.toml --locked --offline"
pin() { git rev-parse HEAD; git status --short; }
{ pin; for r in 1 2 3; do echo "== project full run $r"; cargo test $m -p intcad-project 2>&1; echo "EXIT=$?"; done; } >"$e/final-project.log" 2>&1
{ pin; cargo test $m -p solidcraft --bin intcad -- tickets_ new_project_ record_ contribution_ requirement_ prefs_ 2>&1; echo "EXIT=$?"; } >"$e/final-host.log" 2>&1
{ pin; cargo test $m -p solidcraft-mcp --test ticket_write_hold 2>&1; echo "EXIT=$?"; } >"$e/final-mcp.log" 2>&1
{ pin; cargo test $m -p solidcraft-ui-egui --test locale_ids --test web_text_order 2>&1; echo "EXIT=$?"; } >"$e/final-locale.log" 2>&1
{ pin; cargo clippy $m -p intcad-project --tests -- -D warnings 2>&1; echo "EXIT=$?"; } >"$e/final-clippy.log" 2>&1
{ pin; cargo check $m -p solidcraft -p solidcraft-cli 2>&1; echo "EXIT=$?"; } >"$e/final-desktop-cli.log" 2>&1
{ pin; cargo test $m -p solidcraft 2>&1; echo "EXIT=$?"; } >"$e/final-desktop-full.log" 2>&1
{ pin; python3 -B tests/test_product_attribution.py 2>&1; echo "EXIT=$?"; python3 -B -m unittest discover -s .github/scripts -p 'test_*.py' 2>&1 | tail -3; echo "EXIT=$?"; } >"$e/final-attribution.log" 2>&1
{ pin; for r in 1 2 3; do for f in "$e"/browser/check-{panel,record,checkout,contribution,requirement}.mjs "$t/browser/check-panel.mjs"; do echo "== round $r $f"; timeout 300 node "$f" "$PWD/desktop/packages/assistant-web/dist"; echo "EXIT=$?"; done; done; } >"$e/final-browser.log" 2>&1
{ pin; node desktop/packages/assistant-web/tools/build.mjs --check --mastra "$t/mastra" 2>&1; echo "EXIT=$?"; git diff --check ffc7baf..HEAD; echo "DIFFCHECK=$?"; } >"$e/final-hygiene.log" 2>&1
for f in project host mcp locale clippy desktop-cli desktop-full attribution browser hygiene; do
  echo "$f: $(grep -E '^(EXIT|DIFFCHECK)=' "$e/final-$f.log" | sort | uniq -c | tr -s ' ' | tr '\n' ';')"
done
grep -E '^test .* FAILED$' "$e/final-project.log" "$e/final-desktop-full.log" || true
