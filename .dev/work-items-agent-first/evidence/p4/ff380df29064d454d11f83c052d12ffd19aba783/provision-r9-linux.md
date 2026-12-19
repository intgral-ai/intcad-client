# Plan 4 R9 — Linux provisioning (`p4-lnx-eng` only)

Date: 2026-12-19, 00:30–00:37 UTC (host and guest clocks agree). Package source `develop`
`ff380df29064d454d11f83c052d12ffd19aba783`
(`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/ff380df29064d454d11f83c052d12ffd19aba783/`).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (`9d647860`, dirty files 0), task `p4-lnx-eng`
(domain `intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng`, SSH 127.0.0.1:23059).
Used: `status`, `ssh`, plain `scp` with the harness key (no `scp` verb), `control ui.inspect` (read), `shot`,
`click` (2, both misdirected — see "Unexpected" 1), then guest `xdotool` for GUI input (as R6 did). No
`run/accept/build/up/stop/clean`, no sign-in, no account menu, no Connections/key field, no preference changed,
no keyring file edited, no clock change. No other VM touched (`b4lnx-blind`, `b4win-blind` stayed `paused`;
`p4-win-eng` untouched).

## 0. Host package + VNC port
```
cd <PKG_DIR> && sha256sum -c SHA256SUMS
intcad-0.1.4-linux-x86_64.deb: OK
intcad-0.1.4-linux-x86_64.tar.gz: OK
intcad-0.1.4-windows-x64.msi: OK          EXIT=0
```
VNC: meta.json `vnc_port` **5901**, `virsh -c qemu:///session dumpxml` `port='5901'` → **match, no edit
(5901 → 5901)**.

## 1. Pre-state (R8)
`Version: 0.1.4-1`, `/usr/bin/intcad` `6f63537e…870f` (R8); unit `intcad-e2e` `active`, PID 1001368. Screen
(`r9-prov-p4-lnx-eng-01.png`): **only `Sample Plate` was open** (one tab; no `A03-Decision` copy, no project),
Assistant closed, Work Items panel “Open a project folder to use Work Items.”, chip `L` + `762`, no dialog.

Keyring before (names only, read from the file with the guest `krcheck.py`; D-Bus used only for `Locked` and
the item count): `collection/login` `Locked b false`; **31 items**; file 24000 B, 843 lines,
`DAMAGED items: []`.
- `mastra/custom/CommandCode` @ `SolidCraft agent chat` (1)
- service `Intcad account [https://api-production-02512b4a.up.railway.app]` (30): `account/id`,
  `auth/product_session`, `auth/session_binding`, `credentials/index/head`, 2 × `credentials/index/chunk/N`,
  `identity/<id>/session/{active,commit,owned}`, `identity/<id>/session/N/{access,meta,refresh}`,
  `install/credential`, `install/id`, `login/commit`, `provider/access_token`, `provider/account`,
  7 × `scope/<id>/operation/op_<id>/proof`, 6 × `scope/<id>/operation/op_<id>/settlement`.
  `scope/…/lease/…`: 0.

## 2. Stop, move folders, install
```
systemctl --user stop intcad-e2e.service        # EXIT=0; pgrep intcad → none
mkdir -p ~/R8-archive; mv "<each>" "R8-archive/<each>"                         # EXIT=0 ×10
scp <PKG_DIR>/intcad-0.1.4-linux-x86_64.deb intcad@127.0.0.1:/home/intcad/     # EXIT=0
sha256sum ~/intcad-0.1.4-linux-x86_64.deb       # 4ffe81167b9ea8ed85bc4d8136fc858c1650c3dc6735dadeb3e58fe74b53bde8 (matches)
printf 'intcad' | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive \
  apt-get install -y ./intcad-0.1.4-linux-x86_64.deb    # EXIT=0 "Unpacking intcad (0.1.4-1) over (0.1.4-1) … Setting up"
cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &         # launched 00:31:27 UTC
```
- **Folders moved (app closed) → `/home/intcad/R8-archive/` (10; `R8-archive` did not exist before):**
  `A02-Envelope`, `A02-Envelope-mastra-code-1-19-1`, `A03-Decision`, `A03-Decision-mastra-code-1-19-1`,
  `A03-NoReq`, `A03-Uncovered`, `A03-Uncovered-mastra-code-1-19-1`, `R2v2 Block`,
  `R2v2 Block-mastra-code-1-19-1`, `R3-Other` (all mtime 2026-12-18 22:38–23:27).
  Untouched: `R1 Linux Box`, `R2 Linux Block` (both 2026-12-15), `R4-archive` … `R7-archive`. Home now:
  `R1 Linux Box`, `R2 Linux Block`, `R4-archive`, `R5-archive`, `R6-archive`, `R7-archive`, `R8-archive` +
  standard entries.
