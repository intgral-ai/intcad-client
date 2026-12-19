# R17b part 1 — four plain-language defects seen in real windows (#162)

Pre-merge fixes for PR #145 (Work Items desktop actions). You work ONLY in
`/home/hyjing/Code/intgral/intcad-client-wi-r17c`, on a new branch `feat/work-items-r17b`
created for you at `834ea8ef7d78781940393a093aa690a7ddeb54a1` (`<base>`). Local commits
only; no other checkouts, subagents, push, merge, CI, GUI, `intcad-e2e`, or edits to the
browser fixtures under `.dev/`. Another implementer is concurrently changing
`desktop/crates/ui-egui/src/tickets/work_items_record.rs`, `tickets/goal.rs`,
`tickets.rs`, `save_job.rs`, `WorkItemsNotice.tsx` and `WorkItemsView.tsx` on the main
branch, and your commits will be cherry-picked onto it: stay out of those files unless a
requirement below forces a small, local edit; do not reformat or move code; keep the
regenerated page bundle (`desktop/packages/assistant-web/dist/`, `inventory.json`) in its
own commit and the `desktop/SOURCES.tsv` hash update in its own last commit.

The person using this product is a CAD user who does not know Git. Rules that bind every
item: the window says in plain words what happened and what they can do next; it never
shows Git terms, identifiers or raw error text outside a collapsed, copyable "Technical
details"; it never offers a control the host would refuse; a refusal is recognised by
its **typed source**, never by matching message text; it never says "nothing changed"
after a write it could not verify. Unchanged: the generic Assistant/MCP write hold, the
recovery-admission entry point (`read_again` / `write_finished` / `project_opened|closed`
and its guard test), bounded worker ownership, holds. Do not touch preferences.
New or changed EN/ZH wording goes only into `desktop/assets/locales/pending/work-items-*.json`
overlays under new keys (regenerate with the repo tool `desktop/packages/assistant-web/tools/build.mjs --write`
if the page bundle carries them, then `--check`; never hand-edit `dist/`).

Each item: tests-only commit first with behavioral RED on your then-current HEAD (a
compile error or an already-passing test is not RED — say which is which), then the fix.

## 1. Refusal because the project has saved changes that are not recorded yet

Observed (Linux window, build b06959f): confirming a goal closure while the checkout has
saved-but-unrecorded changes is correctly refused, but the window says "The goal action
was not completed. Close this review and resolve the issue before starting another." /
"This project cannot be used for Work Items." / "Check the project's version setup or
settings, then try again." The real reason ("save or recover checkout changes before
confirming goal closure") is only in Technical details. The project is usable; the
person has to record, or put back, the saved changes first.

Required: this refusal, and its siblings on the delivery, undo/restore and comparison
routes (find every place the checkout-dirty admission check refuses — start from the
goal confirm path in `desktop/crates/project/src/work_items/panel_goal.rs` and the
shared checkout check it calls; `desktop/crates/project/src/work_items/situation.rs`
holds the situation mapping), map to a situation whose summary says the project has
saved changes that are not recorded yet, and whose next step names an action that exists
in the window in that state (the panel's existing record/recover controls — verify
which one is actually offered and enabled; if none is, say what the person does, e.g.
save the design so it is recorded, without naming a control that is absent). Test
through the real refusal on a real fixture at project level (typed situation) and host
level (page state carries the plain summary/next and the matching action; raw reason
only in details), EN and ZH.

## 2. Reviewing the same task again after its delivery was undone

