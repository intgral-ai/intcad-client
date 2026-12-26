# Vendored window/accessibility crates: source and licence provenance

This directory is the frozen `70e6855475aa55906128f8b7fd022259fbf062a4:vendor/` tree,
retained byte-for-byte, plus the three missing AccessKit licence texts and this
provenance record. It is imported only into the private desktop workspace; the
protected root workspace is unchanged.

## Frozen source

Every path listed in `PROVENANCE.tsv` with class `published-*`, `solidcraft-*` or
`solidcraft-vendor-readme` is byte-identical to the frozen commit, except the one
file changed here since, named under "Local changes and attribution". The file hashes
below are mirrored in `PROVENANCE.tsv`.

| Crate | Frozen version | Frozen files | Published archive | Verbatim | Local delta | Added from another revision |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| `egui-wgpu` | 0.36.2 | 11 | 12 | 4 | 5 | 2 licence texts |
| `egui-winit` | 0.36.2 | 9 | 10 | 6 | 1 | 2 licence texts |
| `winit` | 0.30.13 | 194 | 217 | 185 | 8 + 1 new | — |
| `accesskit_macos` | 0.26.3 | 16 | 15 | 10 | 2 | 4 tests + 3 licence texts |

`README.md` is the frozen vendor guide (`1ff6d5df382d87ed5d7ae989c405d743b6996ab5394d6d8a31e7a2a393ac9be9`).
`Cargo.toml.orig` in all four crates is byte-identical to the published archive.

## Exact published sources

All archives were fetched anonymously from `static.crates.io`; each SHA-256 equals
the `cksum` in the public sparse index (`https://index.crates.io/`). None is yanked.

| Crate | Version | crates.io SHA-256 | Git tag ref | Tag object | Peeled commit / `.cargo_vcs_info.json` | Repo path |
| --- | --- | --- | --- | --- | --- | --- |
| `egui-wgpu` | 0.36.2 | `5cef1f6d1bba40b09a4d0d62cb822b81030922cfbf65c5373398c3a3caafc5bd` | `0.36.2` | `2ec7a836879b958f05ef542fab5a12a86250ef62` (annotated) | `49682f8baa058bf49e011035cfbd6e825f88a5ef` | `crates/egui-wgpu` |
| `egui-winit` | 0.36.2 | `98466000559d66ba4db786a30448b01483946add4188e7f10f522a27b4fb89cc` | `0.36.2` | `2ec7a836879b958f05ef542fab5a12a86250ef62` (annotated) | `49682f8baa058bf49e011035cfbd6e825f88a5ef` | `crates/egui-winit` |
| `winit` | 0.30.13 | `a6755fa58a9f8350bd1e472d4c3fcc25f824ec358933bba33306d0b63df5978d` | `v0.30.13` | `45a6f047c7eb0d68f37138cbdd38eec9cd4c1575` (annotated) | `e9809ef54b18499bb4f2cac945719ecc2a61061b` | crate root |
| `accesskit_macos` | 0.26.3 | `ce02dc63b43f0c9296af9ac946312a2dc8814427d7a64d2d600971dac55b6076` | `accesskit_macos-v0.26.3` | lightweight; same as commit | `c88605b96d04431f9c3c792464a0f2f253480e94` | `platforms/macos` |
| `accesskit_macos` | 0.27.2 | `123828ceeec755b05255e3976cb0852993202de98a0626c97dd8d34246991f84` | `accesskit_macos-v0.27.2` | lightweight; same as commit | `f3026222559c7f5f46d8f25cb7404de68eb149f0` | `adapters/macos` |

The `.cargo_vcs_info.json` inside each archive names the peeled commit, not the
annotated tag object. The winit and egui tags are annotated; the AccessKit tags
are lightweight. The 0.27.2 archive is used only to verify the backported
`accesskit_macos` test files and `subclass.rs`. No content divergence was found:
the archives contain the tag's peeled commit and the usual Cargo normalization;
`Cargo.toml.orig` is byte-identical to the published archive.

## Licences and notices

The declarations are not uniform: `winit` is Apache-2.0 **only**;
`egui-winit` and `egui-wgpu` are MIT OR Apache-2.0; `accesskit_macos` is MIT OR
Apache-2.0, with `src/node.rs` additionally derived from Chromium under its BSD
notice. objc2 and softbuffer code embedded in these crates is MIT and
MIT OR Apache-2.0 respectively.

