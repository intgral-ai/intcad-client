# Plan 4 v2 — Windows provisioning (two VMs)

Date: 2026-12-15. Host Linux. Package R4 from `develop` `95ec4065cdbfca23d41259d4b9c2a8ed9ffadd82`
(`WINDOWS.md` appeared in the package dir during the work and was used; it supersedes R3).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (HEAD `9d647860`, dirty 0).
Tasks `p4-win-eng` (SSH 127.0.0.1:26811) and `b4win-blind` (SSH 127.0.0.1:27332).
Only `status`, `ssh`, `scp` (harness key), `control` (reads: `ui.inspect`, `ui.help`, `ui.rects`,
`ui.agent_chat`) and `shot` used. No `run/accept/build/clean/stop/up/down`, no sign-in, no account
menu, no Assistant settings, no other VM.

## Package on the host

```
cd <PKG_DIR> && sha256sum -c SHA256SUMS        # 3 files OK, EXIT=0
sha256sum intcad-0.1.4-windows-x64.msi         # 9457cced…a6fb3 (matches brief)
```
The MSI was only copied to each guest (host file re-hashed after both copies: unchanged,
`9457cced…a6fb3`); never moved or edited. Expected installed
`C:\Program Files\Intcad\intcad.exe` `14dd5a61…34d8`.

## 1. Engineering VM `p4-win-eng` — upgrade in place

Pre-state: R2 package installed (product `{DEFD5044-97DC-477F-AC6C-F97F6233204D}` 0.1.4,
`intcad.exe` `c4b790c0…fb44`, `intcad --version` → `intcad 0.1.4`), app running as pid 1856.

```
Get-Process intcad | Stop-Process -Force                    # → "stopped", no intcad process
scp <msi> intcad@127.0.0.1:C:/intcad-e2e/dist/              # SCP_EXIT=0
(Get-FileHash C:\intcad-e2e\dist\intcad-0.1.4-windows-x64.msi).Hash
  # 9457CCEDD365CA03EF07962512D9C85F642A14DC3012B4B952BB1DD7D85A6FB3 (match)
Start-Process msiexec /i <msi> /qn /norestart INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\msi-install-v2.log
  # MSI_EXIT=1603  ← FAILED, rolled back; R2 still installed and byte-identical afterwards
```
Cause (read from the log): `RemoveExistingProducts` re-enters the **old R2 product** with
`UPGRADINGPRODUCTCODE={C37DE0FF-…} CLIENTUILEVEL=3 REMOVE=ALL` and no `INTCAD_RUNTIME_TERMS`;
R2's unconditioned launch condition refuses (`LaunchConditions` Return value 3). This is R3's
Finding 1 applied to the R2 install; nothing in the R4 MSI can pass a property into that nested
session. Silent/full-UI upgrade from this R2 build is blocked by the old package, not by R4.

