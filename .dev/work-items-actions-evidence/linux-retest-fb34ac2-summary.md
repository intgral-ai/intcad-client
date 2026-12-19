# Linux real-window retest — fb34ac24

| Case | Result |
|---|---|
| Identity, signed-in startup, F1 | PASS deployed SHA and default-closed Tickets; saved-off retention across restart NOT_RUN (launcher clears settings). |
| Case 8 | PASS G01 measurement and equivalent G04 fresh closure, G02 miss cold/refresh/reopen. |
| Inspect >128 KiB | PASS with 227772-byte design, no write. |
| #169 | PASS immediate and settled. |
| Case 10 | FAIL first checked-out confirmation; fresh review after Recover/Refresh and Git stat refresh landed with correct bytes, receipt, two parents and model; comment, inspect, reopen and notice verified. |
| Case 11 | PASS undo and one-file restore; R18 undo notice omits design name. |
| R19 / #172 | PASS A shown, pre-write cancellation and journal-observed B switch with reload on return; in-flight Save and extended variants NOT_RUN. |
| R17b | PASS same unchanged task after undo; dirty goal closure NOT_RUN. |
| #168 / #167 / keyboard / #162 | PASS panel wheel and viewport zoom, right-click overlay via X11, Tab/Enter comment, settled editing copy. Clipboard and failed read retry NOT_RUN. |
| #170 / F13/F14 | PASS invalid project name wording; S7/F13 signed-out EN refusal and Close only. Other native setups and F13/F14 variants NOT_RUN. |
| Remaining Part A | Pre-write Save/Save As/Quit deferred to next candidate. Stale confirmation and F8 NOT_RUN. |
| S1–S7 / F2–F5 | F4/S6/S7 PASS. S2: read-only list/detail and pinned history; manifests changed only editor locks, legacy attachment route NOT_RUN. S3 draft retained immediately after sign-out; same-detail re-enable inconclusive after project navigation. S4 PASS chat gate and `UNSUPPORTED_CAPABILITY` both account states with identical per-file manifests. S5 signed-out gate PASS, after-sign-in recovery BLOCKED pending A. Fresh signed-out S1 and F3/F5 NOT_RUN; F2 needs B last. |
| W1–W3 / F6–F7 / F9–F12 / F15–F17 | NOT_RUN at handoff. |

1. At 15:49 UTC the first frozen checked-out delivery reported partial completion within 1.54 s; Git expanded details said `Entry 'Box.sc' not uptodate. Cannot merge.` Git showed unchanged tip and design, empty journal/recovery. Controller classified it as known W12-3. A fresh confirmation landed after Recover/Refresh and ordinary Git status, so Recover alone is unverified.
2. Both #169 paths preserved unsaved Height 55/56. Undo and restore landed truthfully, with notices and the expected geometry after reload.
3. R19 cancellation before journal entry kept both projects unchanged; a switch sent after the journal appeared and while A's ref was still old allowed the write to land, kept B unchanged, and showed the correct restored A model on return.

Report: `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-intcad-client-work-items-actions-40dfc7017864-l99/20261213T134414Z-739820/REPORT.md`.
