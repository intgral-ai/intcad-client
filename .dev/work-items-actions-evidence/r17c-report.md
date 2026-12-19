# R17c — New Project failure guidance and folded technical details (#170)

Status: **DONE**

Checkout: `/home/hyjing/Code/intgral/intcad-client-wi-r17c`, branch `feat/work-items-r17c`,
based on clean `0ade012a833e78298f1f65d7f713c9fc0455d0e5`. Local commits only; no push,
merge, CI, GUI or subagents.

## Commits

| Commit | Purpose |
|---|---|
| `adc7c2754c9d041952dac71ffe23ef6e7eb2ab79` | Tests only: plain failure text, folded details, copy, EN/ZH, layout, retries. |
| `4db581e1d312ed499f8f897371270ff6baeec142` | Smallest fix: typed `PageError` in the baseline dialog, summary/next rendering, folded selectable details and Copy, write-uncertain readback, 1024×720 layout support. |

Working tree is clean at `4db581e`; `git status --short` is empty.

## Files

- `desktop/crates/ui-egui/src/new_project_baseline.rs`
  - `Baseline.error` / `confirm_error` are now `PageError` instead of `String`.
  - Preview failures map through `PageError::of_store_read` (never text parsing).
  - Confirmation failures keep `PageError::of_store`; the final `branch()`/`resolve("HEAD")`
    reads after `apply_init_with_identity` map to `PageError::incomplete(...)`, because the
    write may already have landed.
  - Visible text is `PageError::localized(zh)`; raw details are only drawn inside the folded
    control as a selectable read-only `TextEdit`, copied exactly by `ui.ctx().copy_text`.
  - A write-uncertain failure (`Incomplete`/`Interrupted`) offers a readback ("Try again")
    that only re-reads (`reload` / `WorkItems::open` / `branch` / `resolve`); it never writes
    again. When the baseline is found it moves to the existing applied state.
  - No new locale keys: reused `ui.work_items_technical_details`,
    `ui.work_items_technical_copy` and `ui.work_items_retry_read`.
- `desktop/apps/solidcraft/src/assistant_web/new_project_tests.rs`
  - Kept all existing tests; strengthened preview/confirm/missing-Git/layout tests.
  - The old source-diagnostics assertions now assert the folded details content and the
    clipboard payload.
  - AccessKit labels are used to assert the words a screen reader receives; scenario rects
    and handles assert layout and interaction (pointer and keyboard).
- No `SOURCES.tsv` change: neither changed file is indexed (`inventory-audit.py` reports
  `stale=0 verbatim_changed=0`). No locale overlay file changed.

## RED evidence (tests-only commit)

`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17-c-tests-red.log`
(line 1 is `adc7c27…`; the log shows `Compiling solidcraft-ui-egui` and `Compiling solidcraft`
from this checkout before the run):

```
cargo test --manifest-path desktop/Cargo.toml --locked --offline -p solidcraft --bin intcad new_project_
test result: FAILED. 27 passed; 7 failed
EXIT=101
```

The seven failures are behavioral, not compile errors: compiled tests ran against the
unmodified product and failed because the dialog showed raw text and had no
`dialog:details:*`, `dialog:copy:*`, next-step rect or `dialog:check_again` handle.
Affected: preview EN/ZH, failed init EN/ZH, identity-write retry, read-after-applied retry,
missing Git EN/ZH, 1024×720 layout, and the setup-banner failure's details control.

## What the dialog shows, before → after (asserted text)

All “after” strings below are asserted from the AccessKit labels / text-field values in the
headless dialog; raw diagnostics are asserted absent while the control is folded and equal to
the clipboard when copied.

### Preview failure (real nested-repository probe)

| Language | Before | After |
|---|---|---|
| EN | Raw only: `the project is inside another Git repository rooted at \`<path>\`` | `This project cannot be used for Work Items.` / `Check the project's version setup or settings, then try again.` |
| ZH | Same raw English technical text | `此项目无法用于工作项。` / `请检查项目的版本设置或配置，然后重试。` |

`Technical details (for reporting a problem)` is folded; opening it shows the selectable raw
text; `Copy` puts exactly that text on egui's clipboard. Create is disabled
(`dialog:ok:enabled == 0`) because there is no baseline plan.

### Confirmation failure — initialization blocked

| Language | Before | After |
|---|---|---|
| EN | Raw only: `the project lock at `` could not be used: … .git/intcad-work-items is not a directory` | `Another program is using this project. Nothing was lost.` / `Wait a moment, then try again.` |
| ZH | Same raw technical text | `另一个程序正在使用此项目。没有丢失任何内容。` / `请稍等片刻，然后重试。` |

Identity fields and the chosen folder stay; removing the blocker and confirming again writes
exactly one baseline commit.

### Confirmation failure — identity write

| Language | Before | After |
|---|---|---|
| EN | Raw only: `` `git config --local user.name Local Person` failed (255): error: could not lock config file .git/config: File exists `` | `This may have been only partly done.` / `Use Recover to check before trying again.` plus the `Try again` readback action |
| ZH | Same raw technical text | `此操作可能只完成了一部分。` / `请先使用“恢复”检查，再重试。` plus `重试` |

Name, email and folder stay; removing `config.lock` and confirming again saves the identity
once and closes the form; HEAD is unchanged.

### Confirmation failure — read after an applied init

| Language | Before | After |
|---|---|---|
| EN | Raw only: `the work tree has a detached HEAD; check out a branch before recording work` (old read mapping read as a project problem) | `This may have been only partly done.` / `Use Recover to check before trying again.` plus `Try again`; checking again shows `Version history is ready.` with branch and commit |
| ZH | Same raw technical text | `此操作可能只完成了一部分。` / `请先使用“恢复”检查，再重试。`；检查后显示 `版本历史已就绪。` |

The failure text never claims nothing changed. The readback finds the already-written one
baseline and does not create a duplicate.

### Missing Git

| Language | Before | After |
|---|---|---|
| EN | Install guidance plus raw `could not run \`git\`: …` as the error | `Something went wrong and this was not completed. Nothing was changed.` / dedicated `Git is not installed. Install Git, then reopen this step to create version history.`; raw probe only in details |
| ZH | Same raw technical text | `出了问题，此操作未完成。没有更改任何内容。` / `未安装 Git。请先安装 Git，再重新打开此步骤以创建版本历史。` |

### 1024×720 layout

EN and ZH: the failure summary, next step and `Technical details` control are inside the
1024×720 viewport, and `Create`/`Cancel` (and the identity fields) stay clickable. Opening
the details keeps all three controls clickable; the raw text is in its own bounded scroll
area.

