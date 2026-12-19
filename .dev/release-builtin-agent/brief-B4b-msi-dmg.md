# Brief B4b: assemble the MSI and DMG package inputs (implementation)

English in code, comments, commits. Commit locally only: no push, PR, merge, workflow dispatch, or delegation.
Read the worktree's root `AGENTS.md` first. Test-first: run the new tests red before the implementation and
say so. Edit no other worktree.

## Workspace
Worktree `/home/hyjing/Code/intgral/.worktrees/client-204-native-assemble`, branch
`release/package-assemble-native`, created from the B4a branch `release/package-assemble-fanout` (rebased on
`origin/main`). Record the baseline suite count before you change anything.
Read-only references: develop source `/home/hyjing/Code/intgral/.worktrees/client-204-develop-ref` (detached at `ee4c57f9`; read-only);
local agent builds `/home/hyjing/Code/intgral/.dev/release-builtin-agent/{agent-win-x64,agent-macos-arm64}`;
legacy v0.1.3 (`git -C /home/hyjing/Code/intgral/intcad show v0.1.3:<path>`, especially
`packaging/macos/package.sh` and `.github/workflows/release.yml` jobs `windows`, `macos`, `macos-build`).

## Context
Design `/home/hyjing/Code/intgral/.dev/release-builtin-agent/design-package-inputs.md`, "Ordered implementer
tasks" item 4 (native half). The MSI and DMG lanes on `main`: `native_package_workflow.py`
(`extract_materials`, `select_approval`), `native_package_readback.py` (`produce_msi`, `produce_dmg`,
`msi_media_plan`, `verify_msi_cabinet`), `msi_database_readback.py`, `msi_cab_directory.py`, and the
`windows_msi` / `macos_dmg` jobs in `.github/workflows/desktop-build.yml`. `stage`, `assemble`,
`build_agent`, `ToolLock` exist (`package_assemble.py`, `package_assemble_fanout.py`, `package_tools.py`).

A read-only investigation (2026-12-15) found these gaps; treat them as the work list and verify each:
1. MSI `fileIds` must list every WiX File ID, but develop's `desktop/assets/platforms/windows/solidcraft.wxs`
   harvests `mastra-agent/` with WiX 5 `<Files Include="$(var.BinDir)\mastra-agent\**">` (~lines 205-215),
   whose IDs are generated at build time. The kit wants `package.wxs`.
2. Nothing writes `vc-runtime-accepted.json`; its contract is `{"receipt":<files[0].sha256>,"channel":"msi"}`
   (`desktop/packaging/windows/SOURCE-INTAKE.md:137-142`; verify against `runtime_terms.rs`/`runtime_assent.rs`).
3. The Windows agent tree must hold `VCRUNTIME140.dll` beside both native modules plus `VC-RUNTIME-TERMS.txt`
   and `vc-runtime-receipt.json` (B2's `build_agent` places them when the DLL is available).
4. Nothing assembles `Intcad.app`: `Info.plist` (from `desktop/assets/platforms/macos/Info.plist.in`),
   `PkgInfo`, icon, licences, agent at `Contents/Resources/mastra-agent/`; develop's
   `desktop/packaging/macos/package.sh` is a hold (`exit 2`).
5. `hdiutil` is unmeasured in the lock.
6. WiX timeout 300 s and a 16 MB decompile cap with 10,741 agent files are untested.

## Owner decisions (2026-12-15) — follow these
- **VC++ runtime DLL source:** taken on the hosted `windows-2025` runner from the Visual Studio installation's
  `VC\Redist\MSVC\<ver>\x64\Microsoft.VC14*.CRT\VCRUNTIME140.dll`, accepted only when digest, size, file version
  and Authenticode signer all equal the reviewed record (`desktop/packaging/windows/vc-runtime-files.json`; reuse
  the checks of `desktop/packaging/windows/vc-runtime.ps1 -Action Stage` faithfully). Never from System32. Add the
  lock support this needs: a tool/input kind whose bytes are produced by a named job and handed over by artifact
  digest, never fetched from a URL; keep `measured: false` refusal semantics for anything not measured. The DLL's
  size is recorded as 176,488 in `vc-runtime-compliance.md:34`; reconcile with the receipt.
- **Windows smoke:** on the hosted runner the system already has the VC++ runtime, so the release smoke must
  also prove the agent's native modules loaded `VCRUNTIME140.dll` from the agent folder, not from System32.
  Provide the function/script for that assertion (for example a probe that loads both addons in a Node process
  and lists its loaded modules with their paths; check the donor `desktop/packaging/windows/agent-runtime-probe.mjs`
  first). A clean-machine install test happens after release; nothing in the pipeline waits for it.
- **macOS:** no Developer ID signing and no notarization, but ad-hoc seal the bundle as v0.1.3 did
  (`v0.1.3:packaging/macos/package.sh:268-294`: nested code first — CLI, the agent's `node`, `.node`/`.dylib`
  libraries — then the bundle with its entitlements, then `codesign --verify --strict --deep`). This changes the
  bytes of Mach-O files after the approval pins them. Change the DMG lane minimally and fail closed: verify every
  file against the approved pre-signing bytes first, then sign in the lane on the macOS runner with fixed
  arguments, then verify the signature, then record the post-signing inventory (the only files allowed to differ
  are the Mach-O files signed and the added `_CodeSignature/` contents) and read the DMG back against that
  post-signing inventory. State exactly which files change. Signing and `hdiutil` cannot run on this Linux host:
  write stand-in tests and say what only a macOS run proves.

## What to build
- `assemble("msi", ...)`: the staged Windows file set (payload `intcad.exe`, `intcad-cli.exe`; agent tree;
  product notices `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE` from `desktop/assets/render/notices/` with
  the digests B3 pins (`PRODUCT_NOTICES`) — and `THIRD-PARTY-LICENSES.txt`; `vc-runtime-accepted.json`), a
  generated `package.wxs` that equals the admitted `solidcraft.wxs` except that the harvested `Files` element is
  replaced by explicit `Component`/`File` entries with deterministic IDs (bounded length, valid WiX identifiers,
  collision-checked), the kit exactly as the lane requires (`wix.exe`, `package.wxs`, both extension DLLs,
  `solidcraft.en-us.wxl`, `solidcraft.ico`, `INTCAD-LICENSE.rtf` from the admitted tree), and `fileIds`.
  The licence page must be the regenerated page from PR #220 (now queued for develop); refuse the old page by
  its known digest `879d8aae…` (`desktop/SOURCES.tsv`).
- `assemble("dmg", ...)`: the staged `Intcad.app` tree and kit as the lane requires; Info.plist rendered from
  the admitted template with the release version; deterministic.
- Same refusals as B3/B4a (agent check must PASS; smoke rules; source bound; collisions; non-matching target).
- Reproducibility where the formats allow it; state any field that cannot be fixed.

## Tests (first)
Offline: feed each document/kit to `extract_materials`/`select_approval` and the readback functions with
stand-in tools; refusals; the generated `package.wxs` diff against `solidcraft.wxs` is exactly the replaced
element; File ID determinism and limits. If `wixl`/`msitools` or a Wine-hosted WiX can be obtained through the
lock in a container, run a real `wix build` once and say so; otherwise say the MSI was not built.

## Report
Commits; signatures; the exact files that change when the bundle is sealed; what runs only on Windows/macOS
runners; test counts; inferred contracts (file:line); what a real release run must still prove; the smallest
single-platform way to exercise the MSI and DMG lanes on real runners before the release run (do not create
or dispatch it, only describe it). Under ~500 words.
