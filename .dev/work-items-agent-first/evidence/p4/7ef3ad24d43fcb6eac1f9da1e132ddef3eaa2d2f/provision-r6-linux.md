# Plan 4 R6 — Linux provisioning (two VMs)

Date: 2026-12-17 (host Linux; guest clocks read 2026-12-18 03:0x UTC). Package source `develop`
`7ef3ad24d43fcb6eac1f9da1e132ddef3eaa2d2f`
(`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/7ef3ad24d43fcb6eac1f9da1e132ddef3eaa2d2f/`).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (`9d647860`, dirty files 0).
Tasks only: `p4-lnx-eng` (SSH 127.0.0.1:23059) and `b4lnx-blind` (SSH 127.0.0.1:23259).
Used: `status`, `ssh`, `scp` (harness key), `control ui.inspect` (read), `shot`, and `up` for `b4lnx-blind`
only (authorised by the dispatch; it started the existing VM). GUI input: guest xdotool, `b4lnx-blind` only
(Assistant icon, Expand, Assistant icon again). No `run/accept/build/clean/stop/down`, no sign-in, no account
menu, no Connections/key field, no preference changed, no keyring file edited or read.

## 0. Host package + VNC port check

```
cd <PKG_DIR> && sha256sum -c SHA256SUMS
intcad-0.1.4-linux-x86_64.deb: OK
intcad-0.1.4-linux-x86_64.tar.gz: OK
intcad-0.1.4-windows-x64.msi: OK          EXIT=0
```
VNC port check before any `shot`/click (`virsh -c qemu:///session dumpxml <domain>`):
- `p4-lnx-eng`: meta.json `vnc_port` **5908**, domain `type='vnc' port='5901'` → **mismatch. Fixed meta.json
  5908 → 5901** (only that field; as the dispatch authorises). Re-checked: 5901 = 5901.
- `b4lnx-blind`: started with `up` (`starting existing VM … ready: SSH 127.0.0.1:23259, VNC 127.0.0.1:5900`,
  EXIT=0). `up` itself wrote meta.json `vnc_port` 5900 (R5 value was 5901); domain `port='5900'` → match, no
  manual edit.

Host→guest `scp` of the `.deb` to `/home/intcad/intcad-0.1.4-linux-x86_64.deb`: EXIT=0 on both; guest
`sha256sum` = `b246a9ac7650e5ef1fefebf2018d4b9f6a6cd8aeed32aae3d18ee1d0112e2bdb` on both (matches).

## 1. Engineering VM `p4-lnx-eng` — upgraded; STOPPED at the keyring check

Pre-state: R5 installed (`Version: 0.1.4-1`, `/usr/bin/intcad` `acc0ab4c…faa7`), `intcad-e2e.service`
inactive, no intcad process.

R5-era folders moved aside with the app closed (`mkdir -p ~/R5-archive`; `mv` each, EXIT=0):
- `/home/intcad/R2v2 Block` → `/home/intcad/R5-archive/R2v2 Block`
- `/home/intcad/R2v2 Block-mastra-code-1-19-1` → `/home/intcad/R5-archive/R2v2 Block-mastra-code-1-19-1`
  (not named in the dispatch; same mtime 2026-12-16 19:53 as `R2v2 Block`, holds `.git`, `.intcad`,
  `R2v2 Block.sc`, `.~R2v2 Block.sc.lock`, `design-intent.md`, `requirements.md` — an R5-era copy of the project)
- `R3-Other`, `A0*` absent. Untouched: `R1 Linux Box`, `R2 Linux Block`, `R4-archive` (`R2b Linux Block`,
  `R2v2 Block`). Final home: `R1 Linux Box`, `R2 Linux Block`, `R4-archive`, `R5-archive` + standard entries.

Commands:
```
systemctl --user stop intcad-e2e.service                # EXIT=5 "Unit intcad-e2e.service not loaded" (app was not running)
printf 'intcad' | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive \
  apt-get install -y ./intcad-0.1.4-linux-x86_64.deb    # EXIT=0
cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &
```
After:
- `dpkg -s intcad` → `Status: install ok installed`, `Version: 0.1.4-1`
- `/usr/bin/intcad` `ec5b1f74b31d4fc1176be765173f2eb2289f7ad8676bd80151ed0d4aaeb2838f` — **matches expected**
- `/usr/lib/intcad/mastra-agent/agent.json` `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`
  — **matches expected**; `/usr/bin/intcad-cli` `8940104383c23c977a70300da341e26dd1a3b48186185a0bed0424c24754defe`
- `intcad --version` → `intcad 0.1.4`; `intcad-cli --version` → `intcad-cli 0.1.4`
- running: unit `intcad-e2e` `active`, PID 2464 `/usr/bin/intcad --control 7878 --sample`, `/proc/2464/exe`
  `ec5b1f74…838f` (matches)
