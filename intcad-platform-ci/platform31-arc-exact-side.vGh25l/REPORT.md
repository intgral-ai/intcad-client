# Platform #31 exact-real oriented side of ARC(lambda) against F6 / LU12

Status: **private read-only diagnostic**. Exact rational arithmetic only, offline.
Not a qualification, fix, product change, pin, install, or SSI-success claim.
Scale 0.01x only. No native/Platform edit, no test rerun, no tolerance/CCI
change, no trim creation.

## Identity and inputs

| Item | Value |
|---|---|
| Platform | `764435cc61758ad89d38c46ae6faaf14e82cc5ed` |
| Native | `b8847093a112c576a5da026969be3a409e37cc39` |
| Frozen input | `~/.cache/intcad-platform-ci/platform31-uvside-frozen.IMdqEE/evidence/uv.raw` |
| uv.raw sha256 | `2add5079a71f34657200f98a8a683210b776af2543cd20dde0acf9b6c2d94cae` |
| Manifest check | `sha256sum -c SHA256SUMS` = 0 (all OK) |
| Manifest f5c6281b... | `evidence/uv.raw: OK` |
| Script | `scripts/exact_side.py` (python3 -I, `fractions.Fraction`, no floats in decisions) |
| This run | exit 0, stdout `out/exact_side.stdout`, log `out/exact_side.log` |

Only `scale=0.01` rows of `uv.raw` are used. The two sealed archives under
`~/.cache/intcad-platform-ci` were not touched; all writes are under
`~/.cache/intcad-platform-ci/platform31-arc-exact-side.vGh25l/`.

## Method and exact interpretation

* Every stored binary64 (knots, control coordinates, candidate constants,
  witness `uv_bits`) is converted to the exact rational value of that binary64
  (no decimal re-entry, no native evaluator call).
* A stored net is read as a clamped B-spline with control points
  `(x,y,z,w)` as logged. For the trims used here the weights are uniform:
  either `w=1.0` (E0, E10, E13, E14, E17, E20) or the uniform sentinel
  `w=-DBL_MAX` (E21). Uniform weights cancel from the rational curve, so the
  exact-real u,v curve is the non-rational B-spline through the logged u,v
  control points; z is a 2D marker and is not used. **These are exact-real
  stored curves, not native evaluator output.**
* Each span is a cubic. Span polynomials are obtained by exact de Boor
  evaluation at four rational nodes and exact Lagrange interpolation. A
  self-check compared 288 span/parameter pairs against de Boor: 0 mismatches
  (`out/selfcheck.txt`).
* Candidate: `ARC(lambda) = (alo + lambda*s0*(ahi-alo), 1 - lambda*D)` with
  exact bit values `alo=0x3fd316205085c40b`, `ahi=0x3fe674efd7bd1dfa`,
  `s0=0x3ed24e3384b4cbb1`, `D=0x3ee4f8b588e368f1`. This is an exact straight
  segment; `dv/dlambda = -D`, `du/dlambda = s0*(ahi-alo)`.
* Loop order is **not** logged as a next/prev list; it was reconstructed
  exactly from the logged trim endpoints. Each trim contributes two endpoints;
  matching them gives a unique closed cycle (bit-exact in pre-trim; 1 ULP and
  3 ULP gaps in pre-merge, below).
* Orientation: exact signed area by Green's theorem, `1/2 * integral(u dv - v du)`
  per span with orientation applied; controls cross-checked by the archived
  native `inside-center` / `inside-loop-centroid` facts.

## Trim inventory (actual bounded trims of LU12)

| phase | trim | EU | role/owner | degree | ctrl | rational? | natural domain | endpoints (bits) |
|---|---|---|---|---:|---:|---|---|---|
| post-face-classify-live | E13 | 55 | own/EU55 | 3 | 16 | no (all w=1.0) | [0, 0.096201884344010530] | (3fd316205085c40b,3ff0000000000000) -> (3fda3de13b4607be,0000000000000000) |
| post-face-classify-live | E17 | 71 | own/EU71 | 3 | 7 | no (all w=1.0) | [0.40931437929196762, 0.45402557149124229] | (3fda3de13b4607be,0000000000000000) -> (3fdd14ac3afe2dce,0000000000000000) |
| post-face-classify-live | E10 | 43 | own/EU43 | 3 | 25 | no (all w=1.0) | [0.45402557149124229, 0.70177452217552561] | (3fdd14ac3afe2dce,0000000000000000) -> (3fe674efd7bd1df9,0000000000000000) |
| post-face-classify-live | E14 | 59 | own/EU59 | 1 | 2 | no (all w=1.0) | [0, 1] | (3fe674efd7bd1dfa,0000000000000000) -> (3fe674efd7bd1dfa,3ff0000000000000) |
| post-face-classify-live | E0 | 2 | own/EU2 | 3 | 49 | no (all w=1.0) | [0.29822547782447434, 0.70177452217552538] | (3fd316205085c40b,3ff0000000000000) -> (3fe674efd7bd1df7,3ff0000000000000) |
| pre-trim | E13 | 55 | own/EU55 | 3 | 16 | no (all w=1.0) | [0, 0.096201884344010530] | (3fd316205085c40b,3ff0000000000000) -> (3fda3de13b4607be,0000000000000000) |
| pre-trim | E17 | 71 | own/EU71 | 3 | 7 | no (all w=1.0) | [0.40931437929196762, 0.45402557149124229] | (3fda3de13b4607be,0000000000000000) -> (3fdd14ac3afe2c0e,0000000000000000) |
| pre-trim | E21 | 84 | own/EU84 | 3 | 25 | uniform sentinel w=-DBL_MAX; u,v reduce to non-rational | [0, 0.13123416418111641] | (3fdd14ac3afe2c0e,0000000000000000) -> (3fd342c9851a2b23,3ff0000000000000) |
| pre-trim | E20 | 82 | mate/EU83 | 3 | 4 | no (all w=1.0) | [0.29822547782447434, 0.30074718156635610] | (3fd316205085c40b,3ff0000000000000) -> (3fd342c9851a2b23,3ff0000000000000) |

