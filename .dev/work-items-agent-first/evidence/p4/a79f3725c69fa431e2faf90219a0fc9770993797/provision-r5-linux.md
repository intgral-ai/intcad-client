# Plan 4 R5 — Linux provisioning (two VMs)

Date: 2026-12-16 (host Linux). Package source `develop` `a79f3725c69fa431e2faf90219a0fc9770993797`
(`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/a79f3725c69fa431e2faf90219a0fc9770993797/`).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (clean at `9d647860`).
Tasks only: `p4-lnx-eng` (SSH 127.0.0.1:23059) and `b4lnx-blind` (SSH 127.0.0.1:23259).
Only `status`, `ssh`, `scp` (harness key), `control ui.inspect` (reads) and `shot` used; GUI input
via guest xdotool (one click on Assistant, Expand, and one click on the crash-dialog Close button).
No `run/accept/build/clean/stop/up/down`, no sign-in, no account menu, no Connections/key-field control
clicked, no preference changed.

## 0. Host package + VNC port check

```
cd <PKG_DIR> && sha256sum -c SHA256SUMS
intcad-0.1.4-linux-x86_64.deb: OK
intcad-0.1.4-linux-x86_64.tar.gz: OK
intcad-0.1.4-windows-x64.msi: OK          EXIT=0
sha256sum intcad-0.1.4-linux-x86_64.deb → 4f7a3dfe3fd76198d097defb5ff5332c4e05c384d51cc038b58149c334c52c04 (matches README)
```
R5-notes port check before any `shot`/click (all match `virsh -c qemu:///session dumpxml`):
- `p4-lnx-eng`: meta.json `vnc_port` 5908 = `type='vnc' port='5908'`
- `b4lnx-blind`: meta.json `vnc_port` 5901 = `type='vnc' port='5901'`

Host→guest `scp` of the `.deb` to `/home/intcad/intcad-0.1.4-linux-x86_64.deb`: EXIT=0 on both; guest
`sha256sum ~/intcad-0.1.4-linux-x86_64.deb` = `4f7a3dfe…2c04` on both (matches).

## 1. Engineering VM `p4-lnx-eng` — upgrade in place

Pre-state: R4 installed, `Version: 0.1.4-1`, `/usr/bin/intcad`
`97e52b6c60379ea1d371fc44f2e7777d6bce094ab65ab0347fbcc6adec9015d0`, `intcad-e2e.service` inactive,
app closed after cold boot.

R4-era folders moved aside with the app closed (`mkdir -p ~/R4-archive`; `mv` each):
- `/home/intcad/R2v2 Block` → `/home/intcad/R4-archive/R2v2 Block`
- `/home/intcad/R2b Linux Block` → `/home/intcad/R4-archive/R2b Linux Block`
- `R3-Other`, `A0*` absent. Left untouched (older, not named in dispatch): `R1 Linux Box`,
  `R2 Linux Block`. Final home: `R4-archive`, `R1 Linux Box`, `R2 Linux Block` + standard entries.

Commands:
```
systemctl --user stop intcad-e2e.service                # EXIT=0, no intcad process
printf 'intcad' | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive \
  apt-get install -y ./intcad-0.1.4-linux-x86_64.deb    # EXIT=0: "Unpacking intcad (0.1.4-1) over (0.1.4-1) … Setting up intcad (0.1.4-1)"
cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &
```
After:
- `dpkg -s intcad` → `Status: install ok installed`, `Version: 0.1.4-1`
- `/usr/bin/intcad` `acc0ab4c8137899fd359f61d6ed9f391b431e169145d7433d9c478e176b6faa7` — **matches expected**
- `/usr/bin/intcad-cli` `8e6a8e0e31854d6a30bd5061e679ffd033fc1299bc1212fd93d10c6709376463`; `agent.json`
  `4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9` (both match README)
- `intcad --version` → `intcad 0.1.4`; `intcad-cli --version` → `intcad-cli 0.1.4`
- running: unit `intcad-e2e` `active`, PID 2881 `/usr/bin/intcad --control 7878 --sample`,
  `/proc/2881/exe` `acc0ab4c…faa7` (matches)
- `control ui.inspect '{}'` → `{"id":1,"ok":true,…}` first try: adapter `Vulkan · llvmpipe (LLVM 20.1.2,
  256 bits)`, `assistant {"host":"available","open":false}`, `documents 1`, `dialog null`

Read-only facts:
- **Account chip: signed out.** Titlebar chip is the `Account` (person glyph) signed-out state; Work Items
  shows “Sign in to make changes” + “Sign in”. App log: `account: saved sign-in check failed (identity
  storage could not be used)`, `account: the sign-out state could not be read; account restore and actions
  stay closed`. Cause seen read-only: `gnome-keyring-daemon` logs `keyring was in an invalid or unrecognized
  format: /home/intcad/.local/share/keyrings/login.keyring` at boot (file is the app-written `[keyring]`
  text format, 29916 B); no `collection/login` in Secret Service. A daemon restart did not fix it; no
  keyring file was edited. Recorded and continued per dispatch; controller batches sign-ins.
- **Assistant label:** opened once (Assistant icon) and expanded → `Using CommandCode` / `Ready`, model
  `DeepSeek V4.1 Fla…` (CommandCode remains in saved prefs `mastra_custom` name `CommandCode`,
  url `https://api.commandcode.ai/provider/v1`). No Connections/key field opened; Assistant closed again.
