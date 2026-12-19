# Plan 2 Task 3 — foundation integration rehearsal

**DONE_WITH_CONCERNS.** Local-only rehearsal on `rehearsal/p2t3-foundation` in `intcad-client-wi-p2t3`, clean at `709f3df2ea7a5ac37782f68e2e180dfda95a5267`. No unresolved integration design question. The host has only the supplied known failures; the unmodified agent parent's default-mode tests cannot be listed because of its two ungated test-support callers.

- Agent parent: `f405cce1fc6a304461d8a8b8b4b70b10813bb80f`
- Foundation parent: `b06959f08c5d40ff8fb38f1500fae789ac99c330`
- Merge base: `db460fd480362f33ed3240addb3ec46bcdffc98e`
- Rehearsal merge: `37e1bbfce323635fcd15c92e06efead6b0b392c2`, with the agent and foundation parents in that order.
- Follow-ups: `e8706ae` adapts foundation fixtures to actor-aware APIs; `0071eeb` corrects the human actor constructor; `0014537` gates two agent-parent tests; `e0e17ec` extends the foundation error fixture to the agent variants; `4b9dbd0` switches the agent measurements to the foundation spawn counter; `35b99f6` adapts three runtime fixtures; `d714acb` adapts host read fixtures; `709f3df` groups the source and task-ref pins of a gated delivery.

## Replay

Use a clean checkout of the agent revision and the final reviewed foundation SHA. Use `git merge --no-ff --no-commit <foundation>` with rerere enabled. Inspect the resolutions against the actual new foundation diff; rerere recorded all nine preimages/resolutions, before the semantic compile fixes. Apply the recorded adaptations, verify the seven drifted inventory rows (and any newly drifted rows), and build and test the two-parent result. Do not advance to budgeting as part of this step.

## Textual conflicts

27 hunks across 9 files (in original marker order). Project file paths below are under `desktop/crates/project/src/work_items/` unless specified otherwise.

| File / hunk | Agent parent | Foundation parent | Resolution |
| --- | --- | --- | --- |
| `action.rs` 1 | String refusal and structured reviewed-tip movement | Typed refusal | **CERTAIN:** retain typed refusal and structured `RefMoved`. |
| `action.rs` 2 | Display movement with expected and found tips | Display typed refusal details | **CERTAIN:** retain both display paths. |
| `action.rs` 3 | Generic API delegates to CAS-capable API | Generic API obtains lock and delegates to held helper | **CERTAIN:** one underlying held CAS helper, invoked through the agent wrapper. Keep foundation checkout admission. |
| `action.rs` 4 | Forward expected tip | No expected parameter | **CERTAIN:** pass optional reviewed tip. |
| `action.rs` 5 | Held API explicitly takes expected tip | Held API for foundation edit | **CERTAIN:** use the held CAS variant for both. |
| `action.rs` 6 | Expected-tip parameter | No parameter | **CERTAIN:** retain the optional parameter. |
| `mod.rs` 1 | Edit and closure/delivery hooks | SHA-256 test helper | **CERTAIN:** export both. |
| `mod.rs` 2 | Edited/Confirmed and agent goal closure interfaces | Typed page error exports | **CERTAIN:** export both. |
| `panel.rs` 1 | Goal closure and evidence readback | Goal publication job/completion | **CERTAIN:** expose both APIs; the existing foundation owner still launches publication. |
| `panel.rs` 2 | Actor policy for undo/restore | Typed sign-in refusal | **CERTAIN:** both, with `PersonOnly` for the policy denial. |
| `panel.rs` 3 | Compare actor label on completion | Return typed sign-in or context change | **CERTAIN:** typed lookup then compare actor label and pinned goal. |
| `panel.rs` 4 | Retain actor for confirmation | Typed account mismatch | **CERTAIN:** return typed refusal while keeping the actor. |
| `panel.rs` 5 | Authorize native closure | Typed missing-project refusal | **CERTAIN:** both, with `PersonOnly` for the policy denial. |
| `panel.rs` 6 | Check captured actor label | Return typed refusal from worker admission | **CERTAIN:** compare label and return typed error. |
| `panel.rs` 7 | Capture actor for contribution start | Typed contribution admission errors | **CERTAIN:** both. |
| `panel.rs` 8 | Enforce agent contribution-label policy | Open operation-scoped Git and type errors | **CERTAIN:** both. |
| `panel.rs` 9 | Actor-authorized comparison preparation | Typed read-only error mapping | **CERTAIN:** prepare with actor, retain read-only mapping. |
| `panel.rs` 10 | Actor-authorized delivery confirmation | Typed comparison errors | **CERTAIN:** confirm with actor and typed refusals. |
| `panel.rs` 11 | Actor-authorized publication, including review ownership downstream | Typed publication error mapping | **CERTAIN:** publish with actor and retain mutation error mapping. |
| `panel.rs` 12 | Definition recorder takes `&Actor` | Typed close-comparison refusal | **CERTAIN:** both. |
| `panel.rs` 13 | Requirement recorder takes `&Actor` | Typed close-comparison refusal | **CERTAIN:** both. |
| `panel_compare.rs` 1 | Confirm reviewing actor by label | Typed insufficient readiness / sign-in refusals | **CERTAIN:** both. |
| `panel_definition.rs` 1 | Attributed records | Operation-scoped Git | **CERTAIN:** both. |
| `panel_goal.rs` 1 | Shared complete-local-evidence check | Separate bounded shallow/partial/promisor checks | **CERTAIN:** the shared check already caps pack inspection at 4096 and refuses incomplete evidence. |
| `store.rs` 1 | Definition identity/kind and actor policy, attributed message and requirement carries | Seen-tip compare under a writer lock | **CERTAIN:** early stale rejection, authorize against immutable pinned bytes, repeat exact comparison under the shared writer lock before the expected-old ref update. No nested lock on carries. |
| `store.rs` 2 | Agent interleaving hooks and store tests | Foundation pre-lock interleaving hook | **CERTAIN:** retain both hooks at their distinct test boundaries and preserve all tests. |
| `desktop/crates/project/tests/work_items_commands.rs` 1 | Appended agent command tests | Appended remote inspection and checked-out task mutation tests | **CERTAIN:** concatenate, preserving the `#[test]` on each side. |
| `desktop/crates/ui-egui/src/tickets.rs` 1 | Session tick and immediate queued reload | Guarded current-checkout reload pump | **CERTAIN:** tick the session and invoke only the foundation reload pump. |

