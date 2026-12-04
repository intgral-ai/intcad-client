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
