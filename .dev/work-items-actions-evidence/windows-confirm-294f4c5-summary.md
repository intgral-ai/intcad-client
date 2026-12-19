# Windows confirmation — 294f4c5b

| Item | Result |
|---|---|
| 1 Smoke | PASS — delivery, undo and one-file restore named `Box.sc` and reloaded the recorded model in an LF-safe copy. `w294-14-delivered-settled.png`, `w294-20-undo-result.png`, `w294-25-restore-result.png` |
| 2 W14 | PASS — “Goal closure recorded locally”; closure retained after Refresh, commit `5bf16898`. `w294-32-goal-ack.png`, `w294-33-goal-refresh.png` |
| 3 Stuck-project recovery | FAIL — kill hit live journal (~280 ms after detection); reopening silently settled it with the original ref `56dab58` and SHA `8195A896…`. No interruption notice or recovery button. Follow-up delivery worked in the same repository on `w294-followup` (`17487283`). `w294-47-interrupted-project.png`, `w294-48-recovery-step.png`, `w294-85-followup-final.png` |
| 4 Save-first | PASS — saved and recorded Height 48, then delivered with `Box.sc` kept byte-identical (`00059988`). A transient review timeout cleared on retry. `w294-54-recorded-save.png`, `w294-59-savefirst-choices.png`, `w294-64-savefirst-result.png`, `w294-94-savefirst-kept-dimensions.png` |
| 5 #170 | PASS — detached setup gave one next step and dismissal; blocked Start version history showed Check again and recovered the preview after release. `w294-67-unusual-open.png`, `w294-71-create-failed.png`, `w294-72-check-again.png`, `w294-92-detached-next-step.png` |
| 6 W13 CLI | NOT_RUN — not in the installed package — covered by host tests. |
| 7 Tickets | Rail visibility PASS. Fresh-profile no-auto-open NOT_RUN: the reused signed-in profile had the panel open at handoff. `w294-02-entry.png` |

Left signed in as A on `w294-savefirst\Box`, with no unsaved edits (`w294-95-final-signed-in.png`).

[Full report](/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261213T225611Z-1747967/REPORT.md)
