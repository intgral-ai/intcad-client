# #145 engineering re-test — not the new panel's blind UX test

Only after a reviewed and verified candidate has no unresolved P1/P2. Do not hand this
sheet to the independent panel participants. These are engineering cases, not a UX verdict.

- [ ] Record exact clean SHA, package type, package hash and installed executable hash,
  platform, window size, source, task, VM and evidence directory. `intcad-e2e` absolute
  path `/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`; same source
  `/home/hyjing/Code/intgral/intcad-client-work-items-actions`, options **before**
  subcommand, Linux `--task l99`, Windows `--platform windows --task w99`. Never
  default to `accept` as a task. Use `accept` as the command and read both reports.
  No host desktop control, automatic viewer, credential logging or publication of raw captures.
  Recheck actual VM identity and project before interaction. A required login goes to the user.
- [ ] Baseline Windows evidence is the **last** section of `20261212T014512Z-976524/REPORT.md`
  in `intcad-win-intcad-client-work-items-actions-40dfc7017864-w99`, *not* the earlier
  “Final git state”. Box at `f9500795e0cf37813868fa91dd22948ee7c543b1`, parent
  `fb80d542964a8be8c536faf388237f9c1a61d5be`, Box.sc `897e907…`. The prior unfinished
  operation was resolved in-window at `298e46a`. Preserve the original history, archived
  recovery files and work; do not reset or delete anything to reproduce the failure.
  Verify clean reopen and no active recovery. A clean reopen alone isn't a fresh recovery test.
  Use isolated disposable fixtures for repetitions, keeping equivalent history and copies.
- [ ] Case 8: real G01 check and closure with recorded evidence, G02 miss with no closure.
  Repeat G02 after a refresh and reopen. Measure click-to-result, visible progress,
  and actual limit/error states. A repeat failure fails the case. Do not infer command
  counts from elapsed time. T14/BM-5 is separate.
- [ ] #169: two independent runs starting from clean Height 50. In the first, accept
  Height 55 and immediately review delivery without a deliberate wait. In the second,
  accept 56 and wait for the dirty marker before reviewing. In each record visible tab,
  actual Height before/after, disk hash and target before/after. Review must not erase
  edits or publish. Do not dismiss the fast failure if only the settled edit survives.
  A screenshot that slows down the first route is not proof of immediate timing.
- [ ] Case 10: verified clean review into the target open in this window, confirm and
  correlate receipt, two parents, reviewed tree, exact bytes of design and JSON paths,
  no dropped reload or incorrect “Recorded”. Comment, inspect and reopen. Test both
  Save-first and publication-first, Save As, change page while busy and return, and a
  stale confirmation. If an order cannot be achieved in a real window, label it NOT_RUN.
- [ ] Case 11: fresh confirmed delivery followed by full undo with explicit parent,
  inspect target, receipt and design. Verify the UI reports the actual result and
  doesn't block the next step. Independently restore one file and check **only** the
  selected design changed as expected, other files/history intact and design reopens.
  A commit plus an unverifiable UI result fails. Never repeat a possibly completed write.
  Normal files do not establish #171 LFS support.
- [ ] #172: use separate A and B projects with distinct contents but identical design
  file names. Complete a checked-out change or recovery in A while B is active, then
  return to A. Verify both open models, banners and disk bytes, pending prompts and
  save behavior during and after reload. Do not force an overwrite. If the timing
  cannot be reproduced in a window, report that limitation separately from host tests.
- [ ] Windows Inspect: use a disposable project with a valid saved change large
  enough to exceed a small pipe buffer (record actual size, e.g. >128 KiB). The old
  and current versions must both be read, with accurate progress and no recovery
  or new record merely from Inspect. Compare exact bytes and recorded tip. This
  distinguishes a real Windows input transfer from a tiny hash fixture. Don't claim
  success from Linux tests or a cross-build. If unsuitable fixtures, label NOT_RUN.
