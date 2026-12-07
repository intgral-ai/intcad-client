# Work Items Task Publication Implementation Plan

> **For agentic workers:** Use test-driven development and verify each step before review.

**Goal:** Publish a frozen contribution to its owning task branch without recording a formal delivery.

**Architecture:** Load the frozen candidate from the local review ID, verify its item, tree and parents, and update only `refs/heads/task/<item>`. Use one expected-old ref transaction to guard source, candidate and target. Checked-out targets use the existing journaled publication boundary.

**Tech Stack:** Client Rust project crate and Git.

**Spec:** [Approved contribution integration and delivery](https://github.com/intgral-ai/intcad-doc/blob/c84f6374cc7c84a99fd7084b725f3f241fd0f594/docs/future/work-items.md#integrate-a-contribution-or-deliver-to-a-target), [Client #95](https://github.com/intgral-ai/intcad-client/issues/95).

## Constraints and review focus

- Refuse a stale expected target, stale source, replaced candidate, or different item. Retain the candidate for comparison.
- Keep the contribution's history and the original checked-out branch when publishing a different branch. Do not append a delivery receipt or push a remote.
- Refuse a target checked out elsewhere. The new headless command remains in the assistant write hold.

## Task 1: Publish the exact reviewed contribution

**Files:** `work_items/integrate.rs`, `work_items/deliver.rs`, `command/work_items.rs`, command tests and MCP guard tests under `desktop/crates/`.

- [ ] Add a real Git command regression: freeze a candidate for a task, move the target, assert rejection and candidate retention, then verify success only from the original expected target. Exercise wrong expected SHA, wrong item, moved source, and published parent/tree IDs.
- [ ] Make `work_item.integrate_publish` accept `item`, `review`, and `expectedTarget`. Reuse guarded checkout publication without creating a receipt. Add the command to the MCP write hold.
- [ ] Run the project and MCP hold suites plus `git diff --check`; independently review before closing the slice. Push and update #95 with evidence.
