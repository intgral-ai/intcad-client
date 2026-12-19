# Platform #31 exact-real ARC side, corrected re-analysis (v2)

Status: **private read-only diagnostic**. Exact rational arithmetic, offline.
Not a qualification, fix, product change, pin, install, or SSI-success claim.
Scale 0.01x; fresh archive `platform31-arc-exact-side2.2Qna0f`; the v1 archive
`platform31-arc-exact-side.vGh25l` was not modified.

## Inputs and integrity

| Item | Value |
|---|---|
| Platform | `764435cc61758ad89d38c46ae6faaf14e82cc5ed` |
| Native commit (cited source) | `b8847093a112c576a5da026969be3a409e37cc39` |
| Frozen input | `platform31-uvside-frozen.IMdqEE/evidence/uv.raw` |
| uv.raw sha256 | `2add5079a71f34657200f98a8a683210b776af2543cd20dde0acf9b6c2d94cae` |
| Manifest f5c6281b... | `sha256sum -c SHA256SUMS` = 0 (all OK) |
| Scripts | `scripts/p31exact.py`, `run_analysis.py`, `bounds.py`, `rounding.py`, `connectors.py`, `lu13.py`, `nearest.py` |
| Exits | all 0 (`out/exits.txt`) |

The exact engine reads every stored binary64 as its exact rational value and
performs every decision in `fractions.Fraction`; Decimal is used only for
printing. All writes are under the new archive.

## The seven review corrections, applied

1. **E21 is non-rational, not a uniform weight.** SolidCore's `NOW` sentinel is
   `-f64::MAX` and marks a non-rational control point
   (`crates/solidcore/src/nurbs/math.rs:122-125`, commit b8847093, blob
   `2e09dbe6...`); `is_rational` is `first.w != NOW` and `control_polygon`
   treats `w != NOW` as rational (`crates/solidcore/src/nurbs/b_spline_curve/p1.rs:759-819`,
   blob `effea64...`). E21/EU84's fourth components are all `0xffefffffffffffff`
   =`NOW`, so its u,v curve is the **polynomial** B-spline through the stored
   Euclidean control points. E0/E10/E13/E14/E17/E20 are rational with unit
   weights; a unit weight is numerically the same polynomial curve.
   Full excerpt: `native-citation/NOW-definition.txt`.
2. **Slot vs edge range.** The native `ContainsUVPoint` walk takes
   `domain = b.edge(this_edge).interval` (`crates/solidcore/src/query/loop.rs:448`)
   and evaluates the trim with `trim.evaluate(k, t, 1, false, true)`;
   `BSplineCurve::evaluate` clamps outside the natural interval unless
   out-of-bounds evaluation is enabled
   (`crates/solidcore/src/nurbs/b_spline_curve/p1.rs:950-960`).
   All LU12 slot ranges equal the owning edge intervals except E21: edge upper
   `0x3fc0cc47f5a34d19` is six ULPs above the pcurve upper
   `0x3fc0cc47f5a34d13` (d=1.6653345369377348e-16). The effect is bounded below.
3. **Closure connectors.** The pre-merge loop is closed explicitly with
   horizontal connectors at v=0 (1 ULP) and v=1 (3 ULP); the top connector adds
   exactly `3*2^-54 = 1.6653345369377348e-16` to the signed area; the bottom
   connector contributes 0. They are 0.403547 and 1.078346 from the candidate
   and no tested ray lies on v=0 or v=1 except lambda=0 (boundary).
4. **Certified winding.** Every ray-crossing count is certified by exact
   endpoint signs plus Sturm root counts; root brackets are isolated only when
   the span also contains u=pu. No midpoint fallback is used. An independent
   +v-ray count agrees everywhere except the `lambda=1e-11` rounded point whose
   vertical ray passes exactly through the shared vertex v0 (degenerate ray).
   The four archived controls and all nine samples were re-derived.
5. **Whole-segment UV bound.** `4.668829409338031048049880e-7*lambda <=
   distUV(ARC(lambda),E13) <= 5.120e-7*lambda` for `0<lambda<=1`, with an exact
   supporting-hull-edge lower bound and an exact polynomial/Sturm upper
   certificate. This is a UV distance, not a 3D deviation.
6. **Rounding analysis.** Exact thresholds, exterior lambda set, distances,
   ideal-interior lambda and conservative error budgets are below.
