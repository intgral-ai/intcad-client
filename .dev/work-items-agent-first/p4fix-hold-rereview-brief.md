# Scoped re-review brief — hand-off hold, batch 2 (`400cdd5a..18452437`), read-only

You review committed code only. Do not edit, build, commit, push, start subagents, or touch any VM or GUI. Read with
`git -C /home/hyjing/Code/intgral/.worktrees/client-154-handoff-hold show|diff|log` and `git show 18452437:<path>`.

## Context
IntCAD desktop CAD app (Rust/egui host + React WebView Assistant panel). **Tickets › New goal → Hand to the assistant**
(and **Open Assistant** on a stopped goal) records the goal and opens a fresh Assistant conversation whose first turn is
the hand-off. In the real window (R4 rehearsal), text a person typed and sent during that preparation went out as an
ordinary message (Windows), making the conversation non-empty so the hand-off was refused. Floors: never lose or hide
the person's text; plain words; no Git terms; the hand-off must not be silently dropped; signed out nothing is written.

## The earlier task review of `400cdd5a` (Request changes) — verify each is now resolved
1. The installed composer is the WebView: it cleared its textarea after Send (`App.tsx` ≈1213, `agent_chat/web.rs`
   ≈837), so a Rust-side held copy was invisible; drafts copied into `AgentChat.input` were parked/cleared on design
   switch (`documents.rs` ≈564, 591, 791).
2. The hold dropped at the definition's write receipt, before the page saw the refreshed inbox and posted auto-open
   (`work_items_delegation.rs` ≈321, `WorkItemDefinitionForm.tsx` ≈56).
3. The hold could stick in `Connect`/`NeedsAuth`; New chat/Stop cleared only the first-turn wait; a definition write kept
   holding after sign-out.
Batch 2 brief (what was asked): `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-handoff-hold-fix2-brief.md`
— one bounded `handoff_under_way` hold from the press until the first turn or any ending; published to the WebView;
the composer keeps its own text with Send/Enter disabled and the existing preparing notice; `held_message` removed;
native refusal only a never-sending, never-clearing backstop.
Logs: `…/evidence/p4fix-hold2-red-fcdd5575.log` (EXIT=1, 11 new native tests + browser fixture fail),
`…/evidence/p4fix-hold2-green-18452437.log` (EXIT=0; fixture 3×, `build.mjs --check`, wasm, attribution); full suites
`…/evidence/p4fix-hold2-suites-18452437.log` (controller run).

## Scope
Only this diff and the call chains it touches. Also check: every way the hold ends (first turn, refusal, Stop, New chat,
sign-out/account change, NeedsAuth, failed session, stage gone, 120 s bound) really clears it and shows the existing
plain notice where one applies; nothing typed is lost on any ending; the hold cannot block ordinary chat when no
hand-off is under way (e.g. after app restart, a different design tab, a hand-off in another window); new strings are in
pending overlays + `SOURCES.tsv`; `dist/` matches the build tool.

## Output (≤ 30 lines): **Blocking** / **Checklist** / **Simpler**, each with file:line at 18452437 and a one-line
reason (Blocking only for a broken floor, lost/hidden text, untrue statement, dead end — reachable without Git tools or
millisecond races). End with `Verdict: Approve` or `Verdict: Request changes`.
