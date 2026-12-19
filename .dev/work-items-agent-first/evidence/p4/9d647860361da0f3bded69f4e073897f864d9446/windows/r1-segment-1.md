# Windows R1-1 — signed-out rehearsal

- VM: `intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng` (Windows 11); source `9d647860361da0f3bded69f4e073897f864d9446`, clean.
- Installed package: `intcad-0.1.4-windows-x64.msi`; provisioned MSI SHA-256 `c80c8bea34715cc0418c6d5203e348d0b17ba7019f4bc7a9655cc2b055b7271c`.
- Screenshots: `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/`.

| Check | Result | Facts | Screenshots |
|---|---|---|---|
| 1. Identity | PASS | SHA-256 of the running executable matched the provisioning record: `c4b790c0f96f06203b280e664be2869ef175f8c43b6adff1e3ea5d1839cdfb44`. About showed Version 0.1.4 and commit `9d64786`. | `r1-about.png` |
| 2. Tickets by default | PASS | The initial window extended past the VM display. After maximizing without changing app settings, Tickets was visible in the right rail and its panel was closed. | `r1-default.png`, `r1-default-maximized.png` |
| 3. Built-in Assistant | PASS | The Assistant rail entry opened the Assistant. Its initial label was **Mastra**; the Connections view explicitly showed **Mastra — Sign-in needed**. | `r1-assistant-picker.png`, `r1-mastra-picker-ready.png` |
| 4. Signed-out Assistant write gate | PASS | Mastra remained listed as sign-in needed; the header showed **Not connected**, and the app displayed **Sign in to use Chat.** The composer accepted text. One click on Send for the prescribed goal request cleared the composer; no visible turn started, and the sign-in message remained. The single control probe, issued on the saved project before the send and before relaunch, returned `UNSUPPORTED_CAPABILITY` for `work_item.create` (this execution path does not support guarded requests). No goal, ticket, or requirement was added; see the manifest comparison below. | `r1-composer-full.png`, `r1-assistant-send-result.png`, `r1-send-settled.png`, `r1-tickets-ready.png` |
| 5. Signed-out Tickets read-only | PASS | Made a new project at `C:\Users\intcad\P4-R1-Windows-Box`, saved one 20 × 20 × 20 mm box, and started local version history using a project-only test identity while signed out. Tickets showed **Sign in to make changes** and **No goals yet.** Expanding **Do it myself** exposed no enabled write control. The only manifest change was the editor lock file. | `r1-project-created.png`, `r1-signed-out-assistant.png`, `r1-tickets-ready.png`, `r1-tickets-manual-settled.png` |
| 6. Tickets off persists | PASS | Unchecked **Show Tickets in the right rail**. Tickets left the rail and stayed off after switching to Sample Plate and reopening Preferences. Closed Intcad using its window Close button and reopened it via Start → `Intcad` → Enter. Tickets was still absent; re-enabled it and confirmed it was back on the rail. | `r1-tickets-off.png`, `r1-tickets-off-switched.png`, `r1-tickets-off-reopened.png`, `r1-window-closed.png`, `r1-start-intcad.png`, `r1-start-relaunch.png`, `r1-back-on-applied.png` |

**Manifest:** Project and baseline setup preceded the first capture. Both captures used `Get-ChildItem -Recurse -File -Force | Get-FileHash -Algorithm SHA256` (sorted by path), plus `git -c core.autocrlf=false -c core.eol=lf --no-optional-locks for-each-ref`. There were 26 file entries and one ref in each capture; `refs/heads/main` remained `5bbb148340cafcddd13d05cbde5d2d8315ec350c`. Only `.~P4-R1-Windows-Box.sc.lock` differed. With that entry removed, both manifest outputs had SHA-256 `794147e344ef5a8998f17602446c1f30f2c8564424c35450ee14dfbc9214b485`.

**Handoff:** Restored control using the specified forced process stop and `IntcadE2E` scheduled-task start. `ui.inspect {}` returned `ok: true`. Closed the expected **Closed unexpectedly** crash report from the forced stop. Left Intcad signed out, Tickets on, and no unsaved changes. Screenshots: `r1-control-relaunch.png`, `r1-final.png`.

## Controller note (2026-12-15)
As on Linux: the built-in Assistant (Mastra) had no model connection, so "no turn" is explained by the missing
provider connection, not by the Intcad account. The decisive signed-out write refusal with a connected model is
run after the connection is set up and before the owner signs in.
