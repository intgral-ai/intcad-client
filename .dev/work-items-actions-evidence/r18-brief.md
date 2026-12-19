# R18 — keep the result of a write visible after the design reloads (#99 cases 10/11)

Queued behind R17a (same files). Use the clean handed-off SHA of
`/home/hyjing/Code/intgral/intcad-client-work-items-actions` named in the dispatch.
Local commits only; no branch switch, other worktrees, subagents, push, merge, CI, GUI,
fixture edits, no `intcad-e2e`. Tickets stays default-off; the generic Assistant/MCP
write hold, bounded worker ownership, recovery holds and the R17a entry point
(`read_again` / `write_finished` / `project_opened|closed`) stay as they are.

## Problem (observed in real Linux and Windows windows, build b06959f)

After the person confirms a delivery into the checked-out branch, an undo of a delivery,
or a one-file restore, the write lands and the open design reloads with the right
geometry, but the window shows no result: the Tickets panel is back on the plain list,
the status line says "Open done", and there is no confirmation, receipt or warning.
3 of 3 on Linux; the same on Windows for undo. The person cannot tell whether it worked.

Root cause (read `result-notice-lost-audit.md` in this folder first — causal chain with
path:line at b06959f): the result lives only in view state that the reload destroys.
`Comparison.delivery` (comparison delivery) and `work_items_goal.reply`
(`Outcome::DeliveryResult`, undo/restore) are cleared when the reload closes and reopens
the tab: `tickets::root()` sees the session path change → `Panel::observe` discards the
comparison and results and bumps the context; `goal::observe` invalidates on
`Live.design` change. `page_state` emits result fields only inside the snapshot branch.
The clearing code is older than this branch; it became visible because undo/restore now
reliably end `Recorded` (which queues the reload). There is no delivery status message at
all. An `Uncertain` result queues no reload today, so its warning usually stays, but a
later design switch drops it and only delivery history still shows the hold.

## Required behaviour

1. A **terminal write notice** owned by the host (not by `Panel.snapshot`, not by
   `goal.reply`), keyed by the write's project root plus what was written (item or
   target, and the operation: delivered / delivery undone / file restored). It records
   the outcome class (`Recorded`, `Uncertain`, `RecordedNeedsRecovery`), who and when, and
   the installed design paths. It is set where the outcome is known — the comparison
   confirm and `apply_publication` — from the same typed results R17a uses for
   `write_finished`.
2. It survives the reload of the open design, a tab switch inside the same project, a
   context/generation bump and a hidden panel. It is shown only while the shown project
   is its project; another project never shows it. A newer write to the same root
   replaces it. A `Recorded` notice goes away when the person dismisses it or starts
   another Work Items action there. An `Uncertain` / needs-recovery notice stays until
   the hold it describes is resolved by recovery or inspection; it is never auto-retried
   and never turns into success by itself.
3. The page shows it above the Work Items list/detail in plain language, with no Git
   terms, identifiers or raw text outside a collapsed, copyable "Technical details":
   what was done, to which design/item (its name or T01-style key), by whom and when;
   for `Recorded` one way to look at the result (the existing delivery history /
   read-only snapshot route) and a dismiss control; for `Uncertain` the truthful "we
   could not verify what changed" wording — never "nothing changed" — and the existing
   check/recover route. Exactly one primary action. New EN/ZH keys only, in a
   `desktop/assets/locales/pending/work-items-*.json` overlay; regenerate the bundle with
   the repo tool (`build.mjs --write`, then `--check`); never hand-edit `dist/`.
4. Sign-out or account switch: the notice's text may remain (it states a fact about the
   project), but any control that would write or recover is re-gated by the existing
   sign-in rules; holds stay.
5. Do not weaken any existing invalidation that protects a review from going stale: a
   review, comparison or pin must still be discarded when the design/project/account
   changes. Only the terminal notice outlives those.
6. Saving during "Recording the confirmed change…": Ctrl+S / Ctrl+Shift+S were refused
   silently in the window. A refused save must say why in plain language (the existing
   owner-wait wording) through the status line or the notice; find why this path showed
   nothing and fix it without loosening the refusal.

## Tests first (tests-only commit, behavioral RED)

Host tests through the real messages and frames (`apps/solidcraft/src/assistant_web/`):
- Real checked-out `main` with `Box.sc` open (not the detached fixture that
  `prepare_delivery`/`delivered_history` use): `delivery_open` → prepare →
  `delivery_confirm`; drive `tickets::tick` + `logic` until the file load is idle and no
  reload is pending; assert the session uid changed (the reload really happened), the
  model bytes are the delivered ones, and the page state still carries the notice with
  the exact commit/receipt and operation. Same for undo and for one-file restore.
- Forced `Uncertain` and `RecordedNeedsRecovery` outcomes (add a test-support hook for
  delivery change mirroring `test_force_next_goal_publication_uncertain`): the notice and
  the hold survive a design switch and a tab close/reopen in the same project; a second
  preview is refused; the wording never claims nothing changed.
- Two projects: A's notice is not in B's page state; back on A it is.
- Dismiss; replacement by a newer write; sign-out keeps text, gates controls.
- Save and Save As during recording: refused with a visible reason; after the recording
  ends a save works.
Browser fixture (only through `../.dev/work-items-actions-evidence/run-browser.sh "$PWD"`;
do not edit the fixtures — if an existing assertion breaks, stop and report it): the
controller will extend the fixture after handoff; provide in the report the exact page
state JSON for each notice variant so the fixture can be written against it.
Page/unit level in the repo: the notice renders for each outcome class in EN and ZH,
details collapsed by default, one primary action.

## Process and handoff

Bash, `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4`, cargo
`--manifest-path desktop/Cargo.toml --locked --offline`, no native `--target`. Logs
`../.dev/work-items-actions-evidence/r18-*.log` (clean SHA first, command, output, real
`EXIT=<n>` last). After the fix: all `goal_tests`, `work_items_record_tests`,
`work_items_read_tests`, project default and `--features test-support`,
`-p solidcraft-ui-egui --test locale_ids --test web_text_order`, wasm check, clippy
`-p intcad-project --tests -D warnings`, bundle `--check`, browser wrapper. Working hashes
of changed indexed files in `desktop/SOURCES.tsv`; inventory audit
(`stale=0 verbatim_changed=0`); attribution; `git diff --check <base>..HEAD`. Report
`../.dev/work-items-actions-evidence/r18-report.md`: design of the notice (state,
lifetime table: event → kept/replaced/cleared), page state JSON per variant, EN/ZH
strings, tests (RED vs coverage), commands/results, gaps (no Windows run, no real
window). Commit in milestones; clean committed handoff. Return status, commits, one-line
test summary, concerns.
