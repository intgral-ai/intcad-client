# C1 — Setup recovery on `298e46a` (#163, #170)

Status: **DONE_WITH_CONCERNS** — local commit `aa45f18ebe1cc6b632b68e14a7153f811f8d9300`, tree `10b6d80c830713729cf490752b101c857b67848e`, on `fix/v014-project-setup`. Clean worktree; no push, no CI, no GUI or VM run.

Client clean base `298e46a8f10f5c95c3e0093bd4f279854cb7f7c1`. The upstream head of #145 (`feat/work-items-desktop-actions`) was rechecked read-only before handoff and is still `298e46a`. Docs `ca0523371b4907eb882ebf423241217acdc86fa6` (clean): task C1 brief, readiness design “Expected behavior” items 3 and 4. Client issues #163 and #170 were read with `gh issue view`. The team Wiki and its `/revision.txt` were not read (no sign-in, per the brief). Linux x86-64, rustc 1.99.1, Git 2.55.0.

## Files

Paths are relative to `desktop/`.

- `crates/ui-egui/src/new_project_baseline.rs`
  - New `pub const GIT_FOR_WINDOWS_URL = "https://gitforwindows.org/"`.
  - New `pub enum Readback { NotNeeded, Required, Done }` and a `pub readback` field. A private `details_open` field tracks Technical details.
  - `reload` is now `pub`. A successful readback moves `Required` to `Done`.
  - `Baseline::confirm(&mut self) -> Result<Applied, String>` is unchanged in signature. It refuses with no write while `Required`. Any failure after a Git write may have run sets `Required` instead of silently re-reading. That covers `set_local_identity`, `apply_init_with_identity`, and post-apply `branch`/`resolve`. Checks before the first write still refuse with no state change.
  - `ready()` is false while `Required`.
  - UI:
    - Missing Git shows guidance by `ctx.os()`. On Windows that is Git for Windows, PATH and restarting Intcad, with an egui hyperlink to the fixed URL that opens only on activation. Elsewhere the same steps appear without the Windows link. A separate note keeps the 2.26 floor apart from the 2.34 panel writes.
    - A refused preview shows a localized explanation with a **Check again** button.
    - A failed confirmation shows one of three localized summaries: interrupted with **Read the project again**, read back, or refused with nothing written.
    - Raw `error` and `confirm_error` text sits under a collapsed **Technical details** (`disclosure_label_button`) with **Copy details** (`ctx.copy_text`). Every new failure starts collapsed.
    - A **Folder** row shows the kept root during a failure. The stale plan list is hidden until readback.
    - A readback outside identity-only flows refreshes the page through `work_items_setup_changed(app, confirm_error)`, so the page keeps its failure reason.
    - Scenario names: `dialog:baseline:{git_for_windows,details,details_text,copy_details,readback,check_again}`.
- `assets/locales/pending/work-items-project.json`: 12 new en/zh ids. They are `install_windows`, `install_link`, `git_versions`, `preview_failed`, `check_again`, `confirm_interrupted`, `readback`, `confirm_read_back`, `confirm_refused`, `details`, `copy_details` and `folder`. `ui.work_items_baseline_install` was rewritten for non-Windows systems. Both locales have 43 ids with the same key set. No text claims a Git version was tested.
- `apps/solidcraft/src/assistant_web/new_project_tests.rs`:
  - New helpers:
    - `Host::frame_at` now returns `FullOutput`.
    - `settle_at` and `click_at` drive frames and collect platform commands.
    - `painted_text` collects every painted galley string.
    - `opened_urls`, `copied_text` and `visible_handle` support the checks.
    - `OwnedDir` makes an exclusive `create_dir`, never reuses an existing directory, and is removed on drop or unwind.
  - The missing-Git parent now uses `OwnedDir` for PATH and HOME and asserts the directory is gone after drop.
  - Extended tests:
    - The missing-Git child covers Windows and non-Windows guidance in en and zh at 1024×720. It checks that no `OpenUrl` appears before a click and exactly `https://gitforwindows.org/` after one. It also checks the hidden raw error, copy, preserved name and email, and that no `.git` is written.
    - The 1024×720 layout test now uses `Readback::Required`. It checks that the summary, readback, Technical details, fields and OK are visible and that the raw text is not painted. After expanding, the raw text and Copy are visible, OK stays visible and the identity is kept.
  - New `an_interrupted_confirmation_requires_a_readback_before_another_write`:
    - A real repo with history plus a file at `.git/intcad-work-items/tmp`, so the failure comes after the writer lock and blob writes.
    - After the failure: `Required`, OK disabled and a direct `confirm()` refused. Commit count stays `1`, and folder, name and email are kept. The raw error is hidden until expanded, and Copy yields exactly the raw text.
    - The readback moves the state to `Done`, keeps the page's `workItemsSetupError`, and makes a retry ready.
    - After the block is removed, the retry commits (count `2`).
  - New `a_refused_preview_explains_the_next_action_and_checks_again`: a repository created around an existing project. It checks the en/zh explanation, the hidden raw text, and copy. Check again clears the error, keeps name and email, and writes nothing.
