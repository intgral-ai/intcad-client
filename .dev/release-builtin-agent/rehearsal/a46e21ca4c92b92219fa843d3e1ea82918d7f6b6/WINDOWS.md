# R8 rehearsal package: Intcad 0.1.4, Windows x64 MSI, built-in agent included

This MSI is a **local rehearsal package**, built with the release recipe from the same source as the
Linux packages beside it. It is **not signed, not published and not a release**.

**It supersedes R7's MSI for the Work Items acceptance.** R7's package stays in `../5c0b918c…/` for
reference; R8's source is `develop` a46e21ca, which adds the signed-in view fix #301, the New goal
measurement limit #302 and the stored-credential deletion fix #306.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `intcad-0.1.4-windows-x64.msi` | 156,779,244 | `5cd91c3147fd90aeb70a4eed64268df84a42eed15dcb9b9d13c7c960d45d2367` |

`SHA256SUMS` lists it with the two Linux packages (`sha256sum -c SHA256SUMS`). The Windows evidence is
in `evidence/windows/`, `evidence/agent-windows/` and `evidence/msi/`; keep it local.

## Install

```powershell
# interactive (the licence page shows the Visual C++ runtime terms)
msiexec /i intcad-0.1.4-windows-x64.msi

# silent: the runtime-terms assent property is required
msiexec /i intcad-0.1.4-windows-x64.msi /qn INTCAD_RUNTIME_TERMS=1
```

The package is **unsigned**: Windows SmartScreen warns, and an elevated install prompts for UAC. The
VC++ runtime DLL is the agent's own copy
(`C:\Program Files\Intcad\mastra-agent\node_modules\@libsql\win32-x64-msvc\VCRUNTIME140.dll`); the
machine needs no Visual C++ redistributable. Removal: `msiexec /x intcad-0.1.4-windows-x64.msi /qn
INTCAD_RUNTIME_TERMS=1` (R3's finding: the recipe's launch condition also runs on removal, so the
property is required for a silent uninstall; Settings › Apps works without it).

## Identity

- **Source:** `intgral-ai/intcad-client` `develop`
  `a46e21ca4c92b92219fa843d3e1ea82918d7f6b6`, tree `02fec7bb29e756b1f8af045f6f2a4261f423ecce`,
  `desktop/Cargo.lock` `sha256:0704243…e18e` (unchanged from R7; verified). Commit time 1797623873
  (2026-12-18T19:57:53Z). Engine `e8c576e1`. It adds #301 (keep the signed-in view through a
  background check that could not tell), #302 (let a requirement in the New goal form carry a limit
  the app measures), and #306 (delete an operation's stored credentials when it ends, and never
  check for ever) since R7.
- **Control plane:** `origin/main` was `583d2143` at run time; per the controller ruling R8 keeps
  R7/R6/R5/R4's recipe commit `288df2232939936a395aede9cedec58273bc52c8`, unmodified (it includes
  #239, the recipe's `+crt-static`). Tool lock
  `sha256:0bbe30a247055437e471ef0d06c273c2c28250f8c2a68a78f43605b21ed78ea4`.
