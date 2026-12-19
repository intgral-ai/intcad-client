# R5 rehearsal package: Intcad 0.1.4, Windows x64 MSI, built-in agent included

This MSI is a **local rehearsal package**, built with the release recipe from the same source as the
Linux packages beside it. It is **not signed, not published and not a release**.

**It supersedes R4's MSI for the Work Items acceptance.** R4's package stays in `../95ec4065…/` for
reference; R5's source is `develop` a79f3725, which adds the Work Items fixes #266, #268 and #273.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `intcad-0.1.4-windows-x64.msi` | 156,660,460 | `d3ecc5d14e280f211c1474f3ce5058de5a5853f7e5f770be7c08ad7fc9cdd9c2` |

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
  `a79f3725c69fa431e2faf90219a0fc9770993797`, tree `3f897cbb61c2048b774d5553a1fbe26099d67f8e`,
  `desktop/Cargo.lock` `sha256:0704243…e18e`. Commit time 1797401450 (2026-12-16T06:10:50Z). Engine
  `e8c576e1`. It includes #263 (release notes), #266 (built-in Assistant Work Items tools), #268
  (keep draft and hold Send during hand-off) and #273 (don't call a goal ready for review while the
  Assistant works).
- **Control plane:** `origin/main` was `3529386f` at run time; per the controller ruling R5 keeps
  R4's recipe commit `288df2232939936a395aede9cedec58273bc52c8`, unmodified (it includes #239, the
  recipe's `+crt-static`). Tool lock
  `sha256:0bbe30a247055437e471ef0d06c273c2c28250f8c2a68a78f43605b21ed78ea4`.