## Checks and evidence

All logs are in `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/`; each starts
with the tested clean SHA and ends with `EXIT=<n>`.

| Log | Command | Result |
|---|---|---|
| `r17-c-tests-red.log` | `cargo test … -p solidcraft --bin intcad new_project_` at `adc7c27` | 27 passed, 7 failed, `EXIT=101` (behavioral RED) |
| `r17-c-tests-fix.log` | same at `4db581e` | 34 passed, `EXIT=0` |
| `r17-c-locale-web-order.log` | `-p solidcraft-ui-egui --test locale_ids --test web_text_order` | 7 + 13 passed, `EXIT=0` |
| `r17-c-wasm.log` | `cargo check … -p solidcraft-ui-egui --target wasm32-unknown-unknown` | Finished, `EXIT=0` |
| `r17-c-goal-identity.log` | `tickets_identity_save_keeps_an_open_delivery_comparison` | 1 passed, `EXIT=0` |
| `r17-c-inventory.log` | `inventory-audit.py "$PWD"` | `rows=1319 checked=1316 stale=0 verbatim_changed=0`, `EXIT=0` |
| `r17-c-attribution.log` | `python3 tests/test_product_attribution.py` (repo root) | 14 tests OK, `EXIT=0` |
| `r17-c-diff-check.log` | `git diff --check 0ade012..HEAD` / `git status --short` | clean, `EXIT=0` |

The fix log proves the checkout was compiled (`Compiling solidcraft-ui-egui` and
`Compiling solidcraft` lines carry `/home/hyjing/Code/intgral/intcad-client-wi-r17c/…`).
Clippy for `intcad-project` was not run because that crate was not changed.

## Real vs injected

- Real: Git repositories, baseline commits, a nested repository, a real missing `git` on an
  empty `PATH`, a real `.git/intcad-work-items` state path blocked by a file, a real
  `.git/config.lock` config failure, real reads and retries.
- Injected: only the read after an applied init. A temporary `git` wrapper on `PATH` fails
  `symbolic-ref --quiet --short HEAD` while a marker file exists; `git init`, the baseline
  commit and all reads used by the check-again path are real. The wrapper test is
  `#[cfg(unix)]`.
- Test environment: headless egui, AccessKit enabled plus screen-reader label mode so plain
  words and text-field values are read from the real accessibility tree; no screenshots.

## Gaps

- No Windows run in this environment. All tests are platform-neutral except the injected
  read-after-write test, which is Unix-gated; Windows still needs a run.
- No real window or screenshot: wording is asserted through AccessKit, layout through
  scenario rectangles at 1024×720. Visual theme/font review remains manual.
- The Chinese wording is the existing `situation.rs` wording, not a new translation; a later
  vocabulary sweep may need the asserted strings updated.
- No new locale entries were added, so no translator review is pending for this change.

## Handoff

Clean committed handoff at `4db581e1d312ed499f8f897371270ff6baeec142` with the tests-only
commit immediately before it. Nothing is pushed; no other checkout, worktree or locale file
was touched.

---

# Fix round 1

Status: **DONE**

## Commits

| Commit | Purpose |
|---|---|
| `206400c19b5b8b16ea6bf0d88a7f8459602435bf` | Tests only: each failure's next step names only a dialog control, check-again outcomes, page hand-off, keyboard-only use, long raw layout. |
| `c4cbd88aad8d836f11b19cd63d2dcc5d2714f122` | Fix: dialog-specific wording, three check-again outcomes, page success hand-off, no stale confirmation, scrolled long details, locale keys and inventory hash. |

Working tree is clean at `c4cbd88`.

## What changed against the review

- **P1 — Recover wording removed.** The shared `Situation` next-step sentence is no longer
  rendered by this dialog for confirmation failures. The readback action is now
  `Check again` / `检查` (`ui.work_items_baseline_check_again`), and every visible next line
  names only a control this dialog shows: Check again, the primary action, or Close. Tests
  assert the named label is present and its handle exists for every failure in EN and ZH, and
  assert no visible dialog text contains `Recover` or `恢复`.
- **P2 — page setup error cleared.** `check_again` sets `setup_success_pending` when it finds
  the written baseline (and also when the read succeeds and finds nothing written). `show`
  then calls the existing public `crate::tickets::work_items_setup_changed(app, None)` hand-off.
  Tests set a page failure, check again, and assert `page_state` no longer carries
  `workItemsSetupError`.
- **P2 — no stale plan is confirmable.** A failure after a possible write (`MayHaveWritten` or
  `AppliedUnread`) makes `ready()` false and `confirm()` refuses before touching the plan. The
  primary action stays visible but disabled. The read-after-applied-init path reloads before
  returning, so its plan is fresh. Tests press the disabled Create and verify no
  `ProjectUnusable`, no second init, and one commit.
- **P2 — the known write is named.** An applied write whose branch/commit read fails now shows
  `Version history was created, but it could not be confirmed.` /
  `版本历史已创建，但无法确认。`, with the readback next step, instead of the “partly done”
  summary. The folded details keep the original diagnostic.
- **P3 — preview failures name the exit.** Preview failures now say
  `Fix the cause, then choose Close and reopen this step to check again.` /
  `请解决问题，然后选择“关闭”并重新打开此步骤以重新检查。` The missing-Git install
  guidance now also names Close, and the dedicated guidance stays visible.
- **P3 — check-again always reports an outcome.** Found → applied state; not found → localized
  “No version history was created …” / “Your name and email were not saved …” with the fresh
  preview and Create/Save usable; still unreadable → `It still could not be checked. Check
  again after fixing the cause.` / `仍然无法检查。请解决问题后再次选择“检查”。` with
  Check again kept. Tests cover all three without writing.
- **Evidence gaps closed.** Tab-only test reaches Technical details, Copy and Check again and
  activates each with Enter; long raw fixture (≥2,000 chars, multi-line) at 1024×720 keeps
  Create/Cancel/details on screen and scrolls inside the bounded details area; page state after
  check-again is asserted. A platform-neutral fixture reconstructs the applied-unread dialog
  state over a real baseline and proves the readback and page clearing without the Unix
  wrapper. The Unix-only wrapper still covers the real final-read failure.

The old assertions that pinned “Use Recover to check before trying again.” were replaced on
purpose: they corrected a wrong expectation, not a weaker one.

## New EN/ZH strings (as asserted)

