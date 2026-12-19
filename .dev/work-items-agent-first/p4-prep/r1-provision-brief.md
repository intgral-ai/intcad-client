# Plan 4 R1 — provision one test VM and install the rehearsal package (read fully)

You are an operations helper on a Linux host (NixOS, zsh). No earlier context; everything is here. Do only
the platform your dispatch names, then return. No subagents.

## Why
IntCAD's Work Items acceptance now runs on **rehearsal release packages** that carry the built-in Assistant
(`mastra-agent/`). The owner approved them for acceptance on 2026-12-15. Your job: a fresh test VM with the
package installed the way a user installs it, the app running with the harness control channel, nothing
else changed. A separate GUI runner does all clicking later.

## Fixed facts
- Package folder (read-only):
  `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/9d647860361da0f3bded69f4e073897f864d9446/`
  (`SHA256SUMS`, `README.md`, `WINDOWS.md`). Source commit `9d647860361da0f3bded69f4e073897f864d9446`.
  - Linux: `intcad-0.1.4-linux-x86_64.deb` sha256 `65fd9d8eb5b84ff9a1e4f72b761ab744ec14aaec72f121995ca11246a25a0e5e`;
    installed `intcad` should be `ea2ec8946ef8935d66b6c1f4c84fe77b2fd7d7c9ea50d8645a905e6085a6536f`,
    `intcad-cli` `32a045ab4e3db4d9fa33dbdd38b42f738e452d70355e97bd4ace7a96d0a9cbbe`,
    `mastra-agent/agent.json` `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`.
  - Windows: `intcad-0.1.4-windows-x64.msi` sha256 `c80c8bea34715cc0418c6d5203e348d0b17ba7019f4bc7a9655cc2b055b7271c`;
    installs to `C:\Program Files\Intcad\` (`intcad.exe`, `intcad-cli.exe`, `mastra-agent\`,
    `mastra-agent\agent.json` `0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653`).
    Read `WINDOWS.md` for the install command and its notes (silent install needs `INTCAD_RUNTIME_TERMS=1`;
    silent uninstall without it fails; unsigned → no SmartScreen when installed by msiexec over ssh).
- Source checkout for the harness (read-only, do not edit/commit/switch):
  `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (detached at `9d647860`, clean).
- Harness: `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e` (scripts in `/home/hyjing/Code/intgral/.dev/e2e/`;
  **read, never edit**). Global options before the subcommand:
  - Linux: `L=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --task p4-lnx-eng)`
  - Windows: `W=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --platform windows --task p4-win-eng)`
  - Use `up` (create the VM), `status`, `ssh '<cmd>'`, `control <method> '<json>'`, `shot <name>`.
    **Do not use `run`, `accept` or `build`** — they build and deploy the source instead of the package.
    Never use `clean`/`stop` on any other task. For large files you may use `scp` with the harness key
    `~/.local/state/intcad-e2e/keys/intcad_e2e_ed25519` and the VM's SSH port from `status`
    (`-o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null`, user `intcad`).
- Do not sign in to the app. Do not click or type in the app except what a step below names. Do not touch
  any other VM, worktree or build folder. No `cargo` builds.
- Log everything to `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4r1-provision-<platform>.log`
  (first line `9d647860361da0f3bded69f4e073897f864d9446`, last line `EXIT=<n>`). Never log secrets.

## Linux (task p4-lnx-eng)
1. **VM + install.** `"${L[@]}" up`. In the guest:
   - Login keyring (the app stores its account session there; a missing/locked keyring breaks sign-in):
     create `~/.local/share/keyrings/login.keyring` with exactly
     `[keyring]\ndisplay-name=Login\nctime=0\nmtime=0\nlock-on-idle=false\nlock-after=false\n` (mode 600),
     write `login` into `~/.local/share/keyrings/default`, `systemctl --user restart gnome-keyring-daemon.service`,
     then `busctl --user call org.freedesktop.secrets /org/freedesktop/secrets org.freedesktop.Secret.Service Unlock ao 1 /org/freedesktop/secrets/collection/login`
     and confirm `busctl --user get-property org.freedesktop.secrets /org/freedesktop/secrets/collection/login org.freedesktop.Secret.Collection Locked` prints `b false`.
   - Copy the `.deb` in, check its sha256 in the guest, then
     `sudo apt-get update && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y ./intcad-0.1.4-linux-x86_64.deb git`.
   - Record: `dpkg -L intcad | grep -E 'bin/|agent.json$'`, sha256 of the installed `intcad`, `intcad-cli`
     and `mastra-agent/agent.json` against the facts above, `intcad --version`, `intcad-cli --version`, `git --version`.
