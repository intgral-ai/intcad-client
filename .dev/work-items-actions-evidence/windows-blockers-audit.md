# Windows blockers — #145 Work Items, MSI 298e46a vs local head 0ade012 (read-only audit, 2026-12-12)
Scope: committed revisions only; the worktree at intcad-client-work-items-actions has another agent's uncommitted work and was not read. [F]=report/code/log fact, [G]=inference. Evidence root: …/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261212T014512Z-976524.
### 1. Case 8 repeat — G02 goal review fails with the history read limit
- Observed [F]: REPORT.md:268-272; start 04:35:00.331Z, poll 3 at 04:35:12.898Z (~12.6 s), "The goal action was not completed… Native detail: reading the project history took too long; try again" (93-g2d-poll-3.png); app.err.log has 6 lines and no Work Items line.
- 298e46a [F]: panel_goal.rs:203 → git.rs:352-354 (45 s/512) but the binding cap was git.rs:317-318, 1 s per command, whose timeout becomes ReadLimited (git_history_process.rs:214). [G] at the measured 95–207 ms, 12.6 s covers ≤132 spawns (far below 512) and the 45 s deadline was not reached; one cold cmd\git.exe start or job-resume >1 s fits. Confidence high; alternatives: OS stall, pipe/Job start delay (same 1 s deadline). CRLF/path/lock not implicated: JSON 0 CR, Box.sc 4 CR both sides, all calls force core.autocrlf=false, no index.lock or mode mismatch observed.
- Addressed [F]: f28d7f8 (facts cache + whole remaining deadline per command; its comment names the 12.6 s abort), 2a6b8c2 (60 s/2048); at 0ade012 git.rs:689-699. Tests panel_goal.rs:1143 (200 ms/spawn, ≤52 commands) and 1192 (2 s/spawn → Slow).
- Open [F]: which command exceeded 1 s; no per-command duration is logged. Settle: the retest's pass/time; on failure sample git.exe durations with ProcMon/ETW during the review. The report's sampler measured concurrency only.
- If it still fails, case 8 blocks merge. The smallest fix is already committed; no new code.
### 2. Case 11 — undo preview limited, then confirmed undo reported uncertain after the commit
- Observed [F]: 52-298-undo-review.png "The change check reached its limit. Nothing was recorded." at the preview stage (no parents/confirm shown); retry 69-298-evidence-undo-phase2-6s.png "The change may have been recorded… Git acknowledged publication but the exact ref could not be verified"; git showed main=f950079 parent fb80d54 (REPORT.md:205-220).
- 298e46a [F]: preview panel_history_change.rs:267-269 = bounded_history(false) 45 s/512, not the report's 30 s/192 prepare claim; prepare 500-501 30 s/192; publish 803-804 5 s/64. After the ref update, publish_with_ack's exact-ref probe runs on the exhausted 5 s handle and `direct(...).unwrap_or(false)` turns its ReadLimited into Uncertain (869). [G] 5 s allows only ~35 spawns at 142.8 ms while admission + unchanged + the final probe exceed it (the 64-command cap alone is 9.1 s); the ref advance proves the write. Confidence high; alternative: one >1 s command (same budget class).
- Addressed [F]: 2a6b8c2 60 s/2048 for prepare and publish (panel_history_change.rs:597-598, 907-908); checked-out results now come from the journal/checkout, not the bounded probe (action.rs:2655, panel_history_change.rs:961-1007); tests dad4d7d (200 ms/spawn, ≤48/≤51) and panel_history_change.rs:1137 lost-ack→Recorded.
- Open [F]: the report's 30 s/192 attribution is wrong (the screenshot is the preview stage); which preview limit fired is unknown. Settle: the 0ade012 retest must show "Recorded" and main at the new commit; if not, compare `git rev-parse main` with the reported commit and the receipt bytes.
- If it still reports uncertain, case 11 blocks merge. The smallest fix is committed; no new code.
### 3. One-file restore — blocked after the uncertain undo
- Observed [F]: REPORT.md:34,140,279; 76-298-evidence-restore-disabled.png; "Review one-file restore" disabled, no restore attempted.
- 298e46a [F]: panel.rs:612 refuses begin_delivery_change_preview while uncertain_delivery_targets contains (root,target); the hold is inserted at 698 on Uncertain and never cleared before process exit. Root cause is #2's false-negative verify; the hold is the consequence. Confidence high.
- Addressed [F]: #2's journal result removes the trigger; 2a6b8c2 adds clear_recovery_holds for the root-keyed holds (panel.rs:919-923); test panel.rs:3636 recovery_holds_are_keyed_by_root_and_survive_a_project_switch.
- Open [F]: after a genuine Uncertain the "new session" block remains until a recovery for that root or a new session; the restore UI has not run on Windows. Settle: after a Recorded undo the button must be enabled; confirm restore changes only Box.sc (`git diff-tree --no-commit-id --name-only undo restore` = one path), other files/refs intact, design reopens.
- If still disabled or more than the chosen file changes, case 11 blocks merge. Smallest fix if it fails: clear the hold when the live ref equals the reported commit.
### 4. #169 — fast edit then delivery review lost the unsaved marker
- Observed [F]: REPORT.md:93-102 and 281-294; Height 50→55 accepted, tab "Box •", Review delivery opened, dot cleared, disk stayed 897e907 (50); with Height 56 and a wait, the exact refusal appeared and the edit survived. The report calls the fast case tester error; [G] that dismissal is not justified by the 298e46a code.
- 298e46a [F]: tickets.rs:1399-1420 session_update_blocker checks save/load busy and session.is_dirty() only; there is no pending-apply/edit-dialog check, and the review path reloads after delivery (tickets.rs:1427+). If OK's apply is still queued when the review request is handled, the guard sees clean. Confidence medium-high; alternative: the edit applied after the guard and the reload captured dirty=false (same missing atomicity).
- Addressed [F]: f28d7f8 adds edit_in_flight and marks a pending edit dirty for the reload (tickets.rs:1797, 1865-1870, 1894+); 39776dc adds tests a_pending_edit_blocks_updates_and_prompts_before_the_reload, a_confirmed_delivery_rechecks_the_live_edit, delivery_confirm_rechecks_a_pending_edit_after_the_review_opened.
- Open [G]: the new guard uses a 1 s root-pinned checkout_symbolic_ref (tickets.rs:1849, git.rs:477); a >1 s Windows spawn now refuses with a read error instead of opening. Settle: the two prescribed runs; record tab dot, in-memory Height and disk hash before/after; watch for a read refusal. ui.inspect has no document-dirty flag, so the tab dot is the only signal.
- Addressed but Windows timing unproven; #169 itself says it blocks merge if the fast route still loses the edit. No further code unless the retest fails.
### 5. #164 — sign-in restore stuck on "Restoring your previous sign-in…"
- Observed [F]: REPORT.md:14-21; 06-298-account-stuck.png (account acct_e3c9…, Try again, Sign out); app.err.log:2 "account: local restart candidate stays signed out until its bounded online check finishes"; sign out + device sign-in worked.
- 298e46a [F]: account.rs:1664-1710 starts the restart worker; any non-SignedOut error falls back to Recovering when the local record is Active/SignedOut (1684-1688), and poll_identity restarts every 5 s (2101-2107) with no terminal error. [G] a permanent refresh rejection after the MSI upgrade is shown as an endless restore. Confidence medium; alternatives: origin/HTTP failure, unreadable store, or a worker that never finishes.
- Addressed [F]: none; the 298e46a..0ade012 account changes are email/credits/one-press sign-in (d392a28, a0ed131, 0c62231); 0ade012 poll_identity still loops (account.rs:2400-2463).
- Open [F]: the failing refresh response is not logged. Settle: press Try again on the next reinstall and capture app.err.log; if it repeats, inspect the identity journal/keyring record. No documented verbose switch.
- Not fixed; not a case-8/10/11 blocker (sign-out workaround), but it recurs on every Windows MSI reinstall. Smallest fix: classify a permanent rejection once as signed-out/retryable instead of Recovering forever; test invalid_grant → Try again/sign-in.
### 6. #163 — Windows Git prerequisite undocumented
- Observed [F]: no failure in this run; Git for Windows 2.56.1.2 was installed by hand (#163). The 298e46a refusal was truthful.
- 298e46a [F]: git.rs:42/93 and work-items-project.json:5 name "install Git"/"2.26 or later" inside the app only; no installer, preflight or link.
- Addressed [F]: 072de14 only adds clearer text (situation.rs:108/162: "Install Git 2.26 or later"); no installer or first-run guidance.
- Open [F]: no test covers a fresh Windows machine without Git. Settle: uninstall Git on a disposable VM and check the refusal names the version and an install path.
- Not fixed; not a retest-VM blocker (Git preinstalled) but a Windows release prerequisite. Smallest fix: MSI prerequisite or first-run check with the download link; test the refusal.
### 7. #165 — tests leave scratch directories in temp
- Observed [F]: no window symptom; test-only hygiene (#165).
- 298e46a [F]: test_support.rs Temp::keep() leaks scratch_repo; many tests remove manually.
- Addressed [F]: none; 0ade012 test_support.rs:49 still calls Temp::keep() for scratch_repo.
- Open [F]: no test asserts temp cleanup. Settle: point TMPDIR at an empty directory, run the Work Items tests, list intcad-work-items-*; a drop-guard test would pin it.
- Not fixed; not merge-blocking (does not affect the window). Smallest fix: return the Temp guard (remove keep) so drop removes it.
### 8. #172 — Windows reload/project-switch behavior not exercised
- Observed [F]: no Windows failure recorded; the run used one project (Box) only (REPORT.md:175,310). The #172 review comments still require Linux and Windows window results.
- 298e46a [F]: reload_after_delivery (tickets.rs:1426+) used the active window's root and one guard, not an admitted-project key; #172 comments record host failures on that code.
- Addressed [F]: 5064de9/536362c/24aaa8f/2aebc4f keep reloads and late results per admitted root; panel.rs:919-923 clears holds per root; test panel.rs:3636 and the reload tests named in #172. Not run on Windows.
- Open/severity [F]: A/B switch, second delivery while a decision is pending, removed design, overlapping loads are unverified; #172's own review says its checks block #145. Settle with the #172 steps in real-window-retest.md. No fix until a Windows failure is observed.
## Never run on Windows (changed after 298e46a)
- stdin after resume: git_history_process.rs:205-235 (capture_history_io/capture_history_output_stdin) and git.rs:623-650; the goal review sends empty input via check::exact_commit (check.rs:292), while Windows Inspect hashes each current design through hash_bytes (work_items_record.rs:1138-1140) on the open_bounded handle. The >128 KiB Inspect fixture is the non-empty Windows input test; 298e46a had no bounded stdin capture (bounded output used Stdio::null(), output_stdin bypassed the budget).
- Journal-aware checked-out publication: action.rs:2655 finish_checked_out_publication and panel_history_change.rs:961-1007; case 11 undo and one-file restore on main checked out in the window. Biggest unrun behavior; 298e46a used a bounded direct probe.
- open_bounded: git.rs:448; used by recovery/lock workers (work_items_record.rs:721/854) and the read-only Inspect (work_items_record.rs:971, store.rs:252); exercise the >128 KiB Inspect.
- checkout_symbolic_ref 1 s root-pinned probe: git.rs:477 in the dirty guard tickets.rs:1849; exercise #169 and case 10 review.
- Per-handle RepoFacts cache/clear: git.rs:152/656/676; exercise any goal review/undo. Root-keyed reload guards/holds: panel.rs:919; exercise #172 A/B.
- Discard/recovery index guards: action.rs:3328-3340 (43bbd90) and locked-index Busy (310844c); exercise a disposable unfinished delivery, because the original Box recovery was done at 298e46a.
## Prioritized retest order (fail fast)
1. Pin a clean commit (0ade012 + the other agent's work committed or excluded), build the MSI, record commit/dirty/hashes. Do not test the dirty worktree.
2. If sign-in restore is stuck >30 s, sign out + device sign-in; record #164; proceed.
3. Case 8 canary: cold G02 review after reopen (the exact repeat failure); if it fails, stop. Then the formal G01+closure and G02 repeat after refresh (the review exercises the empty-input bounded stdin path).
4. Windows Inspect with a >128 KiB saved change (new non-empty bounded stdin path); fail fast before the long flow.
5. #169 two runs (fast and settled) on a disposable copy; record tab, Height and disk hash.
6. Fresh case-10 delivery then case-11 undo preview/confirm; if Recorded, one-file restore and diff-tree.
7. Case 10 full matrix (must rerun on the new build) incl. comment/inspect; then a disposable stuck-recovery/discard fixture (objective clause); #172 A/B; #163 on a Git-less VM; #165 local hygiene.
## Could not verify
- Which exact git command (or Job/thread resume) exceeded 1 s in G02; no per-command duration log.
- Which limit in the 45 s/512 undo preview fired; the report's 30 s/192 attribution is wrong.
- The exact #164 refresh error; app.err.log has only the startup note.
- Whether 0ade012's journal publication returns Recorded in a real window (host tests only), and whether the 1 s checkout_symbolic_ref guard spuriously refuses under AV.
- #172 Windows behavior, the fresh stuck-recovery clause, and the current uncommitted worktree; audited committed 0ade012 only.
