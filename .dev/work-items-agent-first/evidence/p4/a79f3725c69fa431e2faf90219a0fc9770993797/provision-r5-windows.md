# Plan 4 R5 — Windows provisioning (two VMs)

Date: 2026-12-16 (host Linux). Package source `develop` `a79f3725c69fa431e2faf90219a0fc9770993797`
(`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/a79f3725c69fa431e2faf90219a0fc9770993797/`).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (clean at `9d647860`).
Tasks only: `p4-win-eng` (SSH 127.0.0.1:26811) and `b4win-blind` (SSH 127.0.0.1:27332).
Only `status`, `ssh`, `scp` (harness key), `control` reads (`ui.inspect`, `ui.rects`, `ui.help`,
`ui.agent_chat`), `shot`, `click` and one `esc` used. No `run/accept/build/clean/stop/up/down`, no
sign-in, no account menu, no Connections/key-field control clicked, no preference changed, no other VM.

## 0. Host package + VNC port check

```
cd <PKG_DIR> && sha256sum -c SHA256SUMS
intcad-0.1.4-linux-x86_64.deb: OK
intcad-0.1.4-linux-x86_64.tar.gz: OK
intcad-0.1.4-windows-x64.msi: OK        EXIT=0
```
MSI expected guest hash `D3ECC5D14E280F211C1474F3CE5058DE5A5853F7E5F770BE7C08AD7FC9CDD9C2`
(matches `WINDOWS.md`).

R5-notes port check before any `shot`/click (all match `virsh -c qemu:///session dumpxml`):
- `p4-win-eng`: meta.json `vnc_port` 5911 = `type='vnc' port='5911'`
- `b4win-blind`: meta.json `vnc_port` 5906 = `type='vnc' port='5906'`

Host→guest `scp` of the R5 MSI to `C:/intcad-e2e/dist/intcad-0.1.4-windows-x64.msi` (over the R4
MSI of the same name): EXIT=0 on both. Guest `Get-FileHash` = `D3ECC5D1…D9C2` on both (match).

## 1. Engineering VM `p4-win-eng` — upgrade in place

Pre-state: app not running (cold boot); R4 installed: `C:\Program Files\Intcad\intcad.exe`
247,392,256 B, `14DD5A61D87527ACA67973AFE89C06282861D3EC446E85DC79F2F22790BF34D8`, FileVersion
`0.1.4`; tasks `IntcadE2E` and `IntcadClip` Ready; `C:\intcad-e2e\run` **absent**.

R4-era folders moved with the app closed (`New-Item C:\Users\intcad\R4-archive`; `Move-Item`):
- `C:\Users\intcad\R2v2-Block` → `C:\Users\intcad\R4-archive\R2v2-Block`
- `C:\Users\intcad\R2-Windows-Block` → `C:\Users\intcad\R4-archive\R2-Windows-Block`
- `R3-Other`, `A0*`, `R2b-Windows-Block` absent. Left untouched (older, not named in dispatch):
  `P4-R1-Windows-Box`. Final home project dirs: `R4-archive`, `P4-R1-Windows-Box` + standard entries.

Commands / results:
```
Get-Process intcad | Stop-Process -Force                # no intcad process
Start-Process msiexec /i C:\intcad-e2e\dist\intcad-0.1.4-windows-x64.msi /qn INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\r5-msi.log
  # msiexec exit 0  (no uninstall needed; R4 installed upgrade over R4 succeeded)
Start-ScheduledTask -TaskName IntcadE2E                  # LastTaskResult 0
```
After:
- `intcad.exe` SHA-256 `BAF82CE00C88CFFD3DFA6E60C8E9B21D67A4A46929EB9F214FE46B44423C1687` — **matches expected**
  (FileVersion `0.1.4`)
- `intcad-cli.exe` `E3B93F85A01BE35EA976C4E0E6AB09F45B9CDA42EB6B007DCC7B3B8E3CD02035` — match
- `mastra-agent\agent.json` `0B07B93803002F7D872C59EDAF06699A325FE5D0EE8E99AF73151D6B6A0F9653` — match
- running: pid 8500 `"C:\Program Files\Intcad\intcad.exe" --control 7878 --sample` (installed path/hash)
- `control ui.inspect '{}'` → `{"id":1,"ok":true,…}` (adapter `Dx12 · Microsoft Basic Render Driver`,
  `assistant {"host":"available","open":false}`, documents 1, dialog null)
- `control ui.help '{"item":"about"}'` → version `0.1.4`, commit `a79f3725c69f`, built `2026-12-16`;
  About dialog closed via its Close button (no change)
- `control ui.help '{}'` later refused `AuthUnavailable` (“the current account status is unavailable”)
  once the account check got stuck (see below).

Read-only facts:
- **Account chip:** at launch the signed-in credits chip (`L` avatar + `983`, as in R4); after opening
  the Assistant it changed to person glyph + **`Checking…`** and stayed there for >10 min. App log is
  unavailable (see note). `ui.agent_chat '{}'` then returned `AuthUnavailable "the current account
  status is unavailable"`. Chip/menu never clicked. Not confirmed signed in; controller batch sign-in
  likely needed.
