# Plan 3 Task 8 — independent task review (delivered result explained + undo from the window)

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`). The implementer continues in the same checkout:
**use only `git show` / `git diff` / `git grep` on the SHAs below, never the working
tree.** No builds, tests, edits, git state changes, GitHub writes or subagents.

## Under review

Commits `fc8a1052` (tests), `e8cca621` (explain delivered results and review undo in the
window), `92f9540f` (delivered model + undo review controls; also wires Task 6's detached
preview into the acceptance page). Commits between them (`5bd0a851`, `8aadeb22`,
`72d4d164`, `f35fafea`, `2de252af`) are other tasks' review fixes — not under this review.
Diff, bundle excluded: `…/evidence/review-p3t8.diff` (`git diff fc8a1052^ 92f9540f`, so it
contains those fixes too — focus on what Task 8 adds; `git show e8cca621 92f9540f` for the
Task 8 commits alone). Brief `…/p3t8-brief.md`; plan
`…/2026-12-12-agent-first-plan-3-panel.md` Task 8 + Global Constraints + Review Focus 4 +
end sections; panel design
`/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`
§6a, §4.5, §4.8; report `…/evidence/p3-8-report.md` (what the person reads per evidence
state; undo refusal → test).

Controller verified at `92f9540f`: clean tree; RED on `fc8a1052` (native result omitted the
exact receipt; browser omitted the recorded measurement); GREEN `panel_delivery_result`
(host + project: measured, waived, unchecked, legacy, malformed, stale), 345 focused native
tests, seven browser fixtures EN/ZH ×3, seven UI suites, project both modes, MCP, clippy,
wasm, bundle, attribution, inventory; whole host 922 + exactly the three long-known
failures. Production assistant dispatch is off (Task 11).

## Check

1. **Truth about the past:** the explanation is read from the records at the delivered
   version — the matching receipt joined with its own evidence; never remeasured, never
   filled from a live decision, a newer version or the current requirement text. Missing,
   legacy, malformed or stale evidence says "unavailable" plainly. Who and when come from
   the exact records. A delivery recorded by Task 7's acceptance shows who accepted which
   rows.
2. **Undo:** reuses the pinned undo worker and the foundation's rules (exact receipt,
   guarded reload, the confirmed-change hold for Save / Save As / Quit, scoped result notice
   naming the designs, Recorded / Uncertain read-back, W11/W12). Only a verified undo shows
   "Delivery undone" and "Let the assistant continue"; unsafe / stale undo is refused in
   plain words with one next step; an unknown result claims neither outcome; signed out or
   account switch → refused, files unchanged; the continuation with dispatch off is
   truthful.
3. **"View delivered model" / the acceptance preview:** read-only on the detached scene
   (same isolation as Task 6: nothing reaches the live document, dirty flag, selection,
   live camera, autosave, binding; preview messages never drive record / recovery polling);
   signed-out viewing is read-only.
4. **Text:** activity lines describe what a person did — no raw subjects, refs, ids,
   hashes, paths, Git terms or raw errors in normal text, EN + ZH.
5. **Simplicity:** a second history reader, a new persisted format, duplicated undo logic,
   stored state that could be derived.

Output — three lists with `path:line` at `92f9540f`: **Blocking** (a false statement about
what was delivered or why; an undo the person did not confirm or bound to another
version; data lost or hidden; a dead end; Git terms / raw errors in normal text — reachable
without Git tools or millisecond crash windows), **Checklist**, **Simpler**. Under 20 lines,
then exactly one line: `FINAL P3T8: no open blocking P1/P2` or
`FINAL P3T8: blocking P1/P2 remain — <list>`.
