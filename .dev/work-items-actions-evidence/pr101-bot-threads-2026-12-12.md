# PR #101 unresolved Codex review threads (fetched 2026-12-12)

## Thread 1 — desktop/crates/project/src/work_items/deliver.rs (line None, original line 388, outdated=True, resolved=False)
thread id: PRRT_kwDOV8B0bc7AjMVn
comment id: 4823303687, at commit 2e42da4a46, 2026-12-07T09:32:56Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823303687

[P1] **Refuse dirty worktrees before synchronizing undo or restore**

When `revert` or `restore` targets the checked-out branch, neither operation checks for existing worktree or index changes before calling this helper. The `read-tree --reset -u` invocation then overwrites uncommitted edits, including edits to unrelated tracked files; this was reproduced in a scratch repository. Unlike `deliver`, these paths therefore silently discard user work. Check cleanliness before updating the target ref, or preserve the existing changes instead of resetting them. (`git read-tree -h` documents `-u` as “update working tree with merge result”.)

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->

## Thread 2 — desktop/crates/project/src/work_items/deliver.rs (line None, original line 317, outdated=True, resolved=False)
thread id: PRRT_kwDOV8B0bc7AjMVv
comment id: 4823303698, at commit 2e42da4a46, 2026-12-07T09:32:56Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823303698

[P1] **Validate the restore revision before interpreting absent blobs**

If the caller supplies a misspelled or unavailable `revision`, `Git::blob` converts the failed object lookup into `Ok(None)`. This loop consequently interprets every selected path as a deletion, and `restore` commits those deletions successfully instead of reporting an invalid revision. Resolve and validate the revision once before collecting changes, and distinguish an absent path in a valid tree from a failed revision lookup.

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->

## Thread 3 — desktop/crates/project/src/work_items/action.rs (line None, original line 562, outdated=True, resolved=False)
thread id: PRRT_kwDOV8B0bc7AjMV1
comment id: 4823303710, at commit 2e42da4a46, 2026-12-07T09:32:56Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823303710

[P1] **Check destination bytes before restoring an unfinished journal**

After an interrupted or failed action, the user can edit the affected files without moving HEAD. Recovery currently treats HEAD matching `journal.base` as sufficient proof to overwrite those files with backups, or delete them if they were newly created. This destroys subsequent user edits even though the journal contains old and new hashes that could identify an unexpected destination state. Compare the current bytes against the recorded states and preserve unexpected bytes for manual recovery rather than overwriting them.

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->

## Thread 4 — desktop/crates/project/src/work_items/action.rs (line None, original line 369, outdated=True, resolved=False)
thread id: PRRT_kwDOV8B0bc7AjMV6
comment id: 4823303722, at commit 2e42da4a46, 2026-12-07T09:32:56Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823303722

[P2] **Preserve installed pending bytes before rolling back an action**

If installation succeeds but a later step fails, such as the expected ref update being rejected, `install` has already renamed each staged file out of the staging directory. `restore_after_failure` then overwrites the installed destinations with backups and copies the now-empty staging directory into `pending`. The action's new bytes are consequently unavailable for the promised inspection or retry. Keep a separate staged copy, or recover the new bytes from the installed files before restoring their old contents.

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->

## Thread 5 — desktop/crates/project/src/work_items/integrate.rs (line None, original line 224, outdated=True, resolved=False)
thread id: PRRT_kwDOV8B0bc7AjMWB
comment id: 4823303731, at commit 2e42da4a46, 2026-12-07T09:32:56Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823303731

[P2] **Resolve a deleted conflict side by removing the path**

For a modify/delete conflict, choosing the side that deleted the file always fails here because that side has no index stage to check out. The exposed choices provide no alternative deletion operation: `Third` can only write a file, so this conflict cannot be resolved in favor of deletion through the command API. Detect the missing selected stage and remove and stage the path instead. `git checkout -h` describes `--ours` and `--theirs` as checking out a version “for unmerged files”; a scratch modify/delete merge confirms the deleted side returns “does not have their version”.

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->

## Thread 6 — desktop/crates/project/src/work_items/migrate.rs (line None, original line 298, outdated=True, resolved=False)
thread id: PRRT_kwDOV8B0bc7AjXgS
comment id: 4823379944, at commit 3cdf9a44df, 2026-12-07T09:39:58Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823379944

[P1] **Resolve canonical legacy references during import**

For tickets saved by the current legacy store, `parent`, `goal`, and `waits` contain canonical UIDs: `project/tickets.rs::write` translates displayed ticket numbers to UIDs before serialization (lines 932–936). However, `legacy_ids` maps only displayed numbers such as `T-1` to UIDs, so these lookups reject valid relationships and omit their links from the imported definitions. The import test uses a displayed `G-1` reference and therefore misses the actual persisted format. Resolve references through the canonical `ids` map as well as `legacy_ids` for all three relationship fields.

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->

