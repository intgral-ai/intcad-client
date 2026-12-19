# Plan 4 R7 — Windows provisioning (`p4-win-eng` only)

Date: 2026-12-18, host UTC 08:14–08:25. Package source `develop`
`5c0b918c38f4e80178428c346d3126b9ce8318a3`
(`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/5c0b918c38f4e80178428c346d3126b9ce8318a3/`).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (clean at `9d647860`), `--platform windows`,
task `p4-win-eng` (domain `intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng`, SSH 127.0.0.1:26811).
Verbs used: `status`, `ssh`, `scp` (harness key, same options as the harness `scp_to_guest`), `control`
reads (`ui.inspect`, `ui.rects`, `ui.agent_chat`), `shot`, `click`, `key`. No
`run/accept/build/clean/stop/up/down`. No sign-in, account menu never opened, Connections / key field never
opened, no preference changed. No other VM touched: `b4lnx-blind` and `b4win-blind` stayed `paused`
(`virsh list --all`, read only).

## 0. Host package + VNC port

```
cd <PKG_DIR> && sha256sum -c SHA256SUMS
intcad-0.1.4-linux-x86_64.deb: OK
intcad-0.1.4-linux-x86_64.tar.gz: OK
intcad-0.1.4-windows-x64.msi: OK        EXIT=0
```
MSI `d95d4c4839fa4d2a32fb6107e5ebd8ed68f5ebedfe4eb520b086c8d6770a57ec` (= dispatch), 156,664,556 B.

VNC port: `meta.json` `vnc_port` **5912**, `virsh -c qemu:///session dumpxml` `<graphics type='vnc'
port='5912'>` — they agree; **`meta.json` not edited (5912 → 5912)**.

## 1. Pre-state (app still running from R6)

- `intcad.exe` pid 7660 `--control 7878 --sample`, R6 binary `6BBEBA3C…2DB160`; project `R2v2-Block` open,
  Assistant open (`Using CommandCode` / `Ready`), Tickets panel showing the goal "Make this block meet both
  requirements — Stopped, 0/2 requirements met", account chip `L 933` (screenshot 00).
- Home dirs: `.cua-driver, Contacts, Desktop, Documents, Downloads, Favorites, Links, Music, OneDrive,
  P4-R1-Windows-Box, Pictures, R2v2-Block, R4-archive, R5-archive, Saved Games, Searches, Videos`.
- **Clock:** guest `2026-12-18 04:47:40Z` vs host `2026-12-18T08:14:54Z` — guest **3 h 27 min behind**
  (ticking, taskbar "4:48 AM"). Not changed by me.

## 2. Stop, move, upgrade, relaunch

```
Get-Process intcad | Stop-Process -Force          # pid 7660 gone; its node child gone; nothing left under \Intcad\
New-Item -ItemType Directory C:\Users\intcad\R6-archive
Move-Item C:\Users\intcad\R2v2-Block C:\Users\intcad\R6-archive\R2v2-Block     # ok=True
scp <PKG_DIR>/intcad-0.1.4-windows-x64.msi → C:/intcad-e2e/dist/intcad-0.1.4-windows-x64.msi   # EXIT=0
Get-FileHash …msi  → D95D4C4839FA4D2A32FB6107E5EBD8ED68F5EBEDFE4EB520B086C8D6770A57EC  (match), 156664556 B
Start-Process msiexec /i C:\intcad-e2e\dist\intcad-0.1.4-windows-x64.msi /qn INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\r7-msi.log -Wait
  # msiexec exit 0   (host 08:16:02 → 08:20:24, no uninstall)
  # log: "Product: Intcad -- Installation completed successfully." / "Installation success or error status: 0."
Start-ScheduledTask -TaskName IntcadE2E            # LastTaskResult 0
```

Folders moved (app closed): `C:\Users\intcad\R2v2-Block` → `C:\Users\intcad\R6-archive\R2v2-Block`
(contents `.git, .intcad, .~R2v2-Block.sc.lock, design-intent.md, R2v2-Block.sc, R2v2-Block.sc.bak,
requirements.md` — the stale `.sc.lock` from the killed app moved with it). `R3-Other*`, `A0*`: none
present. Untouched: `P4-R1-Windows-Box`, `R4-archive`, `R5-archive`. Home dirs after: `…, P4-R1-Windows-Box,
Pictures, R4-archive, R5-archive, R6-archive, …` (no `R2v2-Block`).

