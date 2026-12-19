# R17a fix round 1/5 — #93, a read must not start recovery

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only, branch
`feat/work-items-desktop-actions`. **New base: clean `0ade012a833e78298f1f65d7f713c9fc0455d0e5`.**
Since your handoff `1addb27` the controller merged the #101 branch (with develop's
account entry, #152) as `2470976` and corrected inventory dispositions in `0ade012`.
Do not rewrite or revert those commits. Local commits only; no branch switch, other
worktrees, subagents, push, merge, CI, GUI. Tickets stays default-off; the generic
Assistant/MCP write hold, bounded worker ownership and recovery holds stay. R17b/R17c
are still later phases. Read `r17-brief.md` (R17a scope) and your `r17-report.md`.

## Independent review findings at 1addb27 (verbatim; line numbers are at 1addb27)

- **P1 (a)** `tickets.rs:2734-2737` sets `admit_recovery` before any validation; `observe_work_items` (`:2739`) then ticks, and `work_items_record.rs:236,330` admits the scan. Sequence: accepted refresh clears `scanned` (`work_items_record.rs:227-230`); an unsigned-in, stale-context, or owner/save-gated `record_inspect` arrives; the scan runs `store.recover()` (`:378-379`) before the sign-in/context/edit gates reject the message (`:540-576`). Impact: a read-only Inspect (worker comment `:967-968`) performs a recovery write unsigned, in the wrong project, or over an in-flight edit. Remedy: delete the `:2734-2737` special case; explicit `recovery_run`/`lock_recover` already recover, and update the test asserting Inspect resolves journals.
- **P1 (d)** `goal.rs:494` calls `changed()` for `Review`/`History`/`DeliveryPreview` replies (`:455-478`, including stale History at `:470`). `changed` clears `restore_confirm`/`discard_confirm` (`work_items_record.rs:215-222`) and admits recovery, so a history/preview read after a journal appears auto-recovers on the next tick and silently drops a pending restore/discard prompt. Remedy: call `refresh()` for non-publication replies; reserve `changed()` for `apply_publication`/record results.
- **P2 (c)** `work_items_record.rs:304-310` returns on `WorkItems::open` failure before `initial_root` is recorded (`:326-329`); after a Retry Read (`refresh`) the next successful scan becomes `first_scan` and recovers. A failed read plus retry can therefore start recovery, contrary to the brief. Remedy: record the root/attempt before opening the store.
- **P2 (c)** One-slot `initial_root` (`:326`) plus `clear()` (`:238-243,486-487`) marks A→B→A and every transient no-snapshot/no-root reset as "project open"; a journal deliberately left visible after a read retry is silently resolved by switching away and back. If a switch is a genuine open, the "only first scan" comment is false; otherwise track opened roots and reset only on real open/close.
- **P2 (f)** `panel.rs:2540-2546` (volume requirement) and `:2564-2578` (delivery refs) now write `Detail.error`; the page gates the goal view on `!detail.error` (`WorkItemsView.tsx:167,207`), so one failed optional probe hides a goal whose definition read succeeded. Remedy: separate probe-error field, or don't gate the goal view. True absence is still `Ok(None)`/empty, and the `edit_target` `Verification` absence stays an absence.
- **P2 (c)** `work_items_record.rs:405-415` turns an archive read failure into `unwrap_or_default()` empty archives and can clear a retained `restore_confirm`/`discard_confirm`; `recovery_archives` also uses `Git::private` (`git.rs:1113-1125`), so a "read" scan creates state directories. Remedy: propagate the read error, skip decision invalidation, and read via `private_read_path`.
- **P3 (b)** `tick` takes `admit_recovery` (`:236`) before its defer/worker/already-scanned returns (`:258-273,284-292`). After an admitted write's deferred rescan, the journal is shown as a lock notice with a working Recover, so it is neither silently lost nor mislabelled, but auto-resolution is lost and no deferred-admitted-write test exists. Remedy: hold the admission until an actual scan or bind it to the write/root.
- **P3 (d)** `tickets.rs:3046` (no-snapshot refresh) is a read path still calling `changed()`, clearing decisions and setting a latent admission. Use `refresh()`.
- **P3 (g)** The unchanged `record_recovery_refusal_offers_inspect_and_inspect_recovers` still pins Inspect-as-recovery; missing tests: unsigned/stale Inspect, no-snapshot refresh, deferred admitted write, A→B→A, discard confirm, magic-character paths.

## Controller rulings (binding for this round)

- **Inspect is a read.** The message kind `ticket_work_items_record_inspect` never
  admits recovery, validated or not. Only `ticket_work_items_recovery_run`,
  `ticket_work_items_lock_recover`, `ticket_work_items_recovery_force` (after their
  own sign-in/context/owner gates pass) and the rescan after an *admitted write that
  actually ran* may resolve a journal or marker. If the page shows an unfinished
  journal, the visible control must be the explicit recovery route. Rename or split
  the existing test so its name states what it proves.