7. **LU13.** Same stored nets, reverse traversal: exact area negates, winding
   negates, directed side signs flip; the geometric interior is unchanged. A
   native composed FU13 witness-side fact would need separate data (the archived
   `side-eu` rows carry `interior=None`; offsets exist only at merge phases).

## Trim inventory (LU12 / FU12)

| phase | trim | EU | role/owner | degree | ctrl | type | pcurve range | edge range | overhang |
|---|---|---|---|---:|---:|---|---|---|---|
| post-face-classify-live | E13 | 55 | own/EU55 | 3 | 16 | rational (w=1.0) | [0, 0.09620188434401053] | [0, 0.09620188434401053] | 0 |
| post-face-classify-live | E17 | 71 | own/EU71 | 3 | 7 | rational (w=1.0) | [0.4093143792919676, 0.4540255714912423] | [0.4093143792919676, 0.4540255714912423] | 0 |
| post-face-classify-live | E10 | 43 | own/EU43 | 3 | 25 | rational (w=1.0) | [0.4540255714912423, 0.7017745221755256] | [0.4540255714912423, 0.7017745221755256] | 0 |
| post-face-classify-live | E14 | 59 | own/EU59 | 1 | 2 | rational (w=1.0) | [0, 1] | [0, 1] | 0 |
| post-face-classify-live | E0 | 2 | own/EU2 | 3 | 49 | rational (w=1.0) | [0.2982254778244743, 0.7017745221755254] | [0.2982254778244743, 0.7017745221755254] | 0 |
| pre-trim | E13 | 55 | own/EU55 | 3 | 16 | rational (w=1.0) | [0, 0.09620188434401053] | [0, 0.09620188434401053] | 0 |
| pre-trim | E17 | 71 | own/EU71 | 3 | 7 | rational (w=1.0) | [0.4093143792919676, 0.4540255714912423] | [0.4093143792919676, 0.4540255714912423] | 0 |
| pre-trim | E21 | 84 | own/EU84 | 3 | 25 | NONRATIONAL (NOW) | [0, 0.1312341641811164] | [0, 0.1312341641811166] | 1.66533453694e-16 |
| pre-trim | E20 | 82 | mate/EU83 | 3 | 4 | rational (w=1.0) | [0.2982254778244743, 0.3007471815663561] | [0.2982254778244743, 0.3007471815663561] | 0 |

Weight/type detail is in `out/analysis2.log`; the E21 raw control row is in
`out/control_polygons.txt`. No required net is missing at either phase.

## Exact range comparison (edge.interval vs pcurve natural)

| phase | trim | edge interval (hex) | pcurve natural (hex) | d(hi) | d(hi)/ULP |
|---|---|---|---|---:|---:|
| post-face-classify-live | E13 | [0000000000000000, 3fb8a0afcb123396] | [0000000000000000, 3fb8a0afcb123396] | 0 | 0 |
| post-face-classify-live | E17 | [3fda3234f035dbcd, 3fdd0ec1454690ed] | [3fda3234f035dbcd, 3fdd0ec1454690ed] | 0 | 0 |
| post-face-classify-live | E10 | [3fdd0ec1454690ed, 3fe674efd7bd1dfa] | [3fdd0ec1454690ed, 3fe674efd7bd1dfa] | 0 | 0 |
| post-face-classify-live | E14 | [0000000000000000, 3ff0000000000000] | [0000000000000000, 3ff0000000000000] | 0 | 0 |
| post-face-classify-live | E0 | [3fd316205085c40b, 3fe674efd7bd1df8] | [3fd316205085c40b, 3fe674efd7bd1df8] | 0 | 0 |
| pre-trim | E13 | [0000000000000000, 3fb8a0afcb123396] | [0000000000000000, 3fb8a0afcb123396] | 0 | 0 |
| pre-trim | E17 | [3fda3234f035dbcd, 3fdd0ec1454690ed] | [3fda3234f035dbcd, 3fdd0ec1454690ed] | 0 | 0 |
| pre-trim | E21 | [0000000000000000, 3fc0cc47f5a34d19] | [0000000000000000, 3fc0cc47f5a34d13] | 1.6653345369377348106e-16 | 6 |
| pre-trim | E20 | [3fd316205085c40b, 3fd33f711b4c4461] | [3fd316205085c40b, 3fd33f711b4c4461] | 0 | 0 |

