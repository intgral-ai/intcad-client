# Plan 2 Task 6 — independent task review (Spec + Quality)

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`; implementer finished; nobody writes there). No
builds, tests, edits, git state changes, GitHub writes or subagents.

## Under review

Range **`0f491b8e..e3aa9698`** (0f491b8e = Task 5 + the #145 main line fb34ac24 merged):
tests `d3b729c8`, `f8ac09c1`; implementation `676eb55d`; follow-ups `3cda4981`
(pin project reviews across chat approval), `e489d5ce` (refuse ambiguous project input
and admission during Quit), `e3aa9698` (wasm). 18 files, ~1,540 lines; main new file
`crates/ui-egui/src/work_items_session/dispatch.rs` (893 lines); also
`agent_chat/mod.rs`, `control.rs`, `tickets.rs`, `work_items_session.rs`,
`project/src/command/{mod,work_items}.rs`, `work_items/{git,store,gate,deliver}.rs`,
MCP `ticket_write_hold.rs`, overlay `work-items-window-action.json`. Diff:
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/review-p2t6.diff`.

Inputs: task brief `…/work-items-agent-first/p2t6-brief.md` (every controller note there
is a hard requirement); plan `…/2026-12-12-agent-first-plan-2-window-route.md` "Task 6",
Global Constraints, Review Focus 1–5, Controller notes for Tasks 6–7 (incl. B4: the
end-to-end refusal enters at the live chat pump); report `…/evidence/p2-6-report.md`
("Controller requirements and self-sweep" maps each note to `path:line`); logs
`…/evidence/p2-6-*.log`.

Controller verified: clean tree; 40 logs on commit SHAs; RED on d3b729c8 / f8ac09c1
(new cases stopped at "not a command") EXIT=101; GREEN at e3aa9698: 42 `window_work`
cases incl. live-chat sign-in refusal with unchanged files and refs, signed-in writes,
partial-clone refusal; full project crate both modes; inbox budget 64/218; clippy, wasm
(first failed at e489d5ce, fixed by e3aa9698), bundle, attribution, inventory EXIT=0;
whole host 857 + exactly the 3 long-known. Production dispatch: `dispatch.rs:202` false
without `test-support` and false under it unless the native test fixture enables it.
The implementer notes that paid transport settlement was not exercised end to end
(Task 7).

## Check

Spec — each controller note and Task 6 step:
1. Sign-in guard on the route (`check_application` before approval, `admit` at apply);
   the live-chat-pump end-to-end test really enters at the pump and proves the
   person-visible sign-in sentence and byte-identical item files and refs; signed in
   writes. The generic `hold_record_write` door unchanged; raw execute/batch cannot reach
   the dedicated adapter.
2. Classification from the command definitions (`command/mod.rs:79`) shared with MCP;
   unknown = write; gate/open_decisions read; fetch write; hold list in step incl.
   wrappers.
3. #179: partial-clone reads refused before any evidence read; transport disabled.
4. Lease = window authority: host, project, agent from the lease; pins captured before
   approval and re-checked at apply (Review Focus 1–2: account/goal/copy/target changes
   between approval and apply refuse; no transfer of a waiver or review to another
   result); contribution binds only after a successful open; phase goals inherit the
   enclosing destination from the record under the writer lock, never a tool field;
   only the current review for close/deliver; a miss yields a Decision.
5. Settlement: refusals before dispatch settle once (`NoEffect` or release through the
   original request/account); uncertainty never reported as a successful write; Quit
   waits for admitted work; cancellation before admission has no effect, after admission
   does not interrupt publication; hidden-result reconciliation.
6. No filesystem paths in chat; `Delivery.checked_out`/`paths` stay native; W11
   cancellation and notices still scoped to design + account.
7. Production dispatch truly off in release builds (no path from a real chat/MCP
   request to a write today).
8. The project-crate changes (`git.rs` +57, `store.rs` +46, `command/*`) do not change
   behaviour for non-route callers (Task 5's lesson: strictness only in the new scope).

Quality: simplicity of `dispatch.rs` (reuse of foundation workers vs duplication), test
strength (fixtures vs real entry points), text (no Git terms, ids, paths or raw errors;
ZH natural; overlay + SOURCES), the self-sweep patterns (cap / I/O / parse / timeout as
absence; notices not scoped).

Rating: P1/P2 = a safety floor broken (signed-out write, generic write lock opened,
waiver transferred, assistant acting as the person, Git terms or raw errors shown), data
lost or hidden, a false statement, or a dead end, **reachable without Git tools or a
millisecond crash window** (hand-crafted commit messages or refs are P3); otherwise P3.

## Output

Under 25 lines: Spec verdict, Quality verdict, findings with `path:line` at e3aa9698
and rating, then exactly one line:
`FINAL P2T6: no open P1/P2` or `FINAL P2T6: open P1/P2 remain — <list>`.
