# Private render resources: implemented slice and required Engine interface

Status: **private Client data slice implemented and tested; not wired to the desktop
Engine.** This document records what was copied, what is verified, how the frozen
behaviour compares with the pinned Platform, and the exact Platform interface that
would be required before the existing built-in catalog commands could consume these
bytes.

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
   API. `publish = false`; the crate is not a dependency of the app.
5. Tests in the crate verify exact key shape (24 HDR + 192 textures, unique), every
   asset's exact length and digest, the frozen Engine bounds, path-like/unlisted key
   refusal, catalog digest bounds, and that only the two authorised catalogs exist.
6. The scoped harness at `../../evidence-render-reader/runner` compiles the crate without
   resolving the desktop workspace; the latest run is `../../evidence-render-reader/private-slice-green.log`.

This is a data carrier with passing admission tests. It does **not** claim that the
desktop's render commands consume the bytes; the raw file-path route above is not
implemented here, and the built-in catalog path requires the interface below.

## Frozen/default behaviour vs the pinned Platform

| Surface | Frozen desktop source `70e6855` | Pinned Platform `61361013` |
| --- | --- | --- |
| Engine feature | `bundled-render-library = []` (`crates/engine/Cargo.toml:14`) | feature absent; available: `default, param-audit, profile, raytrace-cpu, solver-profiling` |
| App default | `["raytrace-cpu", "bundled-render-library", "profile"]` | unchanged in the desktop workspace; resolution fails because the pin lacks the feature |
| `require_bundled` | returns `Ok` only when the feature is on; otherwise a real refusal (`crates/engine/src/cmd/render/library.rs:305`) | unconditional error `"this build does not include the optional binary texture/HDR pack"` (`library.rs:292`) |
| `asset_bytes` | private; feature-gated data path, digest and 2 MiB/16 MiB bounds (`library.rs:312`) | private; calls `require_bundled` and therefore always errors before data lookup (`library.rs:296`) |
| `library_data::asset` | private; 216 keys map to embedded bytes and published digests (`library_data.rs:25`) | private; returns `None` for every key (`library_data.rs:24`) |
| SELENE catalogs | private; real 48-item appearance pack and 12-item shots catalog (`library_data.rs:15-16`) | private; both hard-coded to `{"items":[]}` (`library_data.rs:15-16`) |
| Public surface | none for these tables | none for these tables; both `mod library` and `mod library_data` are private (`crates/engine/src/cmd/render.rs:17-18`) |

The published pin cannot reproduce the frozen default behaviour. Its default desktop
check stops at the resolver feature error, exactly as recorded in
`../../evidence/05-desktop-check.stderr.log`; this slice does not hide that.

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
library semantics. For the keyed library slice, a Platform interface change is still
required; this slice is therefore not presented as wired.

## Required Platform interface (precise, not applied)

The minimum clean seam is one public, bounded injection point owned by Platform:

1. In `intcad-platform` at the pinned revision:
   - `crates/engine/src/cmd/render/library.rs`: `fn asset_bytes` (`:296`) and
     `pub(super) fn require_bundled` (`:292`) must consult a source supplied by a
     public Engine API instead of only `library_data`.
   - `crates/engine/src/cmd/render/library_data.rs`: `pub(super) fn asset` (`:24`) and
     `pub(super) fn catalog` (`:5`) are the private fallbacks; the injected source must
     be able to answer both without making these modules public wholesale.
   - `crates/engine/src/cmd/render.rs`: `mod library; mod library_data;` (`:17-18`)
     stay private; the public surface belongs in an Engine module, not by widening
     these.
2. The public API needs to expose a trait with the two bounded queries, for example:
   - `fn asset(&self, key: &str) -> Option<(&'static [u8], &'static str)>`
   - `fn catalog(&self, kind: &str) -> Option<&'static str>`
   and one install/registration operation before any `Session` uses
   `render.library.*` (a `OnceLock` registration is sufficient; no path joins).
3. `solidcraft-engine` must publish a feature that enables the injection path, and the
   desktop manifest must select it. The feature must not replace the real default set
   with a reduced build; it only adds the Client source.
4. The Client adapter can then implement that trait from
   `intcad-render-resources`, keeping the key/digest table private. The app would install
   it at startup, before commands run, and still would not export bytes publicly.

Without that Platform change, connecting these bytes to the built-in catalog commands
would mean copying or editing Platform source, stubbing the Engine, or flipping the app
feature to a no-op. None of those is done here and none would be honest wiring.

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
```

Expected: the verifier reports 216 assets and 2 catalogs, all source digests matching
the pinned intake, and the scoped crate tests pass 10/10.

## Unchanged boundaries

- The root diagnostic package, lock, CI and sources are untouched.
- The desktop app's default feature set is untouched; its actual offline default check
  still reports the upstream missing-feature diagnostic.
- No `desktop/Cargo.lock` is generated because the real desktop manifests do not
  resolve.
- No Platform source is copied or edited, and no Platform interface change is proposed
  as if it existed.
