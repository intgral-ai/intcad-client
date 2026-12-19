# Diagnosis B (read-only): the built-in Assistant's measure / inspect / execute calls are refused in its contribution copy

You investigate; you change nothing (no edits, commits, app input, VM state changes, no subagents). You have no earlier
context. Read `/home/hyjing/Code/intgral/.opencode/AGENTS.md` (E2E section) first.

## Observed (real window, Linux, rehearsal package R5 = Client `develop` a79f3725, 2026-12-16 ≈18:37–18:43 UTC)
After **Tickets › New goal → Hand to the assistant**, the packaged built-in Assistant (ACP lane) read the goal, created a
ticket and started its own contribution copy (all admitted, recorded with `Work-Items-Agent`). Then, working in the
copy, several CAD tool cards failed with a red cross: "Intcad app measure", "Intcad app inspect design", "Intcad app
execute". Expanded details said: "this controlled entry needs a durable commit path that is not available yet",
"this multi-substep call needs the durable parent admission that Task 9 adds; nothing was sent", `OP_REFUSED`,
`UNSAFE_TO_START`. Other calls worked (`intcad-app_set_parameter`, `intcad-app_undo`, `intcad-app_screenshot`; the chat
showed "7 changes"). `~/intcad-e2e/run/app.log` has `billing: admitted op_… mcp ok` / `settled … Succeeded` pairs, one
`settled … Unknown`, and earlier `billing: released op_… mcp UnsafeToStart`. On Windows the same turn showed "Not allowed
for the agent: `control.running` is not available in the agent chat", and an approval card whose text was
`ui.render: C:\Users\intcad\AppData\Local\Temp\solidcraft-…`. Without measurements the Assistant cannot produce
app-measured passes, so the goal can never be accepted. Evidence:
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/a79f3725c69fa431e2faf90219a0fc9770993797/{linux,windows}/r2v2-a01.md`
(screenshots named there are under `~/.local/state/intcad-e2e/runs/…p4-lnx-eng/*/screenshots/` and
`~/.local/state/intcad-e2e/windows/runs/…p4-win-eng/*/screenshots/`).

## Access (read-only)
Source at the tested commit: `/home/hyjing/Code/intgral/.worktrees/client-204-r5-src` (search the quoted refusal texts;
likely `desktop/crates/ui-egui/src/execution_guard.rs`, `control.rs`, `agent_chat/{host_bridge,acp_client,gate}.rs`,
`desktop/crates/entitlement`). Guest log: `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e; "$E" --source
/home/hyjing/Code/intgral/.worktrees/client-154-agent-first --task p4-lnx-eng ssh 'grep -n … ~/intcad-e2e/run/app.log'`
(reads only). The Assistant's session transcript may be under `~/.local/share/Intcad/` or `~/.config/Intcad/` in the
guest (list, read; never print keys or tokens).

## Answer (evidence first)
1. For each refused call class (measure, inspect design, execute/batch, `control.running`): the exact refusal site
   (file:line), the condition, and why it holds for the packaged Assistant in a contribution copy — is it by design
   (which calls are "controlled entries" / "multi-substep"), an unfinished path ("Task 9"), or wrong routing? Which
   tool **should** the Assistant use to measure volume and bounding box in this build (e.g. a Work Items check /
   `work_item_*` measure action), and does the model's instruction text tell it so?
2. Is there any admitted way on the packaged lane today to (a) edit the copy's geometry enough to meet "volume ≤
   20,000 mm³" and "fits 20 × 30 × 35 mm" and (b) obtain app-measured checks for the goal's requirements? Trace it; say
   which host tests cover the end-to-end chain and whether they stage things the real window does not have.
3. Did this work on R4 or earlier builds (`git log`/`git diff 95ec4065..a79f3725` on the files involved), i.e. is it a
   regression of #266/#268/#273 or a pre-existing gap?
4. The plain-words leaks: where the "Auto-allowed: intcad-app_set_parameter (…)" notice and the approval card
   "`ui.render: <temp path>`" get their text (file:line), and whether issue #255 already covers them.
5. The smallest fix (or the instruction change) that lets a real model finish A01, and its risk level.

Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/r5diag-cadtools.md` (≤ 60 lines, file:line, each
claim VERIFIED or HYPOTHESIS) and return ≤ 12 lines ending with `Simpler alternatives:`.
