# Plan 3 Task 11 — admit assistant writes only through a usable human panel

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, final commit `5d0f12d1`
(enabling `73a62f9e`; RED `2adcee65`; merge 2 `7078102a` / `9ec71023`).

## The readiness predicate (one paragraph)

`tickets::work_items_ready(app)` (`desktop/crates/ui-egui/src/tickets.rs:429`) is the single
authority: signed in (`host.enabled` and a non-empty account), the Tickets entry enabled
(`preferences.part_tickets`), the page actually placed in this window on the current frame
(`State::page_shown`, set by `tickets::placement`), the page state loaded
(`work_items.snapshot()`), its page activation present (`page_activation != 0`), and its human
controls able to answer (`work_items_inbox::State::human_controls_ready`, i.e. the live window
context is held). `work_items_session::dispatch::live_ready` forwards it; production `ready`
returns only that (the Plan 2 test stub is no longer consulted in production). `SolveApp::logic`
refreshes a shared `work_items_ready` flag each frame; the page state exposes it as
`workItemsReady`; the in-app bridge (`agent_chat/host_bridge` `ChatBackend.work_ready`) reads the
same flag — the Mastra lane through `mastra_backend::Config::work_ready`/`HostBridge::open_checked`
and the ACP path through `CadTurn.ready` — so offering Work Items tools and admitting their
writes follow the panel. Admitted work keeps its lease/account epoch and is reconciled on page
close or account change by the existing dispatch teardown; generic execute/batch/script and the
MCP `held_ticket_write` hold are untouched, per-call approval stays mandatory and "Always allow"
stays hidden.

## Enablement checklist

The merge at `9ec71023` brought the parallel line's items (writer recheck through the scope token,
every durable integration step, Assistant `integrate_cancel`, Assistant-only
`deliver_goal_checked`, public acceptance helper). The acceptance post-write interruption item is
now ticked with `panel_accept_delivery_reconciles_a_lost_acknowledgement_after_the_write`
(enabling commit): the accepted delivery writes its receipt, its answer is lost, the reply reads
recorded/uncertain and the exact receipt is present — never a refusal or "nothing changed".

## Refusal and admission cases → tests

| Case | Test |
| --- | --- |
| Usable window reports readiness | `panel_readiness_requires_real_human_controls` (`workItemsReady == true`) |
| Usable window admits a goal write through the in-app bridge, behind approval, and records it | `panel_readiness_admits_only_through_the_live_in_app_bridge` |
| No page / entry off / signed out are not ready and admit nothing | the same two tests |
| Generic `execute` for a Work Items command stays held in a ready window | `panel_readiness_admits_only_through_the_live_in_app_bridge` |
| External MCP write hold | `solidcraft-mcp --test ticket_write_hold` (13) |
| Signed-out chat entry | `window_work_end_to_end_signed_out` (existing) |
| Account switch / page close mid-turn reconcile through the lease and account epoch | existing `window_work_*` account/teardown tests |
| Acceptance acknowledgement lost after the write | `panel_accept_delivery_reconciles_a_lost_acknowledgement_after_the_write` |

RED `2adcee65` (`p3-11-red-panel-readiness.log`): a usable window had no `workItemsReady` and no
live admission. GREEN `73a62f9e`/`5d0f12d1`: the readiness tests (2), panel/window_work host tests
(114), whole host 934 passed + exactly the three known failures
(`nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`,
`msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`,
`viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`), project both
modes, strict Clippy both modes, UI suites (`window_work` with `--features test-support`,
`locale_ids`, `web_text_order`), MCP, all browser fixtures EN/ZH ×3, bundle `--check`,
`cargo check` app + CLI, wasm check, attribution (15) and inventory (1,326 checked, zero stale),
`git diff --check`. Logs: `p3-11-*.log`.

## L3 fix 1 — builds, one revocable admission, and the closed gaps

Commits: `af4a1a4b` (build fix), `1006b860` (tests + test hooks, RED), `bb8653bf` (the fix),
`1f051677` (hashes), `b9707f0e` (the closure refusal narrowed to the `update-ref` transaction and
its hash). This section is the "L3 fix 1" entry; all final checks below are at `b9707f0e`.

