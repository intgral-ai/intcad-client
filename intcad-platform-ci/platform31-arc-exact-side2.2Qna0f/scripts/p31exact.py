#!/usr/bin/env python3
"""Exact-rational engine for the Platform #31 ARC side re-analysis (v2).

All stored binary64 values are read as exact rationals.  No float arithmetic
enters a decision.  Curves are clamped B-splines; a control point whose w bits
are 0xffefffffffffffff is SolidCore's NOW marker (non-rational), not a weight.
"""
import re, struct, json
from fractions import Fraction
from decimal import Decimal, getcontext

getcontext().prec = 60
D = Fraction
NOW = "ffefffffffffffff"       # SolidCore NOW = -f64::MAX (non-rational marker)
NOZ = "7fefffffffffffff"       # SolidCore NOZ =  f64::MAX (2D z marker)

# ------------------------------------------------------------------ bits
def bf(h):
    return Fraction(struct.unpack('>d', bytes.fromhex(h))[0])

def bfl(h):
    return struct.unpack('>d', bytes.fromhex(h))[0]

def bexp(h):
    b = int(h, 16); e = (b >> 52) & 0x7FF
    if e == 0:
        m = b & ((1 << 52) - 1)
        if m == 0: return None
        return -1022 - (52 - m.bit_length() + 1)
    return e - 1023

def ulp_h(h):
    e = bexp(h)
    return Fraction(2) ** (e - 52)

def dec(x, n=28):
    if isinstance(x, Fraction):
        s = Decimal(x.numerator) / Decimal(x.denominator)
    else:
        s = Decimal(x)
    return format(s, f".{n}g")

def dec_sqrt(x):
    s = Decimal(x.numerator) / Decimal(x.denominator) if isinstance(x, Fraction) else Decimal(x)
    return format(s.sqrt(), ".25g")

def ulp_gap_h(h1, h2):
    x1, x2 = bf(h1), bf(h2)
    if x1 == x2:
        return Fraction(0), "0 ULP"
    e = max(bexp(h1), bexp(h2))
    u = Fraction(2) ** (e - 52)
    g = abs(x1 - x2) / u
    if g.denominator == 1:
        return g, f"{g.numerator} ULP"
    return g, f"{dec(g,12)} ULP"

# ------------------------------------------------------------------ polynomials
def ptrim(a):
    while len(a) > 1 and a[-1] == 0: a.pop()
    return a

def padd(a, b):
    n = max(len(a), len(b)); r = [Fraction(0)] * n
    for i in range(n): r[i] = (a[i] if i < len(a) else 0) + (b[i] if i < len(b) else 0)
    return ptrim(r)

def psub(a, b):
    n = max(len(a), len(b)); r = [Fraction(0)] * n
    for i in range(n): r[i] = (a[i] if i < len(a) else 0) - (b[i] if i < len(b) else 0)
    return ptrim(r)

def pmul(a, b):
    r = [Fraction(0)] * (len(a) + len(b) - 1)
    for i, x in enumerate(a):
        for j, y in enumerate(b): r[i + j] += x * y
    return ptrim(r)

def pscale(a, s): return ptrim([x * s for x in a])

def pder(a): return [a[i] * i for i in range(1, len(a))] if len(a) > 1 else [Fraction(0)]

def peval(a, x):
    r = Fraction(0)
    for c in reversed(a): r = r * x + c
    return r

def pdivmod(a, b):
    a = list(a); b = ptrim(list(b))
    q = [Fraction(0)] * max(1, len(a) - len(b) + 1)
    while len(a) >= len(b) and a:
        if a[-1] == 0: a.pop(); continue
        c = a[-1] / b[-1]; d = len(a) - len(b); q[d] += c
        for i, bi in enumerate(b): a[d + i] -= c * bi
        while a and a[-1] == 0: a.pop()
    return ptrim(q), ptrim(a if a else [Fraction(0)])

def pgcd(a, b):
    a, b = ptrim(list(a)), ptrim(list(b))
    while not (len(b) == 1 and b[0] == 0):
        _, r = pdivmod(a, b); a, b = b, r
    if len(a) == 1 and a[0] == 0: return [Fraction(0)]
    return pscale(a, Fraction(1) / a[-1])