2. **Launch with the control channel, settings kept.** Copy `/home/hyjing/Code/intgral/.dev/e2e/guest/control.py`
   to `~/intcad-e2e/run/control.py`. Write `~/intcad-e2e/run/run-app.sh` modelled on the harness's
   `write_run_app` (read it in `bin/intcad-e2e`) with three differences: it starts the **installed**
   `intcad` (absolute path from `dpkg -L`) as `<path> --control 7878 --sample`; it does **not** set or wipe
   `XDG_DATA_HOME` (the app keeps its normal settings); it stops a previous instance with
   `systemctl --user stop intcad-e2e.service` only. Keep `SOLIDCRAFT_CONTROL_DIR=$HOME/intcad-e2e/run/control`
   (recreate that folder each start) and the same display/session variables, unit name `intcad-e2e`, log
   `~/intcad-e2e/run/app.log`. Start it, wait until `"${L[@]}" control ui.inspect '{}'` answers (≤ 90 s),
   then `"${L[@]}" control ui.help '{"item":"about"}'` and `"${L[@]}" shot r1-installed`. Record the running
   process's `/proc/<pid>/exe` sha256 and the last 30 lines of `app.log`.

## Windows (task p4-win-eng)
1. **VM + install.** `"${W[@]}" up` (can take a long time; use long timeouts or a background run). In the guest:
   - Git for Windows: copy
     `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/downloads/git-for-windows-2.56.1.2/Git-2.56.1.2-64-bit.exe`
     to `C:\intcad-e2e\`, check sha256 `4666C08263A3D9E2B2631CC27A4B4B4FAC67CE9815470B8FE10219DC09BD8B1F`, run
     it with `/VERYSILENT /NORESTART /SUPPRESSMSGBOXES /SP- /NOCANCEL`, record `git --version` via
     `C:\Program Files\Git\cmd\git.exe`.
   - Copy the MSI to `C:\intcad-e2e\dist\`, check its sha256 in the guest, install as `WINDOWS.md` says
     (`msiexec /i <msi> /qn /norestart INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\msi-install.log`, wait,
     exit code 0). Record `Get-FileHash` of `C:\Program Files\Intcad\intcad.exe`, `intcad-cli.exe` and
     `mastra-agent\agent.json` (compare agent.json with the fact above; record the two exe hashes) and
     `& 'C:\Program Files\Intcad\intcad.exe' --version` if it prints without opening a window (skip if not).
2. **Launch with the control channel.** Copy `guest/windows/control.ps1`, `run-app.ps1`, `run-app.vbs` from
   `/home/hyjing/Code/intgral/.dev/e2e/guest/windows/` to `C:\intcad-e2e\` (as the harness's
   `ensure_guest_tools` does; `run-app.ps1` already prefers `C:\Program Files\Intcad\intcad.exe`). Register
   and start the scheduled task exactly as the harness does (read `cmd_run` in `bin/intcad-e2e-win`: task
   `IntcadE2E`, `wscript.exe C:\intcad-e2e\run-app.vbs`, interactive user `intcad`, limited run level). Wait
   until `"${W[@]}" control ui.inspect '{}'` answers (≤ 120 s), then `"${W[@]}" control ui.help '{"item":"about"}'`
   and `"${W[@]}" shot r1-installed`. Record the running process path and its exe hash.

## Return (under 12 lines)
VM name, SSH port, run dir from `status`; every hash vs expected (match/mismatch); versions; control
channel OK or not; screenshot path; anything unexpected; log path; `Simpler alternatives:` (one line).
