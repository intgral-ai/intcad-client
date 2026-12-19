# F3 — Tickets gate in the step selector, attempted result, wording and catalog hygiene

Base `635513fa833e1b7ece626d32aaa297a82e843667`; checkout only
`/home/hyjing/Code/intgral/intcad-client-wi-botfix`, branch `feat/work-items-f3`.

## C8 + A2-10 — one next step for the Tickets-opened form

`dialog_step` now takes a `TicketGate` computed from `app` in `show`; it is not a
second sentence drawn beside the step. The gate is selected first and returns a
step with no Check-again, install link or versions:

| Gate | Sentence (existing key) | Controls |
|---|---|---|
| signed out | `ui.tickets_sign_in_to_change` | Close only; no primary |
| stale session (`page_activation` changed) or a failed checkout verification at Confirm (`ticket_stale`) | `ui.tickets_project_changed` | Close only; no primary |
| another write owns the project (`work_items_checkout_owner_reason` + `save_job::recording_checkout` + publication/recovery) | the page's owner reason (`ui.work_items_owner_*` through `ui.work_items_owner_here`) | Confirm shown disabled; the gate is recomputed every frame, so it returns when the owner is gone |

The gate uses read-only public facts; `tickets.rs`, `save_job.rs` and
`work_items_record.rs` were not edited. Confirm re-evaluates the same gate and
then verifies the page activation before `confirm()`; a failed verification
sets `ticket_stale` and keeps the window open, so it is never a silent return.
A File → New Project form (`ticket_activation == None`) is unchanged for a
signed-out person.

`assert_dialog_step` covers each gate row through the real window in EN and ZH:
signed out, stale session, and an owner (recovery worker) that is released and
whose Confirm returns.

## C1 window half — result describes the attempted operation

`confirm()` records `attempted_project_files` before the write, alongside the
already-recorded `attempted_identity`. `draw` reads that flag for the Saved point
row instead of the plan that Check again replaces. The real Unix fixture adds
project files to existing history, fails the first branch read after the write,
then Check again: the row now says "The project files are saved as a new
version." (`ui.work_items_baseline_result_project_saved`), and the first-version
case is asserted through `ui.work_items_baseline_result_first`. The project layer
is untouched; "ready" comes from what it reports after the re-check.

## C10 — wording

| File / key | EN | ZH |
|---|---|---|
| `work-items-read-only.json` `ui.work_items_task_published_plain` | Published to the local task. It stays on this computer. | 已发布到本地工单，内容保留在此电脑上。 |
| `..._delivery_scope_plain` | Confirm only the result and destination shown here. This records a local delivery on this computer; it does not measure the model, and nothing is sent anywhere. Do not open the destination in another program during delivery. | 只确认此处显示的结果和目标版本。此操作只在此电脑上记录本地交付，不代表测量通过，也不会把任何内容发送到其他地方。交付期间，请勿在其他程序中打开目标版本。 |
| `..._delivery_recorded_plain` | Delivery recorded in the local project. Nothing was sent anywhere. | 已在本地项目中记录交付，没有向任何地方发送内容。 |
| `work-items-contribution.json` `ui.work_items_contribution_in_window` | Already open in this window (a status beside the branch, not an action) | 已在此窗口中打开（unchanged） |
| `work-items-project.json` `ui.work_items_baseline_later` | Not now (unchanged) | 稍后 — fits both the version-history and name-and-email-only forms |

`locale_ids.rs`'s `git_word` rule now includes `push` and `推送`; the rewording
above is the only use in `work-items-*.json`, and no allow-list entry was added.
The deferred copy ("Detached … read-only", "Committed blob" and the
`DEFERRED_KEYS`) was deliberately not touched.

## C11 — cheap parts

`Situation::ForeignChanges` now says "The project has changes IntCAD did not
make." / "项目中存在并非 IntCAD 所做的更改。" in `situation.rs`.

