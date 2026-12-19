### Task D1: Entry visibility on `298e46a`

- [ ] In `apps/solidcraft/src/prefs_tickets_tests.rs` cover missing, true, false, layout reset, hidden rail, and forced-off editor. Assert `ui::scenario::handle_at("rail:item:tickets").is_some()` for a fresh visible rail. Run `cargo test --locked -p solidcraft --bin intcad -- prefs_tickets_tests` and observe the old default.
- [ ] Set `part_tickets: bool = true` in `crates/ui-egui/src/prefs.rs`, update the preference note in `assets/locales/pending/work-items-preferences.json`, and align default-sensitive fixtures. Keep `reconcile_layout` behavior. Repeat tests and commit.
- [ ] At `298e46a` the Layout control is **Show Tickets in the right rail** (zh 在右侧栏显示工单) with the note "Off by default." / 默认关闭, and the `prefs.rs` comment near the `part_tickets` default (about line 1333) says the same. Make both match the new default in every locale that carries the note. Record the final English and Chinese labels in the report so the release notes can quote them.

