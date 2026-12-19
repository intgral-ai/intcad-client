# R4 rehearsal packages: Intcad 0.1.4, Linux x86-64 (tar.gz, DEB) and Windows x64 (MSI), built-in agent included

These three packages are **local rehearsal packages**. They are built with the release recipe for the
Work Items real-window acceptance. They are **not signed, not published and not a release**: the
run-bound values below are rehearsal values, and the release admission refuses them.

They supersede R1's Linux packages (`../9d647860…/`) and R3's MSI (`../8d701baa…/`) for the
acceptance: same recipe, newer source (`develop` 95ec4065, with #254 and #256).

| Package | Bytes | SHA-256 |
|---|---:|---|
| `intcad-0.1.4-linux-x86_64.tar.gz` | 232,561,083 | `99dd9efa0f52209b6b8774c1ee57e66c225c8207b699ac823b4555cf223f4d38` |
| `intcad-0.1.4-linux-x86_64.deb` | 236,124,500 | `32b9024513297a47f5fc8faa5641c0148c3c394cdb35fa016d6d084c5d7c0fd4` |
| `intcad-0.1.4-windows-x64.msi` | 156,635,884 | `9457ccedd365ca03ef07962512d9c85f642a14dc3012b4b952bb1dd7d85a6fb3` |

`SHA256SUMS` lists the three digests (`sha256sum -c SHA256SUMS`). `evidence/` holds the release
identity, the Linux build inventory, both agents' manifests and checks, each lane's evidence
documents and readbacks, the MSI lane result, the Windows build receipt and binary checks, the
install-check log and the drivers used. See `WINDOWS.md` for the MSI's install command and notes.

## Identity

- **Source:** `intgral-ai/intcad-client` `develop`
  `95ec4065cdbfca23d41259d4b9c2a8ed9ffadd82`, tree `5552a618f15e40dce85e92f875084864f65e2365`,
  `desktop/Cargo.lock` `sha256:070424355744486e9e0b0de34f245f0f97a1e024534ba64d404c6abddbf6e18e`.
  Commit time 1797347099 (2026-12-15T15:04:59Z). Engine `e8c576e144d40e69d2875eac7c4b4da5d28adede`.
  It includes #232 (build-info record), #240 (MSI launch condition, `RuntimeAssent`, updater exit
  code), #254 (the Linux web view's GTK window) and #256 (the built-in Assistant's Work Items tools).
- **Control plane (packaging code):** `origin/main` `288df2232939936a395aede9cedec58273bc52c8`,
  unmodified. It includes #239 (static C runtime in the Windows recipe).
- **Tool lock:** `package_tools.lock.json`
  `sha256:0bbe30a247055437e471ef0d06c273c2c28250f8c2a68a78f43605b21ed78ea4`.
- **Rehearsal release (R4's own).** R1's binding names 9d647860 and R3's names 8d701baa;
  `read_candidate` requires the exported tree to equal the binding's tree, so R4 has its own binding,
  used by both lanes:
  - Run `990000000041`, `workflowSha` 288df223, binding
    `sha256:4eed36dd21062a626e92433f6ddfa3c9cf790f90023bc97338ab072b65b04f30`.
  - Artifact IDs: Linux payload `990000000042`, admission `990000000043`, approval `990000000045`.
  - The MSI cross-check uses **R4's real Linux payload facts** (R3 had to use R1's placeholder).
  - `qualificationSha256` and `contractSha256` come from `platform_eligibility_approvals.json`; that
    approval names `acfca171`, not develop, so the real admission would refuse this binding.
- **Desktop binaries, Linux:**
  - `intcad`: `sha256:97e52b6c60379ea1d371fc44f2e7777d6bce094ab65ab0347fbcc6adec9015d0`, 283,555,616 bytes.
  - `intcad-cli`: `sha256:8e6a8e0e31854d6a30bd5061e679ffd033fc1299bc1212fd93d10c6709376463`, 176,534,592 bytes.
  - Both report version `0.1.4`. The client ID, both origins and the develop SHA are in `intcad`.
  - Payload archive: `sha256:c29c95259bdd3308fcf657dd4e234ec6e74e84d4d938bfcf7ddc3385c4c02806`,
    147,609,417 bytes.
