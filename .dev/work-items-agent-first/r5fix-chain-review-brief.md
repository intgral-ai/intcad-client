# Review brief — PR #288 (`a79f3725..360623ab`), read-only

Committed code only: `git -C /home/hyjing/Code/intgral/.worktrees/client-154-assistant-chain show|diff|log`,
`git show 360623ab:<path>`; `gh pr view 288 --repo intgral-ai/intcad-client`. No edits, builds, pushes, GitHub comments,
subagents, VMs or GUI.

## Context
IntCAD desktop CAD app (Rust/egui host, React WebView panel, a packaged built-in Assistant on an ACP lane). Non-Git CAD
users hand a goal to the Assistant (**Tickets › New goal → Hand to the assistant**). Floors: the Assistant never
weakens or removes requirements, never confirms, accepts, decides or delivers as a person; nothing is closed or
delivered without app-measured passes; only the in-app built-in Assistant acts (external MCP held); signed out nothing
is written; no Git terms, ids, paths or raw errors in normal UI text (technical detail only in a folded area).
Diagnosis this PR answers (file:line): `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/r5diag-cadtools.md`.
Implementer's brief: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/r5fix-chain-brief.md`. Logs
`…/evidence/r5fix-chain-red-34f7ed92.log` (EXIT=101), `…/evidence/r5fix-chain-green-360623ab.log` (EXIT=0).
Changes: model-only chain text for goal-bound packaged turns (`tickets.rs` ≈2275–2282); `control.running`/
`control.pending` admitted as free reads (`agent_chat/gate.rs` ≈39, `control.rs` ≈3542); Windows scratch-path comparison
and plain approval sentence with details folded (`gate.rs` ≈246, 281–331; `mod.rs` ≈340; `panel.rs`; `web.rs`); plain
tool titles in permission/auto-allowed notices (`mod.rs` ≈3179–3208); new string in
`assets/locales/pending/r5-assistant-plain-approval.json`.

## Two conclusions
**Task review (Spec + Quality):** would a real model now be able to finish A01 (edit by parameters in its copy → save →
integrate ticket/publish → integrate goal → gate) — is every tool named in the model-only text actually offered to that
session under exactly that spelling, in a valid order, with the arguments the tools need (check the Work Items catalog
in `work_items_session/dispatch.rs` and the packaged tool list)? Is anything the text tells the model untrue? Does the
text reach only goal-bound packaged sessions and never the person's visible bubble? Tests meaningful; simplest change.
**L3 (the gate change):** the new scratch comparison must not auto-allow any path outside a `solidcraft-mcp-*` scratch
root (prefix tricks, `..`, UNC, mixed separators, case, drive-relative paths like `C:foo`, a root that is a prefix of
another folder name); `control.running`/`control.pending` expose nothing sensitive and cannot write or bill; the plain
approval sentence never hides what is being approved in a misleading way (file name only — is saving outside scratch
still clearly an explicit person decision with the full path available?).

## Output (≤ 25 lines): **Blocking** / **Checklist** / **Simpler** with file:line at 360623ab, then `Verdict:`.