Only E21 has an overhang: `0x3fc0cc47f5a34d19 - 0x3fc0cc47f5a34d13 = 6 ULP`.
Under **clamp**, the extra parameter maps to the fixed endpoint v13 and adds no
new geometry. Under **extrapolate**, the last-span polynomial moves the point
from v13 by at most `1.0625540601203e-15` (endpoint displacement
`1.0625540601e-15`; derivative/curvature bound `1.0625540601e-15`). Therefore
the E21-to-candidate lower bound is at least
`0.002724145702639858 - 1.0625540601e-15 > 0.002724145701577 > 0`, and
`lambda_min >= 1547.7140052037 - 6.0e-10 > 1547.7 > 1`. The six-ULP overhang
cannot change the verdict under either interpretation.

## Joins and closure

| phase | loop | join | gap u | gap v |
|---|---|---|---|---|
| post-face-classify-live | LU12 | E13 -> E17 | 0 ULP | 0 ULP |
| post-face-classify-live | LU12 | E17 -> E10 | 0 ULP | 0 ULP |
| post-face-classify-live | LU12 | E10 -> E14 | 1 ULP | 0 ULP |
| post-face-classify-live | LU12 | E14 -> E0 | 3 ULP | 0 ULP |
| post-face-classify-live | LU12 | E0 -> E13 | 0 ULP | 0 ULP |
| post-face-classify-live | LU13 | E0 -> E14 | 3 ULP | 0 ULP |
| post-face-classify-live | LU13 | E14 -> E10 | 1 ULP | 0 ULP |
| post-face-classify-live | LU13 | E10 -> E17 | 0 ULP | 0 ULP |
| post-face-classify-live | LU13 | E17 -> E13 | 0 ULP | 0 ULP |
| post-face-classify-live | LU13 | E13 -> E0 | 0 ULP | 0 ULP |
| pre-trim | LU12 | E13 -> E17 | 0 ULP | 0 ULP |
| pre-trim | LU12 | E17 -> E21 | 0 ULP | 0 ULP |
| pre-trim | LU12 | E21 -> E20 | 0 ULP | 0 ULP |
| pre-trim | LU12 | E20 -> E13 | 0 ULP | 0 ULP |
| pre-trim | LU13 | E20 -> E21 | 0 ULP | 0 ULP |
| pre-trim | LU13 | E21 -> E17 | 0 ULP | 0 ULP |
| pre-trim | LU13 | E17 -> E13 | 0 ULP | 0 ULP |
| pre-trim | LU13 | E13 -> E20 | 0 ULP | 0 ULP |

Pre-trim joins are bit-exact; pre-merge has E10->E14 = 1 ULP and E14->E0 = 3 ULP
in u. The explicit connectors are listed in `out/connectors.log`.

## Orientation, connectors, and area

| phase | loop | raw signed area | with closure connectors | delta |
|---|---|---:|---:|---:|
| pre-merge | LU12 | 0.3425124765331567018655 | 0.3425124765331568683990 | +1.6653345369377348e-16 = 3*2^-54 |
| pre-merge | LU13 | -0.3425124765331567018655 | (mirror) | -3*2^-54 |
| pre-trim | LU12 | 0.02430412599498230912680 | same (no gaps) | 0 |
| pre-trim | LU13 | -0.02430412599498230912680 | same | 0 |

LU12 is CCW (exact area positive); LU13 is the exact reverse and CW. The
archived controls reproduce exactly: pre-merge `inside-center` w12=+1 and
`inside-loop-centroid` w12=+1; pre-trim `inside-center` w12=0 (Outside) and
`inside-loop-centroid` w12=+1 (Inside). Exact winding of the connector-closed
loops still matches all four.

Connector effects:
* candidate-to-bottom-connector distance = 1.0783461456...; to top connector
  0.4035472832...; neither crosses the candidate;
* tested ray heights are 0.99999..1 and 0.999995..1 for the samples, and 0.5 /
  0.4, 0.5 / 0.5 for controls. The top connector is at v=1, the bottom at v=0;
  no tested ray lies on either line (lambda=0 is on v=1 and is classified as
  boundary, not by winding). Connectors therefore do not change any count.

## Non-crossing proof for 0 < lambda <= 1

For each trim C(t), `G(t)=cross(X(0)-C(t), d)` is a cubic per span. Exact Sturm
root isolation gives:

| phase | trim | line roots | candidate lambda at root | hull separation of [X(0),X(1)] |
|---|---|---|---:|---:|
| pre-merge | E13 | 1 (only s=0 on span 0) | 0 | 0 (shared v0) |
| pre-merge | E0 | 1 (only lambda=0) | 0 | 0 (shared v0) |
| pre-merge | E17 | 0 | - | 1.0124791517 |
| pre-merge | E10 | 1 (infinite line) | >=88665.77 (>1) | 1.0243657980 |
| pre-merge | E14 | 0 | - | 0.1628504097 |
| pre-trim | E13 | 1 (only s=0 on span 0) | 0 | 0 (shared v0) |
| pre-trim | E20 | 1 (only lambda=0) | 0 | 0 (shared v0) |
| pre-trim | E17 | 0 | - | 1.0124791517 |
| pre-trim | E21 | 1 (infinite line) | >=1547.71 (>1) | 0.0027241457 |

E0 and E20 are identically v=1, while X(lambda).v = 1-lambda*D with D>0, so
their only intersection is the simple lambda=0 contact. E13's contact at
lambda=0 is transverse: `G'(0) = -1.6275312963018236590e-7`; `G(s)<0` for small
s>0, i.e. X(lambda) is on the LEFT (interior) side of FU12-directed E13.
No bounded LU12 trim is crossed for 0<lambda<=1.

## Whole-segment stored-net bound (UV)

4.668829409338031048049880e-7 * lambda <= distUV(ARC(lambda),E13) <= 5.120e-7 * lambda , 0 < lambda <= 1

Derivation (full log `out/bounds.log`):
* **Lower:** the supporting hull edge through v0 is
  `(0.34261191266323137716,0.65604731693888418409) -> v0`. The hull lies on one
  side, X(lambda) on the other; `cross(edge,d)=-1.61917268162885e-7`,
  `|edge|=sqrt(0.1202736037826356)`, and the foot stays on the edge for
  lambda in (0,1]. Hence `distUV >= 4.668829409338031048049880e-7*lambda`.
* **Upper:** with `kappa=3.1896122103490847e-5`, define
  `Delta(lambda)=X(lambda)-C(kappa*lambda)`. Then
  `Q(lambda)=|Delta|^2/lambda^2-(5.120e-7)^2` is degree 4,
  `Q(0)=-1.0086e-16`, `Q(1)=-1.0334e-16`, and exact Sturm shows 0 roots in
  (0,1); so `distUV <= |Delta| < 5.120e-7*lambda`.
This is a **UV** bound; no 3D deviation is implied.

## Point facts: exact-real vs stored rounded UV

Ray counts below use the certified +u method; `wv` is the independent +v
cross-check. `lambda=0` is the boundary vertex v0, not a winding class.

| phase | lambda | exact w12 | exact w13 | vertical w12 | exact verdict | stored w12 | stored w13 | vertical w12 | stored verdict | rounding (U) |
|---|---|---:|---:|---:|---|---:|---:|---:|---|---|
| post-face-classify-live | lambda=0 | 0 | -1 | 0 | OnBoundary(v0) | 0 | -1 | 0 | boundary | (0,0) |
| post-face-classify-live | lambda=1e-11 | 1 | -1 | 1 | Inside | 0 | 0 | -1 | outside | (0.31727595,0.099280075) |
| post-face-classify-live | lambda=1e-8 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.27595067,0.28007453) |
| post-face-classify-live | lambda=1e-6 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.40493333,0.0074525901) |
| post-face-classify-live | lambda=band | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.24049396,0.19925297) |
| post-face-classify-live | lambda=0.25 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.33224631,0.14751816) |
| post-face-classify-live | lambda=0.5 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.33550738,0.29503632) |
| post-face-classify-live | lambda=0.75 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.0032610633,0.44255447) |
| post-face-classify-live | lambda=1 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.32898525,0.40992737) |
| pre-trim | lambda=0 | 0 | -1 | 0 | OnBoundary(v0) | 0 | -1 | 0 | boundary | (0,0) |
| pre-trim | lambda=1e-11 | 1 | -1 | 1 | Inside | 0 | 0 | -1 | outside | (0.31727595,0.099280075) |
| pre-trim | lambda=1e-8 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.27595067,0.28007453) |
| pre-trim | lambda=1e-6 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.40493333,0.0074525901) |
| pre-trim | lambda=band | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.24049396,0.19925297) |
| pre-trim | lambda=0.25 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.33224631,0.14751816) |
| pre-trim | lambda=0.5 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.33550738,0.29503632) |
| pre-trim | lambda=0.75 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.0032610633,0.44255447) |
| pre-trim | lambda=1 | 1 | -1 | 1 | Inside | 1 | -1 | 1 | inside | (0.32898525,0.40992737) |

