# R9 rehearsal packages: Intcad 0.1.4, Linux x86-64 (tar.gz, DEB) and Windows x64 (MSI), built-in agent included

These three packages are **local rehearsal packages**. They are built with the release recipe for the
Work Items real-window acceptance. They are **not signed, not published and not a release**: the
run-bound values below are rehearsal values, and the release admission refuses them.

They supersede R8's Linux and Windows packages (`../a46e21ca…/`) for the acceptance: same recipe,
newer source (`develop` ff380df2, with the three commits since R8: #308 keep the credential sweep
scheduled when the store refuses a delete, #311 open the goal as the Assistant left it, and offer the
review first once the work is in, and #314 try a failed credential store request again before
closing the account).

> **One check failed and is not hidden:** the Linux desktop `verify_platform` qualification check
> recorded `FAIL: GitHub API returned HTTP 404` (0.2 s). The Platform qualification artifact
> `16444314125` of run `48622176063` is no longer exposed by the GitHub API (its retention expired
> between R5 on Dec 16 and R6 on Dec 18; the run's artifact list is empty). No control code, product
> source or check was changed and no workflow was dispatched. The rest of the recipe ran unchanged and
> every other check passed. Details in "What was checked" and "Differences".

| Package | Bytes | SHA-256 |
|---|---:|---|
| `intcad-0.1.4-linux-x86_64.tar.gz` | 232,665,016 | `1b255ab3709df36573e034544db2bd16742048f5b3f063790c12839bbaeb9670` |
| `intcad-0.1.4-linux-x86_64.deb` | 236,228,812 | `4ffe81167b9ea8ed85bc4d8136fc858c1650c3dc6735dadeb3e58fe74b53bde8` |
| `intcad-0.1.4-windows-x64.msi` | 156,787,436 | `819e43c65b367b85ca456c7da04010ab29acc047d530c589cb404fceb9c04430` |

`SHA256SUMS` lists the three digests (`sha256sum -c SHA256SUMS`). `evidence/` holds the release
identity, the Linux build inventory, both agents' manifests, checks and smokes, each lane's evidence
documents and readbacks, the MSI lane result, the Windows build receipt and binary checks, the
install-check log and the drivers used. See `WINDOWS.md` for the MSI's install command and notes.

## Identity

- **Source:** `intgral-ai/intcad-client` `develop`
  `ff380df29064d454d11f83c052d12ffd19aba783`, tree `a6f16730571ac3179c71ed8ef1a50aa1aa249294`,
  `desktop/Cargo.lock` `sha256:070424355744486e9e0b0de34f245f0f97a1e024534ba64d404c6abddbf6e18e`
  (unchanged from R8; verified). Commit time 1797637261 (2026-12-18T23:41:01Z); UTC commit date
  2026-12-18. Engine `e8c576e144d40e69d2875eac7c4b4da5d28adede`. It adds #308 (keep the credential
  sweep scheduled when the store refuses a delete), #311 (open the goal as the Assistant left it,
  and offer the review first once the work is in), and #314 (try a failed credential store request
  again before closing the account) to R8's source.
- **Control plane (packaging code):** `origin/main` was `6a10279cf3f784fa8eea4767f00a81119f91694d`
  at run time; per the controller ruling of 2026-12-15, R9 keeps R5/R4's proven recipe at
  `288df2232939936a395aede9cedec58273bc52c8`, unmodified. It includes #239 (static C runtime in the
  Windows recipe).
- **Tool lock:** `package_tools.lock.json`
  `sha256:0bbe30a247055437e471ef0d06c273c2c28250f8c2a68a78f43605b21ed78ea4`.
