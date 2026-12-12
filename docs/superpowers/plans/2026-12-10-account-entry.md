# Account entry implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task gets a RED log, a GREEN log and a fresh task review.

**Goal:** Deliver Client #136: one title-bar account button and panel, truthful credits and email after sign-in, and a one-press sign-in on a page that already carries the code.

**Architecture:** The desktop host (`apps/solidcraft/src/account.rs`) owns network and keyring work and publishes `AccountView` snapshots; the window thread only reads them. `account-native` carries the provider's email through sign-in and refresh into the identity record. `ui-egui` renders one account panel; Chat and Review keep a one-line prompt.

**Tech stack:** Rust (pinned by `rust-toolchain.toml`), egui/eframe, serde/serde_json. All commands run from `desktop/`.

**Spec:** intcad-doc `docs/future/account-entry.md` at `cdfd21b` ([Documentation PR #73](https://github.com/intgral-ai/intcad-doc/pull/73)), approved 2026-12-10. Issues: #137 (Tasks 1–7), #138 (walkthrough, gates Task 9), #139 (Tasks 8–11), #140 (Tasks 12–14).

**Branches:** One branch and PR per issue, from `develop` (`6cb155f` at planning time): `feat/account-entry-137`, `feat/account-entry-139` (stacked on 137 until it merges), `feat/account-entry-140`. This plan is the first commit of the #137 PR.

## Global Constraints

- Non-test code has no `unwrap`, `expect`, `panic!` or new `unsafe`; errors are `Result`; provider and Server JSON is hostile input.
- No paint pass calls the account port, the network or the keyring. Network work runs on host worker threads.
- Colors, radii and font sizes come from `crate::theme::Tokens`; no hard-coded Silence values. Panel width about 320 px, inner padding 16 px.
- New strings go in `desktop/assets/locales/pending/account-entry.json` with `en` and `zh` at least; ids start with `account.` (scanned by `crates/ui-egui/tests/locale_ids.rs`). Remove ids no code uses any longer.
- Every changed migrated file gets its new `desktop_sha256` (and `verbatim` → `derived`) in `desktop/SOURCES.tsv`; every new file gets a row with source hash `-` and disposition `locally-authored`, in the same PR.
- Email: at most 254 bytes, contains `@`, no control characters. It never appears in logs, `Debug` output, crash or issue reports, or Server requests.
- Credit fetch triggers, exactly: session activation; panel open when the last snapshot is older than 60 s or failed; **Refresh** at most once per 5 s; 2 s after the last settlement-counter change. No timer.
- The browser opens only from a trusted platform gesture (`SolveApp::trusted_click`). MCP, control and the CLI never open the panel or the browser.
- The sign-in code is always visible while waiting ([RFC 8628 §3.3.1](https://www.rfc-editor.org/rfc/rfc8628#section-3.3.1)).
- Scenario handles: `titlebar:account`, `account:sign_in`, `account:sign_in_browser`, `account:refresh_credits`, `account:sign_out`, `account:switch_account`, `agent_chat:sign_in`, `review:sign_in`. Remove `titlebar:account_status`, `account:start`, `account:overflow`.
- Checks per task: `cargo test --locked -p solidcraft-account-native --lib`, `cargo test --locked -p solidcraft --bin intcad -- account`, `cargo test --locked -p solidcraft-ui-egui --test account_entry`, and `cargo clippy --locked -p <crate> -- -D warnings` for each changed crate. No `--target` for native builds. Leave packaging and cross-platform runs to CI.

## Review Focus

1. An internal build older than this change reads a record that carries an email and reports it as damaged. Expected: a record without an email serializes with no `email` key, byte for byte as today (Task 2, `meta_without_email_has_no_email_key`).
2. A refresh response with no email, or an invalid one, for the same account. Expected: the stored email is kept (Task 2, `refresh_keeps_the_email_when_the_response_has_none`).
3. A credit snapshot that returns after sign-out or account switch. Expected: it is dropped and never shown (Task 7, `snapshot_for_a_previous_login_is_dropped`).
4. A very narrow window (520 px) with a long translated label. Expected: the button falls back to its compact form and never overlaps the window buttons (Task 9, width list includes 520).
5. A synthetic click from a scenario step or control on **Sign in**. Expected: sign-in may start, the browser never opens (Task 13, `synthetic_sign_in_press_never_opens_the_browser`).

---

## Slice 1 (#137): credits and email data

### Task 1: Display email parser

**Files:**
- Create: `crates/account-native/src/display_email.rs`
- Modify: `crates/account-native/src/lib.rs` (add `mod display_email;` in sorted position; `pub use display_email::display_email;`)

**Interfaces:**
- Produces: `pub fn display_email(value: &serde_json::Value) -> Option<String>` (reads `/user/email`); `pub(crate) fn valid_display_email(email: &str) -> bool`.

- [ ] **Step 1: Write the failing tests** in an inline `#[cfg(test)] mod tests`:
  `reads_user_email` (`{"user":{"email":"name@example.com"}}` → `Some("name@example.com")`), `rejects_missing_or_non_string` (no `user`, `email: 7` → `None`), `rejects_without_at`, `rejects_control_characters` (`"a\u{7}@b"`), `rejects_over_254_bytes` (`"a".repeat(243) + "@example.com"` is 255 bytes → `None`; 254 bytes → `Some`).
- [ ] **Step 2: Run** `cargo test --locked -p solidcraft-account-native --lib display_email` → FAIL (unresolved items).
- [ ] **Step 3: Implement** both functions. No trimming or case changes; the value is shown as the provider sent it.
- [ ] **Step 4: Run** the same command → PASS.
- [ ] **Step 5: Commit** with the `SOURCES.tsv` rows: `git commit -m "Read the provider email for display (#137)"`.

### Task 2: Email in the identity record

**Files:**
- Modify: `crates/account-native/src/identity_store.rs:51-157,322-346` (`StoredIdentity`, `IdentityMeta`, `from_record`, `valid`, load mapping, `Debug`)
- Modify: `crates/account-native/src/identity_transport.rs:31-36,150-162` (`RefreshResponse`, `parse_success`)
- Modify: `crates/account-native/src/identity.rs:264-270,404-531,784-812,968-992` (`IdentityStatus`, adopt functions, `status`, `rotated_record`)
- Modify: `apps/solidcraft/src/account.rs` test literals of `RefreshResponse` and calls of `adopt_verified_login*`

**Interfaces:**
- Consumes: `valid_display_email` (Task 1), `display_email` (Task 1).
- Produces:
  - `StoredIdentity.email: Option<String>`; `IdentityMeta.email` with `#[serde(default, skip_serializing_if = "Option::is_none")]`; keep `deny_unknown_fields`.
  - `RefreshResponse.email: Option<String>`.
  - `IdentityStatus::Active { account_id, login_generation, token_generation, expires_at_unix, email: Option<String> }`.
  - `adopt_verified_login_if_current(&self, provider_account_id, verified_account_id, access_token, refresh_token, issued_at_unix, expires_at_unix, session_binding, email: Option<&str>, current)`; `adopt_verified_login(.., session_binding, email: Option<&str>)`; `adopt_login` passes `None`.

- [ ] **Step 1: Write the failing tests.**
  - `identity_store.rs` inline tests: `meta_without_email_has_no_email_key` (`serde_json::to_string(&IdentityMeta::from_record(&record))` does not contain `"email"`); `meta_round_trips_the_email`; `meta_with_an_invalid_email_is_not_valid` (`"no-at-sign"` → `valid() == false`); `debug_does_not_print_the_email`.
  - `identity_transport.rs` inline test: `parse_success_reads_the_user_email` (body with `user.email` → `Some`; without → `None`; the call still succeeds without an email).
  - `identity.rs` inline tests of `rotated_record`: `refresh_replaces_the_email`, `refresh_keeps_the_email_when_the_response_has_none`.
  - `apps/solidcraft/src/account.rs` test: `active_status_carries_the_stored_email` (seed an identity with `Some("name@example.com")`, `identity.status()` matches `Active { email: Some(..), .. }`).
- [ ] **Step 2: Run** `cargo test --locked -p solidcraft-account-native --lib identity` and `cargo test --locked -p solidcraft --bin intcad -- account::tests::active_status_carries_the_stored_email` → FAIL.
- [ ] **Step 3: Implement.** `rotated_record` sets `old.email = Some(email)` only when `response.email` is `Some` (the account is already checked equal). `status()` copies `record.email` into `Active`.
- [ ] **Step 4: Run** both commands → PASS. Run the whole `-- account` filter to catch updated literals.
- [ ] **Step 5: Commit** `"Keep the provider email in the identity record (#137)"`.

### Task 3: Device-code sign-in carries the email

**Files:**
- Modify: `crates/account-native/src/device_code.rs:203-208,287-300,348-356`
- Modify: `crates/account-native/src/credentials.rs:304-335` (`ProviderSession`)
- Modify: `apps/solidcraft/src/account.rs:600-675` (`run_login`), tests `token_body` (2877)

**Interfaces:**
- Consumes: `display_email` (Task 1); `adopt_verified_login_if_current(.., email, ..)` (Task 2).
- Produces: `ProviderSession::with_email(self, email: Option<String>) -> Self` (`pub(crate)`), `ProviderSession::email(&self) -> Option<&str>`; `DeviceCodeAuthorization.email`.

- [ ] **Step 1: Write the failing tests** in `apps/solidcraft/src/account.rs` tests: `sign_in_stores_the_provider_email` (a `token_body()` variant whose `user` has `"email": "name@example.com"`; after `LoginPhase::Done` and `poll()`, `runtime` identity status is `Active { email: Some("name@example.com"), .. }`); `sign_in_without_an_email_stores_none`.
- [ ] **Step 2: Run** `cargo test --locked -p solidcraft --bin intcad -- account::tests::sign_in_` → FAIL.
- [ ] **Step 3: Implement.** `poll()` reads `display_email(&value)`; `authorized_provider()` calls `.with_email(..)`; `run_login` passes `provider.email()`.
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: Commit** `"Carry the email from device-code sign-in into the identity record (#137)"`.

### Task 4: View fields and the email in the host view

**Files:**
- Modify: `crates/ui-egui/src/account/mod.rs:101-187` (`AccountView`, `signed_out`, `unavailable`)
- Modify: `apps/solidcraft/src/account.rs:1590-1619,2059-2108,2122-2150,2256-2260` (port fields, `poll_identity`, `signed_in_view`, `view`), revoke paths

**Interfaces:**
- Produces: `AccountView { .., account_email: Option<String>, credits_at: Option<Timestamp>, credits_stale: bool, credits_refreshing: bool }` (`Timestamp` is `account::Timestamp`, seconds since the epoch); `fn signed_in_view(account: String, email: Option<String>) -> AccountView`; `DesktopAccountPort.email: Option<String>`.

- [ ] **Step 1: Write the failing tests** (host): `signed_in_view_carries_the_email`; `poll_identity_publishes_the_email` (restart verification of a seeded identity with an email → `port.view().account_email == Some(..)`); `sign_out_clears_the_email` (`sign_out()` then `view().account_email == None`).
- [ ] **Step 2: Run** `cargo test --locked -p solidcraft --bin intcad -- account::tests::` filtered on the three names → FAIL.
- [ ] **Step 3: Implement.** `poll_identity` reads `Active { account_id, email, .. }`. Every revoke path clears `self.email`. `account_label` stays the Server account ID.
- [ ] **Step 4: Run** → PASS; then `cargo build --locked -p solidcraft` to confirm all `AccountView` literals compile.
- [ ] **Step 5: Commit** `"Show the stored email in the account view (#137)"`.

### Task 5: Credit mapping and fetch schedule

**Files:**
- Create: `apps/solidcraft/src/account_credits.rs`
- Modify: `apps/solidcraft/src/main.rs` (add `mod account_credits;` after `mod account;`)

**Interfaces:**
- Produces:
  - `pub(crate) struct CreditSnapshot { pub account: String, pub login_generation: u64, pub availability: Availability, pub at: Timestamp }`
  - `pub(crate) fn apply_credits(view: AccountView, snapshot: Option<&CreditSnapshot>, stale: bool, refreshing: bool) -> AccountView` (changes only a `signed_in` view)
  - `pub(crate) struct CreditSchedule` with `new()`, `on_activation(&mut self, now: Instant) -> bool`, `on_panel_open(&mut self, now: Instant) -> bool`, `on_refresh(&mut self, now: Instant) -> bool`, `on_settlement(&mut self, counter: u64, now: Instant)`, `due(&mut self, now: Instant) -> bool`, `started(&mut self, now: Instant)`, `finished(&mut self, ok: bool, now: Instant)`, `reset(&mut self)`
  - `const PANEL_STALE_AFTER: Duration = 60 s`, `REFRESH_MIN_GAP: Duration = 5 s`, `SETTLE_DEBOUNCE: Duration = 2 s`

- [ ] **Step 1: Write the failing tests** (inline):
  - `maps_a_usable_balance`: `Availability { online: true, version_supported: true, model_available: true, balance: 130, held: 2, reasons: vec![] }` → `available == Some(128)`, `held == 2`, `chat_available`, `tool_blocked == None`.
  - `zero_with_held_is_credits_held` (`balance: 2, held: 2` → `Some(RefusalCode::CreditsHeld)`); `zero_without_held_is_exhausted` (`balance: 0` → `CreditsExhausted`, `chat_available` still true).
  - `a_reason_blocks_tools_and_chat` (`reasons: vec![EmailUnverified]` → `tool_blocked == Some(EmailUnverified)`, `!chat_available`); `unsupported_version_blocks_chat`.
  - `no_snapshot_leaves_credits_unknown` (`available == None`, `!credits_stale`); `signed_out_view_is_unchanged`.
  - Schedule: `activation_fetches`; `panel_open_fetches_only_when_stale_or_failed` (ok at t → false at t+59 s, true at t+61 s; failed → true at once); `refresh_is_rate_limited` (t → true, t+4 s → false, t+5 s → true); `settlement_waits_for_quiet` (counter change at t → `due` false at t+1.9 s, true at t+2 s; a second change at t+1 s moves it to t+3 s); `no_second_fetch_while_one_runs`.
- [ ] **Step 2: Run** `cargo test --locked -p solidcraft --bin intcad -- account_credits` → FAIL.
- [ ] **Step 3: Implement** per the spec table: `chat_available = version_supported && model_available && reasons.is_empty()`; `tool_blocked` = first reason, else `CreditsHeld` when available is 0 and held > 0, else `CreditsExhausted` when available is 0.
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: Commit** `"Map status snapshots to account credits on a fetch schedule (#137)"`.

### Task 6: Settlement counter

**Files:**
- Modify: `apps/solidcraft/src/account_credits.rs` (counter type)
- Modify: `apps/solidcraft/src/account.rs:1145-1177,1232-1350,1371-1497` (`AccountRuntime`, `HttpSessionAccountService`, `RestartVerifier::recover_settlement`)

**Interfaces:**
- Produces: `#[derive(Clone, Default)] pub(crate) struct SettlementCounter(Arc<AtomicU64>)` with `bump(&self)` and `get(&self) -> u64`; `AccountRuntime.settled: SettlementCounter`, cloned into each `HttpSessionAccountService` and into `RestartVerifier`.

- [ ] **Step 1: Write the failing tests** (host): `finalize_answer_bumps_the_counter` (a `ScriptedProduct` returning a `200` finalize receipt shaped like the Server contract fixture → `get()` increases by 1); `refused_finalize_does_not_bump` (`409` error body → unchanged); `startup_recovery_bumps_after_a_receipt`.
- [ ] **Step 2: Run** `cargo test --locked -p solidcraft --bin intcad -- account::tests::` on these names → FAIL.
- [ ] **Step 3: Implement.** `HttpSessionAccountService::finalize` bumps when `self.service().finalize(..)` returns `Ok`; `recover_settlement` bumps on `Ok(status)`. Releases are finalizes with `FAILED_NO_EFFECT`, so no other call site changes. Do not use `control_finished`.
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: Commit** `"Count Server settlement answers for credit refresh (#137)"`.

### Task 7: Fetch credits in the desktop port

**Files:**
- Modify: `crates/ui-egui/src/account/mod.rs:27-36,195-269,331-466` (`Action::{PanelOpened, RefreshCredits}`, `AccountPort::{panel_opened, refresh_credits}` with empty defaults, `State::apply`)
- Modify: `apps/solidcraft/src/account.rs` (`DesktopAccountPort` fields and `poll`, `view`, revoke paths, `poll_repaint_after`, `AccountRuntime::credit_service`)

**Interfaces:**
- Consumes: Tasks 4–6.
- Produces:
  - `AccountRuntime::credit_service(&self, scope: &AuthenticatedHostScope) -> Option<Box<dyn AccountService + Send>>`, built like `install_verified_service_for`.
  - Port state: `credits: Option<CreditSnapshot>`, `credits_stale: bool`, `credit_schedule: CreditSchedule`, `credit_job: Option<CreditJob>`, `active_login: Option<(String, u64)>`, `settled_seen: u64`; `struct CreditJob { account: String, login_generation: u64, result: Arc<Mutex<Option<Result<Availability, Refusal>>>> }` on a thread named `intcad-account-credits`.
  - `poll_repaint_after` returns 1 s while a fetch is due or running.

- [ ] **Step 1: Write the failing tests** (host, scripted product with `status_body_for`):
  - `activation_fetches_credits_once`: after a verified sign-in, `wait_until` `view().available == Some(10)`; exactly one `/v1/status` request beyond the activation requests.
  - `refresh_press_is_rate_limited`: two `refresh_credits()` calls → one extra request.
  - `failed_fetch_keeps_the_last_value_stale`: OK then `503` → `available == Some(10)`, `credits_stale`.
  - `snapshot_for_a_previous_login_is_dropped`: hold the status response, `sign_out()`, release it → `available == None`.
  - `settlement_triggers_one_fetch`: `runtime.settled.bump()` → eventually one extra request.
  - `panel_open_fetches_only_when_stale`.
- [ ] **Step 2: Run** `cargo test --locked -p solidcraft --bin intcad -- account::tests::` on these names → FAIL.
- [ ] **Step 3: Implement.** `poll_identity` sets `active_login` and calls `on_activation`; `poll` reads the counter, starts a due job, and publishes a finished job only when `active_login` still matches its account and generation; `view()` and `poll()` pass through `apply_credits`; every revoke path calls `credit_schedule.reset()`, drops the job and clears `credits`.
- [ ] **Step 4: Run** the names, then the full `-- account` filter and `cargo clippy --locked -p solidcraft -p solidcraft-account-native -- -D warnings` → PASS.
- [ ] **Step 5: Commit** `"Fetch and publish account credits from the desktop host (#137)"`. Open the #137 PR with the test output.

## Slice 2 (#139): one account surface

Start after #138's walkthrough is recorded and #137 is merged or stacked.

### Task 8: Account UI test harness

**Files:**
- Create: `crates/ui-egui/tests/account_entry.rs`
- Modify: `crates/ui-egui/src/toolbar.rs:4451-4471` (delete `the_account_status_chip_never_covers_report_or_version`; it uses the removed handle and the missing `account::tests` module)

**Interfaces:**
- Produces (test file only): `struct ScriptPort { view: AccountView, calls: Arc<Mutex<Vec<&'static str>>> }` implementing every required `AccountPort` method plus `panel_opened` and `refresh_credits`, recording `"sign_in"`, `"open_sign_in_browser"`, `"refresh_credits"`, `"panel_opened"`, `"sign_out"`, `"switch_account"` (Task 13 adds `"sign_in_with_browser"` when it adds that method); `fn harness(view: AccountView, width: f32) -> (Harness, Arc<Mutex<Vec<&'static str>>>)` using `solidcraft_ui_egui::scenario::Harness`, `h.app.home.open = false`, `h.app.custom_titlebar = true`, `ui.resize`.

- [ ] **Step 1:** Run `cargo test --locked -p solidcraft-ui-egui --test locale_ids --no-run`. If integration tests do not build, stop slice 2 and record the error on #64; the UI tasks wait for it.
- [ ] **Step 2:** Write `harness_draws_a_signed_out_window` (`h.frames(3)`; `scenario::rect_of("titlebar:report").is_some()`).
- [ ] **Step 3: Run** `cargo test --locked -p solidcraft-ui-egui --test account_entry` → PASS (the harness itself).
- [ ] **Step 4: Commit** `"Add an integration harness for the account entry (#139)"`.

### Task 9: The account button

**Files:**
- Modify: `crates/ui-egui/src/account/panel.rs:182-267` (replace `chip_label`, `chip_tone`, `status_chip_width`, `status_chip`)
- Modify: `crates/ui-egui/src/toolbar.rs:531-542,648-658,766-795` (reservation, slot, remove File menu entry and `sc_account_compact`)
- Create: `assets/icons/ui/design/svg/flat/account.svg` (original), rows in `ICON-ATTRIBUTION.md` and `SOURCES.tsv`

**Interfaces:**
- Produces: `pub(crate) fn account_button_width(ui: &Ui, app: &SolveApp, compact: bool) -> Option<f32>` (compact = 32.0); `pub(crate) fn account_button(app: &mut SolveApp, ui: &Ui, slot: Rect, compact: bool)` publishing `titlebar:account`; `pub(crate) fn account_label(app: &SolveApp, view: &AccountView) -> Option<String>`.

- [ ] **Step 1: Write the failing tests** in `tests/account_entry.rs`:
  - `account_button_is_present_at_every_width` for `[520.0, 700.0, 800.0, 1100.0, 1600.0]`: `rect_of("titlebar:account")` exists, does not intersect `titlebar:report` or `titlebar:version`, and ends before the window buttons.
  - `signed_in_button_names_the_account_and_credits`: view with `account_email: Some("name@example.com")`, `available: Some(128)` → `h.widget("Account: name@example.com, 128 credits available").is_some()`.
  - `zero_credits_reads_zero`; `unknown_credits_are_not_an_error` (no `form_error` path: label `…`).
- [ ] **Step 2: Run** `cargo test --locked -p solidcraft-ui-egui --test account_entry` → FAIL.
- [ ] **Step 3: Implement** per the spec's button table and visual design: app-bar height and hover like Settings; initial circle (`accent_soft` fill, `text` ink) when an email is known; monospace digits; `font_button`; error ink only for zero.
- [ ] **Step 4: Run** → PASS; clippy for `solidcraft-ui-egui`.
- [ ] **Step 5: Commit** `"Replace the account pill with an account button that never hides (#139)"`.

### Task 10: The account panel

**Files:**
- Modify: `crates/ui-egui/src/account/panel.rs:304-379,385-431` (`show_menu` → `account_panel`), `account/mod.rs` re-exports
- Create: `assets/locales/pending/account-entry.json`

**Interfaces:**
- Consumes: `Action::{PanelOpened, RefreshCredits}` (Task 7), `AccountView` fields (Task 4).
- Produces: `pub(crate) fn account_panel(app: &mut SolveApp, ui: &mut Ui) -> bool`; requests `Action::PanelOpened` once per opening.

- [ ] **Step 1: Write the failing tests:** `panel_opening_is_reported_once` (click `titlebar:account`, three frames → calls contain one `"panel_opened"`); `signed_out_panel_has_one_primary_action` (`account:sign_in` present; no `account:sign_out`); `signed_in_panel_shows_email_and_credits` (`h.widget("name@example.com")`, `h.widget("128 available")`, `account:sign_out`, `account:switch_account`); `stale_credits_offer_refresh` (`credits_stale: true` → click `account:refresh_credits` → `"refresh_credits"`); `no_own_model_row`.
- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement** the panel states and groups per the spec (fixed width, `space_8`/`space_16`/`space_24`, one `Button::Primary` per state, delete-account disclosure, no own-model row). Keep `KEEP_OPEN_ON_CLICK` and keep the panel open when the window loses focus.
- [ ] **Step 4: Run** → PASS; `cargo test --locked -p solidcraft-ui-egui --test locale_ids`.
- [ ] **Step 5: Commit** `"Make the account panel the one place for account actions (#139)"`.

### Task 11: One-line prompts and removals

**Files:**
- Modify: `crates/ui-egui/src/account/panel.rs:52-180,287-300,435-566` (delete `show_summary`, `compact_menu_entry`, `menu_available`; one-line `show_inline_sign_in`)
- Modify: `crates/ui-egui/src/home.rs:811-815`, `crates/ui-egui/src/agent_chat/panel.rs:944,955-973,1056`, `crates/ui-egui/src/dfm_review.rs:893-896`

**Interfaces:**
- Produces: `pub(crate) fn request_account_panel(ctx: &egui::Context)`; `account_button` opens its popup with `open_memory(Some(egui::SetOpenCommand::Bool(true)))` when requested.

- [ ] **Step 1: Write the failing tests:** `start_page_has_no_account_controls` (home open → no handle starting with `account:`); `chat_prompt_is_one_line` and `review_prompt_is_one_line` (signed out → `agent_chat:sign_in` / `review:sign_in` present; no `:browser`, `:cancel` or `:copy` handles); `prompt_sign_in_opens_the_panel` (click `review:sign_in` → `"sign_in"` recorded and the panel's waiting or sign-in handle is drawn); `pending_prompt_offers_show_sign_in`.
- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement** and remove dead strings from the pending files. After a sign-in that started from a prompt completes, return keyboard focus to that prompt's surface.
- [ ] **Step 4: Run** → PASS; clippy; `SOURCES.tsv` rows for every touched file.
- [ ] **Step 5: Commit** `"Point Chat and Review at the account panel and drop the other entries (#139)"`. Open the #139 PR with tests and screenshots from a candidate window.

## Slice 3 (#140): one-press sign-in

### Task 12: The code-carrying page

**Files:**
- Modify: `crates/ui-egui/src/account/mod.rs:86-91` (`DeviceCode`), `account/panel.rs:470-526` (waiting state)
- Modify: `apps/solidcraft/src/account.rs:536-541`

**Interfaces:**
- Produces: `DeviceCode.code_in_page: bool` (true when the opened address is `verification_uri_complete`).

- [ ] **Step 1: Write the failing tests:** host `device_code_marks_a_code_carrying_page` (device body with and without `verification_uri_complete`); UI `waiting_asks_to_compare_when_the_page_carries_the_code` (code text visible; no `account:sign_in_browser:copy` handle until the **Use another device or browser** disclosure opens); `waiting_asks_to_enter_the_code_otherwise` (copy handle visible beside the code).
- [ ] **Step 2: Run** both test commands → FAIL.
- [ ] **Step 3: Implement** the copy from the spec; the manual address keeps using `manual_address`.
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: Commit** `"Ask to compare the code when the sign-in page already carries it (#140)"`.

### Task 13: One trusted press opens the page

**Files:**
- Modify: `crates/ui-egui/src/account/mod.rs` (`Action::SignInWithBrowser`, `AccountPort::sign_in_with_browser` defaulting to `sign_in`), `account/panel.rs`
- Modify: `apps/solidcraft/src/account.rs` (`sign_in_with_browser`, `switch_account`, `poll`)

**Interfaces:**
- Produces: `fn auto_open_due(intent_at: Instant, now: Instant) -> bool` (true within 15 s); port field `open_when_ready: Option<(u64 /* attempt */, Instant)>`; `switch_account` revokes, then starts sign-in with the same intent rule and records the revoked account for **Still signed in as …**.

- [ ] **Step 1: Write the failing tests:** host `trusted_sign_in_opens_the_browser_once_when_the_code_arrives` (`RecordingOpener::urls().len() == 1`, the URL is the complete address); `plain_sign_in_never_opens_the_browser`; `auto_open_expires_after_15_s` (pure); `cancelled_attempt_does_not_open`; `switch_account_revokes_and_starts_sign_in`; UI `synthetic_sign_in_press_never_opens_the_browser` (a scenario click on `account:sign_in` records `"sign_in"`, never `"sign_in_with_browser"`).
- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement.** The UI enqueues `SignInWithBrowser` only when `app.trusted_click(&response)`; otherwise `SignIn`. The host opens through the existing `open_sign_in_browser` checks.
- [ ] **Step 4: Run** → PASS; clippy.
- [ ] **Step 5: Commit** `"Open the code-carrying sign-in page from one trusted press (#140)"`.

### Task 14: Steps, countdown, confirmation and attention

**Files:**
- Modify: `crates/ui-egui/src/account/panel.rs` (step indicator, countdown, confirmation)
- Modify: `apps/solidcraft/src/account.rs:2477-2486` (`poll`) and `apps/solidcraft/src/main.rs:221-226` (attention request)

**Interfaces:**
- Produces: `pub(crate) fn countdown(expires_at: Timestamp, now_unix: u64) -> String` (`"4:32"`, `"0:00"` at or after expiry); `pub fn take_signed_in_event(app: &mut SolveApp) -> bool` in the host account module, true once per completed sign-in.

- [ ] **Step 1: Write the failing tests:** `countdown_formats_minutes_and_seconds` (272 s → `"4:32"`; past → `"0:00"`); UI `steps_follow_the_sign_in_state` (Starting → **Browser** current, Waiting → **Confirm**, signed in → **Done**); `success_names_the_email`; host `signed_in_event_fires_once`.
- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement.** In `main.rs`, when `take_signed_in_event` is true and the window is not focused, send `ViewportCommand::RequestUserAttention(UserAttentionType::Informational)` once; never `Focus`. When the panel is closed at completion, show the confirmation through `app.status` as a non-error message.
- [ ] **Step 4: Run** → PASS; clippy.
- [ ] **Step 5: Commit** `"Show sign-in progress and confirm the signed-in account (#140)"`. Open the #140 PR with a recording against a staging Server.

## After the slices

- [ ] Run design cases 1–12 on a real candidate against a staging Server on the affected platforms; record results on #136 with build, platform and window size.
- [ ] Hand the candidate to the INT-1539 reporter for UX acceptance.
- [ ] Update intcad-doc: describe the integrated behavior in `docs/system/desktop-sign-in.md` and retire `docs/future/account-entry.md`.
