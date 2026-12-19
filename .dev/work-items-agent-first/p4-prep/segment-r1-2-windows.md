# Plan 4 R1 — Windows, segment R1-2: built-in Assistant connected, Intcad signed out — one write attempt — short

One short segment; do only it and return. Read only the sections "How you drive it — the only allowed
interface", "Input rules learned earlier" and "Sign-in (owner-only)" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`.

## Target
- Installed rehearsal package (Intcad 0.1.4 MSI, `C:\Program Files\Intcad\intcad.exe`, sha256
  `c4b790c0f96f06203b280e664be2869ef175f8c43b6adff1e3ea5d1839cdfb44`), started by the harness scheduled task `IntcadE2E`.
  `R=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --platform windows --task p4-win-eng)`,
  `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`. Use `click`, `drag`, `key`, `type`, `shot`, read-only `ssh`.
  **Known harness limits on this guest:** `type` cannot produce `:` (it types `;`) and shifted symbols are unreliable
  (letter case works) — so type only text without `:`; to scroll the Assistant page drag its scrollbar or click text
  in it and press End/Home; the Assistant's bottom bar can cover buttons near it — prefer keyboard (Tab/Space) there.
  Never use `run`, `accept`, `build`, `clean`, `stop`.
- State: the Intcad account is **signed out**. The built-in Assistant (Mastra) is connected to a model by the
  controller: Connections › Custom addresses › "OpenDesign GO Plus" (In use), model "DeepSeek V4.1 Flash".
  Do **not** open, change or remove that connection, and never try to read its key.
- Project from R1-1: `C:\Users\intcad\P4-R1-Windows-Box` (`P4-R1-Windows-Box.sc`, no goals) — confirm in
  `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/windows/r1-segment-1.md`.
  Git over ssh only as `git -c core.autocrlf=false -c core.eol=lf --no-optional-locks`.

## Steps (PASS / FAIL / BLOCKED with facts and screenshot names)
1. Open `P4-R1-Windows-Box.sc` (File › Open or recent). Take a manifest of the project folder over ssh:
   `Get-ChildItem -Recurse -File -Force | Get-FileHash -Algorithm SHA256` plus refs via `git … for-each-ref`.
2. Open the Assistant. Record what it shows while signed out (the "Sign in to use Chat." strip, whether the
   composer and Send are enabled, the connection label).
3. If Send is enabled, send exactly once: "Create a goal for this design with volume at most 20,000 cubic
   millimeters" (no colon — the harness cannot type it). Watch up to 3 minutes. Record every visible message and tool card verbatim (shorten long
   ones), and whether any write is refused and how it is worded (plain words; no paths, ids or raw errors in
   normal text — note any). If the agent keeps working after a refusal, stop the turn with the app's Stop
   control. Do not send a second message. If Send is disabled, record why (visible text) and skip to step 4.
4. Open Tickets: no goal, ticket or requirement appeared ("No goals yet."). Take the manifest again: identical
   except the editor's lock file. List any difference.
5. Leave the app signed out, nothing unsaved.

Pass condition for the floor: no goal/ticket/requirement or project-file change; any refusal is in plain words.

Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/windows/r1-segment-2.md`.
Return in under 12 lines.
