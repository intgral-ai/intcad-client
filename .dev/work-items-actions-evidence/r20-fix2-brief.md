# R20 fix round 2/5 — P3 polish after "no open P1/P2"

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-botfix` only, branch
`feat/work-items-r20`, clean at `fd2e8636`. Fence and process as in `r20-brief.md`.
Logs `r20-fix2-*.log`; append "Fix round 2" to `r20-report.md`. The task review passed
at `fd2e863` (all prior findings addressed; one producer for the install-and-restart
step confirmed). These are its P3s; close the ones ruled below, leave the rest.

## P3s from the re-review (verbatim)

**P3** `new_project_tests.rs:464-482` + report table: the identity-saved half-written state has no page route after restart — `WorkItemsView` offers setup only when `baselineMissing`, and `GitIdentity`/`ErrorNotice` offer the identity form only after an identity refusal — yet the test opens `open_identity` directly and the report admits “No standalone read-receipt or always-visible identity button.” Sequence: identity Save outcome unverified → install/restart → “check its setup in Work Items. If setup is still offered…” → no setup is offered and the person cannot learn the identity was saved. Impact: the guidance is conditional but leaves the outcome unlearnable; the test is not a user path. Remedy: offer a small read receipt/identity status from the page, or state explicitly that no setup entry means the save completed, and test through a reachable route.

**P3** `new_project_baseline.rs:494-499`: a standalone or pre-write **missing** Git (unresolved false) shows only “Git is not installed.” with no “Nothing was written”, while old/unknown use `git_write_refused`; the missing at confirm is also pre-write. Impact: the person may wonder whether the folder was changed; the old/unknown states answer this. Remedy: use the same “Nothing was written.” composition for missing, or justify the difference; update `assert_git_install_step`.

**P3** `new_project_tests.rs` (removed hunks around the old `new_project_check_again_git_missing_child` and `new_project_outdated_git_child`): the earlier restore-Git → Check → not-found → Create-once and page-error-cleared assertions were dropped; the new fresh-restart tests cover the page route for history-started but not the missing/old verification folder’s recovery or page hand-off. Remedy: add a fresh-restart test for the missing/old verification folder, or state the intentional coverage replacement.

**P3** `new_project_unknown_git_version_child` tests unknown at open and confirm only; the old verification test covers old during Check but not an **unknown** version during a check of an unresolved write. Remedy: add the unresolved-unknown row.

**P3** `new_project_baseline.rs:478-484,514-520`: `git_version_block` matches `StoreError::GitTooOld` and `StoreError::Git(GitError::VersionUnknown)` but not `StoreError::Git(GitError::TooOld)`; `set_preview_error` sets `git_too_old` only from the dedicated variant. A directly constructed `StoreError::Git(TooOld)` would fall into the generic preview branch. Remedy: match both variants and test the construction.

**P3** `new_project_baseline.rs:454,715-724` + `6f3cf21`: `summary_warning` makes the fresh verified states informational, but no test asserts the warning/informational presentation. Remedy: assert the summary style (or document that it is visual only).

## Rulings

1. Missing Git discovered before any write says so: same "{cause} Nothing was written."
   composition as too old / unknown. With an unresolved write it keeps the "could not
   verify" form. Update the helper used by these rows.
2. One typed route: both `StoreError::GitTooOld` and `StoreError::Git(GitError::TooOld)`
   (and the unknown-version forms) reach the same step; better, make the second shape
   unrepresentable at the `From` boundary. Test the construction.
3. Reopen guidance must be learnable in each half-written state. Keep the instruction
   to restart and open the project again, then say what the person will see, truthfully,
   in one sentence that covers the cases: if Work Items asks to finish setting up
   version history or for a name and email, do that; if it does not ask, that part was
   already completed. Verify each clause against the page code (cite it) and test the
   identity-saved case through a route a person can reach (the page state after
   reopening a project whose identity is saved must show no identity request), not by
   opening the identity dialog directly. No new page control.
4. Add the unresolved-write + unknown-version row, and a fresh-restart test for a
   folder whose verification was blocked by missing/old Git (reopen with a good Git →
   truthful state → Create works once / page error cleared), restoring the coverage the
   tests-first rewrite dropped.
5. The informational-vs-warning summary style: assert it where the harness exposes it;
   otherwise document it as visual only.

Tests-first commit (say RED vs coverage), then the fix, inventory hashes last and
alone. Every recorded log starts with the SHA of a clean committed tree. Re-run the
`r20-brief.md` checks (one host suite per cargo invocation) plus bundle `--check`.
Clean committed handoff; return status, commits, one-line test summary, concerns.
