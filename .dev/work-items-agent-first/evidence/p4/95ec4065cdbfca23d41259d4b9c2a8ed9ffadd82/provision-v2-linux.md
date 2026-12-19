# Plan 4 v2 — Linux provisioning (two VMs)

Date: 2026-12-15. Host Linux. Package source `develop` `95ec4065cdbfca23d41259d4b9c2a8ed9ffadd82`
(package itself only; the harness worktree stays at `9d647860`, clean).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`. Tasks `p4-lnx-eng` (SSH 127.0.0.1:23059) and
`b4lnx-blind` (SSH 127.0.0.1:23259). Only `status`, `ssh`, `scp` (harness key), `control` (reads) and `shot` used.
No `run/accept/build/clean/stop/up/down`, no sign-in, no account menu, no Assistant connection change.
§0 `SHA256SUMS` skipped as instructed; the `.deb` hash was checked directly and the host file was only copied
(never moved/edited).

## Package on the host

```
sha256sum /home/hyjing/.cache/opencode-r4/pkg/install/intcad-0.1.4-linux-x86_64.deb
32b9024513297a47f5fc8faa5641c0148c3c394cdb35fa016d6d084c5d7c0fd4  ...deb   → matches expected, EXIT=0
```
Expected installed `/usr/bin/intcad` `97e52b6c60379ea1d371fc44f2e7777d6bce094ab65ab0347fbcc6adec9015d0`.

Host→guest copy (harness SSH key, `-o IdentitiesOnly=yes -o BatchMode=yes`), landing on
`/home/intcad/intcad-0.1.4-linux-x86_64.deb`; `scp` EXIT=0 on both VMs; host deb re-hashed after both copies,
still `32b90245…0fd4`.

## 1. Engineering VM `p4-lnx-eng` — upgrade in place

Commands (password piped on stdin, never logged):
```
systemctl --user stop intcad-e2e.service                      # EXIT=0 → inactive, no intcad process
sha256sum ~/intcad-0.1.4-linux-x86_64.deb                     # 32b90245…0fd4 (matches)
printf '<pw>' | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive \
  apt-get install -y ./intcad-0.1.4-linux-x86_64.deb          # INSTALL_PIPE=0
  # "Unpacking intcad (0.1.4-1) over (0.1.4-1) … Setting up intcad (0.1.4-1)"
cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &
```
Before: `Version: 0.1.4-1`, `/usr/bin/intcad` `ea2ec894…536f` (R1 package), service `active`.
After:
- `dpkg -s intcad` → `Status: install ok installed`, `Version: 0.1.4-1` (same version string, new build)
- `/usr/bin/intcad` `97e52b6c60379ea1d371fc44f2e7777d6bce094ab65ab0347fbcc6adec9015d0` — **match**
- `/usr/bin/intcad-cli` `8e6a8e0e31854d6a30bd5061e679ffd033fc1299bc1212fd93d10c6709376463`
- `/usr/lib/intcad/mastra-agent/agent.json` `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`
- `intcad --version` → `intcad 0.1.4`; running `/proc/<pid>/exe` `97e52b6c…15d0` (started 16:02, launcher
  `/usr/bin/intcad --control 7878 --sample`, unit `intcad-e2e` `active`)
- `control ui.inspect '{}'` → `{"id":1,"ok":true,…}` first try (≤ 5 s): `adapter "Vulkan · llvmpipe (LLVM 20.1.2,
  256 bits)"`, `assistant {"host":"available","open":false}`, `documents 1`, `dialog null`
- app.log tail: `account: saved sign-in check failed (identity is signed out)`, `account: no account session
  restored; CAD stays anonymous and offline`, control server listening on 7878

Read-only facts after the upgrade (settings kept):
- **Account chip:** signed out — chip is the `Sign in` state (80.75 pt label chip `titlebar:account`); the keyring
  was rebuilt for this VM in R1 and the app log confirms no session restored. Chip/menu not clicked.
- **Assistant connection label:** preserved in settings — `mastra_custom` = `{name "OpenDesign GO Plus",
  url https://amr-link.open-design.ai/v1, models ["deepseek-v4.1-flash"], key present (bool only, no key read)}`,
  and `mastra/settings.json` `modelUseCounts` still `mastracode/opendesign-go-plus/deepseek-v4.1-flash: 5`
  (same as before the upgrade). The Assistant was **not opened**, so the on-screen `Using OpenDesign GO Plus`
  header was not re-read this run; the saved connection that renders it is intact. Controller may confirm visually.
