# Brief W: design the single release run (build → package → publish)

Read-only design task. Write exactly one file: the design at
`/home/hyjing/Code/intgral/.dev/release-builtin-agent/design-release-run.md`. Edit nothing else; no push, PR,
workflow dispatch or delegation. English. Read the worktree's root `AGENTS.md` and follow its documentation
rules for the design's writing.

## Sources
- Release control plane: `/home/hyjing/Code/intgral/.worktrees/client-204-release-control` (branch
  `release/package-assemble-fanout`, on top of `origin/main` `0696f61e`). Key files:
  `.github/workflows/desktop-release.yml`, `.github/workflows/desktop-build.yml` (jobs `release_admission`,
  the Linux build, `windows`, `macos`, `linux_tar_input`, `linux_tar` smoke, `linux_deb`, `linux_rpm`,
  `linux_appimage`, `linux_arch`, `linux_flatpak`, `windows_msi`, `macos_dmg`, `release_readiness`),
  `.github/scripts/desktop_build_policy.py`, `desktop_build_run.py`, `desktop_build_native.py`,
  `.github/release-drafts/*.py` (notably `package_inputs.py`, `package_tools.py`, `package_tools.lock.json`,
  `package_assemble.py`, `package_assemble_fanout.py`, `linux_tarball_workflow.py`, `linux_tar_formats.py`,
  `native_package_workflow.py`, `native_package_readback.py`, `active_release_aggregate.py`,
  `linux_tarball_policy.json`, `platform_eligibility_approvals.json`), `.github/workflows/verify-release-secrets.yml`.
- Earlier design (now partly superseded): `/home/hyjing/Code/intgral/.dev/release-builtin-agent/design-package-inputs.md`.
- MSI/DMG brief with owner decisions: `/home/hyjing/Code/intgral/.dev/release-builtin-agent/brief-B4b-msi-dmg.md`.
- Client source `develop`: `/home/hyjing/Code/intgral/.worktrees/client-204-develop-ref` (detached at `ee4c57f9`; read-only).
- Legacy v0.1.3 publication: `git -C /home/hyjing/Code/intgral/intcad show v0.1.3:.github/workflows/publish-release.yml`,
  `v0.1.3:scripts/ci/release_handoff.py`, `v0.1.3:packaging/aliases.sh`, `v0.1.3:packaging/checksums.sh`,
  `v0.1.3:.github/workflows/release.yml` (environment variables set for release builds).

## Owner decisions (2026-12-14/15) the design must implement
1. **No approval pause.** The `intcad-linux-tarball-approval` environment and the nine owner-written
   `*_ENVIRONMENT_PIN` secrets are removed. GitHub Team on a private repository cannot require reviewers anyway.
   Package inputs (approval documents, kits, auxiliary archives) are produced by jobs in the same run and handed
   to the lanes by artifact ID and digest. The owner's control points are merging to protected `main` and
   dispatching the release run (actor 61653609, attempt 1).
2. **No pre-publication product acceptance.** `INTCAD_RELEASE_ACCEPTANCE_PIN`, the `intcad-product-acceptance`
   download and `check_product_records` are removed from the gate. Byte-exact producer readbacks stay mandatory.
   Hands-on testing happens after publication; problems are fixed by repackaging the affected format.
3. **Publish directly at the end of the run.** Port the v0.1.3 publisher into this repository's run: stage the
   eight packages, write the unversioned aliases the updater needs (`intcad-linux-x86_64.AppImage`, `.deb`,
   `.rpm`, `.flatpak`, `intcad-windows-x64.msi`), the AppImage `.zsync` generated from the final AppImage bytes
   (the AppImage embeds `gh-releases-zsync|intgral-ai|intcad-releases|latest|intcad-*-linux-x86_64.AppImage.zsync`),
   `SHA256SUMS.txt` and an identical `SHA256SUMS`, sign with minisign (non-legacy, trusted comment exactly
   `Intcad v<version>`) using the `release-signing` environment, verify with the embedded key
   `desktop/crates/ui-egui/src/update/trusted-release-key.pub`, create the release in `intgral-ai/intcad-releases`
   as a draft with `target_commitish=main` via the publisher App token (contents write, that repository only),
   upload, read back every asset by bytes and re-verify the signature, then publish it as the latest stable
   release in the same job. Release notes come from a reviewed file in the admitted source tree (decide the path,
   following v0.1.3's `docs/release-notes-<v>.md`). Use `client-id` instead of the deprecated `app-id` input if
   the pinned action supports it.
4. **Release builds must be release builds.** The build environments do not set `SOLIDCRAFT_VERSION`, so the
   binaries would count as development builds (`update.rs:133-139` uses `option_env!`) and never check for updates.
   Find every compile-time variable the v0.1.3 release workflow set for release builds (`SOLIDCRAFT_VERSION`,
   `SOLIDCRAFT_BUILD_DATE`, and any other `option_env!`/`env!` the develop source reads — search the source) and
   specify how the new build jobs set them deterministically from the admitted binding.
5. **Agent build jobs.** `build_agent` runs on POSIX and smokes only its own target. Layout per the B4b brief:
   Linux build + smoke on `ubuntu-22.04`; Windows agent cross-built on Linux with `VCRUNTIME140.dll` exported by a
   `windows-2025` job from the Visual Studio installation (digest, size, version and Authenticode equal to
   `desktop/packaging/windows/vc-runtime-files.json`), then a `windows-2025` smoke of the exact tree that also
   proves the DLL was loaded from the agent folder; macOS built and smoked natively on `macos-15`. Real-tool
   tests in the packaging jobs must fail, not skip, when the pinned tools are missing.
6. **Platforms.** Only the eight formats are published. Do not alias the ARM64 DMG under the universal name.
7. **Cost rule.** Three-platform builds need the owner's approval for each trigger, at most one per candidate
   commit. The design must include a cheaper single-platform rehearsal path for the MSI and DMG lanes (and the
   Linux packaging jobs) that runs on real hosted runners without building the desktop app again (for example
   reusing the artifacts of an earlier successful run, or fixture inputs), and say what it proves.
8. The release-drafts and scripts test suites currently run in no workflow. Specify where they run.

## What the design must contain
- The job graph (name, runner, needs, permissions, environment, inputs/outputs by artifact ID and digest) from
  dispatch to published release, and which existing jobs/files/functions are removed, kept or changed.
- For every removed protection (approval environment, owner-written pins, acceptance), what replaces it or why
  nothing does; for every remaining trust boundary (tokens, secrets, App token, signing key), which job holds it
  and what it can reach. Tokens and signing keys must never coexist with candidate code execution.
- Failure handling: what happens if publication fails halfway (draft left behind, partial upload), how a rerun
  is prevented from publishing twice, and how one format is repackaged later (the owner's "repackage that one").
- Ordered implementation tasks with files and tests, sized for one implementer each, and the open questions for
  the owner (with a recommendation each).
- Keep it under ~2,500 words. Mark inferences as inferred with file:line.
