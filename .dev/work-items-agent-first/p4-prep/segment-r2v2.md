# Plan 4 R2 v2 — A01 through the built-in Assistant, with #145 case 10 at delivery (both platforms) — short

One short segment on ONE platform; do only it and return. Replaces `segment-r2-{linux,windows}.md` and their retry notes
for packages built after the agent-tools fixes. Read only the sections "How you drive it — the only allowed interface",
"Input rules learned earlier", "Sign-in (owner-only)" and "Fixtures and copies" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`, and the A01 row of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/fixtures.md` §4. Ignore their build/deploy notes.
Earlier attempts (read for what went wrong, do not repeat their fixture mistakes):
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/{linux,windows}/r2-a01.md`.

## Target (the controller fills these in when dispatching)
- Package: Intcad 0.1.4 rehearsal from `develop` `<SOURCE_SHA>`; installed executable SHA-256 `<EXE_SHA>`.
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
- Windows: the harness `type` cannot produce `:` (types `;`); use the IntcadClip paste helper from the template for such
  text. Git over ssh only with `git -c core.autocrlf=false -c core.eol=lf --no-optional-locks`.

## You play the person
A CAD user who does not know Git. You start the goal and confirm requirements in the app's own form and cards; you make
every choice in the app's UI. Never ask the Assistant to weaken, delete or skip a requirement, to approve or choose for
you; paste no technical instructions into the chat. Keep Assistant turns short; never repeat a turn more than once.

## 1. Fixture — the goal's design must be the project's OWN design
New goal › "Which design?" offers only designs listed in the project (#251), and New Project saves the **active** design
as the project's design. So: close any sample tab → File › New (empty design) → one Box **40 × 40 × 40 mm** → while it is
active, **New Project** in a new folder (Linux `/home/intcad/R2v2 Block`, Windows `C:\Users\intcad\R2v2-Block`) → set up
version history when offered. Do not use Save As for the fixture. Record: Inspect volume (64,000 mm³) and size, file list
with SHA-256, refs (`for-each-ref`; no Git command inside the project before its first in-app write).

## 2. A01 — hand the goal over and let the Assistant work
1. In the Assistant press **New chat** (empty).
2. Tickets › **New goal**: what to do = `Make this block meet both requirements`; Which design = the project's design;
   requirements (one per line) = `Volume at most 20,000 cubic millimeters` and `Fits in 20 x 30 x 35 mm`; press **Hand to
   the assistant**. Record the texts and timings (how long until the Assistant's first turn starts; it may wait up to 60 s).
3. **New in this package — check and record:**
   - the Assistant's tool cards show plain titles (no `intcad-app_…`, no `work_item…`); it uses the Work Items actions
     (tickets, its own copy, app checks) and does **not** edit the open delivery design directly;
   - while the hand-off waits, typing in the chat does not send (the text stays in the box);
   - if the first turn never starts: the goal offers **Open Assistant** (and Review work only if acceptance can open);
     pressing it once must start the Assistant; a refused open shows a plain sentence. Record exactly.
4. Let the Assistant work. Whenever it waits for you (confirm, decide, review), act in the app's card/page as a person,
   choosing what keeps both requirements. Record each step: actor shown (You / The assistant, for you), the design each
   write names, the app-measured values vs the requirements.
5. Deliver only through the goal's **acceptance page**. If the Assistant tries to close or deliver without app-measured
   passes, record it — it must be refused.
6. **#145 case 10 at delivery:** on the acceptance page, first make one unsaved edit in the target design's tab and press
   deliver: it must refuse in plain words and keep your edit; undo that edit (no unsaved mark), then deliver. Record: the
   open design reloads by itself; the result notice names the design; the design's SHA-256 on disk equals the delivered
   bytes; the main ref before/after.
7. Stop after delivery, or at a dead end (record the exact visible text and a screenshot; do not work around it).

## Evidence
Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/<SOURCE_SHA>/<platform>/r2v2-a01.md`: PASS / FAIL /
BLOCKED / NOT_RUN per step with facts, quoted visible texts (flag any Git term, id, path or raw error in normal text),
measured values, hashes, refs, timings and screenshot names. Leave the app signed in, nothing unsaved, the project open.
Return in under 12 lines.