| Key / outcome | EN | ZH |
|---|---|---|
| Readback control | `Check again` | `检查` |
| Applied but unconfirmed | `Version history was created, but it could not be confirmed.` | `版本历史已创建，但无法确认。` |
| Applied → next | `Check again to confirm it. Nothing else will be written.` | `请选择“检查”以确认；不会写入其他内容。` |
| Write may have happened → next | `Check again to see what was written before trying again.` | `请选择“检查”查看已写入的内容，然后再重试。` |
| Still unreadable | `It still could not be checked. Check again after fixing the cause.` | `仍然无法检查。请解决问题后再次选择“检查”。` |
| Check found no baseline | `No version history was created. Review the current preview, then choose “{action}”.` | `尚未创建版本历史。请查看当前预览，然后选择“{action}”。` |
| Check found no identity | `Your name and email were not saved. Review the form, then choose “{action}”.` | `姓名和邮箱未保存。请检查表单，然后选择“{action}”。` |
| Check found nothing and no action | `Nothing was written. Close this window.` | `没有写入任何内容。请选择“关闭”。` |
| Preview failure → next | `Fix the cause, then choose Close and reopen this step to check again.` | `请解决问题，然后选择“关闭”并重新打开此步骤以重新检查。` |
| Before-write failure → next | `Fix the cause, then choose Close and reopen this step to try again.` | `请解决问题，然后选择“关闭”并重新打开此步骤以重试。` |
| Invalid identity → next | `Correct the name or email, then choose “{action}” again.` | `请修正姓名或邮箱，然后再次选择“{action}”。` |
| Missing Git guidance (updated) | `Git is not installed. Install Git, then choose Close and reopen this step to create version history.` | `未安装 Git。请先安装 Git，然后选择“关闭”并重新打开此步骤以创建版本历史。` |

`{action}` is the localized primary action rendered in the same dialog (`Create repository
and baseline`, `Save name and email`, or the localized equivalents).

## Checks

All logs are in `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/`; line 1 is the
tested clean SHA and the last line is the real `EXIT`.

| Log | Command | Result |
|---|---|---|
| `r17-c-fix1-tests-red.log` | `cargo test … new_project_ -- --test-threads=4` at `206400c` | 29 passed, 8 failed, `EXIT=101`; compile lines show this checkout |
| `r17-c-fix1-tests-fix.log` | same at `c4cbd88` | 38 passed, `EXIT=0` |
| `r17-c-fix1-locale-web-order.log` | `--test locale_ids --test web_text_order` | 7 + 13 passed, `EXIT=0` |
| `r17-c-fix1-wasm.log` | `cargo check … -p solidcraft-ui-egui --target wasm32-unknown-unknown` | Finished, `EXIT=0` |
| `r17-c-fix1-goal-identity.log` | `tickets_identity_save_keeps_an_open_delivery_comparison` | 1 passed, `EXIT=0` |
| `r17-c-fix1-inventory.log` | changed-file check + `inventory-audit.py` | `stale=0 verbatim_changed=0`, `EXIT=0` |
| `r17-c-fix1-attribution.log` | `python3 tests/test_product_attribution.py` | 14 tests OK, `EXIT=0` |
| `r17-c-fix1-diff-check.log` | `git diff --check 0ade012..HEAD`, `git status --short` | clean, `EXIT=0` |

`desktop/SOURCES.tsv` now records the updated working hash of
`assets/locales/pending/work-items-project.json` (rows=1319, stale=0).

## Real vs injected (round 1)

- Real: Git repositories, baseline commits, identity writes, a nested repository, a missing
  `git` on an empty PATH, a blocked private state path, a locked Git config, the platform-neutral
  applied-unread fixture over a real baseline.
- Injected: the final branch read after a real applied init, through the Unix `git` wrapper.
  The write and the check-again reads are real. The dialog state itself is also constructed
  platform-neutrally in the new fixture.

## Gaps after round 1

- No Windows run here. The real final-read-failure test remains Unix-gated, but its dialog
  logic, page clearing and stale-plan refusal now have a platform-neutral fixture.
- No real window or screenshot: wording is read from the AccessKit tree, layout from scenario
  rectangles at 1024×720. Theme/font review remains manual.
- The new EN/ZH wording is client-authored and not reviewed by native speakers; a later
  vocabulary sweep may refine it. `locale_ids`/`web_text_order` are green.

## Handoff

Clean committed handoff at `c4cbd88aad8d836f11b19cd63d2dcc5d2714f122`, with the tests-only
commit `206400c` immediately before it. Nothing is pushed; no other checkout, worktree or
out-of-fence file was touched.

---

# Fix round 2

Status: **DONE**

## Commits

| Commit | Purpose |
|---|---|
| `899d2ed7a6f721e9c9f8ea4cdced0a7b82aff020` | Tests only: one state-table test, updated exact copy, long-raw state, keyboard/outcome assertions. Touches **only** `new_project_tests.rs`. |
| `5da78a08693d75529df55f1623a44323983e7731` | Fix: next-step sentences are formatted from the current state's actual button labels; preview next hidden while a confirm error owns the step; unreachable copy removed; locale keys and `SOURCES.tsv` hash. |

Disclosure: the round-1 “tests-only” commit `206400c` did carry 22 pending locale
lines and a `SOURCES.tsv` hash. History was not rewritten. This round's tests-only commit
`899d2ed` is truly tests only (`git show --stat 899d2ed`: one file).

Working tree is clean at `5da78a0`.

## Structural change

- `show` passes the exact localized `ok` and `cancel` labels into the body.
- `draw_preview_failure` formats its next sentence with the actual cancel label, and renders
  **no** next sentence while `confirm_error.is_some()`: the confirmation failure owns the
  step. Missing-Git guidance is the single next sentence in its state.
- `draw_confirm_failure` formats check-again sentences with the actual `Check again` label,
  the invalid-identity sentence with the actual primary label, and before-write sentences
  with the actual cancel label. No sentence hardcodes a button label.
- The unreachable `nothing_written_close` copy was removed; when the primary label is empty
  the check-result note is not rendered (defensive branch, no dead string).
- The long-raw fixture now uses the real `AppliedUnread` state and asserts its next sentence
  and Check again button.
- One table-driven test (`new_project_failure_state_table_names_only_controls_the_dialog_shows`)
  walks 11 states in EN and ZH through the real dialog, asserts exactly one failure next-step
  rect, every quoted control label exists as a button, enabled state matches the sentence,
  the invalid-identity row corrects the fields and then presses the named primary, no
  Recover/恢复, and no raw Git diagnostics (command names, `.git/` paths, stderr) outside
  folded details. The dedicated Git-install guidance and the identity form's existing wording
  legitimately name Git; the test checks technical markers, not the product word “Git”.

