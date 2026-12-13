# Work Items Task Publication Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Publish a frozen contribution to its owning task branch without recording a formal delivery.

**Architecture:** Load the frozen candidate from the local review ID, verify its item, tree and parents, and update only `refs/heads/task/<item>`. Use one expected-old ref transaction to guard source, candidate and target. The headless command can reuse journaled publication in its owning checkout; Tickets cannot update a checked-out branch until it has live-session reconciliation.

**Tech Stack:** Rust, Git CLI, existing React Tickets webview.

**Spec:** [Approved contribution integration and delivery](https://github.com/intgral-ai/intcad-doc/blob/c84f6374cc7c84a99fd7084b725f3f241fd0f594/docs/future/work-items.md#integrate-a-contribution-or-deliver-to-a-target), [Client #95](https://github.com/intgral-ai/intcad-client/issues/95) and [#98](https://github.com/intgral-ai/intcad-client/issues/98).

## Global Constraints

- No auto-publication after Prepare, delivery receipt, remote fetch/push, or Assistant/MCP write.
- The native desktop refuses a currently checked-out task (including linked worktrees); no live session/index reconciliation is admitted in this slice.
- The approved recovery policy requires exclusive editing access during writes. The checked-out-task guard is a preflight under the project lock, not a reservation against concurrent external Git checkout. The ref transaction compares OIDs, not `HEAD` registrations. Tickets warns against checking out a task in another Git client during publication.
- Only the signed-in native Tickets route may request publication. The view sends its comparison context and displayed commit, not a ref, path, or review override.

## Review Focus

- Stale checkout token, source tip, task tip or private candidate ref cannot replay.
- A rewritten review plus a matching replacement private ref must still fail the desktop's original pin check.
- Duplicate native requests never move another ref, and the UI clearly separates local publication from delivery.

### Task 1: Existing headless publication

- [x] Add `work_item.integrate_publish` for `item`, `review` and `expectedTarget`, reuse guarded publication without a receipt, and retain the MCP write hold.
- [x] Exercise wrong expected SHA, wrong item, moved source, replaced candidate, configured hooks and the exact published parent/tree IDs. Run the project and MCP hold suites.

### Task 2: Publish the exact frozen comparison from Tickets

**Files:** `desktop/crates/project/src/work_items/{panel,panel_compare,integrate,action}.rs`, `desktop/crates/project/tests/work_items_commands.rs`, `desktop/crates/ui-egui/src/tickets.rs`, existing assistant-web Tickets source and locale inventory.

- [x] Add `panel_publication_moves_only_the_exact_unchecked_out_task` with stale and substituted review inputs, aliased ref and checked-out refusal, explicit success and unchanged source/main/live file.
- [x] Run `cargo test --locked -p intcad-project --test work_items_commands panel_publication`; observe the absent method, and then the symbolic-ref regression before the explicit direct-ref check.
- [x] Add `Panel::publish_comparison(host, context, comparison, candidate)`. Compare all trusted in-memory pins to the durable review in the existing publisher while holding the lock.
- [x] Wire the Tickets-only action and local success state, regenerate the bundle, and exercise explicit publication and stale error display in the browser fixture.
- [x] Run full project/MCP suites, native desktop check, deterministic bundle, attribution and diff checks.
- [x] Refresh the selected item only when closing a successfully published comparison, and document the approved exclusive-access boundary beside the action.
- [ ] Close independent review, push and update #98.
