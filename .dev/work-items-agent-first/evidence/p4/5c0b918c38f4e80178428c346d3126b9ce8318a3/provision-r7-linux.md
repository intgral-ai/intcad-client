# Plan 4 R7 — Linux provisioning (`p4-lnx-eng` only)

Date: 2026-12-18, host 08:14–08:17 UTC (guest clock read 04:47–04:49 UTC, see "Clock"). Package source `develop`
`5c0b918c38f4e80178428c346d3126b9ce8318a3`
(`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/5c0b918c38f4e80178428c346d3126b9ce8318a3/`).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (`9d647860`, dirty files 0), task `p4-lnx-eng`
(domain `intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng`, SSH 127.0.0.1:23059).
Used: `status`, `ssh`, plain `scp` with the harness key (the harness has no `scp` verb), `control ui.inspect`
(read), `shot`, `click` (3 clicks: Assistant rail icon, sheet expand `>`, Assistant rail icon). No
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
VNC: meta.json `vnc_port` **5901**, `virsh -c qemu:///session dumpxml` `<graphics type='vnc' port='5901' …>` →
**match, no edit (5901 → 5901)**.

## 1. Pre-state
R6 installed (`Version: 0.1.4-1`, `/usr/bin/intcad` `ec5b1f74…838f`); unit `intcad-e2e` `active`, PID 3564
`/usr/bin/intcad --control 7878 --sample`. Screen (`r7-prov-p4-lnx-eng-01.png`): R6 project `R2v2 Block` open,
Assistant open with a stopped turn (`Using CommandCode` / `Ready`), Work Items panel showing the goal
“Make this block meet both requirements — Stopped”, account chip `L` + `933`.

## 2. Stop, move folders, install
```
systemctl --user stop intcad-e2e.service        # EXIT=0; pgrep intcad → none
mkdir -p ~/R6-archive && mv "$HOME/R2v2 Block" "$HOME/R6-archive/R2v2 Block"   # EXIT=0
scp <PKG_DIR>/intcad-0.1.4-linux-x86_64.deb intcad@127.0.0.1:/home/intcad/     # EXIT=0
sha256sum ~/intcad-0.1.4-linux-x86_64.deb       # 765778155ab1ca7e3a740f8b5c1f30fc438efa08b76b0349d6ad43ff4f89ae73 (matches)
printf 'intcad' | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive \
  apt-get install -y ./intcad-0.1.4-linux-x86_64.deb                           # EXIT=0
cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &
```
- **Folders moved (app closed):** `/home/intcad/R2v2 Block` → `/home/intcad/R6-archive/R2v2 Block` (it held
  `.git`, `.intcad`, `R2v2 Block.sc`, `.sc.bak`, `.~R2v2 Block.sc.lock`, `design-intent.md`, `requirements.md`).
  `R2v2 Block-mastra-code-*`, `R3-Other`, `A0*`: absent. Untouched: `R1 Linux Box`, `R2 Linux Block`,
  `R4-archive`, `R5-archive`. Final home: `R1 Linux Box`, `R2 Linux Block`, `R4-archive`, `R5-archive`,
  `R6-archive` + standard entries.
- `dpkg -s intcad` → `Status: install ok installed`, `Version: 0.1.4-1`
- `/usr/bin/intcad` `17e98e944a1e716dd8cedd96f767598b90c256db0f34a6ccb370f6bf47406c50` — **matches expected**
- `/usr/lib/intcad/mastra-agent/agent.json` `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`
  — **matches expected**
- `/usr/bin/intcad-cli` `d69619602cbf7a6d75909ad007a909506d7505d202afda5514b6b1601c5c4156` (no expected value
  given); `intcad --version` → `intcad 0.1.4`; `intcad-cli --version` → `intcad-cli 0.1.4`

## 3. After relaunch
- Unit `intcad-e2e` `active`, PID 92097 `/usr/bin/intcad --control 7878 --sample`, `/proc/92097/exe`
  `17e98e94…6c50` (matches).
- `control ui.inspect '{}'` → `{"id":1,"ok":true,…}` on the first try (5 s after launch): adapter
  `Vulkan · llvmpipe (LLVM 20.1.2, 256 bits)`, `documents 1`, `dialog null`, assistant `host available, open false`.
- App log, this launch (account/storage lines, complete): `account: local restart candidate stays signed out
  until its bounded online check finishes` → `solidcraft: control server listening on 127.0.0.1:7878 …` →
  `account: authenticated commit authority installed for the verified session`. No “identity storage could not
  be used”, no “secure storage” line.