## Thread 7 — desktop/crates/project/src/work_items/migrate.rs (line None, original line 498, outdated=True, resolved=False)
thread id: PRRT_kwDOV8B0bc7AjXga
comment id: 4823379960, at commit 3cdf9a44df, 2026-12-07T09:39:58Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823379960

[P1] **Isolate the import receipt from pre-existing staged changes**

If the user has unrelated staged changes when calling `work_item.migrate`, this builds the receipt commit from those changes too, silently committing them under the import message. Import never checks index cleanliness, and staging only the receipt does not remove existing staged entries. The [Git documentation](https://git-scm.com/docs/git-write-tree) confirms that `write-tree` “Creates a tree object using the current index”; reproducing this command sequence in a scratch repository included an unrelated staged model edit in the import commit. Build the receipt tree from the captured baseline with a private index, or refuse existing staged changes before modifying the receipt or index.

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->

## Thread 8 — desktop/crates/project/src/command/work_items.rs (line None, original line 126, outdated=True, resolved=False)
thread id: PRRT_kwDOV8B0bc7Ajji-
comment id: 4823461550, at commit 5ca3d0a8e5, 2026-12-07T09:47:31Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823461550

[P2] **Read fetched items' events from the discovered tip**

When an item exists only under a fetched `refs/remotes/<remote>/task/<id>` ref, `load(id)` successfully finds its definition, but `events(id)` requires a local `refs/heads/task/<id>` branch and returns `StoreError::Missing`. Consequently, `work_item.list` shows the fetched item while `work_item.inspect` cannot open it, even when there is no divergence. Read the events using `events_at(id, &found.tip)` so inspection works for remote-only items too.

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->

## Thread 9 — desktop/crates/project/src/work_items/git.rs (line 729, original line 429, outdated=False, resolved=False)
thread id: PRRT_kwDOV8B0bc7AjjjG
comment id: 4823461564, at commit 5ca3d0a8e5, 2026-12-07T09:47:31Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823461564

[P2] **Preserve the source file mode during selected-path restore**

When `restore` selects an executable file or symbolic link, it collects only the blob bytes and passes them through this helper, which unconditionally records mode `100644`. The restored executable therefore loses its executable bit, and a symbolic link becomes a regular file containing its target string. This was reproduced with the command sequence used here; `git update-index -h` documents `--cacheinfo <mode>,<object>,<path>`, so the hard-coded mode controls the resulting entry. Carry the source revision's mode through restoration alongside its blob.

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->

## Thread 10 — desktop/crates/project/src/work_items/store.rs (line 680, original line 607, outdated=False, resolved=False)
thread id: PRRT_kwDOV8B0bc7AjjjM
comment id: 4823461574, at commit 5ca3d0a8e5, 2026-12-07T09:47:32Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823461574

[P2] **Validate the seen tip while holding the writer lock**

If another writer advances the item's branch after this `seen` check but before `commit_on_ref` acquires its lock, the edit is accepted against an unseen revision. `commit_on_ref` rereads the newer tip and uses it as both parent and update expectation, so the ref update succeeds while replacing the intervening definition with the stale caller's complete item. Move the comparison inside the locked operation and retain the caller's expected tip through the update so concurrent edits produce a conflict instead of silently overwriting one another.

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->

## Thread 11 — desktop/crates/project/src/work_items/action.rs (line None, original line 292, outdated=True, resolved=False)
thread id: PRRT_kwDOV8B0bc7AjzAj
comment id: 4823564583, at commit 5397b62102, 2026-12-07T09:56:30Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823564583

[P1] **Verify the action's bytes before advancing the branch**

When Git normalizes staged content—for example, CRLF input in a repository with `core.autocrlf=true`—verification fails only after the branch has advanced. The error handler then restores the old files and index without restoring the branch, so the command reports failure despite publishing a commit and leaves a staged reversal behind. Reproducing this sequence committed LF bytes instead of the requested CRLF bytes and left HEAD advanced after rollback. Verify the newly created commit before updating the branch so a verification failure cannot publish the rejected action.

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->

## Thread 12 — desktop/crates/project/src/work_items/action.rs (line 875, original line 487, outdated=False, resolved=False)
thread id: PRRT_kwDOV8B0bc7AjzAs
comment id: 4823564598, at commit 5397b62102, 2026-12-07T09:56:31Z, https://github.com/intgral-ai/intcad-client/pull/101#discussion_r4823564598

[P2] **Protect checked-out task branches during tree-only updates**

If the user checks out an item's `task/<id>` branch and then comments, edits, or records a check, this helper advances that branch while leaving its index and worktree at the previous tree. A new event consequently appears as an already-staged deletion, and `Writer::begin` rejects subsequent project actions as dirty; an ordinary commit can also remove the event again. The private-index/ref-update sequence reproduces this on a clean checked-out task branch. Refuse mutations of checked-out task branches, or safely synchronize their index and worktree while preserving existing edits.

Useful? React with 👍 / 👎.

<!-- codex-code-review-finding:v1 -->