`desktop/SOURCES.tsv` merged without markers; the rehearsal recomputed seven working hashes (`apps/solidcraft-cli/src/main.rs`, `crates/ui-egui/src/{lib.rs,tickets.rs}`, `crates/project/src/project/tickets.rs`, `crates/project/tests/ticket_store.rs`, `crates/mcp/src/document_guard.rs`, `crates/mcp/tests/ticket_write_hold.rs`). Frozen hashes, dispositions and rights are unchanged relative to foundation. Assistant Web sources and `dist/` merged without markers and were identical to foundation.

## Semantic conflicts

First production compile found seven errors:

- `contribution.rs:308`: policy denial called the old string-only `refused`; pass `ContributionLabel`.
- `panel.rs:978,984`: history-change confirmation used string-only refusals; pass `SignIn` and `PersonOnly` to the foundation constructor.
- `panel.rs:1888,2392`: comment rejection passed a string to the foundation typed error; use `SignIn` and `PersonOnly` respectively.
- `situation.rs:1138,1152`: foundation mappings did not cover agent `StoreError::{Refused,Mismatch}` or `ActionError::RefMoved`; map to `Refused`, `ProjectUnusable`, and `Changed` respectively.
- `action.rs`: a failed expected-old update now maps to `RefMoved` if rereading the ref confirms it moved. Other failures retain the original Git error.

First test compile, both feature modes on the merge commit:

