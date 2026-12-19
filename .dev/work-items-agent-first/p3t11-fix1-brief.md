# Plan 3 Task 11 — review fix 1 (L3 security review + independent task review; blocking items on the opened route)

Same checkout / branch / discipline as `p3-deepseek-handover.md`. Logs `evidence/p3-11-fix1-*.log`
(first line full SHA, last line exactly `EXIT=<n>`, clean tree). "L3 fix 1" in `evidence/p3-11-report.md`.
Tests first (RED on a clean `test:` commit), then `fix:` commits. Do the three bridge tests you
were already adding first if they are not committed yet; item 2 below overlaps with them.

The L3 security review of `5d0f12d1` confirmed: exact bridge tool matching, per-call approval,
generic / batch / script, external MCP and CLI holds; token-bearing handles fail closed after scope
expiry; delivery remeasures the frozen candidate, requires a confirmed requirement and checks human
exact-tree waivers.

The independent task review of `5d0f12d1` confirmed the same holds, account teardown cancelling the
turn and scoping late results, project policy keeping human-only decisions and the exact-candidate
floor, ticket delivery checking goal ancestry and the write set, and an empty enablement checklist.
It added items 0, 6 and 7 below and overlaps on items 1 and 2.

0. **P1 — the normal builds are broken (do this first).** `ui-egui/src/tickets.rs:1238` calls a
   test-only function without a feature guard, and `:337` references the native-only
   `agent_chat::web` module without a target guard. Verify with plain builds **without**
   `test-support`: `cargo check --manifest-path desktop/Cargo.toml --locked --offline -p solidcraft -p solidcraft-cli`
   and `cargo check --manifest-path desktop/Cargo.toml --locked --offline -p solidcraft-ui-egui --target wasm32-unknown-unknown`
   (log both; RED first on the current head), then guard / move the code so both build. Add both
   commands to every later check list.

**Controller design for items 1–5 (the reviewer's simpler alternative — take it): one revocable
admission** = (window, page generation, chat turn, lease, account, bound goal). It is created when a
write is admitted, revoked when any of these ends or changes (page reload / close, turn cancel / end,
lease end, account change, goal unbound), and it is the predicate the `Git` scope token checks at
**every durable stage** — save adoption, record writes, integration steps, closure, delivery, and the
final commit + ref update. Bridge availability (`workItemsReady`) is derived from the same admission
state, not from cached counters.

1. **Stale readiness.** `ui-egui/src/tickets.rs:444–452,700–703` treats a non-zero checkout counter and a
   cached snapshot as page activation; a reload clears the goal page's ready state but the predicate
   ignores it; `tickets/work_items_inbox.rs:264–265` checks only that a copy exists. Ready only when the
   current page generation is activated **and** the bound goal's human controls are present in the
   current inbox generation.
2. **Writes after panel close or turn cancellation.** `work_items_session/dispatch.rs:605–608,813–825`
   checks readiness at spawn, then the worker's predicate checks only checkout / branch / account; Save
   skips the spawn-time readiness gate (`dispatch.rs:562–565`) and its bridge resume does not recheck
   (`control.rs:2909–2920`). With the revocable admission as the worker's predicate, a worker paused
   before its first durable write refuses after close / cancel. Save goes through the same gate at
   spawn and on resume.
3. **Ref publication after sign-out.** `project/src/work_items/action.rs:1628–1655` checks admission
   before building the tree, then creates the commit and updates the ref without rechecking. Recheck
   immediately before the commit object and again immediately before the ref update (use the ref update
   with the expected old value). The remaining gap is only the final Git call (accepted).
4. **Assistant save bypasses the goal's delivery gate (floor).** The handoff opens the design in the
   existing checkout (`tickets/work_items_delegation.rs:320–335`), and `save_job.rs:382–400,775–787`
   accepts that lease's branch — including the goal's **destination** — and adopts the save there with
   no measurement or acceptance. Rule: **the assistant's work is recorded only on the bound goal's own
   copy** — reuse `checkout_goal(reference, tip)` from Task 7 fix 5: the assistant's save / record
   writes are admitted only when the checked-out branch belongs to the bound goal (its task branch, a
   goal ticket's branch, or a contribution copy of those). On the destination or anything else: refuse
   in plain words ("The assistant works in the goal's own copy. Open the goal's copy, then ask again.")
   and make the handoff open / switch to the goal's copy instead of the current checkout if that is
   simple (if it needs a new mechanism, refuse and return the alternative).
5. **Cross-goal ticket scope.** `project/src/command/work_items.rs:746–756` lets a ticket edit add
   another goal as a parent; `gate.rs:551–559` then counts it under the second goal. Simplest: **a Work
   Item's `parent` links are fixed at creation** — any edit that adds, removes or changes a `parent`
   link is refused for every caller (no product flow re-parents).

6. **Assistant delivery can misreport a published result.** `work_items_session/dispatch.rs:844,872,887`
   installs `admission` instead of the callback that marks the write started, so a Git error after
   publication can be reported as incomplete and settled as "no effect". Install the write-started
   marker at the boundary (alongside the admission check): once the first durable effect happened, the
   outcome is Recorded or Uncertain with read-back — never "no effect".
7. **A second production API for human delivery.** `project/src/work_items/deliver.rs:637` accepts a
   human actor and supplied check ids with `authorized: &|| true`, bypassing acceptance; its callers
   are fixtures. Gate it `#[cfg(any(test, feature = "test-support"))]` (or remove it) so no production
   code can reach it; production human delivery stays the acceptance writer only.

Also (checklist from the task review): the live bridge fixture snapshots readiness and accepts **any**
RPC error (`agent_chat/mod.rs:3184`, `goal_tests.rs:1844`) — make the bridge tests assert the
**typed** readiness refusal and live withdrawal (readiness revoked while the turn runs).

Also (checklist, small, take it): the Assistant's goal closure prechecks the destination and evidence
refs but omits them from the final transaction (`project/src/work_items/panel_goal.rs:1675–1696`) — put
them in the closure's expected-ref set.

Tests (RED first): reload the page after admission → not ready, the queued write refused; close the page
/ cancel the turn while a worker is paused before its first write → no object, no ref; account switch
between tree build and ref update → no ref moved; assistant save on the destination → refused, file
saved but nothing recorded on the destination (say so truthfully), on the goal copy → recorded; ticket
edit adding a second goal parent → refused; closure with the destination moved after precheck → not
recorded (stale). Reruns: readiness tests, host `panel_` / `window_work` / `goal_` / `work_items_` /
`tickets_`, project both modes, strict clippy, MCP, UI suites, browser fixtures, bundle, whole host once.

Return: status, commits, RED and GREEN one line each, test summary, "Simpler alternatives:", rulings needed.
