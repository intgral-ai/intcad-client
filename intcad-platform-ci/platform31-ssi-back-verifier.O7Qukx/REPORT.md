# SSI BACK checked-trig verifier (option B) — test-only seal

Archive: `platform31-ssi-back-verifier.O7Qukx`. Prior `platform31-ssi-back-trig-point.oDbLJv` is read-only and untouched.
Worktree: `/tmp/opencode/platform31-native-red.tgdMzJ/solidcore`, baseline HEAD `b8847093a112c576a5da026969be3a409e37cc39`,
candidate diff `555eeb08a8042b92d78b8cf64d2c7445153c056ab3fb212629471bc32ef7de6a`.
`p1.baseline.rs` SHA-256 `7d9e5a6ebc9413559de422a27cae2d7ad9dcfa357fecc3efab21f599d059f673`; durable backup
`/home/hyjing/.cache/intcad-platform-ci/platform31-ssi-worktree-backup.eJu78t/full-555eeb08.diff`
matches the before/after diff. Rust 1.99.1, `--locked --offline`. Test-only; no production edits.

## A. Absence of refusal under the widened primitives

The module no longer uses the relative-plus-`1e-300`-floor `Ivl`. Its local `Ivl` is monotone:
`checked`, `Add`, `Sub`, `Mul`, `Div` each round the two endpoints outward by exactly one
`next_down`/`next_up`, so padding cannot jump past an adjacent binary64 input. The q input policy is
separate and fixed: `E = round_up(0.5*ulp(Q_MAX))`; band q is `[q_lo-E,q_hi+E]`, point q is
`[q_r-E,q_r+E]` with `q_r` inside the reused reviewed hull `[2.56739074444566977e-14,1.41421989390253970e-5]`,
so point q ⊆ band q. Per-stage inclusion is asserted for q, atan, angle_rad, angle_deg, sin, cos,
radius, height and xyz.

For the certified bands `SWEEP_LO > EFF_ZERO` is asserted (`0.999989999999998 > 1e-12`), i.e. the
widened input stays far from the Start seam. The End argument is the discrete 90° produced by the
resident conversion (`end_band` checks `angle.to_bits() == NINETY_BITS`); `90*pi/180` lies in
`[0.5*PI_2_HI, 2.0*PI_2_HI]`, so the Sterbenz subtraction `pi/2 - arg` is exact. The scalar guard
`[89.9991,90]` is a separate range for `sin_cos_near_quarter`; the Inside hull is clamped to 90 and
its lower endpoint is 89.9991897116877, above that guard. The K allowance is never applied by moving
the End argument out of the Sterbenz range: it is applied to the cos result magnitude near
`6.123e-17` with the absolute floor `K*2^-68`. The atan LO/RES combination and outward rounding are
retained.

Precise no-refusal statement for this module: every binary64 `u in [u*, u0]` and every binary64 `v`
in `[SWEEP_LO, ...dcd0]` (Inside) or `[...dcd1, 1]` (End) yields `Ok`, with no typed `Unknown` branch
taken on this fixture. The branches that can refuse in principle stay typed (`Unsupported`,
`OutOfRange`, `Unknown`) with exact reasons; none is reached.

## B. Option B verifier — unchanged std evaluator bounded in K-inflated boxes

No evaluator change. The checked chain is a reference object: stored resident rational polar + native
branches, exact trig at the intervening rounded arguments. It retains the approximately circular
net and the discrete End→90° mapping; it does not claim an ideal circle or an all-real continuous-UV
chain.

Parameter `K = 2^k` (k configurable, default 10). k=0 is the exact-rounded reference (allowance 0);
for k>=1 the assumption is “platform atan2/sin/cos return within K ulp of the true value on the
admitted arguments”. Inflation is applied at the trig stages only: atan and angle_rad by
`±K*ulp`, sin/cos by `±K*ulp(result)` with the `K*2^-68` absolute floor for cos near zero. Degree
conversions, branch decisions and the position intervals are replayed outward; there is no final
magic δ.

