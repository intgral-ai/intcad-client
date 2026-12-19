# R24 — New Project refusals explained by type; baseline result first

Base `7f6bb719a95ccc087c10b924a818beaf00e58643`. Work only in
`/home/hyjing/Code/intgral/intcad-client-wi-botfix`, branch `feat/work-items-r24`.

## Commits

| Commit | Purpose |
|---|---|
| `223b8cfa` | Tests only: window refusals in EN/ZH, folded details, result-first at 1024×720 |
| `bd3d6cdf` | Typed project refusals, window explanation, result-first rows/scroll, locale keys, Chinese helper and the #176 comment correction |
| `870af82` | Inventory hashes only |

## Why

`desktop/crates/ui-egui/src/new_project.rs` showed the project layer's English
refusal text verbatim in every language. The project layer also reported a
folder inside another project, a folder inside another versioned folder, and bad
names as one `Invalid { file: "project" }`, so the window could not choose an
explanation by type.

## Typed refusals and where each is decided

`desktop/crates/project/src/project/mod.rs`:

| Type | Decided at | Data |
|---|---|---|
| `Refusal::FolderExists` | `create` when `root.exists()`; `attach` when `.intcad`/`.intcad.new` exists | none |
| `Refusal::AlreadyInProject { folder }` | `attach` when `Project::locate(design's folder)` finds a project | that project's folder |
| `Refusal::InsideProject { folder }` | `create` when `Project::locate(parent)` finds a project | that project's folder |
| `Refusal::InsideVersionHistory { folder }` | `refuse_nested_repository` after its own `git rev-parse --show-toplevel` (create at/inside; attach above the design's folder) | the folder that keeps version history |
| `Refusal::Name { rule }` | `create`'s name checks (`Empty`, `TooLong { max }`, `PathSeparator`, `UnusableHere`) | which rule, with `max` when too long |
| `Refusal::Other` | every other `ProjectError` variant, including I/O and a `.git` that cannot be inspected | raw text is the error's own message |

`ProjectError::refusal()` maps by variant only. The window never reads the disk
or the message text; the raw project-layer text is `error.to_string()`.

Existing callers keep the same messages: `InsideProject`, `InsideVersionHistory`
and `Name` use the same `{file}: {message}` sentences as the previous `Invalid`
variants; `AlreadyInProject` now names the located project folder instead of the
design's folder. CLI and host callers still receive `Result<String, String>`.

`create_saved` still turns a failed design save into `Other` (the new folder is
removed), and a design file that does not exist is `Other` with its own text.

## Window

One sentence from `explanation` (`new_project.rs`), chosen by `Refusal` and the
mode (Create or beside a design). The typed name, chosen folder and mode stay.
The raw text is under the same collapsed, copyable Technical details control the
version-history step uses (`new_project_baseline::technical_details`, published
as `dialog:details:new_project`, `…:details_text`, `…:copy`). One explanation at
a time; no other next-step sentence. The project window's Create/Cancel/Choose
controls are unchanged.

| Key | EN | ZH |
|---|---|---|
| `ui.work_items_new_project_inside_project` | This folder is inside the IntCAD project at {folder}. Choose a folder outside it. | 此文件夹位于 IntCAD 项目 {folder} 内。请选择该项目以外的文件夹。 |
| `ui.work_items_new_project_inside_project_beside` | This design is already in the IntCAD project at {folder}. Close this window and keep working in it. | 此设计已位于 IntCAD 项目 {folder} 内。请关闭此窗口，继续在该项目中工作。 |
| `ui.work_items_new_project_inside_version_history` | This folder is inside another folder that already keeps its own version history ({folder}). Choose a folder outside it. | 此文件夹位于另一个已保存自身版本历史的文件夹（{folder}）内。请选择该文件夹以外的文件夹。 |
| `ui.work_items_new_project_inside_version_history_beside` | The folder holding this design is inside a larger folder that keeps version history ({folder}). Save the design at that folder's top level or in a folder outside it, then try again. | 此设计所在的文件夹位于一个更大的、已保存版本历史的文件夹（{folder}）内。请将设计保存到该文件夹的顶层或该文件夹以外的位置，然后重试。 |
| `ui.work_items_new_project_folder_exists` | A folder with this name already exists in the chosen folder. Choose another name or folder. | 所选文件夹中已有同名文件夹。请换一个名称或文件夹。 |
| `ui.work_items_new_project_folder_exists_beside` | This design's folder already has unfinished project files (.intcad). Move or remove them, then try again. | 此设计所在的文件夹中已有未完成的项目文件（.intcad）。请移走或删除后重试。 |
| `ui.work_items_new_project_name_empty` | Enter a name for the project. | 请输入项目名称。 |
| `ui.work_items_new_project_name_too_long` | The name is too long. Use at most {max} characters. | 名称过长。请最多使用 {max} 个字符。 |
| `ui.work_items_new_project_name_separator` | The name cannot contain “/” or “\”. | 名称不能包含“/”或“\”。 |
| `ui.work_items_new_project_name_unusable` | This name cannot be used on this computer. Choose another name. | 此名称无法在此电脑上使用。请换一个名称。 |
| `ui.work_items_new_project_failed` | The project could not be created. See Technical details for the reason, then change the name or folder and try again. | 无法创建项目。请在“技术详情”中查看原因，修改名称或文件夹后重试。 |
| `ui.work_items_new_project_failed_beside` | Project files could not be added beside this design. See Technical details for the reason, then try again. | 无法在此设计旁添加项目文件。请在“技术详情”中查看原因，然后重试。 |

No sentence names Git; the vocabulary scan in `tests/locale_ids.rs` covers these
keys by rule (they are in `work-items-project.json`), and no key was added to
`INSTALLATION_KEYS` or `DEFERRED_KEYS`.

## Applied result first

`new_project_baseline.rs` draws a successful baseline as: **Version history is
ready.**, a Folder row (the chosen folder), a **Line of work** row (the branch
name, mono), and a **Saved point** row (`The first version is saved.` or `The
project files are saved as a new version.`). Branch and commit ids stay in the
folded details. `dialog_step` remains the only owner of summary and next step;
`dialog_step`'s priority and `assert_dialog_step` are unchanged. A new step or a
fresh result sets `scroll_to_top`, which scrolls the first drawn line to the top
(guarded against discarded passes). Failure scrolling keeps the existing
`scroll_to_confirm_error`.

New keys `ui.work_items_baseline_folder`, `…_result_line`, `…_result_saved`,
`…_result_first`, `…_result_project_saved` (EN/ZH): Folder/文件夹,
Line of work/工作线, Saved point/保存点, The first version is saved./初始版本已保存。,
The project files are saved as a new version./项目文件已保存为新版本。.

## Ports from the PRs

- `30c02256`: took the result-first structure (ready, where, line of work, saved
  point), the shared Technical details control with per-step scenario names,
  open-at-first-line for new steps and fresh results, and typed explanation
  instead of the English text. Did **not** take its disk inspection
  (`classify_create`/`classify_attach` checking `Project::locate` and `.git`
  after the refusal), because the reason is now decided in the project layer.
  Also did not take its separate readback/confirmation model or its exact
  capitalization/wording; its strings say “Intcad”/“Git repository”, which the
  task forbids.
- `035fddcc`: took the `Words` helper: every catalog lookup in Chinese asserts
  the id has Chinese text different from English. Applied to the new window,
  result-first and baseline checks, plus a test that lists the setup ids and
  proves both languages have their own text. The R20 rows compare literal
  Chinese sentences rather than a fallback lookup, so a missing translation
  already fails them; they did not need conversion. Did not take its reliance on
  `painted_text`; this harness reads AccessKit labels.
- `d61e420a`: took the corrected comments in `prefs.rs` and
  `prefs_tickets_tests.rs` verbatim in meaning: v0.1.3 never wrote
  `part_tickets`; only unreleased builds from 28 November 2026 on saved `false`
  by default. No behaviour change.

What the PR's disk inspection handled that typed errors do not: none of the
create/attach refusals. The typed probe runs in the project layer at refusal
time, so a broken `.git` file, a symlinked parent, or another filesystem cannot
be misread as “inside version history”; those surface as `Other` with their raw
text. The type does not re-run after the refusal, so a folder changing
underneath the open window is still explained by the refusal that was decided.

## Tests and RED

Tests-only commit `223b8cfa` on unchanged product:
`r24-red.log` — **55 passed, 2 failed, both behavioral**:
`new_project_window_refusals_explain_by_type_and_fold_raw_details` showed the
raw English project text (no explanation) and the catalog ids for new keys;
`an_applied_baseline_shows_its_result_first_at_1024x720` had no Folder/Line/Saved
rows. The applied test also covers scrolling the tall preview body first, so the
fresh result must return to the top; the base has no such rows and no reset.

Coverage added with the fix (they cannot compile/mean anything before the typed
API and keys exist): `project_refusals.rs` unit/integration cases for every typed
variant, folders at and above the target, a broken `.git`, and a symlinked parent;
`setup_words_have_their_own_chinese_text`; the record/prefs comment tests.
Two test corrections were needed after RED: the explanation placeholder is
`{folder}` (not `{project}`), and attaching a design under a folder that already
holds the project is `AlreadyInProject`, not version history; a separate
versioned folder without project files exercises the version-history refusal.

## Checks

Logs `r24-*.log` in this directory; Cargo used `--manifest-path
desktop/Cargo.toml --locked --offline`, `CARGO_BUILD_JOBS=4`,
`CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-botfix-target`.

| Log | Result |
|---|---|
| `red` | 55/2 behavioral RED on `223b8cfa` |
| `green-new-project` | 58 passed (all `new_project_`, including the 2 RED rows) |
| `green-prefs`, `green-tickets`, `green-record`, `green-goal` | 13, 97, 124 (1 ignored) and 144 passed |
| `green-project`, `green-project-support` | `intcad-project` default and `test-support`; both include the 2 new `project_refusals` cases and page/notice suites |
| `green-ui` | 8 locale, 4 notice and 14 text-order tests passed |
| `green-clippy` | `-D warnings` passed |
| `green-wasm`, `green-cli` | UI wasm check and CLI check passed |
| `bundle` | `build.mjs --check` passed; no page source or `dist/` change |
| `whole-host` | 732 passed, 3 failed, 1 ignored; the three failures are exactly `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`, `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`, `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working` |
| `inventory-final`, `attribution`, `diff-check` | inventory `stale=0 verbatim_changed=0`; 14 attribution tests; clean diff from the base |

`desktop/SOURCES.tsv` was recomputed in its own last commit `870af82` (derived
rows for `new_project.rs`, `prefs.rs`, `project/mod.rs`; the locale overlay row's
working hash). `project_refusals.rs`, `new_project_baseline.rs`, the host test
files and `prefs_tickets_tests.rs` are not indexed rows.

Gaps: Windows-only name rule wording was not exercised (the shared
`component_problem` rule is tested on Linux through a design name); no real
window/visual check and no Windows run. The applied rows' `Line of work` value is
the branch name the baseline wrote; commit ids stay folded.

---

# Closing round

Scope: the P3s the owner took — untrue wording, one test defect, and dead window
copy. No new types or variants.

## Wording (edited in place, same keys)

| Key | EN | ZH |
|---|---|---|
| `ui.work_items_new_project_inside_project` | The project folder would be inside the IntCAD project at {folder}. Choose a folder outside it. | 新项目文件夹将位于 IntCAD 项目 {folder} 内。请选择该项目以外的文件夹。 |
| `ui.work_items_new_project_inside_project_beside` | This design is already in the IntCAD project at {folder}. Close this window and keep working in that project. | 此设计已位于 IntCAD 项目 {folder} 内。请关闭此窗口，并在该项目中继续工作。 |
| `ui.work_items_new_project_inside_version_history` | The project folder would be inside another folder that already keeps its own version history ({folder}). Choose a folder outside it. | 新项目文件夹将位于另一个已保存自身版本历史的文件夹（{folder}）内。请选择该文件夹以外的文件夹。 |
| `ui.work_items_new_project_name_separator` | The name cannot contain “/” or “\”, or be only dots. | 名称不能包含“/”或“\”，也不能只由点组成。 |
| `ui.work_items_new_project_name_unusable` | This name cannot be used in a project that may be opened on Windows. Choose another name. | 此名称无法用于可能在 Windows 上打开的项目。请换一个名称。 |
| `ui.work_items_new_project_folder_exists` | A file or folder with this name already exists in the chosen folder. Choose another name or folder. | 所选文件夹中已有同名文件或文件夹。请换一个名称或文件夹。 |
| `ui.work_items_new_project_folder_exists_beside` | This design's folder already has unfinished project files. Move or remove them (see Technical details), then try again. | 此设计所在的文件夹中已有未完成的项目文件。请移走或删除（见“技术详情”），然后重试。 |

The project's own root and the version-history folder's own root now read
“would be inside”, which is true when `{folder}` is the chosen folder. The
version-history beside string is unchanged: it already says the design's folder
is inside a larger folder.

Raw text: `attach` names the path that actually exists. When only a half-written
`.intcad.new` exists, `ProjectError::TargetExists` carries that path (not
`.intcad`), so Technical details names it; the project test asserts it.

Dead window copy: `ui.work_items_new_project_name_empty` and its `setup_words`
row are gone. `ProjectError::Name { Empty }` stays for the CLI; `refusal()` maps
it to `Refusal::Other` because the window disables Create for an empty name. The
unreachable `(InsideProject, true)` arm is gone; Create is the only route to
`InsideProject`, and the single arm now explains it for either mode. No key is
left unused.

## Tests

- `665e4774` (tests only): the applied-result row now asserts the value
  `ui.work_items_baseline_result_first`; a new project-files case
  (`an_applied_project_files_baseline_shows_its_saved_point`) asserts
  `ui.work_items_baseline_result_project_saved`; `setup_words` gains
  `ui.work_items_baseline_install_link`; the refusal rows gain explicit
  project-root and version-history-root cases. This commit passed on the old
  product (it repaired coverage, not a failing assertion).
- `5344d2cb`: wording, dot names, Windows wording, existing-path raw text, and
  the dead arm/key. Project tests add `.`/`..` as `PathSeparator`, the empty name
  as `Refusal::Other` with the CLI's typed `ProjectError`, and `.intcad.new` in
  the raw path.

## Checks

Logs `r24-fix1-*.log`; each starts with the SHA of a clean committed tree and ends
with `EXIT=`.

| Log | Result |
|---|---|
| `tests` | 59 `new_project_` passed on the tests-only commit (coverage repair) |
| `new-project` | 59 passed after the fix, both languages, both root rows |
| `ui` | 8 `locale_ids`, 4 `notice_words`, 14 `web_text_order` passed |
| `project`, `project-support` | 14/2/18/80/68/17/1 and the `test-support` variants passed |
| `whole-host` | 733 passed, 3 failed, 1 ignored; exactly the three long-known failures (`msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`, `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`, `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`); `keyring_store::…account_namespace…` passed, no #174 flake |
| `inventory`, `attribution`, `diff-check` | gates at the final commit |

`desktop/SOURCES.tsv` recomputed in its own last commit `5e9c2197` for
`new_project.rs`, `project/mod.rs` and the locale overlay.

Final commit: `5e9c2197`. Gaps unchanged: no Windows run or real window; the
Windows-only reserved-name rule is covered through the shared rule on Linux.
