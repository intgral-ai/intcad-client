# Task 10 report — Commands

Status: **DONE_WITH_CONCERNS** — the first-round implementation is in "Task 10 report"; the adversarial review fixes are in "Fix round 1" at the end.

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Branch: `feat/work-items-agent-first`
Base: `623f1e6` (Task 9)

## Commits

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `aac129c66149116a7171f755c2c51684b56314ca` | Test the agent-first Work Items commands |
| Fix | `d1c950e8a5ac5d5050a6bb46f4f86b9acd01afe4` | Expose the agent-first Work Items commands |
| Follow-up (self-review) | `42652c17924478fc8656a11818eb2072306665e7` | Refuse an unattributed Work Items record |

Evidence (first line is the commit SHA the log was taken at):

- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t10-red.log` — both project test targets fail to compile on the absent `Host.agent`; the MCP hold test fails because the new ids are not held yet.
- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t10-green.log` — new command, closure, choose-reason and MCP hold suites at `42652c1`.
- `p1-final-{project,project-test-support,solidcraft-bin,mcp,clippy,check,wasm,solidcraft,diff-check}.log` — all at `42652c1`.

## What was implemented

### `Host` and the actor

- `project::tickets::Host` gains `pub agent: Option<String>`; every existing literal that does not use `..Default::default()` was given `agent: None` (`ticket_store.rs` three quota hosts). All `..Default` constructions inherit `None`.
- `command::work_items::actor(host)`: `Actor::agent(account, agent)` when `host.agent` is set, else `Actor::human(account)`. Both need `host.account`; no account is the actor's own `sign in to record Work Items` refusal. `actor_for(host, command)` wraps it in the command's `BadParams`.
- The actor is never a parameter. `comment`, `check` and `deliver` keep accepting `actor` for old callers but ignore it; their replies state the actor actually recorded, and their specs say so. `check` still records a `reported_unverified` report whose events the gate never reads.

### Existing writes

- `work_item.create` → `WorkItems::create_as`; `work_item.edit` → `WorkItems::edit_as`. The edit reply includes `skipped` (`[{id, reason}]`) from a failed requirement carry; the edit itself remains a success once committed.
- `create` and `edit` reject unknown parameters. `create` no longer reads a raw `extra`.
- `create` builds typed members only from named parameters, then reads them back so an invalid value is refused before the store:
  - `requirement: {constraint?: {volume_limit: {path, max_mm3} | envelope: {path, max_mm}}, source?}`. An agent's requirement is `pending` with `proposed_by`; a person's is `confirmed` with both names. `source` uses the on-disk `{kind, path, locator, quote}` shape.
  - `decision: {alternatives: [{id, title, candidate?, note}]}`, at least one alternative.
  - `goal: {deliveryTarget}`.
- `edit` accepts the same named typed objects (a small extension so typed members can be changed through the command), replacing that kind's typed membership and leaving state/authorship untouched.
- `work_item.commit` refuses a path equal to or under `.intcad/work-items/` for an agent with exactly `Work Items records change only through Work Items commands`. A person keeps today's behavior. A record path with nobody signed in refuses with `sign in to record Work Items` (the follow-up commit); normal project paths still commit as before.

### New commands (all `doc_only`)

- `confirm_requirement {id, seen}` → `{requirement, carried, skipped}`.
- `link_requirement {goal, requirement, seen}` and `carry_requirement {goal, requirement, seen}` → commit.
- `open_decision {title, description?, resolves[], alternatives[]}` → `{item, branch, commit, tree}`.
- `choose_decision {id, seen, alternative, reason, waive?}` → commit. `waive` is the on-disk `{candidate_tree, requirements[]}`.
- `set_delivery_target {goal, seen, target}` → commit.
- `close_goal {goal, review}` → `{commit, report, reasons}`.
- `deliver_goal {goal, review, expectedTarget}` → `{commit, tree, receipt, candidate, actor, decision}`.
- `gate {goal, review? | candidate?}` (read) → the serialized `GateReport` plus `reasons`; with neither input it evaluates the goal's task tip. `review` uses a new `gate::evaluate_review`, which reads the bounded frozen review and anchors ancestry on its reviewed source. Supplying both is refused.
- `open_decisions {ids[]}` (read) → `{decisions: [{id, ref, tip, item, error}]}` from `open_decisions_for`.
- `inspect` now returns `typed` next to `item`: `requirement {state, constraint, source, proposedBy, confirmedBy}`, `decision {alternatives, choice}`, `goal {deliveryTarget}`; a typed parse failure returns `typed: null` and a `malformed` reason. Tickets have `typed: null`.

### Review follow-ups

- `policy::authorize(Change::SetDeliveryTarget)` again returns the dedicated `only a person sets a goal's delivery target`; other person-only changes keep the generic text.
- `choose_decision`'s reason rule is now: non-blank after trim, at most 2000 bytes, no control characters other than `\n`. Blank interior lines are allowed; `\t`, `\r` and NUL are refused. The refusal text is `a reason must be non-blank, at most 2000 bytes, and have no control characters other than newlines`.
- The legacy public `deliver::deliver` accepts only `decision == "approved"`; only `deliver_goal` writes `"evidence"`. A new unit test covers both.

