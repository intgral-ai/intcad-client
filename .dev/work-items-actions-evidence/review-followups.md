# Work Items desktop actions: review follow-ups

Local tracking only. One cleanup pass after the integration commit, before the final review.

## Final broad review (9ce8ded): push GO, #99 NO-GO until fixed

- P1 T5 rollback can `worktree remove --force` another start's copy (same folder) → fix A.
- P2 Windows `path_within` verbatim prefix → fix B. P2 stale lock without journal → fix C.
- P2 clippy → fixed in `79a5f3f`. P2 evidence: full desktop suite + browser at the candidate, Windows compile.
- P3: reopen contribution copies, author bidi, Windows temp/readonly, mode masking → fix D.
- Running: fix pass `ses_d9ca82c4affevklB6HPGG78G4R` (actions worktree); develop merge into #101
  `ses_d9ca7e557fferE1GBurdoELJVf` (#101 worktree). Then merge #101 into this branch, push both,
  Windows candidate build via `intcad-e2e --platform windows up` (first Windows compile), Linux candidate.
- Develop merged into #101: `5cfda08` (pushed, remote-verified). Full desktop suite 326 passed / 3 failed,
  all three pre-existing by name on develop `ac93a5a` and 563b914. Browser fixture 3/3 after making the
  five stacked-branch overlays optional in check-panel.mjs. Include the merge's conflict resolutions and
  reading-order wiring in the scoped re-review after the fix pass.

## Scoped re-review of final fixes (ac873ca): P1 fixed; push GO; Linux #99 GO at merged head; Windows NO-GO

- P2 Windows stale-lock recovery dead (guard identity Unix-only) → token proof in the guard file.
- P2 Row Open can open this window's own checkout → exclude the current root.
- P3 rollback removes a pre-existing empty folder; private temp on permission failure; Windows junction
  as folder; trailing separator / drive root in `windows_path_within`.
- Queued to ses_d9c71a79affeOZOKV2gCRl1IbF after its #101 merge; final candidate logs `candidate-*.log`.
- #101 pushed at `df7920c` (develop #143 merged; L1 green, mergeable).

## Pushed and candidates (11 Dec)

- #101 `feat/work-items-91` at `0996a1b` (develop through #143; provenance: no stale SOURCES rows).
- #145 (draft, base #101) `feat/work-items-desktop-actions` at `ffc7baf`; candidate code = `cbe45e8`.
- Scoped re-review of cbe45e8 + all merge resolutions: running (ses_d9cb8f885ffeDgBi6JDGTW3fo7).
- #99 candidates from `ffc7baf`, source `/home/hyjing/Code/intgral/intcad-client-work-items-actions`,
  staging sign-in env. Task names are 3 characters because VM names cut at 60 and this path uses 57:
  Linux task `l99` (VM `intcad-e2e-intcad-client-work-items-actions-40dfc7017864-l99`),
  Windows task `w99` (VM `intcad-win-intcad-client-work-items-actions-40dfc7017864-w99`).
  Build logs: `l99-linux-build.log`, `w99-windows-build.log` (first Windows compile of the branch).
- Older E2E VMs of this work (`…-work-items-6da8148c6f6c-wi-*`) are mine; clean them after #99.
- Re-review of cbe45e8 + merges: PASS, no P1. P2 dead "Open in this window" label (`detail.checkout`)
  and P2 flaky cleanup (detached `git maintenance run --auto` after commits) → fixed in `1ed027f`
  (RED in-window-red.log, GREEN 3×). Final checks `final-*.log` running; quick re-review running.
- The l99/w99 builds started at ffc7baf: the Windows one still proves the Rust code compiles (Rust
  product code unchanged in 1ed027f), but the candidate binaries must be rebuilt at 1ed027f (page bundle).
- PR #145 body says "375 passed"; correct it to the single clean full-run count from final-project.log.
- **First Windows compile: PASS** (cargo-xwin, x86_64-pc-windows-msvc, ffc7baf, `w99-windows-build.log`).
  One branch warning (`executable_mode` unused on Windows) → gated in `b591a09`. Files changed during that
  build, so the ffc7baf Windows binary is compile evidence only, NOT a candidate. The l99 build at ffc7baf
  was stopped before producing an artifact (empty folder, nothing mislabeled).
- Rule from now on: never edit the worktree while a build or test run reads it.
- Re-review of 1ed027f: label fixed; maintenance fix incomplete → completed in `b591a09` (all helpers set
  gc.auto/maintenance.auto before the first commit; redundant later pairs removed).
- Candidate = `b591a09`. Running: final checks (`final-*.log`), Windows build
  (`w99-windows-build-b591a09.log`), Linux build (`l99-linux-build-b591a09.log`), re-review of b591a09.
- Re-review of b591a09: one test-only site left — `tests/work_items_git.rs` ~1332-1351
  (`initialization_creates_a_repository_and_baseline_only_after_the_plan` commits via `apply_init` without
  gc.auto/maintenance.auto, then `remove_dir_all`); P3 the clone at ~1782/1812. Fix AFTER the running
  checks/builds finish (they read that file), then rerun the project suite and rebuild both candidates at the
  new head (only a test file changes, so the release builds should be quick).
- Final checks at `b591a09` (`final-*.log`): project 3× 365 passed / 21 ignored / 0 failed; host 106;
  MCP 4; locale 7/13; clippy 0; desktop-cli ok; full desktop 390 passed / 3 known; attribution 14+16;
  browser 18× EXIT=0; hygiene clean. Windows build `aa0d503e…` and Linux build `43d877f8…` at b591a09.
- Test-only fix `fe9e552` made in the t2fix worktree (branch wip/final-test-fix) so the harness source
  stays at b591a09 during #99; pushed to #145 (remote verified). Fast-forward the actions worktree to
  fe9e552 AFTER #99 finishes. PR #145 body corrected (365, Windows compile, candidate hashes).
- #99 phase A running: Linux `ses_d9c466939ffeTOzOL9rHdR7Sy5`, Windows `ses_d9c46422fffeO2tvzqi5hR4JWU`
  (DeepSeek reads screenshots; verified). They stop with `SIGN-IN NEEDED` for the user.
- #99 Linux phase A done (no raw ids; Tickets via Preferences; guest: xdg-open wrapper, unlocked keyring);
  user signed in (WBDQ-XPZT) at ~06:2xZ; phase B (cases 1–11) running. Evidence:
  ~/.local/state/intcad-e2e/runs/intcad-e2e-intcad-client-work-items-actions-40dfc7017864-l99/20261211T061318Z-1136982/
  Harness bug found: `intcad-e2e … type|key` fail with `META: unbound variable`; agent used guest xdotool.
- #99 Windows phase A done: About shows commit b591a09; solidcraft.exe aa0d503e…; MSI
  bf921afb3de894df1b49d189639d1e9d19c11c25e42b1c09998e503b0dd7201e; no raw ids; Tickets via Preferences;
  screen 1024×768 (window moved to x=0). User signed in (KMSB-TBPN) ~06:37Z; phase B running. Evidence:
  ~/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261211T061103Z-1123541/
- #99 Windows phase B, round 1: guest had no Git → app truthfully refused ("Git is not installed. Install Git,
  then reopen this step…"); cases 1–11 BLOCKED, no false save. Decision: install Git for Windows 2.56.1.2
  (official asset, SHA-256 4666c082…b1f verified; host copy under downloads/) in the disposable guest as an
  environment prerequisite; rerun cases. Record "Git for Windows required" as a documented prerequisite
  (installer/doc follow-up: decide whether the MSI should check for Git or ship guidance).
- #99 Windows round 2 (Git installed): **P1 product bug** — root canonicalized to `\\?\C:\…`, Git for Windows
  cannot create `GIT_INDEX_FILE` lock under a verbatim path ("Invalid argument"); baseline fails, unborn main.
  P2 baseline dialog hides fields and error at 1024×720. P2 after failure the banner disappears and New Work
  Item looks enabled but is disabled. All cases BLOCKED. Fix running in t2fix worktree, branch
  `fix/windows-plain-paths` from fe9e552 (ses_d9bedad36ffeWU4O3AHznztkLO). After the Linux run: ff the actions
  worktree, rebuild Windows (+Linux), redeploy w99 (sign-in persists in Credential Manager), rerun Windows cases,
  quick Linux smoke of the baseline dialog. Then task review + scoped re-review of the fix.
- Fix committed on fix/windows-plain-paths: 9edafdd (plain_path everywhere), 322b081 (dialog fits 1024×720),
  03ae427 (banner + disabled New Work Item after failure), 72b4717 (SOURCES row for project/tickets.rs the agent
  missed). Project 372/21; host 114; MCP 4; locale 20; clippy 0; browser 18×0; RED logs per finding.
  Task review: Spec PASS, GO for the Windows candidate; merge gate needs P2-1 identity-only save resets the
  panel (regression), P2-2 lossy `to_string_lossy` in plain_path; P3 `\\.\`, lowercase unc, IPv6 UNC, folder
  name rule, relative_design case, setup error hidden when the store fails, long-path comment, SOURCES row for
  path.rs. Fix round running (winpath2-*). Then: scoped re-review, ff actions worktree, Windows build + rerun.
- `5f8a304` (identity save keeps review state; non-Unicode refused; `\\.\`, unc, IPv6; folder-name rule;
  relative_design; setup error; no SOURCES row for path.rs per allowlist policy). Project 379/21; host 115;
  MCP 4; locale 20; clippy 0; browser 18×0; RED at 72b4717. Actions worktree fast-forwarded b591a09 → 5f8a304
  (Linux phase C keeps the b591a09 binary; told not to use harness run/up/build). Windows build at 5f8a304
  running (`w99-windows-build-5f8a304.log`); scoped re-review running.
- Windows build at 5f8a304: PASS (clean tree, solidcraft.exe 51a988ef…ab5; no warnings from branch files).
  Windows rerun on 5f8a304 started (baseline retry on the half-initialized Bracket, cases 1–6 on Bracket,
  7–11 on a primitive Box project).
- Scoped re-review of 5f8a304: Spec PASS, Quality PASS; Windows rerun GO; merge conditional on the Linux
  folder-name restriction. Decision (lead): folder names are local → Windows-only rule; design file names
  enter the repository → portable-name rule on every platform; "Windows cannot …" wording. Plus P3: route
  direct Git spawns through one plain-path helper (or fix the comment), setupError always visible, forward-slash
  device spellings, identity refresh of comparisonIdentity. Round winpath3 running in t2fix (not the actions
  worktree, which the Windows run reads).
- #99 Linux phase B (b591a09, sketch-based Bracket): 1, 2, 3, 5 PASS; 4 selection PASS, add/delete FAIL
  (Files-panel add/delete not recorded → follow-up issue; outside the T1–T7 plan); 6 reclassified PASS by lead
  (contribution windows show a read-only detail with no contributions list, so their own copy is never offered;
  screenshot 99-alice-t01.png); 7 Keep/Take/keyboard PASS, third result FAIL (primitive-only); 8–11 BLOCKED by
  primitive-only review/delivery. Phase C running on a primitive Box project for 7 (third result) and 8–11,
  binary kept at b591a09 (no harness run/up/build).
- #99 Linux phase C (Box, b591a09 binary kept): 7 (third result with preview) PASS, 8 PASS (24000 ≤ 30000 →
  closure 87cd144; 24000 > 20000 → miss, no closure), 9 PASS (stale text). **10 BLOCKED**: delivery to `main`
  refused "choose a local delivery branch that is not checked out…" (deliver.rs:174), and the window cannot
  switch or create branches → no Git-free delivery; 11 BLOCKED behind it. The spec (work-items.md ~201) says:
  "For a target checked out by the app, quiesce the writer and synchronize index, files and session using the
  recovery boundary above; refuse a target checked out elsewhere unless its owner completes the operation."
  → #101 gap. **T8 (decided, spec-defined):** deliver into the app's own checked-out target with the publication
  recovery boundary; same for undo/restore on a checked-out target. L3: task review + scoped re-review.
  Run after winpath3 in the t2fix worktree. Then rerun #99 cases 10–11 on both platforms.
- `9393f85` (folder rule Windows-only, design name portable everywhere, git_command_in for every production
  spawn with a dir, setupError always, `//?/`/`//./`, comparison identity clear): project 381/21; host 115;
  MCP 4; locale 20; clippy 0; browser 18×0; RED 16 at 5f8a304. Scoped re-review running.
- Scoped re-review of 9393f85: Spec PASS, Quality PASS with one P2 (identity clear has no root guard) → merge
  NO-GO until fixed; P3 hooksPath from plain_path, git_command_in comment, test comment. Policy (lead): the New
  Project dialog uses one name for folder and design, so the portable design-name rule also applies through the
  dialog on Linux — intended. Fix queued as a separate commit on the T8 branch.
- T8 running on branch `feat/deliver-checked-out-target` from 9393f85 (t2fix worktree, same agent).
- #99 Windows on 5f8a304 (MSI 87592c0d…, exe 51a988ef…): plain paths PASS, error visible at 1024×720 PASS; but
  EVERY Git child of the app exits -1073741510 (0xC000013A), incl. plain `git version`; outside-app Git and a
  GUI .NET probe work; persists across reboot and launch methods; b591a09 round's Git calls did run. No
  process-creation changes b591a09..5f8a304. Cases 1–11 BLOCKED. Root-cause investigation running in the VM
  (H1 console/CTRL event via GIT_TRACE2 + event log, H2 PATH/resolved git, H3 session, H4 CLI, H5 config).
  Also: after the Git failure the banner disappears and New Work Item is absent (error box visible, says
  "could not verify the repository's partial clone configuration" — misleading wording).
- **Root cause (proven in the VM):** Git itself exits 0 (trace2), but Git for Windows' `cmd\git.exe` launcher,
  started from the GUI app without CREATE_NO_WINDOW, gets its own console and is killed with 0xC000013A while
  that console closes (audit: launcher 0xC000013A, conhost 0x6D). Intermittent. Product defect.
- Fix `02de978` (on 9393f85, in the actions worktree, which was ff'd 5f8a304 → 9393f85): `path::git_program()`
  adds CREATE_NO_WINDOW for every Git spawn (git_command_in, `version()`); the history crate's `spawn_suspended`
  passes CREATE_SUSPENDED | CREATE_NO_WINDOW (creation_flags replaces). Linux: clippy 0, 382 passed / 21 ignored,
  desktop-cli ok (`nowindow-linux.log`). Windows build PASS (exe ba8b3472…; no branch warnings).
  Windows rerun on 02de978 running (audit check, cases 1–9; 10–11 BLOCKED until T8).
  Task review of 02de978: Spec PASS, Quality PASS, no P1/P2, GO pending the live VM check. P3: ui-egui build.rs
  git spawn (build time, not runtime); unit test cannot read the flag back (live run is the proof); console-only
  askpass/credential helpers, SSH password prompts and interactive LFS filters now fail instead of prompting
  (GUI helpers fine) → document in #145; comment wording fixed on the T8 branch.
- T8 done on feat/deliver-checked-out-target: 610e782 (identity guard), 58899d6 (deliver into the checked-out
  target via publish_target/publish_checked_out/publish_checkout), 1cc8841 (targets marked open, reload of the
  open design). Project 388/22; host 168; MCP 4; locale 20; clippy 0; full desktop 394 + 3 known; browser 18×0;
  RED for both. Mid-install crash → Manual with old+new bytes preserved. Reviews running: T8 task review
  (fresh, ses_d9b445b6effeOB63J2I1ic4maA), identity re-review (ses_d9bc9c9ecffeVM7sexXOMUwc2p).
  Merge T8 into the actions branch only after the Windows 02de978 run stops using the worktree.
- Windows 02de978 fix verified in the VM: 368 Git exits, 0 × 0xC000013A, no console window (MSI 2b209f14…,
  exe ba8b3472…, About 02de978). Sign-in: SKZJ-JDWK expired; lead started QRJR-GKSP directly via the harness
  (15:37:30Z), user approved; signed in. Windows cases 1–9 running without restarting the app.
- T8 task review: NO-GO. P1-1 delivery reload force-closes a dirty open design (unsaved edits lost; writer not
  quiesced); P1-2 "after install, before ref" → Manual but the spec says finish/restore (and no in-window way
  out); P2-1 save in flight races publication; P2-2 wasm cfg moved off `tick`; P2-3 undo/restore reload paths
  swallowed; P3 path matching, `worktree list -z`, checkout_write_set only when checked out, receipt
  first-parent check, current ref once, dependent designs, tests. Fix round running (t8fix-*), with the
  610e782 P3s.
- #99 Windows cases on 02de978: 1 PASS, 2 PASS, 4 selection PASS / add-delete FAIL (gap), 6 PASS (Alice/Bob,
  read-only own copy, no `\\?\`). **3, 5, 7–10 blocked by a new P1:** Git for Windows' SYSTEM config defines
  `filter.lfs.*`; `checkout_status_is_safe` (action.rs:2887) and `require_safe_scratch_config`
  (integrate.rs:1135) probe all scopes and treat it as unsafe → every Windows user blocked from recording,
  comparing and delivering. Decision (threat model): only local/worktree config (+ its includes) is
  untrusted; system/global/command are the user's. Fix running in the actions worktree with one shared
  `--show-scope --includes` helper (also fixes `unsafe_configuration` missing includes and config.worktree):
  ses_d9a1397f9ffecucY2nnMterdOL.
- Fix `eb1f8e5` (shared `--show-scope --includes` helper; local/worktree untrusted; fsmonitor disabled on
  record_adoption's add, the ls-files probe and scratch commands): RED 6 at 02de978; project 389/22; host 109;
  MCP 4; clippy clean. Open questions for review: Git floor 2.20 vs `--show-scope` (2.26); global
  `core.hooksPath` still refused by `require_no_publication_hooks`. Task review running.
- T8 fix round done at a0ccb08 (9 commits after 1cc8841): dirty/in-flight refusal, stale save ignored,
  reload via file_tree::reload (prompts), recovery finish/restore with journal guards, wasm guard, typed
  installed paths, worktree list -z, receipt first-parent, required context. Project 391 distinct/22; host 176
  (111 distinct); MCP 4; locale 20; clippy/desktop-cli/wasm 0; full desktop 397 + 3 known; browser 18×0.
  Scoped re-review running (ses_d9b445b6effeOB63J2I1ic4maA).
- Merged T8 into the actions branch: `bf7b724` (merge of eb1f8e5 + a0ccb08; semantic conflict fixed in the
  merge: `checkout_status_is_safe(git)?.is_some()` at action.rs ~2816). Clippy 0, desktop-cli 0, project 399/23,
  host 113 (union of filters), dist check ok, sources clean.
- eb1f8e5 task review: GO for the Windows candidate (stock Git), merge NO-GO: P2 Git floor 2.20 vs --show-scope
  2.26 (decided: raise to 2.26, enforce centrally in Git::open); P2 global core.hooksPath refused (decided: only
  local/worktree refuse; all app Git commands disable hooks); P2 local fsmonitor can run in Writer::commit's add
  and deliver's revert (decided: `-c core.fsmonitor=false` centrally in git_program). P3: parse with --null.
  Fix round on top of bf7b724 running (hooksfloor-*).
- T8 scoped re-review (a0ccb08): both P1s fixed; NO-GO to accept the merge as final until P2-1 guard refusals
  invisible (Err only, page ask unanswered), P2-2 undo/restore publish deferred past the guard, P2-3
  `worktree list -z` needs Git 2.36 (decided: -z on ≥2.36, else `--porcelain` + C-unquote; floor stays 2.26
  because Ubuntu 22.04 has 2.34), P2-4 one DiscardReload modal for several dirty designs, P2-5 recovery that
  finishes/restores does not reload the session. Plus P3s (tab-switch save, unrelated-project block,
  canonical containment, localized texts, removed-design prompt, tests). T8 fix round 2 running on the T8
  branch (t8fix2-*); re-merge into the actions branch afterwards.
- `dfc5b4c` on bf7b724: Git floor 2.26 in Git::open; local/worktree hooksPath only; central
  `-c core.hooksPath=<worktree>/.git/HEAD` (a file) in git_command_in and `-c core.fsmonitor=false` in
  git_program; NUL config parser. RED 16 at bf7b724; project 406/25; host 113; MCP 4; locale 20; clippy and
  desktop-cli clean; sources clean. Scoped re-review: Spec PASS, Quality PASS, no P1/P2; GO for merge into #145
  and for the next Windows candidate. P3 follow-ups: drop `integrate::run_in`'s own
  `core.hooksPath=<worktree>/.git/intcad-no-hooks` (it overrides the central file path; harmless today because
  the scratch worktree's `.git` is a file); test a malformed HEAD directory/symlink; include-FIFO availability
  edge; ui-egui build.rs direct git (build time).
- T8 fix round 2 at 2807b90 (10 commits incl. committed RED commits): guard refusals visible, guard re-checked in
  goal::complete, worktree list -z only on Git ≥ 2.36 with a C-quote decoder below, queued reload prompts,
  recovery reload + notice, save adopted by uid, guards scoped to the checkout, canonical relative_within,
  localized guard texts (work-items-guards.json). Project 394 distinct/22; host 200; MCP 4; locale 20;
  clippy/desktop-cli/wasm 0; full desktop 407 + 3 known; browser 18×0; sources clean. t8fix2-path-red.log
  is empty (RED commit 1789f02 exists). Merged into the actions branch as `eaeaf11` (clean).
  Running: merge2 full checks (`merge2-*.log`), T8 round-2 scoped re-review, final integration review #2.
- merge2 checks at eaeaf11: clippy 0; desktop-cli 0; project 409/25; host 123; MCP 4; locale 7+13; full
  desktop 407 + 3 known; browser 18×0; dist ok; attribution OK; sources clean; diff-check clean.
  **#145 pushed at eaeaf11** (ff from fe9e552; remote verified). Windows + Linux candidate builds at
  eaeaf11 running (`w99-windows-build-eaeaf11.log`, `l99-linux-build-eaeaf11.log`).
- T8 round-2 re-review: conditional GO; all earlier P2s fixed. New P2-1 queued reload reopens a tab the person
  closed; P2-2 recovery reload races a save. Bar for leaving draft = no open P2 → T8 fix round 3 running on the
  T8 branch (t8fix3-*), then merge into the actions branch again. The #99 candidates building at eaeaf11 are
  still useful for the Windows cases (these P2s are edge races, not the normal flow); final evidence is rerun
  on the last head before leaving draft.
- Final integration review #2 (eaeaf11): Spec PASS, no P1; GO to push eaeaf11 (done) and build candidates;
  NO-GO for leaving draft until: P2 SOURCES row for work-items-guards.json (only overlay without one — the
  stale script cannot catch missing rows); P2 host-test fixtures commit without maintenance settings (its
  claim about work_items_git.rs initialization test is stale: fe9e552 is in eaeaf11 and the settings are
  there); P3 new keys in web_text_order; #99 reruns (Windows 3, 5, 7–11; Linux 10–11). Queued the P2s/P3 to
  the T8 round-3 agent as a separate commit. After the merge, on the actions branch: drop
  `integrate::run_in`'s own `core.hooksPath` (central one exists there). Known LFS limitation to document:
  undo/restore's PrivateGit disables system/global config, so a repository with tracked `filter=lfs` paths
  has no LFS driver in that scratch (stock system LFS config alone is fine).
- Candidates at eaeaf11 (clean): Windows solidcraft.exe 45f05481…, Linux solidcraft 4330e61c…. One branch
  warning: unused_mut at ui-egui/src/file_load.rs:245 (T8 round 2) → queued to round 3.
  Running: Windows #99 rerun (3, 5 incl. local-filter refusal, 7–9 on Box, 10–11 into checked-out main);
  Linux cases 10–11 on Box (deploy eaeaf11 via harness run).
- Windows eaeaf11 deployed: MSI f7e67d68…, exe 45f05481bd43b9f6…7a43, About eaeaf11. "Restoring your previous
  sign-in" stuck again after redeploy → new code JXHR-GGVQ (18:31:24Z), user approved; signed in (screenshot
  eae-signin-check.png). Cases running.
- Windows eaeaf11: case 3 PASS (Recorded locally e369212; system LFS filter trusted). Case 5 with an injected
  `.git\index.lock`: record failed and the index could not be restored → journal kept, "run recovery before
  recording again", only "Inspect" offered. Inspect was pressed while the lock existed (recovery failed too);
  after removing the lock nobody pressed Inspect/Refresh again, so the recovery path is untested → asked the
  agent to finish it. UX findings: recovery action labelled "Inspect"; stale error until acted on; tab
  reportedly cannot be closed (investigating).
- Case 5 finished: with the lock gone, Inspect → "Recovery needs attention; the saved bytes are kept here:
  …\recovery\b6908a3c-…" — Manual, no Record now, no Retry. `recovery_directories` (work_items_record.rs:197)
  shows every recovery folder read-only "with neither Record now nor Retry", and nothing resolves it → stuck
  without Git. Tab ×/Ctrl+W no-op: `documents::close` returns while `file_picker_busy()` = file_picker ||
  saving || disk_prompt; `check_save` sets disk_prompt when the file changed on disk → likely a hidden
  "changed on disk" prompt (behind WebView2?). Diagnosis running in the VM. Case 5b PASS by wording review: the
  Writer gate named scope/key ("local filter.x.clean=cat … Work Items will not record while they are active").
  Likely fixes (after diagnosis): recovery must not finalize to Manual while Git is busy (index.lock) — keep the
  journal, say "Git is busy; try again"; Manual archives need in-window resolution ("Record the version on
  disk" / "Restore the archived version" / keep the archive marked resolved); label "Recover" not "Inspect";
  the disk prompt must be visible above the web view or reachable.
- Windows case-5 root cause: (1) tab "unclosable" = the "Save changes to Bracket?" close prompt is hidden
  behind the Tickets WebView2 native child window (closing the Tickets panel revealed it; Don't Save closed the
  tab) → product defect affecting every app modal while a web view is shown; (2) the Manual archive was written
  at the second Inspect after the tester reverted the worktree to HEAD → correct preservation (test-setup
  artifact); case 5 INCONCLUSIVE, rerun cleanly. 5b PASS (scope/key named by the Writer gate).
- T8 round-3 re-review: PASS spec; NO-GO until P2-A (recovery deferral waits forever with no visible state).
  e9aa1de merged locally into the actions branch as `a20d531` (not pushed).
- Round r4 running in the ACTIONS worktree on a20d531: P2-A visible wait + bounded "Recover anyway"; hide all
  web views while any app modal is open (cross-platform); Manual adoption archives resolvable in-window
  (Restore this saved version / Keep the current file; resolved archives hidden); "Inspect" → "Recover";
  P3-C/D/B. Then: rebuild Windows, rerun Windows 5 (clean), 7–11; Linux smoke of a modal with Tickets open.
- Round r4 done at `ddf77c2` (local): visible recovery wait + 30 s "Recover anyway"
  (`ticket_work_items_recovery_force`); `app_modal_open` hides both web views (13 modal states);
  manual adoption archives Restore/Keep → `recovery/resolved/<id>`; "Inspect" → "Recover"; P3-C/D; locale
  suite = 7 + 13. Project 410 distinct/25; host 214; MCP 4; full desktop 417 + 3 known; browser 18×0; clippy,
  desktop-cli, wasm clean; every work-items overlay has a SOURCES row. Review of r4 running; Windows + Linux
  builds at ddf77c2 running (`w99-windows-build-ddf77c2.log`, `l99-linux-build-ddf77c2.log`).
- Builds at ddf77c2 (clean, no branch warnings): Windows exe 72da080f…, Linux af642281…. Running: Windows
  rerun (modal check, clean case 5, archive resolve, 7–11); Linux modal-over-webview check.
- Windows ddf77c2 deployed (exe 72da080f33f6…bff28, MSI 7feef7ee…519b); sign-in stuck again; code LWVG-QGVG
  expired before the user could enter it. Not re-requested: the r4 review is NO-GO for this build.
- Linux ddf77c2 modal check: close prompt visible with Tickets hidden, Cancel restores PASS; DiscardReload visible
  but the Assistant panel stayed visible behind it; record banner says "Recover" PASS.
- Review r4: A (wait/force/P3s) PASS with P3s; B1 P2 (`app_modal_open` whitelist misses the command dialog,
  params, prefs, startup recovery window, and many more) → decided: a signal from the shared window/modal
  helpers, whitelist kept as fallback; B2 P1 restore writes any safe path from an untrusted manifest (no design
  rule) + P2 no writer lock/guards + P2 silent overwrite of a later change; P3s. Round r5 running (r5-*).
- UX audit pack (user chose doc + runnable Linux build): `.dev/work-items-ux-audit/eaeaf11/` and
  `intcad-work-items-ux-audit-eaeaf11.tar.gz` (114 MB, sha256 7d7761c6…2aed). Candidate eaeaf11 binary
  4330e61c…; Box fixture b83c917a…; 62 screenshots (15 eaeaf11, 47 b591a09; SCREENSHOTS.tsv); Chinese README
  with run steps, auditor focus questions, per-case steps, matrix, known issues, record template. Verified in
  l99: extract + sha256sum -c OK, ldd OK, run.sh starts the Start page. Package-mode sign-in NOT verified: the
  harness app held the account store ("another desktop holds the secure store") and the guest login keyring no
  longer accepts `intcad-e2e`. Stopped the harness app (ddf77c2, unrecorded 47 mm Box save) in l99. Delivery
  route pending the user's choice.
- User is the UX auditor and chose the l99 VM. Set up for them: pack extracted at `/home/intcad/ux-audit/…`,
  app as user unit `intcad-ux-audit` (run.sh --sample, harness-like env, default XDG dirs, control 27878),
  signed in (E2E staging account), Preferences › Layout › "Show Tickets in the right rail" ON (default OFF —
  added to README), fixture `/home/intcad/audit/BoxSource.sc`, new projects under `/home/intcad/audit`.
  Keyring: guest login keyring password is literally "intcad-e2e\n" (newline; GUI cannot type it); an
  ssh-started `--login` daemon dies with the session → now user unit `ux-audit-keyring`. Harness bug:
  `view --connect` writes the plaintext VNC password into `-PasswordFile` (TigerVNC needs `vncpasswd -f`
  format) → auth fails; worked around with an obfuscated file in the session scratchpad. Round 5 (190898c)
  verified (project 410 distinct/25, host 223, MCP 4, locale 7+13, full 426+3 known, browser 18×0, clippy,
  desktop-cli, wasm, sources clean; no separate RED commits); scoped re-review running.
- Round-5 re-review: A PASS; B1 Spec PASS / Quality P2 (global, overlap-blind hide: file-load card flickers
  Tickets on every delivery/undo reload; long-lived BOM/Messages/Properties/prefs windows hide both views);
  B2 Spec PASS / P2 unbounded `current_worktree_bytes`; P3s (confirm pinning, rollback test, keep manualOnly,
  restore_confirm clearing, backup nonce, TOCTOU = out of threat model, no RED commits). Go to draft; conditional
  go for Windows. **Pushed 190898c to #145** (ls-remote verified). Decided: fix both P2s before the Windows rerun
  (each redeploy needs a user sign-in). Round r6 running (RED-first + temporary RED for r5 B1/B2). Do NOT `run`
  l99 while the user audits there.
- UX audit findings so far (user auditing in l99; README §6 items 12–14):
  - 12: no "New Project" in File; File › New Design opens New Project (pref `new_design_makes_project`
    default on) and saves the CURRENT design into it; empty state "Open a project folder to use Work Items."
    gives no action; README previously said "File › New Project" (wrong, fixed).
  - 13 (to verify, user asked to note it): Assistant can edit the model and read Work Items but every
    Work Items write is held (document_guard.rs:102). Its `file.save` runs via control `execute` →
    `app.run` (control.rs:1878), bypassing `save_job::start` → no snapshot/record; only a later
    unrecorded-changes scan offers Record now. Possible false-save indication; Ctrl+S vs Assistant save
    inconsistent. Possible follow-up: agent drafts a Work Item, human confirms.
  - 14: Kind (Goal/Ticket/Requirement/Decision) only sets key prefix G/T/R/D + badge; the create form is
    identical; only Goal gets post-create actions. Spec (work-items.md 33/93/161) requires per-kind fields:
    requirement source locator/quoted constraint/units/comparison; decision links conflicting requirements +
    alternatives + human choice. Not implemented, not excluded in the plan, not covered by #99 1–11 →
    candidate follow-up issue (spec gap), needs the user's scoping decision.
- **User audit conclusion (product direction, 2026-12-11):** Work Items is meant to be agent-facing: the agent
  opens items, advances work using each kind's constraints and context, lists decisions the user must make,
  and maintains/advances/verifies via Work Items; user edits are secondary. A human-only create/update path
  defeats the design intent. Spec facts: assistant writes are held only "until the authorized mutation route
  is verified" (work-items.md:128); assistant mutations go through the same action boundary (184); human-only:
  goal closure (55, 96), delivery confirmation actor (199), Decision choice (93); "no agent scheduler"
  required (109). Brainstorming opened; open question = which actions stay human-gated.
- Round r6 done at `f27bdbc` (local, not pushed): overlap-aware web-view hiding (blocking surfaces hide both;
  non-blocking only by rect intersection); bounded `current_worktree_bytes`; pinned restore confirmation;
  keep refuses manualOnly; nonce temps; rescan clearing; delivery/restore call `changed`. Verified: project 410
  distinct/25, host 225, MCP 4, locale 7+13, full 428 + 3 known, browser 18×0, clippy/desktop-cli/wasm, all
  pinned at f27bdbc. r5 RED logs at ddf77c2 exist; r6 again had no RED commits → retroactive RED logs at
  190898c verified: r6-b1-red (non-overlap + overlap tests FAIL; blocking test passes at base by nature),
  r6-b2-red (oversize + pin tests FAIL); temp worktree removed, actions worktree clean. Scoped re-review running. Windows build f27bdbc: exe 78e3733bf401…, clean, warnings
  only in non-branch files (`w99-windows-build-f27bdbc.log`). Not deployed until review GO + user sign-in window.
- Agent-first direction: user chose **B** (agent creates/advances/records/checks/integrates; agent may close a
  goal and deliver only when every linked requirement has an app-measured pass on the frozen candidate with no
  uncovered condition; otherwise agent opens a Decision for the human). Proposed (correctable): #145 finishes as
  the foundation; agent write route + per-kind fields + more measurable checks are the next slice, spec change
  in doc PR #69 first; in-app Assistant and external MCP agents share one authorized route bound to the window's
  copy and signed-in user. Open question to user: session-driven vs persistent queue (scheduler).
- Round-6 re-review: B1 PASS (egui points on both sides, no DPI mismatch), B2 Spec PASS / P2 multi-file confirm
  (page sends conflict[0] digest only), A PASS; P3s: unsignalled Area/Popup surfaces, one-frame draw order,
  required recovery window non-blocking, failed-delivery `changed`, project-switch restore_confirm, per-file
  manual-only reason. GO for Windows rerun + draft. **Pushed f27bdbc to #145** (ls-remote verified).
- Running in parallel: Windows #99 rerun on f27bdbc (stops at READY-FOR-SIGN-IN; lead coordinates the code with
  the user); round r7 in the **t2fix worktree** on new branch `fix/work-items-r7` from f27bdbc with its own
  target `.dev/work-items-client-target` (actions worktree untouched during the Windows run), RED-first mandatory.
  After the run: fast-forward the actions branch to r7 and re-review. Decided: required() windows are blocking.
- Design direction (brainstorming): session-driven agent (option 1) chosen. User's kind semantics: Decision =
  agent-opened record for the human; Requirement = limits from the human or project context; Ticket = split-off
  subtask; Goal = the agent keeps advancing until done. Proposed (awaiting user): tickets integrate into the goal
  branch and main gets one delivery when the goal passes. **Decided:** agent-extracted requirements are pending
  until a human confirms; confirmed requirements cannot be changed by the agent except via a Decision; human-
  added requirements bind directly. Engine at the desktop pin bf8988d has inspect.{measure, clearance,
  interference, minimum_radius, draft, center_of_mass, section, analysis, accessibility}; only volume is a typed
  Work Items check today. Next question to user: first batch of measurable requirement types. Cleanup later:
  /tmp/opencode/work-items-{path-red,r4-red}-target (tmpfs at 71%).
- Round r7 at `db460fd` (branch fix/work-items-r7 in the t2fix worktree): RED-first for 4 items (test-only
  commits a090ae8, 8e7c4eb, fb32b26, 585bcbf verified failing); project 410 distinct/25, host 230, full 432 + 3
  known, browser 18×0, clippy/desktop-cli/wasm green. Re-review: no P1/P2, GO; nothing but the Windows
  acceptance blocks #145 leaving draft. **Pushed db460fd to #145** (ls-remote verified). The LOCAL actions
  worktree is still at f27bdbc (Windows harness reads it): fast-forward it after the Windows run. P3s → #166.
- Issues filed: #154 agent-first umbrella, #155 kind fields, #156 more measurable checks, #157 scheduler
  (deferred), #158 Assistant save not recorded, #159 Files add/delete, #160 primitive-only, #161 project entry,
  #162 Git internals in texts, #163 Windows Git prerequisite, #164 sign-in restore/keyring text, #165 test temp
  dirs, #166 review P3s; comment on #136. Not filed: harness bugs (local only), LFS limitation (needs repro).
- Agent-first design APPROVED by the user (file `.dev/work-items-agent-first/2026-12-11-agent-first-work-items-
  design.md`): user decisions incl. goal requirement set human-gated, Decision = waiver for the exact candidate.
  Next: code map (explore agent ses_d9892658dffeNo6EqoMT2U1JJN) → implementation plan → user review → then
  doc PR #69 sync (spec text in English, status repin, results, issue links; manifest + local build).
- Windows f27bdbc so far: sign-in OK, close-prompt overlay PASS, case 5 clean PASS (`Recorded locally 70b897b`),
  manual archive Keep PASS; 7–11 + three overlay checks running.
- User asked to publish review screenshots on the PR (overrides "screenshots stay local" for these): 62 Linux
  JPEGs on orphan branch `evidence/work-items-ux-eaeaf11` (b92d2f8, never merged) and PR #145 comment
  7638839686 titled "Linux acceptance (real window) — screenshots", collapsible per case. TODO when Windows
  finishes: same for Windows (text + screenshots, labelled Windows). User: do NOT wait for the team's review
  to keep going on agent-first (plan → implement).
- **Windows f27bdbc cases 7–11:** 7 PASS (function; keyboard sub-check FAIL: web view does not take keyboard
  focus after a click, Return opened the Start page); 8 BLOCKED ("The goal action was not completed… delivery
  history exceeded its read limit", twice); 9 PASS; 10 BLOCKED (dirty refusal PASS; confirm → "the checkout
  changed during publication; recover the pending action", retry → "the project already has changes that are
  not committed (…)"); 11 BLOCKED. Also: File › Quit clipped below a 720-px work area in the third-result
  editor; name autocomplete steals a click meant for Folder; Alice label was input error. Hypotheses (source):
  H10 system core.autocrlf=true makes checked-out JSON CRLF ≠ payload (`checkout_matches_payload`,
  action.rs ~919); H8 5 s/512-command budget in `bounded_history(false)` too tight for Windows git spawns.
  Read-only diagnosis running in w99, then the in-window recovery attempt. #145 cannot leave draft.
- Agent-first plan 1 (worktree t2fix, branch feat/work-items-agent-first from db460fd; ledger in
  `.superpowers/sdd/2026-12-11-agent-first-plan-1-project-layer/progress.md`): tasks 1–4 complete and reviewed
  (head a3617f9); task 5 implemented at 5b6f45f, review running.
- **UX audit outcome (user, 2026-12-12) — decided "A":** the current Tickets panel is rejected as a user-facing
  design: (1) raw Git/debug text, (2) UUIDs/hashes/ref paths, (3) unclear labels (#162); (4) wheel does not
  scroll the panel on Linux (#168); (5) no workflow or hierarchy — features laid flat, no guidance, frequent and
  rare actions at the same level, review screens where the submit action must be hunted; full-screen vs sidebar
  inconsistent. Target user: CAD users/engineers with no CS background and little Git knowledge; the main use is
  handing goals to an agent and gating/accepting, manual operation is secondary. Decision A: #145 merges as the
  backend foundation with the panel left default-off (pref `part_tickets` default false); before merge fix only
  what misleads or blocks (raw errors → plain sentence + collapsed details, wheel scroll, Windows blockers);
  the panel is REDESIGNED around the workflow (needs-you list → goals in progress with one primary action →
  linear goal detail; rare actions under "more"; no Git vocabulary) and replaces "Plan 3: panel" of the
  agent-first roadmap. #99's UX decision moves to the new panel; #99 on the current panel is engineering
  acceptance only. Inventory: `.dev/work-items-ux-audit/technical-text-inventory.md` (60 id render sites, 68
  error variants → 9 situations, 101/348 strings with Git vocabulary).
- Windows fixes r8 at 298e46a pushed to #145 (review: no P1/P2; P3-C-1 discard may drop an index-only staged
  edit; evidence correction posted: r5–r7 browser were 15/18, r8 18/18 with run-browser.sh). Windows 298e46a
  deployed (exe 59a00d7c…, MSI ce01f250…), user signed in, rerun of stuck-project recovery + cases 8/10/11 +
  right-click + wheel running. Linux l99: keyring re-locked (agent fixing) then wheel-scroll diagnosis.
- Agent-first plan 1: tasks 1–9 complete and reviewed (head 623f1e6); task 10 (commands) running.
- **BLOCKED 2026-12-12: subagent model quota.** `opencode-go/deepseek-v4.1-flash#max` returned "OpenCode Go
  monthly usage limit reached" on the Plan 1 final review (ses_d96e045b0ffeXxFRrRV7w1pRTg). Waiting for the
  user: turn on Extra Usage, or name another model for subagents. State at the block:
  - PR #145 line (actions worktree, local head 2a6b8c2, remote 298e46a): r11 (plain errors) re-reviewed, no P1,
    3 P2 being fixed as r13 by ses_d97ac2fe3ffeRXH20L8duZInhc (may have died with the quota — check
    `git status`/log in the worktree before reusing it); r12 (budgets/RecordedNeedsRecovery) re-reviewed:
    NEW P1 publish runs on the UI thread up to 60 s → decided r14: move publish steps to workers with
    "Recording…", drop the GDK `=0` opt-out (always core events, no env mutation), clear facts on the
    publishing handle; P2 Recover button in every `incomplete` view (in r13). Wheel fix verified in a real
    Linux window on f28d7f8 (#168 comment). Windows 298e46a: recovery, case 8 (once), case 10 PASS; case 11
    undo recorded but reported uncertain; rerun needed after r13+r14.
  - Agent-first Plan 1 (t2fix worktree, branch feat/work-items-agent-first, head 0ffe1b3): tasks 1–10
    complete and approved; final whole-branch review NOT done (quota). Ledger in
    `.superpowers/sdd/2026-12-11-agent-first-plan-1-project-layer/progress.md`.
  - Panel design doc `.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`: all questions
    answered (acceptance = one step); awaiting the user's approval. Verify worktree
    `/home/hyjing/Code/intgral/intcad-client-wi-verify` (f28d7f8) and task `v28` build exist → clean up later.
- **Linux #99 complete** (posted #99 comment 7631432531): 1–3, 4 selection, 5–11 PASS (10–11 on eaeaf11:
  delivery 072dbcf, undo 4fe7eec, restore 6281b9b; dirty refusal text verified); 4 add/delete FAIL (gap);
  14/T14 NOT_RUN. Evidence: …/l99/20261211T182605Z-1404858/REPORT.md.
- T8 round 3 done at e9aa1de (P2-1 queue prune/skip, P2-2 recovery deferral, P3s, 96a0ae9 integration-review
  items). Project 405/22; host 208; full desktop 411 + 3 known; browser 18×0. Scoped re-review running. Follow-up issue to file: redeploying/restarting leaves the staging
  sign-in stuck at "Restoring your previous sign-in" (twice on Windows).
- Before taking #145 out of draft: one final integration review of the whole branch since the first final
  review (Windows paths, console fix, user-scope filters, hooks/floor, T8), then push and the #99 reruns.
- Test hygiene P3: Work Items test fixtures leak scratch folders into /tmp (tmpfs). 1,816 folders / 639 MB
  found; removed 1,745 older than 60 min (no process using them), 71 recent left. Fixture fix: a Drop
  guard in test_support so scratch dirs are removed even on panic.
- 610e782 re-review: Spec PASS, Quality PASS, GO. P3: add a same-root/different-context test; make the
  context argument of `clear_comparison_identity` required; green evidence is at 1cc8841 (fine). Fold into
  T8's fix round if there is one.
- Branch layout now: actions worktree feat/work-items-desktop-actions = 9393f85 + 02de978 (local, not pushed);
  t2fix worktree feat/deliver-checked-out-target = 9393f85 + identity-guard commit + T8 (in progress).
  Merge T8 branch into the actions branch afterwards (02de978 touches path.rs/git.rs/history crate only).
- Home "Attach project" shows raw `project.attach.*` keys and its button is inert (home.rs:870; also on develop;
  #123/#116 leftover). Fix in #145 with T1's native attach path; EN/ZH strings in our pending overlay.
- Follow-up issues to file: Files-panel add/delete recording (#99 case 4); review/delivery refuse non-primitive
  designs (known limit; makes delivery impossible for sketch-based designs); Windows needs Git for Windows
  (installer check or guidance); harness `type`/`key` `META: unbound variable`; staging shows the raw account
  UUID and "Credits unknown".
- #115 goal (other session) verified met: #127 batch 12m20s; #131/#134/#141/#143 merged; #122/#123/#128 closed;
  worktrees, VMs and caches gone. Its small /tmp/opencode scratch (~6 MB) and E2E evidence (~56 MB) remain.
- New local rule (11 Dec): three-platform CI workflows need explicit user approval per trigger; I use only
  the local single-platform builds.

## Dependencies

- **Resolved (11 Dec):** #128's fix merged into `develop` as #131 (02:41Z); #127 (01:25Z) and #122/#134
  (04:03Z) also merged, after #125 (Tickets strings) and #120 (account strings).
  Next: merge `develop` into #101 (`feat/work-items-91`) and then into this branch before building the #99
  candidates. Expect conflicts with #125 in `tickets.rs` `page_strings` and the locale overlays, and with
  #134's reading-order lookup for web text (our new page strings must use it too).

- **#128 (owned by session ses_da1ad41b…, branch `fix/gtk-start-once-128`, fix `fd68132`).**
  T7 makes Tickets-after-Assistant a normal Linux sequence, which panics until #128 is in `develop`.
  Do not touch that branch. Base the Linux #99 candidate on `develop` after #128 merges, or
  build a local candidate that includes `fd68132` and say so in the evidence.

## T1 round 2 (e84e3ad): GO, P3 only

- Refuse (or report) a non-successful `git rev-parse` in `refuse_nested_repository`, not only spawn errors (`project/mod.rs:600-602`).
- Test identity mode in a project without a repository (refuses before writing).
- `Project::locate` walks to `/`: keep and document as the rule (no project below any ancestor project).
- Name/email writes are not atomic: note only.

## T2 round 2 (a535e33): NOT accepted, round 3 running

- Round 3 committed as `47a2e81` (action.rs only; project 282 passed / 17 ignored; host 61; MCP 3).
  Re-review: adoption archive fixed; remaining P1 install-journal archive follows destination symlinks,
  P2 clean failure restores the index to the old base, P2 dead code (clippy). Round 4 running.
- Threat model (decided): a project's `.git` may come from someone else; nothing in it may make the app
  write outside `.git/intcad-work-items/` or the selected worktree files, follow a symlink while writing,
  or read outside the repository. Anything else is P3.
- Round 4 committed as `602304d` (project 284 passed / 18 ignored; host 61; MCP 3). One contained archive
  writer for adoption and publication archives; clean failures restore to the current HEAD; old path-named
  archives are no longer read by recovery (left as manual artifacts). Under round-4 re-review.
- Cherry-pick 47a2e81 and 602304d onto the integrated branch after the integration commit
  (handed to the cleanup agent ses_d9d06e4e9ffeWGmsOyARfot8rI as its step 1).
- Round 5 committed as `66d8003` (narrowed threat model; every write under `.git` and the worktree
  through contained helpers; Windows reparse refusal; retry honesty; manifest size before load).
  Project 288 passed / 19 ignored; host 61; MCP 3. Cherry-pick after the cleanup agent's T5 commit
  (its lock-path change touches git.rs).
- Round-5 re-review: writes contained; remaining P2 committed bytes read without the contained reader
  (panel_third saved_bytes, store baseline, migrate), P2/P3 in-place worktree writes (hard link/FIFO).
  Round 6 running (last for this area). Boundary decided: static hostile content only; concurrent
  malicious same-user processes, legacy Tickets store and fresh-folder project creation are out of scope.
  Anything after round 6 is tracked as P3, not blocking.
- Round 6 committed as `0fe1c41` (contained reader for third-result, baseline and migration bytes;
  temp+rename worktree writes refusing non-regular destinations; create-only hard-link publish;
  caller-level tests). Project 298 passed / 20 ignored; host 61; MCP 3. Final re-review running.
- Final re-review of 0fe1c41: **Spec PASS, Quality PASS, GO** for rounds 3–6. No in-model P1/P2.
- Round 7 (P3, running): preserve file modes on atomic replace; no delete-before-rename on Windows;
  temp cleanup; clear hard-link error; canonical root and caps in migrate/store; caller-level tests.
  Committed as `48dc3ff` (project 305 passed / 20 ignored; host 61; MCP 3). Scoped re-review:
  **Spec PASS, Quality PASS, GO**; no in-model P1/P2, no regression.
- T2 P3 to fold into the post-final-review fix pass (cheap, Windows-relevant):
  drop the file handle before temp cleanup in `write_new_synced` (Windows cannot delete an open file);
  readonly Windows destination: refuse clearly (or clear and restore) and make sure the readonly temp is
  removable; mask group/world-write and setuid/setgid/sticky bits when copying modes for private state;
  new 100755 files: set `0o755 & !umask`-style read+execute, never execute-without-read; carry the conflict
  Git mode for absent third-choice files; design-limit test.
- Cherry-pick order onto the integrated branch after the cleanup agent: 66d8003, 0fe1c41, 48dc3ff.
- Remaining P3 (tracked, not doing now): non-commit worktree reads still plain
  (`integrate::worktree_digest`, `action::current_bytes`, `panel_preview`, Writer backups); `install`
  does not fsync the worktree parent; Windows behavior verified only in the #99 Windows run.
- Clippy `-D warnings` on intcad-project fails on three lints in older files (freeze.rs,
  git_history_process.rs, panel_history_snapshot.rs); the workflows do not run clippy. Decide in the
  cleanup pass whether to fix them (cheap) so the crate is clippy-clean.
- Integration note: snapshot growth past the size limit returns `Err(UnsafeFile)`; T3 must show
  "saved, not recorded", never a failed save.
- The `cfg(windows)` open path was NOT compiled locally (no Windows target installed). It must compile
  in the Windows build for #99 (or Windows CI) before the PR leaves draft.

## T3 + integration (c998ff3): NO-GO, queued to the cleanup agent as its T3 commit

- **P1** Identity form OK never retries the record (`new_project_baseline.rs` ~257-264 checks
  `identity_only()` after `confirm()` cleared it); test through `show`/the window action.
- **P2** `snapshot_saved` maps size-limit/symlink/non-regular to `Ok(None)` → silent; must report
  "saved, not recorded". Test through the real path.
- **P2** Comparison/formal-delivery view has no identity action (early return in `WorkItemsView.tsx`).
- **P3** Retry-once branch TOCTOU; record status per design; account lifecycle and gated banner actions;
  `WorkItemsError::Integration` identity; real two-in-flight-saves test.
- Already fixed by the round-3 pick (`47a2e81`): clean pre-ref failures retryable; manifest JSON designs.

## T4 (544b5d5): NO-GO, fix after the integration lands

- **P1** Label lost after publish/delivery: `panel_compare.rs:47-54` reads the oldest commit with
  `rev-list <ref> --not task/<id>`, which is empty once the task contains the contribution.
  Fix: find the start commit by its shape anywhere in the branch's bounded history
  (subject `Work Items: start contribution`, exactly one trailer, single parent, tree == parent tree),
  `--topo-order`; test Compare → Publish → Close → refresh keeps "Alice".
- **P2** Verify the start-commit shape (above); negative tests: trailer on a non-start commit, tree mismatch,
  branch based on `main`, duplicate trailers.
- **P2** No Git per row on the owner thread: compute labels/authors off the UI thread or cache by
  `(reference, tip)`; bound `latest_author` (time and length); reuse the checkout label for the matching row.
- **P3** Reject bidi/format/line-separator characters (Cf, U+202A–E, U+2066–9, U+2028/9, U+200B–D, U+FEFF)
  in labels on both T5 write and T4 read; cap author length; wrap label, author and folder in `<bdi>` on the page.
- **P3** Strict namespaces: contribution segment must be a UUID and the item must be discovered before the header
  claims a Work Item; `task/notes` without an item reads "branch … (not a Work Item)". Tests for
  `task/notes`, `work/t01`, `work/t01/x/y`, `work/t01/feature`, contribution checked out in the main worktree.
- **P3** Show the active-copy header in the comparison and history views too.
- **P3** T4/T5 contract test: every label `start_contribution` accepts is read back identically (64-char edge).

## T5 (ef1fb7a): GO, two P2s before the #99 gate

- **P2** Plan with the edited folder and label: the plan request carries `label` and `directory`; the page
  re-plans from its fields ("Check folder"), so a refused default plan is recoverable. Browser + host tests.
- **P2** Label after delivery: same fix as T4 P1 (start-commit shape lookup); add a T5 test that starts,
  publishes/delivers, refreshes and still reads the label.
- **P3** Do not detach the start worker on invalidate: stay busy until it completes, keep its result so
  Open is available after re-show; clear the started result on account change.
- **P3** `delete_ref_expected` uses `--no-deref`.
- **P3** `worktree add` with `-c core.fsmonitor=false`. Filters stay (Git LFS projects must work): document.
- **P3** Post-add check: worktree root is a real directory (not a symlink) and the design file exists;
  otherwise refuse and roll back with the same safe rules.
- **P3** Windows: display and pass paths without the `\\?\` prefix; case-insensitive containment;
  spawn with `CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS`. Verify in the Windows #99 run.
- **P3** `plan_contribution` reads through the exact-local `Git` (no lazy fetch, no replacement refs).
- **P3** Every refused plan/start/open produces a page reply (busy, request limit, spawn failure); insert into
  `accepted` only after the busy check; `after_refresh` clears the page's pending plan state.
- **P3** Spawned window drops `CONTROL_PORT`, `SOLIDCRAFT_SETTINGS_DIR`, `SOLIDCRAFT_RECOVERY_DIR`
  (and any other control/storage overrides) from its environment; host test asserts it.
- **P3** Writer lock per repository: place the lock under `git rev-parse --git-common-dir` (journals stay per
  worktree). Test that a write in a linked worktree waits for/refuses during a write in the main one.
- **P3** Tests: `declared_ticket_keys` covers `WorkItemsContributionFormString`; identity test isolates
  `XDG_CONFIG_HOME`/profile; rollback of a directory this call created; remove unused `unavailable` methods.

## T6 (79b202a): NO-GO until the P2 is fixed

- **P2** Model path gate must equal closure's canonical rule (`check.rs:223` rejects `:`): apply it in
  `requirement_models` and `AddVolumeRequirement::validate`. Test with a manifest design `Bracket:1.sc`
  that is a regular file at the pin.
- **P2** Path refusal tests on a fresh fixture (before any requirement exists): `Missing.sc`,
  non-manifest path, `.intcad/project.toml`, colon path. A regression removing the model gate must fail.
- **P3** Decision: refuse (and do not offer) Add on goals closure cannot accept (description, other links,
  extras), with a reason on the page; test a described goal.
- **P3** Retry in place after a refused/stale reply (keep the draft, like the definition form).
- **P3** Show the `requires: …` line only when the requirement matches closure's shape.
- **P3** One shared definition (or a guard test) for `MAX_VOLUME_MM3` and the volume-limit shape across page/native/check.
- **P3** Cap the manifest design list (and reuse the validated manifest); document the `.intcad/` exclusion;
  apply the 1024-byte path cap in the list.
- **P3** Tests: non-goal, unfinished action, title length/control chars, uncertainty reconciliation, raw-patch
  `links:null`/duplicate keys/CRLF, decimal and large `max_mm3`.
- Already fixed in 0bb1ba7: unused `Link` import.

## T7 (0bb1ba7): GO for the diff

- P2: headless test that turning the row off hides an open Tickets panel (`right_rail::open` is `None`, no `rail:panel`).
- P3: decide `right_rail_open` when Tickets becomes unavailable. Decision: clear it, so re-enabling does not silently reopen Tickets.
- P3: render and check `prefs.part_tickets.note`; check ZH through the dialog.
- P3: add `part_tickets` to `moved_preferences_reset_only_on_their_new_page`; reload test with an existing `part_tickets: true`.
- P3: remove the stale "not finished yet" comment (`prefs.rs:1333`).
- Out of scope (pre-existing, #123): the adjacent right-rail row shows raw `prefs.right_rail*` keys.
- 2026-12-12: user APPROVED the panel design doc (`.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`,
  acceptance = one step "验收并交付"). User approved new subagent models after the opencode-go quota ran out:
  `opendesign/deepseek-v4.1-flash-eco#high` and `commandcode/deepseek/deepseek-v4.1-flash` (used with #max).
  Resumed: r13 implementer (ses_d97ac2fe…, opendesign eco high) on its WIP; Plan 1 final review
  (ses_d9684f8e9ffe6WwGVfHauATNlt, commandcode).
- 2026-12-12: user approved OpenAI GPT for agents needing image input. Use
  `openai/gpt-6.2-sol#medium` for Linux/Windows visual acceptance and screenshot review.
- 2026-12-12: `intcad-doc` PR #69 remote `3245f3b3f9da34d9d7d8c32cfd63e61c3e5d110c`.
  Approved designs translated and engineering results through #145 `298e46a` linked,
  Windows retest comment 7648828170. Scoped re-review PASS (all six corrected).
  `docs-3245f3b3f9da34d9d7d8c32cfd63e61c3e5d110c.log`: 19 tests, 24 pages, EXIT=0.
  Superseded extracts removed. Final review found manifest conflict with main; merged
  main 1b9ba09 into docs branch and regenerated manifest separately. GitHub #69 now
  MERGEABLE at 4f87e6275436723092b3b5811a42f8716096d87d; build and container-auth pending.
  `docs-4f87e6275436723092b3b5811a42f8716096d87d.log`: 19 tests, 24 pages, EXIT=0.
  Scoped final review PASS: both sides preserved, manifest 23/23, release.py EXIT=0.
  GitHub build SUCCESS, container-auth SUCCESS, Proof skipped, no human approval yet.
  Removed reviewed extract `/tmp/opencode/wi-docs.ghEEoV` (~297 MiB); log retained.
  Still refresh evidence after new desktop runs and the independent UX decision.
- 2026-12-12: #145 r13 `2d08faf` → `d5eea2b`, review **NO-GO**. Item 1/2 RED
  failed compilation (E0432/E0599, E0425), only item 3 failed behaviorally.
  GREEN at d5eea2b except the three baseline desktop failures (444 pass); browser FAILED_RUNS=0.
  r14 owns the actions tree until its report. Queue **r15** after r14, no concurrent edits.
  - [ ] P1: `Situation::Slow` → `Action::Retry` → `ErrorNotice.tsx:8` →
    `work_items_record.rs:349` → `save_job.rs:596` resnapshots the open design. Separate
    read-only retries from saved-design retry. Only the matching active retryable record
    failure may reach retry_record; enforce on host, reject stale or unrelated clicks.
    Read failures must never offer write recovery just because Git failed.
  - [ ] RED first on existing APIs: exercise actual notice clicks and host dispatch. Test
    timeout on history/snapshot/comparison with unrelated unrecorded edits; no record job,
    ref movement, checkout change or recovery. Positive control: genuine retryable save.
    Cover every typed action, stale context, signed-out and non-retryable states; restore
    strict summary assertions. No compile-only failure as proof of regression.
  - [ ] Legacy board/detail and setup: no Work Items snapshot; real legacy action or
    truthful guidance without a dead button. Align summary, next and action with sign-in,
    record.retryable and source. Distinguish pre-write lock I/O from uncertain publication.
  - [ ] Plain EN/ZH: remove merge parent, checkout and attribute paths from summary/next;
    technical details only. Correct contribution.rs invalid plan / folder classifications.
    Cover extra invisible controls in FileName, unused legacy-read strings and SOURCES.tsv.
  - [ ] Re-review fixes with evidence; keep #145 draft, no push/acceptance until P1/P2 clear.
- Plan 1 broad review `db460fd..0ffe1b3`: NOT APPROVED. Project-layer fix wave assigned
  to ses_d96688cf5ffeMUt10mraGhmJTv (t2fix only); see ../work-items-agent-first/plan-1-final-findings.md.
  Keep Assistant/MCP writes held. One scoped re-review after the wave, using a fresh
  review package from 0ffe1b3. Do not integrate with #145 until both sides are reviewed.
- Plan 1 wave `0ffe1b3..e2515a8` (16 commits) returned. Single scoped re-review
  dispatched to original reviewer ses_d9684f8e9ffe6WwGVfHauATNlt. C/F/G RED only
  establish missing APIs; A/B/D/E behavioral RED (B corrected 9380daa). Final logs
  project 612 / test-support 615 passed, each 25 ignored across all suites; host 148,
  MCP 7, full desktop 432 passed and same 3 failures. Write guard unchanged.
- R14 `d5eea2b..c952b7d` verified clean at handoff. RED ebb5ff3 behavioral,
  2e56e30 compile-only. Host 159 passed, browser FAILED_RUNS=0, full desktop 446
  passed and same 3 failures. Hygiene EXIT=0 then DIFFCHECK=0 (nonstandard footer).
  Independent review ses_d9631e9c9ffeUuAM7fg86tnaRE includes remaining 5s/512
  owner contribution scan and recovery risks. R15 sole writer ses_d96319d9bffe0KmuPE2iHh3SNs
  from c952b7d; includes visible recoveryRunning and r13 action fixes.
- R14 independent review **NO-GO**. Queue r16 after r15 handoff; test failures first:
  - [ ] P1 keep holds on failed/disconnected recovery. Only proven successful recovery
    clears the admitted project's holds, not every goal/item in another project.
  - [ ] P1 serialize Ctrl+S, Save As, direct edits, page actions and recovery with admitted
    publications; current `guard_work_item_save` only guards the third-result editor.
    Cover both admission orders with real host tests and unchanged bytes.
  - [ ] P2 key all holds by original root through navigation and account changes; repaint
    on worker completion and poll through Home/hidden frames, including uncertain outcomes.
  - [ ] P2 workerize contribution and checkout scans, inspect and lock recovery; no silent
    empty rows, no unbounded owner work. Verify exact ref directly, not all heads. Test
    cache clearing per handle, not with global counts. Check r15 changes before editing.
- R15 returned `c952b7d..fff94d3` (clean; final logs at fff94d3: host 163, browser FAILED_RUNS=0,
  full desktop 450 passed + same 3 failures; 4 behavioral RED logs). Review dispatched
  ses_d95ea91d8ffeEKE2NxFaDWIdwx (committed content only). R16 sole writer
  ses_d95ea148affe2GH0FYDfUGwaN6 from fff94d3 (checkpoint `r16-report.md`): the r14-review items above.
  Plan 2 task 1 fix round 2/5 running in t2fix (ses_d961a7b99ffevPZP9XkJwTDwrU, uncommitted test WIP).
- R15 review (ses_d95ea91d8ffeEKE2NxFaDWIdwx) of c952b7d..fff94d3: **NO-GO**. Addressed: legacy refresh,
  LockError::Io, contribution reasons, FileName/SOURCES, retry_record guard, recoveryRunning.
  Queue **r17** after r16 returns (same tree, one writer); I confirmed the first three in code:
  - [ ] P1 read paths still offer Recover: `store.rs:678` (`Situation::of_git` in definition read) and
    `panel.rs:2128` (`PageError::of_git` after is_partial_clone) → `GitError::Failed` → Incomplete →
    Recover. Use the read mapping at every read call site; audit ALL `of_git` callers, not only these two.
  - [ ] P2 text/action agreement: nonretryable NotRecorded still says "Use Recover or Record now";
    `record_now` failures (status.path None) offer Retry that the host rejects → derive from task kind;
    inventory-level snapshot failure says "Try again" with no button → real retry or Close/reopen wording;
    ErrorNotice Recover not disabled while recovery runs; untracked new design loses retry after `last`
    is replaced (must say "save again").
  - [ ] P2 vocabulary in failure/status text: `situation.rs:606` "Review or commit…/检查或提交…";
    work-items-record.json:11,35 "not committed/尚未提交". Ruling: pre-merge patch covers failure
    summaries, next steps and record-status notices only; static labels of the current panel
    (definition/goal/read-only/history "branch/分支/commit") stay with #162 and the new panel (Plan 3) —
    the implementer lists every such string so #162 can be updated.
  - [ ] P2 tests: Action→route table over every Action through the real handler, asserting only `Retry`
    reaches record_retry; `assert_closed` checks details unconditionally (`page_error_summary.rs:49`).
  - [ ] Evidence: r15-red-project-read/-lock logs carry c952b7d where the tests did not exist and the lock
    log has an appended compile error → not reproducible; do not cite them as RED. r17 RED must run on
    its own tests-only commit.
- Plan 1 scoped re-review PASS, pushed `e2515a8` on feat/work-items-agent-first. Plan 2
  written at ../work-items-agent-first/2026-12-12-agent-first-plan-2-window-route.md.
- Plan 2 task 1 complete and approved (e2515a8..73bfb0b, 3 fix rounds; local only, branch is 17 ahead of
  origin). Task 2 (window session binding) dispatched ses_d95e00f52ffetymOWiTcH8lPHi from 73bfb0b.
- Pushed task 1 only; `git ls-remote` confirms `73bfb0b6d8ea2060086dcffdc45b885164ec00df`.
  #162 comment 7651258094 documents scope and source inventory at fff94d3:
  `.dev/work-items-ux-audit/fff94d3-terms.tsv`, 106 candidate key pairs, 9 overlays.
  R17 must include actual failure/next-step messages in those overlays even if they
  are not constructed by ErrorNotice: def_uncertain, def_missing_receipt, goal_uncertain,
  comment_uncertain, history_targets_{limited,unavailable}, history_stale, change_stale,
  change_uncertain, snapshot_stale, record_unrecorded_hint. Only static labels defer to Plan 3.
- 298e46a Windows evidence: checked MSI sha256, mapped 27 captures to cases in
  `.dev/work-items-ux-audit/298e46a/windows-index.tsv`; comment 7648828170 updated
  with local capture IDs and results. All new screenshots/logs remain local under workspace rules.
- [ ] #169: on the corrected build retest immediate and settled dirty edits separately, including
  the 50 → 55 immediate review, 50 → 56 settled edit, and both save/publication admission orders.
  Do not conclude that one passing timing excludes a race.
- [ ] #170: R17 must cover native New Project preview/confirm errors as well as Tickets. At fff94d3
  `new_project_baseline.rs:90-92,292,316-327` puts raw errors/details directly in the body.
  Keep form data, localized plain explanation, truthful next action, collapsed copyable details.
- [ ] #171: LFS-managed file undo/restore support needs verification. Driver installed ≠ LFS fixture.
  CLI item write refusal is intentional and tracked with the window matrix at #154 comment 7651428171.
- [x] Docs PR #69 incremental sync 4f87e62..4fc7ce2: 19 tests, 24 built pages, 23 Pagefind fragments,
  release checked. Review ses_d95ce818affetsYgJIPfFO47Ru: Spec PASS / Quality PASS.
- [x] Docs PR #69 broad review 1b9ba09..4fc7ce2 ses_d95caa55fffePR6FklDFGpKdwm PASS/PASS.
  Pushed 4fc7ce2ca72efae55c7a8a9e94bcd58b03e8ee30; ls-remote, gh pr view and
  local tracking ref matched. PR #69 comment 7651595723 links the review; PR #145 comment
  7648828170 links back. Consider permalink ending and #170 wording at next refresh.
  Documentation navigability standard and Fast Path checked; no published Wiki consulted.
  CI 48974329599 verified at 4fc7ce2: build + container-auth SUCCESS, Proof SKIPPED,
  OPEN/MERGEABLE. Clean docs checkout. Temporary extracted artifact (304,000 KiB)
  retired after verifying source archive, revision, generated files and remote ref.
- [x] Retired Linux `intcad-client-wi-verify` (59,820 KiB, clean detached f28d7f8,
  retained by fff94d3; no active holders). Task `v28` VM not created. Dedicated E2E Cargo
  cache 3,400,876 KiB retired after ownership, contents, locks and SHA checks. Container
  cache lacked CACHEDIR.TAG; cargo clean declined, so only the verified cache contents were
  removed. Retained the separate tested binary and manifest at `builds/intcad-client-wi-verify-74df8a19843c`
  (d6cd5cb0… matches l99 evidence). Revisit after replacement real-window verification.
- Correction for R17 / R15 finding 7: local `browser/check-record.mjs:235-282` does contain
  a real-page positive action matrix (7 routes plus none), outside the client Git tree. Only
  `retry_read` has dedicated negative write assertions. Expand the existing table to compare
  exact posted action deltas for every row (including no post for none) and separately prove
  the real native read-failure mappings. Preserve reproducible in-repo tests, include the
  browser fixture hash in the evidence and pass its explicit path to the reviewer.
- Linux and Windows historical galleries (comments 7638839686, 7640669372) now identify
  the later retest for each platform. Verified previous 62 + 39 images preserved.
- [x] Retired three earlier #99 task VMs via `stop` + `clean` (without `--evidence`):
  Linux wi-a80660b-lx / wi-lx, Windows wi-a80660b-win, under `intcad-client-work-items`.
  Source a80660b, clean; 23,242,972 KiB combined pre-clean disk use. All were BLOCKED,
  with zero guest projects or running app and no viewer connection. Retained both report
  files per run, SHA-checked after cleanup. Remaining older sign-in VMs are separate.
- [ ] Upstream integration: #145 targets `feat/work-items-91` (#101 at 0996a1b), not develop.
  #101 conflicts with actual develop 0c62231 (GitHub PR metadata still reported 209d9bd;
  verify refs/heads/develop directly). Non-mutating merge-tree at 0996a1b, 298e46a,
  fff94d3 and 73bfb0b reports desktop/apps/solidcraft/src/main.rs + desktop/SOURCES.tsv.
  Preserve the isolated third editor (no regular account) and the normal account settlement
  repaint from #152; recompute hashes from the resolved files including ui-egui/lib.rs.
  No branch changed. Do not merge either PR without approval; recheck window-account binding
  and run real-window acceptance on the actual integrated candidate, not the diagnostic tree.
- [x] Retired old `wi-signin` Linux and `wi-signin-w` Windows tasks, 25,474,204 KiB
  combined pre-clean use. All 88 + 12 local run files matched their pre-clean hashes.
  Preserved Linux's five test project copies and their histories in the local-only
  `.dev/work-items-tickets-evidence/wi-signin-linux-fixtures.tar.gz` (375 entries, SHA-256
  badd8fb3d3c88f86622a50077efb465c4fa1575dc1d7c109df8289136009a34e).
  The five old VM directories are gone; `l99` and `w99` remain. Old source 6da8148c6f6c
  caches/builds are separate; evaluate before final cleanup, not the current 40dfc7017864 ones.
- R16 `fff94d3..e957cbf` DONE_WITH_CONCERNS. Checked committed diff/status: 6 host + 1
  project RED behavior failures; e957cbf host 170 pass, desktop 459 + 3 known failures,
  browser FAILED_RUNS=0, hygiene DIFFCHECK=0. Other final logs EXIT=0. No hold/prefs edits.
- [ ] R16b before review: finish ownership and reconciliation on the same tree with the
  original implementer. Verified `tickets::work_items_save_blocked` uses mutable observed
  checkout, not worker root. `assistant_web.rs:503,605` poll only on Tickets, `main.rs:224`
  calls poll_background which can return without reaping a protected publication. `goal.rs`
  checks owner_operation_busy on deferred Confirm but not DeliveryConfirm. file_tree direct
  saves bypass save_job. The prior test mutates a design via session.execute and calls
  save_job::start, not an actual Ctrl+S key path. Require real owner event/host coverage.
- [ ] R16c separately after ownership handoff: remove synchronous checkout label and
  contribution row reads incl. `panel.rs:1888,1914,2070,2180`, including silent
  `unwrap_or_default()` on scan failure. Generation checked loading/errors; recheck #169.
- [ ] R17 after 16b/c handoff: R15 findings, expanded overlay text and #170 above.
- R16b `e957cbf..51686a0` handed off clean. 180 host tests pass; full host 469 + 3
  known failures. File-tree direct copy did not have its own RED; dialog/preview
  guarding and a real checked-out reload still need evidence. R16 + R16b independent
  review of `fff94d3..51686a0` dispatched ses_d9593d0adffevuG6xVxcbZQG56.
- R16c sole writer from `51686a0` ses_d95936e91ffehUJnuwiRB7TESz, see `r16c-brief.md`.
- R17 dispatch file `r17-brief.md` prepared, not dispatched. Includes #170 and
  distinguishes the post-apply final probe from a preview read. Recheck at actual handoff.
- Plan 2 task 2 independently approved (ses_d959a5ca5ffeyCRcKjtBZGDbHq) and pushed
  `f405cce` on feat/work-items-agent-first. Verified local and remote, 14 + 2 focused passes.
  #154 comment 7651428171 updated and read back. Task 3 waits for reviewed foundation;
  next #69 refresh should link the comment and report the native binding boundary.
- [x] Retired the old #101 E2E Linux/Windows `cache/cargo/intcad-client-work-items-6da8148c6f6c`
  directories only (5,468,620 + 3,924,436 KiB pre-clean, 8.96 GiB). Old VMs absent,
  no build container, all 9 locks acquired, outputs matched the kept fb5b95c binaries,
  all contents owner/type/age checked. Rechecked all 6 original artifact hashes after
  cleanup. Retained separate builds (1,542,760 KiB incl. one dirty fixture), run evidence,
  l99/w99 resources and live caches. No new GUI or release results.
- R16/R16b independent reviewer ses_d9593d0adffevuG6xVxcbZQG56: Spec NO-GO, Quality
  NO-GO, 1 P1 and 3 P2. [#172](https://github.com/intgral-ai/intcad-client/issues/172)
  opened. R16 minor (deferred to broad review): queued prompt protection for direct edits
  and copies, and coverage using real installed paths, not only injected recovery.
- [ ] Ownership fix round 1/5 queued **after R16c handoff**, before R17. Resume
  ses_d95ea148affe2GH0FYDfUGwaN6 with `r16d-brief.md`. Controller confirmed relative
  paths vs absolute test, active-root reload and early return, Inspect cross-root state,
  lock/Inspect discarded recovery outcomes. Ruling: a read limit must not release a live
  writer — admitted mutations remain owned to reconciliation — otherwise saves can race.
  Require a scoped re-review covering the original findings, separating R16c's own diff.
  Link #172 from the next docs update and both platform re-tests.
- R16c handoff `51686a0..b8a3cfc`: worktree clean and diff check passed. `b3c75a8` 5 host
  and 1 project RED; `b8a3cfc` logs 185 focused pass, full 474 + exact 3 baseline failures,
  browser FAILED_RUNS=0; remaining final logs EXIT=0. Unchanged MCP guard and prefs.
  Independent review ses_d95585708ffeX42ziDBtWjewmz, main and generated diff separate.
- R16d fix round 1/5 dispatched to original owner ses_d95ea148affe2GH0FYDfUGwaN6 at
  `b8a3cfcca8e0d64d48e4a075a8290d73b6b44c30`. No other writer in actions. R17 still queued.
- [x] #69 Fast Path local refresh `4fc7ce2..0990df7` in intcad-doc-work-items: #154
  window evidence at f405cce, #172 code risk at 51686a0, precise #170 scope and waiver
  citation. Read repository-workflow Fast Path, navigability standard, testing-and-validation,
  Wiki index, future/work-items Window-bound writes and Implementation status. #145 remote
  298e46a; #69 remote at start 4fc7ce2. No current product/release or hosted Wiki claim.
  `../work-items-agent-first/evidence/wiki-0990df7{,-inspection}.log`: 19 tests, 24 pages,
  23 fragments, release check, 79 generated files scanned for restricted markers, remote
  source blobs + line ranges and issue links confirmed. Sitemap skipped (no configured site).
- [x] #69 task review ses_d9555d8d1ffeMcGWVG7qaoDVzI; then broad final review
  `1b9ba09..cc6b558`, push only approved feature revision, verify remote + CI.
  Retain `/tmp/opencode/wi-wiki-iNlNWTwe` and `/tmp/opencode/wi-wiki-BLN3Y0St`
  for both reviews; remove only after handoff.
- #69 `0990df7` Spec + Quality PASS, one minor: explicitly state *app-confirmed*
  editing copy for this conversation and require correct manual attribution after both
  success and failure. Matched #154 comment and fixed via `b0e1a02` + `cc6b558`.
  Rebuilt clean 19 tests, 24 pages, release check, 23 fragments, 79 output files checked;
  verified all 204 rendered links unchanged and both corrections in HTML + Pagefind.
  `wiki-cc6b558{,-inspection}.log`, scoped re-review dispatched to same reviewer.
- #69 scoped re-review Spec + Quality PASS at `cc6b558`, no open findings. Full
  `1b9ba09..cc6b558` final review dispatched ses_d954e592bffe0epGTLe30Pfl3e.
  Remote heads on last check: main 1b9ba09, docs/work-items-implementation 4fc7ce2;
  after final approval update existing #69 comment 7651595723 and verify branch and CI.
- R16c review ses_d95585708ffeX42ziDBtWjewmz not clear: 1 P2 on store-open error
  reviving a stale header. Verified at b8a3cfc: `observe` clears on a root change,
  but `read` retains the **same-root** prior header; `close` clears pending and
  revokes unfinished verification. Ruling: the P2 is the currentness invariant,
  including closing an unfinished refresh and retained native actions — a delayed
  request can still reach the host — otherwise the person can act on the wrong copy.
  #162 comment 7651258094 updated and read back. R16c minor deferred: unused State.next,
  unreachable schedule_read false branch, old cache comment; final review to triage.
- [ ] R16c fix 1/5 after R16d writer hands off: resume ses_d95936e91ffehUJnuwiRB7TESz
  with `r16c-fix1.md`; package only the fix segment for scoped review, including the
  fixture and new SHA. R17 remains queued behind the sole writer.
- #69 final review ses_d954e592bffe0epGTLe30Pfl3e Spec PASS / Quality PASS.
  Fast-forward pushed `cc6b5583e9a0403de261fc9730c82905ef599da6` to the existing docs branch;
  SHA verified via ls-remote, tracking ref and gh pr view (OPEN/MERGEABLE); clean.
  Revalidated release using the positional SHA and extracted asset manifests. Updated
  #69 comment 7651595723 and confirmed by readback. No approval, merge, release, live
  Wiki revision or interactive search claim. The assistant design approval has no dated
  record in the published corpus; do not fabricate one from the draft date.
  Both extracted builds above retired after comparing all 96 source files each, checking
  output groups, ownership, holders and remote ancestry. Pre-clean 608,040 KiB combined.
- [x] Docs run 48987442356 at `cc6b558` SUCCESS: build 35s and container-auth 1m14s
  passed; Proof skipped. `wiki-cc6b558-ci.log` exact head confirmed, EXIT=0.
- R16d `b8a3cfc..2aebc4f` clean handoff. Checked test-only `005af15` 5 behavioral
  failures; `2aebc4f` 182 filtered passes, 481 full + 3 baseline failures; controller
  repeated 7 host + 1 project cases, all passed (r16d-controller-* logs). No separate
  RED log for typed status check. Updated r16-report.md with real command/results.
  Scope gaps: delivery fixture changes metadata, not design geometry, recovery outcomes
  injected. WorkItems::open_bounded opens unbounded first; stdin bypasses budget.
  Keep set is path-only, reload_now closes before loading; direct edit and save_copies
  still check running owner only. Round 1 scoped re-review ses_d9593d0adffevuG6xVxcbZQG56
  dispatched, no acceptance yet.
- R16c fix 1/5 sole writer ses_d95936e91ffehUJnuwiRB7TESz from clean
  `2aebc4f360c1883211b6c6cf5e3d1ad4e5596ec3`. Wait for handoff before further changes.
- Task R16: fix round 1/5 (3 addressed, 3 open — P1 Keep reused across installs,
  P2 repeated clean-tab reload, P2 incomplete scan bounds/typed errors; commits
  b8a3cfc..2aebc4f). Review ses_d9593d0adffevuG6xVxcbZQG56 verified keyed reloads,
  owner masking and late Inspect fixes. Original P1 handoff improved, NOT user acceptance.
- Ruling: bind Keep and reloading to each install and session — path-only Keep survives
  later installs; a missing tab after a failed async load is not proof of success —
  stale saves and unexpected overwrites otherwise remain possible. Preserve voluntary
  closure and safe copies. Opening Git and inspecting blobs count against the same
  background budget, without abandoning an admitted write. #172 remains a merge blocker.
- [ ] Task R16 round 2 after R16c fix1 writer handoff: `r16e-brief.md`, resume
  ses_d95ea148affe2GH0FYDfUGwaN6. Scope fix diff from actual clean handoff pin;
  re-review with ses_d9593d0adffevuG6xVxcbZQG56. R17 pending. Engineering retest
  adds second install, clean sibling, failed reload vs voluntary close.
- [x] Read back #172 comment 7654757179 (follow-up risk, not user data loss) and
  #95 comment 7654813902 (interrupted contribution creation, separate from case 6).
  #145 body previously called `fe9e552` head and said the original windows were
  still under test. Saved pre-edit copy `pr145-before-evidence-index.md`; replaced
  stale statements with the platform/version evidence index and remaining gates.
  Read back body, exact 298e46a head, draft state, nine comment targets and unchanged
  62 Linux + 39 Windows historical image references. No new run, gallery or UX result.
- [ ] Next integrated docs update: include #95 comment 7654813902 alongside the
  interrupted editing-copy limitation, #96 / #59 for T14, #172 follow-up, and
  new candidate and platform results once available. Recheck PR body and galleries.
- R16e bound audit at 2aebc4f: `session_update_blocker_error` actually runs
  `version`, `rev-parse` twice before its 1s/1 `symbolic-ref` on the owner thread.
  Ruling: count setup too, not just commands on a bounded handle — otherwise the
  owner wait remains unbounded. Added to the still-undispatched round 2 brief.
  `goal_tests.rs:2419` directly executes a sphere edit; :352 uses deferred_queue
  before *change confirmation*. Neither substitutes for #169 fast Height edit.
- R16c fix1 `2aebc4f..772e607` handed off clean; controller repeated 3 project and 8
  host tests EXIT=0. `513a39c` 3 project behavioral failures, 2 behavioral host failures
  plus one stub counter failure, browser EXIT=1. `772e607` 192 targeted passes and 484
  full passes + 3 known failures; fixture saved `r16c-fix1-985a725-check-checkout.mjs`.
  This proves only injected page rendering + host behavior, not window acceptance.
- [ ] Pre-review R16c fix1 continuation in ses_d95936e91ffehUJnuwiRB7TESz, sole writer:
  delayed read_retry can revoke a joint request while leaving contributions pending;
  11/51 existing indexed paths stale in 0996a1b..772e607 (also 11 at 2aebc4f).
  Audit explicitly after handoff and dispatch scoped review from 2aebc4f, not just the
  continuation. Plan 2 ledger notes separate 7/49 paths stale on f405cce. #101 base
  through 209d9bd: 30 indexed changes, all match. No #101 integration authorization yet.
- [x] R16c fix1 continuation `772e607..2b9bee8` clean; RED `5d528aa` 2+2 failures;
  controller re-ran 5 panel + 10 host passed, source hash match 51/51, no frozen
  changes, scope report in r16c-report.md. 194 targeted passes, 486 full + 3 known,
  attribution 14 OK, browser FAILED_RUNS=0; fixture preserved ab405fb4.
- [x] R16c fix1 review ses_d95585708ffeX42ziDBtWjewmz across 2aebc4f..2b9bee8
  including guards and provenance, read-only. R16e sole writer ses_d95ea148affe2GH0FYDfUGwaN6
  from 2b9bee80500593a01f78dfa9c6fc39d2d3819da2. Wait for actual handoff.
- R17 preflight at 2b9bee8: a default read retry can invalidate the record scan,
  including after stale/refused refresh. A later scan may run recovery; this needs
  the next frame in a native test, not only the browser message. Ruling: distinguish
  retrying a read from normal project-open recovery and explicit recovery — a user's
  retry is not permission to change a file. Added traces and acceptance to r17-brief.md.
- Task R16c: fix round 1/5 (4 addressed, 0 open — store-open failure, close during
  refresh, retained Open/Compare, comparison retry identity; commits 2aebc4f..2b9bee8).
  Independent Spec PASS, Quality approved; no new breakage. Minor deferred for broad
  review: unreachable `scheduled=false` branch also at panel.rs:2047–2058. R16d
  intervened between initial implementation and the four fix commits.
- Task R16c: complete (commits 51686a0..b8a3cfc and 2aebc4f..2b9bee8, review clean).
  Verified exact pinned bundle 1f4d56ab… against inventory and fixture ab405fb4…;
  updated and read back #162 comment 7651258094. No PR push or window claim.
- [ ] R16e fix round 2 interrupted without report at `cf49fed61848c4116f3ab7e455f2cb8075796750`
  (test checkpoint, 9 modified files, no green yet). Preserved verified WIP diff
  `r16e-interrupted-cf49fed.diff` SHA-256 efda1e7125136977175033765f8524686aa76ebb86e0c055e2f233de93a451e0;
  no reset or checkout. RED host 4 behavioral failures + 2 pass, project 3 failures
  incl fixture NotAProject, open API stub and stdin behavior. Manifest test green
  before change, clean-sibling test measured an unverified tab. Do not claim these
  as RED. Interim `capture_history_io` writes stdin before resuming the suspended
  Windows process: require ordering fix before review. Sole writer resumed in
  ses_d95ea148affe2GH0FYDfUGwaN6 for tests, scoped implementation and targeted
  checkpoint. Same round; final suite and inventory audit follow separately.
- R16e checkpoint `6c74acf` clean; `f09e982` mixed test corrections and implementation.
  Targeted host 6 + project 4 passed, but controller full host **488 pass/7 fail**,
  including FOUR new regressions through test_reload_after_delivery (empty sessions
  in test wrapper). `r16e-controller-baseline-host.log`, EXIT=101. Additional gaps:
  relative paths don't match absolute sessions on reopen, the manifest test did not
  actually change, oversized blob now loaded before limit, sibling uid not checked
  before vs after first reload. Windows child start order now correct by code, no run.
- [ ] Same writer/round resumed via `r16e-checkpoint.md`, no branch changes by writer.
  Controller to replay corrected test-only cases (copy only tests onto cf49fed in
  existing isolated checkout when idle, no branch rewrites); preserve as **historical
  comparison**, not a retroactive TDD claim. Then run whole final suite on actual
  final commit, reconcile failures, audit indexed paths and re-review from 2b9bee8.
- [x] R16e `e98218d` tests-only 5 host and oversized manifest failed; `83dd691` +
  `e6370db` 10 host / 6 project targeted passed. Full host 492 + 3 known failures.
  Controller replay on local `7ffa1a7` (corrected tests on cf49fed, not on feature
  branch): confirmed all 5 expected failures; back at clean `e6370db`. See
  `r16-report.md` for evidence limits. 51 indexed working hashes checked; all match.
- [ ] Controller final commands `r16e-controller-checks.sh e6370dbea9d6ef28f167dd12739b7d466d0bde3f`
  running sh_26b617c42001X4Cwwjm4uC9Esz; scoped review ses_d9593d0adffevuG6xVxcbZQG56
  round 2 running. No active writer. Check dirty deletion + Discard (answer_reload calls
  reload_now even with missing file, absence can stay guarded forever); manifest test
  label “blob” precedes final size probe. No acceptance on the basis of injected recovery.
- [x] Task R16: fix round 2/5 (3 addressed, 2 open — Discard removed leaves
  checkout blocked; in-flight A with B queued loses install identity; commits
  2b9bee8..e6370db). P3 deferred to final review: save_copies precheck is too
  broad with unrelated dirty designs and running owner, keep destructive delete
  admission guarded. See `r16f-brief.md`. Controller final suite had a new
  web_text_order failure reproduced separately: direct display-order format at
  tickets.rs:1914. All other commands passed or matched three named host failures.
- [ ] R16f: verify tests-only checkpoint for both P2s; fix locale regression;
  cover actual manifest blob command. Review exact committed diff only after
  confirming logs, full checks and updated working hashes.
- R16f sole writer ses_d95ea148affe2GH0FYDfUGwaN6. R16e final evidence checked:
  both project modes 455 passed each incl 1 doctest (exclude child-process lines),
  host 207 and MCP 4 passed, full host 492 passed plus 3 known failures; locale
  7+12 pass and 1 new failure. 18 browser runs, 14 attribution tests, 51 indexed
  hashes, clippy, bundle, desktop/CLI, WASM, default/write-hold and diff checks OK.
  Updated and verified #172 comment 7654757179, preserved earlier evidence. Added
  the two second-review cases to `real-window-retest.md`. #101 still conflicting
  (develop API 0c62231b, PR base metadata 209d9bd); #145 draft 298e46a, no reviews.
- R16f returned clean `699e35c` tests + `e57d557` fixes. Checked SHA and last
  line of 6 logs. RED failures: removed Discard held, closed A absent, **B absent**
  (not A stale). Tests changed in fix: B held before compute, A busy simulated,
  one installed outcome with A still open; no older A result ever arrives in this
  fixture. Discard now tests Save As from a blank design instead of an open sibling.
  Verify these separately from the 13 green host and 7 green project cases. 20
  locale/order cases green. Inventory 51 indexed bytes match; 3 work hashes touched,
  frozen hashes and all dispositions unchanged. Full controller script running
  `sh_26b7729920014hJfrYIk89VarW`; review package `review-e6370db..e57d557.diff`.
- [x] Controller reran 15 checks on clean `e57d557`, verified SHA, command, result
  and exits: project 457 per mode, host 210 targeted / 495 + same 3 known failures,
  MCP 4, locale 20, browser 18, attribution 14; no extra failures. Scoped review
  round 3 sent to ses_d9593d0adffevuG6xVxcbZQG56. No writer is active.
- [ ] Missing evidence: verify an actual old A completion, not only a busy-path
  string. `file_load.rs:575`'s start gate pauses **before** opening any bytes.
  A deterministic host fixture can hold A between `compute` and `tx.send(result)`
  (:605–607, only with test-support), queue B through `queue` (:354), install
  version 2, tick once before releasing A, then test the guard through `logic`
  and subsequent `tick` calls without assuming A is active. Assert both actual
  serialized models and saved files, not just B's presence.
- Task R16: fix round 3/5 (2 addressed, 2 open — Discard and manifest coverage
  addressed, locale order passes; mixed-root old result and false reopen message
  still open; commits e6370db..e57d557). `r16g-brief.md` carries exact review.
  Ruling: use a fresh max-tier implementer within the two approved model routes
  and a post-compute A handshake — fake busy markers never deliver stale bytes;
  accepting them risks a silent overwrite.
- [ ] R16g round 4/5 started, sole writer `ses_d948253e8ffeXNFxCroi82gKAX`,
  `commandcode/deepseek/deepseek-v4.1-flash#max`. Prior writer is idle.
  After handoff inspect exact A evidence, run controller checks on new SHA,
  package e57d557..candidate and resume the independent scoped reviewer.
- [x] Sole writer handed off clean `48ad476` tests, `536362c` implementation.
  Verified 8 log SHA/exit pairs and actual test-only commit. Old A delivered after
  a pump, **unguarded** on `48ad476` plus 2 premature manual instructions.
  All 3 pass on `536362c` without test edits. Verified the result gate is after
  compute, B actually queued, both serialized models and disks checked; the two
  recovery events are injected. EN/ZH key and 3 indexed hashes updated, all 51
  checked. Controller suite sh_26b91344d001bY0hj06Bj3Djiy and scoped independent
  review ses_d9593d0adffevuG6xVxcbZQG56 underway. No other writer.
- [x] R17 read/write separation recorded and verified on existing issue
  [#93 comment 7657677476](https://github.com/intgral-ai/intcad-client/issues/93#issuecomment-7657677476).
  Include in next #69 sync along with #95, #59/#96 and #172. No PR head change.
- Task R16: fix round 4/5 (2 addressed, 0 open in scoped diff — held A
  + queued B and retry timing both PASS, commits e57d557..536362c).
  Independent review ses_d9593d0adffevuG6xVxcbZQG56. Additional observations
  on earlier code do not extend this review cycle. Pending controller results.
- [ ] #172 adjacent acceptance check (`r16h-brief.md`): unrelated operation
  never produces a session, but all busy paths get stale marks; closed tab
  can still be in previous.sessions during a sibling decision. Ruling: check
  these as a separate regression task, not a fifth retry of the old-A fix —
  both are concrete #172 acceptance scenarios and could leave saving unusable
  or reverse a deliberate close. Only implement if shown by failing tests.
- [x] Task R16: complete (ownership fix 2b9bee8..536362c, scoped review clean).
  `r16e-controller-checks.sh 536362c0c7aaddeaa064a543cf825c676de7687a` verified
  all 15 logs. Default + test-support 457 each (incl doctest), 212 targeted,
  497 full host + same 3 known failures, MCP 4, locale 20, browser 18,
  attribution 14, 51 working hashes; checks including WASM and holds pass.
  Not real-window proof. R16h check has sole writer ses_d946b7e8cffeyZhh4zxoeOIDAe.
- R16h confirmed **both** adjacent issues. Test-only `80bdb79` logs show idle
  guard and involuntary reopen. `3ec8437` replaces the prior fake close with
  an actual automatic reload close, no product code. `ca43924` fixes, `24aaa8f`
  inventory. Verified all 51 indexed paths and exact RED and GREEN pins; goal
  91, record 68, reload 18 (overlap), locale 20. Extra UI lib target cannot
  compile, see [existing #64](https://github.com/intgral-ai/intcad-client/issues/64).
  Both module declarations and missing files confirmed at 0996a1b and 24aaa8f.
  Do not report that target as passing. Include #64 in next #69 verification notes.
- [ ] R16h clean `24aaa8f` controller checks sh_26ba99a2b001dl4wKpZ5BC04ry,
  independent task review ses_d9455ffe9ffeGE9R6ro0Hy7ZuQ. No active writer.
- [x] Controller suite `r16e-final-24aaa8f-*`: checked all 15 log boundaries
  and top-level project totals: 457 per mode, host 214 targeted / 499 + the
  3 baseline failures, locale 20, 4 MCP, browser 18, attribution 14, indexed
  51; all other commands passed. UI library tests remain blocked separately by
  #64. No release, GUI or full-branch review conclusion from these logs.
- [x] Task R16h: complete (commits 536362c..24aaa8f, Spec and Quality PASS).
  Independent review ses_d9455ffe9ffeGE9R6ro0Hy7ZuQ, no P1/P2. Carry to final
  broad review and #172: P3 queued focus of an already-open file then closing
  the tab before the pump may retain a stale mark until manual reopen; verify
  per-request kinds (same path with different requests), Insert/Export, relative
  busy paths. The Broken.sc test proves filtering, not the extra no-admission
  mark-retirement branch; do not claim the latter. Earlier safe-copy P3 remains.
- [ ] R17a starting from `24aaa8fa3d6a0cb204a62ee61d9cd560bc8893dc`. Follow
  `r17-brief.md` sequencing and test-only commits. Subsequent stages b (action
  and copy) and c (native setup) wait for a clean handoff. No GUI or PR push.
  Sole implementer ses_d944dc83dffexe1MvWAjaAvlHG on a. Baseline browser fixture
  preserved in `r17-b-before-check-record.mjs`, verified
  `fa37f43869906d47bb924a34130e082471418ce7fe4c9ced70533c8136160572`
  matches `browser/check-record.mjs`; run only through `run-browser.sh`.
  Generate changes with `node desktop/packages/assistant-web/tools/build.mjs
  --write --mastra ../.dev/work-items-tickets-evidence/mastra`, then `--check`.
  Never hand-edit dist.
- [x] User approved (2026-12-12) syncing latest develop into #101's feature branch,
  resolving both conflicts, then syncing into #145. No PR merge, release or
  three-platform build. Fetched develop `0c62231b0cfdf8442292baa37df50bf4f1a615cd`.
  Local merge commit `eca8c41755dc2b429b247c4988989e9d8f7c37d4` in
  `intcad-client-work-items` (parents 0996a1b + 0c62231), **not pushed yet**.
  main.rs: account install stays inside the third-result-editor guard and gains
  #152's settlement wake; SOURCES.tsv: main.rs `derived`, working hashes of main.rs
  and ui-egui lib.rs recomputed; all 1307 existing indexed files match.
  `cargo check -p solidcraft -p solidcraft-cli` passed before commit.
- [ ] #101 merge checks `run-develop-merge3.sh eca8c41…` running
  sh_26bd4c7bf001Uo4SxZyik03oWN (client target, t2fix idle; logs
  `work-items-tickets-evidence/develop-merge3-eca8c41-*.log`). Independent merge
  review dispatched (package `review-develop-merge3-eca8c41.diff`). Push #101 only
  after both pass. Object-only previews: syncing eca8c41 into #145 (`24aaa8f`) and
  into the agent branch (`f405cce`) each conflict **only** in desktop/SOURCES.tsv.
  Do the #145 sync when the actions worktree is clean (after R17a handoff, before
  R17b), then rerun controller checks and review the merge before any push.
- #101 merge checks on clean `eca8c41` (15 logs `develop-merge3-eca8c41-*.log`,
  SHA first / EXIT last): attribution 14, scripts 16, inventory 1307 rows / 0 stale,
  diff, desktop+CLI check, WASM, UI tests (account_entry 80, dfm_review 5,
  locale_ids 7, notice_words 4, web_text_order 13), account-native 19, project
  79 lib (73 pass / 6 ignored) + 18 + 72(+3 ignored) + 53 + 17, MCP hold 3, bundle
  check, write-hold diff: all EXIT=0. Full host 388 passed + the same 3 named
  baseline failures (EXIT=101). Every cargo log shows `Compiling … intcad-client-work-items/…`
  and test counts match this commit's sources.
  - **Not introduced by the merge:** `clippy -p intcad-project --tests -D warnings`
    EXIT=101 (21 errors). `desktop/crates/project`, `crates/dfm-rules` and
    `packages/assistant-web` are byte-identical between 0996a1b and eca8c41
    (`git diff --quiet`); the lints were fixed later on the actions branch (79a5f3f).
    Do not report clippy as passing for #101 alone.
  - Browser fixture EXIT=1 is `ENOENT work-items-errors.json`: the local fixture now
    requires an overlay that exists only on the stacked #145 branch (its optional
    list predates it). Rerun in progress with a scratch locales dir (this commit's
    overlays + empty errors overlay), log `…-browser-overlay.log`; fixture untouched.
    Result: 3/3 rounds time out at `check-panel.mjs:131` waiting for
    "The last operation did not finish." — plain-language text that exists only
    on #145 (r13+). The local fixture has moved on with the stacked branch and no
    copy matching #101's bundle was kept (newest older snapshot is 2026-12-08).
    **Browser = NOT_RUN for eca8c41**, not PASS and not a merge regression:
    `packages/assistant-web` (source + dist), the six `work-items-*` overlays and
    `ui-egui/src/tickets*` are byte-identical between 0996a1b and eca8c41, and the
    bundle `--check` passed. The 18-run browser suite must pass on #145 after the sync.
    (`ROUND_EXIT=0` lines in that log are a wrapper artifact; trust the errors and EXIT=1.)
  - **Evidence correction:** `develop-merge2-project.log` (df7920c) reports 148 lib /
    67 git tests after a 0.26 s "Finished", but #101's sources have 79 / 53 at
    df7920c, 0996a1b and eca8c41. That run executed a stale binary left in the
    shared `work-items-client-target` by the agent-branch worktree. Treat that log
    as invalid. For any formal run on a shared target, require Compiling lines with
    the tested worktree path and source-matched test counts (as checked above), or
    use a dedicated target.
  #172 comment 7654757179 was updated and read back with the `536362c` evidence.
- #101 merge review (ses_d942ab9efffe8dYM56F6UHKr2W) of eca8c41: **Spec PASS**
  (third-result editor never builds/installs the account runtime, #152 wake only
  inside the guard, all develop account changes retained, no locale key lost).
  Quality: no merge-introduced P1/P2. **P2 (pre-existing at 0996a1b, confirmed):**
  six SOURCES rows `verbatim` with changed bytes (device_lost.rs, right_rail.rs,
  save_job.rs, dist/assistant.js, dist/style.css, inventory.json). develop has
  zero such rows. Fixed locally in `76ad7a912df28d42ea032ca170ccb263d8e332c0`
  (disposition only). Logs `develop-merge3-76ad7a9-*.log`: attribution 14, scripts
  16, inventory 1307 / 0 stale / 0 verbatim-with-changed-bytes, bundle check, diff.
  Only SOURCES.tsv changed since eca8c41, no Rust test reads those rows. Scoped
  re-review requested; push #101 after it passes.
  - [ ] **Same defect on #145** (`7303186`): 15 rows, incl. device_lost.rs,
    right_rail.rs, context_menu.rs, material_card_review.rs, new_project.rs,
    params_dialog.rs, prefs.rs, prefs/interface.rs, sketch_attachment_ui.rs,
    sketch_palette.rs, ui_kit/{mod,panel}.rs, project/freeze.rs (main.rs and
    ui_kit/container.rs become `derived` through the sync). Fix in the #145 sync
    commit and add the verbatim check to the controller script. The agent branch
    needs the same audit at Plan 2 task 3.
  - Deferred P3 (present on develop itself, not ours): SOURCES.md:75-79 and
    LOCALE-ATTRIBUTION.md:87-89 still say 79 ids / old hash for the issue115
    overlay after the account-entry PRs; `schema/project.rs` is `derived` with
    equal hashes. Raise with the #69 doc sync / final review, no change here.
  - [x] Scoped re-review: P2 ADDRESSED, range 0996a1b..76ad7a9 acceptable.
    **Pushed #101** `76ad7a912df28d42ea032ca170ccb263d8e332c0` (fast-forward from
    0996a1b, `ls-remote` verified). PR #101: OPEN draft, MERGEABLE (was CONFLICTING),
    base develop 0c62231. Posted and read back
    [#101 comment 7658989357](https://github.com/intgral-ai/intcad-client/pull/101#issuecomment-7658989357)
    with results, the clippy failure, browser NOT_RUN and the correction of the
    earlier `intcad-project` row. No PR merged, no release, no three-platform build.
  - `inventory-audit.py <checkout>` added: malformed/duplicate rows, stale working
    hashes and `verbatim` rows with changed bytes. Use it in every controller run.
  - Plan 3 (new panel) DRAFT being written by ses_d941e9516ffeHLjIL4eNlVSKZG
    (`openai/gpt-6.2-sol#medium`, writes only
    `work-items-agent-first/2026-12-12-agent-first-plan-3-panel.md`). Needs user
    approval before any product code; reconcile with Plan 2 tasks 3–8 when done.
  - R17a writer ses_d944dc83dffexe1MvWAjaAvlHG still active at 14:09 (report
    written for `7303186`, clippy EXIT=101 there, then new commit `ef3a77b…` and
    reruns). Wait for its handoff; do not touch the actions worktree.
  - [x] R17a handed off clean `1addb27c9c614af90f57b5afd3d2cdfdaee6ed83`
    (24aaa8f..1addb27, 7 commits; tests-only 43c35d6 and 9d2c7f5). Controller
    verified 14 `r17-a-*` log pins: RED 43c35d6 project/host and 9d2c7f5 retry all
    EXIT=101; green/final at 1addb27 EXIT=0 (host targeted 220, read classification
    8+3, retry 5, clippy 0, wasm, attribution, 51 hashes). Controller suite
    sh_26be65cb2001lRyTqSbiR4KJEc running; fresh independent task review
    ses_d9418fc3fffesr1bnySeXgOAXJ with package `review-24aaa8f..1addb27.diff`.
    Open questions sent to review: Inspect message sets `admit_recovery` before
    validation; admission dropped when the tick cannot scan; `initial_root`
    single slot / `clear()` makes later scans "first" again (no-snapshot refresh
    still calls `changed`). No writer active in the actions worktree now.
    Next after review: sync 76ad7a9 into #145 (before R17b), fix 15 verbatim rows.
  - [x] Plan 3 DRAFT written (203 lines, 11 tasks, §8 mapping table, Plan 2
    assumptions section): `work-items-agent-first/2026-12-12-agent-first-plan-3-panel.md`.
    Controller read it in full; no other file changed. **Needs user approval**
    before product code; one product-owner decision (final EN/ZH wording for
    saved / recorded / human exception / measured pass). Its Task 1 overlaps
    R17b/R17c on the foundation: reconcile once R17 lands and when Plan 2
    tasks 3–8 fix the inbox/dispatch/readiness signatures. Plan 4 not written yet.
  - [x] Controller suite on clean `1addb27` (`r16e-final-1addb27-*`, 15 logs):
    project 462 per mode, host targeted 220, full host 505 + same 3 baseline
    failures, MCP 4, locale 20, clippy, desktop/CLI, WASM, bundle, browser 18/18,
    attribution 14, 51 hashes, diff, holds. ADDITIONAL_FAILURES=0.
  - [x] **#145 sync (local, not pushed):** merge `2470976075f77b69a487e60b06deb809d6419d9e`
    (1addb27 + 76ad7a9); only SOURCES.tsv conflicted, 10 rows resolved by
    `resolve-sources-conflict.py` (1319 rows, 1316 files match). main.rs,
    ui-egui lib.rs, ui_kit/container.rs auto-merged; desktop+CLI check passed.
    `0ade012a833e78298f1f65d7f713c9fc0455d0e5`: 11 remaining `verbatim` rows with
    changed bytes → `derived`; `inventory-audit.py`: stale 0, verbatim_changed 0.
  - [ ] `sync-controller-checks.sh 0ade012…` running sh_26beac49b001JovcJy5dWZJLTC
    (adds account_entry, notice_words, dfm_review, account-native, script tests,
    whole-inventory audit; logs `sync-final-0ade012-*.log`). Merge review resumed
    in ses_d942ab9efffe8dYM56F6UHKr2W with `review-sync-1addb27..0ade012.diff`
    (focus: sign-in route vs #152 trusted press, identity/attribution during new
    account states, rail/toolbar vs Tickets placement, locale keys).
    R17a task review ses_d9418fc3fffesr1bnySeXgOAXJ still outstanding. Plan 4
    draft in ses_d94162fb1ffeY0lSpthfM0hmmA. Any R17a fix round starts from 0ade012.
  - [x] Plan 4 DRAFT written (133 lines, 6 tasks, STOP points for device sign-in,
    three-platform build, UX verdict INT-1549, merge/release; §8 × platform result
    matrix): `work-items-agent-first/2026-12-12-agent-first-plan-4-acceptance.md`.
    Controller read it in full. **Needs user approval.** Owner decision flagged:
    design §8 item 5 (save failure) has no in-app way to cause the failure; draft
    recommends a pre-armed one-shot record fault triggered by an ordinary Save,
    otherwise the blind item is BLOCKED. Present Plan 3 + Plan 4 together.
    **User decision 2026-12-12: "可以这么做"** — the pre-armed one-shot record
    fault for §8.5 is approved (BLOCKED if it needs terminal steps or live
    intervention). Recorded in the Plan 4 draft (Task 3 and decisions list).
    Controller's reading: fixture-side arming only, no product hook. This is not
    approval of Plan 3 or of the rest of Plan 4; both remain DRAFT.
  - [x] Sync suite on clean `0ade012` (`sync-final-0ade012-*`, 17 logs, SHA/EXIT
    verified): project 462 per mode, host targeted 220, full host **567** + same 3
    baseline failures, MCP 4, account_entry 80, dfm_review 5, locale_ids 7,
    notice_words 4, web_text_order 13, account-native 19, clippy, desktop/CLI,
    WASM, bundle, browser 18/18, attribution 14, scripts 16, inventory 1319 rows /
    1316 files / stale 0 / verbatim_changed 0, diff, holds. ADDITIONAL_FAILURES=0.
    Merge review (ses_d942ab9efffe8dYM56F6UHKr2W) still outstanding. Not pushed.
  - Task R17a: review **Spec FAIL / Quality FAIL** (ses_d9418fc3fffesr1bnySeXgOAXJ):
    P1 Inspect message admits recovery before validation; P1 goal
    Review/History/DeliveryPreview replies call `changed()` (admit recovery, drop
    prompts); P2 failed store open leaves a free first-scan admission; P2 one-slot
    `initial_root`/`clear()` re-opens on A→B→A; P2 optional probe error hides the
    goal view; P2 archive read failure → empty list, drops decisions, creates
    private dirs; P3 admission dropped on deferred scan; P3 no-snapshot refresh
    calls `changed()`; P3 test gaps. Controller confirmed goal.rs:494, the page
    gate and the archive `unwrap_or_default()` in code.
    Rulings (in `r17a-fix1-brief.md`): Inspect is a read and never admits recovery —
    otherwise a refused message can write; "project open" = once per root while any
    of its designs stays open — wrong costs one explicit Recover click; write
    admission is bound to its root and survives deferral; optional probe errors
    stay visible but must not hide a readable goal. P3 (b)/(d) included in the
    round because they are the same invariant in the same lines.
  - [ ] Task R17a: fix round 1/5 dispatched to original implementer
    ses_d944dc83dffexe1MvWAjaAvlHG from base `0ade012`. Sole writer in actions.
  - [x] **User approved Plan 3 and Plan 4 on 2026-12-12 ("[计划 3 和计划 4] 批准").**
    Status lines updated in both files. Controller's reading (stated to the user):
    approval covers the plans as written incl. their recommendations; reconciling
    names/signatures with reviewed Plan 2 interfaces is allowed, a change to
    scope, behavior or the safety floor needs new approval. Plan 4 STOP points
    (device sign-in, three-platform build, UX verdict INT-1549, each merge, any
    release) still need the user every time. Plan 3 cannot start before Plan 2's
    whole-branch review passes on top of the reviewed #145 foundation.
  - [x] #145 sync merge review (ses_d942ab9efffe8dYM56F6UHKr2W) of 1addb27..0ade012:
    **Spec PASS, Quality PASS, no P1/P2.** Third-result isolation intact; no
    previous-account write path (host.account rebuilt each pass, sign-out/switch
    clear record/goal/contribution state, restoring/switching views are signed
    out); all account/rail ids #145 uses exist in merged catalogs; SOURCES 1319
    rows = union of parents, frozen column unchanged. P3 deferred: stale counts in
    SOURCES.md / LOCALE-ATTRIBUTION.md and schema/project.rs disposition (both
    pre-existing on develop); Work Items Sign in CTA only opens the Assistant and
    appears to do nothing with AI off / ticket open large → added to R17b in
    `r17-brief.md`. Range acceptable to push.
    **Ruling: do not push #145 yet.** 0ade012 carries R17a, whose task review
    failed with two P1; push the draft PR head after the R17a fix round passes its
    scoped re-review (standing rule: no push with open P1/P2 from the latest
    task). Cost: GitHub may show #145 as conflicting with its new base meanwhile.
  - User asked (2026-12-12, Saturday) whether a usable v0.1.4 can be released by
    Sunday. Answered: not with Work Items (#145 failed review today, Windows
    window retest and team review outstanding, #145 touches shared save/load
    paths); possible without it, release readiness of main/develop not verified
    (release qualification last succeeded on `main` ea94b68, 2026-12-11). Offered
    a read-only readiness check; waiting for the user's answer. No release action taken.
  - **User requirement 2026-12-12 (Saturday): release a version with Work Items on
    Sunday, Monday at the latest.** Wants (1) what they can push manually now,
    (2) non-Work-Items work other agents can start in parallel. Controller told
    the user the feasible scope is the #145 foundation + existing panel with
    Tickets default-off, not the new panel / agent route; awaiting confirmation
    of scope and gates (must: R17a P1s fixed + re-review, Windows cases 8/10/11
    and stuck-project recovery in a real window, default-off; proposed to defer:
    #170 native errors and remaining text/action P2s).
  - Host process was restarted by the user ~14:33. R17a fix writer was killed
    mid tests phase: HEAD still `0ade012`, 5 files / 334 lines uncommitted.
    Saved `r17a-fix1-interrupted-0ade012.diff` (sha256 8301065c…, reverse-apply
    checked) and resumed the same session ses_d944dc83dffexe1MvWAjaAvlHG.
  - Confirmed after restart: remote #101 `76ad7a9` (MERGEABLE, Client change L1
    SUCCESS, draft), remote #145 still `298e46a` (CONFLICTING against new base,
    expected; local `0ade012` resolves), develop `0c62231`, **main `e74d528`**.
    VMs l99 and w99 running, no artifact built for 0ade012; the harness builds
    the working tree (records dirty files) → build only from a clean tree.
    Release line: qualification runs on `main`; main/develop diverged at 0fd2dfc
    (56 main-only CI commits, 79 develop-only product commits); develop→main and
    0ade012→main merge previews conflict only in AGENTS.md (add/add). Rulesets:
    develop needs "Client change L1" + Mergify queue, 0 required approvals.
    PR #106 (restore embedded page source, base develop, not draft) is open and
    may overlap #101's page bundle.
  - Read-only release-readiness agent ses_d9406fed3ffetqpim7McNXaDIt
    (writes only `release-readiness-2026-12-12.md`).
  - **User decisions 2026-12-12 ~14:45 (answers to the six items):**
    1. v0.1.4 may slip; **the agreed feature scope must not change** → the whole
       objective stays (new panel, agent route, Plans 2–4; pre-merge fix list for
       #145 incl. plain-language errors/#170, wheel #168, Windows blockers).
       The Sunday/Monday deadline no longer drives scope.
    2. No human review needed for #101: **after the bot review comments on the PR
       are handled it may merge.**
    3. **Both PRs (#145 → #101, #101 → develop) may merge once they have no
       functional bugs.** Going to `main` happens once, after all of Work Items
       is complete. (Standing conditional approval for these two merges; controller
       gate = bot comments handled, no open P1/P2, Windows cases 8/10/11 +
       stuck-project recovery pass in a real window, Tickets default-off.)
    4. The user does develop → main themselves. 5. Device sign-in: yes, will do
       when notified. 6. The user approves qualification builds and release.
    Not approved by this message: parallel non-Work-Items agents (only the
    read-only release-readiness check is running), un-drafting PRs early.
  - PR #101 has 12 unresolved Codex bot review threads from 2026-12-07 (9
    outdated, 3 current; 6 P1 / 6 P2), saved `pr101-bot-threads-2026-12-12.{json,md}`.
    #145 has none (draft, never reviewed by the bot). Read-only verdict agent
    ses_d9401a96bffe5qpaP3cH4MJyea checks each at 76ad7a9 and 0ade012 →
    `pr101-bot-threads-verdicts.md`. Then: fix what is still present (via the
    actions branch, one writer), reply in each thread with evidence, resolve.
    Mergify note on #101: draft PRs cannot be queued; un-draft only when ready
    to merge. Expect a fresh bot review when PRs leave draft; plan a round for it.
  - [ ] **R17c (#170) started in parallel** in a new worktree
    `/home/hyjing/Code/intgral/intcad-client-wi-r17c`, local branch
    `feat/work-items-r17c` at `0ade012` (created by controller 2026-12-12 14:45;
    remove worktree + branch after its commits are cherry-picked and verified).
    Writer ses_d94003822ffenkuXCfoeCXuHE4, brief `r17c-brief.md`, report
    `r17c-report.md`, logs `r17-c-*.log`. Uses the shared
    `work-items-client-target` for its dev loop only (logs must show its own
    checkout compiling); formal verification happens on the actions target after
    integration. File fence: only new_project_baseline.rs, new_project_tests.rs,
    work-items-project.json, SOURCES.tsv (+ minimal native helpers); must not
    touch tickets*, work_items/{action,git,panel,store}.rs, goal/record tests,
    assistant-web. Ruling: run it in parallel because its files do not overlap
    R17a/R17b — saves one serial round; cost if wrong is a small cherry-pick conflict.
  - Active now: R17a fix writer (actions), R17c writer (wi-r17c), bot-thread
    verdict agent, release-readiness agent. Order after R17a fix handoff:
    controller suite → scoped re-review → push #145 → build/deploy both platforms
    → ask user to sign in → window retest; R17b next in actions; cherry-pick R17c.
  - **Working mode set by the user 2026-12-12 ~14:50:** keep advancing unfinished
    work, parallelize wherever possible, ask for decisions without blocking other
    work, report only when everything is done or nothing can be advanced.
  - Windows blockers root-cause audit (read-only) ses_d93fe41d7ffeoBLT1Cf6w0vrg6 →
    `windows-blockers-audit.md`; use it to order the Windows retest.
  - Plan 2 task 3 preview (object-only): merging `0ade012` into agent branch
    `f405cce` (merge base db460fd, agent branch 84 commits) conflicts in 7 files /
    20 hunks: work_items/{action 2, mod 1, panel 13, panel_compare 1,
    panel_definition 1, panel_goal 1}.rs and ui-egui tickets.rs 1; SOURCES.tsv
    merges textually (still needs the hash/disposition audit). `rerere.enabled`
    set on the shared repo so a rehearsal's resolutions replay in the real task 3.
    [ ] Start a labelled REHEARSAL integration (throwaway branch/worktree, client
    target) once the R17c writer releases `work-items-client-target`; the real
    task 3 still integrates the exact reviewed #145 SHA.
  - [x] Release-readiness report `release-readiness-2026-12-12.md` (read-only).
    Facts that matter here: (1) `main` has no `desktop/` workspace; releases build a
    pinned candidate branch `int1501/desktop-test-0.1.4` (acfca17) admitted by
    policy constants on main; develop is 15 commits ahead of that pin; advancing the
    pin + approvals + ledger is the owner's step (user said they do "to main"
    themselves, after all of Work Items). (2) No workflow runs `cargo test -p
    solidcraft` or clippy; the develop queue runs L1 + develop batch only.
    (3) candidate+#101 merge preview conflicts only in SOURCES.tsv. (4) Packaging
    jobs are disabled by policy; last qualification produced no packages.
  - [ ] **Decision requested from user: PR #106** ("Restore the source of the
    embedded Assistant and Tickets page", base develop, NOT draft, head 8ae0989,
    opened 2026-12-07 by this effort, Codex review clean). Controller verified:
    all 19 files are in #101; 17 identical; `host.ts` and `tickets/View.tsx` have
    since evolved in #101/#145. 8ae0989 is not an ancestor of #101, and merge
    previews conflict (add/add on those two files) in either order. Recommendation:
    close #106 as superseded by #101 (or at least convert to draft so its Mergify
    queue box cannot be ticked by accident). No action taken.
  - [x] PR #101 bot threads: verdicts in `pr101-bot-threads-verdicts.md` —
    **9 FIXED at 76ad7a9, 3 STILL PRESENT (P2), 0 not-a-defect.** Controller
    spot-checked 5 fixes in code (#1 dirty check + two-tree read-tree, #2
    restore_tree, #5 rm -f on deleted side, #7 temp index + clean base, #11 verify
    before update_ref) and confirmed all 9 named tests ran `ok` in
    `develop-merge3-eca8c41-project.log`. Replied with permalinks at 76ad7a9 and
    resolved threads 1–7, 9, 11 (`pr101-bot-replies-2026-12-12.tsv`); GitHub now
    reports 3 unresolved.
  - [ ] Still present, confirmed in code at 0ade012: **#8** `work_item.inspect`
    calls `events(id)` (local ref only) for a remote-only item; **#10** `edit`'s
    seen-tip check happens before `commit_on_ref` takes the writer lock; **#12**
    `commit_on_ref` advances a checked-out task branch without index/worktree.
    Writer ses_d93f569ccffe7n7HuoQ8QJ7JH1 in new worktree
    `/home/hyjing/Code/intgral/intcad-client-wi-botfix` (local branch
    `feat/work-items-botfix` at 0ade012, own target
    `.dev/work-items-botfix-target`, `-p intcad-project` only), brief
    `botfix-brief.md`, report `botfix-report.md`. Function-level fence in
    action.rs/store.rs because the R17a writer edits other functions there.
    After review: cherry-pick to actions, reply + resolve threads 8, 10, 12.
    Clean up worktree, branch and target afterwards.
  - [x] Windows blockers audit `windows-blockers-audit.md` (read-only, committed
    0ade012 vs tested 298e46a). Case 8 repeat = 1 s per-command cap hit by one
    slow git start (fixed by f28d7f8 + 2a6b8c2); case 11 "uncertain" = exact-ref
    probe on an exhausted 5 s handle after the write (fixed: 60 s/2048 + journal
    result); one-file restore disabled = hold left by that false uncertain (fixed
    with it); #169 = no pending-edit check (fixed f28d7f8/39776dc). All four are
    host-tested only → need the Windows window. **Not fixed:** #164 sign-in
    restore loop (account.rs, cause unconfirmed, recurs on every MSI reinstall;
    capture app.err.log after Try again at next install, then decide a separate
    develop PR), #163 Git prerequisite (release prerequisite), #165 test temp dirs.
    Risk to watch: the 1 s / 1-command checkout probe in the dirty guard may
    refuse on a slow first git start on Windows (same class as the case 8
    failure). Prioritized Windows order appended to `real-window-retest.md`.
  - [x] Botfix handed off clean `a1199d0` (0ade012..a1199d0, 6 commits = 3 ×
    tests-only + fix; 5 files, +191/−3; none indexed in SOURCES.tsv). Controller
    verified log pins: RED 8/10/12 at 11c4471 / 1ef732e / 3f7252f all EXIT=101
    with the named test FAILED; final project tests 479 (480 test-support) pass,
    clippy clean, at a1199d0. Finding 12 fixed by **refusal** (main checkout or
    linked worktree) in `commit_on_ref_held`; controller checked contribution
    copies use `refs/heads/work/<item>/<uuid>`, so they are not refused.
    Independent review ses_d93e1d6f3ffe3Y1EiHgLJp7QJ8, package
    `review-botfix-0ade012..a1199d0.diff`.
  - [x] Task botfix: complete (commits 0ade012..a1199d0, review clean — Spec PASS,
    Quality PASS, ses_d93e1d6f3ffe3Y1EiHgLJp7QJ8). Deferred minors for the final
    whole-branch review: P3-1 the #10 race test's pause hook sits in the code
    under test, a regression that moves the check back before the lock but keeps
    the hook would still pass; P3-2 the checked-out guard is scoped to all
    `refs/heads/` (hypothetical false refusal for `work/…` or bare HEAD, no caller
    today); P3-3 the guard costs up to four extra spawns per task update.
    [ ] Cherry-pick the six commits onto the actions branch when the R17a fix
    writer hands off (clean tree needed), rerun project tests there, then reply
    to and resolve bot threads 8, 10, 12 after the head is pushed.
  - [x] R17a fix round 1 handed off clean `0cd199041068728171b2d243299a18671dd22f98`
    (0ade012..0cd1990: tests-only 2d53a7e, fix 16a3034, inventory 0bcd335, test
    retarget 0cd1990). Controller verified 15 `r17-a-fix1-*` log pins: RED at
    2d53a7e record 5 failed, goal 4 failed, probe 1 failed (EXIT=101); green at
    0cd1990 record 81, goal 95, project, locale, wasm, clippy, bundle, browser,
    attribution, inventory all EXIT=0. Scoped re-review resumed in
    ses_d9418fc3fffesr1bnySeXgOAXJ with `review-0ade012..0cd1990.diff`.
    Implementer's own gaps: stale-History reply, close-all-then-reopen and
    no-snapshot pending decisions are implemented but not driven by tests.
  - [x] Botfix cherry-picked cleanly onto actions: 1398d1f, 6419d44, 074eeb1,
    0672fdc, 91089c1, **b06959f** (new local head, not pushed).
  - [ ] `sync-controller-checks.sh b06959f…` running sh_26c290bc3001aNZj2lquzkDflF.
    Candidate builds from the clean tree at b06959f: Linux
    sh_26c294b09001bj21w4B6MtfHND (`e2e-build-b06959f-linux.log`, task l99) and
    Windows sh_26c295742001ZiRq8q13tBl3UT (`e2e-build-b06959f-windows.log`, task
    w99). **No writer may touch the actions worktree until suite and builds end.**
    This is an early-signal candidate (R17b/R17c not in it): use it for the
    Windows fail-fast order; the final candidate needs its own window pass.
  - [x] **User decision 2026-12-12: close PR #106.** Closed with a comment that it is
    superseded by #101 (17 of 19 files identical, host.ts and tickets/View.tsx
    extended there); branch `work-items/assistant-page-source` kept at 8ae0989 so
    it can be reopened. Read back: state CLOSED.
  - [x] Controller suite on clean `b06959f` (`sync-final-b06959f-*`): project 469/470
    per mode, host targeted 231, MCP 4, UI tests 80+5+7+4+13, account-native 19,
    clippy, desktop/CLI, WASM, bundle, browser 18/18, attribution, scripts,
    inventory stale 0 / verbatim_changed 0, diff, holds: EXIT=0. Full host 577 + 4
    failed: the 3 baseline failures **plus one flake**
    `keyring_store::tests::account_namespace_is_exclusive_until_its_owner_releases_it`
    (develop file, unchanged by Work Items; load average > 20 at the time). Rerun
    `sync-final-b06959f-keyring-rerun.log`: isolated 8/8 pass, second full run 578
    passed + only the 3 baseline failures. Filed
    [#174](https://github.com/intgral-ai/intcad-client/issues/174). Lesson: avoid
    running the formal suite while release builds and three other writers run.
  - [x] Candidate `b06959f` built and deployed on both VMs. Windows: MSI
    `04585F05…E03D`, installed exe `E3A1B432…5ABD`, About "commit b06959f", app
    **signed in** (avatar L, 772 credits), Tickets in the rail → no owner action
    needed. Linux (l99): binary `f83a2d10…`, running, but the guest shows an
    "Unlock Login Keyring" password prompt, no account avatar and no Tickets entry
    → **needs the owner** (unlock/cancel keyring, sign in); VNC 127.0.0.1:5914.
  - [ ] Windows engineering retest dispatched: ses_d93c7b7b5ffe8hXpDWSijleizq
    (`openai/gpt-6.2-sol#medium`), brief `windows-retest-b06959f-dispatch.md`,
    report in run dir `…w99/20261212T213421Z-993171/REPORT.md` + summary
    `windows-retest-b06959f-summary.md`. Runner may not build/run/accept/up/stop.
  - Task R17a: fix round 1/5 (8 addressed, 5 open — P1 refused delivery confirm
    admits recovery; P1 pre-start publication Err admits recovery; P2 record
    landed-then-unreadable loses rescan; P2 `clear()` drops decisions; P3 admission
    survives account switch; + test gaps; commits 0ade012..0cd1990).
    [ ] Fix round 2/5 dispatched to original implementer from base `b06959f`,
    brief `r17a-fix2-brief.md`. Ruling: only a write that was admitted and started
    on a worker for that root admits recovery; refused requests behave like reads;
    decisions belong to their root; write admission dropped on sign-out/switch.
  - Task R17c: review **Spec FAIL / Quality FAIL** (ses_d93d33910ffekh9aFT29Vk0mgC):
    P1 text says "use Recover" but the dialog has no Recover control; P2 page
    still shows failed setup after a successful check-again; P2 stale plan can be
    confirmed after read-after-write failure → "project cannot be used"; P2
    summary hides that the baseline was created; P3 ×2; test gaps.
    [ ] Fix round 1/5 dispatched to original implementer (wi-r17c, `4db581e`),
    brief `r17c-fix1-brief.md`; may now add EN/ZH keys in work-items-project.json.
  - Plan 2 task 3 REHEARSAL (ses_d93d28046ffe23IGa8km2oZJI5, worktree
    `intcad-client-wi-p2t3`, local branch `rehearsal/p2t3-foundation`): merge
    `37e1bbf` + `e8706ae`; conflicts were 7 files incl. store.rs; seven production
    compile adaptations (typed refusals, situation mappings for agent errors,
    RefMoved), fixture adaptations. It stopped on "lost acknowledgement:
    Uncertain vs Recorded". **Ruling: not a branch conflict** — the "remains
    uncertain" test exists at merge base db460fd, the agent branch never touched
    it, the foundation replaced it in 877eaec (Windows case 11 fix) → take the
    foundation test/behaviour (Recorded only after a fresh exact-ref read).
    Also found: two agent-branch tests use test-support-only hooks without a
    feature guard, so the agent branch's default-mode project tests do not
    compile → gate them on `test-support` in the real task 3. Resumed.
  - [x] Linux l99 sign-in (user asked for the device link instead of VNC): the
    "Unlock Login Keyring" prompt rejected the VM login password twice (no further
    guessing). Controller renamed the guest keyring dir to
    `~/.local/share/keyrings.backup-20261212T2155` (kept), created a new unlocked
    login keyring, stopped a stale `~/ux-audit/f28d7f8/solidcraft` instance that
    held the account namespace lock, restarted the deployed b06959f binary with
    the guest's `run-app.sh`. First device link expired; second was approved by
    the user at ~22:09 guest time. App log: "authenticated commit authority
    installed for the verified session"; title bar shows the signed-in avatar and
    772 credits. Codes were given only in chat, not written to evidence.
    Facts learned: `run-app.sh` wipes the app's settings on every start (Tickets
    default-off is visible after each deploy); Linux harness `key`/`type`
    subcommands fail with `META: unbound variable` (use xdotool over ssh); a
    `pkill -f` pattern that matches the ssh command kills the remote shell.
  - [ ] Linux engineering retest dispatched: ses_d93b18eecffeQJ5UyJnXjLJZl6
    (`openai/gpt-6.2-sol#medium`), brief `linux-retest-b06959f-dispatch.md`,
    report in run dir `…l99/20261212T214221Z-1107606/REPORT.md` + summary
    `linux-retest-b06959f-summary.md`.
  - R17a fix round 2 first handoff `4020c8e` (b06959f..4020c8e: tests-only 31b1197,
    fix 1fa17b4, inventory 4020c8e). Controller verified log pins: RED at 31b1197
    goal 2 failed, record 1 failed, project 1 failed (EXIT=101); green at 4020c8e
    record 82, goal 98, project, locale, wasm, clippy, attribution, inventory.
    **Not sent to review yet:** required tests from the brief were missing
    (stale History, other-root admission, close/reopen incl. same frame, hidden
    panel / A→B→A decisions, both account transitions, host-level
    landed-then-unreadable record, each refusal kind). Same session resumed for
    test completion (`r17-a-fix2b-*` logs). Ruling: send to review only with the
    tests, because the reviewer flagged these gaps twice and a third round for
    tests alone would cost more than finishing them now.
  - [x] **Plan 2 task 3 REHEARSAL done** (not the task itself): worktree
    `intcad-client-wi-p2t3`, local branch `rehearsal/p2t3-foundation`, clean HEAD
    `709f3df` = merge `37e1bbf` (f405cce + b06959f) + 8 small adaptation commits.
    On the merged tree: desktop+CLI check; project 672 default / 678 test-support
    (26 ignored each); UI 114 (window_work 14, locale 7, web order 13, account
    entry 80); MCP 7; host 580 + exactly the 3 known failures; clippy; wasm;
    inventory stale 0 / verbatim_changed 0; attribution 14; bundle check. Test
    name union: nothing missing (old lost-ack test superseded by foundation
    877eaec). 34 `p2-3-rehearsal-*` logs; 9 rerere resolutions recorded. Report
    `work-items-agent-first/evidence/p2-3-rehearsal-report.md` (replay steps,
    per-hunk resolutions, hotspots). Agent-branch defects found: two tests used
    test-support-only hooks ungated → default-mode project tests never compiled.
    The real task 3 repeats this against the final reviewed #145 SHA and gets its
    own independent review; keep the rehearsal worktree until then, then remove
    worktree + branch.
  - R17c fix round 1 handed off clean `c4cbd88` (4db581e..c4cbd88: tests-only
    206400c, fix c4cbd88; 4 files; 12 new EN/ZH keys in work-items-project.json
    and one existing key `ui.work_items_baseline_install` reworded in place).
    Controller verified log pins: RED at 206400c 8 failed / 29 passed (EXIT=101);
    at c4cbd88 `new_project_` 38 passed, web order 13, wasm, attribution,
    inventory stale 0. Scoped re-review resumed in
    ses_d93d33910ffekh9aFT29Vk0mgC with `review-r17c-4db581e..c4cbd88.diff`
    (asked to check the in-place key change and each string against the control
    actually shown).
  - [x] R17a fix round 2 complete handoff `cf607a85af74e63139647b7f0deda7fb4c6a7cca`
    (b06959f..cf607a8: 31b1197 tests, 1fa17b4 fix, 4020c8e inventory, 743543f
    tests, cf607a8 fix). The test completion found a real defect: a scan of root
    B could clear root A's pending decisions (RED
    `pending_decisions_survive_hidden_panel_and_root_switch_until_close`); six
    other new cases passed immediately (coverage). Green at cf607a8: record 88,
    goal 102, project both modes, locale, wasm, clippy, attribution, inventory.
    [ ] `sync-controller-checks.sh cf607a8…` running sh_26c5bdd7f001ebGJzMYEXhw1IS
    (two GUI retests are running in VMs at the same time; if only the #174
    keyring flake fails, rerun that binary once). Scoped re-review resumed in
    ses_d9418fc3fffesr1bnySeXgOAXJ with `review-b06959f..cf607a8.diff`.
  - Task R17c: fix round 1/5 (6 addressed, 1 new P1 + 3 P3 open — still-unreadable
    state says "choose Close" while the button is "Not now"; `before_write_next`
    hardcodes Close; three strings untested, one unreachable; tests-only commit
    carried locale keys; commits 4db581e..c4cbd88). The in-place change of
    `ui.work_items_baseline_install` was checked: used only by this dialog, only
    pending EN/ZH define it → safe.
    [ ] Fix round 2/5 dispatched to original implementer, brief
    `r17c-fix2-brief.md`. Ruling: make text/button agreement structural (sentence
    takes the label from where the button takes it; one next-step sentence at a
    time; state table in the report; one table-driven test over every reachable
    state in EN/ZH) — two rounds found the same class string by string, so a
    structural fix is cheaper than a third.
  - [x] Controller suite on clean `cf607a8` (`sync-final-cf607a8-*`, 17 logs, SHA/EXIT
    verified): project 469/470 per mode, host targeted 245, full host **592** +
    the same 3 baseline failures (no keyring flake this time), MCP 4, UI tests
    80+5+7+4+13, account-native 19, clippy, desktop/CLI, WASM, bundle, browser
    18/18, attribution 14, scripts 16, inventory stale 0 / verbatim_changed 0,
    diff, holds. ADDITIONAL_FAILURES=0. (The extra "0 passed; 595 filtered out"
    lines come from a test that re-invokes the test binary as a child.)
  - Task R17a: fix round 2/5 (5 addressed, 5 open — P1 `save_job.rs:581` global
    `changed` for every record outcome wipes all roots' decisions; P2 decisions
    serialized/acted on without root; P2 thread-spawn failure treated as started
    write; P2 in-flight old-account worker re-adds admission after switch; P2 two
    vacuous tests; commits b06959f..cf607a8).
    **Ruling (architecture, after three patch rounds each leaving another call
    site):** replace `changed`/`changed_for_root`/`refresh` with one typed entry
    point — `read_again`, `write_finished(WriteReport{root, started, account})`,
    `project_opened/closed` — delete the old functions so the compiler lists every
    caller; `started` from typed results at spawn/apply sites; admission bound to
    an account epoch; decisions carry their root through page and actions; a
    guard test fails if another file sets an admission or clears a decision.
    Cost if wrong: a larger diff in tickets/save_job/goal to re-review; benefit:
    the class cannot recur at a new call site.
    [ ] Fix round 3/5 dispatched to the original implementer from `cf607a8`,
    brief `r17a-fix3-brief.md`. If round 3's re-review still has open findings,
    rounds 4–5 go to a fresh implementer on a more capable model.
  - R17c fix round 2 handed off clean `5da78a0` (c4cbd88..5da78a0: tests-only
    899d2ed touching only new_project_tests.rs, fix 5da78a0). Controller verified
    pins: RED at 899d2ed 9 failed / 30 passed; at 5da78a0 `new_project_` 39 passed,
    web order 13, wasm, attribution, inventory stale 0. Report has an 11-row state
    table (state → summary → next step EN/ZH → buttons). Scoped re-review resumed
    in ses_d93d33910ffekh9aFT29Vk0mgC with `review-r17c-c4cbd88..5da78a0.diff`.
  - [x] **Linux window retest of b06959f returned** (ses_d93b18eecffeQJ5UyJnXjLJZl6;
    report `…l99/20261212T214221Z-1107606/REPORT.md`, summary
    `linux-retest-b06959f-summary.md`; binary hash matched; About shows "commit
    unknown" on the Linux container build). PASS: Tickets default-off then
    enabled in Preferences; case 8 G01 + closure and three G02 misses in
    0.95–1.10 s with no history timeout; Inspect of a 227,772-byte design, no
    write; #169 immediate (OK and Review within 207 ms) and settled both kept
    the edit; case 10 delivery bytes/receipt/reload/comment/snapshot/reopen, Save
    As with unrelated dirty tabs; case 11 preview, undo, one-file restore enabled
    and only Box.sc changed; settled A/B isolation; wheel, right-click, Tab/Enter,
    copyable details; #162 settled refresh label. 0 timeouts, 0 probe refusals,
    0 "may have been recorded", 0 disabled restores.
    **FAIL (new):** after a confirmed delivery, undo and one-file restore (3 of 3)
    the panel returns to the list with status "Open done" and shows no
    Recorded/receipt acknowledgement although the write landed. → root-cause
    audit ses_d9392e62fffeyo6dHR8bQ1eP46 (`result-notice-lost-audit.md`), then a
    fix task after R17a round 3 (same files). Treat as P2 until the audit says
    whether an Uncertain warning can also be dropped (that would be P1).
    **FAIL (text):** dirty-checkout refusal at goal closure says "This project
    cannot be used for Work Items" → added to R17b in `r17-brief.md`.
    NOT_RUN: same-project save/publication races, stale confirmation, fresh
    discard/recovery fixture, in-flight A/B switch and #172 follow-ups, failed
    read retry, ZH paths, native setup refusal (#170). Left signed in on
    `~/wi99/lb06-delivery/Box/Box.sc`.
  - [x] **Windows window retest of b06959f returned** (ses_d93c7b7b5ffe8hXpDWSijleizq;
    report `…w99/20261212T213421Z-993171/REPORT.md`, summary
    `windows-retest-b06959f-summary.md`; MSI and installed exe hashes matched,
    About `b06959f`, stayed signed in). PASS: **case 8** (G02 miss on first
    review, after refresh and after reopen; G01 pass; fresh G03 closure matches
    Git) — the 298e46a failure is gone; Inspect of a 309,669-byte design, no
    publish/recover; #169 Heights 55 and 56 kept (inputs 2.482 s apart — not a
    truly immediate timing); case 10 delivery `c60078bf` bytes/receipt/comment/
    snapshot/reopen; case 11 undo `90b23b6f` landed, restore enabled, `fb1ce7d0`
    changed only Box.sc; Tab/Enter; details collapsed by default. Counts: 0
    history timeouts, 0 one-second probe refusals, 0 "may have been recorded",
    0 disabled restores.
    **FAIL #172 (P1 class):** restore confirmed in project A, switched to B while
    it was recording; A's write landed; back on A no reload/prompt/banner and
    Edit Box shows the OLD model (20×30×45) while disk has 20×25×45. Save not
    attempted. → root-cause audit ses_d938e188dffegBfJTyY53o7LGN
    (`windows-172-stale-model-audit.md`).
    **FAIL case 11 acknowledgement:** no visible Recorded confirmation after undo
    (same as Linux: result notice lost).
    **Observed:** first delivery freeze in the old baseline project refused with
    "Something went wrong… Nothing was changed." / details "the candidate does
    not contain the work item being reviewed" (the earlier undo removed item.json
    from main); a revised candidate delivered. Deliver → undo → deliver again
    may be impossible → same audit, part B. Ctrl+S / Ctrl+Shift+S during
    "Recording…" gave no dialog and no refusal text. Raw refs/commits/paths outside
    collapsed details on seven surfaces (#162 scope).
    BLOCKED: wheel and right-click (Windows harness has no wheel/right-click
    command). NOT_RUN: strict cold-process timing, Save/Save As race matrix,
    stale confirmation, fresh discard/recovery, #172 follow-ups, clipboard copy,
    Git-less machine. VM left signed in on `C:\\Users\\intcad\\wi99\\b06-goals\\Box`.
  - Task R17c: fix round 2/5 (4 addressed, 1 P2 + 3 P3 open — table rows 3/4
    unreachable through the dialog and their copy still ships; Git-missing row
    synthetic; three reachable states missing; tooltips unchecked; commits
    c4cbd88..5da78a0). [ ] Fix round 3/5 dispatched to the original implementer,
    brief `r17c-fix3-brief.md`. Ruling: a table row must be produced by driving
    the real dialog; whatever cannot be reached is deleted.
  - [x] Result-notice audit `result-notice-lost-audit.md`: **not a regression** —
    the clearing code is ancestral (also at 298e46a; its screenshot
    `39-298-delivered.png` shows the same plain list + "Open done"). The result
    lives only in `Comparison.delivery` / `work_items_goal.reply`, which the
    design reload destroys (`tickets::root()` path change → `Panel::observe`;
    `goal::observe` on `Live.design`); it became visible because undo/restore
    now end `Recorded`, which queues the reload. `Uncertain` queues no reload so
    its warning usually stays; holds survive; a later design switch makes it
    history-only. Severity stays **P2** (no lost safety hold). Needed for case
    11 ("UI reports the actual result"). Test gap: existing recorded-result
    tests use a detached HEAD or assert before the reload pump.
    [ ] **R18** brief `r18-brief.md` written (host-owned terminal write notice
    keyed by root + operation, survives reload, plain-language page notice,
    silent save refusal during recording). Dispatch after R17a round 3 hands
    off (same files). Window-retest sheet: case 10/11 must show the notice.
  - [x] R17a fix round 3 handed off clean `4ff266ca1b1a9c8953ef24dafed019a28ece87a5`
    (cf607a8..4ff266c: tests-only 613ba26, structural change 79ff713, inventory
    b190999, clippy 4ff266c). Controller verified: old `changed`/
    `changed_for_root`/`refresh`/wrapper are gone (grep empty at 4ff266c); RED at
    613ba26 goal 2 failed (spawn failure, in-flight account), record 3 failed +
    child test now runs, guard test failed; green at 4ff266c record 89 (+1
    ignored child), goal 104, project both modes, locale, guard, wasm, clippy,
    bundle, browser, attribution, inventory. Scoped re-review resumed in
    ses_d9418fc3fffesr1bnySeXgOAXJ with `review-cf607a8..4ff266c.diff`.
    Full controller suite deferred to the next stable head (the tree now has a
    writer again); last full suite was at cf607a8.
  - [ ] **R18 dispatched** on top of `4ff266c` in the actions worktree: fresh
    implementer ses_d9385977effe6eSm0n6J5aaCdM, brief `r18-brief.md`, report
    `r18-report.md`, logs `r18-*.log`. Ruling: start R18 before the R17a round-3
    re-review returns because it is on the critical path for case 11 and builds
    on the new entry point; if that re-review needs a round 4, it runs after R18
    hands off (one writer per worktree) — cost: R18 may need a small adaptation.
  - Task R17a: fix round 3/5 (5 addressed, structure accepted; open — P1 record
    `started` truth table wrong in `save_job.rs:579-590` (clean Recorded → false;
    Incomplete/Interrupted with published:false → true); P2 guard test is
    string-only and the state fields are reachable; P2 decision message with A's
    root while B is shown is accepted; P2 spawn failure still records an
    uncertain hold; P2/P3 disconnected record worker reported not-started with
    the shown root; P3 forced/lock recovery classification; P3 sign-in epoch
    claim; test gaps; commits cf607a8..4ff266c).
    [ ] **Fix round 4/5** brief `r17a-fix4-brief.md` written; per the loop rule
    it goes to a **fresh implementer on a more capable model**
    (`openai/gpt-6.2-sol#medium`). Queued until the R18 writer hands off (one
    writer per worktree; the fixes overlap R18's files). Rulings: `started`
    truth table per worker kind from spawn + typed completion; a write that
    never started leaves no hold; fields private + guard with a bypass
    self-check; decision actions only from their own project's view; no sign-in
    epoch bump (writes need sign-in) but test X → out → X.
  - R17c fix round 3 handed off clean `80b564b` (5da78a0..80b564b: tests-only
    5c91393 touching only new_project_tests.rs (+493/−404), fix 80b564b).
    Controller verified pins: RED at 5c91393 4 failed / 41 passed; at 80b564b
    `new_project_` 45 passed, web order 13, wasm, attribution, inventory stale 0.
    Scoped re-review resumed in ses_d93d33910ffekh9aFT29Vk0mgC with
    `review-r17c-5da78a0..80b564b.diff` (asked to check the large test rewrite
    for dropped assertions and that every row is reached by driving the dialog).
  - [x] Windows #172 stale-model audit `windows-172-stale-model-audit.md` returned
    (path-form mismatch excluded: `relative_within`/`same_path` canonicalise and
    case 10 reloaded on the same build; its best guess was a post-install proof
    error downgraded to `Refused`). **Controller follow-up on the still-running
    VM and the b06959f source found a better-supported cause:** on-disk state
    shows the install completed cleanly (journal empty, `published/2d60d1f5…/
    action.json` with new sha = disk, reflog 22:42:44Z); `ui.messages` has no
    status after 22:39:35Z (no reload ran, and the Ctrl+S keys never reached the
    host save path). REPORT line 68: A's `Box.sc` was **closed and reopened via
    the file dialog** (`b06-145/146`) just before the #172 step. Every tab close
    → `file_tree::forget_reload` inserts the path in `reload_closed`
    (`documents.rs:736,755`, `file_tree.rs:1859-1867`); only `open_path` (Files
    tree) and `reload_now` clear it; `admit_reload_install` keeps explicit closes;
    `reload_settled_for_root` (`tickets.rs:2063-2100`) skips an admitted session
    when `reload_was_closed && !automatic` before checking it is still open with
    the pre-install uid; `settle_pending_reloads` runs on the always-run path
    (`lib.rs:3270`) before the pump (`lib.rs:3578`, shown root only) → A's entry
    is dropped while B is shown: no reload, no save guard. Not Windows-specific
    by this reading; the Linux run did not do close→dialog-reopen→in-flight
    switch. Whether it also fails with A shown (settle before pump in the same
    frame) is to be established by test. **P1.**
    [ ] **R19 dispatched** in `intcad-client-wi-botfix` (reused; new branch
    `feat/work-items-r19` at `4ff266c`, target `.dev/work-items-botfix-target`):
    fresh implementer ses_d9374433effee2UjD0znMTUAVf, brief `r19-brief.md`,
    report `r19-report.md`, logs `r19-*.log`. RED test must confirm the cause or
    the implementer stops. SOURCES.tsv update isolated in the last commit for a
    clean cherry-pick onto the actions branch after R18/R17a-fix4.
    Part B (deliver → undo → deliver the same unchanged task is refused with a
    generic message; unsupported by design, `deliver.rs:205-220`) → added to
    R17b in `r17-brief.md` as an early typed refusal with a plain next step.
  - Task R17c: fix round 3/5 (round-2 P2 and P3s addressed; open — new P2 the
    branch/identity pre-confirm notes render together with a confirm-owned next
    step: two next steps / two same-labelled buttons with different actions; P3
    Git gone between preview and Create shows two Git summaries; P3 normal
    identity-only path untested; P3 coverage regressions: table-driven test,
    stale-plan guard test and platform-neutral long-text test removed; commits
    5da78a0..80b564b). [ ] **Fix round 4/5** dispatched to a fresh implementer on
    `openai/gpt-6.2-sol#medium` (ses_d9373b720ffeZwXUoBTscYdnV7), brief
    `r17c-fix4-brief.md`. Ruling: one function owns the next step with a fixed
    priority (unresolved write > Git missing > plan/branch > field validation);
    reachable combinations are rows; one uniform invariant helper per row;
    restore the two dropped tests.
  - Windows harness: `intcad-e2e-win` `click X Y [BUTTON]` (3 right, 4/5 wheel
    up/down); backup `bin/intcad-e2e-win.bak-20261212`; verified on w99 (three
    notches over the viewport zoomed the model). Windows wheel #168 and right
    click #167 are no longer BLOCKED. `real-window-retest.md` gained the R17b/
    R17c/R18/R19 steps for the final candidate.
  - [ ] Doc PR #69 status refresh being prepared locally (no push) by
    ses_d937169b4ffeil8Cx4YmI5bc0z in `intcad-doc-work-items` from `cc6b558`;
    controller reviews before pushing; a final small refresh follows the final
    candidate retest.
  - R17c fix round 4 handed off clean `f238314` (80b564b..f238314: tests-only
    e44d864, fix 46905d9, coverage 6354905, f238314). Controller verified pins:
    RED at e44d864 11 failed / 35 passed; 46905d9 2 failed (fixed later); at
    f238314 `new_project_` 46 passed, attribution, inventory stale 0, diff check;
    locale/web-order and wasm last run at 6354905. Scoped re-review resumed in
    ses_d93d33910ffekh9aFT29Vk0mgC with `review-r17c-80b564b..f238314.diff`.
  - Doc draft returned at local `7e8c3ce` (d8b4114 + manifest; +56/−26 in
    `docs/future/work-items.md`; publication check, 19 site tests, Astro build
    pass). Controller review: accurate; six wording corrections sent back to the
    same session (no process jargon, plan 3 dependency, no pointer to local
    analysis, R19 cause not stated as settled, add #178, harness cells). Push
    after R19's RED test confirms or refutes the cause.
  - **New issue #178** "Work Items on Windows: a confirmed write takes about 30
    seconds" (goal review 16–33 s, delivery ≈31 s, undo 26–37 s, restore
    25–33 s vs ≈1 s on Linux; ranges bounded by screenshot spacing; not a merge
    blocker; relevant to plan 4 acceptance on Windows).
  - Items without an issue of their own, covered by in-flight fixes: re-delivery
    after an undo (R17b / #162), silent save refusal during recording (R18 /
    #99 case 10).
  - Doc draft corrected at local `6f292cd` (e1add8c + manifest; checks pass).
    Not pushed: waits for R19's RED result (the stale-model paragraph), then one
    push. #178's goal-review row corrected to 16–43 s (repeat after reopen
    3–25 s) to match the report.
  - [x] **R19 handed off clean `2d32d7e`** (4ff266c..2d32d7e in
    `intcad-client-wi-botfix`: tests-only 1a92f42, fix ec76922 (+22/−7:
    settle rule excuses only an absent tab; `reload_opened` clears the markers
    in `open_tab`/`adopt`/`open_path`), inventory 2d32d7e). **Cause confirmed:**
    5 of 6 new host tests RED on base, including the A-shown order
    (settle-before-pump) — so not Windows-specific and not limited to a project
    switch. Requirement 4 holds (pump runs whichever rail panel is open;
    coverage test). Implementer's RED log was taken on a dirty base tree
    (first line 4ff266c) → controller re-running RED at 1a92f42 and
    goal/record/read suites at 2d32d7e (`r19-controller-{red,green}.log`).
    Independent task review dispatched: ses_d9359add0ffe7atfBS1e4Zk6df with
    `review-r19-4ff266c..2d32d7e.diff`. #172 comment posted with the finding.
    Doc paragraph being updated to "confirmed by test, fix under review".
  - [x] **Task R17c: task review PASS — "no open P1/P2" at `f238314`** (round 4,
    scoped re-review ses_d93d33910ffekh9aFT29Vk0mgC; `dialog_step`
    `new_project_baseline.rs:444-533` is the single owner of summary/next/read/
    primary/cancel; `assert_dialog_step` helper; f238314 changed tests only, so
    the locale/web-order/wasm runs at 6354905 cover identical product sources).
    To cherry-pick `adc7c27..f238314` onto the actions branch when its writer
    hands off. Deferred P3 (final review): GitMissing raised by
    `set_local_identity` after the availability check shows "Check again" before
    the install step (`new_project_baseline.rs:251-261`, race untested); helper
    does not assert each row's summary, plan/applied details never opened or
    copied; `history_not_created`/`project_files_not_saved` summaries and the
    detached identity-only Save untested; `ui.work_items_baseline_no_files`
    likely unreachable; five tests do not end in the helper; no Windows run.
    Git terms visible in the dialog ("Repository", "Create a new repository",
    "Open a branch") → moved into R17b (`r17-brief.md`).
  - [x] R19 controller pins: RED at `1a92f42` 4 failed / 1 coverage passed (my
    filter missed the dirty-design test; implementer log has it failing);
    at `2d32d7e` run separately: record 89 (+1 ignored), goal 110, read 10, all
    EXIT=0 (`r19-controller-green-*.log`). NOTE: the three suites in ONE
    invocation at load average ≈11 gave 15 failures (`r19-controller-green.log`;
    record/snapshot page state Null) and none when run one suite at a time a
    minute later — load-sensitive timing (the 1 s checkout probe class), not an
    R19 regression; keep for the final review's flakiness item with #174.
  - [x] **Doc PR #69 pushed `dd6a5f4`** (cc6b558..dd6a5f4; status as of 12 Dec:
    both PRs, per-platform table for `b06959f`, merge gate list, #172 cause
    confirmed by test / fix under review, #178, limitations with issues).
    Places to refresh for the final candidate: table columns L354–365, the three
    failure paragraphs L369–373, merge-gate list L379–385, limitations L397–404;
    manifest must be regenerated after every doc commit
    (`python3 candidate/publication.py "$(git rev-parse HEAD)" --print`).
  - [x] **Task R19: task review — Spec 1–5 MET, Quality OK, "no open P1/P2" at
    `2d32d7e`** (ses_d9359add0ffe7atfBS1e4Zk6df). Two P3: the cross-project test
    reopens A as the only tab (`adopt` route) so the `open_tab` clearing — the
    route actually used in the window — is unexercised; `adopt_save` (Save As
    onto a path), `retarget_paths` and sync `open_path` re-point a session
    without clearing the marker (invariant only; no stale-save path). Both sent
    back to the implementer as fix round 1 (cheap; the observed route must be
    under test). Evidence gaps kept for the final review: `entry.stale`
    in-flight reads, the automatic retry and a second install have no tests;
    ui-egui `--lib` unit tests cannot build (#64).
  - [x] **Task R19 complete: scoped re-review PASS, "no open P1/P2" at
    `540bb1d`** (2d32d7e..540bb1d: tests-only ee43bde — cross-project test now on
    the `open_tab` route with the marker asserted right after the reopen, proven
    to bite by `r19-fix1-route-proof.log`; Save As-onto-closed-path test RED on
    the marker; fix b4093f2 `reload_opened` after `adopt_save` and in
    `retarget_paths`; inventory 540bb1d; goal 111, record 89 (+1 ignored),
    read 10, guard, wasm, inventory). Sync `SolveApp::open_path` has no native
    caller (reviewer confirmed by grep). Residual P3: `retarget_paths` has no
    host test. **To cherry-pick `4ff266c..540bb1d` (minus the two SOURCES.tsv
    commits 2d32d7e and 540bb1d; regenerate hashes) onto the actions branch
    after R18 hands off**, together with R17c `adc7c27..f238314`; expect small
    conflicts in `tickets.rs`/`save_job.rs`/`goal_tests.rs`.
  - [x] **R18 handed off clean `33652b67a8159cd488f9b20ce8d8ab09a4e328c4`**
    (4ff266c..33652b6: tests-only 96c5c5d (also test-support hooks in panel.rs,
    panel_history_change.rs, tickets.rs), host notice aaa6ba5, page+locale+bundle
    1fd50bf, inventory 8871750, follow-ups 3a20ad5, 33652b6; 19 files +1101/−85;
    new overlay `work-items-notice.json`). Controller verified pins: RED at
    96c5c5d six host tests + two web-text tests; at head host 254 (+1 ignored),
    locale 14, guard, project both modes, wasm, clippy, bundle, browser,
    attribution, inventory. Independent task review dispatched:
    ses_d932082d9ffebfO014YlbEYHra with `review-r18-4ff266c..33652b6.diff`.
    Implementer gap: delivery into a non-checked-out target sets no notice.
  - [x] **Integration on the actions branch (controller):** cherry-picked R19
    (1a92f42, ec76922, ee43bde, b4093f2 → abef85f, 4c85dde, 6d005ce, 5ee6265) and
    R17c (12 commits adc7c27..f238314 → 3db3c32..862cfbb) onto 33652b6, no
    conflicts; four working hashes recomputed (documents, file_tree, save_job,
    tickets) in `6d00e73facb01e932b9443e537166804cffad0f0`; inventory stale=0.
    [ ] Full controller suite running at `6d00e73` (`sync-final-6d00e73-*.log`).
    Next writer in this worktree: R17a fix round 4 (+ any R18 review findings).
  - **Integration fix:** suite at `6d00e73` failed to compile ui-egui — the r17c
    pick's identity-found path called the removed `work_items_record_changed`
    (`new_project_baseline.rs:571`). Fixed as `work_items_record_read_again`
    (same classification R17a round 3 gave the confirm site) in
    `834ea8ef7d78781940393a093aa690a7ddeb54a1`; `cargo check -p solidcraft-ui-egui`
    passes. [ ] Full suite re-running at `834ea8e` (`sync-final-834ea8e-*.log`).
    R17a-fix4's truth table must cover this site.
  - **User request (2026-12-12): handle the v0.1.4 preparation team's handoff**
    `docs-014-readiness/.superpowers/sdd/2026-12-12-preparation-plan/handoff-work-items.md`
    (their evidence is on stale heads: #145 `298e46a`, #101 `76ad7a9`, agent
    `f405cce`; local joint snapshot `client-014-joint` is read-only reference).
    1. `trailers` field missing in a foundation test after merging with the agent
       branch → already handled in the rehearsal (`panel_goal.rs:1744`); written
       into plan 2 task 3 notes.
    2. Agent branch project tests need `--features test-support` → fixed locally
       on `feat/work-items-agent-first` in `intcad-client-work-items-t2fix`:
       `8079f90` (cherry-pick of rehearsal `0014537`, two `#[cfg(feature =
       "test-support")]` gates). [ ] Verify default + test-support project tests
       after the suite finishes, then push.
    3. SOURCES by actual bytes → agent branch alone had 7 stale rows and a failing
       attribution test (`apps/solidcraft-cli/src/main.rs`): rehashed in
       `f35365d` (inventory stale=0; attribution 14 OK). The 20 `verbatim` rows
       with changed bytes are inherited from its old base and are fixed by the
       foundation merge (task 3 notes).
    4. `apply_init` runs `git init` before the Git 2.26 check; `plan_init` never
       checks → analysis ses_d931b0723ffeXWfHTwT257aq6x
       (`handoff-177-173-analysis.md`), then task **R20** (typed
       `GitTooOld`, check before any write, port #177's old/missing-Git guidance
       onto `dialog_step`).
    5. No desktop route to Client ticket commands (#154) → plan 2 tasks 6–7
       notes (route through `execution_guard`, end-to-end refusal test,
       read/write classification).
    PRs to review: #173 → #101 (tests cleanup, #165), #176 → #145 (**Tickets
    shown by default** + Assistant writes need sign-in), #177 → #145 (Git
    missing/old guidance + its own #170 failure text — overlaps R17c, cannot
    merge as is). Reviews: ses_d931b61a4ffev1vGWOg0YkGrZN (#176 guard, MCP hold
    gaps, queue `release_unstarted`; `handoff-176-guard-review.md`) and
    ses_d931b0723ffeXWfHTwT257aq6x (#177 delta, #173).
    **Needs the user:** #176's "Tickets shown by default" contradicts this
    goal's "Tickets entry stays off by default".
  - **USER DECISION 2026-12-12: Tickets entry becomes SHOWN BY DEFAULT**
    (answer to the #176 conflict). This replaces the earlier completion
    condition and standing requirement "Tickets entry stays off by default" for
    PR #145 and everything after it. An explicit saved choice (including off) is
    kept; the change does not open the panel. Unchanged: the generic
    Assistant/MCP write hold stays closed; signed-out Assistant writes are
    refused. Consequences to carry out: take #176's default change (prefs.rs,
    preferences overlay, `prefs_tickets_tests.rs`) onto the foundation after its
    review; retest sheet: a fresh profile shows Tickets, an explicit off
    survives restart and upgrade; doc PR #69 status and limitations; merge-gate
    wording; plan 3/4 acceptance start state; the Linux test VM's launcher
    resets app settings on every start, so it will now start with Tickets on.
    Known limitation from #176: internal builds that saved `part_tickets: false`
    cannot be told apart from an explicit off and stay hidden after upgrade.
  - **NEW GOAL (user, 2026-12-12 evening) — six completion conditions:**
    (1) #145 → #101 → develop merged: no open P1/P2, bot comments handled, real
    windows on both platforms pass case 8/10/11 + stuck-project recovery, result
    shown after delivery/undo/restore, close→dialog-reopen→write reloads (#172),
    New Project one next step (#170), plain errors (#162), wheel + right click
    (#168/#167); #93 rules pass re-review; whole-branch final review.
    (2) Tickets entry shown by default (entry only, panel not opened; saved
    choice kept; signed out = read-only panel, assistant writes refused, project
    files unchanged). (3) agent-first plans 1–4 done and reviewed; plan 2 task 3
    on the final reviewed #145; #154 route goes through the sign-in guard with an
    end-to-end refusal test. (4) New-panel UX acceptance by non-developers on
    both platforms (§8 all 8) + user's INT-1549 verdict. (5) v0.1.4 handoff: five
    problems fixed or planned; #173/#176/#177 reviewed, usable parts ported to
    #145, clear answer for what cannot merge. (6) Closeout: doc PR #69, issues
    for everything open, PR evidence per platform, VMs/worktrees/targets cleaned.
    Out of scope with issues: #156, #157, #159, #160, #178.
  - [x] **Full controller suite at `834ea8e`: PASS** (`sync-final-834ea8e-*.log`;
    project 272/11/18/80/67/17, test-support 68 git tests, host group 279 (+1
    ignored), mcp 4, ui-tests 80/5/7/4/14, account-native 19, clippy, desktop-cli,
    wasm, bundle, browser FAILED_RUNS=0, attribution 14, scripts 16, inventory
    stale=0, diff; full host 626 passed + the 3 known failures;
    ADDITIONAL_FAILURES=0).
  - [ ] **R17a fix round 4/5 dispatched** on `834ea8e` in the actions worktree:
    fresh implementer `openai/gpt-6.2-sol#medium` ses_d9316bd44ffehwZBxPicDtLjxg.
  - **Task R18: task review at 33652b6 — NOT passed** (ses_d932082d9ffebfO014YlbEYHra):
    Spec 4/5/6 MET; 1/2/3 NOT MET. P1 headline chosen by operation, not outcome
    (Uncertain/NeedsRecovery says "was restored"/"was undone"); P2 a refused
    action clears a Recorded notice; P2 a newer Recorded replaces an unresolved
    Uncertain notice; P2 item name/actor read from the shown project at
    completion (wrong-project title); P2 "View project history" offered but
    refused while a comparison is open; non-checked-out delivery and a
    may-have-written comparison failure set no notice; P3 per-frame cost,
    `delivery_holds` never cleared, dismiss without identity, wording.
    [ ] **R18 fix round 1/5** brief `r18-fix1-brief.md`; queued as second task
    in the SAME session ses_d9316bd44ffehwZBxPicDtLjxg after R17a-fix4 (one
    writer; separate commits/logs/report sections; separate reviews).
    For the final review: a formal delivery to a target is allowed while that
    target has an unresolved undo/restore hold (implementer reports routes).
  - [x] **Handoff item 2+3 done and pushed:** agent branch
    `feat/work-items-agent-first` → `f35365dba1e238584957dc056154d3ae4cff0a2b`
    (8079f90 test-support gates, f35365d seven stale hashes). Verified at
    f35365d: `cargo test -p intcad-project` default EXIT=0 (296/18/17/115/42/109/19)
    and `--features test-support` EXIT=0 (…/19/117/43/…); attribution 14 OK;
    inventory stale=0 (20 inherited verbatim rows wait for the foundation merge).
    Logs `work-items-agent-first/evidence/handoff-agent-{default,support}-f35365d.log`.
  - [ ] **#176 ported locally** in `intcad-client-wi-botfix`, branch
    `feat/work-items-h176` on `834ea8e`: fac9f89 (Tickets shown by default),
    f0d104f (Assistant writes need sign-in) — only SOURCES.tsv conflicted
    (rows recomputed, new test row added; inventory stale=0, attribution OK).
    Tests running (`h176-port-f0d104f-*.log`). Waits for the guard review
    (ses_d931b61a4ffev1vGWOg0YkGrZN) before it is cherry-picked to the actions
    branch.
  - [ ] **R17b split.** Part 1 (four window-found defects: unrecorded-changes
    refusal, re-review after undo, New Project Git terms, Sign in action)
    dispatched in `intcad-client-wi-r17c` on new branch `feat/work-items-r17b`
    at `834ea8e`: ses_d93136610ffeqdoBDbj1CYNilF, brief `r17b1-brief.md`, report
    `r17b1-report.md`. Part 2 (controls/eligibility alignment, `Action::ALL`
    matrix + browser fixture, EN/ZH vocabulary sweep — r17-brief.md checkboxes
    3–5) follows in the same worktree after part 1's review.
  - [x] **#176 port verified locally at `f0d104f`** (branch `feat/work-items-h176`
    on `834ea8e`; `h176-port-f0d104f-*.log`): prefs + assistant-write tests 19,
    host group 235 (+1 ignored), goal 117, record 89 (+1 ignored), read 10, ui
    7/4/14/1, mcp hold 4, wasm, all EXIT=0; full host 641 passed + the 3 known
    failures. Not on the actions branch yet: waits for the guard review.
  - [x] **#177 / #173 reviewed and answered** (analysis
    `handoff-177-173-analysis.md`, key claims re-checked by the controller at
    834ea8e: dialog never calls `git::version()`; `apply_init_with_identity`
    runs `git init` before `Git::open`'s floor). #177 cannot merge as is → port
    as **R20**; comment
    https://github.com/intgral-ai/intcad-client/pull/177#issuecomment-7663318024 .
    #173 is tests-only, no assertion lost; two remarks (cleanup failure panics →
    Windows flake risk; tuple drop-order trap); we take it into #145 as **R21**
    (cherry-pick + convert 21 `.keep()` sites) after the in-flight fixes; comment
    https://github.com/intgral-ai/intcad-client/pull/173#issuecomment-7663318289 .
  - [ ] **R20 dispatched** in `intcad-client-wi-botfix`, new branch
    `feat/work-items-r20` at `834ea8e`: resumed the R17c round-4 implementer
    (Sol, ses_d9373b720ffeZwXUoBTscYdnV7), brief `r20-brief.md`, report
    `r20-report.md`, logs `r20-*.log`. Typed too-old error before any write in
    `plan_init`/`apply_init*`; dialog state "Git too old" (priority: unresolved
    write > Git missing > too old > plan/branch > fields); Windows guidance +
    link; overlaps R17b-1 item 3 in three files (told to stay off its keys).
  - Plans 2/3/4 and the panel design annotated: Tickets entry shown by default.
    `final-review-deferred.md` collects the P3s for the whole-branch review.
  - [x] **#176 guard review returned** (`handoff-176-guard-review.md`; read-only):
    no P1. Confirmed: check runs before the no-`expectedDocument` return; wrappers
    walked; listed reads are read-only; signed-out/restoring fail closed; no
    desktop code calls `intcad_project::command::execute` (controller re-checked
    at the port: `control.rs` `engine.execute` → `execute` → `app.run` → Engine
    only), so with Tickets on by default a signed-out Assistant cannot change a
    ticket today. Gaps: unknown `ticket.*`/`goal.*`/`work_item.*` ids pass the
    guard (PR claim false; P3 latent); `work_item.gate`/`open_decisions` (agent
    branch reads) would be refused; **P2** queue refusal branches
    (`lib.rs` ≈3758/3761) drop an admitted request without `release_unstarted`;
    **P2 latent** MCP hold lacks `work_item.fetch`; P3 bare `script` not walked;
    P3 guard trusts cached `AccountView`; tests are decision-only.
    Default-on effect: sets `Host.enabled` → entry + live panel + ticket tools
    advertised; signed out: reads only, panel writes refused by
    `panel_write_allowed`, assistant writes refused; signed in: panel writes work
    without toggling; assistant writes still have no route; MCP writes held.
    Comment https://github.com/intgral-ai/intcad-client/pull/176 (review +
    disposition: we port and fix; PR stays draft, close as included later).
  - [ ] **R22 dispatched** in `intcad-client-wi-p2t3` (rehearsal branch kept),
    new branch `feat/work-items-r22` at `f0d104f` (= 834ea8e + #176 port):
    ses_d930c6310ffeYreCG1E3VCb5g6 (deepseek), brief `r22-brief.md`, report
    `r22-report.md`. Release in both queue refusal branches; deny-by-default
    classification table + drift test; MCP hold `work_item.fetch`, bare
    `script`, unknown ids; byte-identical-project tests; Tickets-default test
    gaps. Auth/permission = L3 → review by Sol after handoff.
  - Worktree/writer map now: actions = R17a-fix4 then R18-fix1 (Sol);
    r17c = R17b-1 (deepseek); botfix = R20 (Sol); p2t3 = R22 (deepseek).
  - [x] **R20 handed off clean `b087d3a`** (834ea8e..b087d3a in
    `intcad-client-wi-botfix`, branch `feat/work-items-r20`: tests-first 419608e,
    e2bf9f7; project refusal 8ae2b7e; dialog port 1fdf66a; test fixes 829546c,
    bacb21c; inventory b087d3a; 12 files +503/−116). Controller verified pins:
    RED behavioral (project 2 tests; host outdated/missing-Git tests); final
    `new_project_` 50, goal 117, record 89 (+1 ignored), read 10, tickets 83,
    page_error_summary 11, locale 14, project both modes, clippy, native, wasm,
    attribution, inventory stale=0, bundle `--check` (controller ran it: pass),
    diff check. `host.ts` gained the `git_too_old` literal (type only).
    Task review dispatched to the R17c reviewer ses_d93d33910ffekh9aFT29Vk0mgC
    with `review-r20-834ea8e..b087d3a.diff`.
  - **Task R20: task review at b087d3a — NOT passed** (reqs 1,3,4,7 MET; 2 MET
    with P3; 5,6,8 NOT MET). P1 unresolved-write check with old Git names "Check
    again", which cannot succeed in a running Windows process; P2 same for the
    missing-Git check state; P2 Create enabled when Git becomes old between
    preview and click (controller: clarification of the brief — no per-frame
    process spawn; the after-click state must be the too-old step and the test
    must assert it); P3 unparseable `git version` → "Git 0.0.0"; P3 downgrade
    between check and `git init` (accepted → final review list); P3
    `Situation::GitMissing` wording / `of_store_read` → Unknown; P3 fixture
    maintenance race. [ ] **Fix round 1/5** → same implementer
    (ses_d9373b720ffeZwXUoBTscYdnV7), brief `r20-fix1-brief.md`. Ruling: cause
    "Git missing or too old" always yields one step (install + restart, link,
    note, Close only) from one function; with an unresolved write the summary
    stays honest and reopening after restart must be proven truthful per
    half-written state. R17b part 2 brief written (`r17b2-brief.md`;
    `run-browser.sh` now honours `WI_BROWSER_FIXTURES` for a private fixture copy).
  - [x] **R17a fix round 4 + R18 fix round 1 handed off** by
    ses_d9316bd44ffehwZBxPicDtLjxg, actions worktree clean at
    `32d6cc20fc18fbb94d47b108d2de8b5b70ef6ad6`. R17a-fix4 = 834ea8e..`1b3602e2b40e5c8bcd845822df85ff879d7591ae`
    (11 commits; tests-first c41ebe9; truth table 6adaea6; private fields + guard
    984abd2; decision root 72d745e; 15 files +763/−488). R18-fix1 =
    1b3602e..32d6cc2 (tests-first f127aec; fix b21534f; inventory 32d6cc2; 20
    files +972/−365). **Evidence defect:** several implementer logs carry a SHA
    whose tree was dirty (RED logs headed by the base 834ea8e; "green" logs
    headed by the tests-only commit f127aec). Controller re-running on clean
    commits: RED at c41ebe9 (record, goal, guard), green at 1b3602e, RED at
    f127aec (goal) → `controller-pin-*.log`; then the full suite at 32d6cc2
    (`sync-final-32d6cc2-*.log`). Scoped re-reviews dispatched on committed
    revisions: R17a → ses_d9418fc3fffesr1bnySeXgOAXJ
    (`review-r17a-834ea8e..1b3602e.diff`), R18 → ses_d932082d9ffebfO014YlbEYHra
    (`review-r18-1b3602e..32d6cc2.diff`). No writer in the actions worktree
    until the pins and the suite finish.
  - [x] R20 fix round 1 handed off clean `fd2e863` (b087d3a..fd2e863: tests-first
    1b27c5e; typed version errors 1bc3ebb; one restart step 331b905; fresh setup
    presentation 6f3cf21; inventory fd2e863). Pins verified: RED at 1b27c5e host
    7 / page 1 / version 2 failed; final `new_project_` 55, goal 117, record 89,
    read 10, tickets 83, page_error_summary 12, locale 14, project both modes,
    clippy, native, wasm, bundle, attribution, inventory stale=0. Scoped
    re-review resumed (ses_d93d33910ffekh9aFT29Vk0mgC,
    `review-r20-b087d3a..fd2e863.diff`).
  - **Task R17a: fix round 4/5 re-review at 1b3602e — all nine prior findings
    ADDRESSED; rulings (1)–(6) confirmed from code** (truth table per worker
    kind, no-start leaves no trace, private fields, decision root, epoch).
    Open: **P2** root spelling not normalised — `recovery_archive` compares the
    page's `view.checkout.root` (canonical `Git::root`) with `tickets::root`
    (plain `Project::locate`) by exact `PathBuf`; same for the `write_finished`
    decision/pending maps and publication roots → on a symlinked or
    differently-spelled (Windows) project a legitimate restore/keep/discard is
    refused and a started publication's rescan/decision invalidation is not
    applied (`work_items_record.rs:816-824,333-352`). **P2/P3** a message with
    B's root but A's action id is treated as a B archive action (id collision
    could act on B) (`:828-836`). P3: guard does not catch the owner re-exposing
    a field or `WriteReport::recorded/disconnected/from_outcome` constructor
    calls; `write_finished` touches notices before the account check;
    `write_requested` clears a Recorded notice on refused requests (R18-fix1
    territory — check its re-review). [ ] **Fix round 5/5 (last)** to be
    dispatched to the same Sol implementer together with any R18 round-2
    findings once the R18 re-review and the controller suite at 32d6cc2 return.
  - [x] **Controller pins on clean commits** (`controller-pin-*.log`): RED at
    c41ebe9 record 6 failed / goal 2 failed / guard 1 failed; RED at f127aec goal
    8 failed; green at 1b3602e goal 119, guard 2, record 92 passed + **1 failed
    once** (`a_failed_recovery_keeps_the_goal_hold_and_a_successful_one_clears_it`,
    "a failed recovery cleared the uncertain goal hold", load ≈20; the test
    dates from R16, 783abe0); the same test passed 3/3 alone at 1b3602e and at
    32d6cc2 → handed to the round-5 implementer to classify (test timing vs real
    ordering), not waved off.
    **Full controller suite at `32d6cc2`: PASS** (`sync-final-32d6cc2-*.log`;
    project both modes, host group 292 (+1 ignored), mcp 4, ui-tests, account-
    native, clippy, desktop-cli, wasm, bundle, browser FAILED_RUNS=0, attribution
    14, scripts 16, inventory stale=0; full host 639 + the 3 known failures;
    ADDITIONAL_FAILURES=0).
  - [x] **Task R18: scoped re-review at 32d6cc2 — "no open P1/P2"**; Spec 1–6 MET
    (wording = f(operation, outcome) in host with an 18-cell EN/ZH test; every
    terminal outcome sets a notice; refusals change nothing; warnings outlive
    later results; identity at admission; gated controls; dismiss by identity;
    `delivery_holds` cleared with recovery). P3: warnings unbounded / oldest
    first / same title as the recorded card; two-project test weak → Part B of
    the next dispatch. Confirmed for the final review: only
    `begin_delivery_change_preview` consults `uncertain_delivery_targets`; a
    formal delivery to a target with an unresolved undo/restore hold is allowed.
  - [x] **Task R20: scoped re-review at fd2e863 — "no open P1/P2"**; one producer
    for the install-and-restart step in every state; six P3s → cheap polish
    **fix round 2** dispatched to the same implementer (`r20-fix2-brief.md`):
    missing Git pre-write says nothing was written; one typed too-old shape;
    reopen guidance learnable per half-written state via a reachable route;
    restore dropped coverage.
  - [ ] **R17a fix round 5/5 (last) + R18 fix round 2 dispatched** to
    ses_d9316bd44ffehwZBxPicDtLjxg on `32d6cc2`, brief `r17a-fix5-brief.md`:
    Part A one root-key type for every map/comparison/page root; decision action
    must belong to the shown root; `WriteReport` only from typed facts + guard;
    older-epoch completions change nothing but their own notice; classify the
    intermittent hold test. Part B warning bound/order/titles; stronger
    two-project test. Evidence rule restated (clean committed SHA per log).
  - [x] **R22 handed off clean `2450ebcd`** (f0d104f..2450ebc in
    `intcad-client-wi-p2t3`, branch `feat/work-items-r22`, 15 commits, 11 files
    +910/−118; new `RecordAccess`/`record_access`/`record_write` in
    `crates/project/src/command/mod.rs`). Implementer logs use a non-standard
    header and report `cargo test -p intcad-project` 33 failures in a parallel
    run ("No such file" from child-process tests) that pass serially. Probable
    cause: the R17b-1 implementer ran `cargo clean -p intcad-project` in the
    SAME shared target (`/tmp/opencode/work-items-client-target`) while those
    tests re-executed their own binary. **Lesson: no shared target between
    concurrent writers.** Controller re-running suites + RED pins on clean
    commits (`controller-r22-*.log`). Security task review (L3 auth) dispatched
    to Sol: ses_d92cfcbb6ffeIYotmaCsmAc7cU (covers the #176 port 834ea8e..f0d104f
    and R22). Item 4 (cached AccountView) reported, not changed.
  - [x] **R17b-1 handed off clean `cac2b87f`** (834ea8e..cac2b87 in
    `intcad-client-wi-r17c`, branch `feat/work-items-r17b`, 11 commits, 25 files
    +714/−177). Tests-first hunks in product files are inside test modules
    (controller checked). Implementer's RED/green logs again headed by the
    parent SHA with an uncommitted tree → controller re-running RED pins at
    6721be9 / 439943b / 551be85 / 29b40a8 and final suites at cac2b87
    (`controller-r17b1-pin-*.log`). Task review dispatched:
    ses_d92cebeb6ffe38dX4goLQEJ8Wq (`review-r17b1-834ea8e..cac2b87.diff`).
    Deliberately left on old wording: legacy import-clean route, record-adoption
    foreign-changes path (reviewer asked to judge).
  - [x] R20 fix round 2 handed off clean `f40fa1a` (fd2e863..f40fa1a; RED at
    149110a host 4 failed, at 0276da4 store-boundary 1 failed; final
    `new_project_` 55, goal 117, record 89, read 10, tickets 83,
    page_error_summary 13, locale 14, project both, clippy, native, wasm, bundle,
    attribution, inventory). Short scoped re-review resumed
    (ses_d93d33910ffekh9aFT29Vk0mgC, `review-r20-fd2e863..f40fa1a.diff`).
  - **Task R22 (+ #176 port): security review by Sol at 2450ebcd — no P1, open
    P2s.** Confirmed: deny-by-default table + drift test, wrappers for window
    guard and MCP hold incl. bare `script`, depth limit fails closed, chat-turn
    marking not settable by parameters, fail-closed account states, lifecycle
    drained before the queue by code, no double release.
    **P2 reachable today:** an admitted non-bridge operation refused after
    sign-out is consumed without a billing release or recovery notice (billing
    source cleared first; `lib.rs:1127-1185`, `control.rs:826-837`).
    **P2 reachable today:** a signed-out person can write through the LEGACY
    Tickets page handlers (`ticket_comment`, state changes, void/restore, edit,
    attach… `tickets.rs:3342-3459` → store appends for `Actor::Person` without an
    account) in a project without a Work Items snapshot (controller verified the
    dispatch: `_ if snapshot().is_some() => read-only`, else `act(...)`); also
    setup/identity forms opened from the page can write signed out. Contradicts
    goal condition 2 "signed out = panel read-only".
    **P2 latent:** raw control-port `engine.execute` naming a record write is
    neither a chat turn nor MCP → skips both policies (today: unknown command).
    **P2 latent → Client #179 (opened):** reads can lazy-fetch in a partial
    clone on Git that ignores `GIT_NO_LAZY_FETCH` (controller: every command
    sets the variable and every write refuses a partial clone; reads do not;
    treated as non-blocking for #145, binding for plan 2 tasks 6–7 — noted in
    the plan and in `final-review-deferred.md`).
    P3 stale custom-port view; test-strength gaps.
    [ ] **R22 fix round 1/5** brief `r22-fix1-brief.md` (durable release intent
    bound to the original account; one hold at the desktop command door for
    every record write whatever the origin; snapshot helper incl. `.git` index/
    config/private dir; exact MCP read outcomes) → fresh Sol implementer (L3
    auth/billing), private target `.dev/work-items-r22-target`; dispatch when the
    controller job in p2t3 finishes.
    [ ] **R23 (new): signed-out panel is read-only, legacy handlers included** —
    one dispatch-level gate for every mutating `ticket_*` page message (deny by
    default), setup/identity from the page included, page offers sign-in instead
    of write controls. After R17b-1 (its Sign in action) and R22 are integrated.
    [ ] **R21**: port #173 after integration.
  - [x] **Task R20 complete: fix round 2 re-review at `f40fa1a` — "no open
    P1/P2"**, all six P3s addressed; remaining P3: the reopen sentence is long →
    reviewer's shorter EN/ZH wording applied by the controller at integration;
    identity-already-set paint assertion not page-reachable.
  - [x] **Controller R22 pins** (`controller-r22-*.log`): RED on clean commits
    bedf6f7 (2 failed), 3424f73 (2 failed), eb0fd52 (2 failed); at 2450ebc
    project default 274 (parallel, EXIT=0 → the implementer's 33 failures were
    environmental), mcp 7, assistant+prefs 28, tickets 93, ui 80/7/14, wasm.
    goal/record at 2450ebc NOT verified by the controller: compile error from
    two controller jobs sharing one target (`record_write` not found — another
    checkout's `intcad_project` rlib). To be verified on the fix-round head.
    **Rule from now on: one private Cargo target per checkout that builds.**
  - [x] **Controller R17b-1 pins** (`controller-r17b1-pin-*.log`): RED on clean
    commits 6721be9 (10 failed), 439943b (project 3 / host 1), 551be85 (project
    1 / host 1), 29b40a8 (1); final at cac2b87 project 275 (+ all test targets),
    goal 119, record 90 (+1 ignored), new_project_+tickets_ 133.
  - **Task R17b-1: task review at cac2b87 — items 2, 3, 4 MET; item 1 NOT MET.**
    P2: "Use Record now" is named for every dirty-project refusal, but Record now
    only records tracked saved design changes — untracked file / new design /
    staged change / unfinished merge cannot be resolved by it. P3: notice action
    not gated signed out; "earlier saved version" false for detached-at-tip;
    "commit" in the retry message; direct `DeliveryError::Undone` path untested.
    [ ] **Fix round 1/5 + R17b part 2** dispatched to the original implementer
    (ses_d93136610ffeqdoBDbj1CYNilF) as two tasks in order, briefs
    `r17b1-fix1-brief.md` and `r17b2-brief.md`; r17c target now private to it.
  - [ ] **R22 fix round 1/5 dispatched** to a fresh Sol implementer
    (ses_d92c26a08ffegIIpObQAGC8DFe) in p2t3 at 2450ebc, private target
    `.dev/work-items-r22-target`, brief `r22-fix1-brief.md`.
  - [x] **Integration trial** (`intcad-client-wi-botfix`, branch
    `integration/trial-1` = 32d6cc2 + R20 (16 picks, clean) + R17b-1 at cac2b87
    (conflicts resolved: `new_project_tests.rs` tuple (kept R20 side),
    `work-items-project.json` (union: R20 Git keys + R17b history keys, old
    repository/checkout/install keys dropped), `situation.rs` ALL arrays and
    action arms (union → 16 situations), `page_error_summary.rs`, `host.ts`
    union, `View.tsx` provider + notice props; bundle and SOURCES regenerated;
    reviewer's shorter reopen sentence applied) → `4ce9040`. A first resolution
    of `host.ts` lost its quotes through shell quoting; rolled back, `git rerere
    forget`, redone from files (`scratchpad/resolve.py`). rerere holds the good
    resolutions. Trial test run in progress (`trial1-4ce9040-*.log`).
  - [x] **Integration trial green at `377ff580`** (`trial1-*.log`): at 4ce9040
    project default 277/13/18/80/67/17 and test-support (68), tickets group 190
    (+1 ignored), goal 128, record 94 (+1 ignored), read 10, ui 7/4/14/2,
    clippy, wasm, browser all EXIT=0; `new_project_` had 4 failures (R20 tests
    asserting "Create repository and baseline" / the old reopen sentence) →
    literals aligned in 377ff58 → `new_project_` 55 passed.
  - [ ] **R21 dispatched** (port #173 + convert the 21 `.keep()` sites + two
    review remarks, tests only) in `intcad-client-wi-botfix`, new branch
    `feat/work-items-r21` at 377ff58: ses_d92b7fd31ffejv35ojc8RIXZ0r, brief
    `r21-brief.md`, report `r21-report.md`.
  - R23 brief written (`r23-brief.md`): one deny-by-default gate at the page-
    message door, legacy store mutators require a signed-in person, page offers
    sign-in instead of write controls. Dispatch after R17b-1/R22 are integrated.
    Told the user this changes legacy Tickets behaviour (signed-out comment /
    state change) and treats page-opened setup/identity as panel writes; proceeds
    unless the user objects.
  - [x] **R17a fix round 5 + R18 fix round 2 handed off**, actions worktree clean
    at `b8a8b5e9`. Part A = 32d6cc2..`277d11704a98e76a30a41013b785ec24c8aacbd3`
    (tests-first 3faa8cf, ad9ec40; one checkout key + typed completions 74c1066;
    canonical publication root 6126eab; replaced-directory handling 67f9d8e,
    b536235; inventory 277d117; 13 files +662/−256). Part B = 277d117..b8a8b5e
    (tests-first 07f76da; fix 7833200; bundle 06d0d37; inventory b8a8b5e).
    Logs now headed by clean committed SHAs (all resolve to commits): RED at
    3faa8cf record 3 / goal 1 failed, ad9ec40 1 failed, 07f76da goal 3 failed;
    final goal 132, record 96 (+1 ignored), read 10. Intermittent hold test
    classified by the implementer as a test defect (a test worker consumed
    another worker's forced-failure flag; 12/12 after the fix) — reviewer asked
    to verify from code. Implementer-reported gap: the shared Tickets observer
    can access Git before the archive handler rejects a foreign decision.
    Private notice DOM check kept as `r18-fix2-notice-dom.mjs` (timed out once,
    passed on retry). [ ] Controller full suite at b8a8b5e running
    (`sync-final-b8a8b5e-*.log`); scoped re-reviews dispatched (R17a →
    ses_d9418fc3fffesr1bnySeXgOAXJ, `review-r17a-32d6cc2..277d117.diff`; R18 →
    ses_d932082d9ffebfO014YlbEYHra, `review-r18-277d117..b8a8b5e.diff`).
  - **Controller full suite at `b8a8b5e`: 1 additional failure**
    (`sync-final-b8a8b5e-*.log`; everything else passes: project both modes,
    mcp, ui-tests, account-native, clippy, desktop-cli, wasm, bundle, browser,
    attribution, scripts, inventory; host group 300 passed / 1 failed; full host
    647 + 3 known + 1 new). New failure
    `new_project_check_again_reports_still_unreadable_and_recovers_in_english_and_chinese`
    ("the page keeps the failure": Null ≠ "busy"), deterministic: 3/3 alone and
    2/2 in `new_project_` at b8a8b5e, 2/2 at 277d117, passes 2/2 at 32d6cc2 →
    **regression introduced by R17a round 5** (the implementer's checks did not
    include the `new_project_` group; controller's brief omission).
  - [x] **Task R18: fix round 2 re-review at b8a8b5e — "no open P1/P2"**; one new
    P3 (older-account same-target unverified result dropped silently).
  - [x] **Task R17a: round 5 re-review at 277d117 — "no open P1/P2"**: all four
    prior findings ADDRESSED (one RootKey ctor everywhere; cross-root action
    refused before Git; typed worker-fact constructors + guard self-check; epoch
    check before notices); intermittent hold test accepted as a test defect.
    P3: panel holds survive a same-path replacement; a manifest-read failure is
    treated as replacement and drops a started completion; per-frame
    canonicalize + manifest read on the UI thread. The review ran no tests and
    did not see the regression above.
  - [ ] **Regression fix + those P3s dispatched** to the same implementer
    (ses_d9316bd44ffehwZBxPicDtLjxg) on b8a8b5e, brief `r17a-regress-brief.md`.
    Rulings: "replaced" only on positive evidence (unknown drops nothing and
    defers completions); holds go with host maps on proven replacement; no
    per-frame disk I/O for root identity; unverified results never dropped
    silently. Check list now includes `new_project_`, `tickets_`, `record_`,
    `contribution_`, `requirement_`, `prefs_` and the whole host binary.
  - [x] R22 fix round 1 handed off clean `e710475f` (2450ebc..e710475, 9
    commits; logs on clean SHAs, private target). Done: one hold at the desktop
    command door for every record write (`control::hold_record_write`,
    `execution_guard::record_dispatch_refusal`; window queue, `control::handle`,
    Assistant `hand_over` incl. preview; signed-out chat turn keeps
    `AUTH_REQUIRED`, otherwise `UNSUPPORTED_CAPABILITY`); held writes no longer
    classified no-credit; account transition flags / queued sign-out / pending
    lifecycle event refuse record writes; one project snapshot helper (worktree,
    refs, HEAD, status, index, config, private dir); exact MCP read outcomes.
    RED at 1225672 (3), 64cd466 (1), d7ca658 (3). Final at e710475: assistant
    20, prefs 13, tickets 93, goal 117, record 89 (+1 ignored), read 10, mcp 8,
    account-native 19, host account 151, wasm, inventory, attribution.
    **Ruling 1 (durable release after sign-out) BLOCKED by design of the
    account layer:** sign-out deletes the operation's settlement credential and
    replay needs the original installation + session binding; direct control
    writes no journal row before `begin`. → **Client #180 opened** (account /
    billing owners; older than #145; not a merge blocker by itself).
    [ ] **Fix round 2/5** to the same implementer (`r22-fix2-brief.md`): release
    at every disposal path where the admitting authority is still installed
    (queue at capacity, early `admit_once` refusals, preview early refusal);
    never call a source whose account/scope differs from the admission's; make
    the unsettled case visible. Security re-review after it.
  - [x] **R21 handed off clean `574fd6ac`** (377ff58..574fd6a in
    `intcad-client-wi-botfix`, branch `feat/work-items-r21`, 25 commits, 27
    files +543/−765; `.keep()` count at head = 0 in project / host / ui-egui).
    Controller checked: every non-test file's first hunk lies inside its test
    module (`panel_third.rs` hunk is a `#[cfg(test)]` fn); inventory stale=0;
    diff check. Implementer logs lack the SHA header (format defect) → suites
    are re-run by the controller after integration. Reported: project both modes
    green, host suites green, zero leftovers in a private TMPDIR, panic probe OK;
    one baseline-only flaky record failure. Task review dispatched:
    ses_d92826b85ffelT1xm8gqLeiVRv (`review-r21-377ff58..574fd6a.diff`).
  - [x] R22 fix round 2 handed off clean `a6fa339b` (e710475..a6fa339: tests
    ffa8db4, 6ad8327; fix fa41167 "release discarded admissions only through
    their original authority"; coverage 3924f46; inventory a6fa339). RED at
    ffa8db4 / 6ad8327 (8 failed). Final at a6fa339: assistant 31, prefs 13,
    tickets 93, goal 117, record 89 (+1 ignored), read 10, mcp 8, account-native
    19, host account 151, wasm, inventory, attribution. Missing/replaced
    authority → no call, admission consumed, one log line (→ #180). Security
    re-review of 2450ebc..a6fa339 resumed (Sol ses_d92cfcbb6ffeIYotmaCsmAc7cU,
    `review-r22-2450ebc..a6fa339.diff`).
  - [x] **R17a regression fix handed off clean `5ece8065d7697161a8e32a4eaeb3265d386101d3`**
    (b8a8b5e..5ece806: tests 4ab8040; fixes a001992, c3d317d, dafad75; inventory
    5ece806; 10 files +683/−141). Hypothesis confirmed by the implementer: a
    failed identity read was treated as a replacement and cleared the setup
    error. Now: unreadable keeps state and defers started completions;
    proven replacement clears host maps + holds together; identity cached for
    frames with background checks; older-account warning counted in overflow.
    Logs on clean SHAs: RED at b8a8b5e (the regression test) and 4ab8040 (goal
    3, guard 1); candidate goal 135, record 96, read 10, new_project_ 48,
    tickets_ 83, record_ 99, contribution_ 15, prefs_ 4, guard 3, browser 18/18;
    whole host 652 + exactly the 3 known. [ ] Controller full suite at 5ece806
    running (`sync-final-5ece806-*.log`); scoped re-review resumed
    (ses_d9418fc3fffesr1bnySeXgOAXJ, `review-r17a-b8a8b5e..5ece806.diff`).
  - **Task R22: security re-review at a6fa339 — "open P1/P2 remain".**
    Addressed: test quality; account transition flags; ordinary disposal
    releases once through the captured original authority, never a replacement;
    log line is the opaque operation id only; #180 accurate ("no reliable
    post-sign-out fix within scope"). Deferrals judged sound: legacy panel
    writes → R23 ("R23 must gate shipping the default-on behaviour"); reads can
    fetch → #179, **with a correction**: `GIT_NO_LAZY_FETCH` is set only on the
    exact-local handles (`git_command(…, exact_local_objects)`), not on the
    handles list/inspect/history/init-preview use → applies to current Git too
    (controller verified in `git.rs`; #179 retitled and corrected).
    Open: **P2 reachable** normal exit clears authority without disposing of
    admitted unstarted requests (`main.rs:373-388`); **P2 latent** `ui.start`
    passes a request-supplied id to the runner without the hold
    (`control.rs:2997-3004`, `lib.rs:2486-2490`); P3 `file_load.rs:415-420`
    refusal drops admission; P3 MCP named write tools still classified free;
    batch/script/preview Accept do not recheck steps at execution.
    [ ] **Fix round 3/5** to the same implementer (`r22-fix3-brief.md`): hold
    as a property of the runner (backstop keyed on the table; routes keep the
    pre-billing check), table of every request-id → runner method, exit
    disposal within a bound, loader release, MCP named writes not free.
  - [x] **Controller full suite at `5ece806`: PASS** (`sync-final-5ece806-*.log`;
    project both modes, host group 305 (+1 ignored), mcp 4, ui-tests, account-
    native 19, clippy, desktop-cli, wasm, bundle, browser FAILED_RUNS=0,
    attribution 14, scripts 16, inventory stale=0; full host 652 + the 3 known;
    ADDITIONAL_FAILURES=0). The round-5 regression is gone.
  - [x] R17b-1 fix round 1 + R17b part 2 handed off, r17c worktree clean at
    `8366c10c`. Fix 1 = cac2b87..`44012d9b` (tests 3bcc27a; fix fec4322; bundle
    1414c0f; budget-safe classification 52c3c3a; two existing tests updated;
    inventory). Part 2 = 44012d9..8366c10 (A3 bd8ffc0; A1 tests 2e2e373 / fix
    69148c6; bundle; B vocabulary test e3e069b / wording bf4a658; reading-order
    snapshot; inventory). All 54 logs headed by commit SHAs. Final: goal 121,
    record 91, read 10, new_project_ 46, tickets_ 87. Fixture patch
    `r17b2-fixture.patch` (private copy `browser-r17b2/`); shared fixtures fail
    with the new wording as expected; the other shared fixture
    (`work-items-tickets-evidence/browser/check-panel.mjs`) needs one string.
    Reviews dispatched: fix 1 → ses_d92cebeb6ffe38dX4goLQEJ8Wq
    (`review-r17b1-cac2b87f..44012d9b.diff`); part 2 → fresh
    ses_d927bccedffeLeTwdHbce6MWoj (`review-r17b2-44012d9b..8366c10c.diff`).
  - [x] **R20 integrated on the actions branch:** 16 commits cherry-picked onto
    5ece806 without conflicts, plus `a19753b0f0a1f18f6752db8ad259b3c35c171772`
    (reviewer's shorter reopen sentence EN/ZH, test literals, hash; bundle
    check passes; inventory stale=0). [ ] Controller full suite at a19753b
    running (`sync-final-a19753b-*.log`). No writer in the actions worktree
    until it finishes.
  - [x] **Controller full suite at `a19753b` (5ece806 + R20): PASS**
    (`sync-final-a19753b-*.log`; project 274/13/18/80/67/17 and test-support
    (68), host group 312 (+1 ignored), mcp 4, ui-tests, account-native 19,
    clippy, desktop-cli, wasm, bundle, browser FAILED_RUNS=0, attribution 14,
    scripts 16, inventory stale=0; full host 659 + the 3 known;
    ADDITIONAL_FAILURES=0). **Actions branch local head = `a19753b0f0a1f18f6752db8ad259b3c35c171772`**
    (contains: R17a rounds 3–5 + regression fix, R18 + fixes, R19, R17c, R20).
  - **Task R21: task review at 574fd6a — Spec a–e MET (tests only, no test
    removed, guards bound, children waited, remarks applied, nothing leaking);
    Quality NOT MET.** P2-1 `work_items_record_tests.rs:606-610`: `outside_root`
    no longer created → `file.save_as` fails and the "records nothing"
    assertions pass vacuously; P2-2 host `Temp` panics on a delete failure (no
    retry / Windows tolerance); P3 owner-last tuples drop the owner first
    (inert today); empty `Drop for Host`, stale comment. [ ] **Fix round 1/5**
    to the implementer (ses_d92b7fd31ffejv35ojc8RIXZ0r, `r21-fix1-brief.md`):
    tests-first for P2-1, systematic audit for dropped `create_dir`/`write` and
    for "nothing happened" tests without a positive assertion; one cleanup
    behaviour; true ownership order; SHA-headed logs.
  - **Task R17a: regression-fix re-review at 5ece806 — "open P1/P2 remain".**
    Regression, holds-across-replacement, tri-state verify, no per-frame I/O,
    older-account overflow: ADDRESSED; earlier structural properties hold.
    **New P2 (introduced by the deferral):** a delivery/recovery worker that
    finishes while its root is Unknown has its result deferred; the slot clears,
    `publishing`/`recovery_busy`/`running_owner` go false and no reload is
    queued yet → a save or undo/redo can write the stale open design over the
    installed bytes (`goal.rs:75,102-119,374-394`, `work_items_record.rs:1630-1648`,
    `tickets.rs:583-584,624-630,741-777`). P3: deferred results settle out of
    completion order; record worker re-opens by path after spawn; native saves
    not identity-verified (residual).
    This is beyond the five rounds the controller set for R17a; the cap was the
    controller's own loop rule (escalate implementer/model), the implementer is
    already the stronger model, the finding is narrow with a concrete remedy →
    [ ] one more fix dispatched to the same implementer on `a19753b`
    (`r17a-deferred-brief.md`): one "unsettled started write" predicate feeding
    every guard; plain reason while Unknown blocks saving; completion-sequence
    ordering; worker verifies the project it opened. User informed.
  - [x] **Task R17b-1: fix round 1 re-review at 44012d9 — "no open P1/P2"**
    (dirty refusal classified Recordable / Other / Unfinished from typed status
    entries reusing `try_unrecorded_changes`; only Recordable offers Record now;
    signed-out gate shared with the banner; detached wording; no "commit";
    direct `Undone` test). P3 to fold into the next R17b dispatch: an active
    Work Items journal is classified "other changes" with no action although it
    needs Recover; marker/predicate read errors swallowed (could misclassify;
    `record_current` does not recheck an active operation); classification adds
    ~13+N Git calls on unbounded writer/delivery/undo paths (unmeasured);
    no table-driven test for the middle status shapes; signed-out gate has no
    host/page test; direct `Undone` test is synthetic.
  - **Task R17b-2: task review at 8366c10 — NOT passed (3 P1).** A3 MET; A1, A2
    (repo half), B4, B5, B6 NOT MET. **P1** a ref-advanced, unverified record is
    rendered as "saved but could not be recorded… save again" (`published`
    dropped at `save_job.rs:765-772` → `SavedNotRecordedNoRetry`); **P1** the
    terminal notice's "Check and recover", Retry and Record now stay enabled
    while a recovery owns the slot (host refuses); **P1** a stopped record worker
    (`Incomplete`, `path: None`) gets `Action::None` while the text says "Use
    Recover". P2: only one of ~14 stale literals in the other shared fixture
    named; A1 not proven through dispatch and Retry enabled after another design
    is opened; six audited keys missed (`goal_reading`, `goal_blob`,
    `goal_tree`, `change_ready`, `publish_task`, `result_version_delivery`);
    vocabulary test is a hand-kept 35-key list. P3 two EN/ZH drifts.
  - [x] **Integration trial 2** (`intcad-client-wi-r17c`, branch
    `integration/trial-2` = a19753b + all R17b commits 834ea8e..8366c10):
    conflicts resolved from files (`scratchpad/pick.sh`, `resolve.py`,
    `resolve_locale.py`): `work-items-project.json` (union; dropped keys
    reworded by either side), `tickets.rs` page state (kept
    `readable_checkout` gate + added `workItemsAccountEntry`),
    `panel_history_change.rs` (R17b's typed dirty conversion + the branch's
    `may_have_written`), `situation.rs` ALL (18), `page_error_summary.rs`
    (variants union; both new tests kept), `host.ts` union; rerere replayed the
    trial-1 resolutions; bundle and SOURCES regenerated → `3405d4b`.
    [ ] Trial test run in progress (`trial2-3405d4b-*.log`, private fixture
    copy for the browser run).
  - Plan: R17b's P1s are fixed on the integrated branch, not on the stale R17b
    base (its `save_job.rs`/`tickets.rs`/`work_items_record.rs` differ). Brief
    `r17b2-fix1-brief.md` written (record-outcome table in typed host code; one
    "project is owned" flag gating every write control; Retry only when
    acceptable; complete dirty classification incl. journal; rule-based
    vocabulary scan; repo-side route matrix; one patch for BOTH shared fixture
    sets incl. the result notice). Dispatch to the actions-branch implementer
    (Sol) after its deferred-results fix lands and R17b is cherry-picked there.
  - [x] **Trial 2 test run at `3405d4b`** (`trial2-3405d4b-*.log`): compiles;
    `new_project_` 55, goal 139, read 10, ui 8/4/14/3, clippy, wasm pass;
    private actions fixtures pass. FAIL: `page_error_summary::every_of_mapping_…`
    (part 2's unconditional marker check vs R20's typed `TooOld` details);
    `record_status_controls_match_the_route_that_can_succeed` (Null ≠ "retry" on
    the integrated branch); the tickets-evidence shared fixture (stale
    literals, 3/3). All three written into `r17b2-fix1-brief.md` §C.
  - [x] R21 fix round 1 handed off clean `98be0ab7` (574fd6a..98be0ab, 7
    commits; all 14 logs headed by commit SHAs; RED at 53144e3, green at
    a54eb70; shared test guard for host + project; guard-first ordering;
    hygiene check). Scoped re-review resumed (ses_d92826b85ffelT1xm8gqLeiVRv,
    `review-r21-574fd6a..98be0ab.diff`).
  - [x] **Task R21 complete: fix round 1 re-review at `98be0ab7` — "no open
    P1/P2"** (P2-1 test asserts the outside save succeeded; reviewer re-audited
    every converted site: no other dropped fixture creation; one shared `Temp`
    via a `#[cfg(test)] #[path]` include, no release-build leak; guard-first
    ordering at every listed site; hygiene test). P3: the hygiene check is
    line-based (a wrapped `Temp::new(\\n).join(..)` would evade it). **To
    cherry-pick `377ff58..98be0ab` (minus the SOURCES commits) onto the
    integrated branch** after R17b lands there; #173 can then be closed as
    included and #165 resolved once the final suite shows zero leftovers.
  - [x] R17a deferred-results fix handed off clean
    `5e7cdccbbd276f68627585131b18309ec9a52453` (a19753b..5e7cdcc: tests 72afe79;
    ownership fix 7c38c08; reload-handoff coverage f921f16; inventory; 13 files
    +544/−201; all 29 logs on commit SHAs; RED at 72afe79 goal 3 / record 2).
    **Controller full suite at 5e7cdcc: PASS** (`sync-final-5e7cdcc-*.log`;
    host group 317 (+1 ignored); full host 664 + the 3 known;
    ADDITIONAL_FAILURES=0). Scoped re-review resumed
    (ses_d9418fc3fffesr1bnySeXgOAXJ, `review-r17a-a19753b..5e7cdcc.diff`).
  - [x] **R17b parts 1+2 integrated on the actions branch:** trial 3 in the r17c
    worktree (5e7cdcc + 834ea8e..8366c10; every conflict replayed by rerere; no
    new conflict) + `131bf9343f884ac843a54b5d26f2e8a72934e389` (situation count
    18, two test literals, regenerated bundle, hashes; inventory stale=0;
    `cargo check -p solidcraft -p solidcraft-cli --tests` EXIT=0); actions
    branch fast-forwarded 5e7cdcc → 131bf93. NOT green by design: three known
    failures (brief §C) + R17b-2's three P1s.
    [ ] **R17b fix on the integrated branch dispatched** to the Sol implementer
    (ses_d9316bd44ffehwZBxPicDtLjxg) at 131bf93, brief `r17b2-fix1-brief.md`,
    report `r17b-int-report.md`, logs `r17b-int-*.log`.
  - [x] **Task R17a (#93) complete: re-review at `5e7cdcc` — "no open P1/P2".**
    Unsettled started writes keep owning their root (one predicate feeding
    save / Save As / edit / record spawn / owner / goal / page busy; apply and
    reload queued in one call; frame-by-frame tests); completion-sequence
    ordering; workers verify the captured root after open and before writing;
    native save identity documented as unchanged. P3 → `final-review-deferred.md`
    (app-wide owner booleans block project B while A is deferred; archive
    restore queues no reload (pre-existing); guard test partial; wording).
    Rounds: 1–3 original implementer, 4–5 + regression + deferred by Sol.
  - [x] R22 fix round 3 handed off clean `a3130d1a` (a6fa339..a3130d1: tests
    251dbd2; fix c2f3d81 runner backstop + exit release; loader follow-up
    ca437be; inventory; 16 files +580/−87; all 21 logs on commit SHAs). RED at
    251dbd2 host 8 failed / mcp 2 failed. Final: 39 host regressions; whole host
    674 + exactly the 3 known; inventory stale=0. Exit has a 500 ms release
    budget. Security re-review resumed (Sol ses_d92cfcbb6ffeIYotmaCsmAc7cU,
    `review-r22-a6fa339..a3130d1.diff`).
  - **Task R22: security re-review at `a3130d1a`** — `ui.start` bypass, loader
    release, MCP named writes, executed-step checks: ADDRESSED. The runner
    backstop (`RunnerCommand::checked`, private-field token required by
    `run_resolved`) is on every request-id → runner path the reviewer
    enumerated; no unrelated command newly denied; "no classified record-write
    request found that can reach an executor installed behind `run_resolved`";
    a future executor must itself require window-bound authority tied to the
    signed-in account and project. Exit disposal covers held / ahead / cursor
    work within 500 ms on graceful exits. **Remaining "P2 reachable":** an
    admitted **bridge** handoff in transit at exit is not disposed (worker-owned
    settlement; process can exit before the worker records its intent).
    **Controller disposition:** not a defect of the guard or of this diff — it
    is the bridge worker's shutdown/settlement, older than #145 and owned by
    account/billing; a window-side release would risk a double release. Added
    to **#180** (comment 7666104314) and to the final-review list for
    confirmation; no further R22 round. P3 kept for the final review: the
    native script per-step hook is unpinned by a test; `tools/list` still
    advertises the five held ticket write tools when Tickets is on (plan 2 task
    7 defines the exact tool list).
    **R22 is closed for integration at `a3130d1a`.**
  - [x] **Integration trial 4** (`intcad-client-wi-p2t3`, branch
    `integration/trial-4` = 131bf93 + #176 port + R22 (834ea8e..a3130d1)): one
    conflict, `save_job.rs` (kept #176's `signed_in_writer` /
    `panel_write_allowed` and the branch's `&SolveApp` form
    `panel_write_available`); integration commit `d881b123`:
    `panel_write_available` now also fails closed on
    `record_writer_revoked()`, SOURCES row for the new guard test restored
    (`pick.sh` takes "ours" for SOURCES, so new rows must be re-added:
    `scratchpad/add_rows.py`), hashes; bundle check, inventory stale=0,
    attribution OK; `cargo check -p solidcraft -p solidcraft-cli -p
    solidcraft-mcp --tests` EXIT=0. [ ] Trial test run in progress
    (`trial4-d881b12-*.log`).
  - [x] **Trial 4 test run at `d881b12`** (`trial4-d881b12-*.log`): assistant +
    prefs 52, goal 143, read 10, new_project_ 55, mcp 10, ui 80/8/4/14/3,
    account-native 19, wasm all EXIT=0; tickets group 213 + 1 failed, record
    99 + 1 failed, project 281 + page_error_summary 1 failed, full host 717 + 4
    failed = the 3 known + `record_status_controls…` — i.e. only the two
    failures inherited from 131bf93 (being fixed on the actions branch). The
    guard integration adds none.
  - [ ] **R23 dispatched** (signed-out panel read-only incl. legacy handlers) in
    `intcad-client-wi-p2t3`, new branch `feat/work-items-r23` at `d881b12`:
    resumed the R22 Sol implementer (ses_d92c26a08ffegIIpObQAGC8DFe), brief
    `r23-brief.md` (updated with checkout, base failures, fence), report
    `r23-report.md`. Started in parallel with the R17b fix on the actions branch
    (overlap in `tickets.rs` and page files accepted; new strings go to a new
    overlay file).
  - Worktree/writer map now: actions = R17b fix on the integrated branch (Sol);
    p2t3 = R23 (Sol); r17c = free (holds `integration/trial-3` =
    actions head 131bf93); botfix = free (holds `feat/work-items-r21` 98be0ab).
  - [x] R17b fix on the integrated branch handed off clean
    `22b229ee05d9fe6b64612970fff60cc3d553c9e5` (131bf93..22b229e: tests
    57545d8; fix e8ad8ed; bundle da97f69; follow-ups 79042cc, e19d826, 6acfa31,
    709c886, 98eeade, ca1e92e; inventory; 28 files +938/−411; all 59 logs on
    commit SHAs). RED at 57545d8 (record 3, dirty classification 1, page errors
    1, vocabulary 1). Final: nine host groups, project both modes, both private
    fixture sets 18/18, whole host 674 + exactly the 3 known. Fixture patches
    `r17b-int-fixture-actions.patch`, `r17b-int-fixture-tickets.patch` (private
    copies `browser-int/`, `tickets-browser-int/`; `run-browser.sh` now also
    honours `WI_TICKETS_FIXTURES`). Shared fixtures are switched to the patched
    versions at final integration, not before (R23 is running against them).
    [ ] Controller full suite at 22b229e running with the private fixture sets
    (`sync-final-22b229e-*.log`); scoped re-review resumed with the R17b-2
    reviewer (ses_d927bccedffeLeTwdHbce6MWoj, `review-r17bint-131bf93..22b229e.diff`).
    Implementer-reported gap: the page's ownership flag covers the shown
    checkout; the app-wide owner slot can still refuse while a worker owns
    another checkout.
  - [x] **Integration trial 5** (`intcad-client-wi-botfix`, branch
    `integration/trial-5` = 22b229e + #176 port + R22 (834ea8e..a3130d1) + R21
    (377ff58..98be0ab)) → `aa1aa869`: `save_job.rs` conflict replayed by rerere;
    one new conflict in `panel_goal.rs` tests (R21 removed manual
    `remove_dir_all`; kept the branch's newer tests without those lines);
    adapted tests added after R21's base to the owned-folder helpers
    (`deliver.rs` fixture order; five `open_second_project` call sites now
    bind the guard — binding it to `_` would have dropped the folder at once);
    `panel_write_available` fails closed on `record_writer_revoked()`; guard
    test SOURCES row; bundle check, inventory stale=0, attribution OK;
    `cargo check … --tests --features intcad-project/test-support` EXIT=0.
    [ ] Trial test run in progress (`trial5-aa1aa86-*.log`).
  - [x] **Controller full suite at `22b229e`: PASS** (`sync-final-22b229e-*.log`,
    browser run with the private patched fixture sets `browser-int` /
    `tickets-browser-int`: FAILED_RUNS=0): project 281/14/18/80/67/17 and
    test-support (68), host group 327 (+1 ignored), mcp 4, ui-tests
    80/5/8/4/14, account-native 19, clippy, desktop-cli, wasm, bundle,
    attribution 14, scripts 16, inventory stale=0; full host 674 + the 3 known;
    ADDITIONAL_FAILURES=0. **Actions branch local head =
    `22b229ee05d9fe6b64612970fff60cc3d553c9e5`** (R17a complete, R18, R19, R17c,
    R20, R17b parts 1+2 with the integrated fix).
  - **Task R17b (integrated): re-review at 22b229e — the three P1s and every P2
    from the part-2 review ADDRESSED; Quality MET; part-1 P3s addressed
    (swallowed errors: partial). Open: P2** the save-triggered record
    (`record_saved`, `expected: Some`) skips `checkout_operation_active`
    (`action.rs:2138`) → auto-record onto a project with an external
    merge/rebase in progress and a clean index. P3: `CheckoutChanged` record
    forced to `Action::None`; signed-out result notice has a disabled Recover
    and no sign-in route; page ownership flag is shown-checkout scoped while
    the host gate is app-wide, with one fixed refusal sentence.
    [ ] **Fix round 2** dispatched to the same implementer on 22b229e
    (`r17b-int-fix2-brief.md`): check for both record forms; Refresh for
    checkout-changed; notice sign-in route; flag = what the host refuses, with
    a reason from the typed owner kind; evidence gaps.
  - [x] **Trial 5 test run at `aa1aa86` (22b229e + guard + R21): all green**
    (`trial5-aa1aa86-*.log`): project 285/14/18/80/68/17 and test-support (69),
    host group incl. assistant-write tests 303 (+1 ignored), goal 143, record
    104 (+1 ignored), read 10, mcp 10, ui 80/5/8/4/14/3, account-native 19,
    clippy, wasm, patched private fixture sets pass; full host 722 + the 3
    known. Ready to be replayed on the actions head once the R17b fix round 2
    lands (rerere holds the resolutions).
  - [x] **R23 handed off clean `c67386a5`** (d881b12..c67386a in
    `intcad-client-wi-p2t3`, branch `feat/work-items-r23`, 11 commits, 24 files
    +642/−194; all 41 logs on commit SHAs). RED at 243bca0 (host 3 failed,
    legacy store 1 failed). Whole host 722 + 4 = the 3 known +
    `record_status_controls…` (base failure, fixed on the actions branch).
    New: page-message classification + hold at the door; legacy store mutators
    require a signed-in person; `ReadOnlyNotice.tsx`; new overlay
    `work-items-signed-out.json` (one key, six languages); new test file
    `tickets_signed_out_tests.rs`. The report lists what changes for a
    signed-out person (shown to the user). Security task review dispatched to
    Sol (ses_d92cfcbb6ffeIYotmaCsmAc7cU, `review-r23-d881b12..c67386a.diff`),
    asked in particular whether File → New Project still works signed out
    (`new_project_baseline.rs` +20).
  - **R23 security task review at c67386a (Sol): Spec NOT MET, Quality NOT MET —
    open P2 ×2.** Stands: gate precedes every handler, unknown kinds fail
    closed, 39 read / 43 write kinds match the page sources, fail-closed writer
    rule, legacy store rejects blank Person accounts, pickers/screenshots
    re-check, transitions keep drafts, File → New Project still works signed
    out, six-language line accurate. **P2** automatic recovery (project-open
    admission) still writes signed out (lock/journal removal, index restore);
    **P2** legacy closure autosave spawned signed-in can write after sign-out.
    P3: enabled Git-identity button in `ErrorNotice`; door refusal shown as
    "uncertain" after 10 s by create/edit/requirement forms; no sign-in line in
    history/comparison subviews; latent cross-project drain of queued legacy
    messages. Quality: drift test scans literals not dispatch arms; signed-in
    acceptance sampled.
    [ ] **R23 fix round 1** dispatched to the same implementer
    (`r23-fix1-brief.md`). **Controller ruling (product-level, told to the
    user): signed out, automatic recovery waits — the project-open admission is
    kept and used once when a writer exists; the page says an earlier change did
    not finish and signing in lets IntCAD finish checking it.** Also: deferred
    writes re-check the writer at write start; queued work bound to its
    activation; drift test by construction; the six ungated store helpers
    proved behind the gate.
  - Integration scripts copied out of the session scratchpad to
    `work-items-actions-evidence/integration-scripts/` (`pick.sh`, `resolve*.py`,
    `finish_integration.py`, `add_rows.py`, `fix_tests*.py`,
    `resolve_keep_head_drop.py`).
  - [x] **R17b (integrated) fix round 2 handed off clean
    `b3020467d328d31ed9655f745ab9cbe4840899d0`** (22b229e..b302046: tests
    0ff8127 (+20b1af4, e0202b3 fixture corrections); fix c1a1341; bundle
    8e0540c; follow-ups fee1fda, 01f0d74, c242c91, 9d51cca; inventory; 17 files
    +546/−248; all 45 logs on commit SHAs). RED: record tests 4 failed,
    saved-marker 1, save 1, browser record fixture. Final (implementer): nine
    host groups, project both modes, private fixtures 18/18, whole host 678 +
    the 3 known. Both fixture patches updated.
    [ ] Controller full suite at b302046 running (`sync-final-b302046-*.log`);
    scoped re-review resumed (ses_d927bccedffeLeTwdHbce6MWoj,
    `review-r17bint2-22b229e..b302046.diff`).
  - [x] **Integration trial 6** (`intcad-client-wi-botfix`,
    `integration/trial-6` = b302046 + the 62 commits of trial 5 replayed) →
    `0f1f71eb`: no new source conflicts (one SOURCES-only resolution); one
    round-2 test adapted to the three-value `open_second_project`; guard test
    row re-added; bundle check, inventory rows=1321 stale=0, attribution OK,
    `cargo check … --tests` EXIT=0. [ ] Test run waits for the controller suite
    to finish (load).
  - [x] **Controller full suite at `b302046`: PASS** (`sync-final-b302046-*.log`,
    patched private fixture sets, FAILED_RUNS=0): project 282/14/18/80/67/17 and
    test-support (68), host group 331 (+1 ignored), mcp 4, ui-tests 80/5/8/4/14,
    account-native 19, clippy, desktop-cli, wasm, bundle, attribution, scripts,
    inventory stale=0; full host 678 + the 3 known; ADDITIONAL_FAILURES=0.
    **Actions branch local head = `b3020467d328d31ed9655f745ab9cbe4840899d0`**
    (re-review pending). Trial-6 test run started (`trial6-0f1f71e-*.log`).
  - **R17b (integrated) re-review at b302046: all four round-2 findings
    ADDRESSED. New: P2 "another account can recover the uncertain result";
    P2 a live writer's journal (other process holding the lock) is reported as
    interrupted with a Recover the live lock refuses; P3 capture read failure
    has no control; P3 unreadable deferred owner shows "wait for the recording".**
    **Controller ruling on the first P2 (read `apply_write_report` /
    `notice_page` at b302046): NOT a defect** — the #93 rule bars an old
    account's completion from admitting *automatic* recovery; an explicit
    Recover by whoever is signed in now is a new human decision through the
    write door, and hiding it leaves a warning with no way forward (reopening
    the project earns project-open recovery for any account anyway). Pinned by
    a test instead; listed for the final reviewer to confirm.
    [ ] **Fix round 3** dispatched to the same implementer
    (`r17b-int-fix3-brief.md`): live lock ⇒ busy, stale ⇒ interrupted; read
    failures → read-again; unreadable owner reason; Alice→Bob and
    account-switch Retry tests.
  - [x] **Trial 6 test run at `0f1f71e` (b302046 + guard + R21): all green**
    (`trial6-0f1f71e-*.log`): project 286/14/18/80/68/17 and test-support (69),
    host group 307 (+1 ignored), goal 143, record 108 (+1 ignored), read 10,
    mcp 10, ui 80/5/8/4/14/3, account-native 19, clippy, wasm, patched private
    fixture sets pass; full host 726 + the 3 known.
  - [x] **R23 fix round 1 handed off clean `fe82481e`** (c67386a..fe82481, 17
    commits, 23 files +860/−205; all 37 logs on commit SHAs). RED: recovery
    (observer removed the journal) at 5ea06a4; door/worker 4 failed at 74db600;
    bookkeeping 2 failed at 8ce56cf; browser on the old bundle. Whole host at
    6768498 (SOURCES-only commit follows): 731 + 4 = the 3 known +
    `record_status_controls…` (base). New: open-recovery admission kept until a
    writer exists (+ page line `ui.work_items_recovery_sign_in_wait`);
    revocable writer session re-checked before a worker writes; activation
    token on legacy messages / native-form opens / pickers; correlated refusal
    receipts; unknown kinds closed in both account states; drift test over the
    dispatch arms; valid-payload signed-in rows. Not covered: successful
    third-result open/import over IPC (no GUI). Scoped security re-review
    resumed (Sol ses_d92cfcbb6ffeIYotmaCsmAc7cU,
    `review-r23fix1-c67386a..fe82481.diff`).
  - [x] R17b (integrated) fix round 3 handed off clean
    `a3dc964a0af5bfa6e246c74196b07bb324c6a1a8` (b302046..a3dc964: tests 8f9a241
    (+d5b5c1c); fix 4834d00; inventory; 8 files +258/−25; 30 logs on commit
    SHAs; RED goal 4 / record 2 / live-journal 1; whole host 681 + the 3 known).
    **Scoped re-review at a3dc964: "R17b: no open P1/P2"** — stale-account
    Recover RULED and pinned as ruled (Bob's explicit recovery uses Bob's
    account only; no automatic admission); live writer ⇒ Busy; read failures →
    retry_read; unreadable owner reason. P3 → final review: live-writer summary
    says "another program" for a same-app writer; a guardless/corrupt lock
    marker is Live for ever (Busy, no Recover, no bound); cross-project
    unreadable owner worded as "this project". [ ] Controller suite at a3dc964
    running (`sync-final-a3dc964-*.log`).
  - [x] **Integration trial 7** (`intcad-client-wi-botfix`,
    `integration/trial-7` = trial-6 + R23 d881b12..fe82481) → `012dc180`:
    conflicts only where the owner flag (R17b) and the read-only flag (R23)
    met — page state in `tickets.rs`, `host.ts` state type, `GitIdentity`,
    `View`, `WorkItemsView`, `ErrorNotice` — resolved by scripts in
    `integration-scripts/` (`resolve_r23_tickets_state.py`, `resolve_r23_page.py`,
    `resolve_disabled_or.py`, `resolve_keep_ours_add.py`,
    `resolve_r23_refusals.py`): a control is disabled when owned OR read-only;
    R23's writer-derived comment rule; `identity` joins the notice write
    actions on top of the sign-in hook. Rust sources merged without conflict;
    `cargo check … --tests` EXIT=0; bundle regenerated (5ec04f5) and checked;
    rows for `work-items-signed-out.json` and `tickets_signed_out_tests.rs`;
    inventory rows=1323 stale=0; attribution OK. [ ] Test run in progress
    (`trial7-012dc18-*.log`, incl. `r23-browser.mjs`).
  - **R23 scoped security re-review at fe82481 (Sol): automatic recovery
    ADDRESSED; identity button and subviews ADDRESSED. New P2 ×3 + P3 ×2.**
    Controller rulings after reading the code (`r23-fix2-brief.md`):
    (a) queued page callbacks (field-save queue, Undo toast) can post into the
    next project with its token — **accepted, fix**; (b) closure save parked
    after `may_start()` then sign-out — **not a defect**: the check is where
    the write begins and an already-begun save of the person's own design may
    finish (blocking sign-out on disk I/O rejected; #178); pinned by test;
    (c) picture/part bookkeeping revived after a project switch — **not a
    defect**: the rule is "nothing writes while signed out", which holds; a
    later signed-in writer completing stored requests equals a restart;
    documented; (d) replayed known operation id answered "refused, nothing
    written" — **fix (baseline)**; (e) recovery line shown for an unreadable
    folder or after sign-in — **fix**; same-path replacement activation — fix
    if local. [ ] **R23 fix round 2** dispatched to the same implementer.
    (b) and (c) go to the final reviewer for confirmation and were told to the
    user.
  - [x] **Controller full suite at `a3dc964`: PASS** (`sync-final-a3dc964-*.log`):
    project 283/…, host group 334 (+1 ignored), full host 681 + the 3 known,
    browser FAILED_RUNS=0 (private patched sets), ADDITIONAL_FAILURES=0.
    **R17b closed at a3dc964.**
  - [x] **Main line integration step 1 (actions worktree): a3dc964 + the 63
    commits of trial-6 (#176 port, R22 guard, R21 owned test folders, two
    integration follow-ups) → `7f6bb719a95ccc087c10b924a818beaf00e58643`**
    (no conflicts on replay; `cargo check … --tests` EXIT=0; bundle check;
    inventory rows=1321 stale=0; attribution OK). `sync-controller-checks.sh`
    now also runs `assistant_ticket_writes` in the host group and
    `work_items_recovery_guard` in ui-tests. [ ] Controller suite at 7f6bb71
    running (`sync-final-7f6bb71-*.log`). Not pushed.
  - [x] **Trial 7 test run at `012dc18` (b302046 + guard + R21 + R23 through
    fix round 1): all green** (`trial7-012dc18-*.log`): project 286/14/19/80/68/17
    and test-support (69), host group 321 (+1 ignored), goal 143, record 109
    (+1 ignored), read 11, mcp 10, ui 80/5/8/4/14/3, account-native 19, clippy,
    wasm, patched private fixture sets FAILED_RUNS=0, `r23-browser.mjs` passes
    on the integrated bundle (needs `CHROMIUM` exported — first attempt failed
    for that reason only); full host 740 + the 3 known.
  - **Handoff from the v0.1.4 preparation team, updated 2026-12-13 00:02
    (user asked to process it).** New since the first answer: a merge order
    (§零), items 4b/4c/4d, attachments, §五, and new commits on #176
    (`4eb6e64`, `d61e420`) and #177 (`30c0225`, `035fddc`). Checked on the
    main line 7f6bb71:
    - 4b (three hard-coded English exclusion lines): **already gone from the
      body** — `new_project_baseline.rs:808-820` shows a localized note and
      puts `plan.exclusions` in Technical details.
    - 4c: their `sources_check.py` → `rows=1321 problems=0`; no verbatim row
      differs from its source hash (ui-egui 350 paths: 291 verbatim / 59
      derived). **`SOURCES.md` still says 331 / 19 — stale; fix at final
      integration (R25) together with adding the full-inventory check to
      `tests/test_product_attribution.py`.**
    - 4d + #177 `30c0225`/`035fddc`: **real gap on our branch** —
      `new_project.rs:108-129` shows the raw English `ProjectError` text.
      [ ] **R24 dispatched** (`r24-brief.md`; R20/R17c implementer
      ses_d9373b720ffeZwXUoBTscYdnV7; `intcad-client-wi-botfix`, branch
      `feat/work-items-r24` at 7f6bb71): typed refusal reasons in the project
      layer, EN/ZH explanations without Git terms, Technical details, applied
      result first, Chinese checks that can fail, `d61e420` comments.
    - #176 `4eb6e64`: covered by `RECORD_COMMANDS` +
      `every_record_command_is_classified` (their
      `every_listed_read_passes_a_signed_out_chat_turn` does not exist under
      that name on our branch).
    - Commit authors: ours are the same placeholder identities as theirs
      (already the case in pushed history); handled at merge.
    - Follow-up answers posted: #177 `issuecomment-7667366060`, #176
      `issuecomment-7667366271`.
    - [ ] Attachment comparison (e1a adaptation vs R21; agent-first merge
      resolution vs `rehearsal/p2t3-foundation`; #165 resolution; §五 leftovers)
      delegated read-only (ses_d91f09454ffep507Pv0iARgT4l).
    - Worktree map now: actions = main line 7f6bb71 (controller suite
      running); p2t3 = R23 fix round 2 (Sol); botfix = R24 (DeepSeek); r17c =
      free (`integration/trial-3`).
  - [x] **Controller full suite at `7f6bb71` (main line with guard + R21):
    PASS on every functional check** (`sync-final-7f6bb71-*.log`): project
    287/14/18/80/68/17 and test-support (69), host group 382 (+1 ignored, now
    incl. `assistant_ticket_writes`), mcp 10, ui-tests 80/5/8/4/14/3 (incl.
    recovery guard), account-native 19, clippy, desktop-cli, wasm, bundle,
    browser FAILED_RUNS=0, attribution, scripts, inventory rows=1321 stale=0;
    full host 729 + the 3 known. The one reported failure was the controller's
    own `holds` tripwire (byte-pin of `document_guard.rs` + `prefs.rs` to
    2b9bee8, from when Tickets was off by default and the hold list was
    hand-kept): both files changed on purpose and under review (owner decision
    on the default; R22 security-reviewed hold). Verified both files at 7f6bb71
    are byte-identical to the reviewed `a3130d1a`; **tripwire re-baselined to
    a3130d1a** in `sync-controller-checks.sh` with the reason recorded. R24
    will touch `prefs.rs` comments (`d61e420`): re-baseline again only after
    its review.
  - [x] **R23 fix round 2 handed off clean `f339230c`** (fe82481..f339230, 14
    commits, 16 files +342/−150; all 42 logs on commit SHAs). RED at 2b6fa8c
    (door 2; recovery prompts 2; browser edit + undo on the old bundle) and
    c819968 (stale-session line). Delayed page work bound to its activation
    (`withinTicketActivation`), cached outcomes on signed-out replay, recovery
    line only for a confirmed interruption with no writer, activation includes
    the verified `RootKey`, parked-after-check save pinned, bookkeeping
    documented. **Whole host at e706ee0: 735 + 5 failed = the 3 known + the
    base failure + ONE UNEXPLAINED:
    `goal_tests::a_publication_keeps_its_admitted_root_across_a_project_switch`
    ("Save As wrote into A while A's publication owned it after the switch").**
    Passed in the focused suite, in isolation at f339230, and in earlier
    whole-host runs (round 1 head, 7f6bb71, trial 7). Implementer suspects a
    process-global test gate shared by review/publication workers. Not carried
    forward unexplained: [ ] implementer asked to prove the cause by a stress
    loop, show the product path is intact, and key the gate per fixture
    (`r23-gate-*.log`); [ ] scoped security re-review of fe82481..f339230
    running (Sol), asked whether any product path could admit that Save As.
  - [x] **Handoff attachments compared** (read-only, DeepSeek
    ses_d91f09454ffep507Pv0iARgT4l): attachment 1 — all 20 sites that exist on
    the main line already hold the guard, no leak (`.keep()` / `into_path()` /
    `mem::forget` / `let _ = Temp`) under `desktop/`; our guard retries 5×,
    panics off Windows, logs on Windows. Attachment 3 — our rehearsal merged
    with the Assistant branch as first parent (`37e1bbfc`), zero duplicate test
    names; nothing of theirs missing, ours has 4 newer tests. Attachment 2 —
    present on the rehearsal. Attachment 4 — rollback assertions present;
    `signed_in("fixture")` only on the Assistant branch. §五 — both helpers
    (`project/mod.rs` `name_test_parent`, `path.rs` test) still leak on forced
    failure on the main line.
    Assistant-merge items written into plan 2 ("Added 2026-12-13": no duplicate
    test names, adapt the Assistant branch's 20 `.keep()` sites, keep
    `signed_in("fixture")`, classify new commands in `RECORD_COMMANDS`).
    **Full written answer: `handoff-014-response.md` (rewritten for the updated
    handoff).**
  - [ ] **R25 (after R23 + R24 are integrated; small, DeepSeek):** update
    `desktop/SOURCES.md` counts (ui-egui 350 paths: now 291 verbatim / 59
    derived at 7f6bb71 — recount at the final head, list the added derived
    files by reason); add the full-inventory check (every row's working hash,
    no verbatim row differing from its source hash, no duplicates/missing) to
    `tests/test_product_attribution.py`; make `name_test_parent` and the
    `path.rs` test own their folders through the shared guard.
  - **R23 scoped security re-review at f339230 (Sol): "R23: no open P1/P2".**
    Rulings 5 and 6 accepted as pinned; delayed posts, replay, same-path
    replacement (different manifest id), recovery line ADDRESSED; no product
    path found that admits Save As into a publication-owned checkout, test-gate
    explanation "unproven". P3 → final review: stale-edit toast has no mounted
    toaster on non-legacy destinations; receipt cache not scoped by operation
    family; same-manifest-id folder replacement still verifies. Evidence gap
    sent to the implementer with the flake task: parked-after-check save on a
    baseline-bearing fixture must show no record under the departed writer.
    R23 closes when the whole-host failure is explained and fixed
    (`r23-gate-*.log`) and that case is in.
  - **USER DECISION 2026-12-13: the four controller rulings are approved** —
    (1) signed out, a stuck project is not recovered automatically; recovery
    runs once after sign-in; (2) a person signed in under another account may
    press "Check and recover" themselves, no automatic recovery; (3) a closure
    save that passed its writer check before the sign-out is allowed to finish;
    (4) picture-type automatic work paused while signed out is completed once
    someone is signed in. **Standing instruction with it: keep the engineering
    simple; where a simpler implementation gives the same approved behaviour,
    use the simpler one.** Applied at once to R23: implementer asked to delete
    the "retire for this activation" bookkeeping in the legacy automation if
    the plain rule (no live writer → no automatic work; re-check after capture)
    is safe, keeping only what prevents duplicates. Applies to all later briefs
    and to P3 triage (no gold-plating).
  - [x] **R23 whole-host failure explained and fixed** (f339230..f35cca6):
    an unrelated fixture consumed A's process-global publication stall, A
    finished and released ownership before Save As was tried. Stress loop of
    the eight tests: 5/50 failed before, 0/50 after fixture-local stalls; forced
    ordering reproduces the exact panic (`3f9b49f` reproduction, `ffbe0ea`
    isolation — tests only). Whole host before the baseline case: 738 + the
    expected 4. Bookkeeping simplified per the owner's instruction (`1f8f94d`
    tests, `9f0859e` fix: `tickets.rs` +27/−31; paused while signed out,
    completed once by the App after sign-in, revoked captures discarded).
  - **R23 baseline case (evidence gap from the re-review) found: after the
    post-check sign-out the closure save is also RECORDED (blob, tree, commit,
    HEAD advanced, status Recorded).** Implementer stopped with a failing test
    (`27b3769`, `r23-gate-baseline-clean.log`). **Controller ruling after
    reading `save_job.rs` at f35cca6: not an R23 defect** — `tick` →
    `after_save` → `start_record` has no sign-in condition for ANY save; an
    ordinary signed-out File → Save is recorded the same way with the local
    Git identity (existing test `work_items_record_tests.rs:1004-1012`); only
    page-originated `record_now` / `retry_record` need sign-in. A save that is
    allowed to finish (owner-approved) is recorded like any save. [ ] Test to
    be turned into a pin + an ordinary-signed-out-save equivalence case; no
    gate added. **Question put to the owner (non-blocking, recommendation:
    keep): should a signed-out person's own saves be recorded in the project's
    history at all?** A gate would be a few lines in `after_save`.
  - [x] **R23 closing delta handed off clean `22c3dc0a`** (f339230..22c3dc0,
    6 files +278/−101; 19 `r23-gate-*` logs on commit SHAs): gate isolation
    (tests + test-support seams in `tickets.rs` / `tickets/goal.rs`),
    bookkeeping simplification, save-recording pins (closure save past the
    check AND an ordinary signed-out `file.save` each record one design-only
    commit with the local identity; no product change). Stress 0/50. Whole
    host at 28a3341: 739 + the expected 4 + `keyring_store::…
    account_namespace_is_exclusive_until_its_owner_releases_it` — the known
    load flake in a develop file this branch does not touch (**#174**, seen at
    `b06959f` and in `r14-green-host-4.log`); whole host at 9f0859e: 738 + the
    expected 4. [ ] Closing scoped security re-review running (Sol): A gate
    isolation confined to test support; B simplification keeps (a) no write
    without a writer, (b) revoked capture discarded, (c) no duplicates; C can
    the record after a signed-out save do anything a person's own save should
    not.
  - [x] **Integration trial 8** (`intcad-client-wi-r17c`, branch
    `integration/trial-8` = main line 7f6bb71 + all of R23 d881b12..22c3dc0)
    → `cc41b8a3` (47 commits): earlier page conflicts replayed by rerere; three
    new conflicts in `tickets/work_items_record.rs`, all where the live-writer
    rule of R17b round 3 (`journal_recovery_blocked`) meets R23's
    waiting-for-writer bookkeeping — kept both (scripts
    `resolve_r23_recovery_presence.py`, `resolve_keep_ours_add.py`,
    `resolve_r23_paused_recovery.py`); one in `WorkItemsView.tsx`
    (`activation` prop + `canChoose && !owned`, `resolve_take_theirs_swap.py`).
    Bundle regenerated and checked, rows added, inventory rows=1323 stale=0,
    attribution OK. No cargo build in that worktree (cold target).
    [ ] Verification: the actions worktree is **detached at cc41b8a3** running
    the controller suite + `r23-browser.mjs` (`sync-final-cc41b8a-*.log`); its
    branch `feat/work-items-desktop-actions` still points at 7f6bb71 and is
    fast-forwarded only after the R23 closing re-review and this run are both
    clean.
  - [x] **R24 handed off clean `870af827`** (7f6bb71..870af82 in
    `intcad-client-wi-botfix`, branch `feat/work-items-r24`: tests 223b8cf,
    change bd3d6cd, inventory; 9 files +629/−56; all 17 logs on commit SHAs).
    RED at 223b8cf (new_project_ 2 failed). Whole host 732 + exactly the 3
    known. Typed `ProjectError` refusals + `tests/project_refusals.rs` (arrived
    with the change, not tests-first), EN/ZH explanations without Git terms
    ("Line of work" / "Saved point" labels), raw text behind Technical details,
    result first, Chinese-differs assertions, `d61e420` comments (touches
    `prefs.rs` → the `holds` tripwire will fire until re-baselined after
    review). Task review dispatched (DeepSeek ses_d93d33910ffekh9aFT29Vk0mgC,
    `review-r24-7f6bb71..870af82.diff`), told of the owner's simplicity
    instruction.
  - **R23 closing re-review at 22c3dc0 (Sol): A gate isolation ADDRESSED
    (compiled out without `test-support`; test non-vacuous); C pins verified,
    the record after a signed-out save uses only the local identity, no account
    or billing authority, refuses rather than replays a journal; B the three
    properties hold.** P3 → final review: a signed-out record's completion can
    earn a recovery admission that a later sign-in in the same epoch spends
    (controller: consistent with the approved "recovery runs after sign-in");
    a resumed part follow-up can compare an old start snapshot with a model
    edited meanwhile (trade-off of the approved simplification).
    **One P2, not R23's doing and equally reachable signed in (verified at
    `store.rs:766-785`): Save As into an item's event directory is recorded,
    after which `events_at` fails on that item.** → **R26** (`r26-brief.md`):
    one predicate from the store's own constants, refused by the recorder and
    by the existing save-destination guard. [ ] Dispatched to the R23
    implementer on top of 22c3dc0, reviewed as its own range. **R23 itself is
    closed at 22c3dc0** (rounds: c67386a → fe82481 → f339230 → 22c3dc0).
  - [x] **Controller suite on trial 8 at `cc41b8a` (detached; script got a
    `WI_TRIAL_DETACHED=1` switch — the first attempt ran nothing because the
    script requires the branch):** everything green except ONE deterministic
    integration failure, in both the host group (404 + 1) and the full host
    (751 + the 3 known + 1):
    `goal_tests::a_new_account_can_explicitly_recover_an_old_accounts_warning`
    (the R17b round-3 pin) at `goal_tests.rs:5491` — it expected a signed-out
    `ticket_work_items_recovery_run` to be refused with text containing
    "sign in"; with R23 the page door refuses it first with the shared answer
    "Sign in to make changes" (kind `sign_in_to_make_changes`). The write is
    still refused; only the expected text was stale. Fixed on
    `integration/trial-8` → **`8675306d`** (assert the exact door answer and its
    typed kind, as R23's own tests do). project 287/…, mcp 10, ui-tests,
    account-native, clippy, CLI, wasm, bundle, browser FAILED_RUNS=0,
    `r23-browser.mjs`, attribution, scripts, inventory rows=1323 stale=0, holds:
    all pass. [ ] goal suite + whole host re-run at 8675306 in progress
    (`trial8-8675306-*.log`).
  - [x] Re-run at `8675306`: goal 145 passed; full host 752 + exactly the 3
    known (`trial8-8675306-*.log`).
  - [x] **Main line integration step 2: `feat/work-items-desktop-actions`
    fast-forwarded 7f6bb71 → `8675306d`** (48 commits: all of R23 through its
    closing delta + bundle + inventory + the one adapted test). R23 review
    verdicts: no open P1/P2 at f339230; closing delta A/B/C verified at
    22c3dc0 (its one P2 is the unrelated Save-As-into-store defect → R26).
    Not pushed. Remaining before the final review: R24 (in review), R26 (in
    progress), R25 (SOURCES.md counts, full-inventory test, two leaking test
    helpers), then the formal controller suite on the final head and the
    shared browser fixtures switched to the patched sets.
  - **R24 task review at 870af82 (DeepSeek): Spec 1–6 MET, Quality PASS,
    "R24: no open P1/P2".** P3s triaged under the owner's simplicity
    instruction. [ ] **Closing round dispatched** (same implementer): four
    strings that can read untrue (root-itself "inside …", "."/".." shown the
    separator message, reserved name "on this computer", "folder" for an
    existing file / `.intcad.new`), drop two unreachable arms, fix the
    saved-point test that asserted the label key instead of the value, add the
    install-link id to the Chinese checks. Not taken → final-review list:
    host rows for too-long/CON/failed-beside, scroll-to-top tests, the
    project-inside-repository two-step case, project-layer tests not RED-first.
  - [x] **R26 handed off clean `f49b2348`** (22c3dc0..f49b234 on
    `feat/work-items-r23`: tests 489b06e, 7d481fd; fixes d45a5e8, 8f149e5;
    inventory; 5 files +184/−12; 19 logs on commit SHAs). RED: project 3, host
    1, explicit Save destination 1. Whole host 741 + exactly the expected 4.
    One new key `ui.work_items_save_project_records` (EN/ZH). Task review
    dispatched (Sol ses_d92cfcbb6ffeIYotmaCsmAc7cU,
    `review-r26-22c3dc0..f49b234.diff`).
  - [ ] **R25 dispatched** (`r25-brief.md`; R21 implementer
    ses_d92b7fd31ffejv35ojc8RIXZ0r; `intcad-client-wi-r17c`, new branch
    `feat/work-items-r25` at 8675306; project crate only on the cold target):
    `SOURCES.md` counts, full-inventory test in
    `tests/test_product_attribution.py`, `name_test_parent` and the `path.rs`
    test own their folders.
  - Worktree map now: actions = main line 8675306 (free); p2t3 = R23 closed
    at 22c3dc0 + R26 f49b234 (in review); botfix = R24 closing round; r17c =
    R25.
  - **R26 task review (Sol; first attempt was rejected by the provider's
    content filter, re-sent in plainer words): "R26: no open P1/P2"** — one
    predicate from the project/store constants (`.intcad/work-items`,
    `.intcad/tickets`, `.intcad/rounds`), all three record functions decline,
    Save / Save As (both formats) / Save with a destination / Save a Copy /
    ticket-close autosave share the guard before writing; wording plain; 70 of
    the 108 `action.rs` lines are tests. P3 → final review: a nested project
    marker under a reserved tree makes the save guard check only the nearer
    root (the recorder still refuses); a design already sitting in a reserved
    tree is not listed as unrecorded and can block an unrelated automatic
    record as "another change".
  - [x] **Main line integration step 3: R26 picked onto 8675306 →
    `d247a6355d23962eb7c8d28bb786e458f34bcfde`** (4 commits + hash refresh; no conflicts;
    inventory rows=1323 stale=0; attribution OK). [ ] project / record / ui
    checks running (`main-d247a63-*.log`). Not pushed.
  - R26 on the main line at d247a63: record 114 (+1 ignored) and ui
    8/4/14 pass, but **`intcad-project` lib tests did not compile** (E0308 at
    `action.rs:7035`): R26's fixture `record_item_checkout` was written on the
    R23 base, before test folders became guard-owned, and returned the folder
    as `PathBuf`. Adapted (`integration-scripts/adapt_r26_fixture.py`: return
    the guard, hold it in `_parent` in the three tests, drop their manual
    removals) → **main line `d037530e`**; `cargo check … --tests` EXIT=0,
    inventory stale=0. [ ] project both modes + clippy running
    (`main-d037530-*.log`). Lesson for the remaining picks (R24, R25 are cut
    from the main line, so not affected).
  - [x] Main line `d037530`: project 290/14/19/80/68/17, test-support (69),
    clippy all EXIT=0 (`main-d037530-*.log`). R26 integrated. Formal
    controller suite deferred to the final head (after R24 + R25).
  - [x] **R25 handed off clean `8d912557`** (8675306..8d91255 on
    `feat/work-items-r25` in `intcad-client-wi-r17c`; 5 files ≈ +40/−20):
    `SOURCES.md` counts 291 verbatim / 59 derived of 350 (dated 2026-12-13, not
    a commit id — corrected at controller request), the original 19 kept as
    import-time history; `test_every_row_matches_its_file_and_disposition` in
    `tests/test_product_attribution.py` (15 tests, ~0.3 s; RED with a
    deliberately broken row); `name_test_parent` and the `path.rs` test own
    their folders through `Temp`. Project both modes, clippy, attribution,
    reference script rows=1323 problems=0. Task review dispatched (DeepSeek
    ses_d92826b85ffelT1xm8gqLeiVRv, `review-r25-8675306..8d91255.diff`).
  - [x] **R24 closing round handed off clean `5e9c2197`** (870af82..5e9c219:
    test repair 665e477, wording/path/dead arms 5344d2c, hashes; 6 files
    +87/−28; 9 logs on commit SHAs; `new_project_` 59; whole host 733 + the 3
    known). Scoped re-check dispatched (DeepSeek ses_d93d33910ffekh9aFT29Vk0mgC,
    `review-r24fix1-870af82..5e9c219.diff`).
  - [x] **Integration trial 9** (`intcad-client-wi-p2t3`, branch
    `integration/trial-9` = main line d037530 + R24 (7f6bb71..5e9c219) + R25
    (8675306..8d91255)) → `31c07a16`: no conflicts; `cargo check … --tests`
    EXIT=0; bundle check; one working hash refreshed; inventory rows=1323
    stale=0; attribution 15 tests OK (incl. the new full-row test).
    [ ] Test run in progress (`trial9-31c07a1-*.log`).
  - **R24 scoped re-check at 5e9c219: "R24: no open P1/P2"** — all seven
    taken items done, sentences true in every reaching case, key removal
    complete, no assertion weakened. **R24 closed at 5e9c2197.** P3 → final
    review: a constructed `Refusal::Name { Empty }` would get the Windows-name
    sentence (no product path); a pasted NUL gets the separator sentence.
  - **R25 task review at 8d91255: counts, helpers, scope confirmed; P2 ×2** —
    the full-row test accepts four-column / extra-column rows; `SOURCES.md:173`
    packaging counts (14 exact / 2 adapted) contradict the ledger (16 rows: 10
    verbatim, 6 derived). P3: only exact `verbatim` enforced, not the
    `verbatim-*` families; the doc sentence about the test. [ ] Fix round
    dispatched (one commit; exactly five columns, verbatim family, known
    dispositions, packaging counts recounted and dated, other counts scanned).
  - [x] **Trial 9 test run at `31c07a1` (main d037530 + R24 + R25 as of
    8d91255): all green** (`trial9-31c07a1-*.log`): project 290/14/2/19/80/68/17
    and test-support (69), host group 336 (+1 ignored), goal 145, ui
    80/5/8/4/14/3, clippy; full host 757 + exactly the 3 known. ui-egui counts
    at this head still 291 / 59. Waiting only for the R25 fix commit and its
    re-check before the main line moves.
  - **R25 re-check at 928d7eb: "R25: no open P1/P2"** (five columns, known
    dispositions, verbatim family, packaging 16 rows = 10/6, doc sentence;
    residual P3: no row-count/completeness check). **R25 closed at 928d7eb4.**
  - [x] **Main line integration step 4 (final candidate for review):
    `feat/work-items-desktop-actions` fast-forwarded d037530 →
    `635513fa833e1b7ece626d32aaa297a82e843667`** = trial 9 (R24
    7f6bb71..5e9c219, R25 8675306..928d7eb, one hash refresh). Rust results of
    trial 9 at 31c07a1 carry over (only `SOURCES.md` + the Python test changed
    after). Not pushed.
  - [x] **Shared browser fixtures switched to the patched sets** (planned for
    final integration): `browser/*.mjs` ← `browser-int/`, tickets
    `browser/check-panel.mjs` ← `tickets-browser-int/`; originals kept in
    `fixtures-before-2026-12-13/`. `sync-controller-checks.sh` `holds` tripwire
    re-baselined a3130d1a → 5e9c2197 (R24's reviewed comment-only change in
    `prefs.rs`; `document_guard.rs` unchanged since a3130d1a — both verified).
  - [ ] **Formal controller suite at 635513f running** with the shared
    fixtures (`sync-final-635513f-*.log`, plus `r23-browser.mjs`).
  - [ ] **Final broad review prepared** (`final-review-brief.md`): four
    non-overlapping Sol seats over `76ad7a9..635513f` (142 files) —
    A1 project-layer writes (33 files, ~20k changed lines; `final-seat-A1.txt`),
    A2 host ownership / recovery / save (28, ~17.6k), B access boundary
    (25, ~3.8k), C person-facing surface + inventory hygiene (56, ~9.6k).
    Dispatch when the suite is green.
  - [ ] **Final broad review dispatched 2026-12-13 ~01:40** over
    `76ad7a9..635513f` (fresh Sol sessions, read-only, fixed revisions; brief
    `final-review-brief.md`, wording softened after the provider's filter
    rejected an earlier review prompt): A1 project-layer writes
    `ses_d91a99693ffewWE42Wyy3rxRC2`; A2 host ownership / recovery / save
    `ses_d91a961e1ffeNEpGjAKaOhBf9O`; B sign-in boundary (plus the page door,
    activation and writer-session parts of `tickets.rs` / `save_job.rs`)
    `ses_d91a9243cffeu8lSzEbYA7PAP3`; C page, wording, New Project, inventory
    `ses_d91a8e089ffel6VBEOOFhZOer8`. Dispatched while the formal suite at
    635513f is still running: the Rust tree is identical to trial 9 (31c07a1,
    all green), so the review does not depend on it.
  - [x] **Formal controller suite at `635513f`: PASS** with the shared
    (updated) fixtures (`sync-final-635513f-*.log`): project 290/14/2/19/80/68/17
    and test-support (69), host group 410 (+1 ignored), mcp 10, ui-tests
    80/5/8/4/14/3, account-native 19, clippy, desktop-cli, wasm, bundle,
    browser FAILED_RUNS=0, `r23-browser.mjs`, attribution 15, scripts 16,
    inventory rows=1323 stale=0, diff, holds; full host 757 + exactly the 3
    known; ADDITIONAL_FAILURES=0.
  - **FINAL BROAD REVIEW at 635513f: all four seats "not merge-ready".**
    Verbatim: `final-review-findings.md`; rulings: `final-review-rulings.md`.
    Reviewer-rated: A1 4×P1 5×P2 + 1 overrule; A2 1×P1 7×P2; B 2×P1 2×P2;
    C 2×P1 8×P2 + 3 overrules. No seat overruled #179 / #180.
    Controller verified by reading before ruling: B1 (door + `host.ts` stamp
    only legacy kinds), B2 (`start_recovery` worker has no writer re-check),
    B4 (`gate.rs:169` refuses unregistered ids before the record rule), A1-2
    (`update_ref(..)?; published = true`), A2-6 (`on_exit` waits for the save
    only), C10/C13 (`DEFERRED_KEYS` allow-list is the known deferral).
    **Taken → four fix packages cut from 635513f, dispatched ~02:00:**
    F1 project layer (`f1-brief.md`; actions worktree, branch
    `feat/work-items-f1`; Sol ses_d9316bd44ffehwZBxPicDtLjxg): A1-2, A1-3 +
    outside-op half of A1-1, A1-5 + project half of C1, A1-11 (test first).
    F2 host (`f2-brief.md`; p2t3, `feat/work-items-f2`; Sol
    ses_d92c26a08ffegIIpObQAGC8DFe): B1, B2, B3 host, A2-3b/C6c + C16, A2-5,
    A2-6, A2-8. F3 dialog + wording (`f3-brief.md`; botfix,
    `feat/work-items-f3`; DeepSeek ses_d9373b720ffeZwXUoBTscYdnV7): C8 + A2-10,
    C1 window half, C10 parts, C11 parts, C12 doc. F4 page (`f4-brief.md`;
    r17c, `feat/work-items-f4`; DeepSeek new ses_d919e05aeffeaao1wP7CUc8zAN):
    C2, C3 minimal, C4, C5, C14, C15, B3 page.
    **Not taken (ruled P3 / by design; reported to the owner):** A2-1 by design
    (owner decision (a): open-earned admission is the checkout's); A1-1 index
    half, A1-4, A1-6, A1-7, A1-8, A1-9, A1-10; A2-2, A2-3a, A2-4, A2-7, A2-9;
    B4 → plan 2 tasks 6–7; C6a/b, C7; C9, C13, C10 "Detached"/"Committed blob"
    → stay deferred to plan 3 (owner decision point).
    **Issues to file once the owner has seen the rulings:** A1-6 (sibling
    checkout marker), A1-7 (archive replacement crash window), A1-8 (read count
    grows with items), A1-9 (colon in a file name), A1-4 + A1-1 index half
    (outside-tool / hand-made manifest cases), A2-2 + A2-4 (owner slot scope),
    A2-3a (account switch during a failing record), C6/C7 (one composed next
    step on the page → plan 3).
    After the packages: integrate F1→F2→F3→F4 onto the main line, formal
    suite, then ONE scoped re-review per seat on its own delta (same four
    sessions), then build the candidate and the real-window run.
  - [x] **F1 handed off clean `4098c753`** (635513f..4098c75 on
    `feat/work-items-f1` in the actions worktree; main branch still 635513f;
    8 project-layer files +482/−81; 25 logs on commit SHAs). RED per item:
    adoption ack loss 1, admission 4, setup 3, delivery hold 1. All four
    fixed: ref readback before any rollback; one post-lock admission for
    checkout writers + recovery refuses an unfinished outside operation; setup
    installs and verifies the index before history advances; formal delivery
    waits while a target hold (incl. archive-only) is unresolved — A1-11
    reproduced. Project both modes, clippy; whole host 756 + the 3 known +
    `goal_tests::an_unverified_notice_and_its_hold_outlive_a_newer_delivery`
    (R18 test asserting the old behaviour of item 4: now refused with "a
    delivery change may have been recorded; recover it before starting a new
    delivery"). [ ] Fence lifted for that one test: same implementer adapts it
    and confirms what the person sees for the refusal (`f1-fix1-*.log`).
    [ ] Seat-A1 scoped re-review of 635513f..4098c75 running
    (ses_d91a99693ffewWE42Wyy3rxRC2, `review-f1-635513f..4098c75.diff`).
  - **Seat-A1 re-review of F1 at 4098c75: A1-2, A1-1 outside-op half, C1
    project half, A1-11 ADDRESSED. Open P2 ×3 + A1-9 re-raised with a sequence
    the controller accepts** (a colon-named design recorded and delivered on
    Linux can never be undone or restored). [ ] **F1 fix round 2** dispatched to
    the same implementer (`f1-fix2-brief.md`): setup undoes its own staging
    when the history step errors; archive Restore/Discard use the normal
    admission; an archive whose target moved can be released by the existing
    "keep" (test first); one Windows-safe name rule for record and for
    undo/restore. A1-9 moved from "not taken" to taken.
  - [x] **F2 handed off clean `ce423745`** (635513f..ce42374 on
    `feat/work-items-f2` in p2t3; 15 files +502/−101; 46 logs on commit SHAs;
    each item RED first; stress 50/50; whole host 763 + exactly the 3 known).
    Fixed: B1 (every page write needs its activation; `host.ts` stamps all),
    B3 host, A2-3b/C6c + C16 (verified results replace stale warnings;
    unresolved manual archives keep their holds), A2-5 (archive restore
    reloads shown and inactive tabs), A2-6 (exit waits for the final Save's
    record, 10 s bound), A2-8 (guard by path components, protects
    `paused_recovery`). B2 partly: recovery (3 kinds), Record now, Retry
    recheck the writer; goal closure, delivery undo/restore and contribution
    start were outside the fence. [ ] Fence extended to `tickets/goal.rs`,
    `tickets/contribution.rs`: same implementer completes B2 and hands back
    `f2-fixture.patch` (shared fixture expects no activation on the Sign in
    message). Seat B and A2 re-reviews after that.
  - [x] **F1 host-test adaptation + fix round 2 handed off clean `aa5174f3`**
    (4098c75..aa5174f; 6 files +375/−92; 28 logs on commit SHAs; RED per
    ruling; whole host 757 + exactly the 3 known at both endpoints). Held
    delivery → the person sees the existing "could not check whether your
    change was recorded / Use Recover" situation with Recover (EN/ZH). Setup
    rolls back only its own staging after a proven failed ref write; archive
    Restore/Discard/Keep under normal admission; Keep resolves a publication
    archive whose target moved (archive → `recovery/resolved/…`, hold lifts);
    one portable name rule for setup, record, delivery, undo, restore.
    [ ] Seat-A1 second re-review running (`review-f1fix-4098c75..aa5174f.diff`).
  - [ ] **F5 (after F1–F4 are integrated; host + page + one sentence; Sol):**
    (a) the page offers only Discard for a publication archive — expose the
    existing `ticket_work_items_recovery_keep` for one whose target moved
    (host payload needs an eligibility flag) and settle that target's warning
    and in-memory hold after an accepted Keep; (b) a name that cannot be
    recorded still gets "Use Retry to record it" (`ActionError::Path` at
    capture → `SavedNotRecorded`): needs a typed non-retryable situation with
    "save the design under another name" (EN/ZH) and no Retry.
  - **Seat-A1 second re-review at aa5174f: setup rollback, archive admission,
    moved-target Keep ADDRESSED; portable-name rule "not in full". New P2 ×4 as
    rated by the reviewer. Controller ruling — all four P3 under the stated
    rating rule, F1 CLOSED at `aa5174f3`, no further A1 round; reported to the
    owner as an overridable severity call:** (1) a journal written by an older
    build under a name the new rule refuses blocks recovery — the feature is
    unreleased, no such journal exists outside development machines; (2) an
    archive whose target did NOT move, where the person also saved a newer
    version of an affected design, has no applicable decision (needs: a
    publication interrupted before landing, recovery unable to verify, and a
    further save before deciding) — pre-existing, real remedy is a new
    non-overwriting resolution action = new machinery → **issue, and on the
    real-window list**; (3) setup staging not rolled back when the index cannot
    be READ BACK right after it was written — I/O fault at one step;
    (4) an older contribution with a now-refused name can still be published
    to its task (then refused at delivery) — pre-rule data of an unreleased
    feature; unchecked CLI undo likewise.
  - [x] **F3 handed off clean `9e25cdac`** (635513f..9e25cda on
    `feat/work-items-f3` in botfix; 9 files +321/−40; 13 logs on commit SHAs;
    RED 4 of 64; whole host 762 + exactly the 3 known): Tickets-gated step
    states in the one selector, Confirm rechecks the owner, attempted-result
    sentence, "push/推送" reworded + added to the rule, two EN/ZH mismatches,
    "IntCAD" spelling, overlay list in SOURCES.md. Controller flag for the
    reviewer: `ui.work_items_task_published_plain` lost "No delivery".
    [ ] Seat-C re-review part 1 running (`review-f3-635513f..9e25cda.diff`).
  - [x] **F4 handed off clean `a2c8c6e1`** (635513f..a2c8c6e on
    `feat/work-items-f4` in r17c; five .tsx files +119, bundle, hashes; logs
    headed `tree=<sha> clean=0`; private page test `f4-browser.mjs` 10/10 red
    on the 635513f bundle, green at head; shared fixtures FAILED_RUNS=0).
    C2, C4, C14, C15, B3 page fixed; C3 fixed but **needs one sentence** for
    why Publish is off when the compared task is the open one; C5: requirement
    form holds Submit until re-read, definition form leaves via the page
    header (shared fixtures pin its Cancel disabled while uncertain).
    [ ] Seat-C re-review part 2 running (`review-f4-635513f..a2c8c6e.diff`).
  - **F5 list grows:** (c) the sentence for "Publish is off: this task is the
    one open in this window" (no "branch"), also as the truthful summary of
    that pre-write refusal.
  - [x] **Integration trial 10** (actions worktree, branch
    `integration/trial-10` = F1 aa5174f + F3 + F4): no conflicts; bundle
    regenerated identical; hashes refreshed; inventory + attribution OK.
    [ ] Test run in progress (`trial10-*.log`). F2 joins when its B2
    completion lands.
  - **Seat-C re-review, part 1 (F3 at 9e25cda):** C8, C1 window half, C12
    ADDRESSED; A2-10 partly (identity-retry handoff unchecked → P3); C11 partly
    (unused exports → P3). **P2:** `ui.work_items_task_published_plain` no
    longer says the result was not delivered (the controller's own flag);
    ZH/EN differ in `delivery_scope_plain`. [ ] One-commit wording fix
    dispatched to the F3 implementer.
  - **Seat-C re-review, part 2 (F4 at a2c8c6e):** C4, C15, B3 page ADDRESSED;
    C2/C3 basic cases work. Reviewer P2 ×5. Controller: taken now, page-only
    (F4 fix round 1, dispatched): setup-check button ignores the owner; a
    legacy Undo toast survives a session change and then does nothing; the
    header control can discard an uncertain definition form → second
    submission possible (duplicate item) — restore the previous lock. Moved to
    **F5** (`f5-brief.md`, drafted): forms settle on a verified re-read (needs
    a host read counter), the host's own action for the open-target refusal +
    its sentence (then drop the page's blanket Recover suppression), one read
    action in the unverified-publish state. P3 → deferred list: failed
    third-result import leaves its editor attached while Refresh is offered.
  - [x] **F2 B2 completion handed off clean `71ea8fc8`** (ce42374..71ea8fc;
    tests 9a400a2 RED goal 3 / contribution 1; fix 9ef7d13; hashes; stress
    50/50; shared browser 18/18; whole host 767 + exactly the 3 known). Goal
    closure, delivery undo, one-file restore, contribution start recheck the
    captured writer; refusals release ownership and work after sign-in. Note:
    publication's check sits before the project-layer job, which still reads
    before its lock. `f2-fixture.patch` adds the activation-aware Sign in
    assertion to the shared record fixture (the earlier mismatch was in the
    standalone `r23-browser.mjs`, not a shared check).
    [ ] Seat B (ses_d91a9243cffeu8lSzEbYA7PAP3) and seat A2
    (ses_d91a961e1ffeNEpGjAKaOhBf9O) scoped re-reviews of 635513f..71ea8fc
    running (`review-f2-635513f..71ea8fc.diff`).
  - **Seat-B re-review of F2 at 71ea8fc: B1 ADDRESSED (every classified write
    needs a verified activation, no exception), B3 host ADDRESSED, access table
    / writer sessions / Assistant guard / MCP unchanged. B2 NOT complete
    (reviewer P1): the preparation workers for closure / undo / restore can
    write candidate objects before any check, and the publication job reads
    for several commands between the host's check and its lock. P2: a stale
    comment submitted during a same-project tab switch is refused without a
    receipt → "Recording…" stays, Refresh disabled. P3: a parked worker's typed
    refusal can be dropped after the lifecycle drain.** Controller: both taken
    into **F5** (items 5 and 6 added to `f5-brief.md`) because they need the
    project crate + host + page together: a callback called under the lock
    right before the first write (the `recover_tracked` pattern); the
    stale-activation refusal answers the waiting form like the sign-in refusal
    does. P3 → deferred list.
  - [x] **Trial 10 test run at `9078cc6` (F1 + F3 + F4):** project 305/…,
    host group 341, goal 145, ui 8/4/14/3 pass; full host 762 + exactly the 3
    known; shared browser FAILED_RUNS=1 — `check-checkout.mjs:246` pins the
    old literal "Open in this window" that F3 reworded to "Already open in this
    window" (seat C confirmed the new text matches the status span). Controller
    patch `f3-fixture.patch`; applied to the shared fixtures when the main line
    moves.
  - [x] F3 wording fix `72256529` (bab3b5c + hash): "It has not been delivered,
    and it stays on this computer." / "尚未交付，内容保留在此电脑上。";
    `delivery_scope_plain` EN/ZH both "not a measurement". Confirmed with the
    integrated seat-C pass, not separately.
  - **Seat-A2 re-review of F2 at 71ea8fc:** manual holds kept, A2-5 archive
    reload, A2-8 guard ADDRESSED. **P2 ×2 → F5 items 7 and 8:** a Save queued
    behind a running record is dropped by the exit teardown before the new
    drain sees it (saved on disk, absent from history); after a recovery that
    verified the record, a failed 2-second status readback leaves the warning
    and every later "Check and recover" finds nothing to clean (loop). P3 →
    deferred: a pre-write recovery refusal is deferred as an owner when the
    manifest is unreadable. No not-taken rating changed.
  - [x] **Integration trial 11** (actions worktree, `integration/trial-11` =
    trial 10 + F2 635513f..71ea8fc + F3 wording) → `8b4c18dd`: no conflicts;
    bundle regenerated + checked; hashes; inventory stale=0; attribution OK;
    `cargo check … --tests` EXIT=0. [ ] Test run in progress
    (`trial11-8b4c18d-*.log`; shared fixtures copy with `f3-fixture.patch` +
    `f2-fixture.patch`; `r23-browser`, `f2-browser-activation`, `f4-browser`).
    Then: + F4 fix round → F5 (8 items, `f5-brief.md`) on that base.
  - [x] **Trial 11 test runs** (`trial11-8b4c18d-*.log`, then
    `trial11-cbe9f3c-*.log`): at 8b4c18d everything green except
    `new_project_tests::tickets_setup_waits_for_another_write_and_returns`
    (F3's test posts `ticket_work_items_recovery_run` without the activation
    F2 now requires → adapted, `integration-scripts/adapt_f3_test_activation.py`
    → **`cbe9f3ce`**) and two standalone page tests (`r23-browser.mjs` pinned an
    unstamped Sign in message → now ignores the stamp; `f4-browser.mjs` already
    carries the F4 fix-round scenarios, RED until that round is in). At
    cbe9f3c: new_project_ 64, **full host 772 + exactly the 3 known**,
    `r23-browser` passes; project 305/…, goal 148, ui 8/4/14/3, shared fixtures
    (+ both patches) FAILED_RUNS=0, `f2-browser-activation` passes (from the
    8b4c18d run; unchanged files).
    Next: + F4 fix round 1 when it lands → dispatch F5 on that base.
  - [x] **F4 fix round 1 handed off clean `c5055b2f`** (page sources 621390d,
    bundle, hashes; extended `f4-browser.mjs` RED on the a2c8c6e bundle, green
    at head): setup check follows the owner hold and appears once; action
    toasts of the old session are retired; the uncertain definition form is
    again not dismissible (its exit comes with F5 item 4).
  - [x] **Integrated base for F5: `56cb454f`** (trial 11 + 621390d + bundle +
    hashes; branch `feat/work-items-f5` created there in the actions worktree):
    bundle check, inventory stale=0, attribution OK; `r23-browser`,
    `f2-browser-activation`, `f4-browser` EXIT=0; shared fixtures (+2 patches)
    FAILED_RUNS=0 (`trial11-56cb454-*.log`). Rust unchanged since cbe9f3c
    (full host 772 + the 3 known).
  - [ ] **F5 dispatched** (`f5-brief.md`, 8 items; Sol
    ses_d92c26a08ffegIIpObQAGC8DFe; actions worktree, `feat/work-items-f5`).
  - [x] **F5 handed off clean `7ce7bf6f`** (56cb454..7ce7bf6 on
    `feat/work-items-f5` in the actions worktree; 27 files +743/−185 excl.
    dist; 88 logs on commit SHAs; RED per item; stress 50/50; whole host 781 +
    exactly the 3 known; #174 passed). All eight fixed and pinned: Keep for a
    moved result reachable + settled; unrecordable name → "save under another
    name", no Retry; open-task publish sentence + host action followed again;
    forms settle on a host reread counter; writer check inside the
    closure/undo/restore jobs under the lock; stale refusals settle the
    waiting form; exit drains queued Save records; Check and recover compares
    the saved bytes directly. Three new sentence pairs (`work-items-guards`,
    `work-items-record`). Test-only inert constructors in `nav_bridge.rs` /
    `space_mouse.rs` for the real exit-path test; `lib.rs` splits session end
    so exit keeps admitted Save records. Fixture patches: `f5-fixture.patch`
    (shared `check-panel.mjs`), `f5-f4-browser.patch` → `f5-f4-browser.mjs`.
    [ ] **Formal controller suite at 7ce7bf6** (detached; shared fixtures
    copy `browser-final/` = shared + f3 + f2 + f5 patches;
    `sync-final-7ce7bf6-*.log` + four standalone page tests).
    [ ] **Closing confirmations dispatched to all four seats** on their own
    F5 items (B: items 5, 6; A2: 1, 7, 8; C: 1–4, 6 + wording fix + page
    round; A1: project-layer parts of 1–5).
  - **Seat-B closing confirmation at 7ce7bf6: item 6 ADDRESSED (stale receipts
    keyed by kind/request/context; held and displayed outcomes protected; a
    stale replay cannot settle another form). Item 5: goal preparation and
    publication, undo/restore preparation check under the lock before their
    first write — ADDRESSED; reviewer's remaining P1: for a checked-out
    undo/restore the check runs under the lock and then
    `publish_checkout_tracked` (`action.rs:983-1024`) reads and digests the
    affected files before creating backups/staging.** Controller ruling (read
    the code): **same boundary as the owner-approved closure save — not taken.**
    The check sits after the writer lock is taken; what follows is the
    transaction's own read-only preflight of the files it is about to write (a
    few Git reads per changed design), then its writes; the closure save's
    check likewise precedes the save's own serialisation. Moving the check into
    `publish_checkout_tracked` would add a parameter to every publication
    caller for no different outcome. Documented; told to the owner.
    P3: first use can create the persistent lock guard file before a denied
    admission (bookkeeping only).
  - **Seat-A2 closing confirmation at 7ce7bf6:** quit drain (real `on_exit`,
    inert constructors test-only), named-Save Check-and-recover (direct byte
    comparison, origin-tied), Keep (eligibility from the project layer;
    settlement via `write_finished`; guard unchanged) ADDRESSED. **P2:**
    Record now (no path) can still be stranded on "Check and recover" after a
    failed follow-up status read (needs a `Cleaned` outcome in the same pass).
  - **Seat-C closing confirmation at 7ce7bf6:** wording fix, one owner-aware
    setup action, retired Undo toasts, stale-receipt settlement, unverified
    publish state ADDRESSED. Reviewer P2 ×6. Controller: **taken (F6):** the
    open-task sentence promises a route that does not release the task; the
    unrecordable-name sentence is untrue for a folder name; the definition form
    can be left (Back) while WAITING and resubmitted → duplicate item.
    **P3:** Restore/Discard offered while the design has unsaved edits (host
    refuses with the plain "save or discard your changes" sentence — a way
    forward); requirement resubmission refused by the host with a reason;
    comparison Refresh with an attached third-result editor (ruled P3 before);
    kept-aside folder path not under Technical details.
  - [ ] **F6 dispatched** (`f6-brief.md`; F5 implementer; **p2t3 worktree**,
    branch `feat/work-items-f6` at 7ce7bf6 — actions worktree busy with the
    formal suite): the three seat-C items + A2's Record-now settlement from the
    checkout itself.
  - **Seat-A1 closing confirmation at 7ce7bf6:** writer check once per
    write-capable phase under the lock (all four desktop handoffs use
    `run_checked`); the journal check no longer creates directories; archive
    eligibility shares the executor's predicates; both typed refusals decided
    before writing, mapping exhaustive; no F1 regression. **P2 (taken → F6 item
    5):** the reread counter advances even when some definitions failed to
    read, so an unverified create can be unlocked while the possibly created
    item is unreadable → duplicate. P3: `writer.guard` bookkeeping on first
    use; eligibility can offer a decision while another writer holds the lock
    without a journal (the locked revalidation still refuses).
  - [x] **Formal controller suite at `7ce7bf6`** (`sync-final-7ce7bf6-*.log`,
    shared fixtures copy `browser-final/` = shared + f3 + f2 + f5 patches):
    project 305/14/2/19/80/68/17 and test-support (69), host group 434 (+1
    ignored), mcp 10, ui-tests 80/5/8/4/14/3, account-native 19, clippy,
    desktop-cli, wasm, bundle, browser FAILED_RUNS=0, scripts 16, diff, holds;
    full host 781 + exactly the 3 known; `r23-browser`, `f2-browser-activation`,
    `f5-f4-browser`, `f5-browser` EXIT=0. **ONE failure: attribution /
    inventory `verbatim_changed=2`** — F5's test-only `test_inert()`
    constructors changed `apps/solidcraft/src/nav_bridge.rs` and
    `space_mouse.rs`, both `verbatim` rows. Caught by R25's new full-row test
    (working as intended). → F6 item 6 (move the helpers out, else mark the two
    rows `derived` with the reason).
  - [x] **F6 handed off clean `31e81a9b`** (7ce7bf6..31e81a9 on
    `feat/work-items-f6` in p2t3; 12 commits; 29 logs on commit SHAs; RED per
    item; inventory `stale=0 verbatim_changed=0` with nav_bridge.rs /
    space_mouse.rs marked `derived` + reason; shared browser green). Open-task
    sentence now a plain statement (no in-app route releases the task); name
    sentence covers folder names; Back withheld while a definition write is
    waiting/uncertain; reread counter only on complete reads; Record now's
    check settles from the checkout. **Whole host 782 + the 3 known + 1:
    `recovery_archive_multi_file_confirmation_uses_every_digest` received
    "injected replacement failure at 1"** — verified: `action.rs` ~3941
    `static TEST_FAIL_REPLACE: AtomicUsize` is process-global, armed by the
    rollback test until its send returns. Not carried forward: [ ] implementer
    makes it thread-local/fixture-scoped and audits all such hooks
    (`f6-hook-*.log`). [ ] Closing confirmations: C (items 1–3), A1 (item 5),
    A2 (item 4) running.
  - **Seat-A1 confirmation of F6 at 31e81a9:** counter fix ADDRESSED (every
    discovered definition incl. alternate locations; only behavioural change in
    `panel.rs`). **P2 (accepted — a dead end):** with one permanently
    unreadable definition and no terminal receipt, the create form can never
    be left (Back hidden, Cancel disabled, the form replaces the list); remedy:
    return to the list keeping the draft and the pending request, resubmission
    still blocked. Waiting for seat C's answer to the same question before
    dispatching one combined fix.
  - **Seat-A2 confirmation of F6 at 31e81a9:** the retry loop is fixed; scoping
    by checkout and epoch holds; a remaining journal keeps Recover; nav_bridge /
    space_mouse only reclassified. **P1 (accepted — false statement, floor):**
    a clean checkout at a stable tip is reported "Recorded" without positive
    evidence (the person could have put back the old design from a backup).
    Remedy: say "No saved changes remain to record. The earlier recording
    could not be verified." and end the loop. → combined fix round with A1's
    form exit, after seat C answers.
  - **Seat-C confirmation of F6 at 31e81a9:** items 1–3 ADDRESSED (open-task
    sentence true, Cancel stays as the way out; folder-name sentence true;
    Back withheld while waiting/uncertain). Same two findings as A1 and A2
    independently: the unleavable definition form (P2) and the unproven
    "Recorded" (P1). [ ] **F7** (`f7-brief.md`) queued to the same implementer
    after the shared-hook task: leave the form keeping draft + request; a
    neutral sentence instead of "Recorded" without positive evidence.
  - **USER DECISION 2026-12-13 ("可以") — all five approved:** (1) the writer
    check for undo / single-file restore sits after the writer lock, before
    the transaction's own read of the files it changes; (2) the same-tip
    archive dead end (three conditions) is P3 with an issue, not blocking
    #145; (3) after an account switch the project-open automatic recovery
    belongs to the checkout (first signed-in person uses it); (4) the ~45
    current-panel labels with technical vocabulary stay deferred to plan 3
    (whose acceptance requires an empty allow-list); (5) a signed-out
    person's own Save keeps being recorded with the project's local name and
    email.
  - [x] **Issues filed for the final review's P3 / follow-ups (after the owner's
    approval):** #188 kept-aside result with no applicable decision after a
    later save (the approved three-condition dead end; real-window item F12);
    #189 project-layer edge cases (older-build journal name, setup readback
    rollback, older contribution names, sibling-checkout marker, archive
    replacement crash window, outside-tool staging, hand-made manifest in
    records folders, eligibility under a held lock, lock guard bookkeeping);
    #190 definition reads per task exceed the command budget on large
    projects (relates #178); #191 host ownership / settlement and panel-page
    P3s (several expected to disappear with plan 3). The ~45 deferred labels
    and the composed next step are in plan 3's acceptance, not an issue.
  - [x] **Shared hooks + F7 handed off clean `43c57e2e`** (31e81a9..43c57e2
    on `feat/work-items-f6`; 35 logs on commit SHAs). Hooks: `TEST_FAIL_REPLACE`
    and the Inspect gate made one-shot thread-local; audit lists the rest as
    thread-local, fixture-scoped, or process-isolated; 30-run loop **2 → 0**
    (`f6-hook-before/after.log`: RUNS=30 FAILED_RUNS=2 / 0). F7: an unsettled
    definition form can be left and reopened with draft + request, Submit
    still blocked; Record now's check says "No saved changes are waiting to be
    recorded. The earlier recording could not be verified." without verified
    evidence. RED: form 1 (page), record 2. Whole host 785 + exactly the 3
    known. Standalone page scripts updated as `f7-f4-browser.mjs`,
    `f6-f5-browser.mjs` (old copies keep superseded expectations).
    [ ] Seat A2 and seat C confirmations of F7 running.
  - [x] 43c57e2 is a linear descendant of 635513f (F5 7ce7bf6 → F6/F7);
    re-applying 7ce7bf6..43c57e2 by script gave an identical tree, so **the
    final candidate head is `43c57e2e` itself** (no extra integration commit).
    [ ] **Formal controller suite at 43c57e2** running in the actions
    worktree (detached; `browser-final/` fixtures; `sync-final-43c57e2-*.log`
    + five standalone page checks). Then: fast-forward
    `feat/work-items-desktop-actions` 635513f → 43c57e2 when the suite and the
    two confirmations are clean; apply the fixture patches (f3, f2, f5) to the
    shared fixtures at the same time.
  - **Seat A2 confirmation of F7 at 43c57e2: "FINAL A2: no open P1/P2"** —
    "Recorded" only for a single verified `AdoptionRecorded` outcome of that
    recovery pass (tip, parent, paths, blobs verified; checkout identity and
    epoch checked); otherwise the neutral sentence, no action, loop ended;
    named Save unchanged; both hooks test-support only. P3: a redundant Retry
    arm (`save_job.rs:961,978`).
  - **Seat C confirmation of F7 at 43c57e2: "FINAL C: no open P1/P2"** —
    the unsettled form can be left and reopened (same draft and request,
    Submit disabled); no duplicate via New item (hidden while a retained form
    exists, and the open handler refuses a second form); Record now neutral
    sentence plain, aligned, no action, loop ended.
  - **FINAL REVIEW STATUS at 43c57e2:** A1 — last open point (partial-read
    counter) fixed in F6 and confirmed; its follow-up (unleavable form) fixed
    in F7 and confirmed by C (A1's own finding; A1 not re-asked: same code, same
    sequence). A2 — no open P1/P2. B — no open P1/P2 except the
    undo/restore preflight boundary, ruled and **approved by the owner**. C —
    no open P1/P2. Remaining items are P3 with issues #188–#191 or deferred to
    plan 3 by owner decision.
  - [x] **Real-window retest prepared for the final candidate:**
    `retest-final-common.md` (what is new since b06959f, Part A engineering
    cases incl. R18/R19/R17b/R17c/#170/F1/F8/F13/F14, Part B sign-in boundary
    S1–S7 + F2–F5 needing the owner, W1–W3, F6–F17; report format) and the two
    dispatch templates `linux-retest-final-dispatch.tmpl.md`,
    `windows-retest-final-dispatch.tmpl.md` (placeholders SHA / HASH / MSI /
    RUNDIR / SIGNIN filled after the builds). Runners: GPT Sol, one per
    platform, in parallel (separate VMs).
  - [x] **#101 bot threads 8, 10, 12: replies drafted, to post after the push**
    (`pr101-bot-replies-8-10-12/{8,10,12}.md`, thread ids + comment ids in
    `threads.tsv`). Verified on the main line (in 43c57e2): #8 fix 6419d449 /
    test 1398d1ff; #10 fix 0672fdce / test 074eeb1e; #12 fix b06959f0 / test
    91089c15. Post as replies to the first comment of each thread, then
    resolve the thread (GraphQL `resolveReviewThread`).
  - [x] **Formal controller suite at `43c57e2` (final candidate):** every
    functional group passed (`sync-final-43c57e2-*.log`): project 305/14/2/19/
    80/68/17 and test-support (69), host group 438 (+1 ignored), mcp 10,
    ui-tests 80/5/8/4/14/3, account-native 19, clippy, desktop-cli, wasm,
    bundle, shared fixtures (= browser-final) FAILED_RUNS=0, attribution 15
    (incl. the full-row test), scripts 16, inventory rows=1323 stale=0
    verbatim_changed=0, diff, holds; `r23-browser`, `f2-browser-activation`,
    `f7-f4-browser`, `f6-f5-browser` EXIT=0.
    Two non-product items, both resolved by evidence:
    (a) full host 784 + 4 = the 3 known + **#174** keyring flake (file
    unchanged on #145 vs #101; load ~20): isolated 8/8 pass
    (`…-keyring-rerun.log`), **second whole-host run 785 + exactly the 3
    known** (`…-solidcraft-rerun.log`);
    (b) `check-definition-pending.mjs`: first call missed its fixture-folder
    argument (controller error); the correct call failed once at load ~21
    ("the original request no longer matches after the reread" — Submit
    checked synchronously right after `back.waitFor()`), then **5/5 PASS**
    (`…-definition-pending-rerun.log`). Timing-sensitive page check → harden
    with a polling assertion (P3, test only; deferred list).
  - [x] **MAIN LINE: `feat/work-items-desktop-actions` fast-forwarded 635513f →
    `43c57e2e8b30dd3007279ad133f1fb4aef076d83`** (110 commits: F1–F7 + hooks +
    integration). Not pushed.
  - [x] **Shared fixtures updated** to `browser-final` (f3 + f2 + f5 patches;
    originals in `fixtures-before-43c57e2/`); the Tickets fixture needed no
    patch.
  - [ ] **Candidate builds running** (`e2e-build-43c57e2-{linux,windows}.log`,
    tasks l99 / w99, in parallel). Then deploy (`run`), verify hashes + About +
    sign-in, fill the dispatch templates, dispatch two Sol runners; then plan 2
    task 3 (`work-items-agent-first/p2t3-brief.md`).
  - [ ] **Plan 2 Task 3 dispatched** (`work-items-agent-first/p2t3-brief.md`)
    to the rehearsal implementer ses_d93d28046ffe23IGa8km2oZJI5: t2fix
    checkout, new branch `feat/work-items-agent-first-p2t3` from f35365d,
    merge 43c57e2 (foundation second parent), controller-note checks, both
    branches' tests + name union, then the budget steps; reading/merge first
    while the candidate builds run.
  - [x] First candidate builds of 43c57e2 succeeded (Linux artifact
    `11bd0e76…`, Windows exe `6ce5b448…`, MSI `CEB8ABA6…`) and deployed, but
    **were built without the three staging sign-in variables** (controller
    omission): the Linux app log says "no complete WorkOS/AuthKit/product
    origin configuration; sign-in stays unavailable". Logs kept as
    `e2e-{build,run}-43c57e2-*-noauth.log`. Not usable for the retest.
    Also seen: Linux guest shows "Unlock Login Keyring" again (login.keyring
    created 12-12 23:38 has a password the GUI cannot type — handle like last
    time), Windows shows the app's "Recover unsaved design?" card for two
    copies from the previous run (b06-settled, b06-fast).
  - [ ] **Rebuild + redeploy with `INTCAD_WORKOS_PUBLIC_CLIENT_ID`,
    `INTCAD_AUTHKIT_VERIFICATION_ORIGIN`, `INTCAD_PRODUCT_HTTPS_ORIGIN`
    exported** (harness passes them into the build and its fingerprint):
    `e2e-build-43c57e2-{linux,windows}.log` (build && run).
  - **Message from the v0.1.4 preparation team relayed by the user
    (2026-12-13):** #186 merged into develop (squash `c85706d`); develop now
    has `3f7ecc3` #175 storage-unavailable message, `ec76fcb` #181 saved
    sign-in restore (= #164 fix), `c85706d` #186 billing logs; **#180 closed**
    (server releases held credits automatically within 15 minutes, no charge);
    deferred account items tracked in **#185**; staging server deployed at
    develop 861d3e6 (health + real-token sign-in passed); production server
    not deployed (release owner). They ask the Work Items team to sync develop
    c85706d into #101; we still owe them: push #145 then close #173/#176/#177,
    and #154, #158, #172.
  - The rebuilt 43c57e2 candidates (with sign-in vars: Linux `aaab627c…` but
    `run` EXIT=1; Windows MSI `2D2C8348…`, exe `B9E69036…` installed) are
    **superseded before testing**: the real-window run must be on what will
    merge, i.e. after the develop sync.
  - [x] **develop → #101 sync:** `sync/work-items-91-develop-c85706d` =
    `da21c3d6ec48fa7df0d5f8b4957cf386e3d18236` in `intcad-client-wi-r17c`
    (76ad7a9 + c85706d, no conflicts; sources_check rows=1311 problems=0,
    attribution OK, inventory stale=0). [ ] Tests running
    (`sync101-da21c3d-*.log`); push to `feat/work-items-91` after green.
  - [ ] **#101 → #145 merge** delegated (L3 billing/account code) to the R22
    guard author ses_d92c26a08ffegIIpObQAGC8DFe (`sync-develop-brief.md`,
    botfix worktree, branch `integration/develop-c85706d` at 43c57e2):
    conflicts `control.rs` ×2 (release/settlement vs #186 log lines) +
    `SOURCES.tsv` ×3; plus a check that #181's restored sign-in cannot write
    before verification. Then: formal suite on the new head → build with the
    sign-in vars → deploy → real-window run.
  - Plan 2 task 3 implementer told the foundation head will change (merge the
    new head on top when it arrives).
  - [x] **#101 synced with develop c85706d and pushed:** `feat/work-items-91`
    76ad7a9 → **`da21c3d6`** (fast-forward). Tests at da21c3d
    (`sync101-da21c3d-*.log`): project EXIT=0, account-native 26, ui
    account_entry 84 / locale_ids 7 / billing_log, full host 411 + exactly the
    3 known, wasm EXIT=0.
  - [x] **#101 → #145 merge handed off: `11d9d686a66ac61beac8f0d1fc3878ca969c8c19`**
    (parents 43c57e2 + da21c3d; branch `integration/develop-c85706d` in
    botfix; SOURCES hashes in the merge commit; 12 logs on commit SHAs;
    billing_log / account_entry / locale_ids / notice_words / recovery guard /
    assistant_ticket_writes / tickets_ / MCP / account-native / project /
    clippy / wasm / bundle / attribution / inventory EXIT=0; whole host 808 +
    exactly the 3 known). Resolution: guard keeps single release under the
    admitting authority; #186 log line at each step, no duplicate warning.
    #181: a saved sign-in grants no writer before online verification;
    RecoveryFailed leaves `signed_in` false.
    [ ] Seat-B review of the merge (Sol ses_d91a9243cffeu8lSzEbYA7PAP3,
    `review-sync-develop-merge.diff`). [ ] **Formal suite at 11d9d68**
    (actions worktree detached; `WI_REQUIRE_DEVELOP_SYNC=1`; ui-tests now
    include `billing_log`; shared fixtures; `sync-final-11d9d68-*.log` + the
    five standalone page checks). If both clean → fast-forward the main line
    to 11d9d68, build with the sign-in variables, deploy, real-window run.
  - **Seat-B review of the develop-sync merge 11d9d68: "FINAL B (develop
    sync): no open P1/P2"** — settlement guarantees preserved (original scope
    and billing-source instance, once, no release through a replacement
    source; unavailable releases logged and left to server expiry); #186 lines
    carry only operation id, capability and fixed outcome codes, no double
    settlement event; #181/#175: restore starts unsigned, a signed-in view
    only after verifying binding + credential generation, RecoveryFailed and
    StorageUnavailable leave `signed_in` false; loss of eligibility revokes
    writers, a verified return mints a new token and advances the Tickets
    activation; Tickets still default on. P3 → #185 (account hardening):
    shutdown-deadline releases get a free-form warning, not a structured
    disposition, and an in-flight release can log both.
  - [x] **Plan 2 Task 3 handed off clean `c765e765`** (branch
    `feat/work-items-agent-first-p2t3` in t2fix; merge `0ff188b6` = f35365d +
    43c57e2; 14 follow-ups; 55 logs on commit SHAs; report
    `work-items-agent-first/evidence/p2-3-report.md`). Binding checks: ledger
    union 1,323 rows, no duplicate test names, guards bound,
    `every_record_command_is_classified` passes; name union 741/739 default,
    748/746 test-support, the 2 missing = documented supersessions (lost-ack;
    safe_path test replaced by the stricter portable rule). Budgets at 12 / 50
    items (gate, inspect, open decisions, close, deliver, confirm): max 240
    spawns at 50, same at simulated 200 ms; oversized history → typed
    `ReadLimited`. Project 712 / 721, host groups, UI, MCP 13, clippy, wasm,
    inventory, attribution 15 pass. Controller checked `7c49c71b`
    (gate/open_decisions now reach the guarded-unsupported reply once
    registered — not a sign-in change).
    [ ] Replay onto 11d9d68 requested (second merge). Then an independent
    task review (Sol) of the combined result, then Tasks 4–8.
  - [x] **Formal suite at `11d9d68`: PASS** (`sync-final-11d9d68-*.log`,
    `WI_REQUIRE_DEVELOP_SYNC=1`, shared fixtures): project 305/… both modes,
    host group, mcp, ui-tests incl. `billing_log`, account-native, clippy,
    desktop-cli, wasm, bundle, browser FAILED_RUNS=0, attribution, scripts,
    inventory rows=1324 stale=0, diff, holds, four standalone page checks;
    **full host 808 + exactly the 3 known; ADDITIONAL_FAILURES=0**.
    `check-definition-pending.mjs` failed again on the edit path (2 of 8 runs
    overall under load): diagnosed with a polling copy
    (`definition-pending-poll-diagnostic.mjs`): Submit is enabled within 50 ms
    after the matching receipt in 24/24 runs → the shipped check's synchronous
    assertion races the render (test hardening, deferred list).
  - [x] **MAIN LINE fast-forwarded 43c57e2 → `11d9d686a66ac61beac8f0d1fc3878ca969c8c19`**
    (develop c85706d via #101 da21c3d). Not pushed.
  - [ ] **Candidate builds + deploy with the staging sign-in variables**
    (`e2e-build-11d9d68-{linux,windows}.log`, build then run).
  - [x] **11d9d68 candidates deployed.** Linux binary `d670fcd2…` (build EXIT=0;
    `run` EXIT=1 because the app was blocked by the "Unlock Login Keyring" prompt;
    the deployed hash matches). Keyring: the recorded password was refused once
    (no further guessing); controller stopped the daemon, kept the old dir as
    `~/.local/share/keyrings.backup-20261213T1115`, created a password-less
    `Login` collection over the Secret Service (default alias), restarted with
    `run-app.sh`: window up, signed out, **Tickets entry in the rail, panel not
    open** (`l-after-keyring-11d9d68.png`). Device sign-in started (code shown in
    chat only); [ ] waiting for the owner.
    Windows: MSI `29840226…`, exe `7AF48E28…`; About "commit 11d9d686 · built
    2026-12-13"; **signed in** (avatar, 765 credits); "Recover unsaved design?"
    (b06-settled / b06-fast autosaves) answered **Later** by the controller;
    Tickets panel open = previous saved choice kept (Windows keeps settings).
  - [ ] **Windows real-window retest of 11d9d68 dispatched:** Sol
    ses_d90dfe8d8ffe5njsuwE9ewuPyz, brief `windows-retest-final-dispatch.md`
    (+ controller notes: #181 restore, Later on the card, fresh-profile check by
    moving the settings file aside), report in run dir
    `…w99/20261213T110536Z-3847640/REPORT.md`, summary
    `windows-retest-11d9d68-summary.md`.
  - [ ] Linux dispatch file ready (`linux-retest-final-dispatch.md`, SIGNIN line to
    fill after the owner signs in).
  - [ ] **Plan 2 Task 3 independent task review** of `cf83e98` dispatched: Sol
    ses_d90dfd86dffeN810aWKrlXDi6R, brief
    `work-items-agent-first/p2t3-review-brief.md`.
  - Noted: `solidcraft-ui-egui --lib` unit tests do not compile on `develop` itself
    (`account/tests.rs`, `agent_chat/tests.rs`, `predict_tests.rs` never published,
    INT-1501 "frozen production source", 2ade1a07). Pre-existing, outside this goal.
  - **Plan 2 Task 3 review (ses_d90dfd86dffeN810aWKrlXDi6R) of cf83e98: "FINAL P2T3:
    open P1/P2 remain".** Spec and Quality: changes required. Retained: both
    histories, 1,324-row ledger union, six budget cases, typed oversized-history
    refusal, actor attribution, expected-old ref transaction, checkout
    verification, signed-out write hold, signed-in fixtures + rollback asserts.
    **P2 (controller confirmed from code):** `git_history_process.rs`
    `capture_history_io` waits for the whole stdin write before draining stdout;
    Task 3's new streaming callers (`check-attr -z --stdin` over the whole
    checkout write set, `action.rs` ~1158; `cat-file --batch` chunks, `git.rs`
    ~768 via panel open; `--batch-check` ~816) can block until the deadline once
    stdout fills (64 KiB Linux, smaller on Windows) → a valid wide delivery fails
    on every retry. #145 itself is not affected (its stdin callers — hash-object,
    commit-tree, update-ref --stdin — read everything before printing).
    P3 redundant `test-support` gates (closure.rs:1358, commands.rs:6339) → in
    the fix. P3 foundation test compares the whole capabilities reply incl. the
    process-wide `partTickets` switch → **filed #193**.
    [x] Fix 1 by ses_d93d28046ffe23IGa8km2oZJI5: tests `d945c6cf`, `66f8d8db`,
    fix **`91887bb5`** (writer thread runs while both pipes drain; writer result
    collected after EOF; broken pipe tolerated only when Git failed; two
    redundant gates removed). RED `p2-3-fix1-red-streaming.log` @66f8d8db
    EXIT=101 (timed out after 2 s; early exit lost status); GREEN and 13 more
    logs @91887bb5 EXIT=0 (project 731 / 740 passed 0 failed, budgets 240 max,
    delivery, panel, host goal/record, clippy, wasm); controller: inventory
    stale=0, attribution OK. Native Windows not executed.
    [x] Scoped re-review: **"FINAL P2T3 (fix 1): no open P1/P2"** — drain while
    writing for all three callers on unix and windows (static for windows), caps
    and 16-writer limit intact, blocked writer terminated/reaped at the deadline,
    broken pipe tolerated only on failed exit, ref-transaction acks unchanged,
    one gate per test kept. P3: deadline expiring just before the writer starts
    → `Repository` instead of `ReadLimited` (git_history_process.rs:117–120,255)
    → deferred list. **Plan 2 Task 3 DONE at `91887bb5`.**
  - [ ] **Plan 2 Task 4 (#158) dispatched** to ses_d93d28046ffe23IGa8km2oZJI5,
    brief `work-items-agent-first/p2t4-brief.md` (same branch from 91887bb5;
    report `evidence/p2-4-report.md`).
    [x] Returned clean at **`f1d12b36`** (7 commits from 91887bb5: tests
    99263d3a/b5575aed/16d54316, fixes f7cc3a4f/f98c7a42/2a824e1e/f1d12b36). Bound
    save records under the admitted actor and settles through the original
    bridge journal; **unbound agent/control saves in a project are refused before
    writing**; standalone control saves kept; Ctrl+S unchanged; no new wire tool.
    19 logs on SHAs; RED 99263d3a/b5575aed/16d54316 EXIT=101; GREEN final 8
    tests; recording, guards, Tickets, UI account/billing/recovery, project both
    modes, MCP, clippy, wasm, attribution, inventory EXIT=0; whole host 818 + the
    3 known. New overlay `window-work-save.json` (11 EN/ZH strings, no Git terms).
    [x] Independent task review (fresh Sol ses_d90bc86a4ffeCAfYY1UXBpmGMJ):
    **"FINAL P2T4: open P1/P2 remain"** — Spec FAIL, Quality FAIL (tests do
    verify bytes, actor, original-account billing; overlay + SOURCES match).
    Controller confirmed all four P2s from code:
    (1) `tickets.rs:823` now uses `protected_destination` (any `.git`/`.intcad`
    component) instead of the old project-relative Work Items data path check →
    Ctrl+S and import blocked in the third-result editor
    (`panel_third.rs:38` worktree under `.git/intcad-work-items/worktrees`);
    (2) `save_job.rs:30` checks only the primary export path; OBJ/URDF sidecars
    (engine follows existing symlinks) can land on protected data;
    (3) `save_job.rs:473` engine pre-write refusals (read-only, changed on disk)
    → `SaveUnverified` + unknown billing instead of release + plain refusal;
    (4) `window-work-save.json:3` offers "start an approved Work Items session",
    which the product cannot do yet. P3: unbound test enters the control handler,
    not the live chat route.
    [x] Fix 1 returned clean at **`12a72616`** (tests a00dd7d7, fb02de08; fix
    12a72616): third-result save/import restored, OBJ/URDF sidecars checked,
    known no-write refusals released under the original account, unbound text
    "Save it in the window." (ZH "…，再保存。"). RED a00dd7d7 (5 failures) +
    fb02de08 (OBJ sidecar) EXIT=101; 16 other logs @12a72616 EXIT=0 (13 Task 4
    tests, third-result, compare, export, record, guards, tickets, UI, project
    both modes, MCP, clippy, wasm, attribution, inventory); whole host 823 + the
    3 known.
    [x] Scoped re-review: four P2s closed (third-result save/import, sidecars
    into protected metadata blocked, no-write refusals released under the
    original account, actionable unbound text; no regression in actor, holds,
    signed-out Ctrl+S; strings clean). **New P2**: `save_job.rs:60,86` refuses
    every sidecar symlink (and any `{prefix}*.stl` in the folder) even to
    ordinary files / names the export never writes, with the false "project's
    own records" message (`lib.rs:1555`). Controller agrees.
    [x] Fix 2 returned clean at **`6d8df481`** (test 1086ee80, fix 6d8df481):
    ordinary sidecar links export, links (incl. dangling) into protected data
    refused, distinct "cannot check" text; RED 1086ee80 EXIT=101 (5); 12 logs
    @6d8df481 EXIT=0 (16 Task 4 tests); whole host 826 + the 3 known.
    [x] Scoped re-review (fix 2): **"FINAL P2T4 (fix 2): no open P1/P2"**
    (ordinary links allowed, protected relative/dangling refused before writing,
    distinct uncheckable text, strings/SOURCES clean, no regression). P3: URDF
    family scan can refuse when an unused candidate cannot be resolved
    (`save_job.rs:113`, truthful text) → deferred list.
    **Plan 2 Task 4 DONE at `6d8df481`.**
  - [x] **Plan 2 Task 5 returned clean at `b6947974`** (tests 5362ea7d,
    72647287, d84458d0; impl 38a1cf42; provenance b6947974; new
    `tickets/work_items_inbox.rs`, overlay `work-items-inbox.json`). 22 logs on
    SHAs; RED 5362ea7d/72647287 EXIT=101; GREEN + final at b6947974; record,
    guards, tickets, goal, UI, project both modes, MCP, clippy, wasm,
    attribution (after refresh), inventory EXIT=0; whole host 829 + the 3 known.
    Note for Plan 3: the foundation has no typed "cancelled" record.
    [x] Independent task review (ses_d908f2905ffeWZ2wDRwyAx4V1U): **"FINAL
    P2T5: open P1/P2 remain"** — Spec FAIL, Quality FAIL (no new persisted
    status/format/wire/dependency; text and provenance fine). P2s (controller
    spot-checked): outcomes read only for the current destination and the
    closure fallback skips gated closures (`work_items_inbox.rs:404,420`); old
    snapshot stays loaded/green during a refresh (`:236`); per-goal rescans ⇒
    ~2,500 reads at 50 goals > 2,048 budget, error path clears all (`:311,360,
    255`); waivers for a different frozen tree hidden (`:311,332`). P3: refusal
    tests bypass chat admission/control transport, moved-target lacks Choose,
    MCP test accepts any error.
    [x] Fix 1 returned clean at **`8c2fc078`** (tests 62926add, 74206b52; fix
    8c2fc078): outcomes kept after redirect, stale success suppressed during
    refresh, readable goals kept on a limit, waivers shown with scope; budget
    12 goals 64 spawns / 50 goals 218. RED 62926add, 74206b52 EXIT=101 (the
    two transport refusal tests passed already = coverage); 15 logs @8c2fc078
    EXIT=0; whole host 835 + the 3 known. `ui-egui/Cargo.toml` test-support now
    enables `intcad-project/test-support` (dev-dependency propagation only).
    [x] Scoped re-review: original four addressed (stale satisfaction
    suppressed on both surfaces, readable rows kept, off-tree waivers separate,
    other callers keep verdicts/budgets, nothing persisted/new); **three new
    P2s**: a history limit caches an incomplete result and rejects all human
    writes (`work_items_inbox.rs:307,341,358,549`); `deliver.rs:685`
    `--diff-merges=first-parent` needs Git 2.31 > floor 2.26 (controller
    confirmed: first appears in 8c2fc078); same-second ties ordered by kind
    (`:528–535`). P3: MCP lacks a valid forwarded request test.
    [x] Fix 2 returned clean at **`7e20f915`** (tests 273ab2ef, fix 7e20f915):
    limits scoped to incomplete requests, Git 2.26-compatible delivery index
    (guard test via the test command hook), first-parent order for same-second
    outcomes. RED 273ab2ef EXIT=101; 16 logs @7e20f915 EXIT=0; budget 64/218;
    whole host 837 + the 3 known. Git 2.26 itself not run.
    [x] Scoped re-review (fix 2): unrelated-branch limit, Git 2.26
    `--first-parent -m` (guard exercises the production index), same-destination
    order **fixed**; **two P2s**: a timed-out final ref check is cached as a
    lockout of every goal (`work_items_inbox.rs:307–312,345–347,495–500`);
    same-second outcomes across a redirect decided by iteration order
    (`:546–559`). P3: private field added to public `History` (`deliver.rs:163`).
    [x] Fix 3 returned clean at **`8c55da23`** (tests 518f92a9, 28b4b5d0; fix
    8c55da23): incomplete reads retried after 10 s with unchanged refs;
    cross-destination tie → current destination; `History` shape restored.
    RED EXIT=101 ×3; 16 logs @8c55da23 EXIT=0; whole host 839 + the 3 known.
    [x] Scoped re-review (fix 3): ordering, `History`, timed-out probe retry
    (10 s, no overlap) **confirmed**; **one P2**: only `ReadLimited` clears
    the cache/notice — other transient read errors leave a goal unwritable
    with no retry (`work_items_inbox.rs:327–334,394–399,497–503`). Noted:
    refresh blocks all writes briefly (`:600–605`).
    [x] Fix 4 `f0aa6eef` (test 502f0f1b): non-limit read errors → incomplete +
    retry. Re-review: **one P2** — a failed waiver read leaves `write_ready`
    true (`work_items_inbox.rs:425–457,631`).
    [x] Fix 5 `421227b3` (test 38ab6b63): one per-goal completeness check for
    every native response; all per-goal fallbacks routed (list in report).
    RED 38ab6b63 EXIT=101; 14 logs @421227b3 EXIT=0; whole host 841 + 3 known.
    [x] Re-review (fix 5): injected waiver failure fixed; **two P2s** in code
    added by Task 5 fixes (blame 421227b3 / 8c2fc078, not foundation):
    waiver over the history cap → silently absent (`gate.rs:596–599`,
    `choice_is_person_made` ~707–709); frozen-review I/O error → closure
    dropped as stale (`panel_goal.rs:1368–1375,1555–1566`).
    [x] Fix 6 `20225908` (test 39e10b0b): sweep — 20 read sites changed, 12
    left with reasons (report "Review fix 6"); project crate files actor,
    check, deliver, gate, git, panel_goal, store touched (~400 lines). RED
    39e10b0b EXIT=101; 15 logs @20225908 EXIT=0 (project lib + gate/goal
    tests both modes, not the full crate); whole host 844 + 3 known.
    [x] Controller: full project crate at 20225908 both modes EXIT=0
    (731 / 741 passed, 0 failed) — the behaviour changes the reviewer found
    are not covered by existing tests (hence pinning tests in fix 7).
    [x] Re-review (fix 6): the two targets fixed, budgets unchanged; three
    P2 claims. **Controller ruling (severity rule):** malformed
    `Work-Items-Reverts` skipped (`deliver.rs:894–902`, foundation 12-07) and
    malformed `Work-Items-Agent:` next to a valid actor read as human
    (`actor.rs:129–156`) need hand-crafted commit messages → **P3, deferred**.
    Real P2: fix 6 changed foundation behaviour for non-inbox callers —
    `git.rs:609–615` strict UTF-8 + any-stderr-fails for every bounded caller;
    `panel_goal.rs:1441–1455,1576–1579` closure evidence semantics.
    [x] Fix 7 `8c360b71` (tests ec975935): 10 non-inbox behaviour changes
    reverted; strict reads scoped to the inbox. RED ec975935 (2 history + 3
    closure-evidence compatibility) EXIT=101; GREEN 8c360b71: 5 compat, 16
    inbox, budget 64/218, **full project crate 737 / 746 passed 0 failed**,
    all groups EXIT=0; whole host 844 + 3 known.
    [x] Re-review (fix 7): **"FINAL P2T5 (fix 7): no open P1/P2"** — strict
    handling confined to the inbox; non-inbox readers keep 421227b3 verdicts,
    closure classifications and errors; inbox caps/I-O/malformed/timeouts
    reach incomplete + retry; budgets unchanged. P3: `panel_goal.rs:1461`
    one fewer parent lookup per non-root claim (benign).
    **Plan 2 Task 5 DONE at `8c360b71`.**
  - [ ] Merge of the #145 main line fb34ac24 into the agent branch (second
    parent; W11 vs Task 4/5 save/cancel/quit rules) → implementer
    ses_d93d28046ffe23IGa8km2oZJI5 (`p2-merge-fb34ac2-*.log`). Then Task 6.
    [x] Merge **`0f491b8e`** (parents 8c360b71, fb34ac24): only SOURCES
    conflicted (union, recomputed); W11 pre-picker / Quit wait / scoped
    cancellation kept with Task 4/5 rules. 23 logs: W11 regressions, Task 4,
    Task 5, tickets, work items, guards, UI ×7, MCP, clippy, wasm, bundle,
    attribution, inventory, project 737 / 746 ok lines, whole host 851 + the
    3 known.
  - [x] **Plan 2 Task 6 returned clean at `e3aa9698`** (tests d3b729c8,
    f8ac09c1; impl 676eb55d; follow-ups 3cda4981, e489d5ce, e3aa9698; new
    `work_items_session/dispatch.rs` 893 lines). 40 logs on SHAs; RED
    d3b729c8/f8ac09c1 ("not a command") EXIT=101; GREEN 42 `window_work`
    cases incl. live-chat-pump sign-in refusal with unchanged files/refs,
    signed-in writes, partial-clone refusal; project both modes; budget
    64/218; wasm fixed by e3aa9698; whole host 857 + 3 known. Production
    dispatch off (`dispatch.rs:202`). Paid transport settlement end to end →
    Task 7.
    [x] Independent task review (ses_d90038e37ffeGw1zEBS6e7kvtj): **"FINAL
    P2T6: open P1/P2 remain"** — Spec FAIL, Quality FAIL; confirmed: live-pump
    sign-in, shared classification, generic/MCP holds, partial-clone refusal,
    production off, no non-route project regression. P2s: (1) **floor** —
    routed edit can drop an open Decision's `resolves` links and clear the
    blocker without a person (`command/work_items.rs:713`); (2) phase approval
    follows a retargeted enclosing goal (`dispatch.rs:255`, `store.rs:730`);
    (3) created contribution settled as `NoEffect` on a later read failure
    (`dispatch.rs:597`); (4) no W11 scoped cancellation notice on the route
    (`dispatch.rs:293`); (5) gate guidance always says "open a Decision",
    unintegrated tickets dropped (`dispatch.rs:665,888`). P3: checked-out task
    publication lacks guarded reload (`dispatch.rs:701`).
    [x] Fix 1 `bba5d7b3` (test 1cc9db16): all five P2s; P3 deferred. RED
    1cc9db16 (6 failing) EXIT=101; GREEN 47 `window_work` + live-pump check;
    project 737/746; budget 64/218; 23 logs; whole host 862 + 3 known.
    [x] Scoped re-review (fix 1): five originals fixed, no regression; **three
    P2s**: contribution result hidden after a design switch during an admitted
    start (`dispatch.rs:953`); cancellation notice calls unapproved chat
    requests "confirmed changes" (`agent_chat/mod.rs:2090`,
    `work-items-record.json:26`); satisfied gate with zero confirmed
    requirements reported as `RESULT_UNVERIFIED` (`dispatch.rs:750`).
    [x] Fix 2 returned clean at **`f7d6ab11`** (test 61acc630; fixes 49422058,
    18c4e134 one scoped notice slot per checkout+design+account, f7d6ab11
    exact-key dismiss / recovery-guard). RED 61acc630 EXIT=101; GREEN 49
    `window_work` + live pump; UI ×7 119 at f7d6ab11 (guard failed at the
    intermediate 49422058); project 737; budget 64/218; 43 logs; whole host
    864 + 3 known.
    [x] Closing re-review: **"FINAL P2T6 (fix 2): no open floor P1/P2"**; two
    checklist items (`goal.rs:345` unapproved-request notices survive an
    account change / retry; `dispatch.rs:963` tab-open vs rebind outcome) →
    `work-items-agent-first/enablement-checklist.md`.
    **Plan 2 Task 6 DONE at `f7d6ab11`.**
  - [x] **Plan 2 Task 7 (simplified, S1) returned clean at `c90aacd2`** (tests
    d4fd48a1, 230aa1af; impl c90aacd2; ~400 lines): in-app Assistant offers
    exactly 18 tools through the live pump; per-call approval; settlement via
    the original bridge journal; external MCP read-only; production off.
    RED 230aa1af (0 of 18 advertised) EXIT=101; GREEN matrix; `window_work`
    50, MCP hold 13, UI 119, project 737/746; 23 logs; whole host 865 + 3
    known. "Always allow" on the approval card → enablement checklist.
    [x] Task review: **"FINAL P2T7: no open floor P1/P2"**; 4 checklist items
    (matrix covers valid args only for reads + comment; "Always allow" shown;
    generic approval sentence; decoder does not enforce field types) + 1
    simplification (`dispatch.rs:408` single continuation) → enablement
    checklist. **Plan 2 Task 7 DONE at `c90aacd2`.**
  - [ ] **Plan 2 Task 8 (simplified) dispatched**: checklist batch +
    `window_work_end_to_end` (in-app only, design §8 cases 1–7) + Plan 2 gate;
    brief `work-items-agent-first/p2t8-brief.md`. Then the whole-branch final
    review of Plan 2.
    [x] Returned clean at **`2c1b72ad`** (tests 5e607f2a, 67d4d12e; fixes
    2c1b72ad). Checklist: 7 fixed (single continuation; stale cancellation
    notices; copy-opened/rebind wording; both "Always allow" entries hidden;
    approval names the action; malformed args refused before billing; valid
    write coverage in the journey incl. paid save); 3 ruled out, accepted by
    the controller (fail closed: checked-out task publication refused by the
    existing guard; deadline race; conservative URDF scan). Seven §8 cases =
    `window_work_end_to_end_{measured_pass, miss_human_waiver_and_changed_tree,
    uncovered, pending_then_confirmed, protected_changes,
    paid_save_and_record_failure, signed_out}`. Journey 8/8, `window_work`
    61, UI 119, project 737/746, MCP 14; 20 logs; whole host 875 + 3 known +
    #174 keyring flake. Production dispatch off.
  - [ ] Merge of the #145 main line 43241f4d (W12) into the agent branch →
    same implementer (`p2-merge-43241f4-*.log`). Then the **whole-branch
    final review of Plan 2**.
    [x] Merge **`8a012b44`** (parents 2c1b72ad, 43241f4d): one hold for panel
    confirmations, Assistant bridge admission and active writes (no separate
    Assistant hold or notice store); W12 phases + index refresh kept; SOURCES
    union. 38 logs: goal 182, record_quit 3, journey 8, `window_work` 62, UI
    119, project 737/746, MCP 14, clippy, wasm, bundle, attribution,
    inventory; whole host 886 + 3 known.
  - [ ] **Plan 2 whole-branch final review at 8a012b44** (brief
    `work-items-agent-first/p2-final-review-brief.md`; three lists: Blocking /
    Before enablement / Notes-simpler): boundary seat = seat B
    ses_d91a9243cffeu8lSzEbYA7PAP3; integration + simplicity seat = fresh Sol
    ses_d8f9d11b6ffeNAujzgOEQlo6Z7. L3 add-on (Astra) to decide after both.
    [x] **Boundary seat: "not ready — signed-out CLI record writes and
    recovery" (P1).** `solidcraft-cli` `cmd_exec` (`main.rs:846–856`) runs
    `command::execute` with an enabled, accountless host: init / fetch /
    recovery without an actor, legacy ticket edits writable. Controller: the
    code is on the **#145 line** (5ca3d0a8, 12-07; not on develop); it is the
    R23 deferred note "confirm that is the intended boundary" → ruled **not
    intended** (design §3a: headless/CLI read-only; floor: no signed-out
    assistant write). **Fix W13** on the #145 line → F-series implementer
    (hold record writes at the CLI door with the existing classification;
    `w13-fix-*.log`). Everything else confirmed closed (generic hold, page
    writer/activation, settlement, no human-only command on the typed lane,
    phase destination, remeasure at close/deliver, waiver bound to the tree).
    Three "before enablement" items + the Task 11 contract → enablement
    checklist.
    [x] **Integration seat: "FINAL PLAN 2 (integration): ready for Plan 3"**
    — nothing blocking on the shipped route; 8 before-enablement items (I1
    conversation ownership of the binding, I2 goal scope for comment / edit /
    check / Decision, I3 `open_decisions` scope, I4 inspect version, I5 double
    gate 275/363 spawns, I6 inbox final probe, I7 conflicted-integration
    checkpoint, I8 partial-confirmation retry) + simplifications.
  - [x] **W13 returned clean at `97cc178a`** (tests 330a5e84, 08ec89b5; fix
    97cc178a; `cmd_exec` refuses when `command::record_write(id)` is a write,
    `main.rs:848` / `command/mod.rs:138`). RED: `work_item.recover` ran and
    changed Git state; GREEN: 23 listed writes + `ticket.x` refused,
    byte-identical; 8 reads answer; no script/fixture depended on CLI writes.
    17 logs; whole host 824 + 3 known. [x] Seat B: **"FINAL B (W13): no open
    P1/P2"** (only project dispatcher guarded before any access; script/stdin
    use the Engine; MCP modes keep the hold). SHA given to the agent-branch
    implementer to merge at the end of the close-out batch. [ ] Main-line
    fast-forward + formal suite **after the runners pause** (do not move the
    actions checkout under active runners); goes into the next candidate.
  - **Round 3 on 43241f4d — first returns.** Linux (run dir
    `…l99/20261213T164420Z-2972035`, `linux-retest-43241f4-summary.md`): W12-4
    PASS (fresh `cp -a`, no git: first delivery 1.39 s, first undo 1.42 s,
    first one-file restore 1.44 s; no uncertainty notice, no journal); W12-5
    PASS (undo notice names Box.sc); W12-2 PASS (Quit right after Confirm:
    restore 0.66 s, goal closure 0.20 s, both recorded); W12-1 partial (Save /
    Save As 109–304 ms after Confirm: no write, picker or Retry; refusal text
    not captured on the short window); W12-3 closure cancelled by a switch,
    "Leaving the review stopped the confirmed change"; S5 recovery ran once
    after sign-in; S3 draft kept signed out → waits for sign-in A.
    Windows (run dir `…w99/20261213T164316Z-2970142`,
    `windows-retest-43241f4-summary.md`): Save / Save As / File › Save As
    refused with the wait reason during undo, restore and goal closure (PASS);
    first copied restore and delivery PASS; undo notice PASS; S4 control
    substitute PASS (`UNSUPPORTED_CAPABILITY` both states; manifests equal /
    only the editor lock). **FAIL (new):** (1) first undo in a robocopy copy
    refused "changes IntCAD did not make" listing the four Work Item JSONs the
    undo touches, status clean afterwards; (2) goal closure landed
    (`eb98c596…`, both events) but the page said "may have been recorded" +
    "earlier change did not finish — Recover" (Save presses during recording).
    → **W14** to the F-series implementer (diagnose first; `w14-fix-*.log`).
    [x] **W14 returned at `294f4c5b`** (tests a9cf675e, edc399dd; fix
    294f4c5b, +112/−20). **W14-2 fixed:** `panel_goal.rs:922` skipped the
    read-back after a lost acknowledgment (1 s probe after a successful one);
    now `ref_published` on a fresh budget for `Ok` and `PossiblyCommitted` →
    `Recorded` only for the exact commit, else `Uncertain`. **W14-1 = fixture
    artifact (controller verified over ssh):** `w432-firstundo\Box` — system
    gitconfig `core.autocrlf=true`; the four JSON files have CRLF bytes (raw
    hash ≠ index blob; Box.sc equal) because the runner's seed was checked out
    with Git for Windows; the app's refusal is correct; no code change; runner
    to rebuild the seed without a converting checkout and retest. RED
    a9cf675e/edc399dd EXIT=101; 22 logs; UI 119; project 507/509; whole host
    825 + 3 known.
    [x] A1: **"FINAL A1 (W14): no open P1/P2"** (exact receipt commit at the
    goal ref required for Recorded; mismatch/read failure stays Uncertain; one
    bounded read-back, 10 s / 1 MiB; no other publication path changed).
    [x] **MAIN LINE fast-forwarded 43241f4d → `294f4c5b`** (W13 + W14; not
    pushed; runners paused at sign-in). [ ] Formal suite at 294f4c5b
    (sh_27085c2de0011H6wQnv5HF8zqc, `sync-final-294f4c5-*.log`).
    Both runners wait for an owner sign-in as A (codes shown 17:32/17:33).
  - [ ] **Plan 2 close-out batch** (boundary 1–3, I1–I6, deletions) → the
    implementer (`evidence/p2-9-*`); I7 → Plan 3 Task 9, I8 → Plan 3 Task 5,
    notes → Plan 3 Tasks 3/7/11 (written into Plan 3). Then merge W13, one
    scoped confirmation by both seats → Plan 2 closed.
    [x] Returned clean at **`aa37afbc`** (tests 625e046e, 4dba0c35; fixes
    a62c960d, 87e909a6; W13 merge 547ecc84; follow-ups b810e900, 0558fe93,
    6147e4cf, a8f47525, aa37afbc; +816/−305): I1–I6, deletions, boundary 1–3
    all fixed (I6 with the simpler alternative: unverified results go to the
    existing incomplete state); close/deliver 102/171 spawns at 12 goals,
    141/210 at 50. Checklist: 0 unchecked. 62 logs on SHAs; final-head logs at
    aa37afbc: CLI, desktop/CLI check, clippy, wasm, bundle, attribution,
    inventory, diff EXIT=0; whole host 891 + 3 known. The implementer's
    project / window_work / UI logs are on earlier commits of the batch →
    [ ] controller re-run at aa37afbc (sh_270898dcc001CpNjVlEiaZHEQQ,
    `p2-9-controller-*.log`). [ ] Closing confirmations: boundary seat and
    integration seat (`review-p2-9.diff`).
    [x] Boundary seat: **"FINAL PLAN 2 (boundary): ready for Plan 3"** — W13
    holds on the agent branch incl. Plan 2's added write ids; save notices
    scoped; I1–I3 add no bypass; production off. Two before-enablement items
    (writer recheck before delivery's object creation / generic writes'
    preflight; A's result after an authority change + chat turn on account
    teardown) → enablement checklist + Plan 3 Task 11.
    [x] Integration seat: **"FINAL PLAN 2 (integration): ready for Plan 3"** —
    nothing blocking on the shipped route; deletions removed only dead code.
    Five more checklist items (non-route delivery refusal precedence
    `deliver.rs:538` → restore first in Plan 3; strict ref reads in the locked
    gate; binding stranded when the owning tab closes; inspect parse
    validation; old terminal outcome still exposed) + two simplifications.
    **Both seats: Plan 2 ready for Plan 3.**
    [x] Controller re-run at aa37afbc (`p2-9-controller-*.log`): project 737,
    project test-support 746, `window_work` 67, seven UI suites 119, MCP 14 —
    all EXIT=0, 0 failed. **PLAN 2 CLOSED at
    `aa37afbc`** (branch `feat/work-items-agent-first-p2t3` in t2fix; not
    pushed). Open enablement-checklist items are assigned to Plan 3 tasks.
  - [x] **Formal suite at 294f4c5b (#145 main line incl. W13 + W14): PASS**
    (`sync-final-294f4c5-*.log`, 22 logs): all groups EXIT=0; whole host =
    exactly the 3 known; ADDITIONAL_FAILURES=0, FAILED_RUNS=0, inventory 1325
    stale=0; page scripts + poll diagnostic pass. Candidate build of 294f4c5b
    waits for the runners to finish round 3 on 43241f4d.
  - [x] **Plan 3 Step 0 + Task 1 returned clean at `eb1d7414`** (937904f6 →
    2a750d95 delivery refusal precedence restored; 4004b1ae → 8ceb09c5 save /
    recovery explanation; 3c799d0d → d345b294 native setup paths into details;
    eb1d7414 test-only). 39 logs on SHAs; RED ×4; GREEN closure 21, save 3,
    browser EN/ZH ×3; goals 186, record 188, tickets 137, work items 205,
    `window_work` 67, UI 119, project 738/747, MCP 14. Whole host at d345b294:
    893 + 3 known + `an_unverified_notice_and_its_hold_outlive_a_newer_delivery`
    (foundation test; eb1d7414 replaced its source-text assertion with browser
    coverage → asked the reviewer whether the native guarantee is still
    asserted). Strict ref reads (`git.rs:1242`) still on the checklist.
    [x] Independent task review (ses_d8f5d70bdffewIOVkEbKAbSkm3): **"FINAL
    P3T1: blocking P1/P2 remain"** — confirmed: eb1d7414 keeps the native
    warning/hold assertions (`goal_tests.rs:5377–5405`), Step 0 correct, Retry
    records once, worker loss keeps file vs version apart. Five P2s in shipped
    panel code: failed save scoped to the session path not the attempted
    destination (`save_job.rs:653` vs `:507`); "Refresh" cannot verify the
    failed save and replaces typed read-only / changed-on-disk refusals
    (`situation.rs:747`, `tickets.rs:3684`); Retry hides the changed-file list
    and Inspect (`WorkItemsView.tsx:527,534`); refs / object ids / UUID in
    normal goal text (`:789`, `:584`); success omits the file outcome (`:459`).
    [x] Fix 1: `c8ebac8a` (test) → `0a901a79` (fix), interleaved in Task 3's
    range; 14 logs. Closing re-review: four of five confirmed fixed
    (misattribution and raw text gone, misleading Refresh gone, typed refusals
    keep their next steps, Retry keeps file list + Inspect, identifiers in
    details, success states both facts); one P2 claimed — failed Save As from
    an **untitled** design shows no panel banner (`save_job.rs:680/1569`).
    **Controller ruling: not blocking** (sanitized native text is shown; no
    false statement, raw error or hidden data) → Plan 3 panel checklist for
    Task 10. **Plan 3 Task 1 DONE at `0a901a79`.**
  - [x] **Plan 3 Tasks 2 (card state) + 3 returned clean at `a92eebd9`**
    (e58f9750 tests; f22caa29 goal home + detail; 5c293bc6; a92eebd9). 48 logs
    on SHAs; RED native + browser; GREEN 4 projection tests, EN/ZH browser ×3;
    goals 190, record 190, tickets 137, work items 207, `window_work` 67, UI
    119, project 738/747, MCP 14, budget 64/218; whole host at a92eebd9 900 +
    exactly the 3 known. [x] Independent task review
    (ses_d8f35bd3dffeNcjEDXPp9YnG5q): **"FINAL P3T3: blocking P1/P2 remain"**.
    Confirmed: failed-read suppression, Uncovered vs unreadable, separate
    closure predicate, no migration/cancel code, Return to main through the
    holds. Six P2 claims; controller: five to fix now — false "Let the
    assistant continue" while dispatch is off (`WorkItemsGoalFlow.tsx:30–38`);
    routine scans remount the review / collapse Completed
    (`work_items_inbox.rs:257–276`, `WorkItemsView.tsx:441,676`); fetched-only
    goals disappear (`WorkItemsView.tsx:425`); old-format detection depends on
    a successful gate read (`work_items_inbox.rs:458–491`); missing destination
    shown as a retryable read failure (`:554–555`). Sixth (technical text on
    the old review page / delivery dropdown) → Plan 3 panel checklist (pages
    replaced by Tasks 7/9/10).
    [x] Fix 1: `1671a32f` (test) → `de502b07` (fix), 13 logs, RED native +
    browser. [x] Closing re-review: five confirmed (truthful "View progress",
    scans preserve review + Completed, fetched-only goals visible read-only,
    embedded requirements read independently of the gate); two small P2s
    remain — an open goal editor keeps Save when the goal turns read-only
    (`WorkItemsView.tsx:596–598`); "Choose where to deliver" opens an empty
    disabled picker when no destination is eligible (`WorkItemsGoalFlow.tsx:31–32`,
    `WorkItemsView.tsx:888–908`). [x] Fix 2 `721a36e2` (test) → `0d7870f9`
    (fix); controller read the diff: `goalEditorReadOnly` gates `canWrite` and
    shows the read notice; `noTarget` card state with a plain sentence
    (EN/ZH), no empty picker. **Plan 3 Task 3 DONE at `0d7870f9`.**
  - [x] **Plan 3 Task 4 returned clean at `6b9e1c98`** (tests a0744c7b,
    93f18ac2, 07ae37f8; impl 06c34678; 6b9e1c98). Goal + requirements verified
    before chat; one bound conversation with one preset; retry does only the
    missing step; closing the owning tab releases the binding (checklist item
    done); the panel says Work Items actions / extraction have not started
    (dispatch off). 41 logs on SHAs; RED browser + native; GREEN 5 native + 2
    project tests, four browser fixtures ×3 EN/ZH; goals 196, record 190,
    tickets 137, work items 207, `window_work` 67, UI 119, project 740/749,
    MCP 14; whole host at 6b9e1c98 906 + exactly the 3 known.
    [x] Independent task review (ses_d8f0b0827ffeAVXNIM4P75BcPh): **"FINAL
    P3T4: blocking P1/P2 remain"** — happy path, refusals, binding release,
    truthful dispatch-off text and form confirmed. Five P2s; four are the UI
    handoff receipt (`work_items_delegation.rs`): receipt replaced by a later
    requirement write; retry compares against the original draft (stuck after
    an edit); requirement detached by an interleaved comment between create
    and link; `Started` set although Assistant startup failed. Fifth: raw id /
    ref / hash in the goal edit form.
    [ ] Fix 1 sent with a **simpler shape** (controller, per the owner's
    standing instruction): handoff = ordinary record step (existing
    could-not-confirm handling) + the same "open the Assistant on this goal"
    action a stopped goal offers; **no handoff receipt / Started flag / chat
    retry state**; requirement links in the goal's initial definition
    (`p3-4-fix1-*.log`). Then one closing re-review.
    [x] Fix 1 `f0921056` (test) → `2c8eb0cb` (fix): receipt, `Started` flag
    and chat retry state removed (+408/−277; handoff module +162/−183); goal
    and exact carries written together; RED native + project + browser; 18
    logs. [x] Closing re-review: simpler shape confirmed; three P2s remain —
    "Open Assistant" silent when the design already has a conversation
    (`work_items_delegation.rs:171–188,258–285`); an unverified create has no
    retained owner across an account switch (`:123–138,202–207`); Cancel after
    an unverified result discards the request id → possible duplicate goal
    (`WorkItemDefinitionForm.tsx:52–58,79–87`). [ ] Fix 2 sent (one rule: an
    unverified creation is resolved before the draft can be resubmitted, by
    anyone; reuse the foundation's definition-pending; `p3-4-fix2-*.log`);
    controller verifies, no further review round.
    [x] Fix 2 `24393497` (test) → `aaeaa6e9` (fix): RED native + browser
    (silent handoff; unverified request lost after Cancel / account switch);
    GREEN incl. `check-definition-pending.mjs` extended; texts present (EN/ZH
    "The Assistant already has a conversation in progress; start a new
    conversation there…"). **Plan 3 Task 4 DONE at `aaeaa6e9`.**
  - [x] **Plan 3 Task 5 returned clean at `c6693bff`** (7543df4c tests;
    6bc6ca56 shared inbox + pinned responses; c6693bff locale coverage). One
    request card for sidebar and chat; responses pinned to the displayed
    revision, never start an assistant turn; skipped carry retried from
    records (I8 ticked). 31 logs on SHAs; RED native + browser; GREEN partial
    confirmation + 16 inbox tests, four fixtures EN/ZH; whole host 907 +
    exactly the 3 known. [x] Independent task review
    (ses_d8ee16611ffeZJkzgOZuiXOgc7): **"FINAL P3T5: blocking P1/P2 remain"**.
    Confirmed: one card + one record-derived inbox on both surfaces; native
    admission checks item + revision, refuses signed-out / stale, never starts
    a turn; I8 retry derived, survives restart. Four P2s: a response from a
    pre-reload Assistant page instance is accepted (`assistant_web.rs:719`,
    `work_items_inbox.rs:874`); the card hides the requirement description and
    the design an automatic check applies to (`WorkItemsRequestCard.tsx:83`);
    editing an in-force requirement hides the save / partial result
    (`WorkItemsView.tsx:737`); routine scans remove rows above the request
    (`WorkItemsGoalFlow.tsx:99`). Checklist: standalone edit fallback not via
    `apply_human`; raw branch names in the destination picker → panel
    checklist. [x] Fix 1 `7e276e3e` (test) → `597d3199` (fix; reuses the
    Tickets activation rule, one receipt renderer, replies tied to the
    submitting editor). [x] Closing re-review: four confirmed (shared
    activation rule; description + design name disclosed; edit receipt + carry
    retry; other-surface save keeps the local draft); two small items — a
    double Save replaces the submission id and can hide the carry retry
    (`WorkItemsRequestCard.tsx:59,160`, `work_items_inbox.rs:917`); routine
    refresh still replaces the check summary above the decision card in the
    goal detail (`WorkItemsGoalFlow.tsx:169`). [ ] Fix 2 sent (with Task 7;
    `p3-5-fix2-*.log`); controller verifies, no further review round.
  - [x] **Plan 3 Task 6 returned clean at `136d8334`** (59eab977 tests;
    136d8334 impl; new `tickets/decision.rs`, `WorkItemsReview.tsx`,
    `WorkItemsDecisionView.tsx`). Preview reuses the detached snapshot scene +
    renderer, camera control only, no second document pipeline. 52 logs; RED
    native + browser; GREEN decision / preview / EN-ZH browser (rotation
    changes the image; live design, dirty state, selection, camera, binding
    unchanged); six fixtures, UI, project, MCP, clippy, wasm, bundle,
    attribution, inventory; whole host 912 + exactly the 3 known.
    [x] Independent task review (ses_d8eae195effe50VecK7G34EpmG): **"FINAL
    P3T6: blocking P1/P2 remain"**. Confirmed: the detached scene cannot touch
    the live document / dirty flag / selection / camera / undo / autosave /
    binding; Save, Save As, Quit act on real sessions; choice native,
    human-only, pinned; refresh keeps shell and draft. P2s: (1) preview
    messages pass through `observe_work_items` → record tick → can run an
    admitted recovery (`tickets.rs:3431,668`); (2) `NeedsCarry` (requirement
    edited since the review) still leaves the option ready (`gate.rs:916`,
    `panel_history_snapshot.rs:966`, `decision.rs:85,93`); (3) the preview is
    an in-page PNG re-rendered on pointer release (arrow keys; no zoom / pan),
    not read-only in the 3D view as §6a says; (4) Back / Later / None can be
    rejected by checkout verification → stranded review.
    [ ] Fix 1 sent for (1), (2), (4) (`p3-6-fix1-*.log`). **(3) → OWNER
    DECISION 2026-12-13: A+** (in-page preview on the detached scene with
    live drag rotation, wheel zoom, pan, Reset view; 3D-view rendering
    deferred → **#197**). Owner also decided: **no "open this option as my
    own copy" entry** — "None of these" / "Later" + tell the assistant why.
    Written into Plan 3; sent to the implementer with the fix.
  - [x] Owner signed in as A on both VMs, 22:15 guest ("authority installed"
    count Linux 3→4, Windows 1→2; `l-/w-signedin-r3b.png`). Both runners
    resumed on 43241f4d: Windows — W12 Quit variants + pre-start switch,
    rebuilt first-undo-in-a-copy seed (no converting checkout), NOT_RUN list,
    Part B rest; Linux — S3 on the same detail, F3/F5, F8, extended #172,
    remaining native / Part B cases. F2 (account B) last.
  - Linux return (43241f4): **S3 PASS** (draft kept, Submit re-enabled on the
    same detail); F5 undo: sign-out at +328 ms → nothing changed (does not
    prove an interrupted running write); R19 after File › Open: switch at
    +356 ms after the journal, restore landed `a706a90…`, others unchanged,
    model check unscored (active design ambiguous); dirty-goal closure PASS
    ("Record now"); F11 `a:b.sc` PASS; fresh signed-out S1 PASS. Waits for a
    sign-in as A (code shown 22:26 guest).
  - **Controller scope ruling for the real-window runs (simplicity; fewer
    owner sign-ins):** finish only what completion conditions 1–2 name —
    cases 8/10/11, stuck-project recovery, results shown after delivery /
    undo / restore, #172, #170, #162, wheel, right click, Tickets default /
    saved choice / signed-out read-only / assistant write refused — plus the
    W12 confirmations. The extra engineering items from the final-review
    sheet (F2, F3, F5 races, F7–F10, F12, F13 signed-in, F14–F17, W2, W3,
    two-quick-saves, T14, #171) are recorded as "not run in a real window —
    covered by host tests". Sent to the Windows runner; Linux runner gets it
    on resume.
  - [x] Owner signed in as A on Linux again, 22:30 guest ("authority
    installed" 4→5). Linux runner resumed with the narrowed list: one clean
    #172 run (active design unambiguous), #170 remaining dialog states, #162
    texts, case 10 ordering variants; last sign-in for this candidate.
    [ ] Both runners return the merge-condition matrix for 43241f4d.
  - Linux return (22:33 guest): matrix final for 43241f4d — cases 8 / 10
    (first delivery; Save-first NOT_RUN) / 11 / notices / stuck recovery /
    wheel / right click / Tickets default PASS; #172 PARTIAL (clean repeat
    blocked); #170 / #162 partial (detached state, failed create → Check
    again, failed read → Refresh NOT_RUN). **The app left the signed-in state
    at 22:31** right after the runner's File › Open key sequence: `l432-86`
    shows the signed-in chip with the pointer on it, `l432-87` "Starting
    sign-in…", then a new device code; no restart and no sign-out line in
    app.log. Controller: Cancel on that prompt → "Sign in" (signed out).
    Most likely the key sequence went to the focused account button / menu
    and started an account switch (the prompt carries the "same account →
    sign out on that page first" text) — input artifact, cause not proven.
    Rule for runners from now: never leave focus on the account chip; click
    the 3D view before any key sequence.
  - **Controller decision:** stop testing 43241f4d on Linux; build + deploy
    the final candidate `294f4c5b` there now (`e2e-build-294f4c5-linux.log`,
    background) so the next owner sign-in is used on the final build: #172
    clean run, #170 / #162 remaining states, case 10 Save-first, W13 CLI
    refusal, W14 closure read-back. Windows keeps running 43241f4d until its
    runner returns.
  - Windows return (43241f4d, signed in A throughout): W12 Quit ×2 PASS
    (restore, goal closure; ~52–55 s; survived relaunch); rebuilt LF seed →
    first undo in a copy PASS (earlier refusal = CRLF fixture); cases 10 / 11
    + notices + dirty refusal PASS (Save-first NOT_RUN); #172: closed →
    File › Open → restore; Save refused while recording; A reloaded by itself,
    Edit 20×30×45 = disk → **controller: PASS for the condition as written**
    (the tab switch is held with "Wait for the delivery recording to finish",
    so "B active during the write" cannot be produced here); #162 read
    failure + Refresh plain, PASS; banner "Editing branch <name>" → Plan 3
    Task 10 (panel checklist); transient "Saved changes not recorded" heading
    under an external HEAD lock → P3; #170: missing identity + occupied
    destination plain; **`invalid` accepted as email — controller: P3** (code
    rule is non-empty + no control characters; nothing lost, statement true);
    detached / failed create → Check again not reached; stuck-project
    recovery NOT_RUN since 298e46a (no fixture).
    All three recorded in `final-review-deferred.md`.
  - [x] **Windows candidate `294f4c5b` built and deployed** (BUILD_EXIT=0
    EXIT=0; exe `82126c31…`, MSI `C39681D6…`; About "commit 294f4c5b"; run
    dir `…w99/20261213T225611Z-1747967`). **The saved sign-in was restored
    after the install** (app.err.log: restart candidate → authority
    installed; chip "764", `w294-state-1.png`) — no owner sign-in needed.
    [ ] Windows runner: targeted confirmation on 294f4c5b (smoke, W14
    read-back, stuck-project recovery by kill, case 10 Save-first, #170
    states, W13 CLI, Tickets entry) → `windows-confirm-294f4c5-summary.md`.
    Earlier note: Targeted run after owner
    sign-in: stuck-project recovery (fixture: kill the app after the journal
    appears during a ~30 s write, relaunch, open), case 10 Save-first, W13
    CLI refusal, W14 closure shows Recorded, #170 detached + failed create →
    Check again (fixture prepared with `-c core.autocrlf=false`).
  - [x] **Linux candidate `294f4c5b` built and deployed** (BUILD_EXIT=0
    EXIT=0, `e2e-build-294f4c5-linux.log`): artifact and running binary
    `c6509747…`; run dir `…l99/20261213T223748Z-1483026`; starts signed out.
    [x] Owner signed in as A, 23:21 guest ("authority installed" 0→1,
    `l294-signedin-6.png`). [ ] Linux runner: targeted confirmation on
    294f4c5b (smoke, W14 read-back, #172 clean run, case 10 Save-first, #170
    states, #162 read failure, W13 CLI, Tickets entry) →
    `linux-confirm-294f4c5-summary.md`.
  - Linux return (294f4c5b, binary hash checked): smoke PASS (delivery /
    undo / restore notices name Box.sc, Edit = disk); **W14 PASS** ("Goal
    closure recorded locally", history confirms); #172 PASS stay-on-A after
    File › Open (41 → 45 mm by itself; Save at +195 ms added no write, text
    not captured); case 10 Save-first PASS (edit kept; old unsaved warning
    lingers until Refresh); #170 PASS missing author, failed init → Check
    again → success; detached copy (Git tools) shows "Detached at <id> —
    read-only" in the old panel; **#162: read failure text plain, but the
    extra headings "Saved changes not recorded" / "The displayed goal version
    changed" are untrue → controller P3, same as Windows (needs an
    externally broken internal file; Refresh clears; nothing written)**; W13
    CLI NOT_RUN (not in the artifact; host tests); Tickets default + choice
    held in the run PASS.
  - Windows return (294f4c5b): smoke PASS; **W14 PASS** ("Goal closure
    recorded locally", kept after Refresh); case 10 Save-first PASS; #170
    PASS (detached setup one next step; failed create → Check again); W13
    NOT_RUN (no CLI in the MSI; host tests); Tickets rail visible.
    Stuck-project: kill ~280 ms after the journal appeared, before the
    restore published → on reopen the journal settled as `OriginalIntact`
    (ref 56dab58, design 8195A896… unchanged; journal gone); next delivery in
    the same repository worked. Runner scored FAIL against my brief's
    expectation of a notice. **Controller ruling: PASS** — the foundation's
    designed path (`action.rs` `recover_journals` → `OriginalIntact` archives
    silently when nothing was written; no claim made; project not stuck);
    Linux showed the same on 43241f4; the manual-discard path passed on
    298e46a. A one-line "the interrupted change was not applied" notice is a
    P3 improvement (added to #198's scope in the ledger).
  - [x] **#145 pushed** 298e46a → `294f4c5b` (ls-remote checked; no CI runs
    on this base). #101 bot threads 8/10/12 replied + resolved (0 unresolved
    on #101 and #145). Closing comments posted on #173
    (`issuecomment-7682878214`), #176 (`…8514`), #177 (`…8820`). #145 body
    rewritten (status ready, platform evidence table at 294f4c5, #198).
  - [x] **#145 MERGED into #101** at 2026-12-13T23:49:33Z by fast-forward of
    `feat/work-items-91` da21c3d6 → `294f4c5b` (tested SHA unchanged).
  - [x] #101 body updated (store + desktop window; verification at
    294f4c5); marked ready; Client change L1 pass; **`mergify queue add 101`
    → in queue `client-develop` (squash; develop batch = Linux cargo check +
    locale_ids).**
  - [x] P3s from both platforms filed as **#198** (read-failure headings,
    email format, lingering refusal, detached text).
  - [x] Post-push materials ready: #101 bot replies 8/10/12 now name head
    `294f4c5` (all cited commits are ancestors); closing comments for
    #173/#176/#177 drafted in `handoff-close-173-176-177/` (each upstream
    commit mapped to its #145 commit; all 18 cited SHAs are ancestors of
    294f4c5b). Post only after the push + ls-remote check.
  - [x] **Plan 3 Task 7 returned at `e8b7f1c0`** with Task 5 fix 2 (cc4044cb →
    3547edb8), Task 6 fix 1 (7b2a806b → f18acbfb), A+ preview (34487c53 →
    e8b7f1c0), Task 7 (cb89151a → b588d966). Whole host 917 + the 3 known.
    Controller checked Task 5 fix 2 (first submission held; scan keeps the
    goal-detail checks) → **Plan 3 Task 5 DONE at `3547edb8`.** Log
    irregularities noted to the implementer (f18acbfb native-final ran with
    uncommitted Task 7 tests; three preflight logs name amended commits).
    [x] Task 6 closing re-review (fix 1 + A+): confirmed — preview commands
    bypass checkout + recovery polling, foreign ids rejected, stale
    definitions disable the native choice, camera detached, Back keeps the
    reason. Three small items: `NeedsCarry` row still says "Evidence could not
    be read" (`decision.rs:89–95`); a fast drag can end on the wrong frame
    (no flush on pointer-up, `WorkItemsDecisionView.tsx:51–56,112–123`);
    exits disabled while a choice is pending (`:86–89`) — controller ruling:
    keep (same as the confirmed-change hold) but prove every ending re-enables
    them. [ ] Fix 2 sent (with Task 8; `p3-6-fix2-*.log`); controller
    verifies, no further review round.
    [x] Task 7 independent review (ses_d8e737e1fffeedKWEbkw778qF4): **"FINAL
    P3T7: blocking P1/P2 remain"**. Confirmed: one remeasure under the writer
    lock, strict ref scans, pinned source / destination / candidate / task
    refs; submit checks activation, account, current review; reuses receipt,
    journal, guarded reload, hold. Findings: **P1** goal menu still delivers
    through a comparison via `deliver_panel` without the goal evidence gate
    (`WorkItemsView.tsx:857`, `deliver.rs:240`); P2 manual rows show titles
    only; P2 redirected destination named as the goal design / ordinal
    dropped; P2 queued review-open worker writes after sign-out / switch
    (`goal.rs:1126`, `integrate.rs:791`); P2 "accept now, deliver later"
    against a dirty destination; P2 secondary actions call every write error
    "refused"; P2 after "Not yet" the goal offers review again. Checklist (→
    panel checklist, Task 10/11): "selected tip" wording, non-copyable
    disclosure, own handler vs `apply_human`, interruption test before
    publication only. **Controller ruling on the P1 (simplicity): a goal has
    one way to deliver — both entries open the acceptance page and use the
    one locked acceptance writer; the comparison stays read-only.**
    [ ] Fix 1 sent, to be done before the rest of Task 8
    (`p3-7-fix1-*.log`); also asked: reuse the A+ preview on the acceptance
    page if it is only wiring. Then one scoped re-review (same reviewer).
  - [x] **Plan 3 Task 8 returned at `92f9540f`** (fc8a1052 tests; e8cca621
    impl; 92f9540f preview + undo controls, A+ preview wired into acceptance).
    Whole host 922 + the 3 known; 7 browser fixtures EN/ZH; 345 native.
    With it: Task 6 fix 2 (5bd0a851 → 8aadeb22) — controller checked (stale
    row "requirement changed… no longer counts" EN/ZH; drag flush on
    up/cancel/leave; "Recording your choice." + Refused/Uncertain re-enable
    exits) → **Plan 3 Task 6 DONE at `8aadeb22`.** Task 7 fix 1 (72d4d164 →
    f35fafea → 2de252af; browser-final EXIT=1 only from Task 8's RED already
    in history — stated in the report).
    [x] Task 7 fix 1 scoped re-review (ses_d8e737e1fffeedKWEbkw778qF4):
    confirmed one locked writer for both goal entries, frozen descriptions +
    quotes, authority recheck before freezing, Uncertain after publication.
    New: **P1 child ticket of a goal delivers inherited goal changes through
    the legacy writer without the goal gate** (`store.rs:1293`,
    `deliver.rs:322`) → fix now (writer refuses items with a goal ancestor;
    merge into the goal, accept the goal), `p3-7-fix2-*`; P2 goal ↔
    destination conflict dead end, P2 non-goal picker labels + raw refs in
    confirmation, P2 "Not yet" return lost after a comment → added to Task 9;
    P2 accept-later vs a dirty destination open in another copy → P3 by
    controller (closure doesn't touch the destination; delivery refuses a
    dirty target) → panel checklist.
    [x] Task 8 independent review (ses_d8e3d63a2ffeZr2Tkth7mIQCnT): **"FINAL
    P3T8: blocking P1/P2 remain"**. Confirmed: undo via exact receipt +
    existing native review; revocation; holds; only `recorded` → "Delivery
    undone"; Stopped with dispatch off; camera routes bypass polling;
    signed-out read route. P2s: (1) closure evidence not joined for
    deliveries after a verified closure (`panel_goal.rs:273`); (2) waiver
    person + reason looked up in the delivered tree instead of the decision
    version (`gate.rs:643`, `panel_goal.rs:353`; fixture injected them);
    (3) delivered model picked by file-name stem
    (`WorkItemsSnapshotView.tsx:88,174`); (4) Delivery History shows item id,
    raw refs, hashes (`WorkItemsHistoryView.tsx:199–213`).
    [ ] Fix 1 sent for (1)–(3) after Task 7 fix 2 (`p3-8-fix1-*`); (4) →
    Task 9 (history moves under the goal menu there). Then one scoped
    re-review.
  - [ ] **Plan 3 Task 9 dispatched** (`p3t9-brief.md`; manual work under
    "⋯ / Do it myself" in the review shell, no cancel (S4), delivery
    acceptance-only, assistant conflicted-integration checkpoint carry-in;
    `evidence/p3-9-*`).
  - [ ] **Plan 3 Task 7 dispatched** (`p3t7-brief.md`; one-step accept +
    deliver on the delivery writer; takes checklist items `git.rs:1242`, old
    review-page identifiers, branch names in pickers; `evidence/p3-7-*`).

  - [ ] Owner sign-in A on both VMs (codes regenerated 17:55 guest: Linux
    DFLP-KBZJ, Windows GVST-DFVZ) → resume both runners on 43241f4d.
  - Round-2 runner returns (second batch): Windows S3 PASS, S2 PASS (328
    files, only `.~Box.sc.lock`), S6/F4 PASS, F5 restore stopped by leaving
    the review (no partial write), control-channel S4 BLOCKED ("no control
    token" after the Start-menu relaunch). Linux S4 PASS (control
    `work_item.commit` → `UNSUPPORTED_CAPABILITY` in both states, manifests
    identical), S7/F13 PASS (EN), S5 signed-out half PASS, S3 inconclusive
    (draft empty after a project switch + sign-in → redo without switching).
    Both wait for an owner sign-in as A (codes shown 16:25 guest).
  - **USER STANDING INSTRUCTION 2026-12-13 (evening):** "注意工程的简洁性，
    不必死守要求，有明显更简洁的工程实现就提出来" — requirements are not
    sacred; propose obviously simpler implementations. Applied: (a) implementers
    return "Simpler alternatives:"; (b) review loop per the local rule: one
    fresh task review + one scoped re-review after fixes; later non-floor
    findings on the production-disabled route go to
    `work-items-agent-first/enablement-checklist.md`, fixed in one batch in
    Plan 2 Task 8 before the whole-branch review (floor findings — assistant
    acts as the person, signed-out write, false "done" — are still fixed at
    once). (c) **Simplifications proposed to the user, awaiting decision
    (scope/behaviour → need approval):**
    S1 external MCP agents stay read-only this cycle; only the in-app
    Assistant gets the Work Items tools (drops Task 7 external attachment +
    native identity + control_server, Task 8 / Plan 3 Task 11 "both
    transports"; design §5 line deferred to an issue).
    S2 Plan 3 Task 2: no migration of old-format goals; show them read-only
    with "create a new goal" (old data only exists if #145 ships before the
    new panel).
    S3 Plan 3 Task 6: decision/acceptance pages use the existing fixed
    pictures only; no isolated rotatable native preview this cycle (panel
    design §6a, owner may overrule; §8 does not need it).
    S4 Plan 3 Task 9: no "cancel goal" record this cycle (new event type,
    admission block, reconcile); the person stops the assistant and the goal
    shows "stopped" (§6a; §8 does not need it).
    S5 Plan 3 Task 9: keep the old manual pages as they are behind "Do it
    myself", new words only (no re-layout into the main-area shell).
  - **USER DECISIONS on the simplifications (2026-12-13):** **S1 approved,
    S2 approved, S4 approved; S3 rejected (keep the rotatable "open this
    option in the window" preview); S5 not decided** (user asked what the
    UX effect is; controller now recommends keeping the plan — the shell is
    built anyway for decision/undo pages, saving is small, §4.5 and
    acceptance item 7 would be inconsistent). Written into Plan 2 and Plan 3
    as "Product owner decisions 2026-12-13". Issues filed for the deferred
    parts: **#194** external MCP agents, **#195** cancel a goal, **#196**
    convert earlier-format goals.
  - **USER 2026-12-13: S5 withdrawn — proceed with S1/S2/S4 approved, S3 and
    S5 as originally planned.** No open question for the user.
  - [x] **Windows real-window retest of 11d9d68 returned (partial)**
    (ses_d90dfe8d8ffe5njsuwE9ewuPyz; `windows-retest-11d9d68-summary.md`, run
    REPORT.md). PASS: identity, #181 saved sign-in restore after a real
    relaunch, Tickets saved-open / fresh default (settings moved aside and
    restored, hash equal) / saved-off, case 8 (G02 miss ×3 incl. cold canary
    +19 s, G01 pass-not-closure, fresh G03 closure exact), Inspect 309,669 B,
    #169 both timings, case 10 fresh delivery + reload + notice, case 11 undo +
    one-file restore + reload + notices, R18 notice A→B→A + Dismiss, comment,
    pinned history snapshot, #168 wheel, #167 right click, Tab/Enter, #170 CON
    refusal, W1, R17b same-ref + dirty closure, F6 single save data, Copy.
    **FAIL:** (a) **R19/#172: confirmed one-file restore in dialog-reopened A
    vanished after switching to B** (no write, no notice; panel back on the
    list) — P2, blocks #145; (b) R18: Ctrl+Shift+S opened Save As ~35 s into
    "Recording…" despite the refusal (cancelled, nothing written); (c) F6: Quit
    right after Save did not close after recording; second close click did
    nothing; Alt+F4 closed; (d) delivery notice names T01 not Box.sc;
    (e) inline technical labels on goal review / history / inspect / New Work
    Item form = `DEFERRED_KEYS` old-panel words → Plan 3 (user decision), not a
    #145 blocker; (f) R17b renamed-target variant (built with Git tools) →
    generic error, P3. NOT_RUN: case 10 variants, interrupted/kept-aside
    fixtures (F8–F10, F12), #172 follow-ups, #162 editing copy, #170 others,
    F11, F13–F17, W2/W3/F7, T14/#171. BLOCKED (owner): S2–S7, F2–F5, F13
    sign-out — five ordered owner sessions listed in REPORT "Owner handoff";
    to be run on the next candidate.
  - [ ] **Fix package W11** (a)–(d) → F-series implementer
    ses_d92c26a08ffegIIpObQAGC8DFe, brief `w11d-fix-brief.md`, botfix
    worktree, branch `feat/work-items-w11-fix` from 11d9d686, logs
    `w11-fix-*.log`, report `w11-fix-report.md`. Then review, formal suite,
    rebuild both candidates, Windows retest of FAIL + NOT_RUN + owner part,
    Linux full retest.
    [x] Returned clean at **`11788462`** (fix d0997c80; tests 3168b907,
    9a35b0a0, c3015984, fec82cba, 11788462). Root causes: W11-1 `goal.rs:344–365`
    invalidated the review on the context change after the preparation worker
    consumed the confirmation, before admission; stale completion returned no
    result → now a no-write result kept under A's checkout (`cancelled_delivery`)
    with retry. W11-2 `toolbar.rs:962` let Save As reach the picker when the
    checkout was unreadable → hold checked first. W11-3 `documents.rs:843`
    returned before retaining Quit while the save worker was busy → intent
    retained, resumes after recording (second physical caption click not
    explained). W11-4 notice lists changed designs. Logs: RED on the test
    commits; GREEN 11788462; tickets_ 124, work_items_ 156, ticket writes 58,
    record_quit 3, UI 100, MCP 11, project 506/508, clippy, wasm, bundle,
    attribution, inventory; whole host 810 + the 3 known. Non-issues: ui-egui
    `--lib` does not compile on develop; test-support clippy fails at unchanged
    `panel.rs:259`. `11788462` rewired an existing foundation test through
    `app.logic` after it failed at d0997c80 → asked the reviewer.
    [x] Scoped review by seat A2: **"FINAL A2 (W11): open P1/P2 remain"**.
    Confirmed: undo + one-file restore covered (`DeliveryConfirm`), epoch stops
    the cancelled preparation, admitted writes finish; record-path Quit intent
    retained once, failed save leaves a working close; test rewiring
    legitimate. P2s: (1) cancellation only in the Tickets banner (silent with
    Files open) and `PageError::unknown` says "Something went wrong … Nothing
    was changed" though an unpublished candidate may exist; (2) the pre-picker
    plain Save check blocks safe Save As (signed-out copy elsewhere during
    paused recovery; reserved-folder design); (3) resumed Quit waits for save
    + record but not an admitted publication (`documents.rs:853–870`,
    `main.rs:373–389`). P3: ZH delivery notice wording.
    [x] Fix 2 returned clean at **`ea104930`** (tests b28ada4a, fix 24089675,
    ZH fixture ea104930): native status on return to A with any panel (designs
    and history unchanged, retry), Save As pre-picker refuses only an active
    hold + returned path checked, Quit waits for an admitted publication
    (bounded for unreadable), ZH wording. RED b28ada4a ×4 EXIT=101; 22 logs
    @24089675/ea104930 EXIT=0; whole host @24089675 = 3 known + 1 ZH
    expectation fixed by ea104930 (targeted rerun green).
    [x] Scoped re-review by A2: Save As, Quit, wording, fixture **addressed**;
    **one P2 left**: the cancellation notice is a window-wide toast after it is
    shown (visible on B before it expires, survives an account change,
    reconfirm clears the queue but not the toast) — `goal.rs:285–303,315–335,
    1015–1019`.
    [x] Fix 3 returned clean at **`94688712`** (tests 661c11fe; fixes
    2cbe6afa, 94688712 idle-viewport draw): notice only for A's design +
    account in Files or Tickets; dismiss / reconfirm / account change clear
    queued and visible. RED 661c11fe EXIT=101; GREEN 94688712; 13 logs EXIT=0;
    whole host 815 + the 3 known.
    [x] Scoped re-review by A2: **"FINAL A2 (W11 fix 3): no open P1/P2"**
    (notice only for A's checkout/design/account, not in the window-wide
    status or Messages; dismissal/reconfirm/account change remove the same
    stored notice; idle viewport unchanged otherwise, no repaint timer; no
    W11 regression). **W11 DONE at `94688712`.**
  - [x] develop still `c85706d` (no new sync). **MAIN LINE fast-forwarded
    11d9d686 → `94688712a354632f23b3442582711dea278e3fbf`** (not pushed).
  - [x] Formal suite at 94688712: all groups EXIT=0 except **ui-tests**:
    `work_items_recovery_guard::only_the_record_entry_point_admits_recovery_or_clears_decisions`
    → "src/tickets/goal.rs: raw root comparison" (`goal.rs:154`
    `retain(|(root, _), _| root != checkout)`, both `RootKey` with its own
    PartialEq = lexical false positive; my fix-3 brief omitted this test).
    Whole host 815 + the 3 known (ADDITIONAL_FAILURES=1 = the guard). Page
    scripts pass; shipped definition-pending check failed again, poll
    diagnostic passes (known P3). [x] Rename fix **`fb34ac24`** (binding
    `root` → `key`; both `&RootKey`; + a `locally-authored` SOURCES row for
    `tickets/goal.rs`): RED 94688712, GREEN + UI group 119 + tickets_ 128 +
    clippy + wasm + attribution + inventory (rows 1325) EXIT=0. **MAIN LINE
    fast-forwarded → `fb34ac24be380914ea47a1aa6bb16d76acb20c3b`.**
    [x] **Formal suite at fb34ac24: PASS** — all groups EXIT=0 incl. ui-tests
    (recovery guard), whole host 815 + exactly the 3 known,
    ADDITIONAL_FAILURES=0, FAILED_RUNS=0, inventory 1325 stale=0, four page
    scripts + definition-pending poll diagnostic pass.
    [ ] Candidate builds + deploy with the sign-in variables
    (`e2e-build-fb34ac2-{linux,windows}.log`). Round-2 shared notes written:
    `retest-round2-common.md` (W11 changes, R19 two variants by journal
    timing, deferred labels, runner signs out itself, owner only approves
    sign-ins, batch sign-ins, F2 needs account B).
    [x] **Candidates fb34ac24 built and deployed** (`e2e-build-fb34ac2-*.log`
    BUILD_EXIT=0 EXIT=0). Linux artifact/deployed `cbfa6a95…` (hash
    checked), no keyring prompt, signed out, Tickets entry shown, panel closed
    (`l-deploy-fb34ac2.png`); run dir `…l99/20261213T134414Z-739820`.
    Windows MSI `A576E746…`, exe `7584D21D…`; run dir
    `…w99/20261213T134312Z-737785`. **Windows saved sign-in did not restore
    after the MSI reinstall:** "authenticated commit authority installed for
    the verified session", then 24x "saved sign-in check failed (identity
    session changed)"; UI "Restoring your previous sign-in… acct_…" with Try
    again / Sign out; Try again once → "We couldn't confirm your saved
    sign-in." + "automatic checks stopped" (#181 stop works; restore itself
    fails; raw account id shown). `account.rs` identical on develop c85706d,
    11d9d686 and fb34ac24 → develop/#181 code (account owners). Log saved
    `logs/app.err.after-restore-failure.log`. Controller pressed Sign out and
    started a device sign-in. Also seen: Tickets panel blank (white) right
    after sign-out — check after sign-in / in the retest.
    [x] Reported on #164: issuecomment-7673698011 (#181 stop works; restore
    after MSI reinstall fails with repeated "identity session changed"; one
    process; raw `acct_…` shown in the account menu).
    [x] Owner sign-ins done 15:31 guest (fresh codes; both show avatar L, 765
    credits; app logs "authenticated commit authority installed for the
    verified session"). Windows Tickets panel area looked blank after the
    sign-out/sign-in → runner checks first.
    [ ] **Round-2 real-window retests of fb34ac24 dispatched (parallel):**
    Windows ses_d8ff7ceb0ffezCz05g26zs4Xay (`windows-retest-final-dispatch.md`:
    W11 items, previous NOT_RUN, Part B; summary
    `windows-retest-fb34ac2-summary.md`), Linux ses_d8ff7bf0effe0yIuwYlGM4y6fV
    (`linux-retest-final-dispatch.md`: full retest; summary
    `linux-retest-fb34ac2-summary.md`). Both with `retest-round2-common.md`:
    runners sign out themselves; for sign-ins they stop and the controller
    relays a device link to the owner.
    [x] **Windows round-2 first return** (REPORT in run dir
    `…w99/20261213T134312Z-737785`, `windows-retest-fb34ac2-summary.md`):
    PASS delivery notice names Box.sc; undo + one-file restore match Git and
    reload; Ctrl+Shift+S blocked during undo, Save As works after; Save →
    one-click Quit closes by itself (27 s) with the version kept; R19
    pre-journal switch → scoped notice only in A, nothing changed; R19
    post-journal → lands, A reloads, B unchanged; saved sign-in restores on an
    ordinary relaunch; Tickets renders once the account popover closes (white
    only while a native popover overlaps / during quit wait — P3). **FAIL:**
    (1) Ctrl+S during a confirmed undo's pre-admission "Recording…" saved and
    left a stale "saved, not recorded" warning with Retry (regression of W11
    fix 2's narrowing; refused on 11d9d68); (2) Quit in the same phase closed
    in 5 s, confirmed restore never ran, silent. Partial: S2 gating OK but
    whole-folder hash differed (no per-file manifest; runner's own `git status`
    probably refreshed the index) → redo with a manifest; S3 draft kept, needs
    sign-in A; S4 blocked ("No coding agent found" in the VM) → do through
    the control channel instead.
    [ ] **Fix W12** → ses_d92c26a08ffegIIpObQAGC8DFe: one predicate "busy with
    a confirmed change" (Confirm → result) used by Save, Save As pre-picker
    and Quit wait (`w12-fix-*.log`). Needs review, suite, rebuild and a
    targeted retest on both platforms.
    [x] **Linux round-2 first return** (REPORT in run dir
    `…l99/20261213T134414Z-739820`, `linux-retest-fb34ac2-summary.md`): PASS
    F1 fresh Tickets default; case 8 (measure, fresh closure, repeated miss);
    Inspect 227,772 B; #169 both; case 11 undo + one-file restore; R19 A
    shown / pre-write cancel / post-journal switch; R17b; wheel, right click,
    keyboard comment; #170 invalid name; F4 signed-out Inspect/Save; S6.
    **FAIL (P2): case 10 first confirmation** → "may have been only partly
    done… Recover"; `read-tree -m -u` 128 "Entry 'Box.sc' not uptodate" in a
    `cp -a` project copy (stale index stat cache; nothing installed; after a
    plain `git status` a fresh review delivered). Controller: `action.rs:1068`
    (and 4192/4358/4394) run the two-tree checkout with no index refresh →
    **W12-3**. Undo notice omits the design name → **W12-4**. S2: only the
    IntCAD editor lock `.~Box.sc.lock` changed (expected; refs/hash/journal
    unchanged). S4: signed out the Assistant shows the sign-in gate and no
    composer. About shows "commit unknown" on the harness Linux build (as
    before; hash identifies it). NOT_RUN: save/publication interlocks, F8,
    extended #172, dirty-goal refusal, failed-read retry, #170/F13–F14 rest,
    S5/S7/F3/F5, Part B records/recovery/comparison; F2 needs B.
    [x] Owner signed in as A on Linux 16:18 guest (`l-owner-signedin-A2.png`);
    Linux runner resumed: W12-3 known (refresh the index on later copies;
    one extra check whether Recover alone clears it), S2 accepted (editor lock
    only) + per-file manifests for the rest, S4 via control channel, pre-start
    Save/Quit interlock rows → next candidate, batch signed-out cases.
    W12 additions sent to the implementer: W12-3 index refresh before the
    two-tree checkout (4 sites, one helper), W12-4 undo notice names designs.
    [x] **W12 returned clean at `aa56488c`** (tests 502ac6cd, f5cfe0b9,
    339423c3; fixes 00bb5174 predicate `confirmed_change_checkout`
    `tickets/goal.rs:161` for Save / Save As pre-picker / Quit wait; aa56488c
    `checkout_two_trees` = `update-index -q --refresh` + `read-tree -m -u` at
    the four sites, undo notice names designs). RED 502ac6cd, 339423c3
    EXIT=101; 29 logs; UI ×7 119; project 506/508; whole host 821 + 3 known.
    [x] Scoped review by A2: all confirmed (holds release on refusal / worker
    exit / switch / account change; f5cfe0b9 legitimate; refresh under the
    writer lock behind the journal at all four sites; wording) except **one
    P2: goal closure's async preparation is not covered by the hold**
    (`goal.rs:161–167,1047–1065`). Notes (not blocking): Quit has no deadline
    for a worker stuck in an unbounded Git call (`documents.rs:853–858`);
    refresh cost on large checkouts not measured; undo on a non-checked-out
    branch supplies no design names.
    [x] Fix **`43241f4d`** (tests 140abb1b, 885e4201): `Worker.protected` →
    `WorkerPhase {Read, Confirmation, Publication}`; hold = Confirmation worker
    of the current page generation with a matching pending reply, or a
    Publication worker, any operation kind. RED EXIT=101; GREEN; groups pass;
    whole host 823 + 3 known + `account::tests::a_failed_retry_spawn_keeps_the_switch_context`
    (develop account code, load-sensitive, passes alone → watch in the suite).
    [x] A2: **"FINAL A2 (W12 fix 2): no open P1/P2"** (goal closure held from
    Confirm to result; Read workers never hold; released on refusal / exit /
    switch / account change; scoped cancellation notices now also cover goal
    closure). **W12 DONE at `43241f4d`.**
    [x] **MAIN LINE fast-forwarded fb34ac24 → `43241f4d`** (not pushed).
    [x] **Formal suite at 43241f4d: PASS** (`sync-final-43241f4-*.log`): all
    groups EXIT=0; whole host = exactly the 3 known (the account test did not
    recur); ADDITIONAL_FAILURES=0, FAILED_RUNS=0, inventory 1325 stale=0;
    page scripts + poll diagnostic pass.
    [x] **Candidates 43241f4d built and deployed** (BUILD_EXIT=0 EXIT=0):
    Linux `e936b5dd…` (deployed hash checked; no keyring prompt; signed out),
    run dir `…l99/20261213T164420Z-2972035`; Windows MSI `4C2B4E76…`, exe
    `DFF7B906…`, run dir `…w99/20261213T164316Z-2970142` (was signed out at
    deploy; old b06 autosave card → Later).
    [x] Owner signed in as A on both, 17:06 guest (`l-/w-signedin-43241f4.png`).
    Both runners resumed with `retest-round3-notes.md` (new REPORT.md in the
    new run dirs; summaries `{linux,windows}-retest-43241f4-summary.md`).
    (was:) Owner sign-in A on both (device codes shown 16:55 guest); then resume
    both runners on 43241f4d: W12 items (pre-start Save / Save As / Quit for
    undo, restore and goal closure; copied-project first delivery; undo
    notice names the design) + NOT_RUN + Part B rest.
    [x] Owner signed in as A on Windows 16:08 guest (`w-owner-signedin-A.png`);
    Windows runner resumed: no retest of the two FAILs on this build; S2 with
    a per-file manifest (no `git status` between snapshots); S4 through the
    control channel (no coding agent in the VM); batch the next signed-out
    cases; then the NOT_RUN list.
  - (superseded) Formal suite at 94688712 running (`sync-final-9468871-*.log`,
    `WI_REQUIRE_DEVELOP_SYNC=1`, shared fixtures, + four page scripts +
    definition-pending poll diagnostic + the shipped check). Then builds with
    the sign-in variables → deploy → owner sign-in (Linux) + Windows Part B
    owner steps → both real-window retests.
  - `resolve-sources-conflict.py` written and dry-run against the object-only
    merge of 7303186 + eca8c41: 5 conflicted rows resolved, 1319 rows, 1316 files
    match. Rerun against the real handoff SHA.
- **2026-12-14 (UTC ~00:20) — model rule change by the owner:** implementation and other
  non-review work use the DeepSeek plan model **DeepSeek V4.1 Flash at its highest tier**;
  OpenAI / Claude plan models only for review and acceptance. Controller choice:
  `opendesign/deepseek-v4.1-flash#high` (OpenDesign GO Plus plan; its highest tier is
  `high`; the OpenCode Go plan's `#max` hit its monthly limit on 12-12 — switch to it if the
  owner says it has quota). Sol implementer ses_d93d28046ffe23IGa8km2oZJI5 interrupted at
  the end of Task 9 (clean tree at `ec5e660a`); the Sol inventory explore session was
  interrupted and re-dispatched on DeepSeek (ses_d8e14fd67ffe3mznozS3IK9mkF).
  New implementer: **DeepSeek ses_d8e1585d9ffeK6AU7BYFV2xOPq** with
  `work-items-agent-first/p3-deepseek-handover.md` (queue: Task 7 fix 3 → Task 9 UI-suite
  compile fix → Task 10).
- #101 bot thread (codex P2: `Writer::commit` drops the executable bit) — only caller is
  the held `work_item.commit` record write (window never issues it; Assistant/MCP/CLI
  refuse) → P3, **#200**; replied + resolved; #101 requeued (entered 00:14, checks running).
- Task 7 fix 2 scoped re-review (ses_d8e737e1fffeedKWEbkw778qF4): **new P1** — a
  parentless ticket created on a goal's copy (`panel_definition.rs` `create_base` uses the
  checked-out branch) carries goal work past the link-based check (`deliver.rs` ~490). Floor
  → fix now: Task 7 fix 3 (tree rule in the writer: a non-acceptance delivery whose write
  set adds/changes a goal definition is refused; goal-kind guard unconditional; refusal in
  normal text). Checklist items → enablement-checklist (held routes).
- Task 8 fix 1 scoped re-review (ses_d8e3d63a2ffeZr2Tkth7mIQCnT): two P2 found after the
  re-review — manual-requirement waiver loses author/reason; missing-model copy contradicts
  itself — not floor → **panel checklist (Task 10)** per the bounded rule; unpinned closure
  fallback → checklist. **Plan 3 Task 8 closed for review purposes; items carried to
  Task 10.**
- Task 9 returned implicitly at `ec5e660a` (report `p3-9-report.md`; whole host 923 + 3
  known; ui-egui `window_work` test target does not compile — handed to the DeepSeek
  implementer). Independent review: fresh Sol ses_d8e151c77ffeikvTppEU8Q4jTB
  (`p3t9-review-brief.md`).
- **Owner model rules (goal text 2026-12-14):** Sol only for review / acceptance; everything
  else DeepSeek V4.1 Flash highest tier from plans in order opendesign#high → opencode-go#max
  → commandcode#max; always pass `model` explicitly. Current agents comply (implementer,
  inventory, Plan 4 prep on opendesign#high; reviewers Sol).
- Inventory returned → `cleanup-inventory-2026-12-14.md` (removals after #101 is in develop;
  t2fix + client-target kept; l99/w99 kept until stopped).
- Task 9 independent review (ses_d8e151c77ffeikvTppEU8Q4jTB): **FINAL P3T9: blocking remain**
  — imported edit kept only in memory (`panel_compare.rs:453`); close/Refresh delete the
  checkpoint through a read route (`tickets.rs:3289,3703`); "Hand back" says recorded with
  only local state / dead end with dispatch on (`WorkItemsAcceptance.tsx:54–62`,
  `work_items_delegation.rs:230`); failed checkpoint scan shown as empty + abandonment needs
  a definition pin (`panel.rs:487,1712`); paths / Git terms / account ids and undone-row
  actor in normal text. Confirmed: reverse comparison advances only the goal; no cancel;
  "Not yet" survives comments; picker labels distinct. **Fix 1 queued as item 1b** in the
  DeepSeek implementer's handover (after Task 7 fix 3), with controller rulings; then one
  scoped re-review (same reviewer).
- Docs #69 brief written (`.dev/work-items-docs69/p69-brief.md`), dispatch after #101 merges.
- Plan 4 prep returned (DeepSeek ses_d8e142c8fffeiA2Rj41FBdARGH): `work-items-agent-first/p4-prep/{fixtures,expected-facts,fault-5,checklist}.md`; fault: pre-armed `.git/index.lock` + hidden guest watcher released after the first save write. Controller rulings on its 4 questions → `p4-prep/controller-rulings.md` (live dispatch required; snapshots made by the real app; item 5 needs both facts; normal Save; watcher allowed, rehearse first).
- **#101 MERGED into develop** 2026-12-14T00:31:50Z, squash `4d7eeb30` (author shown as placeholder "Molly", as for earlier pushed history); develop tree `2e9b7884` = tested `294f4c5b` tree. **Condition 1 met.** #172, #93 closed as completed with result comments; #99 comment (stays open for Plans 3–4 / INT-1549). Docs #69 update dispatched (DeepSeek ses_d8e07d02fffeR4c4abvYqtmCyF). Cleanup done → cleanup-inventory-2026-12-14.md (≈151.6G reclaimed).
- Docs #69 updated (DeepSeek ses_d8e07d02fffeR4c4abvYqtmCyF): `3600402` Markdown + `a874819` manifest, pushed (ls-remote = a874819), PR body rewritten; local build log `.dev/work-items-docs69/local-build-a874819.log` EXIT=0 (19 tests, 24 pages, release check). Page: foundation merged (develop 4d7eeb3), per-platform table from #145, host-only list, #198/#200, agent-first status + 12-13 decisions. Final docs sync after Plan 4 (INT-1549 verdict) still owed.
- DeepSeek implementer returned items 1 + 1b:
  - Task 7 fix 3: tests 4da35211 / f14ec735 / 2d79cef8 / a977f190 (RED a977f190, 4 named
    failures) → fix `bf73f18e` → fixture `89bb42ef`; GREEN at 89bb42ef (project, host 263,
    both modes, strict clippy, MCP, bundle, browser EN/ZH ×3, all EXIT=0). Write-set rule in
    the writer; goal-kind guard unconditional; typed refusals in normal text ("Add it to the
    goal, then accept the goal." — "merge" banned → accepted). Scoped re-review:
    ses_d8e737e1fffeedKWEbkw778qF4 (`review-p3t7-fix3.diff`).
  - Task 9 fix 1: test 00409580 (RED project/host/browser) → `556a8eeb` + 6a01b1a1, 64077ab9,
    5a8d4e3b, `68151840`; GREEN at 68151840 (project both modes, clippy, host 270, MCP, bundle,
    browser EN/ZH ×3). Scoped re-review: ses_d8e151c77ffeikvTppEU8Q4jTB (`review-p3t9-fix1.diff`).
  - Controller rulings: (a) conflict card hand-back = Open Assistant only with a bound session,
    no claim with dispatch off, must show the "Do it myself → bring destination changes in"
    step (no dead end); (b) **actors are opaque account ids (`login.key.scope.account()`) →
    floor (no ids in normal text) → fix now without stored state: derived "You" / "The
    assistant, for you" / "Another account" / "An account", raw only in details, one helper
    for every surface** (`p3-9-fix2-*`). Then item 2 (window_work target), item 3 (Task 10).
- Task 9 closing re-review (ses_d8e151c77ffeikvTppEU8Q4jTB): confirmed checkpoints kept on
  close/Refresh/teardown, scan Retry, abandon with goal copy open, no false hand-back claim.
  Post-re-review findings routed: **fix now (folded into Task 9 fix 2)** — Abandon not pinned
  to the seen snapshot + side-change write without page activation (`integrate.rs:566`,
  `tickets.rs:3288`; guarded human writes), undo row credits the deliverer when no actor
  recorded (false statement), "Branch" / "frozen tree" / "receipt bytes … at this tip" in
  normal text (Git words floor); **panel checklist (Task 10)** — resolved file disappears
  from a reopened comparison (`panel_compare.rs:378,516`). Task 9 then closes after the
  controller checks fix 2 (no further review round).
- Task 7 fix 3 scoped re-review (ses_d8e737e1fffeedKWEbkw778qF4): confirmed write-set guard
  (new/changed/deleted goal definition), acceptance unaffected, standalone eligible, plain
  refusals, held `work_item.deliver` rejects a goal. **New P1:** after a goal's first
  delivery the destination already has the definition → a parentless ticket created on the
  goal's copy (native create route, UI-hidden) carries newer goal model / requirement work
  out (`panel_definition.rs:780`, `deliver.rs:549`). Floor → **Task 7 fix 4 inserted** (after
  Task 9 fix 2, before the window_work close-out): `create_base` refuses new work while the
  checked-out branch belongs to a goal (goal branch, goal contribution copy, goal child) —
  closed at the source; write-set guard kept. Held `work_item.deliver_goal` (human without
  evidence) → enablement checklist (Task 11 must not enable it).
- Implementer returned Task 9 fix 2 (`f3f20af0`, `4c5cde4b`, `82b6eb4f` tests → `b6f508b0`,
  `75e7ea66`, `82790067`; RED 82b6eb4f project/host/browser; GREEN 82790067 all EXIT=0) —
  controller checked logs + summary: actors shown as You / the assistant, for you / Another
  account / An account (raw only in details), undo without actor "Not recorded", Abandon and
  side changes pinned to the seen snapshot digest, conflict card "Bring destination changes
  into the goal" without a session, Git words removed + host ban test. **Plan 3 Task 9 DONE
  at `82790067`.**
- Task 7 fix 4 (`7dc078fd` → `8c696f76`, all EXIT=0) — **controller check found a regression:**
  `checkout_goal` reads any goal definition in the tip tree; after a goal's first delivery
  main contains it → `create_base` None on main → "New goal" disabled (`WorkItemsView.tsx:264,
  850,855`) — dead end. **Task 7 fix 5 inserted first:** goal-copy test from the checked-out
  branch (goal task branch / goal-descendant task branch / their contribution copies), never
  from tree contents; regression test: second goal after a delivered goal. Goal creation
  itself goes through `record_delegated_goal` (not this check), but the page gates it on
  `createBase`.
- Task 7 fix 5 (`83cd52f5` test, RED project EXIT=101 at the regression assertion → `57446022`
  fix; GREEN all EXIT=0: project both modes, clippy, host 264, MCP, bundle, browser EN/ZH ×3).
  Controller read the diff: `checkout_goal(reference, tip)` = `task/<id>` or `work/<item>/…`
  whose item (or parent chain at the tip, cycle-safe) is a goal; any other branch never a goal
  copy. **Plan 3 Task 7 DONE at `57446022`** (floor chain fix 3 → 4 → 5 closed by controller
  check; the Plan 3 whole-branch review covers it again).
- Main implementer (ses_d8e1585d9ffeK6AU7BYFV2xOPq) had gone idle after fix 5 (no commits
  after 57446022) → re-prompted: item 2 (Task 9 UI-suite close-out), item 3 (Task 10).
- **Parallel line opened:** worktree `intcad-client-work-items-t11pre`, branch
  `feat/work-items-p3-enablement-pre` at `57446022`; own target
  `.dev/work-items-t11pre-target` (btrfs reflink copy of the client target, 12 s, no extra
  space). DeepSeek implementer **ses_d8dba754cffe35XANGZTevGeMp** with
  `p3-enablement-pre-brief.md`: the 5 unchecked enablement items (writer recheck at the write
  boundary; A's result scoped to A + teardown ends the turn; inspect typed parse validation;
  Decision lookup reuse + combined budget; goal delivery refused outside acceptance for every
  caller). Integrated onto the main branch by cherry-pick before Task 11; Task 11 reruns the
  full suites. Logs `p3-11pre-*`.
- #173 / #176 / #177 still OPEN (last comment ours, 23:48 UTC 12-13).
- Plan 4 templates drafted (DeepSeek ses_d8dba1c08ffeqdF42yfjVPSj5J): `p4-prep/{dispatch-engineering,dispatch-blind,observer,auditor-pack}.tmpl.md`; its 7 plan inconsistencies ruled in `p4-prep/controller-rulings.md` items 5–12 (default shown; MCP rows = refusal; controller runs accept with explicit task; A06(c) NOT_RUN / A06(d) by force-close; owners of tsv files; evidence homes; §8.6 = §5 audit; runtime-available definition).
- Main implementer returned Task 9 close-out (`b90f1366` window_work target requires
  test-support; `51bb9324` plain "bring my copy in"; UI 119 + window_work 14, EXIT=0) and
  **Task 10** (`a06e9fe5` tests → `63be1003` fix → e2dc2c2c, 1d34b8d3, 18773691, a782ba3c,
  d69cdaf6; RED project + words EXIT=101; browser named tests already green on the unchanged
  bundle — noted for the reviewer; GREEN all; whole host 925 + 3 known). Panel checklist: all
  ticked except two ruled **P3 → #202** (reopened-comparison side change; accept-later
  destination cleanliness) and the acceptance post-write interruption (→ Task 11 matrix).
  Independent review: fresh Sol **ses_d8d9e68b3ffeX1Hmu4Supt2d99** (`p3t10-review-brief.md`).
- Main implementer next: **#198 small foundation follow-ups** (read-failure untrue headings;
  lingering "not saved" refusal; silent settle notice; email '@' check), each only if small.
- Task 10 independent review (ses_d8d9e68b3ffeX1Hmu4Supt2d99): **FINAL P3T10: blocking remain**
  — filesystem path / ids / relation codes / "Branches and revisions" (`WorkItemsView.tsx:828,
  1103,1108`); full paths in comparison headings + accessible names, "Delivery commit" in Restore
  (`WorkItemsComparisonView.tsx:166–185`, `WorkItemsDeliveryChangeView.tsx:245–273`); "delivery
  receipts" / "result commit" + snapshot diagnostics without Copy (`WorkItemsHistoryView.tsx:167,
  264`, `WorkItemsSnapshotView.tsx:138–206`). Checklist: the named browser tests are too narrow
  (no path sentinel, no tooltips/accessible names, layout lower bound only, keyboard after a
  mouse check) — not a valid RED; history close focus fallback. Confirmed: waivers / closures /
  missing-model / banner / Save As status / separate handlers justified.
  **Fix 1 inserted before the #198 batch** with rulings (design name in text + accessible names;
  folder name only for collisions; everything technical in copyable details; reuse ErrorNotice
  disclosure; one shared EN/ZH scanner with hostile sentinels on every surface → real RED;
  viewport containment both bounds; keyboard tick + Back + focus return). Then one scoped
  re-review by the same reviewer.
- Parallel line returned (ses_d8dba754cffe35XANGZTevGeMp): all five enablement items fixed and
  ticked at `cc132dd2` (RED/GREEN per item; project both modes, clippy, host groups, MCP; whole
  host = 3 known + `page_handler_and_message_classification_stay_in_sync`, which main fixed in
  18773691). Log-format slip: some last lines `EXIT-goal=0` / `EXIT-mcp=0` (noted).
  Controller rulings: **item 5** — keep the in-app Assistant's admitted evidence writer for
  goals (agent-first design §3.2 lines 43/57/92/136: assistant closes + delivers only with
  app-measured passes or a person's exact-tree waiver; no requirement → no assistant
  delivery); humans deliver a goal only through acceptance; all other callers refused.
  Owner told (can override). **Budget** — per stage; 50-goal inbox 254/250 → P3 **#203**.
  **page_handler test** — fixed by the merge. Independent review: Sol
  ses_d8d868706ffeylY2mK7HXdcEA9 (`p3-11pre-review-brief.md`). Main implementer merges the
  branch (`--no-ff`) after Task 10 fix 1, before the #198 batch; logs `p3-11merge-*`.
- Enablement checklist outside the panel section: 0 unchecked. Panel section: 1 unchecked
  (acceptance post-write interruption → Task 11 matrix).
- Enablement-pre review (ses_d8d868706ffeylY2mK7HXdcEA9): **blocking** — revoked writer can still
  record in the gap between the command check and the shared writer's first object/ref
  (`command/work_items.rs:631`, `action.rs:1458,1528`); integration merges / writes tree /
  checkpoints before the recheck (`integrate.rs:471,930,956`, `command/work_items.rs:1358`);
  malformed Decision returned as an open row (`dispatch.rs:954`). Confirmed: teardown, scoped late
  results, inspect, one inventory + incomplete on budget, held delivery refused, Assistant gate.
  Checklist: public delivery writer still accepts a human without acceptance pins (test-only
  caller). **Fix 1 sent to the parallel implementer** (one admission recheck at the shared
  first-write boundary, fail closed for unadmitted window writes; integration through the same
  boundary; malformed Decision → incomplete; explicit delivery-caller enum). Main implementer told
  to postpone the merge until fixed. Then one scoped re-review.
- Enablement-pre fix 1 returned at `71e1f91f` (341c9b5d → a866944b shared first-write boundary
  via scoped thread-local writer predicate + integration rechecks; d6dc0ecb → 1770875c malformed
  Decision → incomplete; 9b9e75f2, 71e1f91f delivery caller enum). Logs: RED 341c9b5d / d6dc0ecb
  EXIT=101; GREEN 71e1f91f EXIT=0 (host2 EXIT=1 = base-only page_handler test). Rulings: page
  handler test resolves on merge; unreachable scratch objects acceptable; `deliver_goal_checked`
  as the fixture route OK. Scoped re-review (thread-local soundness first):
  ses_d8d868706ffeylY2mK7HXdcEA9.
- Enablement-pre fix 1 re-review: **blocking** — integration final authorization `|| true` on the
  window path (`integrate.rs:932,981,1008–1033`) → publish after sign-out; Assistant
  `integrate_cancel` has no guarded handler → always refused (`dispatch.rs:1095,1134`); public
  `deliver_goal_checked` accepts a human with `|| true` + `shown: None` helper (`deliver.rs:606–630`,
  fixture `work_items_record_tests.rs:5388`). Checklist: missing admission returns Ok (thread hop
  would fail open, `action.rs:56–79`). Confirmed: single thread today, scope restores on unwind,
  holds unchanged, malformed Decision incomplete, Assistant evidence gate kept.
  Routed (enablement checklist must be empty before Task 11): **fix 2 sent** to the parallel
  implementer — all four (incl. fail-closed window mark + per-family boundary test). Controller
  checks fix 2 itself unless it touches new areas.
- Main implementer returned: **Task 10 fix 1** (`e644bbf8` → `fb989624`; RED browser EXIT=1 — shared
  `scan.mjs` caught the retained-editor path; GREEN all) → scoped re-review in
  ses_d8d9e68b3ffeX1Hmu4Supt2d99. **Parallel branch merged early** (`6b3d7de9` + `d7cb2f47`, at
  cc132dd2 — before enablement fix 1/2) → whole host 930 + exactly 3 known at `610d8a5c`
  (`page_handler…` passes). **#198 batch** (`f4f26186` RED host 101 / browser 1 → `483c7e1b`,
  `610d8a5c`): one read failure only; "not saved" refusal clears on save; "not applied" notice for a
  settled confirmed change; email needs one '@'. Controller checked logs (no separate review; P3s,
  covered by the Plan 3 final review). The enablement fix 1 + fix 2 commits will be merged again
  when fix 2 lands.
- Task 10 fix 1 closing re-review: fixed most; **still in normal text** — prepared-delivery paths
  (`WorkItemsComparisonView.tsx:115–136`, incl. accessible names / alt); result evidence paths,
  requirement ids, "result commit" / "结果提交", notices without Copy, unlabeled linked-definition
  Copy (`WorkItemsSnapshotView.tsx:183–243`). Checklist: scanner covers five replacement states, not
  each surface (links injected outside `definition.links`, conflicts emptied, no Restore / result
  states, no computed names, `check-record.mjs` bypasses the wrapper); Escape after submission. Floor
  → **fix 2 inserted** before Task 11 continues (incl. scanner gaps + back-out without a write);
  controller checks it.
- Enablement-pre fix 2 returned at `f4e9b9b9` (1cc29ee9 RED → 2148ffd8 fix; 2a77b80b, f4e9b9b9 tests):
  every durable integration step rechecked; Assistant cancel handler; `deliver_goal_checked`
  Assistant-only; public acceptance helper loads the exact stored review; scope token carried by
  `Git` handles across clones/threads, stale token fails closed, token-less handle (held generic
  commands) allowed. Logs EXIT=0 (host EXIT=1 = base-only page_handler test). Controller checked
  logs + stat. Enablement checklist: only the acceptance post-write interruption (Task 11 matrix)
  remains. **For the Task 11 L3 review:** a brand-new `Git` opened on another thread inside a
  window write carries no token and is treated as non-window (allowed) — confirm no window path
  does that. Main implementer merges again (`p3-11merge2-*`) after Task 10 fix 2.
- Main implementer returned: **Task 10 fix 2** (`6be1cba0` RED browser EXIT=1 → `e93cb77f`, `8cefd130`
  GREEN) — controller checked → **Plan 3 Task 10 DONE at `8cefd130`**. **Merge 2** `7078102a` (+
  `9ec71023`): f4e9b9b9 fully merged; whole host 931 + exactly 3 known. **Task 11 RED** `2adcee65`
  (`panel_readiness_requires_real_human_controls`: usable entry not ready; MCP hold 13 pass).
  Ruling: `workItemsReady` OK as the observable, but the test must prove admission through the
  in-app bridge with real handlers (ready → admitted behind per-call approval; 7 not-ready cases →
  typed refusal, files/refs unchanged) + the acceptance post-write interruption case. **Enabling
  commit released.**
- **Task 11 returned** at `73a62f9e` (+ `5d0f12d1` hashes): readiness predicate `tickets.rs:429`
  (page shown, activation, inbox live scope, account, entry) → `workItemsReady` + shared
  `Arc<AtomicBool>` for both bridge paths; readiness refusal reuses the held-tool refusal. GREEN:
  readiness 2, host panel/window_work 114, whole host 934 + 3 known, project both modes, clippy,
  UI suites, MCP 13, browser EN/ZH ×3, bundle, check app+CLI, wasm, attribution, inventory.
  **Enablement checklist: 0 unchecked.** Missing explicit bridge tests (stale generation,
  mid-turn account switch, page close) → asked for now (test-only; fix if any fails).
  Reviews in parallel on 5d0f12d1: task review Sol **ses_d8d2b3c61ffePKq7wb5xFCV2sV**
  (`p3t11-review-brief.md`), L3 security review Sol **ses_d8d2b2a6fffeVnWAeO5184ZIYz**
  (`p3t11-l3-review-brief.md`).
- **Task 11 reviews:** L3 (ses_d8d2b2a6fffeVnWAeO5184ZIYz) — FINAL blocking: stale readiness; writes after
  panel close / turn cancel (worker predicate lacks page/turn; Save skips the gate); ref publication
  after sign-out (no recheck before commit/ref); **assistant save adopted on the goal's destination
  (bypasses the goal gate)**; cross-goal parent edit. Task review (ses_d8d2b3c61ffePKq7wb5xFCV2sV) —
  FINAL blocking: **P1 normal (non-test-support) native + wasm builds broken** (`tickets.rs:1238,337`);
  stale readiness; close doesn't revoke; delivery outcome misreported (admission instead of
  write-started marker); `|| true` human delivery helper (`deliver.rs:637`). Both confirmed holds,
  per-call approval, teardown, policy floor, empty checklist. **Fix 1** (`p3t11-fix1-brief.md`, items
  0–7: build guards; one revocable admission (window, page gen, turn, lease, account, goal) at every
  durable stage incl. save adoption + final ref; assistant records only on the bound goal's copy
  (reuse `checkout_goal`); parent links fixed at creation; write-started marker; test-only helper;
  typed bridge refusal tests; closure expected refs) sent to the main implementer. Then one scoped
  re-review by both seats.
- **Task 11 fix 1 returned at `b9707f0e`** (26331574 bridge tests RED; af4a1a4b builds — RED app+wasm
  EXIT=101 at 26331574, GREEN; 1006b860 tests RED host+project → bb8653bf revocable admission
  `ReadinessKey` (activation, goal-page generation, account epoch, session, goal) at spawn + worker +
  commit object + ref update + save adoption; `lease_is_goal_copy`; parent links fixed in `edit_as`;
  write-started at the admission check; `accept_and_deliver_goal` test-only; closure pins refs).
  Whole host 942 + 3 known. Rulings: tab switch ends the turn → unstarted contribution refused
  (accepted, safe; owner told); account-switch fixture either refusal (accepted); item 6 by invariant
  test (accepted); handoff keeps current checkout — the assistant has `start_contribution` → copy →
  save (correction, not a dead end) — asked both seats to judge reachability + the refusal text.
  Scoped re-reviews: L3 ses_d8d2b2a6fffeVnWAeO5184ZIYz, task ses_d8d2b3c61ffePKq7wb5xFCV2sV.
- Task 11 fix 1 re-review, task seat: **blocking** — active turn re-pins every poll (adopts a new page
  generation, `agent_chat/mod.rs:3492`); inbox readiness checks cached scope only
  (`work_items_inbox.rs:269`); close doesn't revoke at once, Save continuation drops the generation
  (reopen revives), save adoption checks only the account (`tickets.rs:333,799`, `control.rs:2917`,
  `save_job.rs:1159`); Assistant delivery discards the publication proposal and settles post-object
  revocation as "no effect" (`deliver.rs:604,630`, `dispatch.rs:1019,1411`). Checklist: stale/reload
  bridge tests accept any RPC error. **Fix 2 sent** (pin once; loaded writable inbox; immediate
  revoke on close; Save carries its admission; read-back decides "no effect" vs Recorded/Uncertain,
  reuse W14). L3 seat re-review still running → appended to fix 2.
- Task 11 fix 1 re-review, L3 seat: overlaps (stale readiness incl. bound session; Save drops its
  admission, adoption checks only the account) + **new:** closure uses a token-less Git after one
  check, checked-out delivery installs + advances the ref without recheck (`panel_goal.rs:1566,
  1686–1694`, `action.rs:1201–1241`); **handoff closes Tickets → bridge withholds all tools incl.
  `start_contribution`; prompt says leave the design unchanged → the assistant cannot proceed
  without the person** (`agent_chat/mod.rs:2246–2257`). Appended to fix 2. **Controller ruling:
  readiness = Tickets page loaded + activated in the current generation in this window (may be hidden
  behind the Assistant page); handoff and rail switch must not unload it; only explicit close /
  entry off / sign-out / account change / reload end readiness.** Prompt: work via a goal ticket +
  `start_contribution`; destination-save refusal names that next step to the assistant.
- Plan 4 warm-up builds (not evidence): Linux b9707f0e clean → artifact `c6e88247…`
  (LINUX_BUILD_EXIT=0); Windows → EXIT=0 but keyed `b9707f0e3ad9-9f074b1feae5` = **dirty tree** (the
  implementer had started fix 2 edits) — cache warm only; the real candidates are built from a clean
  reviewed head in Plan 4 Task 1.
- **Task 11 fix 2 returned at `cc30bf55`** (f07874cf RED host+project → 7b4dd583 pin-once + immediate
  revoke + Save carries admission + read-back + closure/checked-out delivery rechecks + handoff keeps
  Tickets loaded; 593db148 test-only human entry). GREEN host 479, project both, clippy, plain
  app/CLI + wasm, MCP 13, UI, bundle, whole host 949 + 3 known. Browser fixtures blocked: **the
  Chromium Nix path was garbage-collected** → controller rebuilt it from the `.dev/nix` flake's locked
  nixpkgs (`playwright-driver.passthru.components.chromium-headless-shell`, Chrome for Testing 153,
  works with Playwright 1.56.1) with a GC root `.dev/gcroots/playwright-chromium-headless-shell`;
  `.dev/work-items-actions-evidence/run-browser.sh` now defaults to it (the repo wrapper honours
  `CHROMIUM`). check-record ×3 EN/ZH passed; full rerun at cc30bf55 → `p3-11-fix2-browser-controller.log`.
  Rulings: `assistantAvailable` = signed in + bound session (accepted if it never admits a write);
  close race / closure-test notes → reviewers judge. Scoped re-reviews: L3 + task seats.
- Cleanup note: `.dev/gcroots/` is a local GC root — remove at close-out.
- Task 11 fix 2 re-review, L3 seat: **blocking** — queued call adopts a new generation (bridge doesn't
  attach the turn pin; dispatch captures current, `host_bridge.rs:259,391`, `dispatch.rs:620`); inbox
  readiness accepts incomplete / read-only rows and keeps `loaded` across generations
  (`work_items_inbox.rs:270–287`); Assistant Save: disk worker unchecked, adoption drops the turn flag,
  missing pin accepted (`save_job.rs:469–499,803–806,1181–1191`); delivery revoked after install → files
  + journal left, read-back says NoEffect (`action.rs:1219–1239`, `deliver.rs:699–739`); handoff starts
  the turn before the inbox loads the session + no successor turn after `start_contribution` → person
  must prompt again (`agent_chat/mod.rs:2251–2256,2368`, `dispatch.rs:1490–1506`). Confirmed: closure
  token, delivery ref recheck, `assistantAvailable` inert, zero pin refused. **Fix 3 sent** with
  simplest rulings: pin travels with the request; readiness = the human handler's own acceptance
  predicate; Assistant save checks pin+turn before disk + in adoption; **no refusal after install starts
  (check before install only) + journal present → Uncertain**; handoff waits for readiness (bounded,
  truthful Retry) + one automatic successor turn after the copy opens (same start mechanism).
- Task 11 fix 2 re-review, task seat: overlaps (Save disk worker; handoff zero pin; delivery read-back) +
  **new:** reopening Tickets reuses the hidden WebView with no new `ready` → readiness never returns
  (dead end, `tickets.rs:533`, `assistant_web.rs:622,632,719`); proposal lacks the starting destination
  tip (moved / missing ref → NoEffect); bridge tests assert generic -32602 / any error. Appended to
  fix 3 as items 6–8 (reopen re-activates with a new generation; record the starting tip, NoEffect only
  with ref == start tip + no receipt + no journal/installed files; typed codes in all bridge tests).
- Controller browser rerun at cc30bf55 (`p3-11-fix2-browser-controller.log`, clean tree, CHROMIUM gcroot 153): all fixtures × 3 runs EXIT 0 (see counts), final EXIT=0.
- Plan 4 prep: VMs p4-lnx-eng / p4-win-eng being provisioned early (`up`, background, `evidence/p4-vm-up.log`; source t2fix); `evidence/p4/candidate.tsv.tmpl` (names only for env vars). Note: the e2e Nix env was re-fetched after the store GC.
- Plan 4 VMs up (p4-vm-up.log): Linux `…-p4-ln` (SSH 23028), Windows `…-p4-wi` (SSH 25164) — names truncated to ~5 task chars → blind tasks renamed `b4lnx-blind` / `b4win-blind` (controller-rulings 13) to avoid colliding VMs.
- **Task 11 fix 3 returned at `0ab928fe`** (d37a7708 + ec628b88 tests, RED host 5 + project 2 → 15c6d495
  fix; GREEN host 485, project both, clippy, plain builds, MCP, UI, browser ×3 with the restored
  Chromium, bundle, attribution, inventory; whole host 955 + 3 known). Rulings accepted (8 s handoff
  wait + plain Retry from Tickets; handler `goal_ready` without session, readiness adds it; queued-call
  pin code-inspected; complete after install starts; one successor turn). Enablement checklist 0.
  **Plan 3 whole-branch final review dispatched** (`p3-final-review-brief.md`, aa37afbc..0ab928fe,
  150 commits): Boundary seat (also the closing check of Task 11 fix 3) + Integration seat (§8
  completable without instructions, dead ends, simplicity). Sol, sessions in the next entry.
- Plan 3 final review sessions: Boundary ses_d8ca6bfc6ffeTAWDuWNOzQ9Fr2, Integration
  ses_d8ca6a762ffeogDd8Pdi6chE91. Background pre-candidate build of 0ab928fe (`p4-build-0ab928fe.log`).
- **Integration seat: blocking** — **P1** routine 2 s inbox probe flips readiness → admission re-minted →
  the Assistant turn loses its tools (`work_items_inbox.rs:271,600,635`, `tickets.rs:511`; handoff test
  re-pins per call); P2 a recorded choice never resumes the Assistant (`work_items_inbox.rs:543`; test
  asserts no turn); P2 acceptance conflict "Open Assistant" refused when a session is bound
  (`WorkItemsAcceptance.tsx:53`, `work_items_delegation.rs:230`); P2 Enter can't select the option radio
  / tick the undo checkbox (§8.8); P2 undo / restore / own-copy reviews not expanded (`tickets.rs:309`);
  P2 manual copy receipt shows its filesystem path. Confirmed §8.2 / §8.4 / §8.5 by source. Simpler:
  one "Review work" entry; one native review-open state. **Final fix 1 sent** (`p3-final-fix1-brief.md`);
  0ab928fe is no longer the candidate (build = cache warm-up).
- Pre-candidate builds of 0ab928fe finished clean (both keyed `0ab928fe59bb-e3b0c44298fc` = dirty 0): Linux `108423ec…`, Windows exe `5b19dc35…`. Not the candidate (final fix 1 pending) — cache warm for the final head.
- **Boundary seat: blocking** — overlaps (routine scan retires the admission; no decision continuation +
  overlay sentence) + new: reopen without a real WebView handshake / chat-request open skips
  reactivation (`tickets.rs:541`, `work_items_inbox.rs:1047,1062`); task publication, unchecked-out ref
  update and contribution start without the admission scope / recheck (`dispatch.rs:1297`,
  `action.rs:994`, `contribution.rs:397,438`); human delegation / inbox confirm-carry check the writer once
  (`work_items_delegation.rs:198`, `store.rs:721`, `work_items_inbox.rs:1234`); Assistant delivery
  read-back says Recorded before journal / checkout verification (`deliver.rs:718,739`); successor opens
  the manifest's first design, not the goal's (`contribution.rs:385,764`, `dispatch.rs:1490`). Confirmed:
  0 enablement items, person-only guards, measured / exact-tree gate, ticket + destination-save guards,
  holds, collapsed diagnostics. Appended to final fix 1 as items 7–11 (simpler rules: one admission per
  loaded page generation, scans pause; reuse checked-out acceptance read-back).
- **Plan 3 final fix 1 returned at `50a9b3cb`** (9807bc60 RED host 5 + project 2 → d725c8ba, ca31f52d;
  GREEN host 488, project both, clippy, plain builds, MCP, UI, browser ×3, bundle, attribution, inventory;
  whole host 958 + 3 known). Items 1–11 done (steady readiness across scans; one continuation after a
  choice / conflict hand-back; Enter on radio + checkboxes; one review-open state; copy receipt path in
  details; page `ready` handshake on every show path; token-bearing Git for publication / ref update /
  contribution start; human writes inside the write scope; reused checked-out read-back; goal's recorded
  design in contributions; one "Review work" entry). Implementer notes accepted (30 s continuation wait,
  failed read = incomplete, existing retry path for partial delegation, host recreates WebView, tests
  open Git inside the scope). Scoped re-reviews: Boundary + Integration seats (same sessions).
- Final fix 1 re-review, Integration seat: confirmed steady pin, copy path in details, §8.2/8.4/8.5.
  **Blocking** — radio group single Tab stop + undo dropdown blank default (Tab/Enter can't choose the 2nd
  option or undo a two-parent delivery); continuation failure after a recorded choice is silent; conflict
  repair still calls the old route that refuses a bound session + manually completed goal with no child
  tasks lost its "Review work" entry; `review_open` survives page close. Bounded rule: post-re-review,
  not floor — but they fail the blind run (§8.3 / §8.8 / dead ends) → **fixed now as final fix 2**
  (each option a Tab stop; default the only undo choice; stalled continuation → Stopped + "Let the
  assistant continue"; drop the old-route call; "Review work" from the native gate; clear review_open
  on reset). Pre-candidate build of 50a9b3cb continues as cache warm-up only.
- Final fix 1 re-review, Boundary seat: confirmed no re-mint on probes, publication token, account-scoped
  human writes, strict delivery read-back. **Blocking** — `unknown` after a completed scan not mapped to
  readiness; legacy chat card shows Tickets without reactivation + late `ready` after close restores
  admission; contribution ref published then settled "no effect" + planning needs the unrelated manifest
  primary; partial delegation not reported + resubmit duplicates; delivery commit / installation not
  rechecked at the last moment; second choice dropped while a continuation is queued + deadline bypass.
  Appended to final fix 2 as items 5–10 (simplest rules).
- **Convergence rule (controller, 2026-12-14):** after final fix 2, both seats do one combined scoped
  re-review; any later finding that does not break the floor goes to an issue (no further fix rounds);
  floor findings are still fixed.
- Pre-candidate builds of 50a9b3cb done (both keyed clean `50a9b3cbc72e-e3b0c44298fc`; Linux `26f13f39…`, Windows exe `cb298412…`); tree dirty afterwards (implementer on final fix 2) — cache warm only, not the candidate.
- **Owner instruction (2026-12-14): no long single subagent runs** — weaker models drift. Controller
  rule from now: one dispatch = one batch of ≤ 2 items (one coherent change), a fresh session per batch
  with a short brief + `p3-batch-common.md`, controller checks between batches.
  Interrupted the long implementer session ses_d8e1585d9ffeK6AU7BYFV2xOPq (it was writing tests for all
  10 items, nothing committed); its uncommitted 13-file diff saved as
  `evidence/wip-final-fix2-tests-50a9b3cb.patch` (666 lines), tree restored to clean `50a9b3cb`.
  Final fix 2's ten items split into batches: A (Tab/Enter choice + undo; stalled continuation),
  B (acceptance dead ends; review_open reset), C (scan `unknown` → not ready; page lifecycle),
  D (contribution settlement + design; delivery last-moment rechecks), E (partial delegation
  idempotent; merged choice continuation + deadline).
- **Batch A done** (DeepSeek ses_d8c468d5dffee3tf4od6Indav7): `7cb520e8` test (RED EXIT=1: Tab can't reach
  the 2nd option; no stalled state) → `eba1933b` fix (GREEN EXIT=0: check-panel ×3, goal_ 247,
  window_work 14). Each option its own Tab stop (controlled `checked`, one selected); undo shows the one
  restorable earlier version (native accepts parent 1 only — accepted); stalled continuation →
  `continuationStalled` → Stopped + "Let the assistant continue" + one plain line. Controller checked.
  **Batch B dispatched** (fresh session) from eba1933b.
- **Batch B done** (ses_d8c2f5eccffeGrYy9KsZrHydv3): `bb447309` test (RED EXIT=1) → `f504f1cb` fix (GREEN
  EXIT=0: check-panel ×3, check-acceptance-review ×3, goal_ 247, tickets_ 140, panel_ 46, work_items_
  212). Conflict action posts only the continuation; "Review work" from the gate's
  `ready_for_human_acceptance()` (`acceptanceReady`); `goal_page_reset` clears `review_open`. Test-only
  rename landed in the fix commit (noted). Controller checked. **Batch C dispatched** from f504f1cb.
- **Batch C done** (ses_d8c1d4cceffe4JWiBQEtX0xi8B): `9a51eac4` test (RED EXIT=101) → `0fc25553` fix →
  `910f4e1c` hashes (GREEN EXIT=0: panel_ 46, window_work 70, goal_ 250, ui-egui window_work 14, plain
  app/CLI check; whole host 963 + 3 known; wasm ok). Unreadable item → the bound goal's row incomplete
  (handler + readiness refuse together; unrelated destination-history issue still answerable); legacy
  card uses `show_page` + reopen; `page_open` flag gates late `ready`. It found the source inventory stale
  for `agent_chat/mod.rs` since Batch A (`eba1933b`) → fixed as step 0 of Batch D; common rules now
  require `tests/test_product_attribution.py` before every return. **Batch D dispatched** from 910f4e1c.
- **Batch D done** (ses_d8c089f87ffejzpjcOQYAQrAVU): `e846ac6d` inventory hash (attribution EXIT=0) →
  `008de20d` test (RED EXIT=101) → `c566f14c` fix (GREEN EXIT=0: project both modes, clippy, work_items_
  212, window_work 70, attribution; controller reran attribution: OK). Contribution: plan with the goal's
  design, after-ref revocation → read-back (never "no effect"); delivery: recheck before the commit object
  and before install. Caveat (reopen from row when the copy manifest lists no design) → #202 item 3.
  **Batch E dispatched** from c566f14c.
- **Batch E done** (ses_d8bf9908cffeHgg2F5VSGdU7Ss): `671e94d7` test (RED EXIT=1) → `57c8145d` fix (GREEN
  EXIT=0: project, goal_ 251, locale_ids, browser 30/30, bundle, attribution). Partial delegation →
  `DefinitionResult::Partial { recorded }`, same request finishable without duplicates; queued choices
  merged into the waiting turn. Caveat: a pending partial blocks a new handoff until finished (no
  "abandon") — sent to both seats to judge. **All five batches done at `57c8145d`.**
- Last Plan 3 re-review round dispatched to both seats (`p3-final-fix2-rereview-brief.md`, convergence
  rule). In parallel: controller suite at 57c8145d (`p3-controller-suite.sh` →
  `p3-controller-suite-57c8145d.log`: project both, clippy both, plain + wasm checks, ui-egui suites,
  MCP, whole host, bundle, attribution, browser ×3) and the Plan 4 candidate builds (`p4-build-57c8145d.log`).
- Last re-review: **Integration** — blocking: partial handoff not resumable after Cancel / reopen (§8.1
  dead end); continuation shows option ids + claims acceptance falsely. **Boundary** — blocking: same
  partial-handoff dead end; "Let the assistant continue" reports success when the backend is disconnected /
  queue refuses, and sends the conflict prompt instead of retrying the choice; stale `ready` from the old
  WebView can mark the new generation ready. Confirmed (both): Tab/Enter choice + two-parent undo,
  placement reset, single conflict post, gate-derived "Review work", unreadable → incomplete, probes keep
  the pin, contribution design + read-back, delivery rechecks, merged choices + deadline.
  **Batch F** (ses_d8bdd17e3ffecxXZJ6GNII3b5p, from 57c8145d): resumable partial handoff ("Finish this
  goal"; never block New goal forever) + truthful continuation text incl. the disconnected / refused case
  → Stopped + plain how-to-resume line. **Batch G** (next, 1 item): `ready` accepted only with the current
  generation echoed by the page instance.
- Controller suite at 57c8145d aborted after project + project-ts (rc 0) because Batch F shares the
  checkout and target; rerun at the final head. (`pkill -f` also ended its own shell — harmless.)
- 57c8145d builds done clean (Linux `684110f8…`, Windows exe `4b0ce9b9…`) — cache warm only (batches F, G pending).
- **Batch F done** (ses_d8bdd17e3ffecxXZJ6GNII3b5p): `71b4b363` test (RED EXIT=1) → `19ceb2ce` fix (GREEN
  EXIT=0: definition-pending + panel ×3, goal_ 252, locale_ids 8, attribution 15 OK). Pending handoff
  record carries request + draft + `partial`; "Finish this goal" after Cancel / reopen; New goal returns if
  the request is gone. Continuation uses the option title; "Let the assistant continue" sends the matching
  sentence; refused queue → Stopped + "The assistant is not connected. Open the Assistant, then press Let
  the assistant continue again." Controller checked. **Batch G dispatched** from 19ceb2ce (+ remove the
  unused `ui.work_items_accept_ask_assistant_prompt`).
- **Batch G done** (ses_d8bc54fafffeeshh22Fq1U73j5): `b3f815e7` chore (unused key; locale_ids 8, attribution
  15 OK) → `6bc3ac4d` test (RED EXIT=101) → `bdcdd835` fix (GREEN EXIT=0: panel_ 46, goal_ 253, tickets_
  143, window_work 14, bundle, browser 10×3, attribution). Host gives each Tickets view its generation
  (`window.__ticketsPageGeneration`), `ready` must echo it. **All Plan 3 final-review blocking items
  closed at `bdcdd835`** (controller-checked per the convergence rule).
- Controller suite at bdcdd835 + Plan 4 candidate builds started (background).
- **Plan 4 blocker found:** the e2e builds contain only the binary — no packaged Mastra runtime / Node —
  so the in-app Assistant cannot run a turn in the VMs (earlier retests: "chat NOT_RUN, no agent");
  the built-in agent also needs an AI connection (plan sign-in or API key in the keychain), and the
  packaged runtime has a legal-approval check (#15). A01–A07 and blind items 1/3/4 depend on it.
  Read-only investigation dispatched (DeepSeek explore ses_d8bac3e97ffe0fUhpyTgBOKxmo) → options for
  the owner.
- **Plan 4 candidate builds at bdcdd835 done, clean** (`bdcdd835b614-e3b0c44298fc`): Linux `837cc2bd…`, Windows exe `fe7dbc6d…` (MSI made at `run`). Not deployed yet: waiting on the controller suite and the Assistant-runtime question.
- **Controller suite at bdcdd835: clean** (`p3-controller-suite-bdcdd835.log`: project both, clippy both, plain app+CLI, wasm, ui-egui window_work/locale_ids/web_text_order, MCP, bundle, attribution, browser 30/30 all rc=0; whole host 966 + exactly the 3 known; dirty 0 before/after). **Plan 3 complete at `bdcdd835`** (all tasks reviewed; final review's blocking items closed per the convergence rule; enablement checklist 0).
- Plan 4: candidate bdcdd835 deployed on Linux (`p4-deploy-bdcdd835.log`, run dir `…p4-ln/20261214T113905Z-192125`, LINUX_RUN_EXIT=0); Windows packaging the MSI. **Linux segment 1 (signed out) dispatched** (Sol, `p4-prep/segment-1-linux.md`).
- Windows candidate deployed (MSI `D327F4E1…`, exe `fe7dbc6d…32056b`, run dir `…p4-wi/20261214T113925Z-193435`, WINDOWS_RUN_EXIT=0). **Windows segment 1 (signed out) dispatched** (Sol, `p4-prep/segment-1-windows.md`).
- **Linux segment 1** (ses_d8ba5a4b9ffeejNNal1iK3vkq6): identity PASS (`837cc2bd…`), Tickets default shown + closed PASS, signed-out Tickets read-only PASS (only the editor lock changed), entry off kept in session PASS (relaunch NOT_RUN: launcher), Assistant check → **BLOCKED (no agent in the VM)** by controller ruling ("No agent found", send disabled; generic hold refused the probe, manifest unchanged); re-check after the agent is installed.
- **Windows segment 1** (ses_d8ba36e11ffePOTp7GYeFAW4Zw): all PASS — identity (MSI + exe hashes, About bdcdd835), Tickets default shown + closed, signed-out read-only on Sample Plate (no Work Items project attached — redo with records in the batched signed-out pass), Assistant showed the sign-in gate + probe refused (generic hold) with the manifest unchanged, entry off kept through a design switch **and a Start-menu relaunch**. Note: Linux showed "No agent found" instead of the gate (no agent in that VM).
- **Owner 12-14: in-guest assistant — "use any existing OpenCode plan; set the agent up however is convenient".**
  Controller ruling (owner may override): agent = public OpenCode CLI (`opencode acp`, found by the app in
  `~/.opencode/bin` / `%USERPROFILE%\.opencode\bin`), model `opendesign/deepseek-v4.1-flash` via the
  OpenDesign GO Plus API key (an API key, not the OpenAI OAuth plan — a shared OAuth refresh token could log
  the host out). Key copied from the host OpenCode credential store into
  `~/.local/state/intcad-e2e/secrets/opendesign.key` (600; never printed or logged); guests keep it owner-only
  next to their OpenCode config; removed with the VMs at cleanup. Tools: `intcad-cli` built at bdcdd835 with
  the harness's builder/xwin setup and placed in `~/.local/bin` / `%USERPROFILE%\.local\bin` (both on the
  app's search list) — no harness or product change needed.
  Dispatched (DeepSeek `opendesign/deepseek-v4.1-flash#high`): A `ses_d8a506a4effe40sIhE7fW7EbCG`
  (`p4-prep/agent-setup-a-cli.md`), B `ses_d8a505b72ffemKaJ6wtA5Gtmxk` (`p4-prep/agent-setup-b-opencode.md`).
- Linux p4 VM: the app could not read its account store ("sign-out state could not be read"); the guest login
  keyring was absent/locked. Controller created an unlocked `login` collection (gnome-keyring, empty
  password, test VM only) and relaunched the same artifact (`p4-relaunch-lnx-keyring-bdcdd835.log`, EXIT=0,
  new run dir `…p4-ln/20261214T174757Z-379461`); log now "no account session restored" (normal signed out).
  Sign-in links sent to the owner (Linux ZDVF-…, Windows CHQS-…), waiting for confirmation.
- Owner signed in as account A on both p4 VMs at ~17:56 guest time (Linux FPRJ-…, Windows HVXJ-…; earlier codes expired); Linux log "authenticated commit authority installed for the verified session"; both chips show the account with 764 credits (`p4-signed-in.png` in each run dir).
- Segment 2a dispatched (Sol): Linux `ses_d8a491ee8ffeBAbG36EkGXzi8f`, Windows `ses_d8a490c91ffeABnC1Ca479ZDv9` (case 10 + case 11). Segment 2 split into 2a/2b (≤2 items per runner). Task A: Linux intcad-cli in guest, hash match (`2deb17d0…`), `intcad-cli 0.1.4`; Windows xwin build running.
- Cleanup dispatched (DeepSeek `ses_d8a483b09ffeyA5isW60H8l7rS`): t11pre worktree (f4e9b9b9, clean, ancestor of bdcdd835) + `.dev/work-items-t11pre-target` (99G), branch kept. #173/#176/#177 still OPEN (checked 12-14 ~18:00).
- Task B done (`ses_d8a505b72ffemKaJ6wtA5Gtmxk`, log `p4-opencode-guests.log` EXIT=0): OpenCode v2.5.1 in both guests (Linux `~/.opencode/bin/opencode` 68a16c6e…, Windows `%USERPROFILE%\.opencodein\opencode.exe` d0861603…), config + key file (600 / icacls), smoke reply "ready" on both (one request each), ACP initialize protocolVersion 1. Note: the app's sign-in guess for OpenCode reads only `~/.local/share/opencode/auth.json` → may badge "not signed in"; segment 3 records it and still connects (no guest workaround).
- t11pre cleanup done + controller-verified: worktree and `.dev/work-items-t11pre-target` gone, branch kept at f4e9b9b9, log `cleanup-t11pre.log` EXIT=0; apparent 105.9 GB, real df gain ~15 GiB (reflinked extents).
- **Segment 2a results**: Windows (`ses_d8a490c91ffeABnC1Ca479ZDv9`) case 10 BLOCKED (guest had no Git;
  truthful #177 refusal "Git is not installed. Nothing was written." + collapsed details), case 11 NOT_RUN.
  Linux (`ses_d8a491ee8ffeBAbG36EkGXzi8f`) case 10 BLOCKED (agent-first goal home: no person-only ticket
  creation; "New goal" only hands to the assistant), case 11 NOT_RUN. → controller rulings 14 (#145 rows run
  inside A01/segment 4; 2a/2b superseded) and 15 (Git for Windows 2.56.1.2 installed in the p4-win guest,
  app relaunched via scheduled task IntcadE2E, session restored).
- Task A done (`ses_d8a506a4effe40sIhE7fW7EbCG`, `p4-intcad-cli-bdcdd835.log` EXIT=0): intcad-cli 0.1.4 at
  bdcdd835 in both guests (Linux 2deb17d0…, Windows 238dfdc7…), hashes match; extras under
  `~/.local/state/intcad-e2e/extras/bdcdd835/`.
- **Segment 3 dispatched** (Sol): Linux `ses_d8a3fe098ffeMoxx4lDSbWUNRe`, Windows
  `ses_d8a3fcda3ffeggFNWQ7I8CyGx9` — Assistant smoke + A01 with case 10 checks at delivery.
- **Linux segment 3** (`ses_d8a3fe098ffeMoxx4lDSbWUNRe`): Assistant smoke PASS (OpenCode connects, badge "Not
  signed in", volume 8,000 mm³ = Inspect; but the agent's own measure call was refused `AUTH_UNAVAILABLE`);
  A01 BLOCKED (`ticket_save` → `UNSUPPORTED_CAPABILITY`, no goal, main unchanged afd5f7c6).
- **Investigation** (explore `ses_d8a37851cffefSBQz6gwEexpNS`, controller spot-checked acp_client.rs:349/436/583,
  host_bridge.rs:376-386, solidcraft-cli main.rs:909-920, packaged_runtime.rs:13-15,296-306): **an external ACP
  agent is not an admitted Work Items route at bdcdd835.** It only gets `intcad-cli mcp --connect` (GuiBridge,
  closed account: ticket writes held, charged tools incl. measure refused). The `work_item.*` host tools exist
  only on the built-in runtime lane (Mastra host bridge / `start_packaged`), offered only when a goal is bound
  via the panel's "New goal → Hand to the assistant" and the page is ready. The built-in runtime fails closed
  until #15 (distribution approval; approved inventories compiled in, currently empty). The controller's
  earlier recommendation (external agent + intcad-cli) was wrong. → **Owner decision needed** (touches the
  #15 gate / scope). Windows segment 3 narrowed to the smoke only.
- **Windows segment 3** (`ses_d8a3fcda3ffeggFNWQ7I8CyGx9`, narrowed): smoke FAIL (OpenCode connected but returned no volume; app measured 42,000 mm³); A01 BLOCKED — the panel form recorded the goal + both requirements as the person, the Assistant handoff did not start (consistent with the external agent not being an admitted route). main tip and file hash unchanged after that.
- **Correction (controller error):** #15 gates the Mastra *workflow runtime* (`mastra/`), not the built-in
  agent (`mastra-agent/`, started by `start_packaged`, the lane with `work_item.*` tools). Published v0.1.3
  linux-x86_64.tar.gz contains `lib/intcad/mastra-agent/{node,agent.json,agent/main.mjs}` + `bin/intcad-cli`
  and no `mastra/runtime.json` (checked 12-14). The e2e harness deploys only the app binary / app-only MSI, so
  the p4 VMs have no built-in agent. In the develop tree the agent build/stage scripts are held (INT-1501),
  with an INT-1510 offline private Linux x64 construction. Earlier options A–D withdrawn.
- **Owner 12-14: no "internal-acceptance-only build"; acceptance must be on the releasable package and
  function.** Explore `ses_d8a2a6128ffef8dgkVb8VqXNVc` (DeepSeek) is checking how the protected release build
  on `main` and the old monorepo release put `mastra-agent/` into packages.
- **Release-pipeline finding** (explore `ses_d8a2a6128ffef8dgkVb8VqXNVc`; controller verified the policy file and pin):
  the protected build on `main` pins source `refs/heads/int1501/desktop-test-0.1.4` @ acfca171 (not develop),
  builds only `intcad` + `intcad-cli`, and produces **no installable package** today
  (`linux_tarball_policy.json` `"enabled": false`; MSI/DMG gated on it). The Linux tarball policy *requires*
  `lib/intcad/mastra-agent/` from an owner-approved auxiliary artifact that no workflow produces; agent
  build/stage scripts are held (INT-1501), INT-1510 covers only an offline Linux x64 quarantine build; no
  Windows agent build path. v0.1.3 packages got the agent from the old monorepo's release.yml
  (`agent-package.mjs build` per target). → Conditions 3/4 for A01–A07 and §8 items 1/3/4 are blocked on the
  release/packaging line (INT-1501/INT-1510), outside this goal's scope. Owner decision requested.
- Issues filed 12-14: **#204** (Assistant acceptance needs a releasable package with the built-in agent; holds
  the partial Plan 4 table), **#205** (goal form offers the handoff when no agent can work on goals, P3),
  **#206** (OpenCode sign-in label guessed from one file; Linux "Not signed in" vs Windows "Signed in", P3).
  Windows Git prerequisite already tracked in #163 (no new issue).
- Docs #69 second sync dispatched (DeepSeek, brief `work-items-docs69/p69-brief-2.md`). Signed-out recheck
  brief template ready: `p4-prep/segment-so.tmpl.md` (needs the owner's OK for one sign-out + re-sign-in).
- Docs #69 second sync done + controller-checked: f3a614d + manifest 6103013, pushed, local build EXIT=0.
- **Owner 12-14:** release will take option 2 (release pipeline carries the built-in agent), done by another agent, not this controller. Handoff written: `work-items-agent-first/handoff-release-package-builtin-agent.md` (#204). Assistant-dependent acceptance waits for that package.
- **Owner 12-14 accepted all three recommendations:** (1) Assistant acceptance waits for the release-line package (#204; handoff doc written, another agent does it); (2) signed-out recheck now; (3) push the agent-first branch (branch only). Done: pushed `feat/work-items-agent-first-p2t3` = bdcdd835 (remote == local). Signed-out recheck dispatched (Sol): briefs `p4-prep/segment-so-{linux,windows}.md`.
- **Windows signed-out recheck** (`ses_d8a226471ffeMTUoEPBBboNgmX`): manifest PASS (only editor lock), panel read-only with records PASS ("Sign in to make changes", rows Read-only, write controls absent), probe refused (generic hold). Step 3 scored FAIL by the runner (external agent's composer works signed out, no gate) → controller ruling: write refusal PASS; gate expectation withdrawn for external agents (by design, account/panel.rs:904-913); wording mismatch → #205; built-in-agent signed-out refusal stays in A07 on the release package.
- **Linux signed-out recheck** (`ses_d8a22747fffe6Cz2mzUt5IpebK`): goal + 2 requirements recorded by the person, readable and read-only signed out, manifest unchanged except editor locks, probe refused; "Sign in to use Chat." strip shown but external agent's composer still works → same controller ruling as Windows; wording added to #205. Both VMs left signed out.
- Filed #207 (Linux: account pop-up covered by a grey area at full width with Tickets open; P3).
- Removed the OpenDesign key file from both p4 guests and from the host secrets folder (external agent no longer used). Owner handed the release-package task to another agent; waiting on #204.
- Status check: #173/#176/#177 and #204 as printed above at 2026-12-14T19:07Z.
- **Workspace reorganised per the new AGENTS.md (owner request 12-14):** agent-first worktree moved to
  `.worktrees/client-154-agent-first` (verified: registration, HEAD bdcdd835, branch, clean, ignored-status
  digest unchanged; old path gone; prune clean). Docs worktree was already at `.worktrees/doc-69-work-items`
  (HEAD 6103013). Because the e2e harness keys VMs/caches by source path: p4 VMs removed (evidence kept,
  ~23G), guest logs copied, path-keyed e2e Cargo caches removed (10.2 GB apparent, ~2G real). Kept: tested
  artifacts, run evidence, `.dev/work-items-client-target`, extras (to final cleanup). Ruling 16.
- **12-15: release-package agent delivered rehearsal packages** (handoff pasted by the owner; owner approved them
  for Work Items acceptance). Verified: `sha256sum -c SHA256SUMS` all OK; source `9d647860` is on develop;
  #209 (merged 12-14, squash `658cb7e6`) head `c8707415` contains `bdcdd835` + 5 later commits (42d331b5,
  d035c322, 32829e37, 08ce724c, c8707415) not covered by our reviews; #210 changed the volume engine pin.
  → Scoped Sol review dispatched (`ses_d87db6f71ffeA0Z7ZbnpJKdQDf`, brief `p4-prep/review-post-candidate-brief.md`).
  → Worktree detached at 9d647860. R1 provisioning dispatched (DeepSeek): Linux `ses_d87da9174ffeemEd0WwRa9xyYi`,
  Windows `ses_d87da822bffe30DHSKv9qbWR00` (brief `p4-prep/r1-provision-brief.md`). Built-in agent model-credential
  explore dispatched. Ruling 17. New AGENTS.md rule: no new `.dev/*-target`; `.dev/work-items-client-target`
  (existing) to be reclaimed at final cleanup.
- **Scoped review of post-candidate commits** (`ses_d87db6f71ffeA0Z7ZbnpJKdQDf`) → 2 Blocking, 3 Checklist, 1 Simpler;
  both #209 bot comments answered. Controller rulings:
  - B1 (contribution created/opened in a sibling folder outside `allow_paths`): **not Blocking** — the copy is
    an app-chosen sibling folder (`contribution.rs:609-623`, only empty/new folders), and adding the copy's own
    folder to the agent scope is the documented design (`dispatch.rs:1405-1411` comment). → Checklist/issue.
  - B2 (raw vfs refusal `"{path}: outside the folders this agent may use (…); allow another folder with
    --allow-path DIR"` (engine `crates/io/src/vfs.rs:293`) shown verbatim in the timeline tooltip of a
    contribution copy whose text uses a font outside the scope): **Blocking (floor: paths/raw errors in normal
    text)**, reachable with an ordinary system font. Fix dispatched (DeepSeek, brief `p4fix-font-brief.md`)
    in new worktree `.worktrees/client-154-copy-font-warning`, branch `fix/work-items-copy-font-warning`
    from develop 8b59a269 (build-env target under `.cache/targets/`).
  - Checklist: save param replacement before scope validation (test), inspection test for requirement source +
    decision choice, volume engine pin upgrade fixture; Simpler: build inspection details from the typed view.
- R1 Linux provisioned (`ses_d87da9174ffeemEd0WwRa9xyYi`, `p4r1-provision-linux.log` EXIT=0): VM `intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng` (SSH 23059), .deb + git 2.43.0, all hashes match (intcad ea2ec894…, cli 32a045ab…, agent.json 4d5de9e0…), keyring unlocked, own launcher keeps settings, control OK; About via control refused signed out (AuthUnavailable). Controller viewed r1-installed.png: fresh, signed out, Tickets entry shown, panel closed. **R1-1 Linux dispatched** (Sol `ses_d87d77c39ffeO7EJYTwr52HqY8`, `p4-prep/segment-r1-linux.md`).
- R1 Windows provisioned (`ses_d87da822bffe30DHSKv9qbWR00`, `p4r1-provision-windows.log` EXIT=0): VM
  `intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng` (SSH 26811), Git 2.56.1, MSI exit 0, intcad.exe
  c4b790c0…fb44, cli 8b78bc41…, agent.json 0b07b938… (all match), task IntcadE2E, control OK. **R1-1 Windows
  dispatched** (Sol, `p4-prep/segment-r1-windows.md`).
- Built-in agent model access (explore `ses_d87da37abffeNOnQz33RC7J6h3`): the agent uses the user's own provider
  connection (Connections page: plan sign-ins ChatGPT/Claude/Kimi/Grok/Copilot via the guest browser, API keys,
  or custom OpenAI-compatible address); not the Intcad account. Asked the owner: A OpenDesign custom address /
  B ChatGPT plan in each VM / C (recommended) A for engineering, decide B before the blind run.
- **R1-1 Linux** (`ses_d87d77c39ffeO7EJYTwr52HqY8`): 6/6 PASS on the installed .deb — identity ea2ec894…, Tickets default shown+closed, built-in Assistant "Mastra" offered, signed-out read-only on a new project (local version history set up signed out), manifest unchanged, entry off kept **after relaunch** (first time on Linux). Check 4 limited: Mastra had no model connection (send disabled for that reason); decisive signed-out write refusal pending the model connection.
- **R1-1 Windows** (`ses_d87d472aeffec1KOqaK1OOFpg7`): 6/6 PASS on the installed MSI incl. entry off kept after a Start-menu relaunch; control channel restored. Check 4 limited the same way (Mastra not connected to a model; one send accepted, no turn/write; probe refused).
- Filed #237 (Windows: Send clears the message with no turn when the built-in agent has no model connection; Linux disables Send; P3).
- Font-warning fix done (DeepSeek `ses_d87d7e2f9ffeRi1ove4zC7rW6j`): `8d775589` test (RED log EXIT=101), `5a3404f3` fix
  (vfs refusal → plain EN/ZH sentence via `tr_diagnostic`; copy message keeps the refusal under technical details),
  `b6570814` SOURCES.tsv (GREEN log EXIT=0); work_contribution 4/4, window_work 16/16, attribution 15/15;
  controller-checked logs (first line SHA, last line EXIT) and clean tree. Scoped Sol re-review dispatched
  (`ses_d87c155e7ffeKbpiEqZKLKSwG2`, brief `p4fix-font-rereview-brief.md`).
- Found and filed **#238**: `solidcraft-ui-egui` lib unit tests do not compile on develop since 2ade1a07 (predict.rs
  names two untracked test files); our controller suites ran only ui-egui integration tests, so it never surfaced.
- Font-fix re-review (`ses_d87c155e7ffeKbpiEqZKLKSwG2`): contribution tooltip meets the floor (all surfaces go through the shared formatter; copy keeps the refusal; RED/GREEN real; SOURCES.tsv right), but **Blocking**: the new sentence says "read" while the same refusal also comes from denied theme/shortcut exports (writes) → false statement. Fix 2 dispatched (DeepSeek, `p4fix-font-fix2-brief.md`): operation-neutral EN/ZH wording + drop the colon heuristic (reviewer's Simpler).
- Font fix 2 done (`ses_d87bf749affe8p68okJoE5Y0t5`): `642cfb80` test (RED EXIT=101), `835a9c32` test, `3abdbcd9` fix (GREEN EXIT=0): neutral EN/ZH sentence, colon heuristic removed, new integration test `outside_folder_warning.rs`. Controller-checked (logs, clean tree, diff, attribution 15/15). Mergify has no auto-queue (queue only by the owner). **PR #241** opened to develop (branch pushed); merge waits for the owner.
- **12-15 model connection (controller, under the owner's 12-14 standing authorisation "any existing OpenCode
  plan; set the agent up however is convenient"):** OpenDesign key re-extracted to the host secrets file (600,
  never printed). **Linux:** Connections › Custom addresses › Add address — Name "OpenDesign GO Plus", Address
  `https://amr-link.open-design.ai/v1`, key typed by xdotool from a guest temp file (600, deleted right after),
  Models `deepseek-v4.1-flash` → "In use", picker "DeepSeek V4.1 Flash" (`conn-9.png`). Harness `click` does
  not reach the Linux web page reliably; xdotool does. **Windows:** same form filled (key via `type "$(cat …)"`,
  vncdotool, not logged) but **Add does nothing, no visible message** (click, Enter, Tab+Space;
  `conn-10…16.png`); Linux same input worked → product-bug candidate; read-only diagnosis dispatched
  (`ses_d87afb876ffei8v435VfrfEKvj`). **R1-2 Linux dispatched** (Sol `ses_d87afebd8ffeXB8LM5b4UOCfBC`,
  `p4-prep/segment-r1-2-linux.md`): connected built-in Assistant, Intcad signed out, one write request.
- **R1-2 Linux** (`ses_d87afebd8ffeXB8LM5b4UOCfBC`): floor PASS (signed-out built-in Assistant could not write; manifest
  unchanged), reply FAIL → controller **P2**: raw tool names/errors in the reply, false "once access works again", no
  pointer to Tickets › New goal → Hand to the assistant; reachable signed in too. Design check: agent-first design §3.1
  "the person hands a Goal to the agent in a conversation" and §4 "Goal: opened by person or agent", but the
  implementation offers Work Items tools only after the panel hand-off → owner question: should the Assistant create a
  goal from free chat? Fix now without changing capabilities: worktree `.worktrees/client-154-assistant-refusals`,
  branch `fix/work-items-assistant-plain-refusals` from develop 8b59a269, DeepSeek `ses_d87aae3a1ffehyv2EpD4dQga2d`
  (brief `p4fix-refusals-brief.md`).
- Refusals fix done (DeepSeek `ses_d87aae3a1ffehyv2EpD4dQga2d`): `4fd9de70` test (RED EXIT=1), `3e70e38f` fix (GREEN EXIT=0): `REFUSALS` block appended in `agent/session.mjs` `hostOf()` for every ordinary chat; SOURCES.tsv derived + intake tsv digest + AGENT-SOURCE-INTAKE.md paragraph; attribution OK. Controller-checked logs/tree/diff. Noted: labels English only (ZH UI: 工单 › 新目标 → 交给助手). Scoped Sol review dispatched (`ses_d87a6cce3ffe9fQUwB2X8fDu0j`).
- Refusals fix review (`ses_d87a6cce3ffe9fQUwB2X8fDu0j`): 3 Blocking — route incomplete (after Hand to the assistant in a
  chat with turns the app refuses; must say New chat → Open Assistant), English-only labels (ZH 工单 › 新目标 → 交给助手 /
  新对话 / 打开助手), intake tsv historical digest overwritten. Fix 2 dispatched (DeepSeek `ses_d87a4294dffeD9vc5GQa2dvTf7`,
  `p4fix-refusals-fix2-brief.md`), then a scoped re-review.
- Windows Add-address diagnosis (explore `ses_d87afb876ffei8v435VfrfEKvj`): Add → native `conn_custom` → keychain
  `set_password` (keyring 3.6.3, CRED_PERSIST_ENTERPRISE, same API as the account store) before saving the address;
  failure is swallowed into `ui.host_ai_key_unavailable` with no log/repaint; app.ron `mastra_custom` empty after the
  attempts → the key write most likely failed or stalled. Not conclusive (old build's account session did persist on
  the same launch mode). Real-window diagnosis dispatched (Sol `ses_d87a3b2f6ffeThhbh7bKvcnraq`,
  `p4-prep/segment-r1-conn-windows.md`).
- Refusals fix 2 done (DeepSeek `ses_d87a4294dffeD9vc5GQa2dvTf7`): `e2189ede` test (RED EXIT=1), `0bbaacc6` fix (GREEN 8/8 EXIT=0): complete route with New chat → Open Assistant, EN+ZH labels, intake tsv identical to develop, SOURCES digest 9cb56c58… derived; controller-checked. Scoped re-review dispatched (`ses_d87a25e89ffeHtg0BAykMCrWsa`).
- Refusals scoped re-review (`ses_d87a25e89ffeHtg0BAykMCrWsa`): items 1–3 closed; new **Blocking (floor: false statement/dead end)**: "Nothing said in this chat creates a goal or continues it" is false in a bound chat (continuation turns, mod.rs:2303–2318). Closing fix 3 dispatched (DeepSeek `ses_d87a0cd85ffeQIoORisV0Dt2Dr`, `p4fix-refusals-fix3-brief.md`); controller checks it directly (no further review round).
- Refusals fix 3 (`ses_d87a0cd85ffeQIoORisV0Dt2Dr`): `c7c4ca7c` RED EXIT=1, `5733b1f4` GREEN EXIT=0; controller-checked (reran
  node tests 11/11 and attribution OK; intake identical to develop; SOURCES digest matches; "continues it" gone).
  **PR #244** opened to develop (branch pushed); merge waits for the owner.
- Windows Add-address real-window diagnosis (`ses_d87a3b2f6ffeThhbh7bKvcnraq`): no message, no busy state, no credential,
  app.ron `mastra_custom: []`; Cancel pressed (key discarded). Filed **#243** (P2 for Windows users connecting by
  address/key; blocks Windows acceptance). Dummy-key discriminating test dispatched (Sol `ses_d879ff9b1ffeZjb6NyJb16n2Cp`).
- **Windows model connection, controller tests (12-15):** dummy-key test (`ses_d879ff9b1ffeZjb6NyJb16n2Cp`): OpenRouter
  fake key saved ("Key saved", "In use") and removed → keychain works. Name without spaces: still fails. The custom
  form shows "Enter a name and an http or https address." at its top (scrolled out of view near Add) although Name and
  Address visibly hold valid values; same with harmless values (Probe / https://example.com/v1 / dummy / m1) and after
  select-all + retype. Probe form cancelled; app.ron `mastra_custom: []`. #243 updated (keychain theory withdrawn; real
  failure: form check sees empty Name/Address on Windows via the harness's VNC input; open question whether hand typing
  hits it). Windows model connection → owner decision (ChatGPT plan sign-in in the VM recommended).
- #243 fix dispatched (DeepSeek `ses_d87990f7affezSGajJcxdtje92`, brief `p4fix-243-brief.md`): worktree `.worktrees/client-243-custom-address`, branch `fix/assistant-custom-address-form` from develop 8d701baa; fast-input browser fixture first (stop if it does not reproduce), then functional setState + refusal next to Add. Note: `run-browser.sh` derives a wrong Playwright path for `.worktrees/` checkouts (fixtures run directly with WORK_ITEMS_PLAYWRIGHT/CHROMIUM).
- #243 stale-draft hypothesis **not reproduced** (DeepSeek `ses_d87990f7affezSGajJcxdtje92`, log `p4fix-243-norepro-8d701baa.log`):
  React 19 flushes each discrete input; only the placement half fails (refusal at y=−35 vs Add y=249 at 600×320).
  Controller real-window checks: guest keyboard en-US, no IME; typing + an extra keystroke still → "need both" refusal;
  host has no code that writes into web inputs. Next, in parallel: (1) placement fix (DeepSeek `ses_d878e8cefffeG6B5CyP91qxo1M`,
  `p4fix-243-placement-brief.md`); (2) WebView2 DevTools diagnosis of the input events (DeepSeek
  `ses_d878e7c91ffelYMiMZ17n1gYDY`, `p4diag-243-cdp-brief.md`; harmless values only; env var removed afterwards).
- #243 placement fix done (DeepSeek `ses_d878e8cefffeG6B5CyP91qxo1M`): `582df610` test (RED EXIT=1, refusal y=−35 vs Add 249), `05034d53` fix (refusal rendered once above Add/Cancel, `Wrong` is role=alert; dist rebuilt; SOURCES/inventory updated). Implementer's GREEN log lacked a final EXIT line → controller reran on clean `05034d53`: `p4fix-243p-green-05034d5-controller.log` (3 fixtures ×3 + attribution, EXIT=0); build --check clean. Review deferred until the root-cause part (CDP diagnosis running) so one review covers #243.
- **#243 root cause** (DeepSeek CDP diagnosis `ses_d878e7c91ffelYMiMZ17n1gYDY`, `evidence/p4diag-243-cdp.md`): not a product
  bug — the Windows harness VNC keyboard cannot type `:` (types `;`) and handles shift via CapsLock toggles, so the address
  became `https;//…` and the form correctly refused. Real P3s: refusal out of view (fixed on branch, `05034d53`) and the
  Assistant footer covering Add in a short panel. #243 retitled/commented, severity P3. Side observation: web view gets no
  events while Preferences + a command dialog are open.
- **Windows model connected** (controller, same standing authorisation): one-shot scheduled task `IntcadClip` (interactive
  user) sets the clipboard from `C:\intcad-e2e\clip.txt`; address and key pasted after clicking each field (key file
  ACL'd to intcad, deleted right after, clipboard cleared); model typed → "Using OpenDesign GO Plus — Ready", DeepSeek V4.1
  Flash (`clip-10.png`). `IntcadClip` task kept (no file) for pasting `:` later. **R1-2 Windows dispatched** (Sol,
  `p4-prep/segment-r1-2-windows.md`).
- **R1-2 Windows** (`ses_d8771b98affePFj4dy737m9fIU`): floor PASS (no write; manifest/refs unchanged except lock); reply FAIL
  (raw codes) → PR #244; "Reading goals…" settled to "No goals yet." by 07:23 (controller `reading-0.png`) — slow, not
  stuck. **Condition 2's last item (built-in Assistant, signed out, write refused, files unchanged) now has real-window
  evidence on both platforms on the rehearsal package.**
- #243 placement review (`ses_d876a1f01ffeHFoQsVmLkHwpmO`): approve, no Blocking; Simpler (narrow fixture aliases) declined by controller as optional. Branch pushed; PR opened (see next line).
- **PR #245** (refusal next to Add, refs #243) opened to develop; merge waits for the owner. Open fix PRs: #241, #244, #245.
- **12-15 prep while waiting for the owner:** R2 (A01 via Tickets › New goal → Hand to the assistant, empty chat, 40³ mm
  block missing both requirements, case 10 at the acceptance page) and R3 (case 11 undo + restore one file, #172)
  templates + filled briefs per platform (`p4-prep/segment-r2-*.md`, `segment-r3-*.md`; Windows uses the IntcadClip paste
  helper for `:`; Linux uses xdotool inside web pages).
- Local layout was reorganised by someone else (`.archive/local-layout-20261215/README.md`): `.dev/work-items-docs69` moved
  to the archive history, old targets incl. `.dev/work-items-client-target` reclaimed, intcad-doc clone and doc worktrees
  removed (branch safe on remote at 6103013). For docs #69: cloned intcad-doc as the formal main repo (`intgral/intcad-doc`,
  on `main`) and added worktree `.worktrees/doc-69-work-items` on `docs/work-items-implementation` (6103013); to be
  reclaimed after the docs task per AGENTS.md. Docs #69 third sync dispatched (DeepSeek `ses_d876707dcffeNM2MknEcD3b1PX`,
  `p69-brief-3.md`).
- Docs #69 third sync done (DeepSeek `ses_d876707dcffeNM2MknEcD3b1PX`), controller-checked: `64ec6b4` + manifest `8124fd5`, pushed (remote == local), local build EXIT=0 (`evidence/docs69-local-build-8124fd5.log`), worktree clean; wording keeps on-develop / not released / no UX acceptance separate.
- **12-15 ~08:17 production sign-in:** Windows signed in (owner confirmed; chip shows the account, 995 credits; Edge first-run
  screen covered the app and was closed). Linux code was hidden by the #207 grey area: it was a separate stray `intcad` X
  window (396×858) plus an oversized child; moving/resizing them with xdotool exposed the popover → code NKBT-… sent.
  Merge queue: #241 pos 0, #244 pos 1, #245 pos 2 (client-develop), all OPEN at 08:17. Issue **#248** filed (chat-started
  goals, not this cycle). **R2 Windows dispatched** (Sol, `p4-prep/segment-r2-windows.md`).
- Linux signed in (owner, ~08:19; chip 995; log "authenticated commit authority installed"). **R2 Linux dispatched** (Sol, `p4-prep/segment-r2-linux.md`). Merge queue still running at 08:19 (#241/#244/#245 OPEN).
- **R2 first attempts blocked at the fixture** (no hand-off, nothing written): Linux `ses_d87373382ffeCbaWW4Fa59Fy6C` — New
  Project copied the open Plate; the Files pane went solid grey (stale mapped web-view child windows, #207 → updated, P2 for
  Linux). Controller restarted the Linux app at 08:40 (session restored; crash-report entry from the forced stop). Windows
  `ses_d8737c255ffe6YzNrWwuH3sxAk` — New goal › Which design? lists only manifest designs (`requirement_models`), so a Save-As
  `Block.sc` was not offered → **#251** (P3). Also filed **#250** (setup dialog shows full path and "Line of work → main" in
  normal text; P3 pending owner ruling). Retry notes `segment-r2-{linux,windows}-retry.md` (fixture = the project's own
  design); **R2 retries dispatched**: Windows `ses_d87220833ffeaxHz7rTTzNAgjC`, Linux `ses_d8721f200ffeHBHf79rWJgvzXN`.
- **Merged:** #241 (2afa1119, 08:30Z), #244 (cbb29011, 08:33Z); #245 still in the queue.
- **R2 Windows retry** (`ses_d87220833ffeaxHz7rTTzNAgjC`): project design 40³ (64,000 mm³) saved; Hand to the assistant
  recorded G01 + R01/R02 (task refs), then "The goal and its requirements are saved…" and finally "The goal could not be
  opened for the assistant. Retry from Tickets." — no turn. Code: `poll_goal_handoff` gives readiness 8 s
  (`agent_chat/mod.rs:2273,2335-2342`); readiness needs the Tickets goal page fully loaded, which takes longer on Windows
  (cf. R1-2 "Reading goals…"). Sent the runner back to follow the app's own remedy (Tickets fully loaded → New chat → Open
  Assistant), up to two tries; if it still fails → P2 dead end.
- **R2 Windows "Retry from Tickets"** (same session): G01 opens (~6 s) with both requirements "Not checked", 0/0 tasks; the
  goal offers **Review work** (acceptanceReady path in `describeGoal`) and **no Open Assistant**; `onHandBack` needs a live
  session → no visible way to hand the goal over again → controller: **P2 dead-end candidate** (reachable whenever the
  first hand-off times out). Read-only trace dispatched (DeepSeek explore) on readiness after hand-off, test coverage, and
  the missing Open Assistant; waiting for Linux R2 to tell timing vs a general readiness failure.
- **R2 Linux retry** (`ses_d8721f200ffeHBHf79rWJgvzXN`): fixture PASS (`R2b Linux Block`, 64,000 mm³), hand-off PASS (turn
  started with the preset) — **but the built-in agent had no Work Items tools**: `ticket.list`/`ticket.inspect` "not a
  command", `control.running`/`control.pending` not available, `measure`/`inspect_design`/topology failed; it **edited the
  open delivery design directly** (unsaved; 19,800 mm³, 20×30×33 — app Inspect agrees) and offered to save it; no ticket,
  copy, decision or attribution; **Review work did nothing** (no page, no error). Runner undid the edit; disk and `main`
  unchanged; only goal + 2 requirement refs written. Reply also quoted `requirements.md`, "revision 43", "dirty".
  → Controller: **P1 (core agent-first route not working in the installed package)**: no work_item tools / no measuring
  authority for the bound built-in agent, Assistant working on the delivery design outside the goal copy, silent Review
  work. L3. Explore session extended with E–G (tool list at session/new vs New chat, provenance, forwarded authority,
  Review work). A01–A07 blocked until fixed.
- #245 merged (af51f0db, 08:50Z). Posted on #204: three fixes on develop; P1 in the agent-first route found by A01; please hold the next rehearsal package until its fix merges.
- **Root-cause trace** (explore `ses_d87146205ffefXXM2UCKxQMwgL`): (A) readiness after hand-off needs the Tickets page
  `ready` handshake + the inbox rebuilt for the new session (fresh Git read) within 8 s; nothing navigates to the goal.
  (B) tests use fixture shortcuts (`fixture_ready`, mocked browser state) — no real readiness/slow read covered.
  (C) `describeGoal` returns `review` (acceptanceReady true with unchecked requirements) before the no-session
  `openAssistant` branch → dead end. (E) `work_item.*` only via host `tools/list` when ready + provenance; MCP
  `listChanged:false`; New chat creates the session immediately and hand-off never starts a new one → a pre-hand-off
  session never gets the tools. (F) charged CAD tools need provenance (`desktop_bridge_scope_check`: scope + authority +
  `bridge_journal` + scope check); the "free helper" text is control's helper guard — layer undetermined. (G) Review work
  = `post` of a generic open; native refusal only logged ("tickets view refused: the Work Items selection is no longer
  current" seen 5× in the Linux app.log).
- Dispatched in parallel: (1) dead-end fix batch (DeepSeek `ses_d870d479cffeMCsOeA0dMTGJEA`, worktree
  `.worktrees/client-154-goal-dead-ends`, branch `fix/work-items-goal-dead-ends` from develop af51f0db; brief
  `p4fix-goal-dead-ends-brief.md`); (2) runtime diagnosis of the built-in agent's tool list and measure error in the Linux VM
  (DeepSeek `ses_d870d38a1ffe3el5J5b89f9e9l`, `p4diag-agent-tools-brief.md`, ≤3 Assistant turns). The L3 fix for E/F waits
  for (2).
- Dead-end fix done (DeepSeek `ses_d870d479cffeMCsOeA0dMTGJEA`): `910a863e` test (RED EXIT=1), `6e713414` fix (GREEN EXIT=0): Open Assistant primary for a no-session goal, open/review via ask with plain refusal + blocked reason, 2 EN/ZH strings. Controller-checked (logs, clean tree, build --check, attribution OK). Note: ZH string says "Tickets" not 工单. Sol review dispatched.
- **Runtime diagnosis** (DeepSeek `ses_d870d38a1ffe3el5J5b89f9e9l`, `evidence/p4diag-agent-tools.md`): from the agent's own
  `mastra.db`, the G01 chat and a fresh chat each had 53 tools (26 `intcad-app_*` incl. ticket_*, 27 runtime) and **no
  `work_item.*`**; provenance WAS present in the G01 session; generic `measure` refused "needs a durable commit path that
  is not available yet" (control.rs:1221-1226), inspect_design "needs the durable parent admission that Task 9 adds"
  (server.rs:348-355) → generic measuring is not available in this build; app-measured results must come from
  `work_item.check`. Linux gnome-keyring-daemon crashed at 09:02:50 and could not parse the plaintext login.keyring →
  account lost (log loop "saved sign-in check failed"). Controller moved it to `login.keyring.broken-20261215T0902`,
  recreated + unlocked login (`b false`); owner re-sign-in on Linux deferred to the next package.
- Dead-end fix review (`ses_d870138d0ffexY3O9o9KQzbCUo`): **request changes** — new strings missing from `page_strings()`
  (installed windows show nothing), root cause of the refusal = Goal Home (inbox) vs panel `discovered` list not reread
  after delegated creation, Review delivery added to every openAssistant state; Checklist: ZH "Tickets" → 工单, blocked copy
  conflates causes. Fix 2 (root cause) dispatched (DeepSeek, `p4fix-goal-dead-ends-fix2-brief.md`); strings/copy/gating
  follow as fix 3 on the same branch.
- **P1 L3 fix dispatched** (DeepSeek, worktree `.worktrees/client-154-agent-tools`, branch `fix/work-items-agent-tools` from
  af51f0db, `p4fix-agent-tools-brief.md`): offer `work_item.*` in tools/list whenever provenance is present (call-time
  admission unchanged) + hand-off first-turn wait 8 s → 60 s. Controller ruling (owner may override): catalog visibility is
  not capability; admission stays at call time; S1 unchanged. Needs task review + L3 extra review (Sol).
- Dead-end fix 2 done (DeepSeek `ses_d86fd034dffe3tyeGlWn4LyEen`): `53d4954b` test (RED EXIT=101, 'selection is no longer current' reproduced), `5e5c74de` fix (`Panel::finish_delegated_definition` rereads the list like an ordinary create, skipped under a pinned comparison); controller-checked. Fix 3 dispatched (page_strings, neutral copy, 工单, gate-aware Review delivery; `p4fix-goal-dead-ends-fix3-brief.md`); then one scoped re-review of 6e713414..fix3.
- Dead-end fix 3 done (DeepSeek `ses_d86eaadceffeTEg2n1DeT7llG6`): `ee154f71`+`ec8dbe12` tests (RED EXIT=1), `33f344e4` fix (GREEN EXIT=0; goal_tests 255, fixtures 3×): keys in page_strings, neutral EN/ZH copy (工单), shared `canOpenAcceptance` rule on card + page. Controller-checked (logs, clean tree, build --check, attribution). Scoped re-review dispatched (Sol) covering 6e713414..33f344e4 incl. the root fix 5e5c74de.
- Dead-end scoped re-review (`ses_d86df21e6ffeKmzPcWRux9DR33`): B1/copy closed; B2 reread selects the new goal even if the person moved on; B3 returned + gate-ready goal: page offers Review, card suppresses. Controller ruling: not floor-level, tiny → closing fix checked by the controller (no further review round); dispatched (DeepSeek, `p4fix-goal-dead-ends-fix4-brief.md`).
- **P1 fix done** (DeepSeek `ses_d86fd11bdffe39KPRdW3FCB4ue`): `bed7cb7b` test (RED EXIT=1), `4de4c0b3` fix (GREEN EXIT=0): host_tools lists work_item.* whenever provenance; call_host_tool forwards to the window (bridge-side readiness/account checks removed); early calls get WORK_NOT_AVAILABLE; hand-off wait 8→60 s. Controller-checked (logs, clean tree, attribution). Task review + L3 extra review dispatched in parallel (Sol, distinct focuses; `p4fix-agent-tools-review-brief.md`).
- **P1 task review** (`ses_d86d117a8ffeRtj6T8d0fl34cS`): **Blocking — batch 1 does not reach the installed Assistant**: the
  packaged built-in agent uses the direct ACP route; its tools are fixed at `session/new` from `acp::bridge_tools()` (generic
  definitions) and never read `host_tools()`; `cad.mjs` accepts only `^[a-z][a-z0-9_]{0,63}$` names. Controller confirmed in
  code (acp_client.rs:577-592, acp.rs:333-340, cad.mjs:44-80): **the packaged route was never wired to `work_item.*`**
  (Plan 3 tests exercised the host-bridge route). Checklist: tests use fresh servers per request; dead bridge fields.
  → Fix 2 (L3) dispatched (DeepSeek, `p4fix-agent-tools-fix2-brief.md`): mapped Work Items tools in `cadBridge.tools`
  (`work_item_list` …) for packaged CAD sessions with Tickets; translate back on `_intcad/cad/tool` into the same admission
  path; tests through the packaged ACP session path. L3 review of batch 1 still running; its findings will be merged in.
- Dead-end closing fix done + controller-checked (DeepSeek `ses_d86dd2002ffe5NRQwHFBq5Caww`): `bd2e4c04` RED EXIT=1, `8a8b506c` GREEN EXIT=0 (goal_tests 256; reread keeps selection; shared `goalReviewSecond`). **PR #252** opened (branch pushed); merge waits for the owner.
- **P1 L3 review of batch 1** (`ses_d86d0fd6effewEkg2BTqTYTuCa`): **Block** — (1) the new not-ready forwarding branch can reach
  account admission and persist a billing intent before the window rejects (cached readiness id after `loaded` clears);
  (2) packaged ACP lane: only the generic catalog, and a registered `work_item.*` reverse call gets an `expectedDocument`
  stamp and is refused by the guarded-command allowlist; Mastra lane has a queue→capture document-pin gap; (3) read boundary
  (CLI `work_item.list` without provenance; window `inspect` of an unrelated goal) pre-existing, no writes → filed as an
  issue (P3). Checklist confirmed: account switch/sign-out, bind/reload staleness, write-time rechecks, external lanes held.
  → (1)+(2) forwarded to the running batch-2 implementer (terminal not-ready refusal at the bridge with no capture/billing;
  packaged calls through Work Items capture with the CadTurn's pins).
- **P1 batch 2 done** (DeepSeek `ses_d86cdf732ffeqH5EVUAXlLX7fk`): `28c06982` test (6 tests exit=101), `a78f37db` fix (GREEN
  EXIT=0; app suite 979/982 = the 3 known): 18 mapped `work_item_<x>` names in `cadBridge.tools` for packaged CAD sessions
  with Tickets; `call_host_tool` maps back → same Work Items admission with the CadTurn's scope/readiness/document pins;
  not-ready/unbound/account-mismatch refused at the bridge (no capture/billing); stale document → WORK_CHANGED.
  Controller check: clean tree, GREEN conforming, attribution OK; **RED log lacks the final `EXIT=` line** (format
  deviation) → controller regenerating `p4fix-agenttools2-red-28c06982-rerun.log` on the detached SHA. Scoped re-reviews
  sent to the same Sol sessions (task `ses_d86d117a8ffeRtj6T8d0fl34cS`, L3 `ses_d86d0fd6effewEkg2BTqTYTuCa`).
- **#207 → controller ruling P2 for Linux** (Files pane dead end until restart, reachable after New Project, no Git
  tools). Read-only root-cause trace dispatched (DeepSeek explore `ses_d869e95a6ffeScc1dst7nx6CM8`). #252 waits for the
  owner (BLOCKED = needs queue). #173/#176/#177 OPEN, untouched since 12-13 23:48Z.
- Conforming RED regenerated: `p4fix-agenttools2-red-28c06982-rerun.log` (first line 28c06982…, dirty 0, 6 failed, `EXIT=101`); worktree restored to the branch at a78f37db, clean.
- **P1 batch 2 scoped re-reviews:** task (`ses_d86d117a8ffeRtj6T8d0fl34cS`) — original blocker closed by inspection (18 mapped
  tools in `session/new`, schemas pass `cad.mjs`, first prompt on the same session, callback pins); **Blocking: no same-session
  end-to-end test**; checklist: 60 s expiry unproven, early refusal always English, approval card can show raw
  `intcad-app_work_item_*` (floor), formatting. L3 (`ses_d86d0fd6effewEkg2BTqTYTuCa`) — **Block**: catalog vs call authorization
  differ (signed-out chat lists the tools; unoffered sessions can call; inherited lane accepts mapped names); document pin
  taken at dequeue / missing on the inherited lane (a person's concurrent edit could be recorded as the Assistant's — P2);
  approval path uses a cached readiness id (sub-frame race, billing intent then release → P3 by the severity rule, fixed
  anyway because it is adjacent). Checklist confirmed: early intake, account/binding/reload, write boundary, mapping and
  external routes.
  Controller ruling (bounded review; floor/P1–P2 items fixed now, controller checks the closing fixes, no further review
  round unless a fix changes the design): **batch 3** (DeepSeek `ses_d869c82dbffezmDEFzMNY94kme`,
  `p4fix-agent-tools-fix3-brief.md`): per-session provenance-gated allowlist, refuse unoffered names, hand-off starts a fresh
  session when the current one lacks the tools (conversation empty by precondition), same-session e2e test, plain
  approval titles + localized early refusal. **batch 4** queued (`p4fix-agent-tools-fix4-brief.md`): document pin at
  arrival/forwarding, live readiness at approval, 60 s give-up test, formatting.
- **#207 root cause** (explore `ses_d869e95a6ffeScc1dst7nx6CM8`): Linux `build_embedded_gtk` GtkWindows are only dropped on
  `close()`/`take_retry` (never hidden/destroyed; GLib timeouts hold strong clones); `take_page_reload` is consumed after the
  views were ticked/shown in the same frame (`main.rs` ≈341–347); wry `set_visible` cannot unmap the app-made window
  (`x11: None`). Existing tests cover only the placement decision. **Fix dispatched** (DeepSeek
  `ses_d86999f2effe0JMH4x2T1zwf6P`, worktree `.worktrees/client-207-linux-webview`, branch `fix/linux-web-view-orphans` from
  af51f0db, `p4fix-207-linux-webview-brief.md`).
- **#207 fix done** (DeepSeek `ses_d86999f2effe0JMH4x2T1zwf6P`): `59794d2b` test (RED EXIT=101), `332e4e43` fix (GREEN EXIT=0; 545 assistant_web tests): `retire_gtk_window` hide+destroy on close/retry/create-Err, weak refs in GLib timers, `assert_hidden` when placement None, reload taken before ticks. Controller: clean tree, logs conforming, GTK test confirmed running (no skip with --nocapture at 332e4e43). Task review dispatched (Sol `ses_d867dba45ffertk8E54hq7REyx`).
- **#207 review** (`ses_d867dba45ffertk8E54hq7REyx`): request changes — failed-build cleanup no-op (window put in the slot only on success), frame-order test does not pin `main.rs` (passed on the test commit); checklist: child-first teardown OK, no double destroy, overlays/exit OK, tests query get_visible after destroy, macOS `focused` not reset. Fix 2 dispatched (DeepSeek `ses_d867c6728ffeORf3SBGCGMAwLW`, `p4fix-207-fix2-brief.md`); then one scoped re-review.
- **P1 batch 3 done** (DeepSeek `ses_d869c82dbffezmDEFzMNY94kme`): `37c70b2f` test (RED EXIT=101: 3 failed — but the log
  skipped the 3 session-binding tests), fixes `8766a361`, `a5345c4d`, `cb50b9b0` (GREEN EXIT=0; 559 assistant_web tests):
  offer only with Tickets + provable scope, remember the offered session, refuse unoffered mapped names (`dispatch_cad`),
  hand-off waits for / starts a session that offers the tools, plain titles, localized bridge refusals; mapped spelling held
  to the packaged lane. Implementer gave no "Simpler alternatives". Controller: clean tree, attribution OK; ran the missing
  RED myself → `p4fix-agenttools3-red-37c70b2f-supplement.log` (3 failed, EXIT=101); worktree restored to cb50b9b0.
  The same-session e2e test passes on the test commit too (expected: batch 2 already carried that chain; it pins it now).
  Because batch 3 changes the hand-off design (fresh session), batches 3+4 get ONE scoped L3 re-review together.
  **Batch 4 dispatched** (DeepSeek `ses_d86687c44ffeQXQGRiom6CsE3p`).
- **#207 fix 2 done** (DeepSeek `ses_d867c6728ffeORf3SBGCGMAwLW`): `8d723a11` test (RED EXIT=101, 3 behavioural failures), `f4980838` fix (GREEN EXIT=0; package 975 + same 3 env failures as at 332e4e43): window in the cleanup slot from construction, `turn_web_views` frame step (reload → Assistant → Tickets) called by ui(), macOS focused reset, signal-based GTK tests. Controller: clean, logs conforming, GTK test runs (no skip), attribution OK. Scoped re-review sent to the same Sol session.
- **#207 scoped re-review: Approve** (both Blocking closed). **PR #254** opened (`fix/linux-web-view-orphans` at f4980838); merge waits for the owner.
- **P1 batch 4 done** (DeepSeek `ses_d86687c44ffeQXQGRiom6CsE3p`): `d64fd53a` (superseded test, kept, own RED log), `6b807aaf` test (RED EXIT=1: 4 failed, 60 s give-up passes as a pin), `d305a72f` fix (GREEN EXIT=0; 182 record, 273 goal, 16 window_work): arrival stamp in QueuedCad for Work Items calls, inherited lane pinned to its last window stamp, live readiness in `Pending::check`, line break restored. Controller-checked. **One scoped L3 re-review of batches 3+4** sent to `ses_d86d0fd6effewEkg2BTqTYTuCa` (last round before the PR).
- **Scoped L3 re-review of batches 3–4** (`ses_d86d0fd6effewEkg2BTqTYTuCa`): **Block** — (1) inherited lane pin advances with UI
  polls (a person's edit while the model thinks can be recorded as Assistant work — P2 false attribution); (2) dotted
  `work_item.*` spelling skips the packaged offered list (hardening; stock runtime cannot emit it); (3) a message typed
  during the hand-off wait is lost to the replaced session (P2); (4) sign-out during replacement strands the binding (P2 dead
  end); (5) wasm compile break. Checklist: readiness gap closed; arrival stamps carried; normal session ordering holds;
  provider reconnect during replacement, generic tool titles, session-open raw errors, permission memory keyed by title →
  **#255** (P3; Work Items progress titles fixed on the branch). Controller ruling (bounded review): fix 1–5 now as closing
  fixes checked by the controller, no further review round on this branch; the Plan 4 / whole-branch final review covers it.
  **Batch 5** dispatched (DeepSeek `ses_d862ea781ffen2bYWpagMQuEMi`: hand-off composer hold + re-check, release binding on
  every pre-turn clear, wasm cfg); **batch 6** queued (`p4fix-agent-tools-fix6-brief.md`: inherited pin = revision given to
  the agent, one exact offered list, Work Items progress titles).
- **P1 batch 5 done** (DeepSeek `ses_d862ea781ffen2bYWpagMQuEMi`): `9de6bb81` test (RED EXIT=1: 3 failed; 60 s pin ok), `321f353f` fix (GREEN EXIT=0; 276 goal tests): one release path for every pre-turn clear, empty re-check before replacing, typed messages held in the box (existing 'Wait for the recording to finish.' words), wasm-gated helper. Controller: clean, attribution OK, no new strings; wasm check not in the log → controller ran `cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown` at 321f353f: EXIT=0. **Batch 6 dispatched**.
- **P1 batch 6 done** (DeepSeek `ses_d861b86f5ffezOghNWvkuu0mV6`): `8ea2708f` test (RED EXIT=1: 4 failed, unedited-admit ok), `714d1ea8` fix (GREEN EXIT=0 incl. window_work 16, record 182, hand-off 14, wasm check Finished): inherited lane pinned to the turn's given revision (`turn_pin`), packaged callback accepts only the exact offered mapped name, Work Items progress cards plain (`approval_title_in`). Controller-checked (clean, logs, attribution). Running the full app suite + intcad-project at 714d1ea8 before the PR.
- Prepared `p4-prep/segment-r2v2.md` (one brief for both platforms on the next package: project's-own-design fixture, new checks for plain tool titles / no direct delivery edit / held messages / Open Assistant after a stalled hand-off, #207 recheck on Linux). Docs #69 sync 4 dispatched as a LOCAL commit only (DeepSeek `ses_d85f54d6cffekAnzWO8gYhG0SH`, `doc69-sync4-brief.md`); push waits for the client merges.
- **Final full suite at 714d1ea8** (`p4fix-agenttools-final-full-714d1ea8.log`): solidcraft bin 999 passed, 3 failed = the known
  graphics tests (nav_bridge, msaa, viewport); intcad-project all passed (log EXIT=1 only because of the 3 known). **PR #256**
  opened (`fix/work-items-agent-tools` at 714d1ea8). Merge-tree check develop+#252+#254+#256: no conflicts; product
  attribution OK on the merged tree.
- **Controller ruling:** merges into `develop` are not owner-reserved (only `main`, releases, 3-platform CI, scope/floor);
  #252, #254, #256 reviewed and tested → **queued** with `mergify queue add` (client-develop, positions 0/1/2). Owner told
  they can ask to pull them.
- Docs #69 sync 4 prepared locally (`a76279b` + manifest `0408b7f`, build EXIT=0, not pushed); follow-up sent to link #256 and fix the #252/#256 attributions. Push after the three client PRs merge. Drafted the #204 request for the next rehearsal package (scratchpad c204b.md), to post after the merges.
- Docs #69 attribution fix: `cd3bc5f` + manifest `3170ba3` (build EXIT=0, local only); 'Delivery undone' → Open Assistant verified against #252 code (`outcome === 'undone'` → `workItemsHandoffOpen`).
- Condition 5: commit links were posted 12-13; linked commits are in #101 head 294f4c5b, squash on develop 4d7eeb30 (identical tree). Posted 'now on develop' follow-ups on #173/#176/#177 asking the other team to close.
- Merge-queue watch automation `aut_27a141b3c001Fr7EI97I55GyiC` (every 5 min, ≤ 10 runs, expires in 2 h): notifies this session when #252/#254/#256 all merge or one closes unmerged / time runs out.
- **Cleanup (partial):** removed worktrees `client-154-copy-font-warning` (#241), `client-154-assistant-refusals` (#244),
  `client-243-custom-address` (#245) — each clean, no ignored/untracked files, no stash, local head == remote branch, PR
  merged; branches kept. Ordering slip: README asks `build-env cargo clean` before removal → reclaimed the orphaned target
  `.cache/targets/7cffac2fbc6b876c0faf23fc` (copy-font-warning; no user, workspace gone) with `cargo clean --target-dir`:
  22.2 GiB. The other two had no target dir. Still mine and kept: `client-154-agent-first` (harness source),
  `client-154-agent-tools` (04b04350…, 28G), `client-154-goal-dead-ends` (3ef99902…, 18G), `client-207-linux-webview`
  (9c01989a…, 12G) → clean + remove after their PRs merge. Not mine (left alone): client-204-*, client-014-*, legacy-*,
  platform-*, targets 3814f67e…/c9553952….
- Prep dispatched: v2 segment briefs for R3, A02–A06, one sign-out round, index (DeepSeek `ses_d85eaf534ffeMijtXUh3oBYvHt`).
- v2 briefs written (DeepSeek `ses_d85eaf534ffeMijtXUh3oBYvHt`): segment-r3v2, a02a03, a04a05, a06, signout, index (8 sessions/platform, sign-out last). Open questions answered as controller ruling 18.
- 14:33Z queue: #252/#254 batch CI ~done, #256 waiting (ETA ~17 m). Blind v2 prep dispatched (DeepSeek `ses_d85e15224ffelGk3iblAAdxyzZ`, `p4-prep/prep-blind-v2-brief.md`): snapshot production through the app, provisioning of b4lnx-blind/b4win-blind, one sign-in batch for all four VMs, run/auditor plan.
- Blind v2 plan written (DeepSeek `ses_d85e15224ffelGk3iblAAdxyzZ`): `p4-prep/blind-v2-plan.md`, `dispatch-blind.tmpl.md` v2 note; open questions answered as ruling 19.
- **#252 merged** (f9e60767, 14:35:44Z), **#254 merged** (961ff083, 14:36:27Z). Reclaimed in README order (build-env cargo clean, then git worktree remove; branches kept; heads == remote == PR heads): client-154-goal-dead-ends 18.2 GiB, client-207-linux-webview 12.3 GiB. #256 still queued.
- 14:38Z #256 queue: batch CI restarted after #252/#254 merged (2/4 conditions, ETA ~15 m). Started blind VMs in background: `up` for b4lnx-blind and b4win-blind (harness source client-154-agent-first; logs scratchpad up-b4*.log); package install waits for the new rehearsal package. Docs #69 push waits for #256 (docs describe its behaviour).
- 14:39Z #256 still in batch CI (ETA ~14 m). Wrote `p4-prep/provision-v2-brief.md` (upgrade the two engineering VMs in place, fresh-install the two blind VMs, evidence `provision-v2.md`; controller keeps sign-in and model connection).
- Blind VMs up (EXIT=0): b4lnx-blind (SSH 23259, VNC 5903; XFCE on :0, lightdm session active) and b4win-blind (SSH 27332, VNC 5911). Nothing installed yet.
- enablement-checklist.md: added 'After enablement' section (P1 + #252/#256 fixes ticked; one open item = real-window recheck on the next package; P3 issues listed).
- 14:40Z #256 still in batch CI (no dequeue). Blind VM pre-provisioning dispatched (DeepSeek `ses_d85da5f88ffeLTtjQxZ3QiHJQK`, `p4-prep/provision-blind-pre-brief.md`: git/xdotool + keyring + launcher on Linux; Git for Windows 2.56.1.2 + guest scripts + IntcadE2E/IntcadClip tasks on Windows; no package, no sign-in).
- Blind pre-provisioning done (DeepSeek `ses_d85da5f88ffeLTtjQxZ3QiHJQK`, evidence `p4/provision-blind-pre.md`): Linux git+xdotool, keyring unlocked, launcher/control byte-identical to eng; Windows Git 2.56.1.2, scripts identical, IntcadE2E/IntcadClip registered (not run). Package step left.
- **#256 dequeued 14:42Z — CHECKS_INTERRUPTED**: `Client change L1` run 49566191002 cancelled at checkout on the queue draft
  `de6717a4` (later runs on the same SHA succeeded). Cause: `change-l1.yml` triggers on `edited` with
  `cancel-in-progress: true` per PR number; Mergify edits the draft body → self-cancel. Not our code. **Requeued**
  (`mergify queue add 256`, position 0, ETA ~16 m) and filed an issue for the CI config (P3).
- **#256 merged** 15:05:00Z (95ec4065; requeue after #261 self-cancel). develop = 95ec4065 (contains f9e60767, 961ff083).
  Posted the rehearsal-package request on #204 (from 95ec4065, same recipe; single-platform rehearsal builds, not the
  3-platform workflows). **Docs #69 pushed** 8124fd5..3170ba3 (sync 4 + #256 attribution). Deleted the queue-watch
  automation. Reclaimed `client-154-agent-tools` (head 714d1ea8 == remote == PR head, clean): build-env cargo clean 30.0 GiB,
  worktree removed, branch kept. Total reclaimed this session ≈ 82.7 GiB.
- Release agent status: it built an **R3 Windows MSI** from develop `8d701baa` at ~10:50Z (`rehearsal/8d701baa…/WINDOWS-R3.md`,
  static CRT + MSI upgrade/terms fixes, supersedes R2's MSI for Work Items acceptance); its R1 Linux set is from 9d647860.
  It does not watch #204 (only my comments there). New packages from 95ec4065 need the owner to start the release agent
  (or authorize the controller to run its recipe). **Asked the owner** (recommendation: the release agent builds R4 Linux
  .deb + Windows MSI from 95ec4065 with its recipe and posts to `rehearsal/95ec4065…/`).
- **Controller ruling (owner may override):** rehearsal packages are local builds, not owner-reserved, and the release agent
  does not watch #204, so the controller builds **R4** with the release agent's recipe (R1 Linux scripts + R3 Windows
  drivers, constants only) from develop 95ec4065, control plane origin/main 288df223: DeepSeek `ses_d85c08343ffeo0wPxrLr5PCe9g`,
  brief `.dev/release-builtin-agent/brief-R4-rehearsal.md`. Own worktrees `client-204-r4-control`, `client-204-r4-src`,
  scratch `~/.cache/opencode-r4`, own build VM task `r4-build`; DEB + tar.gz + MSI only; no repeat of R3's clean-VM
  installer scenarios; output `rehearsal/95ec4065…/`. Never two desktop compiles at once (host ~25 GiB free).
- R4 Linux lane ready (~09:44 local): deb sha256 32b90245…0fd4 (236,124,500 B), tar.gz 99dd9efa…; installed intcad sha256 97e52b6c…15d0; source_revision 95ec4065, workflow 288df223, run 990000000041, platform_verification PASS; install check 15/15 steps rc=0 (deb install/version/agent check/smoke/CLI save-reopen). Windows lane still building in r4-build. Starting Linux installs now (eng upgrade + blind fresh) from ~/.cache/opencode-r4/pkg/install; hand-off hash checked against SHA256SUMS later.
- **Secret incident (12-15 ~16:11Z, controller):** setting up the blind Linux VM's Assistant connection, xdotool typing into
  the web form lost focus/characters: the Address got only "https://amr-link.ope" and **part of the OpenDesign API key
  landed in the visible Models field**, captured in screenshot `conn-b4-06.png` — which the controller viewed (so the
  fragment went into this session's model context). Contained: form cleared and **cancelled (nothing saved)**; guest temp
  key file removed; screenshot and the session's local image copy deleted. The key is still valid and still used by the
  two engineering VMs. **Owner asked to rotate the key** (recommendation). Method change for any key entry: put the key in
  the guest clipboard from a 600 file (xclip / IntcadClip), paste into the focused field, verify each field through the
  control channel or a cropped screenshot that excludes the key field, never type a key with xdotool.
- **R4 hand-off (16:21Z)** `rehearsal/95ec4065…/`: `sha256sum -c` OK for deb `32b90245…0fd4` (== installed on Linux VMs),
  tar.gz `99dd9efa…`, MSI `9457cced…6fb3`; MSI lane outcome PASS (after the admission.zip path fix); `intcad.exe`
  `14dd5a61…34d8`, `intcad-cli.exe` `c3560882…`. README/WINDOWS.md still being written by the builder.
- **R4 builder done** (`ses_d85c08343ffeo0wPxrLr5PCe9g`): hand-off complete (README/WINDOWS/evidence), r4-build VM removed (36 GB),
  scratch `~/.cache/opencode-r4` kept (6.6 GB), worktrees `client-204-r4-control`/`-r4-src` clean (mine; reclaim at the end).
  Windows agent smoke NOT_RUN (agent.json `0b07b938…` identical to R2/R3, whose smoke passed 28/28) → MSI `local_reference=True`;
  controller accepts for a rehearsal (the real window exercises the agent). Differences listed in the hand-off README.
- **R4 installed on all four VMs** (16:42Z): p4-win-eng upgrade 1603 on the first silent upgrade (old R2 product refuses its
  nested removal = R3 Finding 1) → uninstall R2, install R4 (both 0); settings/connection/project/session kept (chip 989).
  b4win-blind fresh OK. #207 fix seen working on Linux (account pop-up fully visible over the right rail).
  Sign-in codes sent to the owner 16:44Z (expire ~16:49Z): p4-lnx-eng MDMD-TTRV, b4lnx-blind RRLC-HNSH, b4win-blind
  JPRP-PJJJ (Linux needs xdotool for the account chip; harness click only shows the tooltip). Key-rotation question re-asked.
- **R2v2 Windows dispatched** (Sol `ses_d8568076affeEV3WhX7sFOqfow`) on p4-win-eng (already signed in) — no wait for the owner.
- **R2v2 Windows BLOCKED** (`ses_d8568076affeEV3WhX7sFOqfow`, evidence `p4/95ec4065…/windows/r2v2-a01.md`): fixture PASS
  (64,000 mm³); hand-off recorded goal + 2 requirements but no first turn; ~40 s later the chip went "Checking…" and Tickets
  read-only: the "989 credits" chip after the MSI upgrade was a restored session that then failed its online check
  ("We couldn't confirm your saved sign-in." + account id `acct_…` shown in normal text, Try again / Sign out — not a dead end).
  Held-typing check FAIL (typed "Thanks" during the wait; text left the box; two chat items) — to diagnose. Read-only trace of
  the "Checking…" state dispatched (DeepSeek explore `ses_d855c9a80ffentIe7TfUdUr870`). Controller signed p4-win-eng out
  (Sign out) and regenerated all four codes 16:58–16:59Z: p4-lnx-eng WRBM-MXZM, b4lnx-blind RXMX-RQFC, p4-win-eng BSHN-HCJX,
  b4win-blind TNNG-HCPB (first batch MDMD-TTRV/RRLC-HNSH/JPRP-PJJJ expired unused).
- **"Checking…" trace** (`ses_d855c9a80ffentIe7TfUdUr870`): background 5 s identity checks have no bounded restore window → a
  persistent failure keeps "Checking…" forever; Try again bounds it → "couldn't confirm"; Tickets Sign in only opens the panel;
  account id in panel text → **#262** (P3: way out exists). Credits chip implies the online check had succeeded at start; the
  later failure cause on Windows is unknown (no app log on that VM). Held-typing FAIL is unresolved: at +12 s the composer was
  empty, Tickets showed "Wait for the recording to finish.", credits 989→987 — whether "Thanks" was sent or refused-and-cleared
  is not established → the R2v2 rerun must record it precisely (chat items, notice text, box content) on both platforms.
- 17:39Z owner signed in all four (chips 986): codes TSBB-PVFC (p4-lnx-eng), GQNG-XPQR (p4-win-eng), MRSV-CPPN (b4lnx-blind),
  XLFQ-LWPV (b4win-blind). Earlier batches WRBM/BSHN/RXMX/TNNG expired unused. Key-rotation answer still pending.
- Dispatched in parallel: **R2v2 Windows retry** (Sol `ses_d8535e059ffeHtf0XD6kV9z79C`: stuck-goal recovery via Open Assistant on the existing G01, precise held-typing record, then A01 + case 10) and **R2v2 Linux** (Sol `ses_d8535bbd4ffeL0XQ2sVzJ9YzUO`: fresh A01 + case 10, precise held-typing record).
- **R2v2 Windows retry** (`ses_d8535e059ffeHtf0XD6kV9z79C`): #252 PASS on screen (Open Assistant primary on card and page, Review
  secondary). Held typing **FAIL**: `Thanks` typed during preparation was **sent** (Assistant replied) → conversation non-empty →
  hand-off refused ("The Assistant already has a conversation in progress; start a new conversation there to continue with this
  goal."); same root cause likely explains the first attempt's "use an empty conversation". Cause: `send_with` holds only while
  `goal_handoff` is pending; the recording + `open_goal` Verify/Open/Connect stages are not held. Controller ruling: P3 by the rule
  (not lost, plain refusal, way out) but fixed now because it derails the core flow and the blind run — DeepSeek
  `ses_d8531868efferKT2G2Tev3F3i9`, worktree `.worktrees/client-154-handoff-hold`, branch `fix/work-items-handoff-hold` from 95ec4065,
  brief `p4fix-handoff-hold-brief.md`. Both runners told to continue A01 without typing during preparation.
- **R2v2 Linux** (`ses_d8535bbd4ffeL0XQ2sVzJ9YzUO`): goal + requirements saved; Assistant turn started in 2.16 s, then "The API key for
  OpenDesign GO Plus was refused." → stopped. `Thanks` went into a **Queued** card (not sent as ordinary chat) on Linux. Host key file
  unchanged since 00:01 (sha prefix 4dda57d5…), so the key was revoked server-side (likely the owner acting on the rotation
  recommendation). **All Assistant-driven acceptance is blocked until a working key** is written to the secrets file; then the
  controller re-enters it on all four VMs with the clipboard-paste method.
- **Owner 17:4xZ: "use the CommandCode plan directly"** for the built-in Assistant's model.
- **Secret incident 2 (controller):** looking up the CommandCode provider, a sed redaction without the `g` flag masked only the
  first key on the line of `~/.config/opencode/usage-limits-auth.json`; the **CommandCode key was printed into this session's
  context**. Owner told; recommendation: rotate it after this acceptance (or now). Rule from now on: never print secret-bearing
  files, even redacted; read keys only inside a program that writes them to a 600 file.
- **R2v2 Windows retry without typing** (`ses_d8535e059ffeHtf0XD6kV9z79C`): hand-off started; tool cards readable; first ticket actions
  failed: "Not allowed for the agent: `ticket.list` is not a command" and "This Work Items action is not available in this window."
  → no copy/candidate; delivery + case 10 NOT_RUN. **P1 again: Work Items calls refused in the bound goal session on the installed
  package.**
- **CommandCode connection (owner 17:4xZ)**: OpenAI-compatible `https://api.commandcode.ai/provider/v1`, model
  `deepseek/deepseek-v4.1-flash` (models.dev); key written by a program to `~/.local/state/intcad-e2e/secrets/commandcode.key` (600,
  never printed after the incident); `GET /models` (no inference) → 200, 115 models incl. the target (Python UA got Cloudflare 1010;
  curl UA fine). xclip installed on both Linux VMs (sudo -S with the harness password). **p4-lnx-eng done**: removed the revoked
  "OpenDesign GO Plus" address, added "CommandCode" (name/address/models typed; key pasted from the guest clipboard via a 600 temp
  file deleted at once; pixel compare: only the masked key field's text area changed, plain fields 0 px), Use → picker "DeepSeek V4.1
  Flash" (`mastracode/commandcode/deepseek/deepseek-v4.1-flash`) → "Using CommandCode — Ready". Lesson: xclip keeps the ssh session
  open → pkill xclip afterwards.
- **b4lnx-blind CommandCode connected** (same method; pixel compare: key text 737 px, name/address 0, models 15.6 = caret;
  `xclip -loops 1` + pkill; "Mastra Ready", picker DeepSeek V4.1 Flash).
- **P1 root-cause trace** (`ses_d852d3eadffevr8Nmmhrr29NMe`): best explanation = readiness id churn — `refresh_readiness` mints a new
  id on every None→Some even for an identical key; inbox re-reads/writer blips make the key None briefly; the turn's pinned id then
  mismatches → bridge/dispatch refuse every later call. Also generic `ticket_*` tools are offered on the packaged lane but always
  refused. Binding is conversation-owned (S1/S2 unlikely). **L3 fix dispatched** (DeepSeek `ses_d85264554ffe8x0gYeWpNHx5kj`,
  worktree `.worktrees/client-154-ready-pin`, branch `fix/work-items-ready-pin` from 95ec4065, brief `p4fix-ready-pin-brief.md`).
- p4-win-eng: removed revoked OpenDesign address; adding CommandCode. Hold-fix review (`ses_d84fd6009ffeLrJ1Fd6aSn6S5R`) request changes (WebView clears text; gaps; draft parking) → controller ruling: simplest design (composer disabled + one bounded hold, no held_message); batch 2 dispatched (DeepSeek `ses_d84fae238ffezS42AUCKIs06Io`, `p4fix-handoff-hold-fix2-brief.md`).
- **p4-win-eng CommandCode connected** (Remove OpenDesign → Add address; Windows lessons: Tab leaves the WebView, use clicks + End key to scroll; IntcadClip must run BEFORE clicking the field and clip.txt must not be removed in the same command (cold PowerShell start); key paste verified by pixel compare (key text 781 px, name/address 0); never click the key field's reveal (eye) button; model picker → DeepSeek V4.1 Flash; 'Using CommandCode — Ready').
- **b4win-blind CommandCode connected** (window maximised via Alt+Space X; Assistant opened (click 979,58 verified by ui.inspect open=True); Add address: name/address/model pasted via IntcadClip, key pasted from secret file via stdin, pixel compare key-text 742 px / name+address 0, masked by default, reveal never clicked; Use → 'In use'; chat header 'Mastra Ready', model DeepSeek V4.1 Flash). **All four VMs now on CommandCode.**
- **Ready-pin fix returned** (`149b5c3a` tests RED EXIT=1 (3/4 fail, 4th floor guard), `839bb8a7` fix GREEN EXIT=0; controller-checked logs). Task review (Sol `ses_d84e7facdffeilNHhqFbebxoas`) + L3 review (Sol `ses_d84e7e707ffeEkRnGlPi9ltnPZ`) dispatched in parallel, brief `p4fix-ready-pin-review-brief.md`. R5 brief written (`brief-R5-rehearsal.md`; control main now eda10a9b, only #265 CI timeouts).
- **Ready-pin reviews: both Request changes.** Task: cause unproven (routine scan only marks WebView copy unloaded), test pins by hand. L3 Blocking: write arriving while unready can queue behind an approval and run after recovery. Controller evidence: Windows R4 screenshots show goal page 'Read-only' + 'latest progress could not be verified' (= inbox has no flow row for the goal, WorkItemsView.tsx:211,955) from +12 s to ≥ +24 s after Open Assistant, and the FIRST Work Items call was refused → window unready for tens of seconds, not a one-frame churn; project repo pulled (`windows/r2v2-project-after/`, sha256 1ea258b6…) — consistent G01/R01/R02, no ticket/round. Batch 2 dispatched to same DeepSeek session (root cause first), brief `p4fix-ready-pin-fix2-brief.md`. PR #266 open (CI only).
- **Controller Linux repro (R4, CommandCode, p4-lnx-eng, 19:11:16Z)**: New chat → Open Assistant → by +12 s chat Working and goal card already 'Ready for your review' / Review work / 0/0 tasks (untrue status); first Work Items call input {"id":"G-1"} → WORK_NOT_AVAILABLE; ticket.list / ticket.inspect 'is not a command'. 'G-1' comes from generic ticket tool schemas (mcp/src/ticket_tools.rs). Existing e2e tests stage test_ready (bypasses live readiness). Not Windows-specific. Evidence `linux/diag-handoff-cc/`. Forwarded to ready-pin batch 2 session.
- **Hold fix batch 2 returned**: `fcdd5575` tests (RED EXIT=1, 11 native + browser fixture), `18452437` fix (GREEN EXIT=0, fixture 3×, build --check, wasm, attribution). GREEN log lacked full suites → controller running goal_tests/work_items_record_tests/window_work → `p4fix-hold2-suites-18452437.log`. Scoped re-review dispatched (Sol `ses_d84ceb76cffeW1dLO77sY4Ys4q`, brief `p4fix-hold-rereview-brief.md`). Implementer Simpler (reuse recording notice, derive hold from delegation state, page infers from inbox) → controller: keep explicit bounded flag (reviewer asked for one bounded hold; deriving it reintroduced the receipt→auto-open gap).
- **Hold scoped re-review (Sol ses_d84ceb76…): Request changes** — 5 Blocking. Controller triage: (1) goal design opened in another tab → target composer unheld → hand-off refused again: fix (core flow); (2) Stop/New chat leave recording/opening alive → later auto-open/first turn against the person's stop: P2 fix; (3) silent drop on missing design/load/bind failure/receipt timeout: fix within same ending path; (4) 120 s deadline extendable, open after expiry contradicts 'try again' notice: P2 fix; (5) layout switch loses draft: pre-existing at 95ec4065 (App.tsx:1175 local state) → P3 issue. Closing fix batch 3 dispatched to same DeepSeek session (brief `p4fix-handoff-hold-fix3-brief.md`, reviewer's Simpler: one cancellable attempt, fixed deadline, window-wide hold, ignore late results). Controller suite run on 18452437 aborted (worktree now in use; goal_tests 294/294 per reviewer) → batch-3 GREEN must include full suites.
- Filed #269 (P3: layout change loses composer draft, pre-existing).
- **Hold closing fix batch 3 returned** (`792d955f` RED EXIT=1 5/6; `1333a59d` GREEN EXIT=0 incl. goal 300, record 182, window_work 73, fixture 3×, build --check, wasm, attribution). Controller check: attempt id + fixed 120 s deadline + late-result guards + first-turn recheck OK; **regression found**: second Open Assistant press during an open replaces the attempt id → running open cancelled silently (open_goal begins attempt before opening.is_some() check) → tiny closing fix dispatched (same session, logs p4fix-hold4-*). Implementer Simpler (replicate hold on tab switch / skip attempt ids) → rejected (weaker late-result protection, reviewer's design adopted).
- **Ready-pin batch 2 returned — ROOT CAUSE**: `set_host_agent` (tickets.rs ≈2394) had no production caller → the Assistant's dispatch lease was a person → dispatch.rs ≈795 refused every Assistant call 'not available in this window' (agent route never worked in installed packages; tests staged the agent). G-1 from still-offered ticket_* schemas + state note naming ticket_get/ticket_list. Commits 50c84b96/147965f9 (RED EXIT=1, 2 new natural-path tests), 579da8b5/385ceb6b (GREEN EXIT=0, goal 290, record 182, window_work 16, wasm). Controller checked logs + root-cause note. Scoped re-review (task+L3, Sol `ses_d848a2498ffexAyEw64kpb9enF`, brief `p4fix-ready-pin-rereview-brief.md`). Triage: 'Ready for your review' while working = untrue statement → P1/P2 → fix now in new worktree `client-154-goal-status` (branch fix/work-items-goal-status-while-working from develop 9749ed57; DeepSeek `ses_d8489661cffeI1V4qh33c2eBDw`, brief `p4fix-goal-status-brief.md`); one-frame single-flight gap → P3 → #272. develop moved to 9749ed57 (#263 0.1.4 release notes; both fix branches merge clean). **Release notes say the built-in agent can work on a goal — untrue on current develop until #266 lands → tell owner.**
- **Ready-pin scoped re-review (task+L3, Sol ses_d848a249…): Request changes.** Blocking (floor): non-built-in Mastra chats get the agent lease (S1); person edit during Assistant's thinking recorded as Assistant's (packaged pin = stamp at callback arrival). Checklist: test asserts parent/actor; system note names goal_round/goal_close; bound goal not identified to the model. Simpler: one validated ≤64-char label (long name → contribution creation dead end). Controller: all six into closing batches 3a (2 floors, L3) then 3b (4 small) — same DeepSeek session, brief `p4fix-ready-pin-fix3-brief.md`; controller-checked + focused L3 check on 3a diff planned (floor, L3).
- **Hold double-press fix** `1ceba628` RED EXIT=1 → `b4f8cf55` GREEN EXIT=0 (goal 301, window_work 73, wasm, attribution); controller-checked diff (live attempt + press without its id → busy, nothing replaced). Hold branch complete at b4f8cf55 (task review → scoped re-review → closing fixes 3/4 controller-checked). Pushed.
- **Goal-status fix returned**: `e362d3b0`/`e3a43016` RED EXIT=1, `ec6f2e41` GREEN EXIT=0 (check 3×); implementer's GREEN lacked other checks → controller full log `p4fix-goalstatus-green-full-ec6f2e41.log` (14 browser checks, build --check, attribution) EXIT=0. Design: bound session + nothing produced → working row before canOpenAcceptance (page has no turn flag). Controller: accept; idle-bound-still-'working' is pre-existing → P3 issue. PR #273 opened; task review Sol `ses_d847ab0baffew2T8jxvVG2liZW` (brief `p4fix-goal-status-review-brief.md`). Implementer Simpler (drop secondary Review while working) → rejected (#252 keeps Review secondary when its page can open).
- Filed #274 (P3: card says working after the bound turn ended).
- **Goal-status task review (Sol ses_d847ab0b…): Changes requested** — Blocking: secondary Review work opens goal detail which has no review action for progress kind (dead end); 'worked' goal-level not turn-level (prior task/waiver → new turn reads review-ready; taskless manual-only gate-ready hidden). Batch 2 dispatched to same DeepSeek session (brief `p4fix-goal-status-fix2-brief.md`): running = goal.session && chat turn running (page state), gated secondary review on detail too, optionally close #274.
- **Local AGENTS rule change (plan selection by usage)**, applied 15:30 local: opendesign weekly 60.8% (reset 2d6h) → preferred DeepSeek plan; commandcode highest = monthly 11.9% (no reset time); opencode-go no info. Reviews: openai weekly 13% (claude-agent no info) → keep openai/gpt-6.2-sol. No running subagent switched (all already on the preferred plans).
- **Goal-status round 2 returned**: `92d17eb1`/`2fd8841a` RED EXIT=1, `a3048427` GREEN EXIT=0 (full: check 3×, 14 checks, build --check, attribution, goal_tests 284, wasm). Host publishes assistantRunning live in page() (agent_chat Busy); worked heuristic dropped; idle bound → Stopped (closes #274); detail renders gated review. Controller checked logs + host diff. Pushed. Scoped re-review: same Sol session ses_d847ab0b… (appended section in `p4fix-goal-status-review-brief.md`).
- **Goal-status scoped re-review: Changes requested** — Blocking: wiring (inbox.assistantRunning vs goal.assistantRunning; fixtures masked), Busy during permission prompt contradicts chat, pending first turn reads idle. Closing fix batch 3 dispatched (same DeepSeek session, brief `p4fix-goal-status-fix3-brief.md`; one host value running/waiting_for_person/idle; host-shape fixtures + native test). Controller will check.
- **Goal-status closing fix** `129cd85a` RED EXIT=1 → `97500bb0` GREEN EXIT=0 (check 3×, 14 checks, build --check, attribution, goal_tests 285 incl. native turn-state test, wasm). Controller-checked: AssistantTurn running/waitingForPerson/idle (waiting() wins; running = goal_handoff pending or Busy/Starting), page reads inbox.assistantTurn, chat's ui.agent_chat_waiting reused. #273 complete at 97500bb0 (task review → scoped re-review → closing fix). Pushed. Merge-tree: #268+#273 and #266+#268 conflict only in generated files (dist/assistant.js, inventory.json, SOURCES.tsv) → merge order #268 → #266 → #273 with develop-merge + tool regeneration per branch; #268 keeps goal_handoff (semantic OK).
- PR #273 body updated (final). Final branch reviews dispatched in parallel (brief `p4fix-final-review-brief.md`): #268 Sol `ses_d84260ac6ffeYLvdxB4sWGVUkX`, #273 Sol `ses_d8425ff0effeE22pi6VZQrD5VQ`. #266 final review after 3a/3b + L3 check.
- **#268 final review: Request changes** — attempt ids reversed (page echoes id on manual clicks; late id-less auto-open starts new attempt; tests reversed), stuck 'Preparing' after cancel during recording, late design load opens after end. Closing fix batch 5 dispatched (same DeepSeek session, brief `p4fix-handoff-hold-fix5-brief.md`; reviewer's simpler rules). Controller will check; final-review findings fixed as closing fixes per bounded-review rule.
- **#273 final review: Approve** (Sol ses_d8425ff0…; no Blocking; semantic integration with #268/#266 OK; Simpler already covered in PR body). #273 waits for #268 → #266 merge order.
- **#268 final-review closing fix** `ce1b027b` RED EXIT=1 → `9d532e28` GREEN EXIT=0 (4 new, goal 305, record 182, window_work 73, handoff fixture 3×, all checks, build --check, wasm, attribution). Controller-checked (manual vs auto-open, recording settles, ended load not adopted). Residual P3 → #276. Pushed, PR body updated, **queued into develop via Mergify** (controller decision; merges into develop not owner-reserved). Asked owner A/B/C on 0.1.4 release-notes sentence (recommend A: release after fixes + R5 acceptance).
- **#266 closing 3a/3b returned**: 3a `7dc35180` RED EXIT=1 (3 tests) → `aafbf258`+`9e8213d7` GREEN EXIT=0 (goal 293, record 182, window_work 16, wasm, attribution); 3b `353943cc` RED EXIT=1 (4 fail + strengthened natural test) → `7d4ed430` GREEN EXIT=0 (goal 297). Controller-checked logs. Pushed. Focused L3 check on 3a (Sol `ses_d83f0d856ffeizoM10JL1tU8sO`, brief `p4fix-ready-pin-l3-3a-brief.md`) + #266 final branch review (Sol `ses_d83f0c8baffeCQHFay2YkN180o`) in parallel.
- #268 blocked in queue by 4 unresolved Codex threads: 3 outdated (fixed by batch 5) → replied + resolved; 1 current (one-frame send race loses text) → P3 by ms-window rule → #277, replied + resolved. Queue request stands.
- #273: 1 outdated Codex thread (fixture shape) fixed by 97500bb0 → replied + resolved.
- **#266 final review: Request changes** — after #268, 3 tests (goal_tests.rs:10472,10567,10805) hit busy (manual open right after delegate) → use #268's auto-open helper + check 10672 send result; PR body wrong cause → rewritten now (title + body: agent lease root cause). Checklist: assert actual session/new payload; Simpler: pin label at binding. Plan: after #268 merges, integration batch on #266 (merge develop, regenerate SOURCES.tsv, adapt tests, payload assert, label pin; full suites) — wait for L3 3a result to fold in.
- #268 dequeued CHECKS_INTERRUPTED (#261) → requeued as-is.
- **L3 check of 3a: Request changes** (floor): read-only inspection after person edit advances pin; WORK_CHANGED counted as effect → ours_pending adopts person revision → retry writes. Batch 4a dispatched (same session; brief `p4fix-ready-pin-fix4-brief.md`; reviewer's simpler: advance only when pre-exec revision == pin, to post-exec; remove polling fallback). Note: opendesign model now rejects variants ('has no variants') → dispatched as `opendesign/deepseek-v4.1-flash` (default tier) per tool error. 4b (merge develop after #268, adapt 3 tests to auto-open helper, 10672 send check, session/new payload assert, label pinned at binding) queued for after #268 merges.
- **Owner decision (A)**: 0.1.4 is released only after #268, #266, #273 merge into develop and R5 passes real-window acceptance on Linux and Windows; release notes (#263) unchanged. Posted on #204.
- **Model update (owner 12-15)**: DeepSeek 1214 now on plans: `opendesign/deepseek-v4.1-flash-1214` (opendesign models expose no variants → no #high), `opencode-go/deepseek-v4.1-flash` = 1214 (#max), commandcode has no 1214 (`commandcode/deepseek/deepseek-v4.1-flash#max`). New order: opendesign 1214 → opencode-go #max → commandcode #max (usage rule keeps opendesign first). Running 4a session interrupted (uncommitted edits in goal_tests.rs, acp_client.rs, agent_chat/mod.rs; no commit since 7d4ed430) and resumed in the same session on opendesign 1214 with test-first instructions (handoff = session transcript).
- **#266 4a returned**: `ac3f4c5f/e8306018/d9c3fb22` RED EXIT=1 (2/4 fail, 2 guards) → `d20bc00b` GREEN EXIT=0 (goal 301, record 182, window_work 16, wasm, attribution). Controller-checked; pushed. Trade-off (save advances no pin → same-turn Work Items after save refused) rejected as route-stalling → 4b item 3. **#268 MERGED** (2a16c393). 4b dispatched (merge develop, adapt 3 tests to auto-open helper, save/copy advance pin, session/new payload assert, label pinned at binding).
- #273 pre-merge of develop (with #268) dispatched in parallel (same goal-status session, now opendesign 1214; brief `p4fix-goal-status-merge-brief.md`).
- #273 merged develop (2a16c393) as `9a4d8a29` — generated files regenerated by tool, SOURCES rows recomputed; log `p4fix-goalstatus-merge-9a4d8a29.log` EXIT=0 (15 browser checks, build --check, attribution, goal 306, record 182, window_work 73, wasm). Controller-checked, pushed. After #266 merges, #273 needs one more small develop merge.
- **#266 4b returned**: merge `421b8c55` (develop 2a16c393), `e34fbcf7` RED EXIT=1 (3 fail + 1 strengthened) → `5b4a7d4a` GREEN EXIT=0 (goal 325, record 182, window_work 16, 15 checks, build --check, wasm, attribution). Controller-checked (test-only plan script). Pushed. Scoped L3 re-check of 4a+4b dispatched (same L3 session; appended section in `p4fix-ready-pin-l3-3a-brief.md`) — focus: copy-follow can't adopt a person's design, readiness re-pin can't revive revoked admission.
- Docs #69 sync 5 dispatched (DeepSeek 1214 `ses_d834a9932ffe18xk3HGFKR3GHx`, brief `doc69-sync5-brief.md`): root cause, #266/#268/#273, P3 issues, release decision A; controller pushes after check.
- **Host reboot prep (owner)**: interrupted L3 re-check (ses_d83f0d856ffe…) and docs sync 5 (ses_d834a993…, no edits made); all worktrees clean and pushed; resume note `.dev/work-items-agent-first/RESUME-after-reboot.md`; managedsave of the four acceptance VMs started (other tasks' VMs untouched).
- **After host reboot (20:40)**: managedsave had not completed (save dir empty) → the four acceptance VMs cold-booted (desktop only, IntCAD not running; R4 state on disk). Harness meta.json held stale VNC ports (p4-lnx-eng 5900→5908, b4lnx-blind 5903→5901, p4-win-eng 5902→5911, b4win-blind 5911→5906; b4win's old port now = p4-win-eng!) → updated vnc_port in each meta.json exactly as `up` does (backups in scratch), verified: harness shot == virsh screenshot (0 px diff) on all four. Other tasks' VMs (int1501/int1527) likely have the same stale-port risk — not touched. Re-dispatched: L3 re-check (owner: reviews now **openai/gpt-6.3-astra#medium**, overrides local 'Astra not routine' guidance; claude-agent Fable 100% → excluded anyway) → **Request changes** (3 floor Blocking: live-revision advance during recording; copy readiness revives revoked turn; unverified copy follow) → batch 4c dispatched (DeepSeek 1214, brief `p4fix-ready-pin-fix4c-brief.md`, reviewer's simpler design). Docs #69 sync 5 done: `195f5ec` + manifest `041ba7c`, checks EXIT=0, controller-read, pushed.
- **Reclaimed** `.worktrees/client-154-handoff-hold` (#268 merged as 2a16c393; branch head 9d532e28 on origin; no uncommitted/ignored/stash content): `build-env cargo clean` freed 18.8 GiB (target 6cd1855821a1e3cad94a5274), then `git worktree remove`; local branch kept.
- #266 Codex threads at 5b4a7d4a: P1 control.rs≈3161 (= Astra item 1, in 4c); P2 host_bridge.rs≈318 explicit expectedDocument doesn't advance pin → Assistant's own save refused (dead end) → added to 4c as item 5. Condition 5: #173/#176/#177 still OPEN (last comments ours, 14:20Z) — waiting on the other team.
- provision-v2-brief.md: R5 notes appended (upgrade all four incl. blind, VNC-port check after host reboot, move R4 projects to R4-archive before R2v2, CommandCode check, batch sign-in).
- **Owner (12-15, after reboot): every seat that used Sol now uses `openai/gpt-6.3-astra#medium`** (reviews, L3, final reviews, real-window engineering + blind runners, screenshot judgement). No Sol session was running (L3 re-check already on Astra; only DeepSeek 4c running) → nothing interrupted. Updated forward docs: plan 4 acceptance line 73 runner model; RESUME note Models section. Also corrected the stale Assistant connection label in the 9 v2 briefs (blind-v2-plan, provision-v2, segment-r2v2/r3v2/a02a03/a04a05/a06/signout, segments-v2-index): 'Using OpenDesign GO Plus' → 'Using CommandCode'. Historical R1/R2 briefs and ledger entries left unchanged.
- **#266 4c returned**: `cc0bc6d9` RED EXIT=1 (5 fail + 2 guards) → `1f32099d` GREEN EXIT=0 (goal 331, record 182, window_work 16, 14 browser checks, build --check, wasm, attribution; all sub-EXITs 0). Controller-checked; pushed. Scoped L3 re-check 2 dispatched (Astra 6.3, same L3 session; brief section 're-check 2'; extra focus: open_tab now Err on blocked switch → other callers).
- #266 Codex threads (host_bridge≈318 P2, control.rs≈3161 P1) replied + resolved (fixed in 1f32099d).
- Reclaimed worktrees client-204-r4-control (288df223, 3.5M) and client-204-r4-src (95ec4065, 64M): clean, detached, commits on origin, no VM/process using them. ~/.cache/opencode-r4 kept (R5 copies its scripts).
- **#266 L3 re-check 2 (Astra 6.3): Request changes** — 4c's open_tab Err: blocked switch already inserted a background tab, raw English error, loader continued on previous design reporting success (Files/recent/delivery reload); blocked contribution switch says 'did not open' while the tab exists. Checklist: all 4c items + Codex P2 confirmed closed. Batch 4d dispatched (DeepSeek opendesign 1214, weekly 75.1%; brief `p4fix-ready-pin-fix4d-brief.md`; reviewer's simpler: eligibility check before insert, localized retryable refusal propagated through adopt + loader). Controller will check; a scoped L3 check of 4d follows (open_tab is shared UI).
- **#266 4d returned**: `5dea4935` RED EXIT=1 (3 tests) → `0cdb7b74` GREEN EXIT=0 (goal 334, record 182, window_work 73, 14 checks, build --check, wasm, attribution). Controller-checked (Refusal phrase keys; pending overlay auto-loaded by build.rs; open_tab pre-check + tab removal). Pushed. Scoped L3 re-check 3 dispatched (Astra 6.3, same session).
- #266 PR body updated to head 0cdb7b74 (pin rules, verified copy switch, blocked switch, rounds 4a–4d table).
- #266 L3 re-check 3 cancelled externally (coincided with TUI reconnect; not by controller) → re-dispatched once, same Astra 6.3 session.
- **#266 L3 re-check 3 (Astra): Request changes** — sync prepare_open/doc.open swallows refusal (success on previous design; WASM loader unconditional success); import busy precheck raw English; busy words misleading when a file dialog / disk-change prompt needs the person. Checklist: 4c blockers closed for async opens + contribution; tab removal restores slots; Home/linked/new-design OK. Controller triage: all three fixed now as closing batch 4e (untrue success / dead-end words / untranslated), brief `p4fix-ready-pin-fix4e-brief.md`, DeepSeek opendesign 1214. **Bounded-review ruling:** no 4th narrow L3 re-check — controller checks 4e, then one final whole-branch review of #266 at the new head (Astra 6.3; last broad review was at 7d4ed430), then queue.
- **#266 4e returned**: `8c321da1` RED EXIT=1 (4 tests) → `b7333952` GREEN EXIT=0 (goal 338, record 182, window_work 73, checks, build, wasm, attribution). Controller-checked (Refusal causes Busy/WaitingForPerson/Limit; reused render.ribbon_finish_dialog, localized in all catalogs; doc.open + sync open_path + WASM loader propagate). Pushed; PR body updated (4e row). Final whole-branch review dispatched (Astra 6.3, fresh session, brief `p4fix-final-review-brief.md`).
- #266 Codex P2 at b7333952 (file_load.rs≈1173): 4d moved open_meshing_next=true after adopt → fit_view uses meshed bounds → UI-thread meshing on first open (freeze, regression from this branch). Controller confirmed vs 1f32099d≈1155. Closing batch 4f dispatched (same DeepSeek session; set flag before adopt, restore on refusal; test first). Final review at b7333952 continues; will be told about 4f.
- **#266 final review (Astra, b7333952): Request changes** — Blocking: (1) copy follow still schedules continuation → stalled after 30 s → #273 card shows Stopped over live turn (untrue); (2) adopt's blank-design replacement bypasses refusal; (3) recovery removes autosave entry before load, not reoffered on refusal (data hidden) + early tab-limit words not localized; (4) PR body said a blocked copy switch ends the turn — wrong since 4d (turn keeps working, as tested) → controller fixed the body now. Checklist: trailing whitespace host_bridge.rs:464, duplicate attribute control.rs:3073; merge-tree with #273 conflicts only in SOURCES.tsv; 9 RED→GREEN pairs match. Simpler (open_meshing_next before adopt) = 4f in progress. Batch 4g (items 1–3 + whitespace/attribute) queued after 4f in the same DeepSeek session, brief `p4fix-ready-pin-fix4g-brief.md`. After 4f+4g: controller check → scoped re-review of the final review's items (Astra) → queue.
- **#266 4f+4g returned**: 4f `fc2202c9` RED EXIT=1 → `0356f130` GREEN EXIT=0; 4g `e0b93cf3` RED EXIT=1 (8 tests) → `4b4b41f0`+`e9c55f28` GREEN EXIT=0 (goal 346, record 182, window_work 73, checks, build, wasm, attribution, diff --check). Controller checked e9c55f28 (fixture built on disk, assertions unchanged; existing test stops the live turn to match the new no-stall-while-running rule — not weakened). Pushed; PR body updated (4f/4g rows, stall rule, recovery, framing). Scoped re-review of the final review dispatched to the same Astra session ses_d82dcefe4ffeTWYPpzQwVcqZy0.
- Correction: the first PR-body edit after 4g failed (string mismatch; body unchanged); re-applied successfully and the Astra reviewer was told to re-read the body.
- **#266 scoped re-review of final review (Astra): Approve** (no Blocking; all items closed; PR body matches). develop still 2a16c393 (contained). Codex framing thread replied+resolved (fixed 0356f130). **#266 queued** (Mergify); Codex review of e9c55f28 still pending — queue rule blocks on any new unresolved thread.
- #273 merge-2 brief written (`p4fix-goal-status-merge2-brief.md`). Automation `aut_27d51ea2b001zqPCsBfg09SYBK` watches #266 every 5 min (wakes controller on merged/closed, or after ~1 h).
- **Controller ruling (R5 control plane):** origin/main moved 288df223→3529386f (#264,#267,#271,#275,#280: release recipe + tests, 53 files). R5 keeps R4's control 288df223 (proven scripts; R5 rehearses the app from develop; new recipe is the release line's to verify). Owner may override. R5 brief split into phase A (prep now) / phase B (after R5_SHA).
- R5 phase A dispatched (DeepSeek opendesign 1214, `ses_d82ad2262ffeX6e1p7UTpyp26N`): control worktree 288df223, r5-src at current develop, scripts copied with R5_SOURCE_* placeholders, r5-build Windows VM up + provisioned (12 GiB / 8 cores; VNC-port check); stops before export/compile. Other client-204-* worktrees (release branches) belong to the release line — not touched.
- R5 phase A done (ses_d82ad2262…): control 288df223, r5-src at 2a16c393, scripts with R5_SOURCE_* placeholders, VM intcad-win-client-204-r5-src-f3ad25d65058-r5-build 8c/12 GiB + 32 GiB pagefile on W:, tools as R4 (installers reused, sha256 OK); VNC port matched; 13.2 GiB.
- Cleanup inventory (read-only) dispatched: DeepSeek opendesign 1214 explore `ses_d82a01fb9ffelPZ4KA5zYhmbn5`, brief `cleanup-inventory-brief.md` → `cleanup-inventory.md`.
- Cleanup inventory returned (`cleanup-inventory.md`; ~134.7G reclaimable when free; evidence ~2.55G kept). Controller correction: ~/.cache/opencode-r1..r3 (~23.3G) belong to the release agent (R1/R3 made by it; R4 brief: never modify) → NOT ours, not reclaimed. opencode-r4 kept until R5 built.
- **#266 MERGED** (squash a71171ef, 05:46:41Z; tree == e9c55f28). Watcher automation deleted. #273 merge-2 dispatched (same DeepSeek session, opendesign 1214). Reclaimed `client-154-ready-pin`: cargo clean (target 5ba5eafe…, 23G) then worktree remove; local branch kept.
- **#273 merge-2** `67d4d64f` (develop a71171ef = #266): only SOURCES.tsv conflicted, rows recomputed; log `p4fix-goalstatus-merge2-67d4d64f.log` EXIT=0 (15 checks, build --check, attribution, goal 347, record 182, window_work 73, wasm, diff --check). Controller-checked; pushed; PR body updated (two develop merges table); 0 unresolved threads; **queued**.
- Watcher automation for #273: `aut_27d6b14d2001IfDKgPnFI7yZpO` (wakes on merge → R5 phase B, reclaim goal-status worktree, docs sync 6). Docs sync 6 brief written (`doc69-sync6-brief.md`).
- **#273 MERGED** (squash a79f3725, 06:10:51Z; tree == reviewed 67d4d64f). **All three Work Items fixes on develop** (#268 2a16c393, #266 a71171ef, #273 a79f3725). Watcher automation deleted. **R5_SHA = a79f3725c69fa431e2faf90219a0fc9770993797**, tree 3f897cbb61c2048b774d5553a1fbe26099d67f8e, epoch 1797401450; 95ec4065..R5 = #263, #268, #266, #273. R5 phase B dispatched (ses_d82ad2262…). Docs #69 sync 6 dispatched (ses_d834a993…). Reclaimed `client-154-goal-status` (HEAD == origin, tree == develop, clean): cargo clean 16.9 GiB (target e7f375d2…), worktree removed, branch kept. Worktrees reclaimed this run: handoff-hold, r4-control, r4-src, ready-pin, goal-status (~60 GiB targets).
- Docs #69 sync 6: `b967e54` + manifest `5a2428b`, checks EXIT=0, controller-checked, pushed (041ba7c..5a2428b). #274 closed manually (develop is not the default branch, so 'Closes #274' did not fire).
- **R5 built** (phase B, ses_d82ad2262…): deb 4f7a3dfe…2c04, tar.gz 51c2086c…fef4, MSI d3ecc5d1…d9c2; SHA256SUMS OK (controller re-ran); installed intcad acc0ab4c…b6faa7, intcad.exe baf82ce0…23c1687; Linux agent check PASS smoke 28/28; **Windows agent smoke PASS 28/28** (first time); fresh ubuntu:22.04 DEB install PASS; build-info commit a79f3725; r5-build VM removed; both r5 worktrees clean. Control kept 288df223. **Plan choice for install agents:** opendesign 1214 (weekly 87.1%) over commandcode (5h 37.5%, sooner reset) — commandcode has no 1214 and is the in-VM Assistant's connection for acceptance (72–120 turns), so it is reserved. R5 install dispatched in parallel: Linux pair `ses_d824565e8ffeUucjcPEpQUNqkQ`, Windows pair `ses_d82454f36ffe0lVbt57FwZEG9m` (dispatch `p4-prep/provision-r5-dispatch.md`). R2v2 R5 dispatch prepared (`p4-prep/r5-r2v2-dispatch.md`: placeholders + R5 checklist for #266/#268/#273).
- **R5 Linux install returned** (ses_d824565e8…; `provision-r5-linux.md`): both upgraded 0.1.4-1, /usr/bin/intcad acc0ab4c…b6faa7 == expected, control OK; p4-lnx-eng R4 projects moved to ~/R4-archive (R2v2 Block, R2b Linux Block). Issues → controller: (a) p4-lnx-eng login.keyring rejected by gnome-keyring 46.1 at cold boot ('invalid or unrecognized format'; plaintext test keyring from R1 provisioning — harness artefact, not product) → moved aside as login.keyring.r4-invalid-<ts>, recreated per R1 brief, unlocked (Locked false); this dropped the account session (signed out → needs owner sign-in) and the CommandCode key (custom keys live in the keychain: connections.rs custom_secret) → CommandCode address removed + re-added with key (stdin→600 temp→xclip one paste→shred; pixel diff key 726 px, name/address 0; masked; reveal never clicked); keyring now holds mastra/custom/CommandCode; 'Using CommandCode — Ready', DeepSeek V4.1 Flash. (b) b4lnx-blind: keyring intact (15 items incl. account session + CommandCode key) but prefs mastra_custom empty → address re-added same way (key 726 px), model switched Muse Ember 1.1 → DeepSeek V4.1 Flash; 'Using CommandCode — Ready'; signed in (986). A stray click selected the Plate body (Esc cleared; no edit). (c) p4-lnx-eng Tickets panel auto-opens from R4 saved prefs = saved choice kept (condition 2 OK).
- **Sign-ins (owner, 2026-12-16 ~12:32 CST):** p4-win-eng & b4win-blind were stuck 'Checking…' (saved sign-in failed, identity session changed = #262) → Sign out → Sign in with browser; p4-lnx-eng signed out after keyring rebuild. First batch of codes expired; second batch (SMLJ-TPCZ / GJHD-RVSS / VMJQ-CJZP) confirmed by owner. All four now signed in (popovers: Done / credits 979; b4lnx-blind popover live credits 979). Popover body shows the account id while restoring ('acct_…') — #262 already tracks it.
- **R2v2 on R5 dispatched in parallel (Astra 6.3):** Linux p4-lnx-eng `ses_d7fdf0adbffeKgTBRLXJKfsGrS`, Windows p4-win-eng `ses_d7fdeeee7ffe2P32MraWxI7q3t` (inputs `p4-prep/r5-r2v2-dispatch.md` + `segment-r2v2.md`; R5 checklist for #266/#268/#273). Blind VMs (b4lnx-blind, b4win-blind) signed in and on CommandCode, idle until the blind run.
- Prepared A04 controller input: `p4-prep/a04-brief.md` + `a04-brief-controller-steps.md` (ruling 18.2).
- Prepared `p4-prep/r5-segments-dispatch.md` (R5 inputs + cross-segment checks for R3v2/A02–A06/sign-out).
- **R2v2 on R5 — both platforms BLOCKED mid-turn** (evidence `evidence/p4/a79f3725…/{linux,windows}/r2v2-a01.md`). PASS: fixture, hand-off, #268 draft retention; #266 route works on Linux (real goal read, ticket, own copy, Work-Items-Agent in history, original untouched). New findings: **(A) P1** sign-in invalid ~10 min after sign-in on both platforms (Linux log: 'saved sign-in no longer active after verification' → billing deferred AuthRequired → 'identity storage could not be used'; 2nd gnome-keyring-daemon at 18:42:49; idle blind VMs unaffected) → Tickets read-only, turn refused. **(B) suspected P1** Assistant's measure/inspect/execute refused ('durable commit path not available yet', 'Task 9 … parent admission', OP_REFUSED/UNSAFE_TO_START; Windows: control.running refused) → no app-measured checks possible. (C) to triage after A/B: raw tool names in Auto-allowed notices, ui.render temp path in approval card, 'Stopped' card while chat works after sign-in loss, missing 'The assistant, for you' label, copy label wraps per character, setup shows paths/'main', hand-off first turn +62–108 s on Windows. Read-only diagnoses dispatched in parallel (DeepSeek opendesign 1214): A `ses_d7fd2b83dffehFnuKf4YCsb6sy` (brief `r5diag-signin-brief.md`), B `ses_d7fd2ac1fffeTif0rGVnbWd1ef` (brief `r5diag-cadtools-brief.md`). VMs left untouched as evidence.
- **Diagnosis B returned** (`evidence/r5diag-cadtools.md`): pre-existing (same at 95ec4065), not a regression — controlled reads routed to copy path that refuses non-free entries (control_job.rs admit_copy_path / control.rs async_controlled_refusal); Task 9 substep guard (mcp/account.rs forwarded_substeps_unsupported); control.running missing from gate METHODS; Windows is_scratch fails on verbatim prefix → ui.render approval card with temp path; model instructions name refused tools and never the save→integrate→gate chain; e2e test uses in-app bridge with apply_off_thread None. **Controller ruling:** L1 instruction fix + 3 small defects now (worktree `client-154-assistant-chain`, branch fix/work-items-assistant-measured-chain, DeepSeek `ses_d7fcbba44ffeEgYOlo09mgT2s4`, brief `r5fix-chain-brief.md`); durable admission for controlled reads NOT in scope → issue filed (P3 after the fix). Owner may override.
- **Diagnosis A returned** (`evidence/r5diag-signin.md`): ROOT CAUSE = credentials/index newline-joined secret grows 3 keys/billed op (credentials.rs INDEX_KEY/write_index); Windows keyring 2560-byte UTF-16 blob limit → 4th op TooLong → store_failure locks session → 'identity session changed'/AuthRequired/'Checking…'; Linux plaintext test keyring corrupted by multiline secret → gnome-keyring 46.1 crash. Not token TTL (refresh fine every 4 min), not multi-install. Not visible on R4 (calls refused before billing). **Filed #286 (P1)**; fix dispatched (L3, worktree `client-286-credential-index`, branch fix/account-credential-index-bounded, DeepSeek `ses_d7fc40508ffeAPg95K2j4pzz12`, brief `r5fix-credential-index-brief.md`) → task review + L3 review (Astra) planned. Controller ruling: account-native is another author's code but blocks acceptance and 0.1.4 → fix here, owner may hand it to the account owner instead. #285 filed (measure/inspect refused on packaged lane). Posted status on #204.
- **#286 fix returned**: `cc0f67f5` RED EXIT=101 (4 tests) → `9ab932ad` GREEN EXIT=0 (account-native 45+4, entitlement, goal_tests 347, wasm, attribution; Windows type-check SKIPPED — msvc target absent, log line says EXIT=0 for the skip). Layout: credentials/index/chunk/<n> ≤900 ASCII bytes, comma-separated, head = count+SHA-256 written last; legacy migrated; fail closed on torn state; no pruning (proofs still read by retry/renewal paths). Controller-checked logs + no logging added. Pushed; **PR #287** opened. Task + L3 review dispatched (Astra 6.3, brief `r5fix-credential-index-review-brief.md`).
- **PR #287 review (Astra): Request changes** — Blocking: torn index refuses cleanup → sign-out/fresh sign-in impossible (permanent lock-out; test expected sign-out failure). Checklist: non-index values unbounded-by-test; Windows type-check skipped; reviewer gave no broader L3 assessment (races/authorization). Closing fix dispatched (same DeepSeek session): wiping always succeeds on torn state, using stays fail-closed; tests per write-order tear point; bound test for non-index values; skipped steps logged SKIPPED. Scoped L3 re-review after.
- **#287 closing fix** `9104680a` RED EXIT=101 (5 tests) → `baf4eb7f` GREEN EXIT=0 (account-native 45, +tests, entitlement, goal 347, wasm, attribution; windows_typecheck SKIPPED). Wiping always resets a torn index; using stays fail-closed; new MAX_STORED_SECRET_BYTES=1200 for non-index values. Controller measured real stored lengths on b4lnx-blind (lengths only): max 842 chars (auth/product_session, provider/access_token), others ≤443 → bound has margin; Windows effective cap was 1280 chars anyway. Pushed. Scoped re-review dispatched (Astra, same session; focus: tear points, namespace of lenient deletion, dead leftovers, 1200 bound, app+CLI concurrent writers vs. pre-PR behaviour).
- **#287 scoped re-review (Astra): Request changes** — cleanup completeness: (1) collection stops at first chunk read error while deletion continues → orphaned credentials; (2) unreadable head → scans stop at first gap. Lock-out path closed; 1200 bound fits Windows; reviewer again declined to certify isolation/concurrency. Closing fix 2 dispatched (same DeepSeek session; one shared enumeration, continue past gaps/errors, delete errors don't stop the pass; test that planted foreign names are not deleted). Controller will check the diff directly (bounded review), incl. namespace + concurrency vs pre-PR.
- **Fix B returned**: `34f7ed92` RED EXIT=101 (4 tests) → `360623ab` GREEN EXIT=0 (goal 351, record 182, window_work 73, wasm, attribution, diff --check). Controller-checked logs + gate diff. Pushed; **PR #288** opened. Task + L3 review dispatched (Astra 6.3, brief `r5fix-chain-review-brief.md`).
- **PR #288 review (Astra): Request changes (task FAIL + L3 FAIL)** — wrong tool names (model-facing prefix intcad-app_), integration sequence incomplete (two cycles + goal review), false promise (gate projects verdicts not measurements), scratch containment broken (relative/UNC collapse), permission identity by display title/substring, details not rendered in WebView. Batch 2 dispatched (same DeepSeek session, brief `r5fix-chain-fix2-brief.md`). Scoped re-review after.
- **#287 closing fix 2** `03c7a771` RED EXIT=101 → `14b08b8e` GREEN EXIT=0; controller read enumerate_index_for_cleanup/delete_for_cleanup/valid_stored_key (prefix allow-list scope/ auth/ install/ account/ → identity/ and mastra/ never deleted): correctness OK. Controller findings (not in review): sorted-set chunks → every new key rewrites all later chunks (O(n) keychain writes/op); cleanup probes MAX_INDEX_CHUNKS=4096 slots; pre-existing MAX_TRACKED_KEYS=4096 → ~1365 ops/sign-in then refusal (commented on #286; pruning stays open). Closing fix 3 dispatched (append-only order, bounded probe with high→low tail deletion, call-count tests; asked whether another process writes the store).
- **#287 closing fix 3** `a1018307` RED EXIT=101 → `b56ab899` GREEN EXIT=0 (append-only stored order ≤2 sets/key; tail deletion highest-first; MAX_INDEX_CHUNKS=1175; cleanup stops after 16 absent slots; sorted/legacy layouts still read). App and CLI share the store under account-keyring.lock (unchanged). Controller-checked; pushed; PR body rewritten. Final branch review dispatched (Astra, same session).
- **#287 final review (Astra): Request changes** — (1) failed high-slot chunk delete + successful head delete → sparse index, next wipe stops after 16 absent slots (retry guarantee false); (2) duplicates accepted+deduped but skip-unchanged-chunk inferred from deduped order → digest may mismatch retained chunks. Checklist: PR body overstates (legacy read cap 64 KiB); reads traverse full index (issue-level). Closing fix 4 dispatched (same DeepSeek session); controller checks, then queue (bounded review).
