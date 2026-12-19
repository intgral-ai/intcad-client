# R5 rehearsal packages: Intcad 0.1.4, Linux x86-64 (tar.gz, DEB) and Windows x64 (MSI), built-in agent included

These three packages are **local rehearsal packages**. They are built with the release recipe for the
Work Items real-window acceptance. They are **not signed, not published and not a release**: the
run-bound values below are rehearsal values, and the release admission refuses them.

They supersede R4's Linux and Windows packages (`../95ec4065…/`) for the acceptance: same recipe,
newer source (`develop` a79f3725, with the Work Items fixes #266, #268 and #273 and the 0.1.4 release
notes #263).

| Package | Bytes | SHA-256 |
|---|---:|---|
| `intcad-0.1.4-linux-x86_64.tar.gz` | 232,620,931 | `51c2086c42be82e9ee9bf50666c76e0339930be13db4d15eb975ffb5c5c7fef4` |
| `intcad-0.1.4-linux-x86_64.deb` | 236,162,438 | `4f7a3dfe3fd76198d097defb5ff5332c4e05c384d51cc038b58149c334c52c04` |
| `intcad-0.1.4-windows-x64.msi` | 156,660,460 | `d3ecc5d14e280f211c1474f3ce5058de5a5853f7e5f770be7c08ad7fc9cdd9c2` |

`SHA256SUMS` lists the three digests (`sha256sum -c SHA256SUMS`). `evidence/` holds the release
identity, the Linux build inventory, both agents' manifests, checks and smokes, each lane's evidence
documents and readbacks, the MSI lane result, the Windows build receipt and binary checks, the
install-check log and the drivers used. See `WINDOWS.md` for the MSI's install command and notes.

## Identity

- **Source:** `intgral-ai/intcad-client` `develop`
  `a79f3725c69fa431e2faf90219a0fc9770993797`, tree `3f897cbb61c2048b774d5553a1fbe26099d67f8e`,
  `desktop/Cargo.lock` `sha256:070424355744486e9e0b0de34f245f0f97a1e024534ba64d404c6abddbf6e18e`.
  Commit time 1797401450 (2026-12-16T06:10:50Z). Engine `e8c576e144d40e69d2875eac7c4b4da5d28adede`.
  It includes #263 (0.1.4 release notes), #266 (the built-in Assistant's Work Items tools, only it),
  #268 (keep the draft and hold Send while a goal hand-off prepares) and #273 (do not call a goal ready
  for review while the Assistant is working on it).
- **Control plane (packaging code):** `origin/main` was `3529386f9268a2c967ba80b6ca4bde378e95ca82`
  at run time; per the controller ruling of 2026-12-15, R5 keeps R4's proven recipe at
  `288df2232939936a395aede9cedec58273bc52c8`, unmodified. It includes #239 (static C runtime in the
  Windows recipe).
- **Tool lock:** `package_tools.lock.json`
  `sha256:0bbe30a247055437e471ef0d06c273c2c28250f8c2a68a78f43605b21ed78ea4`.
