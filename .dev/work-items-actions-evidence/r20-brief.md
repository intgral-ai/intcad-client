# R20 — a Git that is too old must be refused before anything is written (#163, port of #177)

Pre-merge task for PR #145. You work ONLY in
`/home/hyjing/Code/intgral/intcad-client-wi-botfix`, branch `feat/work-items-r20`, clean
at `834ea8ef7d78781940393a093aa690a7ddeb54a1` (`<base>`). Local commits only; no other
checkouts, subagents, push, merge, CI, GUI, `intcad-e2e`, fixture edits. Your commits
will be cherry-picked onto the main branch: keep `desktop/SOURCES.tsv` hash updates in
their own last commit.

## Why

The person using IntCAD does not know Git, but the app needs the Git program on the
computer (2.26 or later). Today, with an older Git:
- `Store::plan_init*` for a folder without version history never checks the version, so
  the New Project preview succeeds;
- `Store::apply_init_with_identity` runs `git init` (creating `.git`) and only then
  `Git::open` enforces the floor (`git.rs` `require_version`, `WORK_ITEMS_GIT`), as an
  untyped `GitError::Repository(text)`;
- the dialog then shows "may have been written… Check again", the re-read maps the
  failure to "This project cannot be used for Work Items", Check again can never
  succeed, a `.git` with no commit stays behind, and nothing tells the person to
  upgrade Git. The command `work_item.init` has the same hole.
Another team's draft PR #177 (revision `8ab9e38`, from the old base `298e46a`; read it
with `git show 8ab9e38:<path>` / `git diff 298e46a 8ab9e38`) solved the dialog half in
its own rewrite of the dialog. That rewrite cannot be merged; its behaviour is to be
ported onto this branch's design. Full comparison, with path:line on both sides and the
strings worth reusing: `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/handoff-177-173-analysis.md`
(Part 1). Read it first.

## Required behaviour

### Project layer (`desktop/crates/project/src/work_items/`)

1. A typed too-old error carrying the found and the required version (e.g.
   `GitError::TooOld { found, required }` surfaced as `StoreError::GitTooOld { .. }`);
   `require_version` returns it instead of text. No caller recognises it by message.
2. It is checked **before any write and before any repository-shaped Git command** in
   `plan_init`/`plan_init_with_paths` and in `apply_init`/`apply_init_with_identity`
   (so before `git init`), for a folder with and without existing history. Every other
   entry point keeps refusing through `Git::open` as today, now typed.
3. `situation.rs`: map it, by type, in both `of_store` and `of_store_read` (and the
   Git-read variants) to a situation of its own with a plain summary and next step
   (install a newer Git, then restart IntCAD), so the Tickets panel too stops saying
   "This project cannot be used for Work Items" for this cause. The found/required
   versions may appear in the sentence; raw text stays in Technical details.
4. `work_item.init_preview` / `work_item.init` (`command/work_items.rs`) return the typed
   refusal and write nothing.

### Dialog (`desktop/crates/ui-egui/src/new_project_baseline.rs`)

`dialog_step` remains the single owner of the next step; `assert_dialog_step` remains
the uniform check. Add one state, **Git too old**, with this priority: unresolved write
outcome > Git missing > **Git too old** > plan/branch state > field validation.
5. Detected at open/reload and re-checked immediately before any write at confirm (the
   state can appear between preview and Create/Save): confirmation is disabled, nothing
   is written, no `.git` appears, and the outcome is "nothing was written" — never
   "may have been written".
6. The step shows the installed version and says to install a current Git and restart
   IntCAD ("restart", not "reopen this step": a running Windows process keeps its old
   environment). On Windows the guidance names Git for Windows and offers the link to
   `https://gitforwindows.org/`, opened only when the person activates it, never
   automatically; other systems get the same steps without the link. Apply the same
   Windows guidance, link and "restart" wording to the existing **Git missing** state.
7. A short note that version history needs Git 2.26 and that recording changes in the
   Work Items panel needs a newer one — take the second number from the code's own
   stricter floor constant (cite it), do not hard-code a number the code does not have.
