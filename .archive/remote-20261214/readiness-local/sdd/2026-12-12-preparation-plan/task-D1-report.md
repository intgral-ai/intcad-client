# D1 — Tickets entry visibility on `298e46a`

Status: **DONE_WITH_CONCERNS**. Local commit `48de5352eb51b66328bc8172f797a33e8c52812b` (tree `51d2118c0595a0f28af2e7acc546b357fe726d7a`) on `fix/v014-work-items-entry`. The worktree is clean. There was no push, no CI run, and no GUI or VM run.

The clean Client base is `298e46a8f10f5c95c3e0093bd4f279854cb7f7c1`. The upstream head of #145 (`feat/work-items-desktop-actions`) was rechecked read-only with `git ls-remote` before handoff and is still `298e46a`. Docs is at `ca0523371b4907eb882ebf423241217acdc86fa6`, with `prep/v014-readiness` 5 ahead of `origin/main`. From Docs I read the task D1 brief and readiness design "Expected behavior" item 5. I did not read the team Wiki or its `/revision.txt`. Environment: Linux x86-64, rustc 1.99.1, Python 3.14.7.

The main concern is under [Concerns](#concerns), item 1. `part_tickets` is also the switch for the ticket commands. With the new default, a signed-out Assistant can change existing tickets on a fresh install.

## Files

Paths are relative to `desktop/`.

- `crates/ui-egui/src/prefs.rs`
  - `part_tickets: bool = true, PAGE_LAYOUT;` (was `false`).
  - The doc comment near line 1333 now says: on by default, a stored value is kept (including earlier builds' `false`), the setting neither opens the panel nor shows a hidden rail, and it is also the ticket and Work Items commands' switch, whose own write rules still apply. The forced-off third-result editor and the `right_rail_open` clearing are described as before.
  - `reconcile_layout` and `lenient` are unchanged.
  - Default-sensitive fixture: the page-reset table entry `("part_tickets", json!(true), PAGE_LAYOUT)` becomes `json!(false)`, so the test still sets a non-default value. This test is in the ui-egui library unit tests, which don't compile at this base (see [Not run](#not-run)).
- `assets/locales/pending/work-items-preferences.json`: only the `prefs.part_tickets.note` en and zh values changed. No other locale carries this note; the other locales fall back to English.
- `apps/solidcraft/src/prefs_tickets_tests.rs`: rewritten into 9 tests (see [Coverage](#coverage)). It adds a `SignedOut` `AccountPort`.
- `SOURCES.tsv`: refreshed SHA-256 values in two existing rows.
  - `crates/ui-egui/src/prefs.rs`: `c2b8e04f06c0796828cf4bd5a09f394d15962268f76539f35268659cb6283e73`. The disposition changes from `verbatim` to `derived`, and the rights basis gains "; v0.1.4 Work Items entry: the part_tickets preference is on by default". This follows the existing practice for deliberate first-party changes, such as `tickets.rs`.
  - `assets/locales/pending/work-items-preferences.json`: `2fc624bb34645dd1dfde3e8632ddccecab21e0f1965fd4046349079201a9e517`. It stays `locally-authored`, and its rights basis is still accurate.
  - `prefs_tickets_tests.rs` has no inventory row and none was added.

## Final label and note text

| Locale | Label (`prefs.part_tickets.label`, unchanged) | Note (`prefs.part_tickets.note`) |
| --- | --- | --- |
| en | Show Tickets in the right rail | Adds the project's part tickets to the right rail. On by default. |
| zh | 在右侧栏显示工单 | 在右侧栏加入项目的零件工单。默认开启。 |

The control is in **Preferences › Layout**. "默认开启" follows the catalog's 开启/关闭 wording, for example `prefs.shift_add_note`.

## Coverage

All tests are in `prefs_tickets_tests` and run headless egui through the real dialog and rail.

| Approved behavior | Test |
| --- | --- |
| Fresh install shows the entry; `handle_at("rail:item:tickets").is_some()` on a fresh visible rail; the panel is not opened | `a_fresh_install_shows_tickets_in_the_visible_rail_without_opening_its_panel` |
| A missing saved preference shows it (`{"preferences":{}}`, a file with other keys only, no `preferences` object, `lenient({})`; an unreadable value falls back to the default) | `saved_preferences_without_the_tickets_key_show_tickets` |
| Explicit `true` and `false` kept through load, the app's own save and reload; an earlier build's stored `false` kept (limitation), its stale `tickets` panel still forgotten | `an_explicit_saved_choice_on_or_off_is_kept` |
| Layout reset turns it back on without opening the panel | `layout_defaults_turn_tickets_back_on_without_opening_its_panel` |
| A hidden rail is not overridden (stored `right_rail:false` and a runtime hide) | `a_hidden_rail_stays_hidden_with_tickets_on` |
| The Layout row toggles off and on, clears a stored `tickets` panel, and doesn't reopen it | `prefs_tickets_row_hides_and_shows_the_rail_item_without_reopening_its_panel` |
| en/zh label and note | `the_layout_row_says_tickets_is_on_by_default` |
| Third-result editor forced off, starting from the new default; panel cleared; no rail | `the_third_result_editor_still_forces_tickets_off` |
| The visible entry doesn't lift the Work Items write rule (no port; installed signed-out port) | `the_visible_entry_does_not_lift_the_work_items_write_rule` |

## RED

`cd desktop` and, with the prefix from the dispatch:

```
cargo test --locked -p solidcraft --bin intcad -- prefs_tickets_tests
```

Exit 101. `test result: FAILED. 1 passed; 8 failed; 0 ignored; 0 measured; 436 filtered out; finished in 3.07s`

```
a_fresh_install_…                       panicked at prefs_tickets_tests.rs:47:5: Tickets is on by default
a_hidden_rail_stays_hidden_…            panicked at :118:5: the missing key still reads as on
layout_defaults_turn_tickets_back_on_…  panicked at :106:5: Layout defaults turn Tickets on
prefs_tickets_row_hides_and_shows_…     panicked at :134:5: Tickets is on by default
saved_preferences_without_the_tickets_key_show_tickets  panicked at :63:9: a missing part_tickets reads as on: {"preferences":{}}
the_layout_row_says_tickets_is_on_by_default  left: "Adds the project's part tickets to the right rail. Off by default."
                                              right: "Adds the project's part tickets to the right rail. On by default."
the_third_result_editor_still_forces_tickets_off  panicked at :177:5: the editor starts from the default, which is on
showing_tickets_by_default_grants_no_write  panicked at :217:5: the entry is visible
an_explicit_saved_choice_on_or_off_is_kept ... ok   (regression guard; already true at base)
```

The last write test was later renamed to `the_visible_entry_does_not_lift_the_work_items_write_rule`, and its comments were made more precise. Its assertions are unchanged.

## GREEN (final source, commit `48de535`)

| Command (from `desktop/`, with the dispatch prefix) | Result |
| --- | --- |
| `cargo test --locked -p solidcraft --bin intcad -- prefs_tickets_tests` | exit 0; `9 passed; 0 failed; … 436 filtered out`; no warnings |
| `cargo test --locked -p solidcraft-ui-egui --test locale_ids --test notice_words --test web_text_order --test dfm_review` | exit 0; dfm_review 5, locale_ids 7, notice_words 4, web_text_order 13 passed |
| `cargo test --locked -p solidcraft --bin intcad` (full host suite) | exit 101; `442 passed; 3 failed`. Only the three known failures. |

Known host failures, each with its panic:

- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`: `main.rs:2462:9: Black is a dark theme`.
- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`: epaint `Dropped TexturesDelta with 1 unapplied deltas`.
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`: epaint `Dropped TexturesDelta with 40 unapplied deltas`.

None involves Tickets or the rail. The same three failed on the first GREEN run, before the comment-only edits.

From the Client root:

| Command | Result |
| --- | --- |
| `python3 -B tests/test_product_attribution.py` | `Ran 14 tests … OK`, exit 0 |
| `python3 -B desktop/tools/verify_vendor_notices.py --check` | `OK: 27 notice files, all hashes and embedded substrings verified; NOTICE-BUNDLE.md sha256=2b255b08…8c40`, exit 0 |
| `git diff HEAD --check` | exit 0 (before the commit) |

## Not run

- **ui-egui library unit tests.** They don't compile at this base: `crates/ui-egui/src/agent_chat/predict.rs:2050` has `#[path = "predict_tests.rs"]`, and that file is missing. I didn't fix it, so the `prefs.rs` reset-table fixture change and `loading_preferences_keeps_tickets_on_only_without_a_stale_open_panel` were not run. The second test sets `part_tickets` explicitly and doesn't depend on the default.
- No GUI, VM, Windows or macOS run, no CI, no push.
- No `rustfmt` gate: there is no rustfmt config or CI format step, and the base version of this test file was not rustfmt-clean either. The new code follows the file's long-line style.

## Known limitation: an earlier stored `false` is kept

`SolveApp::prefs` (`crates/ui-egui/src/lib.rs:1336`) serializes the whole `Prefs` struct, so every earlier build wrote `"part_tickets": false` into every saved preferences file. The field has existed since the frozen import (`2ade1a0`).

At `acfca17`, the commit the protected build policy selects, the field is `part_tickets: bool = false;` with no page and no Preferences row (`git grep part_tickets acfca17 -- …/prefs/interface.rs` finds nothing). People on such builds could not choose it, yet their stored `false` cannot be told apart from a choice.

As approved, it is kept and not migrated. In practice, **an existing install that has saved preferences keeps the Tickets entry hidden after upgrading.** Only fresh installs, or installs whose preferences lack the key, show it. A person turns it on with **Preferences › Layout › Show Tickets in the right rail**. Release notes should say this. The test `an_explicit_saved_choice_on_or_off_is_kept` asserts the limitation.

## Concerns

1. **The default also turns on ticket commands, including signed-out ticket updates.** This needs a decision against "Visibility never grants write access". `part_tickets` is not only the rail item's visibility. At this base it is also:
   - the command host switch, `tickets::pass_host` → `app.tickets.host.enabled` (`crates/ui-egui/src/tickets.rs:1245`). It gates `ticket.*`, `goal.*` (`crates/project/src/command/ticket.rs:117`) and `work_item.*` (`crates/project/src/command/work_items.rs:86`);
   - the Assistant's Tickets system block (`tickets::session_block`, `tickets.rs:1012`) and the ticket state sent with each message (`tickets::note`, `tickets.rs:1083`);
   - the ACP ticket tools (`agent_chat/acp_client.rs:564`).

   So with this change, a fresh install offers these to the Assistant by default. The write rules that still hold are:
   - Work Items panel writes need an installed account port and a signed-in account (`save_job::panel_write_allowed`, `save_job.rs:633`). The new test covers this.
   - Making a ticket or goal needs a signed-in person (`may_make`, `crates/project/src/project/tickets.rs:1427`).

   However, `ticket.update` runs as `host.assistant()` with no sign-in check (`command/ticket.rs:239-260`). That covers state, comment, finished, block, unblock, void and restore. `tickets::comment` refuses only `Actor::App` (`tickets.rs:2230`). A signed-out fresh install whose Assistant opens a project that already has tickets can therefore change them, which the old default refused.

   This rule predates this change and applied to anyone who turned the setting on. Making it the default is new. I did not change it, because it is outside the brief. Options for the spec owner:
   - (a) Accept it as the existing write rules.
   - (b) Split visibility from the command switch.
   - (c) Require a signed-in account for Assistant ticket updates.
2. **Inventory disposition.** `prefs.rs` moved from `verbatim` to `derived` because this commit deliberately changes it. Before this change, 29 `verbatim` rows already had a working SHA that differs from the frozen one. 28 remain, among them `right_rail.rs`, `prefs/interface.rs`, `save_job.rs` and `main.rs`. I left them alone. The `SOURCES.md` count table ("19 derived") was already stale and was not updated.
3. **Historical plan text.** `docs/superpowers/plans/2026-12-10-work-items-desktop-actions.md:24` still says "the default stays off". It is a dated plan, so I left it unchanged.

## Self-review

- Brief steps:
  - Tests were written first, RED was recorded, the default was flipped, the note was changed in both locales that carry it, the `prefs.rs` comment matches, and the fixture is aligned.
  - `reconcile_layout` and `lenient` are unchanged; `git diff 298e46a -- desktop/crates/ui-egui/src/prefs.rs` touches only the field, its comment and one test fixture.
- The panel is not forced open:
  - `right_rail_open` has no page, so Layout Defaults don't touch it.
  - The default flip writes no `right_rail_open`.
  - Tests check for no `rail:panel` after a fresh start, a load, defaults and re-enabling.
- A hidden rail is not overridden: `right_rail::shown` still requires `preferences.right_rail`, and nothing in this change sets it.
- The third-result editor path (`bind_work_item_editor`, `lib.rs:1460`) is unchanged and tested from the new default.
- Explicit `false` from the Layout row, a load, or a save and reload stays `false`. There is no migration code.
- Comments were checked against the code. The first draft of the `prefs.rs` comment said "writes still need a signed-in account". That was untrue for `ticket.update`, so it was reworded before the commit.
- Release-notes text: the en and zh label and note are in the table above.

## Scope addition: Assistant writes require sign-in

Status: **DONE_WITH_CONCERNS**. New local commit `78471b9a82f14849b61e875918977604af3bdf05` (tree `f107691fbc213ec0483b81e8365cc659af590950`) on `fix/v014-work-items-entry`, on top of `48de535`, with no amend. The worktree is clean. There was no push, no CI run, and no GUI or VM run. The #145 upstream head was rechecked read-only with `git ls-remote` and is still `298e46a`.

The user approved this today. Tickets stays shown by default, and the in-app Assistant may write tickets, goals or Work Items only while someone is signed in to Intcad. This turns [Concerns](#concerns) item 1 into a requirement and resolves it for the desktop guard. The external MCP path (`crates/mcp/src/document_guard.rs`) was left as it is.

### Refusal

A chat-turn request (`req.chat_turn.is_some()`) that contains a guarded write is refused when `save_job::signed_in_writer` is false. That is the case when no account port is installed, or when the host carries no non-empty signed-in account. The reply has the guard's existing shape:

```json
{"ok": false,
 "error": "sign in to change tickets: the Assistant changes tickets, goals and Work Items only while someone is signed in to Intcad; reading them needs no sign-in",
 "errorDetails": {"code": "AUTH_REQUIRED",
                  "message": "<same text>",
                  "retry": "never",
                  "details": {"command": "<canonical command id>"}}}
```

- The code is `intcad_entitlement::RefusalCode::AuthRequired.as_str()`. No new code, credential handling, account contract or `may_make` change.
- `details.command` is the canonical id (for example ` TICKET.Update ` reports `ticket.update`), never the raw spelling. A request nested deeper than 32 wrappers reports `command nesting`.
- The text is a wire diagnostic for the Assistant to relay, not a UI string. No locale ids were added, so neither English nor Chinese catalogs changed.

### Guarded command ids

The guarded set is every Client `ticket.*`, `goal.*` and `work_item.*` command except the reads. Commands are resolved with `intcad_project::command::find`, which trims and ignores case. At this revision the guarded ids are:

- `ticket.create`, `ticket.draft`, `ticket.edit`, `ticket.update`
- `goal.create`, `goal.update`
- `work_item.create`, `work_item.comment`, `work_item.edit`, `work_item.check`, `work_item.measure_volume`, `work_item.init`, `work_item.migrate`, `work_item.integrate`, `work_item.integrate_cancel`, `work_item.integrate_publish`, `work_item.deliver`, `work_item.revert`, `work_item.restore`, `work_item.fetch`, `work_item.publish`, `work_item.commit`, `work_item.recover`

The reads stay allowed without sign-in: `ticket.list`, `ticket.inspect`, `work_item.list`, `work_item.inspect`, `work_item.history`, `work_item.verify_volume`, `work_item.init_preview` and `work_item.migrate_preview`. Their command specs say "no write", "Read-only" or "writes nothing".

Compared with the MCP list in `document_guard::held_ticket_write`, the desktop set adds `work_item.fetch`, because `git fetch` writes local refs. It also treats any future `ticket.*`, `goal.*` or `work_item.*` command as a write until it is listed as a read.

### Where it runs

Paths are relative to `desktop/crates/ui-egui/src/`.

- `execution_guard.rs:380`: `check_application` calls `check_assistant_record_write` right after the existing UI-only check and **before** the `return Ok(None)` for requests without `expectedDocument`. `admit` calls `check_application` first, so every `admit` seam is covered too.
- `execution_guard.rs:203` (`first_record_write`) scans:
  - the request's own command;
  - the steps of `engine.batch`/`batch` and `engine.script`/`script`, as an array or under `commands`;
  - `engine.execute`/`command`/`execute` wrappers at any depth, trimmed and case-insensitive.

  It reads command ids with the dispatcher's own helpers (`control::execute_command`, `control::batch_step_command`). Past 32 levels it stops and counts the request as a write (`command nesting`).
- `save_job.rs:633`: new `signed_in_writer` (port installed, `tickets::pass_host`, non-empty `host.account`). `panel_write_allowed` is now `signed_in_writer(app) && app.tickets.host.enabled`, which is the same rule as before, restructured.
- `agent_chat/mod.rs:2862`: the review preview branch of `hand_over` runs the same check before taking any admission (see the bypass audit).
- `control.rs:498`: new `#[doc(hidden)] pub fn ControlRequest::in_chat_turn`, a host-test seam modelled on `agent_chat::install_test_backend`. A turn only adds the chat's checks (cancellation, UI-only, sign-in), so this grants no authority.

### Bypass audit

All paths that dispatch Assistant (chat-turn) requests were checked:

| Path | Guard before any command runs |
| --- | --- |
| Chat tools: `pump_tools` → `agent_chat::hand_over` (window branch) | `admit` at `agent_chat/mod.rs:2887`, then `control_held` |
| Bridge admissions: `pump_tools` → `control_held` | `admit` in `drain_control`, `lib.rs:3729` |
| `drain_control` → `file_load::control` | `admit`, `file_load.rs:398` (loader kinds are `doc.open` and imports only) |
| `drain_control` → `agent_cursor::intercept` | admitted first at `lib.rs:3729`; `finish` rechecks with `check_application` at `agent_cursor.rs:479`; the ahead computation runs only `computes_ahead` engine areas on a copy |
| `offload_control` (`control_job.rs`) | `admit` at `:451`; on-copy answers are reads, snapshots and exports only; `finish_control_ahead` `:299`, `answered` `:574` and `poll_control_jobs` `:619` recheck |
| `control::handle` (every final dispatch, including `task_runtime`'s direct calls) | `handle_request` → `check_application`, `control.rs:2382` |
| Review preview: `hand_over` → `review::hand_over` | **Skipped `admit` before this change.** It runs `copy.session.execute` (Platform engine) and replays on Accept through `app.run`. Neither can run a Client command (`UnknownCommand`), so no write was reachable. The new check closes it anyway. |

At this base the desktop has no native execution route for Client commands at all. `ticket.create` and `ticket.draft` are held with `UNSUPPORTED_CAPABILITY` (`control.rs:2628`), and the rest reach `Session::execute`, which answers ``unknown command `ticket.update` ``. The RED output shows this. So the gate decides admission now and protects the route the Work Items integration adds later.

### Files

- `crates/ui-egui/src/execution_guard.rs`: `SIGN_IN_TO_CHANGE`, `GuardRefusal::SignInRequired`, `RECORD_READS`, `record_write`, `first_record_write`, `check_assistant_record_write` and the call in `check_application`.
- `crates/ui-egui/src/save_job.rs`: `signed_in_writer`; `panel_write_allowed` rebuilt on it.
- `crates/ui-egui/src/agent_chat/mod.rs`: the review-branch check.
- `crates/ui-egui/src/control.rs`: the `in_chat_turn` test seam.
- `apps/solidcraft/src/assistant_ticket_writes_tests.rs` (new) and its `mod` line in `apps/solidcraft/src/main.rs`.
- `SOURCES.tsv`: five rows got fresh SHA-256 values and a "v0.1.4 Work Items entry: …" note in the rights basis. `main.rs` and `save_job.rs` moved from `verbatim` to `derived` because they now carry deliberate changes; the other three were already `derived`. The new test file is Client-authored and has no inventory row, like `prefs_tickets_tests.rs`. 26 rows are still `verbatim` with a differing SHA (pre-existing).

### Tests

The new tests are in the `solidcraft` host binary, because the ui-egui library unit tests can't compile at this base. `predict_tests.rs` is one of several missing test modules: `billing_adapter_tests.rs`, `browser_model_tests.rs`, `dfm_review_tests.rs` and others are also missing. That is why no `execution_guard` or `control` unit test could be run.

The tests use `control::handle` (the final dispatch seam) and the real window queue (`SolveApp::with_control` → `drain_control` → `admit`). Requests are `ControlRequest::trusted_gui(...).in_chat_turn(..)`.

| Test | Covers |
| --- | --- |
| `a_signed_out_assistant_write_is_refused_in_every_shape` | No port, signed out, and signed in with a blank name. Each runs through 14 writes: `ticket.update` with state, comment, void, restore and a respelling; `ticket.edit`, `ticket.create`, `ticket.draft`, `goal.create`, `goal.update`, `work_item.commit`, `work_item.comment`, `work_item.fetch` and `work_item.publish`. Each write is sent in 10 shapes: execute, the `command`/`id` alias, execute with `expectedDocument`, a batch, a batch with `expectedDocument`, execute of a batch, a batch of `execute`, a batch of `engine.execute` of `batch`, a script, and a script as a list. Every one gets the exact refusal, and the design stamp is unchanged. |
| `deeply_nested_wrappers_are_refused_signed_out` | 10 `engine.execute` wrappers report `ticket.update`; 40 report `command nesting`. |
| `a_signed_in_assistant_write_passes_the_sign_in_rule` | The same writes and shapes, signed in, are not refused for sign-in. |
| `requests_without_a_chat_turn_are_unchanged` | The same writes and shapes with no chat turn, signed out or with no port, are not refused for sign-in. |
| `a_signed_out_assistant_still_reads_tickets_and_work_items` | All 8 reads in all shapes pass from a signed-out chat turn, and `document.inspect` answers `ok`. |
| `the_window_queue_refuses_a_signed_out_assistant_write_at_admission` | Through `drain_control`'s `admit`: refused signed out, passes signed in. |
| `the_panel_write_rule_is_unchanged` | `panel_write_allowed`: signed in with Tickets on is true; Tickets off, no port, signed out and a blank name are false. |

"Passes" means the reply is not the sign-in refusal: its code is not `AUTH_REQUIRED` and it doesn't contain the text. At this base the request then reaches dispatch, which answers `unknown command` or the existing holds.

RED, with `in_chat_turn` and the tests in place but no gate (from `desktop/`, with the dispatch prefix):

```
cargo test --locked -p solidcraft --bin intcad -- assistant_ticket_writes_tests
test result: FAILED. 4 passed; 3 failed; 0 ignored; 0 measured; 445 filtered out; finished in 2.33s
a_signed_out_assistant_write_is_refused_in_every_shape: left: String("unknown command `ticket.update`")
  SignedOut, ticket.update {"action":"state",…}, execute: {"error":"unknown command `ticket.update`","ok":false}
deeply_nested_wrappers_are_refused_signed_out: ten execute wrappers: {"error":"unknown command `engine.execute`","ok":false}
the_window_queue_refuses_a_signed_out_assistant_write_at_admission: queued, signed out: {"error":"unknown command `ticket.update`","ok":false}
```

The 4 tests that passed at RED are the unchanged-behavior guards: signed in, no chat turn, reads, and the panel rule. Before RED, the first compile failed on my own test helper (`document_stamp` needs `&mut`); I fixed that before recording RED.

GREEN, after the change (from `desktop/`, with the dispatch prefix):

| Command | Result |
| --- | --- |
| `cargo test --locked -p solidcraft --bin intcad -- assistant_ticket_writes_tests prefs_tickets_tests` | exit 0; `16 passed; 0 failed; … 436 filtered out`; no warnings |
| `cargo test --locked -p solidcraft --bin intcad` (full host suite) | exit 101; `449 passed; 3 failed`. Only the three known failures, with the same panics (`main.rs:2462:9: Black is a dark theme`, and two epaint `Dropped TexturesDelta`) |
| `cargo test --locked -p solidcraft-ui-egui --test locale_ids --test notice_words --test web_text_order --test dfm_review` | exit 0; 5, 7, 4 and 13 passed. None of these was edited; `locale_ids` was run although no strings were added. |

From the Client root: `python3 -B tests/test_product_attribution.py` reports `Ran 14 tests … OK`; `python3 -B desktop/tools/verify_vendor_notices.py --check` reports `OK: 27 notice files … sha256=2b255b08…8c40`; `git diff HEAD --check` is clean.

### Scope-addition concerns

1. **The review-branch check is not covered by an executed test.** Reaching it needs a live preview turn with the crate-private tool port (`install_test_tools` is `#[cfg(test)]` inside ui-egui), and ui-egui's own tests can't compile. It is a four-line early return. Behind it, the copy runs only Platform commands, which can't execute Client commands.
2. **The tests prove the guard's decision, not a refused write on disk.** At this base no native route can run a Client command, so signed-in and read requests end in `unknown command` or `UNSUPPORTED_CAPABILITY` after passing the guard. When the Work Items integration adds a route, rerun these tests against it, and add a disk-level assertion there if wanted.
3. **Existing pattern at `drain_control`.** A guard refusal at `lib.rs:3729` replies without `release_unstarted`, as the existing stale and forbidden refusals already do. A sign-out between `hand_over`'s admission and the queue's re-admission would therefore follow that same path. For the free GUI entry used in tests this holds nothing; for controlled bridge entries it is the existing behavior and was not changed.
4. The `intcad-cli` and person-action claims rest on structure, not new tests:
   - `intcad-cli` depends on `intcad-project`, not ui-egui, and `intcad-project` is unchanged.
   - The Tickets panel's own actions don't send chat-turn requests.

Review fix (Minor, inventory only, no Cargo run): commit `12eef8e1c3f9d895718cd6da77e9bba7762ffb73` adds a `locally-authored` SOURCES.tsv row for `apps/solidcraft/src/assistant_ticket_writes_tests.rs` (source `-`, SHA-256 `f92be9b2a792e9eae8ed8c58d93a8ae42a77d4aaa4d735434ee3e3003643a545`) after `crates/ui-egui/tests/web_text_order.rs`. Product attribution (14 OK), vendor notices (OK, 27 files) and `git diff --check` all pass.

Joint-snapshot follow-up: commit `4eb6e646103d9acc63f78f0a36a9ec585ed62f4a` adds `work_item.gate` and `work_item.open_decisions` (documented as no write at f405cce; the only new f405cce `work_item.*` reads) to `RECORD_READS`, plus a hidden `control::assistant_record_reads` accessor and the test `every_listed_read_passes_a_signed_out_chat_turn` (the two ids pass trivially at 298e46a, where they are unregistered). RED: E0425 for the missing accessor, then `work_item.gate is listed as a read`. GREEN: assistant_ticket_writes_tests + prefs_tickets_tests 17 passed; host suite 450 passed, 3 known failures. SOURCES.tsv rows refreshed for execution_guard.rs, control.rs (note updated) and the test file; attribution OK (14), vendor notices OK (27), `git diff --check` clean.

Limitation correction: commit `d61e420ad5e83880fda218ea74e753eebd27276b` (comments only) fixes `prefs.rs` and `prefs_tickets_tests.rs`, which said every earlier build saved `part_tickets: false`. Per the final review, v0.1.3 (`0c85bce`) has no `part_tickets` field; it first appears on 28 November 2026 (`5330999`) in unreleased builds, such as `acfca17`. An upgrade from v0.1.3 therefore has no stored value and shows Tickets; only preferences saved by those unreleased builds keep it hidden. This supersedes the wider claim in "Known limitation" above. Tests: prefs_tickets_tests + assistant_ticket_writes_tests 17 passed. SOURCES.tsv `prefs.rs` hash refreshed; attribution OK (14), vendor notices OK (27), `git diff --check` clean.