## Dialog state table

> Superseded by the corrected table in **Fix round 3** below; this round-2 table is kept as history.

“Primary” is `Create repository and baseline` (or `Save name and email` in the identity-only
form). “Cancel” is `Not now` when the footer has an action, `Close` when it does not.
“Check” is `Check again`.

| # | State | Visible summary | Next step EN | Next step ZH | Buttons (label, enabled → action) |
|---|---|---|---|---|---|
| 1 | Preview failed; no confirm; no check | typed `ProjectUnusable` summary | Fix the cause, then choose “Close” and reopen this step to check again. | 请解决问题，然后选择“关闭”并重新打开此步骤以重新检查。 | Close, enabled → closes; no write. |
| 2 | Git missing; no confirm; no check | typed `GitMissing` summary | Git is not installed. Install Git, then choose “Close” and reopen this step to create version history. | 未安装 Git。请先安装 Git，然后选择“关闭”并重新打开此步骤以创建版本历史。 | Close, enabled → closes; no write. |
| 3 | Preview ok; before-write refusal (branch/other); no check | typed refusal summary | Fix the cause, then choose “Not now” and reopen this step to try again. | 请解决问题，然后选择“暂不创建”并重新打开此步骤以重试。 | Primary, disabled → nothing; Cancel, enabled → closes; no write. |
| 4 | Preview ok; invalid identity; no check | typed `InvalidInput` summary | Correct the name or email, then choose “Create repository and baseline” again. | 请修正姓名或邮箱，然后再次选择“创建仓库和基线”。 | Primary, disabled until corrected, then enabled → applies the preview; Cancel, enabled → closes. |
| 5 | Preview ok; may-have-written; not checked | typed summary (e.g. `Incomplete`) | Choose “Check again” to see what was written before trying again. | 请选择“检查”查看已写入的内容，然后再重试。 | Check, enabled → read-only re-read; Primary, disabled → nothing; Cancel, enabled → closes. |
| 6 | Preview ok; applied-unread; not checked | Version history was created, but it could not be confirmed. | Choose “Check again” to confirm it. Nothing else will be written. | 请选择“检查”以确认；不会写入其他内容。 | Check, enabled → read-only re-read; Primary, disabled; Cancel, enabled → closes. |
| 7 | Check found | Version history is ready. | — | — | Close, enabled → closes; the project has one baseline. |
| 8 | Check found no baseline | — (fresh preview) | No version history was created. Review the current preview, then choose “Create repository and baseline”. | 尚未创建版本历史。请查看当前预览，然后选择“创建仓库和基线”。 | Primary, enabled → applies the fresh preview; Cancel, enabled → closes. |
| 9 | Check found no identity | — (identity form) | Your name and email were not saved. Review the form, then choose “Save name and email”. | 姓名和邮箱未保存。请检查表单，然后选择“保存姓名和邮箱”。 | Primary (`Save name and email`), enabled → writes the repository-local identity; Cancel, enabled → closes. |
| 10 | Still unreadable after may-have-written | typed `Incomplete` + preview `ProjectUnusable` | It still could not be checked. Choose “Check again” after fixing the cause. | 仍然无法检查。请解决问题后再次选择“检查”。 | Check, enabled → read-only retry; Primary, disabled; Cancel, enabled → closes. No preview next step. |
| 11 | Still unreadable after applied-unread | applied-unread + preview `ProjectUnusable` | It still could not be checked. Choose “Check again” after fixing the cause. | 仍然无法检查。请解决问题后再次选择“检查”。 | Check, enabled → read-only retry; Primary, disabled; Cancel, enabled → closes. No preview next step. |

Preview state notes (`Open a branch before committing…`, `This project has no Git
repository yet…`) can accompany rows 3–6; they describe the disabled primary and are not a
second failure next step. The table test counts exactly one of the four failure next-step
rects (`baseline_error_next`, `baseline_install`, `baseline_confirm_error_next`,
`baseline_check_result`).

### Unreachable combinations (and what prevents them)

| Combination | Why it cannot reach the dialog |
|---|---|
| Fresh preview failed or Git missing + any confirm error | `plan` is `None`, so `ready()` is false and `show` never calls `confirm()` (`new_project_baseline.rs:183`, `:205`, `:428`). The only way both can be visible is the failed check in rows 10–11, where the confirm error already existed. |
| Before-write refusal or invalid identity + a check outcome | `Check again` is only drawn for `MayHaveWritten`/`AppliedUnread` (`new_project_baseline.rs:624`); `BeforeWrite` has no way to run `check_again`. |
| `NotFound*` with an empty primary label | A check clears `confirm_state`; the fresh plan then has work or identity, so `show` computes a non-empty primary. The empty-label branch renders no note (`:666`); the old `nothing_written_close` string was removed as dead copy. |
| Git missing + an applied write | There is no plan to confirm without Git; `plan_init` returns `GitMissing` before any write. |
| A check outcome without a prior confirm failure | `check_outcome` starts at `NotRun`; only `check_again` sets it (`:316`), and its button exists only for `MayHaveWritten`/`AppliedUnread`. |
| May-have-written/applied-unread + check found | Collapses to row 7 (the failure is cleared and the applied state is shown). |
| Applied-unread + check found no baseline | Only if the baseline is removed externally between write and check; the UI is row 8 (fresh preview + NotFound note). |
| May-have-written + check found no identity | Only when no plan work remains and identity is missing; the UI is row 9 (identity form + NotFound note). |

## Checks

Logs are `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17-c-fix2-*.log`;
line 1 is the tested clean SHA, the last line is the real `EXIT`.

| Log | Command | Result |
|---|---|---|
| `r17-c-fix2-tests-red.log` | `cargo test … new_project_ -- --test-threads=4` at `899d2ed` | 30 passed, 9 failed, `EXIT=101`; compile lines show this checkout |
| `r17-c-fix2-tests-fix.log` | same at `5da78a0` | 39 passed, `EXIT=0` |
| `r17-c-fix2-locale-web-order.log` | `--test locale_ids --test web_text_order` | 7 + 13 passed, `EXIT=0` |
| `r17-c-fix2-wasm.log` | wasm32 check for `solidcraft-ui-egui` | Finished, `EXIT=0` |
| `r17-c-fix2-goal-identity.log` | identity/compare goal test | 1 passed, `EXIT=0` |
| `r17-c-fix2-inventory.log` | changed files + `inventory-audit.py` | `stale=0 verbatim_changed=0`, `EXIT=0` |
| `r17-c-fix2-attribution.log` | `tests/test_product_attribution.py` | 14 tests OK, `EXIT=0` |
| `r17-c-fix2-diff-check.log` | `git diff --check 0ade012..HEAD`, status | clean, `EXIT=0` |

