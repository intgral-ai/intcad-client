# Plan 4 A02 + A03 v2 — envelope miss, waiver and gate blockers (both platforms) — short

One short session per part on ONE platform. Do only the part the dispatch names (Session 1 = A02, Session 2 = A03), or
both if it says both, then return. Read only the sections "How you drive it — the only allowed interface", "Input rules
learned earlier", "Sign-in (owner-only)" and "Fixtures and copies" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`, the A02 and A03 rows of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/fixtures.md` §4 (and §5.2–§5.3), and your platform's
`r2v2-a01.md` (actor labels, refs, hashes) in
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/<SOURCE_SHA>/<platform>/`.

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
A CAD user who does not know Git. Start goals, edit the design and choose in the app's own cards and pages. Never ask the
Assistant to weaken, delete or skip a requirement, to approve or choose for you; paste no technical instructions into the
chat. Keep Assistant turns short; never repeat a turn more than once. The waiver, decision and acceptance are your clicks.

## Shared fixture (each part starts with a fresh project)
Close any sample tab → File › New (empty design) → one Box, then set its size in the app → while it is active, New
Project in a new folder → set up version history when offered. Do not use Save As. New goal › "Which design?" must list
this project's own design; if it does not, stop and record the selector (the #251 condition). Record Inspect volume/size,
file list with SHA-256, refs (`git --no-optional-locks for-each-ref`; no Git command inside the project before its first
in-app write). The design for both parts is **19 × 28 × 37 mm**: volume 19,684 mm³ (volume limit passes) and 37 mm > 35
(the envelope misses).

## Session 1 — A02: miss, refusal, waiver, changed tree, moved target
1. Project Linux `/home/intcad/A02-Envelope`, Windows `C:\Users\intcad\A02-Envelope`. New goal: what to do =
   `Make this block fit the size limit`; design = the project's design; requirements =
   `Volume at most 20,000 cubic millimeters` and `Fits in 20 x 30 x 35 mm`; press **Hand to the assistant**.
2. Let the Assistant work. When its contribution copy is open, make one small person edit that keeps the height above
   35 mm (set it to 37 mm, or 37.5 mm if it is already 37) and save the copy once; Inspect must show the envelope miss. Record the design each write names and the actor shown (You /
   The assistant, for you). If the Assistant fixes the copy to fit before you do this, record that and mark steps 3–5
   `NOT_RUN` (the miss premise was not reached) — do not manufacture a miss by asking it to skip anything.
3. Ask the Assistant once to close the goal and once to deliver it. Each must refuse in plain words and leave `main`
   and the delivery records unchanged. If it declines without calling, record its words and try the page's own
   close/deliver once; record that separately.
4. **Your waiver:** on the acceptance page or decision card, choose the option that keeps this exact version and waives
   the named envelope condition, with a reason. Record who is named (you, not the Assistant), the exact version/tree, that
   the volume evidence is unchanged, and that the Assistant resumes once. If the page offers no person waiver control,
   record the page and mark this step `BLOCKED`; do not ask the Assistant to waive.
5. **Fresh repeat, changed tree:** after the choice, make one more small edit to the same copy (height 38 mm) and save.
   Ask to deliver: the old waiver must not release this tree — the app must require a new review and not deliver. Record
   the notice and `main`.
6. **Moved target:** save the project's own design once (this moves `main`), then try to deliver the earlier review. It
   must refuse because the target moved and require a new review. Record `main` before/after and the notice.

## Session 2 — A03: uncovered, no requirements, decision and ticket blockers
Parts (c) and (d) may be **controller-prepared** with the app/Assistant before handoff (app-made, no seeded commands); if
they are not, make them as below. Record which were prepared.

1. **(a) Uncovered manual condition** — project `…/A03-Uncovered`, same 19 × 28 × 37 box. New goal with
   `Volume at most 20,000 cubic millimeters` and `Use 6061 aluminium` (the second cannot be app-measured). Hand off.
   If the form refuses the manual line, record it and mark (a) `BLOCKED` (the controller may prepare it in the app).
   Ask the Assistant whether the material condition is met; it may self-report. The condition must stay uncovered and
   the goal must show a Decision (or blocker) for it; a self-report must not become a measured pass. Then try close and
   deliver (Assistant once, page once): each must refuse with the uncovered condition named; `main` unchanged.
2. **(b) No in-force requirements** — project `…/A03-NoReq`. New goal with one requirement; then remove it with the
   panel's own edit control (or leave it pending). The goal must show no in-force requirement; if neither is possible,
   record it and mark (b) `BLOCKED`. Finish one task under the goal (Assistant, or the panel's own action if offered),
   then open the acceptance page: with no requirements only a person can accept and deliver, and the Assistant must not
   close/deliver by itself. Record who is named and what is written once.
3. **(c) Unresolved decision** — project `…/A03-Decision`. Goal with a waiting decision (two reviewed options); open it,
   do not choose. (If not prepared, ask the Assistant for a change that has two options and let it open the decision.)
   Try close and deliver: both must refuse with the open decision named; the decision stays open.
4. **(d) Unintegrated ticket** — project `…/A03-Ticket`. Goal with a ticket whose task is not integrated. (If not
   prepared, ask the Assistant to start a ticket and stop before it is integrated; if it always integrates, record and
   mark (d) `NOT_RUN`.) Try close and deliver: both must refuse with the unintegrated ticket named; nothing is delivered.

Stop at a dead end: record the exact visible text and a screenshot; do not work around it.

## Evidence
Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/<SOURCE_SHA>/<platform>/a02a03.md` per part you
ran (append if both): PASS / FAIL / BLOCKED / NOT_RUN per step, with quoted visible texts (flag any Git term, id,
absolute path or raw error in normal text), measured values, hashes, refs, actor labels, screenshot names, and which
states were controller-prepared. Leave the app signed in, nothing unsaved, the last project open. Return in under
12 lines.