The four keys the reviewer called unused are each still referenced by the host's
page string table in `tickets.rs` (`page_strings`): `work_items_contribution_refused`
at `tickets.rs:4088`, `work_items_record_recovery_error` at `:4107`,
`work_items_error_incomplete_next` at `:4133`, `work_items_requirement_unavailable`
at `:4411`; two also appear in `web_text_order.rs`. The page sources were not
searched as the source of truth for removal because the host still exports them;
none was removed. No `.tsx`/`host.ts` was edited.

## C12 — doc list

`desktop/SOURCES.md` now lists all pending overlays:
`contribution,copy,definition,discard,errors,goal,guards,history,notice,preferences,project,read-only,record,requirement,shell,signed-out,snapshot`,
and says `work-items-signed-out.json` also carries `ar`, `he`, `ja` and `vi`.
`

## Tests first

`aad15e4f` is tests only. `f3-red.log` on that clean commit: **60 passed, 4
behavioral failures** — signed-out, stale-session and owner gates each failed
the one-next-step/Close-only assertions, and the project-files Check-again
fixture showed "The first version is saved." No compile error and no
already-passing test was used as RED. The project-files fixture is Unix-gated
because it needs a real Git wrapper to fail only the post-write branch read.

Coverage added with the fix: the owner row through a real recovery worker
(stalled, then released), and the Chinese-distinct catalog checks already in the
test file.

## Checks and handoff

Logs `f3-*.log`; first line is the SHA of a clean committed tree, last line
`EXIT=<n>`.

| Log | Result |
|---|---|
| `red` | 60/4 behavioral RED at `aad15e4f` |
| `final-new-project` | 64 passed |
| `final-tickets`, `final-prefs` | 119 and 13 passed |
| `final-ui` | 8 locale, 4 notice and 14 text-order tests passed |
| `final-project`, `final-project-support` | `intcad-project` both modes; all suites passed (page/notice included) |
| `final-wasm`, `final-bundle` | UI wasm check passed; bundle `--check` matched |
| `final-attribution`, `final-inventory`, `final-diff` | 15 attribution tests passed; inventory `stale=0 verbatim_changed=0`; clean diff |
| `final-whole-host` | 762 passed, 3 failed, 1 ignored; exactly the three long-known failures (`msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`, `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`, `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`); `keyring_store::…account_namespace…` passed, no #174 flake |

`desktop/SOURCES.tsv` was recomputed in its own last commit `9e25cdac` for the
three locale overlays and `locale_ids.rs` (all `locally-authored` rows; their
working hashes). No generated page or `dist/` file changed.

Commits: `aad15e4f` (tests only), `b9bd524f` (fix), `9e25cdac` (hashes only).
Handoff: clean `feat/work-items-f3` at `9e25cdac`.

Gaps: the owner row uses the recovery worker because the production Inspect
worker has no non-test busy predicate; the page's owner reason and this gate
therefore agree for recording, publication, recovery and unsettled writes, while
a running read-only Inspect is not treated as an owner (it does not write). No
real window or Windows run.

## Follow-up (wording review)

- `ui.work_items_task_published_plain`: EN "Published to the local task. It has not been delivered, and it stays on this computer." / ZH "已发布到本地工单。尚未交付，内容保留在此电脑上。"
- `ui.work_items_delivery_scope_plain`: EN "Confirm only the result and destination shown here. This records a local delivery on this computer; it is not a measurement, and nothing is sent anywhere. Do not open the destination in another program during delivery." / ZH "只确认此处显示的结果和目标版本。此操作只在此电脑上记录本地交付，并不进行测量，也不会把任何内容发送到其他地方。交付期间，请勿在其他程序中打开目标版本。"
  The original EN said "not a measurement"; the ZH now says the same ("并不进行测量"), not "does not mean the measurement passed".

`ui.work_items_delivery_recorded_plain` keeps "Delivery recorded in the local project" in both languages; no other reworded string lost its "not yet delivered" distinction. Commits `bab3b5c7` (wording) and `72256529` (hash only).
