# R6 install — dispatch inputs (controller, 2026-12-17)

Follow `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/provision-v2-brief.md` **including its "R5 notes" section**, for **your platform only** (the other
platform's VMs are handled by another agent at the same time — never touch them).

- `<PKG_DIR>` = `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/7ef3ad24d43fcb6eac1f9da1e132ddef3eaa2d2f/` (`SHA256SUMS` verified by the controller; verify again in step 0). Packages:
  `intcad-0.1.4-linux-x86_64.deb` (`b246a9ac7650e5ef1fefebf2018d4b9f6a6cd8aeed32aae3d18ee1d0112e2bdb`),
  `intcad-0.1.4-windows-x64.msi` (`398934b839d69d9410e6a05524dc4aef8e2564ccd7ea42768ee38ddf0afd69c5`).
  Installed-binary hashes to expect: Linux `/usr/bin/intcad`
  `ec5b1f74b31d4fc1176be765173f2eb2289f7ad8676bd80151ed0d4aaeb2838f`, Windows `intcad.exe`
  `6bbeba3c31abe01b74638f38748b210215e6ae74174f18840d6f18018c2db160`. `agent.json`: Linux
  `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`, Windows
  `0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653` (both unchanged from R5).
- `<SOURCE_SHA>` = `7ef3ad24d43fcb6eac1f9da1e132ddef3eaa2d2f` (Client `develop` with #287 and #288).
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
- Evidence: write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/7ef3ad24d43fcb6eac1f9da1e132ddef3eaa2d2f/provision-r6-<linux|windows>.md`.
  Screenshots via the harness `shot` with names `r6-prov-<task>-NN`.
- Read-only facts per VM after relaunch: control channel answers; account chip text (signed in / signed out — if signed
  out, record it and continue: the controller batches sign-ins); Assistant header label (expect "Using CommandCode",
  "Ready" — if the connection or its key is missing, record the exact text); Tickets entry visible in the right rail and
  the panel not auto-opened; for engineering VMs the moved folders. Never sign in, never open the account menu, never open
  Connections or the key field.
