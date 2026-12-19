# Plan 3 — enablement preconditions (parallel line, before Task 11)

You are an implementer on a Rust + React desktop CAD app's "Work Items" feature. You have no
earlier context: read this file and the files it names. Another implementer is working in a
different checkout on other files; do not touch it.

## Where

- Checkout: `/home/hyjing/Code/intgral/intcad-client-work-items-t11pre`, branch
  `feat/work-items-p3-enablement-pre`, created at `57446022` (clean). Work and commit only here.
  No push, CI, GUI, intcad-e2e, other checkouts, subagents.
- At the checkout root in `bash`:
  `export CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-t11pre-target CARGO_BUILD_JOBS=4`
  (your own target dir — never point at another checkout's target);
  `t() { cargo test --manifest-path desktop/Cargo.toml --locked --offline "$@"; }`;
  no native `--target`. Browser fixtures only if you change the page:
  `b() { bash desktop/packages/assistant-web/tools/work-items-browser/run-browser.sh "$PWD" "$@"; }`
  and the bundle is rebuilt, never hand-edited (`dist/`), as in the plan's "File ownership and
  test cycle" section. New EN/ZH strings only in
  `desktop/assets/locales/pending/work-items-*.json`; update `desktop/SOURCES.tsv` working hashes.
- Plan: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-3-panel.md`
  (Global Constraints; Task 11; the end sections "Product owner decisions 2026-12-13" and
  "Carried in from the Plan 2 whole-branch review"). Agent-first design:
  `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-11-agent-first-work-items-design.md`
  §3, §5, §8. The items below are in
  `/home/hyjing/Code/intgral/.dev/work-items-agent-first/enablement-checklist.md` (lines ~88–121,
  sections "From the Plan 2 closing confirmation, boundary seat", "… integration seat" and
  "From Task 7 fix-3 re-review"); read them there with their context.

## Discipline

- Tests first: a `test:` commit, behavioural RED observed on that clean commit, then the `fix:`
  commit, then rerun on the committed SHA. One test + fix pair per item (or one pair for two
  items that share code). Never amend a commit a log names.
- Logs in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/` named
  `p3-11pre-<item>-<phase>.log`: first line the full tested SHA, last line `EXIT=<n>`, run on a
  clean tree at that SHA.
- Plain words in anything a person sees (no Git terms, ids, refs, hashes, paths, raw errors
  outside collapsed copyable details; EN + ZH).
- Simple engineering: if an item needs a second mechanism or new stored state, stop and return
  the simpler alternative. Every return ends with "Simpler alternatives:".

## Floor (must hold after every commit)

The assistant never weakens or removes a requirement and never chooses for the person; nothing
is closed or delivered without app-measured passes or a person's waiver for the exact candidate
tree; a goal is delivered only through its acceptance page; signed out, the assistant and the
command line cannot write records; the generic write hold and the external MCP hold stay;
production assistant dispatch stays **off** in this line (Task 11 turns it on later).

## Items (tick each in enablement-checklist.md with the fixing commit and test)

1. **Writer recheck at the write boundary** (checklist ~88): close, task publication and save
   adoption recheck the original writer, but delivery creates Git objects before its callback,
   and create / edit and the other generic writes check before the project preflight
   (`project/src/work_items/deliver.rs:384–431`; `ui-egui/src/work_items_session/dispatch.rs:1070–1078`
   — line numbers from an earlier revision; find the current ones). Rule: every write admitted
   for a writer rechecks that writer (signed in, same account, not revoked) immediately before
   its first durable effect (object creation or ref update), using the existing recheck
   mechanism the other writers already use — no second mechanism. Test: sign-out / account
   switch between admission and the write → nothing created, refs unchanged, plain refusal.
2. **A's result stays A's** (checklist ~92): the settlement-failure exception also returns A's
   success after an authority change, and account teardown leaves the chat turn alive
   (`ui-egui/src/control.rs` ~1585–1612, 1638–1673, 2813–2818; `lib.rs` ~1215–1220). Rule: a
   result produced for account A is reported only to A's turn; account teardown ends the chat
   turn (truthful stopped state, no further writes). Test both.
3. **Inspect's typed parse validation** (checklist ~108, `work_items_session/dispatch.rs` ~894):
   inspect pins definition and version together but dropped the typed parse validation —
   restore it (malformed / wrong-kind definition → typed refusal, no partial result).
4. **Decision lookup reuse + budget** (checklist ~112, "Simpler"): reuse the goal-scope inventory
   for the Decision lookup instead of scanning again (`dispatch.rs` ~908); measure the combined
   inbox + dispatch budget with a test (the existing test at `goal_tests.rs` ~389 measures only
   the dispatch worker); stay within the plan's spawn budget (Global Constraints).
5. **Held `work_item.deliver_goal`** (checklist ~117): it still lets a human caller deliver a goal
   without acceptance evidence (`project/src/work_items/deliver.rs` ~343, `policy.rs` ~357).
   Simplest rule: outside the acceptance writer, a goal delivery is refused for every caller
   (human or agent) — the command can stay registered and held, but its writer refuses without
   acceptance pins. Test: human and agent callers through the command entry → refused, refs and
   files unchanged; acceptance still delivers.

## Checks at your final commit

Each item's named tests; `t -p intcad-project` and `t -p intcad-project --features test-support`;
`cargo clippy --manifest-path desktop/Cargo.toml --locked --offline -p intcad-project --tests -- -D warnings`
(both feature modes); host groups `t -p solidcraft --bin intcad window_work`, `goal_`, `tickets_`,
`work_items_`; `t -p solidcraft-ui-egui --test window_work`; `t -p solidcraft-mcp`; bundle
`--check` and browser fixtures only if the page changed. Write
`evidence/p3-11pre-report.md`: each item → commits → test → checklist line ticked.

Return only: status, commits per item, RED and GREEN one line each, test summary, "Simpler
alternatives:", rulings needed.
