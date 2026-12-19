# Work Item definitions — Tickets verification

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items`. Evidence and replacement headless fixture are intentionally outside the Git worktree.

- Restored Mastra checkout: `mastra/`, exact pin `aa406eaae60717422a1dba07da5b97fb26a0b998`, frozen pnpm 11.21.0 install for `@mastra/playground-ui...`.
- `browser-red.log`: original built page timed out waiting for the empty-list New Work Item action.
- `browser-green.log`: replacement fixture passed; exercises account capability, keyboard focus, exclusive-access warning, exact create/edit draft IPC, request/operation matching, stale refresh and explicit pin adoption, unresolved and resolved uncertainty, no-op, refusal/retry, different selection, stale activation, and admission error.
- `bundle-write.log` and `bundle-check.log`: passed against the restored pin. Six outputs, 225 Mastra sources, 136 npm packages, none from `ee/`.
- `desktop-and-cli-check.log`: `cargo check --locked --target x86_64-unknown-linux-gnu -p solidcraft -p solidcraft-cli --bin intcad --bin intcad-cli` passed on Rust 1.99.1, `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target`, `CARGO_BUILD_JOBS=1`.
- `git diff --check` and `python3 -B desktop/tools/verify_vendor_notices.py --check` passed.
- Supplemental `tsc` failed on pre-existing `App.tsx` errors and unresolved Mastra `@mastra/core/signals` declarations, reproduced on `HEAD` (`tsc-baseline.log`). No Tickets diagnostics in `tsc.log`.

To rerun the headless browser check, supply `CHROMIUM` (the local Nix `chrome-headless-shell` executable) and pass the absolute path to `desktop/packages/assistant-web/dist` to `node browser/check-panel.mjs`.

## Scoped form review follow-up

- `form-review-incremental.diff` is relative to `/home/hyjing/Code/intgral` and includes the new frontend source, regenerated bundle, and local fixture. `git apply --check --reverse` verified it against the resulting files.
- `form-review-browser-red.log` (exit 1): five expected failures on the preceding bundle: missing keyboard Copy draft after receipt timeout; missing externally updated description in version review; missing separate recovery guidance and diagnostics for admission, refusal, and native uncertainty.
- `form-review-browser-green.log` (exit 0): both suites passed on the new bundle. The clock-driven no-receipt case asserts exact whitespace and line breaks through keyboard Copy draft IPC, refresh without replay, retained text, and disabled cancel/submit. The stale-edit case asserts that the externally changed description and title accompany the exact reviewed pin, and the separate resubmit retains the draft.
- `form-review-bundle-write.log`, `form-review-bundle-check.log`, and `form-review-desktop-check.log` passed. Vendor notice and diff checks passed. `form-review-tsc.log` is byte-identical to the earlier out-of-scope diagnostics.

## Delivery history — Tickets task

- Worktree base: `d232f6dfe0558baef569c3c1859aae313f19d2ae`, with Native task and Tickets changes in the working tree. No GUI run, commit, push, or changes to the project crate in this task.
- `history-browser-red.log` (exit 1): initial fixture failed on the old bundle because the history action did not exist in English or Chinese. `history-browser-red-replay.log` reruns the full fixture against `history-before/` (the old bundle), passing the current locale directory as the third argument to `check-panel.mjs`. `history-ack-browser-red.log` caught unlock on a missing IPC acknowledgement. `history-receipt-bytes-browser-red.log` caught the incorrect implication that `present: false` only means a missing file.
- `history-browser-green.log` (exit 0): bundled Tickets with mock native IPC. Covers signed-out entry, exact full-ref/full-tip selection, generation checks, missing acknowledgements, close while the worker remains busy, keyboard and focus, distinct picker/scan states, unverified actor attribution, receipt-byte matching independently of verified undo, and comment/definition/comparison guards.
- `history-bundle-write.log` and `history-bundle-check.log`: `node packages/assistant-web/tools/build.mjs --mastra /home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra --write` and then `--check` from the worktree's `desktop/`, pinned Mastra `aa406eaae60717422a1dba07da5b97fb26a0b998`.
- `history-desktop-check.log`: from the worktree root, `direnv exec . env CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=1 cargo check --manifest-path desktop/Cargo.toml --locked --target x86_64-unknown-linux-gnu -p solidcraft -p solidcraft-cli --bin intcad --bin intcad-cli`.
- `history-diff-and-attribution.log`: `git diff --check`, `python3 -B desktop/tools/verify_vendor_notices.py --check`, and SHA-256 of the six bundle outputs. Supplemental `history-tsc.log` has the same 14 diagnostic locations/codes as the earlier baseline, none in `tickets/` or `host.ts`.

### P2 follow-up: comment queued during delayed comparison open

- `history-late-comparison-project.diff` is the exact project-crate increment (panel and real-Git test only), verified with `git apply --reverse --check`.
- `history-late-comparison-project-red.log` (exit 101) reproduced a `null` receipt, and `history-late-comparison-published-close-red.log` (exit 101) reproduced discarding the receipt during the automatic refresh on published close. Both use the focused test `panel_comment_queued_behind_comparison_gets_a_correlated_refusal_without_writing` in `work_items_commands`.
- `history-late-comparison-browser-red.log` (exit 1) runs `browser/check-panel.mjs` with `WORK_ITEMS_DROP_COMPARISON_COMMENT_RECEIPT=1` to reproduce the legacy native IPC silence and stuck Refresh. `history-late-comparison-browser-green.log` (exit 0) runs the same browser fixture with its native refusal enabled: after the late acknowledgement and refusal during comparison, closing leaves Refresh and back enabled and preserves the exact draft without replay.
- `history-late-comparison-project-green.log`: `cargo test --manifest-path desktop/Cargo.toml --locked --target x86_64-unknown-linux-gnu -p intcad-project` under `direnv exec .` with `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target` and `CARGO_BUILD_JOBS=1`; 154 passed, 7 ignored. The same desktop/CLI check above passed in `history-late-comparison-desktop-check.log`. `git diff --check` passed.
- No tracked frontend source changes for this follow-up; the bundle was not rebuilt, and `assistant.js` still hashes to `71db9a7947340adcf55344823cf07ce3b365c0510ab6b75edd8fd2b0a764fe9d`.

### Final review: WebView restart acknowledgement and candidate tree label

- Worktree base `d40262d`. `history-restart-browser-red.log` (exit 1) shows six expected failures on the original bundle/catalog: English and resolved Chinese tree labels, and retained-ack collisions in definition Refresh, history picker, history scan, and comparison. The unchanged original bundle is preserved in `history-restart-before/`.
- `history-restart-browser-green.log` (exit 0): `browser/check-panel.mjs` against the rebuilt bundle. The fixture reloads the real page to reset the JS ask counter, supplies a retained native answer with that same ask number, and then includes both the old and new answers in the same packet. It covers immediate picker-ready/scan-empty replies, definition Refresh pin review, and comparison's pending guard in addition to the earlier regressions.
- `history-restart-bundle-write.log` and `history-restart-bundle-check.log`: the same `build.mjs` commands above with exact Mastra pin `aa406eaae60717422a1dba07da5b97fb26a0b998`. `history-restart-diff-check.log` records the scoped diff and six bundle hashes after a successful `git diff --check`. Supplemental `history-restart-tsc.log`: same 14 baseline diagnostics and none in the changed frontend files.
