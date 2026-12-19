# Windows real-window retest — 43241f4d

| Merge condition | Result, observed build, evidence |
|---|---|
| W12 Quit | PASS 43241f4. Restore and goal closure each committed before one-click Quit completed (~52 s and ~54–55 s); changes survived relaunch. `w432-104`–`107`, `w432-121`, `w432-130` |
| Case 8 | Historical PASS 11d9d68, carried through fb34ac2. Fresh closure on 43241f4 recorded; uncertain acknowledgment is known W14-2. `w11d-43`–`63`, `w432-54`, `w432-130` |
| Case 10 | PASS 43241f4 first copied delivery and plain dirty refusal with edits preserved. Save-first NOT_RUN; active fixture had already been delivered/undone. `w432-69`, `w432-220`, `w432-222` |
| Case 11 | PASS 43241f4 first copied undo with LF-verified seed and path-only restore. Earlier undo refusal correctly detected checkout-induced CRLF. `w432-165`, `w432-214` |
| Delivery / undo / restore result shown | PASS 43241f4. `w432-69`, `w432-80`, `w432-216` |
| Stuck-project recovery | NOT_RUN on fb34ac2/43241f4; no qualified interrupted fixture. Historical 298e46a `11-298-open-box`, `13-298-discarded` |
| #172 | Partial 43241f4: confirmed post-journal switch input, but window stayed in A with wait reason; save refused and A reloaded to correct 20×30×45. Active B before completion unproven. `w432-192`–`200`, `w432-208`–`214` |
| #170 | FAIL 43241f4: `invalid` was accepted as email and persisted in initial commit/config. Missing identity and occupied destination had plain messages and dismissal. Detached and failed version-history Create→Check again not reached; Git installed on VM. Invalid project name passed on historical 11d9d68. `w432-173`–`177`, `w432-230`; `w11d-158`–`162` |
| #162 | Plain read failure and Refresh PASS on 43241f4; copy banner still uses “Editing branch” plus branch name, and an incorrect saved-changes heading appeared during read failure. `w432-218`, `w432-220`, `w432-225`, `w432-227` |
| Wheel / right click | PASS 11d9d68 carried through fb34ac2. `w11d-149`–`153` |
| Tickets default / saved choice | PASS 11d9d68; visible on fb34ac2. `w11d-165`–`174`, `wfb3-02`–`03` |
| Tickets signed-out read-only | PASS observed Work Items scope fb34ac2, only editor lock differed. Legacy and attachments NOT_RUN, no confirmed fixture. `wfb3-165`–`175` |
| Assistant write refused | Control substitute PASS signed in/out 43241f4; chat NOT_RUN, no agent. `w432-84`, `w432-s4-*-before.tsv` / `*-after.tsv` |
| F2, F3, F5 sign-out races, F7–F10, F12, F13 signed-in variants, F14–F17, W2/W3, two-quick-saves F6, T14, #171 LFS, further S-series repetitions | Not run in a real window — covered by host tests |

Left signed in as A on `C:\Users\intcad\wi99\w432-undolf\Box`, with the test edit unsaved.

Report: `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261213T164316Z-2970142/REPORT.md`
