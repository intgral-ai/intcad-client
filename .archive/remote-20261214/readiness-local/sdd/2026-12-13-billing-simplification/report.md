# Report: Tasks 1 and 2

Status: **DONE_WITH_CONCERNS** (the concerns are scope notes, listed below. No check failed beyond the three known failures.)

- Worktree: `/home/hyjing/Code/intgral/client-014-account`, branch `fix/v014-billing-logs`, base `develop` `ec76fcb1150f36fee5019c105803db603035cd7e`.
- Commits (not pushed; the working tree is clean after them):
  - Task 1: `45ca1c6be101d27f52f0564e7639f769f26a08af`, "Log each Direct Control billing step in the app log".
  - Task 2: `a396ebcc5ff844b258042959f768d9e640c75529`, "Give the sign-in test helper a load-tolerant 30 s deadline".
- Toolchain: Rust 1.99.1 (`/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1`), offline, `--locked`, no `--target`, `CARGO_TARGET_DIR=client-014-account/target`.
- There was no push, GUI run, CI run or subagent.

## Files

| File | Change | New desktop SHA-256 |
| --- | --- | --- |
| `desktop/crates/ui-egui/src/control.rs` | `BillingEvent`, `billing_log_line` and the log calls | `24fc5cba2098f40760dabc835f7788834e24dad8e56a664a33c6b763ce51d056` |
| `desktop/crates/ui-egui/tests/billing_log.rs` | new test | `c89af8da06bc7ea93de6894e7b13d5e67edd0f6af1ed89a95a598082e6d337b7` |
| `desktop/apps/solidcraft/src/account.rs` | `wait_for_login` deadline changed from 5 s to 30 s (one line) | `ec703f3fc2cc2f67c1e481cc8817a4e36155deeb85109b4a1e158c2a9d531918` |
| `desktop/SOURCES.tsv` | refreshed the hashes for `control.rs` and `account.rs`; added a `locally-authored` row for `tests/billing_log.rs` after `account_entry.rs` | n/a |

## Line format

`billing: <event> <operation_id> <capability> <outcome>`. For example: `billing: deferred op_… control AuthRequired`.

- `billing_log_line(event: BillingEvent, operation: &OperationId, subject: &str, outcome: &str) -> String`. It is exported from `solidcraft_ui_egui::control`.
- The subject at every call site is `grant.capability().wire()`, a `&'static str`.
- The outcome is `ok` for an admission. Otherwise it is the `Debug` name of a `RefusalCode` or `BillingResult`, such as `UnsafeToStart`, `AuthUnavailable` or `Succeeded`. This matches the existing `settlement_notice_json`.
- No call site passes a token, proof, account, scope, path, message or body. `Refusal.message` is never used.
- The sink is `solidcraft_engine::note!`, which writes to stderr. The account lines use the same sink.

## Call sites covered (all in `control.rs`, line numbers at `45ca1c6`)

| Event | Site | Why it fires exactly once |
| --- | --- | --- |
| admitted | `admit_control_request`, the `Ok(grant)` arm (~661) | The only place a server grant becomes `NewlyAdmitted`. In production it is reached only through `admit_for_app`, from `admit_once` (~787) and the `handle` fallback (~2338), so each fresh admission logs once. A stored admission that is resumed doesn't call it again. |
| released / deferred | `release_admission` (~829, ~831): `Ok` gives released with the reason; `Err` gives deferred with the refusal code, logged next to the existing `pending_settlements` push | One function, shared by `release_unstarted_with`, `release_unstarted`, `release_reissue_unstarted`, and the fresh-admission releases in `admit_once` (~796) and `handle` (~2355). The existing `req.admission.take()` guards keep it to one call per admission. |
| deferred | `settle_result`: commit authority lost, with the drop code (~1585) | One line per push. |
| deferred | `settle_result`: the terminal status lookup fails, `AuthUnavailable` (~1600) | One line per push. |
| deferred | `settle_result`: no billing source, `AuthUnavailable` (~1611) | One line per push. |
| released | `settle_result`: release `Ok`, with the reason (~1619) | |
| deferred | `settle_result`: release `Err`, with the code (~1625) | One line per push. |
| settled | `settle_result`: commit `Ok` with `Unknown` evidence, giving `settled … Unknown`, next to the existing push of the `Unknown` notice (~1633) | An unknown finalize still produces one line. |
| settled | `settle_result`: commit `Ok` (~1638), with the result (`Succeeded`) | |
| deferred | `settle_result`: commit `Err`, with the code (~1643) | One line per push. |

Every `pending_settlements.push` in `control.rs` now has exactly one line next to it. Evidence: in the full host run, each of the 12 operations that logged produced exactly one `admitted` line and exactly one closing line (`settled`, `released` or `deferred`).

The only non-logging edit is in `settle_result`: `if !decision.allowed() && let Commit(_) = action` became `if let CommitDecision::Drop { code } = decision && let Commit(_) = action`, so that the code is available for the deferred line. `CommitDecision` has only `Allow` and `Drop { code }`, so the condition is unchanged.

## Concerns and scope notes

