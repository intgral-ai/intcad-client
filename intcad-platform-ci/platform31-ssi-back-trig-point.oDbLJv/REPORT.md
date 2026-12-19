# Composed checked point evaluator and shared q policy (test-only)

Private, bounded follow-up to `platform31-ssi-back-trig-rigor.oUzxX6` (read-only).  The prior seal proved a whole-span enclosure for the checked **interval-selection** evaluator; this seal closes the point/band selection gap by using ONE shared interval-input policy and by implementing a composed **checked point** evaluator with per-stage inclusion.  No production evaluator, default, tolerance, branch, caller, install, CCI/Platform/pin/Docs/commit/push, delegation or full-suite change.

## Identity and baseline

- Worktree: `/tmp/opencode/platform31-native-red.tgdMzJ/solidcore`
- HEAD: `b8847093a112c576a5da026969be3a409e37cc39`
- Full eight-file diff before/after:
  `555eeb08a8042b92d78b8cf64d2c7445153c056ab3fb212629471bc32ef7de6a`
- p1: `7d9e5a6ebc9413559de422a27cae2d7ad9dcfa357fecc3efab21f599d059f673`
- Cargo.lock: `1182973fcb3a5348814042dbe8de563d4fae2ee2cc27202278a843d10c5ad379`
- Eight tracked `M`, no untracked, `git diff --check` clean.
- Durable diff backup (read-only):
  `/home/hyjing/.cache/intcad-platform-ci/platform31-ssi-worktree-backup.eJu78t/full-555eeb08.diff`
  sha256 `555eeb08...`.
- Archive: `platform31-ssi-back-trig-point.oDbLJv` (fresh `mktemp -d`),
  prior `oUzxX6` untouched.

## 1. One shared interval-input policy (closes the gap)

`Q_HALF_ULP = round_up(0.5 * ulp(Q_MAX))` is a fixed uniform half-ulp bound for
every q in `[0, Q_MAX]`.

- Band q input: `q_band = [q_lo - E, q_hi + E]` (the reviewed q hull endpoints,
   expanded by the same E), used by the whole-span band atan.
- Point q input: `q_pt = [q_r - E, q_r + E]` for the scalar native q `q_r` of the
   point.  Since `q_r` is proven inside the reviewed q hull, `q_pt ⊆ q_band` for
   every point.  The scalar `atan2_near_quarter` uses the same `q_input_scalar`.

Per-stage inclusion is proven (and asserted) for every point: `q_pt ⊆ q_band`,
`atan(q_pt) ⊆ atan(q_band)`, `angle_rad`, `angle_deg`, `sin`, `cos`, `radius`,
`height`, and `xyz` are each stage-subset (each stage function is
inclusion-monotone in its interval input; radius is the constant base; height is
the interval linear generator map).  The midpoint scalars are each selected from
their certified per-input interval; the native rounded position formula is used;
the resulting Point3 lies in the per-input xyz interval, and that interval is
⊆ the band xyz box.

## 2. Composed checked point evaluator

`point_enclosure(cone, inside_band, end_band, u, v)`:

1. `band_is_end(v)` with the explicit classification argument: the natural support
   is bit-bound `[0,1]` and the distance-to-end `1-v` is monotone.  Far from Start,
   `1-v > EFF_ZERO` up to `...dcd0` (Inside) and `1-v <= EFF_ZERO` from
   `...dcd1 = ...dcd0.next_up()` (End); the adjacent bit-bound checks establish
   both bands.
2. Generator `u in [u*, u0]`; bounded linear height map; radius from checked
   `tan(+0)`, finite height, positive base.
3. Inside: scalar native polar point at v, local `dx,dy`, `q = dx/(ratio*dy)`;
   `q` is checked inside the reviewed q hull; then the shared `q_pt`, atan,
   degrees, table seam (`PolarConversion` move flags false for the singleton v),
   periodic identity (first branch), checked sin/cos.
