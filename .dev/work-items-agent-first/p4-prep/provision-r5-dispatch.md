# R5 install — dispatch inputs (controller, 2026-12-16)

Follow `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/provision-v2-brief.md` **including its "R5 notes"
section**, for **your platform only** (the other platform's VMs are handled by another agent at the same time — never
touch them).

- `<PKG_DIR>` = `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/a79f3725c69fa431e2faf90219a0fc9770993797/`
  (`SHA256SUMS` verified by the controller; verify again in step 0). Packages: `intcad-0.1.4-linux-x86_64.deb`
  (`4f7a3dfe…2c04`), `intcad-0.1.4-windows-x64.msi` (`d3ecc5d1…d9c2`). Installed-binary hashes to expect: Linux `intcad`
  `acc0ab4c…b6faa7`, Windows `intcad.exe` `baf82ce0…23c1687` (full values in `<PKG_DIR>/README.md` / `WINDOWS.md`).
- `<SOURCE_SHA>` = `a79f3725c69fa431e2faf90219a0fc9770993797`.
- **State now (differs from the brief's §1/§2 text):** all four VMs cold-booted after a host reboot — the desktop is up,
  **IntCAD is not running**; all four have **R4** installed (engineering and blind alike), so **every VM is an upgrade**
  as in §1 (blind VMs too; do not reinstall Git). The controller already fixed each task's `meta.json` VNC port after the
  reboot — still do the R5-notes port check before any `shot`/`click`/`key`.
- R4-era project folders to move aside (engineering VMs, app closed): Linux `/home/intcad/R2v2 Block` (and any
  `R3-Other`, `A0*`, `R2b Linux Block`); Windows `C:\Users\intcad\R2v2-Block` (and any `R3-Other`, `A0*`,
  `R2-Windows-Block`) → `R4-archive` next to them. Blind VMs: move nothing; record their home folder listing.
- Evidence: write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/a79f3725c69fa431e2faf90219a0fc9770993797/provision-r5-<linux|windows>.md`
  (not the shared `provision-v2.md`). Screenshots via the harness `shot` with names `r5-prov-<task>-NN`.
- Read-only facts per VM after relaunch: control channel answers; account chip text (signed in / signed out — if signed
  out, record it and continue: the controller batches sign-ins); Assistant header label (expect "Using CommandCode",
  "Ready"); Tickets entry visible in the right rail and the panel not auto-opened; for engineering VMs the moved
  folders. Never sign in, never open the account menu, never open Connections or the key field.