- **Assistant label:** opened once (rail Assistant) and expanded → header **`Using CommandCode`** ›
  **`Ready`**, model `DeepSeek V4.1 Fla…`. Connections/key field never opened; Assistant left open.
- **Tickets entry:** visible in right rail (`rail:item:tickets`, 76×48 at y=159); right rail panel **not**
  auto-opened (`rail:panel` absent), canvas full width. `documents 1` startup sample.
- **Folders moved:** `R2v2-Block`, `R2-Windows-Block` → `R4-archive` (above).
- **Note:** `C:\intcad-e2e\run` does not exist on this VM, so `run-app.ps1`'s redirect to
  `C:\intcad-e2e\run\app.{out,err}.log` produced no log files (app still launched and answers control).

Screenshots (`/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/`):
`r5-prov-p4-win-eng-01.png` (About after upgrade), `-02` (launch, `L 983`, rail Tickets, no panel),
`-03/-04` (Assistant sheet, chip Checking…), `-05` (sheet Mastra Ready / DeepSeek V4.1 Flash),
`-06` (expanded: `Using CommandCode` / `Ready`), `-07/-08/-09/-10` (expanded header; chip Checking…).

## 2. Blind VM `b4win-blind` — upgrade in place

Pre-state: app not running (cold boot); R4 installed (`intcad.exe` 247,392,256 B,
`14DD5A61…34D8`, FileVersion `0.1.4`); tasks `IntcadE2E` and `IntcadClip` Ready; Git
`git version 2.56.1.windows.2` untouched. Home dirs before: standard only (`AppData … Videos`,
`.cua-driver`), no project folders.

Commands / results:
```
Get-Process intcad | Stop-Process -Force                # none running
Start-Process msiexec /i C:\intcad-e2e\dist\intcad-0.1.4-windows-x64.msi /qn INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\r5-msi.log
  # msiexec exit 0  (no uninstall needed)
Start-ScheduledTask -TaskName IntcadE2E                  # LastTaskResult 0
```
After:
- `intcad.exe` `BAF82CE00C88CFFD3DFA6E60C8E9B21D67A4A46929EB9F214FE46B44423C1687` — **matches expected**;
  FileVersion `0.1.4`
- `intcad-cli.exe` `E3B93F85A01BE35EA976C4E0E6AB09F45B9CDA42EB6B007DCC7B3B8E3CD02035` — match
- `agent.json` `0B07B93803002F7D872C59EDAF06699A325FE5D0EE8E99AF73151D6B6A0F9653` — match
- running: pid 7216 `"C:\Program Files\Intcad\intcad.exe" --control 7878 --sample`
- `control ui.inspect '{}'` → `{"id":1,"ok":true,…}` (adapter Dx12 · Microsoft Basic Render Driver,
  documents 1, dialog null; a **Crash Reports** dialog from the 2026-12-15 16:36 UTC R4 session was on
  screen at launch — closed once via Close, no report sent)
- `ui.help '{}'` later refused `AuthUnavailable` (account check stuck, below).

Read-only facts:
- **Account chip:** at launch the signed-in credits chip (`L` avatar + `986`/`979`), from R4 on disk;
  after opening the Assistant it changed to person glyph + **`Checking…`** and stayed >10 min.
  `app.err.log`: `account: saved sign-in check failed (identity session changed)` repeated;
  `ui.agent_chat '{}'` → `AuthUnavailable "the current account status is unavailable"`. Chip/menu never
  clicked. Not confirmed signed in; controller batch sign-in / session reset needed.
- **Assistant label:** opened once and expanded → **`Using CommandCode`** › **`Ready`**, model
  `DeepSeek V4.1 Fla…` (`%LOCALAPPDATA%\Intcad\mastra\settings.json` `modelUseCounts` shows
  `mastracode/commandcode/deepseek/deepseek-v4.1-flash: 2`). Connections/key field never opened.
- **Tickets entry:** visible in right rail (`rail:item:tickets`); right rail panel **not** auto-opened
  (`rail:panel` absent). `documents 1` startup sample.
- **Folders:** nothing moved (blind); home listing has no project folders.

Screenshots (`/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-b4win-blind/20261215T163656Z-680135/screenshots/`):
`r5-prov-b4win-blind-01.png` (Crash Reports), `-02` (launch, `L 986`, rail Tickets, no panel),
`-03/-04` (Assistant sheet starting; chip Checking…), `-05` (Mastra Ready / `L 979`),
`-06` (expanded: `Using CommandCode` / `Ready`), `-07/-08/-09/-10` (expanded header; chip Checking…).

## Notes / limits
- Only these two Windows VMs were touched; Linux VMs and package folder untouched; package hashes
  unchanged on host.
- Both MSI upgrades from R4 succeeded silently with exit 0; no 1603 and no uninstall.
- Both VMs' saved sign-in no longer verifies: after the first Assistant open the chip leaves the credits
  state for `Checking…`, `ui.agent_chat`/`ui.help` return `AuthUnavailable`, and `b4win-blind` logs
  `saved sign-in check failed (identity session changed)`. **Controller action:** batch sign-in (or
  identity reset) on both Windows VMs; consider creating `C:\intcad-e2e\run` on `p4-win-eng` so the
  launcher's app logs exist next run.
- Simpler alternatives: none tried beyond the brief (no uninstall; direct MSI upgrade succeeded on both).