4. End: exact native End mapping `90` (no step_inversion), same generator/radius
   and position formula; table seam discharged for the singleton v.
5. Midpoint scalars from the stage intervals, native rounded position formula;
   point in per-input xyz interval; per-input xyz ⊆ band xyz.

Dense deterministic check: 264 UVs (corners, band-adjacent `...dcd0`/`...dcd1`,
generator endpoints, sweep `v=1`), all checked points in the corresponding band
box; all stage intervals are subsets; std `Cone::evaluate_point` comparison:
max coordinate difference `0`, max ulp `0`, std point inside the per-input xyz
interval `264/264` (host evidence only).

## 3. Smaller reviewer items

- Sterbenz/LO/RES is documented: `arg in [ARG_MIN, PI_2_HI]`, `PI_2_HI/2 <
  ARG_MIN`, so `arg-PI_2_HI` is exact by Sterbenz; `-LO +/- RES` is combined
  separately and each endpoint is rounded outward by `Ivl::checked`; no single
  f64 `HI+LO` is formed.  `pi_2_ivl` includes the sum rounding explicitly.
- The `|delta|` bounded-away-from-zero comment is narrowed to the scalar checked
  path; it does not claim an interval delta excludes zero.
- Direct guard tests: positive x whose quotient rounds to zero refuses
  (`atan2_near_quarter(1e308, 1e-300)`); positive q below `1e-30` refuses
  (`atan2_near_quarter(1, 1e-40)`).
- The branch RED is described as detecting a **discarded generator span**
  (constant bottom height).
- Classification argument is explicit in `band_is_end`/`end_band` (monotone
  distance, bit-bound `[0,1]`, far from Start, adjacent Inside/End).
- No manual upper clips: the whole-span atan/degree bounds are checked against
  `pi/2`/90 and otherwise typed `Unknown`.

## 4. Results (regenerated)

- Reviewed q hull: `[2.56739074444566977e-14, 1.41421989390253970e-5]`.
- Band XYZ widths (mm, target `4e-5`):
  - Inside: `[1.296152e-6, 2.000081e-12, 2.828440e-7]`
  - End: `[1.296152e-6, 6.245005e-17, 9.714451e-17]`
- Max point per-input widths:
  `q=1.016440e-20`, `angle_deg=1.278977e-13`, `sin=1.776357e-15`,
  `cos=4.218881e-15`, `height=6.661338e-16`, `xyz=1.554312e-15`.
- Band sample counts asserted; point count `264` asserted.

## 5. RED/GREEN

Four RED mutations, each exit `101` with a COMMANDS-checked marker:
- scalar stub sin/cos -> `sin reference`;
- composed branch/order discarded generator span -> `composed generator branch/order`;
- composed outward bound dropped cos -> `composed cos(90) bound`;
- point path wider/unshared q policy -> `point q policy inclusion`.

GREEN exit `0`; `fmt=0`; Clippy exit `0` with 234 baseline warnings and 0 in the
appended region.

## 6. Precise proven statement

**Proven:** for every binary64 UV with `v ∈ [sweep_lo, ...dcd0]` or
`v ∈ [...dcd1, 1]` and `u ∈ [u*, u0]`, the composed checked point evaluator
output lies in the corresponding band XYZ box.  The proof is the shared uniform
q policy plus per-stage interval inclusion and the midpoint construction; the
264-point dense set is a check, not the proof.

**Not proven:** std/libm `Cone::evaluate_point` output (host diagnostic only),
other cones/surfaces/ranges, derivatives, or production wiring.  No `Unknown`
was reached; unprovable branches remain typed `Unknown` with exact reasons.

## Non-claims

Test-only prototype; one actual chart fixture and one bounded sweep.  No
production edit, exact-real tensor/ideal radius substitution, CCI/Platform/pins/
Docs/commit/push/delegation or full suite.