- **Item 0 (P1 builds).** The four test-only/native-only references and the unfinished readiness
  wiring broke plain builds. RED `26331574` (`p3-11-fix1-build-red-app.log`, `-wasm.log`), GREEN
  `af4a1a4b` (`p3-11-fix1-build-app.log`, `-wasm.log`): `cargo check -p solidcraft -p solidcraft-cli`
  and the wasm32 `ui-egui` check both pass without `test-support`.
- **Items 1–3, 5, 6 (one revocable admission).** `tickets::ReadinessKey` binds the page activation,
  the goal page generation, the account epoch, the bound session and the bound goal; a change mints
  a new admission id in `refresh_readiness` (`tickets.rs`), and `workItemsReady` is derived from the
  same key. `dispatch::Pending` pins it at capture; `start_with_effect` and every worker durable
  boundary (`execute`'s `WriteAdmission`, also installed for save adoption via
  `record_saved_as_checked`) compare it and the chat turn's active flag; the save spawn and bridge
  resume run the readiness gate and refuse on the destination. `commit_on_ref` and
  `record_adoption` recheck the admission immediately before the commit object and again immediately
  before the ref update (`action.rs`), and the admission check marks the write started at that
  boundary. `WorkItems::edit_as` refuses any edit that changes `parent` links for every caller.
- **Item 4 (the goal's own copy).** `dispatch::lease_is_goal_copy` accepts the bound goal's task
  branch and, through `work_items::goal_copy`, a child/contribution copy; `start_work_save` refuses
  the destination with "The assistant works in the goal's own copy. Open the goal's copy, then ask
  again." (`ui.window_work_action_goal_copy`, en/zh). The handoff still opens the current checkout;
  switching it to the goal copy needs a new mechanism and is returned as the alternative.
- **Item 7.** `accept_and_deliver_goal` is now `#[cfg(any(test, feature = "test-support"))]`; the
  `work_items_closure` target declares `required-features = ["test-support"]`.
- **Closure pins.** The assistant closure now pins the destination ref and the exact candidate ref
  it prechecked in the closure transaction (`panel_goal.rs`); a destination moved after the
  precheck refuses and records nothing.

Tests (RED `1006b860`, GREEN `b9707f0e`): `panel_readiness_is_revoked_by_a_page_reload`,
`a_worker_paused_before_its_first_write_refuses_after_the_page_closes` (and `…_cancelled`),
`the_assistant_saves_only_on_the_goals_own_copy`,
`an_assistant_delivery_that_lost_its_answer_after_publication_is_never_no_effect`,
`a_parent_link_is_fixed_at_creation_for_every_caller`,
`a_revocation_after_the_tree_but_before_the_ref_moves_nothing`,
`closure_pins_the_destination_ref_it_prechecked`, plus the explicit bridge fixtures
(`panel_readiness_admits_only_through_the_live_in_app_bridge` and the stale-generation,
closed-page and account-switch cases). A tab switch ends the chat turn, so an unstarted
contribution is now refused (`window_work_tab_switch_revokes_an_unstarted_contribution`) rather
than created and left unopened; the brief's turn-cancellation rule owns this.

GREEN checks at `b9707f0e` (`p3-11-fix1-*.log`): host `panel_`/`window_work`/`goal_`/`tickets_`/
`work_items_` 472 passed; project default and `test-support` both green; strict Clippy both
modes; MCP 13/1; UI suites; all browser fixtures EN/ZH ×3; bundle `--check`; app+CLI and wasm
checks; whole host 942 passed + exactly the three known failures; attribution OK and inventory
1,326 checked, zero stale.

## Known limitations

The account-switch bridge fixture accepts either bridge withholding or an after-approval typed
`WORK_CHANGED`: `SaveBridgeAccount::install_in` does not move the durable account epoch, so the
dispatch lease check is the backstop there. The delivery-after-publication test locks the
invariant; the control admission boundary also marks `work_started`, so the dispatch boundary's
own marker is covered by code inspection rather than a distinct RED. The handoff still opens the
current checkout; switching to the goal copy is the returned alternative, not implemented.
Production assistant dispatch is enabled for signed-in, opted-in windows by this line; Plan 4
owns the real-window and release verdict.


## Fix 2 (task + L3 re-review of `b9707f0e`)

Commits: `f07874cf` (tests + test hooks, RED), `7b4dd583` (the fix), `593db148` (the human
delivery entry point kept test-only), `cc30bf55` (hashes). Final code SHA `593db148`; all final
checks below are at that SHA (hashes at `cc30bf55`).

- **Item 1 — a turn is pinned once.** `agent_chat::poll` no longer re-pins or replaces the
  bridge's expected id; the pin is set only when the turn starts (`send_message`). Readiness now
  requires the loaded, writable inbox of the current generation to serve the bound goal **and**
  bound session (`work_items_inbox::goal_controls_ready(goal, session)`), not a cached goal id.
  The inbox scope's `assistantAvailable` uses a stable signed-in/bound predicate
  (`dispatch::panel_available`) so the projection can load without a readiness feedback loop.
- **Item 2 — close revokes at once; the save keeps its id.** `tickets::page_closed` (explicit
  close, rail close) resets the page and calls `revoke_readiness`, which stores 0 immediately;
  `goal_page_reset(false)` and `goal_account_changed` do the same. `PendingWorkSave` carries the
  original admission id through the durable bridge; `start_work_save_admitted` rejects a stale
  id, and `save_job`'s adoption checks the same id at its durable stages (before the commit and
  before the ref, through `record_saved_as_checked`). A reopen mints a new id, never revives the
  old one. The file itself stays saved; the window reports `savedNotRecorded`.
