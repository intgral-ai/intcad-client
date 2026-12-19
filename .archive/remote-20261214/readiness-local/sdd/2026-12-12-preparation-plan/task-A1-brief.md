### Task A1: Account recovery on `0c62231`

- [ ] In `apps/solidcraft/src/account.rs`, test `current_view(&AccountStartup) -> AccountView` with configured but inaccessible storage, absent configuration, and cleanup pending. Assert distinct presentation and no new authority. Run `cargo test --locked -p solidcraft --bin intcad -- account` to reproduce.
- [ ] Trace `restart_waiting` and existing timeout and retired-reply tests. Require a stuck recovery reproduction before changing that path. Assert a late result cannot replace the next login. Keep the Windows upgrade case blocked without an approved staging pair.
- [ ] Carry the observed storage reason through `crates/ui-egui/src/account/mod.rs` into `account/panel.rs` and the locale catalogs. Verify actual wording with `crates/ui-egui/tests/account_entry.rs`, rerun host tests, and commit the reproduced fix.