- **Account chip: signed in** — `L` avatar + `933` (credits). No “Checking…” seen in the first screenshot
  (~20 s after launch). Menu not opened.
- **Recovery dialog:** none appeared. Nothing clicked.
- **Document:** `Sample Plate` (the `--sample` design), one tab.
- **Assistant header (opened once):** collapsed sheet `Mastra  Ready`; expanded header **`Using CommandCode`**
  / **`Ready`**, model `DeepSeek V4.1 Fla…`, empty conversation (“Assistant”). No “Sign in to use Chat.” bar.
  No Connections/key field opened. Closed again (`ui.inspect`: `open false`, `dialog null`).
- **Tickets entry:** visible in the right rail, selected; the Work Items panel is open on launch (saved
  right-rail state, same as R5/R6): “Open a project folder to use Work Items.” + `Create a project for this
  design` (not clicked).

## 4. Keyring (names only; no secret read or printed)
- `collection/login` exists, **`Locked b false`** before the launch and after it (no Unlock call was needed).
- 47 items (`busctl` labels; ids masked). Service `SolidCraft agent chat`: **`mastra/custom/CommandCode`** (1).
  Service `Intcad account [https://api-production-02512b4a.up.railway.app]` (46): `account/id`,
  `auth/product_session`, `auth/session_binding`, `credentials/index/head`,
  `credentials/index/chunk/0..3`, `install/credential`, `install/id`, `login/commit`, `provider/access_token`,
  `provider/account`, `identity/<id>/session/active`, `…/session/commit`, `…/session/owned`,
  `…/session/22/access`, `…/session/22/meta`, `…/session/22/refresh`,
  9 × `scope/<id>/lease/grant_<id>/proof`, 9 × `scope/<id>/operation/op_<id>/proof`,
  9 × `scope/<id>/operation/op_<id>/settlement`.
- File structure (guest `krcheck.py`, summary mode, prints counts only): `login.keyring` 37042 B, 1275 lines,
  47 items, `DAMAGED items: []` (no multi-line secret, no stray line). Same size after the launch.
- **Unexpected, not fixed:**
  1. `gnome-keyring-daemon` still logs `keyring was in an invalid or unrecognized format:
     /home/intcad/.local/share/keyrings/login.keyring` — 2–4 lines roughly every 4 minutes of guest time since
     02:27 guest time today, and 4 more in the 4 minutes around this launch. The collection is nevertheless
     loaded, unlocked and complete, and the file parses clean.
  2. The daemon crashed once before this job started: guest 04:42:38–40 (≈ host 08:10, right after the resume)
     `g_variant_new: expected GVariant of type 'v' but received value has type '(null)'` →
     `gnome-keyring-daemon.service: Main process exited, code=dumped, status=5/TRAP`; systemd restarted it
     (PID 86847, plus a D-Bus-activated PID 86846 `--components=secrets`). The restarted daemon loaded the
     login collection with all items, unlocked.
  Whether the file loads after a cold boot was not tested.

## 5. Clock
Host `2026-12-18T08:16:56Z`, guest `2026-12-18T04:49:37Z` (same SSH call) → **guest is 3 h 27 m 19 s behind;
does NOT agree within a minute.** Same offset at the start (host 08:14:34 / guest 04:47:18). Guest
`timedatectl`: `System clock synchronized: yes`, `NTP service: active` (`systemd-timesyncd` active) — it has
not corrected the jump. Clock not changed. The account session still verified with this offset.

## Screenshots
`/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng/20261215T052324Z-3499022/screenshots/`
- `r7-prov-p4-lnx-eng-01.png` — pre-state (R6, `R2v2 Block`, Assistant open, stopped goal)
- `r7-prov-p4-lnx-eng-02.png` — after relaunch (Sample Plate, chip `L 933`, no dialog)
- `r7-prov-p4-lnx-eng-03.png` — Assistant sheet `Mastra  Ready`
- `r7-prov-p4-lnx-eng-04.png` — expanded: `Using CommandCode` / `Ready`
- `r7-prov-p4-lnx-eng-05.png` — final, Assistant closed

## State left
VM running; app running (R7, unit active) with `Sample Plate`, Assistant closed, no dialog, Work Items panel
open (saved state). Host state edited: none.

**Result:** install READY. Open points for the controller: guest clock 3 h 27 m behind host; keyring daemon
"invalid format" log noise and one crash-restart after the resume.
