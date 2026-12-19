# Plan 2 Task 5 — independent task review (Spec + Quality)

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`; implementer finished; nobody writes there). No
builds, tests, edits, git state changes, GitHub writes or subagents.

## Under review

Range **`6d8df481..b6947974`** (Task 4 closed at 6d8df481): tests `5362ea7d`,
`72647287`, `d84458d0`; implementation `38a1cf42`; provenance `b6947974`. 16 files,
~840 lines; main new file `crates/ui-egui/src/tickets/work_items_inbox.rs` (503 lines);
project crate changes in `work_items/store.rs` (+98), `deliver.rs`, `panel_goal.rs`,
`action.rs`, `kinds.rs`, `git.rs`; MCP test `ticket_write_hold.rs`; overlay
`assets/locales/pending/work-items-inbox.json`. Diff (dist excluded):
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/review-p2t5.diff`.

Inputs: task brief `…/work-items-agent-first/p2t5-brief.md` (binding rules); plan
`…/2026-12-12-agent-first-plan-2-window-route.md` "Task 5", Global Constraints, Review
Focus 1, 2, 4, 5, Controller notes; Plan 3 `…/2026-12-12-agent-first-plan-3-panel.md`
Tasks 3, 5, 7 (what the snapshot must carry); report `…/evidence/p2-5-report.md`;
logs `…/evidence/p2-5-*.log`.

Controller verified: clean tree; 22 logs on commit SHAs; RED on 5362ea7d and 72647287
(no shared inbox; no signed-out read-only state) EXIT=101; GREEN at 38a1cf42 and final
at b6947974; record, guards, tickets, goal, UI billing/account/recovery, project both
modes, MCP, clippy, wasm, attribution (failed at 38a1cf42 before the provenance
refresh, passes at b6947974), inventory EXIT=0; whole host 829 + exactly the 3
long-known failures. Implementer note: Plan 3's "cancelled" state has no typed record
in the foundation.

## Check

Spec:
1. `InboxSnapshot`/`GoalProgress`/`HumanRequest`/`apply_human` as the plan defines;
   chat and sidebar read the same snapshot (`assert_eq!(chat.requests,
   sidebar.requests)`); resolved once, stale second action rejected.
2. Human-only per route: chat tool, MCP method, control-channel method and page
   message cannot invoke `apply_human` or any confirm / choose / set-target / waive /
   redirect / undo / recover — each with a refusal test through the real entry, not a
   unit flag. Approval to run a tool is never a waiver.
3. Expected revision: stale or repeated response changes nothing; a target that moved
   after the person chose refuses rather than transferring the choice; partial
   confirmation handled.
4. Signed out: inbox reads; every human write asks for sign-in and writes nothing; an
   action shown before sign-out / account switch and clicked after is refused.
5. Derived from records + live session, **no second persisted status** — what do the
   `store.rs` (+98) and `deliver.rs` changes persist or change? Any new on-disk format,
   wire version or dependency is a finding.
6. Reads off the UI thread with a generation; old-generation results dropped; slow or
   unreadable → "unknown", never satisfied; measurements, waivers and questions separate.
7. Route stays disabled until Plan 3's controls exist; no assistant question without a
   way for the person to answer it (Focus 5).

Quality: simplicity (does the 503-line inbox duplicate the foundation's page model /
gate report instead of reusing it?), test strength, locale text (no Git terms, ids or
raw errors; ZH natural; overlay + SOURCES consistent), off-thread scheduling cost.

Rating: P1/P2 = a safety floor broken (signed-out write, generic write lock opened,
waiver transferred, assistant able to act as the person, Git terms or raw errors
shown), data lost or hidden, a false statement, or a dead end, reachable without Git
tools or a millisecond crash window; otherwise P3.

## Output

Under 25 lines: Spec verdict, Quality verdict, findings with `path:line` at b6947974
and rating, then exactly one line:
`FINAL P2T5: no open P1/P2` or `FINAL P2T5: open P1/P2 remain — <list>`.
