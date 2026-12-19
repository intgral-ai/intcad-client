# Test-only native UV excursion and terminal-derivative diagnostic on the exact BACK/ARC pcurves

Rust/Cargo 1.99.1, locked/offline, one private diagnostic. No production geometry,
tolerance, branch, admission, endpoint, snap or UV-tangent change; no caller/policy
change; no installation; no Platform/CCI/pins/Docs/commit/push/delegation/full suite;
no default change and no p3/p4 edit. No domain is changed by toggling flags.

## Sealed worktree and baseline

- Isolated worktree: `/tmp/opencode/platform31-native-red.tgdMzJ/solidcore`.
- Base commit: `b8847093a112c576a5da026969be3a409e37cc39`.
- Prior sealed swapped STEP-guard full diff:
  `808797092a04a8556174e2582e57b53c617a3f1f1a8a26ad668c417f5fb4ba02`
  (`git diff`, eight files, no commit).
- Restored after the run to exactly that full diff:
  `git diff | sha256sum` = `808797...`; `git diff --check` clean; `p1.rs`
  `7d9e5a6ebc9413559de422a27cae2d7ad9dcfa357fecc3efab21f599d059f673`;
  `surface/cone/p1.rs`
  `3daa003060def3cd29110377fa8982048d1d40f9315b5890b64ef6f31a850692`.
- The only change for this diagnostic is `test_module.rs`, appended as a
  `#[cfg(test)] mod native_uv_excursion` to
  `crates/solidcore/src/blend/fillet_geom/p1.rs`; the trap in `COMMANDS.sh`
  removes it and re-checks the prior full diff hash.
- See `prior-files.sha256`, `git-diff-before.sha256`, `git-diff-after.sha256`,
  `test.patch`, `environment.txt`.

## Reused recorded inputs

- Durable raw:
  `/home/hyjing/.cache/intcad-platform-ci/platform31-ssi-operands.TZwqri/evidence/ssi-operands.raw`,
  sha256 `2ea10c51f9717eb9e5a2c93fb02d89ddbc5cdbe8538f5a728176b43683c0b07f`.
- The exact lower-level two-point replay driver and the recorded support
  constants come from the archived
  `platform31-ssi-binding.kUBQ3M` driver: the same `class_cylinder` BACK cone
  (reparameterized `[0,1]^2`) and the same ownerless rational ARC B-spline,
  the same start/end/direction/tolerance and the same
  `two_pnts_intersection_recording_snaps` call. The platform replay was not
  broadened.
- The full opt-in fix set is used only as the archived replay context
  (`Kernel { fixes: UpstreamFixes::all(), ..Kernel::default() }`); the default
  kernel is untouched (as in the archived binding).

## Exact emitted pcurves (bit-matched)

The new test re-runs the archived lower-level replay and asserts, bit-for-bit,
the emitted BACK and ARC UV curves against the durable recorded nets:

- BACK UV trim `[0, 0x3fc10fb222694fdc]`, the 17 recorded knots (final clamped
  span `[0x3fc029762d1dc930, 0x3fc10fb222694fdc]`), all 13 recorded controls.
- ARC UV trim and all recorded knots/controls likewise.
- The 3D curve's trim/knots are the recorded ones too, and the replay's actual
  handoff is `SnapKind::End`.

The supports are also asserted bit-for-bit (BACK `(1,2)` rational net,
ARC `(2,2)` rational net) and the owning natural domains are:
BACK `[0,1] x [0,1]`; ARC
`u in [0.29822547782447434, 0.7017745221755256]`, `v in [0,1]`.

## Native UV excursion, checked independently per pcurve

Each pcurve is evaluated with the native curve evaluator on its own exact
natural interval, against its own surface's exact natural domain
(`Surface::natural_uv_domain_with_nurb`) and the recorded tolerance
`TOL = 0x3f04f8b588e368f1` (~`4e-5`); no sub-interval is cut out and no
synthetic interval is used. The tolerance passed to the native containment
tests is the recorded SSI/point tolerance; the bare-face zone tolerance is not
in the raw (as the binding archive notes) and is not used, so the two pcurves
are checked independently with the same recorded datum.

### Exact terminal handle and derivative sign (both)

For the final cubic span, with degree `p = 3`, last control index `n = 12`,
knot values `U_12 = 0x3fc029762d1dc930` and
`U_15 = 0x3fc10fb222694fdc`:

```
width  = U_15 - U_12          = 0.007026190541229993
P_n    = stored endpoint     (v = 1.0 exactly, the upper v bound)
P_{n-1}= stored previous handle (v > 1.0)
D_v(T) = p * (P_n.v - P_{n-1}.v) / width
D_u(T) = p * (P_n.u - P_{n-1}.u) / width
```

- BACK: `P_{n-1}.v = 1.01765396797788177`, `D_v = -7.53778361444406286`,
  `D_u = -0.78579765757510733`.
- ARC: `P_{n-1}.v = 1.01765396797788199`, `D_v = -7.53778361444415790`,
  `D_u = -1.32757888865084572`.

So the sign is proved from the actual stored control difference (negative)
divided by the actual positive knot width, for every positive width. The native
`Curve::evaluate(..., 1, from_left=true, ...)` returns the same sign, and the
value matches the recorded snapped UV derivative:
BACK `-7.53778361444409395`, ARC `-7.53778361444411171` (relative difference
~`4e-15`). The Hermite handle in the fit is exactly
`pt3 = pt4 - drv2/3`, so this polynomial terminal derivative reproduces the
recorded snapped UV tangent; it was not changed here.

### Exact cubic excursion and native classification

The exact maximum of the last span's second coordinate is found from the
derivative quadratic (not by sampling):

- local `s* = 0.8597014154632644`, global `t* = 0.13230573436184015`;
- BACK `uv* = (u = 0.25077461448594407, v = 1.00356904394576452)`;
- ARC `uv* = (u = 0.29953292124614705, v = 1.00356904394576452)`;
- `v` excess over the owning upper bound `= 3.56904394576452e-3`,
  `= 89.23` times the recorded tolerance.

At `t*` the native classifier `Surface::is_in_domain(natural, uv*, Some(TOL))`
returns **false** for both surfaces. The `u` coordinate stays inside its own
natural interval (BACK interior; ARC `0.29953...` inside
`[0.298225..., 0.701774...]`), so the excursion is in `v`, not `u`.

A native classification scan of the **whole** exact natural interval
(`[0, 0.13329149894946013]`, 513 samples) gives, for both pcurves:

```
outside samples = 6 / 513
transitions = [(t = 0.13172948919614613, false),
               (t = 0.13329149894946013, true)]
```

That is: the curve is in-domain from the start, leaves the owning domain at
`t ~= 0.1317295`, and re-enters at the endpoint, which is exactly the upper
boundary value and is classified `OnBoundary` (BACK side `V`; ARC side `Both`,
because its `u` also ends at the lower u bound). The endpoint is **not** the
out-of-domain part; the excursion is an interior stretch before it. A
"first enter and later Outside/re-entry" sequence therefore coexists here, and
the diagnostic does not assert that only the endpoint is `End`/boundary.

## Projected/clamped 3D apparent saturation

