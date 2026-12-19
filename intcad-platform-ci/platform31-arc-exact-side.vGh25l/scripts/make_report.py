#!/usr/bin/env python3
"""Compose REPORT.md from the exact-arithmetic run artifacts.
All numbers are copied from out/exact_side.json, out/exact_side.log and
out/crossing_detail.txt (produced by scripts/exact_side.py)."""
import json, pathlib, importlib.util, re
from fractions import Fraction as F

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "out"
spec = importlib.util.spec_from_file_location("es", ROOT / "scripts" / "exact_side.py")
es = importlib.util.module_from_spec(spec); spec.loader.exec_module(es)

trims = es.build()
data = json.loads((OUT / "exact_side.json").read_text())
log = (OUT / "exact_side.log").read_text().splitlines()
contact = (OUT / "local_contact.txt").read_text()
crossdet = (OUT / "crossing_detail.txt").read_text()
selfchk = (OUT / "selfcheck.txt").read_text()

phase_label = {
    "post-face-classify-live": "pre-merge (`post-face-classify-live`)",
    "pre-trim": "pre-trim (`pre-trim`, post-insertion)",
}

def meta_table():
    rows = ["| phase | trim | EU | role/owner | degree | ctrl | rational? | natural domain | endpoints (bits) |",
            "|---|---|---|---|---:|---:|---|---|---|"]
    for ph in es.PHASES:
        for eu in es.LOOP[ph]:
            t = trims[(ph, eu)]
            weights = sorted(set(t.wbits))
            if weights == ["3ff0000000000000"]:
                rat = "no (all w=1.0)"
            elif weights == ["ffefffffffffffff"]:
                rat = "uniform sentinel w=-DBL_MAX; u,v reduce to non-rational"
            else:
                rat = "yes (weights " + ",".join(weights) + ")"
            eb = t.endpoint_bits()
            rows.append(f"| {ph} | {t.edge} | {eu} | {t.role}/EU{t.owner} | {t.degree} | {len(t.ctrl)} | "
                        f"{rat} | [{es.dec(t.domain[0],17)}, {es.dec(t.domain[1],17)}] | "
                        f"({eb[0]},{eb[1]}) -> ({eb[2]},{eb[3]}) |")
    return "\n".join(rows)

def joins_table():
    rows = ["| phase | join (FU12/LU12 order) | end -> start (u,v) | gap |",
            "|---|---|---|---|"]
    for ph in es.PHASES:
        order = es.LOOP[ph]
        for a, b in zip(order, order[1:] + order[:1]):
            ta, tb = trims[(ph, a)], trims[(ph, b)]
            ea = ta.ctrl[-1] if ta.orient == "Same" else ta.ctrl[0]
            eb = tb.ctrl[0] if tb.orient == "Same" else tb.ctrl[-1]
            h1 = ta.net_bits[-1 if ta.orient == "Same" else 0][0]
            h2 = tb.net_bits[0 if tb.orient == "Same" else -1][0]
            v1 = ta.net_bits[-1 if ta.orient == "Same" else 0][1]
            v2 = tb.net_bits[0 if tb.orient == "Same" else -1][1]
            g1, s1 = es.ulp_gap(h1, h2); g2, s2 = es.ulp_gap(v1, v2)
            rows.append(f"| {ph} | {ta.edge}(EU{a}, {ta.orient}) -> {tb.edge}(EU{b}, {tb.orient}) | "
                        f"({es.dec(ea[0],20)},{es.dec(ea[1],20)}) -> ({es.dec(eb[0],20)},{es.dec(eb[1],20)}) | "
                        f"du={s1}, dv={s2} |")
    return "\n".join(rows)

def point_table():
    rows = ["| phase | lambda | exact-real winding | exact-real verdict | stored-UV winding | stored-UV verdict | rounding (ULP u,v) |",
            "|---|---|---|---|---|---|---|"]
    for p in data["points"]:
        rows.append(f"| {p['phase']} | {p['lambda_label']} | {p['exact_winding']} | {p['exact_status']} | "
                    f"{p['rounded_winding']} | {p['rounded_status']} | ({p['rounding_du_ulp']}, {p['rounding_dv_ulp']}) |")
    return "\n".join(rows)

def nearest_table():
    rows = ["| phase | lambda | stored-UV nearest trim | stored-UV distance bracket |",
            "|---|---|---|---:|"]
    for p in data["points"]:
        if "nearest_trim" not in p: continue
        rows.append(f"| {p['phase']} | {p['lambda_label']} | {p['nearest_trim']} | "
                    f"[{p['nearest_lower_d']}, {p['nearest_upper_d']}] |")
    return "\n".join(rows)

