# F7 — two closing fixes confirmed by three seats on F6

Same checkout and branch as F6 (`/home/hyjing/Code/intgral/intcad-client-wi-p2t3`,
`feat/work-items-f6`), commits on top of the shared-hook fix. Owner's standing
instruction: keep the engineering simple. Seat C confirmed F6 items 1–3 and the folder
sentence; seats A1 and C independently found the first item below, seats A2 and C the
second.

1. **A definition form must always be leavable (A1 P2, C P2 — a dead end).** With one
   permanently unreadable item definition and no terminal receipt, the create/edit form in
   its waiting or uncertain state can never be left: Back is withheld, Cancel disabled, the
   form replaces the list, Refresh never settles it (`WorkItemDefinitionForm.tsx:75–105,
   160,175–177,205–212`; `WorkItemsView.tsx:407,545`). Ruling: the person can return to
   the list while the request is unsettled; the draft and the pending request are kept
   (reopening the form shows them, still waiting/uncertain); submitting again stays
   blocked until a matching terminal receipt or a complete reread settles it. No new
   sentence needed if the form's existing uncertain wording reappears on reopening. Page
   scenario: unsettled create → back to the list → reopen → same draft, Submit disabled →
   receipt → settles.
2. **"Recorded" only with positive evidence (A2 P1, C P1 — a false statement).** For a
   checkout-wide (Record now) unverified record, F6 settles a clean checkout at a stable
   tip as "Recorded locally" (`save_job.rs:850–865,889–890`). A clean checkout does not
   prove the record landed (the person may have put the previous design back, or recovery
   verified it did NOT land and the follow-up read failed). Ruling, simplest truthful form:
   - recovery's own verified outcome in the same pass (landed / did not land) is used when
     present, as now;
   - otherwise a clean checkout settles to a new neutral state with one new sentence pair —
     EN "No saved changes are waiting to be recorded. The earlier recording could not be
     verified." / ZH "没有等待记录的已保存改动。之前的那次记录无法核实。" — no action, no
     "recorded" claim, and the "Check and recover" loop ends;
   - tracked saved changes still present → saved, not recorded, with its normal action (as
     now); read failure → the retryable "could not check" warning (as now).
   The named-Save path (direct byte comparison) is unchanged. Host tests in EN/ZH for the
   neutral state, and the A2 / C sequences (old design put back; verified not-landed then a
   failed read) end in the neutral state, never "Recorded". New key in the pending
   `work-items-record.json` overlay; the vocabulary scan passes by rule;
   `page_error_summary` stays exhaustive if a situation is added.

Process as in F6: per item a tests-only commit, RED on that clean commit, then the
change; bundle in its own commit; SOURCES hashes last and alone; logs `f7-*.log` headed by
the clean commit SHA, EXIT=<n> last; one host suite per cargo invocation (`record_`,
`assistant_web::work_items_record_tests`, `assistant_web::work_items_read_tests`); ui-egui
`locale_ids`, `notice_words`, `web_text_order`; bundle `--check`; shared fixtures via a
private copy of `browser-final/` (hand back a patch if a shared check legitimately
changes); the standalone page checks (`r23-browser.mjs`, `f2-browser-activation.mjs`,
`f5-f4-browser.mjs`, `f5-browser.mjs`, `tools/check-definition-pending.mjs`); whole host
once, failures by name (exactly the three long-known ones). Append "F7" to f6-report.md.
