#!/usr/bin/env python3
"""Exact-rational side-of-ARC diagnostic for Platform #31 (offline).

All curve data are the stored binary64 control nets from uv.raw, read as
exact binary64 rationals (not native evaluator output).  All arithmetic is
Fraction.  No floats are used for any decision; Decimal is used only to
print approximate magnitudes for the report.
"""
import re, json, struct, sys, pathlib
from fractions import Fraction
from decimal import Decimal, getcontext, ROUND_HALF_EVEN

getcontext().prec = 50
ROOT = pathlib.Path(__file__).resolve().parent.parent
IN = ROOT / "input" / "uv.raw"
OUT = ROOT / "out"

D = Fraction  # shorthand

# ---------------------------------------------------------------- bit helpers
def bits_frac(h):
    return Fraction(struct.unpack('>d', bytes.fromhex(h))[0])

def bits_float(h):
    return struct.unpack('>d', bytes.fromhex(h))[0]

def bits_exp(h):
    """unbiased binary64 exponent of a finite non-zero value from its bits."""
    b = int(h, 16)
    e = (b >> 52) & 0x7FF
    if e == 0:
        # subnormal
        m = b & ((1 << 52) - 1)
        if m == 0:
            return None
        shift = 52 - m.bit_length() + 1
        return -1022 - shift
    return e - 1023

def ulp(h):
    e = bits_exp(h)
    return Fraction(2) ** (e - 52)

def ulp_gap(h1, h2):
    """|x1-x2| measured in ULPs of the larger-magnitude endpoint."""
    x1, x2 = bits_frac(h1), bits_frac(h2)
    if x1 == x2:
        return Fraction(0), "0"
    # use ulp of the endpoint with larger exponent
    e1, e2 = bits_exp(h1), bits_exp(h2)
    e = max(e1 if e1 is not None else -2000, e2 if e2 is not None else -2000)
    u = Fraction(2) ** (e - 52)
    g = abs(x1 - x2) / u
    if g.denominator == 1:
        return g, str(g.numerator) + " ULP"
    return g, dec(g) + " ULP"

def dec(x, nd=25):
    if isinstance(x, Fraction):
        s = Decimal(x.numerator) / Decimal(x.denominator)
    else:
        s = Decimal(x)
    return format(s, f".{nd}g")

def dec_sqrt(x):
    if isinstance(x, Fraction):
        s = Decimal(x.numerator) / Decimal(x.denominator)
    else:
        s = Decimal(x)
    return format(s.sqrt(), ".25g")

# ---------------------------------------------------------------- polynomials
def pzero(p):
    return [Fraction(0)] if not p else p

def padd(a, b):
    n = max(len(a), len(b))
    r = [Fraction(0)] * n
    for i in range(n):
        r[i] = (a[i] if i < len(a) else Fraction(0)) + (b[i] if i < len(b) else Fraction(0))
    return ptrim(r)

def psub(a, b):
    n = max(len(a), len(b))
    r = [Fraction(0)] * n
    for i in range(n):
        r[i] = (a[i] if i < len(a) else Fraction(0)) - (b[i] if i < len(b) else Fraction(0))
    return ptrim(r)

def pmul(a, b):
    r = [Fraction(0)] * (len(a) + len(b) - 1)
    for i, x in enumerate(a):
        for j, y in enumerate(b):
            r[i + j] += x * y
    return ptrim(r)

def pscale(a, s):
    return ptrim([x * s for x in a])

def ptrim(a):
    while len(a) > 1 and a[-1] == 0:
        a.pop()
    return a

def pder(a):
    if len(a) <= 1:
        return [Fraction(0)]
    return [a[i] * i for i in range(1, len(a))]

def peval(a, x):
    r = Fraction(0)
    for c in reversed(a):
        r = r * x + c
    return r

def pdivmod(a, b):
    a = list(a)
    b = ptrim(list(b))
    if len(b) == 0 or b[-1] == 0:
        raise ZeroDivisionError
    q = [Fraction(0)] * max(1, len(a) - len(b) + 1)
    while len(a) >= len(b) and a:
        if a[-1] == 0:
            a.pop(); continue
        c = a[-1] / b[-1]
        d = len(a) - len(b)
        q[d] += c
        for i, bi in enumerate(b):
            a[d + i] -= c * bi
        while a and a[-1] == 0:
            a.pop()
    return ptrim(q), ptrim(a if a else [Fraction(0)])

def pgcd(a, b):
    a, b = ptrim(list(a)), ptrim(list(b))
    while len(b) > 1 or (len(b) == 1 and b[0] != 0):
        _, r = pdivmod(a, b)
        a, b = b, r
    # normalise
    if len(a) == 1 and a[0] == 0:
        return [Fraction(0)]
    return pscale(a, Fraction(1) / a[-1])

def psquarefree(p):
    p = ptrim(list(p))
    if len(p) <= 1:
        return p
    g = pgcd(p, pder(p))
    q, _ = pdivmod(p, g)
    return ptrim(q)