The vertical cross-check agrees for every exact-real sample and every stored
sample except the rounded `lambda=1e-11` point `(alo,1-1 ULP)`, whose +v ray
passes exactly through the shared vertex v0; that ray is degenerate and the +u
count is authoritative. Full crossing lists: `out/crossing_detail.txt`
(regenerated by `run_analysis.py` semantics; the certified engine is in
`p31exact.py`).

Nearest stored-point brackets (full log `out/nearest.log`):

== stored rounded samples: nearest trim (certified lower / exact upper) ==
post-face-classify-live lambda0-endpoint: nearest=E13 d in [0, 0] foot_s=0
post-face-classify-live lambda1e-11-rounded: nearest=E13 d in [1.233558986658186455441851e-17, 1.372049788651079073588678e-17] foot_s=3.46511014326e-16
post-face-classify-live lambda1e-8-near-band: nearest=E13 d in [4.649657362868609023281470e-15, 5.099971261627197414839206e-15] foot_s=3.19052510106e-13
post-face-classify-live lambda1e-6: nearest=E13 d in [4.669051284878448305716756e-13, 5.119236972587888476720664e-13] foot_s=3.18961337377e-11
post-face-classify-live lambda-band-v1e-12: nearest=E13 d in [4.670436565022008254462134e-14, 5.120613094860170298047157e-14] foot_s=3.18954801806e-12
post-face-classify-live lambda0.25: nearest=E13 d in [1.167207352496463283093259e-7, 1.279752221393660007288781e-7] foot_s=0.00000797403620737
post-face-classify-live lambda0.5: nearest=E13 d in [2.334414704442380360683692e-7, 2.559501417145329424886565e-7] foot_s=0.0000159480837776
post-face-classify-live lambda0.75: nearest=E13 d in [3.501622056938843643776951e-7, 3.839247588377050918874218e-7] foot_s=0.0000239221427107
post-face-classify-live lambda1: nearest=E13 d in [4.668829409577400793147358e-7, 5.118990734695504577180914e-7] foot_s=0.0000318962130062
pre-trim lambda0-endpoint: nearest=E13 d in [0, 0] foot_s=0
pre-trim lambda1e-11-rounded: nearest=E13 d in [1.233558986658186455441851e-17, 1.372049788651079073588678e-17] foot_s=3.46511014326e-16
pre-trim lambda1e-8-near-band: nearest=E13 d in [4.649657362868609023281470e-15, 5.099971261627197414839206e-15] foot_s=3.19052510106e-13
pre-trim lambda1e-6: nearest=E13 d in [4.669051284878448305716756e-13, 5.119236972587888476720664e-13] foot_s=3.18961337377e-11
pre-trim lambda-band-v1e-12: nearest=E13 d in [4.670436565022008254462134e-14, 5.120613094860170298047157e-14] foot_s=3.18954801806e-12
pre-trim lambda0.25: nearest=E13 d in [1.167207352496463283093259e-7, 1.279752221393660007288781e-7] foot_s=0.00000797403620737
pre-trim lambda0.5: nearest=E13 d in [2.334414704442380360683692e-7, 2.559501417145329424886565e-7] foot_s=0.0000159480837776
pre-trim lambda0.75: nearest=E13 d in [3.501622056938843643776951e-7, 3.839247588377050918874218e-7] foot_s=0.0000239221427107
pre-trim lambda1: nearest=E13 d in [4.668829409577400793147358e-7, 5.118990734695504577180914e-7] foot_s=0.0000318962130062

== exact-real ARC points ==
post-face-classify-live lambda=1e-11: nearest=E13 d in [4.668829409338031048049880e-18, 5.119433023335029794714656e-18] foot_s=3.18755438711e-16
post-face-classify-live lambda=1e-8: nearest=E13 d in [4.668829409338031048049880e-15, 5.119014935593689311388562e-15] foot_s=3.18961437124e-13
post-face-classify-live lambda=1e-6: nearest=E13 d in [4.668829409338031048049880e-13, 5.119014935108823003551232e-13] foot_s=3.18961224620e-11
post-face-classify-live lambda=1: nearest=E13 d in [4.668829409338031048049880e-7, 5.118990734458036752022969e-7] foot_s=0.0000318962130063
pre-trim lambda=1e-11: nearest=E13 d in [4.668829409338031048049880e-18, 5.119433023335029794714656e-18] foot_s=3.18755438711e-16
pre-trim lambda=1e-8: nearest=E13 d in [4.668829409338031048049880e-15, 5.119014935593689311388562e-15] foot_s=3.18961437124e-13
pre-trim lambda=1e-6: nearest=E13 d in [4.668829409338031048049880e-13, 5.119014935108823003551232e-13] foot_s=3.18961224620e-11
pre-trim lambda=1: nearest=E13 d in [4.668829409338031048049880e-7, 5.118990734458036752022969e-7] foot_s=0.0000318962130063


