# Tickets Formal Delivery Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans or superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Let a signed-in person explicitly deliver a fixed, read-only local candidate from Tickets.

**Architecture:** Start a separate comparison from the owning task into an explicitly selected local destination. Prepare locks the candidate and the reviewing account. The native route compares the exact in-memory review to the durable Git review and uses the existing receipt writer; it does not expose raw receipt writes.

**Tech Stack:** Rust, Git CLI, existing React Tickets surface.

**Spec:** [Approved integration and delivery](https://github.com/intgral-ai/intcad-doc/blob/c84f6374cc7c84a99fd7084b725f3f241fd0f594/docs/future/work-items.md#integrate-a-contribution-or-deliver-to-a-target), #97/#98.

## Global Constraints

- Bind the human's confirmation to `(item, S, target ref, P, C)` and the active native account. Approval is inspection, not measurement.
- Keep task publication, delivery, remote push and goal closure separate. No Assistant or MCP writes.
- Require exclusive editing access and an unchecked-out local destination. No live-session reconciliation in this slice.
- Show exact change paths and candidate identity, with frozen geometry preview for the already-supported native primitive slice.

## Review Focus

- Moved destination, changed source or substituted private review must not create a receipt.
- Another account, prior comparison or different candidate must not reuse confirmation.
- Already-reachable source may be reviewed without inventing a second parent; repeating an existing delivery must not create another receipt for the same source.

### Task 1: Native and webview confirmation

- [x] Add `panel_delivery_requires_the_reviewed_target_and_human` with explicit review, account mismatch, stale-target refusal/no receipt, and fresh confirmation whose only extra tree entry is the receipt.
- [x] Run the focused test; expect absent panel entry points.
- [x] Implement delivery comparison, frozen review inventory, native confirmation, and a separate native Tickets IPC action. Use local exact objects and pass both source and candidate verification to the ref transaction.
- [x] Build the generated page and check browser fixtures for explicit review and confirmation, stale error and retained candidate.
- [x] Verify project, MCP, native desktop, reproducible bundle and attribution.
- [ ] Close independent review, push and update #98. Linux and Windows real-window evidence remains separate.
