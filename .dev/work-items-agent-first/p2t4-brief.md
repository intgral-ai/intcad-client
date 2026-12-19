# Plan 2 Task 4 — record assistant saves with their original actor (#158)

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, branch
`feat/work-items-agent-first-p2t3`, continue from **`91887bb5`** (Task 3 + its review
fix; Task 3 review closed: "FINAL P2T3 (fix 1): no open P1/P2"). Same environment and
rules as Task 3 (plan "Global Constraints": `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target`,
`CARGO_BUILD_JOBS=4`, `t()` helper, no native `--target`, tests committed first, RED on
that clean commit, logs `evidence/p2-4-<phase>.log` with the tested SHA first and
`EXIT=<n>` last). No push, CI, GUI, intcad-e2e, other checkouts or subagents.

## What to build

Plan: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-2-window-route.md`,
"Task 4" (files, interface `save_job::start_for_work(app, lease)`, the five steps) plus
its Global Constraints, Review Focus 3 ("the user closes chat during a save") and the
"Controller notes" that apply to every task (Tickets entry shown by default; tests that
relied on it hidden set the preference explicitly).

Issue #158 (read-only: `gh issue view 158 -R intgral-ai/intcad-client`) states the
person-visible acceptance: a save started by the Assistant or through MCP is recorded
exactly like Ctrl+S, **or** the window says at once that it was saved but not recorded;
an agent can never report "saved" while the window shows nothing. Task 4 routes the
**bound** save (a window-approved session with a `WorkLease`) through
`save_job::start` / `after_save`. For an agent/control save in a Work Items project
**without** a binding, do the simplest thing the code allows that meets #158 (refuse it,
or save and show "saved, not recorded" in the window and in the reply) and say which.

## Rules that bind this task (user decisions and the foundation's safety floor)

- Ctrl+S unchanged, including: signed out, a person's own save is still recorded with
  the local identity.
- The recorded actor is the one admitted with the lease (`assert_eq!(recorded_actor,
  admitted_actor)`), never whoever is signed in when the worker finishes. Another
  account never retries an old capture. A save whose check passed before sign-out is
  allowed to finish writing (user decision 2026-12-12); its record keeps the original
  actor.
- No completion claim on disk-only success, a concurrent edit or worker loss; the
  person sees the real state (recorded / saved-not-recorded with the next step).
- Settle the operation exactly once after the worker result, also with chat hidden or
  closed; a refused or cancelled admitted operation is released through the durable
  release intent bound to its original account — never released under whoever is
  signed in now (the foundation's guard; keep #186's billing log lines).
- Signed out, no assistant write to tickets, goals or Work Items; the generic
  execute/batch write hold and the MCP hold list stay as they are.
- No arbitrary Save As destination from the agent; refuse external edits to project
  records and protected metadata destinations in the common app file-write path.
- Person-visible text: no Git terms, ids or raw errors outside collapsed details; new
  strings in the pending locale overlay with `SOURCES.tsv` updated (hash recomputed);
  never hand-edit `dist/`.

## Checks before you return

The Task 4 filter (`t -p solidcraft --bin intcad window_work_save`) RED then GREEN; the
existing `record_` tests; `assistant_ticket_writes`, `tickets_`; `t -p solidcraft-ui-egui
--test billing_log --test account_entry --test work_items_recovery_guard`; project crate
both modes; `t -p solidcraft-mcp`; clippy `intcad-project --tests -D warnings`; wasm;
attribution and inventory if `SOURCES.tsv` changed; whole host once (failures by name;
expected only the three long-known ones; #174 and #193 named separately if they appear).
Append "Task 4" to a new `evidence/p2-4-report.md`: what each test proves, the
unbound-save choice, the actual design blob / attribution / recovery state you verified.

Return only: status, commits, RED and GREEN in one line each, test summary, rulings
needed, concerns.
