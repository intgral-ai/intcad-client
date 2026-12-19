# R22 — close the Assistant sign-in guard and MCP hold gaps

Status: DONE_WITH_CONCERNS (item 4 left as a report by the brief's "otherwise report"; no real
window/route, and the project suite fails in parallel on this machine but passes serially).

Checkout: `/home/hyjing/Code/intgral/intcad-client-wi-p2t3`
Branch: `feat/work-items-r22` (local only; no push, merge, CI, GUI or `intcad-e2e`)
Base: `f0d104f629aa97f0fa7987df45978f5f7db3b0d4`
Handoff HEAD: `2450ebcd`, working tree clean.

## Commits (oldest first)

| commit | milestone |
|---|---|
| `bedf6f7a` | tests: hold refusals release the admission exactly once (RED) |
| `f4f3dd6f` | fix: release a held admission the window queue refuses |
| `3424f731` | tests: unknown record ids are writes; reads keep their outcome (RED) |
| `187df6fb` | fix: classify record commands once and deny unknown ids |
| `eb0fd525` | tests: MCP holds fetch, unknown record ids and bare script (RED) |
| `ccd97b76` | fix: MCP uses the record classification and walks bare script |
| `9db1f3e8` | tests: refused writes leave the real project unchanged |
| `dcff2331` | tests: signed-out panel writes leave the project unchanged |
| `08621939` | tests: the Assistant branch's record reads stay open over MCP |
| `f89f2e08` | style: trailing blank line |
| `5999dc4e` | sources: hashes |
| `78a6cac6` | tests: exact dispatch outcomes without a chat turn |
| `c2aabdac` | sources: re-index after the exact-outcome change |
| `21f2e53c` | tests: exact refusal text for unadmitted and panel writes |
| `2450ebcd` | sources: re-index the exact refusal assertions (last commit) |

## Safety floor

No route was opened and no default changed. The desktop still has no executor for
`intcad_project::command::execute`; `control.rs` `engine.execute` reaches only the Engine registry.
Everything below strengthens a guard for a future window-bound route. `prefs.part_tickets` stays
on by default (unchanged, covered by `prefs_tickets_tests`).

## Item 1 — queue refusals leaked an admitted operation

Cause: `agent_chat::hand_over` takes `control::admit_once` before `app.control_held.push_back`
(`crates/ui-egui/src/agent_chat/mod.rs:2898-2902`). At the queue pop, both refusals dropped the
request: cancelled chat at `crates/ui-egui/src/lib.rs:3758` and the `execution_guard::admit` error
at `:3762` (base line numbers) replied and `continue`d without `release_unstarted`.

Change: both branches now release exactly once (`crates/ui-egui/src/lib.rs:3758-3766`):
- cancelled chat: `control::release_unstarted(self, &mut req)` (same `UnsafeToStart` as
  `run_control`/`pump_tools`);
- guard refusal: `control::release_unstarted_with(self, &mut req, error.release_code())`, where
  `GuardRefusal::release_code` maps `SignInRequired` to `AuthRequired` and every other local
  pre-dispatch refusal to `UnsafeToStart` (`crates/ui-egui/src/execution_guard.rs:48`).
`release_unstarted_with` checks `work_started`, takes `req.admission` and clears the scope, so a
second path cannot release it again; a request with no admission is a no-op. The reply is still
sent first.

Tests: `assistant_ticket_writes_tests::a_cancelled_held_request_releases_its_admission_once` and
`::a_sign_out_before_the_held_pop_releases_the_admission_once` (`apps/solidcraft/src/
assistant_ticket_writes_tests.rs:214,236`). The test-support hook `control::test_hold_chat_request`
(`crates/ui-egui/src/control.rs:883`, feature `test-support`) builds the exact post-approval state:
`trusted_mastra` request, chat turn, `execution_guard::admit`, `admit_once`, push to the window's
`control_held`. The test installs a release-counting `BillingPort` and a held-operation
`AccountService`. RED: both failed with `released ... left: 0, right: 1` while the reply was the
expected CANCELLED/AUTH_REQUIRED. GREEN: release count 1, second `drain_control` keeps it 1, and a
never-admitted request stays 0.

## Item 2 — unknown record ids were not writes; reads list drifted

Cause: `execution_guard::record_write` returned `None` when `intcad_project::command::find`
returned `None` (base `execution_guard.rs:190-194`), so `ticket.archive`,
`work_item.new_write`, etc. passed the signed-out guard; `work_item.gate` and
`work_item.open_decisions` would be refused as writes.

Change: one table in `crates/project/src/command/mod.rs:66-143`:
- `RecordAccess { Read, Write }` and `RECORD_COMMANDS` (`:79`);
- `record_access(raw)` (`:119`) resolves a registered spelling through `resolve_id` (trim +
  ASCII case fold) or, for an unknown id, uses the same trim/lowercase spelling; only
  `ticket.`, `goal.` and `work_item.` areas are in scope; an id in scope missing from the table
  is `Write` (deny by default);
- `record_write(raw)` (`:138`) returns the id to name when it writes.
`execution_guard::record_write` now delegates (`:191`); `first_record_write` keeps the wrapper
walk and returns the canonical/denied spelling (`:202`). `check_assistant_record_write` uses it
before the unguarded return (`:225`). The window guard's own hardcoded read list is gone; MCP uses
the same table (item 3), so the two routes cannot drift.

The drift test `command::tests::every_record_command_is_classified` (`:175`) walks
`project::COMMANDS + ticket::COMMANDS + work_items::COMMANDS`, requires every record-prefixed id
to appear exactly once in `RECORD_COMMANDS`, rejects duplicates, and allows only the two
Assistant-branch ids that are not in this registry yet. A new registry command fails this test
until classified.

Classification table (id → R/W → evidence):

