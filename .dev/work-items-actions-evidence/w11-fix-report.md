# W11 fix report

Branch `feat/work-items-w11-fix`, based on `11d9d686`, in
`/home/hyjing/Code/intgral/intcad-client-wi-botfix`. Production fix:
`d0997c80`. Tests-only commits: `3168b907`, `9a35b0a0`, `c3015984`, `fec82cba`,
`11788462` (branch tip).

## Results by issue

| Issue | Root cause and fix | Clean RED |
| --- | --- | --- |
| W11-1 (P2, #145 blocker) | `desktop/crates/ui-egui/src/tickets/goal.rs:344–365` invalidated the active review when the design/context changed. The preparation worker had consumed the confirmation but had not been admitted to write. Its stale completion returned at `goal.rs:482–494` with no result. The invalidation now keeps a no-write result under A's checkout (`goal.rs:255–271`); A shows that nothing changed and offers retry. B does not see it. Admitted writes still finish and reload through the existing path, and the account and activation checks are unchanged. | `w11-fix-1-red.log` at `3168b907`: real page → native host trace, dialog-reopened A, confirmation worker stalled before admission, switch to B; A's ref and bytes were unchanged but A's result was `null`. |
| W11-2 | `desktop/crates/ui-egui/src/toolbar.rs:962` explicitly let Save As fall through to the native picker when the owning checkout was unreadable, even after reporting a hold. Before invoking the picker, Save As now uses the active design's Save hold. The picker continuation still checks its returned destination at `desktop/crates/ui-egui/src/save_job.rs:204–215`. The host tests cover the shared entry under an unreadable hold, Ctrl+Shift+S during recording/reload, and a picker opened from B whose answer points into held A. | `w11-fix-2-picker-red.log` at `fec82cba`: the shared entry called the native picker once with the hold live. Earlier shortcut-fixture attempts are not counted as product RED. |
| W11-3 (P2 for the reported dead close button) | The caption sends Quit via `desktop/crates/ui-egui/src/titlebar.rs:58–70`. The original `desktop/crates/ui-egui/src/documents.rs:843` returned before retaining the intent while the file-save worker made `file_picker_busy()` true (`desktop/crates/ui-egui/src/file_picker.rs:31–35`). Quit now retains the intent, waits for save and recording, and resumes from the owner frame (`desktop/crates/ui-egui/src/lib.rs:3315–3319`). A prompt-driven save starts its record before resuming Quit (`desktop/crates/ui-egui/src/save_job.rs:356–365`). The lost request is reproduced; a separate Windows click-delivery failure after recording could not be established from the screenshots. The Windows run showed the saved design and record were intact. | `w11-fix-3-red.log` at `3168b907`: the caption request during the parked save was lost; recording completed and `quit_requested` never became true. |
| W11-4 | `desktop/crates/ui-egui/src/tickets/work_items_record.rs:537` now uses the verified delivery's existing design paths. The EN/ZH pending overlay lists the changed filenames, retaining a project-level sentence for deliveries without design changes. `desktop/SOURCES.tsv` has the refreshed hashes. | `w11-fix-4-red.log` at `3168b907`: the recorded delivery's headline omitted `Box.sc`. |

## Verification

Logs are alongside this report. Each begins with the clean commit SHA and
ends with `EXIT=<n>`.

| Check | Log suffix (all prefixed `w11-fix-`) | Result |
| --- | --- | --- |
| W11-1 through W11-4 | `1-green-final` through `4-green-final` | Four focused regressions passed. A sees the no-write result; the picker does not open under the hold or write into held A; the caption quits after recording; and both languages show `Box.sc`. |
| Native Ctrl+Shift+S | `shortcut-owner` | Passed during publication and reload through the owner's keyboard frame. |
| Native host groups | `tickets_-final`, `work_items_-final`, `assistant_ticket_writes-final`, `record_quit-final` | 124, 156 (1 ignored), 58, and 3 passed, respectively. |
| UI integrations | `ui` | 100 passed: 84 `account_entry`, 1 `billing_log`, 8 `locale_ids`, 4 `notice_words`, 3 `work_items_recovery_guard`. |
| MCP | `mcp` | 11 passed. |
| Project | `project`, `project-test-support` | 506 and 508 passed, respectively; 27 ignored in each mode. |
| Clippy and wasm | `clippy`, `wasm` | Strict default-mode project clippy and UI wasm check passed. |
| Bundle, attribution, inventory | `bundle-final`, `attribution-final`, `inventory-final` | Bundle matches; 15 attribution tests passed; 1,324 inventory rows with zero stale hashes and zero changed verbatim rows. |
| Whole native host, run once | `whole-host` | 810 passed, 3 known failures, 1 ignored. |
| Extra strict feature-mode clippy | `clippy-test-support` | Fails at the unchanged `desktop/crates/project/src/work_items/panel.rs:259` (`clippy::type_complexity` for `TEST_BEFORE_CHANGE_LOCK`). |
| Extra UI-library quit and caption checks | `quit-ui`, `caption-ui` | Could not compile: the baseline lacks the `account` test module and `agent_chat/predict_tests.rs`. The native host caption regression passed independently. |

The three whole-host failures match the `11d9d686` baseline:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, #174 (`keyring_store::tests::account_namespace_is_exclusive_until_its_owner_releases_it`)
and #193 (`control_server::tests::guarded_control_capability_is_additive_and_pending_preserves_metadata`)
both passed.

## Rulings and remaining verification

No product ruling is needed. The branch is clean and local.

The Windows observations are from the `20261213T110536Z-3847640` retest,
especially screenshots `w11d-143`–`148` (restore), `w11d-120`–`124` (Save As),
`w11d-176`–`187` (Quit), and `w11d-95` (delivery wording). The host tests
verify the fixes at the native dispatch and worker boundaries. They do not
reproduce the Windows picker timing or establish why the second physical
caption click did not reach Quit in that run.

## Review fix 2

Same local branch, based on `11788462`. Tests-only RED commit `b28ada4a`;
fix `24089675`; project-only wording fixture `ea104930` (branch tip).
The `w11-fix2-*.log` files begin with the clean commit SHA and end with
the command's exit status.

| Finding | RED at `b28ada4a` | Change |
| --- | --- | --- |
| P2 — cancellation with Files open | `status-red`: returning to A produced no native status. | `desktop/crates/ui-egui/src/tickets/goal.rs` keeps the cancellation under the original design and checkout and posts it from the native owner frame, regardless of the open panel. EN and ZH say the designs and project history are unchanged and ask the person to reopen the review and confirm again. The old generic Tickets error is gone. |
| P2 — safe Save As | `save-red`: a signed-out paused recovery prevented the picker from opening. | `desktop/crates/ui-egui/src/tickets.rs` uses only write/reload ownership before opening the picker. The existing save worker checks the chosen path for paused recovery, reserved directories and active ownership. The host test also saves outside a reserved folder. |
| P2 — Quit during publication | `quit-red`: caption Quit set `quit_requested` while the admitted restore was parked inside its publication worker. | `desktop/crates/ui-egui/src/documents.rs` retains Quit until the worker has finished and the owner has taken its result. An unreadable checkout defers verification without holding the window open; the log records the unverified result, and the existing on-disk receipt or recovery data is left in place. |
| P3 — Chinese delivery wording | `zh-red`: the headline used the old wording. | The pending overlay uses “对 {item} 的更改已确认并交付到此项目。涉及的设计：{designs}。” with the same opening for project-only notices. The source inventory contains the refreshed hashes. |

All four focused GREEN runs passed on `24089675`: `status-green`,
`save-green`, `quit-green`, and `zh-green`.

The quit check covers both a readable checkout and a checkout made
unreadable after the Git worker finished. In the latter case the restore is
in project history and on disk, but the window does not claim it verified
the result before closing.

| Verification | `w11-fix2-` log suffix | Result |
| --- | --- | --- |
| Original Save As guard and keyboard shortcut | `original-save-guard`, `original-shortcut` | Passed during publication and reload, including refusal of a returned path into the held checkout. |
| Original caption and native host groups | `original-caption`, `tickets_`, `work_items_`, `assistant_ticket_writes`, `record_quit` | 1, 125, 157 (1 ignored), 58, and 3 passed, respectively. |
| Project, both modes | `project`, `project-test-support` | 506 and 508 passed, respectively; 27 ignored in each mode. |
| UI integrations | `ui` | 100 passed: 84 `account_entry`, 1 `billing_log`, 8 `locale_ids`, 4 `notice_words`, 3 `work_items_recovery_guard`. |
| Default Clippy and wasm | `clippy`, `wasm` | Passed. |
| MCP | `mcp` | 11 passed. |
| Bundle, attribution, inventory | `bundle`, `attribution`, `inventory` | Bundle matches; 15 attribution tests passed; zero stale hashes and zero changed verbatim rows. |
| Whole native host, run once | `whole-host` | 811 passed, 4 failed, 1 ignored on `24089675`. The fourth failure was an old expected string in the project-only Chinese headline fixture. |
| Project-only headline fixture | `zh-project-green` | Passed after aligning the fixture in `ea104930`; this commit changes only the expectation. No second whole-host run. |

The three baseline whole-host failures were:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

The additional failure was
`assistant_web::goal_tests::the_host_words_each_notice_operation_and_outcome_in_en_and_zh`;
its targeted rerun passed. Separately, #174 and #193 both passed in the
whole-host run.

No product ruling is needed. Windows GUI verification was not performed.

## Review fix 3

Same local branch, based on `ea104930`. Tests-first commit `661c11fe`;
fixes `2cbe6afa` and `94688712`. The `w11-fix3-*.log` files identify the
clean commit on the first line and end with the command's exit status.

The cancellation is rendered directly from its checkout, design and
signed-in account on each native viewport frame, including idle frames.
It is no longer copied to the window-wide status or Messages history.
Changing tabs hides or reveals the outstanding notice. Dismissal, a new
confirmation for that design, and an account change delete the notice,
so there is no separate queued or visible copy to clear. Opening a fresh
review alone leaves the notice available.

- **RED (`red`, `661c11fe`):** three regressions reproduced. B displayed
  A's notice after it had been shown; a queued notice appeared for Bob;
  a fresh confirmation left the old notice visible. The existing close
  button already passed the dismissal check.
- **GREEN (`green-final`, `94688712`):** all four native frame tests
  passed. They cover A → B → A → B, Files and Tickets on A, account
  switching with the notice queued and visible (including returning to
  the original account), reconfirmation, and dismissal across tabs.

| Verification | `w11-fix3-` log suffix | Result |
| --- | --- | --- |
| Earlier W11 regressions | `w11` | 7 passed: Save As, recording and publication Quit, and English/Chinese delivery notices. |
| Host groups | `tickets_`, `work_items_`, `record_quit` | 128, 157 (1 ignored), and 3 passed, respectively. |
| UI notice and locale | `ui` | 4 `notice_words` and 8 `locale_ids` tests passed. |
| Default Clippy and wasm | `clippy`, `wasm` | Passed. |
| Bundle, attribution, inventory | `bundle-final`, `attribution-final`, `inventory-final` | Bundle matches; 15 attribution tests passed; zero stale hashes and zero changed verbatim rows. |
| Whole native host, run once | `whole-host` | 815 passed, 3 baseline failures, 1 ignored. |

The baseline failures were the navigation bridge preferences test, the
fresh-install theme test, and the fullscreen undo/redo test named above.
#174 and #193 both passed. No Windows GUI rerun was performed.

## W12

The Windows real-window retest of `fb34ac24` showed a gap between accepting
Confirm and admitting the write. During that gap, Ctrl+S rewrote `Box.sc`
and left an unrelated record retry warning, and Quit discarded an accepted
restore. The guest report is `20261213T134312Z-737785/REPORT.md`, sections
“Case 11 / R18” and “F6 — Quit during visible one-file restore recording.”

`confirmed_change_checkout` in `desktop/crates/ui-egui/src/tickets/goal.rs`
is the shared hold: an accepted undo or restore in preparation, or an
admitted publication, owns its checkout. Both Save shortcuts and the
destination check use that ownership; Quit waits for it rather than waiting
only for an admitted publication. While Quit waits, the owner can finish
the existing confirmation without a painted Tickets page. It still
rechecks the design, checkout and account, and a design switch before
admission revokes the confirmation as before. Paused recovery and reserved
directories still apply to the chosen Save As destination.

The smaller-looking alternatives would change the wrong boundary: waiting
on every Tickets worker would also wait on read-only reviews, and making a
save-warning cleanup would still let the unintended Save rewrite the file.
There is no separate timeout, save queue, or Quit-specific write admission.

Tests-first commit `502ac6cd` reproduced all three failures (`w12-fix-red.log`).
Fix `00bb5174` closes the gap; `f5cfe0b9` updates the existing OS-close test
for a confirmation targeting a different branch: the publication finishes
first, then Quit still asks about unrelated unsaved changes.
`w12-fix-green-final.log` passed all four checks, including that neither
refused shortcut creates a save worker or a stale record Retry warning.

### W12-3 and W12-4 — Linux retest follow-up

Tests `339423c3`; fix `aa56488c`. The copied-project failure was an index
stat-cache mismatch for identical `Box.sc` bytes. The real-repository tests
make that cache stale by changing the file's timestamp without writing new
bytes. Delivery, undo and rollback recovery reproduced Git's `not uptodate`
error (`copied-host-red`, `copied-recovery-red`); the reported undo result
looked uncertain even though Git had not installed the change.

`checkout_two_trees` in `desktop/crates/project/src/work_items/action.rs`
uses a hook-disabled `update-index -q --refresh` under the existing writer
lock at all four two-tree checkout sites. The refresh's status does not
decide whether to overwrite anything: the existing byte checks and
non-forced two-tree checkout do. GREEN covers delivery, undo, one-file
restore and rollback recovery with stale stat data. The changed-content
control still refuses delivery, preserves the external bytes and ref,
and leaves no journal. The intact-checkout path now reports success;
the generic recovery wording for other failures is unchanged.

The existing undo result now uses the delivery notice's `designs`
parameter when paths are available. `copied-host-red` showed the missing
name; `copied-host-green` verifies `Box.sc` in both EN and ZH with the
new wording. The locale overlay hash in `SOURCES.tsv` was refreshed.

| Verification | `w12-fix-` log suffix | Result |
| --- | --- | --- |
| W11 regressions | `w11-final` | 11 passed. |
| Confirmed preparation and delivery family | `delivery-family`, `copied-recovery-green` | 9 native tests and 1 focused project rollback test passed. |
| Host groups | `tickets_`, `work_items_`, `record_quit`, `assistant_ticket_writes` | 134, 157 (1 ignored), 3, and 58 passed, respectively. |
| Full project tests, both modes | `project`, `project-test-support` | 506 and 508 passed; 27 ignored in each mode. |
| Seven formal UI suites | `ui-final` | 119 passed, including `notice_words`, `locale_ids` and `work_items_recovery_guard`. |
| Default Clippy and wasm | `clippy-final`, `wasm-final` | Passed. |
| Bundle, attribution and inventory | `bundle-final`, `attribution-final`, `inventory-final` | Bundle matches; 15 attribution tests passed; zero stale or changed verbatim hashes. |
| Whole native host, run once at `aa56488c` | `whole-host` | 821 passed, 3 baseline failures, 1 ignored. |

The whole-host failures were the navigation bridge preferences, fresh-install
theme, and fullscreen undo/redo tests named above. #174 and #193 both
passed. No Windows or Linux real-window rerun was performed for these fixes.

- W12 review fix 2 (`43241f4d`): `confirmed_change_checkout` uses the worker phase, so a live, checkout-pinned confirmation or admitted publication holds Save/Save As and Quit regardless of operation kind; read-only workers do not hold them.
- `w12-fix2-red-clean.log` at `885e4201` reproduced Ctrl+S writing and Quit discarding the goal closure; GREEN verified the hold and its release on result, refusal, tab switch, and account change. W11/W12, closure and host filters, seven UI suites, Clippy, wasm, attribution and inventory passed; whole host once: 823 passed, 3 baseline failures and `account::tests::a_failed_retry_spawn_keeps_the_switch_context` (passed on isolated rerun), 1 ignored; #174 and #193 passed.

## W13

`intcad-cli exec` now calls the shared `record_write` predicate before dispatch.
It refuses record writes with “This command changes project records. Do it in
the IntCAD window, signed in.” The classification already covers fetch,
initialization, migration, recovery, and unknown record command IDs. No
existing fixture, contract script, or documented setup depended on CLI
record writes; the new fixtures seed records through project library helpers.

- RED (`08ec89b5`, `w13-fix-red-clean.log`): the CLI did not issue the boundary refusal for any write; `work_item.recover` ran and changed the project’s Git state.
- GREEN (`97cc178a`, `w13-fix-green.log`): all 23 listed writes and `ticket.x` returned the same refusal with byte-identical files and Git state. Eight implemented reads succeeded; the two reserved read IDs retained their unknown-command responses.

Verification at `97cc178a` (`w13-fix-*.log`): CLI (9), MCP hold (11), record
classification (1), default project tests (506 passed, 27 ignored), attribution
(15), and `.github/scripts` contracts (16) passed. Both binaries passed
`cargo check`. The inventory had no stale or changed verbatim hashes. Default
project Clippy and CLI binary Clippy (`--no-deps`) passed. CLI test Clippy was
blocked by existing `type_complexity` in `crates/agent-setup/src/lib.rs:607`;
with `--no-deps`, it hit four existing `expect_used` errors in
`assets/icons/app/shared/source/app_icon.rs`.

The one whole-host run had 824 passed, 1 ignored, and the same three baseline
failures:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

#174, #193, and `account::tests::a_failed_retry_spawn_keeps_the_switch_context` passed.

## W14

Windows evidence: `20261213T164316Z-2970142/REPORT.md` and screenshots
`w432-31`–`35` and `w432-48`–`54`. The run used `43241f4d`. No new
real-window run was performed.

**First copied undo (W14-1): Windows cause still unconfirmed.** `w432-35`
shows four ` M` entries from the `require_publication_base` dirtiness guard
(`desktop/crates/project/src/work_items/action.rs:1172`), before `read-tree`
or any journal write. The guard uses hook-disabled `git --no-optional-locks
status --porcelain`, not `diff-files` (`git.rs:837`). `w14-fix-red-host.log`
passed on unfixed code with fresh inodes and stale mtimes on the affected
Work Item JSONs. The changed-byte control was refused without moving the
ref, overwriting the file, or creating a journal. The copied-repository
probe (`w14-fix-undo-checkout-probe.log`) independently found that plumbing
`diff-files` listed all four byte-identical files while the app's status was
clean.

Git for Windows' system `core.autocrlf=true` was documented in the earlier
H10 run. An externally checked-out CRLF seed on that setting reproduced
all four ` M` entries under the app's LF settings, while ordinary status
showed no tracked changes. `update-index --refresh` did not change that
result. The W14 run has no raw hashes or `ls-files --eol` output for those
four files, so it cannot distinguish this fixture mismatch from an
unreproduced Windows-only behavior. No index-refresh change was made.
Raw checkout and pinned-blob hashes (`hash-object --no-filters` and
`rev-parse HEAD:<path>`) from that fixture would resolve the distinction.

**Goal closure acknowledgment (W14-2): fixed locally.**
`desktop/crates/project/src/work_items/panel_goal.rs:922` uses the same
fresh, bounded exact-ref probe as other ref-only writes. Previously, a
lost transaction acknowledgment skipped read-back, and a successful
acknowledgment got only one second for verification. The screenshot's
candidate matches the recorded commit; the worker's exact Git diagnostic
was not captured, so the two failure branches cannot be distinguished
from the run. The Recover text in `w432-54` comes from the publication's
`Interrupted` error (`desktop/crates/project/src/work_items/situation.rs:188`),
rendered by `WorkItemsGoalView.tsx:194–198`. A missing worker result would
instead be `Incomplete` with different text. The ref-only transaction
does not create a checkout journal. The host regression exercised all
three Save routes and showed the operation stayed pending, with no file
rewrite, recovery error, or lingering uncertainty after settlement.

- RED (`edc399dd`, `w14-fix-red-clean.log`): a real goal ref update with a lost acknowledgment reported `Uncertain` even though the exact candidate was readable.
- GREEN (`294f4c5b`, `w14-fix-green-goal.log`): the same result is `Recorded`; a ref moved away from the candidate remains `Uncertain` and keeps its hold.

Verification at `294f4c5b` (`w14-fix-*.log`): W11/W12 (24), `tickets_`
(138), `work_items_` (157, 1 ignored), `goal_tests` (166), `record_quit`
(3), all seven formal UI suites (119), and both project modes (507/509;
27 ignored each) passed. Clippy, wasm, bundle, attribution (15), and
inventory passed. The one whole-host run had 825 passed, 1 ignored, and
the same three baseline failures: the navigation bridge preferences,
fresh-install theme, and fullscreen undo/redo tests listed in W13.
#174 and #193 passed.