- `SOURCES.tsv`: only the `desktop_sha256` of `assets/locales/pending/work-items-project.json` changed, from `b8279f7b…` to `1aafb1353c24b3c979b7ff3b9447f093392417ef411e32f3f79b66c50553780f`, verified against the file bytes. The disposition stays `locally-authored`. `new_project_baseline.rs` and `new_project_tests.rs` have no existing rows at base, so no rows were added.

## Commands and evidence

From `client-014-setup/desktop`, every Cargo command was prefixed with `env PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH CARGO_TARGET_DIR=$PWD/../target CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 RUST_TEST_THREADS=3`. No `--target` and no `cargo clean`. Logs are in the session scratchpad `/tmp/claude-1000/-home-hyjing-Code-intgral/a557d8c4-af8c-4459-a4b1-30329cfc9849/scratchpad/`, which is ephemeral.

Before any change: `cargo test --locked -p solidcraft --bin intcad -- new_project_tests` exited 0.

```text
test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 409 filtered out; finished in 1.91s
```

RED 1 (tests only, same command) exited 101 at compile:

```text
error[E0433]: cannot find `Readback` in `new_project_baseline`                    (x5)
error[E0425]: cannot find value `GIT_FOR_WINDOWS_URL` in module `ui::new_project_baseline`
error[E0609]: no field `readback` on type `…::Baseline`                            (x5)
error: could not compile `solidcraft` (bin "intcad" test) due to 11 previous errors
```

RED 2 added a throwaway API-only stub: the enum, field, empty const and `pub fn reload`, with no behavior. It exited 101 on the intended assertions:

```text
test …::a_refused_preview_explains_the_next_action_and_checks_again ... FAILED   (en: the short explanation)
test …::an_interrupted_confirmation_requires_a_readback_before_another_write ... FAILED   (left: NotNeeded, right: Required)
test …::baseline_dialog_at_1024x720_keeps_identity_ok_and_error_visible ... FAILED   (readback action has no rect)
test …::new_project_missing_git_is_reported_by_error_kind ... FAILED   (child: en: ui.work_items_baseline_install_windows)
test result: FAILED. 26 passed; 4 failed; 0 ignored; 0 measured; 409 filtered out
```

The stub was reverted with `git checkout` before the real implementation.

GREEN (same command, final content) exited 0:

```text
test …::a_refused_preview_explains_the_next_action_and_checks_again ... ok
test …::an_interrupted_confirmation_requires_a_readback_before_another_write ... ok
test …::baseline_dialog_at_1024x720_keeps_identity_ok_and_error_visible ... ok
test …::new_project_missing_git_child ... ok
test …::new_project_missing_git_is_reported_by_error_kind ... ok
test result: ok. 30 passed; 0 failed; 0 ignored; 0 measured; 409 filtered out; finished in 3.47s
```

No compiler warnings.

Other checks on the final content:

- `cargo test --locked -p solidcraft-ui-egui --test locale_ids` exited 0 with `7 passed; 0 failed`.
- `cargo test --locked -p solidcraft-ui-egui --test notice_words --test web_text_order --test dfm_review` exited 0. `dfm_review` 5 passed, `notice_words` 4 passed, `web_text_order` 13 passed.
- The ui-egui **lib** unit tests could not be run. `cargo test -p solidcraft-ui-egui --tests` fails to compile at base: `crates/ui-egui/src/agent_chat/predict.rs:2050` names `#[path = "predict_tests.rs"]`, which is not tracked at `298e46a`. This is pre-existing and not changed here. As a substitute for `i18n::tests::pending_messages_are_in_the_catalogs`, a Python check compared the build-merged `target/debug/build/solidcraft-ui-egui-*/out/locales/{en,zh}.json` with the pending file. Result: 2 build outputs and 0 mismatches over 43 ids per locale.
- Full host binary `cargo test --locked -p solidcraft --bin intcad` exited 101 with `436 passed; 3 failed`. The failures are exactly the three known ones: `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`, `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on` and `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`. There were no other failures, including `goal_tests` and `work_items_record_tests`, which drive this form.
- From the Client root, `python3 -B tests/test_product_attribution.py` ran 14 tests, OK, exit 0.
- `python3 -B desktop/tools/verify_vendor_notices.py --check` reported `OK: 27 notice files, all hashes and embedded substrings verified; NOTICE-BUNDLE.md sha256=2b255b08…`, exit 0.
- `git diff --check` exited 0. The `SOURCES.tsv` word diff is a single hash field.

## Self-review

- **Spec item 3.**
  - The guidance names Git for Windows, its official site, PATH, and restarting Intcad. The link URL is a compile-time constant opened only by egui's hyperlink on activation, and the test proves no `OpenUrl` appears before a click.
  - "Nothing is installed automatically" is stated in both languages, and nothing is installed.
  - The 2.26 floor (`WORK_ITEMS_GIT`) is distinguished from 2.34 (`MIN_TRANSACTION_GIT`, used by panel definition, goal and ticket writes).
  - No tested version is claimed. The previously tested 2.56.1.2 is not mentioned in product text; recording it belongs to the acceptance document.
