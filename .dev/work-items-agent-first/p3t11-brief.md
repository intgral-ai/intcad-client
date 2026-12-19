# Plan 3 Task 11 — admit assistant writes only through a usable human panel (enablement)

## Where

Same checkout and branch, after Task 10 (and its review fixes). Environment and discipline as
in `p3-deepseek-handover.md`. Logs `evidence/p3-11-<phase>.log`. No push, CI, GUI, intcad-e2e,
other checkouts or subagents. **This task opens the production in-app Assistant route — an
L3 change: it gets its own independent review and an L3 extra review before the Plan 3 final
review.**

## Read

Plan `2026-12-12-agent-first-plan-3-panel.md`: Global Constraints, Review Focus 7, **Task 11**,
the "Product owner decisions 2026-12-13" (**S1: in-app Assistant only this cycle; the external
MCP stays held and is tested as a refusal** — this supersedes "through both native bridges")
and "Carried in from the Plan 2 whole-branch review" → Task 11 (replace the test-only
`ready()` with live native panel readiness; wire the in-app bridge's `work_ready: false` to the
same authority; bind the human-selected goal — `dispatch.rs:342–356`,
`agent_chat/host_bridge.rs:371–386,558–568`, `work_items_session.rs:547–550`). Agent-first
design `2026-12-11-agent-first-work-items-design.md` §3, §5, §8.

## Precondition — the enablement checklist must be empty

`/home/hyjing/Code/intgral/.dev/work-items-agent-first/enablement-checklist.md`: **every
unchecked item outside the "Plan 3 panel checklist" section is yours** and must be ticked
(with the fixing commit and its test) **before** the commit that admits production writes.
At the time of writing they are: writer recheck coverage at the write boundary (delivery
creates objects before its callback; create / edit and other generic writes check before the
project preflight); the settlement-failure exception returning A's success after an authority
change and account teardown leaving the chat turn alive (keep A's result scoped to A; end the
turn on teardown); `dispatch.rs:894` inspect's typed parse validation; the "Simpler" Decision
lookup reuse with the combined inbox + dispatch budget measured; the held
`work_item.deliver_goal` (human caller without acceptance evidence) — refuse it outside the
acceptance writer or keep it held and prove it stays held. If an item needs a new mechanism,
stop and return the simpler alternative for a ruling. The panel checklist must also be empty
(Task 10); if it is not, stop and say which items remain.

## What

- The plan's Task 11 steps, with S1: the in-app Assistant's window route admits new writes
  only when native readiness says a real, usable human panel exists for the bound goal —
  signed in, Tickets entry enabled for this window, the page loaded **and activated in the
  current generation**, the goal's human controls able to respond (confirmation, choice,
  recovery handled by real handlers, not the Plan 2 ready stub). No page, stale generation,
  sign-out, disabled entry, headless, generic execute / batch / script, and the external MCP →
  refused, files and refs unchanged. A loaded bundle or a chat transcript is not readiness.
- Admitted work stays tied to its original lease; if the panel closes or the account
  changes mid-turn, reconcile (stop, truthful state) — never continue writing.
- Per-call approval stays mandatory; "Always allow" stays hidden for these tools. The
  generic write hold (`held_ticket_write`) and the MCP hold stay. Tickets default (shown,
  panel not auto-opened, saved choice kept) unchanged.
- Signed out: the assistant and the command line cannot write records (end-to-end refusal
  tests from the chat entry stay green — B4).

## Checks

The plan's named test `panel_readiness_requires_real_human_controls` (RED first on a clean
test commit), `t -p solidcraft-mcp --test ticket_write_hold`, and the plan's full list (`b`,
bundle `--check`, project both modes, ui-egui `window_work` / `locale_ids` / `web_text_order`,
host `panel_` and `window_work`, `solidcraft-mcp`, whole `solidcraft` once, `git diff --check`,
cargo check app + CLI, wasm check, strict clippy). `evidence/p3-11-report.md`: each enablement
checklist item → commit → test; the readiness predicate in one paragraph with `path:line`;
every refusal case → test; desktop failures compared by name with the three long-known.

Return only: status, commits, RED and GREEN one line each, test summary, Simpler
alternatives, rulings needed.