- **Rehearsal release (R9's own).** R8's binding names a46e21ca and earlier rehearsals name earlier
  sources; `read_candidate` requires the exported tree to equal the binding's tree, so R9 has its own
  binding, used by both lanes:
  - Run `990000000091`, `workflowSha` 288df223, binding
    `sha256:799c691435b380ae898775c05fc3234d6f86c8e82817d4362e5562f775ed32cf`.
  - Artifact IDs: Linux payload `990000000092`, admission `990000000093`, approval `990000000095`.
  - The MSI cross-check uses **R9's real Linux payload facts**.
  - `qualificationSha256` `sha256:524521ac14e314358fee379d7abf5a8d70018e9a40d70cbb479231bca99d7fa0`
    and `contractSha256` `sha256:0a60a719c8ccf082f7a78d55596fcacea2fab25657d994bfe0bdb9d54d827944`
    come from `platform_eligibility_approvals.json`; that approval names `acfca171`, not develop, so
    the real admission would refuse this binding.
- **Desktop binaries, Linux:**
  - `intcad`: `sha256:175aec3177ab7639edaa50dfe2099ec6db469f37630ba16005e6d49d2b69396d`, 283,740,208 bytes.
  - `intcad-cli`: `sha256:d51faae4ff31805488a6ddfd7f8d2fc70ccfcc0ec2f0d31e271e3931e63137a2`, 176,552,208 bytes.
  - Both report version `0.1.4`. The client ID, both origins and the develop SHA are in `intcad`.
    The hashes were read from both the DEB and the tar.gz and equal the built payload binaries.
  - Payload archive: `sha256:b53f598d90f4f5f366e5aa9cd1b95187657fab0bc82f071b2ca226a3f34e7535`,
    147,727,463 bytes.
- **Desktop binaries, Windows:**
  - `intcad.exe`: `sha256:1fd68f0640404b3df1022ca58c8cc89f7dfcd40907a16ad13a37ad8c90be578a`, 248,732,160 bytes.
  - `intcad-cli.exe`: `sha256:e4fb6ba66a25e421201bd0455b9741096f283b4cb8cad216541200f4ea08742d`, 153,747,968 bytes.
  - Both report `0.1.4` and link the C runtime statically. Payload ZIP
    `sha256:493c1d0d562f0040fff55a1151fff701f32a0a8e2494306e67afb8eaffbc11cc`, 135,409,864 bytes.
- **Built-in agent:**
  - Linux `agent.json` `sha256:4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`
    (**identical to R8**); Windows `agent.json` `sha256:0b07b93803002f7d872c59edaf06699a325fe5d0ee8e99af73151d6b6a0f9653`
    (**identical to R8**).
  - Node 22.23.4. `@mastra/code-sdk` 1.19.1, `@mastra/core` 1.84.0, `@agentclientprotocol/sdk` 0.21.1.
  - Linux: 10,591 files (275,573,871 bytes). Windows: 10,596 files (236,764,403 bytes). 341 licensed
    packages. Skills: `modelling-skills` and `context-skills`. Left out: browser tools, DuckDB, voice,
    Postgres, the `@mastra/mcp` type-generation CLI, fastembed and `hono-openapi`.
  - Installed at `lib/intcad/mastra-agent` beside `bin/` on Linux (DEB `/usr`, tar.gz inside
    `intcad-0.1.4-linux-x86_64/`), and at `C:\Program Files\Intcad\mastra-agent` on Windows. The app
    looks for `<exe dir>/../lib/intcad/mastra-agent` on Linux and `<exe dir>\mastra-agent` on Windows.
  - Check and smoke: Linux check PASS (0 problems, 10,591 files), smoke PASS 28/28. Windows check
    PASS (0 problems, 10,596 files), Windows smoke **PASS 28/28** in the build VM and the VC runtime
    probe PASS (loaded `node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll` from the agent folder).

## How it was built

Each step used the control plane's own code (except where noted for the failed platform check and
for the host CPU limit setting).

1. **Export.** `package_inputs.export_candidate` exported the source from Git objects (1,854 files);
   `read_candidate` re-hashed it to the admitted tree.