- [ ] #172 follow-up in disposable projects: keep unsaved edits once. A **new**
  installation affecting that design must require a fresh decision, not inherit Keep.
  With a dirty tab's decision pending, a clean sibling should update once without
  flickering, reopening or taking focus again. Record the file versions and both
  model values before and after. Verify failed reload and explicit recovery separately;
  never use a user's only copy to induce failure. Distinguish a user closing a tab.
- [ ] #172 removed design: on a disposable copy with another design in the same
  project, choose Discard for the design removed by the incoming version. Verify
  it stays closed, no unexpected file reappears and the sibling can save. Separately
  test overlapping loads: if possible start a new install in A with a previous A
  load in flight and a B file queued. Confirm A shows its latest installed geometry
  and B still opens unchanged. Record NOT_RUN for unachievable timing. Check that an
  unrelated dirty design does not obstruct a safe copy outside the affected project.
- [ ] Both platforms: wheel over long panel and viewport zoom outside it (#168), right
  click/focus (#167), Tab/Enter, copyable collapsed details and plain failures including
  native setup (#170). Exercise read retry without posting a write, refusal while busy,
  failure then recovery and delayed reload. Tickets default: see the 12 December
  decision below (shown by default), on a fresh profile, not by resetting the signed-in
  profile. Record build/input limitations separately.
- [ ] #162 editing copy: while refreshing a populated project, close the detail.
  An old label may remain only with an explicit checking indicator. On failure,
  no incorrect current copy, no active stale Open/Compare. In an open comparison,
  retry the copy check with the keyboard; preserve the selected review and choices.
  Confirm the normal read retry does not run recovery on the next frame. Record
  which EN/ZH paths and timing were achievable; do not substitute browser fixtures.
- [ ] Per case log PASS/FAIL/BLOCKED/NOT_RUN, expected vs actual, screenshot IDs, results
  and local paths. Never overwrite earlier evidence. Report on #145 by platform with exact
  build references and sanitized conclusions, retaining historical results as historical.
  Update #69, #99, #168–170 and reopen/track any remaining gap. No merge or release.

## Windows order and observations — from `windows-blockers-audit.md` (2026-12-12)

Run in this order so a failure shows early. The candidate must be a clean committed
build; never test a dirty worktree.

1. After install, if "Restoring your previous sign-in…" lasts more than 30 s (#164):
   press **Try again** once and save `app.err.log` before signing out and signing in
   again (the user signs in). The cause is not known yet; the log line after Try again
   is the missing evidence. Record it on #164. Do not count it against cases 8/10/11.
2. **Case 8 canary:** cold start, reopen the project, open the G02 goal review first
   (the exact step that failed at `298e46a` after about 12.6 s with "reading the
   project history took too long"). If it fails, stop and record the elapsed time and
   the exact text; if possible sample `git.exe` process durations during the review.
   Then the formal G01 pass + closure and the G02 miss, repeated after refresh and reopen.
3. **Inspect with a saved change larger than 128 KiB** (first run of the bounded
   stdin path on Windows). Record the file size, both versions shown, and that no
   record or recovery happened.
4. **#169 twice** on a disposable copy (immediate review after editing, then settled).
   Record the tab's unsaved dot, the Height in the model and the disk hash before and
   after. Also watch for a refusal that says the project could not be read: the dirty
   guard now uses a one-command, one-second checkout probe, and a slow first Git start
   on Windows may trip it. Record how often it happens; a single slow start that
   refuses is a finding, not a pass.
5. **Fresh case 10 delivery, then case 11 undo.** The undo preview must open (it hit a
   read limit before), the confirmed undo must report **Recorded** with the target at
   the new version (it said "may have been recorded" before although the write had
   happened), and **Review one-file restore** must be enabled afterwards. Restore one
   file and check that only that file changed.
6. Full case 10 matrix, a disposable unfinished delivery for discard/recovery (the
   original Box recovery was done on the old build and does not count for this one),
   then the #172 two-project steps.
7. Separately, when time allows: a Windows machine without Git (#163) must show a
   refusal that names the version and how to install it.

Changed since `298e46a` and never executed on Windows: input sent to Git after the
process is resumed; journal-based result for a checked-out delivery or undo; bounded
project open for recovery, lock recovery and Inspect; the one-second checkout probe;
per-project reload guards and holds; index guards for discard/recovery. Steps 2–6
exercise each of them; note in the report which step covered which.

## Added after the `b06959f` window retests (2026-12-12)

Harness: the Windows `click` command now takes an optional button, like the Linux one:
`intcad-e2e … click X Y 3` is a right click, `… click X Y 5` / `4` one wheel notch
down / up (verified on the w99 VM: three notches over the viewport zoomed the model).
Wheel (#168) and right click (#167) are therefore no longer BLOCKED on Windows.

Run these on both platforms against the final candidate, in addition to the list above:

- [ ] **Result stays visible (R18):** after a delivery into the open branch, an undo and
  a one-file restore, the panel shows what was done, to which design, by whom and when,
  after the design has reloaded; it is still there after switching to another tab of
  the same project and back; it is not shown in another project; dismissing works.
  Status line no longer the only trace. Raw identifiers only in collapsed details.
- [ ] **Save during recording (R18):** with the design tab focused (click the viewport
  first, so the keys go to the host and not the page), Ctrl+S and Ctrl+Shift+S during
  "Recording…" are refused with a visible reason; after it ends a save works.
- [ ] **Close → reopen by the file dialog → write while another project is shown (R19,
  the Windows #172 failure):** in project A close the design tab and reopen it with
  File → Open (not the Files tree). Open project B's design in a second tab. In A
  confirm a one-file restore (or an undo), and switch to B's tab while "Recording…" is
  shown (on Linux the write is fast: also do the variant where A stays shown, and the
  variant that switches to B first and lets a slow write finish there). On B: nothing of
  A's is shown, B's model and files unchanged. Back on A: the design reloads by itself
  (or asks, if it had unsaved edits) and Edit shows the dimensions that are on disk.
  Before returning, a save into A is refused. Repeat returning to A with the Files
  panel open instead of Tickets.
- [ ] **Same task after an undo (R17b):** deliver a task, undo the delivery, open a
  delivery review of the same unchanged task: the window says in plain words why it
  cannot be delivered again and what to do (undo the undo, or change the task).
- [ ] **Goal closure with saved but unrecorded changes (R17b):** the refusal says to
  record or recover the saved changes; it does not say the project is unusable.
- [ ] **New Project dialog (R17c):** detached checkout, invalid name/email, Git missing,
  failed create then "Check again": one next step at a time, the named button exists
  and works.

- [ ] **Tickets shown by default (user decision 2026-12-12, from #176):** on a fresh
  profile with no saved preference the right rail shows the Tickets entry without
  opening the panel; Preferences › Layout says it is on by default; turning it off
  survives a restart; a profile that explicitly saved off stays off. Signed out: the
  panel reads, every write control asks for sign-in or is absent, and an Assistant
  request to change a ticket, goal or Work Item is refused and the project's files and
  history are unchanged afterwards.

## Added after R23 and the integrated R17b fix (2026-12-12 late)

Signed out (both platforms; the launcher clears settings, so Tickets is shown by default):
- S1 Fresh settings: the right rail shows the Tickets entry; the panel is not open.
- S2 Open the panel signed out on the legacy project and on a Work Items project: lists,
  details, history, attachments open; one line "Sign in to make changes" with the account
  entry; no enabled write control (comment box, state buttons, attach, edit, new ticket,
  Record now, Recover, Retry, Set name and email). Enter / Ctrl+Enter in a comment sends
  nothing. Project folder byte-identical before/after (hash the tree incl. `.git`).
- S3 Type a comment signed in, sign out: text stays, send blocked; sign in again: the
  same panel re-enables without reopening.
- S4 Ask the Assistant to comment / change a ticket signed out: refused in plain words,
  project unchanged.
- S5 Stuck project (interrupted journal or stale lock) opened signed out: the page says
  an earlier change did not finish and that signing in lets IntCAD finish checking it;
  nothing changes on disk; sign in → recovery runs once.
- S6 File → New Project signed out still creates a project.
- S7 A setup / name-and-email form opened from Tickets while signed in cannot confirm
  after sign-out.

Record wording (R17b integrated):
- W1 Save a design while another tool has left the project half-merged: the save
  succeeds, nothing is recorded, the status says why, no Record control.
- W2 A record that cannot be verified says so and offers Check and recover — never
  "not recorded, save again".
- W3 While a write runs, every write control on the page is disabled with the running
  state visible; with two projects open the reason names the other project.

## Added after the final broad review and its fix packages (2026-12-13)

From the four final reviewers' "most wanted" lists and from what F1–F5 changed. Both
platforms unless marked. Keep the project folder hash (incl. `.git`) before/after for every
"nothing changes" line.

Sign-in boundary and sessions
- F1 Preferences: fresh settings, missing file, saved "off" → entry shown / shown / hidden;
  the panel never opens by itself.
- F2 Type a Work Items comment as account A, sign out, sign in as B, send → refused or sent
  as B from the current render only; never A's text recorded under B by a late message.
- F3 Press Recover on a stuck project and sign out before it starts → nothing changes,
  plain sign-in message; sign in → Recover works.
- F4 Signed out: Inspect (look at saved changes not yet recorded) works; ordinary Save still
  saves and is recorded.
- F5 Confirm closing a goal / undo a delivery / restore one file, then sign out at once →
  either it completes or it is refused with nothing changed; never half.

Records, recovery, archives
- F6 Save a design, then Save again quickly, then Quit → reopen: history has both saves; no
  "not recorded" banner. Quit right after a single Save likewise. (Windows: watch how long
  the window takes to close; note the time.)
- F7 A record that ends "could not check": press Check and recover → the warning is replaced
  by the real state; pressing again never loops.
- F8 With an unverified change on a delivery target: a new delivery to the same target is
  refused in plain words with Recover; to another target it works; after Recover the first
  target accepts a delivery.
- F9 Restore a file from a kept-aside version over an open, unchanged design → the open
  design shows the restored model (also when the tab is in the background, and when the
  design was reopened through the file dialog).
- F10 A kept-aside result whose place has moved on (save after the interruption): "Keep the
  current state" is offered, releases the hold, and says where the kept-aside version is.
- F11 Linux: Save As `a:b.sc` → saved, not recorded, told to save under another name, no
  Retry. Windows: mixed-case and reserved-folder spellings through Save As, Record now,
  Deliver, Restore; retry with the file held open in another program.
- F12 Known limitation to observe, not a pass/fail (issue to be filed): a delivery
  interrupted before it landed + recovery that could not verify + a further save of the
  same design before choosing → note exactly what the page offers.

Version-history step and comparison
- F13 Step opened from Tickets: sign out → one sentence, Close only; switch project →
  "no longer belongs…", Close only; start a record in the panel → Confirm disabled with the
  reason, returns afterwards. 1024×720, keyboard only, EN and ZH.
- F14 Add project files to existing history, then Check again → the sentence names project
  files, not "first version".
- F15 Compare against the task that is open in this window → Publish disabled with a
  sentence saying why. Lose a publish acknowledgment (stall the host) → no "task has not
  changed", no Publish, one Refresh.
- F16 Forms: after "could not confirm" on a new item or requirement, Refresh settles the
  form; no second item appears.
- F17 Delete a legacy ticket, switch project while the Undo toast is visible → the toast
  goes away; a dropped edit shows its notice on every Tickets surface.
