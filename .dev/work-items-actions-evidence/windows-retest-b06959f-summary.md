# Windows Work Items engineering retest — b06959f

| Case | Result |
|---|---|
| MSI, installed exe, About and signed-in state | PASS |
| 8: G02 first review, Refresh and reopen | PASS; strict fresh-process timing NOT_RUN |
| 8: G01 measurement and fresh equivalent G03 closure | PASS; existing G01 was already closed |
| Windows Inspect, 309,669-byte saved design | PASS |
| #169 immediate and settled | PASS for captured harness timings |
| 10 initial freeze / valid delivery | Initial freeze refused; after restoring the missing definition via incoming choice, delivery, reload and history receipt verified |
| 11 undo and one-file restore | FAIL on immediate Recorded confirmation; Git and reopened history verified undo, restore was enabled and changed only `Box.sc` |
| 10 comment / pinned history / read-only snapshot / reopen | PASS |
| 10 save races / stale confirmation; discard and recovery | Publication-first shortcut attempts on clean tab only; dirty/save-first/stale and fresh recovery NOT_RUN |
| #172 A/B | FAIL — stale A design, independent B unchanged |
| #172 follow-ups | NOT_RUN |
| Tab/Enter / collapsed details / #167 / #168 | Tab/Enter and default collapse PASS, clipboard copy NOT_RUN; wheel/right-click BLOCKED by the allowed harness interface |

## Three findings

1. No project-history timeout on G02 in any of three attempts. G03 recorded a check and closure, and the Inspect read matched both exact blobs without writing.
2. After a prior undo deleted the definition from the checked-out target, a new contribution alone left the definition absent from the delivery candidate. Freeze said “Something went wrong and this was not completed. Nothing was changed.” Details: “the candidate does not contain the work item being reviewed.” A genuine source definition edit made the missing JSON selectable; the fresh delivery then published as `c60078bf` with exact reviewed bytes and receipt. Undo `90b23b6f` and restore `fb1ce7d0` landed without an explicit **Recorded** result in the captures; history showed “Verified undo active”, and the enabled restore changed only `Box.sc`.
3. With a restore of A in progress, switched to B just before A's ref update. Back in A, Edit Box showed **20×30×45** while the installed file at `dec17b89` had **20×25×45**. B retained **20×30×50**, its tip and exact bytes. No stale overwrite was attempted.

Full evidence: `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261212T213421Z-993171/REPORT.md`.