`SOURCES.tsv` records working hash `07c303c3…` for `work-items-project.json`.

## Gaps after round 2

- No Windows run. The real final-read failure remains Unix-gated; the state table covers every
  dialog outcome platform-neutrally with the same fields the product produces.
- No real window/screenshot: wording from AccessKit, layout from scenario rectangles.
- New EN/ZH wording is client-authored; `locale_ids` and `web_text_order` are green.

## Handoff

Clean committed handoff at `5da78a08693d75529df55f1623a44323983e7731`, with the truly
tests-only commit `899d2ed` immediately before it. Nothing pushed; no other checkout,
worktree or out-of-fence file was touched.

---

# Fix round 3

Status: **DONE**

## Commits

| Commit | Purpose |
|---|---|
| `5c9139386c744645be1f5c00849e970406e98bd0` | Tests only (one file): real detached/invalid-identity rows, real Git-missing state, identity-found, unsettled-then-unreadable, Git-missing check, long real failure, hover-text checks. |
| `80b564b7149ba2f957ebe86e945ab9557826cd27` | Fix: removed unreachable before-write confirmation copy/branch, added plain pre-confirm branch/identity steps with re-read, real Git-missing summary, still-unreadable Git wording, identity-found hand-off, locale keys and hash. |

Working tree is clean at `80b564b`.

The round-2 table above is superseded by the table below. The tests-only commit is
`git show --stat 5c91393`: `new_project_tests.rs` only.

## Corrected dialog state table

Every row below is produced by driving the real dialog: `Baseline::new` / `reload`, field
values, real buttons, and failures injected only at the file/Git boundary. No row constructs
`PageError`/`ConfirmState` values by hand or calls `confirm()` directly.

| # | State and how the test reaches it | Visible summary | Next step EN | Next step ZH | Buttons (strategy) |
|---|---|---|---|---|---|
| 1 | Preview failed: `new_project_preview_failure_is_plain_in_english_and_chinese` creates a project inside a real parent repository, then `Baseline::new`. | typed `ProjectUnusable` | Fix the cause, then choose “Close” and reopen this step to check again. | 请解决问题，然后选择“关闭”并重新打开此步骤以重新检查。 | Close → closes; no write. |
| 2 | Git missing: `new_project_missing_git_child` runs with no `git` on PATH and opens the real dialog. | `Git is not installed or is unavailable.` (the dialog’s own known-cause summary; `of_store_read` still classifies the store error) | Git is not installed. Install Git, then choose “Close” and reopen this step to create version history. | 未安装 Git。请先安装 Git，然后选择“关闭”并重新打开此步骤以创建版本历史。 | Close → closes; no write. |
| 3 | Detached checkout: `new_project_detached_checkout_shows_a_plain_branch_step_and_rereads` creates prior history, detaches HEAD, then opens the dialog. | — | Open a branch in the project, then choose “Check again” to re-read it. | 请在项目中打开一个分支，然后选择“检查”重新读取。 | Check again (`dialog:refresh_preview`) → read-only `reload`; primary disabled; Not now → closes. After a real `git checkout -b`, the re-read enables Create, which applies on top of history (2 commits). |
| 4 | Invalid name/email: the empty-global child in `new_project_identity_write_failure_child` opens a fresh project’s real form and sets `Bad\nName`. | — | Correct the “Name” and “Email” fields, then choose “Create repository and baseline”. | 请修正“姓名”和“邮箱”字段，然后选择“创建仓库和基线”。 | The named fields exist; primary disabled until corrected, then enabled and applies; Not now → closes. |
| 5 | May-have-written, full apply: `new_project_failed_init_is_plain_and_retries` blocks the real `.git/intcad-work-items` path and presses Create. | typed `Incomplete`/lock summary | Choose “Check again” to see what was written before trying again. | 请选择“检查”查看已写入的内容，然后再重试。 | Check again → read-only; primary disabled; Not now → closes. |
| 6 | May-have-written, identity-only: the same identity child blocks real `.git/config.lock` and presses Save. | typed `Incomplete` | Choose “Check again” to see what was written before trying again. | 请选择“检查”查看已写入的内容，然后再重试。 | Save (the identity form’s primary), disabled; Check again; Not now. |
| 7 | Applied-unread: `new_project_read_after_applied_init_child` uses a real Unix `git` wrapper that fails only the post-write `symbolic-ref --short` read. | Version history was created, but it could not be confirmed. | Choose “Check again” to confirm it. Nothing else will be written. | 请选择“检查”以确认；不会写入其他内容。 | Check again; primary disabled; Not now. |
| 8a | Initial write-uncertain + immediate re-read failure (MayHaveWritten): `new_project_write_uncertain_unreadable_child`, mode `init`, makes real `git init` fail and then makes the reload’s real `rev-parse --show-toplevel` fail. | typed `Incomplete` + preview `ProjectUnusable` | Choose “Check again” to see what was written before trying again. | 请选择“检查”查看已写入的内容，然后再重试。 | One confirm next step (no preview next); Check again; primary disabled; Not now. |
| 8b | Initial write-uncertain + immediate re-read failure (AppliedUnread): same child, mode `branch`, fails the post-write branch read and then the reload. | applied-unread + preview `ProjectUnusable` | Choose “Check again” to confirm it. Nothing else will be written. | 请选择“检查”以确认；不会写入其他内容。 | One confirm next step; Check again; primary disabled; Not now. |
| 9 | Check found baseline: `new_project_read_after_applied_init_child` removes the wrapper marker, then Check again. | Version history is ready. | — | — | Close; one baseline; page setup error cleared. |
| 10 | Check found identity: `new_project_identity_check_found_child` uses a real wrapper that writes both local config values and then reports the write as failed; Check again. | Git name and email saved. | — | — | Close; the page setup error is cleared and the same identity hand-off as a direct save runs (`work_items_identity_saved`, save/reconcile). |
| 11 | Check found no baseline: the failed-init test removes the blocker, then Check again. | — (fresh preview) | No version history was created. Review the current preview, then choose “Create repository and baseline”. | 尚未创建版本历史。请查看当前预览，然后选择“创建仓库和基线”。 | Create enabled → applies the fresh preview; Not now; page setup error cleared; checking wrote no files. |
| 12 | Check found no identity: the identity child removes `config.lock`, then Check again. | — (identity form) | Your name and email were not saved. Review the form, then choose “Save name and email”. | 姓名和邮箱未保存。请检查表单，然后选择“保存姓名和邮箱”。 | Save enabled → writes the repository-local identity; Not now; checking wrote nothing. |
| 13 | Still unreadable after MayHaveWritten: `new_project_check_again_reports_still_unreadable...` renames the real project away, then Check again. | typed `Incomplete` + preview `ProjectUnusable` | It still could not be checked. Choose “Check again” after fixing the cause. | 仍然无法检查。请解决问题后再次选择“检查”。 | Check again; primary disabled; Not now; page failure retained. Restoring the folder and checking again reaches row 11. |
| 14 | Still unreadable after AppliedUnread: the read-after child presses Check again before removing the wrapper marker. | applied-unread + preview (if any) | It still could not be checked. Choose “Check again” after fixing the cause. | 仍然无法检查。请解决问题后再次选择“检查”。 | Check again; primary disabled; Not now; page failure retained. Removing the marker then reaches row 9. |
| 15 | Still unreadable with Git missing: `new_project_check_again_git_missing_child` removes the only `git` executable from PATH between the failure and Check again. | `Git is not installed or is unavailable.` | It still could not be checked because Git is not installed. Install Git, then choose “Check again”. | 仍然无法检查，因为未安装 Git。请先安装 Git，然后选择“检查”。 | Check again; primary disabled; Not now; the install guidance is suppressed so the confirm failure owns the single next step. Restoring Git reaches row 11. |
| 16 | Applied after a fresh check: failed-init, identity, and detached rows press the enabled primary after their check/re-read. | Version history is ready. (or Git name and email saved.) | — | — | Close; the applied result stays. |