- `contribution.rs:1032`: foundation's fixture uses the old two-argument `start_contribution`; pass the fixture's human `Actor`.
- `panel.rs:3749`, `panel_goal.rs:1704,1740`, and `panel_history_change.rs:1054,1218`: foundation's fixture initializers lack the agent `Request::trailers`; pass trailers from `Actor::human` for the same fixture account. The initial follow-up used the nonexistent `Actor::person`; `0071eeb` corrects it.
- `desktop/crates/project/tests/work_items_git.rs:3726–3743`: the foundation race test calls the former unattributed `create` and `edit`. The follow-up uses `create_as`, `edit_as`, and `Edited::commit`, retaining the fixture's competing writer and assertions.
- `desktop/crates/project/tests/page_error_summary.rs:304,311,324,344`: foundation's exhaustive notices test lacked the agent `FormatError::Duplicate`, `StoreError::{Refused,Mismatch}` and `ActionError::RefMoved`. Add cases to the fixture samples and exhaustive matches, retaining all original assertions (`e0e17ec`).
- `git.rs`, `work_items_commands.rs`, `work_items_gate.rs`: the two parents added independent total-spawn counters. Agent tests now call the foundation `test_spawn_count` and `reset_test_spawn_count`; the same counter also counts the unscoped version probe that the agent counter had included. Foundation's subset counter for budgeted spawns stays separate as intended. No production budget or test threshold was changed (`4b9dbd0`).
- `desktop/crates/project/tests/work_items_commands.rs:7663,7697`: `remote_only_item_inspect_reads_events_from_the_fetched_tip` and `task_mutations_refuse_a_checked_out_task_branch` used the foundation's anonymous command fixture. Use `signed_in("alice")` to reach the same ref assertions through the agent parent's authenticated command boundary (`35b99f6`).
- `desktop/crates/project/tests/work_items_commands.rs:1033`: `panel_definitions::an_agent_host_is_recorded_as_the_agent_in_every_definition_route` inspected a string error. Read the same assertion text from the foundation `PageError.details` field (`35b99f6`).
- `desktop/apps/solidcraft/src/assistant_web/work_items_read_tests.rs:69,144`: two foundation host read fixtures called the former `WorkItems::create`; use `create_as` with the fixture's human account (`d714acb`). First host attempt failed in test compilation; see `p2-3-rehearsal-host-fixture-errors.log`.
- `deliver.rs:198`: Clippy found the existing eight-argument gated delivery helper. Pass the gated goal's accepted source tip and guarded task refs together as `GoalDeliveryPins`; ungated callers keep the frozen source tip. This keeps the existing lock, pin checks and journal publication path (`709f3df`). See `p2-3-rehearsal-clippy-delivery-pins.log`.

Two agent-parent defects prevented a default-mode project test build: `desktop/crates/project/tests/work_items_commands.rs:6371` imports test-support-only spawn counter aliases in `window_contract_provenance_bounds_history_and_spawns`; `desktop/crates/project/tests/work_items_closure.rs:1389` uses a test-support-only publication hook in `window_contract_provenance_refuses_a_task_moved_during_delivery`. Both were unguarded in the agent parent. `0014537` gates exactly these tests on `test-support`, preserving their assertions and keeping the hooks out of production builds.

## Ruling: lost acknowledgement

**CERTAIN after controller ruling.** Git took the foundation's intentional replacement in `panel_history_change.rs`. Both test sources use the same off-checkout target `refs/heads/history-change-test`, publish a real ref update, inject `DefinitionRefError::PossiblyCommitted` after Git succeeds, then verify the target resolves to the new commit.

- Agent `f405cce1`, line 884: `panel_delivery_change_lost_ack_remains_uncertain_after_real_ref_publication` requires `DeliveryChangeOutcome::Uncertain`.
- Foundation `b06959f`, line 1137: `panel_delivery_change_lost_ack_is_recorded_after_a_fresh_ref_check` requires `DeliveryChangeOutcome::Recorded`.

The old test existed at `db460fd` and never changed on the agent branch; foundation `877eaec` superseded it to fix a Windows undo incorrectly reported as possibly recorded. Keep `Recorded` when a fresh bounded read proves the exact off-checkout ref was installed, `Uncertain` when it cannot prove that, and the foundation's journal/checkout verification for checked-out publication. Cost if wrong: the off-checkout write is reported as recorded after an exact reread, which is true by construction. No test assertion was edited. The old name is a supersession, not a disappeared agent test.

The duplicate complete-local-evidence checks had no remaining design conflict: the shared check preserves the partial/shallow/promisor refusals and the foundation's pack-scan limit. No second journal, publication worker or reload pump was introduced.

## Verification

All evidence logs are next to this report, named `p2-3-rehearsal-*.log`. Cargo used the requested shared target and checkout-specific paths. Interrupted runs from the first milestone were discarded; the resumed run waits for the shared Cargo lock. The plain project suites and MCP passed before the final delivery-pin adaptation. Later shared-target reruns after the parent list builds picked up incompatible library artifacts: project integration tests saw foundation signatures and missing agent modules; two MCP write-hold tests instead attempted to connect to `127.0.0.1:0`. The contaminated runs are retained as `*-shared-cache.log`. Retry with a package-local test profile override (`--config profile.test.package.<crate>.incremental=false`) and refresh only this checkout's relevant `src/lib.rs` mtime so the library is rebuilt. The shared target, offline lockfile, assertions and sources are unchanged by that workaround.

