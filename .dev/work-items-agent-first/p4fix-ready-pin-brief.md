# Fix batch (L3, P1) — a refresh must not revoke the Assistant's turn; no unusable ticket tools on the packaged lane

ONE test-first batch (two items). No earlier context. No subagents, no push, no CI, no GUI/e2e, no other checkouts.
L3: keep every call-time admission check; change as little as possible.

## Where
- Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-ready-pin`, branch `fix/work-items-ready-pin`, base `develop`
  `95ec4065` (clean). Read the repo `AGENTS.md` (root, `desktop/`).
- Rust tests from `desktop/` with `direnv exec . build-env cargo test -p <package> <filter>` (no `CARGO_TARGET_DIR`, no native
  `--target`); also `direnv exec . build-env cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown`. Before returning
  run `python3 -B tests/test_product_attribution.py` at the worktree root; update `desktop/SOURCES.tsv` rows for listed files you
  change. Never hand-edit `dist/`.
- **Logs:** first line full SHA, `--- dirty: 0`, output, **last line exactly `EXIT=<n>`**; RED on the `test:` commit (run every new
  test by name), GREEN on the `fix:` commit (new tests + `goal_tests` + `work_items_record_tests` + `window_work` + the wasm check),
  both from a clean tree: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-readypin-{red,green}-<short sha>.log`.
  Never amend a commit a log names.

## Real-window finding (installed rehearsal from `95ec4065`, Windows, 2026-12-15)
After **Open Assistant** on a goal, the Assistant's first turn ran with the hand-off preset, but its calls failed:
"Not allowed for the agent: `ticket.list` is not a command" (generic ticket tool) and, for the Work Items call, "This Work
Items action is not available in this window." Meanwhile the goal page flipped to "Read-only" / "The latest progress could
not be verified." for a while and later recovered. The Assistant concluded nothing had been handed to it.

## Cause (read-only trace; verify with a failing test first)
1. **Readiness id churn.** `desktop/crates/ui-egui/src/tickets.rs` ≈515–540 `refresh_readiness` mints a **new** admission id
   (`NEXT_ADMISSION`) every time `readiness_key` goes `None → Some`, even when the key returns to exactly the same value.
   `readiness_key` (≈483–504) is `None` whenever `work_items_inbox.goal_controls_ready(...)` is false — which happens during every
   inbox re-read (`snapshot.loaded`/`refreshing`, `work_items_inbox.rs` ≈288–301, 428–430, 508–529) and while the account writer is
   briefly absent (`account/mod.rs` ≈642–665). The turn pins the id at its start (`agent_chat/mod.rs` ≈2859–2868,
   `tickets.rs` ≈613–618); the bridge then refuses **every** later call (`agent_chat/host_bridge.rs` ≈437–444,
   `ready != expected`) and dispatch does the same (`work_items_session/dispatch.rs` ≈567–587). Any inbox refresh after the turn
   starts — including the one caused by the Assistant's own first write — kills the rest of the turn. Tests missed it because
   `settle_ready_window` (`goal_tests.rs` ≈3333–3337) loads once and the packaged tests never re-scan after the first prompt.
2. **Unusable generic ticket tools.** `acp.rs` ≈338–340 offers every `solidcraft_mcp` ticket tool when Tickets is on, and
   `acp_client.rs` ≈636–650 starts the packaged catalog from that list; on the packaged lane `ticket_*` callbacks go to
   `gate::request` and are always refused (`agent_chat/gate.rs` ≈125–127, 167–170). The agent tries them first.

## Do (smallest change)
1. Keep the admission id **stable across a transient `None`** when the key comes back **identical** (same activation, goal page
   generation, account epoch, session, goal): remember the last key and its id; reuse the id only for an identical key, mint a new
   one for any different key, and keep publishing `0` while the key is `None` (calls during that moment still refuse plainly and
   write nothing). Do not loosen any other check. If you find that a refresh also changes `goal_page` (page reload) in the real
   flow, report it and stop instead of widening the key.
2. On the packaged lane, when the session is offered the Work Items tools, **do not offer the generic `ticket_*` tools** (filter
   the `acp::ticket_tool` names out of `cadBridge.tools` for that session). Other lanes unchanged.

Tests first, through the existing packaged-ACP goal harness in `desktop/apps/solidcraft/src/assistant_web/goal_tests.rs`:
(a) hand-off → first prompt → a mapped `work_item_*` **write** that triggers an inbox re-read → after the re-read settles, a
second mapped call in the **same turn** is admitted (fails today); (b) a call made **while** the inbox is re-reading is refused with
the plain words and writes nothing; (c) a key change (account switch, rebind, page reload) still revokes the turn (still refused);
(d) a packaged session offered the Work Items tools lists no `ticket_*` tools; one without them keeps today's list.

## Floor
External MCP/agents get no Work Items tools; generic record writes stay held; signed out nothing is written; writes only on the
bound goal's copy; no raw ids/paths/errors in normal text.

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:`.
