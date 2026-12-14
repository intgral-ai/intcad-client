# Work Items Integration Resume Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Resume an unresolved or partially resolved Work Items integration without silently remerging newer inputs.

**Architecture:** Keep the existing detached integration worktree and native merge index. Store a local checkpoint that binds both named refs, pinned commits, base, and the raw index digest. Reopening takes the project writer lock and validates the checkpoint before permitting more mutations.

**Tech Stack:** Client Rust project crate, Git plumbing, private JSON checkpoint.

**Spec:** [Approved Work Items design](https://github.com/intgral-ai/intcad-doc/blob/c84f6374cc7c84a99fd7084b725f3f241fd0f594/docs/future/work-items.md#integrate-a-contribution-or-deliver-to-a-target), [Client #95](https://github.com/intgral-ai/intcad-client/issues/95).

## Global Constraints

- Keep contributor refs unchanged during resolve, checkpoint, resume and cancel. Formal delivery and publish-to-task are separate operations.
- A changed ref, merge state, staged file, or unstaged edit is not auto-adopted. Preserve the detached worktree for inspection.
- Keep the project write route headless for this slice; the existing Tickets surface and MCP write hold are unchanged.
- Use the existing Git compatibility floor. Validate on Linux now; Windows real-window acceptance is separate.

## Review Focus

- New process after a partial resolution must reopen the same index; it must not rerun `git merge`.
- A moved source or target must invalidate the old session, even when the merged file would happen to be identical.
- An external edit to an already resolved file, or an index mutation, must not be accepted as an app resolution.
- A corrupt manifest or unexpected worktree location must not permit mutation or cleanup outside the owned scratch directory.
- Cancellation removes only that session's worktree and checkpoint; it never advances or rewinds either branch.

## Task 1: Preserve and validate a pending integration

**Files:** `desktop/crates/project/src/work_items/integrate.rs`, `desktop/crates/project/tests/work_items_git.rs`.

**Interfaces:** Keep `Integration::start`. Add `Integration::checkpoint(self) -> Result<String, IntegrationError>` and `Integration::resume(root: &Path, id: &str) -> Result<Integration, IntegrationError>`. Derive the owned worktree path from the validated session ID, not from a path supplied by the caller or checkpoint.

- [ ] Add `integration_resume_preserves_one_of_two_resolutions`: resolve one of two files, checkpoint and drop the writer, then resume and assert the same worktree still has the first staged result and exactly the other conflict. Resolve the second and verify two parents and unchanged source/target refs.
- [ ] Run `cargo test --locked -p intcad-project integration_resume`; observe that the old drop flow cannot resume.
- [ ] Record an atomic versioned checkpoint under the repository-private worktree state. Include full source/target refs and commits, base, expected merge HEAD, and raw index digest. Also bind worktree file bytes/modes needed to detect external changes; do not use `status` alone as a snapshot.
- [ ] Add `integration_resume_refuses_external_changes`: independently move either ref, change the index, and change a resolved working file in disposable fixtures. Each stale resume must preserve the original workspace, refuse mutation, and leave both contributor refs untouched. A corrupt checkpoint or unexpected worktree registration must also refuse.
- [ ] On explicit cancel, validate exact session ownership before cleanup. Add `integration_cancel_does_not_touch_other_worktrees` with two sessions and compare both contributor refs before/after.
- [ ] Run `cargo test --locked -p intcad-project` and `git diff --check`; require independent review. Commit and update #95 with results.

## Task 2: Hand the same session back to the command caller

**Files:** `desktop/crates/project/src/command/work_items.rs`, `desktop/crates/project/tests/work_items_commands.rs`.

**Interfaces:** A conflict reply includes `integrationId`. A new call accepts `source` and `target`; a resumed call supplies `integrationId` instead of source/target, plus `resolutions`. Explicit cancel is a local `doc_only()` command accepting the session ID. The existing frozen review and delivery fields remain unchanged.

- [ ] Add `integration_command_resumes_only_the_named_checkpoint`: create two conflicts, resolve one in a later invocation, assert the same ID and one unresolved path, then complete without changing either contributor branch. Include command-level tests for a moved ref and a request that supplies both ID and replacement refs.
- [ ] Run the command test and confirm failure before implementing the contract.
- [ ] Return a checkpoint ID instead of cancelling on unresolved conflicts. Reopen by validated ID before applying new choices. Keep the item association fixed once set; reject substitutions. Cancel through the ownership-checked path.
- [ ] Run `cargo test --locked -p intcad-project` and `cargo test --locked -p solidcraft-mcp --test ticket_write_hold`; require independent review. Commit and update #95.

**Out of scope for this plan:** Third-result desktop editor validation, independent writer processes for opposite branches, coordinated checked-out target publication, final UX approval, and Linux/Windows real-window acceptance.
