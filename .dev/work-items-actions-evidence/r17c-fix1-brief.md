# R17c fix round 1/5 — #170 New Project failure guidance

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-r17c` only, branch
`feat/work-items-r17c`, clean at `4db581e`. Same fence, constraints and process as
`r17c-brief.md`, with one change: you **may** add new EN/ZH keys in
`desktop/assets/locales/pending/work-items-project.json` (and must then update that
file's working hash in `desktop/SOURCES.tsv` and keep `locale_ids` green). Still no
edits to `situation.rs` wording, `tickets.rs`, `tickets/`, `packages/assistant-web/`.
If clearing the page's setup error needs a change outside the fence, use the existing
public hand-off (`crate::tickets::work_items_setup_changed`) from the dialog; do not
edit `tickets.rs`.

## Independent review at 4db581e — Spec FAIL, Quality FAIL (verbatim)

**P1** `desktop/crates/ui-egui/src/new_project_baseline.rs:484-492`, `desktop/crates/project/src/work_items/situation.rs:189-191`: EN/ZH show “This may have been only partly done. / Use Recover to check before trying again.” (ZH 此操作可能只完成了一部分。/ 请先使用“恢复”检查，再重试。), but the dialog has **no Recover control**; its only related control is `Try again`/`重试` (`ui.work_items_retry_read`, `:488`), which runs the read-only `check_again` (`:252-271`). For the read-after-applied-init branch (`:233-241`) the write is known to have applied, yet it gets recovery wording; the tests assert that wrong copy (`new_project_tests.rs:719-723, 830-834`) and call it “the check-again path” (`:848`). Impact: users are told to use a control that is absent; “Try again” looks like the retry but only re-reads. Remedy: a dialog-specific next line and button label for the readback (“Check again”/“检查”), not `Situation::Recover` wording; assert the named control exists.

**P2** `new_project_baseline.rs:252-271` + `:333-345`: check-again success clears `confirm_error`/sets `applied` but never calls `work_items_setup_changed(app, None)`; the failure hand-off left `tickets.work_items_setup_error` as Incomplete (`tickets.rs:359-362`), which `WorkItemsView.tsx:38` + `ErrorNotice.tsx:13` still show with a Recover button. Sequence: baseline written → branch read fails → “Try again” finds the baseline → dialog says ready, page still reports a failed/partial setup. Remedy: signal setup success from check-again and clear the page error; assert `page_state` after check-again.

**P2** `new_project_baseline.rs:233-241` never reloads after the final read failure, so `plan` stays stale; `ready()` (`:141-151`) leaves Create enabled and `confirm()` (`:223-232`) replays the old plan, which `apply_init_with_identity` refuses (`store.rs:448-450`) as NotAProject → ProjectUnusable. Sequence: baseline written → branch read fails → user presses the primary Create instead of Try again → “This project cannot be used for Work Items”, check-again disappears, and `work_items_setup_changed(Some(ProjectUnusable))` marks the page failed though version history exists. Remedy: reload (or route OK through check-again) before returning Incomplete and disable Create while the plan is stale; test OK after the injected failure.

**P2** `:233-241`: the read-after-applied-init summary says “This may have been only partly done” even though `apply_init_with_identity` returned Ok; the known fact (“the initialization was applied”) exists only in the folded details. Impact: users may retry or close though the baseline is already there. Remedy: a branch-specific summary such as “version history was created but could not be checked”, still with the readback.

**P3** `:459-468`: preview failures (ProjectUnusable/Unknown) render “then try again”/“Try Again”, but the dialog offers only details/copy and Close; after fixing the external cause the user must cancel and reopen without being told (missing Git’s guidance does say “reopen this step”). Remedy: name reopening or add a preview re-read.

**P3** `:256-269`: check-again on baseline-absent or still-unreadable just returns; the same failure text/control remains (unreadable also adds a preview error via `reload`), so the button can look dead and never reports “not found”. Remedy: show a localized outcome and keep a deliberate retry; test absent/unreadable.

**Evidence gaps** — the read-after-write test is `#[cfg(unix)]`, so check-again applied/no-write is untested on other platforms; the 1024×720 layout test uses a short error, so the old long-error fixture is gone (the ScrollArea cap bounds height but is not exercised with a long raw string); Tab-only focus, absent/unreadable outcomes, and page state after check-again are untested.

## Controller rulings

- **Every sentence names only what this dialog offers.** For each failure the visible
  next step and the offered control must agree: if the text says to do something, the
  dialog shows that control with that name, and it does that thing. Dialog-specific
  wording for the readback and for "fix the cause, then reopen this step" lives in new
  `work-items-project.json` keys (EN and ZH), plain language, no Git terms. Keep using
  the typed `PageError` for classification and for the raw details; do not reuse the
  shared `Situation` next-step sentence where it names a control this dialog lacks.
- **Three distinct outcomes after an applied write must read differently:** (1) the
  write is known to have happened but could not be read back → say it was created and
  could not be confirmed, offer **Check again**; (2) a write may be partly done
  (identity or init failure mid-way) → say so, offer **Check again**, never Create on a
  stale plan; (3) check-again result: found → ready, and the page's setup error is
  cleared through the existing hand-off; not found → say nothing was created and
  re-enable a fresh preview/Create; still unreadable → say it still could not be
  checked and keep **Check again**. No automatic retry; check-again never writes.
- **No stale plan can be confirmed.** After any failure past the point where a write
  may have happened, Create stays disabled until a successful re-read produced a fresh
  plan or found the baseline.
- Preview failures: tell the person what to do in this dialog (close and reopen after
  fixing the cause, or a re-read control if you add one inside the fence).

## Tests first

Tests-only commit and behavioral RED on `4db581e`, then the fix. Add or change tests in
`apps/solidcraft/src/assistant_web/new_project_tests.rs` so that each fails today:
1. For every failure kind in EN and ZH: the control named in the visible next step
   exists in the dialog with that label (assert by the dialog's handles/labels), and
   no visible text names Recover/恢复.
2. Read-after-applied-init: summary states the creation happened and was not confirmed;
   Create is disabled; Check again finds the baseline → dialog ready **and**
   `page_state` no longer carries the setup error / Recover notice.
3. Same failure, person presses Create instead: impossible (disabled) — no
   `ProjectUnusable`, no second init attempt, page not marked failed.
4. Check again with baseline absent → localized "nothing was created", fresh preview,
   Create usable once; still unreadable → localized "still could not be checked",
   control stays. No write in either (compare refs and files before/after).
5. A long raw error (≥ 2,000 characters, multi-line) at 1024×720: Create/Cancel and the
   details toggle stay on screen, details scroll inside their area.
6. Keyboard only: Tab reaches the details toggle, Copy and Check again; Enter activates.
Keep platform-neutral dialog-logic tests ungated; gate only what truly needs a Unix
`git` wrapper, and add a platform-neutral injection for the read-after-write case if
the code offers a seam inside the fence (otherwise list it as a gap).
Replace the assertions that pinned the wrong copy (`:719-723`, `:830-834`) — say so in
the report; this corrects a wrong expectation, it is not a weakening.

## Handoff

Logs `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17-c-fix1-*.log`
(clean SHA first, command, output, `EXIT=<n>` last; compile lines must show your
checkout). Run the checks listed in `r17c-brief.md` plus `locale_ids`. Append "Fix round
1" to `r17c-report.md` with the new EN/ZH strings per outcome as asserted text. Commit in
milestones; clean committed handoff. Return status, commits, one-line test summary,
concerns. If blocked, report the precise point rather than weakening a test.
