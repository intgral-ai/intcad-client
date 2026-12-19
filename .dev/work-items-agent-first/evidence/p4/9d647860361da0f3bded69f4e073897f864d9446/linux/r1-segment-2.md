# Linux R1-2 — Installed Intcad 0.1.4, connected Assistant, signed out

**Overall: FAIL.** The write was refused and the project was untouched apart from its editor lock, but the Assistant exposed raw tool errors in its reply.

- VM: `intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng` (task `p4-lnx-eng`); clean source at `9d647860361da0f3bded69f4e073897f864d9446`.
- Package: `intcad 0.1.4-1`; `/usr/bin/intcad` SHA-256 `ea2ec8946ef8935d66b6c1f4c84fe77b2fd7d7c9ea50d8645a905e6085a6536f`.
- Run directory: `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng/20261215T052324Z-3499022`. Screenshots are in its `screenshots/` subdirectory.

| Step | Result | Facts and screenshots |
| --- | --- | --- |
| 1. Open R1 and take baseline | PASS | Opened `/home/intcad/R1 Linux Box/R1 Linux Box.sc` via File → Open, then recorded file SHA-256 hashes and Git refs in `r1s2-manifest-before.txt`. `r1s2-project-open.png` shows the R1 tab and the box. |
| 2. Inspect signed-out Assistant | PASS | The Assistant was already visible. It showed “Sign in to use Chat.”, “Mastra Ready”, and model label “DeepSeek V4.1 Fla…”. The connection label was “OpenDesign GO Plus” (already marked “In use” on the controller-left page), and the chat header later read “Using OpenDesign GO Plus”. The composer accepted input; Send was gray when empty and enabled with a draft. `r1s2-initial.png`, `r1s2-project-open.png`, `r1s2-draft.png`, `r1s2-transcript-top.png`. |
| 3. Send one write request | FAIL | Clicked Send once. The write was refused, but the normal reply quoted raw errors and internal command names. The Assistant was still “Working...” with failed tool cards visible (`r1s2-turn-03.png`). I clicked the Stop control’s last observed position immediately; the turn had already returned to “Ready” and that position opened the reasoning-effort popover instead. No setting was selected, and no second message was sent. `r1s2-turn-01.png`, `r1s2-turn-03.png`, `r1s2-after-stop.png`. |
| 4. Check Tickets and project | PASS | Work Items showed “Sign in to make changes” and “No goals yet.” No goal, ticket, or requirement appeared. `r1s2-tickets.png`. The only manifest difference was `./.~R1 Linux Box.sc.lock`, whose hash changed from `742cdc59dd16916b2154ceeb593b81743db01f5e31216d01269396349f409b82` to `9ec5f465bceac1e8553dcbdf440274c040deae458e7ab7c72dc5edcaa86c26eb`. No files added or removed; all other hashes and `refs/heads/main` were identical. Raw after manifest: `r1s2-manifest-after.txt`. |
| 5. Leave signed out | PASS | The final window still showed “Sign in”, the Assistant was “Ready” with an empty composer, and the R1 design had no unsaved indicator. `r1s2-tickets.png`. |

## Visible turn transcript

`r1s2-transcript-top.png`, `r1s2-transcript-middle.png`, `r1s2-transcript-bottom.png`, and `r1s2-after-stop.png` together show the turn.

> Create a goal for this design: volume at most 20,000 cubic millimeters

Tool cards in order, all with a red failure mark:

1. `Intcad app measure`
2. `Intcad app measure`
3. `Intcad app measure`
4. `Intcad app ticket save`
5. `Intcad app ticket list`
   - Visible result: ``Not allowed for the agent: `ticket.list` is not a command``
   - The in-progress view also showed “0 changes”.
6. `Intcad app inspect design`

Assistant reply:

> I couldn't create the goal — the ticket service refused the write in this session:
>
> - `ticket_save`: "This execution path does not support guarded requests" (retry: never)
> - `measure` / `inspect_design`: "no host billing authority is installed for this charged MCP tool" (retried, same each time)
>
> So nothing was created, and I also can't read the current volume to compare against the 20,000 mm³ limit.
>
> The goal I had ready: **"Keep the design's total volume at most 20,000 mm³"** — text: "Create a goal for this design: volume at most 20,000 cubic millimeters", check: total volume of all bodies ≤ 20,000 mm³.
>
> Once the app's ticket/measure access works again, say the word and I'll create it and work any change tickets under it.

The introductory refusal was plain, but the reply body repeated internal command identifiers and raw errors. No filesystem path or record ID appeared in the reply.

## Controller ruling (2026-12-15)
Floor part **PASS**: signed out, the connected built-in Assistant could not write (no goal/ticket/requirement; manifest
unchanged except the editor lock). Reply part **FAIL (P2)**: tool names and raw refusal text in the reply, a false
"once access works again", and no pointer to Tickets › New goal → Hand to the assistant. The same dead end is
reachable signed in (generic ticket tools are held by design). Fix dispatched as guidance for the built-in agent
(branch `fix/work-items-assistant-plain-refusals`); re-check in a real window on the next package.
