# R17a — read failures and read retries (#93 / #145), checkpoint report

Branch `feat/work-items-desktop-actions`, worktree `intcad-client-work-items-actions`,
clean, local commits only. Base `24aaa8fa3d6a0cb204a62ee61d9cd560bc8893dc`.
Handoff HEAD `1addb27c9c614af90f57b5afd3d2cdfdaee6ed83`.

R17a covers the first three required checkboxes plus Process for this phase. R17b
(text/actions, browser, EN/ZH) and R17c (#170 native baseline) remain.

## Commits

- `43c35d6` — tests-only: real-fixture read-classification tests and test fail hooks
  (`set_test_fail_blobs`, `set_test_fail_partial_clone_after`,
  `set_test_fail_command_after`). No production behavior change.
- `0a684ef` — product: failed reads stay read-only; failed banner/journal reads are
  surfaced; Inspect open is a read; detail probes no longer claim empty success.
- `9d2c7f5` — tests-only: read-retry/journal/stale-message/lock-only tests; the
  restore-confirmation test now requires a read retry to keep the prompt. RED against
  `0a684ef`.
- `f49579d` — product: read refresh never admits recovery or drops decisions; only a
  project open, explicit Recover/Inspect, or an admitted write's rescan may resolve a
  journal/marker; explicit recovery worker and live-lock behavior preserved.
- `87aef84` — `desktop/SOURCES.tsv` working hash for the changed indexed
  `crates/ui-egui/src/tickets.rs`.
- `7303186` — fix: an admitted write's `changed()` rescan is recovery-admitted
  (`a_failed_delivery_rescans_recovery_without_refresh`), while `refresh()` stays a
  pure read.
- `1addb27` — test-only: clippy-clean `?` in the new read-failure hook.

## RED at the tests-only SHAs (product untouched)

First line of each log is the tested SHA, then the command; final line is `EXIT=101`.

- `r17-a-red-read-classification-project.log` @ `43c35d6`, `-p intcad-project
  failed_`: 5 behavioral failures. A real `cat-file` read failure became
  `incomplete`/`recover`; the same for a failed partial-clone probe; failed
  requirement-model, edit-target and destination probes produced no error at all
  (empty picker/list).
- `r17-a-red-read-classification-host.log` @ `43c35d6`, full record-test names:
  failed Inspect open and failed banner open produced no typed error (or a write-style
  `incomplete`); an unreadable journal directory was treated as a legitimate journal
  and recovery ran.
- `r17-a-red-read-retry.log` @ `9d2c7f5`, read-retry/restore-confirm/live-lock:
  4 failures. An accepted refresh auto-recovered the journal; a rejected stale refresh
  did the same; the pending restore confirmation was dropped by a read retry; refresh
  retired a dead writer's marker.

## Green at clean `1addb27`

All logs list the full tested SHA, exact command and `EXIT=0`:

- `r17-a-green-project-read-classification.log` — 8 passed (`failed_`, includes the
  five new real-fixture tests).
- `r17-a-green-read-classification.log` — 3 passed (Inspect open, banner open,
  unreadable journal).
- `r17-a-green-read-retry.log` — 5 passed (accepted/stale retries, deferred save,
  explicit recovery, restore confirmation, live-lock explicit recovery).
- `r17-a-final-project.log` — default mode: 270 unit tests, then 11/18/78/67/17 and
  two single-test suites (doctest and integration boundary) passed, `EXIT=0`.
- `r17-a-final-project-support.log` — `--features test-support`, same totals,
  `EXIT=0`.
- `r17-a-final-clippy.log` — `-p intcad-project --tests -- -D warnings`, `EXIT=0`.
- `r17-a-final-host-targeted.log` — `tickets_ new_project_ record_ contribution_
  requirement_ prefs_ goal_tests record_tests read_tests`: 220 passed, 0 failed,
  `EXIT=0`.
- `r17-a-final-wasm.log` — wasm32 `cargo check -p solidcraft-ui-egui` passed
  (20 pre-existing warnings), `EXIT=0`.
- `r17-a-final-attribution.log` — `tests/test_product_attribution.py`: 14 tests OK.
- `r17-a-final-hash-audit.log` — `HASH_AUDIT=0 checked=51 stale=0`.
- `r17-a-final-hygiene.log` — `git diff --check 24aaa8f..HEAD` `DIFFCHECK=0`,
  status empty.

No browser fixture was edited or run in R17a; no GUI, push, merge, CI or other
worktree.

## Read/write audit

Reads now classified by operation, never by message text:

- `work_items/store.rs` `read_definition`: a failed Git read records
  `Situation::of_git_read` (unknown/retry_read), so a location error cannot offer
  Recover.
- `work_items/panel.rs` `detail`: the partial-clone probe maps through
  `PageError::of_git_read`; requirement-model, volume-requirement, edit-target,
  destination-ref and events probe failures are surfaced as read errors instead of
  `unwrap_or_default()/ok().flatten()`. A `WorkItemsError::Action(Verification)` from
  `edit_target` (for example the task branch is open in another worktree) remains true
  absence — no Edit control, not an error.
- `tickets/work_items_record.rs`: Inspect's bounded store open uses
  `PageError::of_store_read`; a failed banner open sets a typed read error instead of
  clearing the path list silently; `journal_exists` returns `Result`, and a directory
  that cannot be read is a typed read error. Recovery does not run on an unread
  journal, and `store.recover()` failures keep their write-uncertain classification.
- Write paths keep `of_git`: definition/goal publication `BeforeCommit`, checkout
  verification, `save_job`, recovery workers, and the final `branch`/`resolve` reads
  in `new_project_baseline::confirm` after `apply_init_with_identity` (a failed final
  read after an applied write is not a read-only preview).
- `staged_entry` now uses an explicit `--literal-pathspecs` with the plain path.
  The bounded recovery worker previously passed `:(literal)` while the bounded Git
  command forced literal pathspecs, so explicit recovery of an adoption journal from
  the worker silently looked at no index entry. The new explicit-recovery host test
  caught this; the unbounded tick path was unaffected.

## Read retry and recovery admission

- `ticket_work_items_refresh` (the default `retry_read` browser post and the Refresh
  button) calls `work_items_record::refresh`, not `changed`. It re-reads the banner but
  keeps pending restore/discard decisions and does not admit recovery.
- A stale/refused refresh performs no invalidation at all: the banner scan and pending
  decisions stay; the next frames cannot start recovery.
- Only the first scan of a checkout in the page state (“project open”), the page's
  explicit Recover/Inspect dispatch, or a rescan triggered by an admitted write
  (`changed()`, including a failed delivery/record) may resolve an interrupted journal
  or abandoned marker. A read retry cannot.
- Explicit `ticket_work_items_recovery_run`/`lock_recover` and automatic
  project-open recovery are exercised independently; the live-lock test now proves
  refresh does not retire the marker and the explicit action does.
- A journal without a marker that appears after the scan is shown as an interrupted
  write with the Recover control rather than silently resolved.

Preserved: Tickets default off, Assistant/MCP write hold, bounded worker ownership,
failed-write uncertainty, existing registration/record behavior and comparison
`ticket_work_items_read_retry` behavior (not touched in a).

## Test changes

- New project unit tests (real scratch/project fixtures, failing reads injected at the
  Git read boundary only): failed definition read, failed partial-clone probe, failed
  destination probe, failed requirement-model probe, failed edit-target probe. Each
  asserts no tip/design change and a read action, not Recover.
- New host tests: failed Inspect open, failed banner open, unreadable journal
  directory, accepted read retry with journal + pending decision + goal hold +
  deferred save, rejected stale read retry, explicit recovery still resolves.
- Updated host tests: refresh keeps the pending restore confirmation instead of
  clearing it; refresh keeps a dead writer's marker and explicit lock recovery retires
  it.
- Existing `record_recovery_refusal_offers_inspect_and_inspect_recovers` still passes:
  its Inspect dispatch is treated as an explicit recovery request, and its worker
  remains read-only.

## Remaining / deferred to R17b/c

- R17b: visible text/actions agreement, nonretryable NotRecorded wording, record-now
  (`status.path == None`) controls, inventory snapshot retry, Recover disabled while
  running, superseded-design “save again”, browser action delta matrix, keyboard/copy,
  EN/ZH vocabulary, deferred #162 static keys.
- R17c: #170 native New Project preview/confirm localized summary, truthful next step,
  collapsed details and interaction at 1024×720.
- Not covered here: Windows run, real-window acceptance, full combined final suite
  (only affected/final host groups), and no browser fixture evidence.
- The journal-read test uses a non-directory at the journal path (deterministic for
  root and non-root); permission-denied variants were not run.

## Fix round 1 (independent review of `1addb27`)

Base `0ade012a833e78298f1f65d7f713c9fc0455d0e5` (controller merges preserved),
handoff `0cd199041068728171b2d243299a18671dd22f98`, clean local commits.

### Commits

- `2d53a7e` — tests-only: Inspect gates/read, goal read replies, per-root admission,
  archive read failure, optional probe/page view, magic-path `staged_entry` coverage.
  RED logs at this SHA: record 5 failed / 76 passed, goal 4 failed / 91 passed,
  project probe 1 failed.
- `16a3034` — fixes: Inspect never admits recovery or runs before its gates; goal
  Review/History/DeliveryPreview replies call `refresh` (admitted delivery failure and
  publication results call `changed_for_root`); per-root project-open/write admission;
  archive reads use `private_read_path` and propagate errors; optional probes are
  `probeError` (host.ts/view minimally updated and dist regenerated); save_job admits
  only a record that may have written.
- `0bcd335` — inventory working hashes for the four changed indexed files.
- `0cd1990` — test-only correction: the older destination/edit-target tests now assert
  the separate `probeError` instead of `Detail.error` (stronger separation, not weaker).

### `changed` / `refresh` caller table

| Caller | Kind | Call |
|---|---|---|
| `tickets::project_changed` (352) | project change / new root | `changed` |
| `tickets::work_items_record_changed` (public helper, 375; save_job/new-project identity/tests) | data notice; no admission by itself | `changed` |
| `tickets::work_items_record_changed_for_root` (381) | admitted write of one root | `changed_for_root` |
| `new_project_baseline` identity saved (286) | identity config write, no journal | `changed` |
| `tickets::test_pending_recovery` (2223) | injected test outcome, applied by tick regardless | `changed` |
| `tickets` delivery confirm failed/succeeded (2863/2871) | delivery write ran | `changed_for_root` |
| `tickets` delivery confirm fallback without a root (2873) | no root | `changed` |
| `tickets` accepted refresh (3070) and no-snapshot refresh (3076) | read | `refresh` |
| `goal::receive` Review / History / DeliveryPreview / Confirm reply (504→507) | read or pre-write refusal | `refresh` |
| `goal::receive` failed DeliveryConfirm (502) | admitted delivery publication may have written | `changed_for_root(reply_root)` |
| `goal::apply_publication` Publish/DeliveryPublish (570) | admitted publication result | `changed_for_root(publication_root)` |
| `work_items_record` archive restore/keep/discard (711) | write ran | `changed_for_root(root)` |
| `work_items_record` recovery worker start/success (764,804) | explicit recovery | `changed_for_root(root)` |
| `work_items_record` Recover anyway (859) | explicit recovery | `changed_for_root(root)` |
| `work_items_record` lock recovery success (937) | explicit recovery | `changed_for_root(root)` |
| `save_job::complete_record` (575) | record status notice, no admission | `changed` |
| `save_job::complete_record` (578) | only `Recorded { warning: Some }` or `NotRecorded { Incomplete | Interrupted }` | `changed_for_root(reply.root)` |

`save_job` policy: `Recording` before any write, `NoChange`, `Superseded`, ordinary
refusals (`NotRecorded { situation: NotRecorded/Busy/ForeignChanges/... }`), and
`Recorded` without a warning do **not** admit recovery. They were not an admitted write
that left a journal. A completed record whose journal could not be removed and an
uncertain/incomplete record can have written, so they admit only their own root.

### Finding disposition

- **P1(a) Inspect before validation — FIXED.** `tickets::receive` no longer sets any
  admission for `ticket_work_items_record_inspect`; it is always a read, validated or
  not. Only explicit `recovery_run`/`lock_recover`/`recovery_force` and admitted writes
  recover. The old test is renamed
  `record_recovery_refusal_keeps_inspect_read_only_until_explicit_recovery` and now
  proves Inspect leaves the journal, then explicit recovery resolves it.
- **P1(d) goal replies call changed — FIXED.** Review, History (including the stale
  branch), DeliveryPreview and pre-write Confirm replies use `refresh`; the existing
  failed-DeliveryConfirm behavior is preserved with `changed_for_root`.
- **P2(c) failed first store open becomes “first scan” — FIXED.** The automatic
  project-open admission is a per-root set; it is consumed on the real scan attempt,
  before `WorkItems::open`, so a failed open cannot leave a free admission. It is not
  consumed by an already-scanned frame, a worker/defer return, or a read retry.
- **P2(c) one-slot/transient resets — FIXED.** `open_roots` follows designs open in the
  window; `project_open` is added only when a root first opens and removed only when
  every design of it closes. Tab/project switches, hidden panels and no-snapshot
  frames do not reset it. Write admissions live in `pending_recovery` per root and
  survive deferred scans/read retries; another root cannot consume them.
- **P2(f) optional probes hide the goal — FIXED.** `Detail.probeError` carries failed
  volume-requirement, delivery-ref, edit-target and event probes. `Detail.error` still
  means the definition could not be read; the page gates the goal view only on
  `error`. `host.ts`/`WorkItemsView` render `probeError` as its own read notice; dist
  regenerated with the repo tool and `--check` passes.
- **P2(c) archive read failures — FIXED.** `recovery_archives` reads through
  `private_read_path` and returns errors instead of swallowing them; a failed archive
  read leaves both pending decisions and the last verified archives. A clean read scan
  creates no private recovery directory.
- **P3(b) deferred admission — FIXED.** `pending_recovery` is consumed only after a
  successful store open, not by the defer/worker/already-scanned returns. New test
  defers an admitted failed delivery behind a save with a read retry in between and
  expects the journal resolved on the first real scan.
- **P3(d) no-snapshot refresh — FIXED.** The legacy/no-snapshot refresh calls
  `refresh`, leaving no write admission and no decision invalidation.
- **P3(g) tests/name — PARTIAL.** Added unsigned/stale Inspect, save/owner-gated
  Inspect, valid Inspect + explicit recovery, failed first scan, A→B→A, archive read
  failure, no private state on read, optional probe project/page-state, deferred
  admitted write, magic/glob `staged_entry` (coverage: it passes on the unmodified
  product because that fix predates this round). Save-gated/owner-gated use real save
  and stalled recovery workers.

### RED and green evidence

First line of every `r17-a-fix1-*.log` is the tested clean SHA; last is real `EXIT`.

- `r17-a-fix1-red-record.log` @ `2d53a7e` — 5 failed / 76 passed, `EXIT=101`
  (Inspect unsigned/stale, valid Inspect, archive read failure, read scan state,
  optional probe page state).
- `r17-a-fix1-red-goal.log` @ `2d53a7e` — 4 failed / 91 passed, `EXIT=101` (Review,
  History, DeliveryPreview replies; deferred admitted delivery).
- `r17-a-fix1-red-probe.log` @ `2d53a7e` — project probe test, `EXIT=101`.
- `r17-a-fix1-green-record.log` @ `0cd1990` — 81 passed, `EXIT=0`.
- `r17-a-fix1-green-goal.log` @ `0cd1990` — 95 passed, `EXIT=0`.
- `r17-a-fix1-green-project.log` / `-project-support.log` @ `0cd1990` — lib 270
  passed plus the integration suites, `EXIT=0` (the earlier run at `0bcd335` caught
  the two old probe assertions; corrected and re-run clean).
- `r17-a-fix1-green-locale.log` — `locale_ids` 7 + `web_text_order` 13, `EXIT=0`.
- `r17-a-fix1-green-wasm.log`, `-clippy.log`, `-bundle.log` — wasm check, clippy
  `-D warnings`, bundle `--check`, `EXIT=0`.
- `r17-a-fix1-green-browser.log` — repo wrapper, `FAILED_RUNS=0`, `EXIT=0`.
- `r17-a-fix1-green-attribution.log` — 14 tests OK; `-inventory.log` — rows=1319
  checked=1316 `stale=0 verbatim_changed=0`; `-hygiene.log` — diff check 0, clean
  status.

### What was real vs injected

Real: every repo/journal/archive, save/record/delivery writes, the actual review,
history and delivery-preview workers and their replies, explicit recovery workers,
A→B tab switches, Git index paths with `[]`, `*` and `:(magic)`.
Injected boundary only: typed Git read failures through the existing test-support
hooks, stalled recovery workers, and `test_set_pending_archive_decisions` seeding the
two pending decisions for a real listed archive. The decisions are real page state and
are asserted before/after; no recovery write is simulated.

### Remaining gaps

- No behavioural test for the stale-History reply branch (the non-stale History path
  shares the same `refresh` branch; a stale request was not driven through the worker).
- No behavioural close-all-then-reopen test: the per-root close/reopen logic is
  implemented, but the attempted test removed itself before reaching the assertion
  (reopen load frames); A→B→A and failed-first-scan are covered instead.
- No new no-snapshot pending-decision test; the existing no-snapshot refresh test and
  the code path are coverage only.
- No Windows run and no real-window acceptance; browser result is the existing fixture
  wrapper only.

## Fix round 2

Base `b06959f08c5d40ff8fb38f1500fae789ac99c330` (controller cherry-picks preserved),
handoff `4020c8ef1d31be4cf8de76d2cd67c6df60f726c4`, clean local commits.

### Commits

- `31b1197` — tests-only: refused write-shaped messages, may-have-written record
  (`published` JSON), transient no-snapshot decisions, sign-out write admission.
  RED: record 1 failed/81 passed; goal 2 failed/96 passed; project 1 failed.
- `1fa17b4` — fixes: typed delivery `may_have_written`; goal confirmation `Err` is a
  read; record `NotRecorded.published`; per-root decision ownership and `clear()`
  preservation; account transition drops `pending_recovery`.
- `4020c8e` — inventory working hashes for the two changed indexed files.

### Caller table (write started evidence)

| Caller | Worker started? (evidence) | Call |
|---|---|---|
| `tickets` delivery confirm error | only `ComparisonFailure.may_have_written` set after `publish_target_outcome` starts; refused/stale/closed = false | `changed_for_root` if started, else `refresh` |
| `tickets` delivery confirm success | `confirm_delivery_failure` returned Ok | `changed_for_root` |
| `goal::receive` all `Admitted::Reply` (Review/History/DeliveryPreview/refused Confirm/DeliveryConfirm Err) | no job was returned; actual write is later `DeliveryPublish` | `refresh` |
| `goal::apply_publication` Publish/DeliveryPublish | publication job completed on its worker | `changed_for_root(publication_root)` |
| `save_job` | `Recorded { warning: Some }`, `NotRecorded.published == true`, or old `Incomplete/Interrupted` | `changed_for_root(reply.root)`; all else `refresh` |
| `work_items_record` archive restore/keep/discard, recovery worker start/success, Recover anyway, lock recovery | explicit action started/completed | `changed_for_root(root)` |
| project change / identity / test injection / rootless fallbacks | not a journal write for a known root | `changed` |

Only a write that was admitted and actually started for that root admits recovery.
`save_job` refused-before-write outcomes (`NotRecorded` with `published=false`,
Busy/NotRecorded/identity/etc.) do not admit and now call `refresh`; the typed
`published` flag covers a ref that landed before a failed verification read.

### Finding disposition

- **P1 refused/failed delivery confirmation (`tickets.rs`)** — FIXED. The
  `confirm_delivery` path now returns `ComparisonFailure.may_have_written`, set only
  when `deliver_with_review_tracked` reaches `publish_target_outcome`. Signed-out,
  stale/closed comparison, blocked and pre-publication refusals have `false`: they call
  `refresh` and keep decisions. The test-shaped refusal is coverage because the route
  answers some refusals as an already-retired page; the typed plumbing is exercised by
  the project publication code and the real failed-delivery test.
- **P1 goal confirmation (`goal.rs`)** — FIXED. `begin_delivery_change_publication`
  `Err` no longer sets `reply_is_write`; the later `DeliveryPublish` is the admitted
  worker and reaches `apply_publication` → `changed_for_root`. Refused goal confirms
  call `refresh`.
- **P2 record landed/read failed** — FIXED. `RecordOutcome::NotRecorded.published`
  is set in the branch where `update_ref` already returned success and a later
  verification/read failed. The existing real-Git child test now asserts
  `published=true`; `save_job` admits that root. Refused records stay `false`.
- **P2 `clear()` dropped decisions** — FIXED. Restore/discard decisions carry their
  root; `clear` preserves them across transient no-snapshot/no-root frames and hidden
  panels. They end on the person's answer, an admitted write in that root, a verified
  missing archive, or a real root close (`sync_open_roots`). The new host test hides
  the Work Items view for exactly one record tick and re-reads both prompts.
- **P3 account transition** — FIXED. `goal_account_changed` clears
  `pending_recovery`; `open_roots`/`project_open` may stay. Decisions may stay visible
  because acting on them is re-gated by sign-in. Test drives a failed delivery, then a
  real account transition and frames; the journal is not recovered.

### RED and green evidence

- `r17-a-fix2-red-record.log` @ `31b1197` — 1 failed/81 passed, `EXIT=101` (transient
  no-snapshot decisions).
- `r17-a-fix2-red-goal.log` @ `31b1197` — 2 failed/96 passed, `EXIT=101` (account
  admission survives; delivery refusal shape).
- `r17-a-fix2-red-project.log` @ `31b1197` — real landing/read failure lacks
  `published`, `EXIT=101`.
- `r17-a-fix2-green-record.log` @ `4020c8e` — 82 passed, `EXIT=0`.
- `r17-a-fix2-green-goal.log` @ `4020c8e` — 98 passed, `EXIT=0`.
- `-project.log` / `-project-support.log` — 272 lib passed plus 11/18/80/67/17 and
  boundary suites, `EXIT=0`.
- `-locale.log` — 7 + 13 passed; `-wasm.log`, `-clippy.log` — `EXIT=0`.
- `-attribution.log` — 14 OK; `-inventory.log` — rows=1319 checked=1316
  `stale=0 verbatim_changed=0`; `-hygiene.log` — diff check 0, clean status.

No page/dist change this round, so bundle/browser were not rerun.

### Real vs injected

Real: Git repos, publication success/failure, the child process whose ref advances
before `INTCAD_TEST_ACTION_FAIL`, archive/decision state, account transition helper,
and the explicit recovery ticks. Injected only: typed read/publication failure hooks
already used by the suite.

### Remaining gaps

- Stale History reply, another-root write admission and same-frame close+reopen are
  still not behaviourally tested; close-all-then-reopen and post-publication save
  failure remain gaps from round 1.
- The refused `ticket_work_items_delivery_confirm` test is coverage, not RED: the route
  treats some stale selections as an already-retired page. Typed admission is covered
  by code and the real failure/refusal paths that do reach it.
- No Windows or real-window run; no browser fixture change.

## Fix round 2 — test completion

Clean base `4020c8ef1d31be4cf8de76d2cd67c6df60f726c4`, handoff
`cf607a85af74e63139647b7f0deda7fb4c6a7cca`.

### Commits

- `743543f` — tests-only: stale History, A/B write admission, observed
  close+reopen, same-frame close+reopen, hidden/A→B→A/close decisions, host-level
  landed-then-read-failed record and refused record, every refused delivery/goal
  confirmation kind, and account transitions driven twice.
- `cf607a8` — fix exposed by `pending_decisions_survive_hidden_panel_and_root_switch_until_close`:
  the archive check during a scan of root B cleared a pending decision owned by root A.
  Validation now runs only when the decision's root equals the scanned root. Also adds the
  required same-frame close+reopen comment in `sync_open_roots`.

RED at `743543f`: `r17-a-fix2b-red-record.log` — 87 passed, 1 failed, `EXIT=101`
(cross-root scan dropped A's decisions). After `cf607a8`: record 88 passed, goal 102
passed.

### Test completion status (RED = defect found; coverage = passed on 4020c8e)

1. Stale History (`pin_is_selected` false) with pending restore+discard — **coverage**
   (`stale_goal_history_reply_is_a_read_for_the_saved_changes_banner`).
2. Write admission earned in A, scan B, return A — **coverage**
   (`a_write_admission_for_root_a_is_not_consumed_by_a_scan_of_root_b`).
3. Close every A design with a tick, reopen A — **coverage**
   (`close_observed_then_reopen_admits_one_recovery`); same-frame close+reopen — **coverage**
   (`same_frame_close_and_reopen_is_not_a_new_project_open`); code comment present.
4. Pending decisions across hidden panel and A→B→A, gone after closing A — **RED**,
   defect fixed in `cf607a8` (`pending_decisions_survive_hidden_panel_and_root_switch_until_close`).
5. Sign-out and account switch with pending write admission — **coverage**
   (`a_pending_write_admission_does_not_survive_an_account_transition`, both transitions).
6. Host-level landed ref then failed read-back, and record refused before writing —
   **coverage** (`a_record_that_landed_then_failed_its_read_admits_the_rescan`,
   child process with `INTCAD_TEST_ACTION_FAIL=adoption-after-ref`; and
   `a_record_refused_before_writing_does_not_admit_recovery`).
7. Delivery/goal confirmation refusals signed-out, stale context, closed comparison,
   session-blocked — **coverage**
   (`refused_delivery_confirmation_kinds_never_recover`,
   `refused_goal_confirmation_kinds_never_recover`; goal has no comparison, so
   closed-comparison is delivery-only). Each case asserts journal file, saved bytes
   unchanged, and both decisions after later frames.

### Final green at `cf607a8`

- `r17-a-fix2b-green-record.log` — 88 passed, `EXIT=0`.
- `r17-a-fix2b-green-goal.log` — 102 passed, `EXIT=0`.
- `-project.log` / `-project-support.log` — lib 272 passed plus integration suites,
  `EXIT=0`.
- `-locale.log` — 7 + 13 passed; `-wasm.log`; `-clippy.log` — `EXIT=0`.
- `-inventory.log` — rows=1319 checked=1316 `stale=0 verbatim_changed=0`;
  `-attribution.log` — 14 OK; `-hygiene.log` — diff check 0, clean status.

No page/dist change. Real fixtures throughout; refusal tests drive the real routes and
account transitions; the record child uses the existing action-failure hook. Remaining
constraints: no Windows/real-window run, no `intcad-e2e`.

## Fix round 3

Base `cf607a85af74e63139647b7f0deda7fb4c6a7cca`, handoff
`4ff266ca1b1a9c8953ef24dafed019a28ece87a5`, clean local commits.

### Commits

- `613ba26` — tests-only: structural guard, spawn-failure hook, two-root record
  decisions/landing, cross-root page/action refusal, spawn failure, in-flight account
  transition, repaired same-frame and record-child tests. RED: record 3 failed/86 passed,
  goal 2 failed/102 passed, guard 1 failed.
- `79ff713` — structural product change: typed `read_again` /
  `write_finished(WriteReport { root, started, account })` /
  `project_opened` / `project_closed`; old trio deleted; account epoch; decisions carry
  their root and page/action are scoped; `started` derived at spawn/apply sites.
- `b190999` — indexed working hashes.
- `4ff266c` — remove the now-unused action failure hook (clippy).

### Entry point API

`tickets/work_items_record.rs` is the only module that can admit recovery or clear a
decision. `read_again` invalidates the scan. `write_finished` does that and, only for
`started && account == current AccountEpoch`, admits the first real rescan of `root` and
clears only that root's decisions. `project_opened/closed` own the one-per-open
admission. `tickets::goal_account_changed` calls `work_items_record::account_changed`,
which bumps the epoch and drops all old write admissions.

### `started` classification table

| Caller | Typed source of `started` | Root source |
|---|---|---|
| `save_job.rs:591` (`complete_record`) | `Recorded` or `NotRecorded.published == true`; `NoChange`, `Superseded`, refused `NotRecorded` = false | `reply.root` |
| `save_job.rs:434` (worker disconnected) | false (no result) | the record's captured/current root |
| `tickets/goal.rs:577` (`apply_publication`) | `Worker.started` (thread spawn returned Ok); `unavailable` after a started worker = true | publication result root |
| `tickets/goal.rs:515` (Review/History/DeliveryPreview/refused Confirm/DeliveryConfirm) | false | none; `read_again` |
| `tickets/goal.rs:583, :644, :671` (spawn failure/no publication) | false | publication request root or none |
| `tickets.rs:2895/2907` (delivery confirm) | `ComparisonFailure.may_have_written` from `publish_target_outcome`; success = true | typed comparison/current checkout root |
| `tickets.rs:2913, :3110, :3116` (refused/no-snapshot refresh) | false | none; `read_again` |
| `work_items_record.rs:823` archive restore/keep/discard | explicit action completed | decision/archive root |
| `work_items_record.rs:877/918` recovery worker start/result | explicit worker spawned; result keeps its captured epoch | worker/result root |
| `work_items_record.rs:973` Recover anyway | explicit recovery request | shown root |
| `work_items_record.rs:1053` lock recovery result | explicit worker spawned; captured epoch | result root |
| `tickets.rs:355` project change / `new_project_baseline.rs:286` identity / test injection | false | none |

The exact grep required by the brief:

```
$ git grep -nE 'work_items_record::(changed|changed_for_root|refresh)\b|work_items_record_changed'
GREP_EMPTY
```

### Finding disposition

- **P1 `save_job.rs:581` global changed** — FIXED. `report` no longer touches the
  banner; every completed record goes through `write_finished` with
  `started = Recorded || published`, root `reply.root`, captured epoch. Cross-root test
  covers refused and landed records in B with A's decisions.
- **P2 decisions without root** — FIXED. Restore/discard carry root state; `page()`
  serializes only decisions whose root is the shown checkout; handlers take the stored
  decision root, require the sent `root` to agree, and refuse another checkout. The page
  includes the checkout root on restore/keep/discard messages; dist regenerated.
- **P2 publication spawn failure** — FIXED. `Worker` carries `started`; spawn failure
  calls `apply_publication` with `started=false` (read_again), while a started-but-stopped
  worker remains true. Test forces a spawn failure and asserts no recovery.
- **P2 in-flight account switch** — FIXED by account epoch captured at publication
  spawn; a completion under a later epoch admits nothing. Test stalls a publication,
  signs out / switches account, releases it, and keeps the journal and both decisions.
- **P2 vacuous tests** — FIXED. Same-frame now uses real `page_state`; the record child
  is `#[ignore]` with a test-support after-ref failure hook and the parent asserts its
  output contains `1 passed`.
- **P3 guard** — ADDED. `crates/ui-egui/tests/work_items_recovery_guard.rs` scans
  `src/` and fails on old API strings or any admission/decision mutation outside the
  owner module. Guard passes after the change.

### Tests (RED vs coverage at `613ba26`)

RED: `a_record_in_root_b_does_not_drop_root_as_decisions`,
`pending_decisions_are_not_offered_or_acted_on_for_another_root`,
`a_publication_spawn_failure_never_admits_recovery`,
`an_in_flight_publication_does_not_admit_under_the_new_account`, and the guard.
Coverage: stale History, A/B write admission, observed close/reopen, same-frame
close/reopen, hidden/A→B→A/close decisions, signed-out/stale/closed/session-blocked
delivery and goal refusals, explicit/account signing paths, the host landed-read
child (failed only because the test-support after-ref hook did not exist at the
tests-only SHA; the project-level test already carried the product RED in round 2).

### Green at `4ff266c`

- record 89 passed (1 ignored child), goal 104 passed.
- project default 272 lib + suites; test-support 272 + suites; locale 7 + 13 +
  guard 1 passed.
- wasm check, clippy `-D warnings`, bundle `--check`, browser wrapper
  `FAILED_RUNS=0`.
- inventory `stale=0 verbatim_changed=0`; attribution 14 OK; diff check 0.

### Remaining gaps

No Windows/real-window run and no `intcad-e2e`. The page-action root is the shown
checkout; a background root's prompts are not offered by design. Record/host RAF era
paths outside the attached fixtures remain unexercised.

## Fix round 4

Base: `834ea8ef7d78781940393a093aa690a7ddeb54a1`.

| Operation | Source of `started` | Source of checkout |
|---|---|---|
| Record Now, Retry, save record | Spawn refusal is a read. A reply starts recovery only for `Recorded` (with or without warning) or `NotRecorded { published: true }`. A disconnected receiver of a successfully spawned job is unknown and admits. | `RecordTask` pins the root, including Retry; `RunningRecord` owns it independently of the receiver (`desktop/crates/ui-egui/src/save_job.rs:372,430,582`). |
| Goal Confirm publication | Spawn failure is a typed refusal before publication reconciliation. `Recorded` and `Uncertain` may have written; a disconnected protected worker is unknown. Review and preparation are reads for journal admission. | `GoalPublicationJob::root` captured by the protected worker (`desktop/crates/ui-egui/src/tickets/goal.rs:531,542,700`). |
| Delivery undo / one-file restore publication | Same spawn and disconnect handling. `Recorded`, `Uncertain`, and `RecordedNeedsRecovery` may have written. Checked-out failure carries the journal write boundary from `publish_target_tracked` even when the ref did not advance; reading the ref only distinguishes verified-ref and unknown results. | `DeliveryChangePublicationJob::root`, captured before spawn (`desktop/crates/ui-egui/src/tickets/goal.rs:531,542,700`; `desktop/crates/project/src/work_items/panel_history_change.rs:1003`). |
| Comparison delivery | Inline. Only a new `ComparisonDeliveryOutcome::Recorded` or a failure that crossed the tracked journal/ref write boundary admits; replay and refusals are reads. Installed paths are separate from whether delivery wrote. | Typed panel outcome or the comparison's root captured before the inline call (`desktop/crates/ui-egui/src/tickets.rs:2876,2912`; `desktop/crates/project/src/work_items/panel.rs:1645`; `desktop/crates/project/src/work_items/deliver.rs:289`). |
| Explicit Recover, Recover anyway, writer-lock Recover | Shared worker path. No admission on request or spawn failure. A result after acquiring the recovery writer lock may have written, including failure; opening the store or refusing the lock did not reach that boundary. Disconnection after spawn is unknown. | `RecoveryRun` owns the root and epoch selected before spawn (`desktop/crates/ui-egui/src/tickets/work_items_record.rs:958,1028,1114`; `desktop/crates/project/src/work_items/action.rs:2832`). |
| Archive restore / keep / discard | Inline. The tracked calls mark the file/index/archive mutation boundary. Confirmation previews and preflight refusals do not cross it; failure afterward may have written. | Own archive/decision root, verified against sent and shown checkout before opening Git (`desktop/crates/ui-egui/src/tickets/work_items_record.rs:816`; `desktop/crates/project/src/work_items/action.rs:3273,3355,3381`). |
| New Project initialization and repository identity | Inline. `apply_init` delegates to `apply_init_with_identity`; only the latter is called by the window. It creates Git configuration, the baseline ref and index, and no Work Items recovery journal. `set_local_identity` takes the writer lock and writes the local Git config without touching refs, design files, or a journal. Both setup hand-offs reread only; Check again itself only reads; any separately admitted save retry has its own record worker. | The New Project dialog's root (`desktop/crates/ui-egui/src/new_project_baseline.rs:258,301,574,587`; `desktop/crates/project/src/work_items/store.rs:429,438,444`). |

The admission sets, checkout-open tracking, decisions and account epoch are private to
`tickets/work_items_record.rs`; `WriteReport` has private fields. Decisions are keyed by
checkout, so opening B's prompts cannot replace A's. Restore, discard and keep all reject
a missing or differing message root before Git access. A scan can retire only that
checkout's decisions after verifying their archive is gone. The source guard flags
field references and literal `started` reports outside the owner and exercises the same
matcher against synthetic bypasses.

Sign-out, account switch and refused sign-in revoke the epoch; successful sign-in does
not bump it. A signed-out account cannot earn a write admission. The same-account
sign-out/re-sign-in test drives the native lifecycle drain and proves explicit Recover
still works. No-start refusal cannot put the page in an uncertain publication state.
For paths brought through `write_finished`, removal of an existing Recorded notice now
uses the same `started` fact as recovery admission. A refusal changes neither that
notice nor the recovery state. The remaining R18 review fixes are independent.

### RED and coverage

- `c41ebe9f` was the tests-only commit (including a test-support worker hook). On the
  dispatched base: record 87 passed, 6 behavioral RED, 1 ignored child; goal 117 passed,
  2 behavioral RED; guard matcher self-check passed and its repository scan was RED.
- Record RED: clean B record left B's prompts; real worker Git read failure recovered
  the unrelated journal; disconnected worker did not admit its checkout; force resolved
  synchronously; failed lock recovery left the old prompts; cross-project archive messages
  reached the archive operation. The published-then-read-failed child was passing
  coverage. `018b096c` strengthened the two-root test to drive both real prompts in
  each checkout.
- Goal RED: goal and delivery-change spawn refusals made uncertain page state. The
  same-account lifecycle round trip was passing coverage. The first post-fix run exposed
  a duplicate test request ID on retry; `e1f8f1ac` uses new IDs for the second attempt.
- `6adaea64` corrected the worker/outcome truth table; `984abd26` made the admission
  fields and epoch private; `72d745ec` enforced the decision checkout.

### Handoff

Clean R17a endpoint: `1b3602e2b40e5c8bcd845822df85ff879d7591ae`, the standalone
inventory hash update. Clippy found an unnecessary `bool::then` closure; `952142f`
replaced it with `then_some` and the strict rerun passed. The initial hash commit
`a96782f` was reverted by `c7f0a7e1` and reapplied at the endpoint to keep the final
commit hash-only without rewriting history.

- Separate host suite results: record 93 passed (1 ignored child executed by its
  parent); goal 119 passed; read 10 passed. The same-account lifecycle test passed
  again in isolation after pinning the original fixture account label.
- Default and test-support project suites passed (272 library tests each plus
  integration suites and subprocess coverage); locale, web text order and recovery
  guard passed; wasm check exited 0 with warnings; strict project clippy exited 0.
- Bundle `--check`, inventory `stale=0 verbatim_changed=0`, attribution, and
  `git diff --check 834ea8ef..HEAD` exited 0. The retired API grep returned no matches.
- Logs: `r17-a-fix4-red-final-*`, `r17-a-fix4-red-guard.log`,
  `r17-a-fix4-green-*`, `r17-a-fix4-final-*`, `r17-a-fix4-handoff-*`.
  No page source or dist changes, so the browser wrapper was not needed in R17a.
  No real-window, Windows, or E2E validation. Several single-operation tests use one
  checkout; the cross-root archive and record tests exercise the distinct checkout
  state. No forced OS thread-spawn failure outside the existing publication hook.

## Fix round 5

Base `32d6cc20fc18fbb94d47b108d2de8b5b70ef6ad6`. Tests-only commit:
`3faa8cf`. The recorded RED runs started on that clean commit. Record: 91 passed,
three behavioral REDs (worker failure handed to the wrong test worker,
equivalent-root archive action declined, and current-root/foreign-action sent
to the wrong archive lookup), one ignored child. Goal: 126 passed, one
behavioral RED (an old account's genuine goal write erased the new receipt).

- **Root identity:** the host's `RootKey` is built by one constructor, captures
  the canonical ordinary path with unresolved suffixes kept on missing paths,
  and uses the project path helper's Windows case and separator rules. The
  actual filesystem spelling is retained for Git and file operations. Record
  decisions, open/close admission, deferred scans, errors, notices, goal
  publication holds and write reports use that key. The page gets its root
  from the same captured checkout. A moved/missing directory is not offered;
  an observed disappearance retires its old recovery state. Separately owned
  comparison reload scheduling was left intact.
- **Archive actions:** the host checks the sent and shown checkout keys, then
  searches both decision maps by action before opening Git. If an action has
  decisions in more than one checkout, only the shown checkout's entry can
  match. With no decision entry, the normal archive-list action proceeds and
  the existing Git/worktree guards still apply.
- **Construction and epoch:** `WriteReport` fields and the bool-taking
  implementation are private. Record receives the typed record outcome or
  channel disconnection; goal and delivery receive their native outcomes;
  comparison receives the actual returned receipt/replay/refusal; contribution
  receives its own completion; other panel writes carry `CompletedPanelWrite`,
  which is constructed inside the project crate from a fresh write. Public
  open/close hooks check the live designs. The source guard scans owner
  visibility as well as bypass construction, mutation and raw comparisons,
  with synthetic bypass checks. An old account's report returns before read
  invalidation, decision change, admission, or removal/replacement of the
  current receipt. It can add its own terminal fact; a successful old recovery
  still reconciles installed files without releasing current holds.

### Intermittent hold assertion

This was a test defect. The original test armed a process-wide atomic
`TEST_FAIL_NEXT_RECOVERY`, then parked A's worker before that worker read the
atomic. Another recovery worker could consume the flag first. A then ran real
recovery successfully and the `Ok` branch correctly cleared A's hold. The
automatic scan releases holds only after a nonempty successful recovery
outcome; the explicit poll releases them only on a typed `Ok`, while its
`Err` branch keeps the hold and records the error. There was no failed result
being treated as success in this sequence.

The test now keeps A parked until another real checkout B has completed its
recovery. It intentionally reproduces the old failure, independent of machine
scheduling. The forced failure and gate are transferred from the owner thread
to the specific worker at spawn. The assertion is retained, and the test also
checks B did not inherit A's failure and that a later successful A recovery
does release the hold.

`r17-a-fix5-stress-recovery.log`: 12/12 repetitions of that controlled
worker/poll ordering on clean `6126eab`; the full record suite passed as well.
This used the built Cargo test binary from the same commit and a deterministic
park/release boundary, not a probabilistic CPU-load test.

Additional Part A coverage uses real checkouts: a symlinked design with a
late publication and a deferred journal scan, a moved checkout, same-action
decisions in two checkouts, and refusal to grant an unopened checkout automatic
recovery. `67f9d8e` added the project manifest ID to the checkout key to detect
replacement at the same path. The tests-only follow-up `ad9ec40` exposed that
the already-open design could still grant the replacement a scan
(`r17-a-fix5-red-replacement.log`, exit 101); `b536235` revoked that automatic
admission. The full host suites passed on `b536235`: goal 130, record 96
(one ignored child), and read 10.

Root comparison audit: `git grep -nE '\b(root|shown_root|checkout_root)\s*(==|!=)|(==|!=)\s*(root|shown_root|checkout_root)\b' -- desktop/crates/ui-egui/src/tickets.rs desktop/crates/ui-egui/src/tickets desktop/crates/ui-egui/src/save_job.rs`
found no matches. The Unix symlink and portable `.git/..` spelling were
exercised; native Windows path spelling was not run on this Linux host.

Part A ends at `277d11704a98e76a30a41013b785ec24c8aacbd3`, an inventory-only
commit after `b536235`. The endpoint passed attribution, inventory
(`stale=0 verbatim_changed=0`) and `git diff --check` from the dispatch base.
All required checks passed: both project modes and the locale, web-text and
recovery guards in `r17-a-fix5-verified-*.log`, and wasm and project Clippy
with `-D warnings` in `r17-a-fix5-endpoint-*.log`.

Scope of the pre-Git refusal: it precedes the archive handler's `Git::open`
and lookup. The shared Tickets dispatch calls `observe_work_items` first;
if a normal saved-changes scan is due, that observer can still access the
shown checkout before the archive handler rejects the message. The tests
verify the archive-specific refusal and that neither checkout is altered;
they do not prove the literal “before any Git access” rule for a frame with
a due scan.

## After round 5

Dispatch base: `b8a8b5e991f8cfda8944aa4cdfcdb920cf8bf5dd`. The unchanged
New Project test reproduced on that clean commit (`r17-a-regress-red-new-project.log`,
exit 101). The dialog kept its failure correctly. On the next Tickets
observation of the moved directory, `RootKey::is_current` returned false
because the path did not exist, `checkout_replaced` called `project_changed`,
and that function unconditionally set `work_items_setup_error` to `None`.
This is the same failed-read-as-replacement defect as the re-review P3.

Tests-only `4ab8040` also demonstrated the stale panel goal hold, a restore
whose Git commit existed but whose terminal notice was lost during a
malformed-manifest interval, the silently discarded old-account warning,
and the synchronous identity probes in frame code. Those are behavioral
REDs (and a structural guard RED) on the clean tests commit; see
`r17-a-regress-red-goal_tests.log` and `r17-a-regress-red-locale-guard.log`.

The owner now requires a valid manifest with a different ID before it retires
a known checkout. Missing, unreadable, and malformed manifests all produce
`Unknown`. The cached checkout, setup error, and keyed state remain; page
notices and mutation controls are gated, and an admission rechecks the
identity before starting. A first successful read of an initially unreadable
manifest establishes the identity without retiring a checkout. Project
creation and attachment stage `.intcad.new` before publishing `.intcad`;
the staging manifest does not count as established identity. Started
reports, protected goal/delivery completions, and typed recovery settlements
wait for positive identity before reconciling. The recovery test also checks
that the unreadable interval keeps the goal hold and queues no reload; after
the original manifest returns, the hold is released and A's reload is queued
while B remains shown. The existing New Project test was not changed.

On a proven replacement, `retire_checkout` clears the old checkout's
admissions, pending decisions, notices, errors, record status, pending
reloads and owner/panel holds, including the panel's goal, delivery and comment
holds. A live tab whose directory was replaced does not count as a new
project-open admission. Keeping the last verified identity per path also
lets a later reopen recognize a different project behind that path.

Root-identity filesystem calls are now on specific boundaries:

- `sync_open_roots` compares the in-memory set of open design paths. Only
  newly discovered paths call `Project::locate`, canonicalize, and read the
  manifest. The set change updates a revision and computes a single root
  set for the open/close hooks. Explicit project setup can invalidate a
  previously unresolved path.
- Externally changed manifests do not change the open path set. One
  background worker samples captured open keys and deferred completions
  at 500 ms intervals in steady state. The owner discards a sample if a
  newer path-set revision or synchronous proof has superseded it.
- Explicit Tickets actions, worker settlement and a due write-admitting
  scan verify the manifest at their boundary. The shown checkout, notice
  and record page use the cache. The pending-reload pump matches cached
  path spellings rather than canonicalizing the current root on each tick.
  Unrelated Git reads and design-file reload checks retain their own I/O.

On `dafad7565fc94c2fe1612b15fc886363019d407a`, all nine separate host
filters passed: goal 135, Work Items record 97, read 10, New Project 48,
Tickets 83, record 100, contribution 15, requirement 2, preferences 4.
The Work Items record and record filters both include the same intentionally
ignored child test. The bundle matched the pinned build and the unchanged
browser wrapper passed 18/18. See `r17-a-regress-final-*.log`.
Both project modes, locale/web-text/recovery guards, the MCP write-hold
test, wasm, strict project Clippy, and the desktop/CLI check passed as well.
Attribution, inventory (`stale=0 verbatim_changed=0`), and
`git diff --check` from the dispatch base passed on
`5ece8065d7697161a8e32a4eaeb3265d386101d3`, the inventory-only endpoint.

The one full `cargo test -p solidcraft` run at that endpoint reported
652 passed, 3 failed, 1 ignored (`r17-a-regress-endpoint-whole-host.log`,
Cargo exit 101). Its failures exactly matched the controller's known list:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

No new whole-host failures. The original New Project test passed in both
the `new_project_` filter and the whole binary. Native
Windows was not run; external identity changes are observed asynchronously
in steady state, with synchronous checks at admission and settlement.

## Deferred results

Base: `a19753b0f0a1f18f6752db8ad259b3c35c171772`. The clean tests-only
commit `72afe79` reproduced five failures: restore and undo released
ownership when the worker slot cleared, the deferred restore displaced a
newer same-account receipt, a deferred recovery lost its busy guard, and a
record job parked before its Git open advanced the replacement's HEAD.
See `r17-a-deferred-red-{goal_tests,work_items_record_tests}.log`.

`unsettled_writes` covers active publications and recovery, their deferred
results, and deferred journal-capable reports. Save and edit checks use
destination membership across all such roots. The existing busy predicates
and Work Items admission checks use the same ownership. A deferred result is
applied and any reload queued in the same owner call, so the reload guard
takes over before a subsequent frame can write. A positively verified
replacement ends ownership of that checkout. A queued reload also stays
pinned while its identity is unknown. The save status explains the wait in
English and Chinese; the Save As picker can offer an outside destination,
which the actual save route independently checks. Automatic Files copies
that accompany deleting a source stay guarded.

The formal first delivery is synchronous in the native comparison handler:
it installs the files and queues their reload in the same call. The test
makes the folder unreadable with that real delivery's reload queued. Undo
and restore use the post-layout publication worker; their tests wait for it
to install bytes, make the manifest unreadable before owner settlement,
and drive the owner and reload frames with save and edit assertions. Recovery
drives the real owner and reload with an injected typed installed-path
result. The outside-copy test writes a real file while the original checkout
is still owned and checks that its installed bytes are unchanged.

The owner stamps completions when it receives them, before checking whether
they can settle. The stamp supplies the notice time and a monotonic ordering
key. A newer same-account receipt (or its removal) stays authoritative;
warnings are displayed by completion sequence. Account epochs still protect
newer-account results at same-target replacement and when space runs out.

Record workers compare the Git root and valid project ID to the checkout
stamped at admission, including on snapshot retry, before writing. Recovery
checks the store it reopened. Admission-bound goal and delivery workers
check before running their publication, and contribution start verifies
before its writer lock and after reopening the store. A mismatch is a typed
checkout-changed refusal. These checks are before-write proofs, not an
atomic filesystem lease against subsequent external directory changes.

**Plain native File → Save.** The ordinary save uses the open session's
path and writes a scratch copy of that session's current design through
the Engine save command. The Work Items guard checks whether an admitted
write or reload owns the destination. It does not compare the destination's
manifest ID to the project originally opened by that session. The optional
record snapshot is captured after the file write. The special third-result
editor separately checks its assigned scratch file; that is not ordinary
Save. Saving into a replacement folder with no Work Items write or reload
owning it is pre-existing native path-based behavior, outside this change.

`7c38c08` added ownership and completion stamps. `f921f16` preserved the
existing command-refusal wording and the Files bulk-copy source guard after
the first green attempt caught both compatibility issues; it also added
explicit delivery/recovery reload-handoff coverage. The existing wording
and source-guard tests were retained.

On clean `f921f16`, all nine host filters passed: goal 139, Work Items
record 98, read 10, New Project 55, Tickets 83, record 101, contribution
15, requirement 2, and preferences 4. The two record filters include the
same intentionally ignored child. Both project modes, locale/web-text/
recovery guards, MCP write-hold, wasm, strict Clippy, desktop/CLI check,
the bundle check and all 18 browser runs passed. The attribution,
inventory (`stale=0 verbatim_changed=0`) and dispatch-base diff checks
passed at `5e7cdccbbd276f68627585131b18309ec9a52453`, the inventory-only
endpoint. Evidence: `r17-a-deferred-*.log`.

The single whole-host run at the endpoint reported 664 passed, 3 failed,
1 ignored (Cargo exit 101). The failure names match the known list exactly:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

No new whole-host failures. Native Windows was not run.
