# Final real-window retest of #145 — what is new since the last run, and how to report

Shared by the Linux and Windows runners (each has its own dispatch file with the target,
the harness commands and the fixtures). Read this after your dispatch file.

## Context

The previous real-window run was on the early-signal build `b06959f`. Since then the
branch went through its final review and fixes; the candidate under test is the final
one. The previous run's findings that should now be fixed:

- Linux and Windows: after a confirmed delivery, undo or one-file restore the panel did
  not acknowledge the write ("Open done" / back to the list) — now a result notice
  stays visible (R18, sheet section "Result stays visible").
- Windows #172: after a restore in A with a switch to B during the write, A showed the
  old model — now A reloads by itself (sheet section R19).
- Case 8: a dirty-checkout closure refusal said "This project cannot be used for Work
  Items" — now it says to record or recover the saved changes (R17b).
- Windows: wheel and right-click were BLOCKED by the harness — the Windows `click`
  command now takes a button (3 = right, 4/5 = wheel).
- The native New Project dialog showed raw error text — now typed explanations, one next
  step at a time (#170, R24).

## Sheet sections, in this order (all in `real-window-retest.md`)

Part A (engineering cases; do these first):
1. Identity, sign-in state, **Tickets shown by default on a fresh profile** (the
   launcher clears settings: the right rail shows the Tickets entry and the panel is not
   open — section "Tickets shown by default" and F1).
2. Case 8 (and on Windows the canary first), Inspect > 128 KiB, #169 twice.
3. Fresh case 10 delivery, case 11 undo and one-file restore, **with the R18 checks**
   (result notice visible after reload; still there after a same-project tab switch; not
   in another project; dismiss works; raw identifiers only in collapsed details), and
   **F8** (an unverified change on a target refuses a new delivery to it in plain words
   with Recover; another target works; after Recover the first target delivers).
4. #172 / R19 two-project steps (close → reopen by File → Open → write while B is shown),
   R18 "Save during recording", R17b "same task after an undo" and "goal closure with
   saved but unrecorded changes".
5. #168 wheel, #167 right click, Tab/Enter, collapsed copyable details, #162 editing copy,
   read retry without recovery.
6. New Project / version-history step (#170): the R17c list plus **F13** (step opened
   from Tickets: sign out → one sentence, Close only; switch project → "no longer
   belongs…", Close only; a record running in the panel → Confirm disabled with the
   reason, returns afterwards) and **F14** (project files added to existing history,
   then Check again → the sentence names project files). 1024×720 where the platform
   allows, keyboard only, EN and ZH for at least the refusal states.

Part B (sign-in boundary, records, comparison; after Part A):
7. Signed-out S1–S7 and F2–F5 — **these need the owner to sign out and in**; never do
   it yourself. Do everything that does not need a change of account first; then stop
   and list exactly which steps need the owner, in order, so the controller can ask.
8. W1–W3, F6 (save twice quickly then Quit → reopen: both saves in history; record how
   long the window takes to close), F7 (Check and recover ends; never loops), F9 (restore
   from a kept-aside version over an open design → model reloads, also in a background
   tab and a dialog-reopened design), F10 (Keep the current state for a kept-aside result
   whose place has moved on), F11 (Linux: Save As `a:b.sc` → saved, not recorded, told
   to save under another name or folder, no Retry; Windows: mixed-case and reserved
   folder spellings through Save As), F12 (observe and describe only — issue #188),
   F15 (compare against the task open in this window: Publish disabled with the sentence
   "This task is open in this window, so the compared result cannot be published to it
   here."; Cancel available), F16 (a "could not confirm" create can be left and reopened
   with its draft, Submit disabled; no second item), F17 (Undo toast gone after a project
   switch; a dropped edit's notice shows on every Tickets surface).

## Rules that did not change

Real input for every action under test; the control channel only to read state and
locate controls; a screenshot after each significant step and look at it; facts over
`ssh` before and after every write (refs, parents, status, design hashes, journal and
recovery listings); never repeat a write that may already have happened; `NOT_RUN` with
the reason when a timing cannot be produced in a real window. Count and quote any
message that shows Git terms, identifiers, paths or raw command text outside an expanded
"Technical details", and any "may have been recorded" / "could not be verified" after a
write the facts show landed.

## Report

`REPORT.md` in your run directory: identity; sign-in state; one matrix covering every
numbered item above and every sheet line (PASS / FAIL / BLOCKED / NOT_RUN, expected vs
actual, exact text, elapsed time where asked, screenshot names, facts); then one section
per case. Append as you go. Summary (matrix + the three most important findings) at the
path your dispatch file names. Screenshots stay local; no account details beyond
"signed in"; no credentials or codes anywhere.
