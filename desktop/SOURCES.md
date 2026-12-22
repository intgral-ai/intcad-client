# Desktop-separated partial candidate (INT-1501)

Status: **partial candidate with a local Linux development build; no desktop
acceptance.** This directory is a second Cargo workspace that carries the real frozen
`solidcraft` desktop package (`[[bin]] intcad`), the private production
`solidcraft-cli` package (`[[bin]] intcad-cli`), the frozen first-party
`solidcraft-ui-egui` production source, a per-path allowlist of first-party
production source from the frozen desktop, the first-party agent-task contract/controller
and its headless engine ports, and a tested private render-resource data slice that now has
a Client `RenderProvider` adapter and a source-level first-window startup attachment. The
UI carrier type-checks with its native MCP dependency and private DFM worker.
Private ticket control writes remain held. This does not
replace the protected root diagnostic package. Window launch and interaction
have not been verified.

## Identity

| Item | Value |
| --- | --- |
| Frozen desktop source | `70e6855475aa55906128f8b7fd022259fbf062a4` (tree `5c2a915b6ee47e796a4cbea62aa9178c3d11725f`) |
| Platform Engine pin | `https://github.com/intgral-ai/intcad-platform` rev `a8afbe1e4edaeecb3e6331c102b0e58996a3737a` (Platform `main` with BOM PRs #29, #56 and #57 and #36, #37, #38; crate sources identical to `02b4f516`, the commit `qualification.yml` could qualify); previously PR #32 merged into Platform `main` at `e8c576e144d40e69d2875eac7c4b4da5d28adede` (tree `2efa85c766d2f8210b43e6c76f1912c423da881c`), the revision the protected release admits; previously PR #9 at `bf8988db47105666e33d29a5fad32d4d95d857db` |
| Client base | `0fd2dfc188e8dce024f98d79d246835469ff87a6` |
| Workspace members | `apps/solidcraft`, `apps/solidcraft-cli`, `crates/agent-setup`, `crates/agent-task`, `crates/agent-task-engine`, `crates/entitlement`, `crates/account-native`, `crates/client-dfm`, `crates/dfm-rules`, `crates/gpu`, `crates/mcp`, `crates/project`, `crates/render-provider`, `crates/render-resources`, `crates/space-mouse`, `crates/suspend-clock`, `crates/threedx-client`, `crates/ui-egui` |
| App package | `solidcraft` v0.1.4, `publish = false`, `[[bin]] intcad` at `src/main.rs` |
| App default features | `default = ["raytrace-cpu", "bundled-render-library", "profile"]` (unchanged) |
| CLI package | `solidcraft-cli` v0.1.4, `publish = false`, `[[bin]] intcad-cli` at `src/main.rs`; defaults `["raytrace-cpu", "profile"]` (unchanged) |
| Private render data | 216 frozen binary resources + 2 SELENE catalogs, byte-verified against the disposition intake and the frozen `library_data.rs` key map |
| Client adapter | `intcad-render-provider` implements the Platform `RenderProvider` seam over `intcad-render-resources`; wired at the imported first-window construction site |

The package versions above are for the current desktop workspace; previously built
artifacts keep their original versions. The frozen `solidcraft` package and its
five frozen local crates keep their package names, binary entry point, default
feature set and workspace lints, except that the default `bundled-render-library`
feature now selects the Client adapter instead of forwarding a removed Engine
feature. The one Engine is the Platform HTTPS pin; no path copy of
`solidcraft-engine` exists here.
`intcad-render-resources` and `intcad-render-provider` are new private Client
carriers, not frozen imports.

## Product attribution wording (INT-1501)

`PRODUCT-ATTRIBUTION.txt` is Client-authored attribution wording, not a licence
text and not a frozen intake. It is the single statement embedded by the About
dialog, the clipboard notice copy, and both `intcad-cli licences` / `licenses`
aliases. Its SHA-256 is
`43a6743df767d6507b20a18ae5c6f67b24dfcf843ddeccf396475d3301ed7b81`.

The Linux descriptions carry an equivalent statement. The product-level
`license` field in `packaging/linux/nfpm.yaml` and `project_license` element in
the AppStream template were removed rather than assigned an inferred SPDX value;
the AppStream `metadata_license` remains `CC0-1.0`. `SOURCES.tsv` records the
exact working SHA-256 of every changed active path:

- `crates/ui-egui/src/help.rs`
- `apps/solidcraft-cli/src/main.rs`
- `packaging/linux/nfpm.yaml`
- `assets/platforms/linux/ai.intgral.intcad.metainfo.xml.in`

The pre-existing Engine notice body remains verbatim under a historical
upstream heading, and the existing Assistant and WebView notices remain separate
and unchanged. This wording adds no grant and does not close the notice-rights
hold or claim a complete inventory.

The About page's embedded navigation summary `ATTRIBUTION.md` has current
working SHA-256 `dc9fe3a0fb7d2df2a70848a311d5ad5d71ea1ab9b0cdad4cb43d5f20a91e0945`.
The two new About section labels use the Client-authored pending overlay
`assets/locales/pending/int1501-about-notice-headings.json` (SHA-256
`8e4caf79a6e2c3d6ad050d57262756cada304eed0c4a3f2dbb52d8ba3e163e22`) in `en`,
`ar`, `he`, `ja`, `vi` and `zh`. No donor locale files are imported; `build.rs`
folds the overlay before compiling the catalogs.

## Account and right-rail messages (#115)

The account menu, the start page's account summary, the title-bar chip and the
right rail request 79 `account.*` and `rail.*` message ids that no restored
catalog defined. The held overlays listed in `LOCALE-ATTRIBUTION.md` stay held.
The ids are defined by the Client-authored pending overlay
`assets/locales/pending/issue115-account-and-right-rail.json` (SHA-256
`9b576f9235bc5d354e64d249648d0e741e4e5042576331f1927ab16d2479740f`) in `en` and in the
catalogs delivered complete (`ar`, `he`, `ja`, `vi` and `zh`). The strings were
written with an AI coding agent from the UI source, without the held files, and
are not yet reviewed by native speakers. Other locales fall back to English.

The Tickets view's page and its host request 139 `ui.tickets_*` ids that no
restored catalog defined either; the held `assets/locales/pending/part-tickets.json`
stays held. They are defined by the Client-authored pending overlay
`assets/locales/pending/issue115-tickets.json` (SHA-256
`535a657f9bd3f605e40e209339f82b476b24373fbb045f006e2b9147a6c35b04`) in the same six
catalogs, written the same way from the page and host source.

## Assistant messages (#123)

The Assistant (its page, panel, agents, connections, runtime, AI errors, next-step
suggestions and preferences) requests 261 `ui.agent_chat_*`, `ui.mastra_*`,
`ui.host_*`, `ui.next_step_*` and `ai.prefs.*` message ids that no restored catalog
defined; the held overlays stay held. They are defined by the Client-authored pending
overlay `assets/locales/pending/issue123-assistant.json` (SHA-256
`ddc47f6d3bc52a2224e4a9850d459be2bbf25bc976fea22ec8aeefefaa8051ce`) in the same six
catalogs, written the same way from the UI and page source, and not yet reviewed by
native speakers.

## Project panel messages (#123)

The Files panel and file tree, the DFM review, the New Project dialog, project
settings, the surface dialogs, update verification and a few preferences request 160
`ui.files_*`, `ui.dfm_*`, `new_project.*`, `project_settings.*`, `ui.fair_*`,
`ui.match_*`, `update.verification_*`, `prefs.*` and `cmd.project.*` ids that no
restored catalog defined. They are defined by the Client-authored pending overlay
`assets/locales/pending/issue123-panels.json` (SHA-256
`9708a847be837532dd49f1e81babcaa1928443e6dec71a9aaa0bafd4f9d4db06`) in the same six
catalogs, written the same way and not yet reviewed by native speakers.

The locally authored test `crates/ui-egui/tests/locale_ids.rs` fails when any of
the surfaces above (the account UI, the right rail, the Tickets view, the Assistant
and the project panels) requests an id that one of those six merged catalogs does
not define, or when a translation drops a value its English text or a page fills in.

## Work Items messages (#101)

The Work Items view requests `ui.work_items_*` ids that no restored catalog
defines; the held overlays listed in `LOCALE-ATTRIBUTION.md` stay held. They are
defined by the Client-authored pending overlays
`assets/locales/pending/work-items-{contribution,copy,definition,discard,errors,goal,guards,history,notice,preferences,project,read-only,record,requirement,shell,signed-out,snapshot}.json`
in `en` and `zh`, written with an AI coding agent from the page and host source
and not yet reviewed by native speakers. The `work-items-signed-out.json` overlay
also carries `ar`, `he`, `ja` and `vi`, for the sign-in instructions and the
stale-session sentence the page may show in those languages. Other locales fall
back to English.
The `prefs.part_tickets.*` labels live in `work-items-preferences.json`; the New
Project dialog's own `new_project.*` ids come from `issue123-panels.json`, and the
baseline step that follows it uses the `ui.work_items_baseline_*` ids in
`work-items-project.json`. The `locale_ids.rs` guard covers `account.*`, `rail.*`,
`ui.tickets_*`, the Assistant's `ui.agent_chat_*`, `ui.mastra_*`, `ui.host_*`,
`ui.next_step_*` and `ai.prefs.*`, and #143's project-panel families, so it does
not require `ui.work_items_*` or `prefs.part_tickets.*` in the complete catalogs;
the Work Items page still reads them through the reading-order lookup with the
English fallback.

`SOURCES.tsv` records the current working SHA-256 of every imported path the
Work Items change modifies, including the Tickets host, save and document paths,
the project crate's Tickets store and commands, the MCP write-hold guard and its
test, and the rebuilt Assistant page bundle and inventory.

## Per-path allowlist and deliberate exclusions

`SOURCES.tsv` records, for every imported path, the frozen source SHA-256, the working
SHA-256, the disposition and the rights basis. Files with equal hashes are byte-faithful
to `70e6855`. That includes the 216 private binary resources, the two SELENE catalogs and
the three upstream notice/licence files added by the private-resource slice.

Excluded on purpose:

- Root diagnostic `Cargo.toml`, `Cargo.lock`, `.github/`, `src/` and `tests/`: untouched
  and outside this workspace.
- Vendored third-party crates other than the four documented window and accessibility patches.
- DFM factory data and frozen fixtures are not imported here. The frozen
  first-party `crates/ui-egui` production source is imported by explicit path inventory
  (below), and the two frozen first-party agent-task crates are imported byte-for-byte in
  `crates/agent-task` and `crates/agent-task-engine`. Native account adapters and private entitlement are present,
  including the production file ledger. The standalone account contract-vector verifier and
  ten account-native test modules remain withheld; product authentication checks were not
  removed.
- All crate `tests/`, `examples/`, `test_data/`, fixtures and corpus files.
- Other font bundles are withheld. At import, the six frozen Assistant frontend files and
  their separate third-party notices were imported unchanged under the confirmed private
  scope; later bundle regeneration made `assistant.js` and `style.css` `derived` (the
  per-file truth is the `disposition` column).
- `assets/icons/app/windows/exports/solidcraft-executable.ico` (build-only Windows input).
- The 48 `height.png` maps, the other render catalogs, the SELENE native design, its
  fonts and every other referenced render payload: outside the confirmed 216 + 2
  disposition and not imported.

## Linux packaging source intake

Sixteen paths from `70e6855` were approved for private source intake only.
`SOURCES.tsv` records each frozen blob and SHA-256 and the destination SHA-256;
`ATTRIBUTION.md` carries only the relevant packaging/metadata and hicolor export
credits. At import, the 14 retained inputs were byte-exact and the two adapted scripts were
`packaging/env.sh` and `packaging/linux/package.sh`. As of 2026-12-13 the inventory records
10 of the 16 `packaging/` rows as `verbatim` and 6 as `derived`; the per-file truth is the
`disposition` column of `SOURCES.tsv`.

`packaging/linux/package.sh` is read-only preflight and **always refuses to
package** (exit 1 for valid invocations, including `--skip-build`). The desktop
root, not the enclosing diagnostic workspace, supplies its manifest and default
target paths. It lists absent or invalid inputs but does not authenticate
staged bytes. No file presence or environment flag lifts the hold; preflight
does not build, stage, run hooks or product executables, download tools, or
create `DIST`. The Agent payload, legacy Mastra workflow, and release
automation were not imported. The Agent assembly, staging and validation
entry points described below were restored on the owner's decision of
2026-12-14 (intcad-client#204).

Before enabling a producer, review and verify both real Rust executables,
`intcad` and `intcad-cli`, from the same approved desktop revision on the
historical Ubuntu 22.04 / glibc 2.35 baseline. Require a separately approved
matching bundled Agent under `usr/lib/intcad/mastra-agent`, not an agent-less
fallback. The historical Agent was only built for Linux x86_64. Require approved
tool identities before any packaging, including nfpm (historical version
`2.47.0`) and AppImage tooling; there is no trusted AppImage pin in this intake.
Use a fresh, isolated stage per invocation; never remove shared target paths.

### Private Agent construction and packaging entry points

`SOURCES.tsv` indexes all 56 separately approved private source inputs.
The scoped provenance records retain the exact frozen and destination
identities, credit and hold details:

- [Built-in Agent (24 inputs)](packaging/mastra/AGENT-SOURCE-INTAKE.md):
  standalone source and lock. Its stage, assembly, pruning and smoke entry
  points are restored to the donor bytes; the assembly script
  (`agent-package.mjs`) has since been changed to leave out `hono-openapi`
  (owner decision 2026-12-15) and is `derived`. Desktop dispatch is unchanged.
- [Agent checking skills (8 inputs)](packaging/mastra/AGENT-SKILLS-INTAKE.md):
  Eight checking files are now present. The seven existing MCP Markdown files
  are reused in place by the private construction controller.
- [Windows x64 MSI (6 inputs)](packaging/windows/SOURCE-INTAKE.md):
  installer identity and source inputs; the package entry point is held.
  `solidcraft.wxs` is now `derived`: its runtime-terms launch condition lets
  upgrades, repair and removal through, and the installer's acceptance record
  is installed only when the terms were accepted in the installer (#204).
- [Microsoft Visual C++ runtime (8 inputs)](packaging/windows/SOURCE-INTAKE.md#microsoft-visual-c-runtime-materials):
  terms, notice, licence page, payload receipt, staging helper, compliance
  record and two probes, imported verbatim under the 2026-12-14 owner decision
  (#204); no packaging entry point calls them yet. The licence page is now
  generated from the terms file by `tools/msi_licence_page.py`, and the
  compliance record describes it and the acceptance flow for MSI upgrades;
  both rows are `derived`.
- [macOS ARM64 DMG (10 inputs)](packaging/macos/PROVENANCE.md):
  app identity and disk image inputs; the package entry point is held.

The subsequent INT-1510 construction decision admits one
[offline Linux x64 controller](packages/mastra-runtime/private-linux/README.md).
It pins the two restored builder scripts and builds in a disposable
snapshot. The installer and distribution holds remain. Construction is not
approval for staging, installed execution, or redistribution.

The frozen contract remains:

- Keep the `intcad` deb/rpm name and the `intcad` and `intcad-cli` installed
  commands, `ai.intgral.intcad` desktop/MIME/AppStream/icon identity, and the
  existing metadata, installation hooks and AppRun. Use the Linux hicolor
  exports; no Windows `.ico` is required by Linux staging.
- Preserve `intcad-<version>-linux-<arch>.{AppImage,deb,rpm,tar.gz}`, its
  `.AppImage.zsync`, and the `solidcraft` and `solvecraft` legacy `.AppImage.zsync`
  aliases pointing at the Intcad image. The AppImage update selector stays
  `gh-releases-zsync|intgral-ai|intcad-releases|latest|intcad-*-linux-<arch>.AppImage.zsync`
  on the public feed; never derive it from the source repository.
- Keep `usr/share/doc/intcad` in **all** formats, including AppImage. Use the
  existing Assistant and WebView notices as `ASSISTANT-THIRD-PARTY-NOTICES.txt`
  and `WEB-VIEW-PLATFORM-NOTICES.txt`. Keep desktop attribution and vendor
  notices, the approved product/dependency licence texts and notices, and the
  Agent's `MASTRA-AGENT-THIRD-PARTY-LICENSES.txt` and
  `MASTRA-AGENT-NODE-LICENSE.txt`. The existing vendor bundle does not replace
  the product and dependency notices, which are not supplied by this intake.

Packaged-byte notice readback, the open Linux UAPI attribution hold, and all
distribution gates remain outstanding. This intake creates no artifacts.

## Frozen `solidcraft-ui-egui` production source

`crates/ui-egui` is imported from `70e6855:crates/ui-egui` by an explicit 350-path
inventory, not by a directory copy. `SOURCES.tsv` records every path with the frozen
SHA-256, the working SHA-256, the disposition and the rights basis.

| Class | Count |
| --- | ---: |
| Imported files | 350 |
| Production `.rs` | 347 (346 under `src/`, plus `build.rs`) |
| Other imported files | 3 (`Cargo.toml`, `src/blur.wgsl`, `src/update/trusted-release-key.pub`) |
| Byte-faithful to `70e6855` (as of 2026-12-13) | 291 |
| Derived changes (as of 2026-12-13) | 59 |
| Excluded frozen files | 326 (174 `tests/`, 3 `examples/`, 147 test-only `src` modules, 2 `src/test_data` files) |

The 19 import-time derived files are:

1. **Entitlement carrier routing** — 15 files (14 direct plus the grouped import in
   `agent_chat/acp_client.rs`) spell `intcad_entitlement` instead of the removed
   `solidcraft_engine::entitlement`; 100 references in total. The names and signatures
   are unchanged, so this is the same accepted private carrier the app already uses.
2. **Optional render-provider inheritance** — `src/documents.rs` adds
   `inherit_render_provider(&Session, Session)` and `fresh_session(&Session)`. The
   fresh-session helper is used for new design, new tab and prepare-open; the carrier
   helper is used by `document.import` on the `Session::opened` result and by
   `home::open_sample` on a sample copy before adoption into a nonblank active tab.
   `src/file_load.rs` uses the same fresh-session helper for the fresh open/recover/
   staged-import branches. The helper clones the host's optional `RenderProvider` when
   present and otherwise leaves the input session unchanged (these callers supply
   provider-free inputs). It does not change the
   session's design, path, saved state or undo. Close-last uses `replace_design`, and
   tab switching swaps the whole `Session`, so the on/off state survives both.
3. **Crate manifest** — `Cargo.toml` adds `publish = false`, the accepted
   `intcad-entitlement` dependency, and omits only test-only dev-dependencies. The
   imported `solidcraft-agent-task` and `solidcraft-agent-task-engine` edges are declared;
   the approved `solidcraft-mcp` crate is declared under the native target.
   No default feature or replacement production dependency was invented.

As of 2026-12-15 the inventory records 287 of the 350 frozen `crates/ui-egui` paths as
`verbatim` and 63 as `derived`. The files beyond the original 19 were changed after import
by Work Items and account work, `build.rs` and `src/update.rs` by the build-info record
(#204), and `src/update/install.rs` by the Windows installer's exit-code report (#204). The
per-file truth is the `disposition` column of
`SOURCES.tsv`; the list above remains the history of what the import itself adapted.
`tests/test_product_attribution.py`'s
`test_every_row_matches_its_file_and_disposition` checks every row's working hash, requires
every `verbatim`-family row to equal its source hash, and accepts only known dispositions.

Rights basis for these rows is the original INT-1501 migration scope: first-party Client
production source under the repository's MIT OR Apache-2.0 declaration. This records the
existing scope; it is not a new legal sign-off or a third-party clearance.

## Frozen agent-task crates

`crates/agent-task` and `crates/agent-task-engine` are imported from `70e6855` by the
same explicit per-file inventory. They are the frozen first-party contract/controller
and the headless Engine/Session/snapshot/validation ports; both retain `publish = false`.
The eight Rust source files are byte-identical to `70e6855`; the two `Cargo.toml` files
differ only by the required private `publish = false` line. No fixture, test-data,
asset, vendor crate or third-party payload is included. The in-crate unit tests use
fake ports and synthetic L-bracket geometry; focused offline runs pass 21 contract/
controller and 14 engine tests against the disposable PR #9 preflight Engine.

The complete frozen repository attribution catalog is not imported. The desktop's
`ATTRIBUTION.md` is a locally authored About-page summary of the included inputs.
Per-file source and rights records remain in `SOURCES.tsv` and the companion
attribution files. Licence texts and platform notices are separate; delivery
must be checked in the selected product artifacts.

## Native AI client configuration

`crates/agent-setup/src/lib.rs` is the frozen first-party
`crates/engine/src/agent_setup.rs`, including its self-contained unit tests.
The private crate preserves the existing `solidcraft-io` atomic writer and
`toml_edit` version line. The two native UI entry points now import this crate,
without changing the configuration logic or starting an MCP server.

## Private project storage

`intcad-project` carries the frozen project model and durable ticket store.
The ticket store uses the pinned Platform timestamp and atomic-write helpers;
the desktop owns the project model, not the Platform Engine. Project freezing
uses the previously validated factory-profile reader and the ten Rust modules
of the local `solidcraft-dfm-rules` crate. No factory profiles or frozen
fixtures are included. The original project and ticket test modules are not
part of this intake; the local regression uses newly created temporary projects.
`cargo test --offline --locked -p intcad-project` passes the durable ticket
and project-isolation regression. The separate rule suite reports 61 passes
and two failed parity tests because `tests/fixtures/catalog/v1/messages.json`
and `tests/fixtures/sink/` are outside the approved intake. The tests are
unchanged; this is not a green rule suite.

The private project/ticket handlers and typed contracts are now built in
`intcad-project`. The native UI's project lookups and existing Tickets panel
use the private store and host state. The guarded desktop command route and
native MCP have not been connected to this dispatcher; the local command
  tests do not exercise either route or prove billing and admission.

## Private DFM worker

The owner-approved `intcad-client-dfm` slice carries 14 production source
files from `db156a7d5568713a7de2cb06dd81e64ad93c5573`. It reuses the
existing private project and DFM rules and the one Platform Engine. Native
Review uses the private run store and `start_reserved` without changing
its authorization or reservation payload. Native report reads use the same
store and do not substitute the latest report for an explicit run ID.
The existing Agent runtime uses the same worker for status and cancellation.
No private DFM command is registered with the generic Engine, and the
worker and billing lifecycle have not passed desktop acceptance.

## Native MCP compile slice

The private native MCP crate carries its eight frozen production Rust files and
seven owner-approved embedded documents. The account and ticket lookups point to
private Client crates. The headless preference no longer requires a `Session`
ticket field. During this preflight, programmatic ticket and goal writes are
held locally before a call is forwarded to a peer; the private dispatcher is not
reachable from native MCP. This slice does not include reference scripts, frozen
test modules, test data, or the Mastra backend.

## Native CLI production intake

`apps/solidcraft-cli` contains the 17 production Rust portions and manifest
approved from `70e6855`. `SOURCES.tsv` records their frozen and resulting hashes.
No frozen CLI test, corpus, or example files, inline test modules, simulated account
authority, test-only save stress command, delay hook, or dev-dependencies were
imported. The existing `app_icon.rs` matches frozen blob
`c5eaa37389bb6a886b91d997440dace80eb5b20e` and is reused.

The CLI uses private Client account, entitlement, Agent Setup, and MCP crates
with the same Platform HTTPS Engine as the app. Headless MCP keeps the
origin-bound store lock and unverified budget; a bridged or automatically
switching backend has no charged authority. The existing MCP path scope and
ticket/goal write hold are not bypassed. `bench-assistant` requires AI features
already enabled and All permissions already configured in the app. It reads
both from a read-only control reply and does not set either. Two locally
authored synthetic regression tests cover this preflight and the registration
payload without a live desktop or agent.
The optional `bundled-render-library` feature attaches the existing Client
provider to CLI sessions without enabling it by default.

Ordinary local validation uses the Platform port. Controlled CLI DFM is held:
the pin has no `ValidationPort::refuse_claimed` or `run_claimed_settled` to
preserve the frozen settlement path. `validate submit` and `validate skill`
refuse a DFM-bearing profile before opening a worker or requesting authority.
The CLI uses only the private DFM queue identity and overlap check, not its
runner or dispatcher; validation rejects private queue paths and stores with
legacy controlled-run markers. The product app and root diagnostic are unchanged.

## Window and accessibility vendor patches (imported)

The frozen app's `[patch.crates-io]` block names four third-party crates. They are now
imported from `70e6855:vendor/` byte-for-byte, and `desktop/Cargo.toml` carries the
desktop-only patch block. `vendor/PROVENANCE.md` records the exact published revisions,
checksums and licences; `vendor/PROVENANCE.tsv` records every retained file.

| Crate | Frozen version | Frozen files | Files with local deltas | Licence |
| --- | --- | ---: | ---: | --- |
| `egui-wgpu` | 0.36.2 | 11 | 5 (`Cargo.toml`, `src/lib.rs`, `src/renderer.rs`, `src/setup.rs`, `src/winit.rs`) | MIT + Apache-2.0 |
| `egui-winit` | 0.36.2 | 9 | 1 (`src/lib.rs`) | MIT + Apache-2.0 |
| `winit` | 0.30.13 | 194 | 7 + 1 new (`Cargo.toml`, `src/event.rs`, Wayland gesture wiring and changelog, `src/platform_impl/linux/x11/event_processor.rs`, new `pointer_gesture.rs`) | Apache-2.0 |
| `accesskit_macos` | 0.26.3 | 16 | 2 (`Cargo.toml`, `src/subclass.rs`) | MIT + Apache-2.0 + Chromium BSD (licence texts added) |

Provenance was verified against the official crates.io archives and their canonical
tags:

- `egui-winit`/`egui-wgpu` 0.36.2: checksums
  `98466000559d66ba4db786a30448b01483946add4188e7f10f522a27b4fb89cc` and
  `5cef1f6d1bba40b09a4d0d62cb822b81030922cfbf65c5373398c3a3caafc5bd`;
  emilk/egui tag `0.36.2`, commit `49682f8baa058bf49e011035cfbd6e825f88a5ef`.
- `winit` 0.30.13: checksum
  `a6755fa58a9f8350bd1e472d4c3fcc25f824ec358933bba33306d0b63df5978d`;
  rust-windowing/winit tag `v0.30.13`, commit
  `e9809ef54b18499bb4f2cac945719ecc2a61061b`.
- `accesskit_macos` 0.26.3: checksum
  `ce02dc63b43f0c9296af9ac946312a2dc8814427d7a64d2d600971dac55b6076`;
  AccessKit tag `accesskit_macos-v0.26.3`, commit
  `c88605b96d04431f9c3c792464a0f2f253480e94`. The backported `subclass.rs` and four
  `tests/integration/` files are from 0.27.2, tag `accesskit_macos-v0.27.2`, commit
  `f3026222559c7f5f46d8f25cb7404de68eb149f0`; those tests are byte-identical.

All five archives are non-yanked and their archive SHA-256 equals the public index
`cksum`; `.cargo_vcs_info.json` names the peeled commit. The `egui` crate archives
carry no licence files; the frozen MIT/Apache texts were checked against the `0.36.2`
tag. The `accesskit_macos` 0.26.3 archive and frozen vendor tree carried none, so the
exact MIT, Apache and Chromium BSD texts from the 0.26.3 tag were added (identical at
0.27.2). `src/node.rs` is derived from Chromium and names `LICENSE.chromium`. No
separate upstream NOTICE or COPYING file exists.

The explicit-embedded-attribution scan also found the winit keyboard W3C notice,
the objc2 copied/derived helpers, the softbuffer-adapted web-cursor snippet, the
Rust-std `dur2timeout` snippet, the Druid `get_location` mapping, and the egui-wgpu
shader attribution. Their exact upstream texts and origin traces are in
`vendor/notices/`, and the user-viewable generated bundle is `NOTICE-BUNDLE.md`, verified
by `tools/verify_vendor_notices.py` (27 fixed-order entries). The shader attribution
carries no separate upstream licence text and remains an open clearance note. The
Linux UAPI keycode mapping row is **held**: winit does not pin the kernel revision,
and the header is GPL-2.0-only WITH Linux-syscall-note; the precise missing evidence
is recorded in `vendor/notices/linux-uapi-keycodes-OPEN-ROW.txt`. Packaging
responsibility remains open until the actual artifact is read back; no macOS run is
claimed.

One winit delta is not described by the frozen `vendor/README.md`:
`src/platform_impl/linux/x11/event_processor.rs` clears the window-local cursor cache on
`CursorLeft`, the first-party patch `91faa47147b896c820e3f2345cb6b4ceec683594`
(INT-1497). It is recorded in `vendor/PROVENANCE.md`; the frozen file bytes are retained.
The other deltas match the frozen README, including the inline gesture tests in
`pointer_gesture.rs` and the 0.27.2 `accesskit_macos` integration tests. Examples and
external test targets that the frozen README says were dropped remain absent.

The vendor tree is a third-party exception to the first-party path inventory; its
per-file record is `vendor/PROVENANCE.tsv`, not `SOURCES.tsv`. Restoring the registry
versions without these patches would change window, rendering and macOS accessibility
behaviour, so the frozen patched crates are used.

## Manifest adjustments from the frozen app

`apps/solidcraft/Cargo.toml` differs from `70e6855` by:

1. retaining the native account dependency, adding private `intcad-entitlement`, and
   restoring `solidcraft-ui-egui` as a workspace path dependency;
2. restoring the frozen `eframe`, `egui-winit` and `winit` target dependencies with
   their frozen feature sets and OS scopes: `eframe` adds `default_fonts`, `wgpu`,
   `accesskit`, `wayland`, `x11` and `links`; `egui-winit = "=0.36.2"` applies to
   Windows, Linux and macOS; `winit = "0.30"` with `x11` applies to non-macOS Unix.
   The four frozen `[patch.crates-io]` window/accessibility crates are imported under
   `vendor/` (see the section above), so the patch block in `desktop/Cargo.toml`
   resolves these edges to the retained frozen sources;
3. adding the optional `intcad-render-provider` dependency and redefining the default
   `bundled-render-library` feature as `["dep:intcad-render-provider"]`. The old
   forwarding to `solidcraft-engine/bundled-render-library` is removed because the
   replaced Engine has no such feature; the default set still includes the functional
   render pack, now supplied by the Client.
4. adding comments documenting the render-provider change and the restored window edges.

The package identity, `[[bin]]`, `[features]` default set, lints and every remaining
dependency are unchanged. `crates/gpu/Cargo.toml` additionally gets `publish = false`
and its test-only `[dev-dependencies]` block is withheld; it has no legacy
`bundled-render-library` reference in this partial candidate. `crates/space-mouse/Cargo.toml`
gets `publish = false`. `crates/suspend-clock` and `crates/threedx-client` already carried
`publish = false`; they are imported verbatim. Every local crate in this workspace is
private (`publish = false`).

## Private render-resource slice

`assets/render/` contains exactly the 216 binary resources and two SELENE catalogs
confirmed by `render-intake/DISPOSITION.md`; `assets/render/PRIVATE-RESOURCES.tsv` pins
each authoring path, frozen key, SHA-256, Git blob id and rights, and
`assets/render/notices/` carries the upstream notice and licence texts. No Platform
source is copied, and no other held payload is imported.

`tools/import_private_render_resources.py --check` re-verifies the pinned intake SHA-256,
every source blob digest, the frozen `library_data.rs` key/digest map, the two catalog
blob ids and Platform absence before writing. `crates/render-resources` (package
`intcad-render-resources`, `publish = false`) embeds the verified bytes and exposes a
bounded exact-key reader, cheap key-only `has_asset`/`asset_bytes`, and the two catalog
kinds with their frozen manifest digests. `crates/render-provider` (package
`intcad-render-provider`, `publish = false`) implements the Platform `RenderProvider`
seam over that table (catalog, borrowed-byte asset, cheap `has_asset`) and is the
default `bundled-render-library` dependency of `apps/solidcraft`. The imported
first-window site in `main.rs` attaches it; the new/open UI sites inherit it through
`documents::fresh_session` (`CLIENT-RENDER-LIFECYCLE.md`). The frozen/default vs Platform
comparison, the public-loader analysis and the seam the Platform candidate now implements
are in `PRIVATE-RENDER-RESOURCES.md`.

## Unresolved imports/deps (documented, not hidden)

- The frozen first-party UI crate is present and the app imports it. The two frozen
  first-party agent-task crates are imported byte-for-byte and checked headlessly against
  the one Platform Engine. Account paths consume `intcad_entitlement` in both crates.
  The control-server ticket preference lookup uses the private project crate.
  The UI's Review and Agent worker calls now use the private DFM crate.
- The six `src/assistant_web.rs` embedded paths and the Windows executable icon
  are present. Windows compilation has not been verified here.
- The desktop lock resolves the vendored window crates and non-yanked
  `async-executor 1.14.1` and `clipboard-win 5.4.3`. Earlier preflights using
  historical lock seeds are not evidence for this candidate.

The default `bundled-render-library` feature selects the private Client adapter.
The separate shipping candidate retains Platform `61361013`, which does not
provide the `RenderProvider` seam. This isolated local successor pins the merged
PR #9 commit in place of the disposable preflight revision `cc7a454b9aa710b27004547a5cf2a5b61cca5844`.
It does not change the shipping candidate's pin or the root diagnostic, and is
not Platform qualification. The render-resource and lifecycle notes describe
earlier harnesses and do not specify this workspace's pin.

## Verification contract

From this directory:

```sh
cargo check --offline --locked -p solidcraft --bin intcad
```

The isolated lock contains one Engine at the merged pin. The default `intcad`
check passed on Linux with the merged pin. This is a compile check, not a link,
window launch, or DFM runtime result.
The earlier PR #9 preflight passed this check and
`cargo test --offline --locked -p intcad-agent-setup` (13 tests using temporary
files). Those historical results do not verify the merged pin.

The private resource slice has its own offline checks that do not resolve this
workspace:

```sh
python3 tools/import_private_render_resources.py --source-repo <frozen repo> \
  --intake <sibling render-intake/pack-intake.tsv> --platform-checkout <pin> --check
cd ../../evidence-render-reader/runner && cargo test --offline
```

Expected: 216 source digests match the pinned intake, and 13 scoped resource
crate tests pass. The adapter's 4 unit tests and the 7 real-pack Session command tests
run in `../evidence-integration/` against the local Platform candidate.

The root diagnostic build, smoke, `--self-test-save-reopen` and `cargo test` remain the
protected verification and are recorded in the sibling evidence directory on the same
Client commit. This candidate does not change them.
