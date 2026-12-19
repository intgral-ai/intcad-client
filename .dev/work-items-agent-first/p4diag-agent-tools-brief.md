# Diagnosis — which tools and authority the installed built-in Assistant really has (P1, runtime evidence)

Investigation only: no product code changes, no commits. No subagents. Report facts with quotes.

## Setting
- Linux test VM with the installed Intcad 0.1.4 rehearsal `.deb` (`/usr/bin/intcad`, from `develop` `9d647860`), signed
  in to the owner's Intcad account (chip shows credits). Built-in Assistant (Mastra) connected to a model ("Using
  OpenDesign GO Plus"). Project `/home/intcad/R2b Linux Block` is open with goal G01 (two requirements) recorded by an
  earlier hand-off.
- Harness: `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`,
  `R=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --task p4-lnx-eng)`. Use `shot`, read-only
  `ssh`, `control` for state reads, and xdotool over `"${R[@]}" ssh 'DISPLAY=:0 XAUTHORITY=$HOME/.Xauthority xdotool …'`
  for clicks/typing inside the Assistant and Tickets web pages. Never `run`, `accept`, `build`, `clean`, `stop`. Do not
  open the account menu; do not touch the Assistant's model connection. If a grey area covers the right rail, restart
  with `"${R[@]}" ssh 'systemctl --user stop intcad-e2e.service; sleep 2; cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &'`.
- Source (read-only): `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first/desktop`.

## Known so far (code reading)
- The Work Items tools (`work_item.*`) are offered to the built-in agent only through the host bridge's `tools/list`, and
  only when the window is ready for the bound goal and `provenance.is_some()` (`crates/ui-egui/src/agent_chat/host_bridge.rs`
  ≈376–386, ≈430–477); MCP `initialize` says `listChanged:false`, so an agent session lists tools once. **New chat**
  creates the session at once (`agent_chat/mod.rs` ≈2584–2588); the hand-off never starts a new session.
- `provenance` needs `desktop_bridge_scope_check` (`agent_chat/mod.rs` ≈1713–1719): commit scope + commit authority +
  provable scope + `bridge_journal()` + `bridge_scope_check`.
- In the real window the agent's tool cards said `ticket.list` / `ticket.inspect` "not a command", `control.running` /
  `control.pending` "not available in the agent chat", and `measure` / `inspect_design` failed with a message containing
  "not an exact published free helper".

## Do (at most 3 short Assistant turns in total; they cost the owner's plan)
1. In the **current** chat (the one bound to G01, if it still exists) send: `List the exact names of all tools you can
   call right now, one per line. Do not call any tool.` Record the full list (screenshot + transcribe).
2. Start a **New chat**, then in Tickets on goal G01 use whatever the window offers to open the Assistant for it (if
   nothing, record that). If a turn starts, wait for it to finish or stop it, then send the same "list your tools"
   message. If no goal-bound chat can be made, send the message in the plain new chat instead.
3. In that chat send once: `Call the measure tool once on the open design and quote its exact result or error. Do not
   change anything.` Record the exact tool card and error text.
4. For each distinct error text seen (here and in
   `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/linux/r2-a01.md`),
   find where it is produced in the source (`grep -rn` the exact phrase) and which condition leads there; for the
   "free helper" text, decide whether the call reached the host bridge with or without provenance/forwarded authority.
5. Copy the guest `~/intcad-e2e/run/app.log` tail (last 80 lines) into your report. Leave the app signed in, nothing
   unsaved (undo any design change with the Assistant's own Undo card).

## Report (≤ 40 lines) to `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4diag-agent-tools.md` and reply
The two tool lists (does either contain `work_item.*`?), the measure error and its source location + triggering condition,
your conclusion on (a) whether provenance is present for the installed built-in agent, (b) whether a session created before
the hand-off ever gets `work_item.*`, and what you could not determine.