### Removed unreachable states and their guards

| Removed state/copy | Guarding code |
|---|---|
| Confirmation refused before a write (branch required, invalid identity, already done, person-only, project unavailable) as a *confirmation failure* | `show` calls `confirm()` only when `ready()` (`new_project_baseline.rs:428`); `ready()` is false for branch-required and invalid identity (`:183-199`), already-done has no work, and person-only/project-unavailable paths are unreachable from a ready plan. `ConfirmState::BeforeWrite` and `before_write_next`/`invalid_identity_next` were deleted. The reachable pre-confirm states are rows 3–4. |
| A fresh preview failure or Git-missing preview plus a confirmation error | No plan: `ready()` false and `confirm()` is never called (`:183`, `:205`, `:428`). The only place both summaries appear is the failed re-read in rows 8a/8b, which starts from a real confirmation failure. |
| A check outcome without a write-uncertain confirmation | `check_outcome` starts at `NotRun` and only `check_again` sets it (`:316`); the Check again button is drawn only for `MayHaveWritten`/`AppliedUnread` (`:660`). |
| NotFound with an empty primary label | A successful NotFound check clears `confirm_state`; the plan then has work or identity, so `show` computes a non-empty primary. The note branch renders nothing when empty (`:666`); the old `nothing_written_close` string is gone. |
| Identity-found without `identity_mode` | The real identity form is opened with `open_identity` (`identity_mode = true`); row 10 exercises it. |

## Hover text

The headless harness has no separate tooltip geometry for the kit’s `backing_on_hover_text`
(the disclosure does not publish `kit:tooltip`), and the AccessKit tree does not emit a
distinct tooltip node in this environment. The test `new_project_collapsed_failure_tooltips_
do_not_expose_raw_text` therefore hovers the Technical details control and the footer buttons
and asserts that no raw wording (“could not be used”, “Recover”) appears and that the only
technical-details wording is the localized control label. Widgets with hover text in the code:

- Technical details disclosure: the localized `Technical details (for reporting a problem)`
  label only.
- Kit text labels (intro, summaries, plan notes) and the next-step label: egui’s own
  elision tooltip, which repeats that label’s plain visible text; no raw details.
- Primary, cancel, Check again and Copy buttons: no hover text.
- The read-only details field: no hover text; raw diagnostics are visible only after the
  folded control is opened.

## Checks

Logs: `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17-c-fix3-*.log`
(clean SHA first, command, output, `EXIT=<n>` last).

| Log | Command | Result |
|---|---|---|
| `r17-c-fix3-tests-red.log` | `cargo test … new_project_ -- --test-threads=4` at `5c91393` | 41 passed, 4 failed, `EXIT=101`; compile lines show this checkout |
| `r17-c-fix3-tests-fix.log` | same at `80b564b` | 45 passed, `EXIT=0` |
| `r17-c-fix3-locale-web-order.log` | `--test locale_ids --test web_text_order` | 7 + 13 passed, `EXIT=0` |
| `r17-c-fix3-wasm.log` | wasm32 check for `solidcraft-ui-egui` | Finished, `EXIT=0` |
| `r17-c-fix3-goal-identity.log` | identity/compare goal test | 1 passed, `EXIT=0` |
| `r17-c-fix3-inventory.log` | changed files + audit | `stale=0 verbatim_changed=0`, `EXIT=0` |
| `r17-c-fix3-attribution.log` | `tests/test_product_attribution.py` | 14 tests OK, `EXIT=0` |
| `r17-c-fix3-diff-check.log` | `git diff --check 0ade012..HEAD`, status | clean, `EXIT=0` |

`SOURCES.tsv` now records working hash `59d47e32…` for `work-items-project.json`.

## Gaps after round 3

- No Windows run. The real final-read and identity-found failures remain Unix-gated; the
  platform-neutral rows cover the dialog logic and the real file-boundary failures.
- No real window/screenshot: wording from AccessKit, layout from scenario rectangles.
- The headless harness does not emit a separate tooltip node; the test asserts the absence of
  raw hover wording and the report lists every widget that has hover text.
- New EN/ZH wording is client-authored; `locale_ids` and `web_text_order` are green.

## Handoff

Clean committed handoff at `80b564b7149ba2f957ebe86e945ab9557826cd27`, with the tests-only
commit `5c91393` immediately before it. Nothing pushed; no other checkout, worktree or
out-of-fence file was touched.

---

# Fix round 4

## Owner and priority

