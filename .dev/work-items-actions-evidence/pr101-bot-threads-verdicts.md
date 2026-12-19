# PR #101 bot-thread verdicts — A = 76ad7a9, B = 0ade012 (2026-12-12)

**1. deliver.rs — dirty worktree overwritten by revert/restore (thread at 2e42da4, P1)**
- Claim: user has an uncommitted tracked edit; `work_item.revert` or `work_item.restore` on the checked-out branch updates the ref and `read-tree --reset -u` overwrites the edit (old code at deliver.rs:388).
- A 76ad7a9: FIXED — `revert` refuses a dirty checked-out target via `deliver.rs:692-694` and `action.rs:748-762`; `restore` reaches the same check through `publish_target`/`publish_checked_out` (`deliver.rs:783-787` → `action.rs:560-570`), and the checkout step is two-tree `read-tree -m -u` (`action.rs:717`). Test: `checked_out_publication_admission_ignores_the_desktop_editors_own_local_artifacts` (`action.rs:1930`); no restore-specific dirty test.
- B 0ade012: FIXED — `deliver.rs:739-741`, `deliver.rs:830-834` → `action.rs:747-764`; same two-tree read-tree at `action.rs:920`; dirty/index check at `action.rs:1015-1028`. Test: `action.rs:6251`.

**2. restore revision validation (thread at 2e42da4, P1)**
- Claim: a misspelled/unavailable revision makes `Git::blob` return `None`, so `restore` interprets every selected path as a deletion and commits them.
- A 76ad7a9: FIXED — `restore_tree` resolves `commit_tree(revision)` before reading any entry (`git.rs:649-663`), and only then distinguishes an absent path in a valid tree; `regular_tree_entry` at `git.rs:666-672`. Test: `selected_path_restore_rejects_an_unknown_revision_without_changing_the_target` (`tests/work_items_git.rs:1507`).
- B 0ade012: FIXED — `git.rs:1210-1224` and `git.rs:1227-1233`; test at `tests/work_items_git.rs:1907`.

**3. recovery overwrites later edits after an interrupted action (thread at 2e42da4, P1)**
- Claim: recovery treats `HEAD == journal.base` as proof, restores backups over later user edits, or deletes newly created files, even though the journal records old/new hashes.
- A 76ad7a9: FIXED — `original_is_intact` also requires each destination's current digest and backup digest to equal the recorded old state (`action.rs:1076-1101`); anything else archives both versions as `Recovery::Manual` without writing (`action.rs:946-957`). Tests: `recovery_does_not_replace_a_later_worktree_edit_when_head_matches_the_journal` (`tests/work_items_git.rs:373`) and `recovery_does_not_remove_an_external_create_that_matches_the_pending_bytes` (`tests/work_items_git.rs:386`).
- B 0ade012: FIXED — `action.rs:4051-4076` and `action.rs:3829-3843`; tests at `tests/work_items_git.rs:382` / `:395`.

**4. installed pending bytes lost when a later step fails (thread at 2e42da4, P2)**
- Claim: `install` renames staged files away; if the ref update then fails, `restore_after_failure` restores backups and copies the now-empty staging directory into `pending`, so the new bytes are unavailable.
- A 76ad7a9: FIXED — the error branch no longer rolls back (`action.rs:338-347`); a durable copy is written to `staging` before install (`action.rs:238-246`), and the journal/staging/backups stay for recovery. Test: `recovery_preserves_actual_interrupted_install_and_publication` (`action.rs:1614`) archives both old and new bytes.
- B 0ade012: FIXED — `action.rs:506-517` and `action.rs:404-412`; test at `action.rs:5924`.

