# Plan 4 R8 — Windows provisioning (`p4-win-eng` only)

Date: 2026-12-18, host UTC 21:41–21:54. Package source `develop`
`a46e21ca4c92b92219fa843d3e1ea82918d7f6b6`
(`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/a46e21ca4c92b92219fa843d3e1ea82918d7f6b6/`).
Harness `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, source
`/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` (clean at `9d647860`), `--platform windows`,
task `p4-win-eng` (domain `intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng`, SSH 127.0.0.1:26811).
Verbs used: `status`, `ssh`, `scp` (harness key, same options as the harness `scp_to_guest`), `control`
reads (`ui.inspect`, `ui.rects`, `ui.agent_chat`), `shot`, `click` (three: rail Assistant open, sheet expand,
rail Assistant close). No `run/accept/build/clean/stop/up/down`. No sign-in, account menu never opened,
"Sign in" button never clicked, Connections / key field never opened, no preference changed, no secret
read or printed. No other VM touched: `b4lnx-blind` and `b4win-blind` stayed `paused`.

## 0. Host package + VNC port + clock

```
cd <PKG_DIR> && sha256sum -c SHA256SUMS
intcad-0.1.4-linux-x86_64.deb: OK
intcad-0.1.4-linux-x86_64.tar.gz: OK
intcad-0.1.4-windows-x64.msi: OK        EXIT=0
```
MSI `5cd91c3147fd90aeb70a4eed64268df84a42eed15dcb9b9d13c7c960d45d2367` (= dispatch), 156,779,244 B.

VNC port: `meta.json` **5912**, `virsh dumpxml` **5912** — agree; `meta.json` not edited (5912 → 5912).

Clock: guest `2026-12-18 21:41:26Z` vs host `21:41:21Z` (the 5 s is ssh latency); end guest `21:54:24Z` vs
host `21:54:25Z`. **Agree within seconds.**

## 1. Pre-state (R7 running, failed sign-in state)

- `intcad.exe` pid 2520 `--control 7878 --sample`, R7 binary `A60407F4…912A6355`.
- Screenshot 00: tabs `R2v2-Block` ×2 (+3 more), Assistant sheet "Done — Changes: 2, one undo step",
  Tickets panel "Sign in to make changes" + `Sign in` button, goal "Make this block meet both requirements —
  Stopped — 0/2 requirements met · 2/4 tasks included"; **account chip `Checking…`**.
- Home dirs: `.cua-driver, Contacts, Desktop, Documents, Downloads, Favorites, Links, Music, OneDrive,
  P4-R1-Windows-Box, Pictures, R2v2-Block, R2v2-Block-mastra-code-1-19-1, R2v2-Block-mastra-code-1-19-1-2,
  R2v2-Block-mastra-code-1-19-1-3, R2v2-Block-mastra-code-1-19-1-4, R4-archive, R5-archive, R6-archive,
  Saved Games, Searches, Videos`.

## 2. Credential Manager counts (names and counts only)

Method (each time): from ssh, `Register-ScheduledTask IntcadCredList` (principal `intcad`, LogonType
Interactive, action `cmd /c cmdkey /list > C:\intcad-e2e\cred-list.txt`), `Start-ScheduledTask`, count the
`Target:` lines in the guest with ids masked, then `Unregister-ScheduledTask` and delete the file
(verified each time: `task=False file=False`; verified again at the end). `cmdkey /list` prints target
names, types and user names only — no secret was read.

| when (guest UTC) | total | `scope/…/operation/…` | `scope/…/lease/…` | `credentials/index/chunk/N` |
|---|---|---|---|---|
| before install, R7 running — 21:42:01 | **385** | **217** | **105** | 46 |
| R8 +2 min — 21:49:03 | **242** | **89** (45 proof + 44 settlement) | **105** | 28 |
| R8 +5 min — 21:52:10 | **242** | **89** | **105** | 28 |

(R8 process start 21:47:01Z.) Of the totals, one entry is not Intcad's (`WindowsLive:target=virtualapp/
didlogical`); so Intcad held 384 before, 241 after.

Other entry names at +2/+5 min (count): `identity/<id>/session/<n>/access|meta|refresh` (2 each — was 1 each
before, i.e. a second session number appeared), `identity/<id>/session/active|commit|owned` (1 each),
`auth/product_session` (1, **new under R8**), `auth/session_binding`, `account/id`, `install/id`,
`install/credential`, `login/commit`, `provider/account`, `provider/access_token`, `credentials/index/head`
(1 each), and the Assistant's `mastra/custom/CommandCode` (`SolidCraft agent chat`) — **still present**.

Result vs expectation: the sweep ran once (−128 operation entries = 64 operations × proof+settlement, −18
index chunks, +3 new) and then **stopped at 242**; it did not fall "to a few dozen" within 5 minutes. No
lease entry was removed (105 → 105 → 105).

## 3. Stop, move, upgrade, relaunch

```
Get-Process intcad | Stop-Process -Force        # pid 2520 gone; nothing left under \Intcad\
New-Item -ItemType Directory C:\Users\intcad\R7-archive
Move-Item <each> C:\Users\intcad\R7-archive\     # all ok=True
scp <PKG_DIR>/intcad-0.1.4-windows-x64.msi → C:/intcad-e2e/dist/intcad-0.1.4-windows-x64.msi   # EXIT=0
Get-FileHash …msi → 5CD91C3147FD90AEB70A4EED64268DF84A42EED15DCB9B9D13C7C960D45D2367 (match), 156779244 B
Start-Process msiexec /i C:\intcad-e2e\dist\intcad-0.1.4-windows-x64.msi /qn INTCAD_RUNTIME_TERMS=1 /l*v C:\intcad-e2e\r8-msi.log -Wait
  # msiexec exit 0   (host 21:42:30 → 21:46:45, no uninstall)
  # log: "Product: Intcad -- Installation completed successfully." / "Installation success or error status: 0."
