# Plan 3 Task 4 — independent task review

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`). The implementer continues in the same checkout:
**use only `git show` / `git diff` / `git grep` on the SHAs below, never the working
tree.** No builds, tests, edits, git state changes, GitHub writes or subagents.

## Under review

Task 4 commits: `a0744c7b`, `93f18ac2`, `07ae37f8` (tests), `06c34678` (delegate a goal
with recorded design and requirements), `6b9e1c98` (handoff retries / Tickets snapshot
compatibility). (`1671a32f`, `de502b07` in the same range are Task 3's review fix —
reviewed separately.) Diffs, bundle excluded: `…/evidence/review-p3t4-a.diff`
(`git show a0744c7b`) and `…/evidence/review-p3t4-b.diff` (`git diff de502b07 6b9e1c98`).
Brief `…/p3t4-brief.md`; plan `…/2026-12-12-agent-first-plan-3-panel.md` Task 4 + Global
Constraints + owner decisions at the end; panel design
`/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`
§§4.6, 4.7, 6a; report `…/evidence/p3-4-report.md`.

Controller verified at 6b9e1c98: clean tree; 41 logs on SHAs; RED (unchanged bundle
reached the missing handoff-button assertion; native: unlisted design accepted, stranded
binding, retry blocked by an intervening comment); GREEN 5 native + 2 project delegation
tests, four browser fixtures ×3 EN/ZH; goals 196, record 190, tickets 137, work items 207,
`window_work` 67, UI 119, project 740/749, MCP 14, clippy, wasm, bundle, attribution,
inventory; whole host 906 + exactly the three long-known. Production dispatch is still off
(Task 11); the implementer says the panel makes clear that Work Items actions and document
extraction have not started.

## Check

1. **Order and exactly-once:** goal + the person's requirements recorded (in force, exact
   links, default destination recorded, `design_path` validated against the project
   inventory) and verified **before** chat starts; a chat/session failure after recording
   never recreates the goal; retry does only the missing step; an uncertain write is
   reconciled before another submit; an intervening comment or other record does not block
   or duplicate; a changed account or sign-out refuses; signed out nothing is recorded.
2. **Binding:** one conversation bound to this goal; the preset is never sent into an
   unrelated active conversation; closing the owning tab releases the binding
   (`documents.rs`); another conversation cannot take it over silently.
3. **Truth while dispatch is off:** after "Hand to the assistant" nothing says or implies
   the assistant is working on the records, extracting from documents or will deliver —
   what exactly does the person see, and is the preset message itself truthful about what
   the assistant can do today?
4. **Form:** no Kind picker; only intent, design, optional requirements / extraction
   intent; old data readable (`design_path` optional); the new panel no longer writes
   embedded requirements.
5. **Text:** no Git terms, ids, paths or raw errors in normal text, EN and ZH.
6. **Simplicity:** second mechanisms, stored state that could be derived, dead code.

Output — three lists with `path:line` at 6b9e1c98: **Blocking** (a floor broken, a false
statement, data lost or hidden, a duplicate or orphaned record, a dead end, Git terms/raw
errors in normal text — reachable by a person without Git tools), **Checklist**,
**Simpler**. Under 20 lines, then exactly one line:
`FINAL P3T4: no open blocking P1/P2` or `FINAL P3T4: blocking P1/P2 remain — <list>`.
