# Windows real-window retest — fb34ac24

1. Ctrl+S saved Box.sc during visible undo recording at 15:41 UTC. The undo eventually landed and reloaded, but the save warning and Retry persisted despite clean tracked state. Ctrl+Shift+S did not open a picker while busy; safe Save As worked after.
2. One-click Quit after a regular Save waited and reopened the saved version. Quit during visible restore recording closed the window by +5 seconds and the confirmed restore did not land; no journal entry was observed before that Quit.
3. A pre-journal switch cancelled cleanly with an A-only notice. A journal-triggered switch took place after write start; only Box.sc changed and A reloaded on return, while B stayed unchanged. The exact visible switch relative to ref update could not be established.

| Case | Result |
|---|---|
| Windows `w99` identity, clean `fb34ac24` | PASS — About and installed hash match |
| #181/#164 | FAIL after MSI reinstall (controller evidence); PASS on ordinary real-window relaunch |
| Tickets blankness | White behind native popovers; usable signed in and signed out when closed |
| Case 10 fresh delivery and design name | PASS — named Box.sc, verified receipt, two parents and exact files |
| Case 11 undo and one-file restore | PASS for write, reload and durable result |
| R18 Ctrl+S / Ctrl+Shift+S / after-write Save As | FAIL / PASS / PASS |
| R19 pre-journal / Tickets; post-journal / Files | PASS / PASS for final state and reload; switch-before-ref timing unverified |
| F6 single Save → Quit; visible restore → Quit | PASS / FAIL; two rapid saves and post-journal Quit NOT_RUN |
| S2 Work Items / S3 | PASS — list/detail/history/snapshot and keyboard gating; only `.~Box.sc.lock` differed across 328 files. Same-panel draft re-enabled on A |
| S4 | Chat NOT_RUN (no agent); control substitute BLOCKED (`no control token` in both states) |
| S6 / F4 | PASS — signed-out New Project, ordinary Save and read-only Inspect |
| F5 restore | No partial change; opening account menu stopped the review before sign-out settled |
| Case 8, large Inspect, #169, #167/#168, Tab/Enter, W1, R17b | Prior 11d9d68 evidence carried forward per dispatch; no fresh run |
| Old inline evidence labels | Deferred (Plan 3) |
| Other case 10 variants, #172 follow-ups, #162/#170/#163, W2/W3/F7, F8–F17, T14/#171 | NOT_RUN; fixtures/timing and exact paths in report |
| S1/F1, S2 legacy/attachments, S5, S7/F13, F2/F3, F5 undo/goal | NOT_RUN — fixtures or separate account transition required |

Report: `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261213T134312Z-737785/REPORT.md`
