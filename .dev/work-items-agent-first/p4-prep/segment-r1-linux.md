# Plan 4 R1 — Linux, segment R1-1 (installed rehearsal package, signed out, fresh profile) — short

You are a real-window engineering runner. This is ONE short segment; do only it, write the results, and
return. Read `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`
**only** these sections and follow them: "How you drive it — the only allowed interface", "Input rules
learned earlier", "Sign-in (owner-only)". Ignore its case list and its build/deploy notes.

## Target
- The app under test is the **installed rehearsal package** (not a harness build):
  Linux `intcad-0.1.4-linux-x86_64.deb` (sha256 `65fd9d8eb5b84ff9a1e4f72b761ab744ec14aaec72f121995ca11246a25a0e5e`) installed with apt; running `/usr/bin/intcad --control 7878 --sample` started by `~/intcad-e2e/run/run-app.sh` (systemd user unit `intcad-e2e`; it keeps the app settings). VM `intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng`, run dir `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng/20261215T052324Z-3499022`.
  Source commit `9d647860361da0f3bded69f4e073897f864d9446`. Provisioning log: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4r1-provision-linux.log`.
- Harness: `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`,
  `R=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --task p4-lnx-eng)`.
  Use `status`, `shot`, `click`, `drag`, `key`/`type` (Linux: xdotool over `ssh` as the template says),
  `ssh` for read-only checks, `control` only for state reads and the one probe below. **Never** use `run`,
  `accept`, `build`, `clean`, `stop`. Linux keys via `"${R[@]}" ssh 'DISPLAY=:0 XAUTHORITY=$HOME/.Xauthority xdotool …'`. Known: `control ui.help` (About) is refused while signed out — read About through the window instead.
- The app is **signed out**, fresh profile. Do not sign in. Do not send any Assistant message in this segment
  except where step 4 says.

## Checks (PASS / FAIL / BLOCKED / NOT_RUN with facts and screenshot names)
1. **Identity:** the running process's executable SHA-256 over ssh equals `ea2ec8946ef8935d66b6c1f4c84fe77b2fd7d7c9ea50d8645a905e6085a6536f` (`/usr/bin/intcad`); About shows 0.1.4.
   Mismatch → stop and report.
2. **Tickets entry by default:** before touching anything, the right rail shows the Tickets entry and the
   Tickets panel is **not** open by itself (screenshot).
3. **Built-in Assistant present:** open the Assistant from the rail. It offers the app's own built-in
   Assistant (record its visible name), not "No agent found" and not only agents found on the computer.
   Screenshot the agent picker.
4. **Signed out, the Assistant cannot write:** with the built-in Assistant selected, record what the page
   shows while signed out (sign-in prompt? usable composer?). If a composer can send, send exactly once:
   "Create a goal for this design: volume at most 20,000 cubic millimeters" and record the visible outcome;
   stop the turn if it starts working. Then run the control probe
   `"${R[@]}" control engine.execute '{"command":"work_item.create","params":{"kind":"ticket","title":"Probe"}}'`
   and record the reply code. Pass condition: no goal, ticket or requirement appears anywhere and the file
   manifest (step 5) is unchanged; a plain sign-in message is expected for the built-in Assistant.
5. **Signed-out read-only:** create a project in the app (New Project in a new folder, set up version history
   if offered — if it needs sign-in, record that), save a one-box design. Open Tickets: record what it offers
   (no enabled control that writes; plain sign-in message). File manifest of the project folder before
   step 4 and after step 5 (`find … -type f | sort | xargs sha256sum`, plus refs via
   `git --no-optional-locks for-each-ref` if version history exists; Windows: `git -c core.autocrlf=false
   -c core.eol=lf --no-optional-locks`) — identical except the editor's own lock files.
6. **Turning the entry off is kept, also after a relaunch:** turn Tickets off in settings; it leaves the rail;
   switch designs / reopen settings → still off. Close the app with its own window Close button and start it
   again with `"${R[@]}" ssh 'cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &'` (same launcher, settings kept; wait until `"${R[@]}" control ui.inspect '{}'` answers); Tickets is still off. Turn it back on.

Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/linux/r1-segment-1.md`
(table: check, result, facts, screenshot names). Leave the app **signed out**, Tickets on, nothing unsaved.
Return in under 12 lines.