1. **Admission is logged in `admit_control_request`, not inside `admit_once`.** This is deliberate. `handle` has a second admission seam through `admit_for_app`, and logging in `admit_once` alone would miss it. As a side effect, test callers of `admit_control_request` in `account.rs` and `control_server.rs` also print an admission line whenever their port grants one.
2. **The lines aren't filtered to `EntryCategory::DirectControl`.** Any controlled entry that passes through these shared functions logs, and the capability names it (`control`, `mcp`, `harness`, …). Filtering would have meant threading the entry into `release_admission` and `settle_result`.
3. **Some paths deliberately get no line, because this client neither settles nor defers anything there. All of this is existing behavior and unchanged:**
   - `settle_result` returns early when the operation is already terminal: either `Drop { OperationFinalized }`, or a server status of `Charged`, `Released` or `Expired`.
   - `release_admission` does nothing when `billing_source()` is `None`. It attempts no release and pushes nothing, so the hold is left to server expiry.
   - Out of scope (not Direct Control and not in the plan): bridge (`GuiBridgeMcp`) settlement in `settle_bridge_intent` and its `Deferred` notice in `handle`, `dfm_review.rs`, and `crates/mcp/src/account.rs`.
4. **`note!` writes straight to stderr, which libtest doesn't capture.** The test output therefore shows 24 `billing:` lines with synthetic operation IDs. I didn't check that the lines reach the app's log file, because that needs a GUI run, which was out of scope.
5. The integration test covers the formatter only. No test asserts the call sites; the evidence for them is the host-suite trace above.

## Commands and results

All Cargo commands were run from `desktop/` with:

```
env PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH CARGO_TARGET_DIR=$PWD/../target CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 RUST_TEST_THREADS=3
```

### Task 1

**RED:** I wrote `tests/billing_log.rs` before any implementation, then ran:

```
cargo test --locked -p solidcraft-ui-egui --test billing_log     # exit 101
error[E0432]: unresolved imports `solidcraft_ui_egui::control::BillingEvent`, `solidcraft_ui_egui::control::billing_log_line`
 --> crates/ui-egui/tests/billing_log.rs:6:35
  |                                   no `BillingEvent` in `control`
  |  no `billing_log_line` in `control`
error: could not compile `solidcraft-ui-egui` (test "billing_log") due to 1 previous error
```

**GREEN:**

```
cargo test --locked -p solidcraft-ui-egui --test billing_log     # exit 0
test each_billing_event_has_one_fixed_line ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

The test asserts these four lines:

- `"billing: deferred op_test0001 direct_control AuthUnavailable"`
- `"billing: admitted op_test0002 control ok"`
- `"billing: settled op_test0003 control Succeeded"`
- `"billing: released op_test0004 control UnsafeToStart"`

**Full host suite:**

```
cargo test --locked -p solidcraft --bin intcad                   # exit 101
test result: FAILED. 373 passed; 3 failed; 0 ignored; 0 measured; 0 filtered out
failures:
    msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme
    nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on
    viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working
```

Only the three known failures occurred. The build produced no compiler warnings.

### Task 2

```
cargo test --locked -p solidcraft --bin intcad -- account        # exit 0
test account::tests::a_prompt_sign_in_after_a_failed_switch_does_not_adopt_the_context ... ok
test result: ok. 192 passed; 0 failed; 0 ignored; 0 measured; 184 filtered out
```

### Repository checks

I ran these from the repository root after each task, and they gave the same result both times:

| Command | Result |
| --- | --- |
| `python3 -B tests/test_product_attribution.py` | `Ran 14 tests` `OK` |
| `python3 -B desktop/tools/verify_vendor_notices.py --check` | `OK: 27 notice files, all hashes and embedded substrings verified; NOTICE-BUNDLE.md sha256=2b255b08…` |
| `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | `Ran 16 tests` `OK` |
| `git diff --check`, plus `git diff --cached --check` for Task 1's new file | no output, exit 0 |

## Not done (Task 3, owned by the controller)

- The comment on and closure of #180.
- The tracking issue.
- The push and the PR.

## Fix round 1

Commit `b3bf0465ace1b12c88ac36eb7fbe950f033c3ebf`, "Log an unreleased admission when no billing source is available", on top of `a396ebc`; not pushed. `release_admission` now logs `billing: unreleased <op> <capability> no_source` (new `BillingEvent::Unreleased`, capability from `grant.capability().wire()`) when `app.billing_source()` is `None`, then returns without releasing as before. Test-first: RED `cargo test --locked -p solidcraft-ui-egui --test billing_log` exit 101, `error[E0599]: no variant, associated function, or constant named 'Unreleased' found for enum 'BillingEvent'`; GREEN exit 0, `1 passed`. Full host suite `cargo test --locked -p solidcraft --bin intcad`: 373 passed, 3 failed (only the known `msaa_tests`, `nav_bridge`, `viewport_tests`); no warnings. SOURCES hashes refreshed: `control.rs` `ae65151e7486e3bc06963a8696c52959f0fd54fefbf252257d2cc2f8c0bbe59e`, `tests/billing_log.rs` `b94695bfd44c45c0018d5683a7b1a147e6927ec26e09b65eec5aa05e53310fd3`. Attribution (14 OK), vendor notices (27 files OK), `.github/scripts` (16 OK), `git diff --check` and `git diff --cached --check` clean. This closes concern 3's `billing_source()` `None` gap; the already-terminal early returns in `settle_result` still log nothing by design.
