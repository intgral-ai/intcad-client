# Desktop-separated partial candidate (INT-1501)

Status: **partial, source-only candidate. Not a runnable product and not desktop
acceptance.** This directory is a second Cargo workspace that carries the real frozen
`solidcraft` desktop package (`[[bin]] intcad`) and a per-path allowlist of first-party
production source from the frozen desktop. It does not replace the protected root
diagnostic package, and it does not claim that the desktop can be built or run.

## Identity

| Item | Value |
| --- | --- |
| Frozen desktop source | `70e6855475aa55906128f8b7fd022259fbf062a4` (tree `5c2a915b6ee47e796a4cbea62aa9178c3d11725f`) |
| Platform Engine pin | `https://github.com/intgral-ai/intcad-platform` rev `61361013f9461f6731cb732ecdc1af85fad4598d` |
| Client base | `0fd2dfc188e8dce024f98d79d246835469ff87a6` |
| Workspace members | `apps/solidcraft`, `crates/gpu`, `crates/space-mouse`, `crates/suspend-clock`, `crates/threedx-client` |
| App package | `solidcraft` v0.1.3, `publish = false`, `[[bin]] intcad` at `src/main.rs` |
| App default features | `default = ["raytrace-cpu", "bundled-render-library", "profile"]` (unchanged) |

The frozen `solidcraft` package and its five included local crates keep their package
names, versions, binary entry point, default feature set and workspace lints. The one
Engine is the Platform HTTPS pin; no path copy of `solidcraft-engine` exists here.

## Per-path allowlist and deliberate exclusions

`SOURCES.tsv` records, for every imported path, the frozen source SHA-256, the working
SHA-256, the disposition and the rights basis. Files with equal hashes are byte-faithful
to `70e6855`.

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

## Manifest adjustments from the frozen app

`apps/solidcraft/Cargo.toml` differs from `70e6855` only by:

1. removing the withheld `solidcraft-account-native` and `solidcraft-ui-egui`
   dependencies;
2. removing `eframe` and the `egui-winit` target dependency, and removing the direct
   `winit` target dependency, because `eframe`/`egui-winit`/`winit` are absent from the
   offline registry cache and this candidate may not use `vendor/`;
3. adding comments documenting those withholdings.

The package identity, `[[bin]]`, `[features]` default set, lints and every remaining
dependency are unchanged. `crates/gpu/Cargo.toml` additionally gets `publish = false`
and its test-only `[dev-dependencies]` block is withheld. `crates/space-mouse/Cargo.toml`
gets `publish = false`. `crates/suspend-clock` and `crates/threedx-client` already carried
`publish = false`; they are imported verbatim. Every local crate in this workspace is
private (`publish = false`).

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

Because the default feature set is preserved, Cargo stops before compiling any of these
source files: `cargo check --offline --locked -p solidcraft --bin intcad` reports the real
upstream blocker, that the pinned Platform Engine has no `bundled-render-library` feature
required by the frozen app's default features. No lock is generated because the actual
manifest does not resolve; no fake source or artificial feature was introduced to hide
this.

## Verification contract

From this directory:

```sh
cargo check --offline --locked -p solidcraft --bin intcad
```

Expected (real upstream diagnostic, exit 101, no lock written):

```text
package `solidcraft` depends on `solidcraft-engine` with feature `bundled-render-library` but `solidcraft-engine` does not have that feature.
help: available features: default, param-audit, profile, raytrace-cpu, solver-profiling
```

The root diagnostic build, smoke, `--self-test-save-reopen` and `cargo test` remain the
protected verification and are recorded in the sibling evidence directory on the same
Client commit. This candidate does not change them.
