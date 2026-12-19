
# SSI BACK checked-trig rigor: whole-span outward enclosure (test-only)

Private, bounded, test-only follow-up to `platform31-ssi-back-trig-prototype.P5qR8w` (accepted as feasibility; its XYZ widths were not a rigorous whole-span enclosure).  This seal replaces the asserted `DD_OP_ERR=1e-29` budget with outward interval bounds derived from the actual operation sequence, and proves the composition over the whole span.  The prior seals (`P5qR8w`, `R7vN2s`, `Q4mZ7k`) are untouched.  No production evaluator, default, tolerance, branch, caller, install, CCI/Platform/pin/Docs/commit/push, delegation or full-suite change.

## Identity and baseline

- Worktree: `/tmp/opencode/platform31-native-red.tgdMzJ/solidcore`
- HEAD: `b8847093a112c576a5da026969be3a409e37cc39`
- Full eight-file diff before and after:
  `555eeb08a8042b92d78b8cf64d2c7445153c056ab3fb212629471bc32ef7de6a`
- p1: `7d9e5a6ebc9413559de422a27cae2d7ad9dcfa357fecc3efab21f599d059f673`
- Cargo.lock: `1182973fcb3a5348814042dbe8de563d4fae2ee2cc27202278a843d10c5ad379`
- Eight tracked `M` entries, no untracked file, `git diff --check` clean.
- Durable diff backup:
  `/home/hyjing/.cache/intcad-platform-ci/platform31-ssi-worktree-backup.eJu78t/full-555eeb08.diff`
  (sha256 `555eeb08...`, byte-identical to the sealed full diff).
- Archive: `platform31-ssi-back-trig-rigor.oUzxX6` (fresh, from `mktemp -d`).

## Assumed binary64 model (explicit preconditions)

IEEE-754 binary64, round-to-nearest-even, gradual underflow; no FMA/contraction,
no fast-math/reassociation; SSE2/NEON binary64 (x87 extended precision excluded).
Every certified interval is the existing `Ivl` outward interval: each operation
widens by `|x|*2.3e-16 + 1e-300`, which encloses the RNE result.  No double-double,
no Dekker splitter, no `two_prod`, no `quick_two_sum` is used in the certified
path; therefore splitter overflow and the `quick_two_sum` precondition do not
arise.  The certified budget is the derived interval width, not a constant.

## Derived bounds (whole span, not endpoints + monotonicity)

### Coefficients and pi/2

A coefficient `c` is the actual f64 value; the exact rational coefficient lies in
`C(c) = [c - 0.5ulp(c), c + 0.5ulp(c)]` (constructed with `Ivl::checked`).  The
exact `pi/2` is `HI + LO + residual`, with `HI = 0x3ff921fb54442d18`,
`LO = 0x3c91a62633145c07` and the offline residual bound `1.5e-33`.  `HI+LO` is
not representable in one f64, so the pi/2 interval is

```
PI2 = [HI - LO - RES - 0.5ulp(HI), HI + LO + RES + 0.5ulp(HI)]
```

(outward).  For the sin/cos low part, `delta = arg - pi/2` is formed as
`(arg - HI) - LO - RES`, because on the guarded range `arg-HI` is exact by
Sterbenz; only the small `LO`/`RES` part is combined.  The a=90 singleton therefore
has `delta ∈ [-LO-RES, -LO+RES]` with absolute width ~1e-32, preserving
`cos(90) ≈ 6.123233995736766e-17` (sin rounds to 1).

### atan

`atan(q) = q - q^3/3 + q^5/5 - q^7/7 + R`, `R ∈ [0, |q|^9/9]`.  The certified
interval is the outward `Ivl` evaluation of this exact operation sequence over
the whole q hull, using `C(1/3)`, `C(1/5)`, `C(1/7)`, the outward q powers, and
`[0, round_up(|q|^9_upper * C(1/9).hi)]`.  `pi/2 - atan` is then an outward
interval subtraction.  No endpoint monotonicity is assumed.

Guard: finite `y>0` and finite `x>=0` are checked **before** division; negative
nonzero `x` is refused even if it would divide to `-0`.  `q = x/y`; `q == 0` is
accepted only when `x == 0` (a nonzero quotient rounding to zero is refused);
nonzero `q` must be `>= 1e-30` (underflow/normal-magnitude guard) and the half-ulp
`round_up(0.5*(next_up(q)-q))` must be positive, else refusal.  The true q lies in
the outward `[q-q_err, q+q_err]`; the whole hull is evaluated.

### sin/cos

`sin(arg)=cos(delta) = 1 - d^2/2 + d^4/24 - d^6/720 + R_c`,
`cos(arg)=-sin(delta) = -(d - d^3/6 + d^5/120 - d^7/5040 + R_s)`, with
`R_c ∈ ±|d|^8/8!` and `R_s ∈ ±|d|^9/9!`.  The intervals are the outward `Ivl`
evaluation over the whole `delta` hull with `C(1/2)`, `C(1/24)`, `C(1/720)`,
`C(1/6)`, `C(1/120)`, `C(1/5040)` and the derived remainder magnitudes.  This is
an absolute bound; at a=90 the cos interval resolves `6.123e-17`.

## Composition proofs (whole span, not probes)

1. **q proof bound to the evaluated polar.**  `q_reviewed::inside_q_hull(&cone)`
   now takes the exact resident `Cone`; it does not rebuild another.  The q hull
   used by the composition is the reviewed outward hull on that polar.
2. **`+TWO_PI` not taken.**  The whole-span atan output interval has `lo > 0`;
   otherwise typed `Unknown`.
