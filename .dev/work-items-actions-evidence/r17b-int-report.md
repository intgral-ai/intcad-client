# R17b part 2 — integrated Work Items correction

Branch `feat/work-items-desktop-actions`, checkout `intcad-client-work-items-actions`.
Base `131bf9343f884ac843a54b5d26f2e8a72934e389`; tests-first commit `57545d83`.

| Commit | Scope |
|---|---|
| `57545d83` | Tests-first baseline |
| `e8ad8eda` | Typed record outcomes, project ownership, dirty admission, and plain wording |
| `da97f69f` | Generated assistant-web bundle and its generated package inventory |
| `79042ccf` | Checkout recheck at the record boundary, localized outcomes, and wider ownership coverage |
| `e19d8266` | Dirty-admission read failures and exclusion of the writer's own journal |
| `6acfa31b` | Refuse owner-blocked messages before invalidating the active review |
| `709c8865` | Exact typed Git version diagnostics through the store mappings |
| `98eeade1` | Check vocabulary exceptions against the scanned overlay keys |
| `ca1e92e3` | Compare record ownership by typed checkout keys |
| `22b229ee` | Inventory-only update to the working hashes in `desktop/SOURCES.tsv` |

## Record outcome and eligibility

| Typed outcome | Page and window | Next step and control |
|---|---|---|
| `Recorded` with no warning | Recorded locally | No write action. The version identifier is in Technical details. |
| `NoChange` | No changes to record | None. |
| `Superseded` | A newer save replaced this attempt | For an attempt without a saved design, save the design again. |
| Nothing recorded; retryable saved design still open | Saved, not recorded. The known cause is included when available. | Retry that design only. |
| Nothing recorded; retryable saved design no longer open, same checkout | The saved design was not recorded | Open the original saved design, then use Retry. |
| Nothing recorded; nonretryable saved design | Saved but could not be recorded | Save again where appropriate; no Retry. |
| Nothing recorded; explicit Record now | Record now did not record the project changes | Refresh and check the project, no saved-design Retry. An admission read failure offers a read retry. |
| Nothing recorded; identity missing | Name and email for version records are missing | Open the native identity form. |
| `published: true` without verification, a stopped worker, `Incomplete` or `Interrupted` | The app could not check whether the change was recorded | Use Recover to check before trying again, even without a design path. |
| `Recorded` with warning | Recorded, but some project files may be incomplete | Use Recover to check before trying again. |

`record_notice` selects the typed presentation and native Retry uses the same action decision for the saved design. The page and status line use the same localized summary; signed-out recovery retains the outcome and substitutes sign-in for the unavailable action. Checkout identity and account lifecycle revoke obsolete state. The integrated Retry regression was caused by the test helper setting the visible status without its `last_checkout` identity stamp; the helper now reports through the normal path. Record serialization uses the action already chosen by the eligibility table so generic localization cannot replace it with a situation's default action.

## Ownership

| Owning state | Page `workItemsOwned` | Affected controls |
|---|---|---|
| Recovery and lock recovery, publication, or deferred started write | true from the unsettled-write iterator used by native save protection | Terminal and inline Recover, Retry, Record now, other Work Items writes |
| Inspect for the shown checkout | true while its worker is present | Same controls; Inspect retains its running line |
| Running or queued record for the shown checkout | true while that checkout occupies the record slot | Same controls; record continues to show its running line |
| Reload still owns the open project | true until handoff ends | Same controls |
| None of the above | false | Normal account and action eligibility apply |

The general host gate rejects owner-blocked dispatch before review invalidation. The publication test exposed why this ordering matters: a refused record/recovery dispatch previously cleared the review that was still waiting for its publication result. The recovery/record routes also retain their own admission checks. External save copies continue to use the existing path-based guard.

## Dirty checkout

| Status or marker | Classification | Control |
|---|---|---|
| A tracked, eligible regular design with only an unstaged modification | Recordable | Record now |
| Tracked non-design change; untracked file or new design; staged-only, staged + unstaged, deletion, rename; mixed recordable and other edits | Other project changes | No Record now from the dirty notice; Inspect can still read saved design paths |
| `DD`, `AU`, `UD`, `UA`, `DU`, `AA`, `UU`; merge, rebase, cherry-pick, revert, sequencer or bisect marker | Unfinished outside operation | Finish or undo the outside operation |
| Active Work Items journal | Earlier IntCAD change did not finish | Recover |
| Marker, journal or status read failure | Project folder could not be checked | Try the read again |