def side_table():
    rows = ["| phase | lambda | trim | sign of cross(T, X-C) | oriented side |",
            "|---|---|---|---:|---|"]
    for r in data["side_rows"]:
        rows.append(f"| {r['phase']} | {r['lam']} | {r['trim']} | {r['sign']} | {r['side']} |")
    return "\n".join(rows)

def distance_table():
    rows = ["| phase | lambda0 | E13 lower d | E0/E20 exact min d | E17 lower d | E21 lower d | E10 lower d | E14 lower d |",
            "|---|---:|---:|---:|---:|---:|---:|---:|"]
    key = {}
    for r in data["distances"]:
        key.setdefault((r["phase"], r["lam0"]), {})[r["trim"]] = r
    for ph in es.PHASES:
        for lam0 in ("1/100000000000", "1/100000000", "1/1000000"):
            k = (ph, lam0)
            if k not in key: continue
            g = key[k]
            rows.append("| " + ph + " | " + ({"1/100000000000":"1e-11","1/100000000":"1e-8","1/1000000":"1e-6"}[lam0]) + " | "
                        + (g["E13"]["hull_d"] if "E13" in g else "-") + " | "
                        + ((g["E0"]["exact_horizontal"] if "E0" in g and g["E0"]["exact_horizontal"] else g["E20"]["exact_horizontal"]) if ("E0" in g or "E20" in g) else "-") + " | "
                        + (g["E17"]["hull_d"] if "E17" in g else "-") + " | "
                        + (g["E21"]["hull_d"] if "E21" in g else "-") + " | "
                        + (g["E10"]["hull_d"] if "E10" in g else "-") + " | "
                        + (g["E14"]["hull_d"] if "E14" in g else "-") + " |")
    return "\n".join(rows)

def polygon_block():
    lines = []
    for ph in es.PHASES:
        lines.append(f"### {ph}")
        for eu in es.LOOP[ph]:
            t = trims[(ph, eu)]
            lines.append(f"**{t.edge} / EU{eu}** ({t.degree}, {len(t.ctrl)} ctrl, orient {t.orient})")
            lines.append("```")
            for i, (u, v) in enumerate(t.ctrl):
                lines.append(f"{i:2d}: {es.dec(u,25)} , {es.dec(v,25)}   bits=({t.net_bits[i][0]},{t.net_bits[i][1]})")
            lines.append("```")
    return "\n".join(lines)

report = f"""# Platform #31 exact-real oriented side of ARC(lambda) against F6 / LU12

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

{meta_table()}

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

{joins_table()}

Exact endpoint bits are in `out/control_polygons.txt`. Notable non-zero gaps:
pre-merge E10->E14 is 1 ULP in u, E14->E0 is 3 ULP in u (both at v=0/1);
pre-trim all four joins are bit-exact. The face-domain `ahi`
(`0x3fe674efd7bd1dfa`) equals E14's max u exactly, is 1 ULP above E10's max u
and 3 ULP above E0's max u.

## Loop orientation (exact signed area)

| phase | exact signed area | sign | orientation |
|---|---:|---:|---|
| pre-merge | {es.dec(F(data['areas']['post-face-classify-live']),22)} | + | CCW: loop interior is LEFT of FU12-directed travel |
| pre-trim | {es.dec(F(data['areas']['pre-trim']),22)} | + | CCW: loop interior is LEFT of FU12-directed travel |

Independent control: a shoelace over the control polygons gives
`{selfchk.splitlines()[1].split('shoelace')[-1].strip()}` (pre-merge) and
`{selfchk.splitlines()[2].split('shoelace')[-1].strip()}` (pre-trim), same sign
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
`G'(0) = {contact.splitlines()[1].split("G'(0)=")[1].split(" sign")[0].strip()}`,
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

{point_table()}

Stored-point nearest trim and exact-real distance bracket (the lower bound is
the control-hull distance; the upper bound is an exact evaluation at the
stationarity foot):

{nearest_table()}

Oriented side at the nearest foot of the exact-real candidate (LEFT = interior
for a CCW loop; E13 is directed v0->v8 by EU55 Same, E0/E20 are directed from
v1/v13 back to v0 by the Opposite edgeuse):

{side_table()}

Key rounding fact: at `lambda=1e-11` the exact-real u is
`{es.dec(es.bits_frac('3fd316205085c40b') + F(1,10**11)*es.bits_frac('3ed24e3384b4cbb1')*(es.bits_frac('3fe674efd7bd1dfa')-es.bits_frac('3fd316205085c40b')),22)}`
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

{distance_table()}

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

{polygon_block()}
"""

(ROOT / "REPORT.md").write_text(report)
print("wrote", ROOT / "REPORT.md", len(report), "bytes")
