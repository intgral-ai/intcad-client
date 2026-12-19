# R17a fix round 2/5 — #93, a read (or a refused request) must not start recovery

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only, branch
`feat/work-items-desktop-actions`. **Base: clean `b06959f08c5d40ff8fb38f1500fae789ac99c330`**
(your `0cd1990` plus six cherry-picked project-crate commits that fix three bot-review
findings: `work_item.inspect` reads events at the found tip; `store.edit` checks its seen
tip under the writer lock through `action::commit_on_ref_held`; `commit_on_ref` refuses a
checked-out task branch). Do not rewrite or revert them. Local commits only; no branch
switch, other worktrees, subagents, push, merge, CI, GUI, fixture edits. Do not run
`intcad-e2e` (a window test is using a build of `b06959f`). Same standing constraints as
`r17a-fix1-brief.md` (rulings there still bind). R17b/R17c stay out of scope.

## Scoped re-review at 0cd1990: verdicts

Addressed: P1(a) Inspect admission, P1(d) goal read replies, P2 failed store open,
P2 one-slot/clear (A→B→A), P2 probe error, P2 archive read failure, P3(b) deferred
admission, P3(d) no-snapshot refresh call. Not addressed: P3(g) test gaps (partial).

## New findings in the fix diff (verbatim)

- **P1** `tickets.rs:2859-2864`: every failed delivery confirm — signed-out, stale context, closed comparison, session-blocked, or a real publication failure — calls `changed_for_root(root(app))`. Sequence: journal in active root A; accepted refresh; stale/signed-out `ticket_work_items_delivery_confirm` → `result.is_err()` → `pending_recovery(A)` plus cleared decisions → next tick `store.recover()` resolves A. Impact: a rejected/unauthenticated message authorizes recovery of an unrelated journal. Remedy: admit only after a typed “publication actually started/may have written” result from `confirm_delivery`, bind to the comparison’s root, otherwise `refresh()`.
- **P1** `goal.rs:481-492`: every `begin_delivery_change_publication` `Err` is treated as “publication ran”; the actual write is the later `Admission::Delivery` job and is reported through `apply_publication` (`:570`). A stale/refused confirmation (`Stale`, sign-in/live-check refusal, unavailable store, prepared failure) therefore calls `changed_for_root(checkout)` and can auto-recover a journal. Remedy: `refresh` in this `Err` branch; admit only the `DeliveryPublish` result or a typed uncertain-post-write flag.
- **P2** `save_job.rs:564-578` and `action.rs:2400`: `may_have_written` matches `NotRecorded { Incomplete | Interrupted }`, but a record that advanced the ref and then failed a read returns `not_recorded_error` with `of_record` → `Situation::NotRecorded`; those two situations are unreachable from `RecordOutcome`. Sequence: ref lands, final `ref_target`/verify read fails → status `NotRecorded` → only `changed()` (no admission); the next scan shows the journal as explicit Recover, whereas 1addb27 auto-resolved it. Impact: a real admitted write loses its automatic rescan (no data loss; explicit Recover works). Remedy: carry a typed `published`/may-have-written flag on `NotRecorded`, or set `Incomplete` after `published`, and test it.
- **P2** `work_items_record.rs:512-526`: `clear()` still sets `restore_confirm`/`discard_confirm` to `None` on every no-snapshot/no-root tick. Sequence: pending restore and discard decisions; a transient no-snapshot/legacy frame or closing all designs → next `tick` clears both; reopening loses them. Impact: prompt loss, against the controller’s test 3. Remedy: preserve decisions in `clear` (key them per root; clear only on explicit keep/discard or a real root close) and add the missing test.
- **P3** `tickets.rs:456-460`: sign-out/account switch clears record state but not `open_roots`/`project_open`/`pending_recovery`; a pending (or buggy pre-write) admission survives and can auto-recover under another account. Growth is bounded by roots, not unbounded; decide whether retention is intended or clear `pending_recovery` on account change.
- **P3(g) NOT ADDRESSED (partial)** — stale History, close/reopen, no-snapshot decisions, another-root write admission, post-publication save failure and pre-write delivery refusal remain untested. Also: close-all/reopen works only when a tick observes the closed interval; same-frame close+reopen is not a new open.

