# Fix: let a real model finish a goal on the packaged Assistant lane (instructions + three small defects)

You implement ONE test-first batch in a desktop CAD app (IntCAD: Rust/egui host, React WebView panel, a packaged built-in
Assistant on an ACP lane). You have no earlier context. English in code, comments, commits. No push, PR, CI, GUI/e2e,
VMs, other checkouts or subagents. Read the repository `AGENTS.md` first.

## Where and rules
- Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-assistant-chain`, branch
  `fix/work-items-assistant-measured-chain`, from Client `develop` `a79f3725` (clean). Only this worktree.
- Test first: commit the tests (RED on a clean commit, every new test run by name), then the fix (GREEN). Logs
  `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/r5fix-chain-{red,green}-<short sha>.log`: first line the
  full SHA, second `--- dirty: 0`, each sub-step `--- <name> EXIT=<n>`, last line exactly `EXIT=<n>`. Never amend a logged
  commit. GREEN contains: new tests, `goal_tests`, `work_items_record_tests`, `window_work` (from `desktop/`:
  `direnv exec . build-env cargo test -p solidcraft <filter>`), the mcp crate's tests if you touch it
  (`cargo test -p <its package>`), `cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown`, attribution
  (`python3 -B tests/test_product_attribution.py` from the repo root), `git diff --check origin/develop...HEAD`.
- New or changed user-visible strings: `desktop/assets/locales/pending/*.json` (en + zh) and `desktop/SOURCES.tsv` rows for
  changed listed files. Never hand-edit `desktop/packages/assistant-web/dist/`.
- Floors (never weaken): the Assistant cannot accept, decide, confirm requirements or deliver as a person; nothing is
  closed or delivered without app-measured passes; no Git terms, ids, paths or raw errors in **normal UI text the person
  reads** (model-only context may name tools); the generic write hold, the external MCP hold and every admission check
  stay as they are.

## Diagnosis (read it fully; file:line evidence at a79f3725)
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/r5diag-cadtools.md`. In short: in the installed app the
packaged Assistant's `measure`, `inspect_design` and any `execute`/`batch` carrying `expect` are refused (controlled reads
are routed to a copy path that refuses non-free entries; the "Task 9" sub-step guard) — pre-existing, and **not to be
changed in this batch**. Editing by parameters works, and the app-measured path exists: `work_item_save` →
`work_item_integrate` (+ `work_item_integrate_publish`) for the ticket, then for the goal → `work_item_gate` measures
volume and envelope for confirmed requirements. But the model is told to use the refused tools and is never told this
chain, so a real model stalls.

## Do
1. **Model-only instructions for a Work Items turn on the packaged lane.** When the session is offered the Work Items
   catalog and bound to a goal (the model-only bound-goal state added by #266 — `tickets.rs` `bound_work_items_goal`, and
   the packaged session's system note in `agent_chat/acp.rs` ≈267–275 / `acp_client.rs`), tell the model, in model-only
   context (never in the person's visible bubble): (a) here `measure`, `inspect_design` and `expect` are not available —
   do not call them or retry them; (b) read sizes from parameters (`parameters.list`) and change geometry with
   `set_parameter` / `parameters.change` / timeline edits **in its own contribution copy**; (c) the app measures for it:
   after editing, `work_item_save`, then integrate the ticket (and publish), then integrate for the goal, then
   `work_item_gate` returns the app-measured values per requirement; iterate until the gate passes; (d) it cannot confirm
   requirements, accept or deliver — when the gate passes it tells the person the goal is ready for review. Use the exact
   offered tool spellings of the packaged lane (`work_item_*`, `intcad-app_*` as that session lists them). Sessions not
   offered the catalog keep today's text. Keep it short.
2. **`control.running` / `control.pending`** are free helper reads the tools layer uses, but the chat gate refuses them
   (`agent_chat/gate.rs:37` `METHODS`, refusal at ≈205–207; `control.rs:233–234` allows the helper). Admit these two free
   helpers for the built-in Assistant (no billing, no write).
3. **Windows scratch path.** `agent_chat/gate.rs` `is_scratch` (≈279–293) compares a plain `C:\…` path with canonicalized
   `\\?\C:\…` roots (`host_bridge.rs` ≈244–246), so the Assistant's own screenshot into its scratch folder asks for
   approval. Compare without the verbatim prefix (both sides normalised) so the scratch folder is recognised on Windows;
   nothing outside the scratch roots may become auto-allowed. And an approval card's **visible** text must not be a raw
   `method: path` — show a plain sentence (existing strings if one fits, e.g. the generic "Allow the agent to do this?"
   wording with the file name only), with the full method and path only in the card's expandable details.
4. **Plain titles in the auto-allowed notice.** `agent_chat/mod.rs` `plain_permission_title` (≈3172–3177, notice at
   ≈3217–3219) maps only Work Items titles, so the person reads "Auto-allowed: intcad-app_set_parameter (…)". Use the same
   plain tool titles the tool cards already show (e.g. "Intcad app set parameter" — find where cards get them) for every
   Intcad-owned tool in permission and auto-allowed notices.
Tests first: (1) the packaged `session/new` / first `session/prompt` payload of a goal-bound session carries the chain
and the "not available" note, and a session without the catalog does not; the person's visible hand-off bubble has no
tool names; (2) `control.running` from the built-in Assistant is admitted without billing and a non-helper method is
still refused; (3) a scratch path under a verbatim-prefixed root is recognised, a path outside is not (unit test with
Windows-style strings on any OS), and the approval card's visible text has no path separator/method id; (4) the
auto-allowed notice for `intcad-app_set_parameter` shows the plain title.

## Return (≤ 12 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); the exact model-only text you added; `Simpler
alternatives:`.
