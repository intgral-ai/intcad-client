# Hold — final-review closing fix (batch 5)

Same rules as the earlier hold briefs (`p4fix-handoff-hold-brief.md`, `-fix2`, `-fix3`): worktree
`/home/hyjing/Code/intgral/.worktrees/client-154-handoff-hold`, branch `fix/work-items-handoff-hold`, head `b4f8cf55`,
pushed as PR #268 — add commits, never amend. Logs `…/evidence/p4fix-hold5-{red,green}-<short sha>.log` (first line SHA,
`--- dirty: 0`, last line `EXIT=<n>`; RED runs each new test by name on a clean commit). GREEN must contain: new tests,
`goal_tests`, `work_items_record_tests`, `window_work`, browser fixture `check-handoff-hold` 3× plus every
`tools/work-items-browser/check-*.mjs` once, `build.mjs --check`, wasm check, attribution. `dist/` only via the tool.

## Final branch review of b4f8cf55 (request changes)
1. **Attempt ids reversed.** `assistant-web/src/tickets/WorkItemsView.tsx:259–264` echoes the live attempt id on
   **manual** clicks too, so a second Open Assistant press during the bound first-turn wait matches the live id, passes
   the busy guard (`work_items_delegation.rs:346–361`) and can cancel the running hand-off; and a delayed **auto-open
   without an id** starts a fresh attempt after cancellation or expiry. The native tests sent no id for the second click
   and an id for the late auto-open — the reverse of what the page sends.
2. **Stuck "Preparing".** `work_items_delegation.rs:162–166,293–300`, `WorkItemDefinitionForm.tsx:37–43,94–110`:
   cancelling or timing out during recording drops the receipt while the write can still finish; Tickets stays locked in
   "Preparing" with no recheck; Cancel only parks the form.
3. **Late design open.** `work_items_delegation.rs:493–504`, `file_load.rs:1141–1152`: ending the attempt drops the load
   reply receiver, but the independent loader can still open the design after New chat or the deadline.

## Do (reviewer's simpler rules)
- **Manual vs auto-open are distinct.** The page sends `autoOpen: true` + the attempt id **only** for the auto-open that
  follows its own goal's recording receipt; a manual press sends no attempt id. Host: a manual press while an attempt is
  alive → busy, nothing changes; an auto-open is honoured only with the live matching id (no id, or an ended/other id →
  ignored). Fix the tests to send exactly what the page sends (assert on the page payload in the browser fixture too).
- **Recording settles on its own.** Ending an attempt no longer drops the definition write: the write finishes and its
  receipt still updates Tickets (goal recorded, form cleared, inbox re-read) — it just does not auto-open. Tickets is
  never left in "Preparing".
- **Design adoption is gated on the live attempt.** When the hand-off's design load completes after its attempt ended,
  do not open/switch to it for the hand-off (and do not start anything); if the loader cannot be stopped, discard its
  result for this purpose.
Tests first: (a) manual second press during the first-turn wait → busy, the first hand-off still starts; (b) auto-open
without an id or with an ended id → nothing starts; (c) Stop/New chat/deadline during recording → the write still
completes, Tickets shows the recorded goal and offers Open Assistant, no "Preparing" left, nothing auto-opens; (d) Stop/
New chat/deadline during the design load → the design is not opened for the hand-off and nothing starts.

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:`.
