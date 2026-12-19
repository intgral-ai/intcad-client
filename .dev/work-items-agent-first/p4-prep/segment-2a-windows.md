> **Superseded by controller ruling 14 (12-14)** — #145 replay rows now run inside segments 3–4.

# Plan 4 — Windows engineering, segment 2a (signed in, no assistant) — short

One short segment; do only it and return. Same rules as segment 1: read only the sections "How you drive
it — the only allowed interface", "Input rules learned earlier" and "Sign-in (owner-only)" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`.

## Target
Same tuple as segment 1: `R=("$E" --source /home/hyjing/Code/intgral/intcad-client-work-items-t2fix --platform windows --task p4-win-eng)`,
SHA `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818`, run dir `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-t2fix-4e60146697e6-p4-wi/20261214T113925Z-193435`. The owner has just signed in as account A (check the account chip; do not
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

Write `…/evidence/p4/bdcdd835b614fa000da6d7f2aa2ae9b8044aa818/windows/segment-2a.md`. Leave the app signed in, nothing unsaved.
Return under 12 lines.
