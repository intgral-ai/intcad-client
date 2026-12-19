# Ready-pin batch 2 — find the real cause first, then fix (same worktree/branch)

Same rules as `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-ready-pin-brief.md` (re-read it: worktree
`/home/hyjing/Code/intgral/.worktrees/client-154-ready-pin`, branch `fix/work-items-ready-pin`, now at `839bb8a7`, pushed
as PR #266 — **never amend or rewrite; add commits**; logs first line SHA, `--- dirty: 0`, last line `EXIT=<n>`; RED runs
every new test by name on a clean commit; no push, CI, GUI, VMs, other checkouts or subagents). Use the systematic
debugging approach: evidence → root cause → failing test that reproduces the *observed* sequence → minimal fix.

## Both reviews of 839bb8a7 requested changes
- **Task review:** the cause is unproven. `tickets/work_items_inbox.rs:413–430,650–665`: a routine scan marks only the
  **WebView copy** of the snapshot unloaded and does not clear the live flag admission reads (≈290), so an inbox re-read
  may not produce the `None` your patch handles. The main test forces `loaded = false` and pins admission by hand; each
  callback installs a fresh test turn (`agent_chat/mod.rs:3383,3685`). Needed: hand-off → first prompt → (write) →
  natural re-read → second callback **in the same ACP turn**, extending the real packaged hand-off test
  (`goal_tests.rs` ≈9590). Checklist: the packaged prompt still names the filtered tools (`tickets.rs:2137–2138,2247`).
  Simpler: one cached (key, id) pair, use the published atomic for live readiness.
- **L3 review, Blocking:** `agent_chat/acp_client.rs:674–709,791–796` — a packaged Work Items write that arrives while
  readiness is 0 can queue behind a call awaiting approval; if the inbox recovers before that approval is answered, the
  queued write sees the restored id and runs, bypassing the arrival-time refusal. Simpler: check live readiness and
  account pins **before queueing** a mapped callback (keep dispatch and write-time checks). L3 confirmed the `retain`
  is exact and revocation paths are right.

## New real-window evidence (Windows, R4 = develop 95ec4065, which does not contain your commits)
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/95ec4065cdbfca23d41259d4b9c2a8ed9ffadd82/windows/`:
`r2v2-a01.md` section "Retry without typing" and `r2v2-project-after/` (project tarball taken afterwards — extract with
`tar --no-same-permissions -xzf … -C <scratch dir>`, then `chmod -R u+rwX`; it is a plain Git repo: `main` baseline, goal
G01 + requirements R01/R02 on `task/*` refs, no ticket, no contribution, no round; plus 11 screenshots in `shots/`).
Sequence on a fresh goal, empty chat, after **Open Assistant** once at t=0:
- +2 s "Stopped", Open Assistant dimmed; +6 s dark again;
- **+12 s to ≥ +24 s the goal page shows "Read-only" and `ui.work_items_goal_problem` "The latest progress could not be
  verified."** — in `desktop/packages/assistant-web/src/tickets/WorkItemsView.tsx` that is `goalReadOnly && !flowGoal`
  (≈211, ≈955): the inbox is present but has **no flow row for this goal**;
- the Assistant's **first** Work Items call (before any write of its own) was refused "This Work Items action is not
  available in this window." and its generic `ticket.list` refused "is not a command";
- +62 s the goal said **"Ready for your review"** (nothing was done) and Review delivery was grey "The review cannot open
  right now…".
So the window was unready for tens of seconds right after the hand-off, not for one frame after an own write.

## Do
1. **Root cause (read-only first).** Trace on 95ec4065-equivalent code what happens between Open Assistant and the
   first turn for this exact project state: which step drops the goal's flow row from the snapshot (or never builds it),
   why it stays missing ≥ 12 s, whether `readiness_key` is `None` throughout (which input), what brings the row back,
   and why the goal then reads "Ready for your review". Use the extracted repo with the project crate's real scan if a
   test helper allows it. Write the finding (≤ 15 lines, file:line) to
   `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-readypin2-rootcause.md` **before** coding.
2. **Tests first** (RED on a clean commit): the observed sequence end to end in the native harness — hand-off on a fresh
   goal → first packaged callback in the same turn is admitted (not refused) → a later callback after a natural re-read
   in the same turn is admitted; the goal page never reports read-only/unverifiable progress for a healthy goal; the
   goal does not read "Ready for your review" when nothing was done (if your root cause shows this is a separate defect,
   say so and leave it for an issue instead); plus the L3 queued-callback case (a mapped write arriving while unready is
   refused before queueing, with nothing written or billed).
3. **Fix** the root cause minimally; keep or simplify the (key, id) memo only if the evidence still needs it (say which);
   add the pre-queue readiness/account check; stop the packaged prompt naming tools the session was not offered. GREEN
   with the same suites as before (new tests, `goal_tests`, `work_items_record_tests`, `window_work`, wasm check,
   attribution).

## Return (≤ 12 lines)
Root cause in two sentences with file:line; commits; RED/GREEN log paths with last lines; what changed (file:line);
anything left for an issue; `Simpler alternatives:`.
