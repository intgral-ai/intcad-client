# Desktop-separated partial candidate (INT-1501)

Status: **partial, source-only candidate. Not a runnable product and not desktop
acceptance.** This directory is a second Cargo workspace that carries the real frozen
`solidcraft` desktop package (`[[bin]] intcad`), the frozen first-party
`solidcraft-ui-egui` production source, a per-path allowlist of first-party
production source from the frozen desktop, the first-party agent-task contract/controller
and its headless engine ports, and a tested private render-resource data slice that now has
a Client `RenderProvider` adapter and a source-level first-window startup attachment. The
UI carrier is present, but its withheld mcp and Engine ticket/DFM/agent-setup edges are
classified, not substituted. It does not
replace the protected root diagnostic package, and it does not claim that the desktop
can be built, run or exercised through its own UI here.

## Identity

| Item | Value |
| --- | --- |
| Frozen desktop source | `70e6855475aa55906128f8b7fd022259fbf062a4` (tree `5c2a915b6ee47e796a4cbea62aa9178c3d11725f`) |
| Platform Engine pin | `https://github.com/intgral-ai/intcad-platform` rev `61361013f9461f6731cb732ecdc1af85fad4598d` |
| Client base | `0fd2dfc188e8dce024f98d79d246835469ff87a6` |
| Workspace members | `apps/solidcraft`, `crates/agent-task`, `crates/agent-task-engine`, `crates/gpu`, `crates/render-resources`, `crates/space-mouse`, `crates/suspend-clock`, `crates/threedx-client`, `crates/entitlement`, `crates/account-native`, `crates/render-provider`, `crates/ui-egui` |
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
- `crates/mcp`, ticket carriers, and private DFM/rules are not imported here. The frozen
  first-party `crates/ui-egui` production source is imported by explicit path inventory
  (below), and the two frozen first-party agent-task crates are imported byte-for-byte in
  `crates/agent-task` and `crates/agent-task-engine`; the withheld first-party `mcp`
  dependency and the Engine `project`/`dfm`/`agent_setup` modules are classified, not
  replaced by a ticket or DFM carrier. Native account adapters and private entitlement are present,
  including the production file ledger. The standalone account contract-vector verifier and
  ten account-native test modules remain withheld; product authentication checks were not
  removed.
- All crate `tests/`, `examples/`, `test_data/`, fixtures and corpus files.
- Other font bundles are withheld. The six frozen Assistant frontend files and
  their separate third-party notices are imported unchanged under the confirmed private scope.
- `assets/icons/app/windows/exports/solidcraft-executable.ico` (build-only Windows input).
- The 48 `height.png` maps, the other render catalogs, the SELENE native design, its
  fonts and every other referenced render payload: outside the confirmed 216 + 2
  disposition and not imported.

## Frozen `solidcraft-ui-egui` production source

`crates/ui-egui` is imported from `70e6855:crates/ui-egui` by an explicit 350-path
inventory, not by a directory copy. `SOURCES.tsv` records every path with the frozen
SHA-256, the working SHA-256, the disposition and the rights basis.

| Class | Count |
| --- | ---: |
| Imported files | 350 |
| Production `.rs` | 347 (346 under `src/`, plus `build.rs`) |
| Other imported files | 3 (`Cargo.toml`, `src/blur.wgsl`, `src/update/trusted-release-key.pub`) |
| Byte-faithful to `70e6855` | 331 |
| Deliberate derived changes | 19 |
| Excluded frozen files | 326 (174 `tests/`, 3 `examples/`, 147 test-only `src` modules, 2 `src/test_data` files) |

The 19 derived files are:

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
   the withheld first-party `solidcraft-mcp` dependency is omitted rather than replaced,
   and the frozen production source still imports it, so a build names it as missing. No
   default feature or production dependency edge was invented.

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

Build inputs remain outside this product import: the frozen UI themes, locales, icons,
samples, fonts and models, the six Assistant web files' embedded notices, the Mastra
build inputs and `ATTRIBUTION.md` are held inputs and are not copied here. The source
still references them, so a build stops at the first missing build input after
resolution, not silently at a blank UI.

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
four frozen vendor copies read-only, the Platform PR #9 head, historical
`async-executor`/`clipboard-win` lock entries and the frozen build inputs; it compiled
`winit`, `egui-winit`, `egui-wgpu`, `eframe`, the Platform Engine, the imported UI
crate and the two imported agent-task crates, then stopped at the withheld
`solidcraft_mcp` crate and the absent Engine `project`/`dfm`/`agent_setup` modules
(30 diagnostics). No product lock was written.

## Manifest adjustments from the frozen app

`apps/solidcraft/Cargo.toml` differs from `70e6855` by:

1. retaining the native account dependency, adding private `intcad-entitlement`, and
   restoring `solidcraft-ui-egui` as a workspace path dependency;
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
first-window site in `main.rs` attaches it; the new/open UI sites inherit it through
`documents::fresh_session` (`CLIENT-RENDER-LIFECYCLE.md`). The frozen/default vs Platform
comparison, the public-loader analysis and the seam the Platform candidate now implements
are in `PRIVATE-RENDER-RESOURCES.md`.

## Unresolved imports/deps (documented, not hidden)

- The frozen first-party UI crate is present and the app imports it. The two frozen
  first-party agent-task crates are imported byte-for-byte and checked headlessly against
  the one Platform Engine. Account paths consume `intcad_entitlement` in both crates.
  The frozen ticket call in `control_server.rs` is separately unresolved, and the UI
  production source still imports the withheld `solidcraft_mcp` crate plus the Platform
  Engine `project`, `dfm` and `agent_setup` modules that the pinned Engine does not
  provide. These are classified missing carriers, not replaced by a ticket/DFM shim.
- The six `src/assistant_web.rs` embedded paths now resolve. `build.rs` still references
  the Windows icon that is not imported.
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

That is the withheld window-vendor limitation described above, not the UI or render
change.
In the disposable one-Engine preflight (PR #9 `cc7a454`, the four frozen vendor
copies, and frozen build inputs only), the workspace resolves (686 packages, one
Engine) and checks the UI crate. The two imported agent-task crates compile and their
focused unit suites pass. The build then stops at exactly 30 unresolved
diagnostics: `solidcraft_engine::project` (10), `solidcraft_mcp` (11),
`solidcraft_engine::dfm` (7) and `solidcraft_engine::agent_setup` (2). No other UI
compile error was reported, including in the routed entitlement code, the
provider-inheritance helper or the task-runtime adapter. Those carriers are
withheld/absent, so the preflight
proves the source and manifest reach that boundary, not that the desktop builds.
The two cached yanked transitives (`async-executor 1.14.0`, `clipboard-win 5.4.1`)
were seeded only in the disposable preflight. The Client adapter is validated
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
