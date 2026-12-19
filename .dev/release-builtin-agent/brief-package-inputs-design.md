# Brief: design the "package inputs" producer for the protected release (read-only design task)

You write a design document. You do not change any repository file, commit, push, trigger workflows or
delegate. Write English. Output file: `/home/hyjing/Code/intgral/.dev/release-builtin-agent/design-package-inputs.md`.

## Goal of the overall work

The protected release workflow on `main` of `intgral-ai/intcad-client` (`.github/workflows/desktop-release.yml`
calling `.github/workflows/desktop-build.yml`) must produce all eight release packages — Linux x86_64 tar.gz,
deb, rpm, AppImage, Arch `.pkg.tar.zst`, Flatpak; Windows x64 MSI; macOS arm64 DMG — each carrying the
built-in agent folder `mastra-agent/` (Node + `agent/main.mjs` + `agent.json` + `node_modules` incl.
`@mastra/code-sdk`, `@agentclientprotocol/sdk` + `licenses/`). Owner decisions: all eight formats; no
signing (Windows unsigned, macOS unsigned/un-notarized); macOS gets no hands-on acceptance (no machine).

All eight lanes already exist in the registered `desktop-build.yml` but are off (`.github/release-drafts/linux_tarball_policy.json`
`"enabled": false`) and run under environment `intcad-linux-tarball-approval`. Every lane needs, per run, an
owner-provisioned environment secret (`INTCAD_LINUX_{TAR,DEB,RPM,APPIMAGE,ARCH,FLATPAK}_ENVIRONMENT_PIN`,
`INTCAD_MSI_ENVIRONMENT_PIN`, `INTCAD_DMG_ENVIRONMENT_PIN`) selecting approval (and for some, auxiliary)
artifacts by artifact id + digest. Those approval artifacts must contain **this run's binding** and match
**this run's binary facts** (`make_linux_tarball.py:538-550`, `_approval_matches_facts`), and must come from a
workflow run on this repository's `main` (`linux_tarball_workflow.py:585-610`). No workflow produces them today.

Planned architecture (you may refine it, with reasons): a new `workflow_dispatch` workflow on `main`
(`package-inputs.yml`, input `release_run_id`) is started while the protected release run waits at the
environment gate. It reads that run's admission binding and payload facts, checks out the pinned client
source, builds and smoke-tests the built-in agent per platform (Linux on ubuntu-22.04, Windows on
windows-2025, macOS on macos-15), assembles each format's approval (+ auxiliary) artifact, and uploads them
with a human-readable review summary for the owner. A helper (`owner_runtime_pin.py`) then turns the
uploaded artifact ids/digests into the exact runtime-pin JSON for each environment secret. The owner reviews,
sets the secrets and approves the deployments.

## Where to read

