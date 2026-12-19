# Plan 2 Task 3 — integrate final-reviewed foundation

Branch `feat/work-items-agent-first-p2t3` in `intcad-client-work-items-t2fix`.
Merge `0ff188b6`, first parent `f35365dba1e238584957dc056154d3ae4cff0a2b`,
second parent `43c57e2e8b30dd3007279ad133f1fb4aef076d83`, base `db460fd`.
The original agent branch was not moved.

## Merge and replay

`git merge --no-ff --no-commit 43c57e2e...` produced 16 conflicted files. Rerere
reused `panel_goal.rs` and recorded the other 15 resolutions. The rehearsal
established the baseline intent for the recurring conflicts:

| File | Hunk resolutions, including changes since rehearsal |
| --- | --- |
| `desktop/SOURCES.tsv` | Six hash/disposition conflicts resolved by the foundation union helper and a final pass over every working hash. Preserve frozen hashes and parent rows. |
| `mcp/src/document_guard.rs` | Keep the final foundation's single `command::RECORD_COMMANDS` classifier and wrapper detection. |
| `mcp/tests/ticket_write_hold.rs` | Keep both branches' wrapper/transport coverage; concatenate the two pairs of appended test groups. |
| `project/src/command/work_items.rs` | Keep foundation typed Git/store imports and the agent kinds, actor and gate imports. |
| `work_items/action.rs` | First six use the same held CAS integration as rehearsal; retain final foundation checkout/admission guards. Three replacement-fault hunks use foundation's single-use, thread-local hook. Combine the actor fixture and its new fault isolation test; preserve the new rollback/typed failure assertions with an attributed migration. |
| `work_items/contribution.rs` | Thread the agent actor through the foundation tracked worker and retain the begin/verify callbacks. |
| `work_items/deliver.rs` | Keep foundation tracked publication, typed `Undone` result, target archive/checkout admission and safe write-set checks. Extend the held helper with gated goal source and task pins; keep the actor and trailers. Combine the owning fixture with both branches' tests. |
| `work_items/mod.rs` | Retain test hooks, the foundation minimum transaction Git level and typed exports, and agent closure/store exports. |
| `work_items/panel.rs` | Same actor/typed-refusal joins as rehearsal; new comparison publication and confirmation wrappers delegate to foundation outcome APIs and retain the target recovery hold. |
| `work_items/panel_compare.rs` | Supply attributed actor to foundation's typed confirmation and bool publication outcomes; an already published receipt is still a replay. |
| `work_items/panel_definition.rs` | Actor-aware entry point uses the foundation operation handle; owning fixture returns its guard. |
| `work_items/panel_goal.rs` | Rerere shared local evidence resolution; adapt added requests to actor trailers. |
| `work_items/store.rs` | Keep foundation index rollback helpers and typed Git dependency; exact locked CAS for the attributed write; preserve both distinct race-fixture hooks. |
| `tests/work_items_commands.rs` | Keep signed-in fixture hosts, foundation rollback/edited error assertions, and concatenate both branches' appended tests. |
| `tests/work_items_git.rs` | Foundation now refuses a review of an already reachable, undone source at review creation. Keep its typed refusal and unchanged-HEAD assertion with the attributed API. The agent only changed the call signatures in the old fixture. |
| `ui-egui/src/tickets.rs` | Keep the foundation frame helper, picture callbacks and guarded reload pump. Tick `work_items_session` from that same owner path. |

The controller's acknowledgement ruling still applies: bounded proof of the exact
off-checkout ref yields `Recorded`; unproved outcomes are `Uncertain`, and
checked-out writes still need checkout/journal verification.

## Semantic adaptations

- First production compile (`p2-3-merge-check-red.log`) found six diagnostics:
  `panel.rs:1060,1066,2075,2598` used the old string error API and
  `situation.rs:1347,1361` omitted agent variants. Use foundation typed refusals
  and map a proved ref move to `Changed` (`5fbc186f`). Native production check passed.
- Project test compile (`p2-3-merge-project-red.log`) exposed new foundation
  migration, create, contribution-start, review, delivery, undo and restore
  fixtures using unattributed APIs. Use the same account as a human `Actor`,
  retain the byte/index/status rollback assertions, and supply human actor
  trailers to every goal and delivery-change request initializer. Fix borrowed
  scratch paths by retaining `Temp` in the check/store fixtures and in the
  closure/gate fixture structs. Extend the exhaustive notice samples for the
  agent error variants. Gate the two original test-hook callers on `test-support`
  without changing their assertions (`dcd0156e`).
