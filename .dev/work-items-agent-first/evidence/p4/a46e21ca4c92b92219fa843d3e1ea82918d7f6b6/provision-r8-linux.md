# Plan 4 R8 — Linux provisioning (`p4-lnx-eng` only)

Date: 2026-12-18, 21:41–21:47 UTC (host and guest clocks agree). Package source `develop`
`a46e21ca4c92b92219fa843d3e1ea82918d7f6b6`
(`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/a46e21ca4c92b92219fa843d3e1ea82918d7f6b6/`).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (`9d647860`, dirty files 0), task `p4-lnx-eng`
(domain `intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng`, SSH 127.0.0.1:23059).
Used: `status`, `ssh`, plain `scp` with the harness key (no `scp` verb), `control ui.inspect` (read), `shot`,
`click` (5 clicks, see §3). No `run/accept/build/up/stop/clean`, no sign-in, no account menu, no
Connections/key field, no preference changed, no keyring file edited, no clock change, no app restart beyond
the one relaunch. No other VM touched (`b4lnx-blind`, `b4win-blind` stayed `paused`; `p4-win-eng` untouched).

## 0. Host package + VNC port
```
cd <PKG_DIR> && sha256sum -c SHA256SUMS
intcad-0.1.4-linux-x86_64.deb: OK
intcad-0.1.4-linux-x86_64.tar.gz: OK
intcad-0.1.4-windows-x64.msi: OK          EXIT=0
```
VNC: meta.json `vnc_port` **5901**, `virsh -c qemu:///session dumpxml` `port='5901'` → **match, no edit
(5901 → 5901)**.

## 1. Pre-state (R7)
`Version: 0.1.4-1`, `/usr/bin/intcad` `17e98e94…6c50` (R7); unit `intcad-e2e` `active`, PID 92097. Screen
(`r8-prov-p4-lnx-eng-01.png`): three `R2v2 Block` tabs, Assistant open (`Using CommandCode` / `Ready`), Work
Items goal G01 “Make this block meet both requirements — Stopped”, toast “Recorded locally.”, chip `L` + `875`.

Keyring before (names only): `collection/login` `Locked b false`; **187 items**; file 150623 B, 5055 lines,
`DAMAGED items: []`.
- `mastra/custom/CommandCode` @ `SolidCraft agent chat` (1)
- service `Intcad account [https://api-production-02512b4a.up.railway.app]`: `account/id`,
  `auth/product_session`, `auth/session_binding`, `credentials/index/head`, `credentials/index/chunk/0..21`
  (22), `identity/<id>/session/{active,commit,owned}`, `identity/<id>/session/222/{access,meta,refresh}`,
  `install/credential`, `install/id`, `login/commit`, `provider/access_token`, `provider/account`,
  50 × `scope/<id>/lease/grant_<id>/proof`, 50 × `scope/<id>/operation/op_<id>/proof`,
  48 × `scope/<id>/operation/op_<id>/settlement` (186 labels read; the 187th read failed, see "Unexpected" 1).

## 2. Stop, move folders, install
```
systemctl --user stop intcad-e2e.service        # EXIT=0; pgrep intcad → none
mkdir -p ~/R7-archive; mv "<each>" "R7-archive/<each>"                         # EXIT=0 ×3
scp <PKG_DIR>/intcad-0.1.4-linux-x86_64.deb intcad@127.0.0.1:/home/intcad/     # EXIT=0
sha256sum ~/intcad-0.1.4-linux-x86_64.deb       # 71ee3d0a54ef6a8bf9e100d5f9b1930872e3618b033999b190653cd3adfb9afb (matches)
printf 'intcad' | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive \
  apt-get install -y ./intcad-0.1.4-linux-x86_64.deb    # EXIT=0 "Unpacking intcad (0.1.4-1) over (0.1.4-1) … Setting up"
cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &         # launched 21:42:11 UTC
```
- **Folders moved (app closed) → `/home/intcad/R7-archive/`:** `R2v2 Block`, `R2v2 Block-mastra-code-1-19-1`,
  `R2v2 Block-mastra-code-1-19-1-2`. `R3-Other`, `A0*`: absent. Home now: `R1 Linux Box`, `R2 Linux Block`,
  `R4-archive`, `R5-archive`, `R6-archive`, `R7-archive` + standard entries.
- `dpkg -s intcad` → `Status: install ok installed`, `Version: 0.1.4-1`
- `/usr/bin/intcad` `6f63537e2cdb74af07cf9a57f60ea28b020e2ace29fa98b2dcfd20948919870f` — **matches expected**
- `/usr/lib/intcad/mastra-agent/agent.json` `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`
  — **matches expected**
- `/usr/bin/intcad-cli` `245e677dad5a65df8aac3da0f0e73c73ed748b4449c360d84459357e7dfcbe5c` (no expected value
  given); `intcad --version` → `intcad 0.1.4`; `intcad-cli --version` → `intcad-cli 0.1.4`

## 3. After relaunch
- Unit `intcad-e2e` `active`, PID 869296 `/usr/bin/intcad --control 7878 --sample`, `/proc/869296/exe`
  `6f63537e…870f` (matches).