`dialog_step` in `desktop/crates/ui-egui/src/new_project_baseline.rs` chooses one summary,
one instruction and its controls from the same state snapshot used to draw the dialog.
Priority: unresolved write → missing Git → plan/branch → fields. The result has one slot for
an in-body action. Its displayed label and its instruction argument are the same, and its
action distinguishes write verification from preview refresh. The footer's enabled state is
also from the snapshot. Field validation names the fields only. A fresh read that found nothing
can name the primary only while it is enabled. If the fields or branch still prevent action,
the outcome remains a summary and the corresponding prerequisite owns the instruction.

An unresolved write keeps its original action kind across reloads: reopening the plan cannot
turn a failed identity save into a baseline check. An initial typed missing-Git refusal from
plan revalidation is before any write and uses the same installation path as missing Git on
open. Git going missing during a write verification keeps the write outcome as the summary.
There is one disclosure for the confirmation and reread diagnostics; their original text
remains copyable. Branch refs, hashes, file modes, status codes and internal paths in the
preview or result also stay in Technical details. The visible preview still lists the affected
files and the kinds of files excluded.

## State table

The buttons below are in addition to the normal window close affordance. “Create” means
**Create repository and baseline / 创建仓库和基线**; “Save” means
**Save name and email / 保存姓名和邮箱**. “Check” is **Check again / 检查**.
“Later” means **Not now / 暂不创建** (closes); “Close” means **Close / 关闭** (closes).
The confirmation summaries below are **Partly done** = “This may have been only partly
done.” / “此操作可能只完成了一部分。”; **Created, unread** = “Version history was created, but
it could not be confirmed.” / “版本历史已创建，但无法确认。” The lock row uses the
typed **Busy** summary (“Another program is using this project. Nothing was lost.” /
“另一个程序正在使用此项目。没有丢失任何内容。”).

| State and how reached through the dialog | Summary | Next step (EN) | Next step (ZH) | Buttons and actions |
|---|---|---|---|---|
| Preview refuses: real parent repository, then open | This project cannot be used for Work Items. / 此项目无法用于工作项。 | Fix the cause, then choose “Close” and reopen this step to check again. | 请解决问题，然后选择“关闭”并重新打开此步骤以重新检查。 | Close; folded preview details |
| Git missing at open: isolated child with empty PATH | Git is not installed or is unavailable. / 未安装 Git 或 Git 不可用。 | Install Git, then choose “Close” and reopen this step. | 请先安装 Git，然后选择“关闭”并重新打开此步骤。 | Close; folded preview details |
| Git gone between a ready preview and Create or Save (both identity entry points): remove sole Git launcher, then press primary | Same as missing at open; no second summary | Install Git, then choose “Close” and reopen this step. | 请先安装 Git，然后选择“关闭”并重新打开此步骤。 | Close; folded preview details; no repository or identity written |
| Detached at open, with valid or invalid identity fields: prior version and pending project files, then detach | — | Open a branch in the project, then choose “Check again” to re-read it. | 请在项目中打开一个分支，然后选择“检查”重新读取。 | Check → refresh preview only; disabled Create; Later; folded plan details |
| Invalid pair with fresh normal preview or either identity-only entry point: clear a name or leave it empty with an email entered | — | Correct the “Name” and “Email” fields. | 请修正“姓名”和“邮箱”字段。 | Create or Save disabled; editable fields; Later. Correcting the pair makes the primary usable. |
| Explicit identity form opened without a repository: new project then open the same native identity form | This project does not have a place to save your name and email yet. / 此项目还没有保存姓名和邮箱的位置。 | Choose “Close”, then set up version history for this project. | 请选择“关闭”，然后为此项目设置版本历史。 | Close only; no Save |
| Detached *after* ready preview: detach externally then press Create; the apply revalidation refuses the changed plan, reload finds detached pending work | Typed project-unusable refusal | Choose “Check again” to see what was written before trying again. | 请选择“检查”查看已写入的内容，然后再重试。 | Check → verify outcome (no preview-refresh button); disabled Create; Later |
| Check with detached pending files still present | The project files were not saved to version history. / 项目文件未保存到版本历史。 | Open a branch in the project, then choose “Check again” to re-read it. | 请在项目中打开一个分支，然后选择“检查”重新读取。 | Check → refresh preview; disabled Create; Later. After opening a branch, refresh enables Create. |
| Apply may have written: real state-directory blocker; or identity config lock from either entry point, with valid or subsequently edited invalid fields | Busy for the state-directory blocker; Partly done for the identity lock | Choose “Check again” to see what was written before trying again. | 请选择“检查”查看已写入的内容，然后再重试。 | Check → verify outcome only; disabled original Create/Save; Later; folded confirmation details |
| Apply may have written + immediate reread fails: fail real `git init` and subsequent project probe | Partly done; the second error is folded | Choose “Check again” to see what was written before trying again. | 请选择“检查”查看已写入的内容，然后再重试。 | Check → verify outcome only; disabled Create; Later |
| Apply succeeded, final read failed: fail post-write branch read, with or without immediate reread also failing | Created, unread; any extra error is folded | Choose “Check again” to confirm it. Nothing else will be written. | 请选择“检查”以确认；不会写入其他内容。 | Check → verify outcome only; disabled Create; Later |
| Still unreadable: move the project away after a blocked write or keep a real final-read/reload failure active | Original typed failure or Created, unread | It still could not be checked. Choose “Check again” after fixing the cause. | 仍然无法检查。请解决问题后再次选择“检查”。 | Check → verify outcome only; disabled primary; Later |
| Still unreadable, Git absent: drop sole launcher after uncertain write and press Check | Original typed failure; no separate Git summary | It still could not be checked because Git is not installed. Install Git, then choose “Check again”. | 仍然无法检查，因为未安装 Git。请先安装 Git，然后选择“检查”。 | Check → verify outcome only; disabled original primary; Later |
| Check finds no baseline: unblock the state path, restore the moved project or restore Git, then Check | Included in next step | No version history was created. Review the current preview, then choose “Create repository and baseline”. | 尚未创建版本历史。请查看当前预览，然后选择“创建仓库和基线”。 | Create → apply fresh preview; Later; folded plan details |
| Check finds project files still pending: detach after the preview, press Create, restore the branch before Check | Included in next step | The project files were not saved to version history. Review the current preview, then choose “Create repository and baseline”. | 项目文件未保存到版本历史。请查看当前预览，然后选择“创建仓库和基线”。 | Create → apply fresh preview to existing history; Later; folded plan details |
| Check finds no identity, valid fields: remove config lock, then Check | Included in next step | Your name and email were not saved. Review the form, then choose “Save name and email”. | 姓名和邮箱未保存。请检查表单，然后选择“保存姓名和邮箱”。 | Save → write local identity and close; Later |
| Check finds no identity, invalid fields: edit name after failed Save, then remove lock and Check | Your name and email were not saved. / 姓名和邮箱未保存。 | Correct the “Name” and “Email” fields. | 请修正“姓名”和“邮箱”字段。 | Disabled Save; fields editable; Later. Correcting the pair leads to the preceding row. |
| Check finds baseline, or Create works after a fresh preview/retry | Version history is ready. / 版本历史已就绪。 | Choose “Close”. | 请选择“关闭”。 | Close; folded result details; no duplicate baseline |
| Check finds identity from both entry points: Git writes local values, reports failure, then Check verifies | Name and email saved. / 姓名和邮箱已保存。 | Choose “Close”. | 请选择“关闭”。 | Close; same page hand-off as a direct Save |

