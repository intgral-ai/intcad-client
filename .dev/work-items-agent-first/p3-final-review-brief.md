# Plan 3 — whole-branch final review (head 0ab928fe)

Read-only review of committed revisions in `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
(branch `feat/work-items-agent-first-p2t3`): **`git diff aa37afbc 0ab928fe`** (Plan 2's reviewed head
→ Plan 3's final head), committed SHAs only, never the working tree. No builds, tests, edits, git
state changes, GitHub writes or subagents.

Inputs: plan `…/2026-12-12-agent-first-plan-3-panel.md` (all tasks, Global Constraints, Review
Focus 1–7, owner decisions 2026-12-13 incl. A+ preview and "a goal delivers only through
acceptance; goal work never leaves through a ticket"), panel design
`…/work-items-panel-design/2026-12-12-work-items-panel-design.md` (§4–§8), agent-first design
`…/2026-12-11-agent-first-work-items-design.md` (§3, §5, §8), task reports `…/evidence/p3-*-report.md`,
the enablement checklist (must have no unchecked item), and the controller ledger excerpt.

Seats (separate sessions, Sol medium): **Boundary** — the floor end to end (assistant cannot
weaken / choose / close / deliver without measured passes or an exact-tree human waiver;
signed-out and CLI writes refused; generic and MCP holds; Task 11 readiness; goal work only
through acceptance). **Integration** — the panel as a whole (one shell, one human entry per
action, stale pages refused, recovery reachable, no dead ends, plain text EN/ZH, keyboard
§8 6–8), and simplicity (duplicate mechanisms, stored state that could be derived). Plus the
**L3 extra review** of Task 11 (enablement) in its own session.

Output per seat: Blocking / Checklist / Simpler with `path:line` at the head, then exactly one
line `FINAL P3 <seat>: ready for Plan 4` or `FINAL P3 <seat>: blocking P1/P2 remain — <list>`.

## Notes for the Task 11 L3 review (from the controller)
- Writer admission is a scope token carried by `Git` handles (enablement-pre fix 2, `2148ffd8`):
  stale token → refuse on any thread; token-less handle → treated as a non-window writer
  (allowed, for held generic commands). Check that no window write path opens a fresh `Git`
  (without the token) on another thread, and that held generic commands stay held.
- The conflicting integration's scratch merge may leave unreachable objects in the shared store
  before the checkpoint check (ruled acceptable: no refs, no checkpoint, no review).


## Filled 2026-12-14

- Range: `git diff aa37afbc 0ab928fe` — 150 commits, 103 files (+13,971 / −1,290 without the
  bundle). Merges: `6b3d7de9`, `7078102a` (the enablement-preconditions line,
  `feat/work-items-p3-enablement-pre` up to `f4e9b9b9`).
- Task reports: `…/evidence/p3-{1..11}-report.md`, `p3-11pre-report.md`, `p3-198-report.md`;
  ledger excerpt: `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/review-followups.md`
  (entries from "Plan 3" onward). Issues for accepted P3s: #197, #198, #200, #202, #203.
- Controller-verified at `0ab928fe` / `15c6d495`: whole host 955 + exactly the three long-known
  failures; project both modes; strict clippy both modes; plain app + CLI and wasm `cargo check`
  without test-support; MCP; UI suites; all ten browser fixtures EN/ZH ×3; bundle `--check`;
  attribution; inventory (0 stale). Enablement checklist: 0 unchecked.
- **Task 11 had three fix rounds** after its task review and L3 review (fix 1 `b9707f0e`, fix 2
  `cc30bf55`, fix 3 `0ab928fe`: one revocable admission pinned once per turn and attached to each
  request; readiness = the human handler's own `goal_ready` + bound session, Tickets page loaded
  and activated in the current generation (may be hidden behind the Assistant page); immediate
  revoke on close, new generation on reopen; Assistant Save checks pin + turn before the disk write
  and in adoption; checked-out delivery checks before install and then completes; journal-aware
  read-back; handoff waits for readiness (8 s, plain Retry from Tickets) and starts one successor
  turn after the copy opens). **The boundary seat's review is also the closing check of fix 3** —
  report anything still open from the Task 11 L3 / task reviews.
- Controller rulings to check against (not to re-litigate unless they break the floor): humans
  deliver a goal only through acceptance; the Assistant only through its admitted evidence writer
  (design §3.2); a goal's work never leaves through a ticket (write-set rule + no new work on a goal
  copy, decided by the checked-out branch); parent links fixed at creation; the Assistant records
  only on the bound goal's own copy and reaches it with `start_contribution`; a design-tab switch
  ends the turn.
