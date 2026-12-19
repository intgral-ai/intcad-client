# R20 fix round 1/5 — no next step that cannot work

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-botfix` only, branch
`feat/work-items-r20`, clean at `b087d3af`. Requirements, fence and process as in
`r20-brief.md`. Logs `r20-fix1-*.log`; append "Fix round 1" to `r20-report.md`.

## Independent task review at b087d3a — verdicts

Requirements 1, 3, 4, 7 MET; 2 MET with a P3; 5, 6, 8 NOT MET. Quality: rows are driven
through the real dialog, the wrapper exercises `git version`, parents assert the child
ran, directory snapshots prove no write, `assert_dialog_step` and the marker list are
untouched, the two test-fix commits loosened nothing.

## Open findings (verbatim)

**P1** `new_project_baseline.rs:498-501` + `work-items-project.json:43,96` + `new_project_tests.rs:1907-1925`: after an unresolved write, Check again with Git 2.25.9 shows “Git 2.25.9 is too old to check what was written. Install a newer version of Git, then choose “Check again”.” On Windows, installing Git does not change the running process environment; Check again still sees 2.25.9, the same state returns, and only Close remains. Impact: the one named action cannot work; the person cannot learn the write outcome. Remedy: make this state install-and-restart (Close/restart), not Check again; assert the restart wording and that no Check is named.

**P2** `new_project_baseline.rs:498-499` + `work-items-project.json:42,95` + `new_project_tests.rs:1930`: the missing-Git check state still says “Install Git, then choose “Check again”” with no restart/Windows link, although R20 requirement 6 says the same guidance and restart apply to Git missing. Same stuck sequence after installing Git. Remedy: route the missing check to the install/restart/Close step; add the link/restart test.

**P2** `new_project_baseline.rs:207-224,478-488` + `new_project_tests.rs:1859-1866`: a ready preview followed by an older Git leaves Create/Save enabled; the test asserts `baseline.ready()`, and only the store refuses after the click. Nothing is written, but requirement 5’s “confirmation is disabled” is not met. Remedy: re-check the typed Git version before enabling the primary (or set `git_too_old` on the preview state) and test the disabled button before any click.

**P3** `git.rs:1750-1764` + `store.rs:104-110`: an unparseable successful `git version` parses as `Version(0,0,0)`, so the dialog says “This computer has Git 0.0.0” and the page says “too old”; a non-zero `git version` becomes `Unavailable` → `StoreError::GitMissing`, while the Tickets `of_store_read` maps that to `Unknown` (“Something went wrong”). Nothing is written, but the cause and installed version are wrong. Remedy: return a typed parse/unavailable error instead of 0.0.0, and assert the failure/unparseable cases.

**P3** `git.rs:412-421` + `store.rs:465-486`: after the second version check, `git init` runs and `open_with_version` reuses the checked version; a downgrade in that window is unnoticed. Remedy: re-check immediately before/after `git init` or before the first write; test the downgrade boundary.

**P3** `situation.rs:105-118,1107`: `Situation::GitMissing` still says “Git is not installed or is too old for Work Items”, and `of_store_read` maps `StoreError::GitMissing` to `Unknown`, so an existing project with a broken/missing Git shows the generic page notice and a retry control rather than install guidance, while GitTooOld has its own state.

**P3** `new_project_baseline.rs:498-501` + test `:1907-1925`: the old-Git verification state omits the 2.26/2.34 note, the Windows link and the `git_versions` UI; the old check state’s raw details are not exercised with `check_folded_details`/copy, unlike the at-open rows.

**P3** `git.rs:2709-2715`: the project `old_git_floor_child` seeds an existing repository with a real commit but does not disable maintenance as the host fixture now does (`bacb21c`); the before/after snapshot can race background Git maintenance.

## Controller rulings

1. **Whenever the cause is "the Git program is missing or too old", the next step is
   always the same one: install a current Git and restart IntCAD** — with the Windows
   link, the version note and Close as the only button. This holds in every state where
   that cause is discovered: at open, at confirm, and during a check of an unresolved
   write. No state names "Check again" as the remedy for a missing or old Git: in a
   running Windows process it cannot succeed. One function/branch produces this step
   so the three places cannot drift.
   When it is discovered **while a write outcome is still unresolved**, the truth about
   the write stays first and stays honest: the summary says the app could not verify
   what was written to this folder (never "nothing was written"); the next step says to
   install a current Git, restart IntCAD and open this folder's project setup again,
   where its state will be read afresh. Verify that claim: after a restart, opening the
   setup for a folder in each possible half-written state (history started but no
   baseline; baseline written; identity saved) shows a truthful, actionable state — add
   a test per state by constructing the folder state and opening a fresh dialog; if a
   state is not recoverable that way, report it rather than promising it.
2. **"Confirmation is disabled" (requirement 5) — clarification.** The dialog must not
   spawn a process every frame to watch for Git changing. The guarantee is: too old at
   open/reload → primary disabled before any click; too old discovered by the re-check
   at the click → nothing is written and the dialog is, from that moment, in the same
   Git-too-old step (primary disabled, "nothing was written"). Make the test assert
   exactly that after-click state (step identity, disabled primary, directory
   unchanged) instead of asserting `ready()` before the click as if it were the
   requirement. No behaviour change is required if that is already what happens.
3. **Never show a version the computer does not have.** An unparseable `git version`
   output or a failing `git version` is a typed "could not determine the Git version"
   outcome: nothing is written, and the person gets the same install-and-restart step
   without a made-up number (raw output in Technical details). Test both.
4. `Situation::GitMissing` wording: now that too old has its own situation, its summary
   says only that Git is not installed (new key, EN/ZH). For an **existing** project
   read with Git missing (`of_store_read` → today `Unknown`, generic notice + retry):
   map it to the Git-missing situation with the install-and-restart next step and no
   retry control **if** the page already renders `git_missing` without offering a
   control the host would refuse (cite the page code); if that needs page changes
   beyond a trivial one, leave it and report what the person sees.
5. Project fixture: disable background maintenance in `old_git_floor_child` as the host
   fixture does. The downgrade-between-check-and-`git init` P3 is accepted as is (note
   it in the report; it goes to the final review list).

## Tests first, handoff

Tests-only commit with behavioral RED on `b087d3af` (say which are RED and which are
coverage), then the fix; inventory hashes last and alone. Each dialog row ends in
`assert_dialog_step` (still do not edit its body or the forbidden-marker list); assert
for the P1/P2 states that no sentence or button names "Check again", that Close is the
only button, the Windows link and version note are present, details are collapsed and
copyable, EN and ZH. Re-run the checks listed in `r20-brief.md` (one host suite per
cargo invocation), plus bundle `--check`. Clean committed handoff; return status,
commits, one-line test summary, concerns.