Documented mitigation (R3 Finding 1, 0.1.4 `WINDOWS.md` removal line), used instead:
```
Start-Process msiexec /x {DEFD5044-…} /qn /norestart INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\msi-uninstall-r2.log
  # UNINSTALL_EXIT=0; "app folder removed"; user data (AppData, projects) untouched
Start-Process msiexec /i <msi> /qn /norestart INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\msi-install-v2b.log
  # MSI_EXIT=0
```
After:
- `intcad.exe` FileVersion `0.1.4`, `14DD5A61D87527ACA67973AFE89C06282861D3EC446E85DC79F2F22790BF34D8` — **match**
- `intcad-cli.exe` `C3560882B1493CB3146767818B9ABE77355B5DB2EEE0BE37008C853AC8F3D6C0` (matches `WINDOWS.md`)
- `mastra-agent\agent.json` `0B07B93803002F7D872C59EDAF06699A325FE5D0EE8E99AF73151D6B6A0F9653` (match)
- `intcad --version` → `intcad 0.1.4`; `intcad-cli --version` → `intcad-cli 0.1.4`
- Apps entry: one product, `{C37DE0FF-2CCC-440E-8792-44552A16A445}` 0.1.4 (R2's entry gone)
- `vc-runtime-accepted.json` → `{"receipt":"eb1ee979…15a0","channel":"msi"}`

Launch and control channel:
```
Start-ScheduledTask -TaskName IntcadE2E       # Status Ready, Last Result 0
  # pid 12588 "C:\Program Files\Intcad\intcad.exe" --control 7878 --sample
  # running exe hash 14DD5A61…34D8 (same file as installed)
control ui.inspect '{}'  → {"id":1,"ok":true,…} first try: adapter "Dx12 · Microsoft Basic Render
  Driver", assistant {"host":"available","open":false,"surface_ready":false}, documents 1, dialog null
control ui.help '{}'     → ok: version 0.1.4, commit 95ec4065cdbf, built 2026-12-15
```

Read-only facts after the upgrade (settings, projects and connection kept):
- **Account chip:** `titlebar:account` 67.40625 × 32 at x 814.59 (right edge 882) — the **signed-in
  credits chip** (account glyph + a three-character monospace figure: 16 + 20 + 6 + 3 × 8.46875 pt),
  not the signed-out chip: the fresh profile on `b4win-blind` and the signed-out Linux VM both render
  80.75 pt ("Sign in"). The chip was not clicked and the menu was not opened; the exact digits (and
  any address) are only legible in the screenshot. So the Windows sign-in survived the upgrade, as
  expected (Linux lost it with its rebuilt keyring). The identity store still holds its generation-1
  `current.0` session binding.
- **Assistant connection label:** not opened (`assistant.open false`). The saved connection that
  renders "Using OpenDesign GO Plus" is intact: `app.ron` `mastra_custom` =
  `[{key true, models ["deepseek-v4.1-flash"], name "OpenDesign GO Plus", url https://amr-link.open-design.ai/v1}]`,
  and `%LOCALAPPDATA%\Intcad\mastra\settings.json` is unchanged (2209 B, mtime 08:55:12) with
  `modelUseCounts` `mastracode/opendesign-go-plus/deepseek-v4.1-flash: 6`. No key was read.
- **Tickets entry state:** entry present (`rail:item:tickets` 76×48 at y=159); right rail open on
  Tickets (`rail:panel` 400×686 present; prefs `right_rail_open "tickets"`, `part_tickets true`) —
  the pre-upgrade state.
- **Settings kept:** `app.ron` was rewritten by the app on start (33647 → 33606 B) but keeps the
  same `mastra_custom`, rail prefs and `recent` list (R2-Windows-Block entry + Block.sc +
  P4-R1-Windows-Box); nothing opened by me (documents 1 = startup sample).
- **Earlier projects still on disk:** `C:\Users\intcad\R2-Windows-Block` intact — 11 files;
  `R2-Windows-Block.sc` 8538 B (mtime 08:45:30), `Block.sc` 8520 B, `.sc.bak`, `design-intent.md`,
  `requirements.md`, `.intcad\{project,ci,critical}.toml`, `.gitignore`.
- Screenshot: `p4-win-eng-installed.png`
  (`/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/p4-win-eng-installed.png`)

## 2. Blind VM `b4win-blind` — fresh install + start

Pre-provisioned state used as-is (Git for Windows 2.56.1.2, `control.ps1`/`run-app.ps1`/
`run-app.vbs`, tasks `IntcadE2E` and `IntcadClip`; no install, task never run: last run
11/30/1999, `C:\Program Files\Intcad` absent, no intcad process).

```
scp <msi> intcad@127.0.0.1:C:/intcad-e2e/dist/              # SCP_EXIT=0
(Get-FileHash C:\intcad-e2e\dist\intcad-0.1.4-windows-x64.msi).Hash
  # 9457CCEDD365CA03EF07962512D9C85F642A14DC3012B4B952BB1DD7D85A6FB3 (match)
Start-Process msiexec /i <msi> /qn /norestart INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\msi-install.log
  # MSI_EXIT=0 (log 28,535,296 B)
Start-ScheduledTask -TaskName IntcadE2E
  # Status Ready, Last Result 0; pid 4452 "C:\Program Files\Intcad\intcad.exe" --control 7878 --sample
```
After:
- `intcad.exe` `14DD5A61D87527ACA67973AFE89C06282861D3EC446E85DC79F2F22790BF34D8` — **match**;
  FileVersion `0.1.4`
- `intcad-cli.exe` `C3560882B1493CB3146767818B9ABE77355B5DB2EEE0BE37008C853AC8F3D6C0`;
  `agent.json` `0B07B938…F9653`; `intcad-cli --version` → `intcad-cli 0.1.4`
- Apps entry `{C37DE0FF-2CCC-440E-8792-44552A16A445}` 0.1.4; `vc-runtime-accepted.json` receipt
  `eb1ee979…15a0`, channel `msi`
- `control ui.inspect '{}'` → `{"id":1,"ok":true,…}` first try: adapter "Dx12 · Microsoft Basic
  Render Driver", assistant `{host available, open false}`, documents 1, dialog null
- `control ui.help '{}'` → refused with `AuthUnavailable "the host has no commit authority for this
  controlled entry"` (same as R1 on Windows; the channel itself is live). Build identity is proven
  by the installed/running exe hash; no commit string read.

Read-only facts on the fresh profile (nothing opened, no preference changed):
- **Account chip:** `titlebar:account` 80.75 × 32 — the signed-out `Sign in` chip (same geometry as
  the signed-out Linux VM); never signed in (the identity store holds only a `barrier.lock`, the
  account ledger has no records); chip/menu not clicked.
- **Assistant connection label:** none configured — no `%LOCALAPPDATA%\Intcad\mastra\settings.json`,
  no `mastra_custom` in the new `app.ron` (12044 B) → the header would read `Not connected`.
  Assistant not opened.
- **Tickets entry state:** entry present (`rail:item:tickets` 76×48 at y=159); rail closed (no
  `rail:panel`), nothing opened.
- No projects on disk or open: `C:\Users\intcad` has only the standard folders; the only document is
  the startup sample.
- Screenshot: `p4-b4win-blind-installed.png`
  (`/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-b4win-blind/20261215T163656Z-680135/screenshots/p4-b4win-blind-installed.png`)

## Notes / limits
- This agent has no image input, so the chip/header text was not read by eye or OCR. The chip state
  is given from its geometry against the signed-out chip on this same build plus the saved state;
  both screenshots are the visual record for the controller.
- The R4 MSI has no clean-VM matrix of its own (`WINDOWS.md`, difference 5); the only new fact here is
  that a **silent upgrade from the R2 build fails** in the old package's nested removal (1603), so
  R4 must reach R2/R1 test machines via `msiexec /x {old} INTCAD_RUNTIME_TERMS=1` first (or full UI).
- Only these two VMs were touched; the Linux VMs and the package folder were left alone.