def pfactor_linear(p, root):
    """divide p by (x-root) exactly; p(root) must be 0"""
    assert peval(p, root) == 0
    q, r = pdivmod(p, [Fraction(-root), Fraction(1)])
    assert r == [Fraction(0)] or (len(r) == 1 and r[0] == 0)
    return q

# ---------------------------------------------------------------- Sturm
def sturm_seq(p):
    p = psquarefree(p)
    seq = [p, pder(p)]
    while True:
        a, b = seq[-2], seq[-1]
        if len(b) == 1 and b[0] == 0:
            break
        _, r = pdivmod(a, b)
        if len(r) == 1 and r[0] == 0:
            break
        seq.append(pscale(r, Fraction(-1)))
    return seq

def sign(x):
    return 0 if x == 0 else (1 if x > 0 else -1)

def sign_variations(seq, x):
    vals = [sign(peval(q, x)) for q in seq]
    vals = [v for v in vals if v != 0]
    return sum(1 for a, b in zip(vals, vals[1:]) if a != b)

def count_roots_open(p, a, b):
    """Number of distinct real roots of p in (a,b), assuming p(a),p(b)!=0."""
    seq = sturm_seq(p)
    return max(0, sign_variations(seq, a) - sign_variations(seq, b))

def isolate_roots(p, a, b, maxwidth=Fraction(1, 1 << 70)):
    """Return (roots_at_a, roots_at_b, intervals) for roots in [a,b].
    Root intervals are (lo,hi) rationals bracketing exactly one root and
    are at most maxwidth wide (unless the root is rational, then lo==hi)."""
    p = ptrim(list(p))
    roots_a = []
    roots_b = []
    while peval(p, a) == 0:
        roots_a.append(Fraction(a))
        p = pfactor_linear(p, a)
    while peval(p, b) == 0:
        roots_b.append(Fraction(b))
        p = pfactor_linear(p, b)
    intervals = []
    if len(p) <= 1:
        return roots_a, roots_b, intervals
    if count_roots_open(p, a, b) == 0:
        return roots_a, roots_b, intervals
    stack = [(Fraction(a), Fraction(b), p)]
    while stack:
        lo, hi, poly = stack.pop()
        cnt = count_roots_open(poly, lo, hi)
        if cnt == 0:
            continue
        mid = (lo + hi) / 2
        if peval(poly, mid) == 0:
            intervals.append((mid, mid))
            q = pfactor_linear(poly, mid)
            stack.append((lo, mid, q))
            stack.append((mid, hi, q))
            continue
        if cnt == 1 and hi - lo <= maxwidth:
            intervals.append((lo, hi))
            continue
        stack.append((lo, mid, poly))
        stack.append((mid, hi, poly))
    intervals.sort()
    return roots_a, roots_b, intervals

def sign_on_isolated(p, lo, hi):
    """Sign of p on (lo,hi) when it has no root there; uses lo (or mid)."""
    if lo == hi:
        return 0
    x = (lo + hi) / 2
    return sign(peval(p, x))

# ---------------------------------------------------------------- net parsing
def parse_kv_net(line):
    body = line.split(" ", 2)[2]  # after '[uv31] scale=..'
    rec = {}
    m = re.search(r" phase=([^\s]+)", body); rec["phase"] = m.group(1)
    m = re.search(r" role=([^\s]+)", body); rec["role"] = m.group(1)
    m = re.search(r" owner=Some\(EdgeuseId\(([0-9]+)\)\)", body); rec["owner"] = int(m.group(1))
    m = re.search(r" degree=([0-9]+)", body); rec["degree"] = int(m.group(1))
    m = re.search(r" knots=\[([^\]]*)\]", body); rec["knots_bits"] = [x.strip() for x in m.group(1).split(",")]
    m = re.search(r" net=\[((?:[^\[\]]|\[[^\]]*\])*)\]", body)
    rec["net_bits"] = [[x.strip() for x in r.split(",")] for r in re.findall(r"\[([^\]]*)\]", m.group(1))]
    m = re.search(r" hash=Some\(([0-9]+)\)", body); rec["hash"] = int(m.group(1)) if m else None
    return rec

def load_nets():
    out = {}
    for line in IN.read_text().splitlines():
        if line.startswith("[uv31] scale=0.01 slot-net "):
            r = parse_kv_net(line)
            out[(r["phase"], r["owner"], r["role"])] = r
    return out

# ---------------------------------------------------------------- spline
class Span:
    __slots__ = ("a", "b", "cu", "cv")
    def __init__(self, a, b, cu, cv):
        self.a, self.b, self.cu, self.cv = a, b, cu, cv

