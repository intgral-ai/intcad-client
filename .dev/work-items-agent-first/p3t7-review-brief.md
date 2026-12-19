# Plan 3 Task 7 — independent task review (accept and deliver with one confirmation)

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`). The implementer continues in the same checkout:
**use only `git show` / `git diff` / `git grep` on the SHAs below, never the working
tree.** No builds, tests, edits, git state changes, GitHub writes or subagents.

## Under review

Commits `cb89151a` (tests) and `b588d966` (accept and deliver an exact goal version in one
action). Diff, bundle excluded: `…/evidence/review-p3t7.diff` (`git diff cb89151a^ b588d966`;
27 files +1105/−88: `project/src/work_items/{git,panel,panel_goal,store}.rs`,
`project/tests/work_items_closure.rs`, `ui-egui/src/tickets/goal.rs` (+197),
`tickets.rs`, React `WorkItemsAcceptance.tsx` (new), `WorkItemsGoalView.tsx`,
`WorkItemsView.tsx`). Brief `…/p3t7-brief.md`; plan
`…/2026-12-12-agent-first-plan-3-panel.md` Task 7 + Global Constraints + Review Focus 2 +
end sections; panel design
`/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`
§6a "验收", §4.5, §4.8; agent-first design `…/2026-12-11-agent-first-work-items-design.md`
§3 (2, 6, 7), §5; report `…/evidence/p3-7-report.md` (recorded fields; refusal → test).

Controller verified at branch head `e8b7f1c0` (two later commits are Task 6's preview, not
under this review): clean tree; RED on `cb89151a` (missing acceptance receipt, permissive
ref scan, missing review entry); GREEN four project + two host acceptance tests, six
browser fixtures EN/ZH; delivery / undo / restore / recovery groups, W11/W12, `record_quit`,
`window_work`, seven UI suites, project both modes, MCP, clippy, wasm, bundle, attribution,
inventory; whole host 917 + exactly the three long-known failures. Production assistant
dispatch is off (Task 11).

## Check — this task touches the delivery writer (highest risk in Plan 3)

1. **The floor:** nothing is delivered or closed without app-measured passes or a person's
   waiver for the **exact** candidate tree. A ticked manual row is a tree-bound human
   waiver for exactly that row; a measured miss or an unsupported automatic check cannot
   be ticked away here. Look for any way the recorded acceptance covers a different tree,
   destination, requirement definition or row set than the person saw: the design or the
   destination moving after the ticks; a requirement edited or added meanwhile; an open
   Decision; a dirty or unrecorded target; a stale page or an old review id replayed; a
   second click; a response from a page instance before its current activation.
2. **Under the lock, once:** validation of the current review and exact check set,
   remeasure, and the write happen under the existing writer lock with strict ref reads
   (`git.rs` — an incomplete or warning ref scan refuses); no second gate outside it whose
   answer is trusted inside.
3. **Reuse, no parallel paths:** existing delivery event (`extra` carries reviewer,
   review, ticked rows, verdicts — no new event type or persisted format); parents,
   journal, exact receipt verification, guarded reload, the confirmed-change hold (Save /
   Save As / Quit), the scoped result notice naming the designs, Recorded / Uncertain
   read-back. An interruption after the write never claims "nothing changed" and never
   reports success it cannot verify. Non-route callers keep the foundation's behaviour.
4. **Human-only:** native `apply_human` only; signed out or account switch → refused and
   project files unchanged; the assistant cannot reach this path or pre-tick rows.
5. **The page:** enabled only when every manual row is ticked; says the main design (or
   the named redirected design) will be updated; "Not yet, tell the assistant why" records
   the reason and is truthful while dispatch is off; "accept now, deliver later" reuses
   goal closure; no Git terms, branch names, ids, hashes, paths or raw errors in normal
   text (EN + ZH), including the old goal review page and the delivery / destination
   pickers this task took over.
6. **Simplicity:** a second mechanism, duplicated gate logic, stored state that could be
   derived.

Output — three lists with `path:line` at `b588d966`: **Blocking** (the floor broken; a
write the person did not confirm or bound to another version; data lost or hidden; a
false statement; a dead end; Git terms / raw errors in normal text — reachable without
Git tools or millisecond crash windows), **Checklist**, **Simpler**. Under 22 lines, then
exactly one line: `FINAL P3T7: no open blocking P1/P2` or
`FINAL P3T7: blocking P1/P2 remain — <list>`.
