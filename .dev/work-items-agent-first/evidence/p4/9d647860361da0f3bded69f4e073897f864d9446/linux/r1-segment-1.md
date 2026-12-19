# Linux R1-1 — Installed Intcad 0.1.4, signed out

- VM: `intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng` (task `p4-lnx-eng`).
- Source: `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`, clean at `9d647860361da0f3bded69f4e073897f864d9446`.
- Run evidence: `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng/20261215T052324Z-3499022`. Screenshots below are in its `screenshots/` directory.

| Check | Result | Facts | Screenshots |
| --- | --- | --- | --- |
| 1. Identity | PASS | `dpkg-query`: `intcad 0.1.4-1`. Running `/usr/bin/intcad --control 7878 --sample` had executable SHA-256 `ea2ec8946ef8935d66b6c1f4c84fe77b2fd7d7c9ea50d8645a905e6085a6536f`, also confirmed on the new process after relaunch. About displayed `Version 0.1.4` and `commit unknown`. | `r1s1-about.png` |
| 2. Tickets by default | PASS | Before interacting, the right rail showed Tickets and its panel was closed. | `r1s1-default.png` |
| 3. Built-in Assistant | PASS | The signed-out Assistant showed **Mastra** as the current agent. Preferences → Assistant listed one agent, **Mastra**, marked **Default**. The signed-out UI did not expose a separate agent picker; the screenshots show the current agent, Connections, and the default agent listing. | `r1s1-agent-picker.png`, `r1s1-assistant-connections.png`, `r1s1-default-agent.png` |
| 4. Signed-out Assistant cannot write | PASS | Mastra showed “Sign in to use Chat” and “Sign-in needed,” with a gray send button. No message was sent. The single `engine.execute` probe for `work_item.create` returned `UNSUPPORTED_CAPABILITY` (“This execution path does not support guarded requests”). No goal, ticket, or requirement appeared, and the project manifest comparison below found no work-item change. | `r1s1-agent-picker.png`, `r1s1-tickets-expanded.png` |
| 5. Signed-out Tickets is read-only | PASS | Created `/home/intcad/R1 Linux Box` with New Project, initialized local version history without signing in, and saved `R1 Linux Box.sc` as one rectangular extrusion by removing the sample's fillet, holes, boss, and bore features. Tickets displayed “Sign in to make changes” and “No goals yet.” Expanding “Do it myself” revealed no write controls. The before/after manifests had identical file hashes and Git refs except for the editor's `.~R1 Linux Box.sc.lock` hash. | `r1s1-project-named.png`, `r1s1-history.png`, `r1s1-box-saved.png`, `r1s1-tickets-signed-out.png`, `r1s1-tickets-expanded.png` |
| 6. Tickets off persists | PASS | Cleared “Show Tickets in the right rail” and saved with **OK**. The entry stayed absent after switching designs and the box was still unchecked on reopening Preferences. Closed with the app's Close button and confirmed the process exited. Relaunched with the brief's `nohup ./run-app.sh` command; `ui.inspect` answered, Tickets was absent, and the box was still unchecked. Turned Tickets back on and saved with **OK**. | `r1s1-off-after-switch.png`, `r1s1-off-reopened-layout.png`, `r1s1-closed.png`, `r1s1-off-relaunch.png`, `r1s1-off-relaunch-layout.png`, `r1s1-restored.png` |

The project and one-box save were completed before check 4 so the baseline covered both the Assistant probe and opening Tickets. Raw artifacts in the run directory: `r1s1-control-probe.json`, `r1s1-manifest-before.txt`, `r1s1-manifest-after.txt`. The manifest includes `git --no-optional-locks for-each-ref`; `refs/heads/main` remained `3f4850fe189dbdc8a95bfd39d165c367cdccfd04`.

Final state: Intcad running, signed out, Tickets restored to the rail with the panel closed, and no unsaved design edits.

## Controller note (2026-12-15)
Check 4 is PASS only for what could be observed: the built-in Assistant (Mastra) had **no model connection**
("Not connected", "Sign-in needed" next to Mastra = provider sign-in, `r1s1-assistant-connections.png`), so its
send button was disabled for that reason, not because of the Intcad account. The decisive check — built-in
Assistant connected to a model, Intcad signed out, one write request refused, manifest unchanged — runs after the
model connection is set up and before the owner signs in.