class Trim:
    def __init__(self, phase, edge, eu, owner, role, orient, net):
        self.phase = phase; self.edge = edge; self.eu = eu; self.owner = owner
        self.role = role; self.orient = orient
        self.degree = net["degree"]
        self.knots = [bits_frac(h) for h in net["knots_bits"]]
        self.net_bits = net["net_bits"]
        self.ctrl = [(bits_frac(p[0]), bits_frac(p[1])) for p in net["net_bits"]]
        self.wbits = [p[3] for p in net["net_bits"]]
        self.zbits = [p[2] for p in net["net_bits"]]
        self.hash = net["hash"]
        self.n = len(self.ctrl); self.p = self.degree
        assert len(self.knots) == self.n + self.p + 1
        self.spans = self._spans()
        self.domain = (self.knots[self.p], self.knots[self.n])

    def _de_boor(self, t):
        p = self.p; T = self.knots; P = self.ctrl
        n = self.n
        if t == T[p]:
            return P[0]
        if t == T[n]:
            return P[-1]
        k = None
        for kk in range(p, n):
            if T[kk] <= t < T[kk + 1]:
                k = kk
                break
        if k is None:
            raise ValueError("t outside de Boor domain")
        d = [P[k - p + j] for j in range(p + 1)]
        for r in range(1, p + 1):
            for j in range(p, r - 1, -1):
                den = T[k + 1 + j - r] - T[k - p + j]
                if den == 0:
                    alpha = Fraction(0)
                else:
                    alpha = (t - T[k - p + j]) / den
                d[j] = ((1 - alpha) * d[j - 1][0] + alpha * d[j][0],
                        (1 - alpha) * d[j - 1][1] + alpha * d[j][1])
        return d[p]

    def _interp_span(self, a, b):
        nodes = [Fraction(0), Fraction(1, 3), Fraction(2, 3), Fraction(1)]
        ys = [self._de_boor(a + (b - a) * s) for s in nodes]
        # Lagrange -> cubic coefficients ascending in local s
        cu = [Fraction(0)] * 4
        cv = [Fraction(0)] * 4
        for j, sj in enumerate(nodes):
            base = [Fraction(1)]
            den = Fraction(1)
            for k, sk in enumerate(nodes):
                if k == j: continue
                base = pmul(base, [Fraction(-sk), Fraction(1)])
                den *= (sj - sk)
            f = Fraction(1) / den
            for i, c in enumerate(base):
                cu[i] += ys[j][0] * c * f
                cv[i] += ys[j][1] * c * f
        return ptrim(cu), ptrim(cv)

    def _spans(self):
        p, T, n = self.p, self.knots, self.n
        uniq = sorted(set(T[p:n + 1]))
        spans = []
        for a, b in zip(uniq, uniq[1:]):
            cu, cv = self._interp_span(a, b)
            spans.append(Span(a, b, cu, cv))
        return spans

    def endpoint_bits(self):
        return [self.net_bits[0][0], self.net_bits[0][1],
                self.net_bits[-1][0], self.net_bits[-1][1]]

    def poly_at(self, span, field, s):
        return peval(span.cu if field == 0 else span.cv, s)

    def eval_nat(self, t):
        for sp in self.spans:
            if sp.a <= t <= sp.b:
                s = (t - sp.a) / (sp.b - sp.a)
                return peval(sp.cu, s), peval(sp.cv, s)
        raise ValueError("t outside")

    def oriented_spans(self):
        """spans as oriented functions of s in [0,1]"""
        res = []
        for sp in self.spans:
            if self.orient == "Same":
                res.append(Span(sp.a, sp.b, sp.cu, sp.cv))
            else:
                # t = b - (b-a)s -> substitute s -> 1-s
                cu = ptrim([sum((c if i == 0 else 0) for c in []) or 0 for _ in []]) if False else rev_poly(sp.cu)
                cv = rev_poly(sp.cv)
                res.append(Span(sp.b, sp.a, cu, cv))
        return res

def rev_poly(p):
    """q(s)=p(1-s)"""
    out = [Fraction(0)]
    for i, c in enumerate(p):
        out = padd(out, pscale(expand_one_minus(i), c))
    return ptrim(out)

def expand_one_minus(i):
    # coefficients of (1-s)^i ascending
    coeff = [Fraction(1)]
    for _ in range(i):
        coeff = pmul(coeff, [Fraction(1), Fraction(-1)])
    return coeff

# ---------------------------------------------------------------- area / winding
def trim_area_natural(tr):
    total = Fraction(0)
    for sp in tr.spans:
        du = pder(sp.cu); dv = pder(sp.cv)
        integrand = psub(pmul(sp.cu, dv), pmul(sp.cv, du))
        # integral over s in [0,1]
        anti = [Fraction(0)]
        for i, c in enumerate(integrand):
            anti.append(c / (i + 1))
        total += peval(anti, Fraction(1)) - peval(anti, Fraction(0))
    return total / 2

def trim_area_oriented(tr):
    a = trim_area_natural(tr)
    return a if tr.orient == "Same" else -a