- **Spec item 4.**
  - Preview and confirmation failures each have a short en/zh explanation and a next action: Check again, Read the project again, or restart.
  - Raw diagnostics are collapsed and copyable. Folder, name and email are kept across failure, readback and check again.
  - A failure after a possible write never re-reads silently. Writes stay disabled, and the stale preview list is hidden, until `reload`.
- **Behavior change.** A failed confirmation used to call `reload()` automatically. It now waits for the person's readback.
- **Unchanged.** The identity-only failure path still does not refresh the Work Items page, which keeps an open comparison (`goal_tests` passes). The page still receives the raw text as `workItemsSetupError`, which is #162's web view and out of scope.
- **`Readback::NotNeeded` with a `confirm_error`.** This is reachable only by calling `confirm()` directly, because `ready()` already blocks those pre-write refusals.
- **No Check again for missing Git.** PATH is read at launch, so the next action is a restart.
- **`OwnedDir`** guards only the missing-Git test, as briefed. Other tests in this file still name per-PID temp paths without unwind cleanup, as at base.
- **zh text** was written by an AI coding agent and not reviewed by a native speaker, which matches the existing `SOURCES.tsv` rights basis.

## Concerns

1. A Git older than 2.26 is reported as `GitError::Repository` text, not a typed error. It therefore gets the generic preview-failure explanation ("check the folder… Check again"), and its next action doesn't fit; the raw details do name the version. A typed error in `intcad-project` would allow the install guidance here, but this change does not inspect message text.
2. The ui-egui lib unit tests do not compile on this base because `predict_tests.rs` is missing, so the in-crate i18n guard could not run. It was substituted as described above.

## Untested window cases

None of these were run (no GUI or VM, per the brief):

- Real Windows and Linux windows with Git missing, in English and Chinese. Not run: the system browser opening `https://gitforwindows.org/`, installing Git for Windows, restarting, and the dialog afterwards. The headless test checks only the `OpenUrl` command.
- The real Windows `index.lock: Invalid argument` interruption. It was simulated on Linux with a file at `.git/intcad-work-items/tmp`. Not run: readback and retry on Windows, both languages.
- Missing identity in both languages on Linux and Windows. The logic is covered by the existing child-process tests; there was no window run.
- Chinese at 1024×720 for the interrupted and readback states. English is covered there; Chinese is covered only for the missing-Git and refused-preview states.
- CJK glyph coverage: the tests compare painted galley strings, not glyphs.
- Other scales: DPI other than 1.0, window sizes other than 1024×720 and 1400×1000, and right-to-left locales, which fall back to English.
- Keyboard activation (Tab, Enter or Space) of the link, the disclosure, Copy and the readback button, and screen-reader announcement of the disclosure state.
- macOS guidance text (the non-Windows variant).
- A Git older than 2.26, or between 2.26 and 2.34, in a window.

SHA: `aa45f18ebe1cc6b632b68e14a7153f811f8d9300`

## Fix round 1 — Git floor, one recovery action, finished readback

**DONE** — new commit `8ab9e38bdea73f0bafddad18a592c6a9a6684717` on `aa45f18` (no amend), tree `35fa059a06391b68b54e4b8d7fdae56b58dc9ebe`. Clean worktree; no push, no CI, no GUI or VM. The upstream #145 head was rechecked read-only after the commit and is still `298e46a`. `intcad-project` is unchanged.

### Changes

Paths are relative to `desktop/`.

- **I1** (`crates/ui-egui/src/new_project_baseline.rs`).
  - New `pub outdated_git: Option<Version>`.
  - A private `WORK_ITEMS_GIT = Version(2, 26, 0)` mirrors the crate-private floor in `intcad-project`. `outdated_git()` compares the public `intcad_project::work_items::git::version()` as an ordered `Version` and never parses error text.
  - `reload` sets the field after every preview or readback unless Git is missing. That covers both a successful plan and a non-missing-Git error.
  - `ready()` is false while it is set.
  - `confirm()` re-checks the floor before any write and refuses with `Readback::NotNeeded`. A Git downgraded after the preview is caught too; an upgrade is taken only from a readback.
  - The dialog shows `git_guidance(ui, Some(version))`: the installed version, upgrade steps (the Git for Windows link on Windows, generic steps elsewhere), and the 2.26/2.34 note. It offers no Check again.
- **M3.**
  - A readback that fails with a generic error shows `readback_failed` in place of `preview_failed`, and no Check again. The only action is **Read the project again**.
  - The readback button is hidden when Git is missing or older than 2.26, where the action is a restart.
  - `confirm_interrupted` no longer names a button.
- **M4.**
  - `finished_after_readback()` means: `Done`, no error, a plan, and nothing actionable. That reuses the footer's `actionable()`, now a method.
  - In that state the dialog shows `confirm_finished`, or `identity_finished` in the identity form, rather than "try again".
  - The page refresh passes `None` as the setup error.
