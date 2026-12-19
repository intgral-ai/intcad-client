# PR #145 R17 — safe next steps, failure text and native #170

Use the clean, handed-off SHA in `intcad-client-work-items-actions`. Do not touch another
worktree, push, merge, use CI, GUI or delegate. Read AGENTS.md. Read
`review-followups.md` R15 review and R17 correction. Paths below relative to desktop at
`51686a0`; trace them at the handed-off base. Preserve Tickets default off, the Assistant/MCP
write hold, bounded worker ownership and recovery holds. Do not change the scope of writes.

### Sequencing

Use separate tests-only commits and checkpoints to keep the safety boundary reviewable:

1. **R17a (#93 [7657677476](https://github.com/intgral-ai/intcad-client/issues/93#issuecomment-7657677476)):**
   the first three checkboxes below, including banner and delayed frame effects.
   Preserve the read-only comparison route and existing registration/record behavior.
   At `24aaa8f`, refresh dispatch moved to `tickets.rs:3029–3055`; use
   `store.rs:687`, `panel.rs:2523`, `work_items_record.rs:925` as anchors.
   The read-specific `PageError::of_store_read` already exists. Commit a clean
   checkpoint and record coverage before continuing. No browser fixture edits in a.
2. **R17b (#162):** next three checkboxes, covering text/actions, browser and EN/ZH.
   Also from the #145 sync review at `0ade012`: the Work Items **Sign in** action
   (`tickets.rs:2713`, `agent_chat/mod.rs:1331`) only opens the Assistant. With AI
   features off, or a ticket opened large, the Assistant is not drawn and the button
   appears to do nothing. After develop's #152 only a trusted press may start sign-in
   (`account/panel.rs:886-898`); the title-bar account button is the visible path.
   Offer an action that visibly leads to sign-in in every state, or do not offer the
   button; never start sign-in from page-originated or synthetic input. Test both states.
   Also from the Linux window retest of `b06959f` (run `…l99/20261212T214221Z-1107606/REPORT.md`,
   case 8): confirming a goal closure while the checkout has saved-but-unrecorded changes
   is correctly refused, but the window says "The goal action was not completed. Close this
   review and resolve the issue before starting another." / "This project cannot be used
   for Work Items." / "Check the project's version setup or settings, then try again." —
   the real reason ("save or recover checkout changes before confirming goal closure") is
   only in Technical details. The project is usable; the person must record or recover the
   saved changes. Map this refusal (and its siblings for delivery and comparison) to a
   situation that says so and offers the matching action; find them by their typed source,
   not by message text. Test through the real refusal.
   Also from the Windows window retest of `b06959f` (run
   `…w99/20261212T213421Z-993171/REPORT.md`, first functional failure; audit
   `windows-172-stale-model-audit.md` part B): after a delivery of a task was undone,
   starting a delivery review of the **same, unchanged** task shows "Something went wrong
   and this was not completed. Nothing was changed." with details "the candidate does not
   contain the work item being reviewed" (`integrate.rs:659`, `Integration::finish_review`:
   the task tip is already an ancestor of the target, the merge is a no-op and the undo
   removed the item definition from the target). Delivering the same source again while
   its undo is in effect is deliberately unsupported (`deliver.rs:205-220`: "this source
   was delivered before but an undo is still in effect; revert the undo or review a new
   change"), but the person only learns that by accident. Refuse when the review is
   opened/prepared (`panel_compare.rs:462-508`), from the same typed check `deliver.rs`
   uses (not by matching message text), with a plain summary and a next step that names
   what the person can do in the window: undo the undo from delivery history, or change
   the task and review again. Do not carry the item definition over from the task branch.
   Tests: project level — undo without restore, then `finish_review(Some(item), …)`
   returns that typed refusal; host/page level — the visible text names the remedy in EN
   and ZH and no control that the host would reject is offered.
   Also from the R17c round-4 re-review at `f238314` (deferred P3s that are wording):
   the New Project dialog shows "Repository", "Create a new repository" and "Open a
   branch" outside Technical details (`desktop/assets/locales/pending/work-items-project.json:7-8,19`).
   The interface must not expose Git terms: reword the plan label/action and the
   detached-checkout instruction in plain language (EN and ZH), add those terms to the
   dialog tests' forbidden-marker list (`new_project_tests.rs:120-121`), and make
   `assert_dialog_step` assert each row's visible summary. Do not change the dialog's
   state machine (`dialog_step` owns the next step; keep it the only owner).
   Do not conflate the read-only refresh route with an explicit recovery or record.
3. **R17c (#170):** native preview/confirm checklist. End with the full verified
   candidate and a report covering the combined range. Keep a/b/c evidence separate.

All phases follow Process below. For an intermediate checkpoint, run affected
tests, attribution, changed indexed working-hash audit and diff hygiene. Only run
the full combined suite at the final checkpoint. Keep prior logs and use distinct
`r17-a-`, `r17-b-`, `r17-c-` and `r17-final-` prefixes.

## Required fixes and verification

- [ ] Classify read failures by operation, not by wording. Trace `of_git` and **indirect**
  store/action/check mappings for all read paths. In particular, `work_items/store.rs:678`
  (read definition) and `panel.rs:2170` (partial-clone probe) currently turn
  `GitError::Failed` into `Incomplete/Recover`. Exercise those paths with failing reads
  through real project fixtures, not just a test of the mapper. A read must never lead to
  recording, saving or recovery. Preserve write uncertainty, e.g. a failed final read
  after `apply_init_with_identity` is *not* equivalent to a read-only preview.
- [ ] Additional traces pinned at `2b9bee8` (recheck after R16e): `store.rs:686`
  and `panel.rs:2523` are the two above. `tickets/work_items_record.rs:925` maps
  read-only Inspect open via `of_store`, and :285 clears paths silently on a failed
  banner open. Audit these alongside `panel.rs:2528–2545` where model, edit target
  and destination probes discard errors. Preserve true absence; never claim successful
  empty results on a read limit. Distinguish a legitimate outstanding journal from
  a read error. No blanket conversion of actual recovery failures to read errors.
- [ ] Trace **after** the browser post. At `2b9bee8`, `ErrorNotice.tsx:14–17` uses
  `ticket_work_items_refresh` as the default RetryRead. `tickets.rs:2777–2801` invalidates
  the banner even on a stale/refused refresh. `work_items_record.rs:208–212,276–345`
  can subsequently call `store.recover()` on a previously scanned checkout. Test a
  journal appearing between the last scan and a read-only retry (and a rejected stale
  message), including the next actual frame. A read retry must not authorize or provoke
  a recovery write, lose a prompt or clear a hold. Preserve separately admitted recovery
  and normal project-open recovery. R16c's named comparison header retry is a separate
  action (`ticket_work_items_read_retry`, context + exact comparison id); keep its
  narrowly scoped behavior, stale/duplicate refusals and EN/ZH keyboard coverage.
  The fixture in `apps/solidcraft/src/assistant_web/work_items_record_tests.rs:1913`
  at `2b9bee8` already creates a valid adoption journal after a clean initial scan.
  Reuse that sequence; compare journal, saved bytes and tip through the next page
  state, and test explicit recovery separately. Do not infer behavior from its test name.
  At `e6370db` the dispatch is `tickets.rs:2891–2926`. Include deferred scans
  (busy save then idle), not just the first frame. The stale-lock/no-journal
  branch at `work_items_record.rs:300–314` can write independently of the journal
  branch at :331. The legacy/no-snapshot route accepts refresh unconditionally.
  `changed` also clears inspection/restore/discard confirmations; rejected messages
  must not dismiss them. Check archive read errors (:357) separately from an
  empty archive list. Verify applicable existing `web_text_order` tests.
- [ ] Align visible text, available controls and actual native eligibility, including
  identity/sign-in and stale request refusal. Distinguish a saved design retry from a
  failed Record now (`status.path == None`); never offer a button the host must reject.
  A superseded untracked design requires saving again. Fix nonretryable NotRecorded,
  inventory-level snapshot failures with no retry, and disable all Recover controls
  while recovery runs (including `src/tickets/ErrorNotice.tsx`). Keep real pending
  state visible. Test through both message dispatch and visible buttons.
- [ ] Test every `Action::ALL` outcome against the real routes. In
  `../.dev/work-items-actions-evidence/browser/check-record.mjs` baseline sha256
  `fa37f43869906d47bb924a34130e082471418ce7fe4c9ced70533c8136160572` there is already
  a positive matrix at lines 235–282. Expand it: compare the **entire** delta of posted
  action messages per row, including expected context/payload and no extra post;
  `none` has no control and posts nothing, only `retry` posts record_retry. Include the
  sign-in case. Test keyboard activation, collapsed details and copy. Keep reproducible
  mapping/route assertions in the repo. In `crates/project/tests/page_error_summary.rs`
  `assert_closed` must unconditionally assert the original injected markers in details
  for cases carrying them, not `if ... contains("git -c")`. Preserve existing negative
  summary/next assertions in both languages.
- [ ] Fix failure, next-step and record status vocabulary in both languages. Check
  `situation.rs` (including the commit instruction), `work-items-record.json`,
  and `../.dev/work-items-ux-audit/fff94d3-terms.tsv` (106 pairs) including the
  `def_*`, `goal_*`, `comment_*`, `history_*`, `change_*`, `snapshot_*` and record
  hints identified in `review-followups.md`. Do not claim “nothing changed” after
  an unverifiable write. Static version/copy labels belong to #162/Plan 3; list the
  deferred keys in evidence. New EN/ZH keys only in pending work-items overlays,
  update source inventory `desktop/SOURCES.tsv` and regenerate assets with repo tools.
- [ ] #170 `crates/ui-egui/src/new_project_baseline.rs:90–92,292,316–327`: both preview
  and apply render technical strings directly. Use localized plain summary and truthful
  next step, original details collapsed and copyable, preserving typed input and visible
  failure at 1024×720, disabled creation when no baseline, existing setup state,
  and identity-only behavior. Exercise `apps/solidcraft/src/assistant_web/new_project_tests.rs`
  (esp. 359,397) for native preview and failed confirm including actual layout/interaction.
  Assert the raw reason remains in details and is absent from visible text, rather than
  dropping the existing source diagnostics tests. No new UI entry, permission or auto-retry.

## Process

- [ ] Tests first, separate clean tests-only RED before each product change. Use actual
  SHA at execution (no backfilling RED evidence) and record behavioral failures. For local
  browser fixtures save before/after hashes and a copy of the exact test fixture outside
  the worktree. Use only `../.dev/work-items-actions-evidence/run-browser.sh <worktree>`
  and never edit `dist/` manually. Do not weaken assertions to hide failures.
- [ ] Bash, `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4`,
  Cargo `--manifest-path desktop/Cargo.toml --locked --offline`, no native `--target`.
  Follow `r16-report.md` checks incl. project default + test-support, host (incl new
  project), MCP hold, locale/web build-check, clippy, desktop/CLI, WASM, browser and full
  host (list any failures by name), diff and inventory hygiene. Use the clean committed
  SHA for `python3 ../.dev/work-items-actions-evidence/r16c-fix1b-hash-audit.py` across
  `0996a1b..HEAD`, and `python3 tests/test_product_attribution.py`. Bundle build-check
  alone does not check SOURCES.tsv. Use the clean committed
  candidate for final runs. `../.dev/work-items-actions-evidence/r17-*.log`: full tested
  SHA first, real EXIT last. Write `r17-report.md` there with commits, actual commands,
  action and read/write audit, deferred keys, test changes, evidence, remaining gaps.
  This does not establish real-window acceptance.
