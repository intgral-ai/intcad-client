## Task 1: Preserve and validate a pending integration

**Files:** `desktop/crates/project/src/work_items/integrate.rs`, `desktop/crates/project/tests/work_items_git.rs`.

**Interfaces:** Keep `Integration::start`. Add `Integration::checkpoint(self) -> Result<String, IntegrationError>` and `Integration::resume(root: &Path, id: &str) -> Result<Integration, IntegrationError>`. Derive the owned worktree path from the validated session ID, not from a path supplied by the caller or checkpoint.

- [ ] Add `integration_resume_preserves_one_of_two_resolutions`: resolve one of two files, checkpoint and drop the writer, then resume and assert the same worktree still has the first staged result and exactly the other conflict. Resolve the second and verify two parents and unchanged source/target refs.
- [ ] Run `cargo test --locked -p intcad-project integration_resume`; observe that the old drop flow cannot resume.
- [ ] Record an atomic versioned checkpoint under the repository-private worktree state. Include full source/target refs and commits, base, expected merge HEAD, and raw index digest. Also bind worktree file bytes/modes needed to detect external changes; do not use `status` alone as a snapshot.
- [ ] Add `integration_resume_refuses_external_changes`: independently move either ref, change the index, and change a resolved working file in disposable fixtures. Each stale resume must preserve the original workspace, refuse mutation, and leave both contributor refs untouched. A corrupt checkpoint or unexpected worktree registration must also refuse.
- [ ] On explicit cancel, validate exact session ownership before cleanup. Add `integration_cancel_does_not_touch_other_worktrees` with two sessions and compare both contributor refs before/after.
- [ ] Run `cargo test --locked -p intcad-project` and `git diff --check`; require independent review. Commit and update #95 with results.

