# R1 rehearsal packages: Intcad 0.1.4, Linux x86-64, built-in agent included

These six packages are **local rehearsal packages**. They are built with the release recipe for the
Work Items real-window acceptance. They are **not signed, not published and not a release**: the run-bound
values below are rehearsal values, and the release admission refuses them.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `intcad-0.1.4-linux-x86_64.tar.gz` | 232,578,817 | `f15c82b0bd597f096e37c31287fd26c4507a53b4d2ecc7cc64ae924d1aed8d5c` |
| `intcad-0.1.4-linux-x86_64.deb` | 236,135,850 | `65fd9d8eb5b84ff9a1e4f72b761ab744ec14aaec72f121995ca11246a25a0e5e` |
| `intcad-0.1.4-linux-x86_64.rpm` | 236,038,761 | `bc11f3da7b600bb4b7fddddadceb2e46b2b9d3ba9b4be6485ad03bd1a543cbc3` |
| `intcad-0.1.4-linux-x86_64.AppImage` | 210,557,432 | `0ff146453981ecb5a8f143e7822fe41881effd4457a0ed291c04dc3e83f13044` |
| `intcad-0.1.4-linux-x86_64.pkg.tar.zst` | 212,233,963 | `a603fc3530573ee85a886ca686efbcbc2f6b9e6a5c7af2d70b8187faa1dbc12b` |
| `intcad-0.1.4-linux-x86_64.flatpak` | 152,645,528 | `ac2b69e16f4d7d0cb125a4261673fee8212066f03e069bc940093bfd1cde3f21` |

`SHA256SUMS` lists the same digests (`sha256sum -c SHA256SUMS`). `evidence/` holds each lane's
`approval.json`, its evidence documents and inventory, the binding, the payload facts, the build inventory,
the agent manifest and `packages.json`, which has timings and readback results.

## Identity

- **Source:** `intgral-ai/intcad-client` `develop`
  `9d647860361da0f3bded69f4e073897f864d9446`, tree `90cd34ef5580fa82135939c48d975b4d2f6002ab`,
  `desktop/Cargo.lock` `sha256:070424355744486e9e0b0de34f245f0f97a1e024534ba64d404c6abddbf6e18e`.
  Engine `e8c576e144d40e69d2875eac7c4b4da5d28adede`.
- **Control plane (packaging code):** `origin/main` `ffd7ab84ffee6b5cef9a7d9833644e52f38217b9`, unmodified.
- **Tool lock:** `package_tools.lock.json` `sha256:a1bf506a1b8012ea69363abb64cfe1a08335478ffbe406ec217874a990459822`.
- **Desktop binaries:**
  - `intcad`: `sha256:ea2ec8946ef8935d66b6c1f4c84fe77b2fd7d7c9ea50d8645a905e6085a6536f`, 283,326,704 bytes.
  - `intcad-cli`: `sha256:32a045ab4e3db4d9fa33dbdd38b42f738e452d70355e97bd4ace7a96d0a9cbbe`, 176,577,448 bytes.
  - Both report version `0.1.4`.
- **Built-in agent:** `agent.json` `sha256:4d5de9e0c59ce9c51b22239d60469b75d4008c9685e3370dfb5bb8f9567401b9`.
  - Node 22.23.4.
  - `@mastra/code-sdk` 1.19.1, `@mastra/core` 1.84.0, `@agentclientprotocol/sdk` 0.21.1.
  - 10,591 files (275,572,611 bytes), 341 licensed packages.
  - Skills: `modelling-skills` (`solidcraft-checking`, `solidcraft-editing`, `solidcraft-mechanisms`,
    `solidcraft-modeling`) and `context-skills` (`intcad-context`).
  - Left out: browser tools, DuckDB, voice, Postgres, the `@mastra/mcp` type-generation CLI, fastembed and
    `hono-openapi`.
- **Where the agent is installed:**
  - Location: `lib/intcad/mastra-agent` beside `bin/`. DEB, RPM and Arch install it under `/usr`, and the
    Flatpak under `/app`.
  - The tar.gz keeps it under `intcad-0.1.4-linux-x86_64/`, and the AppImage under `$APPDIR/usr`.
  - The app looks for `<exe dir>/../lib/intcad/mastra-agent`. See
    `desktop/crates/ui-egui/src/agent_chat/packaged_runtime.rs:201-218` (`roots_named`), called from
    `agents.rs:355-360` (`packaged_builtin`).

## How it was built

Each step used the control plane's own code.

1. **Export.** `package_inputs.export_candidate` exported the source from Git objects, and
   `read_candidate` re-hashed it to the admitted tree.
2. **Desktop.** `desktop_build_run.py`'s own functions ran in a rootless podman `ubuntu:22.04` container
   (glibc 2.35):
   - `install_native_dependencies`: the live Jammy archive and the `APT_PACKAGES` list.
   - `install_toolchain`: Rust 1.99.1 minimal.
   - `verify_platform`: PASS, Platform run 48622176063/1.
   - `build_and_test`: the HTTPS proxy dependency fetch, `cargo metadata`, then the release build as
     `DESKTOP_RELEASE_ARGV` in the bwrap and seccomp sandbox as `nobody`.
   - After the build, `binary_evidence`, the three CLI save/reopen/update/backup tests and
     `staged_measurements`.
   - Release variables in the sandbox Cargo environment:
     - `SOLIDCRAFT_RELEASE=1`, `SOLIDCRAFT_VERSION=0.1.4`, `SOLIDCRAFT_GIT_REVISION_OVERRIDE=9d6478…`.
     - The three production account values.
     - `SOLIDCRAFT_WITH_MASTRA=0` and `SOURCE_DATE_EPOCH=1797302615` (design §4).
   - The client ID, both origins and the develop SHA were confirmed in the binaries.
   - The build was cold, with a new target directory and no sccache.