## Combinations and guards

- **Fresh preview error × any subsequent confirmation:** no plan on error (`reload`:131);
  `ready`:197 gates `show`:573 and prevents any write. A read error can instead accompany
  a real write attempt during its immediate reload or a later verification. The earlier
  step and the second summary do not render in either case (`dialog_step`:468–490).
- **Detached × invalid fields:** both can be true before any write; the branch step owns the
  instruction. Detaching before Create's store-side revalidation cannot lead to a successful
  write from that preview (`WorkItems::apply_init_with_identity` compares the current plan
  before writing). An edit during an unresolved write cannot run Create or Save because both
  `ready`:197–205 and the direct `confirm` guard at 223–227 refuse unresolved state.
- **Git absent × plan/branch/fields:** the failed Git probe clears the plan and identity
  requirement in `reload`:131–151 (or in `git_missing_before_write`:155–162). Preserved in-memory field values
  do not introduce another instruction. After a write may have happened, the typed
  confirmation summary and a single install-and-check instruction replace the ordinary
  install-and-close instruction.
- **Identity-only × branch-only block:** the explicit identity form suppresses `branch_required`;
  implicit identity-only has no work in its plan. Both can save identity without touching HEAD.
  An initial invalid pair in either entry point is a real form state, not a confirmation
  refusal. A failed full apply/identity attempt remembers the requested operation instead of
  recomputing it from the changed plan.
- **Check with no previous attempt:** write verification is selected only with an unresolved
  confirmation; branch refresh does not set a check result. **AppliedUnread × identity save:**
  `confirm`:242–273 returns from the identity path without branch/commit readback; identity failures
  can be write-uncertain, but cannot enter `AppliedUnread`.
- **No-write result × disabled primary:** validation, the branch prerequisite or missing
  history wins (`dialog_step`:497–530). A read-only branch refresh resets the old check result before obtaining a new
  preview. No instruction naming a disabled or absent primary is emitted.

Each guidance row uses `assert_dialog_step` for the one sentence, enabled names, duplicate
labels, collapsed raw text and hover checks, followed by the named action. Validation
instructions name fields only; the tests edit the real fields and verify the newly enabled
primary separately. The native window's own Close and the footer Close are equivalent actions.
The keyboard and clipboard tests still exercise expansion, exact copy, and check without a
pointer. The headless harness does not expose a separate kit tooltip node; tests inspect
the AccessKit output after hovering the laid-out controls. No GUI or Windows run.

The Unix-only rows use a shell Git wrapper to let a specific write land and force its next
branch/identity probe to fail, fail the immediate reread without disturbing the prior preview,
or remove and restore the sole launcher of a real Git executable. The long 1024×720 fixture is
platform-neutral: a real local config is made to return a multiline
diagnostic of over 2,000 characters, with a bounded inner scroll area. The direct stale
`confirm()` guard is likewise platform-neutral and starts from a failure reached with a real
button, then verifies that lifting the blocker cannot permit a second write without checking.

## Findings, commits and verification

| Finding | Disposition |
|---|---|
| P2 competing branch refresh and check, or invalid-identity note during unresolved write | Replaced independent rendering paths with one selection and one in-body action. Tests detach between preview and Create and edit the name while Save's outcome is unresolved; they check the actual read action and unchanged Git state. |
| P3 Git disappears after preview | Typed pre-write refusal uses the install step and Close. Separate coverage keeps Check when a previous write is still unresolved. |
| P3 identity found without explicit `identity_mode`; identity-only validation | Preserve the original attempt kind and exercise found, not found and invalid identity through both entry points. |
| P3 uniform assertions, stale guard, long layout and raw/hover regressions | Shared invariant helper checks the reachable guidance rows; both guard states are checked without a platform gate; long real local-config failure replaces the Unix path fixture. |

| Commit | Scope |
|---|---|
| `e44d864` | Tests only on product `80b564b`, one test file |
| `46905d9` | Single guidance owner, retry state and locales, plus matching expectations |
| `6354905` | Verify named actions, add field-input and overlapping-state coverage, correct retry setup |
| `f238314` | Additional missing-Git-before-Save and existing-history retry coverage |

Evidence logs have prefix `r17-c-fix4-` in this directory:

| Log | Result |
|---|---|
| `tests-red.log` | Tests-only commit against unchanged product; **35 passed / 11 failed** (`EXIT=101`). Actual RED includes duplicate next steps after an invalid edit, a second summary when Git disappeared, and visible `.git` paths and refs. The first detached fixture stopped on raw preview text before reaching its second phase. The direct stale guard was coverage for an existing behavior. |
| `tests-fix.log` | First implementation run: **44 passed / 2 failed**. Both fixtures extended to press Create after a read-only check but had left the state-path blocker in place. The follow-up removes it before the write, leaving the read-only assertions intact. |
| `host.log` | **46 passed** at `6354905`, compiling both app and UI from this checkout. |
| `host-final.log` | **46 passed**, zero failures, at `f238314`, compiling both app and UI from this checkout. |
| `locale-web-order.log` | **7 locale ID + 13 web text order tests passed** at `6354905`; product sources are identical at `f238314`. |
| `wasm.log` | Wasm target check passed at `6354905` with unrelated unused/dead-code warnings; product sources are identical at `f238314`. |
| `inventory-final.log`, `attribution-final.log`, `diff-check-final.log` | Inventory `stale=0 verbatim_changed=0`; 14 attribution tests; full diff check from `0ade012`. |

Handoff: clean `feat/work-items-r17c` at `f238314bed0c5a8404b129384f4f333e7b43f409`.
All changes are local commits. The verification was headless on Linux, with no Windows run
and no separate native tooltip capture.
