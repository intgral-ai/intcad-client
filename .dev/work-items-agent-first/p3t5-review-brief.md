# Plan 3 Task 5 — independent task review

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`). The implementer continues in the same checkout:
**use only `git show` / `git diff` / `git grep` on the SHAs below, never the working
tree.** No builds, tests, edits, git state changes, GitHub writes or subagents.

## Under review

Commits `7543df4c` (tests), `6bc6ca56` (shared goal inbox, pinned responses), `c6693bff`
(EN/ZH inbox locale coverage). Diff, bundle excluded: `…/evidence/review-p3t5.diff`
(`git diff 2c8eb0cb c6693bff`). Brief `…/p3t5-brief.md`; plan
`…/2026-12-12-agent-first-plan-3-panel.md` Task 5 + Global Constraints + Review Focus 1 +
the end sections; panel design
`/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`
§§4.3, 4.7, 6a; Plan 2 Task 5 contract `…/evidence/p2-5-report.md`; report
`…/evidence/p3-5-report.md`.

Controller verified at c6693bff: clean tree; 31 logs on SHAs; RED on 7543df4c (native: no
derived carry retry; browser: the named sidebar-card assertion on the unchanged bundle);
GREEN partial confirmation + 16 inbox tests, four browser fixtures EN/ZH; goal, record,
tickets, work items, `window_work`, seven UI suites, project both modes, MCP, clippy,
wasm, bundle, attribution, inventory; whole host 907 + exactly the three long-known.
Production dispatch is off (Task 11).

## Check

1. **One request, two surfaces:** the sidebar card and the chat card are the same request
   (item + seen revision) with the same primary action, rendered by one component;
   answering on one updates the other; a stale or duplicate response changes nothing and
   **never starts an assistant turn**; text in the chat transcript (or anything the
   assistant writes) cannot create or answer a request.
2. **Human-only:** confirm / edit / choose reach records only through native `apply_human`
   from the trusted panel handlers — both page handlers validate the origin; signed out →
   read-only; a response after sign-out or account switch is refused; no page message from
   before an activation change is honoured.
3. **Exact revisions:** only the selected rows at the displayed revision are confirmed;
   partial success is shown truthfully; the source quote is never mutated; an edited
   pending requirement shows "Edited" and stays pending; editing an in-force requirement
   carries exactly the new version.
4. **Skipped carry (checklist I8):** a goal left without a confirmed definition shows that
   it still needs attention and offers a retry derived from records (no stored queue, no
   reconfirmation); survives a restart.
5. **Stability and text:** a routine refresh does not remount or move what the person is
   answering; no Git terms, ids, paths or raw errors in normal text, EN and ZH.
6. **Simplicity:** duplicated card logic between the two pages, stored state that could be
   derived.

Output — three lists with `path:line` at c6693bff: **Blocking** (a floor broken — the
assistant or a page acting as the person; a signed-out write; a false statement; data lost
or hidden; a dead end; Git terms/raw errors in normal text — reachable without Git tools),
**Checklist**, **Simpler**. Under 20 lines, then exactly one line:
`FINAL P3T5: no open blocking P1/P2` or `FINAL P3T5: blocking P1/P2 remain — <list>`.
