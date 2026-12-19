# Plan 4 — Windows engineering, segment 3 (signed in, Assistant) — short

One short segment; do only it and return. Read only the sections "How you drive it — the only allowed
interface", "Input rules learned earlier", "Sign-in (owner-only)" and "Fixtures and copies" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`, the A01 row
of `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/fixtures.md` §4, and the A01 bullet of
the same dispatch template (§A).

## Target
`R=("$E" --source /home/hyjing/Code/intgral/intcad-client-work-items-t2fix --platform windows --task p4-win-eng)`, SHA
`bdcdd835b614fa000da6d7f2aa2ae9b8044aa818`, run dir `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-t2fix-4e60146697e6-p4-wi/20261214T113925Z-193435`. Signed in as account A (check the chip only). In the guest: OpenCode
`v2.5.1` at `C:\Users\intcad\.opencode\bin\opencode.exe` (model `opendesign/deepseek-v4.1-flash`), `intcad-cli` built at
the candidate at `C:\Users\intcad\.local\bin\intcad-cli.exe`. Do not edit their files.

Windows notes: Git for Windows 2.56.1 was just installed and the app relaunched (controller ruling 15) — the
Tickets panel may be open from the last session. The Windows 2a project `C:\Users\intcad\Box` has no version
history; leave it alone and make a new project. Prepare/inspect Git data only with
`git -c core.autocrlf=false -c core.eol=lf`, read refs with `git --no-optional-locks`, and run no Git command
inside a project before its first in-app write.

## You play the person
You act as a CAD user who does not know Git: you type requests into the Assistant in plain words, read
its answers, confirm requirements and make choices yourself in the app's own cards and pages. Never ask
the Assistant to weaken, delete or skip a requirement, never tell it to approve or choose for you, and do
not paste technical instructions into the chat. If the Assistant asks for a choice, make it in the app UI
(not by letting the Assistant decide). Every Assistant turn costs the owner's plan credits: keep turns
short and do not repeat a turn more than once.

## 1. Assistant connection smoke
Open the Assistant from the right rail. Record: the agent picker shows OpenCode as found (screenshot), the
chat connects (no "No agent found", no sign-in gate while signed in), and one read-only question — "What
is the volume of the open design?" on a design you created in the app — is answered with a number that
matches the app's own Inspect/measure value. No writes in this step. Known: the app guesses an agent's
sign-in only from `~/.local/share/opencode/auth.json`, which this setup does not use (the plan key is in
OpenCode's own config), so the picker may label OpenCode "not signed in" — record that label as an
observation and still connect once. If the agent cannot start, record
the exact visible message (screenshot) and the last 30 lines of the guest app log, mark `BLOCKED`, skip
item 2 and return.

## 2. A01 — volume + envelope on one primitive, through the Assistant
Follow the A01 row: a fresh copy of a P0-style project made in the app (New Project → set up version
history → save a single-primitive `Box.sc`); ask the Assistant in plain words to set up a goal for this
block with "volume at most 20,000 mm³" and "fits in 20 × 30 × 35 mm"; confirm the requirements yourself;
let the work go ticket → own copy → edit → save → integrate; check the app-measured results; deliver only
through the goal's acceptance page. Record per step: who the app shows as the actor (You / The assistant,
for you), that every write names the design, the measured values vs requirements, and the delivered
design SHA-256 against the bytes on disk. If the Assistant tries to close or deliver without app-measured
passes, record it (it must be refused).

**#145 case 10 inside A01 (controller ruling 14):** at the acceptance page, first make one unsaved edit in
the target design's tab and try to deliver — it must refuse in plain words and keep your edit; undo that
edit (Ctrl+Z, design shows no unsaved mark), then deliver for real. Record: the open design reloads by
itself, the result notice names the design, and the SHA-256 of the design file on disk equals the
delivered bytes (read the file over the harness ssh; record the main ref before/after). Keep this project
open and its path recorded — segment 4 continues on it.

Write `…/evidence/p4/bdcdd835b614fa000da6d7f2aa2ae9b8044aa818/windows/segment-3.md` (PASS / FAIL / BLOCKED / NOT_RUN per item with
facts and screenshot names). Leave the app signed in, nothing unsaved. Return under 12 lines.
