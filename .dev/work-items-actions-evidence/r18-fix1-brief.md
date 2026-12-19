# R18 fix round 1/5 — the result notice must never overstate, vanish or mislead

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only, branch
`feat/work-items-desktop-actions`. Runs **after** R17a fix round 4 is committed, by the
same implementer, as separate commits with separate logs (`r18-fix1-*.log`) and a
separate report section ("Fix round 1" appended to `r18-report.md`). Requirements,
fence and process as in `r18-brief.md`; R17a's entry point and truth table stay
authoritative for "did a write start".

Purpose reminder: the person does not know Git. After a write the window must tell them
truthfully what happened. "Recorded" only when verified; never success wording for an
outcome the app could not verify; a warning about an unverified write never disappears
by itself.

## Independent task review at 33652b6 — findings (verbatim)

Spec 1/6: NOT MET — checked-out delivered/undo/restore notices come from the typed result (`desktop/crates/ui-egui/src/tickets.rs:2942-2972`; `.../tickets/goal.rs:556-563`), but a non-checked-out delivery sets none (`tickets.rs:2942` requires `delivered_paths_in_window`) and a may-have-written comparison failure sets none (`tickets.rs:2930-2939`).
Spec 2/6: NOT MET — survives reload/tab/context/hidden, root-keyed, hidden in B (`work_items_record.rs:307-389`), but a refused action clears a Recorded notice (`tickets.rs:2866,3015,3103,3125,3141`; `goal.rs:758`; `work_items_record.rs:780`; `contribution.rs:386`) and a newer Recorded write replaces an unresolved Uncertain notice (`work_items_record.rs:335-338`).
Spec 3/6: NOT MET — headline is chosen by operation, not outcome (`WorkItemsNotice.tsx:25-27`), so Uncertain/NeedsRecovery says “was restored”/“was undone…back to the version”; the Recorded primary is silently refused while a comparison is open (`WorkItemsView.tsx:330-336,389-390`; `panel.rs:2130`). One primary, collapsed details, EN/ZH complete otherwise.
Spec 4, 5, 6: MET.

P1 `WorkItemsNotice.tsx:25-27` + `desktop/assets/locales/pending/work-items-notice.json:4-6` — seq: restore/undo with Uncertain or NeedsRecovery → success-tense headline above “may have been recorded”; impact: the notice claims the outcome acceptance forbids; remedy: choose the headline by outcome (past-tense success only for recorded; neutral “Restore of {item}”/“Undo of the delivery to {item}” otherwise) and test it.
P2 `work_items_record.rs:358-362` with the call sites above — seq: after a delivery, refuse a confirm or signed-out Record now → the Recorded notice disappears with nothing written; impact: receipt lost, contradicting the report’s “refused/read-only unchanged”; remedy: call `write_requested` only after the admission gate.
P2 `work_items_record.rs:335-338` — seq: uncertain undo on main, then a formal delivery to main succeeds (allowed despite the hold) → the new Recorded notice replaces the warning while `panel.rs:900`/`goal.rs:652` still hold; impact: “stays until the hold is resolved” broken, warning lost; remedy: keep the non-recorded notice until `clear_recovery_holds` resolves it.
P2 `goal.rs:543,624` + `panel.rs:1726` — seq: start restore in A, switch to B (both have item `goal`), publication completes, return to A → A’s notice names B’s goal title; impact: wrong-project text; remedy: capture the name at admission or use it only when `root(app)==result.root()`, and read actor at admission.
P2 `WorkItemsView.tsx:330-336,389-390` + `panel.rs:2130` — seq: recorded notice plus any open comparison → “View project history” is enabled but `Panel::open` returns false, silently; impact: primary action leads nowhere; remedy: disable it while comparison/goal review is open or surface the refusal.
P3 `work_items_record.rs:309,383-393` — `page_state` canonicalizes the shown root and serializes the notice every frame whenever any notice is kept; 33652b6 only skips an empty map; remedy: cache the canonical key/notice.
P3 `goal.rs:79,138,652` + `work_items_record.rs:1030,1174` — `delivery_holds` is never cleared, so after successful recovery the notice is gone but the history view still shows the old “may have been recorded” hold; impact: two sources disagree; remedy: clear the matching hold with the notice.
P3 `tickets.rs:2799-2806` + `work_items_record.rs:368-371` — dismiss accepts any outcome and carries no notice identity; a delayed/crafted message can remove an Uncertain warning or a replacement notice; remedy: accept only Recorded and match commit/at.
P3 wording (`WorkItemsNotice.tsx:23-27`; locale `work-items-notice.json:4-6,8`) — file restore names the Work Item, not the restored file; “back to the version before that delivery” overclaims if later writes exist; “check the project’s history” conflicts with “Check and recover”; remedy: “An earlier version of {file} was restored for {item}”, qualify the undo, align the next step.
Evidence gaps: no committed page rendering test for outcome/locale variants; no tests for refused-action retention, uncertain hold on sign-out, cross-project naming, or the Save As button; the new reload tests wait on `test_reload_pending`+`file_load.idle` — recheck that predicate against the pending-reload fix now on this branch.