- **Rehearsal release (R5's own).** R4's binding names 95ec4065 and R1/R3 name earlier sources;
  `read_candidate` requires the exported tree to equal the binding's tree, so R5 has its own binding,
  used by both lanes:
  - Run `990000000051`, `workflowSha` 288df223, binding
    `sha256:c0f5053ff023c80fb979e795b35a9da2eb365a691f6e9efa0d17d4fca08472c6`.
  - Artifact IDs: Linux payload `990000000052`, admission `990000000053`, approval `990000000055`.
  - The MSI cross-check uses **R5's real Linux payload facts**.
  - `qualificationSha256` and `contractSha256` come from `platform_eligibility_approvals.json`; that
    approval names `acfca171`, not develop, so the real admission would refuse this binding.
- **Desktop binaries, Linux:**
  - `intcad`: `sha256:acc0ab4c8137899fd359f61d6ed9f391b431e169145d7433d9c478e176b6faa7`, 283,546,240 bytes.
  - `intcad-cli`: `sha256:8e6a8e0e31854d6a30bd5061e679ffd033fc1299bc1212fd93d10c6709376463`, 176,534,592 bytes.
  - Both report version `0.1.4`. The client ID, both origins and the develop SHA are in `intcad`.
  - Payload archive: `sha256:a1b2c9a28435e596e5b13a3707b8c4c4fa429051273f9802224afe59203bd363`,
    147,654,993 bytes.
- **Desktop binaries, Windows:**
  - `intcad.exe`: `sha256:baf82ce00c88cffd3dfa6e60c8e9b21d67a4a46929eb9f214fe46b44423c1687`, 247,427,072 bytes.
  - `intcad-cli.exe`: `sha256:e3b93f85a01be35ea976c4e0e6ab09f45b9cda42eb6b007dcc7b3b8e3cd02035`, 153,720,832 bytes.
  - Both report `0.1.4` and link the C runtime statically. Payload ZIP
    `sha256:95f385515d9d500c64bf64f5cf6e1663c8de6e8f6829a6d31b2e980c6f0967ad`, 135,117,300 bytes.
- **Built-in agent:**
  - Linux `agent.json` `sha256:4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`
    (identical to R4's); Windows `agent.json` `sha256:0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653`
    (identical to R4's).
  - Node 22.23.4. `@mastra/code-sdk` 1.19.1, `@mastra/core` 1.84.0, `@agentclientprotocol/sdk` 0.21.1.
  - Linux: 10,591 files (275,573,871 bytes). Windows: 10,596 files (236,764,403 bytes). 341 licensed
    packages. Skills: `modelling-skills` and `context-skills`. Left out: browser tools, DuckDB, voice,
    Postgres, the `@mastra/mcp` type-generation CLI, fastembed and `hono-openapi`.
  - Installed at `lib/intcad/mastra-agent` beside `bin/` on Linux (DEB `/usr`, tar.gz inside
    `intcad-0.1.4-linux-x86_64/`), and `C:\Program Files\Intcad\mastra-agent` on Windows. The app
    looks for `<exe dir>/../lib/intcad/mastra-agent` on Linux and `<exe dir>\mastra-agent` on Windows.
  - Check and smoke: Linux check PASS (0 problems, 10,591 files), smoke PASS 28/28. Windows check
    PASS (0 problems, 10,596 files), Windows smoke **PASS 28/28** in the build VM and the VC runtime
    probe PASS (loaded `node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll` from the agent folder).

## How it was built

Each step used the control plane's own code.

1. **Export.** `package_inputs.export_candidate` exported the source from Git objects (1,850 files);
   `read_candidate` re-hashed it to the admitted tree.
2. **Desktop, Linux.** `desktop_build_run.py`'s own functions ran in a rootless podman `ubuntu:22.04`
   container (glibc 2.35), bootstrapped with `python3`, `sudo`, `curl` and `rustup`:
   - `install_native_dependencies` (live Jammy archive, `APT_PACKAGES`), `install_toolchain`
     (Rust 1.99.1 minimal), `verify_platform` (PASS, Platform run 48622176063/1).
   - `build_and_test`: dependency fetch through the HTTPS proxy, `cargo metadata`, the release build
     as `DESKTOP_RELEASE_ARGV` in the bwrap and seccomp sandbox as `nobody`, binary evidence, the CLI
     save/reopen self-test and `staged_measurements`.
   - Release variables merged into the sandbox Cargo environment, as design §4 / T3 will:
     `SOLIDCRAFT_RELEASE=1`, `SOLIDCRAFT_VERSION=0.1.4`,
     `SOLIDCRAFT_GIT_REVISION_OVERRIDE=a79f3725…`, `SOLIDCRAFT_WITH_MASTRA=0`,
     `SOURCE_DATE_EPOCH=1797401450`, and the three production account values.
   - Cold build: new target directory, no sccache.
3. **Payload.** The members were zipped as the upload artifact is;
   `linux_build_payload.verify_linux_build_payload` accepted them (`evidence/release/facts.json`).
4. **Agent, Linux.** `package_tools.build_agent("x86_64-unknown-linux-gnu", …)` with the real lock on
   this host: check PASS (0 problems), smoke PASS 28/28.
5. **Packages, Linux.** A `ubuntu:22.04` container whose apt sources are
   `snapshot.ubuntu.com/ubuntu/20261201T000000Z` ran `package_assemble.stage` once, then `assemble`
   for tar and DEB (`local_reference=False`). Each lane's input was taken in with
   `_validate_approval`, `_check_auxiliary` and `_extract_auxiliary`; then
   `produce_from_verified_payload` + `_readback`, and `linux_deb_producer.produce`.
   `predict_tarball` was byte-identical to the tar lane's tarball.
6. **Install check.** A fresh `ubuntu:22.04` container installed the DEB with
   `apt-get install ./…deb` and extracted the tar.gz; every step passed.
7. **Desktop, Windows.** As R4: `desktop_build_native.py`'s own functions in `main()`'s order in
   Windows 11 24H2 VM `r5-build` (8 cores, 12 GiB, a second 80 GiB disk with a fixed 32 GiB
   pagefile). `verify_raw_tree` before and after, `child_environment` (the recipe's `+crt-static`
   comes from `NATIVE_RUSTFLAGS`), `runner_facts`, pinned Rust 1.99.1, `build_release`,
   `smoke_binaries` (version, static CRT, icon), `receipt`, `stage_packaging_binaries`,
   `verify_packaging_zip`. Release variables as on Linux, with `SOURCE_DATE_EPOCH=1797401450`.
8. **Agent, Windows.** `package_tools.build_agent("x86_64-pc-windows-msvc", …)` on this host with the
   real lock: check PASS (0 problems, 10,596 files). Its cross-build smoke is `NOT_RUN`; the R5
   build VM then ran `package_tools.windows_smoke` on the same agent tree: smoke PASS 28/28 and VC
   runtime probe PASS (loaded `VCRUNTIME140.dll` from the agent folder, not System32).
9. **MSI.** `package_assemble.assemble("msi", …)` on this host (21.5 s, 10,605 files, 45 kit files,
   `local_reference=False`), then the lane's own `select_approval`, `stage` (WiX 5.0.2 from the lock;
   build 100.5 s, decompile 21.1 s, 5,359,971 bytes) and `check_zip_members` readback on an
   upload-artifact-shaped ZIP. The readback used R2's corrected non-ZIP64 step.
10. **Hand-off.** The three packages, `SHA256SUMS` and `evidence/` (81 files).

## Differences from the protected recipe and from R4

1. **Host:**
   - The Linux build ran in a local rootless podman container (`--privileged`, so bwrap can create
     namespaces), not a GitHub-hosted runner; `runner_facts()` was not run.
   - The Windows build ran in Windows 11 24H2 Enterprise Evaluation VM `r5-build` (8 cores, 12 GiB,
     a second 80 GiB disk with a fixed 32 GiB pagefile), not `windows-2025`.
   - Agents were built on this CachyOS host; tools ran with `image=REFERENCE_HOST`, so the evidence
     `hostImage` fields are null.
2. **Source:** develop was exported, not checked out at the policy pin (`acfca171`);
   `verify_checkout`/`require_source` were not run (they pin `acfca171`). The inventories and receipts
   name develop.
3. **Control:** `origin/main` was `3529386f` at run time; per the controller ruling R5 keeps R4's
   recipe commit `288df2232939936a395aede9cedec58273bc52c8` unchanged. `workflowSha` is that real
   control commit.
4. **Release variables:** added by the drivers, as T3 will do. The control code sets none today.
5. **Rehearsal values:** R5's run/binding/artifact IDs above; the admission is hand-written in
   `admission_record`'s shape and marked `rehearsal`; the upload receipt and artifact metadata were
   synthesized. The Linux runner label and environment are set to `ubuntu-22.04`/`github-hosted`
   because `linux_build_payload` requires them; `image_os` and `image_version` say `REHEARSAL`.
6. **Linux scope:** only the tar.gz and DEB were produced. RPM, AppImage, Arch and Flatpak were
   **not produced** (the acceptance installs the DEB); no fan-out lane, no Flatpak runtime check and no
   bwrap tar smoke ran.
7. **Windows scope (difference from R4):** the Windows agent smoke **PASSED** (28/28) in the
   `r5-build` VM via `package_tools.windows_smoke`; the VM has the VC++ redistributable 14.52.37029 in
   System32, so the probe proved the agent's own `VCRUNTIME140.dll` loaded from its folder. The MSI
   assembly is therefore **not** a local reference assembly (`localReference: false`), unlike R4
   where smoke was NOT_RUN. R3's clean-VM installer scenarios were **not repeated**: `solidcraft.wxs`,
   the runtime-terms code and the updater code are unchanged between 95ec4065 and a79f3725. See
   `WINDOWS.md`.
8. **Windows build:** one attempt with 8 cores, 12 GiB and the fixed 32 GiB pagefile (cargo 1092.5 s,
   all phases 1171.2 s). R4 needed two attempts to raise the pagefile; R5's VM already had it.
9. **Lane plumbing not run:** owner pin authorization, artifact download/upload, the uploaded-bytes
   readback by ID, and the bwrap tar smoke runner.
10. **Not done:** signing, `.zsync`, the checksum list and publication.

## What was checked

All checks PASS unless marked otherwise.

- **Desktop, Linux:** Platform qualification; binary version, ELF interpreter and `ldd -r`; CLI
  save/reopen (6000 mm³), update (6000 + 24) and exact backup; payload verifier.
- **Desktop, Windows:** source tree unchanged before/after; versions `0.1.4`, the embedded icon and the
  static C runtime for both programs; `windows_crt_imports.vc_runtime_imports` found no `vcruntime*`,
  `ucrtbase*` or `api-ms-win-crt-*` import and no delay-loaded DLL; exactly one build-info record with
  `commit=a79f3725…` and `date=2026-12-16` and the recomputed account digest
  `sha256:8d9ada33…f9ef69`; `intcad-cli.exe` has none; no LNK4098 in the build log, with a positive
  control.
- **Agent, Linux:** check (0 problems, 10,591 files) and smoke (28/28). **Agent, Windows:** check
  (0 problems, 10,596 files); smoke PASS 28/28 in the build VM and VC runtime probe PASS loading
  `VCRUNTIME140.dll` from the agent folder.
- **Lanes:** each lane's own readback: tar handoff readback, DEB control and data, MSI
  `produce_msi` tables/media/cabinets/decompile/identity, and `check_zip_members` on the
  upload-artifact-shaped ZIP.
- **Install check** in a fresh `ubuntu:22.04` container:
  - `apt-get install ./…deb` with dependencies resolved (12,716 files installed by dpkg).
  - `intcad 0.1.4`, `intcad-cli 0.1.4`.
  - `/usr/lib/intcad/mastra-agent/{agent.json,node,agent/main.mjs,…}` present, agent check PASS
    (10,591 files), smoke 28/28 on a copy, CLI save/reopen 6000 mm³.
  - The same checks on the tar.gz after extraction.
- **NOT_RUN:** GUI start on Linux or Windows; installing the tar.gz as a system package; the MSI install
  and uninstall scenarios (R3's clean-VM reference; the Windows agent smoke ran in the build VM which
  has the VC++ redistributable); a second byte-comparison build.

## Time and resources

| Step | Time |
|---|---|
| Windows VM create and boot (Phase A) | about 1 min (golden clone) |
| VM tool provisioning (git, pwsh, Python, .NET, rustup) | 104 s |
| VS Build Tools 2026 18.13.1 install | 263 s |
| Linux desktop build (all phases) | 794 s; a first attempt failed at publish after 525 s because `/r5/payload` pre-existed, then passed after removing it |
| Linux payload | 19 s |
| Linux agent build | 100 s |
| Linux packaging (stage + tar + DEB + predict) | 193 s |
| Linux install check | 135 s |
| Windows desktop build (all phases) | 1199 s wall (cargo 1092.5 s) |
| Windows agent build | 31 s |
| Windows agent smoke in the build VM | 245 s |
| MSI assembly | 21.5 s |
| MSI lane (prepare + WiX stage + readback) | 238 s (WiX build 100.5 s) |
| Hand-off | 1 s |

Scratch `~/.cache/opencode-r5/` used 7.3 GB. The build VM's disk was removed with
`intcad-e2e --platform windows --source client-204-r5-src --task r5-build clean` after the MSI was
copied out and checked. The two worktrees are left clean at their commits.
