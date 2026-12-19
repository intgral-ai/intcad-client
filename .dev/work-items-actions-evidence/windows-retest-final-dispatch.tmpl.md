# Windows real-window engineering retest — final candidate {SHORT}

You are the GUI runner for an **engineering** retest of IntCAD's Work Items workflow in a
real Windows 11 window. You did not write the code and you do not change it. This is not
the blind UX test. Report what you observe; a failure is a useful result.

## Target (already deployed and running; do not rebuild or reinstall)

- VM: `intcad-win-intcad-client-work-items-actions-40dfc7017864-w99` (Windows 11, 1024x768).
- Build: client commit `{SHA}`, clean tree. MSI SHA-256 `{MSI}`, installed
  `C:\Program Files\SolidCraft\solidcraft.exe` SHA-256 `{HASH}` (build log
  `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/e2e-build-{SHORT}-windows.log`).
- Run directory (screenshots and your report go here): `{RUNDIR}`
- Sign-in state at deployment: {SIGNIN}

## How you drive it — the only allowed interface

```sh
E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e
S=/home/hyjing/Code/intgral/intcad-client-work-items-actions
W=("$E" --source "$S" --platform windows --task w99)   # options BEFORE the subcommand
"${W[@]}" shot NAME            # whole-VM screenshot into the run directory; read the PNG to see it
"${W[@]}" click X Y            # real pointer click
"${W[@]}" drag X0 Y0 X1 Y1
"${W[@]}" key KEY              # e.g. Tab, Return, Escape, ctrl-s
"${W[@]}" type 'TEXT'
"${W[@]}" control METHOD JSON  # control channel: state reads and aids (e.g. ui.inspect '{}', ui.rects '{}')
"${W[@]}" ssh CMD...           # shell in the guest (PowerShell/cmd): git facts, hashes, file copies
"${W[@]}" logs                 # app, driver and VM logs
"${W[@]}" status
```

**Forbidden:** `build`, `run`, `accept`, `up`, `stop`, `clean`, `view`, `mcp`; any command
without `--source … --platform windows --task w99`; any other task or VM; the host desktop
(no host screenshots, no host mouse/keyboard); editing anything under
`/home/hyjing/Code/intgral/intcad-client*`; GitHub writes; subagents. Nobody edits the source checkout during your run. Verify
identity yourself once (About dialog + `Get-FileHash` of the installed exe over `ssh`) and
record it. If the installed hash differs, stop and report.

Use real input (click/key/type/drag) for every user action under test. The control
channel is for reading state and locating controls, not for performing the action being
verified. After each significant step take a screenshot and look at it.

**Sign-in:** never handle credentials or codes. If the app shows "Restoring your previous
sign-in…" for more than 30 s, press **Try again** once, wait 30 s, save the app error log
(`logs`, and the file the previous report calls `app.err.log`) into the run directory, and
record the exact text. If the app is signed out or sign-in is required, mark every
signed-in case `BLOCKED (needs the owner to sign in)`, do the signed-out checks you can,
and finish — only the owner can sign in.

## Read first

1. `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/real-window-retest.md` —
   the retest sheet. The last section, "Windows order and observations", is your order.
2. `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/windows-blockers-audit.md` —
   why each case failed on the previous build and what observation settles it now.
3. The two previous runs' reports, for how each case was driven, where the fixtures are and
   the state they left (read the newer one fully; its matrix tells you what failed last time):
   `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261212T213421Z-993171/REPORT.md`
   (build b06959f) and, for the baseline project's history,
   `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261212T014512Z-976524/REPORT.md`.
   Baseline project `C:\Users\intcad\wi99\Box` plus the copies the previous run made
   under `C:\Users\intcad\wi99\` (list them over `ssh` first).
4. Case definitions: `gh issue view 99 -R intgral-ai/intcad-client` (cases 8, 10, 11),
   `gh issue view 169 -R intgral-ai/intcad-client`, `gh issue view 172 -R intgral-ai/intcad-client --comments` (read-only).

## Fixtures

Keep `C:\Users\intcad\wi99\Box` and its history intact as the baseline: do not reset,
rebase, delete refs or delete recovery archives there. For anything that repeats, changes
history or needs a second project, work on full copies made over `ssh`
(e.g. `robocopy C:\Users\intcad\wi99\Box C:\Users\intcad\wi99\r1\Box /E /COPY:DAT /R:1 /W:1`
— the copy must include `.git`), open the copy in the app, and record its path. For the
two-project steps make two copies with different contents but the same design file name.
For the large-Inspect step create a saved design change larger than 128 KiB in a copy and
record its real size.

## What to run, in this order

Read `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/retest-final-common.md`
— what is new since the last run, the order (Part A, then Part B) and the report
format. On Windows start Part A with the "Windows order and observations" steps 1–6 of
the sheet (sign-in restore, case 8 canary, large Inspect, #169, case 10 then 11), then
continue with the common order. Wheel and right click now work through the harness:
`"${W[@]}" click X Y 3` (right), `click X Y 5` / `4` (wheel down / up).
For every case record the facts over `ssh`: `git -C <project> rev-parse <ref>`, parents
(`git -C … log -1 --format=%P`), `git -C … status --porcelain`,
`git -C … diff-tree --no-commit-id --name-only -r <a> <b>`, `Get-FileHash` of the design
file, journal/recovery listings under `.git\intcad-work-items`.

## Deliverables

- `REPORT.md` in the run directory above: deployment identity; sign-in state; a matrix
  (case → result); then one section per case with the observations above. Put new
  screenshots in the run's `screenshots/` (the `shot` command does this) with names like
  `w{TAG}-<nn>-<case>-<what>`. Do not overwrite the earlier run's files.
- A copy of the matrix plus the three most important findings at
  `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/windows-retest-{SHORT}-summary.md`.
- Leave the VM running, the app open, signed in if it was, on the baseline project or a
  named copy; say which. No credentials, codes or account secrets in any file.

Work in milestones and write the report as you go (append after each case), so an
interruption loses little. Return to the controller in at most 25 lines: identity check,
sign-in state, the matrix, the first failure in detail (text, time, facts), what was
NOT_RUN/BLOCKED and why, and the report path.
