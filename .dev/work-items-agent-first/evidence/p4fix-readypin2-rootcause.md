# Root cause — the Assistant's first Work Items call is refused (R4 95ec4065)

Native repro on this branch (test probe, live readiness, natural page hand-off on a fresh delegated goal,
no `test_ready`, no `set_host_agent`): readiness key is `Some`, the inbox row and the pinned id stay
stable (1) through the turn, and the first packaged callback still comes back
`WORK_NOT_AVAILABLE` "This Work Items action is not available in this window."

1. **Blocking: the Assistant's lease names a person, and every agent call is refused.**
   `tickets.rs:2394-2399 set_host_agent` has no production caller (tests only). `work_items_session.rs:514-535
   live_identity` reads `host.agent`; `actor_of` (`:498-510`) therefore builds `Actor::human`; and
   `work_items_session/dispatch.rs:795-798` refuses `!lease.actor().is_agent()` as `Reason::Unavailable` —
   the same sentence readiness uses. So the *first* call is refused with live readiness. Setting the agent
   in the probe (same as the fix) admits it (both callbacks billed, nothing else changed).
2. **The agent invents `G-1` because the wrong tools and words reach it.** The packaged session is still
   offered the generic `ticket_*` tools (`agent_chat/acp.rs:331-340`), whose schemas teach `G-1`
   (`mcp/src/ticket_tools.rs:61,72,150`) and whose gate always refuses (`agent_chat/gate.rs:125-127,167-170`).
   The per-message state note also names `ticket_get`/`ticket_list` (`tickets.rs:2246,2272`) — tools the
   packaged session was not offered — and nothing tells the agent the bound goal's real 32-hex id.
3. **"Ready for your review" while the turn runs is a separate web defect.** `WorkItemsGoalFlow.tsx:82-83`
   checks `canOpenAcceptance` before the bound-session/working branch (`:86-90`), so a goal with confirmed
   requirements says review-ready while `goal.session` is working. Proposed issue, not fixed here.
4. **Readiness churn is not the healthy-flow cause.** `work_items_inbox.rs:413-430` unloads only the page's
   copy, so a routine scan keeps the live flag the key reads; the 839bb8a7 (key,id) memo stays as a guard for
   a real `read_failed` scan or page-owner change (both still publish 0 for a frame).
5. **L3 bypass confirmed by inspection:** `acp_client.rs:693-707` queues any offered mapped callback without
   checking the turn's live readiness/account pins, so one that arrives while unready can start after a
   recovery, and `control.rs:1537` refuses a second write for one frame after a first ("already in progress";
   proposed issue for the whole single-flight gap).
6. **Fix shape after the first GREEN attempt:** the readiness cache must keep the last key as well as the
   (key,id) pair (`tickets.rs:refresh_readiness` stores only when the key changes), because storing every frame
   resurrected an id an external revocation had just cleared (`goal_tests.rs:2270-2280`). The agent name prefers
   a host-composed `host.agent` so staged windows keep their label, else the chat agent
   (`agent_chat/mod.rs work_actor_name`). The prompt's ticket-state lines no longer name `ticket_get`/`ticket_list`.
