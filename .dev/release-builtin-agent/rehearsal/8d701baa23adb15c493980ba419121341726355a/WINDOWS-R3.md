# R3 rehearsal package: Intcad 0.1.4, Windows x64 MSI, static CRT and the MSI upgrade/terms fixes

This MSI is a **local rehearsal package**, built with the release recipe. It is **not signed, not
published and not a release**.

**It supersedes R2's MSI for the Work Items acceptance.** R2's package stays in
`../9d647860361da0f3bded69f4e073897f864d9446/` for reference.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `intcad-0.1.4-windows-x64.msi` | 156,578,540 | `170c3320f14f6cce4915f465080058386a2ba440c5d051915f96a571d12e1b9f` |

`SHA256SUMS` lists it (`sha256sum -c SHA256SUMS`). The evidence is in `evidence/`; keep it local.
It contains logs (large ones gzip-compressed), results, screenshots and the drivers.

## Identity

- **Source:** `intgral-ai/intcad-client` `develop`
  `8d701baa23adb15c493980ba419121341726355a`, tree `bb48efda56025ac7560b2e46a6e67f33f60ec0ed`.
  - It includes #232 (the build-info record) and #240 (MSI launch condition, `RuntimeAssent`
    condition, updater exit code).
  - `desktop/Cargo.lock` is `sha256:070424355744486e9e0b0de34f245f0f97a1e024534ba64d404c6abddbf6e18e`.
  - The commit time is 1797316305 (2026-12-15T06:31:45Z).
- **Control plane:** `origin/main` `288df2232939936a395aede9cedec58273bc52c8`, which includes #239.
  - It has no local commits. No control code was changed.
  - The tool lock is `sha256:0bbe30a247055437e471ef0d06c273c2c28250f8c2a68a78f43605b21ed78ea4`.
