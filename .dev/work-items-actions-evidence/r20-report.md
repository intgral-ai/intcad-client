# R20 — refuse old Git before setting up version history

Issue #163 (dialog), pre-merge for PR #145. Base `834ea8ef7d78781940393a093aa690a7ddeb54a1`.

## Project and command boundary

- `desktop/crates/project/src/work_items/git.rs:23,97–110`: `GitError::TooOld` carries the numeric
  `found` and `required` versions. `require_version` checks `WORK_ITEMS_GIT` (2.26.0).
  `Git::open` and `Git::open_bounded` check before any repository probe (`:415–422,456–463`).
- `desktop/crates/project/src/work_items/store.rs:44,90–103,291–301`: `StoreError::GitTooOld`
  preserves those two versions. `plan_init` delegates to `plan_init_with_paths`, which probes
  the version before its first repository command, for both new and existing history.
- `store.rs:455–486`: `apply_init` delegates to `apply_init_with_identity`. Apply revalidates
  through the preview path and checks the installed version again at the write boundary,
  before `git init` or acquiring the writer lock. Opening the repository within this same
  operation uses the checked version, so it cannot first reject the version after creating
  `.git`. `set_local_identity` checks via `Git::open` before its lock and before either
  config write (`store.rs:445–449`). `identity_available` propagates old Git by type before
  falling back to the no-repository identity probe (`store.rs:410–420`).
- `desktop/crates/project/src/work_items/situation.rs:115–118,173–176,1000–1020,1074–1112,1150–1162`:
  the store read/write and Git read/write mappings recognize `git_too_old`. Tickets'
  public summary is “The installed Git is too old.” / “已安装的 Git 版本过旧。”, and the next
  step is “Install a newer version of Git, then restart IntCAD.” / “请安装较新版本的 Git，然后重启 IntCAD。”
  The original versions and diagnostic stay in details; the page offers no Recover action
  for this refusal. The web host type reserves `git_too_old` for the Rust-generated notice;
  its TypeScript-only change does not change the page bundle.

| Production caller | Old Git effect on disk |
|---|---|
| Native New Project/Tickets setup open or branch reread → `plan_init` (`new_project_baseline.rs:146`) | Read-only version refusal; no initialized `.git` and no change to an existing repository. |
| Native New Project confirm → `apply_init_with_identity` (`new_project_baseline.rs:314`) | No repository, state lock, identity or baseline writes, including if the reviewed preview was made with a usable Git. Project/design files created before the dialog stay. |
| Native identity-only Save → `identity_available` / `set_local_identity` (`new_project_baseline.rs:261–276`) | Neither local setting is written and the existing baseline is untouched. |
| `work_item.init_preview` → `plan_init_with_paths` (`command/work_items.rs:265–266`) | Refused before returning a reviewed plan; no writes. |
| `work_item.init` → `plan_init_with_paths` and `apply_init` (`command/work_items.rs:279–285`) | Refused before creating `.git` or modifying existing history, even with an earlier valid confirmation. |

Command handlers match `StoreError::GitTooOld` directly and return the command API's
`EngineError::Refused { cmd, reason }`. The shared pinned `EngineError` carries a string
reason at that boundary, so its text includes both versions; no producer or caller parses
that text to decide whether Git is too old.

## Dialog rows

`desktop/crates/ui-egui/src/new_project_baseline.rs:462` (`dialog_step`) is still the sole
owner of the guidance. Priority: unresolved write → missing Git → too old → plan/branch →
field validation. The install step removes the stale primary action and leaves Close open;
the installed version comes from the typed error. A new read clears the previous Git status;
the missing-executable result wins over a previously seen old version.