2. **Desktop, Linux.** `desktop_build_run.py`'s own functions ran in a rootless podman `ubuntu:22.04`
   container (glibc 2.35), bootstrapped with `python3`, `sudo`, `curl` and `rustup`:
   - `install_native_dependencies` (live Jammy archive, `APT_PACKAGES`), `install_toolchain`
     (Rust 1.99.1 minimal), **`verify_platform` FAILED at its first GitHub API metadata call**
     (`GitHub API returned HTTP 404`; reported by the driver's own `except`, which records
     `platform_verification: "FAIL: GitHub API returned HTTP 404"` in `payload-build.json`), then
     `build_and_test`: dependency fetch through the HTTPS proxy, `cargo metadata`, the release build
     as `DESKTOP_RELEASE_ARGV` in the bwrap and seccomp sandbox as `nobody`, binary evidence, the CLI
     save/reopen self-test and `staged_measurements`.
   - Release variables merged into the sandbox Cargo environment, as design §4 / T3 will:
     `SOLIDCRAFT_RELEASE=1`, `SOLIDCRAFT_VERSION=0.1.4`,
     `SOLIDCRAFT_GIT_REVISION_OVERRIDE=ff380df2…`, `SOLIDCRAFT_WITH_MASTRA=0`,
     `SOURCE_DATE_EPOCH=1797637261`, and the three production account values.
   - **Host CPU rule (same as R7/R8):** `podman run` received `-e CARGO_BUILD_JOBS=14`, and because the
     bwrap sandbox runs with `--clearenv` and only `run.CARGO_ENV`, the R9 driver copy merged
     `CARGO_BUILD_JOBS=14` into the sandbox Cargo environment. The log records both
     `R9 container CARGO_BUILD_JOBS=14` and `R9 sandbox cargo jobs env: CARGO_BUILD_JOBS=14`, and
     `payload-build.json` records `cargo_build_jobs: 14` / `cargo_build_jobs_probe`. A host-wide
     process monitor sampled `rustc` every 2 s during the build and saw a maximum of 14 concurrent
     `rustc` processes (`logs/desktop-rustc-monitor.log`).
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
7. **Desktop, Windows.** As R8: `desktop_build_native.py`'s own functions in `main()`'s order in
   Windows 11 24H2 VM `r9-build` (8 cores, 12 GiB, a second 80 GiB disk with a fixed 32 GiB
   pagefile). `verify_raw_tree` before and after, `child_environment` (the recipe's `+crt-static`
   comes from `NATIVE_RUSTFLAGS`), `runner_facts`, pinned Rust 1.99.1, `build_release`,
   `smoke_binaries` (version, static CRT, icon), `receipt`, `stage_packaging_binaries`,
   `verify_packaging_zip`. Release variables as on Linux, with `SOURCE_DATE_EPOCH=1797637261`.
8. **Agent, Windows.** `package_tools.build_agent("x86_64-pc-windows-msvc", …)` on this host with the
   real lock: check PASS (0 problems, 10,596 files). Its cross-build smoke is `NOT_RUN`; the R9
   build VM then ran `package_tools.windows_smoke` on the same agent tree: smoke PASS 28/28 and VC
   runtime probe PASS (loaded `VCRUNTIME140.dll` from the agent folder, not System32).
