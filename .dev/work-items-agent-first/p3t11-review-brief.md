# Plan 3 Task 11 — independent task review (admit assistant writes only through a usable human panel)

Read-only review of committed revisions in `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
(branch `feat/work-items-agent-first-p2t3`): `git diff 2adcee65^ 5d0f12d1` plus the merged
enablement line (`git log --first-parent 610d8a5c..5d0f12d1`; merges `6b3d7de9`, `7078102a`
bring `feat/work-items-p3-enablement-pre` up to `f4e9b9b9`). Committed SHAs only — `git show` /
`git diff` / `git grep`; no builds, tests, edits, git state changes, GitHub writes or subagents.

Inputs: brief `…/p3t11-brief.md`; plan `…/2026-12-12-agent-first-plan-3-panel.md` Task 11, Global
Constraints, Review Focus 7, owner decisions 2026-12-13 (S1: in-app Assistant only; external MCP
held and tested as a refusal); agent-first design `…/2026-12-11-agent-first-work-items-design.md`
§3 (3.2: the assistant closes / delivers a goal only with app-measured passes or a person's
exact-tree waiver; no in-force requirement → no assistant close/deliver), §5, §8; reports
`…/evidence/p3-11-report.md`, `…/evidence/p3-11pre-report.md`; the enablement checklist (must
be empty).

Controller ruling: humans deliver a goal only through its acceptance page; the Assistant only
through its admitted evidence writer; every other caller is refused.

## Check
1. **Readiness is real:** writes are admitted only when signed in, the Tickets entry is enabled
   for this window, the page is loaded **and activated in the current generation**, and the
   goal's human controls can respond with real handlers. No page, stale generation, sign-out,
   entry disabled, headless, account switched or page closed mid-turn → typed refusal, nothing
   written. A loaded bundle or chat transcript is not readiness.
2. **Holds:** generic execute / batch / script, the external MCP, `intcad-cli exec` stay refused for
   record writes; per-call approval stays; "Always allow" hidden for these tools.
3. **Lease:** admitted work stays tied to its lease; closing the page or switching accounts
   mid-turn reconciles (stops, truthful state), never continues writing; results never cross
   accounts.
4. **The floor end to end on the opened route:** the assistant cannot weaken / remove a
   requirement, confirm an extract, choose for the person, or close / deliver without the §3.2
   evidence; it cannot deliver goal work through a ticket.
5. Simplicity: a second readiness or admission path; state that could be derived.

Output: **Blocking** / **Checklist** / **Simpler** with `path:line` at `5d0f12d1`, under 18 lines,
then exactly one line `FINAL P3T11: no open blocking P1/P2` or
`FINAL P3T11: blocking P1/P2 remain — <list>`.
