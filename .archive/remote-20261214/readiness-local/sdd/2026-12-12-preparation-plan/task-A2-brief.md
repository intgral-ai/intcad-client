### Task A2: Restore after sign-in never hangs (#164, L3)

User-approved on 2026-12-13 after the symptom was reproduced. The design is "Expected behavior" item 1 of `release-prep/v0.1.4/2026-12-12-readiness-design.md`:

> A restored account becomes verified or leaves the waiting state with a safe recovery action. A timeout must not grant access, erase a saved identity, or allow a late result to replace a newer login. Keep the existing authorization and storage contracts.

**Where to work.** `/home/hyjing/Code/intgral/client-014-account`. Create the branch `fix/v014-restore-164` from `f54e4c2` (the head of #175, which sits on `develop` `0c62231`). The worktree-root `target/` is yours. Line numbers below are from the joint snapshot `ca0f2b1`; locate them by name.

**Root cause** (reproduced on Windows with staging, confirmed by a clock experiment; evidence in `progress.md`, "#164"):

1. **Freshness uses only the local wall clock.** `issued_at` is local, while `expires_at` is local + `expires_in`, or the raw JWT `exp` (server time) when the response has no `expires_in`. WorkOS staging omits `expires_in`. With a slow clock (6 h in the VM), an expired 300 s token looks fresh, so the client never refreshes. See `token_expiry.rs:16-30`, `device_code.rs:468-478`, `identity.rs:1009-1014`, and `fresh`/`unexpired` at `identity.rs:1228-1238`.
2. **A server rejection never triggers a refresh, and nothing escalates.**
   - `StatusSessionVerifier::verify` maps every non-retryable non-200, including 401 `AUTH_REQUIRED`, to `VerifyError::Rejected` without parsing the body (`identity_status.rs:45-60`).
   - `verify_active` returns before `refresh()` (`identity.rs:1032, 613`).
   - The restart worker maps `Rejected` to `Recovering` (`account.rs:1851-1854`), and `poll_identity` re-checks every 5 s forever with no log (`account.rs:2463-2479`).
   - **Try again** is throttled and its errors are swallowed (`identity.rs:1126`, `ui-egui/src/account/mod.rs:646-651`).
   - The existing test `restart_status_timeout_and_refusal_leave_the_candidate_closed` (`account.rs:5640-5661`) pins this behavior.

**Change. One commit per part, each test-first.**

- [ ] **(a) A rejected token gets one refresh.**
  - In `StatusSessionVerifier::verify`, parse non-2xx bodies with the existing `error_refusal`. `AuthRequired` and a bare 401 become a new `VerifyError::TokenRejected`; `VersionUnsupported` becomes `VersionUnsupported`; `AccountDisabled`, `EmailUnverified` and anything else stay `Rejected`.
  - In `IdentityLifecycle::verify_active` and `ensure_with_recovery`, a `TokenRejected` result (after `check_unchanged` and `check_readiness_epoch` pass) falls through to exactly one `refresh()`. Keep `refresh()`'s barrier and revocation re-checks, keep the fixed WorkOS refresh URL, and keep the `mark_send` bounds. `invalid_grant` still goes to `IdentityExpired`.
  - Make sure status + refresh + status fits the restart budget: raise `RESTART_STATUS_TIMEOUT` with a reason, or let `verify_pending` finish on the next check, and test whichever you choose.
  - Billing's 401 re-verification (`billing.rs:261-266`) and the CLI share this path. Keep them correct and run their tests.
- [ ] **(b) Skew-tolerant lifetime.**
  - When a token is received (login and refresh), set `expires_at = local now + lifetime`. Use `expires_in` when present; otherwise use JWT `exp − iat`, clamped to 1..=3600 s. Without `iat`, use min(`exp` − local now, 3600) and treat a negative result as expired. Add a helper such as `token_expiry::access_token_lifetime`.
  - For records already stored, cap the effective TTL used by `fresh()` and `unexpired()` at 3600 s.
  - No storage format change. `issued_at_unix` and `expires_at_unix` keep their meaning: local-clock seconds.
- [ ] **(c) Bounded restore with a visible failed state.**
  - Add `SignInState::RecoveryFailed`. It must not count as `recovering()`.
  - `DesktopAccountPort` tracks the restore start and the consecutive failures. Reset them on a verified result, on sign-in start, on revoke, and on Try again.
  - When no verified result arrives within a bounded budget, leave Recovering for `RecoveryFailed` and stop automatic checks. Choose and justify the budget: at most 60 s, or one full status batch. It should cover a normal slow network but never minutes.
  - In `RecoveryFailed`:
    - keep `identity_ready = false`, the identity binding and the stored credentials;
    - install no commit authority;
    - show the account entry in the attention state;
    - the panel explains that the saved sign-in couldn't be confirmed and offers **Try again** and **Sign out**, with no cause claimed.
  - Try again starts exactly one check. It may take one send even during the status-throttle cooldown, but never more than one per press.
  - Late results:
    - one from an older login or a cancelled restart is still discarded by the existing fences;
    - a late success for the same login may verify;
    - a late result must never replace a newer sign-in.
  - Add a log line on entering `RecoveryFailed` and on each rejected or failed restore check (no tokens, no email). The silent loop made diagnosis hard.
  - Strings: English plus every locale the account entry already ships (en, ar, he, ja, vi, zh, as A1 did), each through the existing pending overlay and the locale guard.

**Tests (RED first; record the commands and outputs).**
- `identity_status.rs`: bare 401 and 401 `AUTH_REQUIRED` → `TokenRejected`; 403 `ACCOUNT_DISABLED` → `Rejected`; `VERSION_UNSUPPORTED` → `VersionUnsupported`.
- `token_expiry.rs` and `device_code.rs`: the lifetime from `exp − iat` anchored to local now, clamping, a missing `iat`, and `expires_in` precedence.
- `identity.rs`: a refreshed record whose JWT carries a 6 h skew still refreshes on time. A stored legacy record with a skewed `expires_at` is capped.
- `account.rs`, using a scripted refresh transport like `GatedRefresh`, not `FixtureRefresh`, which panics on refresh:
  - status 401 → one refresh → status 200 → verified, with commit authority installed once;
  - 401 → refresh `invalid_grant` → `IdentityExpired`;
  - repeated Timeout or 503 → `RecoveryFailed` within the budget, the identity still loadable, no commit authority, and no further automatic requests;
  - in `RecoveryFailed`, Try again sends exactly one check;
  - a late success after an explicit new sign-in is discarded.
- Update `restart_status_timeout_and_refusal_leave_the_candidate_closed` for the new 401 behavior, and update the Try again tests if its behavior changes.
- Add ui-egui `account_entry` tests for the `RecoveryFailed` panel, title-bar state and widths, plus `locale_ids`.

**Verification.**
- The `account-native` crate tests.
- `cargo test --locked -p solidcraft --bin intcad -- account` and the full host suite (3 known failures).
- The `account_entry` and `locale_ids` integration tests.
- The CLI account tests, if any.
- Refresh the SOURCES.tsv rows. A row whose file was `verbatim` and is now changed becomes `derived`.
- From the Client root: attribution, vendor notices and the `.github/scripts` tests.

Commit, then write `task-A2-report.md` beside this brief: files, RED/GREEN evidence, the chosen budget and why, risks, and the SHAs. Don't push, run GUI, CI, or use subagents.
