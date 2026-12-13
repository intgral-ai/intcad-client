# Checked-Out Work Items Publication Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or superpowers:subagent-driven-development. Track each step and verify the result.

**Goal:** Make checked-out delivery, revert, and selected-path restore recoverable without a forced checkout.

**Architecture:** Use the existing action journal and recovery gate while the caller holds the project writer lock. Snapshot exact regular-file changes and preserve both versions before updating the checkout with Git's two-tree safety checks; validate the resulting checkout and update the target ref with expected-old and any source guards.

**Tech Stack:** Rust project crate and Git plumbing; no new dependency.

**Spec:** [Approved Work Items design](https://github.com/intgral-ai/intcad-doc/blob/c84f6374cc7c84a99fd7084b725f3f241fd0f594/docs/future/work-items.md#integrate-a-contribution-or-deliver-to-a-target), [#93](https://github.com/intgral-ai/intcad-client/issues/93).

## Constraints and review focus

- Keep local delivery source/candidate ref checks. Never replay a recovery action onto possibly external bytes. A branch checked out elsewhere is refused.
- Do not publish dirty, concealed-index, unsafe-filter, untracked-destination or unsupported file inputs. Fail closed if the candidate cannot be represented faithfully in the checkout.
- Git and the filesystem do not share one transaction. Interrupted staged files or failed expected-old checks retain the journal for conservative recovery. This slice does not add automatic stale-lock reclaim or enable desktop/MCP writes.

## Task 1: Journal and verify checked-out publication

**Files:** `desktop/crates/project/src/work_items/{action,deliver}.rs`, and the existing Git tests.

- [ ] Red: reuse the subprocess recovery test pattern through `deliver::restore` and stop after the journal, after Git updates the index/files, and after the ref update. Inspect old/new payload bytes, refs, index trees and journal after reopen. Add an external edit before recovery and verify it survives.
- [ ] Add `action::publish_checked_out(git, update, expected)` for an already locked exact `RefUpdate`, with journal + guarded compare-and-set. Route delivery, revert and restore through it only for the current checkout; leave other ref updates ref-only.
- [ ] Verify normal delivery, undo and restore regressions, unsafe/dirty checkout refusal, and the process matrix with `cargo test --locked -p intcad-project`. Run the MCP write-hold suite and `git diff --check`.
- [ ] Independently review the exact invariants; push to the draft PR and update #93 with evidence and remaining limitations.