9. **MSI.** `package_assemble.assemble("msi", …)` on this host (18.0 s, 10,605 files, 45 kit files,
   `local_reference=False`), then the lane's own `select_approval`, `stage` (WiX 5.0.2 from the lock;
   build 112.5 s, decompile 19.3 s, 5,359,971 bytes) and `check_zip_members` readback on an
   upload-artifact-shaped ZIP. The readback used R2's corrected non-ZIP64 step. The lane archives
   were placed under `lane\work\` as the lane reads them, so the lane passed on its first start
   (rc=0).
10. **Hand-off.** The three packages, `SHA256SUMS` and `evidence/` (81 files).

## Differences from the protected recipe and from R8

1. **Host:**
   - The Linux build ran in a local rootless podman container (`--privileged`, so bwrap can create
     namespaces), not a GitHub-hosted runner; `runner_facts()` was not run. **Host CPU rule (same as
     R7/R8):** at most 14 parallel compile jobs on the 16-thread host. `podman run` passed
     `-e CARGO_BUILD_JOBS=14`; the R9 driver merged it into the sandbox Cargo environment (the
     sandbox clears the environment), printed the value in the container and in a sandbox probe,
     and recorded it in `payload-build.json`; the process monitor's peak was 14 `rustc` processes.
     The Linux and Windows desktop compiles did not overlap (Linux desktop finished at 23:56 UTC;
     Windows desktop started at 23:57 UTC).
   - The Windows build ran in Windows 11 24H2 Enterprise Evaluation VM `r9-build` (8 cores, 12 GiB,
     a second 80 GiB disk with a fixed 32 GiB pagefile), not `windows-2025`.
   - Agents were built on this CachyOS host; tools ran with `image=REFERENCE_HOST`, so the evidence
     `hostImage` fields are null.
   - VS Build Tools installed as 2026 **18.13.2** (18.13.12514.329), the same as R8/R7/R6 (not R5's
     18.13.1). MSVC 14.52.37025 and SDK 10.0.26100 are unchanged, and the receipt checks passed.
   - The host was less busy than during R8, so most timings returned close to R7's (Linux desktop
     516 s vs 773 s; Windows desktop 1021 s vs 1306 s; VS install 358 s vs 695 s; Linux packaging
     143 s vs 182 s). No step failed.
2. **Source:** develop was exported, not checked out at the policy pin (`acfca171`);
   `verify_checkout`/`require_source` were not run (they pin `acfca171`). The inventories and receipts
   name develop.
3. **Control:** `origin/main` was `6a10279c` at run time; per the controller ruling R9 keeps
   R5/R4's recipe commit `288df2232939936a395aede9cedec58273bc52c8` unchanged. `workflowSha` is that
   real control commit.
4. **Platform qualification check FAIL (same as R6/R7/R8).** `verify_platform`'s authenticated-free
   GitHub API request for artifact `16444314125` returned HTTP 404; the API lists zero artifacts for
   run `48622176063` (the artifact expired between R5's Dec 16 run and R6's Dec 18 run). No control
   code, product source or driver logic was patched to bypass it and no workflow dispatch was made;
   the driver's existing `except` recorded `platform_verification: "FAIL: GitHub API returned HTTP
   404"` in `evidence/build-linux/payload-build.json` and the build continued. All other checks
   (including the payload verifier, lanes and install check) passed.
5. **Release variables:** added by the drivers, as T3 will do. The control code sets none today.
6. **Rehearsal values:** R9's run/binding/artifact IDs above; the admission is hand-written in
   `admission_record`'s shape and marked `rehearsal`; the upload receipt and artifact metadata were
   synthesized. The Linux runner label and environment are set to `ubuntu:22.04`/`github-hosted`
   because `linux_build_payload` requires them; `image_os` and `image_version` say `REHEARSAL`.
7. **Linux scope:** only the tar.gz and DEB were produced. RPM, AppImage, Arch and Flatpak were
   **not produced** (the acceptance installs the DEB); no fan-out lane, no Flatpak runtime check and
   no bwrap tar smoke ran.
8. **Windows scope (same as R8):** the Windows agent smoke **PASSED** (28/28) in the `r9-build` VM
   via `package_tools.windows_smoke`; the VM has the VC++ redistributable in System32, so the probe
   proved the agent's own `VCRUNTIME140.dll` loaded from its folder. The MSI assembly is therefore
   **not** a local reference assembly (`localReference: false`). R3's clean-VM installer scenarios
   were **not repeated**: `solidcraft.wxs`, the runtime-terms code and the updater code are
   unchanged between 8d701baa and ff380df2. See `WINDOWS.md`.
9. **Windows build:** one attempt with 8 cores, 12 GiB and the fixed 32 GiB pagefile (cargo 931.5 s,
   all phases summed 992.5 s, 1021 s wall).
10. **Lane plumbing not run:** owner pin authorization, artifact download/upload, the uploaded-bytes
    readback by ID, and the bwrap tar smoke runner.
11. **Not done:** signing, `.zsync`, the checksum list and publication.
12. **Hand-off note:** `logs/vs-install.log` was fetched from the build VM before it was cleaned; the
    hand-off ran once (rc=0) and `sha256sum -c` passed.

## What was checked

All checks PASS unless marked otherwise.

- **Desktop, Linux:** Platform qualification **FAIL** (`GitHub API returned HTTP 404`, expired
  artifact `16444314125` of run `48622176063`; `logs/desktop-build.log` in scratch, copied as
  `evidence/build-linux/desktop-build.log`; status in `evidence/build-linux/payload-build.json`);
  binary version, ELF interpreter and `ldd -r`; CLI save/reopen (6000 mm³), update (6000 + 24) and
  exact backup; payload verifier — all PASS. The CPU job limit was confirmed in the same log
  (`R9 container CARGO_BUILD_JOBS=14`, `R9 sandbox cargo jobs env: CARGO_BUILD_JOBS=14`), in
  `payload-build.json` (`cargo_build_jobs: 14`), and by the monitor's peak of 14 `rustc` processes.
