# Plan 3 Task 5 — confirm requirements and answer requests from one shared inbox

## Where

Same checkout and branch, continue from `6b9e1c98` (Tasks 1–4; Task 3's fix and Task 4
are in independent review on committed SHAs — blocking findings reach you as follow-ups).
Environment and discipline as in `p3t1-brief.md`. Logs `evidence/p3-5-<phase>.log`. No
push, CI, GUI, intcad-e2e, other checkouts or subagents.

## Read

Plan `…/2026-12-12-agent-first-plan-3-panel.md`: Global Constraints, Review Focus 1,
**Task 5** (files, interfaces `workItemsInbox`, `ticket_work_items_request_open`, native
`apply_human`; named tests `panel_partial_confirmation_and_stale_card`, browser
`partialConfirmationUpdatesBothSurfaces`; five steps), and the end sections. Panel design
§§4.3, 4.7, 6a ("确认要求时能改什么"). Plan 2 Task 5's contract (report
`evidence/p2-5-report.md`): `InboxSnapshot`, `HumanRequest`, `apply_human` native-only,
expected revision, stale/repeat rejected.

## Points that bind

- One inbox, two surfaces: the sidebar card and the chat card are the same request
  (same item, same seen revision) with the same primary action; answering in one updates
  the other; a stale or duplicate response changes nothing and never starts another
  assistant turn (Review Focus 1). Chat transcript text can never create a request.
- Human-only: confirm / edit / choose go through native `apply_human` from the trusted
  panel only; signed out → read-only, a response after sign-out or account switch refused.
- Confirm only the selected exact revisions; partial confirmation is shown honestly; the
  source quote is never mutated; an edited pending requirement shows "Edited" and stays
  pending until confirmed; editing an in-force requirement carries the exact new version.
- **Carried in from the Plan 2 review (fix here, tick in `enablement-checklist.md`):**
  I8 — partial confirmation can leave a goal without the confirmed definition while its
  Confirm request disappears (`tickets/work_items_inbox.rs:487`); the panel needs a
  derived retry using `carry_requirement` (`link_requirement` refuses an existing link,
  `store.rs:2087`). The person retries the skipped carry without reconfirming.
- A restart reconstructs outstanding work from records (nothing stored for the cards).
- A routine refresh must not remount or move what the person is answering (Task 3 fix 1's
  rule: one mounted place, one presentation decision).
- No Git terms, ids, paths or raw errors in normal text (EN + ZH; overlay + SOURCES).
  Simple engineering: one request-card component used by both pages; return a simpler
  alternative where an item needs a second mechanism or stored state.

## Checks

`t -p solidcraft --bin intcad panel_partial_confirmation`; `t -p solidcraft --bin intcad
window_work_inbox`; `b check-requirement.mjs` (earlier fixtures green); bundle `--check`;
seven formal UI suites; goal / record / tickets / work_items / window_work groups; full
project crate both modes; MCP; clippy; wasm; attribution; inventory; whole host once at
the final commit. `evidence/p3-5-report.md`.

Return only: status, commits, RED and GREEN one line each, test summary, simpler
alternatives, rulings needed.