Installed files:

| file | SHA-256 | expected | result |
|---|---|---|---|
| `C:\Program Files\Intcad\intcad.exe` (FileVersion `0.1.4`, 247,635,456 B) | `A60407F45E59DCDEB566B481C62C39C3673BE1D0E3378112F6278B28912A6355` | `a60407f4…912a6355` | **match** |
| `…\mastra-agent\agent.json` | `0B07B93803002F7D872C59EDAF06699A325FE5D0EE8E99AF73151D6B6A0F9653` | `0b07b938…6a0f9653` | **match** |
| `…\intcad-cli.exe` | `82AE68607E5625FD95DD2E8E2625BB9DDAAD944CDAAD7F9196661A00D6B6FA91` | none given | — |

Running: pid 2520 `"C:\Program Files\Intcad\intcad.exe" --control 7878 --sample`.
`control ui.inspect '{}'` → `{"id":1,"ok":true,…}` (adapter `Dx12 · Microsoft Basic Render Driver`,
`documents 1`, `dialog null`). **Control channel answers: yes.**

## 3. Read-only facts after relaunch

- **Recovery dialog:** none appeared (`dialog null`; app opened `Sample Plate`). Nothing clicked.
- **Account chip:** signed in — `L` avatar + credits. `933` at launch, `932` → `927` → `924` over the next
  ~3 min while the Assistant was open. No `Checking…`, no signed-out state. `ui.agent_chat` agent login
  `signed_in`. Identity not recorded (menu not opened).
- **Assistant header:** opened once from the rail; sheet showed `Mastra  Starting…` (~55 s incl. wait), then
  expanded header **`Using CommandCode`** › **`Ready`**, model `DeepSeek V4.1 Fla…` (`ui.agent_chat`: model
  `mastracode/commandcode/deepseek/deepseek-v4.1-flash`, connect `connected true`, `problem null`), empty
  conversation (`items 0`). Then **closed** with the rail Assistant button (`assistant.open false`).
- **Tickets entry:** visible in the right rail. As in R6, the **right rail panel was already open at
  launch** on Tickets ("Work Items / Open a project folder to use Work Items. / Create a project for this
  design / + New Work Item") — restored state, not opened by me; left as found.
- **Clock after the install:** guest `2026-12-18 08:20:56Z` vs host `08:20:57Z`; again guest `08:25:11Z` vs
  host `08:25:12Z` — **agree within 1 s**. The guest corrected itself during the install window (the MSI log
  lines are stamped 08:20:23); I did not set it. `w32tm /query /status`: source `Local CMOS Clock`, last
  successful sync `unspecified`.

## 4. End state

App running (pid 2520), `Sample Plate` open, Assistant closed, no dialog, Tickets rail panel open (as
launched). Screenshot 06.

## Screenshots

`/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/`
- `r7-prov-p4-win-eng-00.png` — before: R6, `R2v2-Block`, Assistant open, goal Stopped, `L 933`, 4:48 AM
- `-01` — after relaunch: `Sample Plate`, `L 933`, Tickets panel open, 8:21 AM
- `-02` — Assistant sheet `Mastra  Starting…`
- `-03` — expanded: `Using CommandCode` / `Ready`, `L 932`
- `-04`, `-05` — same, `L 927` / `L 924` (close attempts that did not take)
- `-06` — final: Assistant closed, `L 924`

## Notes / unexpected

- **Guest clock was 3 h 27 min behind the host at the start** and corrected itself to within 1 s some time
  between 08:15 and 08:20 host time, with no action from me. The guest reports no time-sync source
  (`Local CMOS Clock`), so it may drift again after another suspend/resume.
- **Credits fell 933 → 924 in about 3 minutes with no prompt sent** from this VM (R6 saw the same kind of
  drop). The account may be in use elsewhere (e.g. the Linux VM); not investigated.
- Closing the Assistant took extra input: the first rail click at the same pointer position and an `esc`
  did nothing; a rail click after moving the pointer closed it. Two harness `key Escape` calls failed on the
  key name (not sent). One stray click landed on empty canvas at (400,600) — no selection, no dialog.
- Tickets right-rail panel open at launch (dispatch expected "not auto-opened"); same as R6 on this VM.
- `C:\intcad-e2e\run` still absent (no launcher app logs), as before.
- `ui.help about` not run (would open a dialog); build identified by the `intcad.exe` hash.

**READY for an acceptance run:** yes.
