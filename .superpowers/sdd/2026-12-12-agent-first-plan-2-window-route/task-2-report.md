# Task 2 report — bind one assistant session to a window

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Branch: `feat/work-items-agent-first`
Base: `73bfb0b`

## Status

DONE_WITH_CONCERNS. Follow-up corrections are in: the binding cases now run in the packaged
native integration target `tests/window_work.rs`; `rebind_to_copy` accepts only a confirmed
`ContributionStarted` and refuses unrelated projects, branch mismatch, ordinary checkouts,
stale contexts and stale bindings; `admit`/`end` compare the full active binding and the
window generation. The unfiltered `-p solidcraft-ui-egui window_work` command still fails on
the repo's intentionally absent lib test-carrier modules (pre-existing, see Deviations); the
explicit integration target passes.

## Commits

Initial task:
- `d5e0e56` `test: bind one assistant session to a window` (tests + module declaration only)
- `820003c` `test: read the account view immutably` (test fixture signature only)
- `376fdb9` `feat: bind an assistant conversation to the active goal and editing copy`

Follow-up:
- `4de0d87` `refactor: let the native host name the acting agent` (host setter, tests only use it)
- `f450fa0` `test: run the window binding cases as an integration target` (behavioral RED)
- `2bf4458` `refactor: admit against a captured window context` (exposes the captured-context check)
- `b516bf0` `test: refuse a cached context after a rebind` (behavioral RED)
- `2384503` `test: require a confirmed contribution receipt to rebind` (compile-only RED)
- `246d797` `test: hold the stale account and stale binding cases to their refusals`
- `f3e47b7` `fix: keep a rebound session on its confirmed contribution copy`
- `67b4998` `test: end after a live change and refuse an old redirect`

Final HEAD: `67b4998627743b29e96460542d07eb2a474b8559`. Worktree clean.

## Files

- `desktop/crates/ui-egui/src/work_items_session.rs`: window context, binding, lease, typed
  errors, observation, captured-context admission and the confirmed-contribution rebind.
- New `desktop/crates/ui-egui/tests/window_work.rs`: the executable native integration target
  for the binding cases (11 tests).
- `desktop/crates/ui-egui/src/lib.rs`: native-gated module declaration and
  `SolveApp::work_items_session` field.
- `desktop/crates/ui-egui/src/tickets.rs`: one native per-frame observation while a session is
  active (`tick`), immediate observation on an explicit account transition
  (`goal_account_changed`), and `set_host_agent` for native composition.
- `desktop/apps/solidcraft/src/assistant_web/work_items_record_tests.rs`: two host tests, a
  switchable account port, a real ticket history preview helper and ticket fixture.
- `desktop/crates/ui-egui/src/control.rs` and
  `desktop/crates/ui-egui/src/agent_chat/host_bridge.rs`: unchanged. No write is dispatched in
  this task, so neither request nor bridge needed an optional handle yet.
- `desktop/crates/mcp/src/document_guard.rs`: untouched.

## Public surface added

