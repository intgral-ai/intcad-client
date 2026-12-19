# Blind VMs — everything that does not need the package (pre-provisioning)

One provisioning job on two fresh test VMs; do only it and return. No product code, no commits, no subagents. Do **not**
install any Intcad package (the next one is not built yet), never sign in, never open an app.

## Where
- Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
  `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`:
  Linux `LB=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --task b4lnx-blind)`,
  Windows `WB=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --platform windows --task b4win-blind)`.
  Both VMs are up (Linux SSH 23259, Windows SSH 27332). Allowed: `status`, `ssh`, the harness copy helpers, `shot`.
  Never `run`, `accept`, `build`, `clean`, `stop`, `up`, `down`. Do not touch any other VM (`p4-lnx-eng`, `p4-win-eng`
  and many unrelated VMs exist).
- Read first: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/r1-provision-brief.md` (how the engineering VMs
  were provisioned), `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/provision-v2-brief.md` §2, and controller
  ruling 15 in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/controller-rulings.md` (Git for Windows).
  To see what was done on the engineering VMs, you may read (not change) them over `ssh`:
  `"$E" --source … --task p4-lnx-eng ssh 'ls -la ~/intcad-e2e/run; cat ~/intcad-e2e/run/run-app.sh'` and
  `"$E" --source … --platform windows --task p4-win-eng ssh 'Get-ChildItem C:\intcad-e2e; schtasks /query /tn IntcadE2E /v /fo list; schtasks /query /tn IntcadClip /v /fo list'`.

## Do
- **Linux `b4lnx-blind`:** `sudo apt-get update && sudo apt-get install -y git xdotool` (and anything else the R1 brief
  installs that is not the package); set up the login keyring the same way the engineering VM has it (a plain
  `login.keyring` that is unlocked in the desktop session — copy the method, not the file); write
  `~/intcad-e2e/run/run-app.sh` and the control helper exactly like the engineering VM's (they start the **installed**
  `/usr/bin/intcad` with `--control 7878 --sample` and keep settings); do not start it.
- **Windows `b4win-blind`:** install Git for Windows 2.56.1.2 the way ruling 15 / the R1 brief says (official installer,
  silent; record its sha256 and `git --version`); copy the guest scripts (`control.ps1`, `run-app.ps1`, `run-app.vbs`) and
  register the scheduled tasks `IntcadE2E` and `IntcadClip` exactly like the engineering VM's (same user, run level,
  actions); do not start `IntcadE2E` (there is no app yet).
- Do not change preferences, do not create projects.

## Evidence
Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/provision-blind-pre.md`: per VM the commands (no
secrets), exit codes, versions, file hashes of the copied scripts vs the engineering VM's, the scheduled-task definitions,
and what is left for the package step. Return in under 10 lines.