Key: at `lambda=1e-11` the exact-real point is **inside** (w12=+1) because
`u=alo+1.7612353e-17` is right of E13 (`u_E13(1-1e-16)=alo+1.245e-17`), while
the stored binary64 point rounds u down to `alo` (0.3173 ULP) and v down 1 ULP,
making it **outside** (w12=0). The exact distances are in the nearest table.

## Exact rounding analysis

Exact thresholds (`out/rounding.log`):

| quantity | exact value | note |
|---|---:|---|
| lambda_v: rounded v first leaves 1 | 5.5511151231257822e-12 | v=1-2^-54 tie rounds to even 1 |
| lambda_u_half: u reaches 1/2 ULP | 1.5759152212744815e-11 | alo mantissa odd: tie rounds UP, u leaves alo |
| lambda_u_full: u reaches 1 ULP | 3.1518304425489630e-11 | full ULP point |

* Ideal-rounded exterior set: exactly `(lambda_v, lambda_u_half)`. At
  `lambda_v` the rounded point is v0 (boundary); just above it the rounded point
  is `P_ext=(alo, 1-2^-53)`, which is strictly outside; at `lambda_u_half`
  the tie rounds u up and the point is strictly inside.
  Cell scan confirms the only exterior (j,k) cell below j=13 is (1,0).
* `P_ext` exact UV distances: to E13 **bracket
  [1.2335589867e-17, 1.3720497887e-17]**; to vertex v0 **2^-53 =
  1.1102230246251565e-16**.
  The exact-real point at the top of the exterior interval
  (`X(lambda_u_half)`) has to-E13 bracket
  [7.357679332e-18, 8.067135990e-18] and to-vertex 1.6001706104e-16.
* **Smallest ideal-interior lambda:** `lambda* = lambda_u_half =
  1.5759152212744815e-11`. For every lambda >= lambda* the ideally rounded
  point is strictly interior. The global minimum positive ideal margin for
  j<=12 is **0.00388995465 ulp_u = 2.159358608e-19** (cell j=4,k=1); for
  j>=13 the certified bound gives margin >= 0.308 ulp_u. Thus ideal-rounding
  interior at lambda* is positive but only 0.0039 ULP, far below a generic
  half-ULP budget; it relies on the actual rounding direction, not on margin
  dominance.
  `margin(lambda) >= A*lambda` with `A=4.668829409338031e-7`;
  at lambda_u_half this is 7.357679e-18 = **0.13254*2^-54**.

Conservative budgets (generic per-coordinate error eps_u, eps_v; thresholds
where `A*lambda* > |(eps_u,eps_v)|`):

| error budget | eps_u | eps_v | |eps| bound | smallest lambda* |
|---|---:|---:|---:|---:|
| ideal half-ULP each | 2^-55 | 2^-54 | 6.2063e-17 | 1.3293129474e-10 |
| one extra full ULP each | 2^-54 | 2^-53 | 1.2413e-16 | 2.6586258948e-10 |
| half-ideal + one full ULP each | 3*2^-55 | 3*2^-54 | 1.8619e-16 | 3.9879388423e-10 |
| scalar 2^-54 budget | - | - | 5.5511e-17 | 1.1890e-10 |

These are conservative budgets: the ideal-rounded point is interior from
lambda_u_half onward, but a model with one extra full ULP per coordinate needs
lambda > 2.66e-10 before the exact-real margin dominates the error.

## LU13 (FU13 Opposite) as the directed mirror

== LU13 = reverse traversal of the same stored nets ==
phase post-face-classify-live
  E0: FU12 EU2 orient=Opposite hash=15297158640231594473 | FU13 EU3 orient=Same hash=15297158640231594473 | same net=True opposite=True
  E14: FU12 EU59 orient=Same hash=14626138740870261004 | FU13 EU58 orient=Opposite hash=14626138740870261004 | same net=True opposite=True
  E10: FU12 EU43 orient=Same hash=3167147412750159684 | FU13 EU42 orient=Opposite hash=3167147412750159684 | same net=True opposite=True
  E17: FU12 EU71 orient=Same hash=2343451480365266177 | FU13 EU70 orient=Opposite hash=2343451480365266177 | same net=True opposite=True
  E13: FU12 EU55 orient=Same hash=10362203033749117603 | FU13 EU54 orient=Opposite hash=10362203033749117603 | same net=True opposite=True
  area12=0.3425124765331567018655 area13=-0.3425124765331567018655 area13==-area12 ? True