```rust
pub struct ActiveCopy { /* private root, branch; built only from the live checkout or a
    validated confirmed ContributionStarted */ }
impl ActiveCopy {
    pub fn root(&self) -> &Path;
    pub fn branch(&self) -> Option<&str>;
}

pub struct WindowContext { /* private window, generation, identity */ }
impl WindowContext {
    pub fn generation(&self) -> u64;
    pub fn project(&self) -> Option<&Path>;
    pub fn copy(&self) -> Option<&ActiveCopy>;
    pub fn account(&self) -> Option<&str>;
    pub fn agent(&self) -> Option<&str>;
}

pub struct Binding { /* private window, generation, session, goal, identity */ }
impl Binding {
    pub fn goal(&self) -> &str;
    pub fn session(&self) -> u64;
    pub fn project(&self) -> Option<&Path>;
    pub fn copy(&self) -> Option<&ActiveCopy>;
}

pub struct WorkLease { /* private actor, project, copy, branch, goal, session, generation */ }
impl WorkLease {
    pub fn actor(&self) -> &Actor;
    pub fn project(&self) -> &Path;
    pub fn copy(&self) -> &Path;
    pub fn branch(&self) -> Option<&str>;
    pub fn goal(&self) -> &str;
    pub fn session(&self) -> u64;
    pub fn generation(&self) -> u64;
}

pub enum BindError { NoProject, NoCopy, TicketsOff, NotSignedIn, SessionActive, InvalidGoal,
    InvalidIdentity(&'static str), WrongWindow, SignedOut, AccountChanged, AgentChanged,
    ProjectChanged, CopyChanged, GoalEnded, UnknownSession, StaleBinding, ContextChanged,
    InvalidCopy }
impl std::fmt::Display for BindError; impl std::error::Error for BindError;

pub struct WindowWork { /* private window, generation, observed, sessions, active */ }
impl Default for WindowWork;
impl WindowWork {
    pub fn session_active(&self) -> bool;
    pub fn bind(&mut self, context: WindowContext, goal: String) -> Result<Binding, BindError>;
    pub fn admit(&self, binding: &Binding, live: &WindowContext) -> Result<WorkLease, BindError>;
    pub fn end(&mut self, binding: &Binding) -> Result<(), BindError>;
    pub fn rebind_to_copy(&mut self, binding: &Binding, live: &WindowContext,
        started: &ContributionStarted) -> Result<Binding, BindError>;
}

pub fn context(app: &mut SolveApp) -> WindowContext;
pub fn bind(app: &mut SolveApp, goal: impl Into<String>) -> Result<Binding, BindError>;
pub fn admit(app: &mut SolveApp, binding: &Binding) -> Result<WorkLease, BindError>;
pub fn admit_with(app: &SolveApp, binding: &Binding, live: &WindowContext)
    -> Result<WorkLease, BindError>;
pub fn end(app: &mut SolveApp, binding: &Binding) -> Result<(), BindError>;
pub fn rebind_to_copy(app: &mut SolveApp, binding: &Binding, started: &ContributionStarted)
    -> Result<Binding, BindError>;
pub fn tick(app: &mut SolveApp);
```

In `tickets`: `pub fn set_host_agent(app: &mut SolveApp, agent: Option<&str>)` (native host
composition only).

`WindowContext` has no serde derive and private fields; it is constructed only by `context`,
which reads `SolveApp`. There is no public raw copy constructor: `ActiveCopy` is built only
from the live checkout or from a validated `ContributionStarted`. `Binding`/`WorkLease` values
carry no serialized form.

## Behaviour

- **One session per window.** `bind` refuses a second bind with `SessionActive`; `end` frees
  the slot. A second `SolveApp` is a second `WindowWork` and binds independently.
- **Window generation.** A process-wide `AtomicU64` gives every `WindowWork` a unique window
  token and gives a new generation whenever the observed identity changes (account label,
  agent, Tickets switch, project root, checkout root/branch). Restarting is a new `SolveApp`
  with a new token; no binding is persisted.
- **Identity.** Account comes from `tickets::pass_host` (`host.account`, signed in only). The
  actor uses the project's own rule via `intcad_project::work_items::actor::actor`: agent when
  `host.agent` is set, otherwise the person, and neither without an account.
- **Project vs copy.** The project root is the checkout, or the main checkout for a linked
  worktree (resolved from `.git`/`commondir` without spawning Git). The active copy is the
  checkout root plus the branch named by `HEAD` (also read without spawning Git). History and
  snapshot previews never change these, so they never rebind.
- **Admission.** `admit`/`admit_with` compare the binding with the live context: window token,
  signed-out, account, Tickets switch, agent, project and copy, then the full active binding,
  then the window generation (`self.generation` and the binding's generation must both equal
  the live one). Each mismatch is its own typed `BindError`; a different active binding is
  `StaleBinding`, so a cached old context cannot re-admit an older binding after a rebind. A
  lease already issued keeps its frozen actor and paths and is never globally revoked.