- `control ui.inspect '{}'` → `"ok":true` on the first try (~5 s after launch) and again at +5 min:
  `documents 1`, `dialog null`, assistant `open false`.
- App log, this launch (complete): `account: local restart candidate stays signed out until its bounded online
  check finishes` → graphics/control-server lines → `account: removed 64 stored credentials of finished
  operations` → `account: authenticated commit authority installed for the verified session` → `work items:
  new window generation (account changed; a session was not bound)` → `account: removed 64 stored credentials
  of finished operations` → `account: removed 14 stored credentials of finished operations`. No “identity
  storage could not be used”, no secure-storage message in the log or on screen.
- **Account chip** (launch 21:42:11):
  - +15 s / **+20 s** (21:42:26 / 21:42:31, `-02`, `-03`): **signed in — `L` avatar + `824`**
  - **+2 min** (21:44:16, `-08`): **`L` + `824`**
  - **+5 min** (21:47:15, `-09`): **`L` + `824`**
  No “Checking…”, no secure-storage/restart message, so no restart was done. Menu not opened.
- **Recovery dialog:** none. Nothing clicked.
- **Document:** `Sample Plate`, one tab.
- **Assistant header (opened once):** collapsed sheet `Mastra  Ready` (`-06`); expanded **`Using CommandCode`**
  / **`Ready`**, model `DeepSeek V4.1 Fla…`, empty conversation (`-07`). No sign-in bar. No Connections/key
  field opened. Closed again (`open false`).
  Clicks: the first Assistant-icon click (21:42:4x) did not register, so the following expand click at
  (881,736) landed on empty canvas with no visible effect (`-04`, `-05`); then Assistant icon, expand `>`,
  Assistant icon worked.
- **Tickets entry:** visible in the right rail, selected; Work Items panel open on launch (saved rail state,
  as R5–R7): “Open a project folder to use Work Items.” + `Create a project for this design` (not clicked).

## 4. Keyring after (names only; no secret read or printed)
`collection/login` `Locked b false` (no Unlock call needed); **24 items** at +2 min and +5 min (187 → 24; the
app log's 64 + 64 + 14 = 142 removed, plus the index shrinking from 22 chunks to 1). File 18433 B, 654 lines,
`DAMAGED items: []`.
- `mastra/custom/CommandCode` @ `SolidCraft agent chat` (1) — **present**
- service `Intcad account […]` (23): `account/id`, `auth/product_session`, `auth/session_binding`,
  `credentials/index/head`, `credentials/index/chunk/0`, `identity/<id>/session/{active,commit,owned}`,
  `identity/<id>/session/223/{access,meta,refresh}`, `install/credential`, `install/id`, `login/commit`,
  `provider/access_token`, `provider/account`, 4 × `scope/<id>/operation/op_<id>/proof`,
  3 × `scope/<id>/operation/op_<id>/settlement`. `scope/…/lease/…`: 0.
(After-names were read from the file with the guest `krcheck.py`, not item-by-item over D-Bus, see below.)

## 5. Clock
Host `2026-12-18T21:41:06Z` / guest `21:41:07Z`; host `21:47:14Z` / guest `21:47:15Z` → **agree within a
second** (the R7 3 h 27 m offset is gone). `System clock synchronized: yes`. Not changed by me.

## Unexpected
1. **`gnome-keyring-daemon` crashed while I listed the pre-state item labels** (187 `busctl get-property`
   calls in a row, R7 app still running): 21:41:10–11 `Message recipient disconnected from message bus without
   replying` → `gnome-keyring-daemon.service: Failed with result 'core-dump'`, `restart counter is at 22`.
   It was the 22nd such crash in the last 20 h (earlier today: 16:14, 16:35, 16:39, 17:09, 20:24, 20:27, 21:31),
   so it also crashes without my query. systemd restarted it (PIDs 868606/868608); the collection came back
   unlocked with all items and the app verified its session afterwards. No crash from 21:41:30 to 21:47.
2. The daemon still logs `keyring was in an invalid or unrecognized format: …/login.keyring` (6 lines in the
   10 min before the install; 4 lines at 21:43:53–54 while the app was rewriting the file; 0 after 21:44:20).
   The file parses clean each time I checked.
3. Credits chip read `875` under R7 before the stop and `824` after the R8 relaunch. Not investigated.
4. One click did not register (see §3).

## Screenshots
`/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng/20261215T052324Z-3499022/screenshots/`
`r8-prov-p4-lnx-eng-01.png` pre-state · `-02` +15 s · `-03` +20 s · `-04`/`-05` missed clicks (no change) ·
`-06` Assistant sheet `Mastra Ready` · `-07` expanded `Using CommandCode` / `Ready` · `-08` +2 min, Assistant
closed · `-09` +5 min, final.

## State left
VM running; app running (R8, unit active) with `Sample Plate`, Assistant closed, no dialog, Work Items panel
open (saved state). Host state edited: none.

**Result: READY.** Signed in, control channel answering, CommandCode connection Ready, keyring swept to 24 items.
