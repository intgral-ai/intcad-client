# Blind VMs — pre-provisioning (no package)

Date: 2026-12-15. Host: Linux. Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`,
source `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (commit 9d647860, clean).
Allowed commands only: `status`, `ssh`, `scp`, copy helpers. No `run/accept/build/clean/stop/up/down`.
Engineering VMs `p4-lnx-eng` / `p4-win-eng` were read only (ssh queries listed below); nothing changed there.
No Intcad package installed anywhere, no sign-in, no app opened, no project, no preference change.

VM names / ports from `status`:
- Linux `b4lnx-blind` → `intcad-e2e-client-154-agent-first-3404b11b3e72-b4lnx-blind`, SSH 127.0.0.1:23259, ssh /home/intcad/intcad-e2e/run
- Windows `b4win-blind` → `intcad-win-client-154-agent-first-3404b11b3e72-b4win-blind`, SSH 127.0.0.1:27332

## Linux `b4lnx-blind`

1. Packages — `sudo apt-get update -qq` then
   `sudo DEBIAN_FRONTEND=noninteractive apt-get install -y git xdotool` → UPDATE=0, INSTALL=0.
   (sudo over ssh needs the image's default user password; not recorded here.)
   Result: `git 1:2.43.0-1ubuntu7.5` (`git version 2.43.0`), `xdotool 1:3.20160805.1-5build1`
   (`xdotool version 3.20160805.1`) — same versions as `p4-lnx-eng`.
2. Login keyring — same method as the R1 brief / engineering VM (method copied, not the file):
   ```
   mkdir -p ~/.local/share/keyrings
   printf '[keyring]\ndisplay-name=Login\nctime=0\nmtime=0\nlock-on-idle=false\nlock-after=false\n' \
     > ~/.local/share/keyrings/login.keyring && chmod 600 ~/.local/share/keyrings/login.keyring
   printf login > ~/.local/share/keyrings/default && chmod 600 ~/.local/share/keyrings/default
   systemctl --user restart gnome-keyring-daemon.service
   busctl --user call org.freedesktop.secrets /org/freedesktop/secrets \
     org.freedesktop.Secret.Service Unlock ao 1 /org/freedesktop/secrets/collection/login
   ```
   Checks: `systemctl --user is-active gnome-keyring-daemon.service` → `active`;
   `busctl --user get-property ... org.freedesktop.Secret.Collection Locked` → `b false`
   (call returned `aoo 1 "/org/freedesktop/secrets/collection/login" "/"`).
   `login.keyring` = 81 bytes, mode 600, header only; `default` = `login`.
3. Launcher + control helper — `~/intcad-e2e/run/run-app.sh` and `control.py` copied byte-for-byte:
   | file | blind sha256 | engineering sha256 | local harness source |
   |---|---|---|---|
   | `run-app.sh` | fefb6a92c9a0b74404c7fe50e16a06d99b73423df3123c9f59c177da16c5dcb2 | fefb6a92…c5dcb2 | — (copied from p4-lnx-eng) |
   | `control.py` | acd772bfd97d6ef75d684d2a8e35b1220b0b047e86ef50486a0226faf094bec3 | acd772bf…094bec3 | `.dev/e2e/guest/control.py` (same hash) |
   Modes: `run-app.sh` 0775 executable, `control.py` 0644.
   `run-app.sh` starts the installed `/usr/bin/intcad --control 7878 --sample` via
   `systemd-run --user --unit=intcad-e2e`, keeps the default `XDG_DATA_HOME` (no wipe, settings kept),
   stops a previous instance with `systemctl --user stop intcad-e2e.service` only, control dir
   `$HOME/intcad-e2e/run/control`, log `~/intcad-e2e/run/app.log`.
   **Not started**: `systemctl --user is-active intcad-e2e.service` → `inactive`; no `intcad`
   process; `/usr/bin/intcad` absent.
4. Left for the package step: copy + sha256-check the `.deb`, `apt-get install -y ./intcad-…deb`,
   record installed `intcad`/`intcad-cli`/`mastra-agent/agent.json` hashes and `--version`,
   launch `cd ~/intcad-e2e/run && nohup ./run-app.sh …`, wait for `control ui.inspect '{}'`.

## Windows `b4win-blind`

1. Git for Windows 2.56.1.2 (ruling 15) — copied the official installer from
   `.dev/work-items-actions-evidence/downloads/git-for-windows-2.56.1.2/Git-2.56.1.2-64-bit.exe`
   (host sha256 `4666c08263a3d9e2b2631cc27a4b4b4fac67ce9815470b8fe10219dc09bd8b1f`) to
   `C:\intcad-e2e\`; guest `Get-FileHash` = `4666C08263A3D9E2B2631CC27A4B4B4FAC67CE9815470B8FE10219DC09BD8B1F`
   (match), then
   `Start-Process Git-2.56.1.2-64-bit.exe -ArgumentList "/VERYSILENT","/NORESTART","/SUPPRESSMSGBOXES","/SP-","/NOCANCEL" -Wait`
   → EXIT=0. `C:\Program Files\Git\cmd\git.exe --version` → `git version 2.56.1.windows.2`
   (FileVersion 2.56.1.windows.2) — same as `p4-win-eng`.
2. Guest scripts — copied with scp; hashes identical to engineering:
   | file | blind (guest) | engineering | harness source |
   |---|---|---|---|
   | `control.ps1` | 8F9615B26782857B46D93F0F73812FAEB9306D762BFA035F40C4917D640ED28B | 8F9615B2…D28B | `.dev/e2e/guest/windows/control.ps1` |
   | `run-app.ps1` | C38F73C7CBAD7F66017AE80BAC8E571281CBE581956F6A6BCB93AA2C75D1C22D | C38F73C7…C22D | `.dev/e2e/guest/windows/run-app.ps1` |
   | `run-app.vbs` | 64B78EA3D62A1AA0024BA3EF172FA97B07BED0D1009A083CC7608D3827F587F5 | 64B78EA3…87F5 | `.dev/e2e/guest/windows/run-app.vbs` |
   Layout `C:\intcad-e2e\`: `control.ps1`, `run-app.ps1`, `run-app.vbs`, the Git installer, `dist\`, `run\`
   (as `ensure_guest_tools` creates). Temporary `register-tasks.ps1` used for registration and deleted.
3. Scheduled tasks — registered as `IW-CC3763-INT1\intcad`, LogonType Interactive, RunLevel Limited
   (`Register-ScheduledTask`, same shape as harness `cmd_run` / the engineering VM), no start issued:
   - `IntcadE2E`: `wscript.exe C:\intcad-e2e\run-app.vbs`, Start In `C:\intcad-e2e`,
     On demand only, Enabled, Status Ready, Last Run Time `11/30/1999` (never run), Last Result 267011
     (= has not yet run).
   - `IntcadClip`: `powershell.exe -NoProfile -STA -WindowStyle Hidden -Command "if (Test-Path C:\intcad-e2e\clip.txt) { Get-Content -Raw C:\intcad-e2e\clip.txt | Set-Clipboard } else { Set-Clipboard -Value $null }"`,
     Start In empty, On demand only, Enabled, Ready, never run (267011).
   `schtasks /query /v /fo list` output fields match the engineering VM's in Task To Run, Start In,
   Logon Mode (Interactive only), Run As User (intcad), Schedule Type (On demand only), Enabled.
   `C:\Program Files\Intcad\intcad.exe` absent; no `intcad`/`wscript` process running.
4. Left for the package step: copy the `.msi` to `C:\intcad-e2e\dist\`, sha256-check, silent install
   (`INTCAD_RUNTIME_TERMS=1`, verbose log), record hashes, `Start-ScheduledTask IntcadE2E`, wait for
   the control channel.

## Notes
- Both VMs were already running; only `status`/`ssh`/`scp` used. Engineering VMs and other VMs untouched.
- No launch performed on either blind VM, so there is no app log, no control token and no screenshot yet.