8. Wording: plain language, EN and ZH. "Git" as the name of the program to install is
   fine. Prefer an instruction a CAD person can follow ("install it with the installer's
   default options, then restart IntCAD") over shell vocabulary; put `PATH` and similar
   hints in Technical details. Reuse #177's strings where they meet this; new or changed
   strings get **new keys** in `desktop/assets/locales/pending/work-items-project.json`
   (remove keys nothing uses any more; prove with `git grep`). Another task is
   concurrently rewording three existing keys there (the plan label/action and the
   detached-checkout instruction) and extending the forbidden-marker list and
   `assert_dialog_step` in `new_project_tests.rs`: do not touch those keys or that list;
   add your rows and tests alongside.

## Tests first (tests-only commit, behavioral RED on `<base>`)

- Project level, with #177's fake old Git (a temp `bin/git` wrapper that prints
  `git version 2.25.9` for `version`/`--version` and otherwise `exec`s the real Git;
  run the assertions in a child test process with `PATH` set to it; Unix-gated is
  acceptable, say so): `plan_init` on a folder without history and on an existing
  repository → typed too-old with found 2.25.9 and the required floor;
  `apply_init_with_identity` given a plan made with a good Git → typed too-old and **no
  `.git` directory, no file created or changed** (compare a directory listing);
  `work_item.init_preview` / `work_item.init` likewise; `situation.rs` mapping for both
  `of_store` and `of_store_read`, plain summary, no raw text outside details. Extend the
  existing `git_open_refuses_a_git_older_than_2_26`.
- Dialog (host tests in `desktop/apps/solidcraft/src/assistant_web/new_project_tests.rs`,
  driving the real dialog, each ending in `assert_dialog_step`): too old at open, folder
  without history and with; too old appearing between preview and Create, and before an
  identity-only Save (nothing written, no `.git`, one next step); too old together with
  an unresolved write outcome (the write outcome owns the step); Git missing vs too old
  (missing owns the step); Windows guidance and link through `ctx.set_os` (no URL
  opened before activation; exactly one opened on activation), and the non-Windows
  variant; EN and ZH; the installed version visible; details collapsed and copyable.
  Port #177's `new_project_outdated_git_disables_confirm_before_any_write` and the
  Windows-link assertions of its `new_project_missing_git_child` in this shape.
- Page/host: opening an existing project with the old Git shows the new situation's
  summary and next step in the Tickets page state, not "cannot be used".
State RED vs coverage for each.

## Checks and handoff

Bash. `CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-botfix-target
CARGO_BUILD_JOBS=4`, cargo `--manifest-path desktop/Cargo.toml --locked --offline`, no
native `--target`. One host suite per cargo invocation (other agents are building; a
failing test outside your area is rerun once in isolation and both results reported).
Logs `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r20-*.log` (clean SHA
first, command, output, real `EXIT=<n>` last). After the fix: `-p intcad-project`
default and `--features test-support`; `crates/project/tests/page_error_summary.rs`
(its exhaustive notices test must cover the new variant); host `new_project_`,
`tickets_`, `assistant_web::goal_tests`, `assistant_web::work_items_record_tests`,
`assistant_web::work_items_read_tests`; ui-egui `--test locale_ids --test web_text_order
--test notice_words`; clippy `-p intcad-project --tests -- -D warnings`;
`cargo check -p solidcraft -p solidcraft-cli`; wasm check; bundle `--check` and the
browser wrapper only if the page bundle changed
(`bash /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/run-browser.sh "$PWD"`);
`python3 tests/test_product_attribution.py`;
`python3 /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/inventory-audit.py "$PWD"`
(`stale=0 verbatim_changed=0`); `git diff --check <base>..HEAD`.
Report `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r20-report.md`: the
typed error and every place it is checked (path:line), callers of
`plan_init`/`apply_init*` and what each now leaves on disk with an old Git, the dialog
state table rows added (how reached, summary, next step EN/ZH, buttons), strings reused
from #177 vs new, what of #177 was deliberately not taken and why, tests RED vs
coverage, commands/results, gaps (Unix-only rows, no Windows run, no real window).
Mention in commit messages what was ported from #177 (`8ab9e38`). Commit in milestones
(tests-only; project layer; dialog; inventory). Clean committed handoff. Return only:
status, commits, a one-line test summary, concerns.
