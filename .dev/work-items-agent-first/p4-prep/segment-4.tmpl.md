# Plan 4 — {PLATFORM} engineering, segment 4 (signed in) — undo/restore and #172 — short

One short segment; do only it and return. Read only the sections "How you drive it — the only allowed
interface", "Input rules learned earlier", "Sign-in (owner-only)" and "Fixtures and copies" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`, and your
platform's `segment-3.md` in `…/evidence/p4/{SHA}/{PLATFORM_LOWER}/` (project path, refs, hashes).

## Target
`R=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first {PLATFORM_OPT} --task {TASK})`, SHA
`{SHA}`, run dir `{RUNDIR}`. Signed in as account A (check the chip only). Continue on the A01 project
from segment 3. You are the person; you may use the Assistant only to ask questions — undo and restore
are your own clicks in the panel.

## 1. #145 case 11 — undo the delivery and restore one file
From the delivered goal, undo the delivery the panel offers (it must say plainly what will change, and
name the design). Then restore one file from an earlier version through the panel ("Do it myself" →
restore). For each: the result notice names the design; the open model matches the bytes on disk
afterwards (SHA-256 over ssh, main ref before/after); nothing else in the project changed (file list +
hashes before/after).

## 2. #172 — reopen during a recording
Close the design's tab, reopen it with File › Open, and when the app offers to restore, confirm: the
design reloads by itself with the on-disk dimensions (compare with Inspect). While a recording is in
progress (e.g. right after a delivery/undo you trigger), a Save is refused in plain words and nothing
is lost. If no recording window can be reached by normal clicks, mark that sub-check `NOT_RUN` with
the reason — do not force timings.

Write `…/evidence/p4/{SHA}/{PLATFORM_LOWER}/segment-4.md` (PASS / FAIL / BLOCKED / NOT_RUN per item with
facts and screenshot names). Leave the app signed in, nothing unsaved. Return under 12 lines.