- **End.** `end` clears only the exact active binding. It still works after the live account
  or checkout changed, because it does not read the live context; an old binding from before a
  rebind or a new bind is `StaleBinding`.
- **Rebind.** `rebind_to_copy` takes a confirmed `ContributionStarted` and the live context.
  It requires the exact active binding, an unchanged live identity and generation, and a
  linked worktree of the same project whose actual `HEAD` is the receipt's `work/` branch; it
  refuses another project, a branch mismatch, an ordinary checkout, the same copy, a stale
  binding or a changed context. It changes only the copy and the window generation; project,
  person, agent, goal and session stay. No Git process runs: `.git`, `HEAD`, `commondir` and
  project files are read directly. No page or tool path reaches it.
- **Waiting requests.** While a session is active, `tickets::tick` observes the context each
  frame so a change moves the generation before the next approval; an explicit account
  transition observes immediately. A delayed approval can call `admit_with` with the context
  it captured; a change since then is refused.

### Task 6 handoff order

1. `start_contribution` completes and returns the native `ContributionStarted` receipt.
2. Call `work_items_session::rebind_to_copy(app, &binding, &started)` while the window still
   shows the bound copy (live identity unchanged since the bind).
3. On success, open `started.design` in that window; the new binding's copy now matches live
   and admission resumes.
4. If the rebind refuses (account, project, copy, branch or generation changed), do not
   redirect this conversation; a fresh bind is required. Never build or pass a copy path from
   the page or a tool.

## Tests

### Integration target (`crates/ui-egui/tests/window_work.rs`, 11 tests)

- `window_work_one_session_and_its_lease`: bind/admit/end; frozen actor/project/copy/branch;
  second bind `SessionActive`; end `GoalEnded`; the next session rejects the old binding.
- `window_work_reports_what_changed_before_approval`: `SignedOut`, `AccountChanged`,
  `ContextChanged` (change and return), `AgentChanged`, `TicketsOff`, `ProjectChanged`,
  `CopyChanged`, all through the real app.
- `window_work_rebinds_a_linked_contribution_copy`: a real linked Git worktree and confirmed
  receipt; the rebound binding keeps project/session/person, the old lease stays valid, the
  window opens the copy, the new binding admits, the old binding is `CopyChanged`.
- `window_work_rebind_refuses_an_unrelated_project`: another project's valid linked copy is
  `InvalidCopy` and cannot replace the project.
- `window_work_rebind_refuses_a_branch_mismatch`: the receipt's branch differs from actual
  `HEAD`; `InvalidCopy`.
- `window_work_rebind_refuses_an_ordinary_checkout`: the main checkout (`.git` directory, not a
  linked worktree) is `InvalidCopy`.
- `window_work_rebind_refuses_a_stale_account_change`: account change and return, observed
  between frames, is `ContextChanged`.
- `window_work_old_binding_cannot_end_after_rebind`: old `end` is `StaleBinding`; old
  `rebind_to_copy` with a second copy is `StaleBinding`; the rebound binding ends.
- `window_work_cached_context_cannot_admit_an_old_binding`: a context captured before the
  rebind, admitted via `admit_with`, is `StaleBinding`.
- `window_work_end_remains_available_after_a_live_change`: sign-out makes admission
  `SignedOut`, but `end` on the current binding still frees the slot and a new goal binds.
- `window_work_second_window_is_independent`: a second window binds, rejects the first's
  binding as `WrongWindow`, and ending it leaves the first bound.

The previous module-only tests were moved to this target; the in-source test module was
removed so there are no dead duplicate tests.

### Host tests (`apps/solidcraft/src/assistant_web/work_items_record_tests.rs`, 2 tests)

- `window_work_one_session`: bind/admit, `SessionActive`, a real ticket history preview
  (`ticket_work_items_history_targets` then `history_read`, a real read-only history view) and
  a page read do not rebind; the page cannot bind; `end` frees the slot; the lease survives;
  the next session rejects the old binding.