def crossing_count(tr, pu, pv):
    """signed winding crossings of half-open ray for oriented trim"""
    total = 0
    for sp in tr.oriented_spans():
        V = psub(sp.cv, [pv])
        cnt = count_roots_open(V, Fraction(0), Fraction(1))
        if cnt == 0:
            continue
        ra, rb, intervals = isolate_roots(V, Fraction(0), Fraction(1))
        # include s=0 root, exclude s=1 root
        roots = []
        if peval(V, Fraction(0)) == 0:
            roots.append(Fraction(0))
        for lo, hi in intervals:
            roots.append((lo, hi))
        # s=1 root excluded (belongs to next piece)
        for rt in roots:
            if isinstance(rt, Fraction):
                lo = hi = rt
            else:
                lo, hi = rt
            # sign of U-pu on this interval (no root there)
            d = 1 if count_roots_open(psub(sp.cu, [pu]), lo, hi) == 0 else None
            if d is None:
                uval = peval(sp.cu, (lo + hi) / 2)
            else:
                uval = peval(sp.cu, lo if lo != hi else lo)
            if uval <= pu:
                continue
            if lo == hi:
                Vp = peval(pder(V), lo)
                dirn = sign(Vp)
            else:
                dirn = sign(peval(V, hi) - peval(V, lo))
            if dirn == 0:
                continue
            total += dirn
    return total

def winding(trims, P):
    return sum(crossing_count(tr, P[0], P[1]) for tr in trims)

# ---------------------------------------------------------------- hull/distance
def cross(o, a, b):
    return (a[0]-o[0])*(b[1]-o[1]) - (a[1]-o[1])*(b[0]-o[0])

def convex_hull(points):
    pts = sorted(set(points))
    if len(pts) < 2: return pts
    lower = []
    for p in pts:
        while len(lower) >= 2 and cross(lower[-2], lower[-1], p) <= 0:
            lower.pop()
        lower.append(p)
    upper = []
    for p in reversed(pts):
        while len(upper) >= 2 and cross(upper[-2], upper[-1], p) <= 0:
            upper.pop()
        upper.append(p)
    return lower[:-1] + upper[:-1]

def point_seg_dist2(P, A, B):
    ab = (B[0]-A[0], B[1]-A[1])
    ap = (P[0]-A[0], P[1]-A[1])
    den = ab[0]*ab[0] + ab[1]*ab[1]
    if den == 0:
        return ap[0]*ap[0] + ap[1]*ap[1]
    t = (ap[0]*ab[0] + ap[1]*ab[1]) / den
    if t <= 0: return ap[0]*ap[0] + ap[1]*ap[1]
    if t >= 1:
        return (P[0]-B[0])**2 + (P[1]-B[1])**2
    q = (A[0] + t*ab[0], A[1] + t*ab[1])
    return (P[0]-q[0])**2 + (P[1]-q[1])**2

def seg_seg_intersect(A, B, C, D):
    d1 = cross(C, D, A); d2 = cross(C, D, B)
    d3 = cross(A, B, C); d4 = cross(A, B, D)
    if ((d1 > 0 and d2 < 0) or (d1 < 0 and d2 > 0)) and ((d3 > 0 and d4 < 0) or (d3 < 0 and d4 > 0)):
        return True
    def on(P, Q, R):
        return min(P[0],Q[0]) <= R[0] <= max(P[0],Q[0]) and min(P[1],Q[1]) <= R[1] <= max(P[1],Q[1]) and cross(P,Q,R) == 0
    return on(C,D,A) or on(C,D,B) or on(A,B,C) or on(A,B,D)

def point_in_convex(poly, P):
    if len(poly) < 3:
        return False
    s = None
    for a, b in zip(poly, poly[1:] + poly[:1]):
        c = cross(a, b, P)
        sg = sign(c)
        if sg == 0: continue
        if s is None: s = sg
        elif s != sg: return False
    return True

def point_poly_dist2(P, poly):
    if point_in_convex(poly, P):
        return Fraction(0)
    n = len(poly)
    if n == 1:
        return (P[0]-poly[0][0])**2 + (P[1]-poly[0][1])**2
    best = None
    for a, b in zip(poly, poly[1:] + poly[:1]):
        d = point_seg_dist2(P, a, b)
        best = d if best is None or d < best else best
    return best

def span_nearest(P, sp):
    """Stationary points of squared distance on one cubic span, exact.
    Returns list of (s, d2) candidates (s rational midpoint of each root
    bracket) plus the two span endpoints."""
    Pu, Pv = P
    Du = psub(sp.cu, [Pu]); Dv = psub(sp.cv, [Pv])
    D2 = padd(pmul(Du, Du), pmul(Dv, Dv))
    dD = pder(D2)
    cands = [(Fraction(0), peval(D2, Fraction(0))),
             (Fraction(1), peval(D2, Fraction(1)))]
    ra, rb, ivs = isolate_roots(dD, Fraction(0), Fraction(1))
    for lo, hi in ivs:
        s = (lo + hi) / 2
        cands.append((s, peval(D2, s)))
    return cands

