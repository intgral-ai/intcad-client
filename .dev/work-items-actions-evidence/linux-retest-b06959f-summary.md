# Linux Work Items engineering retest — b06959f

Ubuntu 24.04/X11, VM task `l99`, signed in. Deployed binary hash matched the clean `b06959f08c5d40ff8fb38f1500fae789ac99c330` build log; About displayed `commit unknown`.

| Case | Result |
|---|---|
| Deployment, sign-in, default-off Tickets | **PASS** — hash verified; About did not embed a commit; Tickets enabled in Preferences. |
| 8: G01 check, fresh equivalent closure, G02 repeats | **PASS** on the clean checkout; **FAIL** for the generic dirty-checkout refusal. |
| Large Inspect | **PASS** — 227772-byte saved design; both blobs matched; no write. |
| #169 immediate / settled | **PASS / PASS** — Heights 55 and 56 retained; no disk or ref change. |
| 10: checked-out delivery, receipt, comment, snapshot, reopen | **PASS** for publication, bytes, model and follow-ups; **FAIL** for missing immediate acknowledgement. |
| 10: Save As | **PASS** for standalone safe copy with unrelated dirty tabs. |
| 10: Save-first, publication-first, Save As during publishing, busy-page change and stale confirmation | **NOT_RUN** — no verified same-project overlap or stale confirmation. |
| 11: preview, undo, one-file restore | **PASS** for preview, bytes, history, enabled restore and model; **FAIL** for missing immediate undo/restore acknowledgement. |
| Disposable interrupted delivery: discard/recovery | **NOT_RUN** — no fresh interrupted delivery fixture or captured unfinished install. |
| #172: switch A/B, Keep twice, sibling reload, removed design, failed reload, overlapping loads | **PASS** for settled A/B isolation and safe copy; **NOT_RUN** for verified in-flight switch and the other installation/recovery sequences. |
| #168 / #167 / Tab–Enter / collapsed copyable details | **PASS** via guest X11 input. |
| #162 / failed read retry | **PASS** for the settled Refresh/close label; **NOT_RUN** for failed check and keyboard retry in comparison, read retry without recovery and ZH paths. |
| #170 native setup | **NOT_RUN** — no native project-setup refusal induced. |

1. Confirmed delivery, undo and one-file restore installed the intended versions and reloaded the design; the captured immediate UI returned to the list with “Open done” instead of acknowledging the write. The undo was independently verified and did not disable restore.
2. Goal comparisons returned without the prior history timeout. The dirty-checkout closure correctly refused, but “This project cannot be used for Work Items” concealed the remedy (record or recover the saved changes). A fresh clean review closed successfully.
3. #169 preserved Height 55 (OK and Review clicks within 207 ms) and settled Height 56 with the expected refusal and unchanged disk bytes and target.

Full report: `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-intcad-client-work-items-actions-40dfc7017864-l99/20261212T214221Z-1107606/REPORT.md`
