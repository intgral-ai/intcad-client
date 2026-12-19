# Fix batch — hold the person's chat message for the whole hand-off, not only its first-turn wait

ONE small, test-first item. No earlier context. No subagents, no push, no CI, no GUI/e2e, no other checkouts.

## Where
- Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-handoff-hold`, branch `fix/work-items-handoff-hold`, base `develop`
  `95ec4065` (clean). Read the repo `AGENTS.md` (root, `desktop/`).
- Rust tests from `desktop/` with `direnv exec . build-env cargo test -p <package> <filter>` (no `CARGO_TARGET_DIR`, no native
  `--target`). Also `direnv exec . build-env cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown`. Before returning
  run `python3 -B tests/test_product_attribution.py` at the worktree root; update `desktop/SOURCES.tsv` rows for listed files you
  change. New strings (only if really needed) EN+ZH in `desktop/assets/locales/pending/` and served to the page; reuse existing
  ones if possible. Never hand-edit `dist/`.
- **Logs:** first line the full commit SHA, `--- dirty: 0`, output, **last line exactly `EXIT=<n>`**; RED on the `test:` commit
  (run every new test by name), GREEN on the `fix:` commit, both from a clean tree:
  `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-hold-{red,green}-<short sha>.log`. Never amend a commit a log
  names.

## Real-window finding (installed rehearsal from `95ec4065`, Windows, 2026-12-15)
The person pressed **Open Assistant** on a goal (and, in an earlier run, **Hand to the assistant** in Tickets › New goal), then
typed `Thanks` and pressed Enter while Tickets showed "Wait for the recording to finish." / "Preparing the goal and Assistant
conversation…". The message was **sent as an ordinary chat message** (the Assistant replied), so the conversation was no longer
empty and the hand-off then refused: "The goal and its requirements are saved. To open the Assistant for this goal, use an empty
conversation." / "The Assistant already has a conversation in progress; start a new conversation there to continue with this
goal." The goal stayed Stopped.

## Cause (verify)
`send_with` (`desktop/crates/ui-egui/src/agent_chat/mod.rs` ≈2436–2448) holds the person's message only while
`app.agent_chat.goal_handoff` is pending (the first-turn wait). Before that, the hand-off is already under way: the delegated
definition is being recorded (the form's "Wait for the recording to finish." phase), then `open_goal` runs its stages
(`desktop/crates/ui-egui/src/tickets/work_items_delegation.rs` ≈283–300 `opening`, `advance_opening` ≈380–437: Verify → Open →
Connect → `start_goal_handoff`). A message sent in those stages goes straight to the conversation.

## Do (smallest change)
Hold the message (keep the words in the box, show the existing "Wait for the recording to finish." notice — or the existing
preparing words if they fit better) whenever a goal hand-off is **under way**: a delegated definition recording that will open
the Assistant, an `opening` in any stage, or the existing first-turn wait. Use one helper (e.g. `handoff_under_way(app)`) and call
it from `send_with`. When the hand-off ends (turn started, stopped, refused, released) the hold ends. Continuation turns and other
sends are unchanged.

Tests first: (a) during an `opening` (Verify/Open/Connect) a typed message is not sent, stays in the box, shows the notice; (b) the
same while a delegated definition that auto-opens is recording; (c) after the hand-off's first turn starts (or it stops), sending
works again; (d) the hand-off then proceeds on the empty conversation (no "use an empty conversation" refusal caused by the held
message). Use the existing goal hand-off test harness in `desktop/apps/solidcraft/src/assistant_web/goal_tests.rs`.

## Return (≤ 8 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:`.