Observed (Windows window, b06959f): after a delivery of a task was undone, starting a
delivery review of the same, unchanged task and freezing it shows "Something went wrong
and this was not completed. Nothing was changed." with details "the candidate does not
contain the work item being reviewed" (`work_items/integrate.rs`, `Integration::finish_review`:
the task tip is already an ancestor of the target, the merge is a no-op and the undo
removed the item definition from the target). Delivering the same source again while
its undo is in effect is deliberately unsupported (`work_items/deliver.rs`, the refusal
"this source was delivered before but an undo is still in effect; revert the undo or
review a new change"), but the person only learns that by accident, late, in generic
words.

Required: refuse when the review is opened/prepared (`work_items/panel_compare.rs`
prepare path), from the same typed check `deliver.rs` uses, with a plain summary (this
task's delivery was undone and the task has not changed since) and a next step that
names what the person can do in the window: change the task and review again, or
restore the undone delivery from delivery history — name only routes that exist and
work in that state (verify one-file restore / undo-of-undo availability; do not invent
one). Do not carry the item definition over from the task branch and do not make the
re-delivery possible. Tests: project level — deliver, undo (no restore), then the
prepare/`finish_review(Some(item), …)` path returns the typed refusal and writes
nothing; host/page level — visible text names the remedy in EN and ZH, no control the
host would reject is offered; and the existing journey "undo → change the task →
review → deliver" still works.

## 3. Git terms in the New Project dialog

`desktop/assets/locales/pending/work-items-project.json` shows "Repository", "Create a
new repository" and "Open a branch" (and their ZH counterparts) outside Technical
details. Reword the plan label/action and the detached-checkout instruction in plain
language in EN and ZH (what will happen to the folder: version history will be started
for this project; what to do when the folder is not on a normal line of work — say it
without "branch"/"checkout"/"repository"/"HEAD"; if the person truly cannot resolve it
in the window, say so and what to ask for, with the raw state in details). Add those
terms (EN and ZH) to the dialog tests' forbidden-marker list in
`desktop/apps/solidcraft/src/assistant_web/new_project_tests.rs` and make the shared
helper `assert_dialog_step` assert each row's visible summary as well. Do not change
the dialog's state machine: `dialog_step` in
`desktop/crates/ui-egui/src/new_project_baseline.rs` stays the only owner of the next
step. Changed keys are new keys (remove the old ones if nothing else uses them; prove it
with `git grep`).

## 4. The Work Items "Sign in" action that appears to do nothing

The page's Sign in action (handler for `ticket_work_items_sign_in` in
`desktop/crates/ui-egui/src/tickets.rs`, and `agent_chat/mod.rs`) only opens the
Assistant panel. With AI features off, or a ticket opened large, the Assistant is not
drawn and the button does nothing visible. Only a trusted press may start sign-in
(`desktop/crates/ui-egui/src/account/panel.rs`, the trusted-press rule); the title-bar
account button is the visible path. Required: in every state the action is offered it
visibly leads the person to where they sign in (e.g. brings the account entry into
view/focus or opens the account panel) without starting sign-in from page-originated or
synthetic input; in a state where that is impossible the page does not offer the button
and says where to sign in. Test both states (AI features off; ticket opened large) at
host level through the real message, asserting what becomes visible/focused and that no
sign-in was started.

## Checks and handoff

Bash. `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, cargo
`--manifest-path desktop/Cargo.toml --locked --offline`, no native `--target`. That
target directory is shared with other checkouts: every log must contain a `Compiling`
line naming your checkout. Other agents are building on this machine: run host suites
ONE PER cargo invocation; a test outside your area that fails is rerun once in
isolation and both results reported, never changed. Logs
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17b1-*.log` (first line the
clean SHA, then the command, output, last line the real `EXIT=<n>`). After the fixes:
`-p intcad-project` default and `--features test-support`; host
`assistant_web::goal_tests`, `assistant_web::work_items_record_tests`,
`assistant_web::work_items_read_tests`, `new_project_`, `tickets_`; ui-egui
`--test locale_ids --test web_text_order --test notice_words --test work_items_recovery_guard`;
`crates/project/tests/page_error_summary.rs`; clippy `-p intcad-project --tests -- -D warnings`;
wasm check; bundle `--check` (`node desktop/packages/assistant-web/tools/build.mjs --check --mastra /home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra`);
`bash /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/run-browser.sh "$PWD"`
(read-only on fixtures: if an existing fixture assertion breaks, stop and report it);
`python3 tests/test_product_attribution.py`;
`python3 /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/inventory-audit.py "$PWD"`
(`stale=0 verbatim_changed=0`); `git diff --check <base>..HEAD`.
Report `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17b1-report.md`: per
item — typed source found (path:line), every sibling route covered, EN/ZH strings
before/after, what control the next step names and proof it exists and is enabled in
that state, tests (RED vs coverage), commands/results, gaps (no Windows, no real
window). Commit in milestones; clean committed handoff. Return only: status (DONE /
DONE_WITH_CONCERNS / NEEDS_CONTEXT / BLOCKED), commits, a one-line test summary,
concerns. If an item cannot be done inside this scope, stop that item, report the exact
obstacle, and finish the others.