def point_trim_distance(P, tr):
    """(upper d2, foot s, span, hull lower d2)."""
    hull = convex_hull(tr.ctrl)
    lo2 = point_poly_dist2(P, hull)
    u_lo = min(u for (u, v) in tr.ctrl); u_hi = max(u for (u, v) in tr.ctrl)
    if all(v == 1 for (u, v) in tr.ctrl) and u_lo <= P[0] <= u_hi:
        return (P[1] - 1) ** 2, Fraction(0), None, lo2
    best = None
    for sp in tr.spans:
        for s, d2 in span_nearest(P, sp):
            if best is None or d2 < best[1]:
                best = (sp, d2, s)
    return best[1], best[2], best[0], lo2

def point_trim_side(P, tr):
    """sign of cross(T, P-C) at the nearest point; + means P is left of the
    directed (FU12-oriented) trim.  For horizontal trims the tangent is exact."""
    u_lo = min(u for (u, v) in tr.ctrl); u_hi = max(u for (u, v) in tr.ctrl)
    if all(v == 1 for (u, v) in tr.ctrl) and u_lo <= P[0] <= u_hi:
        tx = -1 if tr.orient == "Opposite" else 1
        return tx * (P[1] - 1), "horizontal"
    best = None
    for sp in tr.oriented_spans():
        for s, d2 in span_nearest(P, sp):
            if best is None or d2 < best[1]:
                best = (sp, d2, s)
    sp, d2, s = best
    C = (peval(sp.cu, s), peval(sp.cv, s))
    T = (peval(pder(sp.cu), s), peval(pder(sp.cv), s))
    W = (P[0] - C[0], P[1] - C[1])
    return T[0] * W[1] - T[1] * W[0], f"curved s={dec(s,12)}"

def seg_poly_dist2(S0, S1, poly):
    # if segment touches / is inside polygon -> 0 (distance lower bound)
    n = len(poly)
    for i in range(n):
        if seg_seg_intersect(S0, S1, poly[i], poly[(i+1) % n]):
            return Fraction(0)
    if point_in_convex(poly, S0) or point_in_convex(poly, S1):
        return Fraction(0)
    best = None
    for V in poly:
        d = point_seg_dist2(V, S0, S1)
        best = d if best is None or d < best else best
    for a, b in zip(poly, poly[1:] + poly[:1]):
        # segment-segment distance: min endpoints-to-segment (they don't cross)
        d = min(point_seg_dist2(a, S0, S1), point_seg_dist2(b, S0, S1),
                point_seg_dist2(S0, a, b), point_seg_dist2(S1, a, b))
        best = d if best is None or d < best else best
    return best if best is not None else Fraction(0)

# ---------------------------------------------------------------- build trims
PHASES = ["post-face-classify-live", "pre-trim"]
EDGE = {  # phase -> eu -> (edge label, orientation, owner eu, role)
    "post-face-classify-live": {
        43: ("E10", "Same", 43, "own"),
        59: ("E14", "Same", 59, "own"),
        2:  ("E0",  "Opposite", 2, "own"),
        55: ("E13", "Same", 55, "own"),
        71: ("E17", "Same", 71, "own"),
    },
    "pre-trim": {
        84: ("E21", "Same", 84, "own"),
        82: ("E20", "Opposite", 83, "mate"),
        55: ("E13", "Same", 55, "own"),
        71: ("E17", "Same", 71, "own"),
    },
}
LOOP = {
    "post-face-classify-live": [55, 71, 43, 59, 2],
    "pre-trim": [55, 71, 84, 82],
}

def build():
    nets = load_nets()
    trims = {}
    for ph in PHASES:
        for eu, (lab, orient, owner, role) in EDGE[ph].items():
            key = (ph, owner, role)
            if key not in nets:
                print("MISSING", key); continue
            trims[(ph, eu)] = Trim(ph, lab, eu, owner, role, orient, nets[key])
    return trims

