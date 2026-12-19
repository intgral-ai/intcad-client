# R9 rehearsal package: Intcad 0.1.4, Windows x64 MSI, built-in agent included

This MSI is a **local rehearsal package**, built with the release recipe from the same source as the
Linux packages beside it. It is **not signed, not published and not a release**.

**It supersedes R8's MSI for the Work Items acceptance.** R8's package stays in `../a46e21ca…/` for
reference; R9's source is `develop` ff380df2, which adds the credential-sweep fixes #308 and #314 and
the Work Items goal-review fixes #311.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `intcad-0.1.4-windows-x64.msi` | 156,787,436 | `819e43c65b367b85ca456c7da04010ab29acc047d530c589cb404fceb9c04430` |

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
  `ff380df29064d454d11f83c052d12ffd19aba783`, tree `a6f16730571ac3179c71ed8ef1a50aa1aa249294`,
  `desktop/Cargo.lock` `sha256:0704243…e18e` (unchanged from R8; verified). Commit time 1797637261
  (2026-12-18T23:41:01Z); UTC commit date 2026-12-18. Engine `e8c576e1`. It adds #308 (keep the
  credential sweep scheduled when the store refuses a delete), #311 (open the goal as the Assistant
  left it, and offer the review first once the work is in), and #314 (try a failed credential store
  request again before closing the account) since R8.
- **Control plane:** `origin/main` was `6a10279c` at run time; per the controller ruling R9 keeps
  R8/R7/R6/R5/R4's recipe commit `288df2232939936a395aede9cedec58273bc52c8`, unmodified (it includes
  #239, the recipe's `+crt-static`). Tool lock
  `sha256:0bbe30a247055437e471ef0d06c273c2c28250f8c2a68a78f43605b21ed78ea4`.
