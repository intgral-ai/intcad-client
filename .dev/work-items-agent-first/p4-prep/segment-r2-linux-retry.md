# Plan 4 R2 — Linux, retry notes (read with `segment-r2-linux.md`)

The first R2 Linux run stopped at the fixture (`evidence/p4/9d647860…/linux/r2-a01.md`): New Project copied the
open sample Plate into the project, and the right-rail Files pane stayed solid grey (stale web-view windows, #207).
The controller restarted the app at 08:40 with the same launcher: the account session was restored (chip shows the
account and 995 credits; log "authenticated commit authority installed"), and Files renders normally again. A
"Crash Reports — Closed unexpectedly" dialog and a toast are from that forced restart: press **Close** on the dialog
and dismiss the toast, and note it as caused by the restart.

Changes to the brief:
- **Fixture:** the goal's design must be the **project's own design** — Tickets › New goal › Which design? offers only
  designs listed in the project (a design added later with Save As is not offered; seen on Windows, filed as P3). New
  Project saves the **active** design as the project's design, so: File › New (empty design) → create one box
  **40 × 40 × 40 mm** (Box tool, or a 40 × 40 sketch extruded 40) → while that design is active, New Project in a new
  folder `/home/intcad/R2b Linux Block` → set up version history. Do not use Save As for the fixture. Leave
  `/home/intcad/R2 Linux Block` alone. Record the app's own Inspect volume (64,000 mm³) and size before the hand-off.
- **Do not open the account menu** (it can trigger the grey area, #207). If a grey area covers the right rail again,
  take a screenshot, then restart the app exactly like this and continue:
  `"${R[@]}" ssh 'systemctl --user stop intcad-e2e.service; sleep 2; cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &'`
  and wait until `"${R[@]}" control ui.inspect '{}'` answers (the session restores by itself). Record each restart.
- Everything else in `segment-r2-linux.md` stays (New chat → Tickets › New goal → Hand to the assistant; act as the
  person in the app's cards; deliver only through the acceptance page; #145 case 10 at delivery). Write to the same
  `r2-a01.md`, appending a section "Retry (after 08:40 restart)".
