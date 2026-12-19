# Plan 3 — handover to the DeepSeek implementer (2026-12-14 UTC)

You take over Plan 3 implementation from a previous implementer (stopped mid-close-out of
Task 9 by a model switch). You have no earlier context: read this file, then the files it
names. Work only in checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`,
branch `feat/work-items-agent-first-p2t3` (head `ec5e660a`, clean tree). No push, CI, GUI,
intcad-e2e, other checkouts or subagents.

## Environment and discipline (binding)

- Environment, test helpers and browser wrapper: `p3t1-brief.md` ("Where", "Checks") and
  the plan `2026-12-12-agent-first-plan-3-panel.md` sections "Global Constraints" and
  "File ownership and test cycle". In short, at the checkout root in `bash`:
  `export CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`;
  `t() { cargo test --manifest-path desktop/Cargo.toml --locked --offline "$@"; }`;
  `b() { bash desktop/packages/assistant-web/tools/work-items-browser/run-browser.sh "$PWD" "$@"; }`;
  no native `--target`; never hand-edit `dist/` (rebuild the bundle with
  `node desktop/packages/assistant-web/tools/build.mjs --write --mastra "$M"` as the plan
  says); new EN/ZH strings only in `desktop/assets/locales/pending/work-items-*.json` and
  update `SOURCES.tsv` working hashes.
- Tests first: a `test:` commit, behavioural RED observed on that clean commit, then the
  `fix:`/`feat:` commit, then rerun on the committed SHA.
- Logs in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/`: first line the
  full tested SHA, last line `EXIT=<n>`, run on a **clean tree at that SHA**. Never amend a
  commit a log already names.
- Plain words in the UI: no Git terms, ids, refs, hashes, paths or raw errors outside the
  collapsed, copyable technical details (EN + ZH).
- Simple engineering (owner's standing instruction): if an item needs a second mechanism or
  new stored state, stop and return the simpler alternative. Every return ends with
  "Simpler alternatives:".

## Product rules you must keep (floor)

The assistant never weakens or removes a requirement and never chooses for the person.
Nothing is closed or delivered without app-measured passes or a person's waiver for the
**exact** candidate tree. **A goal has one way to deliver: its acceptance page (the locked
acceptance writer).** A Work Item that belongs to a goal is never delivered by itself.
Signed out: read-only; the assistant and the command line cannot write records.
Production assistant dispatch stays off until Task 11.

## Queue — in this order

### 1. Task 7 review fix 3 — goal work must not leave through a ticket (floor, first)

Re-review of `7a501d2e` found: the native create route (`project/src/work_items/panel_definition.rs`
`create_base`, ~427/780) bases a new **parentless** ticket on whatever branch is checked
out — e.g. a goal's own copy — and the delivery writer's new check
(`deliver.rs` ~490, `delivery_goal_ancestor`) follows `parent` links only, so that ticket
can carry the goal's unaccepted changes to the destination through the normal picker.

Fix with a rule that does not depend on links (controller ruling, simplest): **in the
delivery writer, refuse any non-acceptance delivery whose candidate tree adds or changes a
goal's Work Item definition relative to the destination tree** (the candidate contains goal
work the destination does not have yet). Compute it from the write set the writer already
computes (`checkout_write_set(target_tip, frozen.tree)`), reading the kind of each Work Item
definition path in it — no history walk. Keep the existing parent-link refusal (it gives
the better message). Same plain refusal: "This change includes work of the goal ‘<title>’
that has not been accepted. Merge it into the goal, then accept the goal." Also, while
there: (a) make the goal-kind guard unconditional — a goal (kind `goal`) is delivered only
with the acceptance pins, also when no panel review is shown (the held `work_item.deliver`
command path); (b) the child / goal-work refusal is shown in normal text on the panel, not
only inside Technical details (`panel.rs` ~111). Tests: a parentless ticket created from a
goal's copy, a ticket re-parented away from its goal, and a goal delivered through the
generic deliver path are all refused with files and refs unchanged; a standalone ticket
created from the destination still delivers. Commits `test: …` / `fix: …`; logs
`p3-7-fix3-*.log`; "Review fix 3" in `evidence/p3-7-report.md`. Reruns:
`panel_accept_delivery` (project + host), delivery / closure groups, `window_work`,
project both modes, MCP, bundle `--check`, browser fixtures.

### 1b. Task 9 review fix 1 — five blocking items (right after item 1, before item 2)

Independent review of Task 9 (`181c5fe5`, `627a4cff`, `ec5e660a`). Confirmed fine: the
reverse comparison advances only the goal and allows a fresh acceptance; no cancel route; a
later comment keeps the "Not yet" return; non-goal picker labels are distinct. Fix (one
`test:` commit, one `fix:` commit; logs `p3-9-fix1-*.log`; "Review fix 1" in
`evidence/p3-9-report.md`):

