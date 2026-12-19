# Plan 3 — enablement preconditions: independent review (5 items, before Task 11)

Read-only review of `git diff 57446022 cc132dd2` in
`/home/hyjing/Code/intgral/intcad-client-work-items-t11pre` (branch
`feat/work-items-p3-enablement-pre`; committed SHAs only — `git show` / `git diff` / `git grep`;
no builds, tests, edits, git state changes, GitHub writes or subagents). Diff:
`…/evidence/review-p3-11pre.diff` (bundle excluded). Brief the implementer followed:
`…/p3-enablement-pre-brief.md`; items and their origin: `…/enablement-checklist.md` lines ~88–121
(Plan 2 closing-confirmation seats; Task 7 fix-3 re-review); report `…/evidence/p3-11pre-report.md`.
Agent-first design `…/2026-12-11-agent-first-work-items-design.md` §3 (3.2: the assistant may
close and deliver a goal only when every in-force requirement is app-measured passing for the
frozen candidate, or a person waived it for that exact candidate; no in-force requirement → no
assistant close/deliver).

Commits: item 1 writer recheck `9277c2b5` → `1b42919b`, `1d342770`; item 2 A's result / teardown
`ee6bf027`, `43e5b78e` → `91e7364b`, `f29b04c4`; item 3 inspect typed parse `9f6b2621` →
`05526d29`; item 4 Decision lookup + budget `8ad5aa58` → `a0edea74`; item 5 goal delivery outside
acceptance `ff0866d3` → `cc2d7aaa` (+ `aa467a6f`, `897d57b4`, `cc132dd2` test adaptations).
Controller verified: RED on each test commit, GREEN named tests, project both modes, strict
clippy, host `window_work` 69 / `goal_` 217 / `work_items_` 211 / `tickets_` 137, MCP; whole host
at `897d57b4` = the three long-known + `page_handler_and_message_classification_stay_in_sync`
(already fixed on the main branch by `18773691`; not a finding here).

**Controller ruling on item 5:** humans deliver a goal only through its acceptance page; the
in-app Assistant's admitted evidence writer (design §3.2) stays; every other caller (held
`work_item.deliver_goal` human or agent without the native writer and acceptance pins) is
refused. Check that this is exactly what the code does.

## Check
1. Every admitted write rechecks its writer (signed in, same account, not revoked) **before its
   first durable effect** (object creation or ref update) — delivery, create / edit, comment,
   check, link, Decision, integrate; one mechanism, no window where a revoked writer leaves
   objects or refs.
2. A result produced for account A reaches only A's turn; account teardown ends the turn; B's
   operation never starts from A's admission.
3. Inspect: malformed / wrong-kind → typed refusal, no partial item or version.
4. Decision lookup reuses the goal-scope inventory; the measured budgets are honest; an
   over-budget scan reports itself incomplete rather than hiding goals.
5. Goal delivery: no path for a human or agent caller without acceptance pins / the admitted
   evidence writer; the assistant's evidence writer still refuses waivers it did not get from a
   person and the no-requirement case.
6. Simplicity.

Output — three lists with `path:line` at `cc132dd2`: **Blocking** (a write after revocation; a
result crossing accounts; a goal delivered without measured passes or a person's exact-tree
waiver; a false statement; hidden data — reachable without Git tools), **Checklist**, **Simpler**.
Under 16 lines, then exactly one line: `FINAL P3-11PRE: no open blocking P1/P2` or
`FINAL P3-11PRE: blocking P1/P2 remain — <list>`.