Classification reuses the route's status entries: **0 Git calls** for a journal, conflict, non-` M` status or empty list; **2–4 + one per eligible candidate** for a list of unstaged modifications (`HEAD`, manifest entry and optional size/blob, each candidate tree entry). Each checkout marker is a metadata lookup in Git's already discovered checkout-specific directory, so all eight marker probes add **0 Git calls**. Writer begin/apply, goal admission, store and checkout publication (including delivery/undo) use that same classifier. Existing bounded handles retain their Git budget; otherwise the added classification gets a 2-second, 64-command allowance. Journal inventory is capped at 1,024 entries and checked against the deadline. The banner and Record now each do their own fresh status read (one status command plus any editor-artifact checks) under a bounded handle. The worker rechecks operation markers under the adoption lock before recording; those probes add no Git calls. These are command-path counts, not timing benchmarks.

## Vocabulary

| Key after `ui.work_items_` | English / Chinese |
|---|---|
| `goal_reading` | Checking the selected goal version… / 正在检查选定的目标版本… |
| `goal_blob` | Exact file contents / 确切的文件内容 |
| `goal_tree` | Goal version reviewed / 已检查的目标版本 |
| `change_ready` | Review the selected evidence / 核对选定的依据 |
| `publish_task` | Publish to local task / 发布到本地工单 |
| `result_version_delivery` | Delivery version / 交付版本 |

`goal_uncertain_plain` no longer differs on whether history is a confirmation. `preview_unavailable_plain` names the chosen version and original path. The rule checks every value in pending `work-items-*` overlays and every typed situation/refusal summary and next step in EN/ZH. Explicit deferred evidence labels and installer vocabulary exceptions live in `locale_ids.rs` and are printed by its guard.

## Repo-side IPC matrix

`record_notice_action_matrix_matches_the_frontend_and_native_dispatch` checks the action in assembled page state, asserts the `ErrorNotice.tsx` post expression, posts the same message to the host, and checks acceptance. Record and recovery workers are drained when applicable.

| Action | Message `type` | Fields |
|---|---|---|
| Recover | `ticket_work_items_recovery_run` | `context` |
| Retry | `ticket_work_items_record_retry` | `context` |
| Try again (read) | `ticket_work_items_refresh` | `context` |
| Refresh | `ticket_work_items_refresh` | `context` |
| Record now | `ticket_work_items_record_now` | `context` |
| Sign in | `ticket_work_items_sign_in` | No extra fields |
| Identity | `ticket_work_items_identity` | `context` |
| None | No message | No action |

## Browser fixture handoff

- `r17b-int-fixture-actions.patch`: relative to `work-items-actions-evidence/browser/`, includes the R17b fixture baseline and the integrated additions.
- `r17b-int-fixture-tickets.patch`: relative to `work-items-tickets-evidence/browser/`, updates the second shared fixture's stale expectations.
- Private wrapper: `WI_BROWSER_FIXTURES="$evidence/browser-int" bash /tmp/opencode/r17b-int-browser.sh "$worktree"`. It runs the five actions fixtures and then `$evidence/tickets-browser-int/check-panel.mjs`, each three times against the committed dist. Both shared fixture directories were read only.
- The record fixture checks EN/ZH recorded and needs-checking cards, visible overflow, one primary Recover, disabled Recover/Retry/Record now while owned, and exact IPC after ownership ends. It also checks a record with incomplete files does not show the ordinary success line.
- `r17b-int-browser-final-private-browser.log`: **18/18 passed** on bundle commit `da97f69f`, asset SHA-256 `2628c8305f5fa6ed6d97ff67ba5c2da3edb4365637c415a60d38183161213c9f`. Both fixture patches passed `git apply --check` against their original shared fixture directories.

## Verification

The clean tests-only RED logs are `r17b-int-red-{work_items_record_tests,dirty-classification,page-errors,locale-guard}.log`, each exit 101 with behavioral assertions. Subsequent coverage includes the full dirty table and IPC matrix. The local evidence runner records the clean tested SHA first and the actual exit code last.

The mapping test now checks the exact installed/required version diagnostic for `TooOld` through both direct and store conversions. `VersionUnknown` retains the exact probe text, including injected markers when present; every variant with injected text still has to preserve its markers.

| Check | Passing tests / result |
|---|---|
| Host goal / Work Items record / Work Items read | 143 / 104 (1 ignored) / 10 |
| Host New Project / Tickets / record | 55 / 87 / 109 (1 ignored) |
| Host contribution / requirement / preferences | 15 / 2 / 4 |
| Project default | 478 passed, 26 ignored across the package |
| Project with `test-support` | 479 passed, 26 ignored across the package |
| Page error mapping | 14 passed |
| Locale IDs, web text order, notice words, recovery guard | Passed; `r17b-int-acceptance-locale-guard.log` |
| Project clippy with `-D warnings`; app and CLI check; wasm check | Passed |
| Bundle `--check`, attribution, `git diff --check` | Passed |
| Final inventory audit | 1,320 rows, 1,317 checked; 0 stale, 0 changed verbatim entries |

