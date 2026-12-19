# Linux merge-condition retest — 43241f4

| Condition | Result / build | Screenshots |
|---|---|---|
| Case 8 | PASS goal checks, fresh closure and repeated miss (fb34ac2); PASS dirty refusal (43241f4). | `lfb3-15`, `-18`, `-28`–`-38`; `l432-74` |
| Case 10 | PASS first checked-out delivery on fresh copy (43241f4); unsaved refusal preserves both edits (fb34ac2); Save-first ordering NOT_RUN. | `l432-20`–`-21`; `lfb3-49`–`-56` |
| Case 11 | PASS first undo and restore on separate fresh copies (43241f4). | `l432-24`–`-28` |
| Stuck recovery | PASS signed-out protection (fb34ac2) and one settlement on signed-in open (43241f4). | `lfb3-176`; `l432-46`–`-47` |
| Delivery / undo / restore result | PASS all three; undo lists Box.sc (43241f4). | `l432-21`, `-25`, `-28` |
| #172 | PARTIAL: dialog reopen and journal-timed switch landed; B unchanged (43241f4); precise Files-return dimensions and in-flight Save refusal unverified. Clean repeat blocked at sign-in. | `l432-58`–`-67`, `-89`; earlier `lfb3-104`–`-113`, `-119`–`-128` |
| #170 | PARTIAL invalid project name and missing author (fb34ac2); detached, failed create/Check again and keyboard-only NOT_RUN. Git missing could not be staged without changing the environment. | `lfb3-140`, `-151` |
| #162 | PARTIAL settled copy label and plain refusals (fb34ac2); failed-read Refresh NOT_RUN. | `lfb3-49`, `-55`, `-76`, `-135` |
| #168 / #167 | PASS independent wheel/zoom and right-click overlay (fb34ac2). | `lfb3-129`–`-134` |
| Tickets default / saved choice | PASS default visible/closed, both account states (43241f4); immediate off PASS (fb34ac2), persistence NOT_RUN because launcher clears settings. | `l432-01`, `-84`; `lfb3-06`–`-08` |
| Tickets signed-out read-only | PASS observed list/detail/pinned history and comment gate (fb34ac2), distinct legacy attachment NOT_RUN. S3 draft and re-enable PASS (43241f4). | `lfb3-145`, `-168`–`-174`; `l432-51`, `-53` |
| Assistant write refused | PASS signed-out composer gate, generic control refusal in both states and unchanged project manifests (fb34ac2). | `lfb3-146`, `-168` and prior report |

1. Delivery, undo and restore landed on first confirmation on untouched copies on `43241f4`. The earlier copied-index refusal did not recur.
2. Both one-click Quit checks settled; S3 retained the draft and re-enabled Submit without navigation. S5 recovered the journal without changing saved bytes.
3. At the final handoff the account chip initially showed signed in, then the app displayed the sign-in gate during File Open setup. No sign-out was sent. No further sign-in was authorized, and the app remains on Sample Plate at that gate.

Not run in a real window — covered by host tests (controller scope): F2, F3, F5 goal/restore, F6, F7, F8, F9, F10, F12, F13 signed-in variants, F14, F15, F16, F17, W1–W3 repeats, T14, #171, further S-series repetition.

Report: `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-intcad-client-work-items-actions-40dfc7017864-l99/20261213T164420Z-2972035/REPORT.md`.