- Release control plane: worktree `/home/hyjing/Code/intgral/intcad-client-rel-main` (branch
  `release/package-inputs` = `origin/main` `e74d5282`). Read its root `AGENTS.md` first. Key files:
  `.github/workflows/desktop-build.yml` (jobs `release_admission` 76, `build` 321, `windows` 527, `macos` 627,
  `linux_build_payload` 819, `linux_tar_policy` 926, `linux_tar_input` 963, `linux_deb` 1154, `linux_rpm` 1313,
  `linux_appimage` 1472, `linux_tar` 1631, `linux_arch` 1759, `linux_flatpak` 1835, `windows_msi` 1911,
  `macos_dmg` 1983, `release_readiness` 2055); `.github/release-drafts/{linux_tarball_workflow,make_linux_tarball,
  linux_build_payload,linux_build_payload_github,linux_deb_producer,linux_appimage_producer,linux_tar_formats,
  native_package_workflow,native_package_readback,msi_database_readback,active_release_aggregate,
  release_admission}.py` and their `test_*.py`. Baseline: `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  → 402 OK (17 skipped).
- Client source to be pinned (Work Items + restored agent tooling): `/home/hyjing/Code/intgral/intcad-client-rel-unfreeze`
  (branch `release/unfreeze-builtin-agent`, PR #208) — `desktop/packages/mastra-runtime/scripts/agent-package.mjs`
  (`build`/`check`, TARGETS), `agent-smoke.mjs`, `desktop/packaging/{linux,windows,macos,mastra,notices}`,
  `desktop/assets/platforms/{linux,windows,macos}`, `desktop/assets/icons/app/`, `desktop/SOURCES.md`.
- History: old monorepo `/home/hyjing/Code/intgral/intcad` tag `v0.1.3` (`git -C … show v0.1.3:<path>`):
  `.github/workflows/release.yml`, `packaging/linux/{package.sh,nfpm.yaml,flatpak/*,arch-*.sh}`,
  `packaging/macos/package.sh`, `packaging/windows/package.ps1`, `assets/platforms/windows/solidcraft.wxs`.
- Verified agent builds already exist locally (Node 22.23.4 + npm 11.19.0, official archives checked against
  nodejs.org SHASUMS256): `/home/hyjing/Code/intgral/.dev/release-builtin-agent/agent-{linux-x64,win-x64,macos-arm64}`
  and their logs. Toolchain pins: Linux x64 archive sha256 `1805bcd35e6815559bd2eb97db438d3fdb0eb3a5e6a977b7c1badca76337e9ce`.

## What the design document must contain

1. **Per format (8 sections)**: the exact approval JSON schema the existing validator requires (field by
   field, with file:line), the auxiliary/`files` inventory it requires (paths, modes), the tool set
   (`tools`/`kit`) and how each tool's identity is pinned, and the **source of every byte**: which client
   source path (at the pinned commit), which built agent folder, which tool download (exact URL, version,
   SHA-256 — look them up; for system tools on a runner image, say how the digest is fixed and verified), and
   which generated file. Include `evidence` fields (`releasePlatform`, `clientValidation`, `noticeDisposition`,
   `agentDisposition`, `toolchain`): what each digest must be of, and what document the producer must emit.
2. **Run choreography**: exactly which artifacts of the release run the producer reads (names, how ids are
   discovered, how they are verified), and the order of owner steps (dispatch release → wait → dispatch
   producer → review summary → compute pins → set 8 secrets → approve). Note timeouts (environment wait,
   artifact retention) and what happens if the producer fails (can it be re-dispatched without spoiling the
   release run, whose attempt must stay 1?).
3. **Job layout** of `package-inputs.yml` (runners, permissions, guards mirroring `desktop-release.yml`'s
   actor/ref/attempt checks), and module/function layout (`package_inputs.py`, `owner_runtime_pin.py`) with
   signatures. Tests: for each format, the existing validator used as the oracle.
4. **Gaps that block a format** and that the producer cannot fill (e.g. client-wide Rust
   `THIRD-PARTY-LICENSES.txt` — today only Platform's text exists via `solidcraft_engine::licences`;
   reconciled `MASTRA-AGENT-THIRD-PARTY-LICENSES.txt`; Flatpak GNOME 51 runtime ABI approval; macOS
   `Intcad.app` Info.plist/icns; WiX version and `vc-runtime-accepted.json`; the tar smoke self-hosted runner
   `intcad-tar-smoke-jammy-v1` and `/control/smoke-control.json`), each with the smallest way to fill it.
5. **Product acceptance record** (`intcad-product-acceptance`, `active_release_aggregate.py`): schema, how
   it binds to the run, and what the owner must assemble after hands-on tests.
6. **Task split** for implementers: 4–7 tasks, each independently testable, in order, with the files each
   creates/modifies.

Mark every claim as read (file:line) or inferred. Prefer the existing validators' contracts over new
schemas: the producer adapts to the control plane, never the reverse. Keep the document under ~3000 words;
tables are welcome. When done, reply with the file path and a 10-line summary of the biggest risks.
