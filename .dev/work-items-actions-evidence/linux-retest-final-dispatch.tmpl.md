# Linux real-window engineering retest — final candidate {SHORT}

You are the GUI runner for an **engineering** retest of IntCAD's Work Items workflow in a
real Linux (Ubuntu 24.04, X11) window. You did not write the code and you do not change it. This is not
the blind UX test. Report what you observe; a failure is a useful result.

## Target (already deployed and running; do not rebuild or redeploy)

- VM: `intcad-e2e-intcad-client-work-items-actions-40dfc7017864-l99` (Ubuntu 24.04, XFCE, 1440x900).
- Build: client commit `{SHA}`, clean tree. Deployed binary
  `/home/intcad/intcad-e2e/run/solidcraft`, SHA-256 `{HASH}` (build log
  `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/e2e-build-{SHORT}-linux.log`).
- Run directory (screenshots and your report go here): `{RUNDIR}`
- Sign-in state at deployment: {SIGNIN}
- This deployment starts with fresh application settings, so the **Tickets entry should
  be shown in the right rail by default without the panel opening** — record that first
  with a screenshot (it is test item F1; it was the opposite on the previous build).

## How you drive it — the only allowed interface

```sh
cd /home/hyjing/Code/intgral/intcad-client-work-items-actions   # run the harness from here; do not edit anything
E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e
L=("$E" --source "$PWD" --task l99)        # options BEFORE the subcommand
"${L[@]}" shot NAME            # whole-VM screenshot into the run directory; read the PNG to see it
"${L[@]}" click X Y            # real pointer click (VNC)
"${L[@]}" drag X0 Y0 X1 Y1
"${L[@]}" control METHOD JSON  # control channel: state reads and aids (e.g. ui.inspect '{}', ui.rects '{}')
"${L[@]}" ssh 'CMD'            # shell in the guest: git facts, hashes, file copies, keyboard (below)
"${L[@]}" logs
"${L[@]}" status
```

The harness's `key` and `type` subcommands are broken on Linux (they fail with
`META: unbound variable`). Send keyboard and wheel input through the guest's X server:

```sh
"${L[@]}" ssh 'export DISPLAY=:0 XAUTHORITY=$HOME/.Xauthority; xdotool key Tab'          # or Return, Escape, ctrl+s
"${L[@]}" ssh 'export DISPLAY=:0 XAUTHORITY=$HOME/.Xauthority; xdotool type --delay 60 "text"'
"${L[@]}" ssh 'export DISPLAY=:0 XAUTHORITY=$HOME/.Xauthority; xdotool mousemove 1200 400 click 5'   # wheel down (4 = up)
```

Never use `pkill -f`/`pgrep -f` with a pattern that also appears in your own command
line over `ssh` (it kills your shell); match by process name (`pgrep -a "[s]olidcraft"`).
If a case needs the app restarted (cold start, reopen), restart the **same deployed
binary** in the guest with `(setsid nohup $HOME/intcad-e2e/run/run-app.sh >/dev/null 2>&1 &)`
over `ssh`, wait about 15 s, and note that this resets application settings (Tickets is
shown again by default) but keeps the sign-in. Do not restart more often than the
cases need.

**Forbidden:** `build`, `run`, `accept`, `up`, `stop`, `clean`, `view`, `mcp`; any command
without `--source … --task l99`; any other task or VM (a Windows test is running in a
different VM — never touch it); the host desktop (no host screenshots, no host
mouse/keyboard); editing anything under `/home/hyjing/Code/intgral/intcad-client*`;
GitHub writes; subagents. Nobody edits the source checkout during your run. Verify identity yourself once (About
dialog + `sha256sum` of the deployed binary over `ssh`) and record it. If it differs, stop
and report.

Use real input (click/drag, xdotool keys and wheel) for every user action under test. The
control channel is for reading state and locating controls, not for performing the action
being verified. After each significant step take a screenshot and look at it. Screenshots
show the signed-in account; they stay local — never copy account details into your
report beyond "signed in".

**Sign-in:** never handle credentials or codes. If the app becomes signed out or shows a
system keyring password prompt, stop the signed-in cases, mark them
`BLOCKED (needs the owner)`, do the signed-out checks you can, and finish.

## Read first

1. `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/real-window-retest.md` —
   the retest sheet (all sections apply; its last section is the order used on Windows,
   which you may follow where it makes sense on Linux).
2. `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/windows-blockers-audit.md` —
   why each case failed on the previous Windows build; the same code runs here, so the
   same observations (elapsed time, exact message, Git facts) settle each case.
3. The previous run's report, for how each case was driven, where the fixtures are and
   the final state it left:
   the newest `REPORT.md` under
   `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-intcad-client-work-items-actions-40dfc7017864-l99/`
   that covers the #99 cases (list the run directories, newest first; read all of the one
   you use). Existing guest projects: `~/wi99`, `~/test_proj`, `~/ux-audit` (inspect them over `ssh`).
   The Windows report at
   `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261212T014512Z-976524/REPORT.md`
   shows how each case was driven on the other platform.
4. Case definitions: `gh issue view 99 -R intgral-ai/intcad-client` (cases 8, 10, 11),
   `gh issue view 169 -R intgral-ai/intcad-client`, `gh issue view 172 -R intgral-ai/intcad-client --comments` (read-only).

## Fixtures

Keep the existing guest projects and their history intact as baselines: do not reset,
rebase, delete refs or delete recovery archives there. For anything that repeats, changes
history or needs a second project, work on full copies made over `ssh`
(`cp -a ~/wi99/Box ~/wi99/r1/Box` — the copy must include `.git`), open the copy in the
app, and record its path. For the two-project steps make two copies with different
contents but the same design file name. For the large-Inspect step create a saved design
change larger than 128 KiB in a copy and record its real size.

## What to run, in this order

Read `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/retest-final-common.md`
— it lists what is new since the last run, the order (Part A, then Part B) and the
report format. For every case and sub-case record the facts the sheet asks for, over
`ssh`: `git -C <project> rev-parse <ref>`, parents (`git -C … log -1 --format=%P`),
`git -C … status --porcelain`, `git -C … diff-tree --no-commit-id --name-only -r <a> <b>`,
`sha256sum` of the design file, journal/recovery listings under `.git/intcad-work-items`.

## Deliverables

- `REPORT.md` in the run directory above: deployment identity; sign-in state; a matrix
  (case → result); then one section per case with the observations above. Put new
  screenshots in the run's `screenshots/` (the `shot` command does this) with names like
  `l{TAG}-<nn>-<case>-<what>`. Do not overwrite the earlier run's files.
- A copy of the matrix plus the three most important findings at
  `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/linux-retest-{SHORT}-summary.md`.
- Leave the VM running, the app open, signed in if it was, on the baseline project or a
  named copy; say which. No credentials, codes or account secrets in any file.

Work in milestones and write the report as you go (append after each case), so an
interruption loses little. Return to the controller in at most 25 lines: identity check,
sign-in state, the matrix, the first failure in detail (text, time, facts), what was
NOT_RUN/BLOCKED and why, and the report path.