def psquarefree(p):
    p = ptrim(list(p))
    if len(p) <= 1: return p
    g = pgcd(p, pder(p))
    q, _ = pdivmod(p, g)
    return ptrim(q)

def pfactor_linear(p, r):
    q, rem = pdivmod(p, [Fraction(-r), Fraction(1)])
    assert rem == [Fraction(0)]
    return q

def sturm_seq(p):
    p = psquarefree(p); seq = [p, pder(p)]
    while True:
        a, b = seq[-2], seq[-1]
        if len(b) == 1 and b[0] == 0: break
        _, r = pdivmod(a, b)
        if len(r) == 1 and r[0] == 0: break
        seq.append(pscale(r, Fraction(-1)))
    return seq

def sgn(x): return 0 if x == 0 else (1 if x > 0 else -1)

def sv(seq, x):
    vals = [sgn(peval(q, x)) for q in seq]
    vals = [v for v in vals if v]
    return sum(1 for a, b in zip(vals, vals[1:]) if a != b)

def count_roots_open(p, a, b):
    return count_seq(sturm_seq(p), a, b)

def count_seq(seq, a, b):
    return max(0, sv(seq, a) - sv(seq, b))

def isolate_roots(p, a, b, maxwidth=Fraction(1, 1 << 60)):
    p = ptrim(list(p)); ra = []; rb = []
    while peval(p, a) == 0:
        ra.append(Fraction(a)); p = pfactor_linear(p, a)
    while peval(p, b) == 0:
        rb.append(Fraction(b)); p = pfactor_linear(p, b)
    ints = []
    if len(p) <= 1: return ra, rb, ints
    seq = sturm_seq(p)
    if count_seq(seq, a, b) == 0: return ra, rb, ints
    stack = [(Fraction(a), Fraction(b), seq)]
    while stack:
        lo, hi, sq = stack.pop()
        cnt = count_seq(sq, lo, hi)
        if cnt == 0: continue
        mid = (lo + hi) / 2
        # evaluate p via seq[0]
        if peval(sq[0], mid) == 0:
            ints.append((mid, mid)); q = pfactor_linear(sq[0], mid); qs = sturm_seq(q)
            stack.append((lo, mid, qs)); stack.append((mid, hi, qs)); continue
        if cnt == 1 and hi - lo <= maxwidth:
            ints.append((lo, hi)); continue
        stack.append((lo, mid, sq)); stack.append((mid, hi, sq))
    ints.sort(); return ra, rb, ints

# ------------------------------------------------------------------ spline
class Span:
    __slots__ = ("a", "b", "cu", "cv")
    def __init__(self, a, b, cu, cv): self.a, self.b, self.cu, self.cv = a, b, cu, cv

def rev_poly(p):
    out = [Fraction(0)]
    for i, c in enumerate(p):
        q = [Fraction(1)]
        for _ in range(i): q = pmul(q, [Fraction(1), Fraction(-1)])
        out = padd(out, pscale(q, c))
    return ptrim(out)

def interp_span(deboor, a, b):
    nodes = [Fraction(0), Fraction(1, 3), Fraction(2, 3), Fraction(1)]
    ys = [deboor(a + (b - a) * s) for s in nodes]
    cu = [Fraction(0)] * 4; cv = [Fraction(0)] * 4
    for j, sj in enumerate(nodes):
        base = [Fraction(1)]; den = Fraction(1)
        for k, sk in enumerate(nodes):
            if k == j: continue
            base = pmul(base, [Fraction(-sk), Fraction(1)])
            den *= (sj - sk)
        f = Fraction(1) / den
        for i, c in enumerate(base):
            cu[i] += ys[j][0] * c * f; cv[i] += ys[j][1] * c * f
    return ptrim(cu), ptrim(cv)

