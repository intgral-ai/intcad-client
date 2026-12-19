# Fix batch 5 (L3) — hand-off lifecycle: no lost message, no stranded goal; WebAssembly build

ONE small, test-first batch (two items + one trivial). No earlier context. No subagents, no push, no CI, no GUI/e2e, no
other checkouts. L3: change as little as possible; prefer the simplest rule that removes the race.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-agent-tools`, branch `fix/work-items-agent-tools`, head
`d305a72f` (clean). Rules as in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-agent-tools-brief.md`
("Where": build-env cargo from `desktop/`, attribution test, SOURCES rows); background in `…/p4fix-agent-tools-fix3-brief.md`
(the hand-off now starts a fresh session when the current one was not offered the Work Items tools; the first turn waits up
to 60 s for readiness). **Logs:** first line full SHA, `--- dirty: 0`, output, **last line exactly `EXIT=<n>`**; the RED
log must run every new test by name; RED on the `test:` commit, GREEN on the `fix:` commit, both from a clean tree:
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-agenttools5-{red,green}-<short sha>.log`. Never amend a
commit a log names.

## Findings (independent L3 review of `a78f37db..d305a72f`)
1. **A message typed during the hand-off wait is lost to the agent (P2).** While the hand-off waits for Tickets readiness,
   the composer still accepts a message in the old session; once that turn ends, the hand-off can replace the session
   without re-checking the transcript. The person's message stays visible but the new agent session never receives it
   (`desktop/crates/ui-egui/src/agent_chat/mod.rs` ≈2250–2255, 2354–2382, 2488–2508; `agent_chat/web.rs` ≈820–837).
   **Do (simplest):** while a goal hand-off is pending, the chat does not send the person's messages (the composer shows the
   existing "Preparing the goal and Assistant conversation…" state / refuses with existing plain words; the typed text is
   kept in the box, not discarded). Also re-check that the conversation is still empty right before replacing a session;
   if it is not, stop the hand-off with the existing plain notice and release it (item 2).
2. **Cancel can strand a bound goal (P2, dead end).** Signing out (or an account change) while the replacement session is
   opening clears the pending hand-off without ending its binding; the timeout can no longer release it, and retry from
   Tickets requires no active binding (`desktop/crates/ui-egui/src/lib.rs` ≈1216–1228, 1250–1255; `agent_chat/mod.rs`
   ≈2250–2255, 2334–2344, 2928–2936; `desktop/crates/ui-egui/src/work_items_session.rs` ≈306–309, 634–640).
   **Do:** every path that clears a pending hand-off before its first turn started (sign-out, account change, timeout,
   item 1's stop, connection failure) releases the binding through the **same** function the timeout uses, so Tickets offers
   Open Assistant again.
3. Trivial: **WebAssembly compile break** — the unconditional permission-title helper imports the native-only `dispatch`
   module (`agent_chat/mod.rs` ≈2999–3004; `work_items_session.rs` ≈20–21). Gate it like its neighbours
   (`#[cfg(not(target_arch = "wasm32"))]`, plain fallback on wasm). Verify with
   `direnv exec . build-env cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown` if that target is installed;
   if it is not, say so and show the cfg reasoning instead (do not install toolchains).

Tests first: (a) a message typed while the hand-off waits is not sent to the old session, is kept in the box, and the
hand-off either proceeds on an empty conversation or stops plainly — never a replaced session missing a visible message;
(b) sign-out while the replacement session is opening → binding released, Tickets offers Open Assistant again after sign-in;
(c) the same release on timeout still holds.

## Floor
No Git terms/ids/paths/raw errors in normal text; the Assistant never chooses for the person; signed out nothing is written;
writes only on the goal's copy.

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:` (at least one, or "none" with
a reason).