## Controller rulings

1. **Wording is a function of (operation, outcome), decided once, in typed code, and
   tested.** Past-tense success ("was delivered / was undone / was restored") only for
   `Recorded`. For `Uncertain`: say what was attempted, that it may have been recorded,
   that the app could not verify what changed — never success, never "nothing changed".
   For `RecordedNeedsRecovery`: it was recorded, the project's files may be incomplete.
   Compute the message identity in the host from the typed outcome (so a Rust test pins
   every (operation × outcome) pair in EN and ZH and fails if an unverified outcome gets
   success wording); the page renders what it is given.
2. **Every terminal outcome of a confirmed delivery, undo or one-file restore sets a
   notice from the typed outcome** — whether or not the target is the checked-out
   branch, and including a comparison failure that may have written (→ unverified
   notice, never silence). A refusal or a write that never started sets none and
   removes none.
3. **Lifetime.** A `Recorded` notice is removed only by: the person's dismissal of that
   exact notice, or a later write to the same root that was actually admitted and
   started (R17a's `started`), which replaces it with its own result. A refused,
   stale, signed-out or otherwise not-started action changes nothing.
   An unverified notice (`Uncertain` / needs recovery) is removed only when the hold it
   describes is resolved by recovery or inspection. A later result for the same root
   never replaces or hides it: the page shows the unresolved warning first and the
   latest recorded result below it; the page still has exactly one primary action (the
   warning's). When recovery resolves the hold, the history view's matching hold goes
   with it — one source of truth, or two that cannot disagree.
4. **Identity is captured when the write is admitted, from the write's own project:**
   item/design name, operation, actor, root. Nothing is looked up through the shown
   project at completion time. Test with two projects that both contain an item with
   the same id and different titles.
5. **Never offer a control the host will refuse.** While a comparison, goal review or
   anything else makes "View project history" unavailable, the notice keeps its text and
   Dismiss but does not offer that action (or the action works without discarding the
   open review). Same check for "Check and recover" in every state it can be shown
   (signed out, recovery already running, another project's hold).
6. **Dismiss** carries the notice's identity (root + result id/time), is accepted only
   for a `Recorded` notice of the shown project, and is a no-op otherwise.
7. Wording: a file restore names the restored design file (its file name, not a path)
   and the item; the undo sentence does not claim the whole project is back at an earlier
   version when later changes exist (say what was undone); the unverified notice's
   sentence and its button name the same next step. New/changed EN/ZH keys only in the
   pending overlay; regenerate with the repo tool; never hand-edit `dist/`.
8. Cache the per-frame notice payload if that is a local change; otherwise report cost.

Not in scope (list in the report, do not change): that a formal delivery to a target is
allowed while that target has an unresolved undo/restore hold — report exactly which
routes consult `uncertain_delivery_targets` / `delivery_holds` and which do not.

## Tests first (tests-only commit, behavioral RED on the R17a-fix4 handoff SHA)

Host tests through real messages and frames, real checked-out `main` with the design
open (as the existing R18 tests do): (operation × outcome) wording matrix EN/ZH; refused
confirm, signed-out Record now and a stale request each leave a Recorded notice intact;
uncertain undo then a successful delivery to the same target → warning still shown
first, recorded result below, hold intact, one primary action; recovery resolving the
hold removes the warning and the history hold together; two projects with the same item
id; "View project history" not offered (or working) with a comparison open; dismiss with
a wrong/stale identity and dismiss of an unverified notice are no-ops; non-checked-out
delivery and may-have-written comparison failure each set the right notice; Save As
button refusal during recording (the shortcut is covered already). Re-check the reload
tests' settle predicate against the #172 fix now on the branch. State RED vs coverage.
Provide the updated page-state JSON per variant in the report (the controller extends
the browser fixture from it).

## Process and handoff

As `r18-brief.md`: bash, `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target
CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`; one host
suite per cargo invocation; all `goal_tests`, `work_items_record_tests`,
`work_items_read_tests`, project default and `--features test-support`, ui-egui
`--test locale_ids --test web_text_order --test work_items_recovery_guard`, wasm, clippy
`-p intcad-project --tests -D warnings`, bundle `--check`, browser wrapper, attribution,
inventory audit (`stale=0 verbatim_changed=0`), `git diff --check <base>..HEAD`.
Inventory hashes in their own last commit. Clean committed handoff; return status,
commits, one-line test summary, concerns.
