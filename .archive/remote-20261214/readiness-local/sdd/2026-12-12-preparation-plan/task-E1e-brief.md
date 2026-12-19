### Task E1e: Refresh the local joint snapshot with the latest reviewed fix heads

The worktree is `client-014-joint`, branch `local/v014-joint-rehearsal`, HEAD `ca0f2b1`. It is local only: never push it. The #164 Windows experiments are finished, so the joint may change again.

New inputs:

| Fix | Previous joint input | New head | Branch |
|---|---|---|---|
| D1 (#176) | `12eef8e` | `4eb6e64` (adds `RECORD_READS` for `work_item.gate` / `open_decisions`) | `fix/v014-work-items-entry` |
| C1 (#177) | `8ab9e38` | `035fddc` (New Project refusals, applied state first, `derived` rows, zh assertions) | `fix/v014-project-setup` |
| A2 (#164 restore) | none | `56d116c`, on top of A1 `f54e4c2` (already in joint) | local `fix/v014-restore-164`, in the Client object store at `/home/hyjing/Code/intgral/intcad-client` (shared worktree refs) |

A2 is under a scoped re-review. If it changes, the controller will ask for the delta to be merged.

- [ ] First run `git ls-remote origin`: `develop`, `feat/work-items-91`, `feat/work-items-desktop-actions`, `feat/work-items-agent-first`, `fix/v014-work-items-entry`, `fix/v014-project-setup`. Stop if any upstream moved from the ledger values, other than the two fix branches now at `4eb6e64` and `035fddc`.
- [ ] Merge `4eb6e64`, then `035fddc`, then `56d116c` with `--no-ff`, one at a time. C1's merge base can fall back to `0996a1b`. If it does, resolve to the joint plus C1's own diff, as in E1b. Check every merge with `git diff <prev> <merge> -- . ':!desktop/SOURCES.tsv' | git patch-id --stable`, which must equal the fix's own range patch-id:
  - D1: `12eef8e..4eb6e64`
  - C1: `8ab9e38..035fddc`
  - A2: `f54e4c2..56d116c`
- [ ] For `SOURCES.tsv`, keep the union of rows and refresh each SHA-256 to the merged bytes. Each fix's dispositions win for the files it changed. Add no rows that no input has.
- [ ] Run the joint checks from a fresh, empty private `TMPDIR`:
  - all `SOURCES.tsv` rows against the actual bytes;
  - vendor notices, attribution, the `.github/scripts` tests and `git diff --check`;
  - ui-egui `account_entry`, `locale_ids`, `notice_words`, `web_text_order` and `dfm_review`;
  - the `solidcraft-account-native` tests;
  - the full `solidcraft` host suite (3 known failures; name any other), and confirm that the A1/A2 account tests, `new_project_tests`, `prefs_tickets_tests` and `assistant_ticket_writes_tests` pass, including `every_listed_read_passes_a_signed_out_chat_turn`;
  - `intcad-project --features test-support` (`TMPDIR` must be empty afterwards);
  - `solidcraft-mcp`.
- [ ] Commit. Append "E1e" to `task-E1b-report.md` with:
  - inputs and merge SHAs and trees;
  - the patch-id matches;
  - every check result;
  - the final HEAD, tree and a clean status.