class Trim:
    def __init__(self, phase, edge, eu, owner, role, orient, net, edge_interval):
        self.phase = phase; self.edge = edge; self.eu = eu; self.owner = owner
        self.role = role; self.orient = orient
        self.degree = net["degree"]
        self.knots = [bf(h) for h in net["knots_bits"]]
        self.net_bits = net["net_bits"]
        self.ctrl = [(bf(p[0]), bf(p[1])) for p in net["net_bits"]]
        self.wbits = [p[3] for p in net["net_bits"]]
        self.zbits = [p[2] for p in net["net_bits"]]
        self.hash = net["hash"]
        self.n = len(self.ctrl); self.p = self.degree
        assert len(self.knots) == self.n + self.p + 1
        self.is_rational = self.wbits[0] != NOW
        self.nonrational = not self.is_rational
        self.spans = self._spans()
        self.curve_domain = (self.knots[self.p], self.knots[self.n])
        self.curve_upper_bits = net["knots_bits"][self.n]
        self.curve_lower_bits = net["knots_bits"][self.p]
        if edge_interval is None:
            self.edge_domain = self.curve_domain
            self.edge_bits = [self.curve_lower_bits, self.curve_upper_bits]
        else:
            self.edge_domain = (bf(f"{edge_interval[0]:016x}"), bf(f"{edge_interval[1]:016x}"))
            self.edge_bits = [f"{edge_interval[0]:016x}", f"{edge_interval[1]:016x}"]
        self.overhang = (self.edge_domain[1] > self.curve_domain[1])

    def _deboor(self, t):
        p, T, P, n = self.p, self.knots, self.ctrl, self.n
        if t == T[p]: return P[0]
        if t == T[n]: return P[-1]
        k = None
        for kk in range(p, n):
            if T[kk] <= t < T[kk + 1]: k = kk; break
        if k is None: raise ValueError("outside")
        d = [P[k - p + j] for j in range(p + 1)]
        for r in range(1, p + 1):
            for j in range(p, r - 1, -1):
                den = T[k + 1 + j - r] - T[k - p + j]
                alpha = Fraction(0) if den == 0 else (t - T[k - p + j]) / den
                d[j] = ((1 - alpha) * d[j - 1][0] + alpha * d[j][0],
                        (1 - alpha) * d[j - 1][1] + alpha * d[j][1])
        return d[p]

    def _spans(self):
        p, T, n = self.p, self.knots, self.n
        uniq = sorted(set(T[p:n + 1]))
        return [Span(a, b, *interp_span(self._deboor, a, b)) for a, b in zip(uniq, uniq[1:])]

    def endpoints(self): return self.ctrl[0], self.ctrl[-1]

    def eval_nat(self, t):
        if self.overhang and t > self.curve_domain[1]:
            # polynomial extension of the last span
            sp = self.spans[-1]; s = (t - sp.a) / (sp.b - sp.a)
            return peval(sp.cu, s), peval(sp.cv, s)
        for sp in self.spans:
            if sp.a <= t <= sp.b:
                s = (t - sp.a) / (sp.b - sp.a)
                return peval(sp.cu, s), peval(sp.cv, s)
        if t == self.curve_domain[1]:
            return self.ctrl[-1]
        raise ValueError("outside curve domain")

    def eval_clamped(self, t):
        if t > self.curve_domain[1] and self.overhang:
            return self.ctrl[-1]
        return self.eval_nat(t)

    def oriented_spans(self):
        res = []
        for sp in self.spans:
            if self.orient == "Same":
                res.append(Span(sp.a, sp.b, sp.cu, sp.cv))
            else:
                res.append(Span(sp.b, sp.a, rev_poly(sp.cu), rev_poly(sp.cv)))
        return res

class PseudoTrim:
    """Artificial connector; one linear horizontal/vertical span s in [0,1]."""
    def __init__(self, label, u0, v0, u1, v1):
        self.edge = label; self.eu = None; self.orient = "Same"; self.phase = "connector"
        self.ctrl = [(u0, v0), (u1, v1)]
        self.degree = 1; self.net_bits = [["0","0"],["0","0"]]
        self.spans = [Span(Fraction(0), Fraction(1), [u0, u1 - u0], [v0, v1 - v0])]
        self.curve_domain = (Fraction(0), Fraction(1)); self.edge_domain = self.curve_domain
        self.is_rational = True; self.nonrational = False; self.overhang = False
        self.hash = None
    def oriented_spans(self): return self.spans

