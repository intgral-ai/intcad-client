# A2 — bounded desktop sign-in restoration (#164)

**DONE_WITH_CONCERNS.** All focused checks passed on Linux. The full host suite reproduced the three failures recorded in A1. Windows staging and independent review remain open.

## Baseline and commits

Client `/home/hyjing/Code/intgral/client-014-account`, `fix/v014-restore-164`, clean after the three local commits. Base: `f54e4c2c7f97329825a863b0f2291cb811e552c8` (assigned #175 head). No push.

| Part | Client SHA | Files relative to `desktop/` |
| --- | --- | --- |
| a | `916f9fd3c7ae82a22ff78791069543bb87b435c0` | `crates/account-native/src/{identity_status,identity}.rs`, `apps/solidcraft/src/account.rs`, `SOURCES.tsv` |
| b | `78ac58eca987f150d5cc1e84fd61d12c35af9131` | `crates/account-native/src/{token_expiry,device_code,identity}.rs`, `SOURCES.tsv` |
| c | `1f36ba8e308cc348a33a2dc25ee0ffc7294b061a` | `apps/solidcraft/src/account.rs`, `crates/account-native/src/identity.rs`, `crates/ui-egui/src/account/{mod,panel}.rs`, `crates/ui-egui/tests/{account_entry,locale_ids}.rs`, `assets/locales/pending/account-entry.json`, `SOURCES.tsv` |

Design: approved `task-A2-brief.md` beside this report, expected behavior item 1. Docs context: `prep/v014-readiness` at `07d664d7da54cd6f9c4f166a4401fb25035bb7ac`; checked `docs/index.md`, `docs/system/desktop-sign-in.md` (identity renewal and recovery source trace), and `docs/system/repository-workflow.md` (path choice, development and verification, navigability, handoff). This is a private, ignored handoff. No new remote PR head or published Wiki revision was checked.

## Behavior and budgets

- A bare 401 or explicit `AUTH_REQUIRED` on the active bearer falls through to one refresh after the snapshot and readiness checks. Unknown and account denials stay closed. Version refusal remains distinct. The rejected read consumes a batch slot without imposing a new delay when there is room for a replacement read. A rejected pending bearer cannot recurse. Confirmed `invalid_grant` still expires the login. `RESTART_STATUS_TIMEOUT` is **20 s**: three 5 s request reservations (status, refresh, status) plus 5 s for local work. Inspected the fixed `WORKOS_TOKEN_URL` send and URL check in `identity_transport.rs`, the unchanged refresh reservation and revocation checks, and billing's `controlled_status` and CLI composition. Billing retains its original deadline and background throttle; insufficient time can leave a rotated pair pending without a lease.
- Login and rotation anchor a valid `expires_in` or bounded issuer `exp − iat` to local receipt time. Without `iat`, only a positive remaining lifetime, at most 3600 s, is usable. Both freshness checks cap old records at issuance + 3600 s. JWT claims are scheduling hints. Storage format and product verification requirements are unchanged.
- Automatic recovery stops at **three failed checks or 30 s**, whichever comes first. Three 5 s requests plus two 5 s polling gaps leave 5 s for local work. A monotonic timer also bounds waiting for a stalled worker. The next host poll retires it without joining. Verification, sign-in start, revoke and explicit retry reset the window. A timeout closes readiness, retains the binding and credentials, and grants no authority. Failed checks and the transition log fixed messages or the closed `IdentityError` descriptions.
- `RecoveryFailed` stops polling and shows attention, a neutral explanation, **Try again** and **Sign out** in en/ar/he/ja/vi/zh. One press permits one status read during cooldown without shortening the existing automatic delay or bypassing refresh bounds. If that read triggers a rotation, the replacement stays pending until the next press verifies it. A failed manual check goes straight back to attention. The late-reply tests release the old answer after a different login and check the new scope and authority.

## Test-first evidence

From `client-014-account/desktop`, prefix every Cargo command below with:

```sh
env PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH CARGO_TARGET_DIR=$PWD/../target CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 RUST_TEST_THREADS=3
```

Native Linux, rustc 1.99.1, debug test executables, synthetic transports and headless egui. RED commands exited 101; GREEN exited 0.

| Part | Command | Observed output |
| --- | --- | --- |
| a RED | `cargo test --locked -p solidcraft-account-native -- identity_status` | 1 failed: bare 401 returned `Rejected`, expected `TokenRejected`. |
| a RED | `cargo test --locked -p solidcraft --bin intcad -- restart_rejected_token` | 2 failed: refresh calls `0`, expected `1`. |
| a GREEN | `cargo test --locked -p solidcraft-account-native -p solidcraft --lib --bin intcad -- identity_status restart_rejected restart_status_timeout` | 4 host + 1 verifier passed, including a second 401 without another rotation and terminal expiry. |
| b RED | `cargo test --locked -p solidcraft-account-native -- device_token_anchors rotated_token_uses` | 2 failed: login expiry outside local interval; rotated expiry `22900`, expected `1300`. |
| b GREEN | `cargo test --locked -p solidcraft-account-native` | 24 passed, including six-hour skew, 60 s refresh lead, clamping and legacy bounds. |
| c RED | `cargo test --locked -p solidcraft --bin intcad -- repeated_restore_failures` | 1 failed: still recovering after the third failure (`true`, expected `false`). |
| c RED | `cargo test --locked -p solidcraft-ui-egui --test account_entry -- recovery_failed` | 1 failed: `700: no attention entry`. After the initial fix, adding a version notice also reproduced a hidden recovery message. |
| c GREEN | `cargo test --locked -p solidcraft --bin intcad -- stalled_restore repeated_restore_failures manual_restore a_retired_restart_reply_after_switch` | 4 passed. Covers timeout/503, retained identity, cooldown, one read per press, stalled worker and login replacement. |
| c GREEN | `cargo test --locked -p solidcraft-ui-egui --test account_entry --test locale_ids` | 83 + 7 passed, including retry and sign-out at 700/800/1100/1600 px and the version-notice case. |

## Final checks on the committed contents

| Command | Result |
| --- | --- |
| `cargo test --locked -p solidcraft-account-native -p solidcraft-cli` | PASS 0: 24 native, 7 CLI. No dedicated CLI account or `SessionBilling` unit tests found. |
| `cargo test --locked -p solidcraft --bin intcad -- account` | PASS 0: 179, including the host wire-401 tests. |
| `cargo test --locked -p solidcraft --bin intcad` | FAIL 101: 360 passed, 3 known failures below. |
| `cargo test --locked -p solidcraft-ui-egui --test account_entry --test locale_ids` | PASS 0: 83 + 7. |
| Client root `python3 -B tests/test_product_attribution.py` | PASS 0: 14. |
| Client root `python3 -B desktop/tools/verify_vendor_notices.py --check` | PASS 0: 27 notice files. |
| Client root `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS 0: 16. |
| `desktop/` Python SHA-256 and disposition check against `SOURCES.tsv` | PASS 0: 3, 5 and 10 cumulative source rows at a, b and final contents. `identity_status.rs` and `token_expiry.rs` changed from verbatim to derived. |
| Client root `git diff f54e4c2 HEAD --check` and `git status -sb` | PASS 0: no whitespace errors; clean branch. |

Full host failures match `task-A1-report.md` by name and diagnostic; no additional baseline run:

- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme` — “Black is a dark theme”.
- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on` — 1 unapplied texture delta.
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working` — 40 unapplied texture deltas.

Private evidence under Client `target/`: `a2a-native-red.log`, `a2a-final.log`, `a2b-{red,green}.log`, `a2c-{native-cli,account,host,egui,github}.log`. Other focused outputs were recorded from the terminal above. Assigned worktree and isolated build directory retained for review (22 GiB, 0 reclaimed).

## Remaining validation

- **FAIL** Client owners retain the three unrelated full-host failures.
- **NOT_RUN** Coordinator to arrange independent review, Windows staging reproduction with clock skew and normal-clock restart, and platform/installer acceptance. No live provider requests, GUI, CI or subagents in this task. The local tests do not establish release acceptance or native-speaker approval of translations.

## Fix round 1

**DONE_WITH_CONCERNS.** The independent review of `1f36ba8e308cc348a33a2dc25ee0ffc7294b061a` reported spec compliance, no Critical findings and four Important findings. This round implements the controller's revised retry and version-denial decisions. The behavior below supersedes the earlier notes about manual sends, the scope of the restore budget, and refresh receipt time.

Client `fix/v014-restore-164`, clean, three new local commits in order:

| SHA | Findings and changes under `desktop/` |
| --- | --- |
| `77018d0e5cc8534ce0dcf14eebcebda26f22fb57` | M4–M6, M9: `crates/account-native/src/{token_expiry,identity,device_code}.rs`, `apps/solidcraft/src/account.rs`, `SOURCES.tsv`. |
| `8cfd52c7a75813a84f212cd16d1013f154e2bd78` | I1–I4, M3: `crates/account-native/src/{identity,billing}.rs`, `apps/solidcraft/src/account.rs`, `crates/ui-egui/src/account/panel.rs`, `crates/ui-egui/tests/account_entry.rs`, `SOURCES.tsv`. |
| `56d116cb6621561f93b36cb496269184f909ea09` | M1–M2: `apps/solidcraft/src/account.rs`, `SOURCES.tsv`. |

Startup Resume retains the three-failure/30 s limit. A cooldown deferral uses the remaining delay, bounded by the restore window, rather than consuming a failure. A cooldown lasting beyond the window still leaves the user with recovery actions at the deadline. Background checks after verification or fresh sign-in have no failure limit. A manual retry starts a new bounded check, with up to one rotation followed by replacement verification within the same 20 s request budget. The two-second monotonic floor is shared by lifecycle clones in this process and applies **between** presses. The durable automatic cooldown and refresh reservation checks still apply; billing maps deferrals to `AuthUnavailable`.

Verification is published before startup settlement. The activation balance read waits for replay to finish. The port caps live restart threads, including retired ones, at four. Cancelling removes the result reader; shutdown detaches these threads and continues joining credential cleanup. A stalled transport may outlive the port until it returns or the process exits. At capacity a retry stays closed until a slot frees. M7 (pre-existing, fail-closed) and M8 (review note) are unchanged by instruction.

### RED and GREEN by finding

Same Linux worktree, offline Rust 1.99.1 environment and Cargo prefix as above. Command keys below are run from `desktop/`; add the listed filters after `--`:

- **N** `cargo test --locked -p solidcraft-account-native -- lifetime fractional_issuance`
- **H** `cargo test --locked -p solidcraft --bin intcad -- refresh_lifetime_includes legacy_expiry_is_capped`
- **G** `cargo test --locked -p solidcraft-account-native -p solidcraft --lib --bin intcad -- lifetime fractional_issuance legacy_expiry_is_capped`
- **R** `cargo test --locked -p solidcraft --bin intcad -- startup_cooldown verified_session_retries version_denial manual_restore` (GREEN also included `repeated_restore desktop_identity_refresh_status`)
- **U** `cargo test --locked -p solidcraft-ui-egui --test account_entry -- version_denial` (GREEN also included `recovery_failed contextual_upgrade`)
- **W** `cargo test --locked -p solidcraft --bin intcad -- stalled_settlement retired_restart_workers shutdown_does_not_join`

RED behavioral runs exited 101 (N: 3 failures, H: 2, R: 5, U: 1, W: 3); GREEN runs exited 0 (G: 5 native + 2 host, R: 7, U: 3, W: 3). The M9 discovery check is structural.

| Item | RED observation | GREEN observation |
| --- | --- | --- |
| I1 | R `startup_cooldown`: a no-send check counted 1 failure instead of 0. | Four real failed batches seeded step 3. With 17 s left, early wakes spent zero failures and no sends; the scheduled read restored authority. |
| I2 | R `verified_session_retries`: recovering was false after the third background outage. | Three failed host polls stayed automatic; the next succeeded without a gesture or duplicate authority. Startup timeout/503 still stopped after three failures. |
| I3 | R `version_denial`: still recovering. U: missing `account:upgrade`; the unlabeled fallback then lacked `account:sign_out`. | Version denial leaves the restore window, no authority or retry loop. The panel shows Upgrade and Sign out and dispatches sign-out. |
| I4 | R `manual_restore_verifies`: after one press, `VerificationPending`, signed-in assertion failed. | One press during cooldown: 401, one refresh, replacement status 200 and exactly one authority handoff. |
| M1 | W `stalled_settlement`: simulated deadline while finalize was blocked yielded no verified view. | The verified view and one authority were available before releasing finalize; no second handoff. |
| M2 | W: a fifth blocked worker started and shutdown waited for the retired transport. | Fifth refused, next retry accepted after drain; shutdown returned in under 1 s while a 2 s gate remained closed. |
| M3 | R `manual_restore_rate_limits`: a cloned lifecycle sent again at +1 s. | +1 s returned `Throttled(1s)` without sending, +2 s succeeded. The exact-delay assertion also passed with the `manual_restore_rate_limits` filter. |
| M4 | N: `Some(1)` instead of `None`, no protocol error on equal claims, and fractional `iat` gave `None` instead of `Some(10)`. | G: nonpositive issuer deltas rejected; fractional issuance uses the positive, capped local remainder. |
| M5 | H `refresh_lifetime_includes`: 4 s in transit yielded expiry 1704 rather than 1700. | G: send time 1100 + 600 = 1700. |
| M6 | H `legacy_expiry_is_capped`: lease and active status exposed `(22900, 22900)`. | G: both expose `(4600, 4600)` for issuance 1000. |
| M9 | `rg 'test device_code::tests::device_token_anchors' target/a2r1-expiry-red.log` from Client root exited 1. N listed the test at module root. | G discovered and passed `device_code::tests::device_token_anchors_the_server_lifetime_to_the_local_clock` under `#[cfg(test)]`. |

During validation, the cap fixture needed its independent journal directories kept alive through worker completion. The first host account run also found an existing late-reply assertion racing the newly nonblocking shutdown (187 passed, 1 failed, observed 0 requests before the gated reply was recorded). Late-reply tests now explicitly wait for released workers; the separate shutdown test keeps its gate closed.

### Final verification

| Command | Result |
| --- | --- |
| `cargo test --locked -p solidcraft-account-native -p solidcraft-cli` | PASS 0: 26 native and 7 CLI. |
| `cargo test --locked -p solidcraft --bin intcad -- account` | PASS 0: 188, no failures. |
| `cargo test --locked -p solidcraft --bin intcad` | FAIL 101: 369 passed, only the same three `msaa_tests`, `nav_bridge` and `viewport_tests` failures listed above, with matching diagnostics. |
| `cargo test --locked -p solidcraft-ui-egui --test account_entry --test locale_ids` | PASS 0: 84 entry and 7 locale tests. |
| Client `python3 -B tests/test_product_attribution.py` | PASS 0: 14. |
| Client `python3 -B desktop/tools/verify_vendor_notices.py --check` | PASS 0: 27 notice files. |
| Client `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS 0: 16. |
| Python SHA-256 and disposition check of cumulative A2 paths against `desktop/SOURCES.tsv` | PASS 0: 10 rows after the first commit, 11 after the second and in final contents. |
| Client `git diff --check`, `git diff 1f36ba8 HEAD --check`, `git status -sb` | PASS 0: clean. |

Private logs: Client `target/a2r1-{expiry-red,clock-red,clock-green,recovery-red,recovery-green,version-red,version-signout-red,workers-red,workers-green,account,account-final,native-cli,host,egui}.log`. The intermediate `workers-green` log includes the journal fixture failure; final W output was captured in the terminal and the same tests passed in `account-final`. The isolated `target/` remains available for review (22 GiB retained). Docs checkout remains at `07d664d7da54cd6f9c4f166a4401fb25035bb7ac`; this report is ignored. **NOT_RUN:** independent re-review, GUI, live staging, CI and installer checks. Coordinator to schedule re-review and platform acceptance. No push or subagents.

## Fix round 2

**DONE_WITH_CONCERNS — N1.** The scoped L3 review marked I1–I4, M1–M6 and M9 addressed. Client `fix/v014-restore-164`, new commit `744be8c376be133e8fc58d39368cbb5d1d7034df` on `56d116cb6621561f93b36cb496269184f909ea09`, clean. Changed `desktop/apps/solidcraft/src/account.rs` and its `derived` row in `desktop/SOURCES.tsv`.

`DesktopAccountPort::shutdown_restart` captures the current job's thread ID before cancellation closes its result reader. Previously retired workers detach immediately. The current worker gets **six seconds** to finish: one five-second WorkOS request plus one second for local persistence. The host joins only after `is_finished()` and detaches on deadline. Matching by ID also handles a completed current thread already reaped while an older stalled thread remains. This keeps the change in the host and lets the existing lifecycle write the rotated pair and clear the attempt without adding refresh-phase synchronization. If storage or transport remains stuck beyond the deadline, persistence cannot be guaranteed; shutdown logs the timeout. Other shutdown paths are unchanged.

### RED and GREEN

From `client-014-account/desktop` on Linux, rustc 1.99.1, this round used the reduced concurrency requested for the shared build slot. Prefix all Cargo commands below with:

```sh
env PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH CARGO_TARGET_DIR=$PWD/../target CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=4 RUST_TEST_THREADS=2
```

`cargo test --locked -p solidcraft --bin intcad -- shutdown_preserves_an_in_flight shutdown_bounds_the_wait shutdown_does_not_join_a_retired`

- **RED** exit 101, 2 failed, 1 passed: “shutdown returned with a consumed token and no replacement” and “the current worker was detached immediately”. The strengthened retired-worker case already passed on the baseline.
- **GREEN** exit 0, 3 passed in 6.01 s. A gated 401 → refresh completed during shutdown without publishing authority. A new lifecycle and credential session reopened the same journal and store, found the replacement refresh credential, verified the rotated bearer in one status request and installed authority without a refresh replay. A current blocked keychain read timed out within the test's 5–8 s window. Exit took under 1 s with only a previously retired transport stalled, even after a newer check completed and was reaped.

### Verification

| Command | Result |
| --- | --- |
| `cargo test --locked -p solidcraft-account-native` | PASS 0: 26. |
| `cargo test --locked -p solidcraft --bin intcad -- account` | First run 101: 189 passed, one timeout in `a_prompt_sign_in_after_a_failed_switch_does_not_adopt_the_context`. The same command with that test name instead of `account` passed alone (1). Unchanged account rerun PASS 0: 190. The timeout did not recur in the full suite. |
| `cargo test --locked -p solidcraft --bin intcad` | FAIL 101: 371 passed, only the three known `msaa_tests`, `nav_bridge` and `viewport_tests` failures listed above, same diagnostics. |
| `cargo test --locked -p solidcraft-ui-egui --test account_entry --test locale_ids` | PASS 0: 84 entry and 7 locale tests. |
| Client `python3 -B tests/test_product_attribution.py` | PASS 0: 14. |
| Client `python3 -B desktop/tools/verify_vendor_notices.py --check` | PASS 0: 27 notice files. |
| Client `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS 0: 16. |
| Python SHA-256 and disposition check of cumulative A2 paths | PASS 0: 11 entries. |
| Client `git diff --check`, `git diff 56d116c HEAD --check`, `git status -sb` | PASS 0: clean. |

Private logs: Client `target/a2r2-{shutdown-red,shutdown-green,native,account,account-recheck,host,egui}.log`. Assigned worktree and 22 GiB isolated target retained for review. Docs `prep/v014-readiness` at `07d664d7da54cd6f9c4f166a4401fb25035bb7ac`; this local report is ignored. **NOT_RUN:** independent N1 re-review, GUI, live WorkOS, CI and platform acceptance. No push or subagents.

## Fix round 3

**DONE_WITH_CONCERNS — R1 and test hygiene.** Client `fix/v014-restore-164`, new local commit `0f1ff57d4e61774f0d002b1d336374af643aa1c8` on `744be8c376be133e8fc58d39368cbb5d1d7034df`. Changed `desktop/apps/solidcraft/src/account.rs`, `desktop/crates/account-native/src/identity.rs` and their two `derived` rows in `desktop/SOURCES.tsv`.

Desktop automatic and manual checks now pass the current worker's cancellation flag into the identity lifecycle. The lifecycle checks it before reserving requests and immediately before sending initial status, refresh or replacement status. Cancellation does not interrupt processing an in-flight response: a rotated pair is stored pending and the attempt cleared before verification is deferred. Billing and CLI use the existing entry points with a never-cancelled flag. The six-second production shutdown deadline still applies; storage stalled beyond it may still prevent persistence.

### RED and GREEN

From `client-014-account/desktop`, Linux, offline Rust 1.99.1. Prefix for every Cargo command:

```sh
env PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH CARGO_TARGET_DIR=$PWD/../target CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 RUST_TEST_THREADS=3
```

`cargo test --locked -p solidcraft --bin intcad -- cancelled_restart_does_not_start shutdown_during_status_rejection shutdown_preserves_an_in_flight shutdown_bounds_the_wait`

| Case | RED (101, 3 failed, 1 passed) | GREEN (0, 4 passed in 6.01 s) |
| --- | --- | --- |
| Cancellation during keychain read | Initial status sent after cancellation. | Zero requests after releasing the read. |
| Shutdown during status returning 401 | One refresh instead of zero. | Zero refreshes, original refresh credential intact. A fresh lifecycle over the same journal and store verified the original bearer in one request. |
| Shutdown during rotation | Two status requests instead of one. | The replacement pair was saved by shutdown return. Only the initial status ran; next launch verified the replacement in one request without replaying refresh. |
| Stalled current keychain | Passed. | Passed. The test watchdog now allows 12 s instead of 8 s under load and retains the 5 s lower bound. |

Both shutdown response gates are released by a test-only channel from inside the current worker's shutdown wait loop, after cancellation. This replaces the 50 ms scheduling guess. Neither cancelled check handed off authority; both reopened sessions did.

### Verification

| Command | Result |
| --- | --- |
| `cargo test --locked -p solidcraft-account-native -p solidcraft-cli` | PASS 0: 26 native, 7 CLI. |
| `cargo test --locked -p solidcraft --bin intcad -- account` | PASS 0: 192 first run. |
| `cargo test --locked -p solidcraft --bin intcad` | FAIL 101: 373 passed; only the known `msaa_tests` dark-theme assertion and `nav_bridge` / `viewport_tests` texture-delta failures (1 / 40). |
| `cargo test --locked -p solidcraft-ui-egui --test account_entry --test locale_ids` | PASS 0: 84 entry, 7 locale. |
| Client `python3 -B tests/test_product_attribution.py` | PASS 0: 14. |
| Client `python3 -B desktop/tools/verify_vendor_notices.py --check` | PASS 0: 27 notice files. |
| Client `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS 0: 16. |
| Python SHA-256 and disposition check against `desktop/SOURCES.tsv` | PASS 0: both round 3 paths and all 11 cumulative A2 paths. |
| Client `git diff --check`, `git diff 744be8c HEAD --check`, `git status -sb` | PASS 0: clean. |

**Timeouts:** Only the deliberate blocked-keychain case logged the shutdown deadline. No unexpected timeout; the round 2 account-switch case passed in both host runs.

Private logs: Client `target/a2r3-{red,green,native-cli,account,host,egui}.log`. Assigned worktree and isolated target retained (22 GiB). Docs `prep/v014-readiness` at `07d664d7da54cd6f9c4f166a4401fb25035bb7ac`; this report is ignored. **NOT_RUN:** independent R1 re-review, GUI, live provider, CI or platform acceptance. No push or subagents.
Final review M8 (#181): `4e5b6170e47dc62a6bd77631ff602ea93227d3cf` appended only the `desktop/SOURCES.tsv` rights reasons for `identity_status.rs` and `token_expiry.rs`; hashes unchanged, all 1,304 SHA-256 checks, 14 attribution tests, 27 notices, 16 script tests and `git diff --check` passed; no Cargo or push.