def main():
    OUT.mkdir(exist_ok=True)
    trims = build()
    log = []

    def say(s=""):
        print(s); log.append(s)

    say("== TRIMS ==")
    for key in sorted(trims, key=lambda k: (k[0], k[1])):
        tr = trims[key]
        say(f"{tr.phase} EU{tr.eu} {tr.edge} role={tr.role} owner=EU{tr.owner} "
            f"degree={tr.degree} ctrl={len(tr.ctrl)} knotspans={len(tr.spans)} "
            f"domain=[{dec(tr.domain[0])},{dec(tr.domain[1])}] orient={tr.orient} "
            f"hash={tr.hash} weight_bits={sorted(set(tr.wbits))} z_bits={sorted(set(tr.zbits))}")
        say(f"  endpoints bits min={tr.endpoint_bits()[:2]} max={tr.endpoint_bits()[2:]}")

    # control polygons, full
    with open(OUT / "control_polygons.txt", "w") as f:
        for key in sorted(trims):
            tr = trims[key]
            f.write(f"{tr.phase} EU{tr.eu} {tr.edge} degree={tr.degree}\n")
            for i, (u, v) in enumerate(tr.ctrl):
                f.write(f"  [{i}] u={dec(u,25)} v={dec(v,25)}  u_bits={tr.net_bits[i][0]} v_bits={tr.net_bits[i][1]}\n")

    # joins in loop order
    say("\n== LOOP JOINS (FU12/LU12) ==")
    joins = {}
    for ph in PHASES:
        order = LOOP[ph]
        say(f"phase {ph}: " + " -> ".join(f"{trims[(ph,eu)].edge}(EU{eu})" for eu in order))
        for a, b in zip(order, order[1:] + order[:1]):
            ta, tb = trims[(ph, a)], trims[(ph, b)]
            ea = ta.ctrl[-1] if ta.orient == "Same" else ta.ctrl[0]
            eb = tb.ctrl[0] if tb.orient == "Same" else tb.ctrl[-1]
            # oriented end of a = ctrl[-1] (Same) or ctrl[0] (Opposite);
            # oriented start of b = ctrl[0] (Same) or ctrl[-1] (Opposite)
            eu1, ev1 = ea; eu2, ev2 = eb
            g1, s1 = ulp_gap(ta.net_bits[-1 if ta.orient == "Same" else 0][0],
                              tb.net_bits[0 if tb.orient == "Same" else -1][0])
            g2, s2 = ulp_gap(ta.net_bits[-1 if ta.orient == "Same" else 0][1],
                              tb.net_bits[0 if tb.orient == "Same" else -1][1])
            say(f"  {ta.edge}(EU{a}) -> {tb.edge}(EU{b}): end=({dec(eu1,22)},{dec(ev1,22)}) "
                f"start=({dec(eu2,22)},{dec(ev2,22)}) du={s1} dv={s2}")
            joins[(ph, a, b)] = (g1, g2, s1, s2)

    # orientation
    say("\n== ORIENTATION ==")
    areas = {}
    for ph in PHASES:
        order = LOOP[ph]
        area = sum(trim_area_oriented(trims[(ph, eu)]) for eu in order)
        areas[ph] = area
        say(f"phase {ph}: signed area (exact) = {dec(area,28)} ; sign={sign(area)} "
            f"=> {'CCW (interior left)' if area > 0 else 'CW (interior right)' if area < 0 else 'degenerate'}")

    # candidate constants
    alo_b = "3fd316205085c40b"; ahi_b = "3fe674efd7bd1dfa"
    s0_b = "3ed24e3384b4cbb1"; D_b = "3ee4f8b588e368f1"
    alo, ahi, s0, Dv = bits_frac(alo_b), bits_frac(ahi_b), bits_frac(s0_b), bits_frac(D_b)
    du = s0 * (ahi - alo); dv = -Dv
    cand0 = (alo, Fraction(1))
    cand1 = (alo + du, Fraction(1) + dv)
    say("\n== EXACT-REAL CANDIDATE ==")
    say(f"alo={dec(alo,28)} ahi={dec(ahi,28)} s0={dec(s0,20)} D={dec(Dv,20)}")
    say(f"du={dec(du,28)} dv={dec(dv,20)} |d|={dec_sqrt(du*du+dv*dv)}")
    say(f"X(0)=({dec(cand0[0],28)},{dec(cand0[1],28)})")
    say(f"X(1)=({dec(cand1[0],28)},{dec(cand1[1],28)})")

    # exact line-crossing proof for each loop trim
    say("\n== NON-CROSSING: LINE vs TRIM (0<lambda<=1) ==")
    proofs = {}
    for ph in PHASES:
        for eu in LOOP[ph]:
            tr = trims[(ph, eu)]
            # line intersection G(s)=cross(X0-C(s), d)
            G_roots = []
            max_abs_lam = None
            for sp in tr.spans:
                Gu = pmul(psub([cand0[0]], sp.cu), [dv])
                Gv = pmul(psub([cand0[1]], sp.cv), [du])
                G = psub(Gu, Gv)
                ra, rb, ivs = isolate_roots(G, Fraction(0), Fraction(1))
                for lo, hi in ivs:
                    # candidate parameter at the isolated root (exact rational eval bound)
                    umid = peval(sp.cu, (lo + hi) / 2)
                    lam = (umid - alo) / du
                    G_roots.append((tr.edge, sp, lo, hi, lam))
                if peval(G, Fraction(0)) == 0:
                    G_roots.append((tr.edge, sp, Fraction(0), Fraction(0), Fraction(0)))
            # convex-hull separation of the candidate segment and trim control hull
            hull = convex_hull(tr.ctrl)
            d2_hull = seg_poly_dist2(cand0, cand1, hull)
            # exact horizontal-trim special case
            horiz = all(v == 1 for (u, v) in tr.ctrl)
            u_min = min(u for (u, v) in tr.ctrl); u_max = max(u for (u, v) in tr.ctrl)
            cand_inside_trim_u = u_min <= alo and alo + du <= u_max
            proofs[(ph, eu)] = dict(roots=len(G_roots), hull_d2=d2_hull, horiz=horiz,
                                    cand_u_within_trim=bool(horiz and cand_inside_trim_u),
                                    rootslist=[(r[0], dec(r[4], 20)) for r in G_roots])
            say(f"{ph} {tr.edge} (EU{eu}): line-intersection roots={len(G_roots)} "
                f"(candidate param at root {[(r[0], dec(r[4],12)) for r in G_roots]}) "
                f"hull_dist2={dec(d2_hull,25)} horizontal_y1={horiz} "
                f"candidate_u_inside_horizontal_trim={bool(horiz and cand_inside_trim_u)}")

    # point facts: exact-real candidate and stored (rounded) UV as separate rows
    say("\n== POINT FACTS ==")
    wp = {}
    for line in IN.read_text().splitlines():
        if line.startswith("[uv31] scale=0.01 witness point "):
            mm = re.search(r"phase=([^\s]+)", line)
            ph = mm.group(1)
            m = re.search(r"case=([^\s]+) lambda=", line)
            if not m: continue
            case = m.group(1)
            ub = re.search(r"uv_bits=\[([0-9a-f]+),([0-9a-f]+)\]", line)
            wp[(ph, case)] = (ub.group(1), ub.group(2))
    # task's nine sampled lambda; band uses its exact stored bits
    lam_specs = [
        ("lambda=0", Fraction(0), "lambda0-endpoint"),
        ("lambda=1e-11", Fraction(1, 10**11), "lambda1e-11-rounded"),
        ("lambda=1e-8", Fraction(1, 10**8), "lambda1e-8-near-band"),
        ("lambda=1e-6", Fraction(1, 10**6), "lambda1e-6"),
        ("lambda=band(bits)", bits_frac("3e7ad7f29aa60ec0"), "lambda-band-v1e-12"),
        ("lambda=0.25", Fraction(1, 4), "lambda0.25"),
        ("lambda=0.5", Fraction(1, 2), "lambda0.5"),
        ("lambda=0.75", Fraction(3, 4), "lambda0.75"),
        ("lambda=1", Fraction(1), "lambda1"),
    ]
    controls = {}
    for line in IN.read_text().splitlines():
        if line.startswith("[uv31] scale=0.01 witness control "):
            ph = re.search(r"phase=([^\s]+)", line).group(1)
            m = re.search(r"case=([^\s]+)", line)
            ub = re.search(r"uv_bits=\[([0-9a-f]+),([0-9a-f]+)\]", line)
            controls[(ph, m.group(1))] = (ub.group(1), ub.group(2))

    point_rows = []
    for ph in PHASES:
        order = LOOP[ph]
        trs = [trims[(ph, eu)] for eu in order]
        for label, lam, case in lam_specs:
            P_exact = (alo + lam * du, 1 + lam * dv)
            if lam == 0:
                w_exact, st_exact = 0, "OnBoundary(v0)"
            else:
                w_exact = winding(trs, P_exact)
                st_exact = "Inside" if w_exact > 0 else "Outside" if w_exact < 0 else "UnknownWrap"
            # stored rounded point from the archive
            if (ph, case) not in wp:
                say(f"  MISSING witness point row {ph} {case}")
                continue
            ub, vb = wp[(ph, case)]
            P_r = (bits_frac(ub), bits_frac(vb))
            w_r = winding(trs, P_r)
            onb_r = any(P_r == tr.ctrl[0] or P_r == tr.ctrl[-1] for tr in trs)
            st_r = ("OnBoundary(v0)" if lam == 0 else
                    "Inside" if w_r > 0 else
                    "Outside" if w_r < 0 else
                    "Outside(w=0, off-boundary)")
            # exact delta in ULPs of the rounded coordinate
            e_u = bits_exp(ub); e_v = bits_exp(vb)
            g_u = abs(P_r[0] - P_exact[0]) / (Fraction(2) ** (e_u - 52))
            g_v = abs(P_r[1] - P_exact[1]) / (Fraction(2) ** (e_v - 52))
            point_rows.append(dict(phase=ph, lambda_label=label, case=case,
                                   exact_u=dec(P_exact[0], 28), exact_v=dec(P_exact[1], 28),
                                   exact_winding=w_exact, exact_status=st_exact,
                                   rounded_u=dec(P_r[0], 28), rounded_v=dec(P_r[1], 28),
                                   rounded_winding=w_r, rounded_status=st_r,
                                   rounding_du_ulp=dec(g_u, 6), rounding_dv_ulp=dec(g_v, 6)))
            say(f"{ph} {label}: EXACT X=({dec(P_exact[0],26)},{dec(P_exact[1],26)}) "
                f"winding={w_exact} {st_exact} | ROUNDED uv=({dec(P_r[0],26)},{dec(P_r[1],26)}) "
                f"winding={w_r} {st_r} | rounding delta=({dec(g_u,4)} ULP u, {dec(g_v,4)} ULP v)")

    # nearest distances for the stored rounded points (upper) plus hull lower
    say("\n== STORED-POINT NEAREST TRIM (exact horizontal; sampled/certified lower for curved) ==")
    for pr in point_rows:
        ph = pr["phase"]
        trs = [trims[(ph, eu)] for eu in LOOP[ph]]
        P = (bits_frac(wp[(ph, pr["case"])][0]), bits_frac(wp[(ph, pr["case"])][1]))
        best = None
        for tr in trs:
            d2_up, sfoot, spfoot, d2_lo = point_trim_distance(P, tr)
            if best is None or d2_up < best[2]:
                best = (tr, d2_lo, d2_up)
        pr["nearest_trim"] = best[0].edge
        pr["nearest_lower_d"] = dec_sqrt(best[1])
        pr["nearest_upper_d"] = dec_sqrt(best[2])
        say(f"  {ph} {pr['lambda_label']}: nearest={best[0].edge} "
            f"distance in [{dec_sqrt(best[1])}, {dec_sqrt(best[2])}] "
            f"(hull lower d2={dec(best[1],18)})")

    # controls
    say("\n== ARCHIVED CONTROLS (native) vs exact winding ==")
    for ph in PHASES:
        trs = [trims[(ph, eu)] for eu in LOOP[ph]]
        for cname in ("inside-center", "inside-loop-centroid"):
            if (ph, cname) not in controls: continue
            ub, vb = controls[(ph, cname)]
            P = (bits_frac(ub), bits_frac(vb))
            w = winding(trs, P)
            say(f"{ph} {cname}: P=({dec(P[0],20)},{dec(P[1],20)}) exact winding={w} "
                f"=> {'Inside' if w > 0 else 'Outside' if w < 0 else 'Outside(w=0; control is not on the boundary)'}")

    # oriented side of the exact-real candidate relative to nearby trims
    say("\n== ORIENTED SIDE (exact-real candidate) ==")
    side_rows = []
    for ph in PHASES:
        near = ["E13"] + (["E0"] if ph == "post-face-classify-live" else ["E20"])
        for lam in (Fraction(1, 10**11), Fraction(1, 10**8), Fraction(1, 10**6), Fraction(1)):
            P = (alo + lam * du, 1 + lam * dv)
            for eu in LOOP[ph]:
                tr = trims[(ph, eu)]
                if tr.edge not in near: continue
                sg, how = point_trim_side(P, tr)
                side_rows.append(dict(phase=ph, lam=str(lam), trim=tr.edge,
                                      sign="+" if sg > 0 else "-" if sg < 0 else "0",
                                      side="left/interior" if sg > 0 else "right/exterior" if sg < 0 else "on"))
                say(f"{ph} lam={lam} {tr.edge}: cross(T,P-C) sign={'+' if sg>0 else '-' if sg<0 else '0'} "
                    f"=> {'LEFT of directed trim (interior for CCW)' if sg>0 else 'RIGHT (exterior)' if sg<0 else 'ON'} ({how})")

    # distances over lambda ranges
    say("\n== CANDIDATE SEGMENT -> TRIM LOWER BOUNDS ==")
    dist_rows = []
    for ph in PHASES:
        for lam0 in (Fraction(1,10**11), Fraction(1,10**8), Fraction(1,10**6)):
            A = (alo + lam0*du, 1 + lam0*dv)
            B = cand1
            for eu in LOOP[ph]:
                tr = trims[(ph, eu)]
                hull = convex_hull(tr.ctrl)
                d2 = seg_poly_dist2(A, B, hull)
                # exact horizontal trim distance if applicable
                exact_h = None
                u_lo = min(u for (u, v) in tr.ctrl)
                u_hi = max(u for (u, v) in tr.ctrl)
                if all(v == 1 for (u, v) in tr.ctrl) and u_lo <= alo and alo + du <= u_hi:
                    exact_h = lam0 * Dv  # min over lambda>=lam0 is lam0*D
                dist_rows.append(dict(phase=ph, lam0=str(lam0), trim=tr.edge,
                                      hull_d2=dec(d2,22),
                                      hull_d=dec_sqrt(d2),
                                      exact_horizontal=dec(exact_h,22) if exact_h is not None else None))
                say(f"{ph} lam0={lam0} {tr.edge}: hull_lower_d={dec_sqrt(d2)} "
                    f"(d2={dec(d2,22)})" + (f" exact_horizontal_min_d={dec(exact_h,22)}" if exact_h is not None else ""))

    # summary JSON
    summary = dict(areas={ph: str(areas[ph]) for ph in PHASES},
                   proofs={f"{ph}|{eu}": {k: (str(v) if not isinstance(v, list) else v)
                                          for k, v in proofs[(ph, eu)].items() if k != 'rootslist'}
                           for ph in PHASES for eu in LOOP[ph]},
                   points=point_rows,
                   side_rows=side_rows,
                   distances=dist_rows)
    (OUT / "exact_side.json").write_text(json.dumps(summary, indent=1) + "\n")
    (OUT / "exact_side.log").write_text("\n".join(log) + "\n")

if __name__ == "__main__":
    main()