| State and how reached | Summary (EN / ZH) | Next step (EN / ZH) | Controls |
|---|---|---|---|
| Git 2.25.9 at open, new folder; same after pressing Create on a preview made before the Git change | This computer has Git 2.25.9, which is too old for version history. Nothing was written. / 此电脑上的 Git 版本为 2.25.9，版本过旧，无法用于版本历史。未写入任何内容。 | OS-specific installation step below | Close and folded Technical details; Windows also has the official link. No primary or Check. |
| Git 2.25.9 at open, existing history; same after pressing Save on a valid identity-only preview made before the change | Same old-Git summary | Same installation step | Same actions; existing repository and `.git/config` unchanged. |
| Git missing at open or before Create/Save | Git is not installed or is unavailable. / 未安装 Git 或 Git 不可用。 | Same installation step | Same actions; no primary or Check. |
| Write outcome unresolved; checking with Git 2.25.9 refuses the read | Original write-outcome summary (Busy in the test); no “Nothing was written” claim | Git 2.25.9 is too old to check what was written. Install a newer version of Git, then choose “Check again”. / Git 2.25.9 版本过旧，无法检查已写入的内容。请安装较新版本的 Git，然后选择“检查”。 | Enabled read-only Check; disabled primary; Not now; folded confirmation and verification diagnostics. |
| Git then disappears while that outcome is still unresolved | Same original write-outcome summary | It still could not be checked because Git is not installed. Install Git, then choose “Check again”. / 仍然无法检查，因为未安装 Git。请先安装 Git，然后选择“检查”。 | Same controls; stale installed version is gone. Restoring Git and checking finds nothing written without retrying the write automatically. |

Standalone installation steps:

