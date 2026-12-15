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
donor `packaging/windows/` were imported byte-for-byte; `SOURCES.tsv` records
their frozen and working SHA-256 and their rights basis. Two have changed since
and are recorded as `derived`: the licence page `INTCAD-LICENSE.rtf` (see
"Licence page" below) and `vc-runtime-compliance.md`, whose paragraph about that
page was updated. The Microsoft terms,
the payload receipt and the acceptance surfaces are the ones
`vc-runtime-compliance.md` records, including the 2026-11-27 owner/PP
confirmation of that terms text and payload table.

Nothing here is an entry point. `package.ps1` is still the INT-1501 hold stub
and `packaging/mastra/stage-agent.sh` still exits 78, so no client packaging
step calls `vc-runtime.ps1`, either probe, or `INTCAD-LICENSE.rtf` yet. The
protected release workflow on `main` is the caller that will.

The imported files keep their donor path references, so those references still name
monorepo locations. The Windows runner these references describe is the donor's
`package.ps1`; this client's `package.ps1` is the INT-1501 hold stub. Resolved
against this repository:

| Donor path reference | Client location |
| --- | --- |
| `packaging/windows/<name>` (`vc-runtime-compliance.md`, `vc-runtime-files.json`, `VC-RUNTIME-TERMS.txt`, `VC-RUNTIME-NOTICE.txt`, `INTCAD-LICENSE.rtf`) | `desktop/packaging/windows/<name>`, the same file |
| `packaging/windows/package.ps1` (stages the runtime, writes `vc-runtime-accepted.json`, passes `-d LicenseRtf=...` and `-d AssentPath=...`) | The working copy is the hold stub. The donor runner is not imported. |
| `packaging/windows/installed-check.ps1` (runs both probes and `vc-runtime.ps1 -Action Verify`) | Absent. That script verifies the whole installed product, not only the runtime; it is left out. |
| `packaging/windows/agent-runtime-probe.mjs`, `agent-acp-probe.mjs` | `desktop/packaging/windows/`, but only `installed-check.ps1` runs them, and that caller is absent here |
| `apps/solidcraft/src/runtime_assent.rs` | `desktop/apps/solidcraft/src/runtime_assent.rs` |
| `stage/mastra-agent` (the `-Destination` example) | Any stage root the future caller chooses. The script strips the receipt targets' `mastra-agent/` prefix, so the destination is the agent folder itself. |
| `scripts/ci/package_contents.py` and `scripts/ci/test_package_contents.py` | Absent: this repository has no `scripts/` tree, and its release content checks live outside it. |

The imported files also name package paths, which are the install layout rather
than repository paths. `mastra-agent` is the staged agent folder, and the
licence texts, the receipt and the probes name the files inside it:

| Package path | Named by | Client source |
| --- | --- | --- |
| `mastra-agent/vc-runtime-receipt.json` | `VC-RUNTIME-TERMS.txt` §intro, `VC-RUNTIME-NOTICE.txt`, `INTCAD-LICENSE.rtf`, `runtime_terms.rs:15` | `vc-runtime.ps1 -Action Stage` copies `vc-runtime-files.json` there. Helper present; caller absent. |
| `mastra-agent/VC-RUNTIME-TERMS.txt` | `runtime_terms.rs:17` and `:96` | `vc-runtime.ps1 -Action Stage`. Helper present; caller absent. |
| `mastra-agent/licenses/VC-RUNTIME-NOTICE.txt` | `VC-RUNTIME-TERMS.txt` §3 ("the notices listed in mastra-agent\licenses\"), donor `package_contents.py` | `vc-runtime.ps1 -Action Stage`. Helper present; caller absent. |
| `mastra-agent/licenses/THIRD-PARTY-LICENSES.txt` | `VC-RUNTIME-TERMS.txt` §3 via the `licenses` folder | Held agent builder output (`desktop/packages/mastra-runtime/scripts/agent-package.mjs`, archived). The Linux stage still requires this path (`desktop/packaging/linux/package.sh:130`). |
| `mastra-agent/licenses/NODE-LICENSE.txt` | same | Frozen notice at `desktop/packaging/mastra/NODE-LICENSE.txt`, copied by the held builder |
| `mastra-agent/node.exe` | `VC-RUNTIME-NOTICE.txt` ("inside mastra-agent\ next to node.exe"), `VC-RUNTIME-TERMS.txt` §intro | Held builder's Node acquisition. No Node binary is in this repository; only its notice is. |
| `mastra-agent/agent.json` | donor `package.ps1` (`HasMastraAgent` test), donor `package_contents.py` | Held agent builder output (`desktop/packages/mastra-runtime/private-linux/README.md` records it as generated) |
| `mastra-agent/agent/main.mjs` | `agent-acp-probe.mjs` (spawned as `<cwd>/agent/main.mjs`), donor `package_contents.py` | Source `desktop/packages/mastra-runtime/agent/main.mjs`, staged by the held builder |
| `mastra-agent/node_modules/@libsql/win32-x64-msvc/` | `vc-runtime-files.json` target, `agent-runtime-probe.mjs` (`require('@libsql/win32-x64-msvc')`) | Held builder's install of `desktop/packages/mastra-runtime/agent-package/package-lock.json` |
| `mastra-agent/node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll` | `vc-runtime-files.json` target | `vc-runtime.ps1 -Action Stage` from the licensed `VC\Redist` tree |
| `mastra-agent/node_modules/@ast-grep/napi/` | `agent-runtime-probe.mjs` (`require('@ast-grep/napi')`) | Held builder's install of the same lock (`@ast-grep/napi-win32-x64-msvc` optional dependency) |
| `mastra-agent/node_modules/@ast-grep/napi-win32-x64-msvc/VCRUNTIME140.dll` | `vc-runtime-files.json` target | `vc-runtime.ps1 -Action Stage` from the licensed `VC\Redist` tree |
| `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD-PARTY-LICENSES.txt` in the installation folder | `INTCAD-LICENSE.rtf`, `VC-RUNTIME-TERMS.txt` §intro | Missing from this repository. `desktop/packaging/linux/package.sh:109` requires these as source files at the desktop root (`$ROOT`); that is a source prerequisite and says nothing about a package layout. For Windows, `solidcraft.wxs:159`, `:160` and `:162` install them from `$(var.BinDir)`, so the Windows stage must place them in `BinDir`. |

The probes' remaining paths are process-local, not package paths: they pass
`process.cwd()` as the agent folder, `agent-runtime-probe.mjs` builds
`createRequire` on a `noop.cjs` anchor that need not exist, and
`agent-acp-probe.mjs` spawns `process.execPath`, the installed `node.exe`.

Left out, with reasons:

- `installed-check.ps1`: the donor's installed-product verification (install,
  network, firewall and lifecycle checks). Only its runtime section concerns
  these files, and importing the whole script would bring unrelated holds and
  donor repository paths into the client. Restoring that gate is a separate
  change.
- `package.ps1`: the donor runner. The client's copy is deliberately the
  INT-1501 hold stub, so importing the donor runner would activate packaging.
- `scripts/ci/package_contents.py` and its test: monorepo CI layout checks; no
  client counterpart exists. Their `VC_RUNTIME_REQUIRED` tuple names staged
  `mastra-agent/...` paths, so importing them would not verify this intake
  either.
- `webview2-runtime.ps1` and `signpath-artifact-configuration.xml`: unrelated to
  the Microsoft Visual C++ runtime or the licence page.

Consumer wiring checked at import time:

- File names and locations agree. `runtime_terms.rs:15-18` expects
  `mastra-agent/vc-runtime-receipt.json` and `mastra-agent/VC-RUNTIME-TERMS.txt`,
  and `vc-runtime-accepted.json` beside the program (`:100`); `vc-runtime.ps1 -Action Stage`
  writes the first two into the agent folder, with the imported
  `vc-runtime-files.json` as the receipt's content. `runtime_terms.rs:54` takes
  the runtime build from `files[0].sha256` of that receipt, lowercased.