- **Desktop binaries, Windows:**
  - `intcad.exe`: `sha256:14dd5a61d87527aca67973afe89c06282861d3ec446e85dc79f2f22790bf34d8`, 247,392,256 bytes.
  - `intcad-cli.exe`: `sha256:c3560882b1493cb3146767818b9abe77355b5db2eee0be37008c853ac8f3d6c0`, 153,720,832 bytes.
  - Both report `0.1.4` and link the C runtime statically. Payload ZIP
    `sha256:1a9826077116b92e277e5ccb4af17835243f90f9c23b09d453334632b5d00911`, 135,117,969 bytes.
- **Built-in agent:**
  - Linux `agent.json` `sha256:4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`
    (identical to R1's and R3's); Windows `agent.json` `sha256:0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653`.
  - Node 22.23.4. `@mastra/code-sdk` 1.19.1, `@mastra/core` 1.84.0, `@agentclientprotocol/sdk` 0.21.1.
  - Linux: 10,591 files (275,573,871 bytes). Windows: 10,596 files (236,764,403 bytes). 341 licensed
    packages. Skills: `modelling-skills` and `context-skills`. Left out: browser tools, DuckDB, voice,
    Postgres, the `@mastra/mcp` type-generation CLI, fastembed and `hono-openapi`.
  - Installed at `lib/intcad/mastra-agent` beside `bin/` on Linux (DEB `/usr`, tar.gz inside
    `intcad-0.1.4-linux-x86_64/`), and `C:\Program Files\Intcad\mastra-agent` on Windows. The app
    looks for `<exe dir>/../lib/intcad/mastra-agent` on Linux and `<exe dir>\mastra-agent` on Windows.

## How it was built

Each step used the control plane's own code.

1. **Export.** `package_inputs.export_candidate` exported the source from Git objects (1,846 files);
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
     `SOLIDCRAFT_GIT_REVISION_OVERRIDE=95ec4065…`, `SOLIDCRAFT_WITH_MASTRA=0`,
     `SOURCE_DATE_EPOCH=1797347099`, and the three production account values.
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
7. **Desktop, Windows.** As R3: `desktop_build_native.py`'s own functions in `main()`'s order in
   Windows 11 24H2 VM `r4-build` (8 cores, 12 GiB, 32 GiB pagefile). `verify_raw_tree` before and
   after, `child_environment` (the recipe's `+crt-static` comes from `NATIVE_RUSTFLAGS`),
   `runner_facts`, pinned Rust 1.99.1, `build_release`, `smoke_binaries` (version, static CRT, icon),
   `receipt`, `stage_packaging_binaries`, `verify_packaging_zip`. Release variables as on Linux, with
   `SOURCE_DATE_EPOCH=1797347099`.
8. **Agent, Windows.** `package_tools.build_agent("x86_64-pc-windows-msvc", …)` on this host with the
   real lock: check PASS (0 problems, 10,596 files). The smoke is **NOT_RUN** (cross build; it needs a
   Windows host without the VC++ redistributable), so the MSI assembly is a **local reference
   assembly** (`local_reference=True`).
9. **MSI.** `package_assemble.assemble("msi", …)` on this host (26.3 s, 10,605 files, 45 kit files),
   then the lane's own `select_approval`, `stage` (WiX 5.0.2 from the lock; build 123.3 s, decompile
   24.7 s, 5,359,971 bytes) and `check_zip_members` readback on an upload-artifact-shaped ZIP. The
   readback used R2's corrected non-ZIP64 step.
10. **Hand-off.** The three packages, `SHA256SUMS` and `evidence/` (74 files).

## Differences from the protected recipe and from R1/R3

1. **Host:**
   - The Linux build ran in a local rootless podman container (`--privileged`, so bwrap can create
     namespaces), not a GitHub-hosted runner; `runner_facts()` was not run.
   - The Windows build ran in Windows 11 24H2 Enterprise Evaluation VM `r4-build` (8 cores,
     12 GiB, a second 80 GiB disk with a fixed 32 GiB pagefile), not `windows-2025`.
   - Agents were built on this CachyOS host; tools ran with `image=REFERENCE_HOST`, so the evidence
     `hostImage` fields are null.
