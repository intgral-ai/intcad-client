# Plan 3 Task 6 — review alternatives in the main area (with the read-only preview)

## Where

Same checkout and branch, continue from `c6693bff` (Tasks 1–5; Task 4's fix and Task 5 are
in independent review on committed SHAs — blocking findings reach you as follow-ups).
Environment and discipline as in `p3t1-brief.md`. Logs `evidence/p3-6-<phase>.log`. No
push, CI, GUI, intcad-e2e, other checkouts or subagents.

## Read

Plan `…/2026-12-12-agent-first-plan-3-panel.md`: Global Constraints, Review Focus 5,
**Task 6** (files, interfaces `ticket_work_items_preview_open`, `WorkItemsReview` = titled
body + one primary + back/decline; named tests `panel_decision_returns_to_goal_and_resumes_once`,
`panel_preview_keeps_dirty_document_and_binding`, browser `decisionFromEitherSurface`; five
steps) and the end sections. Panel design §4.5 (review pages take the main area; options
side by side with preview and per-requirement results; primary fixed bottom-right; an
explicit "none of these / later" exit; closing or finishing returns to the goal), §6a
("模型预览": fixed pictures first; "open this option in the window" read-only in the 3D
view, rotatable). Agent-first design §3.7 (a person's choice is a waiver for the exact
candidate tree).

## Points that bind

- **The product owner kept the read-only rotatable preview** (decision 2026-12-13, S3
  rejected): "Open this option in the window" opens the pinned bytes in an isolated,
  camera-only scene. It never swaps, saves or marks the live document, never rebinds the
  conversation, and closing it restores the person's design, selection, dirty state and
  focus exactly (Review Focus 5: a preview opened while the person has unsaved work).
  This is the risky part — keep it as small as the viewport allows: reuse the existing
  snapshot / fixed-view machinery (`tickets/snapshot.rs`, the delivered-snapshot view that
  already says "This is not an interactive CAD view") and add only camera control; if an
  isolated rotatable scene needs a second document pipeline, **stop and return the
  simplest alternative with what it gives up** before building it.
- Options are pinned to natively reviewed inputs; fixed pictures and per-requirement
  results come from the app, never from the assistant's words; a missing or unsupported
  picture gets explicit text, never a fabricated check.
- Choosing is human-only through native `apply_human` (Plan 2 Task 5 / Plan 3 Task 5): a
  reason and only the disclosed tree-bound waiver; stale or missing review → rejected;
  "Later" / "None of these" writes nothing; exactly one continuation is signalled to the
  bound conversation after the recorded result (dispatch is still off — say what the
  person sees today).
- The same request opens from the sidebar card or the chat card (Task 5's shared card).
- One review shell component (`WorkItemsReview`) — Tasks 7–9 will reuse it; a routine
  refresh must not remount it (Task 3 fix 1's rule).
- No Git terms, ids, paths or raw errors in normal text (EN + ZH; overlay + SOURCES).
  1024×720: the primary stays reachable; Tab/Enter work.

## Checks

`t -p solidcraft --bin intcad panel_decision`; `t -p solidcraft --bin intcad panel_preview`;
`b check-panel.mjs` (all earlier fixtures green); bundle `--check`; seven formal UI suites;
goal / record / tickets / work_items / window_work groups; viewport tests (the three
long-known whole-host failures are viewport/nav/theme tests — do not make them worse and
name them); full project crate both modes; MCP; clippy; wasm; attribution; inventory;
whole host once at the final commit. `evidence/p3-6-report.md`: how the preview is
isolated (what it shares with the live document and what it cannot touch), with `path:line`.

Return only: status, commits, RED and GREEN one line each, test summary, simpler
alternatives, rulings needed.