- **Locales.** `assets/locales/pending/work-items-project.json` adds `git_outdated`, `git_outdated_windows`, `readback_failed`, `confirm_finished` and `identity_finished` in en and zh, and rewrites `confirm_interrupted`. Both locales have 48 ids with the same key set, and no text says "tested" or "测试".
- **Tests** (`apps/solidcraft/src/assistant_web/new_project_tests.rs`).
  - New `#[cfg(unix)] new_project_outdated_git_disables_confirm_before_any_write` with child `new_project_outdated_git_child`. An `OwnedDir` holds a `git` wrapper on PATH that answers `git version 2.25.9` and passes everything else to the real Git. The child checks:
    - A new project previews but has `outdated_git == Some(2.25.9)`. Confirm is disabled, a direct `confirm()` refuses with `NotNeeded`, and no `.git` exists, including after clicking the disabled OK in both languages.
    - The Windows guidance in en and zh contains `2.25.9`, Git for Windows, PATH and Intcad, alongside the 2.26/2.34 note. There is no Check again. No `OpenUrl` appears before a click and exactly `https://gitforwindows.org/` after it.
    - Off Windows the text is generic and there is no link.
    - An existing repository, whose preview `Git::open` refuses, shows the same guidance instead of `preview_failed`.
  - New `a_readback_that_finds_the_work_done_says_it_finished` (M4). A real baseline is created first, then a `Required` state is injected with a lost-response error and the page error set. After the readback: `Done`, nothing to do, not ready, and the page error is `null`. The finished text shows in en and zh, with no `confirm_read_back` text and the raw error hidden.
  - `an_interrupted_confirmation_requires_a_readback_before_another_write` gains a failed readback (M2 and M3). With `.intcad/project.toml` renamed away, it checks:
    - The state stays `Required` and is not ready, with name and email kept.
    - The `readback_failed` and `confirm_interrupted` texts show, and `preview_failed` does not.
    - The readback is the only action (no `check_again` handle).
    - Both raw errors appear only once Technical details is expanded.
    - The commit count is unchanged.
  - `baseline_dialog_at_1024x720_keeps_identity_ok_and_error_visible` now loops over en and zh (M2). In each language it covers the collapsed state, then expanded, then collapsed again. It checks that the fields, OK, readback and Technical details are visible, there is no Check again, and the labels are localized.
- **`SOURCES.tsv`.** Only the `desktop_sha256` of `assets/locales/pending/work-items-project.json` changed, from `1aafb135…` to `d960a7cddd15e5e0a44aba062fdf9d424e24abb90225b55530b21b0a555657e8`, verified against the file bytes. The disposition stays `locally-authored`. Neither `.rs` file has a row.

### Commands and evidence

Same Cargo prefix and `desktop/` working directory as above. Logs are in the ephemeral session scratchpad, named `r1-*.log`.

RED 1: tests only, `cargo test --locked -p solidcraft --bin intcad -- new_project_tests`. Exit 101.

```text
error[E0609]: no field `outdated_git` on type `solidcraft_ui_egui::new_project_baseline::Baseline`   (x2)
error: could not compile `solidcraft` (bin "intcad" test) due to 2 previous errors
```

RED 2 added a throwaway stub field (`outdated_git` always `None`, no behavior). Exit 101:

```text
test …::a_readback_that_finds_the_work_done_says_it_finished ... FAILED
    (:673 left: String("`git read-tree` failed (signal): …"), right: Null)
test …::an_interrupted_confirmation_requires_a_readback_before_another_write ... FAILED
    (:611 painted text lacks ui.work_items_baseline_readback_failed)
test …::new_project_outdated_git_disables_confirm_before_any_write ... FAILED
    (child :1038 left: None, right: Some(Version(2, 25, 9)))
test result: FAILED. 30 passed; 3 failed; 0 ignored; 0 measured; 409 filtered out
```

The en/zh 1024×720 extension passed under the stub, as expected. It adds Chinese coverage of behavior that already worked rather than a new failure. The stub was reverted with `git checkout` before the real implementation.

GREEN (same command). Exit 0, no warnings:

```text
test …::a_readback_that_finds_the_work_done_says_it_finished ... ok
test …::an_interrupted_confirmation_requires_a_readback_before_another_write ... ok
test …::baseline_dialog_at_1024x720_keeps_identity_ok_and_error_visible ... ok
test …::new_project_outdated_git_child ... ok
test …::new_project_outdated_git_disables_confirm_before_any_write ... ok
test result: ok. 33 passed; 0 failed; 0 ignored; 0 measured; 409 filtered out; finished in 3.59s
```

Other checks on the final content:

- `cargo test --locked -p solidcraft-ui-egui --test locale_ids` exited 0 with `7 passed; 0 failed`.
- `cargo test --locked -p solidcraft-ui-egui --test notice_words --test web_text_order --test dfm_review` exited 0. `dfm_review` 5 passed, `notice_words` 4 passed, `web_text_order` 13 passed.
- The ui-egui lib unit tests still cannot compile at this base because `predict_tests.rs` is missing (see Concern 2). The same substitute script found 2 merged build outputs with the new ids and 0 mismatches over 48 ids per locale.
- Full `cargo test --locked -p solidcraft --bin intcad` exited 101 with `439 passed; 3 failed`. The failures are only the three known ones: `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`, `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on` and `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`.
- From the Client root, `python3 -B tests/test_product_attribution.py` ran 14 tests, OK, exit 0.
- `python3 -B desktop/tools/verify_vendor_notices.py --check` reported `OK: 27 notice files, all hashes and embedded substrings verified; NOTICE-BUNDLE.md sha256=2b255b08…`, exit 0.
- `git diff --check` exited 0. The `SOURCES.tsv` word diff is a single hash field.

