# Plan 4 R6 — Windows provisioning (two VMs)

Date: 2026-12-17/18 (host Linux; guest clocks 2026-12-18 03:08–03:18). Package source `develop`
`7ef3ad24d43fcb6eac1f9da1e132ddef3eaa2d2f`
(`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/7ef3ad24d43fcb6eac1f9da1e132ddef3eaa2d2f/`).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (clean at `9d647860`), `--platform windows`.
Tasks only: `p4-win-eng` (SSH 127.0.0.1:26811) and `b4win-blind` (SSH 127.0.0.1:27332).
Verbs used: `status`, `up` (once, `b4win-blind` only, as the dispatch requires), `ssh`, `scp` (harness key),
`control` reads (`ui.inspect`, `ui.rects`, `ui.agent_chat`), `shot`, `click` (two per VM: rail Assistant, the
Assistant sheet's expand chevron). No `run/accept/build/clean/stop/down`, no sign-in, account menu never
opened, Connections/key field never opened, no preference changed, no Linux VM or other VM touched.

## 0. Host package + VNC port check

```
cd <PKG_DIR> && sha256sum -c SHA256SUMS
intcad-0.1.4-linux-x86_64.deb: OK
intcad-0.1.4-linux-x86_64.tar.gz: OK
intcad-0.1.4-windows-x64.msi: OK        EXIT=0
```
MSI `398934b839d69d9410e6a05524dc4aef8e2564ccd7ea42768ee38ddf0afd69c5` (= dispatch).

VNC port check against `virsh -c qemu:///session dumpxml <domain>` before any `shot`/`click`; **both were
stale and were fixed in the task's own `meta.json`** (only the `vnc_port` value edited; `status` then
reports the new port):

| task | meta.json before | dumpxml | meta.json after |
|---|---|---|---|
| `p4-win-eng` | 5911 | 5912 | **5912** |
| `b4win-blind` | 5906 (domain shut off, port `-1`) | 5902 after `up` | **5902** |

`b4win-blind` was shut off; started with `E --source … --platform windows --task b4win-blind up`
("starting existing VM"). `up` did **not** rewrite `vnc_port` (still 5906 after the VM was running on
5902), so it was corrected by hand as above. Running domains at the time: `p4-lnx-eng` 5901,
`b4lnx-blind` 5900, `p4-win-eng` 5912, `b4win-blind` 5902 (no collision).

Host→guest `scp` of the MSI to `C:/intcad-e2e/dist/intcad-0.1.4-windows-x64.msi` (over the R5 MSI of the
same name): EXIT=0 on both. Guest `Get-FileHash` =
`398934B839D69D9410E6A05524DC4AEF8E2564CCD7EA42768EE38DDF0AFD69C5` on both (match).

## 1. Engineering VM `p4-win-eng` — upgrade in place

Pre-state: app not running; R5 installed (`intcad.exe` `BAF82CE0…1687`); tasks `IntcadE2E`, `IntcadClip`
Ready. Home dirs before: `.cua-driver, Contacts, Desktop, Documents, Downloads, Favorites, Links, Music,
OneDrive, P4-R1-Windows-Box, Pictures, R2v2-Block, R4-archive, Saved Games, Searches, Videos`.

Folders moved with the app closed (`New-Item C:\Users\intcad\R5-archive`; `Move-Item`):
- `C:\Users\intcad\R2v2-Block` → `C:\Users\intcad\R5-archive\R2v2-Block`
- `R3-Other*`, `A0*`: none present. Left untouched: `P4-R1-Windows-Box`, `R4-archive`.
- Home dirs after: `… P4-R1-Windows-Box, Pictures, R4-archive, R5-archive, …` (no `R2v2-Block`).

Commands / results:
```
Get-Process intcad | Stop-Process -Force                # no intcad process
Start-Process msiexec /i C:\intcad-e2e\dist\intcad-0.1.4-windows-x64.msi /qn INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\r6-msi.log -Wait
  # msiexec exit 0   (about 5 min; no uninstall)
Start-ScheduledTask -TaskName IntcadE2E                  # LastTaskResult 0
```
After:
- `intcad.exe` SHA-256 `6BBEBA3C31ABE01B74638F38748B210215E6AE74174F18840D6F18018C2DB160` — **matches expected**
  (FileVersion `0.1.4`, 247,599,616 B)
- `mastra-agent\agent.json` `0B07B93803002F7D872C59EDAF06699A325FE5D0EE8E99AF73151D6B6A0F9653` — **matches expected**
- `intcad-cli.exe` `B0BA44C33631446340BCEC4A52C815BC72FA86C9516106E4D1F11150150129EB` (no expected value given)
- running: pid 7660 `"C:\Program Files\Intcad\intcad.exe" --control 7878 --sample`
- `control ui.inspect '{}'` → `{"id":1,"ok":true,…}` (adapter `Dx12 · Microsoft Basic Render Driver`,
  `documents 1`, `dialog null`). **Control channel answers: yes.**

