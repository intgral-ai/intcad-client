### Task C1: Setup recovery on `298e46a`

- [ ] In `apps/solidcraft/src/assistant_web/new_project_tests.rs`, assert missing Git offers a fixed official link and PATH instructions, interrupted confirmation disables writes until readback, and the raw error is hidden until expanded. Include a copy check, preserved identity values, and an unchanged commit count. Run `cargo test --locked -p solidcraft --bin intcad -- new_project_tests` before changes.
- [ ] Update `crates/ui-egui/src/new_project_baseline.rs` and `assets/locales/pending/work-items-project.json`. Keep `Baseline::confirm(&mut self) -> Result<Applied, String>`; after a possible write require `reload` before retry. Provide English and Chinese guidance, the 2.26/2.34 distinction, and collapsed details. Guard the missing-Git test's empty PATH directory too.
- [ ] Rerun the suite and check the 1024×720 layout. Commit and record any untested window cases.

