# Brief R2: local Windows MSI rehearsal package for Work Items acceptance (implementation)

English in code, comments, commits. Commit locally only: no push, PR, merge, workflow dispatch, or delegation.
Read the worktree's root `AGENTS.md` and `/home/hyjing/Code/intgral/.opencode/AGENTS.md` (local build rules and
the IntCAD desktop E2E rules: stable task name of at most 20 characters, global options before the subcommand,
never touch another task's VM, no host desktop input or capture) first. Never run a GitHub workflow.

## Purpose
Same as R1 (`/home/hyjing/Code/intgral/.dev/release-builtin-agent/brief-R1-rehearsal-linux.md`; its result and
README are in `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/9d647860361da0f3bded69f4e073897f864d9446/`):
the owner approved locally built rehearsal packages for the Work Items acceptance, provided they follow the
release recipe. R2 produces the Windows x64 MSI with the built-in agent, from the same source commit
(`develop` `9d647860361da0f3bded69f4e073897f864d9446`), and proves on a clean Windows that the bundled Visual C++
runtime is what the agent loads.

## Workspace
Control plane: create a new worktree `/home/hyjing/Code/intgral/.worktrees/client-204-rehearsal-win` from
`origin/main` (now `a9dd966e`, which has `package_tools.py`, `package_assemble_native.py`, the MSI lane, the
VC++ lock entry and `windows_smoke`/`check_vc_runtime_loaded`), following the worktree rules in
`.opencode/AGENTS.md` (`git -C /home/hyjing/Code/intgral/intcad-client worktree add -b release/rehearsal-win …`).
Scratch: `~/.cache/opencode-r2/` (not under `/tmp`). Windows VMs: `/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e
--platform windows` (read `/home/hyjing/Code/intgral/.dev/e2e/README.md`); use your own task names (for example
`r2-build` and `r2-clean`), `--source` pointing at your worktree. Reuse R1's exported source and agent build tools
where they apply (`~/.cache/opencode-r1/`, read-only).

## What to do
1. **Windows desktop binaries.** Build `intcad.exe` and `intcad-cli.exe` in a Windows VM the way the protected
   native build does (`.github/scripts/desktop_build_native.py`, `desktop_build_policy.py`, the `windows` job in
   `.github/workflows/desktop-build.yml`), with the source's pinned Rust toolchain and the release variables of
   the design (`/home/hyjing/Code/intgral/.dev/release-builtin-agent/design-release-run.md` §4):
   `SOLIDCRAFT_RELEASE=1`, `SOLIDCRAFT_VERSION=0.1.4`, `SOLIDCRAFT_GIT_REVISION_OVERRIDE=<full develop SHA>`,
   `INTCAD_WORKOS_PUBLIC_CLIENT_ID=client_01M8205FBR6WS6BV934T7V0SSD`,
   `INTCAD_AUTHKIT_VERIFICATION_ORIGIN=https://cuddly-globe-52.authkit.app`,
   `INTCAD_PRODUCT_HTTPS_ORIGIN=https://api-production-02512b4a.up.railway.app`. Record every difference from
   the protected recipe. Confirm the account values and the revision are embedded.
2. **Agent.** `build_agent("x86_64-pc-windows-msvc", …)` on this Linux host with the real lock: the DLL comes from
   the lock's Microsoft package entry and is placed beside both native modules; check must PASS.
3. **Clean-machine smoke.** In a fresh Windows VM that has no Visual C++ redistributable installed (prove it: no
   `VCRUNTIME140.dll` in `System32`, no VC++ entry in the installed-programs registry), run `windows_smoke` on the
   exact agent tree (smoke 28/28) and `check_vc_runtime_loaded` (the DLL loaded must be the one in the agent
   folder). R1-era evidence for comparison: `/home/hyjing/Code/intgral/.dev/release-builtin-agent/win-agent-smoke.log`
   (0/28 without the runtime) and `win-agent-smoke-vc.log`.
4. **MSI.** `assemble("msi", …)` on Linux, then run the MSI lane's own steps (`extract_materials`, `produce_msi`,
   the readback) in a Windows VM with the lock's pinned WiX 5.0.2 (not the E2E tool's own WiX). Report the WiX
   build time against the lane's 300 s limit and the decompiled metadata size against its 16 MiB cap. If a lane
   limit is too small, do not change the lane: record the measured value and rerun with the limit raised only in
   your driver, as R1 did for Flatpak.
5. **Install check.** In the clean VM: install the MSI silently with `INTCAD_RUNTIME_TERMS=1`, confirm the
   installed file hashes equal the staged inventory, `intcad.exe --version` and `intcad-cli.exe --version`
   report 0.1.4, `vc-runtime-accepted.json` is present with the right receipt, the agent check and smoke pass
   from the installed location, and the loaded `VCRUNTIME140.dll` is the installed agent's copy. Also run an
   interactive install once with a screenshot of the licence page taken inside the VM (no host capture) to show
   the regenerated runtime terms render; keep the screenshot local. Then uninstall and confirm it removes cleanly.
6. **Hand-off.** Add the MSI, its SHA-256 and a `WINDOWS.md` (same contents as R1's README: build recipe,
   differences, checks) to the R1 hand-off folder, and append the MSI to its `SHA256SUMS`.

## Report
Under ~400 words: MSI name, bytes, SHA-256; the recipe and differences; every check with PASS/FAIL/NOT_RUN; WiX
time and decompile size; time per step; disk used; VMs created and whether they are stopped or removed (stop
them when done; keep disks only if needed for the Work Items acceptance and say so).