### MCP hold

`held_ticket_write` now also holds `confirm_requirement`, `link_requirement`, `carry_requirement`, `open_decision`, `choose_decision`, `set_delivery_target`, `close_goal`, `deliver_goal`. `ticket_write_hold.rs` gained `the_new_work_item_writes_are_held_through_execute_and_batch` (raw command, `command`/`id` under `engine.execute`, direct and nested `engine.batch`) and `the_work_item_reads_are_not_held` (`gate`, `open_decisions`).

## The Work Items command surface

`path?` (a design or project folder) is accepted by every command; it is omitted below except where it is the only extra.

| Command | Read/write | Parameters | MCP held |
|---|---|---|---|
| `work_item.list` | read | `path?` | no |
| `work_item.inspect` | read | `id`, `path?` | no |
| `work_item.create` | write | `kind`, `title`, `key?`, `description?`, `links?`, `requirement?`, `decision?`, `goal?`, `path?` | yes |
| `work_item.comment` | write | `id`, `actor?` (ignored), `text`, `action?`, `path?` | yes |
| `work_item.edit` | write | `id`, `title?`, `description?`, `links?`, `requirement?`, `decision?`, `goal?`, `seen?`, `why?`, `path?` | yes |
| `work_item.check` | write | `item`, `actor?` (ignored), `inputs` or `paths` + `revision?` + `requirements?`, `selection?`, `method?`, `version?`, `units?`, `measured?`, `uncovered?`, `result`, `action?`, `path?` | yes |
| `work_item.confirm_requirement` | write | `id`, `seen`, `path?` | yes (new) |
| `work_item.link_requirement` | write | `goal`, `requirement`, `seen`, `path?` | yes (new) |
| `work_item.carry_requirement` | write | `goal`, `requirement`, `seen`, `path?` | yes (new) |
| `work_item.open_decision` | write | `title`, `description?`, `resolves[]`, `alternatives[]`, `path?` | yes (new) |
| `work_item.choose_decision` | write | `id`, `seen`, `alternative`, `reason`, `waive?`, `path?` | yes (new) |
| `work_item.set_delivery_target` | write | `goal`, `seen`, `target`, `path?` | yes (new) |
| `work_item.gate` | read | `goal`, `review?` or `candidate?`, `path?` | no (new) |
| `work_item.open_decisions` | read | `ids[]`, `path?` | no (new) |
| `work_item.close_goal` | write | `goal`, `review`, `path?` | yes (new) |
| `work_item.deliver_goal` | write | `goal`, `review`, `expectedTarget`, `path?` | yes (new) |
| `work_item.measure_volume` | write (records a local measurement) | `item`, `candidate`, `requirement`, `path?` | yes |
| `work_item.verify_volume` | read | `item`, `current`, `evidence`, `event`, `requirement`, `path?` | no |
| `work_item.init_preview` | read | `path?`, `additionalPaths?` | no |
| `work_item.init` | write | `confirmation`, `path?`, `additionalPaths?` | yes |
| `work_item.migrate_preview` | read | `path?` | no |
| `work_item.migrate` | write | `confirmation`, `path?` | yes |
| `work_item.integrate` | write | `source` + `target`, or `integrationId`; `item?`, `resolutions?`, `path?` | yes |
| `work_item.integrate_cancel` | write | `integrationId`, `path?` | yes |
| `work_item.integrate_publish` | write | `item`, `review`, `expectedTarget`, `path?` | yes |
| `work_item.deliver` | write | `review`, `item`, `source`, `target`, `expectedTarget`, `candidate`, `actor?` (ignored), `decision`, `path?` | yes |
| `work_item.history` | read | `item`, `ref?`, `path?` | no |
| `work_item.revert` | write | `ref`, `commit`, `mainline?`, `path?` | yes |
| `work_item.restore` | write | `ref`, `revision`, `paths`, `message`, `path?` | yes |
| `work_item.fetch` | write/network | `remote`, `path?` | no (unchanged) |
| `work_item.publish` | write/network | `remote`, `refspecs`, `dryRun?`, `path?` | yes |
| `work_item.commit` | write | `message`, `changes`, `path?` | yes |
| `work_item.recover` | write | `path?` | yes |

## CLI behavior change (the lead must know)

`intcad-cli exec` builds `Host { enabled: true, ..Default::default() }`: no account and no agent, so there is no actor source and no `--agent` option was added. Verified against a real built CLI and a temporary Git project:

- Reads work: `work_item.list` returned `{git, items, root}` and `work_item.open_decisions` returned `{decisions: []}` with no sign-in error.
- Item writes refuse: `work_item.create` printed `error: invalid parameters for 'work_item.create': sign in to record Work Items`. The same applies to edit/comment/check/deliver, the new writes, and `work_item.commit` when a change touches `.intcad/work-items/`.
- Normal project paths still commit: `work_item.commit` of `notes.txt` succeeded unsigned. The command-level test also covers a person writing a record path, which still works as before.
- Other pre-existing non-item writes (`init`, `migrate`, `integrate`, `publish`, `revert`, `restore`, `recover`, `fetch`) are not actor-gated by this task and keep their old CLI behavior.
- `USAGE_EXEC` now says reads work and item writes refuse because the CLI has no signed-in account.

