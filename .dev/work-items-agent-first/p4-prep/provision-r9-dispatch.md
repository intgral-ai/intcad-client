# R9 install — dispatch inputs (controller, 2026-12-17)

Follow `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/provision-v2-brief.md` **including its "R5 notes" section**, for **your platform only** (the other
platform's VMs are handled by another agent at the same time — never touch them).

- `<PKG_DIR>` = `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/ff380df29064d454d11f83c052d12ffd19aba783/` (`SHA256SUMS` verified by the controller; verify again in step 0). Packages:
  `intcad-0.1.4-linux-x86_64.deb` (`4ffe81167b9ea8ed85bc4d8136fc858c1650c3dc6735dadeb3e58fe74b53bde8`),
  `intcad-0.1.4-windows-x64.msi` (`819e43c65b367b85ca456c7da04010ab29acc047d530c589cb404fceb9c04430`).
  Installed-binary hashes to expect: Linux `/usr/bin/intcad`
  `175aec3177ab7639edaa50dfe2099ec6db469f37630ba16005e6d49d2b69396d`, Windows `intcad.exe`
  `1fd68f0640404b3df1022ca58c8cc89f7dfcd40907a16ad13a37ad8c90be578a`. `agent.json`: Linux
  `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`, Windows
  `0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653` (both unchanged from R5).
- `<SOURCE_SHA>` = `ff380df29064d454d11f83c052d12ffd19aba783` (Client `develop` with #287, #288, #291 and #297).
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
- Evidence: write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/ff380df29064d454d11f83c052d12ffd19aba783/provision-r9-<linux|windows>.md`.
  Screenshots via the harness `shot` with names `r9-prov-<task>-NN`.
- Read-only facts per VM after relaunch: control channel answers; account chip text (signed in / signed out — if signed
  out, record it and continue: the controller batches sign-ins); Assistant header label (expect "Using CommandCode",
  "Ready" — if the connection or its key is missing, record the exact text); Tickets entry visible in the right rail and
  the panel not auto-opened; for engineering VMs the moved folders. Never sign in, never open the account menu, never open
  Connections or the key field.

## R9 overrides (controller, 2026-12-18) — these replace anything above that disagrees
- Only the two ENGINEERING VMs are installed now (`p4-lnx-eng`, `p4-win-eng`). Both were suspended and have just been
  resumed; R6 is installed and the app may still be running with an R6 project open and an Assistant turn stopped. The two
  blind VMs stay suspended: do not resume, start or touch them.
- Move the R6-era project folders aside with the app closed: Linux `/home/intcad/R2v2 Block` (and any
  `R2v2 Block-mastra-code-*`, `R3-Other`, `A0*`) → `/home/intcad/R8-archive/`; Windows `C:\Users\intcad\R2v2-Block` (and any
  `R3-Other`, `A0*`) → `C:\Users\intcad\R8-archive\`. If a "Recover unsaved design?" dialog appears for an archived project
  after relaunch, choose Discard and record it.
- Both VMs were signed in before the suspend. After relaunch record the account chip: signed in (avatar + credits),
  "Checking…" (wait up to 2 minutes and record whether it resolves), or signed out. Do not sign in or open the account menu.
- Linux: the login keyring was repaired on 2026-12-17; record whether it unlocks and still lists the Assistant's
  `mastra/custom/CommandCode` item and the account items (names only).
- The guest clocks jumped when the VMs were resumed; record `date -u` in the guest and on the host, and whether they agree
  within a minute (if not, record it and report — do not change the clock yourself).

## R9 overrides (controller, 2026-12-18) — these replace anything above that disagrees
- R7 is installed on both engineering VMs and both are RUNNING (not suspended). Close the app, move the R7-era project
  folders (`R2v2 Block` / `R2v2-Block`, any `*-mastra-code-*`, `R3-Other`, `A0*`) into `R8-archive`, install R9, relaunch.
- WINDOWS (`p4-win-eng`) is the machine where sign-in was lost under R7: Credential Manager held 384 entries and refused new
  ones. Before installing, record the entry count through the INTERACTIVE session (the vault is not visible over ssh): create a
  one-off scheduled task as the logged-on user that writes `cmdkey /list` to a file under `C:\intcad-e2e\`, run it, read
  the file over ssh, then delete the task and the file — NAMES AND COUNTS ONLY, never a secret. After relaunching R9 wait
  two minutes and record the count again and at +5 minutes: R9 sweeps the stored credentials of finished operations (about
  64 per background check), so the count should fall from ~384 to a few dozen. Record the three counts and the number of
  `scope/.../operation/...` and `scope/.../lease/...` entries each time.
- Account chip after relaunch: record exactly what it shows at +30 s, +2 min and +5 min. If it shows a plain message about
  secure account storage asking to restart Intcad, restart the app ONCE (close and relaunch as the brief does) and record
  again. If after that it is signed out or still not signed in, do NOT sign in: report, and the controller will obtain a
  sign-in code. If it is signed in (avatar + credits), say so.
- LINUX (`p4-lnx-eng`): record the keyring item names and count before and after (names only), and the chip as above.

## R9 overrides (controller) — these replace anything above that disagrees
- R8 is installed on both engineering VMs and both are running. Close the app, move the R8-era project folders (`R2v2 Block`
  / `R2v2-Block`, any `*-mastra-code-*`, `R3-Other`, `A0*`) into `R8-archive`, install R9, relaunch.
- LINUX: signed in before the install; record the chip at +30 s / +2 min / +5 min and keyring item names+count.
- WINDOWS: the app is SIGNED OUT (the owner must sign in; a device-code prompt that expired may be on screen — do not act
  on it). Install and relaunch, record the Credential Manager counts (scheduled-task method, names and counts only) before
  and at +2 min, record the chip, and report "needs sign-in". Do not sign in, do not open the account menu.