- **Rehearsal release (R5's own):** run `990000000051`, `workflowSha` 288df223, binding
  `sha256:c0f5053ff023c80fb979e795b35a9da2eb365a691f6e9efa0d17d4fca08472c6`, approval artifact
  `990000000055`. R5's Linux lane produced the real payload facts used for the cross-check.
- **Desktop binaries:**
  - `intcad.exe`: `sha256:baf82ce00c88cffd3dfa6e60c8e9b21d67a4a46929eb9f214fe46b44423c1687`, 247,427,072 bytes.
  - `intcad-cli.exe`: `sha256:e3b93f85a01be35ea976c4e0e6ab09f45b9cda42eb6b007dcc7b3b8e3cd02035`, 153,720,832 bytes.
  - Both report `0.1.4` and link the C runtime statically. Payload ZIP
    `sha256:95f38551…f0967ad`, 135,117,300 bytes.
- **Built-in agent:** Windows `agent.json`
  `sha256:0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653`, Node 22.23.4,
  `@mastra/code-sdk` 1.19.1, `@mastra/core` 1.84.0, `@agentclientprotocol/sdk` 0.21.1, 10,596 files
  (236,764,403 bytes). It carries `VCRUNTIME140.dll` beside both native modules with the receipt, the
  terms and the notice. Installed at `C:\Program Files\Intcad\mastra-agent`.
- **MSI inputs:** approval `sha256:33ac47bb0cbc726bc9af933773b766fea30d5aae6c9f6a34fd81db2cdc91d5ea`,
  `approval.zip` `sha256:8f8ab37573f7595800578f1f2ecbbb6680941cf8b773d36b8f036e13fdf86e24`;
  10,605 installed files (639,248,693 bytes); 45 kit files (WiX 5.0.2, both extensions, the `.wxl`,
  the icon, the licence RTF and the generated `package.wxs`). `localReference: false`.

## How it was built

1. **Windows desktop binaries.** One successful attempt in Windows 11 24H2 VM `r5-build` (8 cores,
   12 GiB, fixed 32 GiB pagefile on a second 80 GiB disk; 8 cores verified in the guest).
   - `desktop_build_native.py`'s own functions in `main()`'s order: `verify_raw_tree` before and
     after, `child_environment` (the recipe's `+crt-static` comes from `NATIVE_RUSTFLAGS`),
     `runner_facts`, pinned Rust 1.99.1, `build_release`, `smoke_binaries` (versions, static CRT,
     `check-icon.ps1`), `receipt`, `stage_packaging_binaries`, `verify_packaging_zip`.
   - Release variables as on Linux, with `SOURCE_DATE_EPOCH=1797401450`.
   - Tools: VS Build Tools 2026 18.13.1 (18.13.12511.8), MSVC 14.52.37025, Windows SDK 10.0.26100,
     MinGit 2.56.1.2, PowerShell 7.7.1, Python 3.12.10, .NET 8.0.34, rustup 1.29.3.
   - Cargo: 1092.5 s; all phases 1171.2 s (1199 s wall).
2. **Binary checks (control side, PASS).**
   - No `vcruntime*`, `ucrtbase*` or `api-ms-win-crt-*` import in either executable and no delay-loaded
     DLL (`windows_crt_imports.vc_runtime_imports`).
   - Exactly one build-info record in `intcad.exe`: `release=1`, `version=0.1.4`,
     `commit=a79f3725…`, `date=2026-12-16`, `account=sha256:8d9ada33…f9ef69`, which equals the digest
     recomputed from the three production values. `intcad-cli.exe` has none.
   - No LNK4098 in the build log (count 0); the positive control prints the warning, the recipe flags
     alone do not.
3. **Agent.** `build_agent("x86_64-pc-windows-msvc", …)` on this Linux host with the real lock: check
   PASS (0 problems, 10,596 files) in 30.8 s. Cross-build smoke was `NOT_RUN`; then the R5 build VM
   ran `package_tools.windows_smoke` on the same agent tree (245 s): smoke **PASS 28/28** and VC
   runtime probe **PASS** loading `node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll` from the agent
   folder. The build VM has the VC++ redistributable 14.52.37029 in System32 (from VS Build Tools), so
   the probe proves the agent's app-local copy was loaded, not System32's. Because smoke passed, the
   assembly is **not** a local reference assembly (`localReference: false`), unlike R4. The R3
   clean-VM smoke and installer scenarios were not repeated.
4. **MSI.**
   - `assemble("msi", …)` on this host in 21.5 s.
   - The lane ran in the build VM with the lock's WiX 5.0.2 and .NET 8: `select_approval` on the
     rehearsal pin, the archive digests, `native_package_workflow.stage` unchanged
     (`extract_materials`, `stage_native_payload`, `produce_msi`), and the readback's
     `check_zip_members` on an upload-artifact-shaped ZIP.
   - **WiX build: 100.5 s** (limit 300 s). **Decompile: 21.1 s, 5,359,971 bytes** (cap 16 MiB). Stage
     232.5 s, readback 5.2 s. No limit was raised.
   - The readback used R2's corrected step (no forced ZIP64). The lane archives were placed under
     `lane\work\` as the lane reads them.

## Differences from the protected recipe and from R4/R3

1. **Host:** a local Windows 11 24H2 Enterprise Evaluation VM (`r5-build`, 8 cores, 12 GiB, 32 GiB
   pagefile on a second 80 GiB disk), not `windows-2025` (same build 26100); `runner_facts` got
   rehearsal `RUNNER_*`/`ImageOS` values; VS Build Tools instead of the runner's Visual Studio; the
   agent was built on CachyOS with `REFERENCE_HOST`.
2. **Source:** develop was used, not the policy pin `acfca171`; `verify_raw_tree` ran, but
   `verify_source`/`verify_checkout` did not. The receipt names develop.
3. **Control:** `origin/main` was `3529386f`; R5 kept R4's packing recipe commit `288df223` per the
   controller ruling.
4. **Release variables:** added to the Cargo environment by the driver, as T3 will.
5. **Rehearsal values:** R5's run, binding and approval artifact; the GitHub artifact downloads and
   uploads were replaced by local copies.
6. **Windows agent smoke (difference from R4):** it **ran and passed** in `r5-build` (28/28 plus VC
   runtime probe); R4 recorded it NOT_RUN. The build VM is not a clean machine (VC++ redistributable
   14.52.37029 present), so R2's clean-host absence check is not repeated; the probe proves app-local
   loading. R3's install/uninstall/upgrade scenarios are not repeated; `solidcraft.wxs`, the
   runtime-terms code and the updater code are unchanged since R3 (git diff empty for them between
   8d701baa and a79f3725).
7. **Not run:** `inputs_windows` and `vc_runtime` (design W, not implemented); signing and
   publication are not done.

## What was checked

- **Desktop:** source tree unchanged before and after; versions, embedded icon and static CRT for both
  programs; no VC runtime imports; one correct build-info record (`commit=a79f3725…`,
  `date=2026-12-16`, account `sha256:8d9ada33…f9ef69`); no LNK4098 (with a positive control).
- **Agent:** check PASS (0 problems, 10,596 files); Windows smoke PASS 28/28 in the build VM; VC
  runtime probe PASS (`node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll` loaded from the agent
  folder).
- **MSI lane:** the lane intake at assembly, `produce_msi` (tables, media, cabinets, decompile and
  identity) and the `check_zip_members` readback. The MSI's SHA-256 and size match the lane's stage
  output after copying it out of the VM.
- **NOT_RUN:** installing or uninstalling this MSI, a GUI start, a major upgrade, and the clean-VM
  matrix. R3 proved those for the same installer code and is the reference.

## Time and resources

| Step | Time |
|---|---|
| VM create and boot (Phase A) | about 1 min (golden clone) |
| Tool provisioning (Phase A) | 104 s |
| VS Build Tools install (Phase A) | 263 s |
| Desktop build (all phases) | 1199 s wall (cargo 1092.5 s) |
| Agent build | 31 s |
| Windows agent smoke in the build VM | 245 s |
| MSI assembly | 21.5 s |
| MSI lane | 238 s (WiX build 100.5 s, decompile 21.1 s) |

The VM disk was removed with `intcad-e2e --platform windows --source
client-204-r5-src --task r5-build clean` after the MSI was copied out and checked.