### Follow-up for the Work Items owners

Recorded here, not fixed. At `298e46a`, `crates/project/src/work_items/`:

- `git.rs:90` `require_version` is applied only inside `Git::open` (`git.rs:202`).
- `WorkItems::plan_init_with_paths` opens Git only for an existing repository (`store.rs:319-320`). A project without a repository therefore previews successfully under Git older than 2.26.
- `WorkItems::apply_init_with_identity` runs `git init` (`store.rs:440-443`) before `Git::open` (`store.rs:456`). With an old Git, it leaves a `.git` behind and then fails on the floor.
- Every caller other than this dialog, such as the assistant or a CLI path calling `apply_init`, keeps that ordering. Suggested fix: apply `require_version(version()?)` in `plan_init_with_paths` and before `git init` in `apply_init_with_identity`, and expose a typed too-old-Git error.

This round resolves the dialog side of Concern 1 above. A typed error in `intcad-project` is still preferable.

### Self-review

- **No message parsing.** The version decision uses only `git::version()` and the ordered `Version`. Git whose version cannot be read (`Err`) is left to the existing preview and confirmation errors.
- **Extra `git version` calls.** Each read and each confirm adds one. On Windows it uses the same `git_program()`, so `CREATE_NO_WINDOW` applies.
- **Unparsable version output** reads as `0.0.0`, as in `Git::open`. That is treated as too old and shown as "Git 0.0.0".
- **`Required` combined with a missing or old Git** happens only if Git changed between the attempt and the readback. In that case the guidance (restart) is the one action, and the readback button is hidden.
- **`Done` with an old Git**, where the readback works but confirm stays disabled, shows the read-back text plus the upgrade guidance. Reaching it needs a Git downgrade after the attempt.
- **The finished state in the identity form** uses `identity_finished`. There, `needs_identity == false` can mean a global identity rather than a local one; the text says Git "has" a name and email for this repository, which stays accurate. This path is not covered by a test, and its page refresh is skipped as before.
- **The outdated-Git test is Unix-only** (a shell wrapper with an absolute shebang). Windows is not covered by a host test.

### Untested window cases, in addition to those above

- A real Git older than 2.26 on Windows or Linux, and an upgrade followed by a restart.
- The failed readback and the finished readback in a real window, in both languages.
- Chinese at 1024×720 for the outdated-Git and finished states. Painted text and handles are checked; the layout is checked only for the guidance rect in the outdated state.
- The identity form's finished state.

SHA: `8ab9e38bdea73f0bafddad18a592c6a9a6684717`

## Fix round 2 — New Project refusals, applied result, scroll to top

**DONE** — new commit `30c02256e90ff688c44caa8adfe9dfa7399f9d40` on `8ab9e38` (no amend), tree `ee52ca893de38d0be1e515a1ac6699a18345f542`. Clean worktree; no push, no CI, no GUI or VM. The branch now tracks `origin/fix/v014-project-setup`, which was at `8ab9e38` before this round; local is one commit ahead (`+1 -0`) and was not pushed. The upstream #145 head was rechecked read-only after the commit and is still `298e46a`. `intcad-project` is unchanged, including the three English exclusion lines at `store.rs:425-427`, which are out of scope.

Source: real-window acceptance findings for the joint snapshot, as relayed and verified from screenshots by the parent session. I did not see the screenshots or run a window myself.

### Typed errors available at this base

`intcad_project::project::create`, `create_saved` and `attach` return `ProjectError` (`crates/project/src/project/mod.rs:77-92`).

