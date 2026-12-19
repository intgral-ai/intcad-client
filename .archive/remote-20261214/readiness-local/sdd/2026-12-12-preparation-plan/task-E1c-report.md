# E1c: real-window acceptance of the local joint snapshot

Status: **DONE_WITH_CONCERNS.** Both platforms ran in order: Linux `j014l` first, then Windows `j014w`. They never ran at the same time. Both VMs are now shut off, with their disks and evidence kept.

- The A1 and D1 cases pass on both platforms, except at 1600 requested on Windows, where the entry is off the 1024 px guest screen.
- C1 passes for the states the platform can show. On Linux Git is present, so the full happy path ran. On Windows Git is missing, so the install-guidance path ran.
- `accept` steps 3–8 are still `BLOCKED` with `AuthUnavailable` on both platforms.
- Assistant writes are `BLOCKED (#154 route absent)`.

The concerns are the ones listed under [Findings](#findings-and-concerns), including a download that the Windows harness made.

## Build and evidence identity

| | Linux (`j014l`) | Windows (`j014w`) |
| --- | --- | --- |
| Source | `/home/hyjing/Code/intgral/client-014-joint`, `local/v014-joint-rehearsal` | same |
| Commit | `ca0f2b19d978b1ffc0a06a22bbe4337e0bef0016` | same |
| Dirty state | 0 files (dirty hash `e3b0c44298fc`, empty). Re-checked clean after both runs. | same |
| Build values | Synthetic offline values from the brief: `client_01J00000000000000000000000`, `https://verify.example.invalid`, `https://product.example.invalid` | same |
| Package | Direct Linux binary. Ubuntu 24.04 builder image `1a8d3cb51a61…9c419a75`; fingerprint `ced1a7940852639a`. | GUI-only MSI. cargo-xwin `x86_64-pc-windows-msvc` exe; MSI built in the guest with WiX 5.0.2; fingerprint `0f31856106eaffc0`. |
| App SHA-256 | `2cd92f81f63b149cdc7e04d1b9d826a69e44f3d14fd4df434c8e28cee9918a96`. The guest binary has the same hash. | exe `76662235cd22339f685bcc975287f9ac3c644956f73a2b32f2e639fb7bb7ff6d`. The installed `C:\Program Files\SolidCraft\solidcraft.exe` has the same hash. |
| MSI SHA-256 | — | `53cab5df3471f56a097fe6f406c340a0e8a044412ff1df966c807881bdd7f64c` (`Intcad-ca0f2b19d978-af6ee98f5f014a1ab78ada4fd47e1d74.msi`) |
| VM | `intcad-e2e-client-014-joint-17e40928bfb1-j014l`. XFCE/X11, screen 1440×900, scale 1.0, Vulkan llvmpipe. | `intcad-win-client-014-joint-17e40928bfb1-j014w`. Windows 11 24H2 Eval, 1024×768 VGA desktop, DX12. |
| Evidence directory | `~/.local/state/intcad-e2e/runs/intcad-e2e-client-014-joint-17e40928bfb1-j014l/20261213T000238Z-356094/` | `~/.local/state/intcad-e2e/windows/runs/intcad-win-client-014-joint-17e40928bfb1-j014w/20261213T002413Z-488491/` |
| VM state at the end | shut off (`stop`) | shut off (`stop`) |

Screenshots and logs stay in those directories only. None were copied into a repository.

## Results

Status values are `PASS`, `FAIL`, `BLOCKED` and `NOT_RUN`. "zh" means the app language was set to 中文.

### `accept` (from `report.json` and `REPORT.md`)

| Step | Linux | Windows |
| --- | --- | --- |
| 1. Build the selected source | PASS | PASS |
| 2. Deploy and start from the expected path | PASS (hashes match) | PASS (hashes match) |
| 3. Open sample and see model | BLOCKED | BLOCKED |
| 4. Real drag rotates the model | BLOCKED | BLOCKED |
| 5. Click a face selects it | BLOCKED | BLOCKED |
| 6. Open Assistant and a control responds | BLOCKED | BLOCKED |
| 7. Resize and Assistant stays in place | BLOCKED | BLOCKED |
| 8. Panel control after resize | BLOCKED | BLOCKED |
| Overall | BLOCKED (exit 1) | BLOCKED (exit 1) |

Steps 3–8 are blocked for the same reason as before. `ui.documents` answers `{"error":"the host has no commit authority for this controlled entry","errorDetails":{"code":"AuthUnavailable","retry":"never"}}` (`logs/ui-documents-error.json`). `REPORT.md` shows an empty reason, `control ui.documents failed (1):`, because the CLI prints that error JSON on stdout and `accept.py` reports only stderr.

`ui.window`, `ui.prefs` and `ui.help` are refused the same way. `ui.rects`, `ui.resize` and `ui.inspect` answer.

### A1: account entry

| Case | Linux | Windows |
| --- | --- | --- |
| Entry shown | PASS: **Account** in the title bar | PASS: **Sign in** (登录 in zh) |
| Panel content | PASS: "Intcad account" and "Intcad can't access secure account storage. Unlock your system's credential store or close other Intcad windows, then restart Intcad." No sign-in control: `ui.rects` lists no `account:*` controls. | Recorded: "Intcad account", "Chat and Review need an Intcad account. Modeling works without one." and a **Sign in with browser** button (`account:sign_in`). It was not pressed. |
| 1600 requested | Actual **1600×850**. PASS: opens and closes. The window is wider than the 1440 screen, so the panel's right edge is cut off by the screen (`a1-1600-open.png`). | Actual **1600×720**. **BLOCKED**: the entry is drawn at screen x≈1417, outside the 1024×768 desktop, so it can't be clicked (`a1w-1600-closed.png`). |
| 1100 requested | Actual **1100×720**. PASS | Actual **1100×720**. PASS |
| 800 requested | Actual **960×720** (960 minimum). PASS at 960 | Actual **800×720**. PASS |
| 700 requested | Actual **960×720** (960 minimum). PASS at 960 | Actual **700×720**. PASS; the entry shrinks to a 32 px icon. |

Widths were requested with `ui.resize` and read back from X11 (`xdotool`) on Linux and from Cua `list_windows` on Windows. Opening and closing used real pointer clicks on the entry. Closing was confirmed by screenshot, and on Windows also by the `account:*` controls disappearing. Screenshots: `a1-<W>-{closed,open,closed-after}.png` and `a1w-<W>-…png`.

### D1: Tickets default

| Case | Linux | Windows |
| --- | --- | --- |
| Fresh profile shows **Tickets** in the right rail with no preference change | PASS (`01-started.png`; `app.ron` has `part_tickets:true`) | PASS (`d1w-fresh-placed.png`; `app.ron` has `part_tickets:true`, `language:"system"`) |
| Layout label "Show Tickets in the right rail" and note "Adds the project's part tickets to the right rail. On by default." | PASS (`d1-layout-en.png`, `d1-layout-en-note.png`) | PASS (`d1w-layout-en.png`, `d1w-layout-en-note4.png`) |
| zh: 在右侧栏显示工单 / 在右侧栏加入项目的零件工单。默认开启。 | PASS (`d1-layout-zh-note.png`) | PASS (`d1w-layout-zh-note.png`) |
| Turn off: the rail item disappears | PASS: after OK, `rail:item:tickets` is gone (`d1-off-applied.png`; `part_tickets:false`) | PASS (`d1w-off-applied.png`) |
| Restart: still off | PASS. New PID 5781 started 00:16:28; zh UI; no Tickets item (`d1-after-restart.png`, `logs/d1-prefs-and-process.txt`). | PASS. New PID 5732 started 18:43:39 guest time; zh UI; no Tickets item (`d1w-after-restart.png`). |

Restart method:

- **Both platforms:** the app was closed with a real click on the title-bar ×.
- **Linux:** the tool's `run` deletes `XDG_DATA_HOME` (the profile), so I relaunched over `ssh` with the tool's own `systemd-run` line from `run-app.sh`, minus its `rm -rf` lines.
- **Windows:** I used the tool's `IntcadE2E` scheduled task. Its `run-app.ps1` removes only the legacy `SolidCraft\data\app.ron`; this build uses `Intcad\data\app.ron`.

### C1: project setup

All C1 cases ran at **1024×720** (`ui.resize`), in English and zh, through the start page's **New design**, then **New Project** (name, folder, Create), then the **Version history** step.

| Case | Linux | Windows |
| --- | --- | --- |
| Git in the VM | Present: `git version 2.43.0` at `/usr/bin/git`; no global identity | Missing: no `git` on PATH and no `C:\Program Files\Git` |
| Version-history step opens after Create (en, zh) | PASS (`c1-en-baseline2.png`, `c1-zh-baseline-b.png`) | PASS (`c1w-en-baseline2.png`, `c1w-zh-baseline2.png`) |
| Missing-Git install guidance and 2.26/2.34 note | NOT_RUN: Git is present | PASS, en and zh. The Windows install text and the note "Version history needs Git 2.26 or later. … needs Git 2.34 or later." are shown in both languages. |
| Git for Windows link | NOT_RUN: Linux shows no link, by design | PASS, zh, clicked once. It launched the system browser, Microsoft Edge (`msedge` processes 0 → 12), which opened on its own first-run wizard ("Make Microsoft Edge your own"), hiding the page (`c1w-zh-link-clicked.png`). I did not go through the wizard and stopped `msedge`. `Downloads` held only `desktop.ini` before and after. Nothing was installed. The link label is correct in en and zh; I did not click it again in en. |
| Confirm stays disabled when Git is missing | NOT_RUN | PASS, en and zh. Confirm is **not offered at all**: the only button is Close (关闭). No `.git` was created in `e1c-zh` or `e1c-en`. |
| Name and email form | PASS, en and zh. Shown first and empty; confirm stays disabled until both are filled (`c1-zh-baseline-b.png`, then `c1-zh-identity-filled2.png`; `c1-en-identity2.png`). | NOT_RUN: Git is missing |
| Technical details: collapsed, expands, Copy | NOT_RUN. With Git present the step shows Technical details only after a preview or confirm error, and I could not reach one in a real window (see the nested-folder finding). | PASS, en and zh. Collapsed at first; expands to the raw text "could not run `git`: program not found; install Git to use versioned Work Items"; collapses again. **Copy details** (复制详情) replaced a sentinel on the guest clipboard with exactly that text, read back through Cua `clipboard_read` (`c1w-*-details-{open,collapsed}.png`). |
| Confirm creates the baseline once | PASS, en and zh. A single click on "Create repository and baseline" (创建仓库和基线) gave "Version history is ready." (版本历史已就绪。), branch `main` and the commit id. The confirm button is then replaced by Close only. On disk each repository has **exactly 1 commit**, before and after closing: `e1c-zh` `513d9673…`, `e1c-en` `1128683e…`, both "Initialize the project baseline" by `E1C Tester <e1c@example.invalid>`. The identity is repository-local; the global `user.name` stays unset (`logs/c1-git-readback.txt`). | NOT_RUN: Git is missing |
| Old Git (< 2.26) | NOT_RUN: no old Git in either VM; installing one is out of scope | NOT_RUN: same |
| Interrupted confirmation | NOT_RUN: can't be caused in a real window without faking a failure | NOT_RUN: same |
| Readback | NOT_RUN: depends on an interrupted confirmation | NOT_RUN: same |

### Assistant writes

| Case | Linux | Windows |
| --- | --- | --- |
| Assistant ticket writes | BLOCKED (#154 route absent). Not attempted. | BLOCKED (#154 route absent). Not attempted. |

## Findings and concerns

1. **Control channel: `AuthUnavailable`.** "the host has no commit authority for this controlled entry" blocks `accept` steps 3–8 on both platforms. It also refuses `ui.window`, `ui.prefs` and `ui.help`, so About, the version and the commit couldn't be read through control. The title bar shows `v0.1.4`.
2. **Window widths.** Linux still enforces a 960×600 minimum: 800 and 700 requested both became 960. Windows has no minimum and honoured 700. At 1600, both windows are wider than their guest screens.
3. **Untranslated text in the zh UI.** These are visual and textual observations; I didn't trace them in code.
   - The New Project refusals show raw English: "project: the project folder would be inside the IntCAD project at `/home/intcad/e1c-zh`; choose a folder outside it" and "… would be inside another Git repository rooted at `/home/intcad/e1c-outer` …" (`c1-zh-nested2.png`, `c1-zh-preview-failed2.png`).
   - Three exclusion lines in the baseline step are English: ".intcad/cache/ (local cache, never committed)", "draft staging and recovery journals under .git/intcad-work-items/", and "Files not named in the baseline preview are excluded. Select additional project dependencies explicitly." (`c1-zh-applied2.png`).
4. **Linux Technical details can't be reached.** I tried to reach a preview error in a real window by choosing a folder inside a Git repository.
   - Choosing the folder inside the IntCAD project `e1c-zh` was refused in the New Project window.
   - So was choosing a folder inside a plain repository. For that I created the fixture `~/e1c-outer`, with `git init` only, in my own guest. It is left inside the stopped VM.
   - Both refusals happen before the Version history step, which has its own Technical details and Check again. The step was never shown, so Technical details stays `NOT_RUN` on Linux. Nothing was left behind by the refused attempts.
5. **Layout after confirm, at 1024×720 (minor; judge from the screenshots).**
   - The plan rows still read "Create a new repository at …" above "Version history is ready."
   - The Branch and Commit rows are below the fold until you scroll (`c1-zh-applied2.png`, `c1-zh-applied-scrolled2.png`).
   - The next Version history window opened already scrolled, so the intro and the identity note were hidden (`c1-en-baseline2.png`). This followed my scrolling of the earlier zh window, so the scroll offset probably carries over.
6. **Git missing: no confirm button at all.** The brief expects confirm to stay disabled. In this build there is only Close. Nothing is written either way.
7. **Downloads made by the Windows harness, not by me.** On a fresh VM, the canonical Windows `run` installs the MSI toolchain inside the guest: it downloaded the .NET SDK 8.0.428 (285,304,526 bytes from `builds.dotnet.microsoft.com`) and installed WiX 5.0.2 (`logs/run.log`). The earlier `ac014w1212` run did the same. I read the "no downloads" rule as covering the product under test. If that reading is wrong, the Windows run needs a VM with the toolchain already installed.
8. **Tool defects (not changed).**
   - Linux `intcad-e2e … key` and `… type` exit with `META: unbound variable`: `cmd_key` and `cmd_type` skip `require_source`. I used `xdotool` over `ssh` on the guest's own X display `:0` instead.
   - On Windows, `key alt-F4` hung vncdotool. I killed only my own process (PID 947657, VNC port 5900, which is `j014w`). I then closed Edge with `Stop-Process msedge` in the guest and sent a plain `alt` key to release any held modifier.
   - A Windows title-bar drag over VNC didn't move the window. I placed it with Cua `set_window_frame` inside the guest at (0,0), 1024×720.
   - On Windows, egui tooltips showed only after a real pointer move. I moved the pointer with wheel-up "clicks" (button 4) through the CLI.

### Inputs and aids used

- **Real input:** CLI `click` and `drag` over VNC on each VM's own display. Keys used `xdotool` in the Linux guest and the CLI `key`/`type` on Windows.
- **Control channel:** state reads (`ui.rects`, `ui.inspect`) and the `ui.resize` aid only.
- **Guest-side reads:** `ssh` for Git, files, `app.ron` and processes; Cua for window bounds and the clipboard.
- **Not used:** host input, host screenshots, real or network sign-in, Git installation, CI and subagents.
- **Scope:** no other task's VM, worktree or evidence was touched.

### Guest state left behind (both VMs stopped)

- **Linux:** projects `~/e1c-zh` and `~/e1c-en`, each with one baseline commit and a repository-local identity, and the fixture `~/e1c-outer`. Preferences are `language:"en"`, `part_tickets:false`.
- **Windows:** projects `C:\Users\intcad\e1c-zh` and `e1c-en`, both without `.git`; the .NET SDK in `C:\dotnet` and WiX in `C:\wix`; Edge's first-run state started. Preferences are `language:"en"`, `part_tickets:false`.

## Evidence files

**Linux** (`…/j014l/20261213T000238Z-356094/`):

- Report: `REPORT.md`, `report.json`, `STATUS.md`.
- Logs: `logs/build.log`, `run.log`, `app.log`, `app-e1c-session.log`, `artifact-in-guest.txt`, `about.json`, `ui-documents-error.json`, `d1-prefs-and-process.txt`, `c1-git-readback.txt`.
- Screenshots: `01-started.png`, `a1-*`, `d1-*`, `c1-*`.

**Windows** (`…/j014w/20261213T002413Z-488491/`):

- Report: `REPORT.md`, `report.json`, `STATUS.md`.
- Package: the MSI and its `.sha256`.
- Logs: `logs/build.log`, `run.log`, `app.err.log`, `app.out.log`, `app.err.e1c-session.log`, `first-inspect.json`, `about.json`, `ui-documents-error.json`, `ui-prefs-error.json`, `e1c-guest-state.txt`.
- Screenshots: `01-started.png`, `a1w-*`, `d1w-*`, `c1w-*`.

## Staging phase 2

Result: **#164 symptom reproduced on a same-build reinstall.** After `accept`'s forced stop and MSI reinstall of the same staging build, the app stayed at "Restoring your previous sign-in…" for more than 5 minutes. Per the brief I stopped there:

- I did not sign out, press Try again, or uninstall.
- The VM and the app are **left running** in that state so it can be inspected. They were not stopped.

All times are host UTC. The Windows guest clock reports UTC exactly 6 hours earlier, so guest times below are corrected by +6 h.

Screenshots of the account panel show the email address, and one shows an account ID. They stay private on this machine. This report records only that an email or an account ID was shown.

### Staging build (phase 1, for reference)

| Item | Value |
| --- | --- |
| Source | `client-014-joint` `ca0f2b19d978b1ffc0a06a22bbe4337e0bef0016`, clean (re-checked at the end) |
| Task and VM | `j014w`, `intcad-win-client-014-joint-17e40928bfb1-j014w`, reused (no toolchain download) |
| Build values | Staging: client `client_01M8205E95ZKPY42WNT66T30D9`, verification origin `https://poetic-pencil-17-staging.authkit.app`, product origin `https://api-staging-aa070348.up.railway.app` |
| exe SHA-256 | `35c098f02a17ebc5cdfecd1c973bbc4d0cfbda018d9b19ecd60bb742db50fb42`. The installed exe matched at both installs. |
| MSI SHA-256 | First install: `438a596eb2ef04e0b59fd21b73c5c5ec67f8dee51825b39930001d04058d3561`. Reinstall by `accept`: `2f0b4c4e6c770bc441600e1fa61a058f0c674d50573463c145a6cd0804a493f2`. Same exe, new MSI. |
| Sign-in | Sign in with browser was pressed once at 01:06:36Z; the code was shown by 01:06:41Z. The user completed sign-in in their own browser. No credential was typed in the VM. |

The tool's artifact folder is per commit. The staging exe replaced the earlier synthetic E1c exe there; its hash is recorded above in this report.

### Results

| Step | Time (UTC) | Status | Observation |
| --- | --- | --- | --- |
| 1a. Close stale Crash Reports | 01:10:20Z | PASS | Closed with its Close button. It reported the earlier session, which ended uncleanly when the VM was stopped with the app running. |
| 1b. Left the waiting step, signed in | 01:10:09Z | PASS | The panel showed steps Browser ✓, Confirm ✓, **3 Done**, and "Signed in as …" (email shown). The title-bar entry showed an avatar and the credits. |
| 1c. Account panel | 01:10:37–01:10:50Z | PASS | Email shown. **Credits: 770 available.** Controls: Switch account, Sign out, Delete account (none pressed). The panel closed on a second click. |
| 1d. App log | 01:11Z | PASS: no account errors | `account: no account session restored; CAD stays anonymous and offline` at launch, then `account: authenticated commit authority installed for the verified session`. Signed in, `ui.documents` answered normally (01:11:21Z). |
| 2. Restart restore (no reinstall) | close 01:11:28Z, relaunch 01:11:47Z, process start 01:11:51Z, signed in by **01:11:56Z** | PASS | Closed with the title-bar × (exited cleanly, 0 processes). Relaunched through the tool's `IntcadE2E` scheduled task, which keeps the `Intcad` profile. "Restoring your previous sign-in…" was **not seen**: the first sample with the app window, about 5 s after process start, already showed signed in. Log: `account: local restart candidate stays signed out until its bounded online check finishes`, then `account: authenticated commit authority installed for the verified session`. **Credits then read 769**, one less than 770 one minute earlier. The only actions in between were closing the panel, one `ui.documents` read, and the restart. No Assistant or other credit action. |
| 3. Tickets panel, signed in | 01:15:18–01:17:21Z | Offered, **disabled** | The rail Tickets preference was off from the E1c D1 test. I turned it back on (product default) in Preferences › Layout and pressed OK (01:15:58Z). I opened the E1c project `e1c-en.sc` from Recent and clicked **Tickets**. The panel is titled **Work Items**. **+ New Work Item** is shown but disabled (UIA `enabled=false`), under the banner "This project has no version history yet. Set it up to record Work Items and design changes." with **Set up version history**, and "No Work Items found in this checkout." Git is missing in this VM, as recorded in E1c. Nothing in the panel was pressed. |
| 3 (finding) | 01:16:26–01:17:49Z | FAIL (control) | After that restore and opening the project, `ui.documents` returned `AuthUnavailable`: **"the current account status is unavailable"**, three times over 1.5 min. The UI still showed signed in (account button: "Account: <email>, 769 credits available"). I did not check `ui.documents` between the restart and opening the project, so the trigger isn't isolated. |
| 4a. What `accept` does | — | Recorded | Windows `accept` runs `build` (exe reused when the fingerprint matches) and then `run`. `run` builds a new MSI, **force-stops the running app (`Stop-Process -Force`)**, reinstalls with `msiexec /i`, and relaunches through `IntcadE2E`. `run-app.ps1` removes only the legacy `%APPDATA%\SolidCraft\data\app.ron`; the `Intcad` profile and stored credentials are not reset. So `accept` is a **same-build reinstall over the signed-in install**, with an unclean app stop. |
| 4b. Credits before `accept` | 01:18:44Z | — | **769** |
| 4c. Restore after `accept` reinstall | process start **01:22:47Z**; still not signed in at **01:27:58Z** (5 min 11 s) | **#164 symptom** | The title bar showed **"Checking…"** from `accept`'s `01-started.png` (about 01:23Z) and in every sample through 01:27:58Z (`p2-41-restore-01…06`, `p2-44-final-state`). The account panel at 01:26:22Z showed **"Restoring your previous sign-in…"**, an account ID (not recorded), **Try again** and **Sign out**; neither was pressed (`p2-42-account-checking-panel.png`). The log has only `account: local restart candidate stays signed out until its bounded online check finishes`, with no later account line. The guest reaches both staging hosts on TCP 443 (`p2-guest-net-check.txt`). The crash folder's `sessions` entry was updated at the forced stop (01:22:48Z). |
| 4d. `accept` steps 1–8 | 01:19:01–01:23:50Z | 1 PASS, 2 PASS, **3–8 BLOCKED** | Step 1: exe `35c098f0…` reused. Step 2: installed exe hash matches. Step 3: `ui.documents` failed (the report shows an empty reason). At 01:27:48Z it answered `AuthUnavailable`: "the host has no commit authority for this controlled entry". Steps 4–8 were blocked by step 3, so **step 6 (Assistant) did not run and used no credits**. |
| 4e. Credits after `accept` | 01:26:22Z | Not shown | While restoring, the panel shows no credits figure. The last known value is 769. |
| 5. End state | 01:27:58Z | Stopped and reported | Per the #164 instruction, no further steps. Not signed out, not uninstalled. **VM `j014w` left running** with the app (PID 2248) in the restoring state. No other task was touched. |

### Evidence

- **Phase 1 and steps 1–3:** `~/.local/state/intcad-e2e/windows/runs/intcad-win-client-014-joint-17e40928bfb1-j014w/20261213T005941Z-1543403/`
  - Screenshots: `s1-started`, `s2-account-open`, `s3-after-sign-in`, `p2-00-start` … `p2-04-account-closed`, `p2-10-after-close`, `p2-11-restart-01…21`, `p2-20-layout-before`, `p2-21-tickets-on`, `p2-22-start-page`, `p2-23-tickets-panel(-b)`.
  - Logs: `run-cli.log`, `intcad-uia.txt`, `edge-uia.txt`, `p2-app.err.signed-in.log`, `p2-app.out.signed-in.log`, `p2-app.err.after-restart.log`, `p2-restart-poll.txt` (its UIA column is unusable because of a zsh word-splitting slip in my script; the screenshots are the evidence), `p2-tickets-uia.txt`, `p2-ui-documents-after-project.txt`.
- **Step 4 (`accept` reinstall) and the #164 symptom:** `~/.local/state/intcad-e2e/windows/runs/intcad-win-client-014-joint-17e40928bfb1-j014w/20261213T011903Z-2444744/`
  - Report and package: `REPORT.md`, `report.json`, the MSI and its `.sha256`.
  - Screenshots: `01-started`, `p2-40-after-accept`, `p2-41-restore-01…06`, `p2-42-account-checking-panel`, `p2-43-panel-closed`, `p2-44-final-state`.
  - Logs: `run.log`, `app.err.log`, `p2-app.err.after-accept-reinstall.log`, `p2-164-poll.txt`, `p2-accept-restore-poll.txt`, `j014w-staging-accept.log`, `p2-guest-net-check.txt`, `p2-ui-documents-error.json`.
- Some screenshots and UIA dumps contain the email address, or the account ID or user code. Keep them private.

### Notes

- **Input used:** real VNC clicks through the CLI. Window placement and reads used Cua inside the guest (UIA, `list_windows`). No text was typed into the app or Edge in this phase. No host input.
- **Edge in the VM:** left on the AuthKit email page from phase 1. Nothing was entered there.
- **Credits decrease:** the drop from 770 to 769 across a plain restart, with no Assistant use, is unexplained and worth a server-side look.

## #164 evidence

This section is complete. The experiments that needed a freshly signed-in start are under [Second sign-in](#second-sign-in-experiments-b2-clock-fix-6-minute-test-b3), and the conclusions are under [Judgement](#judgement).

All times are host (real) UTC. Evidence folder: `~/.local/state/intcad-e2e/windows/runs/intcad-win-client-014-joint-17e40928bfb1-j014w/164-evidence/` (`logs/`, `screenshots/`, `journal/<label>/`).

Reference times:

- **Sign-in completed: 01:09:31Z.** The identity journal `current.0`, `attempt.0` and `revoked.0` were all written then.
- **Last successful restore: 01:11:56Z.** That was the plain restart in phase 2, 2.4 min after sign-in.
- **Hang start: 01:22:47Z.** That was the `accept` relaunch, 13.3 min after sign-in and 10.9 min after the last restore.

### Environment finding: the guest clock is 6 hours slow

The Windows guest's UTC clock is **21,595–21,598 s (about 6 h) behind real UTC**.

- At 01:43:24Z real, the guest read `2026-12-12T19:43:24Z`, while the `Date` header from `api.workos.com` read `Sun, 13 Dec 2026 01:43:24 GMT`.
- The guest time zone is `UTC`. The host time zone is CST (−06:00). The VM uses `rtc base=localtime`.
- `w32tm` reported no sync status.

**Why this matters.** The client takes the access-token expiry either from `expires_in` (if present: local now + lifetime) or from the JWT `exp` claim, which is server time (`device_code.rs` `token_expiry_seconds`). Freshness is then judged against the local clock (`identity.rs` `fresh`/`clock_is_safe`). If the staging response has no `expires_in`, a guest clock 6 h slow makes a 300 s token look fresh for about 6 h. The client would never refresh, while the server rejects the token after 300 s. This was found by reading the code; it is not proven. A run with a corrected guest clock would settle it. It needs approval, because it changes the VM environment.

### A. Live evidence in the hung state

Starting state: hung, PID 2248, launched 01:22:47Z by `accept`.

| Item | Observation |
| --- | --- |
| A1. Duration and CPU | At 01:30:04Z the app had been "Checking…" for 7 min 17 s. CPU is about 0.45–0.73 s per 2 s, roughly 0.6–1.2 cores. The busy threads are about five **unnamed** threads that rotate between samples (system thread pool, probably the D3D software rasterizer repainting). The **main** thread is mostly waiting. Threads 30–31, working set 62 MB, handles about 644. Thread **`intcad-account-restart` (ID 9844) exists**: state Ready, about 31 ms CPU per 5 s (`logs/A1-*.txt`). |
| A2. Network | The app has **one established TLS connection to the staging API** (`153.52.255.36:443`, `api-staging-aa070348.up.railway.app`). It is replaced about every 74–80 s: the server closes it (`CloseWait`) and the app opens a new one (ports 61013 at 01:29:52Z, 61026 at 01:31:06Z, 61029 at 01:32:21Z, 61036 at 01:33:37Z, 61039 at 01:34:53Z). No half-open connection was seen. The app has **no connection to the AuthKit host or to `api.workos.com`**. The VM does reach `api.workos.com:443` (`HEAD /` returns 200) and the AuthKit host (TCP 443) (`logs/A2-*.txt`). |
| A3. On-disk state | `%APPDATA%\Intcad\data\` holds:<br>• `account-keyring.lock` (0 B, 00:35:35Z)<br>• `app.ron`<br>• `account\` with `mappings\`, `records\`, and `settlement-cursor-13e5….lock` (0 B, last write **01:11:52Z**)<br>• `identity\d44e…\` (the earlier synthetic build: `barrier.lock` only)<br>• `identity\d6c4…\` (staging): `attempt.0` 280 B (01:09:31Z), `attempt.lock`, `barrier.lock`, `current.0` 288 B (01:09:31Z), `refresh.lock` (0 B, last write **01:11:52Z**), `revoked.0` 232 B (01:09:31Z), and `status.0`/`status.1` 238–239 B, **rewritten every few seconds** (a `.slot-<pid>-<n>` temp file appears briefly).<br><br>The killed pre-reinstall process (PID 1856, 01:11:51–01:22:47Z) left **nothing written after 01:11:52Z** in these folders. Its file locks were released at exit. `%LOCALAPPDATA%\Intcad\crashes\` holds a session record for the current PID; it is byte-range locked by the running app and was not read.<br><br>**Credential Manager** (interactive session, target names only): 19 `… Intcad account [https://api-staging-aa070348.up.railway.app]` entries. They cover `identity/d6c4…/session/{active,commit,owned,1/access,1/refresh,1/meta}`, `auth/product_session`, `auth/session_binding`, `login/commit`, `install/{id,credential}`, `provider/{access_token,account}`, `account/id` and `credentials/index`, plus **`scope/494d…/operation/op_bYBUHle7W9wNJ2XI/{proof,settlement}`**. From `ssh` the vault shows `* NONE *`, because that is a different logon session. |
| A4. App log since launch | Only five lines. The last is at 01:23:07Z. The only account line is `account: local restart candidate stays signed out until its bounded online check finishes`. **Nothing is logged during the hang**: no error and no retry (`logs/A4-app.err.log`; stdout is empty). |

### Identity journal readings (non-secret slots)

The current time and `next` are both read on the guest clock. Full files are in `journal/<label>/`.

| Snapshot | Real time | Minutes since sign-in / since last restore | `attempt` | `status` (newest slot) |
| --- | --- | --- | --- | --- |
| S1, stuck (after B1) | 01:41:44Z | 32.2 / 29.8 | `attempt.0`: tombstone, `attempt_id` 0, `version` 1, `diagnostic_used` false, `sends` 0, `cooldown_step` 0. `attempt.1` absent. | seq 105: `sends` 1, `cooldown_step` 3, `started` = now − 5 s, `next` = now − 4 s |
| S2, stuck, +37 s | 01:42:21Z | 32.8 / 30.4 | Unchanged (tombstone) | seq 109: `sends` 3, `cooldown_step` 3, `started` = now − 40 s, `next` = now + 33 s |
| C1, hung, +90 s after relaunch | 01:46:44Z | 37.2 / 34.8 | Unchanged (tombstone) | seq 126: `sends` 3, `cooldown_step` 3, `started` = now − 80 s, `next` = now + 0 s |
| C1, hung, +125 s after relaunch | 01:47:18Z | 37.8 / 35.4 | Unchanged (tombstone) | seq 132: `sends` 3, `cooldown_step` 3, `started` = now − 32 s, `next` = now + 42 s |

Reading: **no refresh-attempt record exists**. The last write was the tombstone at sign-in, so no refresh was ever started. The status record restarts a cycle every ~80 s, made of about 3 sends a few seconds apart and then a cooldown (`cooldown_step` 3). Over 20 min of hang the status slot sequence passed 130.

### B. Experiments

| # | Start state | Minutes since sign-in / last restore | Action | Result |
| --- | --- | --- | --- | --- |
| B1 | Hung (PID 2248, about 15 min) | 28.2 / 25.8 | Pressed **Try again** once, 01:37:45Z | **No restore** within 3 min: still "Checking…" at +192 s. Connections kept cycling about every 80 s (`logs/B1-poll.txt`, `screenshots/B1-*`). |
| C1 (no kill, no reinstall) | Hung (PID 2248) | 35.7 / 33.3 | Normal close with ×, 01:44:52Z (exited cleanly). Relaunch through `IntcadE2E`, 01:45:12Z (PID 3776, started 01:45:19Z). | **Hung**: "Checking…" for more than 3 min (through 01:48:20Z). The log has only the restart-candidate line (`logs/C1-*`, `journal/C1-hung-*`). **Neither a kill nor a reinstall is needed to get the hang** once enough time has passed since sign-in. |
| B2, B3, B5 | — | — | Pending: they need a fresh sign-in | — |
| D (re-sign-in for B2/B3/B5) | Hung (PID 3776) | 40.2 / 37.8 | **Sign out**, 01:49:41Z (panel then offered Sign in with browser). **Sign in with browser** pressed once, 01:50:17Z. | **Signed out.** Waiting at sign-in step 2 of 3 with a fresh code, which showed "Code expires in 4:41" at about 01:50:30Z. The code-carrying URL was handed to the user. Edge in the VM is on the AuthKit page; nothing was typed. Evidence: `screenshots/D*`, `logs/D2-*-uia.txt`. |
| D2 (new code) | Signed out; code `RSSN-BCDC` expired unused | — | The panel said "The code expired before sign-in finished." **Try signing in again** pressed once, 02:05:14Z. | New code `MGGR-DMCG`, shown by 02:05:20Z. The user completed sign-in. |

### Second sign-in experiments: B2, clock fix, 6-minute test, B3

**Second sign-in completed: 02:05:42Z.** At that moment the identity journal wrote `current.1` and `revoked.1`, and `attempt.0` (a tombstone). The app read "Account: <email>, 769 credits available", and the log shows `authenticated commit authority installed`.

All relaunches went through the tool's profile-keeping `IntcadE2E` task, except B3, which used the tool's `run`.

Connections are classified by resolving each host:

- **API**: `api-staging-aa070348.up.railway.app`
- **AuthKit**: `poetic-pencil-17-staging.authkit.app`
- **WorkOS**: `api.workos.com`

The guest-to-real offset is measured against the `Date` header from `api.workos.com`.

| Experiment | Clock offset | Min since sign-in / last restore | Action | Result | Connections | App log (account lines) |
| --- | --- | --- | --- | --- | --- | --- |
| **B2**, force kill (skew present) | −21,600 s | 0.4 / 0.4 | `taskkill /F` at 02:06:06Z, relaunch 02:06:09Z (PID 11296) | **Restored**: signed in by 02:06:26Z, about 14 s after relaunch | API only (one connection, 02:06:12Z) | `local restart candidate …` then `authenticated commit authority installed …` |
| **Clock fix** | −21,600 → **0 s** | — | Normal close 02:06:56Z. Configured `w32time` with peer `time.windows.com,0x9` and restarted the service; it synced at 02:07:18Z. Before: source "Local CMOS Clock", guest 20:07:03Z against real 02:07:04Z. After: guest 02:07:21.86Z against real 02:07:22Z. The offset stayed 0–2 s for the rest of the run. | — | — | — |
| **Relaunch after clock fix** | 0 s | 1.8 / 1.1 | Relaunch 02:07:31Z (PID 3172) | **Still signed in**: restored by 02:07:47Z, about 14 s | API only (02:07:33Z) | Same two lines |
| **6-minute test** (the discriminating one) | 0 s | **9.0 / 6.9** at relaunch | Normal close 02:08:23Z (clean exit), waited 6 min 10 s, relaunch 02:14:49Z (PID 9336) | **Restored**: signed in with 769 credits by 02:15:31Z, the first sample with a readable window | **WorkOS at 02:14:55Z** (a refresh), then API at 02:14:58Z | Same two lines |
| **B3**, normal close + reinstall | 0 s | **18.1 / 8.3** at relaunch | Normal close 02:16:13Z. Waited until 02:20:45Z (5.2 min after the last restore). Tool `run` 02:20:53Z: same exe `35c098f0…` reused; new MSI `91cf5a3d99a99bf459f64e5367f19935424d9e72c2dfa4ee4ef46591e8944469`; installed exe hash matched; app already closed, so no kill. Launched at 02:23:49Z (PID 9640). | **Restored**: signed in by 02:24:25Z, the first readable sample. **Credits now 768.** | **WorkOS at 02:23:50Z**, then API at 02:23:51Z | Same two lines |

Identity journal on the corrected clock (`journal/CF-*`, `S6-*`, `B3-*`):

| Snapshot | `attempt` | `status` (newest) |
| --- | --- | --- |
| After the clock-fix relaunch, signed in (02:08Z) | Both slots are tombstones (`attempt_id` 0) | seq 146: `started` = the 02:07:33Z restore, `sends` 1, `cooldown_step` 3, `next` a stale pre-fix value (about −22,651 s) |
| After the 6-minute test | `attempt.1` seq 4, 02:14:55Z: **`attempt_id` 1, `sends` 1, `cooldown_step` 0, `diagnostic_used` false, `token_generation` 1, `version` 1**. Then `attempt.0` seq 5, 02:14:57Z: tombstone (cleared after success). | seq 147: `started` = 02:14:58Z, `sends` 1 |
| After B3 | `attempt.1` seq 6, 02:23:50Z: **`attempt_id` 1, `sends` 1, `cooldown_step` 0, `diagnostic_used` false, `token_generation` 2**. Then `attempt.0` seq 7, same second: tombstone. | seq 148: `started` = 02:23:50Z, `sends` 1 |

CPU baseline: a healthy, signed-in, idle app (PID 3172) also spends about 2.0 s of CPU per 5 s in unnamed pool threads, with the main thread near idle. So the CPU use seen during the hang (0.6–1.2 cores) is rendering, not a hang symptom.

### Judgement

**Is clock skew the trigger? In this VM, yes, with strong evidence.**

| Clock | Restart 0.4–2.4 min after sign-in | Relaunch 9–36 min after sign-in |
| --- | --- | --- |
| 6 h slow | Restored in about 14 s (kill or normal close) | **Hung** 22 min and 3+ min (reinstall, and plain close + relaunch). No WorkOS connection. The journal never recorded a refresh attempt (tombstone only). |
| Correct | Restored in about 14 s | **Restored** in about 3–40 s (plain close + 6-minute wait, and close + reinstall). A WorkOS connection within 1–3 s of launch, and a recorded refresh attempt (`attempt_id` 1, `sends` 1) that was then cleared. |

- Kill and reinstall are **not** the trigger: B2 force kill passed, and C1 (no kill, no reinstall) hung under skew.
- The trigger is **relaunching after the 300 s access token has expired at the server, while the local clock is behind server time**. The client then never starts a refresh.
- Mechanism, from reading the code, consistent with every observation but not directly proven:
  - When the token response has no `expires_in`, the expiry comes from the JWT `exp` claim, which is server time.
  - Freshness is then judged on the local clock.
  - A 6 h slow clock makes an expired token look fresh. The client sends it, the server refuses it, and the check retries.
- Implication for real machines: a slow clock of S seconds should make restore stall for up to about S seconds after a token expires, until the local clock passes the expiry. That is an inference; it was only shown here for S = 6 h.

**Does the client lack a bounded exit from a failing restore? Yes, independently of the trigger.** The log line says "bounded online check", but what we observed is unbounded:

- PID 2248 sat at "Checking…" / "Restoring your previous sign-in…" for **22 min** (01:22:47–01:44:52Z) until I closed it. C1 behaved the same for over 3 min.
- During that time:
  - the status record cycled about every 80 s (`sends` 1 → 3, `cooldown_step` stuck at 3, sequence numbers past 130) with no escalation;
  - the app wrote **no log line** and surfaced no error;
  - it never fell back to a refresh, even though `api.workos.com` was reachable;
  - **Try again** made no difference.
- The only way out was **Sign out**.
- The desktop control channel meanwhile refused documents with `AuthUnavailable`. One variant read "the current account status is unavailable", while the UI still showed signed in after an earlier restore.

### Other observations

- **Credits:** 770 (01:10Z), then 769 after the first plain restart (01:11:56Z), unchanged through B2, the clock fix and the 6-minute test, then **768 after B3** (02:24Z). The Assistant was never used. The two drops don't line up with refreshes or reinstalls; worth a server-side look.
- **Guest environment changes (approved):** `w32time` now uses `time.windows.com`. The VM's `rtc base=localtime` may bring the 6 h offset back after a guest reboot. **Sign out** was used once (01:49:41Z) to get a fresh code.
- **End state:** VM `j014w` running. App PID 9640 signed in on the reinstalled same build (MSI `91cf5a3d…`, exe `35c098f0…`), 768 credits, clock offset 0. Source `ca0f2b1`, clean. No other task touched.
- **Evidence:**
  - `164-evidence/logs/`: `B2-watch.txt`, `CF-clockfix.txt`, `CF-watch.txt`, `S6-watch.txt`, `B3-watch.txt`, `B3-run-cli.log`, `J-*.txt`, `CF-thread-cpu-signed-in-baseline.txt`, `F0-signed-in.txt`
  - `164-evidence/journal/<label>/`: the raw slot files
  - `164-evidence/screenshots/`: `F0-*`, `S6-*`, `B3-*`, `CF-*`, `D*`
  - B3 run folder: `…/20261213T022055Z-595890/`

## Credit drop evidence

Read-only, metadata only. Nothing in the app, the profile or the clock was changed, and I did not sign out. This investigation made no billable call; it used only free control reads and UIA. Credits read **768** at 02:48:20Z, unchanged since 02:24:25Z.

Evidence: `~/.local/state/intcad-e2e/windows/runs/intcad-win-client-014-joint-17e40928bfb1-j014w/credit-evidence/logs/`. Times are real UTC; guest file times before the 02:07:18Z clock fix are corrected by +6 h.

**Finding: both credit drops were caused by the harness's own billable control-channel calls. In each case, exactly one successful call to a non-free Direct Control method was made while the app was signed in.**

- In this build the desktop control channel (`127.0.0.1:7878`, entry `DirectControl`) is a billable entry with `Capability::Control` (`ui-egui/src/control.rs` `entry_capability`).
- Only these "auxiliary" methods are free: `control.running`, `control.pending`, `control.capabilities`, `control.subscribe`, `engine.commands`, `ui.inspect`, `ui.rects`, `ui.view`, `ui.screenshot`, `ui.render`, `ui.icon_audit`, `ui.resize`.
- Every other method mints and admits an operation, for example `ui.documents`, `ui.help`, `ui.prefs`, `ui.window`, `ui.click`.
- Calls made while signed out, or while the restore hung, are refused before admission (`AuthUnavailable`) and are not billed.

### 1. Credential Manager (target names only)

At 02:46Z there were 19 `… Intcad account [https://api-staging-aa070348.up.railway.app]` targets. Operation entries:

| Session (sign-in) | Scope digest (sha256 of account ‖ installation) | Operation | Entry kinds |
| --- | --- | --- | --- |
| 1 (01:09:31Z), seen at 01:31Z, gone after the sign-out at 01:49:41Z | `494d6e90…c840` | `op_bYBUHle7W9wNJ2XI` | `proof`, `settlement` |
| 2 (02:05:42Z), present now | `f607e188…e418` | `op_oFTMgiwhzdWQRE8A` | `proof`, `settlement` |

There is no `lease/<grant>/proof` entry. Code: `credentials.rs` stores `scope/<digest>/operation/<op>/proof` from `execution_session_proof(capability, operation, …)`, and `…/settlement` from `settlement_credential` / `persist_bound_settlement` (`billing.rs`). Secret values were not read.

### 2. Local account ledger

`%APPDATA%\Intcad\data\account\`:

- `records\`: 0 entries
- `mappings\`: 0 entries
- `settlement-cursor-13e5e01f4ddef45040e1469cc37f2189.lock`: 0 B, created 01:11:52Z
- `settlement-cursor-cf81b0820d9935f42ba7c19662afaff8.lock`: 0 B, created 02:06:13Z

Both directories were created at 00:35:35Z (the first E1c launch) and have **never been written since**. So these Direct Control operations leave no file-ledger record. They exist only as keyring entries, plus server state.

The two cursor locks were each created at the **first restart of a session**: PID 1856 at 01:11:52Z (session 1) and PID 11296 at 02:06:13Z (session 2).

Schema, from `account-native/src/ledger.rs`; there were no files to read:

- `records/<op>.json`: `operation, account, capability, entry, started_at_ms, deadline_ms, grant_id, review_run_id`
- markers: `<op>.started.json {started_at_ms}`, `<op>.terminal.json {status}`, `<op>.settlement-intent.json {action, result}`, `<op>.review.json {run_id, operation_id}`, `<op>.cleanup`
- `mappings/<digest>.json`: `version, account, installation, session_binding_digest, correlation, operation, capability, entry, created_at_ms, record`

No amount field exists in the local schema.

### 3. App logs and stderr

I searched 18 saved stderr/stdout captures and watch logs covering every run since 01:00Z (`3-files-searched.txt`), plus the live log of PID 9640, for `operation|admission|admit|settle|finaliz|release|credit|op_|billing|grant`. Apart from the UIA credit readouts there were **0 matches**. The app logs nothing about billing. The only account lines anywhere are:

- `no account session restored …` (×2)
- `local restart candidate stays signed out until its bounded online check finishes` (×11)
- `authenticated commit authority installed for the verified session` (×8)

### 4. Correlation

| Time (UTC) | App run | Harness or agent action | Billable? | Credits shown |
| --- | --- | --- | --- | --- |
| 01:05:40Z | PID 1828, launched by the phase-1 tool `run` (started 00:59:41Z), signed out | `run`: `ui.help {"item":"about"}` | Refused (`AuthUnavailable`), not billed | — |
| 01:09:31Z | PID 1828 | The user completed sign-in (session 1, scope `494d…`) | — | 770 (01:10:09Z, 01:10:37Z) |
| 01:10:20–01:10:50Z | PID 1828 | `ui.rects` reads (free) | No | 770 |
| **01:11:21Z** | **PID 1828** | **My read-only `ui.documents` check. Answered `ok: true`.** | **Yes: Control admission. Inferred to be `op_bYBUHle7W9wNJ2XI`, the only operation in session 1's scope.** | — |
| 01:11:28Z | PID 1828 exits (normal close) | — | — | — |
| 01:11:51–01:11:52Z | PID 1856 (relaunch through `IntcadE2E`) | Session-1 `settlement-cursor-13e5…` created on restore | — | **769** (01:11:56Z) |
| 01:16:26–01:17:49Z | PID 1856 | `ui.documents` ×4. Refused: "the current account status is unavailable". | Not billed | 769 |
| 01:22:47–01:23:12Z | PID 2248 (`accept` reinstall, hung) | `run`'s `ui.help` and `accept` step 3 `ui.documents`. Refused. | Not billed | — |
| 01:49:41Z | PID 3776 | Sign out. `op_bYBU…` no longer listed afterwards. | — | — |
| 02:05:42Z | PID 3776 | The user completed sign-in (session 2, scope `f607…`) | — | 769 |
| 02:06:13Z | PID 11296 (B2) | Session-2 `settlement-cursor-cf81…` created on restore | — | 769 (02:06:26Z) |
| 02:06–02:16Z | PIDs 11296, 3172, 9336 | UIA, `ssh` and screenshots only; no control calls | No | 769 (02:07:47Z, 02:15:31Z, 02:15:43Z) |
| **02:24:12Z** | **PID 9640, launched 02:23:49Z by the B3 tool `run`** | **The tool's own `run` step: `control ui.help '{"item":"about"}'` → `about.json` `ok: true` (version 0.1.4)** | **Yes: Control admission. Inferred to be `op_oFTMgiwhzdWQRE8A`, the only operation in session 2's scope.** | **768** (02:24:25Z) |

Limits:

- The mapping of operation IDs to calls is inferred: each session holds exactly one operation and exactly one successful billable call. Credential Manager timestamps were not read (target names only), and no server-side data was queried.
- Whether the credit is taken at admission or at settlement can't be told from local metadata. In session 2 it showed 13 s after admission, with the app still running.
- Implication for the E2E harness: on a signed-in build, the Windows tool's `run` (`ui.help about`) and `accept` (step 3 `ui.documents`, and later steps) spend Control credits. Any agent call to a non-free control method does too.

## Final acceptance

Task E1g: final real-window acceptance of the joint snapshot. Windows `j014w` ran first with the staging values (W1–W5). Linux `j014l` ran afterwards with the synthetic values (A1, D1, C1 rounds 2–3, plus L4 and L5 added by the dispatch). The two VMs never ran at the same time. GUI acceptance only: no code, tool or source changes, and no CI or subagents.

**Result: every case that could run is `PASS`.** Two items are only partly covered:

- **Windows Git-repository refusal: `NOT_RUN`.** Git is absent in that VM, so there is no repository to nest in. The Linux en and zh runs cover it.
- **L4 needed a second attempt.** My first wrapper missed the app's leading `-c` options, which is a fixture error, not a product failure. The fixed wrapper produced the expected result in both languages.

Both VMs are stopped at the end, with their disks kept.

All times are host (real) UTC. Screenshots and logs stay private on this machine; several show the account email.

### Build identity

| | Windows `j014w` | Linux `j014l` |
| --- | --- | --- |
| Source | `client-014-joint`, `local/v014-joint-rehearsal`, **`512081ffccbe39c321294bef8fa2e005ad6cac6a`**, tree `078b2ec9249e5c88505b6a99671988241e3bbc93`, clean (re-checked after both platforms). Contains `76ad7a9`, `298e46a`, `f35365d`, `e468b85`, `f54e4c2`, `0f1ff57`, `035fddc`, `4eb6e64`. | same |
| Build values | Staging: `client_01M8205E95ZKPY42WNT66T30D9`, `https://poetic-pencil-17-staging.authkit.app`, `https://api-staging-aa070348.up.railway.app` | Synthetic: `client_01J00000000000000000000000`, `https://verify.example.invalid`, `https://product.example.invalid` |
| Package | GUI-only MSI (cargo-xwin exe; WiX 5.0.2 MSI built in the guest with the existing toolchain, no downloads), fingerprint `c257b928897ac68d` | Direct Linux binary (Ubuntu 24.04 builder `1a8d3cb5…`), fingerprint `16cafcc64369d6b7` |
| SHA-256 | exe **`8f08ca5615d28b6a3722884ebca2569cb9f70cf9c74b157e9d17e816df07b9c0`**; MSI **`bf97012731a21f6e989b202d26401a802193319653284e1cdded9cbe1136d58f`** (`Intcad-512081ffccbe-64ab8bcd….msi`). The installed exe matched, and still matched at the end. | **`735148f36f49d089c041fa196511afb89abc88b4e82ecc9af7c75732d97b1f56`**; the guest binary matched |
| Credits | **768** before (last seen 02:48:20Z) → **767** after W1 (the tool `run`'s billable `ui.help about` at 04:53:44Z returned `ok`) → 767 through W2–W5. Nothing else was billed. | Not applicable: synthetic build, no account |
| Evidence | `~/.local/state/intcad-e2e/windows/runs/intcad-win-client-014-joint-17e40928bfb1-j014w/final-evidence/` (`logs/`, `screenshots/`, `journal/`). Tool run folder: `…/20261213T044922Z-3426410/`. | `~/.local/state/intcad-e2e/runs/intcad-e2e-client-014-joint-17e40928bfb1-j014l/20261213T053211Z-1111733/` (`logs/`, `screenshots/`) |

### Windows `j014w` (staging)

**Starting state (04:45Z).** The old `ca0f2b1` staging build was installed (exe `35c098f0…`) and **not running**. Windows Update inside the guest had restarted it twice:

- 03:11:28Z, "Service pack (Planned)"
- 03:17–03:19Z, TrustedInstaller "Upgrade (Planned)"; the guest booted at 03:19:53Z

Before that, the still-running old app had refreshed at 03:08:16–17Z. The clock offset was 0. The saved sign-in was on disk (`W1-0-*.txt`).

| Case | Status | Times and observations |
| --- | --- | --- |
| **W1**: #164 upgrade with a skewed clock | **PASS** | Old app already closed (above). Clock set back 6 h at 04:48:58Z: offset −21,601 s (`W1-clock-skew.txt`). Last refresh 03:08Z, so well over 6 min ago. New staging build installed over the old one with the tool's `run` (04:49:21–04:53:44Z). New PID 6936 started at **04:53:20Z**. **Connected to `api.workos.com` at 04:53:21Z** and to the staging API at 04:53:22Z. **Signed in, 768 credits, by 04:53:51Z** (first readable sample, about 31 s after start; no "Restoring…" seen). Log: `local restart candidate …` → `authenticated commit authority installed`. Journal: refresh `attempt_id` 1, `sends` 1, `cooldown_step` 0, `diagnostic_used` false, `token_generation` 14, then a tombstone (`J-W1-after-restore.txt`). Panel: email shown, "Credits 767 available" (after `run`'s `ui.help`), Switch account / Sign out / Delete account. `run`'s `ui.help` also opened an About window ("Version 0.1.4 · commit 512081ff"), which I closed. |
| **W2**: still skewed, close + 6 min + relaunch | **PASS** | Normal close 04:55:14Z; waited to 05:01:38Z; offset −21,601 s; relaunch through `IntcadE2E` at 05:01:47Z. **`api.workos.com` at 05:01:55Z** (refresh; journal `token_generation` 15), then the staging API. **Signed in, 767 credits, by 05:02:24Z.** No credit spent. |
| **W3**: blocked network | **PASS** | **Firewall rule added at 05:03:47Z:** `New-NetFirewallRule -Name "E1g-W3-block-intcad" -DisplayName "E1g W3 block Intcad outbound" -Direction Outbound -Program "C:\Program Files\SolidCraft\solidcraft.exe" -Action Block -Profile Any` (all three profiles enabled). Normal close 05:04:09Z; relaunch 05:10:41Z (offset −21,601 s). PID 2292 started 05:10:58.7Z. The entry read **"Account: Needs attention"** by **05:11:25Z, about 27 s after start**. Panel: "We couldn't confirm your saved sign-in.", an account-ID line (not recorded), **Try again** and **Sign out** (`W3-panel-text.txt`, account ID redacted). The app had no connections. Log: `saved sign-in check failed (identity service is temporarily unavailable)` ×3, then **`saved sign-in could not be confirmed; automatic checks stopped`**; no authority line. **Nothing granted:** non-free `ui.documents` was refused with `AuthUnavailable` "the host has no commit authority for this controlled entry", so no credit; free `ui.inspect` still answers. This build's `ui.inspect` and `control.capabilities` have no authority field. **Rule removed at 05:12:52Z** (verified absent). **Try again** pressed once at 05:12:58Z: `api.workos.com` at 05:13:00Z, staging API 05:13:01Z, signed in (767) at the first sample, 05:13:16Z. Log added `authenticated commit authority installed`. |
| **W4**: normal clock | **PASS** | `Start-Service w32time` + `w32tm /resync /force` at 05:13:30Z: offset −21,601 → **−2 s** (then −1/0 s). The running app stayed signed in across the forward jump. Normal close 05:14:07Z; relaunch 05:20:31Z (offset −1 s). **`api.workos.com` at 05:20:38Z**, staging API 05:20:40Z, **signed in (767) by 05:21:17Z.** |
| **W5a**: Tickets default, fresh profile | **PASS** | Normal close 05:21:59Z. **`%APPDATA%\Intcad\data\app.ron` renamed to `app.ron.e1g-backup`** (it held `language` en, `part_tickets` true). Account data stayed untouched. Relaunch 05:22:08Z: the rail showed **Tickets** (`rail:item:tickets`) with no preference set, and the app restored signed in (767). The fresh window opened at x≈80; I placed it at 0,0 with Cua `set_window_frame` (`W5-2-fresh-profile-rail.png`). The new `app.ron` later holds `part_tickets` true and `language` zh. |
| **W5b**: New Project, nested folder, Chinese | **PASS** (project-folder case) | Language set to 中文 in Preferences. New Project `e1g-nested` in `C:\Users\intcad\e1c-zh` (an E1c IntCAD project) → **"所选文件夹位于 C:\Users\intcad\e1c-zh 的 Intcad 项目内。不能在一个项目内再创建项目；请选择该项目以外的文件夹。"**, with collapsed **技术详情**, name and folder kept. Expanded, it shows the raw English text; **复制详情** put exactly `project: the project folder would be inside the IntCAD project at \`C:\Users\intcad\e1c-zh\`; choose a folder outside it` on the clipboard (Cua `clipboard_read`, `W5-copy-clipboard.txt`). The Git-repository variant is `NOT_RUN` on Windows: Git is absent and there is no repository to nest in (covered on Linux). |
| **W5c**: Git-absent baseline | **PASS** | New Project `e1g-zh` in `C:\Users\intcad` → version history: "Intcad 找不到 Git。请从官方网站安装 Git for Windows…", the gitforwindows.org link, the 2.26/2.34 note, collapsed 技术详情, and only 关闭 (Close). No `.git` created (`W5-12-baseline-git-missing.png`). |
| Signed-out at any step? | No | The app stayed signed in, or recovered, in every case. No sign-in code was needed. |

**Windows environment changes** (all inside `j014w`):

- **Clock:** `Set-Date -Adjust -6h` at 04:48:58Z. `w32time` was already stopped (Manual start). Resynced at 05:13:30Z, and `w32time` is now Running with peer `time.windows.com,0x9` (configured in E1c). Final offset 0 s.
- **Firewall:** rule `E1g-W3-block-intcad` added at 05:03:47Z and removed at 05:12:52Z.
- **Profile:** `app.ron` renamed to `app.ron.e1g-backup` (kept), and a new `app.ron` was created.
- **New project:** `C:\Users\intcad\e1g-zh` (no `.git`). The nested attempt created nothing.
- **Clipboard:** overwritten with a sentinel, then the copied details.

While the Windows **Select Folder** dialog was being driven, one Escape closed it, so a click in the viewport, Ctrl+A, Backspace and a workspace-switcher click reached the app. The Sample Plate design was unchanged (`W5-6g-after-esc.png`), and a second Escape closed the New Project window. The flow was then repeated.

At the end: app closed normally (05:31:13Z), exe `8f08ca56…` installed, offset 0, no firewall rule, VM **stopped** (`W-end-state.txt`).

### Linux `j014l` (synthetic)

Built and deployed with the tool's `run` (05:32:11–05:36:21Z), which wipes the profile, so the first launch was fresh. Relaunches that kept the profile used the tool's own `systemd-run` line without its `rm -rf`, as in E1c. Clicks were real VNC clicks; keys came from guest `xdotool`, because the Linux CLI's `key`/`type` still fail with `META: unbound variable`. C1, L4 and L5 ran at **1024×720**.

| Case | Status | Observations and evidence (`screenshots/L-*`) |
| --- | --- | --- |
| **A1**: account entry | **PASS** | 1440×900. Panel: "Intcad account / Intcad can't access secure account storage. Unlock your system's credential store or close other Intcad windows, then restart Intcad." No `account:*` control. A second click closes it (`L-A1-open`, `L-A1-closed`). Log: `account: the sign-out state could not be read; account restore and actions stay closed`. |
| **D1**: Tickets default, fresh profile | **PASS** | Rail includes `rail:item:tickets` on the fresh profile; `app.ron` `part_tickets` true. English "Show Tickets in the right rail" / "Adds the project's part tickets to the right rail. On by default." (`L-D1-layout-en-note`). Chinese "在右侧栏显示工单" / "在右侧栏加入项目的零件工单。默认开启。" (`L-D1-layout-zh-note`). |
| **C1 refusals**: inside an Intcad project, en and zh | **PASS** | `~/e1c-en` and `~/e1c-zh`. EN: "The chosen folder is inside the Intcad project at /home/intcad/e1c-en. A project cannot be made inside another project; choose a folder outside it." ZH: "所选文件夹位于 /home/intcad/e1c-zh 的 Intcad 项目内。不能在一个项目内再创建项目；请选择该项目以外的文件夹。" Raw text appears only under the collapsed **Technical details** / 技术详情. **Copy** gave exactly `project: the project folder would be inside the IntCAD project at \`/home/intcad/e1c-…\`; choose a folder outside it` (read with a guest GTK clipboard probe). Name and folder were kept, and nothing was created in the parent. |
| **C1 refusals**: inside another Git repository, en and zh | **PASS** | `~/e1c-outer` (the E1c `git init` fixture). EN: "The chosen folder is inside another Git repository, and a project there would be ambiguous. Choose a folder outside that repository." ZH: "所选文件夹位于另一个 Git 仓库内，在此创建项目会产生歧义。请选择该仓库以外的文件夹。" Raw text only under Technical details. Copy was exact (`… inside another Git repository rooted at \`/home/intcad/e1c-outer\`; put the project at that repository's root or choose a folder outside it`). Name and folder kept, and `e1c-outer` still holds only `.git`. |
| **C1 after a successful baseline**, en and zh | **PASS** | `e1g-zh` (05:42:16Z) and `e1g-en` (05:51:14Z), each with exactly 1 commit. At the top without scrolling: "Version history is ready." / "版本历史已就绪。", **Repository "Created a new repository at /home/intcad/e1g-en"** / "新仓库已创建于 …" (past tense), Branch `main`, Commit hash. There is no future-tense plan or file list (`L-C1-*-applied-b`). |
| **C1 scroll position** | **PASS** | The `e1g-en` preview was scrolled down (intro moved to y=24) before confirm. The next step in the same process (`e1g-l5-en`) opened at the top, with the intro directly under the header (`L-C1-en-baseline-scrolled`, `L-scroll-next-step-top`). |
| **C1 known English text** | Recorded, not a failure | In the zh preview, the three exclusion lines stay English: ".intcad/cache/ (local cache, never committed)", "draft staging and recovery journals under .git/intcad-work-items/", "Files not named in the baseline preview are excluded. Select additional project dependencies explicitly." (owner follow-up). |
| **L4**: old Git, en and zh | **PASS** | **Fixture:** `~/e1g/gitwrap/git`, a shell wrapper. My first version matched only `$1` and missed the app's leading `-c core.fsmonitor=false … version` options, so the first zh attempt (`e1g-old-zh`) showed the normal flow; that attempt is a fixture error. The fixed wrapper skips leading `-c`/`-C` options, answers `git version 2.25.9` to `version`/`--version`, and passes everything else to `/usr/bin/git`. It was first on `PATH` only for the app's launch (`--setenv=PATH=/home/intcad/e1g/gitwrap:…`, confirmed in `/proc/<pid>/environ`). New projects `e1g-old-zh2` (05:44Z) and `e1g-old-en` (05:54Z) show the installed version and upgrade guidance. ZH: "此电脑上的 Git 版本为 2.25.9，版本过旧，无法用于版本历史。请为本系统安装 Git 2.26 或更高版本…不会自动安装任何软件。" EN: "This computer has Git 2.25.9, which is too old for version history. Install Git 2.26 or later for this system, make sure the git command on PATH is the new one, then restart Intcad. Nothing is installed automatically." Both show the 2.26/2.34 note. **Confirm stays disabled** even with a name and email filled; clicking it writes nothing; **no `.git`** in either folder. **Wrapper removed** (launch `PATH` back to the systemd default; `~/e1g/gitwrap` deleted at 05:54Z). After a restart, **Work Items › Set up version history** for `e1g-old-zh2` and `e1g-old-en` showed the normal flow (intro, identity form, enabled plan) in both languages. |
| **L5**: interrupted confirmation and readback, en and zh | **PASS** | **Method:** guest watcher `~/e1g/l5watch.sh` waits until the app has written `user.email` into the new `.git/config` (after `git init`, `symbolic-ref` and the local identity), then runs `chmod -R a-w .git/objects`. The first blob write (`git hash-object`) then fails after the repository and identity exist. ZH `e1g-old-zh2`: confirm 05:47:03.9Z, objects read-only 05:47:04.88Z. EN `e1g-l5-en`: confirm 05:52:32.5Z, read-only 05:52:33.29Z. Dialog: "版本历史未完成。操作中途停止，可能已经更改了项目…" / "Version history was not finished. The attempt stopped partway and may already have changed the project, so Intcad will not write to it again until the project has been read back." **Confirm greyed.** **Read the project again** / 重新读取项目 is the only action besides Not now. Raw `` `git hash-object` failed (128): error: insufficient permission for adding an object to repository database .git/objects … `` sits only under the collapsed Technical details, and Copy is exact. **The typed name and email are kept.** On disk: `.git` with the local identity and no HEAD. After `chmod -R u+w .git/objects`, **Read the project again** gave "The project was read again, and this window shows its current state. Review it, then try again." / "已重新读取项目…": repository "This project is already a Git repository", a root-commit plan, **confirm enabled**. **One retry** gave "Version history is ready." with **`git rev-list --count HEAD` = 1** in both (`b4b9cea`, `aae184d`). Minor: the button still reads "Create repository and baseline" when the repository already exists. |

**Linux environment changes** (all inside `j014l`):

- **Created** `~/e1g/` (`clipread.py`, a read-only GTK clipboard probe; `l5watch.sh` and its logs).
- **Wrapper:** `~/e1g/gitwrap/git`, created and then removed.
- **Projects:** `~/e1g-zh`, `~/e1g-old-zh`, `~/e1g-old-zh2`, `~/e1g-en`, `~/e1g-l5-en`, `~/e1g-old-en`.
- **Permissions:** `chmod -R a-w` then `u+w` on `.git/objects` in `e1g-old-zh2` and `e1g-l5-en`. These end as `drwxr-xr-x` instead of `drwxrwxr-x`.
- **Preferences:** the fresh profile ends with language en and `part_tickets` true.

VM **stopped** at the end. Logs: `logs/run-cli.log`, `app-e1g-session.log` (25 lines, no errors), `L-final-state.txt`.

### Notes

- **Billing:** only W1's tool `run` (`ui.help about`) billed (768 → 767). Everything else used free control methods (`ui.rects`, `ui.resize`, `ui.inspect`, `control.capabilities`), plus one non-free `ui.documents` in W3 that was refused before admission, and UIA, GUI clicks and `ssh`.
- **Windows Update:** it restarted the guest between phases (03:11–03:19Z). It could also interrupt future runs.
- **Restore timing:** "within about 30 s" was met in every Windows restore. The account state was signed in at the first sample with a readable window, 15–40 s after start, depending on window creation. The refresh connection to `api.workos.com` opened 1–8 s after process start.

## Staging server 861d3e6 smoke

**PASS.** The installed staging build restored its saved sign-in against the redeployed staging server. The server was redeployed at 09:35Z with intcad-server develop `861d3e6`, which upgrades the JWT library. The restore went through a WorkOS refresh and reached signed-in within about 13 s, with no RecoveryFailed panel. No reinstall, no billed call, and no sign-out.

Times are host (real) UTC. Evidence: `~/.local/state/intcad-e2e/windows/runs/intcad-win-client-014-joint-17e40928bfb1-j014w/smoke-861d3e6/` (`logs/`, `screenshots/`, `journal/`).

**Build under test**

- The installed exe is joint `512081f`, staging values, GUI-only MSI from E1g.
- Its hash `8f08ca5615d28b6a3722884ebca2569cb9f70cf9c74b157e9d17e816df07b9c0` was re-verified in the guest.
- Nothing was built or installed. The source checkout's HEAD has meanwhile moved to `06b45795` (clean); it was not used.

| Step | Time | Observation |
| --- | --- | --- |
| VM start (`intcad-e2e … up`) | 09:37:50–09:39:01Z | Guest booted at 09:37:55Z with a clean previous shutdown. Windows servicing (`TrustedInstaller`, `TiWorker`) was active at start. It caused no restart, and by 09:43Z no servicing process was running and no reboot was pending (`1-guest-state.txt`, `5-end.txt`). |
| Clock | 09:39:38Z | **Before: −21,600 s.** After a reboot the VM's local-time RTC brings back the 6 h skew, and `w32time` was Stopped. `Start-Service w32time` + `w32tm /resync /force`. **After: 0 s** (the service start synced; `/resync` said "no time data"). −1 s at the end. (`2-clock.txt`) |
| Launch | 09:40:02Z | Tool's `IntcadE2E` scheduled task (profile kept; no `run`). PID 10184 started at 09:40:12Z. |
| Refresh and verification | 09:40:13–09:40:14Z | `api.workos.com` connection created 09:40:14Z (refresh), and the staging API connection 09:40:14Z. Journal: `attempt.0` seq 49 at 09:40:13Z holds `attempt_id` 1, `sends` 1, `cooldown_step` 0, `diagnostic_used` false, `token_generation` 21, cleared by the tombstone (`attempt.1` seq 50) at 09:40:14Z. The last refresh before this was during E1g (05:20–05:28Z), over 4 h earlier, so a refresh was required. |
| Signed in | **by 09:40:25Z** (≤ 13 s after start) | The app log's `authenticated commit authority installed for the verified session` line precedes its last line, written at 09:40:25Z. Title bar: avatar and **767**. Accessible name "账号：<email>，可用点数 767"; the profile language is zh from W5, and the email is masked here. Screenshots at about +90 s and 09:42:38Z both show signed in (`smoke-2-plus90s-signed-in.png`, `smoke-1-state.png`). No "Restoring…" and no RecoveryFailed panel was seen. The server later closed the idle staging-API connection (`CloseWait`), which is normal. |
| App log, account lines | — | `account: local restart candidate stays signed out until its bounded online check finishes`, then `account: authenticated commit authority installed for the verified session`. No errors (`4-app.err.log`). |
| Close and stop | 09:43:24–09:43:53Z | Normal close with the title-bar × (0 processes), then `stop`. VM shut off. |

Credits: **767 before** (last seen in E1g) and **767 after**. No control methods were called at all; the test used only UIA reads, connection listing over `ssh`, VNC screenshots and VNC clicks.

My watch script's account matcher only recognizes English names, so in the zh UI its samples showed "no-account-button". The signed-in state is established from the localized UIA name, the screenshots, the journal and the log.