| Text | Source | SHA-256 |
| --- | --- | --- |
| `egui-winit/LICENSE-MIT`, `egui-wgpu/LICENSE-MIT` | emilk/egui tag `0.36.2` (`49682f8…`) | `95ca92f5f8ea5231f1580b3a2a799e8260af3114b900e1def5355a7f44bcf60c` |
| `egui-winit/LICENSE-APACHE`, `egui-wgpu/LICENSE-APACHE` | emilk/egui tag `0.36.2` (`49682f8…`) | `8173d5c29b4f956d532781d2b86e4e30f83e6b7878dce18c919451d6ba707c90` |
| `winit/LICENSE` | rust-windowing/winit tag `v0.30.13` (`e9809ef…`); also present in the archive | `6dc0e068dcf3a5bc8e054205b85b7720e1d49265bbc64bf515d2cf79197df69a` |
| `accesskit_macos/LICENSE-MIT` | AccessKit tag `accesskit_macos-v0.26.3` (`c88605b…`); identical at `accesskit_macos-v0.27.2` (`f302622…`) | `23f18e03dc49df91622fe2a76176497404e46ced8a715d9d2b67a7446571cca3` |
| `accesskit_macos/LICENSE-APACHE` | AccessKit tag `accesskit_macos-v0.26.3` (`c88605b…`); identical at `accesskit_macos-v0.27.2` (`f302622…`) | `62c7a1e35f56406896d7aa7ca52d0cc0d272ac022b5d2796e7d6905db8a3636a` |
| `accesskit_macos/LICENSE.chromium` | AccessKit tag `accesskit_macos-v0.26.3` (`c88605b…`); identical at `accesskit_macos-v0.27.2` (`f302622…`) | `845022e0c1db1abb41a6ba4cd3c4b674ec290f3359d9d3c78ae558d4c0ed9308` |

The published `egui-winit`/`egui-wgpu` archives do not contain licence files (their
manifests point outside the crate); the frozen vendor tree already carried the two
texts, and both match the upstream tag exactly. The published `accesskit_macos`
0.26.3 archive contains no licence or notice file; the frozen vendor tree also had
none. The three texts above are therefore added here from the exact upstream tag.
`LICENSE.chromium` is required because `src/node.rs` is derived from Chromium and its
header points to that file. The AccessKit repository has no separate NOTICE or COPYING
file at either revision.

## Additional embedded attributions

A source scan found these explicit attributions beyond the crate-level licences. The
exact texts are kept outside the frozen code in `vendor/notices/` and embedded in
`../NOTICE-BUNDLE.md`.

| Location | Attribution / scope | Exact origin | Retained notice |
| --- | --- | --- | --- |
| `winit/src/keyboard.rs`, lines 3-70 | W3C UI Events KeyboardEvent key/code values; applies to `Key`/`KeyCode` enums, variants and their documentation | W3C UI Events specifications; winit v0.30.13 peeled commit `e9809ef…` | W3C full license + short notice, exact comment block |
| `accesskit_macos/src/node.rs`, lines 6-9 | Chromium accessibility abstraction; BSD-style | AccessKit 0.26.3 commit `c88605b…`; Chromium `LICENSE.chromium` | Chromium BSD conditions/disclaimer + exact header |
| `accesskit_macos/src/patch.rs`, lines 50-91 | copied from objc2 with minor adaptations | objc2 0.4.1 `crates/objc2/src/declare/mod.rs` (`add_method_inner`, `method_type_encoding`); 0.5.2 dependency carries the same helper; AccessKit commit `c2db1b0…` | objc2 MIT text; full trace in `notices/objc2-ATTRIBUTION.txt` |
| `accesskit_macos/src/node.rs`, lines 358-363 | derived from objc2 0.6 `AnyObject::downcast_ref` | objc2 0.6.3 `crates/objc2/src/runtime/mod.rs`; AccessKit commit `9e07b15…` (0.6.4 not yet released) | objc2 MIT text + exact 0.6 `LICENSE.md`; full trace |
| `winit/src/platform_impl/web/cursor.rs`, line 512 | adapted softbuffer web-cursor path | rust-windowing/softbuffer commit `ab7688e…` (Cargo.toml 0.3.2) | softbuffer MIT + Apache-2.0 texts + attribution |
| `winit/src/platform_impl/windows/event_loop.rs`, line 596 | `dur2timeout` implementation from Rust std | rust-lang/rust commit `db5476571d9b27c862b95c1e64764b0ac8980e23`, `src/libstd/sys/windows/mod.rs` | Rust MIT + Apache-2.0 + COPYRIGHT + attribution |
| `winit/src/platform_impl/windows/keyboard.rs`, lines 882-884 | `get_location` mapping from Druid | linebender/druid commit `5d5a68ce0bb2f3b876e44cf04e1d3d728bc1c4dd`, `druid-shell/src/platform/windows/keyboard.rs` | Druid Apache-2.0 + attribution |
| `winit/src/platform_impl/linux/common/xkb/keymap.rs`, lines 34-40 | numeric keycode values from the Linux UAPI header | Linux `include/uapi/linux/input-event-codes.h`; no kernel revision pinned by winit | **OPEN / HELD**: header is `GPL-2.0-only WITH Linux-syscall-note`; exact revision and a legal determination of the numeric ABI mapping are missing |
| `egui-wgpu/src/egui.wgsl`, lines 23-30 | interleaved-gradient shader technique, via rerun | shadertoy `llVGzG`; Jimenez 2014 | attribution preserved; no separate upstream licence text asserted; separate clearance question remains open for review |

