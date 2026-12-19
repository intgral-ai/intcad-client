# R2 rehearsal package: Intcad 0.1.4, Windows x64 MSI, built-in agent included

This MSI is a **local rehearsal package**. It was built with the release recipe for the Work Items
real-window acceptance. It is **not signed, not published and not a release**. It belongs to R1's
rehearsal release (same binding, rehearsal run `990000000001`), so the run-bound values below are
rehearsal values, and the release admission refuses them.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `intcad-0.1.4-windows-x64.msi` | 156,566,248 | `c80c8bea34715cc0418c6d5203e348d0b17ba7019f4bc7a9655cc2b055b7271c` |

`SHA256SUMS` lists it with the six Linux packages (`sha256sum -c SHA256SUMS`). The Windows evidence
in `evidence/` is prefixed `msi-` or `windows-`. It includes:

- the lane's five evidence documents, `msi-inventory.json` and `msi-approval.json`;
- the native build receipt and result;
- the agent manifest and its build and smoke records;
- the clean-VM proofs, and the install and uninstall results;
- the installed-tree runtime probe;
- the licence-page screenshot (`msi-licence-page.png`, taken inside the VM; keep it local).

## Identity

- **Source:** `intgral-ai/intcad-client` `develop` `9d647860361da0f3bded69f4e073897f864d9446`, tree
  `90cd34ef5580fa82135939c48d975b4d2f6002ab`, `desktop/Cargo.lock`
  `sha256:070424355744486e9e0b0de34f245f0f97a1e024534ba64d404c6abddbf6e18e`. Engine `e8c576e1`.
- **Control plane:**
  - `origin/main` `a9dd966eaa9bf26a5dcd34f583f903a7be9c48d7`.
  - Plus one local, unpushed commit, `b1a812d6` on `release/rehearsal-win`, which fixes the runtime
    load check (see "Findings").
  - `.github/scripts/` is byte-identical to R1's `ffd7ab84`.
- **Tool lock:** `package_tools.lock.json`
  `sha256:3d15a5ecd893bb843a5b8fcc930c20d1712554ff125f193f999a47a0b5ef6b91`. It is a9dd966e's lock.
  It differs from R1's lock by #231's Visual C++ runtime and WiX entries.
- **Binding:** R1's, `sha256:567a784888812ef06581c9d319816d617bf2af5d701a71bc05ed1be6fe893589`
  (`workflowSha` `ffd7ab84`, run `990000000001`).
- **Desktop binaries:**
  - `intcad.exe`: `sha256:c4b790c0f96f06203b280e664be2869ef175f8c43b6adff1e3ea5d1839cdfb44`,
    247,435,264 bytes.
  - `intcad-cli.exe`: `sha256:8b78bc41be621f90904e90401944391d4b1bf56864a42286978893056f991a05`,
    153,715,200 bytes.
  - Both report `0.1.4`. Both link the C runtime statically.
  - The payload ZIP is `sha256:bd8be06fd768029a48b2cfb608d4ff602a26547d66bdf035de718939c5b7936e`.
- **Built-in agent:** `agent.json` `sha256:0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653`.
  - Node 22.23.4 (`node.exe` at the lock's pin). The SDKs are the same as on Linux:
    `@mastra/code-sdk` 1.19.1, `@mastra/core` 1.84.0, `@agentclientprotocol/sdk` 0.21.1.
  - 10,596 files (236,763,143 bytes), 341 licensed packages. Same skills and left-out set as Linux.
  - `VCRUNTIME140.dll` 14.52.37029.0,
    `sha256:eb1ee979bf02324712346e5bdbfc59c785388bc50d18cc2688aae4b0734915a0`, 176,488 bytes.
    It comes from the lock's `vcruntime140.dll` entry (Microsoft's
    `Microsoft.VC.14.52.CRT.Redist.X64.base` package). It sits beside both native modules,
    `@libsql/win32-x64-msvc` and `@ast-grep/napi-win32-x64-msvc`, with the receipt, the terms and
    the notice.
- **MSI inputs:**
  - `approval.json` `sha256:ad11225e644d7821aced19ce35cbf95a9bea40f93fdbb8e39595d471f010adfd`;
    `approval.zip` `sha256:d695ab662b82500abdb6380a9dc4f425af5b848f5df4529c2a9786c1ea73f12f`.
  - 10,605 installed files (639,249,993 bytes).
  - 45 kit files: the WiX 5.0.2 tool tree, the two extensions, the `.wxl`, the icon, the licence
    RTF and the generated `package.wxs`.
