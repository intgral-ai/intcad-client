# Linux real-window engineering retest — early-signal candidate b06959f

You are the GUI runner for an **engineering** retest of IntCAD's Work Items workflow in a
real Linux (Ubuntu 24.04, X11) window. You did not write the code and you do not change it. This is not
the blind UX test. Report what you observe; a failure is a useful result.

## Target (already deployed and running; do not rebuild or redeploy)

- VM: `intcad-e2e-intcad-client-work-items-actions-40dfc7017864-l99` (Ubuntu 24.04, XFCE, 1440x900).
- Build: client commit `b06959f08c5d40ff8fb38f1500fae789ac99c330`, clean tree. Deployed
  binary `/home/intcad/intcad-e2e/run/solidcraft`, SHA-256 beginning `f83a2d1035f89c4d3959`
  (full value in `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/e2e-build-b06959f-linux.log`).
- Run directory (screenshots and your report go here):
  `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-intcad-client-work-items-actions-40dfc7017864-l99/20261212T214221Z-1107606/`
- The owner signed in at 22:09 guest time (avatar "L", 772 credits in the title bar).
  This deployment starts with fresh application settings, so the **Tickets entry is off**
  (the right rail shows Assistant, Files, Review, Simulation, Autocomplete). First record
  that default-off state with a screenshot, then turn Tickets on in Preferences like a
  user would, and record where the switch is.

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
over `ssh`, wait about 15 s, and note that this resets application settings (Tickets goes
off again; turn it back on) but keeps the sign-in. Do not restart more often than the
cases need.

**Forbidden:** `build`, `run`, `accept`, `up`, `stop`, `clean`, `view`, `mcp`; any command
without `--source … --task l99`; any other task or VM (a Windows test is running in a
different VM — never touch it); the host desktop (no host screenshots, no host
mouse/keyboard); editing anything under `/home/hyjing/Code/intgral/intcad-client*`;
GitHub writes; subagents. Another agent is editing the source checkout right now, so
`status` may say the artifact is "not built" for the current source state — that is
expected; the VM runs the b06959f build above. Verify identity yourself once (About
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

Use the retest sheet. The Windows-specific order does not bind you, but keep the same
fail-fast idea: identity → default-off Tickets + enabling it → sign-in state → case 8
(G01 pass + closure, G02 miss, repeat after refresh and after reopen; time each review) →
Inspect with >128 KiB → #169 twice (immediate review after an edit; then settled) → fresh
case 10 delivery, then case 11 undo (preview opens; confirmed undo reports Recorded;
**Review one-file restore** enabled; restore one file and prove only that file changed) →
rest of the case 10 matrix → a disposable unfinished delivery for discard/recovery →
the #172 steps in the sheet (two projects; Keep once then a second delivery must ask
again; clean sibling reloads once; removed design + Discard then the sibling can save;
overlapping loads if achievable) → wheel over the long panel vs viewport zoom (#168),
right-click near the rail (#167), Tab/Enter, collapsed copyable technical details, read
retry does not start recovery, the #162 editing-copy refresh step.

For every case and sub-case record: `PASS` (all checks observed), `FAIL` (observed
deviation), `BLOCKED` (named prerequisite missing) or `NOT_RUN` (not exercised, with why);
expected vs actual; exact visible text of any message; elapsed time where the sheet asks;
screenshot names; and the independent facts over `ssh`: `git -C <project> rev-parse <ref>`,
parents (`git -C … log -1 --format=%P`), `git -C … status --porcelain`,
`git -C … diff-tree --no-commit-id --name-only -r <a> <b>`, `sha256sum` of the design
file, journal/recovery directory listings under `.git/intcad-work-items`. Never repeat a
write that may already have happened: read the facts first. If a step cannot be achieved
in a real window (timing), say so and mark it `NOT_RUN`.

Watch specifically for, and count occurrences of: "reading the project history took too
long"; any refusal that says the project could not be read right after an edit (#169's
one-second probe); "may have been recorded" after a write that the facts show landed; a
disabled one-file restore after a recorded undo; any message containing Git terms,
identifiers, paths or raw command text outside an expanded "Technical details".

Known and not yours to judge (note if you meet them, do not chase): a refused
confirmation may still trigger recovery of an unfinished action (being fixed); the native
New Project dialog shows raw error text (being fixed); some messages name a button that
is not offered (being fixed).

## Deliverables

- `REPORT.md` in the run directory above: deployment identity; sign-in state; a matrix
  (case → result); then one section per case with the observations above. Put new
  screenshots in the run's `screenshots/` (the `shot` command does this) with names like
  `lb06-<nn>-<case>-<what>`. Do not overwrite the earlier run's files.
- A copy of the matrix plus the three most important findings at
  `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/linux-retest-b06959f-summary.md`.
- Leave the VM running, the app open, signed in if it was, on the baseline project or a
  named copy; say which. No credentials, codes or account secrets in any file.

Work in milestones and write the report as you go (append after each case), so an
interruption loses little. Return to the controller in at most 25 lines: identity check,
sign-in state, the matrix, the first failure in detail (text, time, facts), what was
NOT_RUN/BLOCKED and why, and the report path.
