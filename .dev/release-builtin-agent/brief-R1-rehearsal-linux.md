# Brief R1: local Linux rehearsal packages for Work Items acceptance (implementation)

English in code, comments, commits. Commit locally only: no push, PR, merge, workflow dispatch, or delegation.
Read the worktree's root `AGENTS.md` and `/home/hyjing/Code/intgral/.opencode/AGENTS.md` (local build rules,
E2E rules) first. Edit only the worktree below. Never run a GitHub workflow.

## Purpose
The owner approved (2026-12-15) using locally built rehearsal packages for the Work Items real-window
acceptance (`/home/hyjing/Code/intgral/.dev/work-items-agent-first/handoff-release-package-builtin-agent.md`
§1, §2, §7; plan `2026-12-12-agent-first-plan-4-acceptance.md` in the same folder). The packages must be the
release recipe, not a special internal build: same source commit, same packaging code (`origin/main`), pinned
tools from the lock, the built-in agent built and checked by `build_agent`, and the desktop binaries built as
release builds with the production account configuration. They are not signed or published.

## Workspace
`/home/hyjing/Code/intgral/.worktrees/client-204-rehearsal-linux`, branch `release/rehearsal-linux`, at
`origin/main` `ffd7ab84` (control plane with `package_inputs.py`, `package_tools.py`, `package_assemble.py`,
`package_assemble_fanout.py`). Source to package: Client `develop` `9d647860` (fetch it; export it with
`package_inputs.export_candidate`-equivalent Git-object export into scratch; do not use a dirty checkout).
Scratch: `~/.cache/opencode-r1/` (the agent smoke refuses `/tmp`). Containers: docker/podman, local image
`ubuntu:22.04` (no Python preinstalled).

## What to do
1. **Desktop binaries.** Build `intcad` and `intcad-cli` for `x86_64-unknown-linux-gnu` the way the protected
   build does it, as closely as can be reproduced locally: read `.github/scripts/desktop_build_run.py`,
   `desktop_build_policy.py` (`DESKTOP_RELEASE_ARGV`, `INTERPRETER`, toolchain, features) and the `build` job in
   `.github/workflows/desktop-build.yml`, and run that recipe in a Jammy container (glibc 2.35 baseline) with
   the pinned Rust toolchain from the source's `rust-toolchain.toml`. Set the release variables from the design
   (`/home/hyjing/Code/intgral/.dev/release-builtin-agent/design-release-run.md` §4): `SOLIDCRAFT_RELEASE=1`,
   `SOLIDCRAFT_VERSION=0.1.4`, `SOLIDCRAFT_GIT_REVISION_OVERRIDE=<full develop SHA>`, and the three production
   account values `INTCAD_WORKOS_PUBLIC_CLIENT_ID=client_01M8205FBR6WS6BV934T7V0SSD`,
   `INTCAD_AUTHKIT_VERIFICATION_ORIGIN=https://cuddly-globe-52.authkit.app`,
   `INTCAD_PRODUCT_HTTPS_ORIGIN=https://api-production-02512b4a.up.railway.app` (owner-confirmed current; public
   values). If the protected recipe's sandbox cannot run locally, say exactly why and use the closest faithful
   equivalent; record every difference. Use the shared local sccache only if it does not change outputs; prefer
   a clean, isolated target directory under scratch. Verify with the protected build's own checks where they
   can run locally (`linux_build_payload` facts, `intcad --version`, `intcad-cli --version`, the CLI save/reopen
   self-test the build job runs).
2. **Agent.** `package_tools.build_agent("x86_64-unknown-linux-gnu", ...)` with the real lock on the exported
   source (check PASS, smoke 28/28 on this host — this is a matching host, so `local_reference` must be False).
3. **Packages.** With `stage`/`assemble` and the existing lane producers and readbacks, produce tar.gz, DEB, RPM,
   AppImage, Arch and Flatpak, running each lane's readback. Reuse the container approach of the earlier real
   lane runs (tools whose digests equal the lock). Where a lane needs a run-bound field (run ID, attempt,
   workflow SHA, binding digest), use clearly marked rehearsal values and record them; do not alter validators.
   If a lane cannot be produced locally, say why and continue with the others; tar.gz and DEB are required.
4. **Install check (headless).** In a fresh `ubuntu:22.04` container install the DEB with `apt-get install
   ./…deb` (dependencies resolved) and the tar.gz by extraction; confirm `intcad --version`, `intcad-cli
   --version`, that `lib/intcad/mastra-agent/agent.json` is where the app looks for it, and run the agent's own
   check on the installed tree. A GUI start is not required here (the Work Items line runs the window tests).
5. **Hand-off file.** Write `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/<develop-sha>/README.md`
   (outside the repository) and put the packages next to it: for each package its file name, size, SHA-256,
   the source commit, the control-plane commit, tool lock digest, agent `agent.json` summary (Node version, SDK
   versions, file count), how it was built, every difference from the protected recipe, and what was checked.

## Report
Under ~400 words: the packages table (name, bytes, SHA-256), the build recipe used and its differences from the
protected one, check results, time taken per step, disk used, and anything that failed or was not run. Do not
commit packages or large files to the repository; commit only code changes that are needed (if any), with tests.