**5. modify/delete conflict cannot choose the deleted side (thread at 2e42da4, P2)**
- Claim: choosing the side that deleted a path runs `git checkout --ours/--theirs`, but that side has no index stage, so the resolution always fails and the API has no deletion-resolution route.
- A 76ad7a9: FIXED — a missing selected stage is detected and `git rm -f -- <path>` stages the deletion (`integrate.rs:563-574`). Test: `integration_can_choose_the_deleted_side_without_moving_either_branch` (`tests/work_items_git.rs:931`).
- B 0ade012: FIXED — `integrate.rs:570-581`; test at `tests/work_items_git.rs:1076`.

**6. migrate drops canonical-UID legacy links (thread at 3cdf9a4, P1)**
- Claim: schema-3 `parent`, `goal` and `waits` hold canonical UIDs, but lookup used only `legacy_ids` (displayed `T-1`/`G-1`), so valid relationships were unresolved and omitted.
- A 76ad7a9: FIXED — `resolve_link` tries the canonical `ids` map first and then `legacy_ids` for all three fields (`migrate.rs:346`); test `legacy_import_preserves_uid_links_written_in_schema_three` uses schema-3 UIDs (`tests/work_items_git.rs:539`).
- B 0ade012: FIXED — `migrate.rs:348`; test at `tests/work_items_git.rs:548`.

**7. migrate receipt includes pre-existing staged changes (thread at 3cdf9a4, P1)**
- Claim: `write-tree` builds the receipt from the user's current index, so an unrelated staged edit is committed under the import message; import never checks index cleanliness.
- A 76ad7a9: FIXED — the receipt tree is built in a private temporary index with `tree_from` (`migrate.rs:631`), and the baseline is required clean (`migrate.rs:637`, `migrate.rs:661-666`); test `legacy_import_does_not_publish_unrelated_staged_changes` asserts import errors and HEAD/index are unchanged (`tests/work_items_git.rs:728`).
- B 0ade012: FIXED — `migrate.rs:633`, `migrate.rs:639`, `migrate.rs:663-668`; test at `tests/work_items_git.rs:829`.

**8. inspect cannot read events of a remote-only item (thread at 5ca3d0a, P2)**
- Claim/sequence: an item exists only under `refs/remotes/<remote>/task/<id>`; `work_item.list` and `load` find it, but `work_item.inspect` calls `events(id)`, which requires a local `refs/heads/task/<id>` and returns `StoreError::Missing`.
- A 76ad7a9: STILL PRESENT — `discover` includes remote refs (`store.rs:471-489`) and `load` accepts a remote-only found item, but `events` uses `task_ref(id)` and errors (`store.rs:582-589`); `inspect` calls it at `command/work_items.rs:142-144`. No remote-only inspect test (`panel_reads_stable_ids...` at `tests/work_items_commands.rs:1022` has local and remote at the same tip; panel itself correctly uses `events_at(found.tip)` at `panel.rs:1897`).
- B 0ade012: STILL PRESENT — `store.rs:736-744`, `command/work_items.rs:142-144`; panel still uses `events_at(found.tip)` at `panel.rs:2580`.
- Severity: P2 (inspect is blocked for every fetched-only item). Smallest remedy: `work_item.inspect` should call `store.events_at(id, &found.tip)` instead of `events(id)`.
- Test to pin it: `remote_only_item_inspect_reads_events_from_the_fetched_tip` — create/comment, delete the local task ref, leave `refs/remotes/origin/task/<id>`, then assert inspect succeeds and returns the event.

**9. selected-path restore loses executable mode and converts symlinks (thread at 5ca3d0a, P2)**
- Claim: `restore` collected only blob bytes and passed them through a helper that hard-coded mode `100644`; an executable lost its bit and a symlink became a regular file containing its target.
- A 76ad7a9: FIXED — `restore_tree` reads `(mode, object)` with `regular_tree_entry` and writes `--cacheinfo <mode>,<object>,<path>` (`git.rs:649-663`, `git.rs:666-672`); symlinks are now refused rather than converted (`git.rs:670`). Test `selected_path_restore_preserves_the_source_file_mode` asserts `100755` (`tests/work_items_git.rs:1560`); no symlink-restore test.
- B 0ade012: FIXED — `git.rs:1210-1224`, `git.rs:1227-1233`; test at `tests/work_items_git.rs:1962`.

