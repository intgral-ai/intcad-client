# Plan 3 Task 7 — accept and deliver with one confirmation

## Where

Same checkout and branch, continue from `136d8334` (Tasks 1–6; Task 5's fix and Task 6 are
in independent review on committed SHAs — blocking findings reach you as follow-ups).
Environment and discipline as in `p3t1-brief.md`. Logs `evidence/p3-7-<phase>.log`. No
push, CI, GUI, intcad-e2e, other checkouts or subagents.

## Read

Plan `…/2026-12-12-agent-first-plan-3-panel.md`: Global Constraints, Review Focus 2,
**Task 7** (files; interfaces `ticket_work_items_accept_deliver`,
`deliver::accept_and_deliver_goal`; named tests `panel_accept_delivery_binds_checks_to_review`,
`panel_accept_delivery_reconciles_interruption`, browser `acceptAndDeliverOnce`; five
steps) and the end sections. Panel design §6a "验收" (one step: model left, requirements
right in two groups — checked by the app / to be checked by you; "Accept and deliver"
bottom-right, enabled only when every manual row is ticked; the page says the main design
will be updated; "Not yet, tell the assistant why"; "accept now, deliver later" under ⋯),
§4.5, §4.8. Agent-first design §3 (2, 6, 7), §5.

## Points that bind (this task touches the delivery writer — the foundation's rules stay)

- **Floor:** nothing is closed or delivered without app-measured passes or a person's
  waiver for the **exact** candidate tree. Manual acceptance = an explicit tree-bound human
  waiver for exactly the ticked rows; a measured miss or an unsupported automatic check
  needs its separately reviewed waiver (Task 6's decision), it cannot be ticked away here.
- Review Focus 2: the design or destination moves after the person ticks → the review is
  renewed and the old ticks do not cover the new version. Stale tree or target, a missing
  row, an open Decision, a dirty target or an unknown result never claim success.
- Under the existing writer lock: validate the current review and the exact required
  check set, remeasure, and record reviewer, review, checked rows and verdicts in the
  existing delivery event's `extra` (no new event type, no new persisted format). Keep
  parents, journal, exact receipt verification, guarded reload, the "busy with a confirmed
  change" hold (Save / Save As / Quit), the scoped result notice that names the designs,
  and Recorded / Uncertain read-back — reuse them; do not add parallel paths. One gate
  under the lock (the Plan 2 close-out) with **strict ref reads** — checklist item
  `git.rs:1242`: fix and tick it here if you touch the gate, with its own regression.
- Non-route callers keep the foundation's behaviour (refusal precedence restored in Step 0).
- This page replaces the old goal review page for the new flow: the panel-checklist items
  about raw refs / hashes / paths / gate reasons on `WorkItemsGoalView.tsx:143–146,170–178`
  and branch names in the delivery / destination pickers (`WorkItemsView.tsx:764`,
  `work_items_inbox.rs:516`) are yours now — name the destination as the person knows it
  ("the main design", or the redirected design's name); tick the items.
- Built on Task 6's `WorkItemsReview` shell. "Not yet" records the reason and hands it to
  the bound conversation; with dispatch off / no session it renders Stopped — truthful
  text. Human-only, signed in; signed out read-only.
- No Git terms, ids, paths or raw errors in normal text (EN + ZH; overlay + SOURCES).
  Simple engineering: return a simpler alternative where an item needs a second mechanism
  or new stored state.

## Checks

`t -p intcad-project --features test-support panel_accept_delivery`; `t -p solidcraft
--bin intcad panel_accept_delivery`; `b check-panel.mjs` (all fixtures green); the
foundation's delivery / undo / restore / closure / recovery groups (`tickets_`,
`work_items_`, goal tests, `work_items_closure`); W11/W12 regressions (goal_tests filters,
`record_quit`); bundle `--check`; seven formal UI suites; `window_work`; full project crate
both modes; MCP; clippy; wasm; attribution; inventory; whole host once at the final
commit. `evidence/p3-7-report.md`: what is recorded on acceptance (fields), and each
refusal → test.

Return only: status, commits, RED and GREEN one line each, test summary, simpler
alternatives, rulings needed.
