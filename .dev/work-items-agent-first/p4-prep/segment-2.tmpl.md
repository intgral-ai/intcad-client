# Plan 4 — {PLATFORM} engineering, segment 2 (signed in, no assistant) — short

One short segment; do only it and return. Same rules as segment 1: read only the sections "How you drive
it — the only allowed interface", "Input rules learned earlier" and "Sign-in (owner-only)" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`.

## Target
Same tuple as segment 1: `R=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first {PLATFORM_OPT} --task {TASK})`,
SHA `{SHA}`, run dir `{RUNDIR}`. The owner has just signed in as account A (check the account chip; do not
open the account menu). Windows: prepare any Git data only with `-c core.autocrlf=false -c core.eol=lf`,
read refs with `git --no-optional-locks`, and run no Git command inside a copied project before its first
write.

## Segment 2 — the #145 foundation replay on the final candidate (person-driven; no assistant)
Use a disposable project made in the app (New Project → set up version history → save a single-primitive
`Box.sc`). For each case: PASS / FAIL / BLOCKED / NOT_RUN with refs, design SHA-256 and screenshot names.
1. **Case 10** — a person's own copy of a ticket, edit + save, deliver to the main design through the
   panel; the open design reloads; the result notice names the design; bytes on disk = delivered bytes.
   A dirty target (unsaved edit) refuses in plain words and keeps the edit.
2. **Case 11** — undo that delivery and restore one file; each shows its result notice naming the design;
   the model matches disk afterwards.
3. **Case 8** — a goal with a volume requirement checked by the app: closure records ("recorded"), a
   repeated miss is reported plainly.
4. **#172** — close the design tab, reopen it with File › Open, confirm a restore; the design reloads by
   itself with the on-disk dimensions; a Save during the recording is refused.

Write `…/evidence/p4/{SHA}/{PLATFORM_LOWER}/segment-2.md`. Leave the app signed in, nothing unsaved.
Return under 12 lines.