- **Rehearsal release (R9's own):** run `990000000091`, `workflowSha` 288df223, binding
  `sha256:799c691435b380ae898775c05fc3234d6f86c8e82817d4362e5562f775ed32cf`, approval artifact
  `990000000095`. R9's Linux lane produced the real payload facts used for the cross-check.
- **Desktop binaries:**
  - `intcad.exe`: `sha256:1fd68f0640404b3df1022ca58c8cc89f7dfcd40907a16ad13a37ad8c90be578a`, 248,732,160 bytes.
  - `intcad-cli.exe`: `sha256:e4fb6ba66a25e421201bd0455b9741096f283b4cb8cad216541200f4ea08742d`, 153,747,968 bytes.
  - Both report `0.1.4` and link the C runtime statically. Payload ZIP
    `sha256:493c1d0d562f0040fff55a1151fff701f32a0a8e2494306e67afb8eaffbc11cc`, 135,409,864 bytes.
- **Built-in agent:** Windows `agent.json`
  `sha256:0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653` (**identical to R8**),
  Node 22.23.4, `@mastra/code-sdk` 1.19.1, `@mastra/core` 1.84.0,
  `@agentclientprotocol/sdk` 0.21.1, 10,596 files (236,764,403 bytes). It carries
  `VCRUNTIME140.dll` beside both native modules with the receipt, the terms and the notice. Installed
  at `C:\Program Files\Intcad\mastra-agent`.
- **MSI inputs:** approval `sha256:aa95ed689e002ae7105b6beb1de3db70c807ecfa115c0b315d82ea7c1ef44584`,
  `approval.zip` `sha256:892f849f43baa9b8fa7922f9b582d0b4fd3c245439e1287b52b72446283830aa`;
  10,605 installed files (640,580,917 bytes); 45 kit files (WiX 5.0.2, both extensions, the `.wxl`,
  the icon, the licence RTF and the generated `package.wxs`). `localReference: false`.

## How it was built

1. **Windows desktop binaries.** One successful attempt in Windows 11 24H2 VM `r9-build` (8 cores,
   12 GiB, fixed 32 GiB pagefile on a second 80 GiB disk; 8 cores verified in the guest).
   - `desktop_build_native.py`'s own functions in `main()`'s order: `verify_raw_tree` before and
     after, `child_environment` (the recipe's `+crt-static` comes from `NATIVE_RUSTFLAGS`),
     `runner_facts`, pinned Rust 1.99.1, `build_release`, `smoke_binaries` (versions, static CRT,
     `check-icon.ps1`), `receipt`, `stage_packaging_binaries`, `verify_packaging_zip`.
   - Release variables as on Linux, with `SOURCE_DATE_EPOCH=1797637261`.
   - Tools: VS Build Tools 2026 **18.13.2** (18.13.12514.329, the same as R8/R7/R6, not R5's
     18.13.1), MSVC 14.52.37025, Windows SDK 10.0.26100, MinGit 2.56.1.2, PowerShell 7.7.1,
     Python 3.12.10, .NET 8.0.34, rustup 1.29.3.
   - Cargo: 931.5 s; timed phases summed 992.5 s (1021 s wall).
2. **Binary checks (control side, PASS).**
   - No `vcruntime*`, `ucrtbase*` or `api-ms-win-crt-*` import in either executable and no delay-loaded
     DLL (`windows_crt_imports.vc_runtime_imports`).
   - Exactly one build-info record in `intcad.exe`: `release=1`, `version=0.1.4`,
     `commit=ff380df2…`, `date=2026-12-18`, `account=sha256:8d9ada33…f9ef69`, which equals the digest
     recomputed from the three production values. `intcad-cli.exe` has none.
   - No LNK4098 in the build log (count 0); the positive control prints the warning, the recipe flags
     alone do not.
3. **Agent.** `build_agent("x86_64-pc-windows-msvc", …)` on this Linux host with the real lock: check
   PASS (0 problems, 10,596 files) in 17.6 s. Cross-build smoke was `NOT_RUN`; then the R9 build VM
   ran `package_tools.windows_smoke` on the same agent tree (272 s): smoke **PASS 28/28** and VC
   runtime probe **PASS** loading `node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll` from the
   agent folder. Because smoke passed, the assembly is **not** a local reference assembly
   (`localReference: false`). The R3 clean-VM smoke and installer scenarios were not repeated.
4. **MSI.**
   - `assemble("msi", …)` on this host in 18.0 s.
   - The lane ran in the build VM with the lock's WiX 5.0.2 and .NET 8: `select_approval` on the
     rehearsal pin, the archive digests, `native_package_workflow.stage` unchanged
     (`extract_materials`, `stage_native_payload`, `produce_msi`), and the readback's
     `check_zip_members` on an upload-artifact-shaped ZIP.
   - **WiX build: 112.5 s** (limit 300 s). **Decompile: 19.3 s, 5,359,971 bytes** (cap 16 MiB).
     Stage 290.7 s, prepare 0.2 s, readback 4.9 s. No limit was raised.
   - The readback used R2's corrected step (no forced ZIP64). The lane archives were placed under
     `lane\work\` as the lane reads them, so the lane passed on its first start.
   - Note: the Linux desktop lane's platform-qualification metadata check failed because GitHub's
     qualification artifact expired (see the Linux `README.md`); it did not affect this MSI lane,
     whose own checks passed.

## Differences from the protected recipe and from R4/R5/R6/R7/R8

1. **Host:** a local Windows 11 24H2 Enterprise Evaluation VM (`r9-build`, 8 cores, 12 GiB, 32 GiB
   pagefile on a second 80 GiB disk), not `windows-2025` (same build 26100); `runner_facts` got
   rehearsal `RUNNER_*`/`ImageOS` values; VS Build Tools 2026 **18.13.2** same as R8/R7/R6 instead of
   R5's 18.13.1 (MSVC 14.52.37025 and SDK 10.0.26100 unchanged); the agent was built on CachyOS with
   `REFERENCE_HOST`. The Linux desktop compile ran on the host's podman with the same R7/R8/R9 host
   rule (`CARGO_BUILD_JOBS=14`; see `README.md`); the Windows VM stayed at 8 vCPUs and the Linux and
   Windows desktop compiles did not overlap. The host was less busy than during R8, so timings are
   closer to R7's.
2. **Source:** develop was used, not the policy pin `acfca171`; `verify_raw_tree` ran, but
   `verify_source`/`verify_checkout` did not. The receipt names develop.
3. **Control:** `origin/main` was `6a10279c`; R9 kept R8/R7/R6/R5/R4's packaging recipe commit
   `288df223` per the controller ruling.
4. **Release variables:** added to the Cargo environment by the driver, as T3 will.
5. **Rehearsal values:** R9's run, binding and approval artifact; the GitHub artifact downloads and
   uploads were replaced by local copies.
6. **Windows agent smoke (same as R8):** it **ran and passed** in `r9-build` (28/28 plus VC runtime
   probe). The build VM is not a clean machine (VC++ redistributable present), so R2's clean-host
   absence check is not repeated; the probe proves app-local loading. R3's install/uninstall/upgrade
   scenarios are not repeated; `solidcraft.wxs`, the runtime-terms code and the updater code are
   unchanged since R3.
7. **Linux qualification metadata check failed (same as R6/R7/R8):** the GitHub qualification artifact
   `16444314125` expired; the Linux lane recorded `FAIL: GitHub API returned HTTP 404` in its
   `payload-build.json`. No control/product change or bypass was made.
8. **Not run:** `inputs_windows` and `vc_runtime` (design W, not implemented); signing and
   publication are not done.

## What was checked

- **Desktop:** source tree unchanged before and after; versions, embedded icon and static CRT for both
  programs; no VC runtime imports; one correct build-info record (`commit=ff380df2…`,
  `date=2026-12-18`, account `sha256:8d9ada33…f9ef69`); no LNK4098 (with a positive control).
- **Agent:** check PASS (0 problems, 10,596 files); Windows smoke PASS 28/28 in the build VM; VC
  runtime probe PASS (`node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll` loaded from the agent
  folder). `agent.json` is identical to R8's.
- **MSI lane:** the lane intake at assembly, `produce_msi` (tables, media, cabinets, decompile and
  identity) and the `check_zip_members` readback. The MSI's SHA-256 and size match the lane's stage
  output after copying it out of the VM.
- **NOT_RUN:** installing or uninstalling this MSI, a GUI start, a major upgrade, and the clean-VM
  matrix. R3 proved those for the same installer code and is the reference.

## Time and resources

| Step | Time |
|---|---|
| VM create and boot | 27 s (golden clone); 13 s after resize |
| Tool provisioning | 108 s |
| VS Build Tools install | 358 s |
| Desktop build (all phases) | 1021 s wall (cargo 931.5 s) |
| Agent build | 18 s |
| Windows agent smoke in the build VM | 272 s |
| MSI assembly | 18 s |
| MSI lane | 297 s (WiX build 112.5 s, decompile 19.3 s) |

The VM disk was removed with `intcad-e2e --platform windows --source
client-204-r9-src --task r9-build clean` (guest shutdown was requested from inside, then clean
succeeded in 10 s, rc=0) after the MSI was copied out and checked. No other VM was touched.
