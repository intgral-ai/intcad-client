# R24 — New Project refusals say what to do, in the person's language, chosen by type

Source: the v0.1.4 preparation team's updated handoff (items 4d and the new commits on
draft PR #177 `30c02256`, `035fddcc`; one comment-only commit on draft PR #176
`d61e420a`). Those PRs cannot merge as they are (they target the pushed #145 head
`298e46a`; the branch has moved a long way). You already ported the first half of #177
onto our `dialog_step` design (R20). This is the second half.

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-botfix` only, branch
`feat/work-items-r24`, clean at `7f6bb719a95ccc087c10b924a818beaf00e58643` (the main
line: recovery rules, result notices, reload, New Project dialog step, old-Git refusal,
error wording, sign-in guard, owned test folders). Private target
`CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-botfix-target`,
`CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`. The PR
commits are readable in this repository as `30c02256`, `035fddcc`, `d61e420a`
(`git show <sha>`); read them as a reference, do not cherry-pick blindly.

Fence: another task (R23) is editing `new_project_baseline.rs` (a sign-out check on
confirmation for forms opened from Tickets), `tickets.rs`, `save_job.rs`,
`account/mod.rs` and the Tickets page sources in a different checkout. Keep your
changes in `new_project_baseline.rs` small and local; do not touch the others.

## The defect on our branch (verified at 7f6bb71)

`desktop/crates/ui-egui/src/new_project.rs:108-129`: when Create or "add project files
beside this design" is refused, the window shows the project layer's English error
text verbatim (`dialog.error = Some(error)` → `ui_kit::Text::Report("error", …)`), in
every language. That breaks two standing rules: errors speak plain language in the
person's language with the next step, and raw error text stays behind Technical
details.

`ProjectError` (`desktop/crates/project/src/project/mod.rs:77`) distinguishes only
`TargetExists` and `AlreadyInProject`; "inside another project", "inside a folder that
already has version history" and bad names all arrive as `Invalid { file: "project" }`.
The PR works around that by inspecting the disk after the refusal, which can choose
the wrong explanation (broken `.git`, symlinks, another filesystem).

## Required behaviour

1. **Typed refusals in the project layer.** The create / attach entry points return a
   typed reason for each refusal a person can act on: the folder already exists; the
   chosen place is inside another IntCAD project (carry that project's folder); it is
   inside a folder that already has version history that is not this project's (carry
   that folder); the design is already in a project; the name is not usable (carry
   which rule); and "other" with the raw text. Decided where the refusal is decided,
   from the same facts — the UI never re-derives the reason from the disk or from text.
   Existing callers (CLI, tests) keep their messages or get equivalent ones.
2. **The window explains by type**, in EN and ZH, with the next action, keeps the typed
   name and folder, and puts the raw text behind the same collapsed, copyable
   Technical details control the version-history step uses (share it; scenario targets
   named per step as the PR does). One explanation at a time; the single-next-step rule
   of the dialog (`dialog_step`, `assert_dialog_step`) keeps holding.
3. **Wording.** New keys in `desktop/assets/locales/pending/work-items-project.json`
   (EN and ZH), no existing key changed in meaning. **No Git terms in what the person
   reads**: the PR's strings say "Git repository" / "Git 仓库" and "repository"; ours
   must not. Say what it means for them, e.g. "This folder is inside another folder
   that already keeps its own version history ({folder}). Choose a folder outside it."
   The vocabulary scan in `tests/locale_ids.rs` must cover the new keys by rule, with
   no new allow-list entry. The product name is written as the catalog writes it
   elsewhere (check: "IntCAD", not "Intcad").
4. **After a successful baseline the step shows the result first** (ready; where; the
   name of the line of work; the saved point), not the plan in the future tense, and
   it is visible at 1024×720 in both languages; a new step, a fresh result and a fresh
   failure open the body at its first line. Port this from `30c02256`
   (`draw_applied`, `scroll_to_top`, `body_to_top`), adapted to our dialog-step owner.
   The same no-Git-terms rule applies to anything it adds to the main body; ids and
   hashes belong in Technical details or in the existing mono rows the step already
   has — do not add new raw identifiers to the body.
5. **Chinese checks that can fail** (`035fddcc`): every lookup the setup tests make in
   Chinese first asserts that the id has Chinese text different from its English
   text, so a missing translation no longer passes through the English fallback.
   Apply to the New Project and baseline tests, including the ones R20 added.
6. **Comment-only correction** (`d61e420a`): which builds could have stored
   `part_tickets: false` (v0.1.3 has no such field; only unreleased builds from 28
   November 2026 on). Apply the corrected comments in `prefs.rs` and
   `prefs_tickets_tests.rs`; no behaviour change.

## Tests first

Real fixtures, exact outcomes, both languages: each typed refusal from the project
layer (unit tests where it is decided: nested project, folder with other version
history at and above the target, existing folder, design already in a project, bad
name, an I/O failure as "other"; a broken `.git` file and a symlinked parent must not
be misclassified); host tests driving the window for each refusal (explanation text by
key in EN and ZH, name and folder kept, raw text only inside Technical details,
exactly one next step); applied-result-first; the Chinese-differs assertion. Tests-only
commit, RED on that clean commit, then the fix.

## Checks and handoff

One host suite per cargo invocation: `new_project_`, `prefs_`, `tickets_`, `record_`,
`assistant_web::goal_tests`; `cargo test -p intcad-project` with and without
`--features test-support`; `solidcraft-ui-egui` tests `locale_ids`, `web_text_order`,
`notice_words`; clippy on `intcad-project --tests -D warnings`; wasm check of
`solidcraft-ui-egui`; CLI check; `python3 tests/test_product_attribution.py`; whole
host binary once at the end with failures listed by name (expected: exactly
`nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`,
`msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`,
`viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`).
First line of every recorded log = SHA of a clean committed tree, last line
`EXIT=<n>`; logs `r24-*.log` and report `r24-report.md` in
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/`. `desktop/SOURCES.tsv`:
changed files' working hashes recomputed in a last commit of their own; a `verbatim`
row whose bytes now differ from its source hash becomes `derived`. No page source or
`dist/` change is expected; never hand-edit `dist/`.

No subagents, other checkouts, push, merge, CI, GUI or intcad-e2e. Report: the typed
variants and where each is decided; the EN/ZH strings as a table; what was ported from
each PR commit and what was deliberately not, with the reason; anything the PR's disk
inspection handled that typed errors do not. Return status, commits, one-line test
summary, concerns.
