### Task 1: Pin the command contract before exposing it

**Files:** Modify `crates/project/src/command/work_items.rs`, `crates/project/src/work_items/{gate,kinds,store,panel_goal,deliver,check,integrate}.rs`. Test `crates/project/tests/{work_items_commands,work_items_closure,work_items_gate}.rs`.

**Interfaces:** Consume `work_item.open_decision`, `choose_decision`, `gate`, `close_goal {goal, review}`, `deliver_goal {goal, review, expectedTarget}`. Produce `GateReport::blocking_reasons(&self) -> Vec<String>` and a command report with named requirements, separate `notes`, `blockers`, `current` and `satisfied`. `Verified` describes record integrity, not a new measurement.

- [ ] Add `window_contract_waiver_round_trip` using the existing command fixture, not direct store calls. Assert `assert!(!before["satisfied"].as_bool().unwrap());` then open with `alternatives[].review`, choose as a person, close and deliver. Repeat with a changed target: `assert_eq!(stale["current"], false);` and refuse delivery. Verify no-requirement human closure has an informational note, not a blocker on the completed record.
- [ ] Run `t -p intcad-project --features test-support window_contract` and capture the missing distinction.
- [ ] Use the current review pins and typed verdicts. Align malformed-decision reporting with the gate. For agent proposals require the reviewed alternative for waivers; preserve historical raw alternatives for reading. Test old-schema handling of `review` and retain v1 only with explicit refusal by incompatible readers.
- [ ] Before the corresponding fixes, commit and run `window_contract_provenance` for incomplete local measurement inputs, moved task during delivery, duplicate top-level kind/links, replayed event attribution and protected project metadata including non-regular entries. Preserve valid task integration. Report original proposer identity and never credit a duplicate event to its caller.
- [ ] Rerun the filter and `t -p intcad-project --features test-support`; expect zero failures.
- [ ] Commit `fix: make window evidence and actor reports authoritative`.

