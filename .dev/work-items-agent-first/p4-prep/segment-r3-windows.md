# Plan 4 R3 — Windows, segment R3: #145 case 11 (undo + restore one file) and #172 — short

One short segment; do only it and return. Read only the sections "How you drive it — the only allowed interface",
"Input rules learned earlier" and "Sign-in (owner-only)" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`, and your platform's
`r2-a01.md` in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/windows/`
(project path, refs, hashes).

## Target
Installed rehearsal package Intcad 0.1.4 (`develop` `9d647860`): Windows MSI, `C:\Program Files\Intcad\intcad.exe` sha256 `c4b790c0f96f06203b280e664be2869ef175f8c43b6adff1e3ea5d1839cdfb44`, started by the harness scheduled task `IntcadE2E`. VM `intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng`.
`R=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --platform windows --task p4-win-eng)`,
`E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`. Never `run`, `accept`, `build`, `clean`, `stop`. Windows input: the harness `type` cannot produce `:` (it types `;`) and shifted symbols are unreliable (letter case works). For any text with such characters use the paste helper: `"${R[@]}" ssh 'Set-Content -NoNewline -Path C:\intcad-e2e\clip.txt -Value "<text>"; Start-ScheduledTask -TaskName IntcadClip; Start-Sleep 3'`, then **click the target field** and `"${R[@]}" key ctrl-v`; afterwards `ssh 'Remove-Item -Force C:\intcad-e2e\clip.txt; Start-ScheduledTask -TaskName IntcadClip'` clears it. Scroll the Assistant page by dragging its scrollbar or clicking text and pressing End/Home. The Assistant's bottom bar can cover buttons near it — use Tab/Space there. Click the 3D view before keyboard shortcuts meant for the design.
Signed in (chip only). Continue on the R2 project `C:\Users\intcad\R2-Windows-Block`. You are the person; ask the Assistant only questions —
undo and restore are your own clicks in the panel.

## 1. #145 case 11 — undo the delivery, then restore one file
From the delivered goal, undo the delivery the panel offers: it must say plainly what will change and name the design.
Then restore one file from an earlier version through the panel ("Do it myself" → restore). For each: the result notice
names the design; the open model matches the bytes on disk afterwards (SHA-256 over ssh, main ref before/after); nothing
else in the project changed (file list + hashes before/after).

## 2. #172 — reopen during a recording
Close the design's tab, reopen it with File › Open; when the app offers to restore, confirm: the design reloads by itself
with the on-disk dimensions (compare with Inspect). While a recording is in progress (right after a delivery/undo you
trigger), a Save is refused in plain words and nothing is lost. If no recording window can be reached by normal clicks,
mark that sub-check `NOT_RUN` with the reason — do not force timings.

Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/windows/r3-case11-172.md`
(PASS / FAIL / BLOCKED / NOT_RUN with facts and screenshot names). Leave the app signed in, nothing unsaved. Return under
12 lines.
