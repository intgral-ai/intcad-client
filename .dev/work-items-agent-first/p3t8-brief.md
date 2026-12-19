# Plan 3 Task 8 — explain the delivered result and undo it from the window

## Where

Same checkout and branch, continue from `e8b7f1c0` (Tasks 1–7; Task 7 and Task 6's fix + A+
preview are in independent review on committed SHAs — blocking findings reach you as
follow-ups). Environment and discipline as in `p3t1-brief.md`. Logs
`evidence/p3-8-<phase>.log`. No push, CI, GUI, intcad-e2e, other checkouts or subagents.

**Log discipline (a reminder from Task 7's evidence):** a log whose first line is a SHA
must come from a clean tree at that SHA. `p3-6-fix1-native-final.log` (f18acbfb) contains
failures of Task 7 tests that were not committed yet, and three preflight logs name
amended commits (`207deb19`, `3eb7298d`). No rework needed — note them as superseded in
p3-7-report.md; from now on run evidence only on committed, clean states and do not amend
a commit that a log already names.

## Read

Plan `…/2026-12-12-agent-first-plan-3-panel.md`: Global Constraints, Review Focus,
**Task 8** (files; interfaces `read_closure_evidence`, `ClosureEvidenceStatus`,
`read_goal_history`, `HistoryReceipt`, `DeliverySnapshotActivity`,
`ticket_work_items_snapshot_open`, `ticket_work_items_delivery_change_preview/confirm`;
named tests `panel_delivery_result_reads_evidence_and_undoes`, browser
`deliveryWhyAndUndo`; five steps), the "Assumptions about Plan 2" note for Task 8
(`window_work_end_to_end` assertions carried forward) and the end sections. Panel design
§6a (after delivery: what was delivered, why it was allowed, view it, undo it), §4.5,
§4.8. Agent-first design §3, §5.

## Points that bind

- **Truth about the past:** the explanation is read from the records at the delivered
  version — the matching receipt joined with its evidence (measured / waived by whom and
  why / not checked), attribution and time from the exact records. Never remeasure to
  explain an old result; missing, legacy, malformed or stale evidence is said to be
  unavailable in plain words, never filled in. Task 7's acceptance fields in the delivery
  event's `extra` are the source for "accepted by you: these rows".
- **Undo:** "View delivered model" and "Undo this delivery" sit beside the result and
  reuse the pinned undo worker and Task 6's `WorkItemsReview` shell — the foundation's
  undo rules stay (exact receipt, guarded reload, the confirmed-change hold, the scoped
  result notice naming the designs, Recorded / Uncertain read-back, W11/W12 behaviour).
  Only a verified undo shows "Delivery undone" and "Let the assistant continue"; an
  unsafe or stale undo is refused in plain words with the one next step; an unknown
  result never claims either outcome. With dispatch off / no session the continuation
  renders Stopped — truthful text.
- Activity lines describe what a person did, not raw subjects with refs or ids. No Git
  terms, ids, hashes, paths or raw errors in normal text (EN + ZH; overlay + SOURCES).
- Human-only, signed in; signed out read-only (the explanation stays readable).
- Simple engineering: no new persisted format, no second history reader; return a simpler
  alternative where an item needs a new mechanism or stored state.

## Checks

`t -p solidcraft --bin intcad panel_delivery_result`; `b check-panel.mjs` (all fixtures
green); `t -p solidcraft --bin intcad tickets_delivery_and_undo`; the foundation's
delivery / undo / restore / closure / recovery groups; W11/W12 regressions;
`window_work`; bundle `--check`; seven formal UI suites; full project crate both modes;
MCP; clippy; wasm; attribution; inventory; whole host once at the final commit.
`evidence/p3-8-report.md`: for each evidence state (measured / waived / unchecked /
legacy / malformed / stale) what the person reads, and each undo refusal → test.

Return only: status, commits, RED and GREEN one line each, test summary, simpler
alternatives, rulings needed.