- The assent record's contract comes from the donor runner, not this client:
  `70e6855:packaging/windows/package.ps1` writes, when `HasMastraAgent=1`,
  `{"receipt": <files[0].sha256 of the staged vc-runtime-receipt.json>, "channel": "msi"}`
  as compact UTF-8-without-BOM JSON, and passes `-d AssentPath=<that file>`.
  `runtime_terms.rs:59-63` compares that `receipt` field with the receipt digest.
  The client's hold stub produces no such file.
- The WiX inputs are wired in the template, not in this repository's runner:
  `solidcraft.wxs:70` points `WixUILicenseRtf` at `INTCAD-LICENSE.rtf`, `:72`
  and `:88` use `INTCAD_RUNTIME_TERMS`, and `:183` installs `$(var.AssentPath)`.
  Since the upgrade fix, the launch condition (`:88`) also lets through an
  installed copy's repair and removal and a major upgrade, which the in-app
  updater runs with `/passive`, and `:182` installs the assent record only when
  the licence page (full UI) or `INTCAD_RUNTIME_TERMS=1` was the assent. An
  upgrade without either leaves no record, and the app asks at first start;
  `vc-runtime-compliance.md` states the flow.

Licence page (corrected after import). The imported `INTCAD-LICENSE.rtf` stated
a shortened agreement instead of the confirmed terms, and nothing on it said
`VC-RUNTIME-TERMS.txt` was the text being accepted, while §7 of that file makes
selecting "I accept" in the installer the acceptance of it. It also rendered its
receipt path wrong: the RTF held `mastra-agent\\\vc-runtime-receipt.json`, where
the first two backslashes are an escaped literal backslash and the third opens
the control word `\vc`, which is not an RTF keyword and is ignored, so a
LibreOffice render showed `mastra-agent\runtime-receipt.json`, naming a file
that does not exist.

The page is now generated. `desktop/tools/msi_licence_page.py` writes the
imported page's first two paragraphs (the title and the sentence about Intcad's
own licences, wording unchanged) followed by the complete text of
`VC-RUNTIME-TERMS.txt`, one RTF paragraph per paragraph of that file, with `\`,
`{` and `}` escaped. The summary paragraphs are dropped; the organisation
sentence is covered by §7. The tool refuses terms bytes other than the confirmed
SHA-256, and `--check` fails when the page and the terms file disagree.
`tests/test_msi_licence_page.py` reads the page with a minimal RTF reader and
requires the whole terms text, both `mastra-agent\` paths with single
backslashes, and no control word outside the ones the tool emits. `SOURCES.tsv`
records the page as `derived`. A LibreOffice text conversion of the generated
page showed the same text; the page has not been rendered in WiX or in the
Windows installer.

Still required before activation: PP's 2026-11-27 confirmation covers the text of
`VC-RUNTIME-TERMS.txt`, and presenting that file unchanged does not alter it.
The page as a whole (its two Intcad paragraphs placed above the terms, and the
removal of the summary) needs the owner's and PP's confirmation in its own
right before the page ships, and the rendered page must be verified in the
built MSI.

Requirements for the release workflow that will call these files:

- The Windows package content checks must require `mastra-agent/VC-RUNTIME-TERMS.txt`
  in the MSI and in the portable ZIP, beside the two DLLs, the receipt and
  `licenses/VC-RUNTIME-NOTICE.txt`. `runtime_terms.rs:96` refuses a start
  without the terms file, while the donor's `scripts/ci/package_contents.py:56-61`
  (`VC_RUNTIME_REQUIRED`) checks only the other four.
- A caller that sets `HasMastraAgent=1` must pass both WiX inputs: `LicenseRtf`
  (`solidcraft.wxs:70`) and `AssentPath` (`:183`). The donor runner supplied
  both; the client hold stub supplies neither, and the template's build comment
  (`:7`) does not list them.