- **Rehearsal release (R3's own).** R1's binding names 9d647860, and `read_candidate` requires
  the exported tree to equal the binding's tree, so R3 has its own binding:
  - Run `990000000021`, `workflowSha` 288df223, binding
    `sha256:fda1ebe3bd5b6182451d39347cdc84ff7947f22a17457e161769e6fb6e7161f2`. See
    `evidence/release/`.
  - The approval pin's artifact ID is `990000000025`.
  - **The Linux payload facts are a placeholder.** R3 built no Linux payload. The facts carry
    R1's Linux archive digests with R3's run, workflow and source values, only to pass
    `package_assemble._release`'s cross-check. The MSI lane never reads them.

## Build (`evidence/build/`)

1. **Windows desktop binaries.** One attempt, in Windows 11 24H2 VM `r3-build` (8 cores,
   16 GiB, 32 GiB pagefile).
   - The driver runs `desktop_build_native`'s own functions in `main()`'s order:
     `verify_raw_tree` (before and after), `child_environment`, `runner_facts`, the pinned
     Rust 1.99.1, `build_release`, `smoke_binaries`, `receipt`, `stage_packaging_binaries`
     and `verify_packaging_zip`.
   - **`+crt-static` came from the recipe** (`NATIVE_RUSTFLAGS`, checked by
     `require_rustflags`). The driver did not add it.
   - The receipt's checks include `windows-static-crt`.
   - Release variables: as R2, plus `SOURCE_DATE_EPOCH=1797316305`.
   - Tools: VS Build Tools 2026 18.13.1, MSVC 14.52.37025, SDK 10.0.26100.
   - Cargo took 1,293.5 s.
2. **Executables:**
   - `intcad.exe`: `sha256:9978bad03f143613bfdf9e628b109fff9450af23150a63b3fe4c8f074b00e479`,
     247,412,736 bytes.
   - `intcad-cli.exe`: `sha256:4398b2ccb290d67128bb1525fd062fc7ae0e1c3e3ba246b05dbec385b83e77b1`,
     153,715,200 bytes.
   - Both report `0.1.4`.
3. **Import check, PASS.** Control-side `windows_crt_imports.vc_runtime_imports` on both
   executables found no `vcruntime*`, `ucrtbase*` or `api-ms-win-crt-*` import, and no
   delay-loaded DLL. The lane's staging check (`_require_static_crt`) passed too.
4. **Build-info record, PASS.** `intcad.exe` has exactly one record:
   - `release=1`, `version=0.1.4`, `commit=8d701baa23adb15c493980ba419121341726355a`,
     `date=2026-12-15`.
   - `account=sha256:8d9ada33…f9ef69`, which equals the digest recomputed from the three
     production values.
   - `intcad-cli.exe` has no record, as designed.
5. **No LNK4098, PASS.**
   - The build log has no `linker stdout` or `linker stderr` line.
   - Rust 1.99.1's `linker_messages` lint is on by default. The positive control
     (`lnk4098-control.txt`) shows rustc prints `warning: linker stdout: LINK : warning
     LNK4098` for a forced CRT conflict, and nothing with the recipe flags alone.

## Agent and MSI

- **Agent** (`evidence/agent/`): `build_agent` for Windows with the lock DLL. The check passed
  (0 problems, 10,596 files) in 28 s. `agent.json` is identical to R2's
  (`sha256:0b07b938…`). On the clean VM the smoke passed 28/28, and only the agent's
  `VCRUNTIME140.dll` was loaded.
- **MSI** (`evidence/msi/`):
  - `assemble("msi")` ran in 28.4 s (10,605 files, 45 kit files).
  - The lane's `select_approval`, `stage` and `produce_msi`, and the readback, ran unchanged in
    the build VM with the lock's WiX 5.0.2. Readback: PASS.
  - **WiX build: 153.8 s** (limit 300 s).
  - **Decompile: 39.0 s, 5,359,971 bytes** (cap 16 MiB).
  - Stage: 426.1 s.
  - The driver's first readback forced ZIP64, as R2's first attempt did. R2's corrected readback
    step then passed.
- **0.1.4′, for scenario 7.** A second, unchanged lane run took 139.4 s for WiX.
  - Output: `sha256:ea2f7b90…`.
  - WiX gives it a new ProductCode, `{6DA03BA7…}` instead of `{724C64D1…}`, and a new package
    code. The validator was not changed.

## Clean-VM test plan (`evidence/scenarios/`)

The clean VM (`r3-clean`) had no VC++ runtime in `System32`/`SysWOW64`, no VC++ program entry
and no `VC\Runtimes` key, before and after (`evidence/clean/`). Scenarios returned to the
offline snapshot `r3-base` between runs.

| # | Scenario | Result | Evidence |
|---|---|---|---|
| 1 | `/qn` without the property | **PASS:** 1603 with the terms message | `s1a-qn-noterms.*` |
| 1 | `/qn INTCAD_RUNTIME_TERMS=1` | **PASS:** 0, receipt `eb1ee979…` | `s1b-*`, `state-s1b.json` |
| 2 | GUI start | **PASS:** main window, `v0.1.4` | `s2-gui-start/` |
| 2 | Installed-copy checks | **PASS** (list below) | `../clean/checks-s2.json` |
| 3 | `/x /qn` | **PASS:** 0, clean removal | `s3a-*`, `state-s3a.json` |
| 3 | Settings › Apps uninstall | **PASS:** 0, `UILevel = 3` | `s3c-*`, `state-s3c.json` |
| 4 | `/fa /qn` with a record | **PASS:** record kept, byte-identical | `s4a-*` |
| 4 | Full-UI repair, no record | **PASS:** no record added | `s4c-*`, `state-s4c.json` |
| 5 | 0.1.3 full UI, then its `/passive` | **FAIL:** 1603, rolled back | `s5-*` |
| 5 | First start without a record | **PASS** (after 7a) | `t1-*`, `t2-*`, `t3-*` |
| 6 | Full-UI upgrade 0.1.3 → 0.1.4 | **PASS:** 0, record written | `s6-*` |
| 7 | 0.1.4 → 0.1.4′ `/passive` | **PASS:** 0, no record | `s7a-*`, `state-s7a.json` |
| 7 | 0.1.4′ → 0.1.4 `/qn` | **PASS:** 0 | `s7b-*`, `state-s7b.json` |
| 8 | Corrupted package | **PASS:** 1620 | `s8b-*` |
| 8 | Concurrent install | **PASS:** 1618 | `s8f-*` |
| 8 | Declined UAC | **PASS:** 1602 | `s8d-*` |
| 8 | Cancel the `/passive` window | **NOT_RUN** (not reachable) | `s8c-*` |
| 8 | Stale report | **PASS:** nothing shown | `s8e-*` |
| 8 | Successful install | **PASS:** nothing shown | `s8a-*` |

Details by scenario:

- **Scenario 2, installed-copy checks:** the tree equals the 10,605-file inventory, both
  programs report 0.1.4, the record matches, the agent check passes, the smoke is 28/28, and
  the loaded `VCRUNTIME140.dll` is
  `C:\Program Files\Intcad\mastra-agent\node_modules\@libsql\…`.
- **Scenario 3, Settings › Apps uninstall:** the policy log shows `UILevel = 3`,
  `CLIENTUILEVEL=2` and `REMOVE=ALL`. `Installed` let it pass the launch condition.
- **Scenario 4, full-UI repair:** this is the maintenance wizard's Repair (`UILevel = 5`,
  `REINSTALL=Main`), and `RuntimeAssent` gets action Null. `msiexec /fa <msi>` without `/q`
  ran with basic UI (`UILevel = 3`), not full UI (`s4b-*`).
- **Scenario 5, failed upgrade:** 0.1.3's own launch condition refused its removal.
  0.1.3 stays installed and is restarted with no message. See Finding 1.
- **Scenario 5, first start:** tested on the state left by 7a.
  - No → "Intcad cannot start", exit code 1.
  - Yes → `%LOCALAPPDATA%\Intcad\runtime-terms.json` is written.
  - The third start does not ask.
