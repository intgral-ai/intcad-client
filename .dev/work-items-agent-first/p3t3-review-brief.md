# Plan 3 Tasks 2 (simplified) + 3 — independent task review

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`). The implementer continues in the same checkout:
**use only `git show` / `git diff` / `git grep` on the SHAs below, never the working
tree.** No builds, tests, edits, git state changes, GitHub writes or subagents.

## Under review

Commits `e58f9750` (tests), `f22caa29` (goal home and detail), `5c293bc6` (signed-out
setup coverage), `a92eebd9` (Return to main through the existing checkout identity).
(`c8ebac8a` and `0a901a79` in the same range are Task 1's review fix — reviewed
separately, not yours.) Diff of the whole range, bundle excluded:
`…/work-items-agent-first/evidence/review-p3t3.diff` (`git diff eb1d7414 a92eebd9`).
Brief `…/p3t23-brief.md` (owner decisions that supersede the plan text: S2 no migration —
an old-format goal is one read-only card state with "New goal"; S4 no cancelled state; S1
in-app Assistant only, production dispatch off); plan
`…/2026-12-12-agent-first-plan-3-panel.md` Task 3 + Global Constraints + Review Focus 4;
panel design `/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`
§§4.2–4.4, 4.6, 4.10, 5, 6, 6a; report `…/evidence/p3-3-report.md` (card state → primary
action → test).

Controller verified at a92eebd9: clean tree; 48 logs on SHAs; RED on e58f9750 (native:
missing legacy handling, conflated check states, stale terminal outcomes; browser fixtures
reached their named assertions on the unchanged bundle); GREEN: 4 native projection tests,
EN/ZH browser fixtures ×3 (incl. return to main with unsaved copy edits preserved); goals
190, record 190, tickets 137, work items 207, `window_work` 67, UI 119, project 738/747,
MCP 14, inbox budget 64/218, clippy, wasm, bundle, attribution, inventory; whole host 900
+ exactly the three long-known failures. Implementer notes: "Return to main" opens a
separate main design (does not switch the editing copy in place); "Let the assistant
continue" opens progress for now (dispatch is off until Task 11).

## Check

1. **Derived, truthful state:** every card state comes from records + live session (no
   stored status); pending human actions first, completed collapsed; **one primary action
   per state**; no session after restart = Stopped; delivered vs undone distinct; an
   incomplete or unverified read never shows a terminal success or "satisfied";
   `Uncovered` separate from unreadable; "checks passed" separate from "eligible for
   Assistant closure"; only in-force requirements counted; waivers labelled separately.
2. **Old-format goal:** readable, read-only, one plain sentence, "New goal"; no inferred
   approval or destination; nothing writes to it.
3. **Editing copy:** the "you are here" banner and Return to main preserve unsaved edits
   on the copy and go through the existing guarded open path (no new way around the "busy
   with a confirmed change" hold, the save hold, or the sign-in rule).
4. **Text and access:** no Git terms, ids, paths, modes or raw errors in normal text,
   tooltips, accessible names or status, EN and ZH; signed out read-only (setup CTA
   included); wheel/Tab/Enter reach the primary action.
5. **Does a primary action promise something the product cannot do yet?** (e.g. "Let the
   assistant continue" while dispatch is off) — is what the person sees truthful today?
6. **Simplicity:** duplicated projection between native and React, a second state store,
   code for the dropped migration / cancel scope.

Output — three lists with `path:line` at a92eebd9: **Blocking** (a floor broken, a false
statement, data lost or hidden, a dead end, Git terms/raw errors in normal text —
reachable by a person without Git tools), **Checklist**, **Simpler**. Under 20 lines, then
exactly one line: `FINAL P3T3: no open blocking P1/P2` or
`FINAL P3T3: blocking P1/P2 remain — <list>`.
