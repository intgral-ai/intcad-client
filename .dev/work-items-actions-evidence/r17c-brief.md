# R17c — New Project: keep raw baseline errors behind Technical details (#170)

Part of PR #145's pre-merge fixes. Runs **in parallel** with another writer who owns
`intcad-client-work-items-actions`; you must never touch that checkout.

- Your checkout: `/home/hyjing/Code/intgral/intcad-client-wi-r17c`, branch
  `feat/work-items-r17c`, created at clean `0ade012a833e78298f1f65d7f713c9fc0455d0e5`.
  Local commits only. No push, merge, rebase onto other branches, CI, GUI, subagents,
  other worktrees. Read the repo `AGENTS.md`.
- Your commits will later be cherry-picked onto the main feature branch, so keep them
  few, self-contained and limited to the files below. Do **not** touch
  `crates/ui-egui/src/tickets.rs`, `crates/ui-egui/src/tickets/`,
  `crates/project/src/work_items/{action,git,panel,store}.rs`,
  `apps/solidcraft/src/assistant_web/{goal_tests,work_items_record_tests}.rs`,
  `packages/assistant-web/` or any locale overlay other than
  `assets/locales/pending/work-items-project.json` — the other writer is changing those.
  If the fix truly needs one of them, stop and report instead.

## Requirement (issue #170, verbatim)

The native project setup dialog is separate from the Tickets web view in #162. In the #145 code path, desktop/crates/ui-egui/src/new_project_baseline.rs retains the preview error string and the confirmation error's details, then renders them directly as baseline_error and baseline_confirm_error. This is a source finding, not a new window run.

Show a localized explanation and a feasible next step for preview and confirmation failures. Put raw diagnostics behind a collapsed, copyable Technical details control. Preserve the chosen folder, identity inputs and correct retry behavior. If a write may have happened, offer a readback rather than assuming nothing changed.

Check missing Git, missing identity and an interrupted confirmation in English and Chinese on Linux and Windows. Related: #116, #162 and #145.

## Scope and anchors (paths relative to `desktop/`, lines at `0ade012`)

- `crates/ui-egui/src/new_project_baseline.rs:89-92` (preview failure keeps
  `error.to_string()`), `:291-293` (confirm failure keeps `error.details()`),
  `:316-330` (both rendered directly as `baseline_error` / `baseline_confirm_error`).
  `confirm()` at `:146-223` already returns typed `intcad_project::work_items::PageError`
  (`summary`, `next`, `action`, `details`); the preview path has a
  `StoreError` — map it with the existing read mapping (`PageError::of_store_read`), not
  by parsing text. Keep write-uncertain classification for failures after
  `apply_init_with_identity` (the final `branch`/`resolve` reads at `:220-221` are reads
  **after an applied write**: say what is known and offer to check again; never say
  nothing changed).
- Visible text: the typed summary and next step, localized through the existing
  i18n/`PageError` wording (look at how `crates/project/src/work_items/situation.rs`
  words summaries and how other native surfaces display a `PageError`; reuse that, do
  not invent a second wording table and do not edit `situation.rs` wording — a later
  round sweeps vocabulary). New EN/ZH keys, if any are needed for the dialog's own
  controls ("Technical details", "Copy"), go only into
  `assets/locales/pending/work-items-project.json`; first look for existing keys with
  that meaning (`git grep -n -i 'technical' -- desktop/assets/locales/pending`).
- Details: original technical text collapsed by default, expandable and copyable by
  keyboard and pointer, selectable, never in the collapsed dialog's visible text,
  tooltips or accessible labels.
- Preserve: typed identity inputs and chosen folder after a failure; Create disabled
  when there is no baseline plan; the existing "version history not set up" state;
  identity-only behaviour; the failure visible (scrolled into view) at 1024×720; the
  `work_items_setup_changed` hand-off at `:299`. No new UI entry point, permission
  prompt or automatic retry.
- Missing Git (`git_missing`) keeps its dedicated guidance; its raw probe text also
  goes behind details.

## Tests first

`apps/solidcraft/src/assistant_web/new_project_tests.rs` (existing native preview and
failed-confirm tests around `:359` and `:397` at this base; keep them, strengthen them).
Tests-only commit, then show behavioral RED on the unmodified product:

1. Preview failure with a real failing probe (existing fixture style): visible dialog
   text contains the localized summary and next step and **not** the raw reason; the
   raw reason is in the collapsed details; expanding shows it; Copy puts exactly it on
   the clipboard path the app uses.
2. Failed confirm (identity write failure; init failure; failure of the read after an
   applied init): same assertions; inputs and folder preserved; for the after-write
   case the text does not claim nothing changed and offers the check-again path; a
   second confirm after fixing the cause succeeds once (no duplicate baseline).
3. Missing Git: guidance visible, raw probe text only in details.
4. EN and ZH for 1–3. Layout at 1024×720: failure and the details control reachable,
   Create/Cancel still on screen (use the existing layout test pattern, e.g. the
   `baseline_dialog_at_1024x720`-style assertions if present; otherwise the egui
   harness the file already uses).
Do not delete the existing source-diagnostics assertions: move them to assert on the
details content.

## Process

Bash. **Use `export CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`**
(a different target from the other writer's). That directory was last used by another
checkout: every log you keep must show `Compiling … (/home/hyjing/Code/intgral/intcad-client-wi-r17c/…)`
lines for the crates under test, and the number of tests run must match the tests in
your sources; a "Finished" with no compile of your checkout is not evidence — touch
nothing, rerun with `cargo test … --no-run` first and investigate if it does not
rebuild. Cargo: `--manifest-path desktop/Cargo.toml --locked --offline`, no native
`--target`. Logs `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17-c-*.log`:
full tested clean SHA on line 1, the command, output, real `EXIT=<n>` last; RED on the
tests-only commit must be behavioral, not a compile error.

After the fix run: all `new_project_` host tests (`-p solidcraft --bin intcad new_project_`),
`-p solidcraft-ui-egui --test locale_ids --test web_text_order`, wasm check
(`cargo check … -p solidcraft-ui-egui --target wasm32-unknown-unknown`), clippy
`-p intcad-project --tests -- -D warnings` only if you changed that crate.
Update the working hash (column 3) of every changed indexed file in
`desktop/SOURCES.tsv`; a changed imported file's disposition is `derived`; verify with
`python3 /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/inventory-audit.py "$PWD"`
(`stale=0 verbatim_changed=0`) and `python3 tests/test_product_attribution.py`;
`git diff --check 0ade012..HEAD`.

Write `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17c-report.md`:
commits, files, what the dialog shows before/after for each failure in EN and ZH (as
asserted text, not screenshots), commands and results, what was real vs injected,
gaps (no Windows run, no real window). Clean committed handoff. Return status,
commits, one-line test summary, concerns. If blocked, report the precise point rather
than weakening a test.