- `TargetExists` and `AlreadyInProject` are distinct variants.
- A folder inside an IntCAD project (`mod.rs:529-537`), a folder inside another Git repository (`refuse_nested_repository`, `mod.rs:662-668`) and the name checks (`mod.rs:493-511`) are all returned as `Invalid { file: "project", message }`. The variant alone cannot tell them apart.
- Classification therefore uses the variant and its `file` field, then the folder on disk:
  - `Project::locate(folder)`, the same public lookup `create` and `attach` refuse with.
  - For a nested repository, a `.git` entry at or above the folder (`symlink_metadata`, so a directory or a linked worktree's file). For Beside, a strict ancestor with no `.git` in the design's own folder, matching `attach`'s rule that a repository rooted at that folder is allowed.
- The error text is never read.

**Owner follow-up (Work Items or project owners):** add typed `ProjectError` variants for the nested-project and nested-repository refusals, and for name problems. That would make the on-disk observation unnecessary.

Because `create` checks the name before the folder, a name problem combined with a nested folder is explained as the folder problem. That statement is true, and that refusal would follow once the name is fixed. A name problem alone, or a Windows path spelling problem, gets the generic explanation, with the reason under Technical details.

### Changes

Paths are relative to `desktop/`.

- `crates/ui-egui/src/new_project.rs`:
  - New `pub enum Refusal { NestedProject(PathBuf), NestedRepository, Exists, Other }` and `pub refusal: Option<Refusal>`. A private `details_open` field tracks Technical details.
  - The window keeps the raw `error` string and shows a localized explanation with a next action under the existing `dialog:report:error` key. The raw text sits behind the shared collapsed **Technical details** with **Copy details**, published as `dialog:new_project:{details,details_text,copy_details}`.
  - Name and folder stay as typed. Choosing a folder clears the refusal.
  - `create_project` and `attach_project` keep their `Result<String, String>` API; private typed versions feed the classifier.
- `crates/ui-egui/src/new_project_baseline.rs`:
  - `technical_details` is shared as `pub(crate)` with a scenario key. The baseline keys are unchanged.
  - Once applied, the step shows only the result, first: "Version history is ready." with Repository ("Created a new repository at {root}" or the existing-repository line), Branch and Commit. The future-tense plan, file lists and intro are hidden.
  - A `scroll_to_top` flag is set for a new step, a fresh result, a fresh failure and after a readback or Check again. It replaces the animated `scroll_to_confirm_error`, a pub field used only in this file. The failure summary sits directly under the intro, so opening at the top shows it.
- `crates/ui-egui/src/ui_kit/panel.rs`: an opt-in `Window::body_to_top(bool)` sets the `window_body` ScrollArea's `vertical_scroll_offset(0.0)` for that frame. The default is `false`, so other windows don't change.
  - Diagnosis: egui keeps the body's offset under the window ID, so the next step opened scrolled.
  - Animated `scroll_to_me` (the previous mechanism) did not reliably return to the top in this window. Requested on every frame in a debug run, it jumped to -68 and then drifted to -175.
  - Setting the offset directly is deterministic.
- `assets/locales/pending/work-items-project.json`: new en/zh ids `ui.work_items_baseline_repository_created` plus eight `ui.work_items_new_project_*` ids. They are `nested_project` and `nested_repository`, each with a `_beside` variant, `exists`, `exists_beside`, `failed` and `failed_beside`. Both locales have 57 ids with the same key set.
  - The zh past tense is "新仓库已创建于 {root}". The first wording, "已在 … 创建新仓库", contained the future-tense string.
  - **Choice:** these ids follow the Work Items en/zh pending convention rather than the guarded `new_project.` family. `locale_ids` would require `new_project.*` ids in ar, he, ja and vi, which were not requested. Those catalogs fall back to English for these refusals; previously they showed the raw English text. Moving the strings into `new_project.*` with four more translations is a localization follow-up.
- `apps/solidcraft/src/assistant_web/new_project_tests.rs`: new tests.
  - `new_project_window_refusals_explain_the_folder_and_keep_the_inputs`, through the real window's Create:
    - Nested project and nested repository in en and zh. Each checks the explanation (the nested-project one includes the `Project::locate` path), that the raw text is hidden until expanded, that Copy is exactly `create(...).to_string()`, that the details collapse again, that name, folder and raw error are kept, and that nothing is created.
    - An existing folder name in en.
  - `new_project_beside_refusals_explain_the_design_folder`: Beside in a subfolder of a repository (en/zh, the same checks) and a design already in a project (en).
  - `an_applied_baseline_shows_its_result_first_at_1024x720`, via the real OK:
    - In en and zh, the ready text, branch and full commit are painted.
    - No future-tense repository line, root-commit line or intro appears.
    - The `baseline_applied`, `baseline_branch` and `baseline_commit_id` rects are inside 1024×720 and above `dialog:footer`.
  - `a_newly_opened_version_history_step_starts_at_the_top` (1024×420):
    - Scroll the first step with wheel events, then let egui's smoothed wheel input run out (60 frames) and send `PointerGone`.
    - Close and reopen with `new_project_baseline::open`; the intro returns to its original top.
- `SOURCES.tsv`: only the `desktop_sha256` field changed, and only for the three changed files with existing rows. Each old value was verified against the `HEAD` blob and each new value against the file bytes.
  - `assets/locales/pending/work-items-project.json` (`locally-authored`): `d960a7cd…` → `5cf6439ae1ad25c2e0cebeb673884c9dbdd01eb85d73b8f33774086d5615c852`.
  - `crates/ui-egui/src/new_project.rs` (`verbatim`): `ae0d1078…` → `df42ce100b69c441c76649da7bd551bbc3191567ad816d1080d5ba466f4623ae`.
  - `crates/ui-egui/src/ui_kit/panel.rs` (`verbatim`): `b905a726…` → `122384129a18041f96e661e66a14baa279199946160aaaaf854f2a7e00d94eb6`.
  - Both `verbatim` rows already differed from their frozen hash before this round. I kept the branch's existing convention for first-party files changed by Work Items work (hash refreshed, disposition unchanged). `SOURCES.md` counts its 19 derived files. `new_project_baseline.rs` and the test file have no rows.

### Commands and evidence

Same Cargo prefix (`CARGO_BUILD_JOBS=8`, `RUST_TEST_THREADS=3`) and `desktop/` working directory. Logs are in the ephemeral session scratchpad, named `r2-*.log`.

RED 1: tests only, `cargo test --locked -p solidcraft --bin intcad -- new_project_tests`. Exit 101.

```text
error[E0433]: cannot find `Refusal` in `new_project`        (x5)
error[E0609]: no field `refusal` on type `&NewProject`        (x5)
error: could not compile `solidcraft` (bin "intcad" test) due to 10 previous errors
```

RED 2 added a throwaway stub (`Refusal`, and `refusal` always `None`; no behavior). Exit 101:

```text
test …::a_newly_opened_version_history_step_starts_at_the_top ... FAILED      (a new step starts at the top: 54 vs -324)
test …::an_applied_baseline_shows_its_result_first_at_1024x720 ... FAILED      (en: no plan in the future tense once applied (`Create a new repository at …/Applied`))
test …::new_project_beside_refusals_explain_the_design_folder ... FAILED      (left: None, right: Some(NestedRepository))
test …::new_project_window_refusals_explain_the_folder_and_keep_the_inputs ... FAILED   (left: None, right: Some(NestedProject(…/Outer)))
test result: FAILED. 33 passed; 4 failed; 0 ignored; 0 measured; 409 filtered out
```

The stub was reverted with `git checkout`. During GREEN:

- The first implementation used animated `scroll_to_me`, and the scroll test still failed (54 vs -324). A debug run (prints removed afterwards) showed input time advancing but no reliable move to the top. That led to `Window::body_to_top`.
- The scroll test then exposed residual smoothed wheel input from its own synthetic wheel events (54 vs 14 with the window rect unchanged). The test now waits that input out and removes the pointer.
- The final scroll test was re-proved RED by temporarily passing `body_to_top(false && to_top)`. Exit 101 with `a new step starts at the top: 54 vs -324`, `0 passed; 1 failed`. The change was then restored.

GREEN (same command, final content). Exit 0, no warnings:

```text
test …::a_newly_opened_version_history_step_starts_at_the_top ... ok
test …::an_applied_baseline_shows_its_result_first_at_1024x720 ... ok
test …::new_project_beside_refusals_explain_the_design_folder ... ok
test …::new_project_window_refusals_explain_the_folder_and_keep_the_inputs ... ok
test result: ok. 37 passed; 0 failed; 0 ignored; 0 measured; 409 filtered out; finished in 6.98s
```

Other checks on the final content:

- `cargo test --locked -p solidcraft-ui-egui --test locale_ids` exited 0 with `7 passed; 0 failed`.
- `cargo test --locked -p solidcraft-ui-egui --test notice_words --test web_text_order --test dfm_review` exited 0. `dfm_review` 5 passed, `notice_words` 4 passed, `web_text_order` 13 passed.
- The ui-egui lib unit tests still cannot compile at this base (`predict_tests.rs` is missing). The substitute merged-catalog script found 2 build outputs with the new ids and 0 mismatches over 57 ids per locale, and no text says "tested" or "测试".
- Full `cargo test --locked -p solidcraft --bin intcad` exited 101 with `443 passed; 3 failed`. The failures are only the three known ones: `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`, `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on` and `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`.
- From the Client root, `python3 -B tests/test_product_attribution.py` ran 14 tests, OK, exit 0.
- `python3 -B desktop/tools/verify_vendor_notices.py --check` reported `OK: 27 notice files, all hashes and embedded substrings verified; NOTICE-BUNDLE.md sha256=2b255b08…`, exit 0.
- `git diff --check` exited 0. The `SOURCES.tsv` word diff shows three hash fields.

### Self-review

- **Shared kit change.** `body_to_top` is opt-in and used only by this step, so other `ui_kit::Window` users are unchanged. It sets the offset for one frame. The flag is cleared after `show` unless egui will discard the pass, and only then can `confirm`, a failure or a readback set it again.
- **Removed field.** Dropping the pub `scroll_to_confirm_error` field changes this crate's API. A repository-wide search found no other use.
- **Refusal accuracy:**
  - The nested-project path in the explanation comes from `Project::locate` on the typed folder, the same function `create` uses.
  - The nested-repository explanation names no path, because the `.git` observation can differ from Git's own discovery (for example, with `GIT_DIR`, ceiling directories or a `.git` that is not a repository).
  - An unreadable `.git` is an `Io` refusal and gets the generic explanation.
- **Other refusals.** A name refused under `Invalid { file: "project" }` without a nested folder, a missing design file, a failed save and Windows path spelling all get the generic Create or Beside explanation plus Technical details.
- **`TargetExists` beside a design** means a `.intcad` or `.intcad.new` with no manifest. It gets the `exists_beside` text.
- **Not covered by tests:**
  - The identity-only applied result. The identity form closes on success, as before, so this is the only path where `draw_applied` shows `identity_saved`.
  - The applied view for an existing repository, which uses the existing-repository line.

### Untested window cases, in addition to those above

- Real Linux and Windows windows for every refusal above in both languages, including Windows path spelling, long paths in the explanation, and Chinese line breaking around paths.
- The applied view at DPI scales other than 1.0 and window sizes other than 1024×720, and the identity-only result.
- Opening at the top across a real New Project → baseline transition, and with real (not synthetic) wheel or trackpad input.

SHA: `30c02256e90ff688c44caa8adfe9dfa7399f9d40`

## Fix round 3 — inventory dispositions, Chinese checks proven

**DONE** — new commit `035fddcc299029e2600e3608a2b426e3ca771aed` on `30c0225` (no amend), tree `a19ae51c1f24f18ba6874fce45090b23d5dc7a32`. Clean worktree; no push, no CI, no GUI or VM. The branch is two commits ahead of `origin/fix/v014-project-setup` (`+2 -0`) and was not pushed. The upstream #145 head was rechecked read-only after the commit and is still `298e46a`. Only `desktop/SOURCES.tsv` and the test file changed; there is no product-code change.

### Changes

- **I1** (`desktop/SOURCES.tsv`). Rows 531 (`crates/ui-egui/src/new_project.rs`) and 673 (`crates/ui-egui/src/ui_kit/panel.rs`) move from `verbatim` to `derived`. Each rights basis gains a note in D1's style:
  - `new_project.rs`: "; v0.1.4 project setup recovery (#170, #177): New Project refusals explained in en/zh from the error variant and folder, raw text behind Technical details".
  - `ui_kit/panel.rs`: "; v0.1.4 project setup recovery (#170, #177): opt-in Window::body_to_top opens a window body at its first line".
  - The SHA-256 values from round 2 are unchanged. `SOURCES.md` is not edited (its count was already stale at `298e46a`), and other pre-existing mismatched `verbatim` rows are left alone.
- **M2** (`apps/solidcraft/src/assistant_web/new_project_tests.rs`). A new `Words(language)` helper replaces every `Locale::for_language(language)` lookup inside the en/zh loops. In `zh`, `text` and `format` first assert that the Chinese result differs from the English one. `Locale::text` falls back to English, so a missing translation used to compare English with English and pass.
  - English-only lookups still use `Locale::for_language("en")`.
  - Ids now proven to have Chinese text where the tests check Chinese:
    - New Project refusals: `ui.work_items_new_project_nested_project`, `…_nested_repository`, `…_nested_repository_beside`.
    - Applied result: `ui.work_items_baseline_applied`, plus the hidden future-tense `…_repository_create`, `…_create` and `…_intro`.
    - Interrupted state at 1024×720: `…_confirm_interrupted`, `…_readback`, `…_details`, `…_copy_details`, `…_name`, `…_email`.
    - Finished readback: `…_confirm_finished`, `…_confirm_read_back`.
    - Refused preview: `…_preview_failed`.
    - Git guidance: `…_install_windows`, `…_install`, `…_git_versions`, `…_git_outdated_windows`, `…_git_outdated`.
  - Ids the tests do not check in Chinese, and so are not proven here: `…_readback_failed`, `…_identity_finished`, `…_confirm_refused`, `…_check_again`, `…_install_link`, `…_folder`, `…_repository_created`, and the New Project `…_nested_project_beside`, `…_exists`, `…_exists_beside`, `…_failed` and `…_failed_beside`. Each has a distinct zh entry in the pending file, but no test proves it. A follow-up could assert zh ≠ en for every id in `work-items-project.json`.

### Commands and evidence

Same Cargo prefix and `desktop/` working directory. Logs are in the ephemeral session scratchpad, named `r3-*.log`.

1. **Gap shown.** With the test file as committed in round 2, I temporarily removed the zh entry `ui.work_items_new_project_nested_repository` from the pending file. `cargo test --locked -p solidcraft --bin intcad -- new_project_tests::new_project_window_refusals` exited 0 with `1 passed`. The Chinese check passed on English text.
2. **RED.** I added `Words` and kept the zh entry removed. `cargo test --locked -p solidcraft --bin intcad -- new_project_tests` exited 101:

   ```text
   test …::new_project_window_refusals_explain_the_folder_and_keep_the_inputs ... FAILED
   assertion `left != right` failed: zh: `ui.work_items_new_project_nested_repository` has no Chinese text; the window would show English
   test result: FAILED. 36 passed; 1 failed; 0 ignored; 0 measured; 409 filtered out
   ```

3. **GREEN.** I restored the pending file from its backup, and `git diff --quiet` confirmed it is byte-identical to `HEAD`. The same command exited 0 with no warnings: `test result: ok. 37 passed; 0 failed; 0 ignored; 0 measured; 409 filtered out`.

Other checks on the final content:

- `cargo test --locked -p solidcraft-ui-egui --test locale_ids` exited 0 with `7 passed; 0 failed`.
- From the Client root, `python3 -B tests/test_product_attribution.py` ran 14 tests, OK, exit 0.
- `python3 -B desktop/tools/verify_vendor_notices.py --check` reported `OK: 27 notice files, all hashes and embedded substrings verified; NOTICE-BUNDLE.md sha256=2b255b08…`, exit 0.
- `git diff --check` exited 0. The `SOURCES.tsv` word diff shows only the two disposition fields and the two rights-basis notes.
- The full host suite was not rerun, because no non-test code changed. Round 2's run on the same product code was 443 passed with the 3 known failures.

SHA: `035fddcc299029e2600e3608a2b426e3ca771aed`
