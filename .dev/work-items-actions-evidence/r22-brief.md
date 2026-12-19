# R22 — close the gaps the review found in the Assistant sign-in guard and the MCP hold

Pre-merge task for PR #145. You work ONLY in
`/home/hyjing/Code/intgral/intcad-client-wi-p2t3`, on a new branch `feat/work-items-r22`
created for you at `f0d104f6` (`<base>`). `<base>` = the #145 head `834ea8e` plus two
commits ported from another team's PR #176: "Show the Tickets entry by default" and
"Require sign-in for Assistant ticket and Work Items writes". Local commits only; do
not switch to or modify any other branch (this checkout previously held
`rehearsal/p2t3-foundation`; leave that branch untouched), no other checkouts,
subagents, push, merge, CI, GUI, `intcad-e2e`. Keep `desktop/SOURCES.tsv` hash updates
in their own last commit.

## Safety floor this task protects (do not weaken any of it)

"Work Items" keeps a CAD project's tickets and goals in the project's own Git
repository. An in-app Assistant or an external MCP client must not be able to write
tickets, goals or Work Items except through a reviewed window-bound route (not built
yet), and never while nobody is signed in. Today no desktop code executes the project's
ticket commands at all (`control.rs` `engine.execute` reaches only the Engine
registry), so these guards are the defence for the day that route lands. The Tickets
entry is now shown by default (product decision), which makes the guard's correctness
matter on every install. This task opens no route and changes no default.

## Findings to close (from the independent review; full text in
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/handoff-176-guard-review.md` — read it first)

1. **Queue refusals leak an admitted operation** (`desktop/crates/ui-egui/src/lib.rs`
   ≈3758–3763 at `<base>`): in the held-request loop, `req.refuse_cancelled_chat()` and
   the `execution_guard::admit` error branch reply and `continue` without releasing.
   `agent_chat::hand_over` calls `control::admit_once` before pushing to
   `control_held`, so the request can carry `admission = Some(NewlyAdmitted{..})`.
   Dropping it leaves the operation non-terminal, its billing grant/hold unreleased,
   and a retry under the same id gets OperationConflict. The new `AUTH_REQUIRED`
   refusal makes this reachable after an approval (sign out while a request is held).
   Required: both branches release exactly once (`control::release_unstarted` /
   `release_unstarted_with` are what `run_control`, `control_job` and `pump_tools` use —
   use the same mechanism and reason codes), the reply still goes out, nothing is
   released twice, and a request that was never admitted is unaffected.
2. **Unknown ids are not treated as writes** (`execution_guard.rs`, `record_write`
   returns `None` when `intcad_project::command::find` does). PR #176 claims the
   opposite. Required: for a chat-turn request, any command id that after the same
   normalisation dispatch uses (trim, ASCII case fold, `resolve_id`) starts with
   `ticket.`, `goal.` or `work_item.` is a write unless it is on the explicit read list;
   signed out → `AUTH_REQUIRED`. Add `work_item.gate` and `work_item.open_decisions`
   to the read list (they arrive with the assistant branch and make no write).
   A **drift test**: every id in the project command registry with one of those
   prefixes is classified explicitly as read or write in one table the guard uses, so
   a newly added command fails the test until someone classifies it. Each id on the
   read list must be shown read-only by citing its implementation in the report
   (`work_item.fetch` moves refs: it is a write).
3. **MCP hold** (`desktop/crates/mcp/src/document_guard.rs`, `held_ticket_write`):
   `work_item.fetch` is not held; a bare `script` wrapper is not walked; unknown ids
   with those prefixes are not held. Required: same deny-by-default rule and the same
   classification table as item 2 (one source of truth if the crates' dependency
   direction allows it; otherwise two tables and a test that they agree), wrappers
   walked identically to dispatch including bare `script`, depth limit kept. Existing
   reads over MCP keep working. Tests in `desktop/crates/mcp/tests/ticket_write_hold.rs`
   for each new shape, plus the existing negative cases untouched.
4. **Cached account view** (review §1 "Account state"): the guard trusts the cached
   `AccountView.signed_in`. Find whether a live authority check already exists (what
   `tool_blocked` / pending sign-out use). If using it here is a small local change, do
   it and test "sign-out requested but view not yet refreshed → refused"; otherwise
   leave the code and report exactly what state could pass.
5. **Tests prove a decision, not a blocked write.** `assert_not_sign_in` accepts any
   non-AUTH error and no test looks at the project. Required, in
   `desktop/apps/solidcraft/src/assistant_ticket_writes_tests.rs`, on a real project
   fixture that contains tickets and Work Items history: for every write id, each
   wrapper shape (execute, batch, script, bare script, nested, the preview `hand_over`
   copy), an unknown id and a mixed read+write batch — signed out, the reply is
   exactly `AUTH_REQUIRED`, and afterwards the project is byte-identical (a recursive
   hash of the project folder including `.intcad/`, plus `git for-each-ref` and
   `git status --porcelain` output); reads signed out succeed or fail only with the
   exact outcome they have today (assert it, do not accept "anything but AUTH");
   signed in, assert the exact present outcome of each write (today a refusal as
   unsupported/unknown — name it) so the test changes loudly when the route lands;
   sign-out between approval and the queue pop → refused and released (item 1).
6. **Tickets shown by default** (already in `<base>`): check
   `desktop/apps/solidcraft/src/prefs_tickets_tests.rs` covers — and add what is missing —
   fresh profile shows the entry and does **not** open the panel; an explicit off
   survives save/load; signed out, each panel write message is refused by
   `save_job::panel_write_allowed` and the project is byte-identical afterwards.

## Tests first, checks, handoff

Per item: tests-only commit with behavioral RED on your then-current HEAD (a compile
error or an already-passing test is not RED — say which tests were RED and which are
coverage), then the smallest fix. Bash.
`CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, cargo
`--manifest-path desktop/Cargo.toml --locked --offline`, no native `--target`. That
target directory is shared with other checkouts: every log must contain a `Compiling`
line naming your checkout. Other agents are building on this machine: one host suite
per cargo invocation; a failing test outside your area is rerun once in isolation and
both results reported, never changed. Logs
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r22-*.log` (clean SHA first,
command, output, real `EXIT=<n>` last). After the fixes: host `prefs_`,
`assistant_ticket_writes`, `tickets_`, `assistant_web::goal_tests`,
`assistant_web::work_items_record_tests`, `assistant_web::work_items_read_tests`;
`-p solidcraft-mcp` (all tests); ui-egui `--test locale_ids --test web_text_order
--test account_entry --test work_items_recovery_guard`; `-p intcad-project` default;
`cargo check -p solidcraft -p solidcraft-cli`; wasm check
(`cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown`);
`python3 tests/test_product_attribution.py`;
`python3 /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/inventory-audit.py "$PWD"`
(`stale=0 verbatim_changed=0`); `git diff --check <base>..HEAD`.
Report `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r22-report.md`: per
item — cause with path:line, the change, the classification table (id → read/write →
evidence), every wrapper shape and where it is walked for the window guard and for
MCP, tests RED vs coverage, commands/results, and "what a signed-out and a signed-in
person, the in-app Assistant and an MCP client can and cannot do with Tickets on by
default" as a short table backed by tests. Gaps (no Windows run, no real window, no
route to prove a real write). Commit in milestones; clean committed handoff. Return
only: status (DONE / DONE_WITH_CONCERNS / NEEDS_CONTEXT / BLOCKED), commits, a
one-line test summary, concerns. If something cannot be done inside this scope, stop
that item, report the exact obstacle, and finish the others.
