## What changed

With this change, a designer can complete the local Work Items workflow from the desktop window without using Git. It is stacked on #101; the plan is `docs/superpowers/plans/2026-12-10-work-items-desktop-actions.md`.

- **Create a project with version history (T1).** New Project and attaching an existing folder now show a preview, then create the repository and baseline commit. In a repository that already has history, a "project files" commit is created on the current branch instead. If Git has no name and email, a form asks for them and saves them for this repository only. Nested and ambiguous folders are refused before anything is written.
- **Saves are recorded automatically (T2, T3).**
  - Each save of a Work Items design takes a snapshot in the save worker, and a background job commits exactly that saved version. It never writes the design's bytes again.
  - A refused recording shows "Saved, but not recorded" with Retry, Inspect/Recover or the identity action.
  - On reopening a project, "Record now" lists modified tracked designs.
  - Recovery never loses a saved version: if the file on disk no longer holds it, a copy goes to `.git/intcad-work-items/recovery/<action>/saved/<sha256>`.
  - A stale editing lock is recovered automatically when it is certainly stale; otherwise the page offers Recover.
- **Which copy is open, and contributions by person (T4).** The Tickets header names the checkout: a contribution, a shared result, another branch, or detached. Contribution rows show the person's name from the start commit's `IntCAD-Contribution-Label` trailer, and that name survives publication.
- **Start a contribution (T5).**
  - It creates `refs/heads/work/<item>/<uuid>`, a start commit carrying the name, and a separate copy folder. "Open in a new window" launches the normal desktop on that copy.
  - It never overwrites a branch or a non-empty folder, and rollback removes only what this start created.
  - Registered copies can be reopened from their row.
- **Add a volume requirement to a goal (T6).** It writes exactly the item and `requires` link shape that goal closure accepts, so review and closure work from the window. Goals that closure cannot accept are not offered the action.
- **Tickets in Preferences (T7).** Preferences › Layout has "Show Tickets in the right rail". It is off by default, and the third-result editor still forces it off.
- **One identity action.** A typed `GitError::Identity` is passed through every Work Items error. Every write refusal that the page can show offers the same "Set Git name and email" action.

## Safety model

`desktop/crates/project/src/work_items/action.rs` documents the threat model: a project's `.git` or worktree may contain content someone else placed there. Under that model:
- Work Items writes go only to `.git/intcad-work-items/`, Git admin folders of worktrees this app created, and the selected project files.
- Every write refuses symlinks, junctions and other reparse points, uses no-follow opens, and replaces files with a temporary file and a rename.
- Project file contents that can enter a commit are read only through a contained, bounded, no-follow reader.
- A concurrently running hostile process with the user's privileges is out of scope.

## Holds and routes

The Assistant and MCP write holds are unchanged; the MCP `ticket_write_hold` suite passes 4/4. The new native routes are page IPC messages, not Engine commands:
- setup and identity;
- record retry, now, inspect and recover;
- requirement add;
- contribution plan, start and open.

Tests show that none of them is reachable from `engine.execute`, `agent_chat::web::act`, control or MCP. Identity and setup need no sign-in; every write needs a signed-in actor.

## Verification at the candidate (`b591a09`; the head `fe9e552` adds one test-only fix)

| Check | Result |
|---|---|
| `cargo test -p intcad-project`, three consecutive full runs | 365 passed, 21 ignored, 0 failed in each run |
| Host tests (`tickets_ new_project_ record_ contribution_ requirement_ prefs_`) | 106 passed |
| MCP `ticket_write_hold` | 4 passed |
| `locale_ids` / `web_text_order` | 7 / 13 passed |
| `cargo clippy -p intcad-project --tests -- -D warnings` | clean |
| `cargo check -p solidcraft -p solidcraft-cli` | pass |
| Full `cargo test -p solidcraft` | 390 passed, 3 failed |
| Attribution and workflow contract tests | 14 + 16 OK |
| Six headless browser fixtures against the bundled page | 18/18 runs exit 0 |
| `build.mjs --check`, `git diff --check` | pass |
| Windows cross-build (`cargo xwin`, `x86_64-pc-windows-msvc`, release) | pass; no warning from this branch |
| Linux release build (Ubuntu 24.04 container) | pass |

The three full-suite failures are pre-existing and fail by name on `563b914` and `develop`:
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

`fe9e552` only adds `gc.auto=0` and `maintenance.auto=false` to one more test repository and a clone (`work_items_git` 67 passed, clippy clean). Every test repository that commits now sets both before its first commit. Otherwise Git 2.55 can start a detached `git maintenance run --auto` that creates `.git/objects/maintenance.lock` after `commit` returns, and the test's folder removal then fails with `DirectoryNotEmpty`.

Each task had a fresh task review. The branch then had a final broad review, and every round of fixes had a scoped re-review. The save-recording and recovery area went through seven review rounds. Most behavior fixes have a test that failed before the fix. Exceptions: the T1 follow-ups in `93e848e` (refusing a parent folder Git cannot inspect, identity mode without a repository) and some containment tests, which could only be written against new helpers.

`SOURCES.tsv` records the current working SHA-256 of every changed path; no row is stale at `fe9e552`. New EN/ZH strings are in pending overlays `desktop/assets/locales/pending/work-items-{record,copy,contribution,requirement,project,preferences}.json`, and no held locale file is used.

## Not verified yet

- **Windows runtime.** The Windows code compiles in the release cross-build, but it has run only in the #99 acceptance that is in progress now.
- **Real windows.** #99 cases 1–11 are being run on Linux and Windows against the `b591a09` binaries (Linux SHA-256 `43d877f8…`, Windows `aa0d503e…`), with no Git command-line step. Results will be posted on #99, and this PR stays a draft until then.
- **Known limits.**
  - The third-result geometry preview is primitive-only and can fail on sketch-based parts (#99).
  - T14 mass waits for the BM-5 pin (intcad-platform #21).
  - A crash between creating a contribution branch and its worktree leaves an orphan branch row, shown without Open; there is no cleanup action.

Refs #98, #95, #96, #99. Stacked on #101.