## Controller rulings

- **One rule for every write-shaped request:** recovery is admitted by a write only when
  that write was *admitted and actually started on a worker for that root* (it may have
  written). A request that is refused before a worker starts — not signed in, stale
  context, closed comparison, session/edit/owner gate, unavailable store, failed
  preparation — is treated exactly like a read: `refresh()` at most, no admission, no
  dropped decisions. Derive this from a typed result of the admission/publication code,
  never from `is_err()` and never from message text. Apply it to goal Confirm and
  DeliveryConfirm, `ticket_work_items_delivery_confirm`, record (save_job), and audit the
  remaining `changed`/`changed_for_root` callers again with this rule; update the caller
  table in the report with a column "worker started? (evidence)".
  `a_failed_delivery_rescans_recovery_without_refresh` must keep proving the real case
  (publication ran and failed/was interrupted) and gain a twin for the refused case.
- **A write that landed and then could not be read back** is a may-have-written result:
  it admits the rescan for its root. Make that reachable from the record path with a typed
  flag (not by reusing a read classification) and test it with the ref actually advanced.
- **Pending restore/discard decisions belong to their root.** They survive transient
  no-snapshot/no-root frames, tab switches and a hidden panel; they end on the person's
  answer, on an admitted write in that root that invalidates their digests, when the
  archive they refer to is gone (verified by a successful archive read), or when every
  design of that root is closed. Sign-out/account switch: the decision prompt may stay
  visible only if acting on it is re-gated by sign-in as today; **`pending_recovery`
  (write admission) must be dropped on sign-out and account switch** — an admission
  earned by one account must not run under another. `project_open`/`open_roots` may stay.
- **Same-frame close-all + reopen** of a root counts as still open (no new admission).
  Document it in a code comment and pin it with a test; do not add machinery for it.

## Tests first

Tests-only commit, behavioral RED on the unmodified product, through `tickets::receive`
and following frames with real fixtures (`work_items_record_tests.rs`, `goal_tests.rs`):
1. Journal in root A after the last scan + accepted refresh, then each refused
   delivery/goal confirmation (signed-out, stale context, closed comparison,
   session-blocked): no recovery on any later frame, pending restore and discard kept.
2. Refused `begin_delivery_change_publication` / goal publication before a worker starts:
   same assertions. Real publication that ran and failed: still admits (existing test).
3. Record whose ref landed and whose final read failed: rescan admitted for that root,
   journal resolved once; record refused before writing: not admitted.
4. Pending restore + discard decisions across a no-snapshot/legacy frame, a hidden
   panel and an A→B→A switch: kept; after closing every design of the root: gone.
5. Sign-out and account switch with a pending write admission: no recovery afterwards
   under the new account until a new open/explicit Recover.
6. Stale History reply; close-all (observed by a tick) then reopen → one admitted open;
   same-frame close+reopen → no new admission; a write admission for root A is not
   consumed by a scan of root B.
A test that already passes on the unmodified product is coverage, not RED: say so.

## Process and handoff

Bash, `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4`,
cargo `--manifest-path desktop/Cargo.toml --locked --offline`, no native `--target`.
Logs `../.dev/work-items-actions-evidence/r17-a-fix2-*.log`: full tested clean SHA line 1,
command, output, real `EXIT=<n>` last; do not overwrite earlier logs. After the fix: all
`work_items_record_tests` and `goal_tests`, project default and `--features test-support`,
`-p solidcraft-ui-egui --test locale_ids --test web_text_order`, wasm check, clippy
`-p intcad-project --tests -D warnings`; bundle `--check` and the browser wrapper only if
the page changed. Working hashes of changed indexed files in `desktop/SOURCES.tsv`;
`python3 ../.dev/work-items-actions-evidence/inventory-audit.py "$PWD"` must print
`stale=0 verbatim_changed=0`; `python3 tests/test_product_attribution.py`;
`git diff --check b06959f..HEAD`. Append "Fix round 2" to `r17-report.md` (commits, caller
table with the new column, per-finding disposition, commands/results, real vs injected,
gaps). Commit in milestones. Clean committed handoff; return status, commits, one-line
test summary, concerns. If blocked, report the precise point rather than weakening a test.