Weight sentinel note: E21/EU84 is the only net whose logged 4th component is
`0xffefffffffffffff` (uniform `-DBL_MAX`) with z=0, instead of `w=1.0`, z=DBL_MAX.
The exact logged row is preserved in `out/control_polygons.txt`. Interpreted
literally the homogeneous weights are uniform and cancel; the u,v curve is
still the non-rational B-spline. E21 is 0.0027 away from the candidate, so the
verdict does not depend on resolving this sentinel.

## Traversal for FU12 (edgeuse orientation applied) and exact joins

Reconstructed cycle (FU12, LU12, faceuse orientation Same):

* pre-merge: `E13(EU55, Same) -> E17(EU71, Same) -> E10(EU43, Same) -> E14(EU59, Same) -> E0(EU2, Opposite) -> E13`
* pre-trim: `E13(EU55, Same) -> E17(EU71, Same) -> E21(EU84, Same) -> E20(EU82, Opposite, owner EU83) -> E13`

| phase | join (FU12/LU12 order) | end -> start (u,v) | gap |
|---|---|---|---|
| post-face-classify-live | E13(EU55, Same) -> E17(EU71, Same) | (0.41002684391434829347,0) -> (0.41002684391434829347,0) | du=0, dv=0 |
| post-face-classify-live | E17(EU71, Same) -> E10(EU43, Same) | (0.45438676606201233721,0) -> (0.45438676606201233721,0) | du=0, dv=0 |
| post-face-classify-live | E10(EU43, Same) -> E14(EU59, Same) | (0.70177452217552549474,0) -> (0.70177452217552560576,0) | du=1 ULP, dv=0 |
| post-face-classify-live | E14(EU59, Same) -> E0(EU2, Opposite) | (0.70177452217552560576,1) -> (0.70177452217552527269,1) | du=3 ULP, dv=0 |
| post-face-classify-live | E0(EU2, Opposite) -> E13(EU55, Same) | (0.29822547782447433873,1) -> (0.29822547782447433873,1) | du=0, dv=0 |
| pre-trim | E13(EU55, Same) -> E17(EU71, Same) | (0.41002684391434829347,0) -> (0.41002684391434829347,0) | du=0, dv=0 |
| pre-trim | E17(EU71, Same) -> E21(EU84, Same) | (0.45438676606198746821,0) -> (0.45438676606198746821,0) | du=0, dv=0 |
| pre-trim | E21(EU84, Same) -> E20(EU82, Opposite) | (0.30095136640800229655,1) -> (0.30095136640800229655,1) | du=0, dv=0 |
| pre-trim | E20(EU82, Opposite) -> E13(EU55, Same) | (0.29822547782447433873,1) -> (0.29822547782447433873,1) | du=0, dv=0 |

Exact endpoint bits are in `out/control_polygons.txt`. Notable non-zero gaps:
pre-merge E10->E14 is 1 ULP in u, E14->E0 is 3 ULP in u (both at v=0/1);
pre-trim all four joins are bit-exact. The face-domain `ahi`
(`0x3fe674efd7bd1dfa`) equals E14's max u exactly, is 1 ULP above E10's max u
and 3 ULP above E0's max u.

## Loop orientation (exact signed area)

| phase | exact signed area | sign | orientation |
|---|---:|---:|---|
| pre-merge | 0.3425124765331567018655 | + | CCW: loop interior is LEFT of FU12-directed travel |
| pre-trim | 0.02430412599498230912680 | + | CCW: loop interior is LEFT of FU12-directed travel |

Independent control: a shoelace over the control polygons gives
`0.34246336046848564009` (pre-merge) and
`0.024303878711207275030` (pre-trim), same sign
and within the expected control-polygon approximation of the curve
(`out/selfcheck.txt`).

Archived native controls versus exact winding of the same stored loop:

| phase | control point | exact winding | exact verdict | native archived verdict |
|---|---|---:|---|---|
| pre-merge | `inside-center` (0.5,0.5) | 1 | Inside | Inside |
| pre-merge | `inside-loop-centroid` (0.5132376...,0.4) | 1 | Inside | Inside |
| pre-trim | `inside-center` (0.5,0.5) | 0 | Outside | Outside |
| pre-trim | `inside-loop-centroid` (0.3658976...,0.5) | 1 | Inside | Inside |

This is the required cross-check: exact winding reproduces all four archived
Inside/Outside controls, including the pre-trim Inside->Outside change at the
center.

## Non-crossing proof for 0 < lambda <= 1

For each LU12 trim C(t), form `G(t) = cross(X(0) - C(t), d)` with
`d = X(1)-X(0) = (du,dv)`. `G(t)=0` is exactly the condition that the
infinite candidate line meets C(t). Each span is cubic in the span parameter s,
so `G` is a cubic; roots are isolated by exact Sturm sequences on polynomials
with `Fraction` coefficients. Separately, for trims whose control hull is
separated from the closed candidate segment, an exact convex-hull distance
proves no contact without root finding.

| phase | trim | line intersections on the trim | candidate parameter at root | exact hull separation of [X(0),X(1)] | result |
|---|---|---|---|---:|---|
| pre-merge | E13 | 1 (only s=0 on span 0) | lambda=0 | 0 (touches at v0) | no crossing for 0<lambda<=1; intended contact at lambda=0 |
| pre-merge | E0 | 1 (only lambda=0) | lambda=0 | 0 (touches at v0) | E0 is exactly v=1; X(lambda) has v=1-lambda*D<1 for lambda>0 |
| pre-merge | E17 | 0 | - | 1.0062202302... | separated |
| pre-merge | E10 | 1 (infinite-line meeting) | lambda>=88665.77 (certified >1) | 1.0121095780... | separated from the finite segment |
| pre-merge | E14 | 0 | - | 0.4035472831... | separated |
| pre-trim | E13 | 1 (only s=0 on span 0) | lambda=0 | 0 (touches at v0) | no crossing for 0<lambda<=1 |
| pre-trim | E20 | 1 (only lambda=0) | lambda=0 | 0 (touches at v0) | E20 is exactly v=1 (4 ctrl points all v=1); X(lambda) below for lambda>0 |
| pre-trim | E17 | 0 | - | 1.0062202302... | separated |
| pre-trim | E21 | 1 (infinite-line meeting) | lambda>=1547.71 (certified >1) | 0.0027241457... | separated from the finite segment |

