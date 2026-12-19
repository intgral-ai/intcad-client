# R5 — R2 v2 (A01) dispatch inputs and the R5 checklist (controller, 2026-12-16)

Run `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/segment-r2v2.md` on **your platform only** with:
- `<SOURCE_SHA>` = `a79f3725c69fa431e2faf90219a0fc9770993797` (Client `develop` with #268, #266, #273).
- `<EXE_SHA>`: Linux `/usr/bin/intcad` = `acc0ab4c8137899fd359f61d6ed9f391b431e169145d7433d9c478e176b6faa7`; Windows installed
  `intcad.exe` = `baf82ce00c88cffd3dfa6e60c8e9b21d67a4a46929eb9f214fe46b44423c1687` (check it first; stop on a mismatch).
- `<HARNESS_SOURCE>` = `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`.
- Before any `shot`/`click`/`key`/`type`: compare your task's `meta.json` `vnc_port`
  (`~/.local/state/intcad-e2e/vms/<domain>/meta.json`, Windows under `~/.local/state/intcad-e2e/windows/vms/`) with
  `virsh -c qemu:///session dumpxml <domain>`'s VNC port; if they differ, stop and report (input would reach another VM).
- The R4 acceptance projects were moved to `R4-archive`; create a fresh `R2v2 Block` / `R2v2-Block` as §1 says.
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

Evidence path as in the segment: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/a79f3725c69fa431e2faf90219a0fc9770993797/<linux|windows>/r2v2-a01.md`.