The project command tests are the test harness for this behavior; the old unsigned hosts were given an explicit fixture account (`signed_in("fixture")`), and the panels' signed-out test still constructs an unsigned host deliberately. No product account source was invented.

## Remaining unattributed `WorkItems::create` / `WorkItems::edit` callers

Grep after the change finds no caller in `src` (the native panel uses its own definition path). The remaining callers are test-only:

- `desktop/crates/project/tests/work_items_git.rs:122, 411, 425, 762, 768, 774, 785, 2811, 2984, 3024, 3327, 3376`
- `desktop/apps/solidcraft/src/assistant_web/new_project_tests.rs:319`
- `desktop/apps/solidcraft/src/assistant_web/work_items_contribution_tests.rs:79`

## Verification at `42652c1`

Environment: `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no native `--target`.

- `cargo test -p intcad-project`: exit 0. lib 290 passed / 22 ignored; `ticket_store` 18; `work_items_closure` 12; `work_items_commands` 84 passed / 3 ignored; `work_items_gate` 40; `work_items_git` 107; `work_items_goal` 18; doc 0.
- `cargo test -p intcad-project --features test-support`: exit 0; same counts with `work_items_gate` 41.
- `cargo test -p solidcraft --bin intcad -- tickets_ new_project_ record_ contribution_ requirement_ prefs_ delivery_ goal_`: exit 0, 148 passed.
- `cargo test -p solidcraft-mcp`: exit 0 (lib 1, `ticket_write_hold` 6, doc 0).
- `cargo clippy -p intcad-project --tests -- -D warnings`: exit 0.
- `cargo check -p solidcraft -p solidcraft-cli`: exit 0.
- wasm check (`cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown`, the command whose output matches the earlier actions evidence): exit 0 with the existing 14 ui-egui warnings.
- Full `cargo test -p solidcraft`: 432 passed, 3 failed — only the known `msaa_tests::a_fresh_install…`, `nav_bridge::tests::each_frame…`, `viewport_tests::fullscreen_bar…`; exit 101 as expected.
- `git diff --check db460fd..HEAD`: exit 0.

Test corrections made after the RED commit (no requirement was weakened): the harness wraps a command refusal as `invalid parameters for '<id>': <text>`, so the assertions use `contains`; `Git::text` trims the trailing newline; the empty fixture design is measured as an empty (passing) envelope rather than an uncovered condition, so the gate-read test no longer pins `satisfied` or a null check; a comment commit carries its actor in the event, not in commit trailers.

## Concerns / judgment calls

1. **`close_goal` takes `review`, not the plan's stale `seen`.** Task 9 changed `close_goal(root, actor, goal, review)` to close one frozen delivery review; the command follows that binding current signature. `deliver_goal` is `{goal, review, expectedTarget}` as specified.
2. **`carry_requirement` was exposed** even though the Interfaces sentence omitted it; decision 9 names its id and the global constraints require carrying.
3. **`work_item.gate`'s `requirements` keeps the derived tuple form** `[id, verdict, check]` because the command returns the serialized `GateReport` plus `reasons`. If Plan 3 prefers a flattened `{id, verdict, check, decision?}` object, that is a small view change.
4. **Typed view names.** `inspect.typed` uses camelCase for multi-word keys (`volumeLimit`, `maxMm3`, `candidateTree`, `deliveryTarget`, `proposedBy`, `confirmedBy`); the brief pinned only `deliveryTarget` literally.
5. **CLI boundary.** Only Work Items item writes and Work Items record paths in `commit` need an actor; ordinary project commits and the pre-existing bulk/transport commands remain unsigned-capable in the CLI. If the lead intended every `work_item.*` write, including `commit` of a normal file, to refuse, that is one more `actor_for` call in `commit`.
6. **One flaky run of the solidcraft bin filter**: the first run at `42652c1` hit `assistant_web::work_items_record_tests::recovery_archive_multi_file_confirmation_uses_every_digest` (`injected replacement failure at 1`), an existing global test-hook race; the immediate rerun at the same commit passed 148/148 and is the saved log. Unrelated to this diff.
7. **Comment commits have no actor trailers**; the event actor is the record (and is what `inspect` shows). Create/edit/confirm/link/carry/choose/set-target/close/open-decision commits do carry `Work-Items-Actor`/`Work-Items-Agent` trailers.

No push, GUI, VM, remote server, or subagent was used. The temporary CLI probe folder was removed.

---

# Fix round 1 — adversarial review

Status: **DONE_WITH_CONCERNS** (the review findings are addressed; the remaining concerns are listed at the end).

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Base: `42652c1` (Task 10 first round)

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `781b633ea2a0f97e8fed05b390bc34878b14b3ce` | Test Work Items write attribution and policy |
| Fix | `50e87c92f69fa6a983feaed2470f3e3a5efef485` | Require actors, attribute every record commit, and isolate the test hook |
| Fix follow-up | `bee3abb3e6d250bc3a7365f50aef6328a36e750f` | Reject unknown parameters on the actor-gated writes |

## What changed

### R1 — every write needs a signed-in actor

`work_item.create`, `edit`, `comment`, `check`, `confirm_requirement`, `link_requirement`, `carry_requirement`, `open_decision`, `choose_decision`, `set_delivery_target`, `close_goal`, `deliver_goal`, `measure_volume`, `migrate`, `integrate`, `integrate_cancel`, `integrate_publish`, `revert`, `restore`, `publish`, `commit` and legacy `deliver` now build the actor from the Host before any work and refuse with `sign in to record Work Items` when nobody is signed in. `init`, `recover` and `fetch` author no records and stay open; every read stays open.

### R2 — person-only actions and the agent commit boundary

- `policy.rs` gained `Change::Migrate`, `Change::Publish`, `Change::LegacyDeliver` and `Change::Commit { paths }`.
- An agent is refused `Migrate`, `Publish`, `RestoreFile` and `UndoDelivery` with `only a person can do this`; `set_delivery_target` keeps its dedicated text, confirm/choose keep their existing person-only refusals.
- An agent using legacy `deliver` gets `an agent delivers a goal through deliver_goal`.
- An agent `commit` of any path equal to or under `.intcad/` gets `project settings and Work Items records change only through the app`; an agent `commit` outside `.intcad/` succeeds with agent trailers. A person keeps exactly the `42652c1` behavior (including `.intcad/work-items/` records through `commit`).
- The rules live in `policy.rs`; command handlers only build the actor and pass paths.

### R3 — every item/event commit ends with actor trailers

- `store::comment` now takes `&Actor`; the event actor is `actor.label()` and the commit ends with the actor trailers.
- `check::record_report` and `check::measure_volume` take `&Actor`; the event actor and commit trailers follow.
- `deliver::deliver`, `deliver_with_review` and `deliver::revert` take `&Actor`; delivery receipt commits and undo commits end with the actor trailers. `deliver_panel` builds a human Actor for the native panel.
- `deliver::restore`, `migrate::import`/`import_reviewed`, `Integration::finish`/`finish_review` take `&Actor`; their commits append the trailers. Caller-supplied restore/edit messages that contain a line starting with `Work-Items-` are refused with `a commit message cannot contain Work-Items trailers`.
- `work_item.commit` refuses the same forged trailers and appends `actor.trailers()` after the writer's `Work-Items-Action` line, so the actor stays in the final trailer paragraph.
- `panel_definition::record` and `record_requirement` take `&Actor` and build it from the Host through `work_items::actor::actor(host)`; an agent host records agent trailers, never a human trailer.
- The native panel's comment and legacy goal closure use the same shared actor and append trailers; the closure event actor is the actor label.
- Subjects are unchanged; only trailing paragraphs were appended.

### R4 — `edit` cannot set a goal target

`work_item.edit` no longer accepts the `goal` typed parameter. A goal's `deliveryTarget` changes only through `work_item.set_delivery_target`, which keeps the local-branch and target-rule checks. A test asserts `goal` is refused as an edit parameter.

### R5 — thread-local replacement hook

`TEST_FAIL_REPLACE` is now a `thread_local! Cell<usize>` like `TEST_FAIL_PUBLICATION`, so another test thread cannot inject a replacement failure. `set_test_replace_failure` and the read site use the thread-local value.

## Updated command table

Legend: **sign-in** = a signed-in actor is required (else `sign in to record Work Items`); **agent** = allowed for an agent host, with the notes shown; **held** = still refused by `held_ticket_write`.

| Command | Read/write | Sign-in | Agent | Held |
|---|---|---|---|---|
| `work_item.list` | read | no | yes | no |
| `work_item.inspect` | read | no | yes | no |
| `work_item.create` | write | yes | yes (typed create follows policy) | yes |
| `work_item.comment` | write | yes | yes, attributed | yes |
| `work_item.edit` | write | yes | yes within policy; no `goal` target | yes |
| `work_item.check` | write | yes | yes, attributed; report is unverified | yes |
| `work_item.confirm_requirement` | write | yes | no — `only a person can do this` | yes |
| `work_item.link_requirement` | write | yes | yes, attributed | yes |
| `work_item.carry_requirement` | write | yes | yes, attributed | yes |
| `work_item.open_decision` | write | yes | yes, attributed | yes |
| `work_item.choose_decision` | write | yes | no — `only a person can do this` | yes |
| `work_item.set_delivery_target` | write | yes | no — `only a person sets a goal's delivery target` | yes |
| `work_item.gate` | read | no | yes | no |
| `work_item.open_decisions` | read | no | yes | no |
| `work_item.close_goal` | write | yes | yes with a satisfied gate | yes |
| `work_item.deliver_goal` | write | yes | yes with a closure and evidence | yes |
| `work_item.measure_volume` | write (measurement event) | yes | yes, attributed | yes |
| `work_item.verify_volume` | read | no | yes | no |
| `work_item.init_preview` | read | no | yes | no |
| `work_item.init` | write | no | yes (authors no records) | yes |
| `work_item.migrate_preview` | read | no | yes | no |
| `work_item.migrate` | write | yes | no — `only a person can do this` | yes |
| `work_item.integrate` | write | yes | yes, candidate attributed | yes |
| `work_item.integrate_cancel` | write | yes | yes | yes |
| `work_item.integrate_publish` | write | yes | yes | yes |
| `work_item.deliver` | write | yes | no — `an agent delivers a goal through deliver_goal` | yes |
| `work_item.history` | read | no | yes | no |
| `work_item.revert` | write | yes | no — `only a person can do this` | yes |
| `work_item.restore` | write | yes | no — `only a person can do this` | yes |
| `work_item.fetch` | write/network | no | yes (authors no records) | no |
| `work_item.publish` | write/network | yes | no — `only a person can do this` | yes |
| `work_item.commit` | write | yes | yes outside `.intcad/`; no inside — `project settings and Work Items records change only through the app` | yes |
| `work_item.recover` | write | no | yes (authors no records) | yes |

