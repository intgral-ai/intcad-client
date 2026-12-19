### Task B1: Scratch ownership on `76ad7a9`

- [ ] In `crates/project/src/work_items/test_support.rs`, capture repository paths and check `assert!(!path.exists())` after scope exit and `catch_unwind`. Run `cargo test --locked -p intcad-project --lib work_items` against an empty private temporary root. Confirm the leak.
- [ ] Return an owning guard from `scratch_repo()` instead of calling `Temp::keep`. Retain guards at all callers including fixture structs. Check integration helpers under `crates/project/tests/`. Ensure handles close before removal.
- [ ] Rerun focused tests, then `cargo test --locked -p intcad-project`. Compare the private temp root before and after. Commit only test and inventory changes.

