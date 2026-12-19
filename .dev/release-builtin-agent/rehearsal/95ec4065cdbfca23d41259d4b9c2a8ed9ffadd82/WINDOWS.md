# R4 rehearsal package: Intcad 0.1.4, Windows x64 MSI, built-in agent included

This MSI is a **local rehearsal package**, built with the release recipe from the same source as the
Linux packages beside it. It is **not signed, not published and not a release**.

**It supersedes R3's MSI for the Work Items acceptance.** R3's package stays in `../8d701baa…/` for
reference; R4's source is `develop` 95ec4065, which adds #254 and #256.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `intcad-0.1.4-windows-x64.msi` | 156,635,884 | `9457ccedd365ca03ef07962512d9c85f642a14dc3012b4b952bb1dd7d85a6fb3` |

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
  `95ec4065cdbfca23d41259d4b9c2a8ed9ffadd82`, tree `5552a618f15e40dce85e92f875084864f65e2365`,
  `desktop/Cargo.lock` `sha256:0704243…e18e`. Commit time 1797347099 (2026-12-15T15:04:59Z). Engine
  `e8c576e1`. It includes #232 (build-info record), #240 (launch condition, `RuntimeAssent`, updater
  exit code) and #256 (the built-in Assistant's Work Items tools).
- **Control plane:** `origin/main` `288df2232939936a395aede9cedec58273bc52c8`, unmodified (it
  includes #239, the recipe's `+crt-static`). Tool lock
  `sha256:0bbe30a247055437e471ef0d06c273c2c28250f8c2a68a78f43605b21ed78ea4`.
- **Rehearsal release (R4's own):** run `990000000041`, `workflowSha` 288df223, binding
  `sha256:4eed36dd21062a626e92433f6ddfa3c9cf790f90023bc97338ab072b65b04f30`, approval artifact
  `990000000045`. R4's Linux lane produced the real payload facts used for the cross-check.
- **Desktop binaries:**
  - `intcad.exe`: `sha256:14dd5a61d87527aca67973afe89c06282861d3ec446e85dc79f2f22790bf34d8`, 247,392,256 bytes.
  - `intcad-cli.exe`: `sha256:c3560882b1493cb3146767818b9abe77355b5db2eee0be37008c853ac8f3d6c0`, 153,720,832 bytes.
  - Both report `0.1.4` and link the C runtime statically. Payload ZIP
    `sha256:1a982607…d00911`, 135,117,969 bytes.
- **Built-in agent:** Windows `agent.json`
  `sha256:0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653`, Node 22.23.4,
  `@mastra/code-sdk` 1.19.1, `@mastra/core` 1.84.0, `@agentclientprotocol/sdk` 0.21.1, 10,596 files
  (236,764,403 bytes). It carries `VCRUNTIME140.dll` beside both native modules with the receipt, the
  terms and the notice. Installed at `C:\Program Files\Intcad\mastra-agent`.
- **MSI inputs:** approval `sha256:a769e1fb…0c46`, `approval.zip` `sha256:4881f6d5…e0fd4`;
  10,605 installed files (639,213,877 bytes); 45 kit files (WiX 5.0.2, both extensions, the `.wxl`,
  the icon, the licence RTF and the generated `package.wxs`).

## How it was built

1. **Windows desktop binaries.** One successful attempt in Windows 11 24H2 VM `r4-build` (8 cores,
   12 GiB, fixed 32 GiB pagefile on a second disk), after an aborted attempt to raise the pagefile.
   - `desktop_build_native.py`'s own functions in `main()`'s order: `verify_raw_tree` before and
     after, `child_environment` (the recipe's `+crt-static` comes from `NATIVE_RUSTFLAGS`),
     `runner_facts`, pinned Rust 1.99.1, `build_release`, `smoke_binaries` (versions,
     static CRT, `check-icon.ps1`), `receipt`, `stage_packaging_binaries`, `verify_packaging_zip`.
   - Release variables as on Linux, with `SOURCE_DATE_EPOCH=1797347099`.
   - Tools: VS Build Tools 2026 18.13.1, MSVC 14.52.37025, Windows SDK 10.0.26100, MinGit 2.56.1.2,
     PowerShell 7.7.1, Python 3.12.10, .NET 8.0.34, rustup 1.29.3.
   - Cargo: 851.4 s; all phases 925 s.
2. **Binary checks (control side, PASS).**
   - No `vcruntime*`, `ucrtbase*` or `api-ms-win-crt-*` import in either executable and no delay-loaded
     DLL (`windows_crt_imports.vc_runtime_imports`).
   - Exactly one build-info record in `intcad.exe`: `release=1`, `version=0.1.4`,
     `commit=95ec4065…`, `date=2026-12-15`, `account=sha256:8d9ada33…f9ef69`, which equals the digest
     recomputed from the three production values. `intcad-cli.exe` has none.
   - No LNK4098 in the build log (count 0); the positive control prints the warning, the recipe flags
     alone do not.
3. **Agent.** `build_agent("x86_64-pc-windows-msvc", …)` on this Linux host with the real lock: check
   PASS (0 problems, 10,596 files) in 36.5 s. The smoke is NOT_RUN because a cross-built agent needs a
   Windows host without the VC++ redistributable, so the assembly is a **local reference assembly**
   (`localReference: true`, recorded in `evidence/msi/msi-assemble.json`). The R3 clean-VM smoke and
   installer scenarios were not repeated.
4. **MSI.**
   - `assemble("msi", …)` on this host in 26.3 s.
   - The lane ran in the build VM with the lock's WiX 5.0.2 and .NET 8: `select_approval` on the
     rehearsal pin, the archive digests, `native_package_workflow.stage` unchanged
     (`extract_materials`, `stage_native_payload`, `produce_msi`), and the readback's
     `check_zip_members` on an upload-artifact-shaped ZIP.
   - **WiX build: 123.3 s** (limit 300 s). **Decompile: 24.7 s, 5,359,971 bytes** (cap 16 MiB). Stage
     315.0 s, readback 5.6 s. No limit was raised.
   - The readback used R2's corrected step (no forced ZIP64). The first lane invocation failed before
     WiX because the copied driver placed the archives in `lane\` while the lane reads `lane\work\`;
     the rerun with the archives in `work\` passed.

## Differences from the protected recipe and from R3

1. **Host:** a local Windows 11 24H2 Enterprise Evaluation VM (`r4-build`, 8 cores, 12 GiB, 32 GiB
   pagefile on a second 80 GiB disk), not `windows-2025` (same build 26100); `runner_facts` got
   rehearsal `RUNNER_*`/`ImageOS` values; VS Build Tools instead of the runner's Visual Studio; the
   agent was built on CachyOS with `REFERENCE_HOST`.
2. **Source:** develop was used, not the policy pin `acfca171`; `verify_raw_tree` ran, but
   `verify_source`/`verify_checkout` did not. The receipt names develop.
3. **Release variables:** added to the Cargo environment by the driver, as T3 will.
4. **Rehearsal values:** R4's run, binding and approval artifact; the GitHub artifact downloads and
   uploads were replaced by local copies.
5. **No clean VM:** the agent smoke is NOT_RUN and the assembly is a local reference assembly. R3's
   install/uninstall/upgrade scenarios are not repeated; `solidcraft.wxs`, the runtime-terms code and
   the updater code are unchanged since R3 (git diff empty for them between 8d701baa and 95ec4065).
6. **Not run:** `inputs_windows` and `vc_runtime` (design W, not implemented); signing and
   publication are not done.

## What was checked

- **Desktop:** source tree unchanged before and after; versions, embedded icon and static CRT for both
  programs; no VC runtime imports; one correct build-info record; no LNK4098 (with a positive control).
- **Agent:** check PASS (0 problems, 10,596 files); smoke NOT_RUN (see difference 5).
- **MSI lane:** the lane intake at assembly, `produce_msi` (tables, media, cabinets, decompile and
  identity) and the `check_zip_members` readback. The MSI's SHA-256 and size match the lane's stage
  output after copying it out of the VM.
- **NOT_RUN:** installing or uninstalling this MSI, a GUI start, a major upgrade, and the clean-VM
  matrix. R3 proved those for the same installer code and is the reference.

## Time and resources

| Step | Time |
|---|---|
| VM create and boot | about 2 min (golden clone; two restarts for resources/pagefile) |
| Tool provisioning | 3 min 30 s |
| VS Build Tools install | 3 min 30 s |
| Desktop build (all phases) | 925 s (cargo 851.4 s) |
| Agent build | 36.5 s |
| MSI assembly | 26.3 s |
| MSI lane | 320.9 s (WiX build 123.3 s, decompile 24.7 s) |

The VM disk was 36 GB and was removed with `intcad-e2e --platform windows --source
client-204-r4-src --task r4-build clean` after the MSI was copied out and checked.
