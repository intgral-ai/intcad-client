# Plan 4 R9 — Windows provisioning (`p4-win-eng` only)

Date: 2026-12-19, host UTC 00:30–00:40. Package source `develop`
`ff380df29064d454d11f83c052d12ffd19aba783`
(`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/ff380df29064d454d11f83c052d12ffd19aba783/`).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`, `--platform windows`, task `p4-win-eng`
(domain `intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng`, SSH 127.0.0.1:26811).
Verbs used: `ssh`, `scp` (harness key, same options as the harness `scp_to_guest`), `control` read
(`ui.inspect`), `shot`, `click` (three: rail Assistant open, sheet expand, rail Assistant close). No
`run/accept/build/clean/stop/up/down`. No sign-in; the account chip, the account popover, "Try signing in
again" and the Tickets `Sign in` button were never clicked; nothing typed anywhere; Connections / key field
never opened; no secret read or printed. No other VM touched (`b4lnx-blind`, `b4win-blind` stayed `paused`).

## 0. Host package + VNC port + clock

```
cd <PKG_DIR> && sha256sum -c SHA256SUMS
intcad-0.1.4-linux-x86_64.deb: OK
intcad-0.1.4-linux-x86_64.tar.gz: OK
intcad-0.1.4-windows-x64.msi: OK        EXIT=0
```
MSI `819e43c65b367b85ca456c7da04010ab29acc047d530c589cb404fceb9c04430` (= dispatch), 156,787,436 B.

VNC port: `meta.json` **5912**, `virsh dumpxml` **5912** — agree; not edited (5912 → 5912).

Clock: guest `2026-12-19 00:30:14Z` vs host `00:30:13Z`; end guest `00:39:33Z` vs host `00:39:35Z`.
**Agree within seconds.**

## 1. Pre-state (R8 running, signed out)

- `intcad.exe` pid 980 `--control 7878 --sample`, R8 binary `5B4DABFA…9A4D4555`; `Sample Plate` open,
  Assistant closed, `dialog null`.
- Screenshot 00: chip **`Signing in…`**; the account popover open — "Intcad account / ✓ Browser · 2 Confirm
  · 3 Done / **The code expired before sign-in finished.** / `Try signing in again`". Not acted on; it went
  away when the app was stopped.
- Edge: 8 `msedge` processes (no window visible in the screenshot). Closed with
  `Get-Process msedge | Stop-Process -Force` → 0 processes. Nothing typed into it. Edge may offer to restore
  its pages the next time it is opened.
- Home dirs: `.cua-driver, Contacts, Desktop, Documents, Downloads, Favorites, Links, Music, OneDrive,
  P4-R1-Windows-Box, Pictures, R4-archive, R5-archive, R6-archive, R7-archive, Saved Games, Searches, Videos`
  — **no R8-era project folders** (`R2v2-Block`, `*-mastra-code-*`, `R3-Other*`, `A0*`: none).

## 2. Credential Manager counts (names and counts only)

Method as in R8: one-off task `IntcadCredList` (principal `intcad`, Interactive, `cmd /c cmdkey /list >
C:\intcad-e2e\cred-list.txt`), counted in the guest with ids masked, task and file deleted each time
(`task=False file=False`, verified again at the end).

| when (guest UTC) | total | `scope/…/operation/…` | `scope/…/lease/…` |
|---|---|---|---|
| before install, R8 running — 00:30:33 | **4** | **0** | **0** |
| R9 +2 min — 00:37:35 (process start 00:35:30) | **4** | **0** | **0** |

The same four names both times: `mastra/custom/CommandCode` (`SolidCraft agent chat` — the Assistant's
connection, still present), `login/commit` (Intcad account), `MicrosoftAccount:target=SSO_Pop_<id>` and
`WindowsLive:target=virtualapp/didlogical` (both Windows', not Intcad's). So Intcad holds **2** entries; no
session, identity, install, provider or index entries exist. (R8 at +5 min yesterday: 242 total, 89
operation, 105 lease — the store was emptied between that run and this one, not by me.)

No +5 min count was taken (the R9 override asks for before and +2 min only).

## 3. Stop, move, upgrade, relaunch

```
Get-Process intcad | Stop-Process -Force        # pid 980 gone; nothing left under \Intcad\
Get-Process msedge | Stop-Process -Force        # 8 → 0
New-Item -ItemType Directory C:\Users\intcad\R8-archive      # created, EMPTY — nothing matched to move
scp <PKG_DIR>/intcad-0.1.4-windows-x64.msi → C:/intcad-e2e/dist/intcad-0.1.4-windows-x64.msi   # EXIT=0
Get-FileHash …msi → 819E43C65B367B85CA456C7DA04010AB29ACC047D530C589CB404FCEB9C04430 (match), 156787436 B
Start-Process msiexec /i C:\intcad-e2e\dist\intcad-0.1.4-windows-x64.msi /qn INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\r9-msi.log -Wait
  # msiexec exit 0   (host 00:31:01 → 00:35:20, no uninstall)
  # log: "Product: Intcad -- Installation completed successfully." / "Installation success or error status: 0."
