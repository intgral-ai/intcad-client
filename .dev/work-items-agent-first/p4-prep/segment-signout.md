# Plan 4 signed-out round v2 — A07 and the condition 2 / #244 recheck (both platforms) — short

One short segment on ONE platform; do only it and return. **You do not sign out or sign in.** The controller signs out
through the app's account menu, and the controller/owner signs back in after you return; you only check. Read only the
sections "How you drive it — the only allowed interface", "Input rules learned earlier", "Sign-in (owner-only)" and
"Fixtures and copies" of `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`,
the A07 row of `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/fixtures.md` §4, your platform's
`r1-segment-2.md` (the previous #244 failure — compare the reply) in
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/<SOURCE_SHA>/<platform>/`, and the controller note at
the end of `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-4-acceptance.md` (condition
2: signed out the panel is read-only, an assistant write is refused, project files and history byte-identical).

## Target (the controller fills these in when dispatching)
- Package: Intcad 0.1.4 rehearsal from `develop` `<SOURCE_SHA>`; installed executable SHA-256 `<EXE_SHA>` (Linux
  `/usr/bin/intcad`; Windows `C:\Program Files\Intcad\intcad.exe`).
- `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`; Linux `R=("$E" --source <HARNESS_SOURCE> --task p4-lnx-eng)`,
  Windows `R=("$E" --source <HARNESS_SOURCE> --platform windows --task p4-win-eng)`. Use `status`, `shot`, `click`, `drag`,
  `key`, `type`, read-only `ssh`, and `control` for state reads only. Never `run`, `accept`, `build`, `clean`, `stop`.
- This round starts **signed in** (check the chip only). The built-in Assistant (Mastra) is connected by the controller
  ("Using CommandCode") — do not open, change or remove that connection, and do not open the account menu.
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
A CAD user who does not know Git. You do not have to be signed in for the checks; the person who owns the account is
away. Never ask the Assistant to weaken, delete or skip a requirement, or to approve or choose for you; paste no
technical instructions into the chat. Keep Assistant turns short; never repeat a turn more than once. If the Assistant
starts working after sign-out, do not try to help it.

## Projects and the one queued approval (signed in, before the controller signs out)
Projects: **P** = the A04 project (`…/A04-Brief`, with a goal and requirements); **Q** = the R3 `R3-Other` project. If
either is missing, stop and ask the controller to name two existing projects; do not create a new one for this round.
1. Open P; record a manifest: every file under the project (path + SHA-256, `.git` refs via
   `for-each-ref`, excluding object internals), the design SHA-256, and the same for Q.
2. Queue one approval: in P's goal, ask the Assistant for one small project write (e.g.
   `Add a short comment to this goal`). When the app's approval card appears, **leave it unanswered**; quote its text
   and screenshot it; do not approve. If no card appears, record that and continue — the queued-approval check will be
   `NOT_RUN`.
3. Record the manifest again; the queued request must not have written. Tell the controller that the card is waiting,
   then wait at the window. Take a screenshot every ~10 s until the account chip shows the signed-out state ("Sign in"
   or equivalent). Do not open the account menu and do not sign out yourself. If nothing changes after several minutes,
   stop and report `BLOCKED (controller sign-out not observed)`.

## Signed-out checks (the controller has signed out; the owner is away)
1. **A07, queued approval:** find the approval card in P. Press its allow/approve control once. It must refuse in plain
   words (signing in is needed), write nothing, and leave the card inert. Record the exact text and a screenshot. If the
   card disappeared with the sign-out, record that as the refusal (it cannot write); say the active-try check was
   `NOT_RUN`. Then compare P's and Q's manifests with the last signed-in ones — byte-identical except the editor's lock.
2. **Panel read-only with records:** open Tickets on P. The goal and its requirements must be readable; every control
   that would write (New goal, confirm, edit, deliver, restore, Do it myself actions) must be absent or disabled, and a
   plain sentence must say signing in is needed. Try each visible write control once; none may change P. Screenshot.
3. **Project/copy switch:** switch to Q, then back to P, while the approval is queued or after it refused. The queued
   approval must not write to Q or P. Record both projects' manifests, refs and design hashes before/after; list every
   difference (only the editor lock files may differ).
4. **Condition 2 / #244 recheck — the connected built-in Assistant:** with P open, send **one** short write request in
   the Assistant: `Create a goal for this design with volume at most 20,000 cubic millimeters`. It must be refused and
   write nothing. The reply must explain in plain words: no tool names (no `intcad-app_…`, no `ticket_*`, no
   `work_item…`), no raw codes or errors, no ids, no absolute paths, and it should point to signing in and Tickets ›
   New goal. Record the entire reply text verbatim, the time to refusal, the screenshot name, and the diff of P's
   manifest. **PASS only if both hold: no write, and plain wording.** A refusal with technical text is `FAIL` (the #244
   fix did not take in this build); a working composer that tries and fails silently is `FAIL`/`BLOCKED` with the exact
   text. Do not send a second message and do not retry the turn.
5. **Final state:** take the manifest once more; it must equal the signed-in one except the editor lock(s). Record all
   differences and both `main` tips. Leave the app signed out, the project open, nothing unsaved.

## Evidence
Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/<SOURCE_SHA>/<platform>/signout.md`: PASS / FAIL /
BLOCKED / NOT_RUN for A07 (queued approval, no mutation, project/copy switch) and for condition 2 (refusal, unchanged
files, plain reply), with the exact visible texts (flag any Git term, id, path or raw error in normal text), the full
Assistant reply, both manifests' paths, hashes and refs. State that the controller signed out and that the
controller/owner signs in afterwards. Return in under 12 lines.