- **What "project open" means:** recovery without an explicit request is admitted at
  most once per checkout root for as long as at least one design of that root stays
  open in this window. A tab or project switch, a hidden panel, a transient
  no-snapshot/no-root frame, a failed store open and a read retry are not opens.
  Closing every design of a root and opening it again later is a new open. A failed
  first attempt must not leave a free admission for a later read. (If this is wrong
  the cost is one extra explicit Recover click; the other direction costs a silent
  write.)
- **Admission from a write** belongs to that write's checkout root and survives a
  deferred scan until the first real scan of that root; it must not be consumed by,
  or transferred to, another root, and a read retry in between neither adds nor
  removes it. Audit every caller of `work_items_record::changed` /
  `tickets::work_items_record_changed` and list each in the report as write, project
  change or read; reads call `refresh()`. `save_job`'s caller: state in the report
  whether a record that was refused before writing anything admits recovery, and why
  that is or is not an admitted write.
- **Optional probe failures** (volume requirement, delivery refs, requirement model,
  edit target, events) must stay visible as read errors with a read retry, but must
  not hide or disable data whose own read succeeded, and must not become
  `Detail.error` if that field means "the definition could not be read". If the page
  needs a new field, change `host.ts`/the view minimally, regenerate with
  `node desktop/packages/assistant-web/tools/build.mjs --write --mastra ../.dev/work-items-tickets-evidence/mastra`
  then `--check`; never hand-edit `dist/`. No wording sweep (that is R17b). Do not
  edit the local browser fixtures; if `bash ../.dev/work-items-actions-evidence/run-browser.sh "$PWD"`
  then fails on a fixture assertion, stop and report the exact assertion instead.

## Tests first (tests-only commit, behavioral RED on unmodified product)

Host tests in `desktop/apps/solidcraft/src/assistant_web/work_items_record_tests.rs`
(and `goal_tests.rs` for the goal replies), through `tickets::receive` and following
frames, with real fixtures as in your existing retry tests. Each asserts the journal
file, saved design bytes, recorded tip and pending decisions before and after:

1. Unsigned-in, stale-context and owner/save-gated Inspect messages, each sent right
   after an accepted refresh with a journal present: no recovery; then a valid
   Inspect: still no recovery; then explicit `recovery_run`: recovers.
2. Review, History (including stale History) and DeliveryPreview replies with a
   journal that appeared after the last scan and a pending restore **and** a pending
   discard confirmation: nothing recovered, both prompts kept. A refused/failed
   Confirm or DeliveryConfirm that was admitted keeps today's behavior
   (`a_failed_delivery_rescans_recovery_without_refresh`).
3. Failed store open on the first scan, then read retry, then a successful scan: no
   recovery. A→B→A with a journal appearing in A while B is shown: no recovery on
   return. No-snapshot/legacy refresh: no admission left behind, decisions kept.
   Real close of every A design then reopen: recovery admitted once.
4. Admitted write whose rescan is deferred behind a save: its journal is resolved on
   the first real scan of that root, with a read retry in between, and never in
   another root.
5. Archive read failure during a read scan: typed read error, both pending decisions
   kept, no private state directory created by the scan (assert the directory set
   before/after).
6. Project test: a failed optional probe leaves the goal's definition, pin and
   locations usable and reports the probe error separately; host/page-state test
   that the goal view data is still offered. One `staged_entry` test with glob and
   `:(magic)`-looking characters in the path on both bounded and unbounded handles.

A test that already passes on the unmodified product is coverage, not RED: say so.

## Process and handoff

Bash, `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4`,
`cargo test --manifest-path desktop/Cargo.toml --locked --offline …`, no native
`--target`. Logs `../.dev/work-items-actions-evidence/r17-a-fix1-*.log`: full tested
clean SHA on line 1, the command, output, real `EXIT=<n>` last; do not overwrite
earlier logs. After the fix: all `work_items_record_tests` and `goal_tests`, project
default and `--features test-support`, `-p solidcraft-ui-egui --test locale_ids
--test web_text_order`, wasm check, clippy `-p intcad-project --tests -D warnings`,
bundle `--check` and the browser wrapper if the page changed. Update only working
hashes of changed indexed files in `desktop/SOURCES.tsv` (a changed imported file is
`derived`); verify with `python3 ../.dev/work-items-actions-evidence/inventory-audit.py "$PWD"`
(must print `stale=0 verbatim_changed=0`) and `python3 tests/test_product_attribution.py`;
`git diff --check 0ade012..HEAD`. Append a "Fix round 1" section to `r17-report.md`:
commits, the `changed`/`refresh` caller table, per-finding disposition, commands and
results, what was real vs injected, remaining gaps. Clean committed handoff; return
status, commits, one-line test summary and concerns. If blocked, stop and report the
precise point rather than weakening a test.
