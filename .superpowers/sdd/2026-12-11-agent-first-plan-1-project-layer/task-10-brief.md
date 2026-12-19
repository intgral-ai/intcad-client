### Task 10: Commands

**Files:** Modify `desktop/crates/project/src/command/work_items.rs` and the `Host` type it reads; tests beside existing command tests and `desktop/apps/solidcraft-cli` tests if present.

**Interfaces — Produces:** `Host` gains `pub agent: Option<String>`; `fn actor(host: &Host) -> Result<Actor>` (agent when `host.agent` is set, else human; both need `host.account`). New commands, all `doc_only`, none taking an `actor` parameter: `work_item.confirm_requirement {id, seen}`, `work_item.link_requirement {goal, requirement, seen}`, `work_item.open_decision {title, description?, resolves[], alternatives[]}`, `work_item.choose_decision {id, seen, alternative, reason, waive?}`, `work_item.set_delivery_target {goal, seen, target}`, `work_item.gate {goal, candidate?}` (read), `work_item.close_goal {goal, seen}`, `work_item.deliver_goal {goal, review, expectedTarget}`. Existing `create`/`edit` route through `create_as`/`edit_as`; `create` and `edit` reject unknown parameters; `create` builds typed members only from named parameters (`requirement: {constraint, source}`, `decision: {alternatives}`, `goal: {deliveryTarget}`) and no longer accepts a raw `extra`. `comment`, `check`, `deliver` ignore a caller-supplied `actor` and use the host's (keep the parameter accepted-but-ignored for the CLI's compatibility, and say so in the spec text). `work_item.commit` refuses paths under `.intcad/work-items/` for an agent actor: "Work Items records change only through Work Items commands". The MCP hold list in `desktop/crates/mcp/src/document_guard.rs` gains every new write id (the hold stays closed until Plan 2).

- [ ] Step 1 — failing tests: `the_actor_comes_from_the_host_not_the_parameters`, `create_rejects_a_raw_extra`, `an_agent_host_cannot_confirm_or_choose`, `gate_is_a_read`, `an_agent_cannot_commit_work_item_records_directly`, and in `desktop/crates/mcp/tests/ticket_write_hold.rs` `the_new_work_item_writes_are_held`.
- [ ] Steps 2–5; then the full check list below; commit "Expose the agent-first Work Items commands".

## Final checks (after Task 10, at the last commit)

`cargo test -p intcad-project`; `cargo test -p solidcraft --bin intcad -- tickets_ new_project_ record_ contribution_ requirement_ prefs_ delivery_ goal_`; `cargo test -p solidcraft-mcp` (the MCP package name as in the code map §6.3); `cargo clippy -p intcad-project --tests -- -D warnings`; `cargo check -p solidcraft -p solidcraft-cli`; wasm check; full `cargo test -p solidcraft` (only the 3 known failures); `git diff --check db460fd..HEAD`. Logs `p1-final-*.log`, first line the commit SHA.

## Not in this plan

MCP tools and the window bridge, agent saves through `save_job`, the app's file-tool refusal of `.intcad/`, every page and locale change, real-window acceptance, the documentation text. Volume and envelope stay limited to single-primitive designs (#160).