Read-only facts:
- **Account chip:** signed in — `L` avatar + credits `960` at launch, `958` after the Assistant opened;
  it stayed in the credits state (no `Checking…`, unlike R5). The chip shows no name; the account menu
  was not opened, so the account identity is not recorded. `ui.agent_chat` → agent login `signed_in`.
- **Assistant label:** opened once; sheet showed `Mastra  Starting…` for ~40 s, then expanded header
  **`Using CommandCode`** › **`Ready`**, model `DeepSeek V4.1 Fla…` (`ui.agent_chat`: `Mastra Code 1.19.1`,
  current model `mastracode/commandcode/deepseek/deepseek-v4.1-flash`, connection `commandcode` keyed).
  Left open, expanded.
- **Tickets entry:** visible in the right rail (`rail:item:tickets`, 76×48 at y=159). **Unexpected: the
  right rail panel WAS open at launch** (`rail:panel` 400×686 at x=536) showing Tickets — "Work Items /
  Open a project folder to use Work Items. / Create a project for this design / + New Work Item" — with
  the Tickets rail item highlighted, before any click (screenshot 01). Not closed (left as found).
- **Folders moved:** `R2v2-Block` → `R5-archive` (above).
- `C:\intcad-e2e\run` still absent on this VM (no launcher app logs), as in R5.

Screenshots (`/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/`):
`r6-prov-p4-win-eng-01.png` (launch: `L 960`, Tickets panel open), `-02`/`-03`/`-04` (Assistant sheet
`Mastra Starting…`), `-05` (expanded: `Using CommandCode` / `Ready`, `L 958`), `-06` (same, 3 min later).

## 2. Blind VM `b4win-blind` — upgrade in place

Pre-state: started with `up`; app not running; R5 installed; Git `git version 2.56.1.windows.2`
(untouched). Home dirs (before = after, nothing moved): `.cua-driver, Contacts, Desktop, Documents,
Downloads, Favorites, Links, Music, OneDrive, Pictures, Saved Games, Searches, Videos` — no project folders.

Commands / results:
```
Get-Process intcad | Stop-Process -Force                # no intcad process
Start-Process msiexec /i C:\intcad-e2e\dist\intcad-0.1.4-windows-x64.msi /qn INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\r6-msi.log -Wait
  # msiexec exit 0   (no uninstall)
Start-ScheduledTask -TaskName IntcadE2E                  # LastTaskResult 0
```
After:
- `intcad.exe` `6BBEBA3C31ABE01B74638F38748B210215E6AE74174F18840D6F18018C2DB160` — **matches expected**
  (FileVersion `0.1.4`, 247,599,616 B)
- `agent.json` `0B07B93803002F7D872C59EDAF06699A325FE5D0EE8E99AF73151D6B6A0F9653` — **matches expected**
- `intcad-cli.exe` `B0BA44C33631446340BCEC4A52C815BC72FA86C9516106E4D1F11150150129EB`
- running: pid 6560 `"C:\Program Files\Intcad\intcad.exe" --control 7878 --sample`
- `control ui.inspect '{}'` → `{"id":1,"ok":true,…}` (`documents 1`, `dialog null`; no Crash Reports
  dialog this time). **Control channel answers: yes.**

Read-only facts:
- **Account chip:** signed in — `L` avatar + credits `958` at launch, `954` after the Assistant opened;
  stayed in the credits state (no `Checking…`). Identity not recorded (menu not opened).
- **Assistant label:** opened once and expanded → **`Using CommandCode`** › **`Ready`**, model
  `DeepSeek V4.1 Fla…`, empty conversation ("Assistant"). `ui.agent_chat` → `Mastra Code 1.19.1`.
  Left open, expanded.
- **Tickets entry:** visible in the right rail (`rail:item:tickets`); right rail panel **not** open
  (`rail:panel` absent, canvas full width).
- **Folders:** nothing moved.

Screenshots (`/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-b4win-blind/20261215T163656Z-680135/screenshots/`):
`r6-prov-b4win-blind-01.png` (launch: `L 958`, rail Tickets, no panel), `-02` (Assistant sheet),
`-03` (expanded: `Using CommandCode` / `Ready`, `L 954`).

## Notes / unexpected
- Both MSI upgrades R5 → R6 succeeded silently with exit 0; no 1603, no uninstall.
- Both `meta.json` VNC ports were stale after the reboot and were corrected (table in §0); the harness
  `up` does not refresh `vnc_port` when it starts an existing VM.
- `p4-win-eng` launched with the Tickets right-rail panel already open (the dispatch expected "not
  auto-opened"); `b4win-blind` launched with it closed. Whether this is restored per-machine state from
  the R5 session or new R6 behaviour was not investigated.
- Unlike R5, the account chip kept its signed-in credits state on both VMs after the Assistant opened;
  no sign-in appears to be needed. The credit number dropped a few units between screenshots
  (960 → 958 → 954 across the two VMs) with no prompt sent from these VMs.
- `ui.help about` (commit read-out) was not run, to avoid opening a dialog; the build is identified by
  the `intcad.exe` hash.
- Backups of the two original `meta.json` files are in the session scratchpad only (not durable); the
  old values are in the table above.