At the same `t*`, the 3D curve is evaluated and dropped with the recorded
tolerance. For both surfaces the drop lands at `v = 1.00000000000000000`
exactly, with residual `1.005037e-4` (about `2.51` times the recorded base
tolerance, so the helper's tolerance escalation is what admits it). The
projection therefore reports the saturated upper boundary, while the stored
polynomial at the same `t` is `v = 1.003569...` (`89 tol` above the same bound).
That is the apparent saturation: the drop clamps the out-of-domain UV to the
owning boundary, so the projected 3D/UV view does not carry the polynomial's
`v` excursion. (The raw side measurement `surface(uv*)` vs `surface(boundary)`
is BACK `9.631040e-4`, ARC `9.683670e-4`; it is the parametric-image
difference, not a second 3D curve.)

## Mathematical feasibility condition

If a pcurve ends at the upper `v` bound (`v(T) = v_max`) with `t` increasing,
then for `t` just below `T`:

```
v(t) = v_max + D_v(T) * (t - T) + O((t - T)^2)
```

An in-domain differentiable left approach requires `D_v(T) >= 0`. The current
stored polynomial has `D_v(T) < 0`, so it necessarily exceeds `v_max` on a left
neighborhood of `T`. The condition is per coordinate: at the lower bound the
required sign is `<= 0` (ARC's `u`, which ends at its lower bound, satisfies
`D_u < 0`).

A negative current handle cannot be repaired merely by shrinking the knot
width:

- holding the control difference, `D_v = p * delta_v / width` becomes more
  negative as `width` shrinks (`delta_v < 0`, `width > 0`);
- holding the derivative and shrinking `width`, the required
  `delta_v = D_v * width / p` scales down but keeps its negative sign.

The sign can only change by changing the last handle/terminal UV derivative
(e.g. `P_{n-1}.v < P_n.v`), which is a different fit, not a width choice. The
test asserts both width variants remain negative.

## What the current fit would need to recertify a changed terminal derivative

The fit is `SurfaceIntersector::flush_curve`
(`crates/solidcore/src/intersect/surface_intersector/p2.rs:908`). Per span it
uses the trace points' `uv_pos` and `uv_deriv` scaled by the span and forms the
cubic Bezier controls (`drv2 = curr.uv_deriv(s) * scale` at line 1045,
`pt3 = pt4 - drv2 / 3.0` at line 1047). The terminal polynomial derivative is
therefore exactly the recorded terminal `uv_deriv` (the snapped UV tangent), and
the current fit has that datum, but it applies no owning-domain constraint and
performs no whole-span in-domain check.

To constructively recertify a **changed** terminal derivative the fit would
need, at minimum:

1. the replacement terminal UV derivative (or an explicit bound/constraint),
   rather than the recorded snapped `uv_deriv`;
2. the exact terminal knot width and last two controls, to recompute
   `D = p * (P_n - P_{n-1}) / (U_{n+p} - U_n)`;
3. the owning surface's exact natural per-coordinate bounds and tolerance;
4. a whole-span in-domain criterion (exact cubic extrema or sufficient witness
   sampling), plus a 3D Hermite handle derived from the same data, so the 3D and
   UV representations remain consistent.

Native classification is only a witness: `is_in_domain` at a sampled `uv` gives
a pointwise Inside/Outside result and cannot see between samples (the scan here
changes classification twice). The exact real formula is
`D_v = p * (P_n.v - P_{n-1}.v) / (U_{n+p} - U_n)` together with the exact cubic
quadratic extremum; that is what proves the terminal sign and the excursion
magnitude. The endpoint-only classification (`OnBoundary` at `T`) is not a
whole-curve certificate.

## What is not claimed

This characterizes only the stored polynomial emitted by the current replay. It
does **not** rule out all allowed approximations: a different terminal trace
station, an added knot, a non-Hermite or differently constrained fit, a
replacement terminal UV tangent, or a different valid parameterization are
outside this test. No endpoint, snap, UV tangent or recorded datum was changed
by fiat, and no production geometry/tolerance/branch/admission was changed.

## Commands and exits

`COMMANDS.sh` checks `test_module.sha256`, appends `test_module.rs` to the sealed
`p1.rs`, runs the single named test with the Rust 1.99.1 toolchain, the prepared
offline `CARGO_HOME` and a dedicated target, runs `cargo fmt --all --check`,
restores the exact prior `p1.rs` and re-checks the full diff hash.

- test:
  `blend::fillet_geom::p1::native_uv_excursion::emitted_pcurves_native_uv_excursion_vs_3d_projection`
- `cargo test --locked --offline -p solidcore --lib <test> -- --exact --nocapture`:
  exit `0`; `1 passed`, `0 failed`, `3141 filtered out` (`test.log`, `test.exit`).
- `cargo fmt --all --check`: exit `0` (`fmt.log`, `fmt.exit`).
- Prior full diff restored: `808797...` (`git-diff-after.sha256`).
- Two pre-existing warnings only (unnecessary qualification at
  `blend/fillet_geom/p2.rs:5003`; deprecated `Atomic::fetch_update` at
  `geom/context.rs:406`); none in the added test region.

## Related archive note

The archived `platform31-ssi-binding.kUBQ3M` driver was reused, and its
`COMMANDS.sh` was invoked once. Its original successful `replay.log` was
overwritten by that incidental run; `replay.log` now holds that overwritten run
(kept also here as `archived-binding-tail.log`), and
`replay.exit`/`fmt.exit`/`fmt.log` were restored to their recorded contents.
The archive's own `ARCHIVE-NOTE.txt` records the overwrite; only `replay.log`
fails its recorded manifest hash. In that run every exact replay assertion
(supports, drops, End snap, direct selection, 3D/UV nets) passed bit-for-bit;
it failed only at the final reduced-helper applicability assertion, which under
the current swapped STEP-guard full now reports
`"terminal band parameter is on the wrong endpoint"` instead of the archived
`"unsupported swapped sweep axis"`. That helper tail is outside this diagnostic
and is not used here.