| id | access | evidence |
|---|---|---|
| ticket.list | Read | `command/ticket.rs:163` `list` reads the store |
| ticket.inspect | Read | `ticket.rs:171` `inspect` reads the ticket/goal record |
| work_item.list | Read | `command/work_items.rs:107` `list` discovers refs |
| work_item.inspect | Read | `work_items.rs:134` `inspect` reads item/events/tips |
| work_item.history | Read | `work_items.rs:554` `history` reads refs and delivery receipts |
| work_item.verify_volume | Read | `work_items.rs:315` `verify_volume` recomputes/compares stored evidence |
| work_item.init_preview | Read | `work_items.rs:263` `init_preview` returns a `InitPlan`, "writes nothing" |
| work_item.migrate_preview | Read | `work_items.rs:388` `migrate_preview`, preview only |
| work_item.gate | Read | not in this registry; Assistant branch read (review A table), listed ahead |
| work_item.open_decisions | Read | not in this registry; Assistant branch read, listed ahead |
| ticket.create, ticket.draft, ticket.edit, ticket.update | Write | `ticket.rs:57-92` create/edit/update ticket files |
| goal.create, goal.update | Write | `ticket.rs:93-110` create/edit goals and rounds |
| work_item.create, comment, edit, check, measure_volume, init, migrate, integrate, integrate_cancel, integrate_publish, deliver, revert, restore, publish, commit, recover | Write | `work_items.rs:21-83` each commits/updates refs or files |
| work_item.fetch | Write | `work_items.rs:637` calls `transport.rs:56` `git fetch --prune +refs/heads/task/*:… +refs/heads/work/*:…` |

Tests: `unknown_record_ids_are_writes_in_every_shape` and
`bare_script_wrappers_find_record_writes` were RED before the fix (the reply was today's
`unknown command ...`, not AUTH). `record_reads_stay_open_signed_out_with_todays_exact_outcome`
and `non_record_prefixes_are_not_writes` were coverage (passed before and after; they pin the
exact current outcomes and stop the fix over-blocking `tickets.archive`/`project.archive`).
The drift test is new coverage that could not exist before the table.

## Item 3 — MCP hold missed fetch, bare script and unknown ids

Cause: `crates/mcp/src/document_guard.rs:102` held a fixed 22-id list via `find`, had no
`"script"` arm, and returned `None` for unknown ids.

Change: `held_ticket_write` (`document_guard.rs:104-132`) now uses
`intcad_project::command::record_write` at every walked id, so `work_item.fetch`, the eight new
writes and unknown `ticket.*`/`goal.*`/`work_item.*` ids are held, and the Assistant-branch reads
stay open. The walk has the same arms as the window guard (`engine.execute|command|execute`;
`engine.batch|batch|engine.script|script`; array or `commands`; depth 32). `unsupported(&id)` at
the guarded call sites and the batch preflight in `tools.rs` take the owned id.

Tests in `crates/mcp/tests/ticket_write_hold.rs`: `remote_holds_fetch_and_unknown_record_command_ids`
and `bare_script_wrappers_are_held` were RED (requests reached the peer path; no held-write
message); `reads_and_non_record_prefixes_are_not_held` is coverage. The four pre-existing negative
tests are untouched and still pass.

## Item 4 — cached account view (reported, not changed)

The guard still trusts the cached `AccountView.signed_in`/non-empty label. There is no live
authority check in the guard path: `save_job::signed_in_writer` (`crates/ui-egui/src/save_job.rs:725`)
calls `tickets::pass_host` (`crates/ui-egui/src/tickets.rs:1711`), which reads
`account::State::view` (`crates/ui-egui/src/account/mod.rs:590`) — explicitly the cached snapshot,
which never calls the port. Neither `tool_blocked` nor the pending-sign-out flags are consulted.

The desktop composition fails closed in practice: `DesktopAccountPort` sets
`AccountView { sign_out_pending: true, ..AccountView::unavailable() }` (signed_in false) when a
sign-out starts (`apps/solidcraft/src/account.rs:2320`), and `account::poll` runs
`process_actions` then `drain_account_lifecycle` (`:3024-3025`) before `SolveApp::logic` reads the
control queue, so the cached view and commit authority change in the same tick as the action.

Exactly what could pass: any `AccountPort` (a custom/non-desktop host, or a port that raises a
lifecycle event later) that answers `view()` with `signed_in=true`, a non-empty `account_label`,
and any of `sign_out_pending`, `sign_out_recovery`, `sign_out_error`, or a queued
`LifecycleEvent`, until the next `process_actions` adopts a new view. `tool_blocked` alone is not
a fix: `CreditsExhausted`/other tool blocks are unrelated to the no-credit ticket writes and would
wrongly refuse a signed-in person. A live check means calling the port or the commit authority
from the guard, i.e. restructuring account handling, so per the brief it is reported instead.

## Item 5 — tests prove a blocked write, not only a decision

`apps/solidcraft/src/assistant_ticket_writes_tests.rs` now:

- builds a real project (`project_fixture`, `:299`) with legacy tickets, an initialized Work Items
  repository, one Work Item and its comment history; `.intcad/` is included in the snapshot;
- uses every write id in the table (`writes()`, 24 entries incl. a respelled `TICKET.Update`), and
  every wrapper shape (`shapes`, `:419`): execute, command alias with `id`, with
  `expectedDocument`, batch, batch+expected, execute-of-batch, batch-of-execute,
  batch-of-execute-of-batch, `engine.script` object/list, bare script, bare script as a batch step,
  bare script inside a script;
- signed out (and no port / unnamed), every write × every shape is exactly `AUTH_REQUIRED`
  (`:452`), with a recursive file/dir snapshot (excluding only `.git/`, whose refs/HEAD/status are
  read separately) byte-identical afterwards (`project_evidence`/`assert_unchanged`, `:354,383`);
- reads signed out have exactly today's outcome (`:729`), guarded and unguarded;
- a mixed read+write batch, nested and as a script, is exactly `AUTH_REQUIRED` (`:469`);
- the preview `hand_over` copy (`:489`) uses `agent_chat::test_preview_hand_over`
  (`agent_chat/mod.rs:2914`), which starts the real preview state and calls the real private
  `hand_over`, so the preview branch's `check_assistant_record_write` is exercised for every write;