- The threaded history fixture is now a `HistoryPanel` owning its `Temp`;
  destructure that type in the two appended agent tests. The native read worker
  fixtures create tickets using `create_as` with their test account (`81b5ff00`).
  `a8883b1f` closed the appended agent fixture body before the foundation tests.
- The first native host test compile (`p2-3-baseline-host-tickets_.log` on
  `a7f8dd10`) found six obsolete calls in `assistant_ticket_writes_tests.rs` and
  `assistant_web/work_items_record_tests.rs`. Pass the original fixture accounts
  as `Actor`s to `create_as`, `comment` and `finish_review` (`e7fd91f5`).
- The full host run then found that the signed-out read fixture still assumed
  `work_item.gate` and `work_item.open_decisions` were unregistered. They are
  now registered in Project, and the guarded generic route correctly returns
  `UNSUPPORTED_CAPABILITY` while the unguarded Engine route remains unknown.
  `7c49c71b` puts those two reads in the existing exact guarded-unsupported
  assertion; the fixture still proves that they do not change the project.
- `a7f8dd10` removes the duplicate agent total-spawn counter and uses the
  foundation one (including the version probe). Delivery history shares the
  complete-local check with gate, close and deliver; the foundation's shallow
  cache is reused on the operation handle, unreadable results fail closed, and
  the history cap remains a typed `ReadLimited`.

## Binding checks and baseline

- `p2-3-merge-audit.log`: exact union of 1,323 ledger paths; 111 Git tests, 122
  command tests, and 7 goal module tests have no duplicate test function names.
- Inventory: 1,320 files checked, `stale=0 verbatim_changed=0`. Attribution
  including the full-row test: 15 passed. GitHub contract tests: 16 passed.
  Vendor notices and unchanged foundation bundle: passed.
- The project baseline passed both feature modes before Task 3's budget changes.
  `command::tests::every_record_command_is_classified` and
  `scratch_directory_guards_are_bound_before_their_paths_are_used` passed.
- Runtime union at `7c49c71b`, keyed by Cargo target and test name
  (`p2-3-test-union.log`): default 641 agent + 533 foundation = 741 unique,
  739 merged; `test-support` 646 agent + 535 foundation = 748 unique,
  746 merged. Both exact parent lists succeeded in both modes. The two
  supersessions below account for every name absent in either mode.
- Expected name supersessions: the old lost-ack test (`877eaec`) and the base
  path test `safe_path_refuses_platform_prefixes_control_and_git_components`
  (`da4b4f58`, replaced by `windows_unsafe_names_and_other_unsafe_path_components_are_refused`).
  In each case the agent parent did not edit the test body. The replacement path
  test keeps the original allowed/refused path cases except the intentional
  stricter portable rule: a colon is no longer accepted even on Unix.

| Baseline | Result |
| --- | --- |
| Project default | 712 passed, 0 failed, 27 ignored, including 1 doctest |
| Project test-support | 719 passed, 0 failed, 27 ignored, including 1 doctest |
| Native application and CLI cargo check | Passed |
| UI selected tests | 123 passed (account 80, locales 8, web order 14, notices 4, window work 14, recovery guard 3) |
| MCP | 13 passed |
| Host targeted groups | `tickets_` 123; `record_` 142 (+1 ignored); `assistant_ticket_writes` 58; `assistant_web::goal_tests` 151; `assistant_web::work_items_record_tests` 128 (+1 ignored); `assistant_web::work_items_read_tests` 14. All passed. Groups overlap by name. |
| Whole host at `e7fd91f5` | 785 passed, 5 failed, 1 ignored. The three rehearsal baseline failures were nav bridge texture drop, fresh black preferences, and fullscreen/undo. `a_signed_out_assistant_still_reads_tickets_and_work_items` is adapted in `7c49c71b`. `keyring_store::tests::account_namespace_is_exclusive_until_its_owner_releases_it` failed in the parallel suite but passed alone from the same binary; source unchanged from both integration parents. |

## Task 3 spawn budgets

- Tests-only `c456366a`; `7e99d8f8` corrected the fixture to send the target
  commit ID rather than the branch name. RED at clean `7e99d8f8` is
  `p2-3-window-budget-red-pins.log`: oversized event history was returned
  without a typed limit, 50-item close used 303 spawns, and delivery used
  315 (12 items) / 693–695 (50).
