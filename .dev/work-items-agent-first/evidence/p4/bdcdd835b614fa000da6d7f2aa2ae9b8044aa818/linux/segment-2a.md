# Plan 4 — Linux engineering, segment 2a

Source `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, clean at `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818`; task `p4-lnx-eng`; VM `intcad-e2e-intcad-client-work-items-t2fix-4e60146697e6-p4-ln`. The running Linux direct binary (`/proc/93008/exe`) hashed to `837cc2bdc5f441054d543e399c8e46719e1c71c8d7658d9d49d562850d31afa9`.

Screenshots are in `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-intcad-client-work-items-t2fix-4e60146697e6-p4-ln/20261214T174757Z-379461/screenshots/`.

Created `/home/intcad/Box/Box.sc` in the app with one box primitive and initialized version history. Baseline and final observed state for this segment: `refs/heads/main` = `5fe3459d046e3b07727b8dd7e0558cdfe8e0a755`; `Box.sc` SHA-256 = `751f2675000e618de9e0ea3777cbbd8aa6ca3fe883cabcee258b80c102522872`. No other refs were observed. Setup screenshots: `s2a-19-box-confirm.png`, `s2a-21-box-history.png`, `s2a-22-box-tickets.png`.

| Case | Result | Evidence |
|---|---|---|
| 10 — Own copy, edit/save, deliver, reload, and dirty-target refusal | **BLOCKED** | In the fresh project the signed-in Tickets panel showed “No goals yet.” The expanded “Do it myself” section exposed no actions. “New goal” opened a form whose only submission option was “Hand to the assistant,” which was not used. No ticket or copy was available for the person-driven replay; delivery, notice, disk comparison and dirty-target refusal were untested. `s2a-25-new-goal.png`, `s2a-28-disclosure-open.png`. |
| 11 — Undo delivery and restore one file | **NOT_RUN** | No case 10 delivery to undo. No result notices or post-restore comparison observed. Ref and design SHA-256 remained at the baseline recorded above. |

Left `Box` open without an unsaved indicator, account chip still showing 764 credits (`s2a-28-disclosure-open.png`). An additional disposable setup project, `/home/intcad/P4-Segment2a`, was created from the initial sample and its saved tab was closed before creating `Box`.