- `window_work_changed_before_approval`: sign-out, account change, change-and-return, project,
  branch copy, goal end, a new goal rejecting the old binding as `StaleBinding`, a second
  window, and `WrongWindow`.

## Commands and evidence

All logs are under `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/`; each
starts with the tested SHA and ends with the real exit status.

Initial-task logs (`p2-2-red-app.log`, `p2-2-red-ui.log`, `p2-2-green-app.log`, `p2-2-green-ui.log`,
`p2-2-check.log`, `p2-2-wasm.log`, `p2-2-clippy-tests.log`, `p2-2-clippy-lib.log`,
`p2-2-diffcheck.log`) remain at `376fdb9` and are described in the earlier section.

Follow-up logs (all at `67b4998` unless noted):

| Log | Command | Result |
|---|---|---|
| `p2-2-followup-red-window.log` | `cargo test ... -p solidcraft-ui-egui --test window_work window_work` at `f450fa0` | EXIT=101, behavioral RED: 4 passed, 5 failed — unrelated project, branch mismatch, ordinary checkout, stale account change and old end were all accepted by the old rebind/end |
| `p2-2-followup-host-green1.log` | `cargo test ... -p solidcraft --bin intcad window_work` at `f450fa0` | EXIT=0: the updated real-history host case passes |
| `p2-2-followup-red-cached.log` | `cargo test ... -p solidcraft-ui-egui --test window_work window_work_cached_context` at `b516bf0` | EXIT=101, behavioral RED: a cached old context re-admitted the old binding after a rebind |
| `p2-2-followup-red-receipt.log` | `cargo test ... -p solidcraft-ui-egui --test window_work window_work` at `2384503` | EXIT=101, compile-only RED: final tests name `ContributionStarted` and `StaleBinding` before those exist |
| `p2-2-followup-green-window.log` | `cargo test ... -p solidcraft-ui-egui --test window_work window_work` | EXIT=0: 11 passed, 0 failed |
| `p2-2-followup-green-host.log` | `cargo test ... -p solidcraft --bin intcad window_work` | EXIT=0: 2 passed, 0 failed, 435 filtered |
| `p2-2-followup-green-ui-filter.log` | `cargo test ... -p solidcraft-ui-egui window_work` | EXIT=101: pre-existing missing lib test-carrier modules; no test selected |
| `p2-2-followup-check.log` | `cargo check ... -p solidcraft -p solidcraft-cli` | EXIT=0 |
| `p2-2-followup-wasm.log` | `cargo check ... -p intcad-project -p solidcraft-ui-egui --target wasm32-unknown-unknown` | EXIT=0 (pre-existing warnings) |
| `p2-2-followup-full-host.log` | `cargo test ... -p solidcraft --bin intcad` | EXIT=101: 434 passed, 3 failed pre-existing (`msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`, `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`, `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`) |
| `p2-2-followup-baseline-full-host.log` | same full host command detached at `376fdb9` | EXIT=101: the same 434 passed, same 3 failures, proving they predate this diff |
| `p2-2-followup-clippy-lib.log` | `cargo clippy ... -p solidcraft-ui-egui --lib` | EXIT=101: 14 pre-existing ui-egui errors; zero diagnostics in `work_items_session.rs` |
| `p2-2-followup-clippy-window.log` | `cargo clippy ... -p solidcraft-ui-egui --test window_work` | EXIT=101: the same pre-existing lib errors stop the target before linting it |
| `p2-2-followup-diffcheck.log` | `git diff --check 73bfb0b..HEAD` | EXIT=0 |

Command shape used: `export CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`; no native `--target`.

## Deviations from the brief

1. **The unfiltered ui-egui test filter still cannot run in `intcad-client`.** The client
   checkout omits the accepted test-carrier sources while its modules still declare them. At
   `73bfb0b`, `account/mod.rs:12` declares `mod tests;` with no `account/tests.rs`, and
   `agent_chat/predict.rs:2050` declares `predict_tests.rs` with no file. `cargo test -p
   solidcraft-ui-egui window_work` stops on these before selecting `window_work`; this is
   reported, not worked around, and no stubs or manifest changes were added. The module-only
   tests were removed and their coverage moved to the runnable integration target.
