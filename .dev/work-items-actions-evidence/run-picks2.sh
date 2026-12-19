#!/usr/bin/env bash
# Full checks after cherry-picking T2 rounds 5-7 onto the cleaned-up branch.
set -u
cd /home/hyjing/Code/intgral/intcad-client-work-items-actions
e=/home/hyjing/Code/intgral/.dev/work-items-actions-evidence
export CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4
m="--manifest-path desktop/Cargo.toml --locked --offline"
head() { git rev-parse HEAD; git status --short; }
{ head; cargo test $m -p intcad-project 2>&1; echo "EXIT=$?"; } >"$e/picks2-project.log" 2>&1
{ head; cargo test $m -p solidcraft --bin intcad -- tickets_ new_project_ record_ contribution_ requirement_ prefs_ 2>&1; echo "EXIT=$?"; } >"$e/picks2-host.log" 2>&1
{ head; cargo test $m -p solidcraft-mcp --test ticket_write_hold 2>&1; echo "EXIT=$?"; } >"$e/picks2-mcp.log" 2>&1
{ head; cargo clippy $m -p intcad-project --tests -- -D warnings 2>&1; echo "EXIT=$?"; } >"$e/picks2-clippy.log" 2>&1
{ head; cargo check $m -p solidcraft -p solidcraft-cli 2>&1; echo "EXIT=$?"; } >"$e/picks2-desktop-cli.log" 2>&1
{ head; node desktop/packages/assistant-web/tools/build.mjs --check --mastra /home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra 2>&1; echo "EXIT=$?"; git diff --check d14de7c..HEAD; echo "DIFFCHECK=$?"; } >"$e/picks2-hygiene.log" 2>&1
for f in project host mcp clippy desktop-cli hygiene; do echo "$f: $(grep -E '^EXIT=' "$e/picks2-$f.log" | tr '\n' ' ')"; done
