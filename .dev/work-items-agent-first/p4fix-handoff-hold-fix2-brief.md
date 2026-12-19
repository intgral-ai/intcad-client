# Fix batch 2 — hold chat sending during a hand-off, the simple way (composer disabled, one bounded hold)

ONE test-first batch (two items). No earlier context. No subagents, no push, no CI, no GUI/e2e, no other checkouts.
Same "Where" and log rules as `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-handoff-hold-brief.md` (read it):
worktree `/home/hyjing/Code/intgral/.worktrees/client-154-handoff-hold`, branch `fix/work-items-handoff-hold`, head `400cdd5a`
(clean). Logs `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-hold2-{red,green}-<short sha>.log`, first line full
SHA, `--- dirty: 0`, last line exactly `EXIT=<n>`. The Tickets/Assistant web page lives in `desktop/packages/assistant-web/`
(read its README); rebuild `dist/` only with
`M=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra; node desktop/packages/assistant-web/tools/build.mjs --write --mastra "$M"`
(check with `--check`); browser fixtures run directly with
`WORK_ITEMS_PLAYWRIGHT=/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/node_modules/playwright CHROMIUM=/home/hyjing/Code/intgral/.dev/gcroots/playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell node desktop/packages/assistant-web/tools/work-items-browser/<check>.mjs desktop/packages/assistant-web/dist`.
Update `desktop/SOURCES.tsv` / `inventory.json` for changed listed files; attribution test must pass.

## Review of `400cdd5a` (request changes)
- The installed composer is the WebView: it clears its textarea after posting Send (`desktop/packages/assistant-web/src/App.tsx`
  ≈1213; `desktop/crates/ui-egui/src/agent_chat/web.rs` ≈837). The Rust `held_message`/`AgentChat.input` copy is invisible there, so
  the person loses access to the text. Moving drafts into `AgentChat.input` also parks or clears them when another design opens
  (`documents.rs` ≈564, 591, 791).
- Gaps: the hold drops when the definition's write receipt arrives, before the page sees the refreshed inbox and posts auto-open
  (`work_items_delegation.rs` ≈321; `WorkItemDefinitionForm.tsx` ≈56); `Connect` can hold forever in `NeedsAuth`
  (`work_items_delegation.rs` ≈122, 428); New chat and Stop clear only the first-turn wait (`agent_chat/mod.rs` ≈2640); a
  definition write keeps holding after sign-out until its worker replies.

## Do (simplest correct design; replace the `held_message` approach)
1. **One bounded hold.** A single `handoff_under_way` state from the moment the person presses Hand to the assistant / Open
   Assistant until the first turn starts **or** the hand-off ends for any reason (refused, stopped, released, New chat, Stop,
   sign-out/account change, NeedsAuth, connection failure) — covering the receipt→auto-open gap (keep it set until the
   auto-open request is consumed or a short bound expires) — with a hard upper bound (the existing 60 s first-turn wait plus the
   recording time; on expiry it ends with the existing plain notice). Remove `held_message` and do not copy drafts into
   `AgentChat.input`.
2. **The composer itself holds the draft.** Publish the flag to the WebView with the chat state; while it is set the composer
   keeps its text, disables Send and Enter, and shows the existing "Preparing the goal and Assistant conversation…" (or the
   existing recording notice) next to the box. Keep the native `send_with` refusal as a backstop that never sends (and, if it
   ever fires, does not clear anything). When the flag clears, Send works again with the text still there.

Tests first: native (in `goal_tests.rs` harness) — flag set across recording → receipt → auto-open → opening stages → first turn;
cleared on each ending listed above; bounded by time; a send during the hold is refused and nothing reaches the agent. Browser
fixture — with the flag set the composer keeps typed text, Send/Enter do nothing, the notice shows; with it cleared, Send posts
the same text. RED then GREEN (incl. the browser fixture 3×, `build.mjs --check`, wasm check, attribution).

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:`.
