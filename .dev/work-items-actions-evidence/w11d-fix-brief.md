# Fix package W11 — failures from the Windows real-window retest of 11d9d68

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-botfix` only (branch
`integration/develop-c85706d` at `11d9d686…`, clean = the #145 main line). Create branch
`feat/work-items-w11-fix` there from 11d9d686. Target
`/home/hyjing/Code/intgral/.dev/work-items-botfix-target`, `CARGO_BUILD_JOBS=4`,
`--manifest-path desktop/Cargo.toml --locked --offline`. Tests first; RED on that clean
commit; logs `w11-fix-*.log` in `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/`
(SHA of a clean commit first, `EXIT=<n>` last). No push, CI, GUI, intcad-e2e, other
checkouts or subagents. Keep each fix as small as possible.

Evidence: run report
`/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261213T110536Z-3847640/REPORT.md`
(sections "#172/R19 dialog-reopened A, switched to B", "Case 11 undo / restore" R18
bullet, "F6 save and quit") and its `screenshots/` (`w11d-143`…`148`, `w11d-120`…`124`,
`w11d-176`…`187`). The app was relaunched from the Start menu, so no app log exists for
these steps — diagnose from code and reproduce in host tests. Sheet:
`real-window-retest.md` sections R18 "Save during recording", R19, "Result stays
visible", F6.

## W11-1 (P2, blocks #145) — a confirmed one-file restore vanished after a tab switch

Steps (Windows, 12:00 UTC): project A's design tab closed and reopened with File → Open;
project B's design open in a second tab. In A: Tickets › history › Review one-file
restore, Confirm once → the page showed "Recording the confirmed change…"
(`w11d-145`). Switched to B's tab (+9 s; B showed nothing of A's, fine). Back to A at
+37 s: the Tickets panel was on the Work Items **list**, no result, no refusal, no
question, model unchanged (`w11d-148`). Git: A's ref, parent, file hash, reflog,
journal and recovery all unchanged — the write never started. Earlier the same run, the
same restore with A kept in front landed and was acknowledged (11:52).

Find why the confirmed operation is dropped (likely the panel/page reload on the tab
switch discards a confirmation that is still between the page and admission — e.g.
waiting for exclusive editing access, a pre-admission read, or an activation/generation
check — without telling anyone). Required behaviour, whichever phase it is in: a
confirmed operation either runs to its normal end (then A reloads by itself and shows
the R18 result notice, as R19 requires) or ends with a visible refusal/"not done"
notice in A that says nothing changed and offers to try again — never silence. Do not
weaken the rule that a page message from before an account/activation change cannot
write; a plain tab switch inside the same account is not such a change. Host test
through the real page → host → admission path with a tab switch at the step you find.

## W11-2 (sheet R18) — Ctrl+Shift+S opened Save As during "Recording…"

Ctrl+S and Ctrl+Shift+S during the restore's recording both showed "Wait for the
recording to finish before saving this design." immediately, yet ~35 s later the native
Save As dialog appeared over the still-rendered "Recording the confirmed change…"
(`w11d-122`, `w11d-123`; cancelled, nothing written). Sheet: both are refused with a
visible reason during "Recording…". Make Save As check the same save hold before it
opens the dialog (and not open later from a queued request); confirm the hold is still
applied when the dialog's path comes back.

## W11-3 (F6) — Quit right after a save did not close the window

Ctrl+S then the window close button back-to-back: "Wait for the recording to finish." /
"Recording locally…"; after "Recorded locally." the window stayed open; a second click on
the close button left it open; Alt+F4 then closed it (`w11d-178`…`185`). Data was correct
after reopening. Find out what happens to a close request made during recording
(deferred, refused, or lost) and why the next close-button click did not close. Wanted:
a close during recording closes by itself once recording ends (or says it will), and a
later close request always works. Rate it: if the close button can stay dead, P2.

## W11-4 (sheet R18, small) — delivery result notice does not name the design

"The confirmed change to T01 was delivered to this project." names the task, not the
design (`w11d-95`); undo and restore name `Box.sc`. Sheet: "what was done, to which
design". Add the changed design name(s) (one name, or "N designs" plus the first) in EN
and ZH; pending overlay + `SOURCES.tsv`.

## Not in this package (do not change)

The inline technical labels on goal review, history, inspect and the New Work Item form
("Local goal ref", "Goal commit reviewed", "Committed blob", "Draft base", account id)
are the old-panel keys in `DEFERRED_KEYS` that the user assigned to Plan 3. The
renamed-target R17b variant (built with Git tools) is P3.

## Checks

The new tests RED then GREEN; `tickets_` / `work_items_` host groups that cover history,
restore, undo, delivery, reload and save holds; `--test notice_words --test locale_ids
--test work_items_recovery_guard --test billing_log --test account_entry`;
`assistant_ticket_writes`; MCP; project both modes; clippy; wasm; bundle `--check`;
attribution; inventory; whole host once (only the three long-known failures; #174/#193
named separately). Report `w11-fix-report.md` in the evidence folder: root cause of
W11-1 and W11-3 with `path:line`, each fix, the test table.

Return only: status, commits, root causes in one line each, RED/GREEN one line each,
test summary, rulings needed, concerns.