- signed in, every write has exactly today's outcome (`:552`): `ticket.create`/`draft` are
  `UNSUPPORTED_CAPABILITY`; a guarded `work_item.*` write is `UNSUPPORTED_CAPABILITY`; every other
  write is the engine's exact `unknown command …` (spelling suggestions included per id); and no
  request without a chat turn is refused by the sign-in rule (`:565`), with the same exact
  outcomes.

These are coverage, not RED: the known write ids were already refused signed out. The behavioral
RED for the newly-closed class is item 2's unknown-id/bare-script tests. The project snapshot
proves no file, ref, HEAD or work-tree entry changed, which the old decision-only tests never
checked.

## Item 6 — Tickets shown by default / panel writes

`prefs_tickets_tests` already covered: a fresh profile shows the entry and does not open the panel;
an explicit off survives save/load (and an earlier build's off is kept). Added
`signed_out_panel_writes_are_refused_and_the_project_is_unchanged` (`:289`): on a real Work Items
project, with a live page context, each narrow panel write message
(`ticket_work_items_record_retry`, `_record_now`, `_recovery_run`, `_lock_recover`,
`_recovery_force`, `_recovery_restore`, `_recovery_keep`, `_recovery_discard`) is refused with
"sign in to …"; `save_job::retry_record` refuses with `RefusalReason::SignIn` and
`save_job::record_now` with its sign-in message; the project files (incl. `.intcad/`), refs,
work-tree status and HEAD are unchanged. This is coverage; the rule already existed.

## Wrapper shapes and where each is walked

| shape | window guard (`execution_guard::first_record_write`) | MCP (`document_guard::held_ticket_write`) |
|---|---|---|
| `engine.execute` / `command` command | method, then `execute_command` → recurse `params` | same via `execute_command` |
| bare `execute` wrapper step | `"execute"` arm | same |
| `engine.batch` / `batch` | `commands` array, each `batch_step_command` | same via `batch_command` |
| `engine.script` | object `commands` or array | same |
| bare `script` | `"script"` arm | `"script"` arm (added) |
| nested any of the above | recursive, depth >32 ⇒ `command nesting` (write) | recursive, depth >32 ⇒ `command nesting` (write) |
| `expectedDocument` variants | checked before the doc-stamp branch | MCP checks guarded shape; hold runs before `validate_request` |
| unknown `ticket./goal./work_item.` id | `record_write` denies by default | same table |

## What each actor can do with Tickets on by default (tests cited)

| actor | signed out | signed in |
|---|---|---|
| person, rail/panel | sees Tickets (default) and reads; narrow page write messages refused by `panel_write_allowed`; project byte-identical (`prefs_tickets_tests::signed_out_panel_writes…`, `a_fresh_install…`) | panel rule allows the page write (`the_visible_entry_does_not_lift…`, `the_panel_write_rule_is_unchanged`); real record/goal suites pass |
| in-app Assistant | every write id in every wrapper and in the preview copy is `AUTH_REQUIRED`; no file/ref/status change; reads still run with today's exact outcomes (`assistant_ticket_writes_tests`) | sign-in rule passes; today dispatch still refuses (`UNSUPPORTED_CAPABILITY` or exact `unknown command`); no route exists, project unchanged |
| MCP client | record writes incl. `work_item.fetch`, unknown ids and bare `script` are held before a peer; reads (`ticket.list`, `work_item.history`, `work_item.gate`, `work_item.open_decisions`) are not held; non-record prefixes unaffected (`ticket_write_hold.rs`) | the hold is sign-in independent: all record writes are still held before contacting a peer; reads pass the hold |

## Checks (logs under `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/`)

All cargo runs used `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target
CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no native `--target`.
Each log starts with the commit, dirty count and full command, and ends with a real `EXIT=`.

| log | result |
|---|---|
| `r22-item1-red.log` | 2 failed for the release count only (reply already AUTH/CANCELLED) |
| `r22-item1-green.log` | 2 passed |
| `r22-item2-red.log` | 2 failed (unknown ids/bare script reached dispatch), 2 coverage passed |
| `r22-item2-green.log` | 4 passed; project `command::tests` 2 passed |
| `r22-item3-red.log` | 2 failed (fetch/unknown, bare script), 5 existing/coverage passed |
| `r22-item3-green.log` | `solidcraft-mcp`: 1 unit test + 7 integration tests passed |
| `r22-item5-green.log` | `assistant_ticket_writes_tests`: 15 passed |
| `r22-item6-green.log` | `prefs_tickets_tests`: 10 passed |
| `r22-check-prefs.log` | `prefs_`: 13 passed |
| `r22-check-prefs-final.log` | `prefs_tickets_tests`: 10 passed (final HEAD) |
| `r22-check-assistant.log` | `assistant_ticket_writes`: 15 passed (final HEAD) |
| `r22-check-tickets.log` | `tickets_`: 93 passed |
| `r22-check-goal.log` | `assistant_web::goal_tests`: 117 passed |
| `r22-check-record.log` | `assistant_web::work_items_record_tests`: 89 passed, 1 ignored |
| `r22-check-read.log` | `assistant_web::work_items_read_tests`: 10 passed |
| `r22-check-mcp.log` | `-p solidcraft-mcp`: 1 + 7 passed |
| `r22-check-ui-integration.log` | `--test locale_ids --test web_text_order --test account_entry --test work_items_recovery_guard`: 80 + 7 + 14 + 1 passed |
| `r22-check-project.log` | parallel: 241 passed, 33 failed (child-process/Git-helper tests, `NotFound` on their outcome files) |
| `r22-check-project-serial.log` | rerun once with `--test-threads=1`: 274 + 11 + 18 + 80 + 67 + 17 + 1 passed, 26 ignored total; EXIT=0 (the parallel failures are outside this diff) |
| `r22-check-native.log` | `cargo check -p solidcraft -p solidcraft-cli`: EXIT=0 |
| `r22-check-wasm.log` | wasm check: EXIT=0 |
| `r22-check-attribution.log` | 14 Python tests OK |
| `r22-check-inventory.log` | `rows=1321 checked=1318 stale=0 verbatim_changed=0`, EXIT=0 |
| `r22-check-diff.log` | `git diff --check f0d104f6..HEAD`, EXIT=0 |

## Gaps / concerns

1. Item 4 is reported, not fixed: a custom/lagging `AccountPort` view with `signed_in=true` and a
   non-empty label can pass until the next `process_actions`; the shipped desktop port fails closed
   as described above. No production account code was restructured.
2. The item-1 and preview tests use feature-gated `test-support` hooks to build the exact
   post-approval and preview states (`control::test_hold_chat_request`,
   `agent_chat::test_preview_hand_over`). They run the real queue and the real `hand_over` guard,
   but not a literal click on Allow (the app integration test has no scripted chat backend).
3. The project suite fails under parallel test execution on this machine (33 child-process/Git
   helper tests, `NotFound` on their result files); the same suite passes with
   `--test-threads=1` and the affected tests pass alone. It is unrelated to this diff and was not
   changed.
4. No Windows run, no real window/web view, and no window-bound route exists, so no test proves a
   real ticket/Work Item write through the Assistant or MCP; the tests prove the refusal, the
   release and the unchanged project, and the signed-in outcome is pinned to today's
   unsupported/unknown refusal so it will fail loudly when the route lands.
5. The shared Cargo target directory intermittently produced a stale `intcad-project` rlib for
   dependent builds; evidence runs were re-run after touching the package source so each log's
    `Compiling` line names this checkout. The final green logs above are from those runs.

## Fix round 1

### Ruling 1 — blocked: the journal can store a release, but cannot recover it across logout

The non-bridge desktop port is `CommitAuthorityBilling`, backed by
`HttpSessionAccountService::begin` (`desktop/crates/ui-egui/src/billing_adapter.rs`;
`desktop/apps/solidcraft/src/account.rs:1395`). Unlike the bridge worker, Direct
Control's fresh-admission path does not create a scope-bound journal row before `begin`
(`control.rs:1093–1126`). The existing `FileOperationStore::record_settlement_intent`
requires that row; a scope-bound row can be added with `persist_fresh_intent`, but that
only solves persistence of the disposition.

1. Explicit desktop sign-out/switch revokes credential reads in process before the
   window receives the lifecycle event (`desktop/apps/solidcraft/src/account.rs:2254–2335`).
   Logout cleanup then deletes every indexed operation settlement credential and clears
   product session and installation bindings
   (`desktop/crates/account-native/src/credentials.rs:813–846,1331–1370,1745–1754`).
   Thus releasing immediately in the lifecycle drain cannot reliably settle either.
2. `HttpAccountService::finalize` requires the original operation's
   `X-Settlement-Credential` (`desktop/crates/account-native/src/http.rs:1419`).
   A new product bearer is not a substitute. The existing restart worker selects
   only journal rows owned by the exact account, installation **and session binding**
   and skips them without the matching settlement credential
   (`desktop/apps/solidcraft/src/account.rs:1507–1579`;
   `desktop/crates/account-native/src/ledger.rs:511–536`).
   The current bridge recovery test models a process restart of a still-bound
   session, not explicit sign-out and a new login. There is also a same-ID
   `ALREADY_EXISTS` credential handoff for some nonterminal operations. That
   endpoint requires the original installation and checks the returned
   installation ID; headless `SessionBilling::recover_release` only invokes it
   while its original scope is unchanged. It cannot restore the deleted
   installation authority after desktop sign-out (`http.rs:1105–1200`,
   `billing.rs:490–542`). Verified desktop login runs a fresh installation
   bootstrap as part of the new binding (`desktop/apps/solidcraft/src/account.rs:665–705`).
3. The missing pieces are a reviewed way to keep settlement-only credentials
   securely across logout (or an account-authenticated server recovery contract),
   an ownership check for recovering the original operation after same-account
   reauthentication with a different session binding, and a trigger on verified
   re-login. No old bearer or execution grant should survive sign-out. No partial
   journaling or settlement under the current account was added.

| Admission disposal path at `2450ebcd` | Authority at disposal | Current release disposition |
|---|---|---|
| `lib.rs:3758–3766`, queue pop: cancelled chat or guard error | Same live source, absent after logout, or replacement after switch | Both call `release_unstarted[_with]`; `control.rs:826–861` takes the admission, stops renewal, and only calls the currently installed source. Absent source drops the release without a notice; a replacement scope is not checked. |
| `control_job.rs:614–650`, offloaded CAD checks, design replacement and requeue while a file opens | Varies; requeue carries the original admission | Requeue itself transfers ownership to `control_held`; later refusal calls the same release helper (also `finish_control_ahead` at `:288–304`). |
| Cancel while owned by job, cursor, or file loader | Varies | `control_job.rs:424–429`, `agent_cursor.rs:423–480`, `file_load.rs:435` use the same release helpers; `work_started` prevents a release when effects might have happened. Bridge requests keep a separate worker disposition. |
| Held queue at capacity (`lib.rs:3767–3784`) | Varies | Overflow replies but does not call a release helper; an admitted incoming request has no non-bridge settlement there. |
| Approval accept/decline and preview copy (`agent_chat/mod.rs:2830–2908`) | Copy takes only free admission; regular approval takes admission before enqueue | A declined approval does not take a grant. The preview copy refuses paid requests before it takes a new admission; normal approval enqueues and the queue owns disposal. An already-admitted request sent through an early preview refusal has no release there. |
| Early `admit_once` refusals (entry, async, multistep, capture, deadline or binding) | Varies | These can return before reaching the stored-admission authority check that calls the release helper. |
| Desktop exit (`desktop/apps/solidcraft/src/main.rs:374–387`) | Cleared in memory first | Exit keeps unchanged secure credentials for restart but does not drain non-bridge queued admissions to the journal. A disconnected bridge request's worker has its own work-start/settlement disposition (`control.rs:1251–1283`). |

This ruling was stopped as requested; no durability RED/GREEN or claimed release fix.

### Ruling 2 — desktop command hold

The window now uses `execution_guard::record_dispatch_refusal` and
`control::hold_record_write` before routing a request to billing, worker code, or a
copy of the design. The hold uses the existing record access table and recursive
envelope walk. That policy runs in the window queue, synchronous `control::handle`,
and Assistant `hand_over`, including preview. It preserves cancellation, prior
guarded-request errors, and the signed-out chat turn's `AUTH_REQUIRED`; otherwise
record writes get the existing `UNSUPPORTED_CAPABILITY`. The comment at the hold
requires any future executor to verify window-bound authority independently.

The no-credit exception in desktop control admission retains only the existing
two standalone ticket reads; the two free MCP ticket read helpers are likewise
limited to their matching read. `desktop/apps/solidcraft/src/control_server.rs:958`
only forwards a `trusted_control` request; it has no separate billing allowlist.

- `12256720`: `r22-fix1-door-red.log` reproduced three behavioral failures:
  a signed-in write in a batch reached unknown-command preflight, a direct write
  reached the billing/safe-stop refusal, and the signed-in queued write got the
  engine's unknown-command reply. Twelve other tests passed.
- `r22-fix1-free-classification-red.log` is **not RED**: the UI crate's unit test
  build could not find `src/account/tests.rs` and `src/agent_chat/predict_tests.rs`
  in this checkout. `64cd466` added equivalent coverage at the host's public
  admission seam; `r22-fix1-free-classification-host-red.log` then failed
  behaviorally because `ticket.update` was classified as free.
- `196a4b2`: shared desktop hold and no-credit classification fix.
  `r22-fix1-door-green.log`: all 16 host tests passed.

### Ruling 3 — account transitions

`account::State` exposes a local record-write revocation check over the cached
transition flags, queued sign-out/switch actions, and the lifecycle event staged
at the end of its normal port poll. `save_job::signed_in_writer` checks it before
using the cached writer label. Desktop polling still drains the event before
installing new commit authority. The guard does not query the port from a frame or
use `tool_blocked` as an identity signal. An event that a custom port has neither
reported in the view nor exposed to a normal poll yet is still not observable. If
a custom port continues to claim a signed-in label after its event has been
drained, the label can again pass the identity half of the rule when all flags
are clear. The unconditional command hold still applies.

`d7ca658` tests three cases: a signed-in view with sign-out flags, an explicit
sign-out queued in the window, and a polled lifecycle event awaiting the drain.
`r22-fix1-account-red.log`: three behavioral failures (all got
`UNSUPPORTED_CAPABILITY` rather than `AUTH_REQUIRED`); 16 other tests passed.
`20a9aca` adds the revocation check and preserves the event for the drain. The
coverage also checks that credit exhaustion does not get treated as sign-out.

### Ruling 4 — test evidence

The host dispatch tests share one project snapshot. It includes worktree file
bytes and directory entries (including `.intcad/`), Git refs, HEAD object and
symbolic ref, porcelain status with optional Git writes disabled, and SHA-256
of the index, config, and `.git/intcad-work-items/` contents. Cases compare
before and after each request. The fixture supplies persisted ticket/goal
records, an item with history, a local-only remote, real initialization/import
confirmations, and frozen/pending integration data. The signed-in guarded CAD
refusal test covers release with an unchanged authority; the previous synthetic
sign-out test is no longer offered as evidence for recovery after logout.

The MCP test asserts that each read reaches the peer with the exact method and
params and returns the peer's exact result. The peer is a local fixture; the
desktop still has no project command executor. Non-record prefixes assert the
headless engine's exact outcome separately. This ruling adds coverage; a passing
test is not a behavioral RED.

`r22-fix1-snapshot-coverage.log` could not compile `d5d5d4d`: the fixture omitted
`Link.extra`. `40393e0` supplies the field; this compile error is not RED.
`r22-fix1-snapshot-retry.log` passed all 19 cases, including the account transition
regressions. `r22-fix1-mcp-coverage.log` passed one unit and eight integration tests.
`eb3ebd8` compares the full `ticket.list` reply in every wrapper for direct control,
MCP-shaped ingress, and signed-in and signed-out chat turns. For the Assistant,
the Engine is an independent reference for wrappers that the window forwards;
the main read forms also retain their literal outcome assertions. Direct control
and MCP-shaped test entries have no verified budget and keep that exact refusal,
or the earlier safe-stop refusal for scripts. `r22-fix1-read-matrix.log`: all 20
host tests passed.

### Handoff

Branch `feat/work-items-r22`; HEAD `e710475f`, with `desktop/SOURCES.tsv` in its
own last commit. No route was opened and the default Tickets preference is
unchanged. The sign-out settlement defect remains open for the credential and
ownership work in ruling 1.

| commit | milestone |
|---|---|
| `12256720` | desktop hold regression tests |
| `64cd466a` | host no-credit regression test |
| `196a4b2e` | shared desktop record hold |
| `d7ca6585` | account transition regression tests |
| `20a9aca7` | account transition guard |
| `d5d5d4d4` | Git snapshot and MCP positive read coverage |
| `40393e04` | requirement-link fixture correction |
| `eb3ebd8b` | exact read replies by origin and wrapper |
| `e710475f` | SOURCES hashes |

### Verification on `e710475f`

Logs: `r22-fix1-final-*.log`. Each begins with the clean tree SHA and command
and ends with its exit code. Cargo used `--manifest-path desktop/Cargo.toml
--locked --offline`, `CARGO_BUILD_JOBS=4`, and the private
`/home/hyjing/Code/intgral/.dev/work-items-r22-target`; the checkout's ignored
target was not used. Host suites ran in separate cargo invocations.

| Log suffix | Result |
|---|---|
| `assistant` | 20 passed |
| `prefs` | 13 passed |
| `tickets` | 93 passed |
| `goal` | 117 passed |
| `record` | 89 passed, 1 ignored |
| `read` | 10 passed |
| `host-account` | 151 passed |
| `mcp` | 1 unit and 8 integration tests passed |
| `ui-integration` | `locale_ids` 80, `web_text_order` 7, `account_entry` 14, `work_items_recovery_guard` 1 passed |
| `project` | Default features, serial: 468 passed, 26 ignored |
| `account-native` | 19 passed |
| `native` | `cargo check -p solidcraft -p solidcraft-cli` passed |
| `wasm` | `cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown` passed |
| `attribution` | 14 passed |
| `inventory` | `rows=1321 checked=1318 stale=0 verbatim_changed=0` |
| `diff` | `git diff --check f0d104f6..HEAD` passed |

All final logs were checked against the same SHA and ended with `EXIT=0`. The
checkout is clean; the private build target and evidence logs remain available.
Status: DONE_WITH_CONCERNS — rulings 2–4 verified; ruling 1 remains blocked.

## Fix round 2

Scope: dispose of unstarted admissions while their original billing authority is
still available, and never release through a replacement authority. Sign-out
recovery remains Client #180. No credential, journal, server or account-lifecycle
ordering changes were made.

### Tests first

- `ffa8db40` (`r22-fix2-red.log`): seven behavioral failures, including both
  replacement-source tests and five disposal tests. One other test had an
  incorrect expected shape for the existing unguarded cancelled reply.
- `6ad8327` (`r22-fix2-red-corrected.log`): corrected the cancelled-reply assertion
  and added the still-installed port with no proven scope. One existing-path
  test passed; eight failed behaviorally, with zero releases where one was due
  or one release through a port that had no matching authority.

### Disposal and source checks

`fa411677` routes the early refusals through `release_unstarted[_with]`. The
window pins the original account, installation and session plus the installed
billing instance when it takes a grant. A cursor reissue moves that admission,
so the original request and its successor cannot both release it. Both the
unstarted helper and the window's separate no-effect settlement check require
the original authority before contacting billing. The latter can return the
existing `deferred` settlement metadata. The early refusal paths have no
reusable person-visible notice: the bridge's refusal says its intent is already
journaled, and the Review panel's notice is for Review runs only. They log one
warning with the original operation ID if billing cannot safely be called.
The disposal matrix checks the original operation's terminal status and release
count, exercise with no admission, and an admitted operation with work already
started. Repeated `admit_once` refusal and cursor-reissue disposal exercise the
one-shot ownership; the ahead-job test also checks that another poll cannot
release the job twice.

| Disposal path | Authority and disposition | Covering test or invariant |
|---|---|---|
| Full held queue: screenshot waiting for meshes or a file/design operation in progress | Original source: one release before replying; changed or absent: log, #180 | `full_queue_discards_unstarted_admissions_once` |
| Early `admit_once`: entry, native async, multistep, capture, window expiry, and stored binding refusal | Consume unstarted admission under its original scope and source. The binding refusal releases the admission's operation, rather than the mismatched request operation. | `early_admission_refusals_discard_unstarted_admissions_once` |
| Synchronous `handle`: pre-dispatch refusal or refused scheduling recheck after a fresh admission | Same preflight checks; fresh admission captures the original source before its recheck and releases only through that source. A no-effect settlement after dispatch also checks origin before its receipt lookup or release. | `early_admission_refusals_discard_unstarted_admissions_once` exercises shared preflight; `a_replacement_scope_cannot_release_the_original_admission` exercises the shared scope check |
| Preview handover: controlled work rejected by the copy, or command unsupported on the copy | Original source: release before either early reply; free/unadmitted has no grant | `preview_refusals_discard_unstarted_admissions_once` |
| Handover to the regular queue fails document/route guard | Original source: release with the guard's reason | `handover_guard_refusal_discards_an_unstarted_admission_once` |
| Input cancelled or invalidated as it reaches offload | Original source: release before the request is dropped | `window_offload_refusals_discard_unstarted_admissions_once` |
| Held pop cancellation or guard failure, including a CAD job requeued at `control_job.rs` | Requeue transfers ownership. Refusal at the pop consumes the original admission once. | `the_held_pop_and_reissue_cancel_keep_their_release_rules`, `a_stale_document_before_the_held_pop_releases_the_admission_once` |
| Cursor cancellation/stop; ahead job cancel, stale document, or lost design | Existing disposal helpers own the release; moved cursor admission leaves nothing to release on the old request. The sole cursor/offload call path waits when a design job is active, so it cannot replace another paid design job. | `the_held_pop_and_reissue_cancel_keep_their_release_rules` covers the shared reissue disposal; `an_ahead_job_refusal_consumes_only_its_unstarted_admission` covers the running queue's cancellation and guard branches |
| Native file loader or request answered on a worker copy | Both reject paid work before the copy/loader takes it. If already admitted, release through the original source. Their downstream reply paths carry no paid grant. | `a_rejected_native_loader_or_worker_copy_releases_only_unstarted_work` |
| Decline, timeout or stop before chat permission; early tool-gate replies | Inbound chat tools have not taken an admission. Paid bridge worker deliveries use their distinct receiver and retain their existing settlement owner. | `pump_tools` hands requests over only after permission; `handover_guard_refusal_discards_an_unstarted_admission_once` covers the subsequent admission-bearing seam |
| Lost account/scope or replaced billing port, including replacement under an identical scope | Consume the unstarted grant locally, do not call the other source, and log the original ID. Durable recovery stays with #180. | `a_replacement_scope_cannot_release_the_original_admission`, `a_replacement_billing_port_cannot_release_even_under_the_same_scope`, `an_installed_billing_port_without_the_original_scope_cannot_release` |
| Exit after clearing session authority | No live source at disposal. The existing bridge worker keeps its settlement disposition; no desktop lifecycle or shutdown ordering change. | Account clearing is covered by the missing-scope case; durable recovery is #180 |

### Handoff

`r22-fix2-green.log`: 29 passed at `fa411677`. `3924f46d` added coverage for
loader/copy and ahead-job disposal without a production change; all 11 disposal
tests passed in `r22-fix2-disposal-coverage.log`.

| commit | milestone |
|---|---|
| `ffa8db40` | disposal and original-source regression tests |
| `6ad8327e` | missing-authority test and corrected cancelled reply assertion |
| `fa411677` | release at refusals and require the admitting authority |
| `3924f46d` | loader, copy, and ahead-job coverage |
| `a6fa339b` | SOURCES hashes only |

### Verification on `a6fa339b`

Final log prefix: `r22-fix2-final-`. Each log begins with the clean tree SHA.
Cargo used the same locked/offline manifest, four build jobs and private target
as in round 1. Host tests ran one suite per invocation.

| Log suffix | Result |
|---|---|
| `assistant` | 31 passed, including 11 disposal cases |
| `host-account` | 151 passed |
| `prefs` | 13 passed |
| `tickets` | 93 passed |
| `goal` | 117 passed |
| `record` | 89 passed, 1 ignored |
| `read` | 10 passed |
| `mcp` | 1 unit and 8 integration tests passed |
| `ui-integration` | `locale_ids` 80, `web_text_order` 7, `account_entry` 14, `work_items_recovery_guard` 1 passed |
| `project` | Default features, serial: 468 passed, 26 ignored |
| `account-native` | 19 passed |
| `native` | `cargo check -p solidcraft -p solidcraft-cli` passed |
| `wasm` | `cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown` passed |
| `attribution` | 14 passed |
| `inventory` | `rows=1321 checked=1318 stale=0 verbatim_changed=0` |
| `diff` | `git diff --check f0d104f6..HEAD` passed |

All 16 final logs start at `a6fa339b` and end with `EXIT=0`. The branch is clean,
with SOURCES last and alone. The private build target and evidence logs remain
available. Status: DONE for round 2; durable recovery remains Client #180.

## Fix round 3

The desktop runner requires a checked command before dispatch. `RequestedCommand`
marks request-side command IDs; in-process code enters through `SolveApp::run`
or the UI start path. Both use the same project classification, including unknown
record-prefixed IDs and aliases resolved by the engine, and neither grants an
exception. Existing entry checks still run before billing: Assistant requests
without a signed-in writer still get the sign-in refusal. A future record
executor must independently require reviewed window authority.

### Command ingress audit

| Method or path | Source of command ID | Pre-billing check | Execution check | Evidence |
|---|---|---|---|---|
| `engine.execute`, `command` | String `command`, falling back to string `id` | Existing wrapper walk | `control::execute` checks the request ID before its panel/engine dispatch; `run_resolved` takes only a checked command | `assistant_ticket_writes` wrapper/entry coverage and `the_runner_itself_holds_record_writes` |
| `engine.batch`, free and controlled | `commands[]`, first present `command` or `id` | Existing wrapper walk and batch preflight; controlled batch also requires the audited allowlist | Per-step `control::execute`; atomic layout uses the same checked input slice, restricted to panel commands | `a_substituted_batch_step_is_held_at_execution` bypasses the message-level preflight after changing the checked step |
| `engine.script` | Array or `commands[]`, same first-present selector as batch | Existing wrapper walk | Script runner checks the actual input; panel scripts use `control::execute`, and the native Engine callback also checks each registered command before execution | `a_substituted_script_step_is_held_at_execution` delivers a differing ID directly to script dispatch |
| `ui.start` | `params.command` | The existing record walk now classifies it before admission | Dispatch checks `RequestedCommand`; the common UI start path and generic fallback also check | `ui_start_holds_record_writes_before_billing` covers raw control and signed-out Assistant |
| `engine.execute` / `command` / `engine.batch` via offload or cursor | IDs selected above, copied into the owned ahead plan, or a canonical ID for a scratch answer | Existing queue/hand-over checks; paid scratch answers are refused | Owned ahead plan checked before handing it to Engine; scratch answers use `RequestedCommand::execute`; live dispatch checks again | Offload disposal coverage; ahead plan and reply routes inspected |
| Assistant scratch preview and `ui.agent_chat` Accept | The preview receives execute/batch IDs checked at hand-over; `review: "accept"` selects the current preview and carries no ID to replay | Existing hand-over hold; the preview only handles free copies | Preview checks scratch steps, stores the actual successful mutating steps, and Accept replays only those stored IDs and args through `run_requested` | `a_substituted_preview_step_is_held_when_accepted` substitutes a stored step after successful scratch execution |
| `ui.palette` | Fixed `ui.palette`; caller text only filters the search | No caller-supplied ID is dispatched by the setter | Selecting a registered result via the UI uses the common start path | Call-chain inspection |
| `ui.shortcut`, then `ui.key` | `command` selects a registered shortcut binding; key events choose configured registered commands later | Binding resolves a registry entry; no execution in the binding call | Keymap starts the selected registered command through the common start path | Call-chain inspection |
| `ui.menu`, `ui.menuPick` | `ui.menu` selects context, not a command; `ui.menuPick.item` matches the ID or label of an enabled menu entry | No raw command forwarding; lookup is restricted to the current menu | The menu uses its own handlers or passes the stored ID to `start` / `run` | Call-chain inspection |
| `ui.key`, `ui.text`, `ui.click` / `ui.move`, `ui.drag`, `ui.scroll`; repeat-last | Synthetic events, never raw command IDs. Repeat uses the last registered tool stored by the UI. There is no raw repeat/macro route. | No request command ID at the event seam | Toolbar, palette, shortcut and repeat activation use the common start path | Call-chain inspection |
| `ui.editFeature`, `ui.confirm`, `ui.rename`, `ui.capture`, `ui.dialogInput` | Feature identity or existing dialog/menu state, not command IDs | Selection of a model feature or a pending action | Fixed editing routes or the command already chosen by the UI | Call-chain inspection |
| `ui.agent_chat` approval / prompt / `tickets` | Approval selects a pending request; prompt text and the `tickets.run_all` / `tickets.round` shorthands submit Assistant messages, not command IDs | Any resulting tool call enters the usual hold at hand-over | The eventual execute/batch/preview route checks its step | Existing hand-over tests and call-chain inspection |
| Other calls, e.g. `engine.commands`, `document.inspect`, `document.revision`, `ui.pick`, `ui.file`, `ui.home`, `ui.files`, `ui.view`, `ui.workspace`, `ui.selectOther` | Fixed or UI-selected operations; request data is arguments or a UI selector | No arbitrary ID forwarded | The selected fixed operation or existing UI handler | Call-chain inspection |

Batch preflight and batch execution read the same immutable array with the same
first-present key and string rule. Coalescing generates only the fixed
`parameters.change` command from validated parameter steps; the execution callback
still checks it. Script input is immutable and the Engine clones its array
without changing the IDs; both engines use the same key priority. The only
IDs that Accept sees are from successful copy execution, including the actual
coalesced operation, and none survive a successful batch rollback. Accept does
not reinterpret the original request. The differing-ID hooks substitute after
preflight or scratch execution to demonstrate that those earlier checks are
not the sole enforcement.

Menus, toolbar, palette, shortcuts, panel-layout handlers and in-process
test fixtures use normal CAD/UI IDs. Work Items' own ticket/goal handlers use
their project APIs directly (`tickets.rs`, the host's Work Items page handlers),
not the generic runner. The third-result editor still uses its existing scoped
CAD runner and guarded save path after the command-ID check.

### Exit and loader

`App::on_exit` calls `SolveApp::end_desktop_controlled_session`: disconnect
control intake, collect disposable admissions, verify their original scope and
billing-instance identity in the existing release path, then wait at most
500 ms for one release worker before clearing commit authority. The worker
holds the captured billing source and starts no further releases after the
deadline. Failed and unconfirmed releases log the opaque operation IDs; an
in-flight transport may finish independently. The production HTTP account
adapter accepts a `FailedNoEffect` receipt only if it is terminal and `Released`.
No release retry is issued from another authority. The sign-out path still
calls `end_controlled_session` directly in its prior order. Recovery after
sign-out remains Client #180.

| Exit ownership | Disposition | Evidence |
|---|---|---|
| Held queue | Consume admitted, unstarted requests once; retain started requests for their existing settlement owner | `normal_exit_releases_held_unstarted_work_before_clearing_authority`, including repeated exit |
| Ahead and cursor | Take the unstarted request or cursor reissue; speculative CAD evaluation is not actual dispatch | `normal_exit_releases_ahead_and_cursor_admissions` |
| Loader queue / worker copy | Only free work reaches the asynchronous queue; a paid admission is disposed before transfer. The loader's own document-guard refusal releases through the same helper, even on a direct call. | `the_loader_document_guard_releases_only_unstarted_work` and `a_rejected_native_loader_or_worker_copy_releases_only_unstarted_work` |
| Bridge-owned work | Leave settlement to the existing bridge owner; a dropped unstarted delivery disconnects its reply channel | Ownership inspection and existing bridge settlement checks |
| Original scope or source absent/replaced | Log the operation with the shared release gate and do not bill through a replacement | Existing absent/replaced-source regression cases |

The host tests call the actual `SolveApp` shutdown entry used by `on_exit`;
they stage queue/job/cursor ownership and use the existing account and billing
doubles. They do not instantiate an eframe window or drive native callbacks.
Started and unadmitted cases exercise the same disposal seams without a release.

### MCP and RED evidence

`ticket_save`, `ticket_move`, `ticket_comment`, `goal_close` and `goal_round`
are held before helper/authority or billing routing. The named tools use the
project command access table; `ticket_list` and `ticket_get` remain free.
Tests enumerate all five write tools through the ordinary and forwarded MCP
servers and check their free classification.

Tests-only commit `251dbd2a`: `r22-fix3-host-red.log` shows 8 behavioral
failures and 31 passes; `r22-fix3-mcp-red.log` shows 2 behavioral failures
and 8 passes. Both logs start with the clean tests commit. Implementation:
`c2f3d81c`, followed by `ca437be` to fix a loader borrow-order compile error
seen in the initial host GREEN attempt.

### Final verification

The host regression and complete host run used the clean implementation commit
`ca437beb` and the same locked/offline manifest, four build jobs and private
target as the RED runs. Logs use the `r22-fix3-final-` prefix.

- `assistant-ticket-writes`: 39 passed.
- `whole-host`: 674 passed, 1 ignored, 3 failed (exit 101). Every failure
  matches the brief's baseline:
  - `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
  - `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
  - `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`
- `prefs`, `tickets`, `goal`, `records`, `reads`: respectively 13, 93, 117,
  89 (1 ignored), and 10 passed in separate host invocations.
- `mcp`: 1 unit test and 10 integration tests passed.
- `ui-integration`: `locale_ids` 80, `web_text_order` 7, `account_entry`
  14, and `work_items_recovery_guard` 1 passed. The separate UI crate
  unit-test target was outside this run; it was blocked in earlier rounds
  by missing baseline test modules.
- `project`: 468 passed, 26 ignored, with `--test-threads=1`.
- `account`: 19 passed.
- `check` and `wasm`: native desktop/CLI check and UI wasm check passed.

The clean final commit `a3130d1a` updates only the 15 working-tree hashes in
`desktop/SOURCES.tsv`. The final `attribution`, `inventory` and `diff` logs
start at that commit: 14 attribution tests passed, inventory
`rows=1321 checked=1318 stale=0 verbatim_changed=0`, and
`git diff --check f0d104f6..HEAD` passed. All required checks passed except
the three known whole-host cases listed above. The checkout is clean.
