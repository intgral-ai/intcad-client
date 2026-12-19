# Batch E — partial delegation and merged continuations (2 items)

Read `p3-batch-common.md` first. Head: the branch head the controller names (after Batch A, which
added the stalled-continuation state). Logs: `evidence/p3-batchE-<phase>.log`.

1. **Partial delegation must not duplicate.** When a person hands a goal to the assistant, the app
   records the requirements and the goal as separate writes; a sign-out in between stops the rest, but
   the read-back only checks the goal (`desktop/crates/project/src/work_items/store.rs:721,750`), the
   form clears the request and a resubmit creates fresh ids
   (`desktop/packages/assistant-web/src/tickets/WorkItemDefinitionForm.tsx:48,65`). Keep the request and
   its ids when the result is partial / uncertain so a resubmit recognises what exists and does not
   recreate it; say plainly which requirements were recorded. Tests: project (resubmit after a partial
   write → no duplicate) and browser (the form keeps the request and shows what was recorded).
2. **Merge continuations.** A second recorded choice is dropped while another continuation is queued,
   and the active-turn early return skips the 30 s deadline (`desktop/crates/ui-egui/src/agent_chat/mod.rs:2292,2316`).
   Queue one continuation that names every recorded choice not yet picked up; the deadline applies on
   every path; on expiry use Batch A's Stopped + "Let the assistant continue" state. Host test: two
   choices while busy → one continuation naming both; expiry → Stopped.

Checks after the fix: `t -p intcad-project`, `t -p solidcraft --bin intcad goal_`, `b check-panel.mjs`
×3 if the page changed, bundle `--check`.