- **Scenario 6, full-UI upgrade:** Next stays disabled until the terms are accepted. The nested
  0.1.3 removal ran with `UILevel = 5`.
- **Scenario 7, same-version upgrades:** `WIX_UPGRADE_DETECTED` is set, one Apps entry remains,
  and the installer record is removed with the old product.
- **Scenario 8, failure cases** (1620, 1618, 1602):
  - The report file holds the real code under PowerShell 5.1.26100.
  - The next start shows "The update didn't install: … (exit code N). Nothing was changed;
    Download gets the package instead." with Download as the main button.
  - The report is gone afterwards.
- **Scenario 8, cancel:** `/passive` is `/qb!-`, which has no Cancel button and ignored
  `IDCANCEL`. The install completed with code 0.
- **Scenario 8, stale report and success:** the report named the installed version (stale) or
  held code 0 (success). The start showed nothing and removed the report.

### How the tests were run

- **MSI logging:** every MSI action used `/l*v`, or Windows Installer policy logging where the
  command line was fixed (the v0.1.3 updater, Settings, the 0.1.4 updater script).
- **GUI:** driven inside the guest with UI Automation, plus `BM_CLICK` for Windows Installer
  controls. Screenshots were taken inside the guest. The exception is the UAC prompt on the
  secure desktop, captured from the VM's own display over VNC
  (`s8d-uac/uac-prompt-vm-display-vnc.png`).
- **UAC:** `ConsentPromptBehaviorAdmin=0` let a desktop (limited) start elevate without input.
  8d used `2`, and Esc was sent to the VM display.
- **Updater script:** scenario 8 starts the exact script that `relaunch_after` writes
  (`drivers/vm/run_updater.py`, checked against `update_installer.rs`'s strings). It uses the
  app's flags and a test `SOLIDCRAFT_UPDATE_FEED` naming v0.1.5.
- **v0.1.3 MSI:** its SHA-256 `a91e482f…` matches the release's `SHA256SUMS.txt`, and the
  minisign signature verified with `trusted-release-key.pub` (comment `Intcad v0.1.3`).

## Findings

1. **v0.1.3 MSI installs cannot be upgraded by basic-UI or silent 0.1.4 installs, including
   v0.1.3's own one-click update.**
   - v0.1.3's `LaunchCondition` `UILevel = 5 OR INTCAD_RUNTIME_TERMS = 1` is unconditioned in
     its `InstallExecuteSequence`.
   - `RemoveExistingProducts` removes 0.1.3 with only
     `UPGRADINGPRODUCTCODE … CLIENTUILEVEL=2 REMOVE=ALL`, and with the parent's UI level.
     Under `/passive`, that UI level is 3, so 0.1.3 refuses its own removal and the whole
     upgrade rolls back (`s5-v013-updater-passive-policy.log.gz`, lines 16335–16661).
   - The same applies to `/qn`, even with `INTCAD_RUNTIME_TERMS=1`, because the property is
     not passed to the nested removal. This is inferred from the nested command line, not
     tested.
   - A full-UI install works (scenario 6).
   - **Nothing in 0.1.4's MSI, `develop` or `main` can change this:**
     - the nested session's properties are fixed;
     - the lane requires `RemoveExistingProducts` between `InstallValidate` and
       `InstallInitialize`.
   - **Mitigations:**
     - (a) Release notes for 0.1.3 users: run the downloaded MSI (full UI). Administrators
       first run `msiexec /x {A4429B9D-1D68-4856-B32E-6318C131D247} INTCAD_RUNTIME_TERMS=1`.
     - (b) Optionally, do not publish the fixed-name `intcad-windows-x64.msi` asset in v0.1.4.
       Then v0.1.3's Install reports "this release has no package…" (v0.1.3
       `install.rs:254`) instead of failing silently. This is from reading the code; it was
       not tested.
2. **A same-version or major upgrade without the licence page drops the installer record**, as
   #240 intends. The next start asks, and the person's record is per user.
3. **A `/passive` update cannot be cancelled from its window.** In practice, 1602 comes from a
   declined UAC prompt.

## Time and resources

| Step | Time |
|---|---|
| Build VM boot | 42 s |
| VS Build Tools install | 266 s |
| Release build (all phases) | 1,409 s |
| Agent build | 28 s |
| Clean-VM agent smoke | 708 s, concurrent with the build |
| MSI assembly | 29 s |
| MSI lane | 439 s |
| Second lane run (0.1.4′) | 399 s |
| Scenarios, with reruns | about 3 h |

- **VMs** `r3-build` and `r3-clean` were created, then stopped and removed: 62 GB of disks
  freed.
- **Worktrees:**
  - `.worktrees/client-204-r3-src` (detached at 8d701baa, E2E source) was removed.
  - `.worktrees/client-204-rehearsal-w2` (`main`, no commits) is kept for the controller.
