# R17a fix round 3/5 — #93: make recovery admission structural

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only, branch
`feat/work-items-desktop-actions`, **base clean `cf607a85af74e63139647b7f0deda7fb4c6a7cca`**.
Local commits only; no branch switch, other worktrees, subagents, push, merge, CI, GUI,
fixture edits; do not run `intcad-e2e` (window tests are using a build of an earlier
commit). Standing constraints and earlier rulings (`r17a-fix1-brief.md`,
`r17a-fix2-brief.md`) still bind. R17b/R17c stay out of scope.

## Scoped re-review at cf607a8 (verbatim)

Addressed: P1 refused delivery confirm; P1 goal DeliveryConfirm; P2 record landed/read
failed (project level); P2 clear decisions; P3 account transition for completed
admissions. Not addressed: test gaps.

**New findings**

- **P1** `save_job.rs:581` still calls global `changed` for every record outcome, including `NotRecorded published=false`, `NoChange` and `Superseded`; this clears both pending decisions for **all** roots, contradicting the report's caller table (“all else refresh”). Sequence: decisions pending in A; a record in A is refused by an existing journal (or any record in B) → `changed` wipes A's prompts. Remedy: `refresh()` for not-started outcomes and `changed_for_root(reply.root)` for landed/successful writes; assert decisions.
- **P2** `work_items_record.rs:578-601` serializes decisions without their root, while `recovery_archive` (`:665-668`) uses the current `root(app)`. With A open in the background and B shown, the page offers A's prompt; clicking restore/discard/keep opens B's Git with A's action id — normally refused, but an action-id collision would act on B's archive; a deleted A archive keeps the prompt until a scan of A. Remedy: include/require the decision root in the page and action, or suppress prompts whose root ≠ the shown root; test.
- **P2** `goal.rs:615-643`: a thread-spawn failure calls `apply_publication` with `job.unavailable()` (`Uncertain`), so `apply_publication` (`:524-559`) sets `publication_root` and calls `changed_for_root` although no worker started. Sequence: spawn failure on an admitted Goal/Delivery job; a pending admission for its root; next tick `store.recover()` can resolve an unrelated journal. Remedy: carry a `started`/`may_have_written` flag; spawn failure → `refresh`/no admission, worker stopped after start → admit.
- **P2** `tickets.rs:479-484` clears pending on an account switch, but a protected publication worker that started under the old account can finish later and `apply_publication` re-adds `pending_recovery`; the old account's write admission then runs under the new account. Remedy: bind admission to an account/generation and drop pre-transition completions; test an in-flight worker.
- **P2 (test)** `work_items_record_tests.rs:1756-1768` calls `work_items_record_refreshed` then `app.logic`, never `page_state`/`tick`, so no scan runs; and `record_after_ref_read_failure_child` (`:1803`) is not `#[ignore]` while its parent passes `--ignored` (`:1820`), so the child runs zero tests and exits 0. Both would pass if their guarantees were removed. Remedy: drive a tick/state in the first; mark the child `#[ignore]` or drop `--ignored` and assert it ran in the second.
- **P3(g) NOT ADDRESSED (partial).** Same-frame test never scans; host record child runs zero tests; save-job refused decisions, cross-root actions, spawn failure and in-flight account switch are untested.

## Controller ruling — structure, not another patch

Three rounds fixed call sites one at a time and each review found another call site.
The cause is the shape: any code can call `changed()` (admit recovery + drop decisions,
for every root) and each caller must remember when not to. Change the shape so a caller
**cannot** admit recovery without stating a typed fact.

1. **One typed entry point for "something happened".** In `tickets/work_items_record.rs`
   replace the public `changed`, `changed_for_root` and `refresh` trio with exactly:
   - `read_again(app)` — a read/retry/refused request: invalidates the scan only. Never
     admits recovery, never touches decisions.
   - `write_finished(app, WriteReport)` where `WriteReport { root: PathBuf, started: bool,
     account: AccountEpoch }`. `started` means the write was admitted **and a worker
     actually began for that root** (it may have written). `started == false` behaves
     exactly like `read_again`. `started == true` admits the rescan for `root` only and
     invalidates only that root's decisions — and only if `account` equals the current
     account epoch (see 3); otherwise it behaves like `read_again`.
   - `project_opened(app, root)` / `project_closed(app, root)` — the project-open
     admission rules from round 1 (once per root while any of its designs stays open;
     same-frame close+reopen is not a new open).
   No other function may set an admission or clear a decision. Delete the old functions
   (and the `tickets::work_items_record_changed` wrapper); the compiler then lists every
   caller. `git grep -nE 'work_items_record::(changed|changed_for_root|refresh)\b|work_items_record_changed'`
   must return nothing at your head.