2. **Clippy still stops on pre-existing findings.** `intcad-agent-setup` fails
   `clippy::type_complexity` under `-D warnings`; another invocation reached
   `intcad-project/src/work_items/deliver.rs:198` (`too_many_arguments`). Without `-D
   warnings`, `-p solidcraft-ui-egui --lib` still reports 14 pre-existing errors in
   `tickets*`, `new_project_baseline` and `save_job`; `work_items_session.rs` has none.
3. **`control.rs` and `host_bridge.rs` are unchanged.** The brief allows this when no
   change is needed; nothing dispatches a write yet, and the existing methods refuse nothing
   new.
4. **`ActiveCopy` is no longer publicly constructible.** To make "project" and "copy"
   independently testable, the copy carries its checkout root and branch; the project is the
   shared main checkout for a linked worktree. Rebinding accepts only a confirmed
   `ContributionStarted` and builds the copy after validating the linked worktree, the actual
   `HEAD` branch and the same project. Only `.git`/`HEAD`/`commondir`/project files are read,
   never a Git spawn.
5. **Additional typed refusals** beyond the four named in the ruling: `TicketsOff`,
   `AgentChanged`, `ContextChanged` (a change and return), `StaleBinding` (an inactive or old
   binding), `UnknownSession`, `InvalidGoal`, `InvalidCopy`, and bind-time
   `NoProject`/`NoCopy`/`NotSignedIn`. Each has a lowercase fragment message with no trailing
   period.
6. **`set_host_agent` is a native host setter.** It lets the composition root name the
   originating agent (and the integration target test it); no page message, control method or
   tool parameter reaches it, and `pass_host` still owns the account and switch.
7. **Changed assertions.** The old binding after a rebind or a new bind is now
   `StaleBinding`, not `UnknownSession`; the stale-account test observes the account change
   between frames (as `tickets::tick` and `goal_account_changed` do in the app); the history
   preview accepts `empty` as well as `receipts` because a ticket task branch has no delivery
   receipts. The underlying "no rebind" assertions are unchanged.
8. **Assistant/MCP write hold not touched.** `desktop/crates/mcp/src/document_guard.rs` is byte-identical.

## Concerns

- The unfiltered lib test target still cannot run in this checkout because of the missing
  test carrier. The integration target is the authoritative executable evidence; a reviewer
  with the carrier can also run the unfiltered command.
- `rebind_to_copy` requires the window to still be on the original copy when it is called
  (Task 6 order above). If the app opens the contribution before rebinding, the rebind is
  correctly refused as `CopyChanged` and a fresh bind is needed; Task 6 must not open first.
- `rebind_to_copy` verifies the receipt's linked worktree, same project and actual `HEAD`
  branch, but it trusts the receipt's `start_commit` as a non-empty native value; it does not
  re-read the commit object. No Git process is spawned on the UI thread.
- `tick` observes the context only while a session is active; idle windows update the
  generation at the next `context`/`bind`/`admit`. A delayed approval should use
  `admit_with` with its captured context, which now compares the full active binding and the
  window generation.
- The agent lease depends on `host.agent`; no production path sets it yet. The native setter
  exists for composition. Tests set it directly, and the actor rule matches the project
  commands.
- The full host suite has three pre-existing failures; the same three fail at `376fdb9`
  (`p2-2-followup-baseline-full-host.log`). They are the texture-delta drop in
  `nav_bridge`/`viewport_tests` and the black-theme assertion in `msaa_tests`, unrelated to
  this diff and intentionally not changed.

## Live-context follow-up (delayed approval)

The previous report recommended `admit_with` for a delayed approval, but that function took
`&SolveApp` and trusted the caller's captured context, so a change with no tick between the
change and the answer compared the old state with itself.

### Commits

