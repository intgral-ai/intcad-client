# R17b on the integrated branch — fix round 2: every record rechecks, and three loose ends

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only, branch
`feat/work-items-desktop-actions`, clean at `22b229ee05d9fe6b64612970fff60cc3d553c9e5`
(`<base>`). Same implementer; fence and process as in `r17b2-fix1-brief.md`. Logs
`r17b-int2-*.log`; append "Fix round 2" to `r17b-int-report.md`.

## Scoped re-review at 22b229e — what stands

All three P1s ADDRESSED (unverified record keeps its truth with Recover; write controls
disabled while the shown checkout is owned; stopped worker has Recover); shared-fixture
patches complete and no assertion weakened; Retry only for the matching saved design;
six keys reworded; rule-based vocabulary scan; repo-side route matrix; journal class;
typed read failures; table-driven classification. Controller full suite at 22b229e
passes (host group 327; whole host 674 + the three known), with the two patched private
fixture sets.

## Open findings (verbatim)

- **P2 — saved-design record skips the active-operation check.** `action.rs:2138` runs `checkout_operation_active` only when `expected.is_none()`; `record_saved` (`action.rs:1788-1823`) passes `Some(...)`. Sequence: save a design while an external merge/rebase has a clean index → auto-record commits on that unfinished checkout. Ruling 4/report claim every record rechecks markers. Run the check for both forms and add a `record_saved` marker test.
- **P3 — checkout-changed record loses its action.** `save_job.rs:631` passes only `error.situation()` into `failed_record`; `situation.rs:1139-1150` forces `Action::None`, so the page says “This cannot be done right now.” / “Open Technical details…” instead of Refresh for `CheckoutChanged`. Carry the typed refusal/action or map it to Refresh.
- **P3 — signed-out terminal notice is a dead control.** `WorkItemsNotice.tsx:69` disables “Check and recover” when `!canWrite` and offers no sign-in route; a signed-out uncertain write leaves the person with no action or instruction. Add the sign-in replacement ErrorNotice uses.
- **P3 — cross-checkout ownership is not reflected, and the refusal text is not always true.** `shown_project_owned` is shown-checkout scoped (`work_items_record.rs:2015`) while the gate uses app-wide `owner_operation_busy` (`:1990`); a worker in another checkout leaves this page’s Retry/Recover enabled and then refused with “Wait for the current recording to finish.” (`work-items-record.json:26`), including when a publication or recovery owns it. Use one busy fact or a truthful per-operation reason.
- Evidence gaps: no checkout-changed / spawn-capture cell test; ownership host tests post only three of the write controls; no account-switch retry test; the repo route matrix does not assert "no extra post".

## Rulings

1. **A record never lands on an unfinished project, whichever way it starts.** The
   active-operation check (merge / rebase / cherry-pick / revert / bisect markers, an
   active Work Items journal) runs for the save-triggered record as it does for Record
   now, before anything is written, and yields the same typed "unfinished" class with
   the same wording and no record control. The save itself is unaffected (the design
   file is saved); the person is told the change was saved and not recorded and why,
   through the existing record status. Tests: `record_saved` with each marker kind and
   a clean index → nothing committed, refs unchanged, typed class; after the operation
   is finished → the next save records.
2. `CheckoutChanged` on a record keeps a way forward: the typed refusal maps to the
   Refresh action with plain wording (the project changed underneath; refresh to see
   it), not "Open Technical details…". Pin the cell in the record-outcome table test,
   and add the spawn/capture-failure cells the re-review found missing.
3. Signed out, the result notice's unverified variant offers the same sign-in route the
   error notice offers (one gate, one replacement), with the warning text unchanged.
   Another task (R23, in a different checkout) is making the whole panel read-only when
   signed out and will add a panel-wide sign-in line; keep this change local to the
   notice component and reuse the existing sign-in action so the two meet without
   conflict.
4. **The app-wide owner slot and what the page shows must agree, and the reason must be
   true.** Today one slot serves every project. Until that changes (it is on the
   final-review list), the page flag must reflect what the host will actually refuse:
   if a worker in any project makes the host refuse this page's write controls, those
   controls are disabled, and the visible reason names what is running in plain words
   (a change is being recorded / a recovery is running / a delivery is being recorded)
   and, when it is another project's, says so ("in another open project"). Reasons come
   from the typed owner kind, never from one fixed sentence. Host tests: owner in A,
   page of B → flag set, each write control's real message refused with the matching
   reason; owner gone → controls return.
5. Close the evidence gaps cheaply: extend the ownership host test to post **every**
   write control's real message while owned (table-driven from the list of controls);
   an account-switch test for Retry; "no extra post" in the repo route matrix.

## Tests first, checks, handoff

Tests-only commit, RED on that clean commit (first line of every recorded log = SHA of
a clean committed tree), then the fix; regenerated bundle in its own commit; inventory
hashes last and alone. Check list as in `r17b2-fix1-brief.md` (nine host groups,
project both modes, page_error_summary, locale/web-order/notice-words/guard, clippy,
native check, wasm, bundle check, both private fixture sets — update the private
copies and both patches if a notice assertion changes — attribution, inventory, diff
check, whole host binary once with failures named). Clean committed handoff; return
status, commits, one-line test summary, concerns.
