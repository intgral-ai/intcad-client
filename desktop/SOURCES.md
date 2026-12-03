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
- `crates/ui-egui`, `crates/mcp`, ticket carriers, and private DFM/rules are not yet imported here. Native account adapters and private entitlement are present, including the production file ledger. The standalone account contract-vector verifier and ten account-native test modules remain withheld; product authentication checks were not removed.
- All crate `tests/`, `examples/`, `test_data/`, fixtures and corpus files.
- Other font bundles are withheld. The six frozen Assistant frontend files and
  their separate third-party notices are imported unchanged under the confirmed private scope.
- `assets/icons/app/windows/exports/solidcraft-executable.ico` (build-only Windows input).
- The 48 `height.png` maps, the other render catalogs, the SELENE native design, its
  fonts and every other referenced render payload: outside the confirmed 216 + 2
  disposition and not imported.

## Window and accessibility vendor patches (investigated, not imported)

The frozen app's `[patch.crates-io]` block names four third-party crates. They were
investigated from the frozen per-file provenance (`70e6855:vendor/` and
`vendor/README.md`) and the official Cargo cache, and none is imported here.

| Crate | Frozen version | Frozen files | Files with `SolidCraft:` changes | Licence in vendor tree |
| --- | --- | ---: | ---: | --- |
| `egui-wgpu` | 0.36.2 | 11 | 4 (`src/lib.rs`, `src/renderer.rs`, `src/setup.rs`, `src/winit.rs`) | MIT + Apache-2.0 |
| `egui-winit` | 0.36.2 | 9 | 1 (`src/lib.rs`) | MIT + Apache-2.0 |
| `winit` | 0.30.13 | 194 | 7 (`Cargo.toml`, `src/event.rs`, the Wayland gesture wiring and its changelog) | Apache-2.0 |
| `accesskit_macos` | 0.26.3 | 16 | 2 (`Cargo.toml`, `src/subclass.rs`) | **no licence file**; `Cargo.toml` names MIT OR Apache-2.0 |

Every crate keeps its upstream `Cargo.toml.orig`, and `vendor/README.md` states the
upstream source and each local change. The official Cargo cache contains none of the
four package archives (and no index entries for `egui-winit`, `egui-wgpu` or `winit`),
so their provenance cannot be byte-verified against a downloaded crates.io artifact
offline. `accesskit_macos` also has no notice/licence file in the frozen vendor copy.

They stay excluded: `vendor/` is outside the per-path allowlist, and no separate
third-party clearance/notice disposition covers them. Restoring only the registry
references without these patches would be behaviorally different (MSAA and surface/
device-loss handling, file-only Paste, Wayland pinch/rotation, macOS KVO subclassing),
so this candidate does not claim equivalence to the frozen window.

With the three app edges restored, offline resolution stops at the first absent crate,
`winit` (`no matching package named 'winit' found`). A disposable preflight supplied the
four frozen vendor copies read-only, the Platform PR #9 head and historical
`async-executor`/`clipboard-win` lock entries; it compiled `winit`, `egui-winit`,
`egui-wgpu`, `eframe` and the Platform Engine, then reached only the withheld
`solidcraft_ui_egui` imports plus the out-of-scope `solidcraft_engine::project` ticket
call. No product lock was written.

## Manifest adjustments from the frozen app

`apps/solidcraft/Cargo.toml` differs from `70e6855` by:

1. retaining the native account dependency, adding private `intcad-entitlement`, and withholding `solidcraft-ui-egui`;
2. restoring the frozen `eframe`, `egui-winit` and `winit` target dependencies with
   their frozen feature sets and OS scopes: `eframe` adds `default_fonts`, `wgpu`,
   `accesskit`, `wayland`, `x11` and `links`; `egui-winit = "=0.36.2"` applies to
   Windows, Linux and macOS; `winit = "0.30"` with `x11` applies to non-macOS Unix.
   The four frozen `[patch.crates-io]` window/accessibility crates are not imported
   (see the section above), so the edges are declared but the offline cache cannot
   resolve them;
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
first-window site in `main.rs` attaches it; the withheld UI lifecycle sites are
specified in `CLIENT-RENDER-LIFECYCLE.md`. The frozen/default vs Platform comparison,
the public-loader analysis and the seam the Platform candidate now implements are in
`PRIVATE-RENDER-RESOURCES.md`.

## Unresolved imports/deps (documented, not hidden)

- `src/main.rs` imports `solidcraft_ui_egui::{Services, SolveApp}`; the UI crate is absent. Account paths now consume `intcad_entitlement`. The frozen ticket call in `control_server.rs` is separately unresolved; the Platform Engine does not provide the product ticket module.
- The six `src/assistant_web.rs` embedded paths now resolve. `build.rs` still
  references the Windows icon that is not imported.
- `src/main.rs` and the Linux paths again declare `eframe`, `egui-winit` and `winit`,
  but the four frozen patched window/accessibility crates are absent from the offline
  registry cache and `vendor/` is not imported; resolution stops first at `winit`.

The legacy Engine-feature forwarding is reconciled: the default `bundled-render-library`
no longer asks `solidcraft-engine` for a feature the pinned Engine does not have. In this
offline environment the real desktop default check stops even earlier, at the absent
`winit` package, so no lock is written. Once the four vendor crates are supplied, the
next resolution-only limit is the cached yanked `async-executor 1.14.0` (Linux `zbus`) and
`clipboard-win 5.4.1` (`egui-winit`'s `arboard`); both were seeded only in a disposable
preflight. The next code blocker is the published Engine `61361013`, which carries neither
the `RenderProvider` seam the Client adapter needs nor the out-of-scope
`solidcraft_engine::project` ticket module. The local integration harness proves the
adapter and the real Session commands against the unpublished candidate `cc7a454`.
No fake HTTPS pin, path Engine or artificial feature is committed to hide any of these
blockers.

## Verification contract

From this directory:

```sh
cargo check --offline --locked -p solidcraft --bin intcad
```

Expected in this offline cache (exit 101, no lock written):

```text
error: no matching package named `winit` found
location searched: crates.io index
required by package `solidcraft v0.1.3`
```

That is the withheld window-vendor limitation described above, not the render change.
Supplying the four frozen vendor copies still meets the cached yanked
`async-executor 1.14.0` and `clipboard-win 5.4.1` entries before any build; those were
seeded only in the disposable preflight. With both supplied, the build compiles the
window graph and stops at the withheld `solidcraft_ui_egui` carrier and the
out-of-scope `solidcraft_engine::project` ticket call. The Client adapter is validated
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
