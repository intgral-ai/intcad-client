# Round 3 — candidate 43241f4d (continue your round-2 run on the new build)

The app was rebuilt and redeployed; you continue the same retest on **43241f4d**
(= fb34ac24 + fix package W12, reviewed). Your earlier REPORT.md stays where it is as the
record for fb34ac24; **start a new REPORT.md in the new run directory** (given in your
resume message) whose matrix carries over each fb34ac24 result marked "(fb34ac2)" and
adds this round's results marked "(43241f4)". New summary file:
`…/work-items-actions-evidence/<platform>-retest-43241f4-summary.md`.
Verify identity first (About / hash from the resume message). The owner has signed in as
account A on this build; close the account popover first.

## W12 — test these first (they were FAIL / deferred on fb34ac2)

One rule now: **from the Confirm click until that operation's result, the design is busy
with a confirmed change** — for delivery confirmation, undo, one-file restore and goal
closure alike.
1. During that window (panel shows "Recording the confirmed change…" / the closure's
   recording): Ctrl+S → refused with a visible "wait for the recording…" reason, the file
   is not rewritten (check mtime + hash over ssh), and **no** "saved but not recorded"
   warning or Retry appears afterwards; Ctrl+Shift+S / File › Save As → refused, no native
   picker. Do it for an undo, a one-file restore and a goal closure.
2. Quit (window close button, one click) during that window → the window stays until the
   operation has its result, then closes by itself; after relaunch the operation has
   landed (refs, file hash, notice or history). Record seconds from click to close. Once
   for undo or restore, once for goal closure.
3. A design switch before the write starts still cancels with the scoped notice (spot
   check once; now also for goal closure).
4. **Copied project, first write:** make a fresh full copy of a project (`cp -a` /
   `robocopy /E /COPY:DAT`), run **no git command** on it, open it and confirm a delivery
   into the open version: it lands on the first confirmation (no "may have been only
   partly done"). Same for an undo and a one-file restore on another fresh copy.
5. Undo notice names the design ("… Changed designs: Box.sc." / ZH "涉及的设计：…").
On Linux the pre-start window is short: use a larger design/history if you can; if you
cannot hit it with real input after three tries, record NOT_RUN with the timings.

## Then
Everything still NOT_RUN or BLOCKED in your fb34ac2 matrix, and Part B's remaining cases,
with the same account protocol (you sign out yourself; for a sign-in stop and return to
the controller; batch). F2 (account B) last — ask then.