# ------------------------------------------------------------------ parsing
def parse_net_line(line):
    body = line.split(" ", 2)[2]
    rec = {}
    rec["phase"] = re.search(r" phase=([^\s]+)", body).group(1)
    rec["role"] = re.search(r" role=([^\s]+)", body).group(1)
    rec["owner"] = int(re.search(r"owner=Some\(EdgeuseId\(([0-9]+)\)\)", body).group(1))
    rec["degree"] = int(re.search(r" degree=([0-9]+)", body).group(1))
    rec["knots_bits"] = [x.strip() for x in re.search(r" knots=\[([^\]]*)\]", body).group(1).split(",")]
    netm = re.search(r" net=\[((?:[^\[\]]|\[[^\]]*\])*)\]", body)
    rec["net_bits"] = [[x.strip() for x in r.split(",")] for r in re.findall(r"\[([^\]]*)\]", netm.group(1))]
    hm = re.search(r" hash=Some\(([0-9]+)\)", body)
    rec["hash"] = int(hm.group(1)) if hm else None
    return rec

def parse_eu(line):
    ph = re.search(r"phase=([^\s]+)", line).group(1)
    def g(pat):
        m = re.search(pat, line)
        return m
    return dict(
        phase=ph,
        fu=int(g(r"faceuse=FaceuseId\(([0-9]+)\)").group(1)),
        fu_orient=g(r"fu_orientation=Some\(([^\s]+)\)").group(1),
        lu=int(g(r"loopuse=LoopuseId\(([0-9]+)\)").group(1)),
        lu_orient=g(r"loopuse_orientation=Some\(([^\s]+)\)").group(1),
        eu=int(g(r" eu=EdgeuseId\(([0-9]+)\)").group(1)),
        edge=int(g(r"edge=Some\(EdgeId\(([0-9]+)\)\)").group(1)),
        eo=g(r" eu_orientation=Some\(([^\s]+)\)").group(1),
        owner=int(g(r"via_owner=Some\(EdgeuseId\(([0-9]+)\)\)").group(1)),
        own=("own_slot=true" in line), mate=("mate_slot=true" in line),
        edge_interval=[int(x) for x in g(r"edge_interval_bits=Some\(\[([^\]]*)\]\)").group(1).split(",")],
    )

def load_all(inpath):
    lines = inpath.read_text().splitlines()
    nets = {}
    eus = {}
    for ln in lines:
        if ln.startswith("[uv31] scale=0.01 slot-net "):
            r = parse_net_line(ln); nets[(r["phase"], r["owner"], r["role"])] = r
        elif ln.startswith("[uv31] scale=0.01 edgeuse "):
            r = parse_eu(ln); eus[(r["phase"], r["eu"])] = r
    return nets, eus

PHASES = ["post-face-classify-live", "pre-trim"]
EDGE_BY_ID = {
    "post-face-classify-live": {0: "E0", 10: "E10", 13: "E13", 14: "E14", 17: "E17"},
    "pre-trim": {13: "E13", 17: "E17", 20: "E20", 21: "E21"},
}
LOOP12 = {"post-face-classify-live": [2, 43, 55, 59, 71], "pre-trim": [55, 71, 84, 82]}
# corrected order (E13,E17,E10,E14,E0) and (E13,E17,E21,E20)
LOOP12_ORDER = {"post-face-classify-live": [55, 71, 43, 59, 2],
                "pre-trim": [55, 71, 84, 82]}
LOOP13_ORDER = {  # reverse traversal, derived and checked against FU13 EUs
    "post-face-classify-live": [3, 58, 42, 70, 54],   # E0,E14,E10,E17,E13
    "pre-trim": [83, 85, 70, 54]}                     # E20,E21,E17,E13

def build(inpath):
    nets, eus = load_all(inpath)
    tr12, tr13 = {}, {}
    for ph in PHASES:
        # LU13 orientations come from FU13 edgeuse rows
        for order, out in ((LOOP12_ORDER[ph], tr12), (LOOP13_ORDER[ph], tr13)):
            for eu in order:
                # find the right FU: 12 for tr12, 13 for tr13
                fu = 12 if out is tr12 else 13
                cand = [r for r in eus.values() if r["phase"] == ph and r["eu"] == eu and r["fu"] == fu]
                assert len(cand) == 1, (ph, fu, eu, cand)
                r = cand[0]
                key = (ph, r["owner"], "own" if r["own"] else "mate")
                assert key in nets, key
                label = EDGE_BY_ID[ph][r["edge"]]
                out[(ph, eu)] = Trim(ph, label, eu, r["owner"],
                                    "own" if r["own"] else "mate", r["eo"],
                                    nets[key], r["edge_interval"])
    return tr12, tr13, nets, eus

