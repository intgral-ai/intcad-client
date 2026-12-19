# Assistant Work Items route — batch 4g (closing fix after the final branch review of b7333952)

Do this **after** batch 4f is committed and logged. Same rules as `p4fix-ready-pin-fix4e-brief.md`: worktree
`/home/hyjing/Code/intgral/.worktrees/client-154-ready-pin`, branch `fix/work-items-ready-pin`, on top of your 4f GREEN commit
(PR #266 — add commits, never amend or rebase). Logs
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-readypin4g-{red,green}-<short sha>.log` (first line SHA,
`--- dirty: 0`, sub-steps `--- <name> EXIT=<n>`, last line `EXIT=<n>`; RED runs every new test by name on a clean
commit). GREEN: new tests, `goal_tests`, `work_items_record_tests`, `window_work`, every work-items browser check once,
`build.mjs --check --mastra /home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra`, wasm, attribution, and
`git diff --check origin/develop...HEAD` (no whitespace errors). No push, CI, GUI, other checkouts or subagents.

Floors: never tell the person something untrue (a working Assistant shown as stopped); never hide data (a recovery
autosave must stay offered); plain localized words; a refused switch changes nothing.

## Final branch review of b7333952 — items to fix
1. **Live turn shown as Stopped.** `work_items_session/dispatch.rs:1734`, `agent_chat/mod.rs:2477–2494`: a successful copy
   follow still schedules a successor (continuation) turn; after 30 s of legitimate work or waiting for approval the
   continuation is marked stalled, and the goal card (PR #273, `WorkItemsGoalFlow.tsx:68,90`) shows **Stopped** over the
   live turn. → When the original turn follows the copy (the verified `CopyTransition` was applied), do not schedule the
   continuation; a continuation can only be marked stalled when no turn of this conversation is running or waiting for
   the person. Test: copy open with a successful follow → no continuation scheduled; after the stall timeout (use the
   test clock/hook) the stalled flag stays false while the turn runs or waits for approval; the case that legitimately
   needs a continuation (the turn ended on the copy open, no follow) still schedules it and can still stall.
2. **Blank tab bypasses the refusal.** `documents.rs:653–663`: `adopt` replaces a blank design before checking for a
   waiting dialog or a running save, so Home samples and asynchronous opens on a blank tab bypass the refusal. → Check
   `Refusal::for_switch` (and the window busy state) first, for the blank-replacement path too. Test: blank tab + file
   dialog open → Home sample / Files open refused with the dialog words, nothing replaced.
3. **Recovery entry lost.** `file_load.rs:529–536,1164–1170`, `recovery_ui.rs:279–289`: recovery removes the autosave entry
   before loading; neither the tab-limit refusal nor an adoption refusal offers it again, so the autosave disappears from
   the recovery list until restart; the early tab-limit refusal also uses non-localized words. → On any refusal the entry
   is offered again (or removed only after a successful adoption), and every refusal uses the `Refusal` words. Test: tab
   limit reached / dialog open → recover → refused with the localized words, the entry still listed, the autosave file
   untouched.
4. **Small:** remove trailing whitespace (`agent_chat/host_bridge.rs:464`) and the duplicate native-only attribute
   (`control.rs:3073–3078`).
(The review's other item — the PR text about a blocked copy switch — is the controller's; the intended behaviour stays as
4d made it: a blocked copy switch changes nothing and the turn keeps working on its current design.)

## Return (≤ 8 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:`.
