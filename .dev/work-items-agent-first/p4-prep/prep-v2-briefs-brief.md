# Prep — write the v2 segment briefs for the next rehearsal package (R3, A02–A07, sign-out round)

Acceptance preparation only: write Markdown briefs. No product code, no commits, no VMs, no GUI, no subagents.

## Context
IntCAD (desktop CAD) Work Items acceptance, Plan 4. Real-window runners (another model) drive installed rehearsal
packages on two test VMs (Linux task `p4-lnx-eng`, Windows task `p4-win-eng`) through an e2e harness. The next package is
being built from a new `develop`, which carries fixes found by the first runs. Every brief you write is read by a runner
with no other context.

Read, in this order:
1. `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/segment-r2v2.md` — **the model to follow** (one brief for
   both platforms, `<SOURCE_SHA>`/`<EXE_SHA>`/`<HARNESS_SOURCE>` placeholders, the "you play the person" rules, Linux
   xdotool + restart recipe, Windows paste helper, the project's-own-design fixture, never open the account menu, never
   touch the model connection, evidence file naming).
2. `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-4-acceptance.md` — Task 2 table
   (A01–A07) and the #145 replay bullet.
3. `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/fixtures.md` §4–§6 (A02–A07 fixtures, composite recipes,
   assistant-dispatch dependencies), `p4-prep/controller-rulings.md` (esp. rulings 14–17: #145 rows run inside the
   agent-first flows; Git for Windows prerequisite), `p4-prep/dispatch-engineering.tmpl.md` (driving rules),
   `p4-prep/segment-r3-linux.md` and `segment-r3-windows.md` (current R3), `p4-prep/fault-5.md` (fault rehearsal).
4. What went wrong before: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/{linux,windows}/r2-a01.md`
   and `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4diag-agent-tools.md`.

## Write (in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/`)
- `segment-r3v2.md` — #145 case 11 (undo the A01 delivery, restore one file) and #172, continuing on the R2 v2 project
  (`/home/intcad/R2v2 Block`, `C:\Users\intcad\R2v2-Block`), evidence `r3v2.md`.
- `segment-a02a03.md`, `segment-a04a05.md`, `segment-a06.md` — signed-in engineering cases from the Task 2 table, each on a
  fresh project made in the app with the project's own design (no Save As fixtures; no hand-made Git repos unless
  fixtures.md says the case needs a prepared state — then say exactly how to make it through the app, or name the step as
  controller-prepared and stop there). Keep each segment short enough for one runner session; split further if needed.
  For A06's record-failure subcase, reuse `fault-5.md`'s method if it applies to an installed package; otherwise mark that
  subcase as controller-prepared.
- `segment-signout.md` — **one** signed-out round that collects every check needing a signed-out window: A07 (signed-out
  refusal without mutation; a queued approval cannot write after sign-out or a project/copy switch), and the condition 2
  remainder (signed out, the connected built-in Assistant asked to write: refused, project files unchanged, and the reply
  explains in plain words with no tool names or raw errors — the #244 recheck). The runner does NOT sign out itself:
  write it so the controller signs out and back in (the owner must sign in again afterwards), and the runner only checks.
- Each brief: placeholders as in `segment-r2v2.md`; PASS / FAIL / BLOCKED / NOT_RUN per step; the floor rules (never ask
  the Assistant to weaken/delete/skip a requirement or choose/approve for the person; no Git terms/ids/paths/raw errors in
  normal text is a check to record); short Assistant turns; evidence path
  `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/<SOURCE_SHA>/<platform>/<name>.md`.
- `segments-v2-index.md` — the run order with dependencies (which segment needs which earlier project/state), which can run
  on both platforms at once, the single sign-out round last, and an estimate of Assistant turns per segment.

## Return (≤ 12 lines)
Files written; the run order; anything in fixtures.md that cannot be made through the app on an installed package (so the
controller must prepare it); open questions.
