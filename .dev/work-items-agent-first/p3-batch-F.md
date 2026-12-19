# Batch F — a resumable partial handoff and truthful continuation text (2 items)

Read `p3-batch-common.md` first. Head: `57c8145d`. Logs: `evidence/p3-batchF-<phase>.log`.
Background: when a person hands a goal to the assistant, the app records each requirement and then the
goal; if that stops part-way (e.g. sign-out), the check reports `partial` with the recorded titles and the
same request may be finished without duplicates (Batch E, `57c8145d`).

1. **A partial handoff must always be resumable (no dead end).** Today Cancel after a verified partial
   result discards the only form that can resubmit it, and reopening Tickets loses it too; only "Check
   again" remains (it just re-reads) and "New goal" stays disabled
   (`desktop/packages/assistant-web/src/tickets/WorkItemDefinitionForm.tsx:38,107`;
   `WorkItemsView.tsx:706,862`). Simplest rule: while a request is pending as partial, the panel always
   offers **"Finish this goal"**, which reopens the handoff form filled from the pending request (the
   native side keeps the request's text and ids — use what Batch E already keeps; if the text is not
   kept, keep it in the same pending record, no new store). If the pending request can no longer be
   found (e.g. after a restart), do not block forever: "New goal" becomes available again and the
   already-recorded requirements stay visible. Tests: browser — partial → Cancel → "Finish this goal"
   reopens the filled form and the resubmit completes the goal without duplicates; host — reopen Tickets
   keeps the action.
2. **Continuation text must be true and plain.** The continuation inserts the option's internal id into
   the visible chat (`desktop/crates/ui-egui/src/tickets/work_items_inbox.rs:564,574`) — use the reviewed
   option's **title**. And "Let the assistant continue" sends "The person accepted this review" after a
   stalled choice or an acceptance conflict, when no acceptance was recorded
   (`tickets/work_items_delegation.rs:168`; `desktop/assets/locales/pending/work-items-goal.json:163`) —
   send the sentence that matches what actually happened: a recorded choice → "The person chose
   ‹title›. Continue."; a conflict → "Bring the main design's changes into the goal, then continue.";
   otherwise → "Continue the goal." (EN + ZH, overlay + SOURCES). Host tests assert the exact text for each
   case and that no id appears.

Checks after the fix: `b check-definition-pending.mjs check-panel.mjs` ×3, bundle `--check`,
`t -p solidcraft --bin intcad goal_`, `t -p solidcraft-ui-egui --features test-support --test locale_ids`,
and `python3 -B tests/test_product_attribution.py`.