The certified `lambda>1` bounds use `min_ctrl_u` (non-negative or uniform
weights, so the curve is in the control hull) and exact division by `du`;
see `out/local_contact.txt`.
For E13 the isolated root is `s=0` on the first span in both phases, i.e. the
candidate parameter is `lambda=0`; no root exists with `0<lambda<=1`.
`G'(0) = -1.6275312963018236590e-7`,
so the contact at lambda=0 is transverse (simple) and `G(s)<0` for small `s>0`,
which places X(lambda) on the LEFT (interior) side of the FU12-directed E13.

For E0 and E20 `v(s) == 1` identically, while `X(lambda).v = 1 - lambda*D`
with `D>0`; hence the only intersection is `lambda=0`, and the intersection is
simple in lambda (nonzero `-D`). The contact at lambda=0 is the shared vertex
v0 `(alo,1) = (0x3fd316205085c40b, 0x3ff0000000000000)`.

## Point facts at the nine sampled lambdas (exact-real vs stored rounded UV)

Exact-real X(lambda) and the archived binary64-rounded UV (`uv_bits` from
`witness point`) are evaluated separately. `winding = +1` is inside a CCW loop;
for a point that is not on the boundary, `winding = 0` means outside.

| phase | lambda | exact-real winding | exact-real verdict | stored-UV winding | stored-UV verdict | rounding (ULP u,v) |
|---|---|---|---|---|---|---|
| post-face-classify-live | lambda=0 | 0 | OnBoundary(v0) | 0 | OnBoundary(v0) | (0, 0) |
| post-face-classify-live | lambda=1e-11 | 1 | Inside | 0 | Outside(w=0, off-boundary) | (0.317276, 0.0992801) |
| post-face-classify-live | lambda=1e-8 | 1 | Inside | 1 | Inside | (0.275951, 0.280075) |
| post-face-classify-live | lambda=1e-6 | 1 | Inside | 1 | Inside | (0.404933, 0.00745259) |
| post-face-classify-live | lambda=band(bits) | 1 | Inside | 1 | Inside | (0.240494, 0.199253) |
| post-face-classify-live | lambda=0.25 | 1 | Inside | 1 | Inside | (0.332246, 0.147518) |
| post-face-classify-live | lambda=0.5 | 1 | Inside | 1 | Inside | (0.335507, 0.295036) |
| post-face-classify-live | lambda=0.75 | 1 | Inside | 1 | Inside | (0.00326106, 0.442554) |
| post-face-classify-live | lambda=1 | 1 | Inside | 1 | Inside | (0.328985, 0.409927) |
| pre-trim | lambda=0 | 0 | OnBoundary(v0) | 0 | OnBoundary(v0) | (0, 0) |
| pre-trim | lambda=1e-11 | 1 | Inside | 0 | Outside(w=0, off-boundary) | (0.317276, 0.0992801) |
| pre-trim | lambda=1e-8 | 1 | Inside | 1 | Inside | (0.275951, 0.280075) |
| pre-trim | lambda=1e-6 | 1 | Inside | 1 | Inside | (0.404933, 0.00745259) |
| pre-trim | lambda=band(bits) | 1 | Inside | 1 | Inside | (0.240494, 0.199253) |
| pre-trim | lambda=0.25 | 1 | Inside | 1 | Inside | (0.332246, 0.147518) |
| pre-trim | lambda=0.5 | 1 | Inside | 1 | Inside | (0.335507, 0.295036) |
| pre-trim | lambda=0.75 | 1 | Inside | 1 | Inside | (0.00326106, 0.442554) |
| pre-trim | lambda=1 | 1 | Inside | 1 | Inside | (0.328985, 0.409927) |

Stored-point nearest trim and exact-real distance bracket (the lower bound is
the control-hull distance; the upper bound is an exact evaluation at the
stationarity foot):

| phase | lambda | stored-UV nearest trim | stored-UV distance bracket |
|---|---|---|---:|
| post-face-classify-live | lambda=0 | E13 | [0, 0] |
| post-face-classify-live | lambda=1e-11 | E13 | [1.233558986658186455441851e-17, 1.372049772909138757842621e-17] |
| post-face-classify-live | lambda=1e-8 | E13 | [4.649657362868609023281470e-15, 5.099971261259579072361383e-15] |
| post-face-classify-live | lambda=1e-6 | E13 | [4.669051284878448305716756e-13, 5.119236972587790951706848e-13] |
| post-face-classify-live | lambda=band(bits) | E13 | [4.670436565022008254462134e-14, 5.120613094849012648834858e-14] |
| post-face-classify-live | lambda=0.25 | E13 | [1.167207352496463283093259e-7, 1.279752221393660007288781e-7] |
| post-face-classify-live | lambda=0.5 | E13 | [2.334414704442380360683692e-7, 2.559501417145329424886565e-7] |
| post-face-classify-live | lambda=0.75 | E13 | [3.501622056938843643776951e-7, 3.839247588377050918874217e-7] |
| post-face-classify-live | lambda=1 | E13 | [4.668829409577400793147358e-7, 5.118990734695504577180913e-7] |
| pre-trim | lambda=0 | E13 | [0, 0] |
| pre-trim | lambda=1e-11 | E13 | [1.233558986658186455441851e-17, 1.372049772909138757842621e-17] |
| pre-trim | lambda=1e-8 | E13 | [4.649657362868609023281470e-15, 5.099971261259579072361383e-15] |
| pre-trim | lambda=1e-6 | E13 | [4.669051284878448305716756e-13, 5.119236972587790951706848e-13] |
| pre-trim | lambda=band(bits) | E13 | [4.670436565022008254462134e-14, 5.120613094849012648834858e-14] |
| pre-trim | lambda=0.25 | E13 | [1.167207352496463283093259e-7, 1.279752221393660007288781e-7] |
| pre-trim | lambda=0.5 | E13 | [2.334414704442380360683692e-7, 2.559501417145329424886565e-7] |
| pre-trim | lambda=0.75 | E13 | [3.501622056938843643776951e-7, 3.839247588377050918874217e-7] |
| pre-trim | lambda=1 | E13 | [4.668829409577400793147358e-7, 5.118990734695504577180913e-7] |