- `4ba952c9`: batch raw Git blobs and object kinds, retaining exact modes;
  use operation-bounded gate/close/deliver/inspect/open-decision reads; return
  the typed limit without a partial event list. While publishing, batch
  checkout tree entries and raw bytes and verify installed bytes against the
  journal on the same paths as before. Large publication payloads that do not
  fit the bounded batch keep the existing individual exact reads. This reduced
  50-item delivery to 340 spawns (`p2-3-window-budget-green.log`).
- `b2ddfd73`: send ref pins as individually NUL-framed fields in the same Git
  transaction (`no-deref` per ref). Git validates every pinned name and object
  as part of that transaction; the selected ref still uses expected-old
  update semantics. Query Git's checkout attributes in one bounded batch:
  only paths with all six conversion attributes unspecified (and pinned LF,
  `autocrlf=false`) use raw bytes directly; configured paths, attribute changes
  or an unproved batch still use the original exact filter probe. Preserve the
  deployment journal, exact ref, index, and checkout verification.

- `c04c7fde`: bound delivery receipt history and linked-goal discovery; the
  latter only rereads candidate goal definitions and unreadable references.
  The actual confirmation and its carry result still report any skipped
  goals. After a failed expected-old update, classify a proved move with the
  existing typed stale-ref path using the single final probe. If the new
  ref is unproved or at the attempted commit, keep the underlying error.
- `9f2ec4db`: keep the two scratch guards bound in fixtures without unused
  variable warnings. `c765e765` refreshes the provenance hash after the host
  guard fixture adaptations.

Measured counts from `p2-3-window-budget-final.log`. Native and simulated
200 ms/spawn yielded the same passing counts at both sizes:

| Items | Gate | Inspect | Open decisions | Close | Deliver | Confirm (two linked goals) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 12, RED (0 ms/spawn) | 96 | 44 | 17 | 151 | 315 | 90 |
| 50, RED (0 ms/spawn) | 210 | 158 | 55 | 303 | 693 | 166 |
| 12, GREEN | 84 | 34 | 19 | 125 | 191 | 80 |
| 50, GREEN | 123 | 111 | 57 | 165 | 240 | 118 |

Both budget tests passed. The deliberately oversized event history returns
`StoreError::Git(GitError::ReadLimited)`, with no returned event list.

Post-budget verification: Project default 712 passed; Project `test-support`
721 passed (including both budget tests); each mode had 27 ignored and no
failures. Strict project Clippy and native app/CLI check passed. On `c765e765`,
inventory is clean (`stale=0 verbatim_changed=0`) and all 15 attribution tests pass.
The post-budget native goal host group (151 passed), recording host group
(128 passed, 1 ignored), and wasm UI check also passed.

## Replay and follow-up

For a foundation descendant of `43c57e2`, preserve this integration and merge
the supplied descendant as a second local merge. In `control.rs`, retain the
foundation's billing settlement and cancellation behavior along with the
agent's original window/session identity. In `desktop/SOURCES.tsv`, recompute
working hashes after resolution and retain the union; the assistant ticket
write-test row now also needs the merged working hash. Re-run account,
control, billing, and sign-in/Assistant guards on the descendant merge.

No integration design ruling remains open against `43c57e2`. The three known
host failures remain, and the keyring lock failure was isolated to the
parallel baseline run.

## Replay onto 11d9d68

Second local merge `cf83e98e1a597df695a5f73e306cba39a9710ee2`, parents
`c765e7657e221ceacd32034b2b0b083a769a6835` and
`11d9d686a66ac61beac8f0d1fc3878ca969c8c19`. The second parent is a descendant
of `43c57e2`. No conflicts or manual conflict resolutions. Verified that:

- `desktop/crates/ui-egui/src/control.rs` matches `11d9d68` byte for byte.
  The billing release and settlement paths still check the captured scope and
  billing-source identity, stop renewal on cancellation, and keep #186's
  operation/capability/outcome log lines.
- `desktop/crates/ui-egui/src/work_items_session.rs` and `tickets.rs` match
  `c765e765` byte for byte. The window reads the live project, copy, and
  account when admitting a session lease. The #181 restore starts unsigned;
  a recovery-choice failure remains unsigned even if a display label survives.
  `tickets::pass_host` does not expose that label as an account, and the
  native writer additionally checks revocation.
