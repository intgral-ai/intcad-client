# Plan 3 Task 9 — independent task review (manual work under the goal menu)

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`). An implementer continues in the same checkout:
**use only `git show` / `git diff` / `git grep` on the SHAs below, never the working
tree.** No builds, tests, edits, git state changes, GitHub writes or subagents.

## Under review

`181c5fe5` (tests), `627a4cff` (put manual goal work in pinned reviews and resume saved
merges), `ec5e660a` (fixture alignment). Commits between them (`33240501`, `7a501d2e`,
`5764fea7`, `716f5cdd`) are other tasks' review fixes — not under this review. Diff:
`…/evidence/review-p3t9.diff` (= `git diff 181c5fe5^ 181c5fe5` + `git diff 716f5cdd
ec5e660a`, bundle excluded; 23 files +943/−262 in the implementation). Brief
`…/p3t9-brief.md`; plan `…/2026-12-12-agent-first-plan-3-panel.md` Task 9 + Global
Constraints + end sections (**S4: no cancel goal**, S5 withdrawn, the Plan 2 carry-in for
Task 9); panel design
`/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`
§6a "⋯ / 自己动手", §4.5, §4.8; report `…/evidence/p3-9-report.md` (entry → worker →
guard → test; saved-comparison resume).

Items added to Task 9 from earlier reviews (check that each is done): (a) a goal that
conflicts with its destination is not a dead end — acceptance says so in plain words, hands
back to the assistant (truthful Stopped while dispatch is off), and "Do it myself" offers
bringing the destination's changes into the goal with the existing integration and
third-result editor, then a fresh review; (b) the retained non-goal delivery picker gives
each destination a distinct plain label and its confirmation shows no raw refs / hashes;
(c) a "Not yet" return stands until the goal has a new candidate (a later comment does not
restore the review offer); (d) Delivery History shows who · when · what in normal text,
technical values only in collapsed, copyable details.

Controller notes at `ec5e660a`: host focused 357 (goal 213 incl. W11/W12, `window_work`
67, contribution 13), project 750 / 759 (test-support), ten browser scripts EN/ZH ×3,
bundle, attribution, inventory; whole host 923 + the three long-known failures. One
UI-suite log fails to compile the ui-egui `window_work` test target
(`test_rebind_opened_contribution` not found) — a test-wiring issue being fixed
separately; not a finding here unless the product code is wrong.

## Check

1. **Floor and guards:** every manual entry still goes through native human guards (signed
   in, page activation, current account, exact pins); none reaches a delivery of the goal
   (acceptance only) and none lets the assistant act as the person; the reverse merge
   (destination → goal) advances only the goal branch and invalidates the old review.
2. **Saved comparisons:** an assistant-started conflicted integration's checkpoint can be
   resumed or abandoned after a goal switch or restart, without a second merge, without
   losing a retained third-result edit, and without trusting a checkpoint that does not
   match its item / refs / tips / owner.
3. **No cancel** anywhere (S4); "stopped" + "Let the assistant continue" only.
4. **Text:** no Git terms, ids, refs, hashes, paths or raw errors in normal text, EN + ZH,
   including the history page, the comparison and the destination pickers.
5. **Simplicity:** a second worker family, duplicated guards, stored state that could be
   derived.

Output — three lists with `path:line` at `ec5e660a`: **Blocking** (the floor broken; a
write the person did not confirm or bound to another version; data lost or hidden; a false
statement; a dead end; Git terms / raw errors in normal text — reachable without Git tools
or millisecond crash windows), **Checklist**, **Simpler**. Under 20 lines, then exactly one
line: `FINAL P3T9: no open blocking P1/P2` or `FINAL P3T9: blocking P1/P2 remain — <list>`.
