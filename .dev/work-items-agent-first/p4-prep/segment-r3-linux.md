# Plan 4 R3 — Linux, segment R3: #145 case 11 (undo + restore one file) and #172 — short

One short segment; do only it and return. Read only the sections "How you drive it — the only allowed interface",
"Input rules learned earlier" and "Sign-in (owner-only)" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`, and your platform's
`r2-a01.md` in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/linux/`
(project path, refs, hashes).

## Target
Installed rehearsal package Intcad 0.1.4 (`develop` `9d647860`): Linux `.deb`, `/usr/bin/intcad` sha256 `ea2ec8946ef8935d66b6c1f4c84fe77b2fd7d7c9ea50d8645a905e6085a6536f`, started by `~/intcad-e2e/run/run-app.sh` (keeps settings). VM `intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng`.
`R=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --task p4-lnx-eng)`,
`E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`. Never `run`, `accept`, `build`, `clean`, `stop`. Linux input: the harness `click` does not reliably reach the Assistant/Tickets web pages — use xdotool over `"${R[@]}" ssh 'DISPLAY=:0 XAUTHORITY=$HOME/.Xauthority xdotool …'` (`mousemove X Y` + `click 1`; wheel `click 5`/`click 4`; `type --delay 30 "…"`; `key …`). Click the 3D view before keyboard shortcuts meant for the design.
Signed in (chip only). Continue on the R2 project `/home/intcad/R2 Linux Block`. You are the person; ask the Assistant only questions —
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

Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/linux/r3-case11-172.md`
(PASS / FAIL / BLOCKED / NOT_RUN with facts and screenshot names). Leave the app signed in, nothing unsaved. Return under
12 lines.