**10. seen-tip check races the writer lock (thread at 5ca3d0a, P2)**
- Claim/sequence: `edit` reads the tip and compares `seen`, then `commit_on_ref` takes the lock and rereads the tip as both parent and expected-old. If another writer commits in that gap, the stale edit is built on the newer tip and its full definition silently replaces the concurrent edit; no conflict is reported.
- A 76ad7a9: STILL PRESENT — check at `store.rs:675-686`, lock/read/update at `action.rs:842` and `action.rs:875`. Existing test `editing_an_item_preserves_unknown_members_and_checks_the_seen_tip` (`tests/work_items_git.rs:485`) only covers a sequential stale `seen`, not the race.
- B 0ade012: STILL PRESENT — `store.rs:830-841`, `action.rs:1193` and `action.rs:1226`; test at `tests/work_items_git.rs:494`.
- Severity: P2 (wrong result; the overwritten commit is still in history, but the branch loses the concurrent edit). Smallest remedy: pass `seen` into `commit_on_ref`, compare it with `base` after acquiring the lock, and use `seen` as the expected-old value; return `Conflict` on mismatch.
- Test to pin it: two `Store` handles/processes with a deterministic pause between the seen check and lock acquisition; the second `edit` must return `StoreError::Conflict` and leave the first commit as the tip.

**11. action verifies bytes only after advancing the branch (thread at 5397b6, P1)**
- Claim: Git normalizes staged content (for example CRLF with `core.autocrlf=true`); `verify` fails only after `update_ref`, and the old error handler restores files/index but not the branch, so the command both publishes a rejected commit and leaves a staged reversal.
- A 76ad7a9: FIXED — `self.verify(&commit, changes)` and the index-tree check precede `update_ref` (`action.rs:315-321`); failure now leaves the journal for recovery instead of rolling files back (`action.rs:338-347`). Test `staged_tree_verification_refuses_an_unselected_index_entry` exercises `verify` (`action.rs:1813`); no test pins the ordering or the CRLF case.
- B 0ade012: FIXED — `action.rs:483-489`, error path `action.rs:506-517`; test at `action.rs:6134`; same test gap.

**12. tree-only updates advance a checked-out task branch (thread at 5397b6, P2)**
- Claim/sequence: user checks out `task/<id>`; a comment, edit or check calls `commit_on_ref`, which advances that branch without touching the index/worktree. The new event appears as a staged deletion, `Writer::begin` then rejects project actions as dirty, and an ordinary commit can drop the event again.
- A 76ad7a9: STILL PRESENT — `commit_on_ref` has no `current_ref` guard and calls `git.update_ref` at `action.rs:875` (`action.rs:824-875`); callers: `store.rs:650` (comment), `store.rs:697` (edit), `check.rs:170` (check report). No test covers a checked-out task branch.
- B 0ade012: STILL PRESENT — `action.rs:1175-1226` (update at `action.rs:1226`); callers `store.rs:805`, `store.rs:852`, `check.rs:181`.
- Severity: P2 (blocks subsequent project actions; the event commit is recoverable from reflog, but an ordinary commit removes it from the branch tip). Smallest remedy: refuse `commit_on_ref` when `current_ref(git, ref_name)`, or route checked-out task branches through the checked-out publication path that updates index/worktree under the dirty check.
- Test to pin it: check out `task/<id>`, call `work_item.comment`/`edit`/`check`, then assert the index/worktree match the new tip, `git status` is clean, `Writer::begin` succeeds, and the event survives an ordinary commit (or the mutation is refused with an actionable error).

**Summary:** FIXED at A: 9; FIXED only at B: 0; STILL PRESENT at B: 3; NOT A DEFECT: 0; CANNOT TELL: 0.
