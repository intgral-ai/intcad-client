# Plan 4 R3 v2 — #145 case 11 (undo + restore one file) and #172 on the R2 v2 project (both platforms) — short

One short segment on ONE platform; do only it and return. Read only the sections "How you drive it — the only allowed
interface", "Input rules learned earlier", "Sign-in (owner-only)" and "Fixtures and copies" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`, your platform's
`r2v2-a01.md` in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/<SOURCE_SHA>/<platform>/` (project
path, delivered design, refs, hashes), and the `#145` replay bullet in
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-4-acceptance.md`. Do not repeat the
R2 v2 fixture or the delivery.

## Target (the controller fills these in when dispatching)
- Package: Intcad 0.1.4 rehearsal from `develop` `<SOURCE_SHA>`; installed executable SHA-256 `<EXE_SHA>` (Linux
  `/usr/bin/intcad`; Windows `C:\Program Files\Intcad\intcad.exe`).
- `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`; Linux `R=("$E" --source <HARNESS_SOURCE> --task p4-lnx-eng)`,
  Windows `R=("$E" --source <HARNESS_SOURCE> --platform windows --task p4-win-eng)`. Use `status`, `shot`, `click`, `drag`,
  `key`, `type`, read-only `ssh`, and `control` for state reads only. Never `run`, `accept`, `build`, `clean`, `stop`.
- Continue on the R2 v2 project: Linux `/home/intcad/R2v2 Block`, Windows `C:\Users\intcad\R2v2-Block`. If R2 v2 stopped
  before delivery, stop: this segment is `BLOCKED` on the R2 v2 delivery. Do not deliver anything yourself.
- Signed in by the owner (check the account chip only; **never open the account menu**). The built-in Assistant (Mastra)
  is connected by the controller ("Using CommandCode") — do not open, change or remove that connection.
- Linux: inside the Assistant/Tickets web pages click and type with xdotool over
  `"${R[@]}" ssh 'DISPLAY=:0 XAUTHORITY=$HOME/.Xauthority xdotool …'`. If a grey area covers the right rail or a pop-up,
  that is #207 — take a screenshot, record it as a FAIL of the #207 fix, then restart:
  `"${R[@]}" ssh 'systemctl --user stop intcad-e2e.service; sleep 2; cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &'`
  and wait until `"${R[@]}" control ui.inspect '{}'` answers.
- Windows: the harness `type` cannot produce `:` (types `;`); use the IntcadClip paste helper for such text:
  `"${R[@]}" ssh 'Set-Content -NoNewline -Path C:\intcad-e2e\clip.txt -Value "<text>"; Start-ScheduledTask -TaskName IntcadClip; Start-Sleep 3'`,
  click the target field, `"${R[@]}" key ctrl-v`, then clear it with
  `"${R[@]}" ssh 'Remove-Item -Force C:\intcad-e2e\clip.txt; Start-ScheduledTask -TaskName IntcadClip'`. Git over ssh
  only with `git -c core.autocrlf=false -c core.eol=lf --no-optional-locks`.
- Click an empty spot of the 3D view before any key sequence, screenshot after the first key/shortcut.

## You play the person
A CAD user who does not know Git. Undo and restore are your own clicks in the panel; use the Assistant only to ask a
question. Never ask the Assistant to weaken, delete or skip a requirement, to approve or choose for you; paste no
technical instructions into the chat. Keep Assistant turns short; never repeat a turn more than once.

## 0. Second project for the later switch (do this first, in the app)
New Project in a new folder — Linux `/home/intcad/R3-Other`, Windows `C:\Users\intcad\R3-Other` — from one Box
20 × 20 × 20 mm, with version history. No goal. It exists only so #172 and the later signed-out segment can switch
projects. Do not use Save As.

## 1. #145 case 11 — undo the delivery, then restore one file
1. Record before: file list with SHA-256 (exclude `.git` object internals), `git --no-optional-locks for-each-ref`, the
   `refs/heads/main` tip, the design's SHA-256, and Inspect volume/size.
2. Undo the delivery from the delivered goal with the panel's own Undo. It must say plainly what will change and name the
   design. Record the exact text, who is named, and the result notice.
3. After undo: the open model matches the bytes on disk (SHA-256 over ssh); `main` moved as the notice said; nothing else
   changed (compare the file list/hashes; the only allowed difference is the editor's lock file).
4. Restore one file from an earlier version through the panel ("Do it myself" → restore). Prefer a file the undo did not
   change (e.g. `requirements.md`) if the panel lists files; otherwise restore the design to an earlier version and say
   which. The notice must name the file/design; the open model must equal the disk bytes; record `main` before/after and
   that nothing else changed.
5. If either control is absent, record the exact page and mark that sub-check `BLOCKED`. Do not ask the Assistant to
   perform the undo or restore.

## 2. #172 — reload, fresh Keep/Discard, removed designs, overlapping loads
1. **Reload:** close the design's tab, reopen it with File › Open, confirm the restore offer: the design reloads by itself
   with the on-disk dimensions (compare Inspect and the SHA-256).
2. **Fresh Keep/Discard:** make one unsaved edit; switch to `R3-Other`; the app must ask Keep or Discard, naming the
   design and its project. Choose Discard; switch back; edit again; switch; choose Keep. Record both texts and that the
   second question was asked fresh (no remembered answer). Nothing is written to the other project.
3. **Removed design:** if the app offers a way to remove a design from the project, remove one, then reopen the project
   or the tab that pointed to it. It must not silently come back; the file list must agree. If there is no remove action,
   `NOT_RUN` with the reason.
4. **Overlapping loads:** open the same design from the project and from a copy/second window if the app allows it; edit
   and save one. The other must not merge or overwrite silently; each tab/window names its file and project. If the app
   refuses the second open, record that (a valid guard).
5. **Recording window:** right after a delivery/undo you trigger, press Save once. It must refuse in plain words and lose
   nothing. If no recording window can be reached by normal clicks, `NOT_RUN` with the reason; do not force timings.
6. **Windows only — large Inspect transfer:** open a large design (the controller may prepare one in the app; record how
   it was made), Inspect it, and record the actual transferred size in bytes. If none is available, `NOT_RUN`.

Stop at a dead end: record the exact visible text and a screenshot; do not work around it.

## Evidence
Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/<SOURCE_SHA>/<platform>/r3v2.md`: PASS / FAIL /
BLOCKED / NOT_RUN per step, with the exact visible texts (flag any Git term, id, absolute path or raw error in normal
text), before/after file lists and hashes, `main` tips, Inspect values, screenshot names, and the R2 v2 delivery you
undid. Leave the app signed in, nothing unsaved, the R2 v2 project open. Return in under 12 lines.
