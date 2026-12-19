# Hold closing fix (batch 3) — one cancellable hand-off attempt

Same rules as `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-handoff-hold-brief.md` and
`…/p4fix-handoff-hold-fix2-brief.md` (worktree `/home/hyjing/Code/intgral/.worktrees/client-154-handoff-hold`, branch
`fix/work-items-handoff-hold`, head `18452437`, **pushed as draft PR #268 — add commits, never amend/rewrite**; logs
`…/evidence/p4fix-hold3-{red,green}-<short sha>.log`, first line SHA, `--- dirty: 0`, last line `EXIT=<n>`; RED runs every
new test by name on a clean commit; `dist/` only via the build tool; no push, CI, GUI, VMs, other checkouts, subagents).
This is a **closing fix** after the scoped re-review: fix exactly the items below, nothing else.

## Scoped re-review of 18452437 (Request changes) — items to fix
1. `documents.rs:265` / `tickets/work_items_delegation.rs:430–447`: when the hand-off opens the goal's design in another
   tab, the hold parks with the original chat; the target tab's composer can send during connection start-up, the
   target conversation becomes non-empty and the hand-off is refused (the original bug again).
2. `agent_chat/mod.rs:2734,3093` / `work_items_delegation.rs:298,444`: New chat and Stop clear the flag but leave
   recording/opening alive — a later receipt can still auto-open, or an in-flight open can start the first turn and
   re-apply the hold, after the person stopped it.
3. `work_items_delegation.rs:413–444` / `agent_chat/mod.rs:2350–2359`: a missing design, failed load or failed bind drops
   the hand-off with no notice; if auto-open never arrives, the receipt timeout also clears silently.
4. `agent_chat/mod.rs:2345–2348,2363–2367`: the 120 s deadline can be extended; after it expires a still-live open can
   start a new hold and turn after the notice told the person to try again.
(Not in scope: the layout switch remounting the composer loses any draft — pre-existing at 95ec4065, filed separately.)

## Do (the reviewer's simpler design)
One **cancellable hand-off attempt** owned by the pipeline that records and opens (`work_items_delegation.rs` ≈94–107):
an attempt id and a **fixed deadline set at the press** (120 s, never extended). While the attempt is alive, **every
composer in the window** holds (simplest: the flag is window-wide, so the target tab is covered; ordinary chat in other
tabs waits at most until the attempt ends). The attempt ends on: first turn started; refused; Stop; New chat; sign-out /
account change; Assistant asks for sign-in; session or design load/bind failure; design missing; deadline. On every
ending: clear the hold, release the goal (Tickets offers **Open Assistant** again), and **ignore any late result**
(receipt, auto-open request, open completion, first-turn start) carrying an ended attempt id — nothing auto-opens or
starts after an ending. Endings the person did not cause themselves (failure, missing design, deadline) show the
existing plain notice (reuse existing strings; add a new one only if none fits, in the pending overlay + `SOURCES.tsv`).

Tests first (native harness, real paths, no `test_ready` shortcut where it would hide the behaviour): (a) hand-off that
opens the goal's design in another tab → the target composer holds until the first turn; (b) Stop and (c) New chat during
recording and during opening → no later auto-open, no first turn, hold cleared, goal offers Open Assistant; (d) design
missing / load fails / bind fails → plain notice, hold cleared, goal released; (e) the deadline is fixed from the press
and a late open after expiry starts nothing. RED, then GREEN with: new tests, the 11 batch-2 tests, `goal_tests`,
`work_items_record_tests`, `window_work` (run from `desktop/`: `direnv exec . build-env cargo test -p solidcraft <filter>`),
browser fixture 3×, `build.mjs --check`, wasm check, attribution — **all in the GREEN log**.

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:`.