3. **`contains_periodic_value` first branch.**  `Extent1d::contains_value`
   (extent1d.rs:490-492) is `v >= min-zero && v <= max+zero`.  The angle hull
   satisfies both inequalities, so it is contained for every v.  The first branch
   of `contains_periodic_value` (extent1d.rs:815-824) then returns
   `periodic_value = v`.  The 65 probes are gone.
4. **Ellipse 360 seam.**  The seam-to-min conjunct (ellipse/p2.rs around 1320-1328)
   requires domain length 360; this BACK STEP domain is 90, so it is false.
5. **PolarConversion table seam (both bands).**  The separate seam block
   (ellipse/p1.rs around 295-340) is discharged: for the Inside band
   `nurbs_hull.lo > k0 + scaled_zero`, so `move_to_min` is false; for both bands
   `angle_hull.lo > angles[0] + EFF_ZERO_DEG`, so `move_to_max` is false.
   `is_closed_base` is short-circuited and no +/-360 move occurs.
6. **Adjacent classes and exact End mapping.**  `...dcd0` is native Inside,
   `...dcd1 = ...dcd0.next_up()` is native End; `convert_t_from_nurbs_to_step`
   returns exactly 90 at the End (the native End branch, no `step_inversion`).
7. **Bounded generator branch.**  `SurfOfRevolution::is_bounded()` is true, so the
   linear `step_v.min + ((u - nurb_u.min)/nurb_u.length)*step_v.length` branch is
   the executable one; the unbounded branch is not modeled and would be `Unknown`.
8. **STEP domain / clamp.**  The angle and height hulls are proven inside
   `anal_uv_domain`, so `evaluate_step_into`'s clamp is not taken.  The old manual
   upper clips are removed; the whole-span atan/degree bounds are checked to stay
   below `pi/2` / 90 (otherwise typed `Unknown`), not clipped.
9. **Radius constancy.**  `tan(+0)=+0` exactly; height is finite nonnegative; base
   radius is finite positive.  `+0*height=+0`, `base+0=base`, so
   `radius(v)=base_radius` exactly.  No std-backed radius calls are used.

## Results

- Reviewed q hull: `[2.56739074444566977e-14, 1.41421989390253970e-5]`.
- XYZ widths (mm), target `4e-5`:
  - Inside `[u*, u0] x [sweep_lo, ...dcd0]`:
    `[1.296152e-6, 2.000081e-12, 2.828440e-7]`.
  - End band (constant 90) `[u*, u0] x [...dcd1, 1]`:
    `[1.296152e-6, 6.245005e-17, 9.714451e-17]`.
  All finite and far below `4e-5`.  These are whole-span outward enclosures of the
  checked-implementation evaluator, not std/libm.
- Host std diagnostic: atan2 `257/257` std results inside, max ulp `1`; sin/cos
  `514/514` inside, max ulp `1`.  Native rectangle corners: `4/4` inside the
  Inside box and `4/4` inside the End box, max excess `0`.  Host evidence only,
  not a cross-platform proof.
- Sample counts are asserted (`257`, `514`, `4`, `4`), not just logged.

## Tests and RED/GREEN

- Guards/refusals (y<=0, negative x before division, q out of range/nonzero
  rounding to zero/underflow, arg out of range, nonzero taper).
- Remainder controls on the derived `Ivl` bounds.
- Offline f64 reference containment (three q, three angles, a=90 exact cos).
- Monotonic sanity; double-double constant bits and offline method.
- Three RED mutations, each exit `101` with a COMMANDS-checked marker:
  - scalar: stubbed sin/cos → `sin reference`.
  - composed branch/order: constant generator height → `composed generator branch/order`.
  - composed outward bound: dropped cosine bound → `composed cos(90) bound`.
- GREEN: checked whole-span evaluator passes, `fmt=0`, Clippy exit `0` with 234
  baseline warnings and 0 in the appended region.

## Not proven / typed Unknown

No `Unknown` was reached on this fixture.  The unprovable branches are typed with
the exact reason: `+TWO_PI branch could be taken`; periodic `contains_value`
failure; ellipse 360 seam; `PolarConversion` inside-out/move-to-min/move-to-max;
unbounded generator map; angle outside the proven sin/cos range; STEP domain
containment; half-ulp/underflow q; End conversion not exactly 90.

## Production change proposal (not implemented)

- Call sites: `Cone::evaluate_step_into` (sin/cos and position formula),
  `Ellipse::step_inversion` (atan2, `+TWO_PI`, degrees, periodic mapping, seam),
  `Cone::radius`/`deg2rad` (tan), `Cone::convert_uv_from_nurbs_to_step` (generator map).
- Gate only the proven class/range: bounded zero-taper (`semi_angle_deg == +0`),
  non-inside-out, swapped cylinder/cone, angle in `[89.9991, 90]`, `q in
  [0, 1.41422e-5]`, generator inside the natural support.
- Inside the gate use/propagate `(value, absolute error)` and refuse (`Unknown`)
  on any failed guard; outside the gate keep std/libm or refuse, with no silent
  std fallback inside the gate.  Requires a `CheckedPoint3`/interval API and caller
  plumbing (cache/drop/pcurve/trim); no production edit here.

## Non-claims

Test-only prototype; one actual chart fixture and one bounded sweep.  Not an
all-curve/all-BACK guarantee.  The box encloses the checked-implementation
evaluator, not std/libm; host comparisons are not cross-platform proofs.  No
production edit, exact-real tensor/ideal radius substitution, CCI/Platform/pins/
Docs/commit/push/delegation or full suite.
