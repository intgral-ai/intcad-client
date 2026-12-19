# Test-only stock SSI binding replay and piecewise-helper scope diagnostic

Rust/Cargo 1.99.1, locked/offline, one private diagnostic. No Platform, CCI, pins,
Docs, commit, push, delegation or full suite. No output override, tolerance, branch
or admission change; no installation; no P3/P4 assertion weakened.

## Worktree and baseline

- Isolated worktree: `/tmp/opencode/platform31-native-red.tgdMzJ/solidcore`,
  base commit `b8847093a112c576a5da026969be3a409e37cc39`.
- Restored full candidate diff at
  `96b311f77aa1fb17143e067d21ad00321c382bc70e341e1ebd7fdc67b2b84b41`
  (the eight-file `git diff`, no commit).
- The only change for this diagnostic is `test_module.rs`, appended to
  `crates/solidcore/src/blend/fillet_geom/p1.rs` as a `#[cfg(test)] mod
  stock_binding`. `test.patch` is the review form (`diff -u` against the restored
  `p1.rs`).
- After the run the append was removed. `git diff | sha256sum` is again exactly
  `96b311f77aa1fb17143e067d21ad00321c382bc70e341e1ebd7fdc67b2b84b41`;
  `git diff --check` exit 0; `p1.rs` sha256
  `7d9e5a6ebc9413559de422a27cae2d7ad9dcfa357fecc3efab21f599d059f673`;
  `surface/cone/p1.rs` sha256
  `85b7047bec193c06f9b8db65abad4555dd62c235f3375f0c5ed23b47864f3077`.

## Recorded evidence read

- Raw: `/home/hyjing/.cache/intcad-platform-ci/platform31-ssi-operands.TZwqri/evidence/ssi-operands.raw`,
  sha256 `2ea10c51f9717eb9e5a2c93fb02d89ddbc5cdbe8538f5a728176b43683c0b07f`.
- It records: the matched Face6/Edge0 side, the exact two-point start/end/direction,
  domains and tolerances, the BACK analytic Cone canonical frame and its stored
  rational (1,2) net, the ARC (2,2) rational net and face owner, both point-SSI
  seeds, the terminal prior/before/target/snapped contacts, the accepted-direct
  trim/endpoints, and the installed 3D + BACK-UV + ARC-UV nets.

## Exact reconstructed starting supports

- BACK: the stock fillet cylinder patch path `class_cylinder`
  (`Cone::new_bounded` with origin `(0.9325, -0.02, 0.08)`,
  `x=(0,0,1)`, `y=(0,1,-0)`, radius `0.02`, semi-angle `0`, height
  `1.2433333333333334`, `swap_uv=true`, `inside_out=false`,
  `cylinder=false`, end angle `90`), then `Reparameterize` onto `[0,1]^2`.
  This reproduces the recorded rational (1,2) net, `u=[0,0,1,1]`,
  `v=[0,0,0,1,1,1]`, all six homogeneous controls, natural `[0,1]^2`, STEP
  domain `[0,90] x [0,height]` and the canonical frame, bit-for-bit.
- ARC: `BSplineSurface::from_data` over the recorded rational (2,2) net
  (`u=[u0,u0,u0,u1,u1,u1]`, `v=[0,0,0,1,1,1]`, all nine controls), natural
  `[0.29822547782447434, 0.7017745221755256] x [0,1]`, bit-for-bit. The recorded
  face owner identity `ObjectRef { type_code: 16002, key: ObjectKey(17179869191) }`
  is attached for the metadata assertion.
- Operand order is the actual one: `surf1 = BACK`, `surf2 = ARC`; the recorded
  two-point args are reproduced exactly, and all eight drop seeds that the
  point-SSI dispatch receives are bit-identical to the raw.

## Actual native dispatch replay

`two_pnts_intersection_recording_snaps` with the actual hook was run on these
supports and the recorded args. Observed and matched bit-for-bit:

- one actual `SnapKind::End` handoff (prior/snapped Tsect ids printed);
- the trial "before" point: type `Crossing`, curve parameter / tangent-plane
  angle / deviation, both UVs and derivatives, 3D position and derivative,
  both normals;
- the snapped point: type `TangentCurve`, the same fields, and the exact recorded
  UV/XYZ;
- the p2 direct selection: `trim.min = 0`, `trim.max = 0x3fc10fb222694fdc`,
  start endpoint `(0x3fdf7dc70dd1bfad, 0xbf947ae147af9b0a, 0x3fb9999999999998)`,
  end endpoint `(0x3fe3e4b17e4b17e5, 0, 0x3fb47ae147ae147a)`;
- the 3D rib, the BACK-UV rib and the ARC-UV rib: trim, every knot and every
  homogeneous control identical to the recorded `p5-rib-*` nets.

The raw records result bits, not runtime kernel flags. `Kernel::default()`
(the fork's opt-in fixes off) steps differently past the tangent end and gives
extra stations and 1-ulp differences. The kernel built with
`Kernel { fixes: UpstreamFixes::all(), .. }` reproduces every recorded bit above.
That full-fix context is inferred from the exact match, not recorded in the raw;
it is a context reconstruction, not an output or tolerance override.

## Scoped piecewise-helper applicability (new work)

On the **actual** BACK support the reduced Cone helper is not applicable:

- `Cone::canonical().swap_uv == true`; the recorded surface is an analytic
  `Cone` with `cylinder = false` (and it is `is_cylinder()` by its zero
  semi-angle but not `is_cylinder_class()`).
- `partition_ordered_terminal_band` fails closed with `InvalidInput` reason
  `"unsupported swapped sweep axis"`; the swap gate precedes the non-cylinder
  gate, so that is the exact first refusal for the recorded owner/domain.
- `adjacent_evaluated_position_fact` fails closed with the same
  `"unsupported swapped sweep axis"` reason.

The recorded ARC is a rational B-spline chart (`type 15002`), not a Cone; the
reduced Cone helper has no application to it. The installed-interval
regeneration is separate and was not used. No join, closure, notification,
installation or admission is claimed.

## Missing context

- The raw does not carry the runtime kernel fix set; `UpstreamFixes::all()`
  reproduces all recorded bits and is recorded here as the inferred context.
- The raw does not carry the bare ARC owner's B-rep face zone tolerance
  (`SmFace::GetTolerance` is unported for a bare face handle, so the replay
  surface is left ownerless). The drops, snap, direct selection and all curve
  bits are unaffected; only the face-owned cache/tolerance lookup cannot be
  reconstructed without the target B-rep.
- No stored support datum (net, knots, controls, domains, canonical frame,
  owner identity, operand order, start/end/direction/tolerance) is missing.

## Exact command and exits

`COMMANDS.sh` (in this directory) checks `test_module.sha256`, appends the
test module to the restored `p1.rs`, runs the single named test under the
Rust 1.99.1 toolchain with the prepared offline `CARGO_HOME` and the dedicated
target, runs `cargo fmt --all --check`, then restores the exact baseline and
verifies the full diff hash.

- test: `blend::fillet_geom::p1::stock_binding::recorded_ssi_operands_replay_with_actual_end_snap`
- `cargo test --locked --offline -p solidcore --lib <test> -- --exact --nocapture`:
  exit `0`, one passed, 3136 filtered out.
- `cargo fmt --all --check`: exit `0`.
- `cargo clippy --locked --offline -p solidcore --lib --tests`: exit `0`; no
  warning points into the added test region.
- Baseline restored; `git diff` hash as above.