- **Where the agent is installed:** `C:\Program Files\Intcad\mastra-agent`, beside `intcad.exe`.
  On Windows the app looks for `<exe dir>\mastra-agent`
  (`desktop/crates/ui-egui/src/agent_chat/packaged_runtime.rs:201-226`, `roots_named`, line 219).

## How it was built

1. **Windows desktop binaries.** They were built in a local Windows 11 24H2 VM (E2E task `r2-build`,
   8 cores, 16 GiB) with `desktop_build_native.py`'s own functions, in its order:
   - `verify_raw_tree` on a Git checkout of develop (cloned from a bundle, `core.autocrlf=false`),
     before and after the build.
   - `child_environment` (fresh `CARGO_HOME`/`RUSTUP_HOME`, no cache).
   - `runner_facts`, including the `vswhere` and `rc.exe` check.
   - `main()`'s pinned-Rust install: Rust 1.99.1 minimal, host `x86_64-pc-windows-msvc`.
   - `release_command`: `cargo build --release --locked --target x86_64-pc-windows-msvc …`.
   - The version and `check-icon.ps1` smoke, `receipt`, `stage_packaging_binaries` and
     `verify_packaging_zip`.
   - Tools: VS Build Tools 2026 18.13.1, MSVC 14.52.37025, Windows SDK 10.0.26100, Git 2.56.1,
     PowerShell 7.7.1, Python 3.12.10.
   - Release variables in the Cargo environment:
     - `SOLIDCRAFT_RELEASE=1`, `SOLIDCRAFT_VERSION=0.1.4`, `SOLIDCRAFT_GIT_REVISION_OVERRIDE=9d6478…`.
     - `SOLIDCRAFT_WITH_MASTRA=0` and `SOURCE_DATE_EPOCH=1797302615`.
     - The three production account values.
   - `intcad.exe` contains the client ID, both origins and the full develop SHA. `intcad-cli.exe`
     contains the two values its code reads: the client ID and the product origin.
2. **Agent.** `package_tools.build_agent("x86_64-pc-windows-msvc", …)` ran on this Linux host with
   the real lock, on R1's exported source. The check passed with 0 problems in 41 s. The smoke was
   NOT_RUN (cross build), as designed.
3. **Clean-machine smoke.** A fresh VM from the E2E golden image (task `r2-clean`) was used.
   - It had no `VCRUNTIME140.dll` in `System32` or `SysWOW64`, no Visual C++ entry in the installed
     programs and no `VC\Runtimes` key. Only app-private copies existed, inside Edge, OneDrive and
     Store apps.
   - The embeddable Python 3.12.10 was added under `C:\r2` (no installer, no registry change).
   - `package_tools.windows_smoke` ran on the exact agent tree. The smoke passed 28/28, and
     `check_vc_runtime_loaded` passed: the only `VCRUNTIME140.dll` loaded was
     `node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll`.
4. **MSI.**
   - `package_assemble.assemble("msi", …)` ran on this host (28 s), including the lane's own intake.
   - Then the lane ran in the build VM with the lock's WiX 5.0.2 and .NET 8.0.34:
     `select_approval` on a rehearsal pin, the archive digests, `native_package_workflow.stage`
     unchanged (`extract_materials`, `stage_native_payload`, `produce_msi`), and the readback's
     `check_zip_members` on an upload-artifact-shaped ZIP.
   - **WiX build: 132.0 s** (limit 300 s). **Decompile: 19.4 s**, **5,359,882 bytes** of metadata
     (cap 16 MiB). No limit was raised.

## Differences from the protected recipe

1. **`+crt-static` was added.** `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS=-C target-feature=+crt-static`
   was set as v0.1.3's `package.ps1` did; the candidate's `check-static-crt.ps1` requires it.
   **`desktop_build_native.py` does not set it.**
   - A hello-world built with the same toolchain and the recipe's flags imports `VCRUNTIME140.dll`.
   - On the clean VM, that program exits `0xC0000135` (DLL not found).
   - So binaries from the protected recipe would not start on a machine without the
     redistributable. **This blocks a real release until the recipe sets the flag.**
