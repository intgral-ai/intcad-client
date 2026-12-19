# Plan 2 Task 4 — independent task review (Spec + Quality)

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`; the implementer has finished; nobody writes there).
No builds, tests, edits, git state changes, GitHub writes or subagents.

## Under review

Range **`91887bb5..f1d12b36`** (Task 3 closed at 91887bb5):
`99263d3a` test, `b5575aed` test, `f7cc3a4f` fix, `16d54316` test, `f98c7a42` fix,
`2a824e1e` fix, `f1d12b36` fix. 12 files, ~1000 lines (control.rs, save_job.rs,
execution_guard.rs, agent_chat/mod.rs, work_items_session.rs, tickets.rs, action.rs,
work_items_record_tests.rs, `assets/locales/pending/window-work-save.json`, SOURCES.tsv).
Use `git diff 91887bb5 f1d12b36 -- <path>` and `git show <sha>`.

Inputs:
- Task brief: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p2t4-brief.md`
  (the rules that bind this task are listed there).
- Plan: `…/2026-12-12-agent-first-plan-2-window-route.md` "Task 4", Global Constraints,
  Review Focus (especially 1 and 3), Controller notes.
- Issue #158 (`gh issue view 158 -R intgral-ai/intcad-client`, read-only).
- Report: `…/evidence/p2-4-report.md`; logs `…/evidence/p2-4-*.log`.

Controller verified: clean tree; 19 logs on commit SHAs; RED on 99263d3a (generic save
bypassed recording; Save As accepted a protected destination), on b5575aed and
16d54316; GREEN final on f1d12b36 (8 Task 4 tests); recording, Assistant guards,
Tickets, UI account/billing/recovery, project both modes, MCP, clippy, wasm,
attribution, inventory EXIT=0; whole host 818 + exactly the 3 long-known failures.
Implementer's choice for #158: an **unbound** agent/control save in a project is
refused before writing; standalone (non-project) control saves are kept; no new wire
tool is enabled (the bound save is reachable only through the lease, for Tasks 6–7).

## Check

Spec:
1. Bound save goes through `save_job::start` / `after_save` with the lease consumed;
   recorded actor = admitted actor in every path (worker finishes after sign-out,
   account switch, chat closed or hidden, window/project/copy change).
2. Another account never retries an old capture; a save whose check passed before
   sign-out finishes and keeps its actor; no completion claim on disk-only success,
   concurrent edit or worker loss — the person sees recorded / saved-not-recorded with
   a next step.
3. Billing: settled exactly once after the worker result; a refusal or cancellation
   after admission releases through the durable intent bound to the original account
   (`f98c7a42` "original bridge journal") — never under whoever is signed in; #186 log
   lines intact; no double settle between `2a824e1e` (hidden chat reconciliation) and
   the normal path.
4. Ctrl+S unchanged, including signed-out local-identity recording.
5. Protected destinations: no agent Save As to an arbitrary or protected path; the
   common app file-write path refuses project records and protected metadata; the
   person's own Save As behaviour unchanged except for those destinations.
6. Signed out: no assistant write to tickets, goals or Work Items; generic
   execute/batch write hold and the MCP hold list unchanged; nothing newly reachable
   from chat or MCP.
7. #158 acceptance: an agent can never report "saved" while the window shows nothing.
   Is refusing unbound project saves a regression for a person today (what did an
   Assistant/MCP save in a project do before, and is the refusal text true and
   actionable now that no approved-session control exists yet in the product — the
   unbound text says "start an approved Work Items session")?

Quality: correctness and simplicity of the save_job / control changes; test strength
(do the 8 tests prove the claims, or only a fixture's flags?); locale text (no Git
terms, ids or raw errors; Chinese reads naturally; overlay + SOURCES rows consistent).

Rating: P1/P2 = a safety floor broken (signed-out write, generic write lock opened,
waiver transferred, Git terms or raw errors shown), data lost or hidden, a false
statement to the person, or a dead end, reachable without Git tools or a millisecond
crash window; otherwise P3.

## Output

Under 25 lines: Spec verdict, Quality verdict, findings with `path:line` at f1d12b36
and rating, then exactly one line:
`FINAL P2T4: no open P1/P2` or `FINAL P2T4: open P1/P2 remain — <list>`.