- **Tickets entry state:** entry present (`rail:item:tickets` 76×48 at y=159); right rail open on Tickets
  (`rail:panel` present), `part_tickets true`, `right_rail_open "tickets"` (settings kept from before).
- **Earlier projects still on disk** (untouched mtimes/sizes):
  - `/home/intcad/R2b Linux Block/R2b Linux Block.sc` 8531 B, Dec 15 08:45
  - `/home/intcad/R2 Linux Block/R2 Linux Block.sc` 11718 B, Dec 15 08:37
  - `/home/intcad/R1 Linux Box/R1 Linux Box.sc` 11719 B, Dec 15 05:29
  - prefs `recent` still lists all three; `open_designs` still `/home/intcad/R1 Linux Box/R1 Linux Box.sc`
- Screenshot: `p4-lnx-eng-installed.png`
  (`/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng/20261215T052324Z-3499022/screenshots/p4-lnx-eng-installed.png`)

## 2. Blind VM `b4lnx-blind` — fresh install + launcher

Pre-provisioned state was used as-is (git 2.43.0, xdotool, unlocked login keyring, `run-app.sh` +
`control.py`, nothing installed, app never started). Package installed the way a user does:
```
sha256sum ~/intcad-0.1.4-linux-x86_64.deb                     # 32b90245…0fd4 (matches)
printf '<pw>' | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive \
  apt-get install -y ./intcad-0.1.4-linux-x86_64.deb git      # INSTALL_PIPE=0
cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &
```
After:
- `dpkg -s intcad` → install ok installed, `Version: 0.1.4-1`
- `/usr/bin/intcad` `97e52b6c60379ea1d371fc44f2e7777d6bce094ab65ab0347fbcc6adec9015d0` — **match**
- `/usr/bin/intcad-cli` `8e6a8e0e31854d6a30bd5061e679ffd033fc1299bc1212fd93d10c6709376463`
- `/usr/lib/intcad/mastra-agent/agent.json` `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`
- `intcad --version` → `intcad 0.1.4`; `git --version` → `git version 2.43.0`
- keyring still ready and untouched: `gnome-keyring-daemon` `active`, collection `Locked` → `b false`,
  `login.keyring` still 81 B mode 600 (app wrote nothing to it)
- launcher start with settings kept (`run-app.sh`, default `XDG_DATA_HOME`, unit `intcad-e2e`):
  `systemctl --user is-active` → `active`; PID runs `/usr/bin/intcad --control 7878 --sample`;
  `/proc/<pid>/exe` `97e52b6c…15d0`
- `control ui.inspect '{}'` → `{"id":1,"ok":true,…}` first try: `adapter "Vulkan · llvmpipe (LLVM 20.1.2,
  256 bits)"`, `assistant {"host":"available","open":false}`, `documents 1` (the startup sample only), `dialog null`
- app.log: `account: no account session restored; CAD stays anonymous and offline`, control server on 7878

Read-only facts on the fresh profile (nothing opened, no preference changed):
- **Account chip:** signed out — `Sign in` state, same 80.75 pt chip; never signed in.
- **Assistant connection label:** none configured — `~/.local/share/intcad/mastra/settings.json` does not exist,
  no custom address/key in prefs (fresh profile), so the connection button would read `Not connected`. Assistant
  not opened (its `host` is `available`).
- **Tickets entry state:** entry shown by default (`rail:item:tickets` 76×48); rail panel closed (no
  `rail:panel`), no ticket list opened. `app.ron` not yet written on this first run, so no prefs to quote.
- No projects on disk/open: `app.ron` absent, only the startup sample document; no `~/R*` project folders.
- Screenshot: `p4-b4lnx-blind-installed.png`
  (`/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-b4lnx-blind/20261215T160910Z-659776/screenshots/p4-b4lnx-blind-installed.png`)

## Notes / limits
- The account chip text and the Assistant `Using …` header were not clicked/opened (brief forbids touching the
  account menu and the Assistant connection); the signed-out state is proven by app.log and the connection
  survival by the saved `mastra_custom` entry + model use counts. Screenshots are provided for visual confirmation.
- Only these two Linux VMs were accessed; the Windows VM and the package folder were left alone.
