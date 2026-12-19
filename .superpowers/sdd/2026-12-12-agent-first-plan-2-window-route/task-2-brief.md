### Task 2: Bind one conversation to one window

**Files:** Create `crates/ui-egui/src/work_items_session.rs`, modify `crates/ui-egui/src/{lib,control,agent_chat/host_bridge}.rs`. Test `apps/solidcraft/src/assistant_web/work_items_record_tests.rs` and session unit tests.

**Interfaces:** `WindowWork::bind(&mut self, context: WindowContext, goal: String) -> Result<Binding, BindError>`, `WindowWork::admit(&self, binding: &Binding, live: &WindowContext) -> Result<WorkLease, BindError>`. Private host-built `WindowContext` contains window generation, project root, active copy, account and originating agent. `Binding` adds goal and session generation. `WorkLease` freezes actor and paths.

- [ ] Add `window_work_one_session` and `window_work_changed_before_approval`. Assert `assert!(second.is_err()); assert!(old_admission.is_err());` for account, project, copy and goal changes, including sign-out and restart. History previews do not rebind.
- [ ] Run `t -p solidcraft-ui-egui window_work` and `t -p solidcraft --bin intcad window_work`; verify the new cases are selected.
- [ ] Keep binding state on `SolveApp`, never on a page or in tool parameters. Invalidate waiting requests on context changes, keep admitted work tied to its original lease. Only app-confirmed copy creation can rebind an active conversation.
- [ ] Repeat both filters, including second window independence. Expect PASS.
- [ ] Commit `feat: bind an assistant conversation to the active goal and editing copy`.

