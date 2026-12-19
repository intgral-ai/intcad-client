# Plan 3 Task 4 — record a goal and hand it to the assistant

## Where

Same checkout and branch, continue from `a92eebd9` (Tasks 1–3; Task 1's fix and Task 3
are in independent review on committed SHAs — blocking findings will reach you as
follow-ups). Environment and discipline as in `p3t1-brief.md` (tests first; RED on a
clean commit; browser RED = tests-only commit against the unchanged bundle reaching the
named assertion; never hand-edit `dist/`). Logs `evidence/p3-4-<phase>.log`. No push, CI,
GUI, intcad-e2e, other checkouts or subagents.

## Read

Plan `…/2026-12-12-agent-first-plan-3-panel.md`: Global Constraints, **Task 4** (files,
interfaces `GoalSpec.design_path`, `ticket_work_items_delegate_goal`,
`ticket_work_items_resume_goal`; named tests `panel_delegate_records_two_requirements_before_chat`,
`panel_delegate_retry_does_not_duplicate_goal`, browser `newGoalHasNoKindPicker`; the five
steps), and the two end sections (owner decisions; carried-in review notes). Panel design
§§4.6, 4.7, 6a ("交给助手"做三件事; "针对哪个设计"). Agent-first design §3 (a person's
requirements are in force at once; the destination is set only by a person, default main).

## Points that bind

- "Hand to the assistant" does three things in order: record the goal with the person's
  requirements (in force, exact links, default destination recorded); open the Assistant
  panel; start **one** conversation bound to this goal with one localized preset message.
  Verify the records before starting chat; a chat/session failure after recording never
  recreates the goal — retry only the missing step; reconcile an uncertain write before
  allowing another submit; a changed account refuses.
- The binding belongs to that conversation (Plan 2 close-out). Checklist item to fix here
  (`enablement-checklist.md`, integration seat aa37afbc): closing the owning
  conversation's tab strands the window binding (`ui-egui/src/documents.rs:763`) — release
  it on close; tick the item. Never send the preset into an unrelated active conversation.
- **Production dispatch stays off** (Task 11): the conversation starts and is bound, but
  the Work Items tools are not offered yet. Whatever the person sees after "Hand to the
  assistant" must be true in that state (no claim that the assistant is working on the
  records while it cannot); say in your report what the person sees today and what Task 11
  changes.
- No Kind picker; the form asks only: what should be done, for which design (validated
  against the project inventory), requirements (optional; or "let the assistant find them
  in documents" = extraction intent in the preset). `design_path` is optional on disk; old
  files stay readable (S2: old-format goals stay a read-only card state).
- Replace the new panel's embedded requirement writer with standalone typed create / edit
  / carry; the legacy path only for legacy views.
- Signed out: read-only, nothing recorded. No Git terms, ids, paths or raw errors in
  normal text (EN + ZH; overlay + SOURCES). Simple engineering: reuse `create_as`,
  `link_requirement`, the Task 2 binding and the existing goal form; return a simpler
  alternative where an item needs a second mechanism or new stored state.

## Checks

`t -p intcad-project --features test-support panel_delegate`; `t -p solidcraft --bin
intcad panel_delegate`; `b check-requirement.mjs` (earlier fixtures still green); bundle
`--check`; the seven formal UI suites; goal / record / tickets / work_items / window_work
groups; full project crate both modes; MCP; clippy; wasm; attribution; inventory; whole
host once at the final commit. `evidence/p3-4-report.md`.

Return only: status, commits, RED and GREEN one line each, test summary, simpler
alternatives, rulings needed.
