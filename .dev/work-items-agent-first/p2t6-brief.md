# Plan 2 Task 6 — run project actions in the bound window (#154 route, part 1)

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, branch
`feat/work-items-agent-first-p2t3`, continue from the merge of the #145 main line
`fb34ac24` into the agent branch (the commit you just made). Same environment and
discipline as Tasks 3–5 (plan "Global Constraints"; tests committed first, RED on that
clean commit; logs `evidence/p2-6-<phase>.log`, tested SHA first, `EXIT=<n>` last). No
push, CI, GUI, intcad-e2e, other checkouts or subagents.

## What to build

Plan `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-2-window-route.md`:
"Task 6" (files, `dispatch::start(app, lease, action)`, `WorkAction` one typed variant
per Task 7 operation, `WorkFailure` with typed reason and outstanding request IDs, the
three named tests, the five steps), Global Constraints, Review Focus 1–5, and **all**
"Controller notes" that name Tasks 6–7:

- The route runs `intcad_project::command::execute` (#154) and must go **through** the
  sign-in guard (`execution_guard::check_application` / `admit`; an Assistant chat-turn
  write to tickets, goals or Work Items is `AUTH_REQUIRED` unless signed in), never
  around it.
- (1) An **end-to-end host test that enters at the live chat pump** (a chat-turn tool
  request — B4: the pump refuses unregistered ids as "not a command" before
  `hand_over`; once your commands are registered the refusal must be the sign-in
  sentence): signed out → refused, the person sees the sign-in sentence, the project's
  item files and refs byte-identical afterwards; signed in → it writes. Not a
  guard-decision unit test.
- (2) Classify every command the route exposes as read or write from the command's own
  definition (`command::RECORD_COMMANDS` / `every_record_command_is_classified`); an
  unclassified `ticket.*` / `goal.*` / `work_item.*` id is a write; `work_item.gate` and
  `work_item.open_decisions` are reads; `work_item.fetch` is a write.
- (3) Keep the MCP hold list (`crates/mcp/src/document_guard.rs`) in step with the
  commands that exist, including wrappers.
- (a) Reads offered to an assistant must not start a transport: `work_item.list /
  inspect / history / init_preview` in a partial clone can lazy-fetch on Git versions
  that ignore `GIT_NO_LAZY_FETCH` (#179) — refuse those reads in a partial clone (or
  close #179) before the route offers them.
- (b) The project executor requires the window authority (the Task 2 lease); the
  desktop's generic command door keeps holding every record write regardless of origin.
- (c) A refused or cancelled admitted operation is released through the durable release
  intent bound to its original account (Task 4's original bridge journal) — never under
  whoever is signed in now.
- Tickets entry shown by default (tests that relied on it hidden set the preference).

Task 6 itself: derive host and project from the lease; use the existing contribution
plan and `start_contribution`, bind only after a successful open; derive integration
source/destination from the goal and task relationship (phase goals inherit the
enclosing goal's recorded destination from the host, never from a tool field); only the
current review for close/deliver; native admission, worker and hidden-result
reconciliation; cancellation before admission has no effect, after admission does not
interrupt publication. Keep `Delivery.checked_out` and `paths` native for guarded reload;
no filesystem paths to chat. A miss yields a Decision, not a delivery; a dirty target or
stale review refuses without losing edits. Respect the W11 rules now in the foundation:
a confirmation cancelled by a design switch before the write starts shows the scoped
notice; Quit waits for an admitted publication; Save As/hold rules.

Production dispatch stays **disabled** until Plan 3's controls exist (Task 7 step 4) —
build and test with a test-only ready window; say how the switch is held off.

## Rules

Human-only actions stay human-only (Task 5's native `apply_human`); approval to run a
tool is never a waiver; no generic execute/batch write is opened; plain person-visible
text (no Git terms, ids, paths or raw errors outside collapsed details; overlay +
SOURCES); keep it simple and reuse foundation workers; no new dependency, wire version
or persisted format.

## Checks

The Task 6 filter (`t -p solidcraft --bin intcad window_work`) RED then GREEN; the
chat-pump end-to-end refusal test; `every_record_command_is_classified`; MCP
`ticket_write_hold` and document guard tests; Task 4 and Task 5 filters; `record_`,
`assistant_ticket_writes`, `tickets_`, `work_items_`, goal and contribution tests; the
UI group as the formal suite runs it; full project crate both modes; clippy; wasm;
bundle; attribution; inventory; whole host once. New `evidence/p2-6-report.md`: what
each test proves, how each controller note is met (with `path:line`), how production
dispatch is held off.

Return only: status, commits, RED and GREEN one line each, test summary, rulings
needed, concerns.