Start-ScheduledTask -TaskName IntcadE2E          # pid 980 started 21:47:01Z
```

Folders moved (app closed) into `C:\Users\intcad\R7-archive\`: `R2v2-Block`,
`R2v2-Block-mastra-code-1-19-1`, `R2v2-Block-mastra-code-1-19-1-2`, `R2v2-Block-mastra-code-1-19-1-3`,
`R2v2-Block-mastra-code-1-19-1-4`. `R3-Other*`, `A0*`: none. Untouched: `P4-R1-Windows-Box`, `R4-archive`,
`R5-archive`, `R6-archive`. Home dirs after: `…, P4-R1-Windows-Box, Pictures, R4-archive, R5-archive,
R6-archive, R7-archive, …`.

Installed files:

| file | SHA-256 | expected | result |
|---|---|---|---|
| `C:\Program Files\Intcad\intcad.exe` (FileVersion `0.1.4`, 248,725,504 B) | `5B4DABFABDD2F59BB58D2727B4DC7C8464FE45648D6EB62CA7A8DAC49A4D4555` | `5b4dabfa…9a4d4555` | **match** |
| `…\mastra-agent\agent.json` | `0B07B93803002F7D872C59EDAF06699A325FE5D0EE8E99AF73151D6B6A0F9653` | `0b07b938…6a0f9653` | **match** |
| `…\intcad-cli.exe` | `4E898A1E28ACAB3AB36B4987E5E625980501CE048927C975E7041C6936E94239` | none given | — |

Running: pid 980 `"C:\Program Files\Intcad\intcad.exe" --control 7878 --sample`.
`control ui.inspect '{}'` → `{"id":1,"ok":true,…}`, `documents 1`, `dialog null`. **Control channel
answers: yes.**

## 4. Account chip timeline (R8, process start 21:47:01Z)

| when | chip | elsewhere on screen | shot |
|---|---|---|---|
| +15 s (21:47:16) — the "+30 s" reading | person icon + **`Checking…`** | Tickets panel: "Sign in to make changes" + `Sign in` | 01 |
| +2 min (21:48:58) | person icon with an **orange dot** + **`Account`** | same | 02 |
| +5 min (21:52:03) | person icon with orange dot + **`Account`** | same | 03 |
| +7 min (21:54) | same | same | 05, 06 |

- `Checking…` resolved inside 2 minutes — to **not signed in** (`Account`, no avatar, no credits).
- **No message about secure account storage / "restart Intcad" was visible** at any reading (title bar,
  Tickets panel, no dialog, `ui.inspect` `status null`). **So the app was NOT restarted.** The account menu
  was not opened, so any text inside it is unread; the meaning of the orange dot is unread.
- `control ui.agent_chat '{}'` now answers `ok:false` — `"the host has no commit authority for this
  controlled entry"`, `code AuthUnavailable`, `retry never` (before and after the Assistant was opened).
  Under R7 on 12-18 morning the same read returned the chat state with login `signed_in`.
- **Not signed in. Needs a sign-in code from the controller.**

## 5. Other read-only facts

- **Recovery dialog:** none (`dialog null`, app opened `Sample Plate`). Nothing clicked.
- **Assistant header:** opened once; `Mastra  Starting…` for ~1.5 min (still starting at 50 s), then expanded
  header **`Using CommandCode`** › **`Ready`**, model `DeepSeek V4.1 Fla…`, mode `Build`, empty conversation.
  Closed again with the rail button (`assistant.open false`).
- **Tickets entry:** visible in the right rail; the rail panel was already open on Tickets at launch
  (restored state, as in R6/R7) showing "Sign in to make changes / Sign in" and "Open a project folder to
  use Work Items."; the R7 "Create a project for this design" button is not shown in this state. Left as
  found.

## 6. End state

App running (pid 980), `Sample Plate`, Assistant closed, no dialog, Tickets rail panel open as launched,
chip `Account` (not signed in). One-off task `IntcadCredList` and `C:\intcad-e2e\cred-list.txt` deleted.

## Screenshots

`/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/`
- `r8-prov-p4-win-eng-00.png` — before: R7, `R2v2-Block`, chip `Checking…`, "Sign in to make changes"
- `-01` — R8 +15 s: `Sample Plate`, chip `Checking…`
- `-02` — +2 min: chip `Account` (orange dot)
- `-03` — +5 min: same
- `-04` — Assistant sheet `Mastra  Starting…`
- `-05` — expanded: `Using CommandCode` / `Ready`
- `-06` — final (Assistant closed; state confirmed by `ui.inspect`, image not re-read)

## Notes / unexpected

- **Sign-in did not come back under R8**: `Checking…` → `Account` (not signed in). No restart prompt seen,
  so no restart was done.
- **The credential sweep stopped after one pass**: 385 → 242 at +2 min, unchanged at +5 min. 89 operation
  entries and all 105 lease entries remain; the dispatch expected "a few dozen".
- The first chip reading was taken at +15 s, not +30 s (timing slip); it showed `Checking…`.
- `ui.agent_chat` refuses with `AuthUnavailable` while not signed in, so the Assistant's model/connection
  were read from the screen only.
- `C:\intcad-e2e\run` still absent (no launcher app logs). `ui.help about` not run.

**READY for an acceptance run:** NO — installed, running and correct build, but **not signed in**; needs a
sign-in code. After sign-in, re-count the Credential Manager (242 now; R7 failed at 384).
