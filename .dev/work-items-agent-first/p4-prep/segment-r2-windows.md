# Plan 4 R2 — Windows, segment R2: A01 through the built-in Assistant, with #145 case 10 at delivery — short

One short segment; do only it and return. Read only the sections "How you drive it — the only allowed interface",
"Input rules learned earlier", "Sign-in (owner-only)" and "Fixtures and copies" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`, and the A01 row of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/fixtures.md` §4. Ignore their build/deploy notes.

## Target
- Installed rehearsal package Intcad 0.1.4 from `develop` `9d647860361da0f3bded69f4e073897f864d9446`: Windows MSI, `C:\Program Files\Intcad\intcad.exe` sha256 `c4b790c0f96f06203b280e664be2869ef175f8c43b6adff1e3ea5d1839cdfb44`, started by the harness scheduled task `IntcadE2E`. VM `intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng`.
- `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`,
  `R=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --platform windows --task p4-win-eng)`. Use `status`,
  `shot`, `click`, `drag`, `key`, `type`, read-only `ssh`, and `control` for state reads only. Never `run`, `accept`,
  `build`, `clean`, `stop`.
- Windows input: the harness `type` cannot produce `:` (it types `;`) and shifted symbols are unreliable (letter case works). For any text with such characters use the paste helper: `"${R[@]}" ssh 'Set-Content -NoNewline -Path C:\intcad-e2e\clip.txt -Value "<text>"; Start-ScheduledTask -TaskName IntcadClip; Start-Sleep 3'`, then **click the target field** and `"${R[@]}" key ctrl-v`; afterwards `ssh 'Remove-Item -Force C:\intcad-e2e\clip.txt; Start-ScheduledTask -TaskName IntcadClip'` clears it. Scroll the Assistant page by dragging its scrollbar or clicking text and pressing End/Home. The Assistant's bottom bar can cover buttons near it — use Tab/Space there. Click the 3D view before keyboard shortcuts meant for the design.
- Signed in to the Intcad account by the owner (check the chip only; never open the account menu). The built-in
  Assistant (Mastra) is connected to a model by the controller ("Using OpenDesign GO Plus", DeepSeek V4.1 Flash) — do
  not open, change or remove that connection.

## You play the person
A CAD user who does not know Git. You start the goal and confirm requirements in the app's own form and cards; you make
every choice in the app's UI. Never ask the Assistant to weaken, delete or skip a requirement, to approve or choose for
you, and paste no technical instructions into the chat. Keep Assistant turns short (they cost the owner's plan); never
repeat a turn more than once. If the Assistant asks you something, answer in plain words.

## 1. Fixture (in the app)
New Project in a new folder `C:\Users\intcad\R2-Windows-Block` (set up version history when offered), then a design `Block.sc` with one box
**40 × 40 × 40 mm** (it deliberately misses both requirements). Save. Record over ssh: file list with SHA-256, refs
(`git --no-optional-locks for-each-ref` with `git -c core.autocrlf=false -c core.eol=lf`; no Git command inside the project before its first in-app write), and the app's own Inspect volume and size of the box.

## 2. A01 — hand the goal over and let the Assistant work
1. In the Assistant start a **New chat** (the hand-off needs an empty chat).
2. Tickets › **New goal**: "What should the Assistant do?" = `Make this block meet both requirements`; Which design =
   Block; Requirements (one per line) = `Volume at most 20,000 cubic millimeters` and `Fits in 20 x 30 x 35 mm`; press
   **Hand to the assistant**. Record what the panel and the Assistant show (goal card, requirements, actor names).
3. Let the Assistant work. Whenever it waits for you (a card asking to confirm, decide or review), act in the app's
   card/page as a person would, choosing what keeps both requirements. Record each step: what the app shows as the actor
   (You / The assistant, for you), the design each write names, and the app-measured values vs the requirements.
4. The goal is delivered only through its **acceptance page**. If the Assistant tries to close or deliver without
   app-measured passes, record it — it must be refused.
5. **#145 case 10 at delivery:** on the acceptance page, first make one unsaved edit in the target design's tab and press
   deliver: it must refuse in plain words and keep your edit; undo that edit (no unsaved mark), then deliver. Record: the
   open design reloads by itself; the result notice names the design; the SHA-256 of `Block.sc` on disk equals the
   delivered bytes; the main ref before/after.
6. Stop after delivery (or at a dead end — record the exact visible text and screenshot; do not work around it).

## Evidence
Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/windows/r2-a01.md`:
PASS / FAIL / BLOCKED / NOT_RUN per step with facts, quoted visible texts (note any Git term, id, path or raw error in
normal text), measured values, hashes, refs and screenshot names. Leave the app signed in, nothing unsaved, the project
open. Return in under 12 lines.
