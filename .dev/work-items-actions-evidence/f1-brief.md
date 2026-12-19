# F1 — final-review fixes in the project layer

From the whole-branch final review at `635513fa`. Findings verbatim:
`final-review-findings.md` (IDs below); rulings: `final-review-rulings.md`. Owner's
standing instruction: keep the engineering simple — the smallest change that makes each
statement true; no new mechanism where an existing one fits.

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only. Create
`feat/work-items-f1` at `635513fa833e1b7ece626d32aaa297a82e843667`
(`git switch -c feat/work-items-f1`; do not move `feat/work-items-desktop-actions`).
Target `/tmp/opencode/work-items-actions-target`, `CARGO_BUILD_JOBS=4`,
`--manifest-path desktop/Cargo.toml --locked --offline`.

Fence: three other tasks run in other checkouts. Yours: `desktop/crates/project/src/work_items/`
(`action.rs`, `store.rs`, `panel.rs`, `deliver.rs`, `lock.rs`) and its tests. Not yours:
`situation.rs` wording, anything under `desktop/crates/ui-egui/`, `desktop/apps/`,
`desktop/packages/`, locale overlays. If a fix needs a new sentence, reuse an existing
situation; if none fits, say so in the report instead of adding one.

## Items

1. **A1-2 (P1) — a save whose ref update may have landed is never reported "not recorded".**
   Verified at `action.rs` ~2517–2590: `git.update_ref(..)?; published = true;` — an `Err`
   from the update (child killed or timed out after the ref moved) leaves `published`
   false, and the error path restores the index, removes the journal and offers retry.
   Rule: after the update was attempted, decide by reading the ref back — equals the new
   commit → landed (continue as recorded / unverified per the existing verification);
   equals the old value → did not land, roll back as now; cannot be read → keep index and
   journal, report unverified with the existing recovery route. Apply the same rule to any
   sibling in this file that sets a "published" flag only after a fallible ref update
   (list them in the report). Tests with the existing injection hooks: update reports
   failure but the ref moved → not "not recorded", journal kept, recovery settles it with
   no second commit; update fails and the ref did not move → rolled back exactly as today.
2. **A1-3 and the outside-operation half of A1-1 (rated P2 by the controller) — one
   admission check for every write that touches the checkout.** You wrote
   `require_record_checkout_idle` for the two record forms. The same post-lock check
   (no unfinished outside operation; no unfinished earlier Work Items write other than the
   writer's own) runs before anything is written by: a publication to the checked-out
   line (delivery, undo, single-file restore, contribution install), version-history setup
   (`apply_init*`), and recovery itself for the outside-operation part (recovery obviously
   does not refuse its own journal). Writes that only move an item's own records and never
   touch the checkout or its index (comments, definitions, requirements on a line that is
   not checked out) are **not** included — say which functions you classified that way and
   why. One function, called at those places; same typed class and wording as the record
   route. Tests: for each included writer, a pending outside merge with a clean index →
   refused before any object, ref, config or file is written; after it finishes → proceeds.
3. **A1-5 and the project half of C1 (P2) — setup never ends with history ahead of the
   file state, and never says "ready" when it is.** `store.rs` ~536–556: a failure between
   the ref move and the index update leaves the baseline in history and the index at the
   old tree; re-planning then finds nothing to do. Smallest remedy, your choice between:
   (a) order the steps so that an interruption leaves a state the existing plan recognises
   and finishes, or (b) make plan/readback detect "history already has the planned
   baseline, the files on disk match it, the index does not" and finish by aligning the
   index. No new journal. Whatever the window reads to decide "version history is ready"
   must be false until the index matches. Tests: inject a failure at that step for a first
   baseline and for project files added to existing history → the next plan/apply
   completes it; readiness is not reported in between; a later record works.
4. **A1-11 (P2, test first — the finding may not hold).** A new formal delivery while an
   earlier undo/restore left an unresolved archive (the person has not chosen keep /
   restore / discard) and the checkout is clean again: the reviewer says the delivery is
   admitted and the old archive can then neither resolve nor be discarded. Write the test
   on a real fixture. If it reproduces: the hold applies to formal delivery before review
   and again before publication, including a hold represented only by an archive on disk.
   If it does not reproduce, keep the test as a pin and report why.

Not yours (ruled P3, issues): the index-entry half of A1-1, A1-4, A1-6, A1-7, A1-8, A1-9,
A1-10.

## Process and checks

Per item: tests-only commit, RED on that clean commit, then the fix. First line of every
recorded log = SHA of a clean committed tree, last line `EXIT=<n>`; logs `f1-*.log`,
report `f1-report.md` in `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/`.
One host suite per cargo invocation. Final: `cargo test -p intcad-project` with and
without `--features test-support`; clippy `-p intcad-project --tests -- -D warnings`;
host suites `record_`, `new_project_`, `assistant_web::goal_tests`,
`assistant_web::work_items_record_tests`; `tests/page_error_summary`; whole host binary
once, failures by name (expected exactly the three long-known ones; name #174's keyring
flake separately if it appears); `python3 tests/test_product_attribution.py`.
`desktop/SOURCES.tsv` working hashes last and alone. No subagents, other checkouts, push,
merge, CI, GUI or intcad-e2e. Return: status, commits, one-line test summary, per item
"fixed / pinned / could not reproduce", concerns.