Start-ScheduledTask -TaskName IntcadE2E          # LastTaskResult 0; pid 3120 started 00:35:30Z
```

**Folders moved: none.** `C:\Users\intcad\R8-archive` exists and is empty. Home dirs after: as before plus
`R8-archive`.

Installed files:

| file | SHA-256 | expected | result |
|---|---|---|---|
| `C:\Program Files\Intcad\intcad.exe` (FileVersion `0.1.4`, 248,732,160 B) | `1FD68F0640404B3DF1022CA58C8CC89F7DFCD40907A16AD13A37AD8C90BE578A` | `1fd68f06…90be578a` | **match** |
| `…\mastra-agent\agent.json` | `0B07B93803002F7D872C59EDAF06699A325FE5D0EE8E99AF73151D6B6A0F9653` | `0b07b938…6a0f9653` | **match** |
| `…\intcad-cli.exe` | `E4FB6BA66A25E421201BD0455B9741096F283B4CB8CAD216541200F4EA08742D` | none given | — |

Running: pid 3120 `"C:\Program Files\Intcad\intcad.exe" --control 7878 --sample`.
`control ui.inspect '{}'` → `"ok":true`, `documents 1`, `dialog null`. **Control channel answers: yes.**

## 4. Account chip timeline (R9, process start 00:35:30Z)

| when | chip | elsewhere | shot |
|---|---|---|---|
| +8 s (00:35:38) | not read (image not inspected) | — | 01 |
| +30 s (00:36:00) | person icon + **`Sign in`** | Tickets panel: "Sign in to make changes" + `Sign in` | 02 |
| +2 min (00:37:30) | person icon + **`Sign in`** | same | 03 |
| +4 min (00:39:30) | person icon + **`Sign in`** | same | 05, 06 |

**Signed out.** No `Checking…` at any reading from +30 s, no orange dot, no secure-storage / "restart
Intcad" message, no account popover (the expired-code prompt did not come back). **No restart was needed or
done.** No formal +5 min reading (not asked for in the R9 override).

## 5. Other read-only facts

- **Recovery dialog:** none (`dialog null`, `Sample Plate`). Nothing clicked.
- **Assistant header:** opened once; after ~90 s expanded header **`Using CommandCode`** › **`Ready`**, model
  `DeepSeek V4.1 Fla…`, mode `Build`, empty conversation. Closed with the rail button
  (`assistant.open false`).
- **Tickets entry:** visible in the right rail; the rail panel was already open on Tickets at launch
  (restored state, as in R6–R8): "Sign in to make changes / Sign in", "Open a project folder to use Work
  Items.", `+ New Work Item`. Left as found.

## 6. End state

App running (pid 3120), `Sample Plate`, Assistant closed, no dialog, account popover closed, chip `Sign in`,
Tickets rail panel open as launched, Edge closed. `IntcadCredList` task and `cred-list.txt` deleted.

## Screenshots

`/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/`
- `r9-prov-p4-win-eng-00.png` — before: R8, chip `Signing in…`, popover "The code expired before sign-in finished."
- `-01` — R9 +8 s (not inspected)
- `-02` — +30 s: chip `Sign in`
- `-03` — +2 min: chip `Sign in`
- `-04` — Assistant after ~90 s, before expanding (not inspected)
- `-05` — expanded: `Using CommandCode` / `Ready`
- `-06` — final: Assistant closed, chip `Sign in`

## Notes / unexpected

- Credential Manager is down to 4 entries (2 Intcad) before the install — far below R8's 242; it was already
  like that when I arrived.
- No R8-era project folders existed, so nothing was moved; `R8-archive` is empty.
- Edge was force-closed from ssh (its windows cannot be closed gracefully from the service session).
- `ui.agent_chat` not called this time (it refused with `AuthUnavailable` while signed out under R8).
- `C:\intcad-e2e\run` still absent. `ui.help about` not run.

**READY for an acceptance run:** NO — R9 is installed, running and the correct build, but the app is
**signed out; it needs the owner's sign-in.**
