#!/usr/bin/env bash
# Checks after merging develop (#143) into PR #101's branch.
set -u
cd /home/hyjing/Code/intgral/intcad-client-work-items
e=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence
export CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4
export CHROMIUM=/nix/store/3q2whqdxzr01w80alw7j0w67i8lxaqcv-playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell
m="--manifest-path desktop/Cargo.toml --locked --offline"
pin() { git rev-parse HEAD; git status --short; }
{ pin; python3 -B tests/test_product_attribution.py 2>&1; echo "EXIT=$?"; python3 -B -m unittest discover -s .github/scripts -p 'test_*.py' 2>&1 | tail -3; echo "EXIT=$?"; } >"$e/develop-merge2-l1.log" 2>&1
{ pin; cargo test $m -p solidcraft-ui-egui --test locale_ids --test web_text_order 2>&1; echo "EXIT=$?"; } >"$e/develop-merge2-locale.log" 2>&1
{ pin; cargo test $m -p intcad-project 2>&1; echo "EXIT=$?"; } >"$e/develop-merge2-project.log" 2>&1
{ pin; cargo test $m -p solidcraft-mcp --test ticket_write_hold 2>&1; echo "EXIT=$?"; } >"$e/develop-merge2-mcp.log" 2>&1
{ pin; cargo test $m -p solidcraft 2>&1; echo "EXIT=$?"; } >"$e/develop-merge2-desktop-full.log" 2>&1
{ pin; cargo check $m -p solidcraft -p solidcraft-cli 2>&1; echo "EXIT=$?"; } >"$e/develop-merge2-desktop-cli.log" 2>&1
{ pin; for r in 1 2 3; do echo "== round $r"; node "$e/browser/check-panel.mjs" "$PWD/desktop/packages/assistant-web/dist"; echo "EXIT=$?"; done; } >"$e/develop-merge2-browser.log" 2>&1
{ pin; node desktop/packages/assistant-web/tools/build.mjs --check --mastra "$e/mastra" 2>&1; echo "EXIT=$?"; git diff --check 5cfda08..HEAD; echo "DIFFCHECK=$?"; } >"$e/develop-merge2-hygiene.log" 2>&1
for f in l1 locale project mcp desktop-full desktop-cli browser hygiene; do echo "$f: $(grep -E '^(EXIT|DIFFCHECK)=' "$e/develop-merge2-$f.log" | tr '\n' ' ')"; done
grep -E '^test .* FAILED$' "$e/develop-merge2-desktop-full.log" || true