- **Desktop, Windows:** source tree unchanged before/after; versions `0.1.4`, the embedded icon and the
  static C runtime for both programs; `windows_crt_imports.vc_runtime_imports` found no `vcruntime*`,
  `ucrtbase*` or `api-ms-win-crt-*` import and no delay-loaded DLL; exactly one build-info record with
  `commit=ff380df2…` and `date=2026-12-18` and the recomputed account digest
  `sha256:8d9ada33…f9ef69`; `intcad-cli.exe` has none; no LNK4098 in the build log, with a positive
  control.
- **Agent, Linux:** check (0 problems, 10,591 files) and smoke (28/28). **Agent, Windows:** check
  (0 problems, 10,596 files); smoke PASS 28/28 in the build VM and VC runtime probe PASS loading
  `VCRUNTIME140.dll` from the agent folder. Both `agent.json` hashes equal R8's.
- **Lanes:** each lane's own readback: tar handoff readback, DEB control and data, MSI
  `produce_msi` tables/media/cabinets/decompile/identity, and `check_zip_members` on the
  upload-artifact-shaped ZIP. The MSI's SHA-256 and size match the lane's output after copying it
  out of the VM.
- **Install check** in a fresh `ubuntu:22.04` container:
  - `apt-get install ./…deb` with dependencies resolved (12,716 files installed by dpkg).
  - `intcad 0.1.4`, `intcad-cli 0.1.4`.
  - `/usr/lib/intcad/mastra-agent/{agent.json,node,agent/main.mjs,…}` present, agent check PASS
    (10,591 files), smoke 28/28 on a copy, CLI save/reopen 6000 mm³.
  - The same checks on the tar.gz after extraction (10,614 files in the extracted tree).
- **NOT_RUN:** GUI start on Linux or Windows; installing the tar.gz as a system package; the MSI
  install and uninstall scenarios (R3's clean-VM reference; the Windows agent smoke ran in the build
  VM which has the VC++ redistributable); a second byte-comparison build; the full platform
  qualification test itself (its GitHub artifact check could not run because the artifact expired).

## Time and resources

| Step | Time |
|---|---|
| Worktree creation + fetch + constants | ~1 s + edit |
| Windows VM create/up, resize and disk/pagefile init | 27 s up + 13 s up after resize |
| VM tool provisioning (git, pwsh, Python, .NET, rustup) | 108 s |
| VS Build Tools 2026 18.13.2 install | 358 s |
| Source export/binding + candidate bundle and control zip | <1 s + ~1 s (prepare-candidate 25 s) |
| Linux desktop build (all phases, incl. platform-verification FAIL 0.2 s) | 516 s (cargo build 369.8 s) |
| Linux payload | 15 s |
| Linux agent build | 75 s |
| Linux packaging (stage + tar + DEB + predict) | 143 s |
| Linux install check | 114 s |
| Windows desktop build (all phases) | 1021 s wall (cargo 931.5 s) |
| Windows agent build | 18 s |
| Windows agent smoke in the build VM | 272 s |
| MSI assembly | 18 s |
| MSI lane (prepare + WiX stage + readback) | 297 s (WiX build 112.5 s, decompile 19.3 s) |
| Hand-off | 1 s |
| Build VM clean | 10 s (rc=0) after guest shutdown was requested from inside |

Scratch `~/.cache/opencode-r9/` used 6.8 GB. The build VM's disk was removed with
`intcad-e2e --platform windows --source client-204-r9-src --task r9-build clean` after the MSI was
copied out and checked. The two R9 worktrees are left clean at their commits. No other VM was
touched: the two engineering acceptance VMs of this task (`…-p4-lnx-eng`, `…-p4-win-eng`) remained
running, the two blind VMs (`…-b4lnx-blind`, `…-b4win-blind`) remained paused, all other VMs were
left as found, and `~/.cache/opencode-r1..r8` and the earlier worktrees were not modified.
