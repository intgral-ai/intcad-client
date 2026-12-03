# Private render resources: implemented slice and required Engine interface

Status: **private Client data slice implemented, adapted through the Platform
`RenderProvider` seam, and wired at the imported first-window startup source; not a
desktop acceptance.** The adapter is validated against the local unpublished Platform
candidate (`cc7a454`), while the shipping desktop keeps the published `61361013` pin,
so the default build still cannot consume the bytes until that revision is published.
The withheld UI tab/open/close sites are specified in `CLIENT-RENDER-LIFECYCLE.md`.
This document records what was copied, what is verified, and how the frozen behaviour
compares with the pinned Platform.

No Platform source was copied or edited. No public export, feature flip, reduced
build, lock file, packaging, signing, push or external operation was performed.

## Authorised inputs (unchanged)

The user confirmed the exact 216 binary resources and two SELENE catalogs for private
`intcad-client` desktop distribution. Identity is pinned by the sibling
`render-intake/DISPOSITION.md` and `render-intake/pack-intake.tsv` (SHA-256
`e9ab998d246e8847e5eb5a453e16097c55848594d3cca4e3089736ac67e5b89a`).

| Group | Count | Frozen paths |
| --- | ---: | --- |
| HDR environments | 24 | `assets/render/starter/environments/exports/*.hdr` |
| Surface maps | 192 | `assets/render/starter/materials/exports/SURF-NNN/{base_color,normal_open_gl,roughness,metallic}.png` |
| SELENE catalogs | 2 | `assets/render/selene/materials/appearance-pack.json`, `assets/render/selene/scenes/shots.json` |

The 48 `height.png` maps, the other render catalogs, the SELENE native design, fonts
and every other referenced payload are deliberately absent. The source rows are in
`desktop/SOURCES.tsv`; per-asset keys, SHA-256 values, Git blob ids and rights are in
`desktop/assets/render/PRIVATE-RESOURCES.tsv`.

## What is implemented

1. `desktop/tools/import_private_render_resources.py` re-reads the frozen source from
   commit `70e6855475aa55906128f8b7fd022259fbf062a4` and, before writing anything:
   - checks the intake file's pinned SHA-256 and that it has exactly 216 rows;
   - checks every source blob's SHA-256 against the intake row;
   - parses the frozen `library_data.rs` `asset` map and requires the same 216 paths,
     keys and published digests;
   - checks the two SELENE catalog Git blob ids (`8d01c248…` and `e3296419…`) and
     validates their JSON;
   - checks that the Platform pin does not already contain any of the 216 paths;
   - refuses a destination tree containing unexpected files.
2. The 216 resources and two catalogs are byte-verbatim under
   `desktop/assets/render/` (10,703,966 resource bytes plus 208,686 catalog bytes).
3. Associated upstream notices are carried verbatim at
   `desktop/assets/render/notices/{NOTICE,LICENSE-MIT,LICENSE-APACHE}` and summarised in
   `desktop/assets/render/PRIVATE-NOTICE.md`. The SELENE `UFL.txt` is not copied because
   it covers fonts in the separately pinned native design, which is not imported.
4. `desktop/crates/render-resources/src/generated.rs` embeds the same 216 frozen keys
   and digests plus the two catalog kinds, generated from the frozen map rather than
   retyped. `intcad-render-resources` exposes a bounded `read`/`asset`/`selene_catalog`
   API plus the cheap `has_asset`/`asset_bytes` and `catalog` (bytes + frozen manifest
   digest) accessors the adapter uses. `publish = false`.
5. `desktop/crates/render-provider` (package `intcad-render-provider`,
   `publish = false`) implements `solidcraft_engine::render_provider::RenderProvider`:
   `catalog` supplies only the two SELENE kinds (other kinds return `None` for the
   public fallback), `asset` returns borrowed embedded bytes for an exact key, and
   `has_asset` is a key-only check with no load/copy/hash/decode. `attach(session)` is
   the Client boundary helper. It is the default `bundled-render-library` dependency of
   the app, and `apps/solidcraft/src/main.rs` attaches it at the first-window construction.
6. Tests in the resource crate verify exact key shape (24 HDR + 192 textures, unique),
   every asset's exact length and digest, the frozen Engine bounds, path-like/unlisted
   key refusal, catalog digest bounds, cheap/borrowed access and that only the two
   authorised catalogs exist. The adapter adds unit coverage for catalog delegation,
   the four distinct selected maps and key-only refusal.
7. The scoped harnesses compile and test the crates without resolving the full desktop
   workspace: `../../evidence-render-reader/runner` for the resource crate, and
   `../evidence-integration/` for the adapter and real Session commands.

The data carrier and adapter now feed the Engine's keyed library commands. The raw
file-path route is still not used, and the shipping pin boundary below is unchanged.

## Frozen/default behaviour vs the pinned Platform