- `control ui.inspect '{}'` → `{"id":1,"ok":true,…}` first try: adapter `Vulkan · llvmpipe (LLVM 20.1.2, 256
  bits)`, `assistant {"centred":false,"host":"available","open":false,"surface_ready":false}`, `documents 1`,
  `dialog null`

**Keyring / secure storage: NOT usable — stopped here, nothing rebuilt.** Exact texts:
- `gnome-keyring-daemon` at boot: `keyring was in an invalid or unrecognized format:
  /home/intcad/.local/share/keyrings/login.keyring`
- Secret Service has only `collection/session`; `busctl … collection/login … Locked` →
  `Failed to get property Locked on interface org.freedesktop.Secret.Collection: Object does not exist at path
  “/org/freedesktop/secrets/collection/login”` (so there is nothing to unlock)
- App log (`~/intcad-e2e/run/app.log`), this launch: `account: saved sign-in check failed (identity storage
  could not be used)` (repeated), then `account: the sign-out state could not be read; account restore and
  actions stay closed`
- The app shows no "secure storage" wording on screen; the log has none either.
- Keyring folder (names/sizes only): `login.keyring` 73277 B mtime 2026-12-16 18:42 (not changed by this run),
  `login.keyring.broken-20261215T0902`, `login.keyring.r4-invalid-1797406033`, `default`.

Read-only facts (from the launch screenshot only; no click made on this VM):
- **Account chip:** signed out — titlebar chip reads `Account` (person glyph); Work Items shows “Sign in to
  make changes” + `Sign in`.
- **Assistant header label:** NOT READ (stopped before opening the Assistant; `ui.inspect` says host
  `available`, not open).
- **Tickets entry:** visible in the right rail, selected; the Work Items panel **is open** on launch (“Open a
  project folder to use Work Items.”) — saved right-rail state, same as R5.
- **Unexpected:** a `Recover unsaved design?` dialog is on screen: “Intcad closed before these designs were
  saved. Their last autosave can be opened.” — `R2v2 Block`, `/home/intcad/R2v2 Block-mastra-code-1-19-1/R2v2
  Block.sc · 1 features · autosaved 1 days ago`, buttons `Recover` / `Discard` / `Discard all` / `Later`. Left
  untouched (that path is now under `R5-archive`). `ui.inspect` reports `dialog null` for it.

Screenshot: `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng/20261215T052324Z-3499022/screenshots/r6-prov-p4-lnx-eng-01.png`
State left: app running (unit active), dialog open, VM running.

## 2. Blind VM `b4lnx-blind` — upgraded, ready

Pre-state after `up`: R5 installed (`Version: 0.1.4-1`, `/usr/bin/intcad` `acc0ab4c…faa7`), service inactive,
XFCE session up, login keyring present but **locked** (`Locked b true`). Nothing moved; `ls -1 ~`:
`cua-driver-serve.log Desktop Documents Downloads intcad-0.1.4-linux-x86_64.deb intcad-e2e Music Pictures
Public Templates Videos` (hidden: `.bash_logout .bashrc .cache .config .cua-driver .fontconfig .gnupg
.ICEauthority .local .profile .ssh .sudo_as_admin_successful .Xauthority .xsession-errors
.xsession-errors.old`; no project folders).

Commands:
```
systemctl --user stop intcad-e2e.service                # EXIT=5 "not loaded" (app was not running)
printf 'intcad' | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive \
  apt-get install -y ./intcad-0.1.4-linux-x86_64.deb    # EXIT=0: "Unpacking intcad (0.1.4-1) over (0.1.4-1) … Setting up intcad (0.1.4-1)"
busctl --user call org.freedesktop.secrets /org/freedesktop/secrets org.freedesktop.Secret.Service \
  Unlock ao 1 /org/freedesktop/secrets/collection/login # EXIT=0 → aoo 1 "/org/freedesktop/secrets/collection/login" "/"; Locked b false
cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &
```
After:
- `dpkg -s intcad` → `Status: install ok installed`, `Version: 0.1.4-1`
- `/usr/bin/intcad` `ec5b1f74b31d4fc1176be765173f2eb2289f7ad8676bd80151ed0d4aaeb2838f` — **matches expected**
- `agent.json` `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9` — **matches expected**;
  `intcad-cli` `8940104383c2…defe`; `intcad --version` `0.1.4`; `intcad-cli --version` `0.1.4`;
  `git version 2.43.0` (not reinstalled)
