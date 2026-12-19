# Plan 4 A06 v2 — save through the Assistant and the isolated record failure (both platforms) — short

One short segment on ONE platform; do only it and return. Read only the sections "How you drive it — the only allowed
interface", "Input rules learned earlier", "Sign-in (owner-only)" and "Fixtures and copies" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`, the A06 row of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/fixtures.md` §4 (and §5.4), §4–§5 of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/fault-5.md` (what to see and verify), and your platform's
`r2v2-a01.md` in `…/evidence/p4/<SOURCE_SHA>/<platform>/` (refs, hashes).

## Target (the controller fills these in when dispatching)
- Package: Intcad 0.1.4 rehearsal from `develop` `<SOURCE_SHA>`; installed executable SHA-256 `<EXE_SHA>` (Linux
  `/usr/bin/intcad`; Windows `C:\Program Files\Intcad\intcad.exe`).
- `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`; Linux `R=("$E" --source <HARNESS_SOURCE> --task p4-lnx-eng)`,
  Windows `R=("$E" --source <HARNESS_SOURCE> --platform windows --task p4-win-eng)`. Use `status`, `shot`, `click`, `drag`,
  `key`, `type`, read-only `ssh`, and `control` for state reads only. Never `run`, `accept`, `build`, `clean`, `stop`.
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
A CAD user who does not know Git. The normal Save is yours (toolbar or Ctrl+S, never Save As). Never ask the Assistant to
weaken, delete or skip a requirement, to approve or choose for you; paste no technical instructions into the chat. Keep
Assistant turns short; never repeat a turn more than once. Do not create or remove `.git/index.lock`, and do not run a
terminal; the controller arms and releases the fault.

## Fixtures (three fresh projects, all in the app with the project's own design)
Close any sample tab → File › New (empty design) → one Box **20 × 30 × 40 mm** → while it is active, New Project in a
new folder → set up version history when offered. No Save As. Record Inspect volume/size, file list with SHA-256 and
refs for each.
- **A06a** (Assistant save): Linux `/home/intcad/A06-AssistantSave`, Windows `C:\Users\intcad\A06-AssistantSave`; clean.
- **A06b** (record failure): `…/A06-RecordFault`, clean when the controller arms it. The controller arms the marker
  `.git/index.lock` and exactly one hidden release watcher **before handoff**, per `fault-5.md` §2–§3, and gives you the
  marker text, the watcher log path and the design hash. Do not touch either.
- **A06d** (uncertain worker): `…/A06-Worker`; the controller force-closes the app at the recording journal.

## 1. A06a — save through the Assistant
1. Open A06a; record the design SHA-256, `refs/heads/main`, and the panel's version list.
2. New goal with `Volume at most 20,000 cubic millimeters` and this design; press **Hand to the assistant**, so the
   Assistant has the project actions. Make one small person edit to the design, then ask the Assistant once to save it.
3. Check: the file on disk contains the edit; an immediate record appears naming the Assistant (the "for you" wording),
   not you; the panel readback shows that one version; no second version. Record the exact texts and hashes. If the
   Assistant has no save action or card, record it and mark this step `BLOCKED`.

## 2. A06b — one isolated record failure, recovered in the window
1. With the controller, confirm before Save: the marker file exists with its text, the watcher log path, the design
   SHA-256, `main`, `git status --porcelain`, and that the panel shows no warning. Open the armed project.
2. Make one small person edit and press **Save** once. Expect exactly one user-visible recording failure: quote it, note
   whether it gives both facts (the file is saved; the version is not recorded yet) or the app's "another program is
   using this project" variant, and that Retry is offered. Confirm the file is still on disk with its new hash, no new
   commit, and `git status --porcelain` shows only the saved design.
3. Wait until the controller or the watcher log confirms release; then press **Retry** once. Expect exactly one new
   version naming you, design bytes unchanged, the panel shows it once, `git status` clean, and no second commit from
   the same save. Record the marker state, the watcher log line, refs and hashes.
4. If the panel warns before Save, or Retry cannot recover in-window, mark this step `BLOCKED` for the owner; do not
   coach and do not invent a second fault.

## 3. A06c — disk failure
`NOT_RUN` in a real window (controller ruling 8: covered by host tests). Record the reason only.

## 4. A06d — uncertain worker outcome (controller-run)
The controller force-closes the app right after the recording journal appears. When the app is gone, reopen it and
check: the design file is present; no version claims to be recorded; the app offers recovery or technical details; no
false "nothing changed" or "recorded". Record what you see. If the controller could not watch live, `NOT_RUN`.

Stop at a dead end: record the exact visible text and a screenshot; do not work around it.

## Evidence
Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/<SOURCE_SHA>/<platform>/a06.md`: PASS / FAIL /
BLOCKED / NOT_RUN per sub-case, with quoted visible texts (flag any Git term, id, absolute path or raw error in normal
text), marker text, watcher log, hashes, refs, actor names, screenshot names, and the controller's arming/force-close
times. Leave the app signed in, nothing unsaved, the last project open. Return in under 12 lines.
