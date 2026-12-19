# R7 install — dispatch inputs (controller, 2026-12-17)

Follow `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/provision-v2-brief.md` **including its "R5 notes" section**, for **your platform only** (the other
platform's VMs are handled by another agent at the same time — never touch them).

- `<PKG_DIR>` = `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/5c0b918c38f4e80178428c346d3126b9ce8318a3/` (`SHA256SUMS` verified by the controller; verify again in step 0). Packages:
  `intcad-0.1.4-linux-x86_64.deb` (`765778155ab1ca7e3a740f8b5c1f30fc438efa08b76b0349d6ad43ff4f89ae73`),
  `intcad-0.1.4-windows-x64.msi` (`d95d4c4839fa4d2a32fb6107e5ebd8ed68f5ebedfe4eb520b086c8d6770a57ec`).
  Installed-binary hashes to expect: Linux `/usr/bin/intcad`
  `17e98e944a1e716dd8cedd96f767598b90c256db0f34a6ccb370f6bf47406c50`, Windows `intcad.exe`
  `a60407f45e59dcdeb566b481c62c39c3673be1d0e3378112f6278b28912a6355`. `agent.json`: Linux
  `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`, Windows
  `0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653` (both unchanged from R5).
- `<SOURCE_SHA>` = `5c0b918c38f4e80178428c346d3126b9ce8318a3` (Client `develop` with #287, #288, #291 and #297).
- `<HARNESS_SOURCE>` = `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`; harness
  `/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e` (Windows: `--platform windows`); global options before the verb.
- **State now:** the host rebooted after the R5 run. The two engineering VMs (`p4-lnx-eng`, `p4-win-eng`) are running;
  the two blind VMs (`b4lnx-blind`, `b4win-blind`) were shut down cleanly by the controller and must be started with
  the harness `up` for their own task (same source + platform + task). All four have **R5** installed, so every VM is an
  upgrade (do not reinstall Git). IntCAD may not be running. **Before any `shot`/`click`/`key`:** compare the task's
  `meta.json` `vnc_port` with the VNC port in `virsh -c qemu:///session dumpxml <domain>`; if they differ, fix
  `meta.json` as the R5 notes say and record it.
- Other VMs on the host are saved/paused by the controller. Do not start, stop or touch any VM that is not one of your
  platform's two tasks.
- R5-era project folders to move aside (engineering VMs, app closed): Linux `/home/intcad/R2v2 Block` (and any
  `R3-Other`, `A0*`); Windows `C:\Users\intcad\R2v2-Block` (and any `R3-Other`, `A0*`) → `R5-archive` next to them.
  Blind VMs: move nothing; record their home folder listing.
- Linux only: the R5 run left the test VM's plain-text login keyring corrupted by a multi-line secret (#286). After the
  install, record whether the keyring unlocks and whether the app reports secure storage as available. If it does not,
  stop and report to the controller with the exact text; do not rebuild the keyring yourself.
- Evidence: write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/5c0b918c38f4e80178428c346d3126b9ce8318a3/provision-r7-<linux|windows>.md`.
  Screenshots via the harness `shot` with names `r7-prov-<task>-NN`.
- Read-only facts per VM after relaunch: control channel answers; account chip text (signed in / signed out — if signed
  out, record it and continue: the controller batches sign-ins); Assistant header label (expect "Using CommandCode",
  "Ready" — if the connection or its key is missing, record the exact text); Tickets entry visible in the right rail and
  the panel not auto-opened; for engineering VMs the moved folders. Never sign in, never open the account menu, never open
  Connections or the key field.

## R7 overrides (controller, 2026-12-18) — these replace anything above that disagrees
- Only the two ENGINEERING VMs are installed now (`p4-lnx-eng`, `p4-win-eng`). Both were suspended and have just been
  resumed; R6 is installed and the app may still be running with an R6 project open and an Assistant turn stopped. The two
  blind VMs stay suspended: do not resume, start or touch them.
- Move the R6-era project folders aside with the app closed: Linux `/home/intcad/R2v2 Block` (and any
  `R2v2 Block-mastra-code-*`, `R3-Other`, `A0*`) → `/home/intcad/R6-archive/`; Windows `C:\Users\intcad\R2v2-Block` (and any
  `R3-Other`, `A0*`) → `C:\Users\intcad\R6-archive\`. If a "Recover unsaved design?" dialog appears for an archived project
  after relaunch, choose Discard and record it.
- Both VMs were signed in before the suspend. After relaunch record the account chip: signed in (avatar + credits),
  "Checking…" (wait up to 2 minutes and record whether it resolves), or signed out. Do not sign in or open the account menu.
- Linux: the login keyring was repaired on 2026-12-17; record whether it unlocks and still lists the Assistant's
  `mastra/custom/CommandCode` item and the account items (names only).
- The guest clocks jumped when the VMs were resumed; record `date -u` in the guest and on the host, and whether they agree
  within a minute (if not, record it and report — do not change the clock yourself).