- running: unit `intcad-e2e` `active`, PID 2241 `/usr/bin/intcad --control 7878 --sample`, `/proc/2241/exe`
  `ec5b1f74…838f`; `control ui.inspect '{}'` → `ok true`, adapter `Vulkan · llvmpipe (LLVM 20.1.2, 256 bits)`,
  `assistant host available, open false`, `documents 1`, `dialog null`. No crash dialog this time.

Read-only facts:
- **Keyring / secure storage:** the login keyring unlocked with the one Secret Service `Unlock` call (no
  prompt; file not rewritten by me) and stays `Locked b false` (17 item paths). App log, this launch:
  `account: local restart candidate stays signed out until its bounded online check finishes` → `account:
  authenticated commit authority installed for the verified session`; no “identity storage could not be used”
  line after the unlock, no “secure storage” text in the log or on screen. **Warning:** at 03:09:33 guest time
  (around the unlock/launch) the daemon logged `keyring was in an invalid or unrecognized format:
  /home/intcad/.local/share/keyrings/login.keyring`; the file was rewritten at 03:09:34 (11492 B, same size).
  The in-memory collection works now, but the file may again fail to load after the next cold boot (as on
  `p4-lnx-eng`).
- **Account chip:** signed in — `L` avatar + `960` (credits chip). Account name not read (menu not opened).
- **Assistant header label:** collapsed sheet `Mastra  Ready`; expanded header **`Using CommandCode`** /
  **`Ready`**, model `DeepSeek V4.1 Fla…`. No Connections/key field opened; Assistant closed again
  (`ui.inspect`: `open false`).
- **Tickets entry:** visible in the right rail, not selected; no right panel auto-opened (canvas full width).
- **Folders:** nothing moved (blind).

Screenshots (`/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-b4lnx-blind/20261215T160910Z-659776/screenshots/`):
`r6-prov-b4lnx-blind-01.png` (launch), `…-02.png` (Assistant sheet: Mastra Ready), `…-03.png` (expanded: Using
CommandCode / Ready), `…-04.png` (final, Assistant closed).

## Notes / limits
- Only the two Linux VMs were touched; no Windows VM, no other domain, no host package file changed. The only
  host state edited: `p4-lnx-eng` meta.json `vnc_port` 5908 → 5901.
