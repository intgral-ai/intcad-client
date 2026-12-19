#!/usr/bin/env bash
# Controller verification suite for one committed head of the agent-first branch (no edits).
set -u
cd /home/hyjing/Code/intgral/.worktrees/client-154-agent-first || exit 1
export CARGO_BUILD_JOBS=6
command -v build-env >/dev/null || { echo 'Run with direnv exec .' >&2; exit 1; }
export CHROMIUM=/home/hyjing/Code/intgral/.dev/gcroots/playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell
M=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra
args=(--manifest-path desktop/Cargo.toml --locked --offline)
git rev-parse HEAD
echo "dirty=$(git status --porcelain | wc -l)"
step() { local name=$1; shift; echo "=== $name"; "$@"; local rc=$?; echo "STEP $name rc=$rc"; }
step project build-env cargo test "${args[@]}" -p intcad-project
step project-ts build-env cargo test "${args[@]}" -p intcad-project --features test-support
step clippy build-env cargo clippy "${args[@]}" -p intcad-project --tests -- -D warnings
step clippy-ts build-env cargo clippy "${args[@]}" -p intcad-project --features test-support --tests -- -D warnings
step plain-check build-env cargo check "${args[@]}" -p solidcraft -p solidcraft-cli
step wasm-check build-env cargo check "${args[@]}" -p solidcraft-ui-egui --target wasm32-unknown-unknown
step ui-window-work build-env cargo test "${args[@]}" -p solidcraft-ui-egui --features test-support --test window_work --test locale_ids --test web_text_order
step mcp build-env cargo test "${args[@]}" -p solidcraft-mcp
step whole-host build-env cargo test "${args[@]}" -p solidcraft --bin intcad
step bundle node desktop/packages/assistant-web/tools/build.mjs --check --mastra "$M"
step attribution python3 -B tests/test_product_attribution.py
step browser bash desktop/packages/assistant-web/tools/work-items-browser/run-browser.sh "$PWD"
echo "dirty_after=$(git status --porcelain | wc -l)"
echo EXIT=0
