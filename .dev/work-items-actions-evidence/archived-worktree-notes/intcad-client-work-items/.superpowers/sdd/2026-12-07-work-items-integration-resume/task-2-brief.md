## Task 2: Hand the same session back to the command caller

**Files:** `desktop/crates/project/src/command/work_items.rs`, `desktop/crates/project/tests/work_items_commands.rs`.

**Interfaces:** A conflict reply includes `integrationId`. A new call accepts `source` and `target`; a resumed call supplies `integrationId` instead of source/target, plus `resolutions`. Explicit cancel is a local `doc_only()` command accepting the session ID. The existing frozen review and delivery fields remain unchanged.

- [ ] Add `integration_command_resumes_only_the_named_checkpoint`: create two conflicts, resolve one in a later invocation, assert the same ID and one unresolved path, then complete without changing either contributor branch. Include command-level tests for a moved ref and a request that supplies both ID and replacement refs.
- [ ] Run the command test and confirm failure before implementing the contract.
- [ ] Return a checkpoint ID instead of cancelling on unresolved conflicts. Reopen by validated ID before applying new choices. Keep the item association fixed once set; reject substitutions. Cancel through the ownership-checked path.
- [ ] Run `cargo test --locked -p intcad-project` and `cargo test --locked -p solidcraft-mcp --test ticket_write_hold`; require independent review. Commit and update #95.

**Out of scope for this plan:** Third-result desktop editor validation, independent writer processes for opposite branches, coordinated checked-out target publication, final UX approval, and Linux/Windows real-window acceptance.