`work_item.edit` rejects `goal`; `work_item.restore` and `work_item.commit` reject messages containing a line beginning `Work-Items-`. The actor-gated writes now also reject unknown parameters in the same pattern as `measure_volume` (`revert`, `restore`, `migrate`, `integrate`, `integrate_cancel`, `integrate_publish`, `publish`).

## Tests added or touched for trailers/signatures

Added (RED), all real Git:
- `every_work_item_write_needs_a_signed_in_actor_except_init_recover_and_fetch` (all writes; init/recover/fetch and every read stay open).
- `an_agent_host_is_refused_where_only_a_person_may_act` (confirm, choose, set target, restore, revert, migrate, publish, legacy deliver).
- `an_agent_commits_outside_dot_intcad_with_trailers` (`.intcad/project.toml` refused; `notes.txt` succeeds with agent trailers; person settings commit keeps today's behavior).
- `comment_and_check_commits_end_with_their_actor` (person and agent).
- `restore_and_revert_commits_end_with_their_actor` plus forged `restore`/`commit` messages.
- `a_person_restore_of_a_requirement_is_seen_as_a_person` (and the agent restore refusal).
- `legacy_delivery_commit_ends_with_its_actor_and_refuses_an_agent`.
- `panel_definitions::an_agent_host_is_recorded_as_the_agent_in_every_definition_route` (create, edit, add volume).
- `a_legacy_volume_goal_still_closes_through_the_panel_path` now parses the closure message.
- `migration_preview_is_read_only_and_cutover_blocks_legacy_writes` and `task_publication_...` now check migrated/item and integration-candidate trailers.
- `edit_refuses_a_goal_delivery_target` (R4).
- The volume command test checks the measurement event commit's actor.

Touched because signatures gained an actor (no expectation weakened):
- `work_items_git.rs`: direct `comment`, `record_report`, `finish`, `finish_review`, `deliver`, `restore`, `revert`, `migrate::import`, `transport::publish` calls.
- `work_items_closure.rs`: `finish_review`, legacy `deliver`.
- `work_items_commands.rs`: direct `comment`, `finish_review`, `deliver`, `revert`, `restore`, `measure_volume`, `migrate::import`; the panel comment test now expects the account (`native-account`) as the event actor rather than the display name `Pat`; the old agent-record refusal text is now the R2 text.
- `action.rs`, `contribution.rs`, `panel_history_snapshot.rs`, `check.rs`, `deliver.rs` unit tests: pass a test Actor.
- `apps/solidcraft/src/assistant_web/goal_tests.rs`: pass a test Actor to `finish_review` and legacy `deliver`.
- History readers: no subject changed; the only reader-visible expectation change is the native panel comment event actor using the account as the attributed actor instead of the display name.

## R5 loop

The two named recovery-archive tests together, 20 runs, 8 threads:
`cargo test -p solidcraft --bin intcad -- --test-threads=8 recovery_archive_multi_file_confirmation_uses_every_digest recovery_archive_rolls_back_the_first_file_when_the_second_replacement_fails` → 20/20 EXIT=0.
Every `recovery_archive_` test together, 20 runs, 8 threads: 20/20 EXIT=0. Both loops are in `p1-t10-fix1-green.log`. At RED, the broader loop failed 4/20 with `injected replacement failure at 1`.

## Final checks at `bee3abb`

- `cargo test -p intcad-project`: exit 0. lib 292 / 22 ignored; ticket_store 18; closure 12; commands 93 / 3 ignored; gate 40; git 107; goal 18; doc 0.
- `cargo test -p intcad-project --features test-support`: exit 0; commands 93, gate 41.
- `cargo test -p solidcraft --bin intcad -- tickets_ new_project_ record_ contribution_ requirement_ prefs_ delivery_ goal_`: exit 0, 148 passed.
- `cargo test -p solidcraft-mcp`: exit 0 (lib 1, ticket_write_hold 6).
- `cargo clippy -p intcad-project --tests -- -D warnings`: exit 0.
- `cargo check -p solidcraft -p solidcraft-cli`: exit 0.
- wasm (`cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown`): exit 0, existing 14 warnings.
- Full `cargo test -p solidcraft`: 432 passed, only the three known failures; exit 101 as expected.
- `git diff --check db460fd..HEAD`: exit 0.

The RED log is `p1-t10-fix1-red.log` at `781b633`: 10 command tests failed, 1 goal test failed, and the recovery-archive loop failed 4/20. The green log is `p1-t10-fix1-green.log` at `bee3abb` with the two loops included. The follow-up commit keeps the same test counts and adds the unknown-parameter checks to the actor-gated writes.

## CLI behavior after R1

Built and probed with a temporary Git project: `work_item.create`, `comment`, `restore`, `revert`, `migrate`, `integrate`, `publish`, `commit` and `measure_volume` all print `error: invalid parameters for '<id>': sign in to record Work Items`. `list` and `open_decisions` return results; `gate` reports the goal state; `init` reports the missing confirmation; `recover` returns an empty recovery list; `fetch` reports the missing remote. All without a sign-in refusal. No account source or `--agent` option was added; the usage text still says the CLI has no signed-in account.

## Concerns

1. The native panel definition routes now attribute an agent host honestly but do not run `policy::authorize`; the panel is not an agent route in the UI (its Host has `agent: None`), and the review asked for attribution there, not policy. A future agent panel route should add the policy call.
2. `work_item.commit` appends the actor trailers after the writer's `Work-Items-Action` line so the actor stays in the final paragraph. The action line is still read by existing recovery code; only the trailer order changed.
3. The panel's delivery-change undo/restore route (`panel_history_change.rs`) was not changed: it writes model files, not an `item.json` or an event file, so the R3 trailer rule does not cover it. If the lead wants every panel undo/restore commit attributed too, that is a small additional append.
4. The native panel's legacy goal closure is still person-oriented evidence, but it now records whichever actor the Host supplies; an agent Host would be recorded as an agent, not silently as a person.
5. `migrate::import` is now actor-required; test callers pass a test actor. The legacy `import` helper is no longer callable without an Actor anywhere in the tree.

---

# Fix round 2 — native panel attribution (re-review R3)

Status: **DONE** (the remaining Important is fixed; final answer on unattributed records below).

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `f2c04482ebc7a47f8652fe3c93f6c66912efb364` | Test native panel policy and trailer attribution |
| Fix | `0d83376e31cdffe0322a7d3d9be47d6fb5cea20f` | Attribute the native panel writes and share their policy |

## What changed

- `panel_history_change::Request` now carries `trailers` from the Host's shared `work_items::actor::actor(host)`. The undo message remains `Work Items: undo delivery <commit>` plus `Work-Items-Reverts: <commit>` and now ends with the actor trailers; the restore message remains `Work Items: restore one file from <commit>` and now ends with the actor trailers.
- `Panel::begin_delivery_change_preview` and `delivery_change_live` call `policy::authorize` with `Change::UndoDelivery` / `Change::RestoreFile`. An agent host is refused with `only a person can do this`; a person behaves as before.
- Policy gained `Change::StartContribution`, `Change::Integrate`, `Change::PublishTask` and `Change::Comment` (allowed for both actors) so the native routes and the commands share one rule set:
  - panel definition create/edit and add-volume now call `Change::Create` / `Change::Edit`;
  - panel comment calls `Change::Comment` (the store comment path already did);
  - `begin_contribution_start` calls `Change::StartContribution`;
  - comparison prepare and `Integration::finish_review` call `Change::Integrate`;
  - `publish_task` / panel integration publish call `Change::PublishTask`;
  - the native goal confirmation calls `Change::CloseGoal` with a `GateSummary` from the reviewed legacy evidence;
  - delivery confirmation (`Comparison::confirm_delivery`, `deliver_panel`) builds the Host's `Actor` and calls `Change::LegacyDeliver`, so an agent gets `an agent delivers a goal through deliver_goal`.
- `Comparison` now takes `&Actor` for prepare, publish and delivery confirmation; a person's reviewer label is unchanged (`account`), while an agent is recorded as the agent if a route is allowed.
- Person behavior is unchanged for every touched route; the new tests assert both the person result and the agent result.

## Tests

Added in `work_items_commands.rs`:
- `panel_undo_and_one_file_restore_name_the_person_and_refuse_an_agent` — real Git; person undo/restore commits parse to `Actor::human("reviewer")`; the undo message still contains `Work-Items-Reverts:`; the delivery history reader still marks the receipt undone; an agent host is refused on both with `only a person can do this`.
- `an_agent_panel_comment_is_allowed_and_attributed` — agent comment recorded with agent trailers and event actor `agent claude for fixture`; person comment unchanged.
- `an_agent_may_start_a_contribution_like_a_person`.
- The panel definition agent test now expects the agent add-volume to be refused by `Change::Create` (`an agent can only propose a requirement`) and a person add-volume to record unchanged.
- The panel delivery test now asserts the agent delivery confirmation is refused with `an agent delivers a goal through deliver_goal`; the person path is unchanged.
- The panel publication test publishes with an agent host (allowed) and then replays with a person host.
- `work_items_goal.rs`: `an_agent_closes_a_satisfied_legacy_goal_and_is_attributed`; the existing person legacy test is unchanged.

All existing panel/history readers pass; undo history still recognises the commits because `Work-Items-Reverts` remains in the message.

## Final checks at `0d83376`

- `cargo test -p intcad-project`: exit 0. lib 293 / 22 ignored; ticket store 18; closure 12; commands 96 / 3 ignored; gate 40; git 107; goal 19; doc 0.
- `cargo test -p intcad-project --features test-support`: exit 0; commands 96, gate 41.
- `cargo test -p solidcraft --bin intcad -- tickets_ new_project_ record_ contribution_ requirement_ prefs_ delivery_ goal_`: exit 0, 148 passed.
- `cargo test -p solidcraft-mcp`: exit 0 (lib 1, ticket write hold 6).
- `cargo clippy -p intcad-project --tests -- -D warnings`: exit 0.
- `cargo check -p solidcraft -p solidcraft-cli`: exit 0.
- wasm check: exit 0 with the existing 14 warnings.
- Full `cargo test -p solidcraft`: 432 passed, only the 3 known failures; exit 101 expected.
- `git diff --check db460fd..HEAD`: exit 0.
- The two-test recovery-archive loop (20 runs, 8 threads) is in `p1-t10-fix2-green.log`, 20/20.

## Answer: any path left that commits an item.json/event change without actor trailers?

**None through a command or native panel route.**

The audit:
- Commands: create/edit/comment/check/confirm/link/carry/open_decision/choose/set-target/close_goal/deliver_goal/measure_volume/migrate/integrate/integrate_publish/deliver/revert/restore/commit all append the actor trailers (or create no item/event change). `init` writes only the project baseline; `recover` restores design files or already-recorded objects; `fetch` writes remote-tracking refs, none of which is a new item/event record.
- Native routes: panel comment, definition create/edit/add-volume, goal closure, comparison candidate, integration publish (no new commit), delivery confirmation, and delivery-change undo/restore all append trailers; the undo/restore path now also enforces the person-only policy.
- `contribution start` creates a commit whose tree equals the task tip (only the contribution label trailer, no item/event change); `panel_third` creates a private scratch seed object, not a project ref; `action::restore_recovery_archive` restores design files only.
- `work_item.commit` by a person can still write an item/event path, but it appends that person's trailers and refuses forged `Work-Items-` lines; by an agent it refuses any path under `.intcad/`.

The only remaining way to write such a commit is an external Git client outside these commands/routes; that is outside the app's code paths and remains detectable by the person-authored guard.

## New concern

- Native panel `record_comment` now calls `policy::authorize(Change::Comment)` (allowed for both). If a later review adds a comment restriction, that variant is the single place to change it.

---

# Fix round 3 — contribution gating, legacy writers, person-only native closure/delivery

Status: **DONE** (all three review findings fixed; no item/event path without trailers remains).

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `120151ba3c918f41e4ed1156d55e331402cd7343` | Test contribution gating and remove legacy writer coverage |
| Fix | `0ffe1b3e6441bf5541246988cae6b67d2c9c1f4d` | Gate contribution starts and retire the legacy writers |

## 1. Contribution start is gated at the write

- `ContributionStartRequest` now carries the Host-derived `Actor`; `ContributionStartJob::run` passes it to `start_contribution`.
- `start_contribution(git, actor, plan)` (and its private `start_contribution_with`) calls `policy::authorize(actor, &Change::StartContribution { label })` under the writer lock, before the ref or worktree is created.
- The policy rule is new: an agent may only start a contribution whose label equals its own agent name (`an agent starts a contribution under its own name`); a person may choose any label.
- The start commit keeps `Work Items: start contribution` and `IntCAD-Contribution-Label: <label>` and now ends with `actor.trailers()` after that line.
- The misplaced policy call in `begin_contribution_plan` was removed; `begin_contribution_start` keeps an early check and passes the Actor into the job so the actual write is gated too.
- Test `an_agent_starts_a_contribution_only_under_its_own_name`:
  - through `begin_contribution_start`, an agent with label `agent work` is refused with the exact text, and no ref or folder is created;
  - a direct `contribution::start_contribution` call with the same wrong-label plan is refused too, proving the write itself is gated;
  - an agent with label `claude` starts, and `actor_of_commit` parses the agent from the start commit (label line preserved);
  - a person with label `person work` still starts and is recorded as the person.

## 2. Legacy unattributed writers removed

Chosen: **delete** `WorkItems::create` and `WorkItems::edit` from the production store. They had no production callers; the native panel uses its own definition path and the commands use `create_as`/`edit_as`. No `#[cfg]` alternative was needed.

Tests moved to `create_as`/`edit_as` with a test human actor:
- `desktop/crates/project/tests/work_items_git.rs`: `create_commits_a_definition_and_its_task_ref`, `existing_create_still_bases_on_head_for_the_panel` (renamed behavior now asserts the human actor), `discovery_groups_every_tip_and_refuses_to_choose_between_different_ones`, `editing_an_item_preserves_unknown_members_and_checks_the_seen_tip`, `a_comment_is_one_event_file_and_a_duplicate_action_adds_nothing`, `delivery_adds_a_receipt_that_can_be_removed_to_prove_the_candidate`, `initialization_commits_the_pending_project_files_on_existing_history`, `initialization_refuses_unrelated_changes_on_existing_history`, `a_check_records_its_inputs_and_stales_only_when_an_input_changes`, `named_branches_round_trip_over_a_standard_remote_without_forcing`.
- `desktop/apps/solidcraft/src/assistant_web/new_project_tests.rs`: the two `WorkItems::create` fixtures now call `create_as` with a test actor.
- `desktop/apps/solidcraft/src/assistant_web/work_items_contribution_tests.rs`: the delivery fixture now calls `create_as` with a test actor.

No production code can now call an unattributed item-definition writer.

## 3. Native legacy goal closure and delivery confirm are person-only

- Policy gained `Change::NativeGoalClosure` and `Change::NativeDeliveryConfirm`, both `require_person`.
- The synthesized `GateSummary` path for the native legacy goal closure was removed; `begin_goal_confirmation` now refuses an agent with `only a person can do this` and leaves a person's behavior unchanged.
- The native delivery confirmation uses `Change::NativeDeliveryConfirm`, so an agent gets `only a person can do this` there as well. The command `work_item.deliver` keeps the legacy `an agent delivers a goal through deliver_goal` text; agents close/deliver only through `close_goal`/`deliver_goal`, which run the real gate.
- Tests: `an_agent_cannot_close_a_legacy_goal_through_the_panel` expects the refusal; the panel delivery test expects the same text for an agent while the person path is unchanged.

## Corrected audit of commit-creating calls

Calls that write an `item.json` or event file and now carry actor trailers:
`create_as`, `edit_as`, `comment` (store and panel), `check::record_report`, `check::measure_volume`, `confirm_requirement`, `link_requirement`, `carry_requirement`, `open_decision`, `choose_decision`, `set_delivery_target`, `close_goal`, `deliver_goal`, delivery receipt commits, `migrate` item and receipt commits, integration candidate commits, `revert`, `restore`, `work_item.commit`, panel definition create/edit/add-volume, panel goal closure, panel delivery-change undo/restore.

Calls that create commits but author no item/event change (and therefore are intentionally not item-record attribution):
- `contribution start`: the start commit has exactly the task tip's tree and only the contribution label trailer plus the actor trailers now.
- `panel_third` third-result scratch seed: a private object, not a project ref, with an empty parent list.
- `init`: project baseline/manifest commit; no item/event file.
- `record_saved` / `record_current`: design-file adoption commits, not item/event files.

`record_saved` and agent-attributed saves: the ruling says an agent-session save must carry agent trailers. **Not implemented in this round**: `record_saved` is called from `crates/ui-egui/src/save_job.rs` inside `run_snapshot` on a `RecordTask` that carries only `root`, `path`, `generation` and the snapshot; no `Host`/`Actor` is in that task, and `after_save(app, capture)` has `app.tickets.host` but does not thread the actor. Implementing it needs the `RecordTask`/`run_record_task`/`run_snapshot` boundary and both `record_saved` retry calls to carry an `Option<Actor>` (or the Host's actor) into the adoption message. That is Plan 2's agent-save work; recorded here so it is not claimed as done.

## Final checks at `0ffe1b3`

- `cargo test -p intcad-project`: exit 0. lib 293 / 22 ignored; ticket store 18; closure 12; commands 96 / 3 ignored; gate 40; git 107; goal 19; doc 0.
- `cargo test -p intcad-project --features test-support`: exit 0; commands 96, gate 41.
- `cargo test -p solidcraft --bin intcad -- tickets_ new_project_ record_ contribution_ requirement_ prefs_ delivery_ goal_`: exit 0, 148 passed.
- `cargo test -p solidcraft-mcp`: exit 0.
- `cargo clippy -p intcad-project --tests -- -D warnings`: exit 0.
- `cargo check -p solidcraft -p solidcraft-cli`: exit 0.
- wasm check: exit 0 with the existing 14 warnings.
- Full `cargo test -p solidcraft`: 432 passed, only the 3 known failures; exit 101 expected.
- `git diff --check db460fd..HEAD`: exit 0.
- The two-test recovery-archive loop (20 runs, 8 threads) is in `p1-t10-fix3-green.log`, 20/20.

## Answer: item/event path without actor trailers?

**None through a command or native panel route.** The only remaining item/event-adjacent gap is `record_saved`, which writes design files (not `item.json`/event files) and lacks the Host actor in its worker; it is explicitly left for Plan 2 and does not invalidate the item/event claim.