- **Item 3 — delivery read-back.** `deliver_goal_checked_with` keeps the publication proposal
  (`DeliveryAttempt`); dispatch calls the foundation's exact-receipt read-back
  (`deliver::reconcile_delivery`, the W14 mechanism) after an error that followed publication.
  It returns Recorded (destination at the commit or its exact receipt present), NoEffect (ref
  unchanged and no receipt; then the typed refusal may say no effect), or Uncertain (unreadable,
  or the commit landed without its receipt).
- **Item 4 — closure and checked-out delivery recheck.** The Assistant closure runs inside
  `with_write_admission`, so its `Git` carries the token and the shared commit rechecks before
  the commit and the ref. `publish_install` rechecks the admission before installing and again
  before the ref update. Test hooks `set_test_before_publication_install/ref` drive the
  revocation between journaling and the ref.
- **Item 5 — handoff stays usable.** `start_goal_handoff` no longer closes the Tickets rail or
  unloads its page; readiness ignores mere visibility, so the Assistant panel can open beside the
  loaded Tickets entry. Only an explicit close, entry off, sign-out/account change or reload
  ends it. The handoff prompt now sends the assistant through a ticket and its contribution
  copy; the destination-save refusal adds the assistant's next step (start a copy for its
  ticket) after the plain person-facing sentence.

RED `f07874cf` (`p3-11-fix2-red-host.log`, `-red-project.log`): the after-publication delivery
still reported uncertainty instead of Recorded, the post-disk-save revocation still recorded, and
the project read-back/checked-out delivery revocation tests failed (2 host + 2 project). The
turn-pin, close-without-frame, close/reopen save, unreadable read-back and handoff tests are
guards that already held or exercise paths without a fixture backend; the poll re-pin itself is
removed by code inspection.

GREEN `593db148` (`p3-11-fix2-*.log`): host `panel_`/`window_work`/`goal_`/`tickets_`/`work_items_`
479 passed; project default and `test-support` both green; strict Clippy both modes; app+CLI and
wasm checks; MCP 13; UI suites; bundle `--check`; attribution OK; inventory 1,326 checked, zero
stale; whole host 949 passed + exactly the three known failures. Browser fixtures are **blocked**
at this point by the environment: the Playwright Chromium path is missing from the Nix store
(`chrome-headless-shell` not found), so `run-browser.sh` exits 1 before any fixture; the same
suite was green at `b9707f0e` and the assistant-web source/dist is unchanged (bundle check green).

