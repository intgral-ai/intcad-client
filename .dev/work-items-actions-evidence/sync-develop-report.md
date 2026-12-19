# Merge develop c85706d into #145 through #101

Checkout: `/home/hyjing/Code/intgral/intcad-client-wi-botfix`, branch `integration/develop-c85706d`.
Merge: `11d9d686a66ac61beac8f0d1fc3878ca969c8c19`; parents `43c57e2e` and `da21c3d6`. The merge contains `c85706d6`. The source hashes are in the merge commit.

## Conflict resolution

- `desktop/crates/ui-egui/src/control.rs`, `release_admission`: kept consumption of an unstarted admission, renewal shutdown, and the check that the current verified scope and billing-source instance are the ones captured at admission. Carried capability through to #186’s app log: confirmed releases log `released` with the reason, transport failures log `deferred` with the refusal code and retain the original settlement notice, an unavailable source logs `unreleased no_source`, and a different installed authority logs `deferred AuthUnavailable` without calling it. Normal exit still takes the already-matched billing source into the existing bounded worker and logs the same release outcomes.
- `control.rs`, `settle_result`: retained the release authority check before billing lookup and the already-finalized short circuit; integrated `CommitDecision::Drop { code }` so deferred commits log the actual refusal code. Admitted, released, deferred and settled steps use #186’s formatter, and the earlier equivalent unavailability warning was replaced rather than repeated. These lines carry only an operation ID, capability, and event/reason/result code, with no credentials, account, token, or body.
- `desktop/SOURCES.tsv`: preserved the two parents’ row union and three-way merged the non-hash metadata. Recomputed all 1,324 working digests from the merged bytes, including the three notice aliases. The merged account module/panel, control and locale-test rows use exact working hashes; the unrelated rows in the same conflict blocks retain the metadata appropriate to their actual bytes. The #186 billing-test row was added and the F6 navigation dispositions stayed `derived`; no further disposition conversion was needed.

## #181 and Work Items writer sessions

The saved pair is only a candidate: `AccountRuntime::startup` produces `restored: None` and `DesktopAccountPort` starts in an unsigned `Recovering` view. `IdentityTrigger::Resume` invalidates readiness and cannot take a cached-lease shortcut; the restore worker publishes an active scope only after a verified lease matches the saved login binding and the credential generation still matches. Adoption checks that same binding/generation and only a proved result can install commit authority.

`State::record_writer_account` requires a signed-in view, a nonempty label and no pending or recovering state or lifecycle revocation. If #181 stops with a recovery choice, `fail_restore` clears native readiness and constructs `RecoveryFailed` from the signed-out `AccountView::unavailable` even if it retains a display label. That cannot mint a writer; the existing action/lifecycle processing revokes captured writers when authority ends, and `signed_in_writer` also requires a native host account. This preserves the existing rules for ordinary signed-out local Saves. The automatically merged account UI and locale guard were checked; no account behaviour was changed by the conflict resolution.

## Verification

| Log under `sync-develop-` | Result |
|---|---|
| `ui.log` | Passed: account entry 84, billing log 1, locale IDs 8, notice wording 4, recovery guard 3. |
| `assistant_ticket_writes.log`, `tickets_.log` | Passed: 58 and 123 respectively, in separate host invocations. |
| `solidcraft-mcp.log`, `solidcraft-account-native.log` | Passed: 11 MCP tests and 26 native account tests. |
| `intcad-project.log` | Default-mode tests and doc tests passed. |
| `project-clippy.log`, `wasm.log` | Project test clippy with `-D warnings` and the UI wasm check passed. |
| `attribution.log`, `inventory.log` | All 15 attribution tests passed; audit reported 1,324 rows, `stale=0`, `verbatim_changed=0`. |
| `bundle.log` | Checked-in bundle matches the pinned build. |
| `whole-host.log` | Run once: 808 passed, 3 failed, 1 ignored. The #181 tests for verified restore and for stopping/retrying a failed restore passed. #174 passed. |

Whole-host failures (the three known names):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

All 12 logs were verified to begin with the clean merge SHA and end with `EXIT=<n>`. The integration checkout is clean.
