# Desktop-separated partial candidate (INT-1501)

Status: **partial, source-only candidate. Not a runnable product and not desktop
acceptance.** This directory is a second Cargo workspace that carries the real frozen
`solidcraft` desktop package (`[[bin]] intcad`), a per-path allowlist of first-party
production source from the frozen desktop, and a tested private render-resource data
slice that now has a Client `RenderProvider` adapter and a source-level first-window
startup attachment. The withheld UI tab/open/close sites are specified, not applied.
It does not replace the protected root diagnostic package, and it does not claim that
the desktop can be built, run or exercised through its own UI here.

## Identity

| Item | Value |
| --- | --- |
| Frozen desktop source | `70e6855475aa55906128f8b7fd022259fbf062a4` (tree `5c2a915b6ee47e796a4cbea62aa9178c3d11725f`) |
| Platform Engine pin | `https://github.com/intgral-ai/intcad-platform` rev `61361013f9461f6731cb732ecdc1af85fad4598d` |
| Client base | `0fd2dfc188e8dce024f98d79d246835469ff87a6` |
| Workspace members | `apps/solidcraft`, `crates/gpu`, `crates/render-resources`, `crates/space-mouse`, `crates/suspend-clock`, `crates/threedx-client` |
| App package | `solidcraft` v0.1.3, `publish = false`, `[[bin]] intcad` at `src/main.rs` |
| App default features | `default = ["raytrace-cpu", "bundled-render-library", "profile"]` (unchanged) |
| Private render data | 216 frozen binary resources + 2 SELENE catalogs, byte-verified against the disposition intake and the frozen `library_data.rs` key map |
| Client adapter | `intcad-render-provider` implements the Platform `RenderProvider` seam over `intcad-render-resources`; wired at the imported first-window construction site |

The frozen `solidcraft` package and its five frozen local crates keep their package
names, versions, binary entry point, default feature set and workspace lints, except
that the default `bundled-render-library` feature now selects the Client adapter
instead of forwarding a removed Engine feature. The one Engine is the Platform HTTPS
pin; no path copy of `solidcraft-engine` exists here.
`intcad-render-resources` and `intcad-render-provider` are new private Client
carriers, not frozen imports.

## Per-path allowlist and deliberate exclusions

`SOURCES.tsv` records, for every imported path, the frozen source SHA-256, the working
SHA-256, the disposition and the rights basis. Files with equal hashes are byte-faithful
to `70e6855`. That includes the 216 private binary resources, the two SELENE catalogs and
the three upstream notice/licence files added by the private-resource slice.

Excluded on purpose:

- Root diagnostic `Cargo.toml`, `Cargo.lock`, `.github/`, `src/` and `tests/`: untouched
  and outside this workspace.
- `vendor/`: the candidate does not copy vendored third-party crates. Consequently the
  offline registry cache must supply the third-party graph; crates absent from that cache
  are withheld below rather than vendored.
- `crates/account-native`, `crates/ui-egui` and `crates/mcp`: consumers of
  entitlement/tickets APIs whose disposition is still pending. The frozen app still has
  `mod account` and imports `solidcraft_ui_egui`; those imports are unresolved here.
- `crates/client-dfm`, `crates/entitlement`, `crates/dfm-rules`, `packages/*` and ticket
  carriers: not imported. No private DFM/entitlement carrier is added.
- All crate `tests/`, `examples/`, `test_data/`, fixtures and corpus files.
- The seven `packages/assistant-web/dist` assets embedded by `src/assistant_web.rs`, the
  Windows executable icon used only by `build.rs`, and font bundles: withheld pending
  explicit asset disposition. Their `include_bytes!` paths are unresolved here.
- `assets/icons/app/windows/exports/solidcraft-executable.ico` (build-only Windows input).
- The 48 `height.png` maps, the other render catalogs, the SELENE native design, its
  fonts and every other referenced render payload: outside the confirmed 216 + 2
  disposition and not imported.

## Manifest adjustments from the frozen app

`apps/solidcraft/Cargo.toml` differs from `70e6855` by:

1. removing the withheld `solidcraft-account-native` and `solidcraft-ui-egui`
   dependencies;
2. removing `eframe` and the `egui-winit` target dependency, and removing the direct
   `winit` target dependency, because `eframe`/`egui-winit`/`winit` are absent from the
   offline registry cache and this candidate may not use `vendor/`;
3. adding the optional `intcad-render-provider` dependency and redefining the default
   `bundled-render-library` feature as `["dep:intcad-render-provider"]`. The old
   forwarding to `solidcraft-engine/bundled-render-library` is removed because the
   replaced Engine has no such feature; the default set still includes the functional
   render pack, now supplied by the Client.
4. adding comments documenting those withholdings.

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
first-window site in `main.rs` attaches it; the withheld UI lifecycle sites are
specified in `CLIENT-RENDER-LIFECYCLE.md`. The frozen/default vs Platform comparison,
the public-loader analysis and the seam the Platform candidate now implements are in
`PRIVATE-RENDER-RESOURCES.md`.

## Unresolved imports/deps (documented, not hidden)

- `src/main.rs` imports `solidcraft_ui_egui::{Services, SolveApp}`; `src/account.rs`,
  `src/control_server.rs` and `src/assistant_web.rs` use account/entitlement/ticket
  surfaces. `solidcraft-ui-egui` and `solidcraft-account-native` are withheld.
- The frozen source uses `solidcraft_engine::entitlement`,
  `solidcraft_engine::project::tickets`, `Session::tickets` and other Engine modules that
  the pinned published Platform `61361013` does not carry. Those are Platform/owner
  dispositions, not patched or stubbed here.
- `src/assistant_web.rs` embeds seven `packages/assistant-web/dist` assets that are not
  imported. `build.rs` references the Windows icon that is not imported.
- `src/main.rs` and the Linux paths use `eframe`, `egui-winit`, `winit` and related
  windowing crates that are withheld from the manifest.

The legacy Engine-feature forwarding is reconciled: the default `bundled-render-library`
no longer asks `solidcraft-engine` for a feature the pinned Engine does not have. The
real desktop default check now stops earlier in this offline environment, at a cached
yanked transitive (`async-executor 1.14.0`, required by the withheld Linux `zbus` path),
so no lock is written. The next code blocker after that is that the published Engine
`61361013` does not carry the `RenderProvider` seam the Client adapter needs; the local
integration harness proves the adapter and the real Session commands against the
unpublished candidate `cc7a454`. No fake HTTPS pin, path Engine or artificial feature is
committed to hide either blocker.

## Verification contract

From this directory:

```sh
cargo check --offline --locked -p solidcraft --bin intcad
```

Expected in this offline cache (exit 101, no lock written; the old Engine-feature
diagnostic is gone):

```text
error: failed to select a version for the requirement `async-executor = "^1.11.0"`
  version 1.14.0 is yanked
  ...
  ... required by package `zbus v5.19.0`
```

That is a withheld Linux dependency-cache limitation, not the render change. A check
with network access or a refreshed cache would instead reach the next code blocker: the
published Engine pin has no `render_provider` module. The Client adapter is validated
against the unpublished candidate only through the local harness described in
`../evidence-integration/README.md`; the shipping manifests keep the published
`61361013` pin.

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