# ------------------------------------------------------------------ area / winding
def area_natural(tr):
    total = Fraction(0)
    for sp in tr.spans:
        du, dv = pder(sp.cu), pder(sp.cv)
        integ = psub(pmul(sp.cu, dv), pmul(sp.cv, du))
        anti = [Fraction(0)]
        for i, c in enumerate(integ): anti.append(c / (i + 1))
        total += peval(anti, 1) - peval(anti, 0)
    return total / 2

def area_oriented(tr):
    a = area_natural(tr)
    return a if tr.orient == "Same" else -a

def local_sign_right(p, x):
    """(sign just right of x, multiplicity order) from first nonzero derivative."""
    q = ptrim(list(p)); k = 0
    while True:
        c = peval(q, x)
        if c != 0: return (1 if c > 0 else -1), k
        q = pder(q); k += 1
        if len(q) == 1 and q[0] == 0: return 0, k

def crossing_count(tr, pu, pv, want_detail=False):
    """Certified signed winding crossings on a +u ray without locating every
    root: per span the net crossing is fixed by endpoint signs; exact root
    brackets are used only when the span also contains u=pu."""
    total = 0; detail = []; on_curve = False
    for sp in tr.oriented_spans():
        V = psub(sp.cv, [pv]); U = psub(sp.cu, [pu])
        seqU = sturm_seq(U)
        u_root = count_seq(seqU, Fraction(0), Fraction(1))
        # endpoint state at s=0: sign just right and multiplicity
        v0 = peval(V, 0)
        sright, k0 = local_sign_right(V, 0)
        # endpoint state at s=1: sign just left
        v1 = peval(V, 1)
        q = ptrim(list(V)); k1 = 0
        while True:
            c = peval(q, 1)
            if c != 0:
                sleft = (1 if c > 0 else -1) * (-1 if k1 % 2 else 1)
                break
            q = pder(q); k1 += 1
            if len(q) == 1 and q[0] == 0:
                sleft = 0; break
        net = (sleft - sright) // 2
        # s=0 endpoint crossing (include only if u > pu)
        if v0 == 0:
            if k0 % 2 == 1:  # genuine crossing
                if peval(sp.cu, 0) > pu:
                    total += sright
                    detail.append((tr.edge, Fraction(0), Fraction(0), "endpoint-cross", sright))
                else:
                    detail.append((tr.edge, Fraction(0), Fraction(0), "endpoint-left", 0))
            else:
                detail.append((tr.edge, Fraction(0), Fraction(0), "endpoint-tangent", 0))
        if net == 0:
            continue
        if u_root == 0:
            # U-pu is constant-signed on (0,1)
            umid = peval(sp.cu, Fraction(1,2))
            if umid > pu:
                total += net
                detail.append((tr.edge, "span", "net", "net-cross", net))
            else:
                detail.append((tr.edge, "span", "net", "net-left", 0))
            continue
        # Rare/oriented case: the span has a u=pu point.  Isolate V roots and
        # test the exact sign of U-pu on each bracket.
        ra, rb, ivs = isolate_roots(V, Fraction(0), Fraction(1))
        for lo, hi in ivs:
            if count_seq(seqU, lo, hi) != 0:
                on_curve = True
                detail.append((tr.edge, lo, hi, "ON-CURVE", 0)); continue
            umid = peval(sp.cu, (lo + hi) / 2)
            if umid <= pu:
                detail.append((tr.edge, lo, hi, "left-of-ray", 0)); continue
            slo = sgn(peval(V, lo)); shi = sgn(peval(V, hi))
            if slo == 0 or shi == 0 or slo == shi:
                d = 0
            else:
                d = shi
            total += d
            detail.append((tr.edge, lo, hi, "cross", d))
    return (total, detail, on_curve) if want_detail else total

