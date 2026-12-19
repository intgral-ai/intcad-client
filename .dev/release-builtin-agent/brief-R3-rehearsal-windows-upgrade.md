# Brief R3: Windows rehearsal of the static CRT and the MSI upgrade/terms fixes (verification)

English in code, comments, commits. Commit locally only: no push, PR, merge, workflow dispatch, or delegation.
Read the worktree's root `AGENTS.md` and `/home/hyjing/Code/intgral/.opencode/AGENTS.md` (local build rules and
the IntCAD desktop E2E rules: stable task names of at most 20 characters, global options before the subcommand,
never touch another task's VM, no host desktop input or capture) first. Never run a GitHub workflow.

## Purpose
Prove on clean Windows 11 VMs the three fixes merged on 2026-12-15, with the release recipe, and refresh the
Windows rehearsal package for the Work Items acceptance:
- `main` #239 (`288df223`): the Windows build links `intcad.exe`/`intcad-cli.exe` to the static C runtime, and the
  control-only MSI staging refuses an executable importing a VC runtime DLL (`windows_crt_imports.py`).
- `develop` #240: MSI launch condition `Installed OR UILevel = 5 OR INTCAD_RUNTIME_TERMS = 1 OR
  WIX_UPGRADE_DETECTED`; the `RuntimeAssent` component only when `UILevel = 5 OR INTCAD_RUNTIME_TERMS = 1`; the
  updater waits for `msiexec`, reports its exit code, and shows a failure at the next start.
- `develop` #232: the build-info record in `intcad.exe`.
R2 is the model for everything below: brief `brief-R2-rehearsal-windows.md` and its result in
`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/9d647860361da0f3bded69f4e073897f864d9446/WINDOWS.md`.

## Workspace
Control plane: new worktree `/home/hyjing/Code/intgral/.worktrees/client-204-rehearsal-w2` from `origin/main`
(include #239), branch `release/rehearsal-w2`, created per the worktree rules. Source: the `develop` commit that
contains #240 (fetch; record the full SHA). Scratch: `~/.cache/opencode-r3/`. VMs: `intcad-e2e --platform windows`
with your own task names (e.g. `r3-build`, `r3-clean`). Reuse R2's driver scripts in `~/.cache/opencode-r2/`
where they still apply (read-only; copy what you change).

## What to do
1. **Build** `intcad.exe`/`intcad-cli.exe` in a VM with the protected native recipe from `main` (now including
   the static-CRT flag; do not add the flag yourself this time) and the design §4 release variables (same values
   as R2, plus `SOURCE_DATE_EPOCH` from the source commit's committer time). Record: no `LNK4098` warnings; the
   control-side import check (`windows_crt_imports.py`) on both executables — no `vcruntime*`/`ucrtbase*`/
   `api-ms-win-crt-*` imports; the build-info record (`INTCAD_BUILD_INFO_V1…`) shows `release=1`, `version=0.1.4`,
   the full commit and the date; give 16 GiB to the build VM (R2 ran out at 10 GiB).
2. **Agent** with `build_agent` for Windows (lock DLL), check PASS.
3. **MSI** via `assemble("msi")` and the lane's own `stage`/`produce_msi`/readback with the pinned WiX; report
   WiX time and decompile size.
4. **Clean VM** (prove no VC++ runtime in `System32`/`SysWOW64` and no VC++ program entry), run, with `msiexec
   /l*v` logs for every MSI action, the test plan:
   1. Fresh `/qn` without `INTCAD_RUNTIME_TERMS`: expect 1603. With it: expect 0 and `vc-runtime-accepted.json`.
   2. `intcad.exe` starts (GUI start to the main window inside the VM; screenshot taken inside the VM only),
      `intcad.exe --version`, `intcad-cli.exe --version`; installed agent check, smoke 28/28, and the loaded
      `VCRUNTIME140.dll` is the agent's copy.
   3. `/x /qn`: exit 0, clean removal. Reinstall, then uninstall from Settings › Apps with policy logging so
      `UILevel` appears in the log: exit 0.
   4. Repair: `/fa` keeps an existing record; a full-UI repair does not add one where none existed.
   5. Upgrade from the published v0.1.3 MSI: download `intcad-0.1.3-windows-x64.msi` from
      https://github.com/intgral-ai/intcad-releases/releases/tag/v0.1.3 and check its SHA-256 against that
      release's `SHA256SUMS.txt` (verify the minisign signature with
      `desktop/crates/ui-egui/src/update/trusted-release-key.pub` if `minisign` is available). Install 0.1.3 with
      full UI, then run exactly the 0.1.3 updater's command `msiexec /i <0.1.4 msi> /passive`: expect exit 0,
      `WIX_UPGRADE_DETECTED` in the log, no `vc-runtime-accepted.json`. First start of 0.1.4: the terms dialog
      appears; decline stops the start; accept writes the per-user record; the next start does not ask.
   6. Full-UI upgrade 0.1.3 → 0.1.4 on a fresh clean VM state: the licence page gates Next; the record is written.
   7. Same-version upgrade 0.1.4 → 0.1.4′ (rebuild the MSI with a different `ProductCode`/package code only if the
      lane allows it without changing the validator; otherwise say NOT_RUN and why) with `/passive` and `/qn`.
   8. Updater failure path under Windows PowerShell 5.1: from an installed 0.1.4, drive the updater's generated
      PowerShell (the exact script `install.rs` writes) against a deliberately failing MSI (e.g. 1618 or a
      corrupted package), a cancelled install (1602), and a declined UAC prompt if it can be produced without
      host input; expect the report file, the "update didn't install" message with the code at the next start,
      Download instead of the one-click install, and no stale report after a later successful version. Confirm
      `ExitCode` is not null under PowerShell 5.1.
   Use VM snapshots/diff disks to return to the clean state between scenarios instead of rebuilding VMs.
5. **Hand-off.** Put the new MSI and a `WINDOWS-R3.md` in a new folder
   `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/<develop-sha>/` with its own `SHA256SUMS`;
   state that it supersedes R2's MSI for the Work Items acceptance (R2's stays for reference). Keep screenshots
   and logs local in `evidence/`.

## Report
Under ~450 words: the scenario table with PASS/FAIL/NOT_RUN and the evidence file per row; MSI name, bytes,
SHA-256; build-info record; import check result; WiX time and decompile size; time per step; VMs created and
removed (stop and remove when done); any code change (commit it locally with a test, say why). If a fix is
needed in `develop` or `main`, describe it precisely; do not change those branches.
