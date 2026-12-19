# Plan 4 — Linux engineering, segment 1 of N (signed out, fresh profile) — short

You are a real-window engineering runner. This is ONE short segment; do only it, write the results,
and return. The next segment comes in a separate message.

Read `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`
**only** these sections and follow them: "How you drive it — the only allowed interface", "Input rules
learned earlier", "Sign-in (owner-only)". Ignore its case list.

## Target
- Source `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, full SHA `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818` (tree clean — do
  not edit it). E2E: `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`,
  `R=("$E" --source /home/hyjing/Code/intgral/intcad-client-work-items-t2fix --task p4-lnx-eng)`.
- Expected app hash: Linux direct binary SHA-256 `837cc2bdc5f441054d543e399c8e46719e1c71c8d7658d9d49d562850d31afa9` (deployed as `~/intcad-e2e/run/solidcraft` in the guest; About may say "commit unknown"). Run / screenshot dir: `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-intcad-client-work-items-t2fix-4e60146697e6-p4-ln/20261214T113905Z-192125`.
- The app was just deployed and is **signed out** with a fresh profile. Do not sign in.

## Segment 1 checks (in order; PASS / FAIL / BLOCKED / NOT_RUN with facts and screenshot names)
1. **Identity:** `"${R[@]}" status`; the running app's SHA-256 over ssh equals the expected hash; About
   window text. Mismatch → stop and report.
2. **Tickets entry by default:** on this fresh profile the right rail shows the Tickets entry and the
   Tickets panel is **not** open by itself (screenshot before touching anything).
3. **Signed-out read-only:** open Tickets with the app's sample design (or File › New design in a new
   folder if no project is open — use only real input). Record what the panel offers: no enabled
   control that would write (new goal / save a requirement / confirm / deliver…) — each either absent,
   disabled, or refused with a plain sign-in message. Take a file manifest of the open project folder
   before and after (`ssh` + `find … -type f | sort | xargs sha256sum`, and `git --no-optional-locks
   rev-parse --all` if it has version history) — must be identical apart from the editor's own lock /
   backup files.
4. **Assistant write refused while signed out:** open the Assistant panel: it shows the sign-in gate
   (no composer that can send). Then over the control channel send one record write exactly like the
   earlier substitute: `"${R[@]}" control engine.execute '{"command":"work_item.create","params":{"kind":"ticket","title":"Probe"}}'`
   → it must be refused (record the reply code), and the manifest is unchanged.
5. **Turning the entry off is kept:** turn the Tickets entry off in settings, confirm it is gone from the
   rail, switch designs / reopen settings → still off. Persistence across a relaunch: the Linux launcher `run-app.sh` clears settings on every start, so mark the relaunch part `NOT_RUN (launcher clears settings)` — do not relaunch through the harness.

Write results to `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/bdcdd835b614fa000da6d7f2aa2ae9b8044aa818/linux/segment-1.md`
(table: check, result, facts, screenshot names). Leave the app **signed out**, Tickets entry turned back
**on**, nothing unsaved. Return in under 12 lines: the table in short form and anything BLOCKED / FAIL in
detail.
