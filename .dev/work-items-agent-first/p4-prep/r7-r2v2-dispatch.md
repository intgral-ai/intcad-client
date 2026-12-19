# R7 — R2 v2 (A01) dispatch inputs and the R5 checklist (controller, 2026-12-18)

Run `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/segment-r2v2.md` on **your platform only** with:
- `<SOURCE_SHA>` = `5c0b918c38f4e80178428c346d3126b9ce8318a3` (Client `develop` with #287 and #288 on top of #268, #266, #273).
- `<EXE_SHA>`: Linux `/usr/bin/intcad` = `17e98e944a1e716dd8cedd96f767598b90c256db0f34a6ccb370f6bf47406c50`; Windows installed
  `intcad.exe` = `a60407f45e59dcdeb566b481c62c39c3673be1d0e3378112f6278b28912a6355` (check it first; stop on a mismatch).
- `<HARNESS_SOURCE>` = `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`.
- Before any `shot`/`click`/`key`/`type`: compare your task's `meta.json` `vnc_port`
  (`~/.local/state/intcad-e2e/vms/<domain>/meta.json`, Windows under `~/.local/state/intcad-e2e/windows/vms/`) with
  `virsh -c qemu:///session dumpxml <domain>`'s VNC port; if they differ, stop and report (input would reach another VM).
- The R5 acceptance projects were moved to `R6-archive`; create a fresh `R2v2 Block` / `R2v2-Block` as §1 says.
- Click the 3D view before any keyboard input so focus is never on the account button.

## R5 checklist — record each as PASS / FAIL / NOT_RUN in your evidence (in addition to the segment's steps)
These are the fixes R4's real-window run found missing; this package is the first that has them.
1. **#266 — the Assistant's Work Items actions are admitted.** Its first Work Items action after the hand-off is not
   refused ("not available in this window" must not appear); it does not call generic ticket tools that are refused
   ("is not a command" must not appear); it does not guess an id like `G-1`; its writes show the Assistant as actor
   ("The assistant, for you"); it works through a ticket and its own contribution copy, never the open delivery design.
2. **#268 — typing during the hand-off.** Right after pressing Hand to the assistant (or Open Assistant), type a short
   line in the Assistant box and press Enter **once**: the text stays in the box, nothing is sent, a "Preparing the goal
   and Assistant conversation…" (or recording) notice shows; after the first turn starts, the text is still there and
   Send works. A second press of **Open Assistant** while it prepares answers "busy" and the hand-off continues. Delete the
   test line afterwards without sending it (so the chat stays the hand-off's own).
3. **#273 — the goal card tells the truth.** While the Assistant's turn runs, the goal card says "The assistant is
   working" (never "Ready for your review" with nothing done); while the Assistant waits for your approval it says the
   chat's waiting words; when it stops with nothing to review it says "Stopped"; "Ready for your review" appears only when
   there is something to review. Screenshot each state you see with the time.
4. **Plain words.** Any refusal or notice you see: quote it; flag any Git term, id, path or raw English-only/technical
   error in normal text.

Evidence path as in the segment: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/5c0b918c38f4e80178428c346d3126b9ce8318a3/<linux|windows>/r2v2-a01.md`.

## R7 additions (the two fixes this package is the first to carry)
6. **#287 — sign-in survives billed work.** The account chip must stay signed in for the whole segment. After the
   Assistant's fourth billed operation and again at the end, record the chip text and whether Tickets still allows
   changes. "Checking…" that does not resolve, or "Sign in to make changes" without a sign-out, is a FAIL: stop and report
   the time and the last operation.
7. **#288 — the Assistant uses the app-measured path.** It must not stall on `measure` / `inspect_design`: it reads sizes
   from parameters, edits in its own contribution copy, saves, integrates, and reads the gate's verdict. Record whether it
   called a refused tool (quote the refusal) and whether it reached an app-measured result for each requirement.
8. **Plain approvals.** An approval to save a picture reads "Allow the agent to save <file>?" with the file name only, and
   its Details (collapsed) show the full method and path. Auto-allowed notices show plain titles ("Intcad app set
   parameter"), never `intcad-app_…`. On Windows, the Assistant's own screenshot into its scratch folder must not ask.

## R7 additions (what this package fixes; record each PASS / FAIL / NOT_RUN)
9. **#297 — a redundant parent link.** If the Assistant creates its ticket with a link to the goal, the create succeeds
   (one ticket under the goal). "The result could not be verified" must not appear for a create.
10. **#297 — looking around keeps the Assistant's tools.** While the Assistant's turn runs you MAY, and at least once each
    SHOULD: open the goal's detail ("View progress") and go back; open and close the goal's history; switch the right rail
    between Assistant and Tickets is not needed (they sit side by side). After each, the Assistant's next Work Items action
    must not answer "This Work Items action is not available in this window." Record the time of each look and the next
    Work Items card's result.
11. **#297 — the Assistant's own writes do not cost it its next call.** Two Work Items writes close together (create
    ticket → start contribution copy, save → integrate) must both succeed.
12. **Still by design (do NOT do these during a running turn, they end its tools):** opening Files/Review/another rail
    panel and coming back to Tickets; collapsing the Tickets panel; writing in the Tickets panel yourself (comment, new
    goal, requirement edits). Use the acceptance page only when the Assistant has stopped and the goal says
    "Ready for your review".