Oriented side at the nearest foot of the exact-real candidate (LEFT = interior
for a CCW loop; E13 is directed v0->v8 by EU55 Same, E0/E20 are directed from
v1/v13 back to v0 by the Opposite edgeuse):

| phase | lambda | trim | sign of cross(T, X-C) | oriented side |
|---|---|---|---:|---|
| post-face-classify-live | 1/100000000000 | E13 | + | left/interior |
| post-face-classify-live | 1/100000000000 | E0 | + | left/interior |
| post-face-classify-live | 1/100000000 | E13 | + | left/interior |
| post-face-classify-live | 1/100000000 | E0 | + | left/interior |
| post-face-classify-live | 1/1000000 | E13 | + | left/interior |
| post-face-classify-live | 1/1000000 | E0 | + | left/interior |
| post-face-classify-live | 1 | E13 | + | left/interior |
| post-face-classify-live | 1 | E0 | + | left/interior |
| pre-trim | 1/100000000000 | E13 | + | left/interior |
| pre-trim | 1/100000000000 | E20 | + | left/interior |
| pre-trim | 1/100000000 | E13 | + | left/interior |
| pre-trim | 1/100000000 | E20 | + | left/interior |
| pre-trim | 1/1000000 | E13 | + | left/interior |
| pre-trim | 1/1000000 | E20 | + | left/interior |
| pre-trim | 1 | E13 | + | left/interior |
| pre-trim | 1 | E20 | + | left/interior |

Key rounding fact: at `lambda=1e-11` the exact-real u is
`0.2982254778244743563407`
(`alo + 1.761...e-17`), still strictly right of E13 and **inside**. The
archived binary64 u is `alo` exactly, and v is `1 - 1 ULP`. That stored point
is strictly **outside**: the run's exact ray crossing at E13 now lies at
`u = 0.29822547782447435255... > alo`, while at `lambda=1e-11` exact it lies at
`u = 0.29822547782447435118... < X_u`. The exact-real u shift is
`1.7612353279e-17` = `0.317 ULP` at this magnitude, so binary64 rounds it down
to `alo`. Full crossing lists are in `out/crossing_detail.txt`. The
sub-ULP u round-down therefore flips the exact point's oriented side from
interior to exterior; the v round-down does not change the conclusion for the
other eight points.

At `lambda=0` both representations are exactly the boundary vertex v0, so no
oriented side is defined there (intended contact).

## Oriented interior/exterior verdict for FU12 / LU12

* Loop LU12 is CCW in UV from exact signed area: interior is LEFT of each
  FU12-directed trim.
* `X(lambda)` is strictly interior for every `0 < lambda <= 1`:
  exact winding `+1` at `lambda = 1e-11, 1e-8, 1e-6, band, 0.25, 0.5, 0.75, 1`
  (both phases), and no trim crossing exists on `(0,1]`. Since the winding
  cannot change without a boundary crossing, this proves the whole open
  interval, not only the samples.
* Direct nearest-foot side signs at `lambda = 1e-11, 1e-8, 1e-6, 1` give
  `cross(T, X-C) > 0` (LEFT/interior) for E13 and for E0/E20 in both phases
  (`out/exact_side.json:side_rows`).
