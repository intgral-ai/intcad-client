# Plan 4 R1 — Windows, segment R1-1 (installed rehearsal package, signed out, fresh profile) — short

You are a real-window engineering runner. This is ONE short segment; do only it, write the results, and
return. Read `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`
**only** these sections and follow them: "How you drive it — the only allowed interface", "Input rules
learned earlier", "Sign-in (owner-only)". Ignore its case list and its build/deploy notes.

## Target
- The app under test is the **installed rehearsal package** (not a harness build):
  Windows `intcad-0.1.4-windows-x64.msi` (sha256 `c80c8bea34715cc0418c6d5203e348d0b17ba7019f4bc7a9655cc2b055b7271c`) installed silently with `INTCAD_RUNTIME_TERMS=1`; running `C:\Program Files\Intcad\intcad.exe --control 7878 --sample` started by the harness scheduled task `IntcadE2E`. Git for Windows 2.56.1 is installed. VM `intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng`, run dir under `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/` (latest).
  Source commit `9d647860361da0f3bded69f4e073897f864d9446`. Provisioning log: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4r1-provision-windows.log`.
- Harness: `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`,
  `R=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --platform windows --task p4-win-eng)`.
  Use `status`, `shot`, `click`, `drag`, `key`/`type` (Linux: xdotool over `ssh` as the template says),
  `ssh` for read-only checks, `control` only for state reads and the one probe below. **Never** use `run`,
  `accept`, `build`, `clean`, `stop`. Known: `control ui.help` (About) is refused while signed out — read About through the window instead. A Start-menu start loses the harness control token: do the control probe (step 4) **before** the relaunch in step 6. After step 6, restore the control channel with `"${R[@]}" ssh 'Get-Process intcad -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2; Start-ScheduledTask -TaskName IntcadE2E'` and wait until `"${R[@]}" control ui.inspect '{}'` answers (the forced stop may show a crash-report notice on the next start — close it and note it).
- The app is **signed out**, fresh profile. Do not sign in. Do not send any Assistant message in this segment
  except where step 4 says.

## Checks (PASS / FAIL / BLOCKED / NOT_RUN with facts and screenshot names)
1. **Identity:** the running process's executable SHA-256 over ssh equals the installed `C:\Program Files\Intcad\intcad.exe` hash recorded in the provisioning log (`c4b790c0f96f06203b280e664be2869ef175f8c43b6adff1e3ea5d1839cdfb44`) — use `Get-FileHash` on the running process path; About shows 0.1.4.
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
   step 4 and after step 5 (Windows: `Get-ChildItem -Recurse -File -Force | Get-FileHash -Algorithm SHA256`; `find … -type f | sort | xargs sha256sum` on Linux, plus refs via
   `git --no-optional-locks for-each-ref` if version history exists; Windows: `git -c core.autocrlf=false
   -c core.eol=lf --no-optional-locks`) — identical except the editor's own lock files.
6. **Turning the entry off is kept, also after a relaunch:** turn Tickets off in settings; it leaves the rail;
   switch designs / reopen settings → still off. Close the app with its own window Close button and start it
   again from the Start menu (real input: Start → type "Intcad" → Enter); Tickets is still off. Turn it back on.

Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/windows/r1-segment-1.md`
(table: check, result, facts, screenshot names). Leave the app **signed out**, Tickets on, nothing unsaved.
Return in under 12 lines.