The host group counts overlap. The evidence prefixes are `r17b-int-check-`,
`r17b-int-acceptance-`, `r17b-int-project-final-`, and `r17b-int-contract-`;
the rule-based vocabulary run uses `--nocapture` and prints the exceptions.

The whole host binary ran once at clean HEAD `22b229ee05d9fe6b64612970fff60cc3d553c9e5`.
`r17b-int-final-whole-host.log`: **674 passed, 1 ignored, 3 failed**, exit 101.
The failures match the three baselines by name, with no additional failures:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

No Windows or real desktop window was tested. Browser tests use the built page with simulated native IPC; host tests use real dispatch.

The ownership flag is scoped to the shown checkout. The native record/recovery dispatcher also retains its existing shared-slot guard for a worker running in another checkout; this cross-checkout refusal is not reflected in the flag.

## Fix round 2

Base `22b229ee05d9fe6b64612970fff60cc3d553c9e5`. The cross-checkout limitation above describes round 1.

| Commit | Scope |
|---|---|
| `0ff81273`, `20b1af41`, `e0202b32` | Tests-first coverage and fixture corrections before behavioral RED |
| `c1a1341f` | Shared record admission, typed outcome preservation, shared owner and notice gate |
| `8e0540c0` | Generated assistant-web JavaScript, CSS, and package inventory |
| `fee1fda0` | Exact control payloads and same-project owner wording assertions |
| `01f0d742` | Native recovery intent for the signed-out or owner-blocked terminal notice |
| `c242c919` | Verify that a journal blocks both new capture and replay of an already captured save |
| `9d51ccae` | Use live goal and contribution page generations in the write-control matrix |
| `b3020467` | Inventory-only update of six hashes in `desktop/SOURCES.tsv` |

### Record admission and page outcomes

- Saving the design still completes normally. Capture checks for an outside operation or pending journal before storing the saved snapshot. Both record forms check again before acquiring the recording lock and immediately after acquiring it, before staging or updating a version. The marker and journal checks use the already known metadata directory, add no Git subprocesses, and retain the existing journal inventory limit.
- The eight marker tests start from an unchanged index, create each marker after capture, check the typed refusal, unchanged refs and index bytes, then remove the marker and record the next save. A native save test also checks that the on-disk design changed and that neither a snapshot object nor a commit was created while the marker was present.

| Cell | State and next step |
|---|---|
| An outside operation is active | Saved, not recorded, because an outside operation has not finished. Finish or undo it before trying again; no Record or Retry. |
| Earlier Work Items journal | Existing check-and-Recover presentation for the earlier unfinished operation. No Record or Retry. |
| Checkout changed | The existing typed `CheckoutChanged` refusal keeps its Refresh action and plain wording for both record forms. |
| Capture failed without a write | The saved file stays saved; offer Retry for the matching saved design when eligible. |
| The record worker could not start | Nothing was recorded. Keep the saved-file summary and Retry; the spawn error stays in Technical details. |

### Shared owner and notice

The native dispatcher and page use the same app-wide slot selector. It carries a typed recording, delivery, recovery, saved-change check, or reload reason; the localized reason says when the owner is in another open project. File Save retains its separate destination-based guard. The host test holds recovery in project A, opens project B, posts the real write and Inspect messages, compares their refusal with the visible reason, and checks that Record now is admitted after release. Existing tests pin the same-project recovery, Inspect, recording and delivery reasons. Retry is revoked on an account switch. The notice route matrix checks the exact IPC call and that each mapped branch posts only once.

The terminal notice shares the error notice's sign-in gate and IPC action. The native projection retains recovery intent so the notice can replace it with Sign in or show the unavailable message when there is no account entry. It does not change the warning. Both private fixture patches include the signed-out terminal notice assertion; the actions fixture also checks the EN/ZH ownership reason and disabled controls.

### Evidence

Behavioral RED was recorded in `r17b-int2-red-saved-marker.log`, `r17b-int2-red-save.log`,
`r17b-int2-host-red-work_items_record_tests.log` and `r17b-int2-red-record-browser.log`.
The first host attempt exposed a private hash helper in the test fixture; the clean retry
uses the public Git command, and the focused Save RED shows an unwanted ref change.