- `aaade42` `test: refuse delayed approvals captured before a change` (tests only, behavioral RED)
- `f405cce` `fix: observe the live window on delayed admission`
- Final HEAD `f405cce1fc6a304461d8a8b8b4b70b10813bb80f`.

### Changed API

```rust
pub fn admit(app: &mut SolveApp, binding: &Binding) -> Result<WorkLease, BindError>;
pub fn admit_with(app: &mut SolveApp, binding: &Binding, captured: &WindowContext)
    -> Result<WorkLease, BindError>;
```

- `admit` observes the live context exactly once and admits.
- `admit_with` observes the live context once, first runs the normal live admission (so an
  inactive/old binding still reports `StaleBinding`), then requires `captured == live`; a
  difference is `ContextChanged`. No second context read.
- The captured context is obtained with `context(&mut SolveApp)` when the approval begins.

Task 6 delayed approvals must call `admit_with(&mut app, &binding, &captured)`; ordinary
immediate work calls `admit(&mut app, &binding)`. Both observe the window themselves; a caller
never passes a captured context as the live one.

### Tests added (`tests/window_work.rs`, now 14 tests)

- `window_work_delayed_approval_refuses_an_unobserved_account_change`: bind, capture, positive
  control admits unchanged; sign out with no tick/context/admit; the delayed approval with the
  captured context is `SignedOut`.
- `window_work_delayed_approval_refuses_an_unobserved_project_change`: open a design in
  another project with no root/context/admit; the delayed approval is `ProjectChanged`.
- `window_work_delayed_approval_refuses_a_captured_context_after_a_rebind`: capture before a
  confirmed-contribution rebind, open the copy so the current binding and live context agree,
  then admit the current binding with the captured old context; `ContextChanged`.
- `window_work_cached_context_cannot_admit_an_old_binding` still proves the old binding after
  a rebind is `StaleBinding` (now through the live `&mut` API).

### Evidence

All logs start with `f405cce...` and end with `EXIT` except the RED at `aaade42`.

| Log | Command | Result |
|---|---|---|
| `p2-2-live-red.log` | `cargo test ... --test window_work window_work_delayed` at `aaade42` | EXIT=101: all three delayed-approval tests failed against the old `&SolveApp` signature (account and project admitted; post-rebind returned `CopyChanged`, not `ContextChanged`) |
| `p2-2-live-window.log` | `cargo test ... -p solidcraft-ui-egui --test window_work window_work` | EXIT=0: 14 passed |
| `p2-2-live-host.log` | `cargo test ... -p solidcraft --bin intcad window_work` | EXIT=0: 2 passed, 435 filtered |
| `p2-2-live-ui-filter.log` | `cargo test ... -p solidcraft-ui-egui window_work` | EXIT=101: the pre-existing absent lib test-carrier modules; no stubs added |
| `p2-2-live-full-host.log` | `cargo test ... -p solidcraft --bin intcad` | EXIT=101: 434 passed, the same 3 pre-existing failures (`msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`, `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`, `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`) |
| `p2-2-live-check.log` | `cargo check ... -p solidcraft -p solidcraft-cli` | EXIT=0 |
| `p2-2-live-wasm.log` | `cargo check ... -p intcad-project -p solidcraft-ui-egui --target wasm32-unknown-unknown` | EXIT=0 |
| `p2-2-live-diffcheck.log` | `git diff --check 73bfb0b..HEAD` | EXIT=0 |
| `p2-2-live-clippy-lib.log` | `cargo clippy ... -p solidcraft-ui-egui --lib` | EXIT=101: the same 14 pre-existing errors; none in `work_items_session.rs` |

### Concerns

- The captured-context comparison can only refuse; it never grants more authority. The lease
  computed before the comparison is discarded on mismatch and has no side effect.
- The delayed-approval tests do not exercise a tick or frame; that is deliberate, because no
  tick is guaranteed between a manual identity change and a delayed answer.
- The unfiltered lib test target remains a repository limitation; the explicit integration
  target is the executable evidence.
