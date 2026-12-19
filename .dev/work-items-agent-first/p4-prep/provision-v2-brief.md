# Plan 4 v2 — install the next rehearsal package on four VMs (read fully)

One provisioning job; do only it and return. No product code, no commits, no subagents, no GUI testing beyond the
checks named here. Never sign in, never open the account menu, never touch the built-in Assistant's model connection
(the controller does those).

## Inputs (the controller fills these in)
- Package directory on the host: `<PKG_DIR>` with `SHA256SUMS`, the Linux `.deb`, the Windows `.msi`, `README.md`,
  `WINDOWS.md`. Source `develop` `<SOURCE_SHA>`.
- Harness: `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
  `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`. Four tasks:
  Linux engineering `p4-lnx-eng`, Windows engineering `p4-win-eng` (both exist, with the previous package installed),
  Linux blind `b4lnx-blind`, Windows blind `b4win-blind` (created with `up` by the controller; nothing installed yet).
  Allowed: `status`, `ssh`, `scp`/copy helpers the harness offers, `control` for reads, `shot`. Never `run`, `accept`,
  `build`, `clean`, `stop`, `up`, `down`.
- First read `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/r1-provision-brief.md` (how the previous package
  was installed and launched with the control channel; the Linux `run-app.sh` that keeps settings; the Windows
  `IntcadE2E` scheduled task, `run-app.ps1`/`run-app.vbs`, the `IntcadClip` paste helper) and `<PKG_DIR>/WINDOWS.md`.

## 0. Verify the package on the host
`cd <PKG_DIR> && sha256sum -c SHA256SUMS` must print OK for every file. Stop if not.

## 1. Engineering VMs — upgrade in place (keep settings, projects and the model connection)
- Linux `p4-lnx-eng`: stop the app the way the R1 brief does (`systemctl --user stop intcad-e2e.service` or the launcher),
  copy the `.deb`, check its sha256 in the guest, `sudo DEBIAN_FRONTEND=noninteractive apt-get install -y ./<deb>`. Record
  `dpkg -s intcad | grep Version` and the sha256 of the installed `intcad`, then relaunch with
  `cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &` and wait until `control ui.inspect '{}'` answers.
- Windows `p4-win-eng`: stop the app (`Get-Process intcad | Stop-Process -Force`), copy the MSI, check its sha256, upgrade with
  the MSI command `WINDOWS.md` gives (silent, `INTCAD_RUNTIME_TERMS=1`, verbose log under `C:\intcad-e2e\`). Record the exit
  code, the installed `intcad.exe` sha256 and version, then relaunch with `Start-ScheduledTask -TaskName IntcadE2E` and wait
  for the control channel.
- On both, record (read-only): the account chip text (expect signed out on Linux — its keyring was rebuilt), the
  Assistant's connection label ("Using CommandCode" expected to survive), the Tickets entry state, and that the
  earlier projects are still on disk (`/home/intcad/R2b Linux Block`, `C:\Users\intcad\R2-Windows-Block`).

## 2. Blind VMs — fresh install as in R1
Follow `r1-provision-brief.md` steps 1–2 for each platform on `b4lnx-blind` / `b4win-blind`: install the package the way a
user does (Linux: `apt-get install -y ./<deb> git`; Windows: Git for Windows 2.56.1.2 per controller ruling 15, then the MSI),
write the launcher that keeps settings (Linux `run-app.sh`), register `IntcadE2E` (Windows) and the `IntcadClip` paste helper
task, start the app with the control channel, unlock/prepare the Linux keyring the way the R1 brief does. Record the same
facts as in §1. Do not open any project, do not change preferences.

## Evidence
Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/<SOURCE_SHA>/provision-v2.md`: per VM the commands
(no secrets), exit codes, installed versions and hashes vs `SHA256SUMS`, control-channel answer, screenshot names and the
read-only facts above. Return in under 12 lines: per VM ready / not ready, and anything the controller must do next.

## R5 notes (added 2026-12-15 after the host reboot; apply on top of the steps above)
- **All four VMs already have R4 (develop 95ec4065) installed** and are signed in on disk. Upgrade every VM (engineering
  and blind) with the R5 package the way step 1 describes; do not uninstall first unless the MSI upgrade fails (R3
  Finding 1: an R2-era install needed an uninstall; record it if it happens again).
- **VNC ports can change when the host reboots.** Before any `shot`/`click`/`key`, compare each task's
  `meta.json` `vnc_port` with `virsh -c qemu:///session dumpxml <domain>` (`<graphics type='vnc' port='…'>`); if they
  differ, stop and ask the controller (the controller fixes `meta.json`, as `up` would). A stale port sends input to
  another VM.
- **Move the R4 acceptance projects aside before R2 v2**, so R2 v2 starts from a fresh `R2v2 Block`: on `p4-lnx-eng`
  `mv "/home/intcad/R2v2 Block" "/home/intcad/R4-archive/R2v2 Block"` (create `R4-archive` first); on `p4-win-eng`
  `Move-Item C:\Users\intcad\R2v2-Block C:\Users\intcad\R4-archive\R2v2-Block`. Do this with the app closed. Do the same
  for any other R4-era project folders you find (`R3-Other`, `A0*`), and list what you moved.
- The built-in Assistant uses the CommandCode connection on all four VMs (`Using CommandCode — Ready`, model DeepSeek
  V4.1 Flash). After the upgrade, open the Assistant once and confirm the header still shows it; never open the key
  field's reveal button.
- After the upgrade, a sign-in may be needed: if the account chip shows signed out, stop and report; the controller sends
  the owner one batch of sign-in links for all four VMs.
