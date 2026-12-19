# Fix batch 4 (L3) — pin the document when a Work Items call arrives; recheck live readiness at approval

ONE test-first batch (two items + two tiny ones). No earlier context. No subagents, no push, no CI, no GUI/e2e, no other
checkouts. L3: change as little as possible, keep every existing check.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-agent-tools`, branch `fix/work-items-agent-tools`, head
`cb50b9b0` (batch 3: session-bound allowlist, fresh session at hand-off, plain titles; the tree must be clean). Your RED
log must run **every** new test you add (by name), not a subset. Rules as in
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-agent-tools-brief.md` ("Where"); background in
`…/p4fix-agent-tools-fix2-brief.md` and `…/p4fix-agent-tools-fix3-brief.md`. **Logs:** first line the full commit SHA, then
`--- dirty: 0`, the test output, and the **last line `EXIT=<n>`**; RED on the `test:` commit, GREEN on the `fix:` commit,
both from a clean tree: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-agenttools4-{red,green}-<short sha>.log`.
Never amend a commit a log names.

## Findings (independent L3 review of `a78f37db`)
1. **Document pin starts too late (Blocking).** A Work Items call must be judged against the design revision the agent saw
   when it made the call. On the packaged lane, callbacks waiting behind another ACP call take the revision **at dequeue,
   not arrival**, and packaged **reads** discard the supplied stamp (`agent_chat/acp_client.rs` ≈643–666, 727–733;
   `agent_chat/mod.rs` ≈3689–3692). The inherited Mastra lane still sets `acp_document: None` (`agent_chat/host_bridge.rs`
   ≈266–274, 637–649), so a person's edit between forwarding and window capture is accepted as the new baseline
   (`work_items_session/dispatch.rs` ≈558–571, 662–665). Effect: a person's concurrent edit could be recorded as part of the
   Assistant's work.
   **Do:** stamp the document revision when the callback **arrives** (packaged) / when the bridge forwards it (inherited
   lane), carry it unchanged to window capture for reads and writes, and refuse with the existing `WORK_CHANGED` plain words
   (nothing written, no billing) when it no longer matches. If the inherited lane has no stamp source at forwarding, take the
   turn's stamp; if neither exists, report instead of guessing.
2. **Approval uses a cached readiness id (Blocking per review).** If a person's inbox response clears `loaded` and an
   already-held non-save write is approved before readiness refreshes, `Pending::check` accepts the cached id and can queue a
   durable billing intent before live readiness is checked (`tickets/work_items_inbox.rs` ≈1094–1098; `agent_chat/mod.rs`
   ≈2999–3011, 3037–3041; `work_items_session/dispatch.rs` ≈558–571, 683–693, 769–782; `control.rs` ≈1560–1572).
   **Do:** recompute live readiness (`tickets::refresh_readiness` / `readiness_key`) in the approval path before
   `Pending::check` admits, so a stale id refuses with the plain words and no billing intent is written.
3. Tiny: the hand-off timeout test (`goal_tests.rs` ≈2790–2813) must also prove the first turn **gives up after 60 s** (plain
   notice, no turn); restore the unrelated line break in `apply_human` (`tickets/work_items_inbox.rs` ≈1020).

Tests first: (a) packaged write queued behind another ACP call, person edits the design after arrival → `WORK_CHANGED`,
nothing written, no billing intent; (b) the same for a packaged read (refused or answered against the arrival revision —
state which and why); (c) inherited lane: edit between forwarding and capture → `WORK_CHANGED`; (d) approval after the inbox
clears `loaded` → plain refusal, no billing intent/operation record; (e) 60 s give-up.

## Floor
External MCP/agents get no Work Items tools; generic record writes stay held; signed out nothing is written; Assistant writes
land only on the bound goal's copy; close/deliver need app-measured passes or a person's exact-tree waiver; no Git terms,
ids, paths or raw errors in normal text.

## Return (≤ 12 lines)
Commits; RED/GREEN log paths with their last lines; what changed (file:line); `Simpler alternatives:`.
