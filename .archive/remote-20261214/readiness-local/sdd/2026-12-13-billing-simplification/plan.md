# Billing log lines and a load-tolerant sign-in test: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make every Direct Control billing step visible in the app log, and stop one sign-in test from failing under load.

**Architecture:** Add one small formatting function plus call sites in `crates/ui-egui/src/control.rs`, using the existing `solidcraft_engine::note!` sink so the lines land in the app log next to the account lines. Make a one-line deadline change in a host test helper. No behavior change.

**Tech Stack:** Rust 1.99.1, Cargo (offline, `--locked`), egui.

**Spec:** [design.md](design.md) (approved 2026-12-13).

## Global Constraints

- Base: Client `develop` at `ec76fcb1150f36fee5019c105803db603035cd7e`. Branch: `fix/v014-billing-logs`.
- Log lines may carry only the operation ID, the capability or entry name, the event and the outcome or refusal code. Never a token, credential, proof, email, account ID or label, path, or request body.
- No change to admission, settlement, release or retry behavior. No new retry or drain of `pending_settlements`.
- Refresh `desktop/SOURCES.tsv` rows for changed tracked files. A new test file gets a `locally-authored` row.
- `ui-egui` library unit tests don't compile on `develop` (`predict_tests.rs` is missing), so tests go in `crates/ui-egui/tests/`.

## Review Focus

- An unknown or failed finalize must still produce a line, so that a deferral is visible.
- No secret-bearing type can reach the formatter. Its parameters are an `OperationId`, a `&'static str` event, a capability or entry name, and an outcome code.

---

### Task 1: Billing log lines for Direct Control

**Files:**
- Modify: `desktop/crates/ui-egui/src/control.rs`. Call sites:
  - the successful admission in `admit_once` (~735);
  - `release_unstarted_with` (~840), for released and for deferred (the push at ~825);
  - the settlement path (~1540–1610), for settled with result and for deferred with code.
- Test: `desktop/crates/ui-egui/tests/billing_log.rs` (new).

**Interfaces:**
- Produces: `pub fn billing_log_line(event: BillingEvent, operation: &OperationId, subject: &str, outcome: &str) -> String`, where `pub enum BillingEvent { Admitted, Settled, Released, Deferred }`. Both are exported from `solidcraft_ui_egui::control`, or re-exported where the integration tests can reach them.

- [ ] **Step 1: Write the failing test** in `tests/billing_log.rs`. It checks that `billing_log_line(BillingEvent::Deferred, &op("op_test0001"), "direct_control", "AuthUnavailable")` equals `"billing: deferred op_test0001 direct_control AuthUnavailable"`, and one similar case for each of `Admitted`, `Settled` and `Released`.
- [ ] **Step 2:** Run `cargo test --locked -p solidcraft-ui-egui --test billing_log`. Expected: it fails to compile, because `billing_log_line` doesn't exist yet.
- [ ] **Step 3:** Implement `billing_log_line`, then call `solidcraft_engine::note!("{}", billing_log_line(…))` at each call site above. Each admission, settlement, release and deferral logs exactly once.
- [ ] **Step 4:** Run the test again, then `cargo test --locked -p solidcraft --bin intcad` (the 3 known failures are expected).
- [ ] **Step 5:** Refresh SOURCES. Run attribution, vendor notices and `git diff --check`. Commit.

### Task 2: Load-tolerant `wait_for_login`

**Files:** Modify `desktop/apps/solidcraft/src/account.rs`, test helper `wait_for_login` (~8325): change its deadline from 5 s to 30 s. Only this helper changes.

- [ ] **Step 1:** Make the change.
- [ ] **Step 2:** Run `cargo test --locked -p solidcraft --bin intcad -- account` and confirm it passes.
- [ ] **Step 3:** Refresh SOURCES and commit.

### Task 3 (controller, no code)

- [ ] Comment on #180 with the server-expiry fact and the user's decision, then close it as a known limitation.
- [ ] Open one tracking issue for the deferred items in the design.
- [ ] After review, push and open a PR to `develop`. Merge only with the user's approval.