Rulings needed: the close-without-a-frame test runs on the live run loop and may pass pre-fix by
the spawn-time gate racing the first logic tick; the guarantee is the immediate `revoke_readiness`
plus the worker check. The project closure-revocation test is a guard (the project test wraps the
closure itself); the dispatch-level token wrapping is code-inspected. The handoff flow is exercised
with the bridge fixture (each call admitted at its own boundary), not one chat turn across the
design switch; a single turn that opens a contribution still ends (the assistant continues in the
copy) under item 1's pin-once rule.


## Fix 3 (task seat re-review of `cc30bf55`)

Commits: `d37a7708` (tests + hooks, RED), `ec628b88` (queued-call test adjustment), `15c6d495`
(the fix), `0ab928fe` (hashes). Final code SHA `15c6d495`; all final checks below are there.

- **Item 1 — queued calls keep their turn's pin.** The bridge attaches the turn's
  `work_expected` to every Work Items request (`ControlRequest::work_admission`); dispatch
  captures that id only, never the live one. A missing or stale pin refuses with the typed
  readiness refusal. Test hooks set the pin on the non-bridge fixture path.
- **Item 2 — readiness is the handler's predicate.** `work_items_inbox::goal_ready` is shared:
  loaded, not reading/writing, a writer, the goal row complete and writable; readiness adds the
  bound session. The human handler calls the same predicate (without the session, which a panel
  response may precede) and keeps its `SignIn`/`Refused`/`Unavailable` precedence.
- **Item 3 — the Assistant save carries pin and turn.** The disk worker checks the pin and turn
  immediately before the disk write; adoption carries both and rechecks before the commit and
  the ref. A missing pin refuses; a page closed before the write writes nothing; a turn cancelled
  after the disk write leaves `savedNotRecorded`. Person saves have no target/admission and are
  unchanged.
- **Item 4 — install starts, then finishes.** The checked-out publication checks the admission
  before installing and no longer refuses after installation starts; the local install window is
  accepted. A read-back never says "no effect" while a journal for the commit exists.
- **Item 5 — handoff waits for readiness and starts one successor.** `start_goal_handoff` binds,
  opens the chat and waits (8 s) for the new session's readiness before its first turn; failure is
  a plain notice to Retry from Tickets. After the contribution opens and rebinds, one successor
  turn is queued with "Continue the goal in this copy" through the same pending-handoff path.
  Per-call approvals are unchanged.
- **Item 6 — reopening re-activates.** The reused WebView has no fresh ready handshake, so
  `page_reopened` (called when the rail shows Tickets again) mints a new page generation and
  refreshes readiness once the inbox is loaded. Old admissions stay revoked.
- **Item 7 — read-back knows the starting tip.** The proposal records the destination tip it
  started from. NoEffect only when the destination still equals that tip, no exact receipt exists
  and no journal names the commit; a moved/missing ref, a journal, or an unreadable read-back is
  Uncertain.
- **Item 8 — typed codes.** The stale, closed, reload and queued bridge tests assert `-32602`
  (tool withheld) or the structured `WORK_NOT_AVAILABLE`/`WORK_CHANGED`/`AuthRequired` code; no
  test accepts an arbitrary RPC error.

RED `d37a7708` (`p3-11-fix3-red-host.log`, `-red-project.log`): 5 host + 2 project failures —
incomplete row still ready, save before/after disk not gated by pin/turn, close/reopen never
ready, successor turn missing, post-install delivery refused, moved/journal read-back still
NoEffect. The queued-call test passes pre-fix through the execution guard; the pin fix itself is
code-inspected.

GREEN `15c6d495` (`p3-11-fix3-*.log`): host subset 485 passed; project default and
`test-support` green; strict Clippy both modes; app+CLI and wasm checks; MCP; UI suites; all
browser fixtures with the restored `CHROMIUM` (EXIT=0); bundle `--check`; attribution OK;
inventory 1,326 checked, zero stale; whole host 955 passed + exactly the three known failures.

Rulings needed: the handoff wait is 8 s with a plain "Retry from Tickets" notice (no chat retry
button); the human handler shares `goal_ready` without the session requirement while readiness
adds it; the queued-call guard is at the execution boundary, the pin attachment is code-inspected;
after installation starts the checked-out delivery finishes by ruling, and the journal makes the
read-back Uncertain rather than guessing no effect; the successor is queued once and only when no
handoff is already waiting.