- `dpkg -s intcad` → `Status: install ok installed`, `Version: 0.1.4-1`
- `/usr/bin/intcad` `175aec3177ab7639edaa50dfe2099ec6db469f37630ba16005e6d49d2b69396d` — **matches expected**
- `/usr/lib/intcad/mastra-agent/agent.json` `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`
  — **matches expected**
- `/usr/bin/intcad-cli` `d51faae4ff31805488a6ddfd7f8d2fc70ccfcc0ec2f0d31e271e3931e63137a2` (no expected value
  given); `intcad --version` → `intcad 0.1.4`; `intcad-cli --version` → `intcad-cli 0.1.4`

## 3. After relaunch
- Unit `intcad-e2e` `active`, PID 1039772 `/usr/bin/intcad --control 7878 --sample`, `/proc/1039772/exe`
  `175aec31…396d` (matches).
- `control ui.inspect '{}'` → `"ok":true` on the first try (~5 s after launch) and again at +5 min:
  `documents 1`, `dialog null`, assistant `open false`.
- App log, this launch (complete): `account: local restart candidate stays signed out until its bounded online
  check finishes` → graphics/control-server lines → `account: authenticated commit authority installed for the
  verified session` → `GPU tessellation ready`. No “removed … stored credentials” line (nothing to sweep), no
  “identity storage could not be used”, no secure-storage message in the log or on screen.
- **Account chip** (launch 00:31:27):
  - **+30 s** (00:31:57, `-02`): **signed in — `L` avatar + `762`**
  - **+2 min** (00:33:28, `-09`): **`L` + `762`**
  - **+5 min** (00:36:30, `-10`): **`L` + `762`**
  No “Checking…”, no secure-storage/restart message, so no restart. Menu not opened.
- **Recovery dialog:** none. Nothing clicked.
- **Document:** `Sample Plate`, one tab.
- **Assistant header (opened once, xdotool):** collapsed sheet `Mastra  Ready` (`-05`, `-06`); expanded
  **`Using CommandCode`** / **`Ready`**, model `DeepSeek V4.1 Fla…`, empty conversation (`-07`). No sign-in
  bar. No Connections/key field opened. Closed again (`open false`).
- **Tickets entry:** visible in the right rail, selected; Work Items panel open on launch (saved rail state,
  as R5–R8): “Open a project folder to use Work Items.” + `Create a project for this design` (not clicked).

## 4. Keyring after (names only)
`collection/login` `Locked b false` (no Unlock call needed); **31 items** at +2 min and +5 min — identical to
the pre-state list in §1 (file still 24000 B, 843 lines, `DAMAGED items: []`). `mastra/custom/CommandCode`
**present**; 7 operation proofs, 6 settlements, 0 lease items.

## 5. Clock
Host `2026-12-19T00:30:14Z` / guest `00:30:15Z`; host `00:36:30Z` / guest `00:36:30Z` → **agree within a
second**. Not changed.

## Unexpected
1. **Harness `click` did not move the pointer.** Two `click 1395 91` calls were delivered at the pointer's old
   position (540,606, over the model) instead: the first selected the plate's top face, the second changed the
   selection to the whole `Plate` body (`-03`, `-04`). The Assistant did not open. (R8 showed the same
   symptom once.) I switched to guest `xdotool mousemove` + `click`, which worked. Because of the selection
   the Assistant sheet showed a context row `Bodies 1 · Plate`; one xdotool click at (881,736) landed on empty
   space in that row with no effect. After closing the Assistant I cleared the selection with one click on
   empty canvas (600,260); final screen has nothing selected (`-08`). No design change, no undo entry made.
2. `gnome-keyring-daemon`: 24 core-dump restarts in the last 20 h (22 at R8 time), none during this job
   (daemon PIDs 1023093/1023096 unchanged). It still logs `keyring was in an invalid or unrecognized format`
   (6 lines in the 10 min before the install, 2 at 00:32:47 after the launch). Collection loaded, unlocked and
   complete throughout; file parses clean.
3. The dispatch expected a project (possibly an `A03-Decision` copy) to be open; the app was already showing
   only `Sample Plate`.

## Screenshots
`/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng/20261215T052324Z-3499022/screenshots/`
`r9-prov-p4-lnx-eng-01.png` pre-state · `-02` +30 s · `-03`/`-04` misdirected clicks (selection) · `-05`/`-06`
Assistant sheet `Mastra Ready` · `-07` expanded `Using CommandCode` / `Ready` · `-08` Assistant closed,
selection cleared · `-09` +2 min · `-10` +5 min, final.

## State left
VM running; app running (R9, unit active) with `Sample Plate`, nothing selected, Assistant closed, no dialog,
Work Items panel open (saved state). Host state edited: none.

**Result: READY.** Signed in, control channel answering, CommandCode connection Ready, keyring 31 items.
Controller note: use guest `xdotool` (or verify the pointer) rather than trusting harness `click` on this VM.
