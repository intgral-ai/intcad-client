# R26 — a design cannot be saved or recorded into the project's own Work Items data

Small, separate task found by the R23 closing re-review; not caused by R23 and equally
reachable signed in. Same implementer, same checkout
(`/home/hyjing/Code/intgral/intcad-client-wi-p2t3`, branch `feat/work-items-r23`, clean
at `22c3dc0a85d85224c5e08ab2a0da6eb3102a8069`; commits go on top and are reviewed as
their own range). Logs `r26-*.log`; section "R26" appended to `r23-report.md`.

## Finding (verbatim)

**P2 — Signed-out Save As can commit into the Work Items store.** On a clean, baseline-bearing task checkout, Save As JSON into its item’s event directory. The recorder accepts valid CAD JSON there: the path check excludes caches and Git internals, but not Work Items metadata. The commit advances the task branch with a non-event file that the event reader attempts to parse. Reject reserved metadata destinations before saving and again before adoption (`desktop/crates/ui-egui/src/toolbar.rs:962–977`; `desktop/crates/project/src/work_items/action.rs:1221–1228,1438–1455,1767–1795`; `desktop/crates/project/src/work_items/store.rs:766–785`).

Controller check at 22c3dc0: `Store::events_at` (`store.rs:766-785`) lists every blob
under the item's event directory and returns `parse_event(&bytes)?` for each, so one
stray file committed there makes that item's events unreadable. The cause is the
destination, not the account state.

## Ruling (owner's instruction: keep it simple)

One rule, one predicate, defined once in the project layer next to the existing
recordable-path check: **the project's own Work Items data is not a place for designs.**
Whatever directories the store reserves in a checkout (take them from the store's own
constants — item/event directories and any other store-owned tree — do not hard-code a
second list) are refused:

1. by the recorder — both record forms (`snapshot_saved` / `record_saved`,
   `record_current`) never adopt a path inside them, with the existing typed "this
   file is not part of what gets recorded" class rather than a new one if one fits;
2. by the save-destination guard the window already has for Save / Save As (the one
   that returns a plain reason before a save starts) — a destination inside them is
   refused before anything is written, with plain EN/ZH wording that names no
   directory internals ("Choose another folder: this one holds the project's own
   records" — new key in a pending overlay; no Git terms).

No new machinery beyond that predicate and its two callers. Do not change how events
are read.

## Tests first

Real fixture with a baseline and one item: Save As (design format and JSON) into the
item's event directory and into each other reserved tree → refused before writing,
nothing on disk, project byte-identical, plain reason in EN and ZH; calling the
recorder directly with such a path → not adopted, refs unchanged, the item's events
still read; a legitimate Save As elsewhere in the project still saves and records;
case and trailing-dot/space spellings of the reserved names are refused on every
platform (reuse the existing component normalisation). Tests-only commit, RED on that
clean commit, then the fix.

## Checks and handoff

Focused suites you touch (one per cargo invocation): `record_`, `tickets_`,
`assistant_web::goal_tests`, `assistant_web::work_items_record_tests`,
`cargo test -p intcad-project` with and without `--features test-support`, ui-egui
`locale_ids` / `notice_words` / `web_text_order`, clippy on `intcad-project --tests`,
wasm check; whole host once at the end, failures by name against the expected four
(#174's keyring flake, if it appears, is named and not counted). First line of every
log = SHA of a clean committed tree, last line `EXIT=<n>`; SOURCES hashes last and
alone. No subagents, other checkouts, push, merge, CI, GUI or intcad-e2e. Return:
status, commits, one-line test summary, concerns.
