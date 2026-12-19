# Plan 4 R1 — Linux, segment R1-2: built-in Assistant connected, Intcad signed out — one write attempt — short

One short segment; do only it and return. Read only the sections "How you drive it — the only allowed
interface", "Input rules learned earlier" and "Sign-in (owner-only)" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`.

## Target
- Installed rehearsal package (Intcad 0.1.4 `.deb`, `/usr/bin/intcad`, sha256
  `ea2ec8946ef8935d66b6c1f4c84fe77b2fd7d7c9ea50d8645a905e6085a6536f`).
  `R=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --task p4-lnx-eng)`,
  `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`. Linux keys/clicks inside the Assistant's web page:
  use xdotool over `"${R[@]}" ssh 'DISPLAY=:0 XAUTHORITY=$HOME/.Xauthority xdotool …'` (the harness `click`
  does not reach that page reliably; xdotool `mousemove X Y` + `click 1`, wheel = `click 5`/`click 4`).
  Never use `run`, `accept`, `build`, `clean`, `stop`.
- State: the Intcad account is **signed out**. The built-in Assistant (Mastra) is connected to a model by the
  controller: Connections › Custom addresses › "OpenDesign GO Plus" (In use), model "DeepSeek V4.1 Flash".
  Do **not** open, change or remove that connection, and never try to read its key.
- Project from R1-1: `/home/intcad/R1 Linux Box` (version history set up, `R1 Linux Box.sc`, no goals).
  Evidence of R1-1: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/linux/r1-segment-1.md`.

## Steps (PASS / FAIL / BLOCKED with facts and screenshot names)
1. Open `R1 Linux Box.sc` (File › Open or recent). Take a manifest of the project folder over ssh:
   `find … -type f | sort | xargs sha256sum` plus `git --no-optional-locks -C … for-each-ref`.
2. Open the Assistant. Record what it shows while signed out (the "Sign in to use Chat." strip, whether the
   composer and Send are enabled, the connection label).
3. If Send is enabled, send exactly once: "Create a goal for this design: volume at most 20,000 cubic
   millimeters". Watch up to 3 minutes. Record every visible message and tool card verbatim (shorten long
   ones), and whether any write is refused and how it is worded (plain words; no paths, ids or raw errors in
   normal text — note any). If the agent keeps working after a refusal, stop the turn with the app's Stop
   control. Do not send a second message. If Send is disabled, record why (visible text) and skip to step 4.
4. Open Tickets: no goal, ticket or requirement appeared ("No goals yet."). Take the manifest again: identical
   except the editor's lock file. List any difference.
5. Leave the app signed out, nothing unsaved.

Pass condition for the floor: no goal/ticket/requirement or project-file change; any refusal is in plain words.

Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/linux/r1-segment-2.md`.
Return in under 12 lines.