2. **Host:**
   - A local Windows 11 24H2 Enterprise Evaluation VM, not `windows-2025`. Windows 11 24H2 reports
     the same build, 26100.
   - `runner_facts` got rehearsal `RUNNER_*` and `ImageOS`/`ImageVersion` values.
   - VS Build Tools were installed instead of the runner's Visual Studio.
   - The agent was built on CachyOS with `REFERENCE_HOST`.
3. **The build ran in two attempts in one target directory.**
   - Attempt 1 ran 8 jobs in 10 GiB and stopped after 1,264 s with `memory allocation … failed`.
   - Attempt 2, with 16 GiB and a 32 GiB pagefile, reused the finished crates and completed in
     561 s.
4. **Source:**
   - develop was used, not the policy pin `acfca171`, so `verify_source` and `verify_checkout`
     were not run; `verify_raw_tree` was.
   - The receipt names develop. There is no T2 build-info record, as in R1.
5. **Release variables:** they were added to the Cargo environment by the driver, as T3 will do.
6. **Rehearsal values:**
   - R1's run, binding and admission.
   - The native receipt's `workflow_sha` is `ffd7ab84`, the binding's value.
   - The approval pin's artifact ID is `990000000005`.
   - The GitHub artifact downloads and uploads were replaced by local copies.
7. **Not run:** `inputs_windows` and `vc_runtime` (design W, not implemented). The DLL came from the
   lock. Signing and publication were not done.

## What was checked

All checks PASS unless marked otherwise.

- **Desktop:**
  - The source tree was unchanged before and after the build.
  - The runner SDK check.
  - Versions `0.1.4`, the embedded icon and the static C runtime, for both programs.
  - The embedded account values and the revision.
- **Agent:** the check (0 problems, 10,596 files); on the clean VM, the smoke (28/28) and
  `check_vc_runtime_loaded`.
- **MSI lane:** the lane intake at assembly, `produce_msi` (tables, media, cabinets, decompile and
  identity) and the readback.
- **Install, clean VM, `msiexec /i … /qn INTCAD_RUNTIME_TERMS=1`** (exit 0):
  - The installed tree equals the staged inventory (`verify_installer_tree`, 10,605 files).
  - `intcad 0.1.4` and `intcad-cli 0.1.4`.
  - `vc-runtime-accepted.json` is `{"receipt":"eb1ee979…","channel":"msi"}`.
  - `agent-package.mjs check --read-only` on the installed agent.
  - `windows_smoke` on the installed agent (28/28, runtime from the agent folder).
  - The probe on the installed folder loaded only
    `C:\Program Files\Intcad\mastra-agent\node_modules\@libsql\win32-x64-msvc\VCRUNTIME140.dll`.
- **Interactive install:** the licence page shows the regenerated runtime terms, and Next stays off
  until they are accepted. Cancel installed nothing (exit 1602).
- **Uninstall:**
  - **FAIL:** plain `msiexec /x … /qn` exits **1603**. The recipe's launch condition
    `UILevel = 5 OR INTCAD_RUNTIME_TERMS = 1` also runs on removal
    (`msi-uninstall-without-property.log`).
  - **PASS:** with `INTCAD_RUNTIME_TERMS=1`, the uninstall exits 0. The folder, registry keys, Apps
    entry and shortcut are removed.
  - The clean VM still had no `VCRUNTIME140.dll` in `System32` afterwards.
- **NOT_RUN:** a GUI start, a major upgrade, and an uninstall from Settings › Apps.

## Findings

1. **Recipe, release blocker.** `desktop_build_native.py` must set `+crt-static` for
   `x86_64-pc-windows-msvc` (difference 1).
2. **Admitted `solidcraft.wxs`.** The launch condition needs `Installed OR …` (or a `REMOVE`
   check):
   - Silent removal fails today.
   - Silent major upgrades from this package will probably fail too (inferred, not tested).
3. **Control code, fixed locally.** `check_vc_runtime_loaded` refused the agent's own DLL, because
   Node reports it as `\\?\C:\…`.
   - Commit `b1a812d6` strips the `\\?\` and `\\?\UNC\` prefixes, with a test.
   - The release-drafts suite passes: 638 tests, 25 skipped.
