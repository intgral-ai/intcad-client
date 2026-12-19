# E1b — A1, C1 and D1 on the local joint snapshot, and the joint checks

Status: **DONE_WITH_CONCERNS.**

- Final HEAD is `ca0f2b19d978b1ffc0a06a22bbe4337e0bef0016`, tree `afb8acdd75e49b97da6904bcb0570b9d9fca600f`, on `local/v014-joint-rehearsal` in `client-014-joint`.
- The worktree is clean: `git status --porcelain` is empty. No upstream is configured, and nothing was pushed.
- No CI, GUI, VM or subagents were used.
- All joint checks pass, apart from the three known host failures.
- No test adaptation commit was needed.
- The concerns are the C1 merge base, a D1 read-list gap from `f405cce`, and the route finding (see [Concerns](#concerns-and-gaps)).

Linux x86-64: rustc and Cargo 1.99.1 from the pinned store path, Git 2.55.0, Python 3.14.7. Every Cargo command ran from `desktop/` with this prefix and its own empty subdirectory of `E=/tmp/opencode/e1b.bN3STsxe` (created with `mktemp -d`) as TMPDIR:

```sh
env PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH CARGO_TARGET_DIR=$PWD/../target CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 RUST_TEST_THREADS=3 TMPDIR=$E/<run>
```

I used `--locked`, no `--target`, and no `cargo clean`.

## Inputs and upstream heads

| Input | SHA | Base |
| --- | --- | --- |
| Joint (E1a, reviewed) | `08cdf599cb2faa85fda80816a893a408837aa6ad` | — |
| A1, PR #175 | `f54e4c2c7f97329825a863b0f2291cb811e552c8` | `develop` `0c62231` |
| C1, PR #177 | `8ab9e38bdea73f0bafddad18a592c6a9a6684717` | #145 `298e46a` |
| D1, PR #176 | `12eef8e1c3f9d895718cd6da77e9bba7762ffb73` | #145 `298e46a` |

I ran `git ls-remote origin` (read-only) before merging and again at handoff. Both times all seven heads were unchanged:

| Branch | Head |
| --- | --- |
| `develop` | `0c62231` |
| `feat/work-items-91` | `76ad7a9` |
| `feat/work-items-desktop-actions` | `298e46a` |
| `feat/work-items-agent-first` | `f405cce` |
| `fix/v014-account-164` | `f54e4c2` |
| `fix/v014-project-setup` | `8ab9e38` |
| `fix/v014-work-items-entry` | `12eef8e` |

## Merges

| Step | Merge commit | Tree | Parents |
| --- | --- | --- | --- |
| A1 | `c3fd1fe5dc8dcca25153265da8df9c2afc4f1dc6` | `fcb5260c9940c76b81ce42599a3f81052d93941d` | `08cdf59`, `f54e4c2` |
| C1 | `fcd969f65745c3b3762f22e989017ab3223533d3` | `ce7957e1fcd3aa6382ab997158aea51abd939605` | `c3fd1fe`, `8ab9e38` |
| D1 | `ca0f2b19d978b1ffc0a06a22bbe4337e0bef0016` | `afb8acdd75e49b97da6904bcb0570b9d9fca600f` | `fcd969f`, `12eef8e` |

Each merge used `git merge --no-ff --no-commit <fix>`, then a commit after review. Taken together, `git diff 08cdf59 HEAD` touches 18 files, which are exactly the three fixes' paths. `crates/project` and `crates/mcp` are unchanged.

### A1 (`f54e4c2`): no conflicts

The merge base is `0c62231`, which is A1's own base. The five A1 files equal `f54e4c2` byte for byte. `SOURCES.tsv` merged cleanly, and all 1318 rows matched their bytes. The tree equals the `git merge-tree` simulation.

### C1 (`8ab9e38`): 24 conflicting files, resolved to "joint plus C1's own change"

`c5378f5` holds #145's content but not its history: it is a single commit whose parent is `76ad7a9`. So `298e46a` is not an ancestor of the joint, and Git chose `0996a1b` as the merge base. The merge therefore replayed all 111 #145 commits against the reconciled joint and reported:

- 7 add/add conflicts:
  - `new_project_tests.rs`
  - `work_items_contribution_tests.rs`
  - `work_items_record_tests.rs`
  - `work-items-project.json`
  - `contribution.rs`
  - `new_project_baseline.rs`
  - plus `SOURCES.tsv`
- 17 content conflicts in the Work Items sources and tests, the MCP hold test and `ui-egui/src/tickets.rs`.

Hunk counts are recorded in `$E/c1-conflict-table.txt` (`SOURCES.tsv` 21, `action.rs` 38, `contribution.rs` 37, `panel_definition.rs` 22, `new_project_baseline.rs` 22, and so on).

The same merge against C1's real base, `git merge-tree --merge-base=298e46a HEAD 8ab9e38`, conflicts only in `SOURCES.tsv`. Outside the 24 conflicting files, the real merge and the correct-base merge produce identical trees, so nothing else changed silently. I resolved every file to the correct-base result:

| File(s) | Decision |
| --- | --- |
| 20 files C1 does not change (Work Items sources and tests, `ticket_write_hold.rs`, `ui-egui/src/tickets.rs`, the #145 Assistant record and contribution tests) | The joint's bytes. The conflict was only the #145 history replay; the joint's later #101, `f405cce` and E1a changes stay. |
| `new_project_baseline.rs`, `work-items-project.json` | C1's bytes. The joint equals `298e46a` there. |
| `new_project_tests.rs` | C1's tests plus the joint's `create` → `create_as(Actor::human("test"))` change at the two existing call sites. Both intents survive. |
| `SOURCES.tsv` | The joint's 1318 rows (C1 adds none). The `work-items-project.json` working hash was refreshed to the merged bytes, `d960a7cd…`, which equals C1's row. Its disposition stays `locally-authored`. |

The staged diff against the A1 merge then equals C1's own diff: 4 files, +841/−64.

Concern: the merge commit gives `8ab9e38` and #145's history as parents, but the content deliberately keeps the joint's versions. Anyone who re-merges, rebases or cherry-picks across this commit should treat `298e46a` as C1's base.

### D1 (`12eef8e`): only `SOURCES.tsv` conflicted

Through `8ab9e38`, the merge base is now `298e46a`. `main.rs` auto-merged and keeps both test modules (`prefs_tickets_tests` from the joint and the new `assistant_ticket_writes_tests`). The other eight D1 files equal `12eef8e`.

`SOURCES.tsv` resolution:

- I kept the joint's 1318 rows.
- In the eight rows D1 changed (`main.rs`, `agent_chat/mod.rs`, `control.rs`, `execution_guard.rs`, `prefs.rs`, `save_job.rs`, `work-items-preferences.json`, and the new test file), the joint had only the base rights text. D1's row is therefore the union, so I took D1's disposition (`derived`, or `locally-authored` for the JSON and test file) and its appended "v0.1.4 Work Items entry: …" notes.
- The new `apps/solidcraft/src/assistant_ticket_writes_tests.rs` row follows `crates/ui-egui/tests/web_text_order.rs`, where D1 placed it.
- All hashes come from the merged bytes. Only `main.rs` differs from D1's row, `ffa266aa…`, because the joint adds lines.

The result is 1319 rows.

## Joint checks (on `ca0f2b1`, clean tree)

| Check | Result |
| --- | --- |
| Every `SOURCES.tsv` row against its bytes (`$E/sources_check.py`; the three root notice rows resolve to `desktop/assets/render/notices/`, all `verbatim-notice`) | exit 0: 1319 rows, 0 problems |
| `python3 -B desktop/tools/verify_vendor_notices.py --check` | exit 0: OK, 27 notice files, `NOTICE-BUNDLE.md` sha256 `2b255b08…8c40` |
| `python3 -B tests/test_product_attribution.py` | exit 0: 14 tests OK |
| `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | exit 0: 16 tests OK |
| `git diff --check`; `git diff --check 08cdf59 HEAD` | exit 0; exit 0 |
| `cargo test --locked -p solidcraft-ui-egui --test locale_ids --test account_entry --test notice_words --test web_text_order --test dfm_review` | exit 0: account_entry 82, dfm_review 5, locale_ids 7, notice_words 4, web_text_order 13 |
| `cargo test --locked -p solidcraft --bin intcad` | exit 101: **522 passed, 3 failed**, 0 warnings. The failures are only the three known ones (below). |
| `cargo test --locked -p intcad-project --features test-support` | exit 0: **627 passed, 0 failed, 26 ignored** (lib 302, ticket_store 18, closure 19, commands 117, gate 43, git 109, goal 19, doc 0). **TMPDIR empty afterwards**, and the build TMPDIR is empty too. |
| `cargo test --locked -p solidcraft-mcp` | exit 0: lib 1, ticket_write_hold 6, doc 0. The lib test build gives 6 dead-code and unused-import warnings; the crate is unchanged since `08cdf59`. |

The three known host failures, with the same panics as earlier reports:

- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`: `main.rs:2472:9`, "Black is a dark theme".
- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`: epaint "Dropped TexturesDelta with 1 unapplied deltas".
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`: epaint "Dropped TexturesDelta with 40 unapplied deltas".

All fix groups pass in the host suite:

| Fix | Tests | Result |
| --- | --- | --- |
| A1 | the `account::` module | 155 passed, 0 failed |
| A1 | every test name containing `account`, as A1's `-- account` filter selects | 180 passed, 0 failed (A1 recorded 173 on `develop`; the joint has more) |
| C1 | `new_project_tests` | 33 passed |
| D1 | `prefs_tickets_tests` | 9 passed |
| D1 | `assistant_ticket_writes_tests` | 7 passed |

TMPDIR observations, all outside the Project requirement:

- **ui-egui** left `.bun-1000-*.so` and an empty `opencode/`. These come from the locally installed `opencode` CLI (a bun binary), which Assistant agent discovery runs from `PATH` (`agent_chat/discover.rs`). They are not test fixtures.
- **Host** left 7 directories: `intcad-new-project-identity{,-baseline}`, `intcad-identity-mode`, `intcad-detached-identity` (from `new_project_tests.rs`), `intcad-record-identity{,-ipc}` (from `work_items_record_tests.rs`) and `intcad-identity-test` (from `account.rs`). Each name already appears in its test file before the fix that touches that file (`new_project_tests.rs` at `298e46a`, `work_items_record_tests.rs` at `c5378f5`, `account.rs` at `0c62231`), so they are pre-existing host-test leaks, not caused by A1, C1 or D1.
- **Python, Project and MCP** left nothing.

## Assistant write route

**No desktop path in the joint runs a Client `ticket.*`, `goal.*` or `work_item.*` command for a chat turn. The D1 rule is therefore verified only at the guard decision.**

Static evidence, at `ca0f2b1`:

- **No caller.** No non-test code in `crates/ui-egui`, `apps/solidcraft` or `crates/mcp` calls `intcad_project::command::execute`. Those crates use only `command::find` and `resolve_id`, for the guards.
- **Control channel.**
  - `engine.execute` and `command` go through `control.rs:2625` and then `control::execute` (`:1860`) to `SolveApp::run` → `run_resolved` (`lib.rs:1498`) → `session.execute`, which is the Platform Engine.
  - `ticket.create` and `ticket.draft` are held explicitly with `UNSUPPORTED_CAPABILITY` (`control.rs:2627`).
  - `engine.batch` and `engine.script` reach the same `execute`.
- **MCP bridge.** This is how the built-in and ACP agents get their tools, including the ticket tools from `acp::bridge_tools`.
  - `backend.rs` first refuses writes with `document_guard::held_ticket_write`. In the joint that list includes `f405cce`'s `confirm_requirement` … `deliver_goal`.
  - It forwards everything else to the app's control channel or to a headless Platform Engine.
- **Tickets record, contribution, goal and save-record workers.**
  - These start from the person's actions on the Tickets page and the toolbar.
  - An Assistant `file.save` goes `app.run` → Engine. It never goes through `save_job::start` or `after_save`, so it records no Work Items commit.
  - `work_items_session::bind`/`admit` (`f405cce`) has no non-test caller.

Runtime evidence: a throwaway probe, never committed (`$E/probe.patch`, output in `$E/probe.log`). I appended one test to `assistant_ticket_writes_tests.rs`, ran `cargo test --locked -p solidcraft --bin intcad -- e1b_probe_route_and_reads --nocapture` (exit 0), then restored the file with `git checkout --`.

- **Signed-in chat turns** for `ticket.update`, `work_item.comment`, `work_item.confirm_requirement` and `goal.update` answer ``unknown command `…` ``. The request passes the guard and reaches the Engine, which has no such command.
- **Signed-out chat turns** for the same writes answer `AUTH_REQUIRED` with D1's text.

Because no route exists, I added no disk-level test. When the #154 owners add a route, D1's seven tests and a disk-level check of the ticket files should run against it.

## Concerns and gaps

1. **D1's read list misses two joint reads (a production-code conflict between `12eef8e` and `f405cce`; reported, not resolved).**
   - `work_item.gate` ("…; no write") and `work_item.open_decisions` ("…; no write") come from `f405cce`.
   - D1's `RECORD_READS` (`execution_guard.rs:177`) lists only the eight reads that existed at `298e46a`.
   - `record_write` treats every unlisted `work_item.*` command as a write. So a signed-out chat turn gets `AUTH_REQUIRED` with the text "…reading them needs no sign-in".
   - The probe confirmed this for both commands; `work_item.list` passes the guard.
   - It has no effect today, because no route runs Client commands. The Assistant-entry and #154 owners should add both reads to `RECORD_READS`, with a test, before a route lands.
2. **C1 merge base.** See the C1 section above. The content is correct (the joint plus C1's own change), but the commit's ancestry includes #145's history while the content keeps the joint's reconciled versions.
3. **Route.** No native write route exists, so the D1 rule is proven only at the guard decision (D1's tests and this probe), not by refused writes on disk.
4. **Carried from E1a.**
   - `3c4c836` (the `trailers` fix in a #145 test) exists only locally.
   - The Project integration tests need `--features test-support`.
   - D1 also noted that the MCP hold lacks `work_item.fetch` and the bare script wrapper; I didn't recheck or change that.
5. **Pre-existing, not changed.**
   - The three known host failures, and the 7 leaked host test directories above.
   - The ui-egui library unit tests are not in the brief and were not run (missing test modules, see C1 and D1).
   - The MCP lib has only one unit test, plus six warnings.
6. **Not covered.** Linux only. Windows, macOS, GUI, VM, CI and an independent review were not run. This is a local rehearsal snapshot, not a release candidate.

## Resources

- `client-014-joint/target` is kept (no `cargo clean`).
- `$E` holds the logs, inventories, `probe.patch` and `sources_check.py`. Leftovers remain only in `$E/egui` (`opencode` CLI artifacts) and `$E/host` (7 pre-existing test directories), kept as evidence.
- The merge-tree outputs are in the session scratchpad and are ephemeral; the C1 conflict table was copied into `$E`.
- No other worktree, branch or shared temporary directory was touched.

The E1a report was also corrected as asked: `src/project/tickets.rs` is removed from its out-of-scope leak list.

## E1e

Status: **BLOCKED** by the brief's first step, before any merge. The joint is unchanged: HEAD `ca0f2b19d978b1ffc0a06a22bbe4337e0bef0016`, tree `afb8acdd75e49b97da6904bcb0570b9d9fca600f`, and `git status --porcelain` is empty. No Cargo command ran.

`git ls-remote origin` on 13 December:

| Branch | Ledger | Now |
| --- | --- | --- |
| `develop` | `0c62231` | `0c62231` |
| `feat/work-items-91` | `76ad7a9` | `76ad7a9` |
| `feat/work-items-desktop-actions` | `298e46a` | `298e46a` |
| `feat/work-items-agent-first` | `f405cce` | **`f35365dba1e238584957dc056154d3ae4cff0a2b`** |
| `fix/v014-work-items-entry` | `12eef8e` → expected `4eb6e64` | `4eb6e646103d9acc63f78f0a36a9ec585ed62f4a` |
| `fix/v014-project-setup` | `8ab9e38` → expected `035fddc` | `035fddcc299029e2600e3608a2b426e3ca771aed` |
| `fix/v014-account-164` | `f54e4c2` | `f54e4c2` |
| local `fix/v014-restore-164` (A2) | expected `56d116c` | `56d116cb6621561f93b36cb496269184f909ea09` |

The agent-first branch moved, and the brief says to stop in that case. Read-only facts (the objects were already local; nothing was fetched):

- **The move is a fast-forward:** `f405cce` is an ancestor of `f35365d`. It adds two commits:
  - `8079f90` (12 Dec, 15:46 −06:00): "test: gate agent-first Git hook tests on test-support". It adds `#[cfg(feature = "test-support")]` to `work_items_closure.rs::window_contract_provenance_refuses_a_task_moved_during_delivery` and `work_items_commands.rs::window_contract_provenance_bounds_history_and_spawns`. These are exactly the two tests that stopped `cargo test -p intcad-project` compiling without the feature in E1a and E1b.
  - `f35365d` (12 Dec, 18:55 −06:00): "Update stale indexed working hashes on the agent-first branch". It refreshes the working SHA-256 of seven `SOURCES.tsv` rows with no disposition changes: `apps/solidcraft-cli/src/main.rs`, `crates/ui-egui/src/lib.rs`, `crates/ui-egui/src/tickets.rs`, `crates/project/src/project/tickets.rs`, `crates/project/tests/ticket_store.rs`, `crates/mcp/src/document_guard.rs` and `crates/mcp/tests/ticket_write_hold.rs`.
- **In total** the move changes 3 files (+9/−7). It touches no production code.

The controller needs to decide one of these:

- (a) Record `f35365d` in the ledger and add it to E1e. The two `cfg` lines would make the brief's plain `cargo test --locked -p intcad-project` compile. The joint's own `SOURCES.tsv` already matches its bytes, so those rows reconcile to the merged bytes.
- (b) Accept the move as outside this snapshot and proceed with D1 `4eb6e64`, C1 `035fddc` and A2 `56d116c` only.

### E1e, continued after decision (a)

Status: **DONE_WITH_CONCERNS.**

- Final HEAD is `074547a7da0507de12099782ab27c27ab795dd8b`, tree `bcce01f2b843ba8414d299e3886f88e0d9ddb3ad`, on `local/v014-joint-rehearsal`. The worktree is clean: `git status --porcelain` is empty. No upstream is configured, and nothing was pushed.
- No GUI, CI or subagents were used. No test adaptation commit was needed.
- The only concern is the agent merge's default-context patch-id, which differs by one context line from E1a; it is explained below.
- The controller recorded `feat/work-items-agent-first` = `f35365dba1e238584957dc056154d3ae4cff0a2b` as the new assistant input. The handoff `git ls-remote` matched every expected head: `0c62231`, `76ad7a9`, `298e46a`, `f35365d`, `4eb6e64`, `035fddc` and `f54e4c2`; the local A2 branch is still `56d116c`.

#### Merges, each with `git merge --no-ff --no-commit`

| Step | Input (range) | Merge base | Merge commit | Tree |
| --- | --- | --- | --- | --- |
| Agent-first | `f35365d` (`f405cce..f35365d`) | `db460fd` (fallback) | `32805b7cb03be954642ba1c35a4509f09fae05f6` | `d5e43b6076627d5458875a5de35fcf137de214c4` |
| D1, #176 | `4eb6e64` (`12eef8e..4eb6e64`) | `12eef8e` | `df67dd1b291099c5bfaa624bb23b17e70cc8870d` | `4a4efe8a11036e40393c39c0a80ca30a5a3e7a44` |
| C1, #177 | `035fddc` (`8ab9e38..035fddc`) | `8ab9e38` | `b2682c58dbd939764913439c90f5f7c531cafa3b` | `3aa18efe5739374ff58b4b9cd549c42cae3ae9e5` |
| A2, #164 restore | `56d116c` (`f54e4c2..56d116c`) | `f54e4c2` | `074547a7da0507de12099782ab27c27ab795dd8b` | `bcce01f2b843ba8414d299e3886f88e0d9ddb3ad` |

In total, `ca0f2b1..074547a` touches 22 files (+1446/−177), all within the four ranges.

- **Agent-first (`f35365d`).** The joint has `f405cce`'s content but not its history, so Git fell back to `db460fd`. The real merge gave 9 conflicting files: `SOURCES.tsv` 3 hunks, `check.rs` 17, `deliver.rs` 3, `gate.rs` 1 (add/add), `panel_definition.rs` 1, `store.rs` 7, `work_items_closure.rs` 6 (add/add), `work_items_commands.rs` 48 and `work_items_gate.rs` 3 (add/add). It also **silently** re-added test blocks the joint already has: a second `read_closure_distinguishes_two_checks_that_differ_only_in_extents_mm` in `panel_goal.rs`, and about 1370 duplicated lines in `work_items_git.rs`.

  I resolved every file to the correct-base result (`git merge-tree --merge-base=f405cce`, which conflicts only in `SOURCES.tsv`):
  - The 8 files the move does not change keep the joint's bytes.
  - `work_items_closure.rs` and `work_items_commands.rs` keep the joint's bytes plus the two `#[cfg(feature = "test-support")]` lines.
  - `SOURCES.tsv` keeps the joint's 1319 rows unchanged. The seven rows the move refreshed agree on disposition and rights text, their hashes already match the joint's bytes, and the two changed test files have no row.

  The staged result changed exactly 2 files, +2 lines.
- **D1 (`4eb6e64`).** Only `SOURCES.tsv` conflicted. The three D1 files (`control.rs`, `execution_guard.rs`, `assistant_ticket_writes_tests.rs`) equal `4eb6e64`, and their rows equal D1's rows.
- **C1 (`035fddc`).** Only `SOURCES.tsv` conflicted. These files equal `035fddc`: `new_project.rs`, `new_project_baseline.rs`, `ui_kit/panel.rs` and `work-items-project.json`. `new_project_tests.rs` auto-merged; it differs from `035fddc` only by the joint's two existing `create` → `create_as(Actor::human("test"))` call sites. The three rows C1 changed equal C1's rows, including `new_project.rs` and `ui_kit/panel.rs` as `derived`.
- **A2 (`56d116c`).** Only `SOURCES.tsv` conflicted. All 11 A2 files equal `56d116c`: `account.rs`, `account-entry.json`, `billing.rs`, `device_code.rs`, `identity.rs`, `identity_status.rs`, `token_expiry.rs`, `account/mod.rs`, `account/panel.rs`, `account_entry.rs` and `locale_ids.rs`. Their 11 rows equal A2's rows, including `identity_status.rs` and `token_expiry.rs` as `derived`. `crates/account-native` is identical to `56d116c`.

`SOURCES.tsv` was reconciled with `/tmp/opencode/e1e.jjVi4JtA/reconcile_sources.py`:

- It keeps the joint's rows.
- Rows a fix changed take that fix's disposition and rights text. The script stops if the joint had also changed that text; it never had to.
- Rows only a fix has are added in the fix's position. None were needed.
- Hashes come from the merged bytes; every refreshed hash equals the fix's own row.

The result is 1319 rows, no row was added, and 0 rows mismatch.

#### Patch-id checks

The command was `git diff <prev> <merge> -- . ':!desktop/SOURCES.tsv' | git patch-id --stable`, compared with the same command on the fix's range:

| Merge | Merge patch-id | Range patch-id | Result |
| --- | --- | --- | --- |
| D1 `df67dd1` | `c2eaecbd8d332b7655cb66f2ee147a1e9f14f1f1` | `c2eaecbd…` | **match** |
| C1 `b2682c5` | `98306b1cf717b798f19d3c8b1f4795eb1682bd4f` | `98306b1c…` | **match** |
| A2 `074547a` | `2b4369061209edacdfb2fc18976aff334b3c3f33` | `2b436906…` | **match** |
| Agent-first `32805b7` | `19888b52dcfdccaac7898846411d6f79013048a7` | `0d9bad07744c70f7db8369fceb93b278d1f65b12` | **differs by one context line** |

The agent-first difference comes from `work_items_commands.rs`. The line before the inserted `cfg` is `std::fs::remove_dir_all(path).unwrap();` in `f405cce`, and E1a's ownership adaptation (`08cdf59`) removed that line from the joint. `work_items_closure.rs` matches per file (`2d004d38…`). With `-U0`, the added and removed lines are identical: both sides give `7ebc4b57fd857882ae2dd72fcc6c5036095ff243`.

#### Joint checks

Every check ran on `074547a`, with each run in its own empty subdirectory of `E=/tmp/opencode/e1e.jjVi4JtA`. Every Cargo command ran from `desktop/` with this prefix, using `--locked`, no `--target` and no `cargo clean`:

```sh
env PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH CARGO_TARGET_DIR=$PWD/../target CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 RUST_TEST_THREADS=3 TMPDIR=$E/<run>
```

| Check | Result |
| --- | --- |
| Every `SOURCES.tsv` row against its bytes (root notice rows resolve to `desktop/assets/render/notices/`) | exit 0: 1319 rows, 0 problems |
| `verify_vendor_notices.py --check` | exit 0: OK, 27 notice files |
| `tests/test_product_attribution.py` | exit 0: 14 OK |
| `.github/scripts` unittest | exit 0: 16 OK |
| `git diff --check`; `git diff --check ca0f2b1 HEAD` | exit 0; exit 0 |
| ui-egui: `account_entry`, `locale_ids`, `notice_words`, `web_text_order`, `dfm_review` | exit 0: 84, 7, 4, 13, 5 |
| `cargo test --locked -p solidcraft-account-native` | exit 0: 26 passed, doc 0. The lib test build gives 9 dead-code warnings; the crate is identical to `56d116c`. |
| `cargo test --locked -p solidcraft --bin intcad` | exit 101: **542 passed, 3 failed**, 0 warnings. The failures are only the three known ones (below). |
| Required groups in the host suite | `account::` 169 passed; names containing `account` 194 passed; `assistant_web::new_project_tests` 37; `prefs_tickets_tests` 9; `assistant_ticket_writes_tests` 8, including **`every_listed_read_passes_a_signed_out_chat_turn` ok**. All with 0 failures. |
| `cargo test --locked -p intcad-project` (plain, no feature) | **compiles** (0 warnings), exit 0: **622 passed, 0 failed, 26 ignored** (lib 302, ticket_store 18, closure 17, commands 115, gate 42, git 109, goal 19). Build and run TMPDIRs **empty**. |
| `cargo test --locked -p intcad-project --features test-support` | exit 0: **627 passed, 0 failed, 26 ignored** (closure 19, commands 117, gate 43). Build and run TMPDIRs **empty**. |
| `cargo test --locked -p solidcraft-mcp` | exit 0: lib 1, ticket_write_hold 6, doc 0. 6 lib-test warnings, unchanged crate. |

The three known host failures:

- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`: `main.rs:2472:9`, "Black is a dark theme".
- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`: epaint `textures.rs:337`, "Dropped TexturesDelta with 1 unapplied deltas".
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`: epaint `textures.rs:337`, "Dropped TexturesDelta with 40 unapplied deltas".

TMPDIR observations, outside the Project requirement:

- **ui-egui** left `opencode/` and `.bun-1000-*.so` again, from the installed `opencode` CLI that agent discovery runs.
- **Host** left 9 directories from the same pre-existing helpers as in E1b. `intcad-identity-test` now appears 3 times instead of once, because A2 adds tests that use the existing `account.rs:3211` helper.
- **Python, account-native, Project (both runs) and MCP** left nothing.

#### Gaps

- **Carried.** `3c4c836` (the trailers fix) still exists only in the joint. The agent-first gates resolve handoff item 2 for plain `cargo test -p intcad-project`.
- **A2 is under scoped re-review.** If it changes, the delta needs another merge.
- **Route unchanged.** There is still no Assistant route that runs Client commands, so the D1 rule, including the two new reads, remains verified at the guard decision only.
- **Not run.** Linux only. Windows and macOS, GUI and VM, CI and an independent review of E1e were not run.

## E1f

Status: **DONE.**

- Final HEAD is `512081ffccbe39c321294bef8fa2e005ad6cac6a`, tree `078b2ec9249e5c88505b6a99671988241e3bbc93`, on `local/v014-joint-rehearsal`. The worktree is clean: `git status --porcelain` is empty. No upstream is configured, and nothing was pushed.
- No GUI, CI or subagents were used.
- Evidence is in `E=/tmp/opencode/e1f.JjTLnGDN`, with each run in its own empty subdirectory. Every Cargo command used the E1e prefix, `--locked`, no `--target` and no `cargo clean`.

**Heads.** `git ls-remote origin` matched the ledger, so I continued:

| Branch | Head |
| --- | --- |
| `develop` | `0c62231` |
| #101 | `76ad7a9` |
| #145 | `298e46a` |
| agent-first | `f35365d` |
| D1 | `4eb6e64` |
| C1 | `035fddc` |
| A2, `fix/v014-restore-164` (PR #181) | `0f1ff57d4e61774f0d002b1d336374af643aa1c8` |
| A1 | `f54e4c2` (unchanged) |

**Merge.** `git merge --no-ff --no-commit 0f1ff57` onto `074547a`, with merge base `56d116c` (an ancestor of `0f1ff57`). The range is two commits: `744be8c` (a bounded shutdown wait for the current restart worker) and `0f1ff57` (cancelled restart checks start no new identity requests). It touches 3 files, +217/−17.

- The merge had no conflicts. Merge commit `512081ffccbe39c321294bef8fa2e005ad6cac6a`, tree `078b2ec9249e5c88505b6a99671988241e3bbc93`.
- `account.rs` and `identity.rs` equal `0f1ff57`.
- `SOURCES.tsv` needed no manual change. Git's merge kept the same 1319 paths, both changed rows equal A2's rows (disposition and rights text included), and every hash matches the merged bytes.

**Patch-id.** The command `git diff <prev> <merge> -- . ':!desktop/SOURCES.tsv' | git patch-id --stable` gives `a3973686cde25acfa8d962435a5416ba0232e7f8`. The same command on `56d116c..0f1ff57` gives `a3973686…`: **match**.

**Checks on `512081f`:**

| Check | Result |
| --- | --- |
| Every `SOURCES.tsv` row against its bytes (the three root notice rows resolve to `desktop/assets/render/notices/`) | exit 0: 1319 rows, 0 problems |
| Vendor notices | exit 0: OK, 27 files |
| Attribution | exit 0: 14 OK |
| `.github/scripts` | exit 0: 16 OK |
| `git diff --check`; `git diff --check 074547a HEAD` | exit 0; exit 0 |
| `cargo test --locked -p solidcraft-account-native` (recompiled) | exit 0: 26 passed, doc 0. The lib test build still gives 9 dead-code warnings. |
| `cargo test --locked -p solidcraft-ui-egui --test account_entry --test locale_ids` (recompiled) | exit 0: 84 and 7 passed |
| `cargo test --locked -p solidcraft --bin intcad` | exit 101: **546 passed, 3 failed**, 0 warnings. Only the three known failures (`msaa_tests::a_fresh_install_starts_in_black…` at `main.rs:2472:9` "Black is a dark theme"; `nav_bridge::tests::each_frame_hands_the_view…` and `viewport_tests::fullscreen_bar_clears_native_chrome…`, both epaint "Dropped TexturesDelta"). **No timeout:** no "has been running for over 60 seconds" line. `account::` 174 passed and names containing `account` 199 passed, both with 0 failures. |
| `cargo test --locked -p intcad-project` (no features) | exit 0, 0 warnings: **622 passed, 0 failed, 26 ignored** (lib 302, ticket_store 18, closure 17, commands 115, gate 42, git 109, goal 19). Build and run TMPDIRs **empty**. |

TMPDIR observations:

- **Host** left 9 directories from the same pre-existing helpers (`intcad-identity-test` twice this run).
- **ui-egui** left the local `opencode` CLI's `opencode/` and `.bun-*.so`.
- **Python, account-native and Project** left nothing.

**Gaps:** as in E1e. In addition, Windows was not run for this A2 delta, and the E1f merge itself had no independent review.

## E1h

Status: **DONE.**

- Final HEAD is `06b457955b910db4cb45616b421fc42d56532ce9`, tree `5e45acbd1046d3419cfc072c74952fd51f3ec01b`, on `local/v014-joint-rehearsal`. The worktree is clean: `git status --porcelain` is empty. No upstream is configured, and nothing was pushed.
- As instructed, **no Cargo command ran**: the two ranges change only comments and `SOURCES.tsv` text, and the final GUI acceptance on `512081f` stands.
- Evidence is in `/tmp/opencode/e1h.4I7wYvVa`.

**Heads.** `git ls-remote origin` showed `fix/v014-work-items-entry` = `d61e420ad5e83880fda218ea74e753eebd27276b` and `fix/v014-restore-164` = `4e5b6170e47dc62a6bd77631ff602ea93227d3cf`, both as expected. The other branches are unchanged: `develop` `0c62231`, #101 `76ad7a9`, #145 `298e46a`, agent-first `f35365d`, C1 `035fddc`, A1 `f54e4c2`.

**Merges.** Both used `git merge --no-ff --no-commit`, and each merge base equals the joint's previous input:

| Input | Range | Merge commit | Tree | Conflicts | Patch-id over `. ':!desktop/SOURCES.tsv'` |
| --- | --- | --- | --- | --- | --- |
| D1 `d61e420` (#176) | `4eb6e64..d61e420` | `1f6805f9654ca6613c1f3e537353bc87cb8f3e18` | `ed1abe73d0a03e7342c51f12111b753a26689c72` | none | merge `7293c39606bf5904ff482f208eba66fffcbd6209` = range `7293c396…`: **match** |
| A2 `4e5b617` (#181) | `0f1ff57..4e5b617` | `06b457955b910db4cb45616b421fc42d56532ce9` | `5e45acbd1046d3419cfc072c74952fd51f3ec01b` | none | both diffs are 0 bytes, so both patch-ids are empty: **match** |

- **D1 `d61e420`** ("Correct which builds stored Tickets off") changes only `//!`, `//` and `///` comment lines, in `prefs_tickets_tests.rs` and `crates/ui-egui/src/prefs.rs`. Both files equal `d61e420`. The `prefs.rs` row equals D1's: `derived`, hash `b421524e…`.
- **A2 `4e5b617`** ("Document why saved sign-in status and token expiry are derived") changes only the rights text of the `identity_status.rs` and `token_expiry.rs` rows. Both rows equal A2's and stay `derived`.

`SOURCES.tsv` needed no manual change. Git's merge kept the same 1319 paths with each fix's rows, and every hash matches the merged bytes. In total, `512081f..06b4579` touches 3 files, +20/−19.

**Checks on `06b4579`:**

| Check | Result |
| --- | --- |
| Every `SOURCES.tsv` row against its bytes (the three root notice rows resolve to `desktop/assets/render/notices/`, all `verbatim-notice`) | exit 0: 1319 rows, 0 problems |
| `tests/test_product_attribution.py` | exit 0: 14 OK |
| `verify_vendor_notices.py --check` | exit 0: OK, 27 files |
| `.github/scripts` unittest | exit 0: 16 OK |
| `git diff --check`; `git diff --check 512081f HEAD` | exit 0; exit 0 |

The Python TMPDIR was empty afterwards.

**Gaps.** As in E1f. Tests were not rerun for these comment-only and inventory-text changes, by instruction.