## Final review fix 1 (Integration + Boundary seats, head `0ab928fe`)

Commits: `9807bc60` (tests + hooks, RED), `d725c8ba` (the fix), `ca31f52d` (clippy follow-up),
`50a9b3cb` (hashes). Final code `ca31f52d`; final checks below.

- **1 P1 — a routine scan never retires the admission.** Readiness no longer checks “mid-read/mid-write”;
  it keeps the last completed snapshot’s goal writability/completeness. A failed read still marks the
  goal incomplete (the budget cases), but a normal probe only pauses. A real turn (one pin) across
  stalled probes keeps its tools and records.
- **2 — a recorded choice starts one continuation.** On a recorded choice with a bound session the
  overlay no longer says it will not continue; it queues exactly one continuation (“The person chose
  <option> …”) through the handoff mechanism. Refused/uncertain choices start none; without a session
  the truthful notice remains.
- **3 — acceptance conflict is not a dead end.** With a bound Assistant the conflict primary is “Ask the
  assistant to bring in the main design's changes”, which starts one continuation turn
  (`ticket_work_items_continue_goal`); without one the manual repair stays primary.
- **4 — Enter completes keyboard choice/acceptance/undo.** The option radio, undo and acceptance
  checkboxes treat Enter like Space; the browser fixtures drive choice, acceptance and undo with Tab
  and Enter.
- **5 — one review-open state.** The shared review shell posts `ticket_work_items_review_open`; native
  `review_open` (with the existing review checks as a fallback) drives placement and the page’s
  `expanded`, so undo/history/manual reviews also open large.
- **6 — the manual copy receipt is plain.** “Contribution started for …” no longer shows the folder;
  the filesystem path is in collapsed, copyable details, and the shared scanner now covers that state.
- **7 — page generations need the page handshake.** A reopen (rail or chat request) marks the page
  not-ready and asks the host to reload the reused WebView; only the page’s own `ready` handshake
  makes the new generation usable. Old admissions stay revoked.
- **8 — durable stages use the scoped Git.** Task publication, unchecked-out ref updates and
  contribution start run on token-bearing `Git` and recheck before each object/ref/worktree creation.
  The contribution test opens its Git inside the scope.
- **9 — human panel writes recheck the writer.** Delegation and inbox writes run inside
  `with_write_admission` with the signed-in account writer as the predicate, so a sign-out between
  requirement and goal writes stops the rest; the store’s rechecks run before each commit/ref.
- **10 — Assistant delivery reuses the checked-out read-back.** `read_back_publication` verifies the
  destination ref, exact receipt, retired journal and (for a checked-out target) the installed
  checkout; a failed changed-path read is Uncertain, never an empty reload list. Recorded requires
  all of it.
- **11 — contributions open the goal’s recorded design.** `start_contribution_checked_at` uses the
  goal’s design path, refusing plainly when it is not in the copy; dispatch passes it and opens/binds
  that design.
- **“Review work”** is shown once from the goal state; the duplicate under “Do it myself” is gone.

RED `9807bc60` (`p3-final-fix1-red-*.log`): 5 host + 2 project — routine probe lost the turn,
review-open stayed in the sidebar, reopen skipped the handshake, the acceptance conflict was a dead
end, the page classification lacked the new messages, and a revoked/design-less contribution started.
GREEN `ca31f52d` (`p3-final-fix1-*.log`): host subset 488 passed; project both modes; strict Clippy
both modes; app+CLI and wasm checks; MCP; UI suites; all browser fixtures ×3 with `CHROMIUM`; bundle
`--check`; attribution OK; inventory 1,326 checked, zero stale; whole host 958 passed + exactly the
three known failures.

Rulings needed: a continuation waits for the assistant’s current message to end (30 s) and needs a
live backend; the handoff test now stops at the copy save (the continuation mechanism is exercised by
the decision/acceptance tests). A failed scan still marks the goal incomplete; only mid-read is a
pause. The delegation partial-write receipt lists recorded requirements only through the store’s
existing retry/check path, not a new per-part receipt. Reopen relies on the host recreating the
WebView; the unit fixtures simulate the `ready` handshake.