- `p4-lnx-eng` needs a controller decision on its login keyring (#286) before sign-in or any Assistant check;
  its Assistant label is unverified and a recovery dialog is waiting on screen.
- `/usr/bin/intcad-cli` hash `8940104383c2…defe` recorded; the dispatch gives no expected value for it.

## 3. `p4-lnx-eng` login keyring repair (controller decision, same day)

Scope: `p4-lnx-eng` only, plus a read-only structural check on `b4lnx-blind`. Tool: a guest-side script
`~/intcad-e2e/krcheck.py` (left on both guests; host copy was in the session scratchpad) that parses the
plaintext keyring line by line and prints only section numbers, display-names, attribute names, the
`service`/`username`/`target`/`application` attribute values, line counts and byte lengths. No `secret=` value
or other attribute value was printed, the file was never `cat`-ed and never left the guest.

### 3.1 Check before any change (matches the controller's description)
`login.keyring`: 73277 B, 2453 lines, 88 items, no stray lines before the first item.
- **Damaged: exactly one item, `[24]`** — username `credentials/index`, service
  `Intcad account [https://api-production-02512b4a.up.railway.app]`: its `secret` occupies **72 lines** (first
  line 125 B, then 71 continuation lines, 8083 B, none a valid `key=value`/`[section]` line). All 71 stray lines
  follow `secret=`; no other item has stray lines.
- Services: 87 items `Intcad account [https://api-production-02512b4a.up.railway.app]`, 1 item
  `SolidCraft agent chat` (`[1]` username `mastra/custom/CommandCode`, single-line secret, 92 B).

### 3.2 Repair
```
systemctl --user stop intcad-e2e.service                        # EXIT=0, no intcad process
cp -p login.keyring login.keyring.r5-invalid-20261218T031249Z   # 73277 B, mode 600, intcad:intcad, cmp = same
python3 -I krcheck.py repair login.keyring login.keyring.repaired "<account service>" "mastra|custom|CommandCode"   # EXIT=0
mv -f login.keyring.repaired login.keyring                      # 580 B, 34 lines, 1 item, mode 600, intcad:intcad
```
Rule: drop every damaged item and every item of the account service, with their `[N:attribute…]` sections and
stray lines; keep all other lines byte-for-byte; abort if a dropped item matches the keep pattern (it did not).
- **KEPT (1):** `[1]` `mastra/custom/CommandCode` @ `SolidCraft agent chat` (+ the `[keyring]` header).
- **DROPPED (87, all service `Intcad account […]`), names only:** `credentials/index` (damaged, `[24]`),
  `account/id`, `auth/product_session`, `auth/session_binding`, `install/credential`, `install/id`,
  `login/commit`, `provider/access_token`, `provider/account`, `identity/<id>/session/active`,
  `identity/<id>/session/commit`, `identity/<id>/session/owned`, `identity/<id>/session/<n>/access`,
  `…/<n>/meta`, `…/<n>/refresh`, 24 × `scope/<id>/lease/grant_<id>/proof`,
  24 × `scope/<id>/operation/op_<id>/proof`, 24 × `scope/<id>/operation/op_<id>/settlement`.

### 3.3 Keyring after restart
```
systemctl --user restart gnome-keyring-daemon.service           # EXIT=0
busctl --user call org.freedesktop.secrets /org/freedesktop/secrets org.freedesktop.Secret.Service \
  Unlock ao 1 /org/freedesktop/secrets/collection/login          # EXIT=0 → aoo 1 "/org/freedesktop/secrets/collection/login" "/"
```
- Daemon log since the restart: only `Stopping/Stopped/Started` and `GNOME_KEYRING_CONTROL=/run/user/1000/keyring`
  — **no "invalid or unrecognized format"** (0 matches in the last 10 min, also after the app launch).
- `collection/login` exists, `Locked b false`. Item labels: exactly one,
  `mastra/custom/CommandCode@SolidCraft agent chat:default (keyring v3.6.3)` — **CommandCode item present**.
- Keyring folder now: `login.keyring` 580 B, `login.keyring.r5-invalid-20261218T031249Z` 73277 B (backup),
  older `login.keyring.broken-20261215T0902`, `login.keyring.r4-invalid-1797406033`, `default` (all mode 600).
  After the app launch the file is still 580 B / 1 item / no stray lines.

### 3.4 App after the repair
Relaunched with `cd ~/intcad-e2e/run && nohup ./run-app.sh …`; unit `intcad-e2e` `active`, PID 3564,
`/proc/3564/exe` `ec5b1f74…838f`; `control ui.inspect '{}'` → `ok true`, `documents 1`, `dialog null`.
- New log lines of this launch (complete): `account: no account session restored; CAD stays anonymous and
  offline`, `SolidCraft graphics: Vulkan, MSAA 4x (requested 4x)`, `solidcraft: control server listening on
  127.0.0.1:7878 …`, `SolidCraft graphics: GPU tessellation ready…`. **0** lines "saved sign-in check failed
  (identity storage could not be used)".
- **Account chip: signed out** — the chip now reads `Sign in` (person glyph; it read `Account` before the
  repair). Work Items: “Sign in to make changes” + `Sign in`. Nothing clicked there.
- **Recovery dialog:** `Recover unsaved design?` was shown again for `R2v2 Block`
  (`/home/intcad/R2v2 Block-mastra-code-1-19-1/R2v2 Block.sc`). Clicked the per-design **`Discard`** button
  (the only entry); the dialog closed. Not clicked: `Recover`, `Discard all`, `Later`.
- **Assistant header:** opened once and expanded: collapsed sheet `Mastra  Ready`; header
  **`Using CommandCode`** / **`Ready`**, model `DeepSeek V4.1 Fla…`. Above the sheet a bar reads
  “Sign in to use Chat.” with a `Sign in` button (not clicked). No Connections/key field opened. Assistant closed
  again (`ui.inspect`: `open false`).
- Tickets entry visible and selected, Work Items panel open (saved state, unchanged).

Screenshots (`/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng/20261215T052324Z-3499022/screenshots/`):
`r6-prov-p4-lnx-eng-02.png` (after repair, recovery dialog, chip `Sign in`), `…-03.png` (after `Discard`),
`…-04.png` (Assistant sheet: Mastra Ready + “Sign in to use Chat.”), `…-05.png` (expanded: Using CommandCode /
Ready), `…-06.png` (final, Assistant closed).

### 3.5 `b4lnx-blind` structural check (read-only, nothing changed)
`login.keyring`: 11492 B, 411 lines, 15 items, **no multi-line secret, no stray line** (`DAMAGED items: []`).
Items: 14 of service `Intcad account […]` (`account/id`, `auth/product_session`, `auth/session_binding`,
`install/credential`, `install/id`, `login/commit`, `provider/access_token`, `provider/account`,
6 × `identity/<id>/session/…`) and `mastra/custom/CommandCode` @ `SolidCraft agent chat`. No
`credentials/index` item exists there. The daemon's one "invalid or unrecognized format" line at 03:09:33 (§2) is
therefore not explained by the file as it is now (rewritten at 03:09:34); not investigated further.

**Result:** `p4-lnx-eng` keyring loads and is unlocked, CommandCode key kept, app signed out cleanly — ready for
the owner's sign-in.
