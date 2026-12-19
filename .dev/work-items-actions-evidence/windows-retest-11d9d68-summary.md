# Windows engineering retest — 11d9d68

| Check | Result |
|---|---|
| Deployment / start signed in | PASS |
| Tickets saved open choice | PASS |
| #181/#164 saved sign-in restore | PASS — automatically signed in after real Quit and Start menu relaunch |
| Case 8 cold G02 canary | PASS for goal check/no closure; FAIL for technical identifiers shown outside collapsed details |
| Case 8 G01 measurement | PASS — 24000/30000; prior closure correctly prevents another confirmation |
| Case 8 fresh equivalent closure (G03) | PASS — exact check and closure events matched Git |
| Case 8 G02 after Refresh | PASS — measured miss and closure disabled |
| Case 8 G02 after reopening | PASS — measured miss and closure disabled |
| Windows Inspect >128 KiB | PASS — both exact blobs read; no record or recovery |
| #169 immediate Height 55 | PASS at harness cadence; sub-frame timing not established |
| #169 settled Height 56 | PASS |
| Case 10 fresh checked-out delivery | PASS — reloaded and acknowledged; exact tree plus receipt |
| R18 delivery notice after reload | PASS for post-reload notice, actor/time, collapsed details; notice names T01 but does not name Box.sc |
| Case 11 undo preview | PASS — pinned receipt and both parent versions shown |
| Case 11 undo confirmation | PASS — recorded result matched Git and reloaded |
| Case 11 one-file restore | PASS — only Box.sc changed; reloaded, acknowledged and reopened |
| R18 result notice project switch and Dismiss | PASS for restore notice in A → B → A and Dismiss; same-project sibling-tab variant pending |
| R18 Save during recording | PASS for Ctrl+S refusal; FAIL for Ctrl+Shift+S opening Save As before the window settled |
| Case 10 comment | PASS — one local comment event, no target or design change |
| Case 10 pinned history and delivered snapshot | PASS — fresh receipt and exact delivered geometry shown read-only |
| #172/R19 A → B while recording | FAIL — confirmed restore did not land and no result/refusal on A; installed-version reload not exercised |
| #168 wheel over Tickets / viewport | PASS |
| #167 right click near Tickets edge | PASS |
| Tab/Enter Review delivery | PASS |
| #170 native invalid project name | PASS for plain refusal and collapsed details; keyboard-only activation not established |
| Tickets fresh default / missing settings / saved off (S1/F1) | PASS; signed-out pass pending owner |
| F6 single Save → immediate Quit | PASS for saved history/reopen; FAIL for first Quit not closing automatically |
| F6 two quick distinct saves → Quit | NOT_RUN — second edit was not admitted while recording; two sequential saves recorded |
| Collapsed details / clipboard | PASS on recorded-save result; other panels still expose raw data inline |
| W1 Save during external unfinished merge / read Refresh | PASS for save without recording and reason; Record now present disabled after Refresh |
| R17b unchanged task after undo | PASS on original target ref; renamed-target variant returned generic freeze error |
| R17b goal closure with saved unrecorded changes | PASS — specific saved-changes refusal with Record now |
| Case 10 Save-first, dirty publication-first, complete Save As, moved target/stale confirmation, same-project switch during delivery | NOT_RUN — only clean-tab publication-first shortcut observation and the cross-project restore were exercised |
| Fresh interrupted delivery/discard/recovery, F8, F9 kept-aside variants, F10, F12 | NOT_RUN — no known-good interrupted/kept-aside fixture in this run; no simulated recovery substituted |
| #172 late Save guard, Files-panel return, second Keep, sibling, removed design, failed reload, overlapping opens, safe separate copy | NOT_RUN — primary signed-in A/B restore did not land; these independent follow-ups were not executed |
| #162 editing copy / keyboard retry | NOT_RUN — exact comparison and retry sequence not executed |
| #170 other native cases, #163, F13 signed-in variants, F14 | NOT_RUN — invalid-name EN was exercised; no Git-less environment, and remaining project/history variants not executed |
| S2–S7, F2–F5, F13 sign-out | BLOCKED — account transitions require owner; no sign-out was performed |
| W2, W3 full two-project case, F7 | NOT_RUN — no unverifiable recording induced; visible busy refusal observed but not all control/scope variants |
| F11, F15–F17 | NOT_RUN — dedicated path/comparison/form/legacy timing fixtures not exercised |
| T14, #171 LFS | NOT_RUN — producer/LFS fixture not exercised |

## Findings

1. #172/R19: the approved restore showed “Recording the confirmed change...” in A, then disappeared after switching to B. No outcome on return to A, no ref or file change, no journal. The earlier stale-model symptom after a landed write remains unverified on this path.
2. In the foreground, delivery, undo and one-file restore wrote the expected versions and displayed durable acknowledgments. Ctrl+Shift+S still opened Save As over the recording view; it was cancelled without writing.
3. Windows restored the saved sign-in after a real relaunch. Cold G02 returned “Measured miss” between +13 s and +19 s with no write, though the review exposed refs and revisions outside collapsed details.

[Run report](/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261213T110536Z-3847640/REPORT.md)
