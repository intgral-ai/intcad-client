# R6 — dispatch inputs for every v2 segment after R2 v2 (controller, 2026-12-17)

Use with one of `segment-r3v2.md`, `segment-a02a03.md`, `segment-a04a05.md`, `segment-a06.md`, `segment-signout.md` (the
controller names which) on **your platform only**. Run order and dependencies: `segments-v2-index.md`.

- `<SOURCE_SHA>` = `7ef3ad24d43fcb6eac1f9da1e132ddef3eaa2d2f` (Client `develop` with #287 and #288 on top of #268, #266, #273).
- `<EXE_SHA>`: Linux `/usr/bin/intcad` = `ec5b1f74b31d4fc1176be765173f2eb2289f7ad8676bd80151ed0d4aaeb2838f`; Windows installed
  `intcad.exe` = `6bbeba3c31abe01b74638f38748b210215e6ae74174f18840d6f18018c2db160`. Check it first; stop on a mismatch.
- `<HARNESS_SOURCE>` = `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`. Tasks: Linux `p4-lnx-eng`, Windows
  `p4-win-eng` (`--platform windows`); global options before the verb.
- Before any `shot`/`click`/`key`/`type`: your task's `meta.json` `vnc_port` (Linux
  `~/.local/state/intcad-e2e/vms/<domain>/meta.json`, Windows `~/.local/state/intcad-e2e/windows/vms/<domain>/meta.json`)
  must equal the VNC port in `virsh -c qemu:///session dumpxml <domain>`; if not, stop and report.
- Evidence root: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/7ef3ad24d43fcb6eac1f9da1e132ddef3eaa2d2f/<linux|windows>/`.
  The R2 v2 result of your platform is `r2v2-a01.md` there (project, refs, hashes) — read it first.
- Signed in by the owner; **never open the account menu**; click the 3D view before any keyboard input. The built-in
  Assistant is "Using CommandCode" (DeepSeek V4.1 Flash): never open, change or remove the connection.
- Controller-prepared items: ask the controller (end your turn with the exact request) when your segment reaches one —
  A04 `brief.md` (after you created `A04-Brief` in the app and before the hand-off), A06b arming, A06d force-close, the
  sign-out and the owner's sign-in. Do not make them yourself.

## Checks that apply to every segment on this package (record PASS / FAIL / NOT_RUN where the segment touches them)
1. **#266:** the Assistant's Work Items actions are admitted (no "not available in this window", no "is not a command",
   no guessed id); its writes show the Assistant as actor; it works in its own contribution copy.
2. **#268:** while a hand-off prepares, text typed in the Assistant box stays there and is not sent; a second press of
   Open Assistant answers "busy".
3. **#273:** the goal card says the Assistant is working while its turn runs, the chat's waiting words while it waits for
   you, "Stopped" when it stopped with nothing to review, and "Ready for your review" only with something to review.
4. **Blocked switches (new in #266):** if opening or switching a design is refused, the words are plain ("Finish the
   current file or confirmation dialog first." / "Wait for the current project action to finish." / "Close a design
   first, then try again."), no tab is left half-open and nothing is reported as opened.
5. **Plain words:** quote every refusal or notice; flag any Git term, id, path or raw technical error in normal text.

## R6 additions (the two fixes this package is the first to carry)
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
