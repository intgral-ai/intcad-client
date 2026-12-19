# Plan 4 — Linux engineering, segment 1

Source: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` at `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818`, clean. Task: `p4-lnx-eng`. Running VM: `intcad-e2e-intcad-client-work-items-t2fix-4e60146697e6-p4-ln`. Package: Linux direct binary.

Run directory: `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-intcad-client-work-items-t2fix-4e60146697e6-p4-ln/20261214T113905Z-192125`. Screenshots are under `screenshots/`.

| Check | Result | Facts | Screenshots |
|---|---|---|---|
| 1. Identity | PASS | `status` matched the target. The running executable resolved to `/home/intcad/intcad-e2e/run/solidcraft`; hashing `/proc/3400/exe` over SSH returned `837cc2bdc5f441054d543e399c8e46719e1c71c8d7658d9d49d562850d31afa9`. About: “Version 0.1.4 · commit unknown · built 2026-12-14”. | `s1-01-about.png` |
| 2. Tickets by default | PASS | First untouched Sample Plate view showed Tickets on the right rail, with its panel closed. | `s1-02-default-rail.png` |
| 3. Signed-out Tickets is read-only | PASS | Saved Sample Plate and created its project via the UI at `/home/intcad/p4-segment-1`; declined initial version history. Tickets showed “Sign in to make changes” and no Work Items. New Work Item and Set up version history did not activate when clicked; goal, requirement save, confirm and deliver controls were absent. `s1-manifest-project-before.txt` and `s1-manifest-project-after-tickets.txt` matched except for the editor lock hash. No Git history. | `s1-03-read-only.png`, `s1-03-write-controls.png` |
| 4. Signed-out Assistant refusal | FAIL | Assistant displayed “No agent found” and a composer with gray send arrow; the expected Assistant sign-in gate was absent. The one prescribed `work_item.create` probe was rejected with `UNSUPPORTED_CAPABILITY` (“This execution path does not support guarded requests.”), so the reply does not verify authentication enforcement. `s1-assistant-probe.txt` records the reply. `s1-manifest-project-before-probe.txt` and `s1-manifest-project-after-probe.txt` matched byte-for-byte. | `s1-04-assistant-ready.png`, `s1-04-assistant-only.png` |
| 5. Tickets stays off in session | PASS | Saved the unchecked Layout preference with OK. Tickets disappeared, remained hidden after switching to Sheet Metal Bracket, and the preference was still unchecked after reopening. | `s1-05-saved-off.png`, `s1-05-other-design.png`, `s1-05-persisted-off.png` |
| 5. Tickets stays off across relaunch | NOT_RUN | Linux launcher clears settings. | — |

Left the VM running with the app signed out, Tickets restored to on, and the saved Sample Plate as the only open design. Final screenshot: `s1-final-restored.png`.

## Controller ruling (2026-12-14)
Check 4 is re-scored **BLOCKED (environment: no assistant agent in the VM)**, not a product FAIL: the
Assistant shows "No agent found" with a disabled send button (`s1-04-assistant-gate.png`), so nothing can
be sent and the signed-out gate that applies to a connected agent cannot be shown. The write probe was
refused by the generic record-write hold (`UNSUPPORTED_CAPABILITY`) with the manifest unchanged — the hold
holds; the sign-in refusal layer is re-checked in a signed-out pass after an agent is installed.
