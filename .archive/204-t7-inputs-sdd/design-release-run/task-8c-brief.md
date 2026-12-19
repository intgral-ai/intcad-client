### Task 8c: MSI and DMG consumers

`windows_msi` reads `inputs_windows` pins and the inner `approval-msi.zip` with the same outer/inner checks; keep the static CRT and build-info checks. `macos_dmg` on macos-15 downloads `intcad-package-inputs-dmg`, verifies the manifest member, runs `package_assemble_native.assemble_dmg` (reconstruct, byte-compare, only then the Apple kit through `apple-platform` trust), then the existing seal and readback. Real `hdiutil`/`codesign` identifiers stay unverified until T12; tests mark simulated Apple behaviour. Remove `NATIVE_PIN_NAME`, `select_approval`'s secret input and the environment keys.