| Surface | Frozen desktop source `70e6855` | Pinned Platform `61361013` |
| --- | --- | --- |
| Engine feature | `bundled-render-library = []` (`crates/engine/Cargo.toml:14`) | feature removed; the replacement is the per-session `RenderProvider` seam in the local candidate `cc7a454` |
| App default | `["raytrace-cpu", "bundled-render-library", "profile"]` | default kept; `bundled-render-library` now selects the Client adapter instead of forwarding the removed Engine feature |
| `require_bundled` / provider | returns `Ok` only when the feature is on; otherwise a real refusal (`crates/engine/src/cmd/render/library.rs:305`) | the pinned `61361013` still errors; the local candidate consults `Session::render_provider()` and only the Client adapter supplies the bytes |
| `asset_bytes` | private; feature-gated data path, digest and 2 MiB/16 MiB bounds (`library.rs:312`) | private; calls `require_bundled` and therefore always errors before data lookup (`library.rs:296`) |
| `library_data::asset` | private; 216 keys map to embedded bytes and published digests (`library_data.rs:25`) | private; returns `None` for every key (`library_data.rs:24`) |
| SELENE catalogs | private; real 48-item appearance pack and 12-item shots catalog (`library_data.rs:15-16`) | private; both hard-coded to `{"items":[]}` (`library_data.rs:15-16`) |
| Public surface | none for these tables | none for these tables; both `mod library` and `mod library_data` are private (`crates/engine/src/cmd/render.rs:17-18`) |

The published pin cannot reproduce the frozen default behaviour. The default desktop
check previously stopped at the resolver feature error (`../../evidence/05-desktop-check.stderr.log`);
that forwarding is now reconciled, and the current offline check stops at a cached
yanked transitive instead. The bytes are consumed only against the local candidate
`cc7a454` in `../evidence-integration/`; the shipping pin is unchanged.

## Does the public generic loader suffice?

Only for raw files, not for the built-in keyed library.

- `solidcraft_io::vfs::read(path, max)` is public (`crates/io/src/vfs.rs:16,99`). It is
  used by explicit scoped HDR capture (`resources.rs:46`,
  `render.hdr.inspect` / `render.settings.capture_hdr`) and by runtime texture
  overrides: `textures.rs:54-60` treats any non-`builtin://` source as a bounded local
  file read. A path can therefore carry a private HDR or PNG into a concrete render
  request without copying Platform source.
- That path does **not** expose the keyed built-in catalog. `render.library.preview`
  (`library.rs:272-307`), `render.library.environment.apply` via `hdr_resource`
  (`library.rs:331`), and `render.library.surface.bind` through `prepare_surface` +
  `texture_bytes` (`library.rs:502`, `surface_bindings.rs:130`) use the private
  `asset_bytes` path. `render.library.appearance.apply` and the SELENE
  `list`/`describe` records use the private `library_data` catalogs. Runtime texture
  overrides are a different workflow from persistent authored surface bindings, and
  the two SELENE catalogs have no public registration path at all.

So a file-packaging route can supply raw HDR/texture bytes to explicit render calls,
but it cannot make the frozen built-in library commands behave as they did, and it does
not carry the two catalog kinds. Wiring that route would change product call sites
(including the withheld UI carrier) and packaging, and still would not reproduce the
library semantics. The keyed slice is therefore wired through the Platform seam, not
through file paths.

## Platform seam supplied by the local candidate

The local Platform candidate `cc7a454` provides the one public, bounded seam this slice
needs; no Platform file was edited by this Client work:

- `crates/engine/src/render_provider.rs`: `RenderProvider` with
  `catalog(kind) -> Result<Option<(&'static [u8], &'static str)>, String>`,
  `asset(key) -> Result<Option<&'static [u8]>, String>` and a cheap `has_asset(key)`.
- `crates/engine/src/lib.rs`: `Session::with_render_provider(Arc<dyn RenderProvider>)`,
  `Session::render_provider()`, and `replace_design`/`scratch` retention semantics.
- `crates/engine/src/cmd/render/library.rs`: the library commands now consult the
  session provider, validate size/digest on the borrowed bytes and refuse invalid
  supplied data without a public fallback. The private `mod library`/`mod library_data`
  modules stay private.

The Client adapter implements that trait from `intcad-render-resources`, keeping the
key/digest table private, and attaches it at session construction
(`intcad_render_provider::attach`). No bytes are exported publicly, and no compiled
feature decides availability.

The shipping manifests keep the published `61361013` pin because `cc7a454` is
unpublished; the local harness resolves it through a test-only `[patch]` path
override. That publish-and-bump is the next blocker.

## Reproduction

```sh
# Verify only (no writes):
python3 desktop/tools/import_private_render_resources.py \
  --source-repo /home/hyjing/Code/intgral/intcad \
  --intake /home/hyjing/Code/.superpowers/sdd/2026-12-03-int-1501-desktop-separated/render-intake/pack-intake.tsv \
  --platform-checkout ~/.cargo/git/checkouts/intcad-platform-8294e6339660c5b2/6136101 \
  --check

# Scoped unit tests without resolving the desktop workspace:
cd ../../evidence-render-reader/runner && cargo test --offline

# Adapter + real Session commands against the local Platform candidate (test-only):
cd ../evidence-integration && cargo test --offline
```

Expected: the verifier reports 216 assets and 2 catalogs, all source digests matching
the pinned intake; the resource crate passes 13/13; the adapter passes 4/4 and the
real-pack Session command harness passes 7/7.

## Unchanged boundaries

- The root diagnostic package, lock, CI and sources are untouched.
- The desktop app's default feature set keeps `bundled-render-library`; it now selects
  the Client adapter instead of a removed Engine feature. The offline default check's
  first diagnostic is the cached yanked `async-executor`, then the unpublished
  `RenderProvider` pin.
- No `desktop/Cargo.lock` is generated because the real desktop manifests still do not
  resolve offline (withheld UI deps and the cached yanked transitive).
- No Platform source is copied or edited. The shipping manifests keep the published
  `61361013` pin; only the test-only harness resolves the local candidate `cc7a454`.