def crossing_count_v(tr, pu, pv):
    """Same certified crossing count for a +v ray (independent cross-check)."""
    total = 0
    for sp in tr.oriented_spans():
        V = psub(sp.cu, [pu]); W = psub(sp.cv, [pv])
        seqW = sturm_seq(W)
        w_root = count_seq(seqW, Fraction(0), Fraction(1))
        v0 = peval(V, 0)
        sright, k0 = local_sign_right(V, 0)
        q = ptrim(list(V)); k1 = 0
        while True:
            c = peval(q, 1)
            if c != 0:
                sleft = (1 if c > 0 else -1) * (-1 if k1 % 2 else 1); break
            q = pder(q); k1 += 1
            if len(q) == 1 and q[0] == 0: sleft = 0; break
        net = (sleft - sright) // 2
        if v0 == 0 and k0 % 2 == 1 and peval(sp.cv, 0) > pv:
            total -= sright
        if net == 0: continue
        if w_root == 0:
            wmid = peval(sp.cv, Fraction(1,2))
            if wmid > pv: total -= net
            continue
        ra, rb, ivs = isolate_roots(V, Fraction(0), Fraction(1))
        for lo, hi in ivs:
            if count_seq(seqW, lo, hi) != 0: continue
            wmid = peval(sp.cv, (lo+hi)/2)
            if wmid <= pv: continue
            slo, shi = sgn(peval(V,lo)), sgn(peval(V,hi))
            total -= 0 if (slo == 0 or shi == 0 or slo == shi) else shi
    return total

def winding_v(trims, P):
    return sum(crossing_count_v(tr, P[0], P[1]) for tr in trims)

def winding(trims, P, want_detail=False):
    if want_detail:
        tot = 0; rows = []; on = False
        for tr in trims:
            w, det, oc = crossing_count(tr, P[0], P[1], True)
            tot += w; rows.extend(det); on = on or oc
        return tot, rows, on
    return sum(crossing_count(tr, P[0], P[1]) for tr in trims)

# ------------------------------------------------------------------ hull/distance
def cross(o, a, b): return (a[0]-o[0])*(b[1]-o[1]) - (a[1]-o[1])*(b[0]-o[0])

def hull(points):
    pts = sorted(set(points))
    if len(pts) < 2: return pts
    lo = []
    for p in pts:
        while len(lo) >= 2 and cross(lo[-2], lo[-1], p) <= 0: lo.pop()
        lo.append(p)
    up = []
    for p in reversed(pts):
        while len(up) >= 2 and cross(up[-2], up[-1], p) <= 0: up.pop()
        up.append(p)
    return lo[:-1] + up[:-1]

def point_seg2(P, A, B):
    ab = (B[0]-A[0], B[1]-A[1]); ap = (P[0]-A[0], P[1]-A[1])
    den = ab[0]*ab[0] + ab[1]*ab[1]
    if den == 0: return ap[0]*ap[0] + ap[1]*ap[1]
    t = (ap[0]*ab[0] + ap[1]*ab[1]) / den
    if t <= 0: return ap[0]*ap[0] + ap[1]*ap[1]
    if t >= 1: return (P[0]-B[0])**2 + (P[1]-B[1])**2
    q = (A[0]+t*ab[0], A[1]+t*ab[1])
    return (P[0]-q[0])**2 + (P[1]-q[1])**2

def point_hull2(P, poly):
    if len(poly) == 1: return (P[0]-poly[0][0])**2 + (P[1]-poly[0][1])**2
    best = None
    for a, b in zip(poly, poly[1:] + poly[:1]):
        d = point_seg2(P, a, b)
        best = d if best is None or d < best else best
    return best

def seg_seg_cross(A, B, C, D):
    d1, d2 = cross(C, D, A), cross(C, D, B)
    d3, d4 = cross(A, B, C), cross(A, B, D)
    if ((d1 > 0 > d2) or (d1 < 0 < d2)) and ((d3 > 0 > d4) or (d3 < 0 < d4)):
        return True
    def on(P, Q, R):
        return min(P[0],Q[0]) <= R[0] <= max(P[0],Q[0]) and min(P[1],Q[1]) <= R[1] <= max(P[1],Q[1]) and cross(P,Q,R) == 0
    return on(C,D,A) or on(C,D,B) or on(A,B,C) or on(A,B,D)

def seg_hull2(S0, S1, poly):
    n = len(poly)
    for i in range(n):
        if seg_seg_cross(S0, S1, poly[i], poly[(i+1) % n]): return Fraction(0)
    best = None
    for V in poly:
        d = point_seg2(V, S0, S1); best = d if best is None or d < best else best
    for a, b in zip(poly, poly[1:] + poly[:1]):
        d = min(point_seg2(a,S0,S1), point_seg2(b,S0,S1), point_seg2(S0,a,b), point_seg2(S1,a,b))
        best = d if best is None or d < best else best
    return best