3. **Payload.** The three members were zipped as the upload artifact is.
   `linux_build_payload.verify_linux_build_payload` accepted them, giving `evidence/facts.json`.
4. **Agent.** `package_tools.build_agent("x86_64-unknown-linux-gnu", …)` ran with the real lock on this
   host. The check passed with 0 problems, and the smoke passed 28/28.
5. **Packages.** These ran in a `ubuntu:22.04` container whose apt sources are
   `snapshot.ubuntu.com/ubuntu/20261201T000000Z`. Its `tar`, `gzip`, `zstd` and `flatpak` equal the lock's
   digests.
   - `package_assemble.stage` ran once, then `assemble` for tar, DEB, RPM and AppImage, with
     `local_reference=False`.
   - Each lane's input was taken in with `_validate_approval`, `_check_auxiliary` and
     `_extract_auxiliary`.
   - Then each lane's producer ran:
     - tar: `produce_from_verified_payload` plus `_readback`.
     - DEB and RPM: `linux_deb_producer.produce`.
     - AppImage: `linux_appimage_producer.produce`.
   - `predict_tarball` was byte-identical to the tar lane's tarball.
   - `check_flatpak_runtime` ran, then `assemble` for Arch and Flatpak.
   - The fan-out lanes took the tarball in as `prepare_format` and `stage_for_format` do, then
     `produce_arch` and `produce_flatpak`.
   - Each producer reads its package back with the pinned tools before it publishes.

## Differences from the protected recipe

1. **Host:**
   - A local rootless podman container (`--privileged`, so bwrap can create namespaces), not a
     GitHub-hosted runner. `runner_facts()` was not run.
   - The container was bootstrapped with `python3`, `sudo`, `curl` and `rustup`, which the runner already
     has.
   - The agent was built on this CachyOS host.
   - Tools ran with `image=REFERENCE_HOST`, so the evidence `hostImage` fields are null.
2. **Source:**
   - `develop` was exported from Git objects, not checked out at the policy pin (`acfca171`).
   - `verify_checkout` and `require_source` were not run, because they pin `acfca171`.
   - The build inventory names develop.
3. **Release variables:**
   - They were added to the sandbox `CARGO_ENV` by the driver, as T3 will do. Today the control code sets
     none.
   - The source has no T2 build-info record, so `SOURCE_DATE_EPOCH` has no reader here. Help › About shows
     the build day and commit `unknown`, as the protected build would.
4. **Rehearsal values:**
   - Run ID `990000000001` and artifact ID `990000000002`.
   - Run creation time `2026-12-15T03:02:10Z`, which is the AppStream release date.
   - Binding `sha256:567a784888812ef06581c9d319816d617bf2af5d701a71bc05ed1be6fe893589`.
   - `workflowSha` is the real control commit.
   - The admission was hand-written in `admission_record`'s shape and is marked `rehearsal`.
   - `qualificationSha256` and `contractSha256` come from `platform_eligibility_approvals.json`. That
     approval names `acfca171`, not develop, so the real admission would refuse this binding.
   - The upload receipt and the artifact metadata were synthesized.
   - The build inventory's runner label and environment are set to `ubuntu-22.04` and `github-hosted`
     because `linux_build_payload` requires them. Its `image_os` and `image_version` say `REHEARSAL`.
5. **Lane plumbing not run:**
   - Owner pin authorization, artifact download and upload, and the uploaded-bytes readback by ID.
   - The bwrap tar smoke runner. The install check below covers the version checks and CLI save/reopen
     instead.
6. **Flatpak timeout:**
   - `produce_flatpak` runs each command with `timeout=180`. On this tree, `flatpak build-bundle` took
     **205.8 s** (host load 13–17 on 16 cores), so the lane failed.
   - The rerun raised the limit to 3600 s by patching `subprocess.run` in the driver only.
   - **A real release run will probably hit the same limit.**
7. **Not done:** signing, `.zsync`, the checksum list, and publication.

## What was checked

All checks PASS unless marked otherwise.

- **Desktop:**
  - Platform qualification.
  - Binary version, ELF interpreter and `ldd -r`.
  - CLI save/reopen (6000 mm³), update (6000 + 24) and exact backup.
  - Payload verifier.
- **Agent:** check (0 problems, 10,591 files) and smoke (28/28).
- **Lanes:** each lane's own readback.
  - tar: handoff readback.
  - DEB: control and data.
  - RPM: header and data.
  - AppImage: unsquashfs and AppDir.
  - Arch: zstd decode and members.
  - Flatpak: import, checkout, tree and metadata.
- **Flatpak runtime:** the staged tree and the produced bundle in GNOME 51 runtime commit `18d6cb3c…`.
  Node v22.23.4 ran and 3/3 native add-ons loaded. The agent smoke in the runtime was NOT_RUN.
- **Install check** in a fresh `ubuntu:22.04` container:
  - `apt-get install ./…deb` with its dependencies resolved.
  - `intcad 0.1.4` and `intcad-cli 0.1.4`.
  - `/usr/lib/intcad/mastra-agent/{agent.json,node,agent/main.mjs,…}` present.
  - `agent-package.mjs check --read-only` on the installed tree.
  - Agent smoke 28/28 on a copy.
  - CLI save/reopen.
  - The same checks on the tar.gz after extraction.
- **NOT_RUN:**
  - GUI start.
  - Installing the RPM, AppImage, Arch or Flatpak package.
  - A second build to compare bytes (only the tarball was built twice, and the two were identical).