Both private fixture sets passed **18/18** in `r17b-int2-fixtures-final-private-browser.log`.
Both patches passed `git apply --check` against the shared baselines. The generated
`assistant.js` SHA-256 is `6a30a35f1e28f90262d21de9da5523c1aa50cefd379582641b7a5eff33dba1a3`;
`style.css` is `3ad48a586268d6ebf00b1bc376b338237763c817164fb94fdc34486ef71c98d5`.
Project default and `test-support` passed (479 and 480 tests, respectively), including
the refreshed journal fixture and the 14 page-error tests.
The locale, reading order, notice words, recovery guard, printed vocabulary check,
clippy, app/CLI, wasm, bundle, attribution, and diff checks also passed.

| Host group (overlapping filters) | Passed |
|---|---:|
| Goal / Work Items record / Work Items read | 143 / 108 (1 ignored) / 10 |
| New Project / Tickets / record | 55 / 87 / 113 (1 ignored) |
| Contribution / requirement / preferences | 15 / 2 / 4 |

The group logs are `r17b-int2-native-*`, with the final dispatch refinement retested in
`r17b-int2-final-host-work_items_record_tests.log`. Package checks after the journal
fixture correction are `r17b-int2-project-final-*`.
The endpoint inventory audit checked 1,317 of 1,320 rows, with no stale hashes or
changed verbatim entries.

The whole host binary ran once at clean HEAD `b3020467d328d31ed9655f745ab9cbe4840899d0`.
`r17b-int2-endpoint-whole-host.log`: **678 passed, 1 ignored, 3 failed**, exit 101.
All three failures match the existing baseline by full name:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

The app-wide slot still serializes page writes across projects by design. Windows
and the real desktop window were outside this round's verification.

## Fix round 3

Base `b3020467d328d31ed9655f745ab9cbe4840899d0`. Tests-first `8f9a2411`,
fixture type correction `d5b5c1c3`, implementation `4834d005`.

- **Live writer:** Before recording or capturing a journal-gated save, use the writer guard's
  existing live/stale probe. A live writer gets Busy, with a saved-design Retry or read-again
  for Record now after it finishes. A lock read error gets read-again. The page's scan
  withholds Recover in both cases. An absent or stale writer with a journal still gets Recover, and holding
  the recording lock still requires that no journal be present. The shared check is used at
  both capture probes and in both record paths; the project test exercises capture and both
  record forms and checks unchanged refs, index and journal bytes.
- **Capture and owner wording:** `CheckoutRead` and `ReadLimited` offer the read-only refresh
  route in EN/ZH. An unreadable deferred owner uses the same “project folder cannot be read”
  wording that protects File Save, including the copy/reopen options.
- **Accounts:** Alice's warning persists through sign-out and Bob's sign-in without admitting
  automatic recovery. Tests check no admitted or running recovery across frames and compare
  project files, refs, index and journal bytes. Bob can explicitly recover through the current
  signed-in door; that route captures the current epoch for settlement and passes only the
  checkout to local repair. It does not replay Alice's request or pass her credentials, actor or
  billing admission. The test also checks that repair did not add a commit. A separate test
  shows Bob cannot use Alice's Retry even with Bob's current page context.

Behavioral RED: `r17b-int3-red-live-journal.log` catches capture mistaking a held writer for an
interruption; `r17b-int3-host-red-work_items_record_tests.log` catches the Busy and read-again
cells; `r17b-int3-host-red-goal_tests.log` catches the incorrect unreadable-owner wording.
The Alice-to-Bob explicit recovery case already passed on the tests-only commit, as intended.

The focused journal regression, native record group (110 passed, 1 ignored), and native
goal group (144 passed, including Alice → Bob) passed on `4834d005`. Both private browser
fixture sets passed (18/18 runs combined), as did the bundle and attribution checks. No
page source, bundle, or browser fixture assertions changed in this round.

Both project configurations passed (463 default and 464 with `test-support`, counting
top-level suite results), along with all 14 page-error tests, locale IDs and vocabulary,
web reading order, notice wording, recovery guard, clippy, native app/CLI, and wasm.

All nine targeted host groups passed. The filters overlap:

| Host group | Passed |
|---|---:|
| Goal / Work Items record / Work Items read | 144 / 110 (1 ignored) / 10 |
| New Project / Tickets / record | 55 / 87 / 115 (1 ignored) |
| Contribution / requirement / preferences | 15 / 2 / 4 |

Endpoint `a3dc964a0af5bfa6e246c74196b07bb324c6a1a8` updates only `desktop/SOURCES.tsv`.
The endpoint inventory audit checked 1,317 of 1,320 rows (zero stale hashes or changed
verbatim entries), and the round diff passed `git diff --check`.

The whole host binary ran once at that clean endpoint: **681 passed, 1 ignored,
3 failed** (`r17b-int3-endpoint-whole-host.log`, exit 101). The three failures match
the known baseline by full name:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Both existing private fixture patches still apply. No push or merge was performed.
Windows and the real desktop window were outside this round's verification.
