# Plan 2 Task 3 — integrate the final-reviewed #145 foundation into the agent-first branch

Plan: `2026-12-12-agent-first-plan-2-window-route.md`, Task 3 and **both** "Controller
notes" sections at the end (they bind this task). Read the plan's Global Constraints too
(the line "Keep Tickets off by default" is superseded: Tickets is shown by default since
the owner's decision of 12 December; it already is on the foundation).

## Revisions

- Agent branch: `feat/work-items-agent-first` at `f35365dba1e238584957dc056154d3ae4cff0a2b`
  (pushed), checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, clean.
- Foundation (#145, final review passed; full suite green; real-window retest running):
  `43c57e2e8b30dd3007279ad133f1fb4aef076d83` (branch `feat/work-items-desktop-actions`
  in the actions checkout — read it with `git show` / merge it; never edit that checkout).
  If the real-window retest changes #145, the merge is replayed onto the new head with
  rerere; record your resolutions so that is mechanical.
- Rehearsal of the same merge on an earlier foundation (`b06959f`):
  branch `rehearsal/p2t3-foundation` at `709f3df`, report
  `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p2-3-rehearsal-report.md`
  — 27 textual hunks in 9 files, every resolution, the semantic conflicts, the ruling on
  the lost acknowledgement (keep foundation's `Recorded` after a fresh bounded read), and
  the replay hotspots. Reuse it; the foundation has moved a long way since (recovery
  admission, sign-in boundary, read-only panel, typed refusals, reserved record folders,
  portable names, writer checks inside publication jobs, reread counter), so expect new
  hunks in `tickets.rs`, `work_items_record.rs`, `save_job.rs`, `action.rs`, `panel.rs`,
  `panel_goal.rs`, `panel_history_change.rs`, `situation.rs`, the page sources and tests.

## Work

Create a branch `feat/work-items-agent-first-p2t3` from `f35365d` in the t2fix checkout
(do not move `feat/work-items-agent-first`). Target
`CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target`, `CARGO_BUILD_JOBS=4`,
`--manifest-path desktop/Cargo.toml --locked --offline`. Then the Task 3 steps, with these
rules from the controller notes and the rehearsal:

1. `git merge --no-ff --no-commit 43c57e2e…` (foundation as the second parent, as in the
   rehearsal; rerere enabled — it already holds the rehearsal's resolutions). Resolve
   against `plan-1-final-findings.md` and the foundation's final rules. Where the two
   branches implement the same guarantee twice (journal, budgets, recording state,
   publication workers, spawn counters, complete-local-evidence checks), keep ONE — the
   foundation's — and adapt the agent side to it. Commit the merge.
2. Binding checks (controller notes): the `trailers` field in every `panel_goal::Request`
   initializer; `desktop/SOURCES.tsv` as the union of rows with every working hash
   recomputed from the merged bytes (a `verbatim` row whose file changed becomes
   `derived`; no row neither parent has); **no test function defined twice** in
   `tests/work_items_git.rs`, `tests/work_items_commands.rs`,
   `src/work_items/panel_goal.rs` (list `fn` names, fail on duplicates — record the
   check); the agent branch's 20 `.keep()` scratch folders and `PathBuf`-returning
   fixtures converted to the foundation's owning guard (no `.keep()`, `into_path()`,
   `mem::forget` on a scratch folder; guards bound to named variables — the other team's
   `joint-e1a-adaptation.diff` in
   `docs-014-readiness/.superpowers/sdd/2026-12-12-preparation-plan/handoff-attachments/`
   is a reference); keep the agent branch's `signed_in("fixture")` hosts and the
   foundation's rollback assertions; every command the agent branch registers is
   classified in `command::RECORD_COMMANDS` (the test `every_record_command_is_classified`
   fails until it is) — classify by what the handler does, deny by default.
3. Run both branches' existing tests on the merge before any budget change (project crate
   both modes, host groups `tickets_`, `record_`, `assistant_ticket_writes`,
   `assistant_web::goal_tests`, `assistant_web::work_items_record_tests`,
   `assistant_web::work_items_read_tests`, ui-egui `window_work`, `locale_ids`,
   `web_text_order`, `notice_words`, `work_items_recovery_guard`, `account_entry`, MCP,
   the bundle check, attribution with the full-row test, inventory audit, whole host
   once). Record the union of test names per parent vs the merge, both modes, as the
   rehearsal did: no test lost except one explicitly superseded with the reason.
4. Then the remaining Task 3 steps (window budget tests at 12 and 50 items, actual spawn
   counts, batching under the writer-lock fact rule, repeat at simulated 200 ms/spawn),
   tests first as the plan requires.

## Rules

Owner's standing instruction: keep the engineering simple. The foundation's security
and recovery rules are final-reviewed and owner-approved — do not weaken them to make an
agent test pass; if an agent-branch behaviour conflicts with one, keep the foundation's
and list the conflict in the report for a ruling. Tests-only commits before fixes; RED
on that clean commit; first line of every log the SHA of a clean committed tree, last
line `EXIT=<n>`; logs under `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p2-3-*.log`;
report `p2-3-report.md` there (merge parents, hunk table — new hunks vs rehearsal —,
semantic conflicts, rulings needed, test-name union, verification table). One host suite
per cargo invocation. No subagents, other checkouts, push, merge into other branches, CI,
GUI or intcad-e2e; never hand-edit `dist/`.