1. **An imported edit can be lost.** `project/src/work_items/panel_compare.rs:453`,
   `panel.rs:1894`: Import deletes the editor copy and keeps the edit only in memory; going
   back from a resumed comparison or restarting before preparing reopens it without the
   edit. Simplest (reviewer): persist the imported edit in the existing pinned
   worker's checkpoint **before** deleting the editor copy; one place, no new format if the
   checkpoint already stores stages (say which field you used).
2. **Closing / Refresh deletes the checkpoint through a read route.** `ui-egui/src/tickets.rs:3289,3703`,
   `WorkItemsComparisonView.tsx:44`: no sign-in or page activation is checked, and Refresh
   takes the same path. Rule: closing or refreshing a comparison never deletes a saved
   checkpoint; only an explicit "Abandon this comparison" does, through the guarded human
   write route (signed in, page activation, current account, exact checkpoint pin).
   Derive what the comparison can do from the checkpoint and its purpose
   (`panel_compare.rs:395–418`) instead of extra flags.
3. **"Hand back" is not truthful.** `WorkItemsAcceptance.tsx:54–62`: with dispatch off it
   says "Reason recorded" but only changes local page state; with dispatch on it needs a
   bound session that the route refuses (`ui-egui/src/tickets/work_items_delegation.rs:230`).
   Reuse the existing "Not yet, tell the assistant why" writer from Task 7 (it records the
   reason on the goal): say "recorded" only after that write is Recorded; with dispatch off
   the goal then shows Stopped truthfully; with dispatch on the hand-back uses the same
   "Open the assistant" action as the goal card. No second hand-back mechanism.
4. **Hidden failure and a dead end for checkpoints.** `panel.rs:487,1712`: a failed
   checkpoint scan shows as an empty list — show the read failure with Retry (typed, plain
   words); and a listed checkpoint cannot be abandoned while the goal's copy is open in a
   window because abandonment requires a definition-edit pin — abandonment is pinned to the
   checkpoint itself, not to a definition edit.
5. **Technical and misleading text.** `WorkItemsComparisonView.tsx:85,105,160`,
   `WorkItemsHistoryView.tsx:295–299`: scratch paths, Git terms and account ids in normal
   text → plain words, technical values only in collapsed, copyable details; an undone
   delivery's row must name who undid it and when (from the undo record), not the original
   delivery's actor and time.

Also (checklist, small): the non-goal delivery confirmation should repeat the plain label
the person picked (`WorkItemsView.tsx:1031`).

Reruns: the Task 9 named tests, `work_items_contribution_tests`, comparison / goal host
groups, `window_work`, all browser fixtures EN/ZH, project both modes, bundle `--check`.

### 2. Finish Task 9's close-out

Task 9 is implemented (`181c5fe5` tests, `627a4cff` feat, `ec5e660a` fixture alignment);
brief `p3t9-brief.md`; report `evidence/p3-9-report.md` (written). Its last log
`evidence/p3-9-ui-final.log` (`ec5e660a`) fails to compile the ui-egui test target
`window_work`: `cannot find function test_rebind_opened_contribution in module
window_work` (the function is at `desktop/crates/ui-egui/src/work_items_session.rs:608`,
called from `desktop/crates/ui-egui/tests/window_work.rs:246,323`) — probably a feature
gate / re-export mismatch between how the UI suites and the host build the test. Find
the cause, fix it in a small commit (test-support wiring only, no product change), rerun
the seven UI suites (as the earlier `p3-*-ui-*.log` runs did — check the exact command in
`evidence/p3-8-*` logs) and `window_work`, and add one line to `p3-9-report.md`.

### 3. Task 10 — text and keyboard across the panel

Read the plan's **Task 10** and its named tests, plus the **"Plan 3 panel checklist"**
section of `/home/hyjing/Code/intgral/.dev/work-items-agent-first/enablement-checklist.md`:
Task 10 must leave **no unchecked item in that panel section** (tick each with the commit
that fixes it, or — only where the controller already rated it P3 and it needs a new
mechanism — say so in your return for a ruling). The controller writes a short
`p3t10-brief.md` before you reach this step; if it is not there yet when you finish 1–2,
return and wait.

## Return (after each numbered item, as soon as it is committed)

Status, commits, RED and GREEN one line each, test summary, Simpler alternatives, rulings
needed.

### 4. Task 11 — after Task 10 (and its review) only

Brief: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p3t11-brief.md`. Do not start it
until the controller says Task 10's review is closed.

