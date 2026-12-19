# Review brief — ready-pin fix (`95ec4065..839bb8a7`), read-only

You review committed code only. Do not edit, build, commit, push, start subagents, or touch any VM or GUI. Read with
`git -C /home/hyjing/Code/intgral/.worktrees/client-154-ready-pin show|diff|log` and file reads **at the commit**
(`git show 839bb8a7:<path>`), never the working tree.

## Product context
IntCAD is a desktop CAD app (Rust/egui host + React WebView Assistant panel). Non-Git CAD users hand a goal to the
built-in Assistant via **Tickets › New goal → Hand to the assistant**; the Assistant then calls the Work Items tools
(`work_item.*`, on the packaged ACP lane exposed as `work_item_*`). Each call passes a window admission: binding,
readiness, account, document pin, writer, execution guard, copy-only writes. Floors (never weaken): no write when signed
out; generic write hold and external MCP hold stay; a person's concurrent edit is never recorded as the Assistant's
work; nothing is closed/delivered without app-measured passes; plain words in UI text.

## The bug (real-window acceptance, Windows, release rehearsal R4)
The hand-off's first turn pinned a readiness *admission id*. During the turn, an inbox re-read (after the agent's own
write) made `readiness_key` briefly `None`; when the same key returned, `refresh_readiness` minted a **new** id, so every
later Work Items call in that turn was refused "not available in this window". Also the packaged session offered the
generic `ticket_*` tools next to the Work Items catalog; they are always refused for an agent (`ticket.list` → "is not a
command"), which misled the model.

## The fix
Brief: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-ready-pin-brief.md`. Commits `149b5c3a` (4 tests in
`desktop/crates/solidcraft/src/assistant_web/goal_tests.rs`), `839bb8a7` (fix: `desktop/crates/ui-egui/src/tickets.rs`
`refresh_readiness`/`revoke_readiness`, `lib.rs` field `work_items_admitted`, `agent_chat/acp_client.rs` retain).
Logs (first line SHA, `--- dirty: 0`, last line `EXIT=`):
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-readypin-red-149b5c3a.log` (EXIT=1, 3 of 4 new
tests fail, the 4th is a floor guard), `…/p4fix-readypin-green-839bb8a7.log` (EXIT=0; goal_tests 288,
work_items_record_tests 182, window_work 16, wasm check, attribution).

## Output (≤ 30 lines), three sections: **Blocking** / **Checklist** / **Simpler** — each item with file:line at the
commit and a one-line reason. Severity: Blocking only for a broken floor, data loss/hiding, an untrue statement to the
person, a dead end, or the real-window bug not actually fixed — reachable without Git tools or millisecond races.
End with a verdict line: `Verdict: Approve` or `Verdict: Request changes`.