- **Rehearsal release (R8's own):** run `990000000081`, `workflowSha` 288df223, binding
  `sha256:80137edede6f220908e0f3a957786ec4c87df613c73746e89b0f47acc8495715`, approval artifact
  `990000000085`. R8's Linux lane produced the real payload facts used for the cross-check.
- **Desktop binaries:**
  - `intcad.exe`: `sha256:5b4dabfabdd2f59bb58d2727b4dc7c8464fe45648d6eb62ca7a8dac49a4d4555`, 248,725,504 bytes.
  - `intcad-cli.exe`: `sha256:4e898a1e28acab3ab36b4987e5e625980501ce048927c975e7041c6936e94239`, 153,740,288 bytes.
  - Both report `0.1.4` and link the C runtime statically. Payload ZIP
    `sha256:1824eabe6fc1f961b1dd5561efc7482f904439a1eae3304b5dcaf59b627cbbae`, 135,407,472 bytes.
- **Built-in agent:** Windows `agent.json`
  `sha256:0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653` (**identical to R7**),
  Node 22.23.4, `@mastra/code-sdk` 1.19.1, `@mastra/core` 1.84.0,
  `@agentclientprotocol/sdk` 0.21.1, 10,596 files (236,764,403 bytes). It carries
  `VCRUNTIME140.dll` beside both native modules with the receipt, the terms and the notice. Installed
  at `C:\Program Files\Intcad\mastra-agent`.
- **MSI inputs:** approval `sha256:10fa920f1f47e15f71d0324f81f020921383565c1dcf1fe10a255b51ae7b0c9f`,
  `approval.zip` `sha256:4384d2888a085dfe6af46fe45d7da12b02149fed94961c47a1119df44ba7cb50`;
  10,605 installed files (640,566,581 bytes); 45 kit files (WiX 5.0.2, both extensions, the `.wxl`,
  the icon, the licence RTF and the generated `package.wxs`). `localReference: false`.

## How it was built

1. **Windows desktop binaries.** One successful attempt in Windows 11 24H2 VM `r8-build` (8 cores,
   12 GiB, fixed 32 GiB pagefile on a second 80 GiB disk; 8 cores verified in the guest).
   - `desktop_build_native.py`'s own functions in `main()`'s order: `verify_raw_tree` before and
     after, `child_environment` (the recipe's `+crt-static` comes from `NATIVE_RUSTFLAGS`),
     `runner_facts`, pinned Rust 1.99.1, `build_release`, `smoke_binaries` (versions, static CRT,
     `check-icon.ps1`), `receipt`, `stage_packaging_binaries`, `verify_packaging_zip`.
   - Release variables as on Linux, with `SOURCE_DATE_EPOCH=1797623873`.
   - Tools: VS Build Tools 2026 **18.13.2** (18.13.12514.329, the same as R7/R6, not R5's 18.13.1),
     MSVC 14.52.37025, Windows SDK 10.0.26100, MinGit 2.56.1.2, PowerShell 7.7.1, Python 3.12.10,
     .NET 8.0.34, rustup 1.29.3.
   - Cargo: 1188.8 s; timed phases summed 1276.8 s (1306 s wall). The host was busier than during R7.
2. **Binary checks (control side, PASS).**
   - No `vcruntime*`, `ucrtbase*` or `api-ms-win-crt-*` import in either executable and no delayed-loaded
     DLL (`windows_crt_imports.vc_runtime_imports`).
   - Exactly one build-info record in `intcad.exe`: `release=1`, `version=0.1.4`,
     `commit=a46e21ca…`, `date=2026-12-18`, `account=sha256:8d9ada33…f9ef69`, which equals the digest
     recomputed from the three production values. `intcad-cli.exe` has none.
   - No LNK4098 in the build log (count 0); the positive control prints the warning, the recipe flags
     alone do not.
3. **Agent.** `build_agent("x86_64-pc-windows-msvc", …)` on this Linux host with the real lock: check
   PASS (0 problems, 10,596 files) in 29.6 s. Cross-build smoke was `NOT_RUN`; then the R8 build VM
   ran `package_tools.windows_smoke` on the same agent tree (310 s): smoke **PASS 28/28** and VC
   runtime probe **PASS** loading `node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll` from the
   agent folder. Because smoke passed, the assembly is **not** a local reference assembly
   (`localReference: false`). The R3 clean-VM smoke and installer scenarios were not repeated.
4. **MSI.**
   - `assemble("msi", …)` on this host in 21.6 s.
   - The lane ran in the build VM with the lock's WiX 5.0.2 and .NET 8: `select_approval` on the
     rehearsal pin, the archive digests, `native_package_workflow.stage` unchanged
     (`extract_materials`, `stage_native_payload`, `produce_msi`), and the readback's
     `check_zip_members` on an upload-artifact-shaped ZIP.
   - **WiX build: 114.5 s** (limit 300 s). **Decompile: 20.9 s, 5,359,971 bytes** (cap 16 MiB).
     Stage 256.9 s, prepare 0.2 s, readback 5.2 s. No limit was raised.
   - The readback used R2's corrected step (no forced ZIP64). The lane archives were placed under
     `lane\work\` as the lane reads them, so the lane passed on its first start.
   - Note: the Linux desktop lane's platform-qualification metadata check failed because GitHub's
     qualification artifact expired (see the Linux `README.md`); it did not affect this MSI lane,
     whose own checks passed.

## Differences from the protected recipe and from R4/R5/R6/R7

1. **Host:** a local Windows 11 24H2 Enterprise Evaluation VM (`r8-build`, 8 cores, 12 GiB, 32 GiB
   pagefile on a second 80 GiB disk), not `windows-2025` (same build 26100); `runner_facts` got
   rehearsal `RUNNER_*`/`ImageOS` values; VS Build Tools 2026 **18.13.2** same as R7/R6 instead of
   R5's 18.13.1 (MSVC 14.52.37025 and SDK 10.0.26100 unchanged); the agent was built on CachyOS with
   `REFERENCE_HOST`. The Linux desktop compile ran on the host's podman with the same R7/R8 host
   rule (`CARGO_BUILD_JOBS=14`; see `README.md`); the Windows VM stayed at 8 vCPUs and the Linux and
   Windows desktop compiles did not overlap. The host was busier than during R7 (two engineering
   VMs running), so the desktop build, VS install and lane timings are longer than R7's.
2. **Source:** develop was used, not the policy pin `acfca171`; `verify_raw_tree` ran, but
   `verify_source`/`verify_checkout` did not. The receipt names develop.
3. **Control:** `origin/main` was `583d2143`; R8 kept R7/R6/R5/R4's packaging recipe commit `288df223`
   per the controller ruling.
4. **Release variables:** added to the Cargo environment by the driver, as T3 will.
5. **Rehearsal values:** R8's run, binding and approval artifact; the GitHub artifact downloads and
   uploads were replaced by local copies.
6. **Windows agent smoke (same as R7):** it **ran and passed** in `r8-build` (28/28 plus VC runtime
   probe). The build VM is not a clean machine (VC++ redistributable present), so R2's clean-host
   absence check is not repeated; the probe proves app-local loading. R3's install/uninstall/upgrade
   scenarios are not repeated; `solidcraft.wxs`, the runtime-terms code and the updater code are
   unchanged since R3.
7. **Linux qualification metadata check failed (same as R6/R7):** the GitHub qualification artifact
   `16444314125` expired; the Linux lane recorded `FAIL: GitHub API returned HTTP 404` in its
   `payload-build.json`. No control/product change or bypass was made.
8. **Not run:** `inputs_windows` and `vc_runtime` (design W, not implemented); signing and
   publication are not done.

## What was checked

- **Desktop:** source tree unchanged before and after; versions, embedded icon and static CRT for both
  programs; no VC runtime imports; one correct build-info record (`commit=a46e21ca…`,
  `date=2026-12-18`, account `sha256:8d9ada33…f9ef69`); no LNK4098 (with a positive control).
- **Agent:** check PASS (0 problems, 10,596 files); Windows smoke PASS 28/28 in the build VM; VC
  runtime probe PASS (`node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll` loaded from the agent
  folder). `agent.json` is identical to R7's.
- **MSI lane:** the lane intake at assembly, `produce_msi` (tables, media, cabinets, decompile and
  identity) and the `check_zip_members` readback. The MSI's SHA-256 and size match the lane's stage
  output after copying it out of the VM.
- **NOT_RUN:** installing or uninstalling this MSI, a GUI start, a major upgrade, and the clean-VM
  matrix. R3 proved those for the same installer code and is the reference.

## Time and resources

| Step | Time |
|---|---|
| VM create and boot | 29 s (golden clone); 24 s after resize |
| Tool provisioning | 155 s |
| VS Build Tools install | 695 s |
| Desktop build (all phases) | 1306 s wall (cargo 1188.8 s) |
| Agent build | 30 s |
| Windows agent smoke in the build VM | 310 s |
| MSI assembly | 22 s |
| MSI lane | 263 s (WiX build 114.5 s, decompile 20.9 s) |

The VM disk was removed with `intcad-e2e --platform windows --source
client-204-r8-src --task r8-build clean` (guest shutdown was requested from inside, then clean
succeeded in 8 s, rc=0) after the MSI was copied out and checked. No other VM was touched.
