# F3 — final-review fixes: version-history step, wording, catalog hygiene

From the whole-branch final review at `635513fa`. Findings verbatim:
`final-review-findings.md` (IDs below); rulings: `final-review-rulings.md`. Owner's
standing instruction: keep the engineering simple.

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-botfix` only (clean on
`feat/work-items-r24`). Create `feat/work-items-f3` at
`635513fa833e1b7ece626d32aaa297a82e843667`. Target
`/home/hyjing/Code/intgral/.dev/work-items-botfix-target`, `CARGO_BUILD_JOBS=4`,
`--manifest-path desktop/Cargo.toml --locked --offline`.

Fence: three other tasks run elsewhere. Yours: `desktop/crates/ui-egui/src/new_project_baseline.rs`,
`new_project.rs`, their tests in `new_project_tests.rs`, the locale overlays
`desktop/assets/locales/pending/work-items-*.json`, `crates/ui-egui/tests/locale_ids.rs`,
`crates/project/src/work_items/situation.rs` (spelling only), `desktop/SOURCES.md`.
Not yours: `tickets.rs`, `save_job.rs`, `work_items_record.rs`, `store.rs`, `action.rs`,
and every `.tsx` / `host.ts` file (another task edits the page — if a key you remove or
reword is used by a `.tsx` file, list it in the report instead of editing the page).

## Items

1. **C8 + A2-10 (P2) — the step that is opened from Tickets still has exactly one next
   step.** You own `dialog_step` / `assert_dialog_step` (#170). Since then a check was
   added outside it: when the form was opened from Tickets and the person signs out, or
   the Tickets session it belongs to is gone (`from_tickets`, activation), the sentence is
   overwritten but **Check again** or the install link stays, and a failed activation
   verification can return silently (`new_project_baseline.rs` ~573–593, 655–677).
   Separately, Confirm checks the activation but not whether another write now owns the
   project (~701); the owner fact is `crate::tickets` / `work_items_record::owner_reason`
   (read-only use; do not change it). Make these states of the same step selector:
   signed out → one sentence, the existing sign-in wording, Close only; stale session →
   the existing "no longer belongs to the active Tickets session" sentence, Close only;
   another write running → the existing owner-wait reason, Confirm disabled, it returns
   when the owner is gone. Never a silent return. File → New Project (not opened from
   Tickets) is unchanged for a signed-out person. `assert_dialog_step` covers each new
   state; tests in EN and ZH.
2. **C1, window half (P1) — the result sentence describes what was attempted.** After
   project files were added to existing history and the first readback failed, **Check
   again** replaces the plan and the window then says "The first version is saved."
   Keep which operation was attempted (first version vs. project files added) across
   Check again, and say that one. Another task makes the project layer refuse to report
   "ready" while the file state lags the saved version; do not touch `store.rs` — only
   make sure the window shows "ready" from what the project layer reports after the
   re-check, not from the earlier plan. Test: attempted = project files, readback fails,
   Check again → the project-files sentence.
3. **C10, the parts taken.** (a) "push" / "推送" in `work-items-read-only.json` (lines
   ~30, 41–43, 89, 100–102): reword in plain terms (nothing is sent anywhere / stays on
   this computer — read the keys' use first) and add the word in both languages to the
   rule in `locale_ids.rs` so it cannot come back; (b) `work-items-contribution.json`
   lines ~15 / 33: EN is an instruction, ZH a completed action — make them say the same
   thing (find which is right from where the key is shown); (c)
   `work-items-project.json` ~42 / 116: "Not now" is translated "Don't create now" though
   the same button serves the name-and-email-only form — a ZH that fits both.
   Not taken (stay on the printed allow-list until the new panel replaces those views):
   "Detached … read-only", "Committed blob" and the other `DEFERRED_KEYS`.
4. **C11, the cheap parts.** `situation.rs` ~132–134 spells the product "Intcad" in both
   languages → "IntCAD". The four keys the reviewer found unused
   (`work_items_contribution_refused`, `work_items_record_recovery_error`,
   `work_items_error_incomplete_next`, `work_items_requirement_unavailable`): confirm by
   grep over Rust and page sources; remove those that nothing references; leave any that
   is referenced and say where.
5. **C12, the doc line.** `desktop/SOURCES.md` ~120–139 lists the pending overlays but
   omits five (`discard`, `errors`, `guards`, `notice`, `signed-out`) and the fact that
   the signed-out overlay carries six languages. Complete the list.

## Process and checks

Tests first where behaviour changes (items 1, 2): tests-only commit, RED on that clean
commit, then the change. First line of every recorded log = SHA of a clean committed
tree, last line `EXIT=<n>`; logs `f3-*.log`, report `f3-report.md` in
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/` (final EN/ZH table of every
string changed). One host suite per cargo invocation: `new_project_`, `tickets_`,
`prefs_`; ui-egui tests `locale_ids`, `notice_words`, `web_text_order`;
`cargo test -p intcad-project` both modes (`page_error_summary` included); wasm check;
bundle `--check` (if removing or rewording a key changes the bundle, regenerate it in
its own commit); `python3 tests/test_product_attribution.py`; whole host binary once,
failures by name (expected exactly the three long-known ones; #174's keyring flake named
separately). `desktop/SOURCES.tsv` hashes last and alone. No subagents, other checkouts,
push, merge, CI, GUI or intcad-e2e; never hand-edit `dist/`. Return: status, commits,
one-line test summary, concerns.