* At `lambda=0` the candidate is exactly on the boundary at v0 (E13's endpoint,
  E20/E0's endpoint); it is not an interior/exterior classification.
* Therefore the non-tolerant oriented verdict of the exact-real stored
  candidate is **INTERIOR of FU12/LU12 for 0 < lambda <= 1, touching the
  boundary only at lambda=0**. It does not cross any bounded LU12 trim.
* The archived binary64-rounded sample at `lambda=1e-11` is the sole nonzero
  sampled exception: exact-real **Inside**, stored-rounded **Outside**, due to
  the u rounding to `alo` described above. The other seven nonzero stored
  samples are Inside; `lambda=0` is the boundary vertex.

## Candidate-to-trim minimum distances / lower bounds over lambda in [lambda0,1]

Curved-trim numbers are **certified lower bounds** from the exact convex hull
of the logged control points (curve containment for non-negative or uniform
weights), using the candidate subsegment `[X(lambda0), X(1)]`. For the exactly
horizontal E0/E20 the distance is exact: `lambda*D`, minimized at `lambda0`.
E13's exact-real distance brackets are also listed separately below.

| phase | lambda0 | E13 lower d | E0/E20 exact min d | E17 lower d | E21 lower d | E10 lower d | E14 lower d |
|---|---:|---:|---:|---:|---:|---:|---:|
| post-face-classify-live | 1e-11 | 4.668829409338031048049880e-18 | 1.000000000000000081803e-16 | 1.006220230240692699307223 | - | 1.012109578046544310649935 | 0.4035472831157233169477455 |
| post-face-classify-live | 1e-8 | 4.668829409338031048049880e-15 | 1.000000000000000081803e-13 | 1.006220230240692699307223 | - | 1.012109578046544310649935 | 0.4035472831157233169477455 |
| post-face-classify-live | 1e-6 | 4.668829409338031048049880e-13 | 1.000000000000000081803e-11 | 1.006220230240692699307223 | - | 1.012109578046544310649935 | 0.4035472831157233169477455 |
| pre-trim | 1e-11 | 4.668829409338031048049880e-18 | 1.000000000000000081803e-16 | 1.006220230240692699307223 | 0.002724145702639858099891079 | - | - |
| pre-trim | 1e-8 | 4.668829409338031048049880e-15 | 1.000000000000000081803e-13 | 1.006220230240692699307223 | 0.002724145702639858099891079 | - | - |
| pre-trim | 1e-6 | 4.668829409338031048049880e-13 | 1.000000000000000081803e-11 | 1.006220230240692699307223 | 0.002724145702639858099891079 | - | - |

Exact-real candidate nearest-trim brackets (stationarity roots of the exact
squared-distance polynomial plus the exact hull lower bound; `out/candidate_exact_dist.txt`):

| phase | lambda | nearest | distance bracket | foot span-local s |
|---|---:|---|---:|---:|
| pre-merge | 1e-11 | E13 | [4.668829409e-18, 5.119014937e-18] | 3.1896e-16 |
| pre-merge | 1e-8 | E13 | [4.668829409e-15, 5.119014935e-15] | 3.1896e-13 |
| pre-merge | 1e-6 | E13 | [4.668829409e-13, 5.119014935e-13] | 3.1896e-11 |
| pre-merge | 1 | E13 | [4.668829409e-7, 5.118990734e-7] | 3.1896e-5 |
| pre-trim | 1e-11 | E13 | [4.668829409e-18, 5.119014937e-18] | 3.1896e-16 |
| pre-trim | 1e-8 | E13 | [4.668829409e-15, 5.119014935e-15] | 3.1896e-13 |
| pre-trim | 1e-6 | E13 | [4.668829409e-13, 5.119014935e-13] | 3.1896e-11 |
| pre-trim | 1 | E13 | [4.668829409e-7, 5.118990734e-7] | 3.1896e-5 |

At `lambda>=0.25` these exact-real E13 distances agree with the archived
native distances to the printed digits (e.g. lambda=1: `5.118990734e-7`
native vs `5.118990734e-7` exact-stored-net upper). At small lambda the
archived native numbers differ (see caveats).

## What is proven, and what is not

**Proven (exact rational arithmetic, exact-real stored nets):**

1. The trim degrees, control polygons, natural domains, FU12 traversal
   directions, endpoints, and the join gaps in the table above.
2. LU12 orientation: exact signed area is positive (CCW) at both phases, with
   independent shoelace and archived-control cross-checks.
3. No bounded LU12 trim is crossed by `X(lambda)` for `0 < lambda <= 1`.
   E13 and E0/E20 meet the candidate only at `lambda=0` (transverse/simple
   contact at v0); E17/E10/E14/E21 are separated (exact hull lower bounds,
   and their only infinite-line meetings are certified at `lambda>1`).
4. Exact-real `X(lambda)` is interior for every `0 < lambda <= 1` (winding
   `+1`, constant across the interval because no boundary crossing exists).
5. Per-sample exact-real and stored-UV point facts, including the
   `lambda=1e-11` exact-real-Inside / rounded-Outside flip.
6. Candidate-to-trim exact or certified lower-bound distances above.

**Not proven / out of scope:**

* Native evaluator rounding. The native classifier evaluates with binary64
  arithmetic (and possibly a different base curve than the logged `slot_base`);
  this report does not reproduce that evaluator. It can shift a point by ~1 ULP
  (as at `lambda=1e-11`) and shift a nearest foot/distance at small lambda.
* The tolerant classifier outcome. `tol_uv ~ 1.3588e-5` makes every one of these
  samples Boundary/Unknown; exact arithmetic deliberately does not use the
  tolerance. This report supplies the non-tolerant side, not a re-classification
  under tolerance.
* Installed closure, trim creation, whole-face validity, LU13, other faces/loops,
  other scales, and 1x. The F6/LU12 stored trims at 0.01x are all that is proven.
* The E21 uniform sentinel weight encoding; its exact logged row is reported and
  the verdict does not depend on it (0.0027 separation).
* Whether the archived native nearest-foot search reports the exact-real
  nearest trim at small lambda. It reports E20/E0 at lambda<=1e-11 and E13
  thereafter; exact-real stored-net nearest is E13 at all lambda>0, including
  1e-11 (distance ~5.1e-18 vs 1.0e-16 to the horizontal trims). At lambda>=0.25
  the two agree numerically.

### Native vs exact-real distance difference at small lambda

Native (RESULT.md) reports E13 distances `8.5516e-15` at `1e-8`,
`8.4938e-13` at `1e-6`, `8.4855e-14` at band; exact-real stored-net brackets
are `~5.12e-15`, `~5.12e-13`, `~5.12e-14` (ratios ~1.66 at small lambda).
At `lambda>=0.25` they match to the printed digits. The exact arithmetic here
does not reproduce the native foot/distance; the cause is not established and
is not guessed. It does not change the side verdict: both evaluate the same
side of E13, far inside the native tolerance.

## Missing / ambiguous rows

No required LU12 trim net is missing at either phase. Exact ground truth used:

* pre-merge owners EU2 (E0), EU43 (E10), EU55 (E13), EU59 (E14), EU71 (E17).
* pre-trim owners EU55 (E13), EU71 (E17), EU84 (E21), EU83 (E20, consumed as
  EU82/EU83 with the logged EU82 `Opposite` orientation).

Ambiguity: E21/EU84 `w=0xffefffffffffffff` sentinel (exact raw row in
`out/control_polygons.txt`); no other net has non-unit weights. E17's pre-merge
and pre-trim nets have different hashes despite the same knots/domain: their
last control point differs by 1 ULP (`0x3fdd14ac3afe2dce` vs
`0x3fdd14ac3afe2c0e`); the exact values used are the per-phase logged ones.

## Artifacts

`input/uv.raw`, `input/RESULT.md`; `scripts/exact_side.py`,
`scripts/make_report.py`; `out/exact_side.stdout`, `out/exact_side.stderr`,
`out/exact_side.log`, `out/exact_side.json`, `out/control_polygons.txt`,
`out/crossing_detail.txt`, `out/local_contact.txt`, `out/selfcheck.txt`,
`out/candidate_exact_dist.txt`, `out/dump_nets.stdout`, `out/nets/`.
Non-self-referential `SHA256SUMS` is generated after this report.

## Full control polygons (exact-real u,v of the logged nets)

### post-face-classify-live
**E13 / EU55** (3, 16 ctrl, orient Same)
```
 0: 0.2982254778244743387283222 , 1   bits=(3fd316205085c40b,3ff0000000000000)
 1: 0.3113227645019118750013831 , 0.8948329578421415630984370   bits=(3fd3ecb651024e2c,3feca278ba2a1407)
 2: 0.3240465287940287875123602 , 0.7990813344481055846557638   bits=(3fd4bd2da6e35f0b,3fe9921304c98e8e)
 3: 0.3363401660016420713361640 , 0.7043669815430341207829201   bits=(3fd58698e753ba98,3fe68a2c9fc38193)
 4: 0.3426119126632313771629867 , 0.6560473169388841840898863   bits=(3fd5ed5a8406f317,3fe4fe56f15c3199)
 5: 0.3487754221921808284179178 , 0.6079807116009056100480734   bits=(3fd6525625fdb254,3fe37493f71d971f)
 6: 0.3548194796741490630864746 , 0.5592402787900037086643579   bits=(3fd6b55cc34bca0c,3fe1e54bde8049a2)
 7: 0.3608635371561172977550314 , 0.5104998459791018072806423   bits=(3fd718636099e1c4,3fe05603c5e2fc25)
 8: 0.3667881299779394144167100 , 0.4611022321531506595881922   bits=(3fd77974ebb43d64,3fdd82b2efcd76e5)
 9: 0.3725847826058971135054776 , 0.4096415682029747595827018   bits=(3fd7d86dd811e4ee,3fda379144a0e43b)
10: 0.3791673648343085178957779 , 0.3512036948781370737648899   bits=(3fd8444731eb2073,3fd67a1f0fef19fe)
11: 0.3856101289237490736816483 , 0.2898780548592868600010775   bits=(3fd8add61b2ef755,3fd28d5caf5cb802)
12: 0.3918642163911120746000449 , 0.2230945743379126322558648   bits=(3fd9144da677d6ef,3fcc8e5cee5922d6)
13: 0.3981183038584750755184416 , 0.1563110938165383489995008   bits=(3fd97ac531c0b689,3fc402007df8d5a6)
14: 0.4041837203818638424301923 , 0.08426926622508865150074087   bits=(3fd9de25652767db,3fb592abae7ea2e6)
15: 0.4100268439143482934738927 , 0   bits=(3fda3de13b4607be,0000000000000000)
```
**E17 / EU71** (3, 7 ctrl, orient Same)
```
 0: 0.4100268439143482934738927 , 0   bits=(3fda3de13b4607be,0000000000000000)
 1: 0.4206656113673087893367608 , 0   bits=(3fdaec2f74d7f6c7,0000000000000000)
 2: 0.4313043788202692851996289 , 0   bits=(3fdb9a7dae69e5d0,0000000000000000)
 3: 0.4419431462732297810624971 , 0   bits=(3fdc48cbe7fbd4d9,0000000000000000)
 4: 0.4460910195361572627703595 , 0   bits=(3fdc8cc158fc9d2a,0000000000000000)
 5: 0.4502388927990847999893731 , 0   bits=(3fdcd0b6c9fd657c,0000000000000000)
 6: 0.4543867660620123372083867 , 0   bits=(3fdd14ac3afe2dce,0000000000000000)
```
**E10 / EU43** (3, 25 ctrl, orient Same)
```
 0: 0.4543867660620123372083867 , 0   bits=(3fdd14ac3afe2dce,0000000000000000)
 1: 0.4608776602520453513633925 , 0   bits=(3fdd7f05038f5486,0000000000000000)
 2: 0.4673685544420783655183982 , 0   bits=(3fdde95dcc207b3e,0000000000000000)
 3: 0.4738594486321113796734039 , 0   bits=(3fde53b694b1a1f6,0000000000000000)
 4: 0.4844982160850719310474233 , 0   bits=(3fdf0204ce439100,0000000000000000)
 5: 0.4951369835380324269102914 , 0   bits=(3fdfb05307d58009,0000000000000000)
 6: 0.5057757509909929227731595 , 0   bits=(3fe02f50a0b3b789,0000000000000000)
 7: 0.5164145184439534741471789 , 0   bits=(3fe08677bd7caf0e,0000000000000000)
 8: 0.5270532858969139144988958 , 0   bits=(3fe0dd9eda45a692,0000000000000000)
 9: 0.5376920533498744658729152 , 0   bits=(3fe134c5f70e9e17,0000000000000000)
10: 0.5483308208028350172469345 , 0   bits=(3fe18bed13d7959c,0000000000000000)
11: 0.5589695882557954575986514 , 0   bits=(3fe1e31430a08d20,0000000000000000)
12: 0.5696083557087560089726708 , 0   bits=(3fe23a3b4d6984a5,0000000000000000)
13: 0.5802471231617165603466901 , 0   bits=(3fe291626a327c2a,0000000000000000)
14: 0.5908858906146770006984070 , 0   bits=(3fe2e88986fb73ae,0000000000000000)
15: 0.6015246580676375520724264 , 0   bits=(3fe33fb0a3c46b33,0000000000000000)
16: 0.6121634255205981034464457 , 0   bits=(3fe396d7c08d62b8,0000000000000000)
17: 0.6228021929735585437981626 , 0   bits=(3fe3edfedd565a3c,0000000000000000)
18: 0.6334409604265190951721820 , 0   bits=(3fe44525fa1f51c1,0000000000000000)
19: 0.6440797278794795355238989 , 0   bits=(3fe49c4d16e84945,0000000000000000)
20: 0.6547184953324400868979183 , 0   bits=(3fe4f37433b140ca,0000000000000000)
21: 0.6653572627854005272496352 , 0   bits=(3fe54a9b507a384e,0000000000000000)
22: 0.6769679405638210356599416 , 0   bits=(3fe5a9b8aba52fc9,0000000000000000)
23: 0.6890829788412361489591262 , 0   bits=(3fe60cf7bf4b4ecd,0000000000000000)
24: 0.7017745221755254947382241 , 0   bits=(3fe674efd7bd1df9,0000000000000000)
```
**E14 / EU59** (1, 2 ctrl, orient Same)
```
 0: 0.7017745221755256057605266 , 0   bits=(3fe674efd7bd1dfa,0000000000000000)
 1: 0.7017745221755256057605266 , 1   bits=(3fe674efd7bd1dfa,3ff0000000000000)
```
**E0 / EU2** (3, 49 ctrl, orient Opposite)
```
 0: 0.2982254778244743387283222 , 1   bits=(3fd316205085c40b,3ff0000000000000)
 1: 0.3109170211587636845074201 , 1   bits=(3fd3e61081696263,3ff0000000000000)
 2: 0.3230320594361787422954535 , 1   bits=(3fd4ac8ea8b5a06a,3ff0000000000000)
 3: 0.3346427372145991951946087 , 1   bits=(3fd56ac95f0b8f5f,3ff0000000000000)
 4: 0.3484225091133824614431092 , 1   bits=(3fd64c8dec75436a,3ff0000000000000)
 5: 0.3622022810121656721804584 , 1   bits=(3fd72e5279def774,3ff0000000000000)
 6: 0.3759820529109490494512613 , 1   bits=(3fd810170748ab81,3ff0000000000000)
 7: 0.3828719388603407658422384 , 1   bits=(3fd880f94dfd8588,3ff0000000000000)
 8: 0.3897618248097323712109130 , 1   bits=(3fd8f1db94b25f8d,3ff0000000000000)
 9: 0.3966517107591240876018901 , 1   bits=(3fd962bddb673994,3ff0000000000000)
10: 0.4035415967085158039928672 , 1   bits=(3fd9d3a0221c139b,3ff0000000000000)
11: 0.4104314826579075203838443 , 1   bits=(3fda448268d0eda2,3ff0000000000000)
12: 0.4173213686072991812636701 , 1   bits=(3fdab564af85c7a8,3ff0000000000000)
13: 0.4242112545566908976546472 , 1   bits=(3fdb2646f63aa1af,3ff0000000000000)
14: 0.4311011405060825585344730 , 1   bits=(3fdb97293cef7bb5,3ff0000000000000)
15: 0.4379910264554742749254501 , 1   bits=(3fdc080b83a455bc,3ff0000000000000)
16: 0.4448809124048659913164272 , 1   bits=(3fdc78edca592fc3,3ff0000000000000)
17: 0.4517707983542577077074043 , 1   bits=(3fdce9d0110e09ca,3ff0000000000000)
18: 0.4586606843036493685872301 , 1   bits=(3fdd5ab257c2e3d0,3ff0000000000000)
19: 0.4655505702530410294670560 , 1   bits=(3fddcb949e77bdd6,3ff0000000000000)
20: 0.4724404562024327458580331 , 1   bits=(3fde3c76e52c97dd,3ff0000000000000)
21: 0.4793303421518244067378589 , 1   bits=(3fdead592be171e3,3ff0000000000000)
22: 0.4862202281012161231288360 , 1   bits=(3fdf1e3b72964bea,3ff0000000000000)
23: 0.4931101140506077840086618 , 1   bits=(3fdf8f1db94b25f0,3ff0000000000000)
24: 0.4999999999999995003996389 , 1   bits=(3fdffffffffffff7,3ff0000000000000)
25: 0.5068898859493912167906160 , 1   bits=(3fe03871235a6cff,3ff0000000000000)
26: 0.5137797718987828776704418 , 1   bits=(3fe070e246b4da02,3ff0000000000000)
27: 0.5206696578481745385502677 , 1   bits=(3fe0a9536a0f4705,3ff0000000000000)
28: 0.5275595437975661994300935 , 1   bits=(3fe0e1c48d69b408,3ff0000000000000)
29: 0.5344494297469579713322219 , 1   bits=(3fe11a35b0c4210c,3ff0000000000000)
30: 0.5413393156963496322120477 , 1   bits=(3fe152a6d41e8e0f,3ff0000000000000)
31: 0.5482292016457412930918736 , 1   bits=(3fe18b17f778fb12,3ff0000000000000)
32: 0.5551190875951330649940019 , 1   bits=(3fe1c3891ad36816,3ff0000000000000)
33: 0.5620089735445247258738277 , 1   bits=(3fe1fbfa3e2dd519,3ff0000000000000)
34: 0.5688988594939163867536536 , 1   bits=(3fe2346b6188421c,3ff0000000000000)
35: 0.5757887454433080476334794 , 1   bits=(3fe26cdc84e2af1f,3ff0000000000000)
36: 0.5826786313926997085133053 , 1   bits=(3fe2a54da83d1c22,3ff0000000000000)
37: 0.5895685173420913693931311 , 1   bits=(3fe2ddbecb978925,3ff0000000000000)
38: 0.5964584032914831412952594 , 1   bits=(3fe3162feef1f629,3ff0000000000000)
39: 0.6033482892408748021750853 , 1   bits=(3fe34ea1124c632c,3ff0000000000000)
40: 0.6102381751902664630549111 , 1   bits=(3fe3871235a6d02f,3ff0000000000000)
41: 0.6171280611396582349570394 , 1   bits=(3fe3bf8359013d33,3ff0000000000000)
42: 0.6240179470890498958368653 , 1   bits=(3fe3f7f47c5baa36,3ff0000000000000)
43: 0.6377977189878333286188195 , 1   bits=(3fe468d6c310843d,3ff0000000000000)
44: 0.6515774908866167614007736 , 1   bits=(3fe4d9b909c55e44,3ff0000000000000)
45: 0.6653572627854000831604253 , 1   bits=(3fe54a9b507a384a,3ff0000000000000)
46: 0.6769679405638205915707317 , 1   bits=(3fe5a9b8aba52fc5,3ff0000000000000)
47: 0.6890829788412360379368238 , 1   bits=(3fe60cf7bf4b4ecc,3ff0000000000000)
48: 0.7017745221755252726936192 , 1   bits=(3fe674efd7bd1df7,3ff0000000000000)
```
### pre-trim
**E13 / EU55** (3, 16 ctrl, orient Same)
```
 0: 0.2982254778244743387283222 , 1   bits=(3fd316205085c40b,3ff0000000000000)
 1: 0.3113227645019118750013831 , 0.8948329578421415630984370   bits=(3fd3ecb651024e2c,3feca278ba2a1407)
 2: 0.3240465287940287875123602 , 0.7990813344481055846557638   bits=(3fd4bd2da6e35f0b,3fe9921304c98e8e)
 3: 0.3363401660016420713361640 , 0.7043669815430341207829201   bits=(3fd58698e753ba98,3fe68a2c9fc38193)
 4: 0.3426119126632313771629867 , 0.6560473169388841840898863   bits=(3fd5ed5a8406f317,3fe4fe56f15c3199)
 5: 0.3487754221921808284179178 , 0.6079807116009056100480734   bits=(3fd6525625fdb254,3fe37493f71d971f)
 6: 0.3548194796741490630864746 , 0.5592402787900037086643579   bits=(3fd6b55cc34bca0c,3fe1e54bde8049a2)
 7: 0.3608635371561172977550314 , 0.5104998459791018072806423   bits=(3fd718636099e1c4,3fe05603c5e2fc25)
 8: 0.3667881299779394144167100 , 0.4611022321531506595881922   bits=(3fd77974ebb43d64,3fdd82b2efcd76e5)
 9: 0.3725847826058971135054776 , 0.4096415682029747595827018   bits=(3fd7d86dd811e4ee,3fda379144a0e43b)
10: 0.3791673648343085178957779 , 0.3512036948781370737648899   bits=(3fd8444731eb2073,3fd67a1f0fef19fe)
11: 0.3856101289237490736816483 , 0.2898780548592868600010775   bits=(3fd8add61b2ef755,3fd28d5caf5cb802)
12: 0.3918642163911120746000449 , 0.2230945743379126322558648   bits=(3fd9144da677d6ef,3fcc8e5cee5922d6)
13: 0.3981183038584750755184416 , 0.1563110938165383489995008   bits=(3fd97ac531c0b689,3fc402007df8d5a6)
14: 0.4041837203818638424301923 , 0.08426926622508865150074087   bits=(3fd9de25652767db,3fb592abae7ea2e6)
15: 0.4100268439143482934738927 , 0   bits=(3fda3de13b4607be,0000000000000000)
```
**E17 / EU71** (3, 7 ctrl, orient Same)
```
 0: 0.4100268439143482934738927 , 0   bits=(3fda3de13b4607be,0000000000000000)
 1: 0.4206656113673087893367608 , 0   bits=(3fdaec2f74d7f6c7,0000000000000000)
 2: 0.4313043788202692851996289 , 0   bits=(3fdb9a7dae69e5d0,0000000000000000)
 3: 0.4419431462732297810624971 , 0   bits=(3fdc48cbe7fbd4d9,0000000000000000)
 4: 0.4460910195361572627703595 , 0   bits=(3fdc8cc158fc9d2a,0000000000000000)
 5: 0.4502388927990847999893731 , 0   bits=(3fdcd0b6c9fd657c,0000000000000000)
 6: 0.4543867660619874682126351 , 0   bits=(3fdd14ac3afe2c0e,0000000000000000)
```
**E21 / EU84** (3, 25 ctrl, orient Same)
```
 0: 0.4543867660619874682126351 , 0   bits=(3fdd14ac3afe2c0e,0000000000000000)
 1: 0.4492656249579320415499240 , 0.05230601642921955951592849   bits=(3fdcc0c49b9a530f,3faac7daabe52388)
 2: 0.4440525643719196446923547 , 0.09970436218688563667633673   bits=(3fdc6b5b726bab4a,3fb986399edc7872)
 3: 0.4387546104920514999925274 , 0.1441805456060180623545364   bits=(3fdc148e37c215c9,3fc27482140c73ce)
 4: 0.4334566566121833552927001 , 0.1886567290251504880327360   bits=(3fdbbdc0fd188048,3fc825e758aaab63)
 5: 0.4280738235289471282918328 , 0.2301826419744292251401419   bits=(3fdb658fc01526f7,3fcd769ff3b18ade)
 6: 0.4226149385381376966108746 , 0.2698185753440030532068761   bits=(3fdb0c1f86f4a168,3fd144b5213d2be9)
 7: 0.4166081210889648889228454 , 0.3134329428530176486766834   bits=(3fdaa9b51bd4cea3,3fd40f490bc2bc61)
 8: 0.4104976894750479443629843 , 0.3547951221300563728888733   bits=(3fda459819d83fce,3fd6b4f699950cfe)
 9: 0.4042834527187360027511431 , 0.3948840506840464170679184   bits=(3fd9dfc7b3ef6b74,3fd945c7c0d9995e)
10: 0.3980692159624240611393020 , 0.4349729792380364612469634   bits=(3fd979f74e06971a,3fdbd698e81e25be)
11: 0.3917511827204378516142924 , 0.4737817034351992084850735   bits=(3fd912738d7d07cc,3fde52707e6ca168)
12: 0.3853300262617932459008330 , 0.5119977178321623023649067   bits=(3fd8a93f453d84ae,3fe0624909b6e79d)
13: 0.3724877133445039789627629 , 0.5884297466260884901245731   bits=(3fd7d6d6b4be7e71,3fe2d46a9eb8156f)
14: 0.3592325171932900240712172 , 0.6626249332126058488867670   bits=(3fd6fdaa624050e9,3fe53439343531c7)
15: 0.3455771793991559981407136 , 0.7378245991072460707727032   bits=(3fd61defbef0d9e8,3fe79c42556b32a6)
16: 0.3332441633761361043930549 , 0.8057422660581685658343076   bits=(3fd553df53d222fd,3fe9c8a401373146)
17: 0.3205513444620177176958009 , 0.8747733011747393927493022   bits=(3fd483e9c949cdfa,3febfe2493feb3ee)
18: 0.3074905746865876365880865 , 0.9478110507098308490370187   bits=(3fd3adecf286db5f,3fee5477d732c181)
19: 0.3064059211843771501904143 , 0.9538765929549622990535340   bits=(3fd39c2794b268ea,3fee862834652abd)
20: 0.3053186642258355343315657 , 0.9642645670031693150292540   bits=(3fd38a574b6d55ea,3feedb415d7f0bfc)
21: 0.3042287980767412469695898 , 0.9745058521658367389761679   bits=(3fd3787c108f6c67,3fef2f26e59a031c)
22: 0.3031389319276469596076140 , 0.9847471373285040519007794   bits=(3fd366a0d5b182e4,3fef830c6db4fa3b)
23: 0.3020464565890069175146948 , 0.9948308231619239494492035   bits=(3fd354baa93b09b9,3fefd5a773511029)
24: 0.3009513664080022965485739 , 1   bits=(3fd342c9851a2b23,3ff0000000000000)
```
**E20 / EU82** (3, 4 ctrl, orient Opposite)
```
 0: 0.2982254778244743387283222 , 1   bits=(3fd316205085c40b,3ff0000000000000)
 1: 0.2991370775747996257898365 , 1   bits=(3fd3250fd74d1b1b,3ff0000000000000)
 2: 0.3000457030397042368363714 , 1   bits=(3fd333f2e477184a,3ff0000000000000)
 3: 0.3009513664080022965485739 , 1   bits=(3fd342c9851a2b23,3ff0000000000000)
```
