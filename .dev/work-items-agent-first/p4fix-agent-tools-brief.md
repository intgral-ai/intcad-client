# Fix batch (L3) — the built-in Assistant never gets the Work Items tools in a real window (P1)

ONE small, test-first batch (two items) in IntCAD's in-app Assistant route (Rust). No earlier context. No subagents, no
push, no CI, no GUI/e2e, no other checkouts. **This is L3 code (agent route / admission): change as little as possible
and keep every call-time admission check.**

## Where
- Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-agent-tools`, branch `fix/work-items-agent-tools`, base
  `develop` `af51f0dbac020d84b859613f4807af64eabcee07` (clean). Read the repo `AGENTS.md` (root, `desktop/`).
- Rust tests from `desktop/` with `direnv exec . build-env cargo test -p <package> <filter>` (no `CARGO_TARGET_DIR`, no
  native `--target`). Before returning run `python3 -B tests/test_product_attribution.py` at the worktree root (must
  pass); update `desktop/SOURCES.tsv` for listed files you change.
- Design background (read only what you need): `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-3-panel.md`
  (Task 11: in-app route, readiness, binding), runtime evidence
  `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4diag-agent-tools.md`.

## Facts (real windows, installed 0.1.4 from `develop` `9d647860`, signed in)
- The person opens the Assistant / presses **New chat** (this creates the agent session at once,
  `desktop/crates/ui-egui/src/agent_chat/mod.rs` ≈2584–2588), then Tickets › New goal → **Hand to the assistant**. The
  hand-off binds the goal (`work_items_session::bind`) and starts a turn in **that** session; it never starts a new one
  (`start_goal_handoff` ≈2257–2277, `poll_goal_handoff` ≈2331–2366).
- The `work_item.*` tools are offered only by the host bridge's `tools/list`, and only when the window is ready for the
  bound goal (`work_ready == work_expected`), the account epoch matches and `provenance.is_some()`
  (`desktop/crates/ui-egui/src/agent_chat/host_bridge.rs` ≈375–386). MCP `initialize` advertises `listChanged:false`
  (`desktop/crates/mcp/src/server.rs` ≈283–291), so the agent lists tools **once per session**. Result (read from the
  agent's own store): the goal's chat had 53 tools and **no `work_item.*`**; the agent fell back to generic tools and
  edited the delivery design directly.
- On Windows the first turn of the hand-off waited the fixed **8 s** for readiness and then gave up ("The goal could not
  be opened for the assistant. Retry from Tickets."); reading the goal there takes longer.
- Every `work_item.*` call is admitted at call time anyway: active binding, readiness id/pin, account, document pin,
  writer checks (`desktop/crates/ui-egui/src/work_items_session/dispatch.rs` ≈583–588, 624–650, 709–740).

## Do (smallest change)
1. **Tool catalog.** Offer the `work_item.*` catalog in `tools/list` whenever the bridge has `provenance` (the packaged
   built-in agent with host authority), regardless of readiness at that instant; keep every call-time admission check,
   and make a call made while no goal is bound / the window is not ready return the existing plain refusal (no raw
   text). External agents and sessions without provenance still get no `work_item.*` (S1, #194). If you find a reason this
   is unsafe, stop and report instead of changing it — the alternative is to start a fresh agent session right after
   readiness in the hand-off.
2. **Hand-off wait.** Raise the first-turn readiness wait from 8 s to 60 s (the turn still starts the moment readiness is
   true; the continuation wait stays as it is), and keep the existing plain notice when it expires.

Tests first (`test:` commit): (a) a session created **before** `bind` lists `work_item.*` in `tools/list` when the bridge has
provenance; (b) a `work_item.*` call before binding/readiness is refused with the plain refusal and writes nothing; (c) after
binding + readiness the same session's call is admitted; (d) a bridge without provenance lists no `work_item.*`;
(e) the hand-off first turn still starts when readiness arrives after 8 s but before 60 s. Use the real host-bridge
`tools/list` path — not `fixture_ready` shortcuts for the listing itself. RED log →
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-agenttools-red-<short sha>.log` (first line full SHA,
last line `EXIT=<n>`). Then the `fix:` commit; GREEN on the committed SHA from a clean tree, including the existing
`window_work`, `work_items_record_tests` tool-matrix and goal hand-off tests →
`…/p4fix-agenttools-green-<short sha>.log`. Never amend a commit a log names.

## Floor
External MCP / external agents stay held; generic record writes stay held; signed out nothing is written; the Assistant
never weakens requirements, chooses for the person, or closes/delivers without app-measured passes or a person's waiver.

## Return (≤ 12 lines)
Commits; RED/GREEN with log paths; what changed (file:line); why it is safe; `Simpler alternatives:`.