2. **`started` comes from typed results at the place the worker is spawned or its result
   is applied**, never from `is_err()`, message text or a default:
   - record (`save_job`): `Recorded`/landed (`published == true`) → started; refused
     before writing, `NoChange`, `Superseded`, `NotRecorded { published: false }` → not
     started. Root = the record's own root, not `root(app)`.
   - goal and delivery publication (`tickets/goal.rs`): the job's worker thread spawned
     and ran → started; spawn failure, refusal before spawn, stale/closed/sign-in
     refusals → not started. A worker that stopped after starting → started.
   - comparison delivery (`tickets.rs` `ticket_work_items_delivery_confirm`): the typed
     `may_have_written` you added.
   - explicit Recover / lock recover / forced recovery workers and new-project
     initialisation: classify each the same way and list them.
   Put the classification table in the report: caller (path:line) → typed source of
   `started` → root source. A reviewer must be able to check each row against the code.
3. **Admission is bound to the account that earned it.** Keep a monotonically increasing
   account epoch on the Tickets state, bumped on sign-in, sign-out and account switch
   (there is already a place where account transitions clear record state:
   `tickets.rs:479-484`; reuse the live-account check `goal.rs` performs at completion if
   it gives you the same guarantee, and say which you used). A job captures the epoch
   when it is admitted; `write_finished` with a different epoch admits nothing. The
   person can still use the explicit Recover control under the new session.
4. **Decisions carry their root end to end.** The page payload for a pending
   restore/discard prompt includes its root identity; the page offers a prompt only when
   its root is the shown root; the restore/discard/keep handlers take the decision's root
   from the stored decision (never `root(app)`), and refuse if the message names a
   different root or the decision no longer exists. A root-B scan or action can neither
   see, clear nor act on a root-A decision. If the page needs a field, change
   `host.ts`/the view minimally and regenerate the bundle with
   `node desktop/packages/assistant-web/tools/build.mjs --write --mastra ../.dev/work-items-tickets-evidence/mastra`
   then `--check`; never hand-edit `dist/`; run
   `bash ../.dev/work-items-actions-evidence/run-browser.sh "$PWD"` and report any fixture
   assertion that fails instead of editing fixtures.

## Tests first (tests-only commit, behavioral RED on cf607a8)

Fix the two vacuous tests first so they can fail: the same-frame/refresh test must drive a
real scan (`page_state` or `tick`) and assert what the scan did; the record child test
must actually run (assert in the parent that the child executed ≥ 1 test and passed).
Then, through `tickets::receive` / the real completion handlers and following frames, on
real fixtures, each asserting journal file, design bytes, recorded tip and both pending
decisions for **two roots A and B** before and after:
1. Record outcomes one by one (landed; landed-then-unreadable; refused by an existing
   journal; NoChange; Superseded), in A and in B: only a started write admits, only its
   own root's decisions are invalidated, the other root's journal and decisions untouched.
2. Goal and delivery publication: worker thread spawn failure (use/extend the existing
   stall/gate test support to make spawn fail) → no admission; worker started then
   failed/stopped → admission for its root only.
3. In-flight publication worker admitted under account X, account switches (and,
   separately, signs out) before it completes: completion admits nothing; explicit Recover
   under the new session still works.
4. Decisions: with A's prompts pending and B shown, the page state offers none of A's
   prompts; a restore/discard/keep message carrying A's action while B is shown is refused
   and changes nothing in A or B; back on A the prompts are offered and work once.
5. A compile-time or grep-style guard test (in the repo's existing style for such guards,
   e.g. the source-scanning tests under `crates/ui-egui/tests/`) that fails if any file
   other than `tickets/work_items_record.rs` sets an admission or clears a decision, so a
   future call site cannot bypass the entry point.
State for each test whether it was RED on cf607a8 or coverage.

## Process and handoff

Bash, `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4`,
cargo `--manifest-path desktop/Cargo.toml --locked --offline`, no native `--target`.
Logs `../.dev/work-items-actions-evidence/r17-a-fix3-*.log` (clean SHA first, command,
output, real `EXIT=<n>` last; never overwrite earlier logs). After the fix: all
`work_items_record_tests` and `goal_tests`, project default and `--features
test-support`, `-p solidcraft-ui-egui --test locale_ids --test web_text_order` plus your
guard test, wasm check, clippy `-p intcad-project --tests -D warnings`; bundle `--check`
and the browser wrapper if the page changed. Working hashes of changed indexed files in
`desktop/SOURCES.tsv`; `python3 ../.dev/work-items-actions-evidence/inventory-audit.py "$PWD"`
(`stale=0 verbatim_changed=0`); `python3 tests/test_product_attribution.py`;
`git diff --check cf607a8..HEAD`. Append "Fix round 3" to `r17-report.md`: the entry-point
API, the classification table, the grep proving the old functions are gone, per-finding
disposition, tests (RED vs coverage), commands/results, gaps. Commit in milestones.
Clean committed handoff; return status, commits, one-line test summary, concerns. If the
structure above cannot be done without touching something outside R17a, stop and report
the exact obstacle rather than patching call sites again.