| Command | SHA | Result |
| --- | --- | --- |
| `cargo check -p solidcraft -p solidcraft-cli` | `709f3df` | Passed, exit 0, 11 s. One existing foundation unused-assignment warning in `tickets/goal.rs:538`. |
| `cargo test -p intcad-project` | `709f3df` | 672 passed, 0 failed, 26 ignored; exit 0, 44 s. Total includes one doctest and excludes fixture subprocesses counted by their parent tests. |
| `cargo test -p intcad-project --features test-support` | `709f3df` | 678 passed, 0 failed, 26 ignored; exit 0, 79 s, same counting method. |
| `cargo test -p solidcraft-ui-egui --test window_work --test locale_ids --test web_text_order --test account_entry` | `709f3df` | 114 passed: `window_work` 14, `locale_ids` 7, `web_text_order` 13, `account_entry` 80; no failures or ignores, exit 0, 47 s. |
| `cargo test -p solidcraft-mcp` | `709f3df` | 7 passed, no failures or ignores; exit 0, 17 s. |
| `cargo test -p solidcraft` | `709f3df` | 580 passed, 3 failed, none ignored; exit 101, 125 s. Exactly the three known parent failures listed below. |
| `cargo clippy -p intcad-project --tests -- -D warnings` | `709f3df` | Passed, exit 0, 69 s. |
| `cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown` | `709f3df` | Passed, exit 0, 23 s. |
| Project `cargo test ... -- --list` union, both modes | Parents / `709f3df` | With `test-support`: 646 agent + 493 foundation, 705 unique names, 704 merged. No missing test: the sole absent name was superseded by foundation `877eaec`, as ruled above. Default: all 492 foundation names present among 698 merged names; the exact agent parent default list does not compile. Both formerly ungated agent tests appear and pass with `test-support` on the merge. Comparison exit 0. |
| Inventory audit | `709f3df` | Exit 0: 1,319 rows, 1,316 checked, `stale=0 verbatim_changed=0`; 1 s. |
| `python3 tests/test_product_attribution.py` | `709f3df` | 14 passed, exit 0; under 1 s. |
| Assistant Web bundle `--check` | `709f3df` | Exit 0: all 6 generated files match the source build; 1 s. No regeneration was required. |

Host failures matched the supplied parent baseline by exact name:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

The runtime comparison keys names by Cargo test target as well as full test name. The exact parents were built from local `git archive` snapshots: agent default 20 s (exit 101), agent test-support 48 s, foundation default 33 s, foundation test-support 45 s. Final merge lists rebuilt the correct checkout, default 45 s and test-support 39 s. See `p2-3-rehearsal-project-test-union.log`.

Timing (CST): preflight and textual/compile resolution 15:34:23–15:38:47 (~4m24s); initial fixture adaptation and acknowledgement discovery through ~15:41:30 (~2m43s); resumed after the ruling at 15:46:54 and project-suite adaptations completed at 15:50:39 (~3m45s). First full verification and exact parent lists ran from ~15:50:39 to ~16:01, overlapping report work and the host/Clippy fix commits at 15:59:18. Final verification and cache-isolated repetitions completed at ~16:11:20; per-command elapsed times include Cargo lock waits. Parent snapshots and log scripts remain under the checkout's ignored `target/`. The branch and report were retained locally for the real integration; no other checkout was modified and nothing was pushed.

## Likely replay hotspots

- `desktop/crates/ui-egui/src/tickets.rs`: preserve the native publication pump and guarded reload; reinsert `work_items_session::tick` once in the owner tick.
- `desktop/crates/ui-egui/src/tickets/work_items_record.rs`: identical to foundation. Recheck publication ownership, recorded-needs-recovery acknowledgment and original checkout before adapting any actor/session caller. Keep a single worker path.
- `desktop/crates/project/src/work_items/situation.rs`: remap the agent `StoreError` and `ActionError` variants if the taxonomy or pattern matches change. Keep read-only failures out of recovery classification.
- `desktop/packages/assistant-web/src/tickets/ErrorNotice.tsx`: identical to foundation. Retain foundation error rendering and rerun the web bundle check after merging source changes.
- `desktop/crates/ui-egui/src/new_project_baseline.rs`: identical to foundation. Rerun baseline tests and check that native baseline lifecycle edits preserve the current account and project identity.
