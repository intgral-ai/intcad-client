# INT-1501: Windows x64 MSI source intake

Private source review only. The package entry point is disabled.
`package.ps1` is a hold stub: it throws without inspecting arguments or
environment, reading files, calling either PE-check helper, or creating outputs.
The historical runner is available only in the frozen donor, not as a fallback.

## Provenance and attribution

The six `msi-x64` rows of `native-packaging-intake.tsv` (SHA-256
`9688cf36556625dc7ba9ba5171949212b78e8e6d91af69c20739e29f25ae01e3`)
refer to Client commit `70e6855475aa55906128f8b7fd022259fbf062a4`
(tree `5c2a915b6ee47e796a4cbea62aa9178c3d11725f`). Each destination is the
same path under `desktop/`. [SOURCES.tsv](../../SOURCES.tsv) records the
frozen and working SHA-256 for each path. Only the package entry point differs.

| Donor path | Frozen Git blob | Scoped credit |
|---|---|---|
| `packaging/windows/package.ps1` | `592fc7eaef50e9d9f1bc437100c276458b56fe26` | Historical runner adapted from [PhotoCraft](https://github.com/storytold/photocraft) by SolidCraft contributors, Apache-2.0. Working copy is the local hold stub. |
| `packaging/windows/check-static-crt.ps1` | `1734c65f6edb04c512fe6753a22332afe2c0b6b4` | Frozen packaging helper. Retained under the frozen packaging attribution below. |
| `packaging/windows/check-icon.ps1` | `e2bfbc21c4db634a8fb7ba25dc7df2e810dcc4b3` | Frozen packaging helper. Retained under the frozen packaging attribution below. |
| `assets/platforms/windows/solidcraft.wxs` | `c474b4cd2f51446be04407dbaf65b4830969bb5e` | PhotoCraft packaging template adapted by SolidCraft contributors, Apache-2.0. |
| `assets/platforms/windows/solidcraft.en-us.wxl` | `184359e1e6b4337fa6502f6030d1c4aad59f1a63` | PhotoCraft packaging template adapted by SolidCraft contributors, Apache-2.0. |
| `assets/icons/app/windows/exports/solidcraft.ico` | `3b362f0b09df286773c52518385b555c09acb9a7` | SolidCraft contributors, MIT OR Apache-2.0. Generated from `assets/icons/app/shared/source/app_icon.rs` using the original CLI/ICO encoders. |

Credits come from the frozen `ATTRIBUTION.md` (blob
`3284fc6a38c1582669d2ded2300f8a7de7dbf8c5`) and the retained file headers.
The frozen adaptation inventory credits PhotoCraft's `packaging/`
under Apache-2.0; it does not attribute each helper separately. Copyright
© 2026 SolidCraft contributors. These credits do not replace the licence
texts or grant clearance to redistribute third-party payloads.

## Preserved installer identity

- `Intcad` by `Intgral` uses `UpgradeCode`
  `984E28EB-86EB-46BE-908D-738A48FE6432`, with same-version upgrades allowed.
  The template has no fixed `ProductCode`; that identity cannot be read back
  until an MSI exists.
- The per-machine layout defaults to `Program Files\Intcad` on x64 and
  looks up `HKLM\Software\Intcad\InstallDir`. The two key files under
  `INSTALLFOLDER` are `intcad.exe` (`SolidcraftExe`) and `intcad-cli.exe`
  (`SolidcraftCliExe`); the CLI component sets the system PATH.
- The MSI uses `solidcraft.ico` through `SolidcraftIcon.exe` for its product icon
  and advertised shortcut. The application build still uses the existing
  `solidcraft-executable.ico` PE resource input, which is a distinct file.

No executables, MSI, ZIP, receipts, runtime payloads or licence texts were
generated or imported by this intake. The historical receipt and runtime
branches in the WiX source are not approval to activate them. Package build,
inspection of emitted MSI tables, installation, and upgrade tests remain
blocked pending separate approval and validation.

The paragraphs above are scoped to that INT-1501 intake. The next section
records the separate runtime-material intake and does not activate the package
entry point either.

## Microsoft Visual C++ runtime materials

The owner decided on 2026-12-14 (#204) that a Windows package reaches a clean
machine by shipping the Microsoft Visual C++ runtime app-local beside the
built-in Agent, using the mechanism the client already has. Eight files from
donor `packaging/windows/` are imported byte-for-byte; `SOURCES.tsv` records
their frozen and working SHA-256 and their rights basis. The Microsoft terms,
the payload receipt and the acceptance surfaces are the ones
`vc-runtime-compliance.md` records, including the 2026-11-27 owner/PP
confirmation of that terms text and payload table.

Nothing here is an entry point. `package.ps1` is still the INT-1501 hold stub
and `packaging/mastra/stage-agent.sh` still exits 78, so no client packaging
step calls `vc-runtime.ps1`, either probe, or `INTCAD-LICENSE.rtf` yet. The
protected release workflow on `main` is the caller that will.

The imported files keep their donor text, so their path references still name
monorepo locations. Resolved against this repository:

| Reference in the imported files | Client location |
| --- | --- |
| `packaging/windows/<name>` (`vc-runtime-compliance.md`, `vc-runtime-files.json`, `VC-RUNTIME-TERMS.txt`, `VC-RUNTIME-NOTICE.txt`, `INTCAD-LICENSE.rtf`) | `desktop/packaging/windows/<name>`, the same file |
| `packaging/windows/installed-check.ps1` (runs both probes and `vc-runtime.ps1 -Action Verify`) | Absent. That script verifies the whole installed product, not only the runtime; it is left out of this intake. |
| `packaging/windows/package.ps1` (calls `vc-runtime.ps1 -Action Stage`, writes `vc-runtime-accepted.json`, passes `-d LicenseRtf=...` and `-d AssentPath=...`) | The working copy is the hold stub. A future caller must pass both WiX variables. |
| `apps/solidcraft/src/runtime_assent.rs` | `desktop/apps/solidcraft/src/runtime_assent.rs` |
| `packaging/windows/agent-runtime-probe.mjs` and `agent-acp-probe.mjs` | `desktop/packaging/windows/`, but only `installed-check.ps1` reads them, and that caller is absent here |
| `mastra-agent/...` (`vc-runtime-receipt.json`, `licenses/VC-RUNTIME-NOTICE.txt`, `node_modules/@libsql/win32-x64-msvc/`, `node_modules/@ast-grep/napi-win32-x64-msvc/`) | Package layout, not a repository path. The mastra-agent stage produces the folder and `vc-runtime.ps1 -Action Stage` writes these paths into it. |
| `stage/mastra-agent` (the `-Destination` example) | Any stage root the future caller chooses. The script strips the receipt targets' `mastra-agent/` prefix, so the destination is the agent folder itself. |
| `scripts/ci/package_contents.py` and `scripts/ci/test_package_contents.py` | Absent: this repository has no `scripts/` tree, and its release content checks live outside it. Neither file reads these materials; both name `mastra-agent/...` package paths. |

Left out, with reasons:

- `installed-check.ps1`: the donor's installed-product verification (install,
  network, firewall and lifecycle checks). Only its runtime section concerns
  these files, and importing the whole script would bring unrelated holds and
  donor repository paths into the client. Restoring that gate is a separate
  change.
- `package.ps1`: the donor runner. The client's copy is deliberately the
  INT-1501 hold stub, so importing the donor runner would activate packaging.
- `scripts/ci/package_contents.py` and its test: monorepo CI layout checks; no
  client counterpart exists. Their `VC_RUNTIME_REQUIRED` tuple names the staged
  `mastra-agent/...` paths, not these source files, so importing them would not
  verify this intake either.
- `webview2-runtime.ps1` and `signpath-artifact-configuration.xml`: unrelated to
  the Microsoft Visual C++ runtime or the licence page.

Consumer agreement checked at import time:

- `desktop/crates/ui-egui/src/runtime_terms.rs:15-18` reads
  `vc-runtime-receipt.json` and `VC-RUNTIME-TERMS.txt` inside `mastra-agent/`,
  and `:100` reads `vc-runtime-accepted.json` beside the program.
  `vc-runtime.ps1` copies the receipt to `<destination>/vc-runtime-receipt.json`
  and the terms to `<destination>/VC-RUNTIME-TERMS.txt`, where the destination
  is the `mastra-agent` folder, and `package.ps1` writes the assent record
  beside the program. The names and locations agree.
- `desktop/assets/platforms/windows/solidcraft.wxs:70` uses
  `WixUILicenseRtf=$(var.LicenseRtf)`, `:72` and `:83` use
  `INTCAD_RUNTIME_TERMS`, and `:175` installs `$(var.AssentPath)`.
  `INTCAD-LICENSE.rtf` is the licence page text those variables name.

Gaps found while checking, not fixed here:

- `desktop/crates/ui-egui/src/runtime_terms.rs:96` refuses a start when
  `mastra-agent/VC-RUNTIME-TERMS.txt` is missing, but the donor package content
  check (`scripts/ci/package_contents.py`, `VC_RUNTIME_REQUIRED`) requires only
  the two DLLs, the receipt and `licenses/VC-RUNTIME-NOTICE.txt`. This client
  has no package content check of its own, so nothing verifies the shipped terms
  file yet.
- `desktop/assets/platforms/windows/solidcraft.wxs:70` and `:175` need
  `LicenseRtf` and `AssentPath` whenever `HasMastraAgent=1`, and the build
  comment at `:7` does not list them. The donor runner supplied both; the
  client's hold stub supplies neither, so a caller that sets
  `HasMastraAgent=1` before a runner exists would fail at the WiX build.