- **Tickets entry:** visible in right rail (`Tickets` selected); Work Items panel **is open** on launch
  (pre-existing saved right-rail prefs from R4, “Open a project folder to use Work Items.”) — not
  auto-opened by a fresh default, noted as a divergence from the “panel not auto-opened” expectation.
- **Folders moved:** `R2v2 Block`, `R2b Linux Block` → `~/R4-archive` (above).

Screenshots (`/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng/20261215T052324Z-3499022/screenshots/`):
`r5-prov-p4-lnx-eng-01.png` (launch), `…-02.png` (Assistant sheet), `…-03.png` (expanded: Using CommandCode / Ready),
`…-04.png` (final, Assistant closed).

## 2. Blind VM `b4lnx-blind` — upgrade in place

Pre-state: R4 installed, `Version: 0.1.4-1`, `/usr/bin/intcad` `97e52b6c…15d0`, service inactive, app
closed after cold boot; git 2.43.0 untouched (`apt-get install -y ./…deb` only, Git not reinstalled).
Nothing moved; home listing (`ls -1 ~`): `cua-driver-serve.log Desktop Documents Downloads
intcad-0.1.4-linux-x86_64.deb intcad-e2e Music Pictures Public Templates Videos` (hidden: `.cache .config
.cua-driver .gnupg .ICEauthority .local .profile .ssh .sudo_as_admin_successful .Xauthority .xsession-errors`;
no `R*` project folders).

Commands:
```
systemctl --user stop intcad-e2e.service                # EXIT=0
printf 'intcad' | sudo -S -p '' env DEBIAN_FRONTEND=noninteractive \
  apt-get install -y ./intcad-0.1.4-linux-x86_64.deb    # EXIT=0: installed 0.1.4-1 over 0.1.4-1
cd ~/intcad-e2e/run && nohup ./run-app.sh >/dev/null 2>&1 </dev/null &
```
After:
- `dpkg -s intcad` → `Status: install ok installed`, `Version: 0.1.4-1`
- `/usr/bin/intcad` `acc0ab4c…faa7` — **matches expected**; `intcad-cli` `8e6a8e0e…6463`; `agent.json`
  `4d5de9e0…1b9` (match); `intcad --version` `0.1.4`; `intcad-cli --version` `0.1.4`; `git --version`
  `2.43.0`
- running: unit `intcad-e2e` `active`, PID 5134 `/usr/bin/intcad --control 7878 --sample`,
  `/proc/5134/exe` `acc0ab4c…faa7`; `control ui.inspect '{}'` → `{"id":1,"ok":true,…}` adapter
  `Vulkan · llvmpipe`, `assistant {"host":"available","open":false}`, `documents 1`, `dialog null`
- A host-reboot **Crash Reports** dialog (“Closed unexpectedly”, Intcad 0.1.4 started 2026-12-15T16:08:43Z
  ended without a clean exit) was on screen at launch; closed it once via its Close button, no report sent.

Read-only facts:
- **Account chip:** shows the signed-in credits chip (`L` avatar + `986`), from the stored R4 identity.
  But the login keyring was **locked** after cold boot (`collection/login Locked b true`), so the first
  launch logged `identity storage could not be used` / `local restart candidate stays signed out until
  its bounded online check finishes`. Per brief §2 I unlocked the existing keyring the R1 way
  (`busctl --user call org.freedesktop.secrets … Unlock ao 1 /org/freedesktop/secrets/collection/login`
  → `Locked b false`; keyring file not rewritten) and relaunched via `run-app.sh`. Last log lines:
  `account: authenticated commit authority installed for the verified session`. Never signed in.
- **Assistant label: NOT “Using CommandCode”.** Opened once and expanded: header reads `Not connected`
  with `Connections` pane (“Nothing is connected yet. Sign in or add a key below.”), collapsed sheet reads
  `Sign-in needed · Mastra · Connections`; re-checked after keyring unlock + relaunch, same. Saved prefs
  on disk have `mastra_custom: []` and `agent_models: {}` (only `settings.json` `modelUseCounts` mentions
  commandcode). The Connections pane was shown by Expand; no key field/reveal button or connection was
  clicked/edited. **Controller action needed:** configure the CommandCode connection / full sign-in on
  this VM.
- **Tickets entry:** visible by default in right rail (`Tickets`, 76×48); right rail panel **not**
  auto-opened (no Work Items panel; canvas full width). Nothing opened; `documents 1` startup sample.
- **Folders:** nothing moved (blind).

Screenshots (`/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-client-154-agent-first-3404b11b3e72-b4lnx-blind/20261215T160910Z-659776/screenshots/`):
`r5-prov-b4lnx-blind-01.png` (launch + crash dialog), `…-02.png` (dialog closed), `…-03.png` (Assistant
sheet: Sign-in needed), `…-04.png` (expanded: Not connected / Connections), `…-05.png` (after keyring
unlock), `…-06.png` (after relaunch), `…-07.png` (Assistant reopened: Sign-in needed), `…-08.png` (final).

## Notes / limits
- Only the two Linux VMs were touched; Windows VMs/package folder untouched; no host package file changed.
- Both Linux keyring files carry app-written `[keyring]` text data that gnome-keyring 46.1 rejects on cold
  boot (`invalid or unrecognized format`); p4-lnx-eng therefore stays signed out, b4lnx-blind only became
  unlocked after an explicit Secret Service Unlock + relaunch. Controller should batch sign-ins / decide
  keyring rebuild.
- Simpler alternatives: none tried beyond the brief (no uninstall; direct apt upgrade succeeded on both).