phase pre-trim
  E20: FU12 EU82 orient=Opposite hash=44025150086063539 | FU13 EU83 orient=Same hash=44025150086063539 | same net=True opposite=True
  E21: FU12 EU84 orient=Same hash=12180513662009707845 | FU13 EU85 orient=Opposite hash=12180513662009707845 | same net=True opposite=True
  E17: FU12 EU71 orient=Same hash=18079316928145809857 | FU13 EU70 orient=Opposite hash=18079316928145809857 | same net=True opposite=True
  E13: FU12 EU55 orient=Same hash=10362203033749117603 | FU13 EU54 orient=Opposite hash=10362203033749117603 | same net=True opposite=True
  area12=0.02430412599498230912680 area13=-0.02430412599498230912680 area13==-area12 ? True

== winding and side reversal at tested points ==
post-face-classify-live lambda=1e-11: w12=1 w13=-1 w13==-w12 ? True
   E13: cross12=+ cross13=- (flip=True)
post-face-classify-live lambda=1e-8: w12=1 w13=-1 w13==-w12 ? True
   E13: cross12=+ cross13=- (flip=True)
post-face-classify-live lambda=1e-6: w12=1 w13=-1 w13==-w12 ? True
   E13: cross12=+ cross13=- (flip=True)
post-face-classify-live lambda=1: w12=1 w13=-1 w13==-w12 ? True
   E13: cross12=+ cross13=- (flip=True)
pre-trim lambda=1e-11: w12=1 w13=-1 w13==-w12 ? True
   E13: cross12=+ cross13=- (flip=True)
pre-trim lambda=1e-8: w12=1 w13=-1 w13==-w12 ? True
   E13: cross12=+ cross13=- (flip=True)
pre-trim lambda=1e-6: w12=1 w13=-1 w13==-w12 ? True
   E13: cross12=+ cross13=- (flip=True)
pre-trim lambda=1: w12=1 w13=-1 w13==-w12 ? True
   E13: cross12=+ cross13=- (flip=True)

== what the stored native data does and does not say for FU13 ==
- FU13 edgeuse rows at both phases carry the same edge hashes and opposite eu_orientation;
  the nets are the same slot nets (own/mate hashes identical), so the exact-real geometry
  and the geometric interior are identical; only traversal/direction flips.
- Native offset controls exist for E13/EU54 and E21/EU85 at merge-before/after: sign=- ->
  side=Ok(true), sign=+ -> side=Ok(false), same raw boolean convention as EU55/EU84.
- At the witness phases the archived side-eu rows all carry interior=None and the side rows
  are Err(within-tol); there is no native FU13 composed interior fact at pre-trim/pre-merge.
- A native FU13 witness-side fact, or the composed interior_of(true/false, Opposite, Same)
  result per sample, would need separate data (a side/side-eu run at those phases).
- If a phase had a different mate slot or a different pcurve range on the FU13 side, separate
  nets/ranges would be needed; here the hashes and edge ranges match the FU12 data.


Summary: LU13 uses the same stored nets in reverse; exact area is
`-area(LU12)`; exact winding is `-w12`; every directed side sign flips; the
geometric interior is identical. The exact-real candidate is therefore inside
LU13 wherever it is inside LU12, with the opposite `find_side` sign. Native
`side-eu` rows at the witness phases carry `interior=None`, and the side rows
are `Err(within-tol)`, so a native composed FU13 witness-side fact would need
separate data; the merge-phase offsets for EU54/EU85 confirm the raw sign
convention but not the witness composition.

## What is proven, and what is not

**Proven (exact rational arithmetic on exact-real stored nets):**
1. Parsed degrees/types (`NOW` for E21), control polygons, ranges, traversal,
   endpoints, and join gaps.
2. LU12 is CCW; LU13 is its exact reverse; area with explicit connectors.
3. No bounded LU12 trim crossing for 0<lambda<=1; contact only at lambda=0
   (transverse for E13 and simple for E0/E20).
