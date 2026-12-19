#!/usr/bin/env python3
"""Compose REPORT.md for the corrected Platform #31 side re-analysis."""
import json, pathlib, importlib.util
from fractions import Fraction as F
ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "out"
spec = importlib.util.spec_from_file_location("p31", pathlib.Path(__file__).with_name("p31exact.py"))
p31 = importlib.util.module_from_spec(spec); spec.loader.exec_module(p31)
tr12, tr13, nets, eus = p31.build(ROOT / "input" / "uv.raw")
data = json.loads((OUT/"analysis2.json").read_text())
roundlog = (OUT/"rounding.log").read_text().splitlines()
boundslog = (OUT/"bounds.log").read_text()
connlog = (OUT/"connectors.log").read_text()
lu13log = (OUT/"lu13.log").read_text()
nearestlog = (OUT/"nearest.log").read_text()
inspect = (OUT/"inspect_ranges.txt").read_text()

def trim_table():
    rows = ["| phase | trim | EU | role/owner | degree | ctrl | type | pcurve range | edge range | overhang |",
            "|---|---|---|---|---:|---:|---|---|---|---|"]
    for ph in p31.PHASES:
        for eu in p31.LOOP12_ORDER[ph]:
            t = tr12[(ph,eu)]
            typ = "rational (w=1.0)" if t.is_rational else "NONRATIONAL (NOW)"
            oh = f"{p31.dec(t.edge_domain[1]-t.curve_domain[1],12)}" if t.overhang else "0"
            rows.append(f"| {ph} | {t.edge} | {eu} | {t.role}/EU{t.owner} | {t.degree} | {len(t.ctrl)} | {typ} | "
                        f"[{p31.dec(t.curve_domain[0],16)}, {p31.dec(t.curve_domain[1],16)}] | "
                        f"[{p31.dec(t.edge_domain[0],16)}, {p31.dec(t.edge_domain[1],16)}] | {oh} |")
    return "\n".join(rows)

def range_table():
    rows = ["| phase | trim | edge interval (hex) | pcurve natural (hex) | d(hi) | d(hi)/ULP |",
            "|---|---|---|---|---:|---:|"]
    for ph in p31.PHASES:
        for eu in p31.LOOP12_ORDER[ph]:
            t = tr12[(ph,eu)]
            d = t.edge_domain[1]-t.curve_domain[1]
            ul = p31.ulp_h(t.curve_upper_bits)
            rows.append(f"| {ph} | {t.edge} | [{t.edge_bits[0]}, {t.edge_bits[1]}] | "
                        f"[{t.curve_lower_bits}, {t.curve_upper_bits}] | {p31.dec(d,20)} | "
                        f"{p31.dec(d/ul,10) if d else '0'} |")
    return "\n".join(rows)

def join_table():
    rows = ["| phase | loop | join | gap u | gap v |", "|---|---|---|---|---|"]
    for ph in p31.PHASES:
        for loop, key in (("LU12","joins12"), ("LU13","joins13")):
            for r in data[key][ph]:
                rows.append(f"| {ph} | {loop} | {r['a']} -> {r['b']} | {r['s1']} | {r['s2']} |")
    return "\n".join(rows)

def point_table():
    rows = ["| phase | lambda | exact w12 | exact w13 | vertical w12 | exact verdict | stored w12 | stored w13 | vertical w12 | stored verdict | rounding (U) |",
            "|---|---|---:|---:|---:|---|---:|---:|---:|---|---|"]
    for p in data["points"]:
        rows.append(f"| {p['phase']} | {p['label']} | {p['w12']} | {p['w13']} | {p.get('wv12','-')} | "
                    f"{p['st12']} | {p['wr12']} | {p['wr13']} | {p.get('wvr12','-')} | "
                    f"{'outside' if p['wr12']==0 and p['label']!='lambda=0' else 'inside' if p['wr12']>0 else 'boundary'} | "
                    f"({p['gu']},{p['gv']}) |")
    return "\n".join(rows)

def side_table():
    rows = ["| phase | lambda | trim | FU12 signed side | FU13 signed side |", "|---|---|---|---:|---:|"]
    for r in data["sides"]:
        rows.append(f"| {r['phase']} | {r['lam']} | {r['trim']} | {'+' if r['sign12']>0 else '-'} | {'+' if r['sign13']>0 else '-'} |")
    return "\n".join(rows)

def dist_table():
    rows = ["| phase | lambda0 | E13 lower UV d | E0/E20 exact UV d | E17 lower | E21 lower | E10 lower | E14 lower |",
            "|---|---:|---:|---:|---:|---:|---:|---:|"]
    key = {}
    for r in data["distances"]:
        key.setdefault((r["phase"], r["lam0"]), {})[r["trim"]] = r
    inv = {"1/100000000000":"1e-11","1/100000000":"1e-8","1/1000000":"1e-6"}
    for ph in p31.PHASES:
        for lam in ("1/100000000000","1/100000000","1/1000000"):
            g = key[(ph,lam)]
            h = g.get("E0") or g.get("E20")
            rows.append(f"| {ph} | {inv[lam]} | {g['E13']['hull_d']} | {h['exact_h']} | "
                        f"{g['E17']['hull_d']} | {g['E21']['hull_d'] if 'E21' in g else '-'} | "
                        f"{g['E10']['hull_d'] if 'E10' in g else '-'} | {g['E14']['hull_d'] if 'E14' in g else '-'} |")
    return "\n".join(rows)

def polygon_block():
    lines = []
    for ph in p31.PHASES:
        lines.append(f"### {ph}")
        for eu in p31.LOOP12_ORDER[ph]:
            t = tr12[(ph,eu)]
            lines.append(f"**{t.edge} / EU{eu}** degree {t.degree}, {len(t.ctrl)} ctrl, orient {t.orient}, type {'rational w=1' if t.is_rational else 'NOW nonrational'}")
            lines.append("```")
            for i,(u,v) in enumerate(t.ctrl):
                lines.append(f"{i:2d}: {p31.dec(u,25)} , {p31.dec(v,25)}   bits=({t.net_bits[i][0]},{t.net_bits[i][1]})")
            lines.append("```")
    return "\n".join(lines)

report = f"""# Platform #31 exact-real ARC side, corrected re-analysis (v2)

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

{trim_table()}

Weight/type detail is in `out/analysis2.log`; the E21 raw control row is in
`out/control_polygons.txt`. No required net is missing at either phase.

## Exact range comparison (edge.interval vs pcurve natural)

{range_table()}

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

{join_table()}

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

{boundslog.splitlines()[-1]}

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

{point_table()}

The vertical cross-check agrees for every exact-real sample and every stored
sample except the rounded `lambda=1e-11` point `(alo,1-1 ULP)`, whose +v ray
passes exactly through the shared vertex v0; that ray is degenerate and the +u
count is authoritative. Full crossing lists: `out/crossing_detail.txt`
(regenerated by `run_analysis.py` semantics; the certified engine is in
`p31exact.py`).

Nearest stored-point brackets (full log `out/nearest.log`):

{nearestlog}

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

{lu13log}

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

{polygon_block()}
"""
(ROOT/"REPORT.md").write_text(report)
print("wrote", ROOT/"REPORT.md", len(report), "bytes")