2. **Source:** develop was exported, not checked out at the policy pin (`acfca171`);
   `verify_checkout`/`require_source` were not run (they pin `acfca171`). The inventories and receipts
   name develop.
3. **Release variables:** added by the drivers, as T3 will do. The control code sets none today.
4. **Rehearsal values:** R4's run/binding/artifact IDs above; `workflowSha` is the real control commit;
   the admission is hand-written in `admission_record`'s shape and marked `rehearsal`; the upload
   receipt and artifact metadata were synthesized. The Linux runner label and environment are set to
   `ubuntu-22.04`/`github-hosted` because `linux_build_payload` requires them; `image_os` and
   `image_version` say `REHEARSAL`.
5. **Linux scope:** only the tar.gz and DEB were produced. RPM, AppImage, Arch and Flatpak were
   **not produced** (the acceptance installs the DEB); no fan-out lane, no Flatpak runtime check and no
   bwrap tar smoke ran.
6. **Windows scope:** no clean Windows VM was created, so the Windows agent smoke is **NOT_RUN** and the
   MSI assembly is a local reference assembly. R3's clean-VM installer scenarios were **not repeated**:
   `solidcraft.wxs` and the runtime-terms code are unchanged between 8d701baa and 95ec4065. See
   `WINDOWS.md`.
7. **Windows build attempts:** the first attempt was stopped after about 9 minutes to raise the VM
   pagefile from the system-managed 6.5 GB to a fixed 32 GB; the second reused the finished crates in
   `scratch/target` (cargo 851.4 s). (R3 needed 16 GiB; this run proved 12 GiB plus the pagefile is
   enough under this host's load.)
8. **Lane plumbing not run:** owner pin authorization, artifact download/upload, the uploaded-bytes
   readback by ID, and the bwrap tar smoke runner.
9. **Not done:** signing, `.zsync`, the checksum list and publication.

## What was checked

All checks PASS unless marked otherwise.

- **Desktop, Linux:** Platform qualification; binary version, ELF interpreter and `ldd -r`; CLI
  save/reopen (6000 mm³), update (6000 + 24) and exact backup; payload verifier.
- **Desktop, Windows:** source tree unchanged before/after; versions `0.1.4`, the embedded icon and the
  static C runtime for both programs; `windows_crt_imports.vc_runtime_imports` found no `vcruntime*`,
  `ucrtbase*` or `api-ms-win-crt-*` import and no delay-loaded DLL; exactly one build-info record with
  `commit=95ec4065…` and the recomputed account digest `sha256:8d9ada33…f9ef69`; `intcad-cli.exe` has
  none; no LNK4098 in the build log, with a positive control.
- **Agent, Linux:** check (0 problems, 10,591 files) and smoke (28/28). **Agent, Windows:** check
  (0 problems, 10,596 files); smoke NOT_RUN.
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
  and uninstall scenarios (no clean VM); a second byte-comparison build.

## Time and resources

| Step | Time |
|---|---|
| Windows VM create and boot | about 2 min (golden clone; stopped and restarted twice for resources) |
| VM tool provisioning (git, pwsh, Python, .NET, rustup) | 3 min 30 s |
| VS Build Tools 2026 18.13.1 install | 3 min 30 s |
| Linux desktop build (all phases) | 771.7 s (host load 12–34 on 16 cores) |
| Linux agent build | 109.3 s |
| Linux packaging (stage + tar + DEB + predict) | 174 s |
| Linux install check | 466 s |
| Windows desktop build (all phases) | 925 s (cargo 851.4 s) |
| Windows agent build | 36.5 s |
| MSI assembly | 26.3 s |
| MSI lane (prepare + WiX stage + readback) | 320.9 s (WiX build 123.3 s) |
| Hand-off | 20 s |

Scratch `~/.cache/opencode-r4/` used 6.6 GB. The build VM's disk was 36 GB and was removed after the
MSI was copied out and checked (`--task r4-build clean`). The two worktrees are left clean at their
commits.