4. Exact-real ARC(lambda) is interior of LU12 for all 0<lambda<=1, and its
   LU13 mirror is interior with opposite directed signs.
5. The whole-segment UV bound `[4.668829409e-7, 5.120e-7]*lambda`.
6. Point facts, including the `1e-11` inside/outside rounding flip, and the
   exact rounding thresholds/exterior set/margins above.
7. The six-ULP E21 overhang cannot affect the verdict under clamp or
   extrapolate.

**Not proven / out of scope:** native binary64 evaluator output; the tolerant
classifier outcome (tol_uv ~1.3588e-5 makes all samples Unknown/Boundary);
3D deviation; installed closure; trim creation; other loops/faces/scales; the
exact native FU13 composed interior per sample. The E21 `NOW` encoding is now
cited and no longer treated as a weight; the native `ContainsUVPoint` clamp vs
out-of-bounds choice is bounded, not resolved by native data.

## Artifacts

`input/uv.raw`, `input/RESULT.md`; `native-citation/NOW-definition.txt`,
`native-citation/FU13-controls.txt`; scripts and `out/*` logs; non-self-
referential `SHA256SUMS` generated last. Full control polygons below.

## Full control polygons (exact-real u,v of the logged nets, LU12)

### post-face-classify-live
**E13 / EU55** degree 3, 16 ctrl, orient Same, type rational w=1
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
**E17 / EU71** degree 3, 7 ctrl, orient Same, type rational w=1
```
 0: 0.4100268439143482934738927 , 0   bits=(3fda3de13b4607be,0000000000000000)
 1: 0.4206656113673087893367608 , 0   bits=(3fdaec2f74d7f6c7,0000000000000000)
 2: 0.4313043788202692851996289 , 0   bits=(3fdb9a7dae69e5d0,0000000000000000)
 3: 0.4419431462732297810624971 , 0   bits=(3fdc48cbe7fbd4d9,0000000000000000)
 4: 0.4460910195361572627703595 , 0   bits=(3fdc8cc158fc9d2a,0000000000000000)
 5: 0.4502388927990847999893731 , 0   bits=(3fdcd0b6c9fd657c,0000000000000000)
 6: 0.4543867660620123372083867 , 0   bits=(3fdd14ac3afe2dce,0000000000000000)
```
**E10 / EU43** degree 3, 25 ctrl, orient Same, type rational w=1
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
**E14 / EU59** degree 1, 2 ctrl, orient Same, type rational w=1
```
 0: 0.7017745221755256057605266 , 0   bits=(3fe674efd7bd1dfa,0000000000000000)
 1: 0.7017745221755256057605266 , 1   bits=(3fe674efd7bd1dfa,3ff0000000000000)
```
**E0 / EU2** degree 3, 49 ctrl, orient Opposite, type rational w=1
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
**E13 / EU55** degree 3, 16 ctrl, orient Same, type rational w=1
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
**E17 / EU71** degree 3, 7 ctrl, orient Same, type rational w=1
```
 0: 0.4100268439143482934738927 , 0   bits=(3fda3de13b4607be,0000000000000000)
 1: 0.4206656113673087893367608 , 0   bits=(3fdaec2f74d7f6c7,0000000000000000)
 2: 0.4313043788202692851996289 , 0   bits=(3fdb9a7dae69e5d0,0000000000000000)
 3: 0.4419431462732297810624971 , 0   bits=(3fdc48cbe7fbd4d9,0000000000000000)
 4: 0.4460910195361572627703595 , 0   bits=(3fdc8cc158fc9d2a,0000000000000000)
 5: 0.4502388927990847999893731 , 0   bits=(3fdcd0b6c9fd657c,0000000000000000)
 6: 0.4543867660619874682126351 , 0   bits=(3fdd14ac3afe2c0e,0000000000000000)
```
**E21 / EU84** degree 3, 25 ctrl, orient Same, type NOW nonrational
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
**E20 / EU82** degree 3, 4 ctrl, orient Opposite, type rational w=1
```
 0: 0.2982254778244743387283222 , 1   bits=(3fd316205085c40b,3ff0000000000000)
 1: 0.2991370775747996257898365 , 1   bits=(3fd3250fd74d1b1b,3ff0000000000000)
 2: 0.3000457030397042368363714 , 1   bits=(3fd333f2e477184a,3ff0000000000000)
 3: 0.3009513664080022965485739 , 1   bits=(3fd342c9851a2b23,3ff0000000000000)
```