- Windows: “Install the current Git for Windows using the default options, then restart IntCAD.” /
  “请使用默认选项安装最新版 Git for Windows，然后重启 IntCAD。” The official
  [Git for Windows](https://gitforwindows.org/) link opens only when activated.
- Other platforms: “Install a current version of Git for this system, then restart IntCAD.” /
  “请为此系统安装最新版 Git，然后重启 IntCAD。” No Windows link.
- The short version note uses `WORK_ITEMS_GIT` (`git.rs:97`, 2.26.0) and the existing
  `MIN_TRANSACTION_GIT` (`panel_definition.rs:19`, 2.34.0) for the Work Items definition
  transaction floor; neither version is hard-coded in the locale.

## Port from #177 (`8ab9e38`)

Reused the EN/ZH official link label, fixed URL, split by OS, click-only activation,
installed-version part of the summary, restart instruction, and the two-floor note. Reworded
the installation instructions to remove shell/PATH language and use the installer's default
options; new strings have new locale keys. The version note has placeholders now. The
retired `ui.work_items_baseline_install` key has no callers (`git grep`).

Did not take #177's separate readback/confirmation model, duplicate GUI-side version
probe, hard-coded version floors, raw PATH advice, or replacement for the selectable
Technical details control. Its project/store hole is closed in the shared init path instead.
The accepted `assert_dialog_step` body and the other implementer's three locale keys are
unchanged.

## RED and coverage

- `419608e`, `r20-red-project.log`: behavioral RED on unchanged `834ea8e` sources. With
  Git 2.25.9 the recursive project snapshot changed during apply/command execution.
  The old `Git::open` refusal itself was existing coverage. Version field/type,
  no repository command, both preview shapes, command refusal type and notice assertions
  exercise the corrected path.
- `419608e`, `r20-red-host.log`: 47 passed / 3 failed, compiled. Missing Git still had the
  reopen step and no version note. The first outdated-Git fixture had erroneously used a
  HEAD-only listing on a folder without history; that failure was not RED.
- `e2bf9f7`, `r20-red-host-outdated.log`: the listing correction is tests-only, still on
  unchanged base product code. Behavioral RED: the live old-Git dialog showed the normal
  preview and identity fields rather than its installed-version/upgrade summary.
- The remaining live cases are coverage: existing history, change between preview and
  Create or Save, unresolved/missing priority, EN/ZH, simulated Windows and non-Windows
  controls, no auto-navigation, exactly one URL on click, and exact raw-details copy.
  The Tickets state test exercises `observe` on an actual existing project.

The first two post-fix host runs exposed two mistakes in the new fixture: the first
Check was clicked before the failure frame laid out the control, and the seed commit
could start Git maintenance asynchronously, adding its own `maintenance.lock` during the
directory comparison. The follow-ups settle the live dialog through `assert_dialog_step`
and disable maintenance on the seed commit. The disk comparison is unchanged.

## Verification

Logs are `r20-*.log` in this directory. Cargo used `--manifest-path desktop/Cargo.toml
--locked --offline`, `CARGO_BUILD_JOBS=4`, and
`CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-botfix-target`. No native
`--target` was supplied. Each host filter ran in its own Cargo invocation.

| Log | Command or suite | Result |
|---|---|---|
| `project-focused` | `cargo test -p intcad-project --lib git_open_refuses_a_git_older_than_2_26` | 1 passed after the project fix |
| `project-default` | `cargo test -p intcad-project` | Passed; 466 tests including the notice suite and doc test |
| `project-test-support` | `cargo test -p intcad-project --features test-support` | Passed; 467 tests including the notice suite and doc test |
| `page-error-summary` | `cargo test -p intcad-project --test page_error_summary` | 11 passed |
| `host-new-project`, `host-new-project-final` | `cargo test -p solidcraft --bin intcad new_project_ -- --test-threads=4` | 49 passed, one failed per run, both in the new fixture as explained above |
| `host-new-project-maintenance` | Same New Project suite after the fixture fixes | 50 passed, including the Windows-link simulation and both languages |
| `host-tickets` | Host filter `tickets_` | 83 passed |
| `host-goal` | Host filter `assistant_web::goal_tests` | 117 passed |
| `host-record` | Host filter `assistant_web::work_items_record_tests` | 89 passed; one existing ignored test |
| `host-read` | Host filter `assistant_web::work_items_read_tests` | 10 passed |
| `ui-locales` | `cargo test -p solidcraft-ui-egui --test locale_ids --test web_text_order --test notice_words` | 7 locale, 14 reading-order and 4 notice tests passed |
| `clippy` | `cargo clippy -p intcad-project --tests -- -D warnings` | Passed |
| `native-check` | `cargo check -p solidcraft -p solidcraft-cli` | Passed |
| `wasm` | `cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown` | Passed; unrelated warnings in the non-native build |
| `inventory` | `python3 inventory-audit.py "$PWD"` (evidence script) | `stale=0 verbatim_changed=0` |
| `attribution` | `python3 tests/test_product_attribution.py` | 14 passed |
| `diff-check`, `locales-retired` | `git diff --check 834ea8e..HEAD`; `git grep` for the retired install key | Clean; no references |

The batch of individual checks returned nonzero because it included the first post-fix
New Project fixture run. The subsequent full New Project run passed. No out-of-scope host
test failed.

No bundle/runtime web code changed: the one web source change is a TypeScript union member.
`dist/`, the generated web inventory, and the generated notices are unchanged, so the
conditional bundle and browser checks do not apply.

Gaps: the old-version and executable-disappearance fixtures use Unix shell launchers; the
missing-Git open and OS-specific rendering/activation tests are platform-neutral. Windows
behavior was simulated through egui's OS setting, without an actual Windows run or a GUI window.

## Commits

| Commit | Purpose |
|---|---|
| `419608e` | Tests-only port of the #177 wrapper and link assertions; real command and filesystem evidence |
| `e2bf9f7` | Tests-only correction: list a project without calling `git ls-tree HEAD` |
| `8ae2b7e` | Typed floor checks, localized notice mapping, command refusal and exhaustive tests |
| `1fdf66a` | Port #177's guidance onto `dialog_step`; locale strings and page type |
| `829546c` | Drive the first readback through the settled dialog |
| `bacb21c` | Prevent the test fixture from starting background Git maintenance |
| `b087d3a` | Final inventory hash, `desktop/SOURCES.tsv` only |

Handoff: clean `feat/work-items-r20` at `b087d3af039f0c96fd83ba610acab60235ee4266`.
All commits are local; no generated page assets changed.

---

# Fix round 1

## Findings

- **P1 / P2 (old or missing Git found during Check):** `desktop/crates/ui-egui/src/new_project_baseline.rs:482`
  (`dialog_step`) has one Git installation
  branch for open, confirmed refusal, and readback. It returns before adding Create, Save,
  Check again or a branch refresh. On both platforms the only dialog action is Close;
  Technical details and, on Windows, the official download link are also available. The
  original failure and Git diagnostic share one folded, copyable disclosure. The summary
  of an unresolved write begins with what could not be verified; it never asserts that
  nothing was written.
- **P2 (version changes before Create/Save), controller clarification:** the dialog does
  not poll Git every frame. The real click rechecks the version before writing. Tests
  assert the same old-Git summary, restart note, disabled/absent primary and unchanged
  folder and local configuration **after** the click. This behavior already worked on
  the base and is coverage.
- **P3 (failed/unparseable version):** `desktop/crates/project/src/work_items/git.rs:1759`
  (`version_from_output`) now requires the
  reported numeric version triple, accepts Windows suffixes, and returns
  `GitError::VersionUnknown` on malformed output or nonzero exit. The status, stdout
  and stderr stay in details. Project preview/apply and identity prechecks preserve the
  typed error; the dialog gives restart guidance with no reported version. There is no
  `0.0.0` fallback.
- **P3 (Tickets Git-missing notice):** `Situation::of_store_read` now preserves
  `GitMissing`. EN/ZH: “Git is not installed.” / “未安装 Git。”;
  “Install a current version of Git, then restart IntCAD.” /
  “请安装最新版 Git，然后重启 IntCAD。” Typed action `None` renders no notice-level
  Retry: `desktop/packages/assistant-web/src/tickets/ErrorNotice.tsx:21–24,40–47`. The
  normal Work Items header Refresh is separate. The notice for unknown version also
  uses `None`.
- **P3 (version note/link/details in verification):** same install branch and version
  note from `WORK_ITEMS_GIT`/`MIN_TRANSACTION_GIT` as at open. Windows tests click the
  link once, prove no automatic navigation, and copy the full original details.
- **P3 (fixture maintenance):** the project-layer test's seed repository disables
  `maintenance.auto` and `gc.auto` before the commit. The no-write snapshot assertion
  is unchanged.
- **P3 (binary replaced between the final probe and `git init`):** accepted by the
  controller for this round. No new check after a possible write and no claim that the
  launcher is pinned across processes; carry this to final review.

## What the person sees and what reopening can show

Standalone missing, old or unidentifiable Git: a cause summary and the OS-specific
installation instruction from the original R20 table. Old Git shows the version that
was reported; unidentifiable Git states that IntCAD could not determine it. A standalone
old/unidentifiable refusal says nothing was written. All three show the same version
note and Close; Windows adds the click-only link.

Readback blocked by old, missing or unidentifiable Git has the same actions and note.
Its summary starts “IntCAD could not verify what was written to this folder.” /
“IntCAD 无法确认此文件夹中写入了哪些内容。” The cause follows in that summary. The
single install/restart instruction continues:

> Open this project again and check its setup in Work Items. If setup is still offered, open it again.
>
> 重新打开此项目，并在工作项面板中查看设置状态。如果面板仍提供设置入口，请重新打开设置。

The condition is important: the page does not offer a setup button once history is
complete, and it offers identity setup only on an identity refusal. Tests open a fresh
dialog on real disk state, without carrying the original dialog's attempted-write flags:

| Disk state on reopening | Truthful fresh result | Existing user entry point or limitation |
|---|---|---|
| History started, no first version | “Version history was started, but the first version has not been saved.” / “版本历史已开始设置，但尚未保存初始版本。” With valid identity, review and Create; the test presses it and finds exactly one commit. | `WorkItemsView.tsx:393–399` presents setup when `baselineMissing`; the test uses this actual IPC route. Existing repository errors are not repaired automatically. |
| Baseline already written | “Version history is ready.” / “版本历史已就绪。” Close only in a fresh native setup dialog; unchanged HEAD. | A normal reopened project has its Work Items view and no setup button (`baselineMissing == false`, `workItemsSetup` absent in the test). No instruction promises a setup entry if this is the state. |
| Name and email already saved | “Name and email are already set.” / “姓名和邮箱已设置。” Close only in a fresh identity dialog; unchanged config and HEAD. | No standalone read-receipt or always-visible identity button after restart. `ErrorNotice.tsx:20` and `GitIdentity.tsx` offer that form for an identity refusal. The test opens the native form directly to verify the disk reread, not as evidence a button appears on the page. |

These tests prove the three requested on-disk states. They do not prove restart can
repair an unrelated lock, an invalid staged state, or any other underlying write failure.

## RED vs. coverage

`1b27c5e` was tests only, with the product still at `b087d3af`:

- `r20-fix1-red-host.log`: 48 passed, 7 failed, all behavioral. Old and missing Git
  after Check both exposed the old unusable Check button and wording; standalone
  missing Git had the retired “or unavailable” summary; unparseable Git surfaced as
  `git_too_old`; the three new fresh-setup tests lacked their truthful summaries/steps.
- `r20-fix1-red-version.log`: two behavioral failures. Malformed output returned
  `Version(0, 0, 0)`; a nonzero probe reported `git_missing`.
- `r20-fix1-red-page.log`: behavioral failure: the store-read notice was `Unknown`
  instead of `GitMissing`.
- The at-open old-Git path, after-click old-Git refusal without writes and the maintenance
  fixture are coverage. The link is checked in egui output without a desktop window.
  The accepted `assert_dialog_step` body and its marker list were not edited.

## Checks and handoff

Logs are `r20-fix1-*.log` in this directory. Cargo used `--manifest-path desktop/Cargo.toml
--locked --offline`, `/home/hyjing/Code/intgral/.dev/work-items-botfix-target`,
`CARGO_BUILD_JOBS=4`, and one filter per host invocation.

| Log | Result |
|---|---|
| `host-new-project`, `host-new-project-final` | All 55 passed in each; the second run covers the final native presentation change. |
| `project-default`, `project-test-support` | 469 and 470 passed respectively, including the exhaustive notice checks and doc test. |
| `page-error-summary` | All 12 passed. |
| `host-tickets` | All 83 passed. |
| `host-goal`, `host-record`, `host-read` | 117, 89 and 10 passed respectively (one existing ignored record test). |
| `ui-locales` | 7 locale, 14 web text-order, and 4 notice tests passed. |
| `clippy`, `native-check`, `wasm` | Project Clippy with `-D warnings`, native desktop/CLI check, and wasm32 UI check passed. |
| `bundle` | `build.mjs --check` passed: the checked-in bundle, inventory and notices match; no browser run was needed. |
| `inventory`, `attribution`, `diff-check`, `retired-locales` | Inventory `stale=0 verbatim_changed=0`, 14 attribution tests, clean full-branch diff check, and no retired-key references. |

| Commit | Purpose |
|---|---|
| `1b27c5e` | Tests only: restart guidance, fresh-state recovery and version-probe failures |
| `1bc3ebb` | Typed version-probe failure and truthful Tickets notices |
| `331b905` | One install/restart branch and truthful fresh setup rows |
| `6f3cf21` | Informational presentation for verified fresh reads |
| `fd2e863` | Locale inventory hash only |

The checkout is clean at `fd2e863683f350f0e9e2d07e86eeef53a669a37f`. No native Windows
or GUI run was made. The isolated old/broken/disappearing executable cases use Unix
wrappers; Windows-specific guidance and link activation were tested headlessly.

---

# Fix round 2

## P3 dispositions

1. **Missing Git before a write:** the same cause-plus-“Nothing was written.”
   composition now applies to missing, old and unidentifiable Git. That copy is
   still in the one install/restart branch in `new_project_baseline.rs`; a failure
   of verification keeps the unverified-write summary.
2. **One typed representation:** `StoreError::Git(GitError::TooOld { found, required })`
   is the only store representation of an old Git. `From<GitError>` and an explicit
   `StoreError::Git(...)` construction now produce exactly the same shape. Unknown
   version still has the single `StoreError::Git(GitError::VersionUnknown(...))`
   shape. Both read and write notices keep the same codes, details and no Retry
   action. The command still returns the same typed `EngineError::Refused` for old
   Git; the project floor, where it is checked and the raw diagnostic are unchanged.
3. **What reopening tells the person:** the one install/restart step now continues:

   > Open this project again: finish version history setup if Work Items asks, or enter your name and email if it asks when you record a change; if history is available or the change is recorded without asking, that part is already complete.
   >
   > 重新打开此项目：如果工作项提示完成版本历史设置，请完成设置；如果记录更改时提示输入姓名和邮箱，请填写；如果无需提示即可查看版本历史或记录更改，对应的步骤就已完成。

   `desktop/packages/assistant-web/src/tickets/WorkItemsView.tsx:393–399` shows the
   setup action when `baselineMissing` is true. A completed history goes straight
   to the Work Items view with no setup offer. An identity request is **not** an
   on-open test: `WorkItemsView.tsx:108–133,403–407` renders a failed record's
   typed notice, and `ErrorNotice.tsx:20` maps the `identity` action to the form.
   The sentence conditions the identity conclusion on a change actually recording
   without a request. After reopening the saved-identity fixture in a fresh session,
   the test reads the real page, makes a design edit and saves through the regular
   native save/record path. The page says `recorded`, contains no identity request,
   and one commit is added without changing the stored configuration. The record
   suite retains the complementary real missing-identity refusal test. No page
   control or bundle content changed. This verifies that setup is usable; it is not
   a receipt for the exact contents of the interrupted write.
4. **Real post-verification restarts:** both the missing- and old-Git Check rows now
   run all the way from a real blocked attempt (`workItemsSetupError=busy`) through
   install/Close, back to a fresh session on the same design after Git is restored.
   The old test blocker is removed separately. The page offers setup (`baselineMissing`),
   the test takes that IPC route, the dialog reports history started but no first version,
   and Create makes exactly one commit. The page has no stale setup error after reopen or
   after the completion hand-off. Neither the failed check nor reopening repeats the
   write automatically.
5. **Unresolved + unknown version:** both malformed and failed probes are now
   exercised during Check as well as at open and confirm. EN/ZH tests assert the
   unverified summary, same Windows install/restart and reopen instruction, no
   displayed version or Check action, the opt-in link, and copyable original output.
6. **Presentation:** headless assertions check the actual text shapes emitted by
   egui: Git-blocker summaries use `form_error` and the fresh history-started and
   history-ready summaries use `form_ink`. The dialog's priority and paint code
   are unchanged. `assert_dialog_step` and its forbidden-marker list are unchanged.

## Tests first

- `149110a` (`r20-fix2-red-host.log`, product still at `fd2e8636`): **51 passed,
  4 behavioral failures**. Standalone missing Git lacked “Nothing was written”;
  missing, old and unidentifiable Git at readback each still showed the old
  conditional setup wording. Recorded identity through the real reopened page
  and the informational/warning paint checks exercised existing behavior.
- The direct dialog unit-test attempt (`r20-fix2-red-store-shapes.log`) could not
  compile this checkout's UI library test target: the unrelated
  `account/tests.rs` and `agent_chat/predict_tests.rs` are absent. That result is
  **not RED**. `0276da4` replaced it at the public store integration boundary;
  `r20-fix2-red-store-boundary.log` then failed behaviorally, because conversion
  produced the separate `GitTooOld` variant. The final host test exercises the
  only remaining outer shape through the real dialog.
- The unknown-version readback classification and the fresh-session completion
  are additional coverage; the new disposition sentence was the failing assertion
  in the readback RED rows. No test fixtures outside the task were added or edited.

## Checks and handoff

Logs are `r20-fix2-*.log` in this directory, with the clean tested SHA on line 1.
Cargo used `--manifest-path desktop/Cargo.toml --locked --offline`,
`CARGO_BUILD_JOBS=4`, and `/home/hyjing/Code/intgral/.dev/work-items-botfix-target`.

| Log | Result |
|---|---|
| `host-new-project` | 55 passed, including both restart-and-Create paths, both unknown-probe readbacks, and the real recording after reopening. |
| `project-default`, `project-test-support` | 470 and 471 passed, respectively. |
| `page-error-summary` | 13 passed, including the direct-vs-converted typed-construction check. |
| `host-tickets`, `host-goal` | 83 and 117 passed, respectively. |
| `host-record`, `host-read` | 89 and 10 passed, respectively; one existing ignored record test. |
| `ui-locales` | 7 locale, 14 text-order and 4 notice tests passed. |
| `clippy`, `native-check`, `wasm` | Project Clippy with `-D warnings`, native desktop/CLI check and wasm32 UI check passed. |
| `bundle` | `build.mjs --check` passed against the tracked bundle, notices and inventory; the browser wrapper was not needed. |
| `inventory`, `attribution`, `diff-check`, `retired-shapes` | `stale=0 verbatim_changed=0`, 14 attribution tests passed, clean full-branch diff, and no references to the removed store variant or locale key. |

| Commit | Purpose |
|---|---|
| `149110a` | Tests first: wording, fresh reopen, readback and paint |
| `0276da4` | Tests only: public integration test for the store conversion |
| `95d73cb` | One Git-version store shape and the updated dialog explanation |
| `f40fa1a` | Locale inventory hash only |

Handoff: clean `feat/work-items-r20` at `f40fa1a2dce9c952ed98b6f488c4f4517cc31446`.
Verification was headless on Linux; Windows guidance was simulated and the actual
version-switch fixtures use Unix launchers.