The Shadertoy and Linux UAPI rows are intentionally not treated as clearances.
Upstream egui-wgpu contains the shader attribution but no separate licence text;
the source remains distributed under egui-wgpu's MIT OR Apache-2.0 texts, and
`notices/egui-wgpu-shader-ATTRIBUTION-NOTE.txt` records the open question. For the
Linux UAPI keycode row, winit does not pin the kernel revision; that header is
`GPL-2.0-only WITH Linux-syscall-note`, and the numeric ABI mapping needs a legal
determination. `notices/linux-uapi-keycodes-OPEN-ROW.txt` records the precise
missing evidence. Only that row is held.

## Notice bundle and packaging

`../NOTICE-BUNDLE.md` is generated deterministically by
`../tools/verify_vendor_notices.py` from `notices/NOTICES.tsv` (27 entries with
fixed order and SHA-256). The retained crate licence files are checked against the
notice copies, and the W3C, Chromium, softbuffer and shader attribution blocks are
checked as exact substrings of the frozen vendored files.

Packaging responsibility remains open: this source-level bundle is not proof that
an installer, app image or archive contains these notices. It must be read back
from the actual artifact before distribution is claimed. No macOS execution is
claimed; `accesskit_macos` was resolved and traced, not built or run on macOS.

## Local changes and attribution

The frozen `README.md` describes the intended SolidCraft changes. All deltas were
checked file by file against the published archives:

- `egui-winit`: one source file (`src/lib.rs`) changes the native Paste decision and
  adds inline focused tests. Its `Cargo.toml` is unchanged.
- `egui-wgpu`: `src/lib.rs`, `src/renderer.rs`, `src/setup.rs`, `src/winit.rs` carry
  the documented renderer, device-loss, MSAA, surface and startup-hook changes.
  `Cargo.toml` points its licence includes at the copied local texts and drops the
  uncopied `README.md`; it is not a change to package identity or publish metadata.
- `winit`: `Cargo.toml`, `src/event.rs`, the Wayland gesture wiring
  (`src/platform_impl/linux/wayland/seat/mod.rs`,
  `src/platform_impl/linux/wayland/seat/pointer/mod.rs`,
  `src/platform_impl/linux/wayland/state.rs`) and `src/changelog/unreleased.md`
  carry the documented gesture changes.
  `src/platform_impl/linux/wayland/seat/pointer/pointer_gesture.rs` is the new
  SolidCraft file (gesture part of rust-windowing/winit#4338, adapted to 0.30).
  One additional delta is **not** described by the frozen `README.md`:
  `src/platform_impl/linux/x11/event_processor.rs` clears the window-local cursor
  cache on `CursorLeft`. It is first-party SolidCraft patch
  `91faa47147b896c820e3f2345cb6b4ceec683594` (`INT-1497: Refresh the X11 pointer
  after leaving a window`), authored in this repository, and remains under the
  repository's MIT OR Apache-2.0 terms. The frozen file is retained unchanged.
  One delta was made here after the frozen import, so that file differs from the
  frozen commit too: `src/platform_impl/linux/x11/window.rs` keeps the window's
  monitor in step with a DPI change (INT-1686), on the same terms.
- `accesskit_macos`: `Cargo.toml` adds the 0.27.2 integration test target and
  `libtest-mimic` dev-dependency; `src/subclass.rs` is the 0.27.2 file with a
  four-line SolidCraft attribution header. The four `tests/integration/` files are
  byte-identical to the 0.27.2 published archive and are intentionally shipped because
  the frozen README documents them.

`Cargo.toml.orig` is retained exact in every crate. The normalized `Cargo.toml` files
are the frozen ones; no package name, version, author, repository, licence or other
publish metadata was rewritten during this import.

## Deliberate omissions

The published archives contain files the frozen vendor tree drops: `README.md`,
`Cargo.lock`, `.cargo_vcs_info.json`, winit examples/tests/docs images, and
`accesskit_macos` changelog. They are not imported, matching the frozen README and
the existing `Cargo.toml` target/readme adjustments. External winit tests/examples
are not present by design; its gesture unit tests remain inline in
`pointer_gesture.rs`. `egui-winit` and `egui-wgpu` focused tests remain inline in
their shipped source.

## Import integrity

`PROVENANCE.tsv` has 234 rows: 230 frozen vendor files, the three added AccessKit
licence texts, and the frozen `README.md`. Its SHA-256 values are the retained
working bytes, so the import can be re-audited without external services. The
notice bundle is recorded separately in `notices/NOTICES.tsv` (27 fixed-order
entries) and `../NOTICE-BUNDLE.sha256`.