- `desktop/SOURCES.tsv` is the exact 1,324-row parent union. Recomputed every
  existing-file hash; the automatic result needed no further corrections.
  No changes to the original agent branch or generated web bundle.

Verification logs: `p2-3-replay-*.log`, all attributed to the committed replay
tree. No design rulings needed from the replay itself.

| Replay check | Result |
| --- | --- |
| Native app/CLI `cargo check` | Passed |
| Native account crate and host account filter | 26 and 210 passed, respectively |
| Account/UI integration filters | 113 passed: account entry 84, locale IDs 8, notice wording 4, window work 14, recovery guard 3 |
| `--test billing_log` | 1 passed |
| Host sign-in / Assistant / Tickets filters | `tickets_signed_out_tests` 19, `assistant_ticket_writes` 58, `tickets_` 123; all passed (filters overlap) |
| Host `control` filter | Parallel run: 53 passed and `control_server::tests::guarded_control_capability_is_additive_and_pending_preserves_metadata` failed when the process-wide `partTickets` switch changed during the test. Serial rerun: 54 passed with all assertions intact. This test also passed in the whole-host run. |
| UI library `control::` unit filter | Could not compile: `src/account/tests.rs` and `src/agent_chat/predict_tests.rs` are absent in both parents. The host control filter and standalone billing test ran; no missing module was removed or stubbed. |
| Project, default / test-support | 712 / 721 passed; 27 ignored in each; no failures |
| Window budget | Both tests passed; 12/50-item counts unchanged, including simulated 200 ms/spawn, 240 maximum. Oversized event history still returns a typed limit. |
| MCP, Clippy, wasm | 13 MCP tests passed; strict project Clippy and UI wasm checks passed |
| Bundle, attribution, inventory | Six bundle files matched; 15 attribution tests passed; 1,324 rows/1,321 existing files, `stale=0 verbatim_changed=0` |
| Whole host (one run) | 810 passed, 3 failed, 1 ignored; exit 101, 61 s. Only the three known failures below. Both verified sign-in restore and stopped-restore retry tests passed. |

Whole-host failures:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** (`keyring_store::tests::account_namespace_is_exclusive_until_its_owner_releases_it`) passed.
All 21 replay logs have the replay SHA on line one and a real `EXIT=` last.
The worktree is clean; there are no replay follow-up commits or pushes.

## Review fix 1

- RED: tests-only `d945c6cf` and `66f8d8db`. On clean `66f8d8db`,
  `p2-3-fix1-red-streaming.log` exits 101: the subprocess emits 128 KiB
  before consuming the remaining 128 KiB of stdin, and capture times out
  after two seconds. The early-exit fixture also shows that a broken pipe
  hid the subprocess's nonzero exit status and stderr.
- GREEN: `91887bb5`, `p2-3-fix1-green.log`, exit 0: both tests pass.
  Capture starts the bounded stdin writer, drains both output pipes, then
  collects the writer result within the same deadline. A broken pipe with a
  failed Git status preserves that status and stderr; incomplete input on a
  successful exit remains an error. The shared 16-writer limit, input and
  capture byte budgets, process containment, and ref transaction
  acknowledgement sequence are retained.
- Removed the two duplicate `test-support` gates. The foundation's
  process-wide `partTickets` test is outside this fix. `desktop/SOURCES.tsv`
  is unchanged; none of the three edited files has a ledger row.

All verification below is at clean `91887bb5`, in `p2-3-fix1-*.log`. The
initial test-only log `p2-3-fix1-red.log` records a fixture compile error
and is not the behavioral RED evidence.

| Check | Passed | Ignored |
| --- | ---: | ---: |
| Project default / `test-support` | 714 / 723 | 27 each |
| Git history process / history filter | 6 / 44 | 0 / 1 |
| Project delivery / panel filters | 84 / 147 | 4 / 1 |
| Host goal / Work Items recording groups | 151 / 128 | 0 / 1 |
| Window budgets | 2 | 0 |

Both window sizes produced the same counts as the replay at 0 and 200 ms
per spawn, with a maximum of 240. Oversized history still returns a typed
refusal without a partial list. Strict project Clippy and the UI wasm
check passed. Attribution and inventory were not rerun because the ledger
was unchanged. The streaming regression ran on Linux; native Windows
execution was not verified.