def span_near(P, sp):
    Du, Dv = psub(sp.cu,[P[0]]), psub(sp.cv,[P[1]])
    D2 = padd(pmul(Du,Du), pmul(Dv,Dv))
    dD = pder(D2)
    cands = [(Fraction(0), peval(D2,0)), (Fraction(1), peval(D2,1))]
    ra, rb, ivs = isolate_roots(dD, Fraction(0), Fraction(1))
    for lo, hi in ivs:
        s = (lo+hi)/2; cands.append((s, peval(D2,s)))
    return cands

def point_trim_dist(P, tr):
    h = hull(tr.ctrl); lo2 = point_hull2(P, h)
    if all(v == tr.ctrl[0][1] for u, v in tr.ctrl):
        us = [u for u, v in tr.ctrl]; u0, u1 = min(us), max(us)
        if u0 <= P[0] <= u1:
            return (P[1] - tr.ctrl[0][1])**2, Fraction(0), None, lo2
    best = None
    for sp in tr.spans:
        for s, d2 in span_near(P, sp):
            if best is None or d2 < best[1]: best = (sp, d2, s)
    return best[1], best[2], best[0], lo2

def point_trim_side(P, tr):
    if all(v == tr.ctrl[0][1] for u, v in tr.ctrl):
        us = [u for u,v in tr.ctrl]; u0,u1 = min(us),max(us)
        if u0 <= P[0] <= u1:
            tx = 1 if tr.orient == "Same" else -1
            return tx*(P[1]-tr.ctrl[0][1]), "horizontal"
    best = None
    for sp in tr.oriented_spans():
        for s, d2 in span_near(P, sp):
            if best is None or d2 < best[1]: best = (sp, d2, s)
    sp, d2, s = best
    C = (peval(sp.cu,s), peval(sp.cv,s)); T = (peval(pder(sp.cu),s), peval(pder(sp.cv),s))
    W = (P[0]-C[0], P[1]-C[1])
    return T[0]*W[1] - T[1]*W[0], f"s={dec(s,12)}"

# ------------------------------------------------------------------ candidate
ALO_B = "3fd316205085c40b"; AHI_B = "3fe674efd7bd1dfa"
S0_B = "3ed24e3384b4cbb1"; DB = "3ee4f8b588e368f1"
ALO, AHI, S0, DVAL = bf(ALO_B), bf(AHI_B), bf(S0_B), bf(DB)
DU = S0 * (AHI - ALO); DV = -DVAL
CAND0 = (ALO, Fraction(1)); CAND1 = (ALO + DU, Fraction(1) + DV)

def X(lam): return (ALO + lam * DU, Fraction(1) + lam * DV)

def loop_with_connectors(phase, base):
    """LU12 list plus explicit closure connectors for pre-merge."""
    trs = [base[(phase, eu)] for eu in LOOP12_ORDER[phase]]
    if phase == "post-face-classify-live":
        e10, e14 = base[(phase, 43)], base[(phase, 59)]
        u10 = e10.ctrl[-1][0]; u14 = e14.ctrl[0][0]
        trs.append(PseudoTrim("C_bot", u10, Fraction(0), u14, Fraction(0)))
        u14t = e14.ctrl[-1][0]; u0 = base[(phase, 2)].ctrl[-1][0]
        trs.append(PseudoTrim("C_top", u14t, Fraction(1), u0, Fraction(1)))
    return trs

def loop13_with_connectors(phase, base):
    """LU13 list (reverse traversal) plus its own closure connectors."""
    trs = [base[(phase, eu)] for eu in LOOP13_ORDER[phase]]
    if phase == "post-face-classify-live":
        e0, e14, e10 = base[(phase, 3)], base[(phase, 58)], base[(phase, 42)]
        # E0 end (natural max, v=1) -> E14 oriented start (natural max, v=1)
        trs.append(PseudoTrim("C_top13", e0.ctrl[-1][0], Fraction(1), e14.ctrl[-1][0], Fraction(1)))
        # E14 oriented end (natural min, v=0) -> E10 oriented start (natural max, v=0)
        trs.append(PseudoTrim("C_bot13", e14.ctrl[0][0], Fraction(0), e10.ctrl[-1][0], Fraction(0)))
    return trs
