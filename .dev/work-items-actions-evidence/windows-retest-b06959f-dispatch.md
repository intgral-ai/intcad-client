# Windows real-window engineering retest — early-signal candidate b06959f

You are the GUI runner for an **engineering** retest of IntCAD's Work Items workflow in a
real Windows 11 window. You did not write the code and you do not change it. This is not
the blind UX test. Report what you observe; a failure is a useful result.

## Target (already deployed and running; do not rebuild or reinstall)

- VM: `intcad-win-intcad-client-work-items-actions-40dfc7017864-w99` (Windows 11, 1024x768).
- Build: client commit `b06959f08c5d40ff8fb38f1500fae789ac99c330`, clean tree.
  MSI SHA-256 `04585F05BE2316A9C4792929423AC4A1ED6E17E167A26798EB7F567908E9E03D`,
  installed `C:\Program Files\SolidCraft\solidcraft.exe` SHA-256
  `E3A1B432C345B62992D02D5CA205A12AC4076574F98B7F29831A6CDC02345ABD`.
  About showed "Version 0.1.4 · commit b06959f · built 2026-12-12".
- Run directory (screenshots and your report go here):
  `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261212T213421Z-993171/`
- The app was signed in when deployed (account avatar "L", 772 credits in the title bar)
  and the Tickets entry is shown in the right rail.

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
`/home/hyjing/Code/intgral/intcad-client*`; GitHub writes; subagents. Another agent is
editing the source checkout right now, so `status` may say the artifact is "not built" for
the current source state — that is expected; the VM runs the b06959f build above. Verify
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
3. The previous run's report, for how each case was driven, where the fixtures are and
   the final state it left:
   `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261212T014512Z-976524/REPORT.md`
   (read all of it; its last sections supersede earlier ones). Project used:
   `C:\Users\intcad\wi99\Box` (main was `f9500795…`, parent `fb80d54…`, clean, no active recovery).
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

Follow "Windows order and observations" in the retest sheet (steps 1–6; step 7 only if
time remains). In short: identity → sign-in state → **case 8 canary** (cold start, reopen
project, open the G02 goal review first; time it) → formal case 8 (G01 pass + closure,
G02 miss, repeat after refresh and after reopen) → **Inspect with >128 KiB** → **#169
twice** (immediate review after an edit; then settled) → **fresh case 10 delivery, then
case 11 undo** (preview opens; confirmed undo reports Recorded with the target at the new
version; **Review one-file restore** enabled; restore one file and prove only that file
changed) → rest of the case 10 matrix → a disposable unfinished delivery for
discard/recovery → #172 two-project steps → wheel over the long panel vs viewport zoom
(#168), right-click near the rail (#167), Tab/Enter, collapsed copyable technical details.

For every case and sub-case record: `PASS` (all checks observed), `FAIL` (observed
deviation), `BLOCKED` (named prerequisite missing) or `NOT_RUN` (not exercised, with why);
expected vs actual; exact visible text of any message; elapsed time where the sheet asks;
screenshot names; and the independent facts over `ssh`: `git -C <project> rev-parse <ref>`,
parents (`git -C … log -1 --format=%P`), `git -C … status --porcelain`,
`git -C … diff-tree --no-commit-id --name-only -r <a> <b>`, `Get-FileHash` of the design
file, journal/recovery directory listings under `.git\intcad-work-items`. Never repeat a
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
  `b06-<nn>-<case>-<what>`. Do not overwrite the earlier run's files.
- A copy of the matrix plus the three most important findings at
  `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/windows-retest-b06959f-summary.md`.
- Leave the VM running, the app open, signed in if it was, on the baseline project or a
  named copy; say which. No credentials, codes or account secrets in any file.

Work in milestones and write the report as you go (append after each case), so an
interruption loses little. Return to the controller in at most 25 lines: identity check,
sign-in state, the matrix, the first failure in detail (text, time, facts), what was
NOT_RUN/BLOCKED and why, and the report path.