Clamp question: the k=10 atan allowance does cross 90° at the Inside edge
(`clamp_margin_deg = -1.166711e-11`). Propagation follows the native semantics, cited as
`geom/extent1d.rs:815-824` (`contains_periodic_value`, tol<=0 uses `EFF_ZERO_DEG`), the ellipse
periodic mapping and clamp (`curve/ellipse/p2.rs:1232-1237`, `:1310-1314`), and the STEP-domain clamp
in `surface/cone/p1.rs:2917-2942` (`evaluate_step_into` clamps when `contains_point(uv, 0.0)` fails).
`clamp_step` mirrors that and returns typed `Unknown` if the allowance leaves the periodic-contains
range; the test asserts the widened hi is pulled back to exactly 90. At k=0 and k=1 the allowance
stays below 90 and the clamp is a no-op.

Verifier boxes (mm; target 4e-5):

| k | K | Inside widths (x,y,z) | End widths (x,y,z) | max δ vs checked | margin |
|---|---|---|---|---|---|
| 0 | 0 | 1.296152e-6, 2.000067e-12, 2.828440e-7 | 1.296152e-6, 4.857226e-17, 8.326673e-17 | 0 | 3.870385e-5 |
| 1 | 2 | 1.296152e-6, 2.000091e-12, 2.828440e-7 | 1.296152e-6, 7.285839e-17, 8.326673e-17 | 1.387779e-17 | 3.870385e-5 |
| 10 | 1024 | 1.296152e-6, 2.009167e-12, 2.828440e-7 | 1.296152e-6, 9.148932e-15, 8.326673e-17 | 4.551914e-15 | 3.870385e-5 |

At k=10 the per-coordinate δ is Inside `[0, 4.551914e-15, 4.551914e-15]`, End
`[0, 4.551914e-15, 0]`; this is below the reviewer’s 1.6e-14 estimate and leaves 3.87e-5 mm margin.

Runtime witness (`witness_std`): the unchanged `Cone::evaluate_point` lies inside the K=10
per-input XYZ interval at 264 deterministic UVs (corners, `...dcd0`/`...dcd1`, generator endpoints,
`v=1`), 264/264. A fake std point offset by 1e-3 mm is refused with the typed marker
`std point outside K-inflated per-input interval`.

The composed checked point (midpoint scalar selection, native rounded position formula) lies in its
per-input XYZ interval and hence in the corresponding band box at all 264 UVs. Host-only comparison
to std: max abs 1.110223e-16 mm, max ulp 1. Max per-input point widths: q 6.776264e-21,
angle_deg 8.526513e-14, sin 1.332268e-15, cos 2.664552e-15, height 4.996004e-16, xyz 1.110223e-15.

## RED / GREEN

Green exits 0. Seven REDs each exit 101 with a distinct marker checked by `COMMANDS.sh`:
scalar `sin reference`; branch/order `composed generator branch/order`; bound
`composed cos(90) bound`; shared-q point `point q policy inclusion`; missing clamp propagation
`inside_band: STEP domain containment not proven`; end-only inflation `verifier stage inflation`;
k mismatch `point k mismatch`. fmt exits 0; Clippy exits 0 with 0 diagnostics in the appended
region: the only p1.rs diagnostics are the three pre-existing baseline lines 4984/4987/4989, and
nothing points at line >= 5375 (the baseline file is 5374 lines).

## Precise statement and non-claims

IF the platform `atan2`/`sin`/`cos` satisfy the K-ulp precondition on the admitted arguments, THEN
for every binary64 UV in the certified bands the **unchanged** std-backed `Cone::evaluate_point`
lies in `box_K` (the k=10 verifier boxes above), for this exact resident BACK cone/polar.

NOT claimed: the precondition itself on any platform; points from std/libm beyond the 264-UV witness;
other cones or parameter ranges; derivatives; ARC; 3D deviation of the terminal join; trims; installed
closure.

Target libm documentation, local-only check: no public accuracy documentation for
`x86_64-linux-gnu` glibc, `x86_64-windows-msvc` UCRT, or `aarch64-apple-darwin` libsystem_m was
found in this environment, so the K-ulp precondition for those targets is **unknown** here. No
accuracy claim is invented.

## Seal

`p1.green.rs` = baseline + `q_reviewed.rs` + `test_module.rs` (SHA-256
`751362456f6fabf5a7370a310c7d661a32ede0d00ced58665e022ac28a383162`). `patches/test.patch` and seven
`patches/red_*.patch` apply with `patch -p1` to `p1.baseline.rs` and reproduce the archived files
exactly; `COMMANDS.sh` re-runs green, all seven REDs, fmt, Clippy and patch reproduction and exits 0.
`SHA256SUMS` lists every archived file except itself.
