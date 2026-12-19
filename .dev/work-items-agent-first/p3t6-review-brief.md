# Plan 3 Task 6 — independent task review (decision review page + read-only preview)

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`). The implementer continues in the same checkout:
**use only `git show` / `git diff` / `git grep` on the SHAs below, never the working
tree.** No builds, tests, edits, git state changes, GitHub writes or subagents.

## Under review

Commits `59eab977` (tests) and `136d8334` (review and choose assistant alternatives in the
window). Diff, bundle excluded: `…/evidence/review-p3t6.diff` (`git diff 597d3199 136d8334`;
19 files +901/−65: new `ui-egui/src/tickets/decision.rs`,
`project/src/work_items/panel_history_snapshot.rs` (+94), `viewport.rs` (+8),
`work_items_inbox.rs` (+166), React `WorkItemsReview.tsx`, `WorkItemsDecisionView.tsx`).
Brief `…/p3t6-brief.md`; plan `…/2026-12-12-agent-first-plan-3-panel.md` Task 6 + Global
Constraints + Review Focus 5 + end sections; panel design
`/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`
§4.5, §6a; agent-first design `…/2026-12-11-agent-first-work-items-design.md` §3.7; report
`…/evidence/p3-6-report.md` (how the preview is isolated, with `path:line`).

Controller verified at 136d8334: clean tree; 52 logs on SHAs; RED (native tests reached
the missing review assertion; browser `decisionFromEitherSurface` failed at the sidebar
entry on the unchanged bundle); GREEN decision, preview and EN/ZH browser tests (rotating
changed the rendered image while the live design, dirty state, selection, camera and
conversation binding stayed the same); six browser fixtures, seven UI suites, project both
modes, MCP, clippy, wasm, bundle, attribution, inventory; whole host 912 + exactly the
three long-known failures (nav bridge, startup theme, fullscreen undo/redo — the viewport
filter shows only the long-known fullscreen one). The implementer reused the detached
snapshot scene and renderer and added only camera control — no second document pipeline.
Production dispatch is off (Task 11).

## Check

1. **Preview isolation (the risky part; the product owner chose to keep this feature):**
   "open this option in the window" shows the pinned bytes in a detached, camera-only
   scene. Find every path by which it could touch the person's work — the live document,
   its dirty flag, selection, camera, undo history, autosave/recovery copies, the save
   hold, the editor lock, the conversation binding, the project's files — and say for each
   whether the code makes it impossible. Opening it with unsaved edits, switching designs
   or accounts while it is open, Quit, a delivery/undo landing meanwhile, a routine inbox
   refresh, and closing it: the person's design, dirty state and focus are exactly as
   before; Ctrl+S / Save As never save the preview.
2. **The choice is the person's and bound to the exact tree:** options pinned to natively
   reviewed inputs; pictures and per-requirement results from the app, never the
   assistant's text; missing/unsupported picture → explicit text, no fabricated check;
   choose with a reason through native `apply_human` only; the waiver names only the
   disclosed requirements for that exact candidate tree; stale or missing review →
   rejected; "Later" / "None of these" writes nothing; signed out / account switch →
   refused; exactly one continuation notice to the bound conversation, after the recorded
   result (and it is truthful while dispatch is off).
3. **Shell and stability:** one `WorkItemsReview` shell (primary bottom-right, explicit
   decline, returns to the goal); the same request from the sidebar or the chat card; a
   routine refresh does not remount it or lose a typed reason.
4. **Text:** no Git terms, ids, paths or raw errors in normal text, EN and ZH.
5. **Simplicity:** anything duplicated from the snapshot machinery, a second scene/document
   pipeline, stored state that could be derived.

Output — three lists with `path:line` at 136d8334: **Blocking** (the preview can alter or
lose the person's work or save itself; a choice not made by the person or bound to another
tree; a false statement; a dead end; Git terms/raw errors in normal text — reachable
without Git tools), **Checklist**, **Simpler**. Under 22 lines, then exactly one line:
`FINAL P3T6: no open blocking P1/P2` or `FINAL P3T6: blocking P1/P2 remain — <list>`.
