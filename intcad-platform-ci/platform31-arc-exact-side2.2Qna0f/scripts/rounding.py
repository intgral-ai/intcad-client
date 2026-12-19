#!/usr/bin/env python3
"""Exact binary64-rounding analysis of the affine ARC candidate against E13."""
import pathlib, json, sys
from fractions import Fraction as F
import importlib.util
spec = importlib.util.spec_from_file_location("p31", pathlib.Path(__file__).with_name("p31exact.py"))
p31 = importlib.util.module_from_spec(spec); spec.loader.exec_module(p31)
ROOT = pathlib.Path(__file__).resolve().parent.parent
IN = ROOT / "input" / "uv.raw"; OUT = ROOT / "out"
tr12, tr13, nets, eus = p31.build(IN)
E13 = tr12[("pre-trim", 55)]
u_ulp = F(2) ** -54          # u near alo in [0.25,0.5)
v_ulp = F(2) ** -53          # v below 1 in [0.5,1)
half_u = F(2) ** -55
half_v = F(2) ** -54
ALO, AHI, S0, D = p31.ALO, p31.AHI, p31.S0, p31.DVAL
DU, DV = p31.DU, p31.DV

log = []
def say(s=""): print(s); log.append(s)

lam_v = half_v / D
lam_u_half = half_u / DU
lam_u_full = u_ulp / DU
say("== exact thresholds ==")
say(f"lambda_v (rounded v first leaves 1, tie->1): {p31.dec(lam_v,28)}")
say(f"  v exact at threshold = 1 - 2^-54; predecessor gap below 1 = 2^-53; tie rounds to even 1")
say(f"lambda_u_half (u reaches 1/2 ULP): {p31.dec(lam_u_half,28)}  (alo mantissa odd => tie rounds UP, u leaves alo at this lambda)")
say(f"lambda_u_full (u reaches 1 ULP): {p31.dec(lam_u_full,28)}")
say(f"exterior lambda set (ideal rounding): ({p31.dec(lam_v,28)}, {p31.dec(lam_u_half,28)})")


# distances of the exterior rounded point P=(alo, 1-1ulp)
Pext = (ALO, F(1) - v_ulp)
d2_up, sfoot, sp, d2_lo = p31.point_trim_dist(Pext, E13)
d2_vertex = (Pext[0]-ALO)**2 + (Pext[1]-1)**2
say("\n== exterior rounded point ==")
say(f"P_ext = ({p31.dec(Pext[0],28)}, {p31.dec(Pext[1],28)})")
say(f"distUV(P_ext,E13) bracket [{p31.dec_sqrt(d2_lo)}, {p31.dec_sqrt(d2_up)}]")
say(f"distUV(P_ext, vertex v0) = {p31.dec_sqrt(d2_vertex)} (=2^-53={p31.dec(v_ulp,22)})")
# exact-real X at lambda_u_half^-
Phalf = p31.X(lam_u_half)
d2h_up, sfh, sph, d2h_lo = p31.point_trim_dist(Phalf, E13)
vh = (Phalf[0]-ALO)**2 + (Phalf[1]-1)**2
say(f"X(lambda_u_half) = ({p31.dec(Phalf[0],28)},{p31.dec(Phalf[1],28)})")
say(f"distUV(X,E13) bracket [{p31.dec_sqrt(d2h_lo)}, {p31.dec_sqrt(d2h_up)}] ; to vertex {p31.dec_sqrt(vh)}")

# exact u on E13 at a given v (first span; v in [1-D,1))
def e13_u_at_v(v):
    sp = E13.spans[0]
    V = p31.psub(sp.cv, [v])
    ra, rb, ivs = p31.isolate_roots(V, F(0), F(1))
    if not ivs: raise ValueError("no v root")
    lo, hi = ivs[0]
    return (p31.peval(sp.cu, (lo+hi)/2), lo, hi)

def rounded_point(lam):
    # exact real -> nearest binary64, via decimal? Use exact integer rounding
    # u in [0.25,0.5): grid ALO + k*2^-54
    x = ALO + lam*DU
    k = (x - ALO) / u_ulp
    # round to nearest integer, ties to even
    fl = k.numerator // k.denominator
    rem = k - fl
    alo_lsb = int(p31.ALO_B, 16) & 1
    if rem > F(1,2): ki = fl + 1
    elif rem < F(1,2): ki = fl
    else: ki = fl if (alo_lsb + fl) % 2 == 0 else fl + 1
    # v in [0.5,1): grid 1 - j*2^-53
    y = 1 + lam*DV
    j = (1 - y) / v_ulp
    fl = j.numerator // j.denominator
    rem = j - fl
    if rem > F(1,2): ji = fl + 1
    elif rem < F(1,2): ji = fl
    else: ji = fl if fl % 2 == 0 else fl + 1
    return (ALO + ki*u_ulp, 1 - ji*v_ulp), ki, ji

# explicit boundary checks
tiny = F(1, 2**100)
for name, lam in [("lambda_v", lam_v), ("lambda_v+", lam_v+tiny),
                  ("lambda_u_half-", lam_u_half-tiny), ("lambda_u_half", lam_u_half),
                  ("lambda_u_half+", lam_u_half+tiny)]:
    P, k, j = rounded_point(lam)
    say(f"  {name}: rounded=({p31.dec(P[0],22)},{p31.dec(P[1],22)}) k={k} j={j} "
        f"{'v0 boundary' if P==(ALO,F(1)) else 'off v0'}")

# certified local inside test for a rounded point near the top:
def local_inside(P):
    v = P[1]
    if not (1 - F(1,100000) < v < 1):
        return None  # outside the local strip; not used here
    ue, lo, hi = e13_u_at_v(v)
    return P[0] > ue, ue

# classify rounding cells j=1..J
say("\n== ideal-rounded cells (j = v ULP below 1, k = u ULP above alo) ==")
J = 12
rows = []
for j in range(1, J+1):
    lo_lam = max(F(0), ((F(j)-F(1,2))*v_ulp)/D)
    hi_lam = min(F(1), ((F(j)+F(1,2))*v_ulp)/D)
    if hi_lam <= lo_lam: continue
    # k range over this lambda interval
    k_lo = int(((ALO + lo_lam*DU - ALO)/u_ulp).numerator // ((ALO + lo_lam*DU - ALO)/u_ulp).denominator) - 1
    k_hi = int(((ALO + hi_lam*DU - ALO)/u_ulp).numerator // ((ALO + hi_lam*DU - ALO)/u_ulp).denominator) + 2
    for k in range(max(0,k_lo), k_hi+1):
        # lambda interval where u rounds to k
        ulo = ((F(k)-F(1,2))*u_ulp)/DU
        uhi = ((F(k)+F(1,2))*u_ulp)/DU
        a = max(lo_lam, ulo); b = min(hi_lam, uhi)
        if b <= a: continue
        P = (ALO + k*u_ulp, 1 - j*v_ulp)
        ok, ue = local_inside(P)
        marg = (P[0]-ue)/u_ulp if ok is not None else None
        rows.append(dict(j=j,k=k,lo=str(a),hi=str(b),u=str(P[0]),v=str(P[1]),
                         inside=ok, margin_ulp=str(marg) if marg is not None else None,
                         e13_u=str(ue) if ue is not None else None))
        say(f"j={j:2d} k={k:3d} lambda in [{p31.dec(a,14)},{p31.dec(b,14)}) : "
            f"P=({p31.dec(P[0],20)},{p31.dec(P[1],20)}) inside={ok} margin={p31.dec(marg,10) if marg is not None else '-'} ulp_u")
# identify exterior / min positive margin
ext = [r for r in rows if r['inside'] is False]
ins = [r for r in rows if r['inside'] is True]
minmar = min((F(r['margin_ulp']) for r in ins), default=None)
say(f"exterior cells (j<= {J}): {[(r['j'],r['k']) for r in ext]}")
say(f"min positive ideal-rounded margin for j<= {J}: {p31.dec(minmar,12)} ulp_u = {p31.dec(minmar*u_ulp,22)}")

# certified ratio bound for j > J
say("\n== certified bound for j > %d ==" % J)
sp = E13.spans[0]
cu1 = p31.pder(sp.cu); cv1 = p31.pder(sp.cv)
# Bernstein degree-2 coefficients of a quadratic [c0,c1,c2]
def bern2(c): return [c[0], c[0]+c[1]/2, c[0]+c[1]+c[2]]
bu = bern2(cu1); bv = bern2(cv1)
maxu = max(bu); minmv = min(-x for x in bv)
Cmax = maxu/minmv
say(f"first span derivative Bernstein: max u' <= {p31.dec(maxu,18)}, min (-v') >= {p31.dec(minmv,18)}, Cmax=u/(1-v) <= {p31.dec(Cmax,18)}")
r = DU * v_ulp / (D * u_ulp)
say(f"k/j slope r = 2*du/D = {p31.dec(r,18)}")
for j in range(J+1, 60):
    kmin = int((r*(F(j)-F(1,2)) - F(1,2)) + 1)  # k >= ceil(r(j-0.5)-0.5)
    need = 2*Cmax*F(j)  # k > 2j Cmax
    if F(kmin) <= need:
        say(f"j={j}: k_min={kmin} need>{p31.dec(need,10)} -> inequality not certified at this J")
        break
else:
    say(f"for all j in [%d,59], k_min > 2*j*Cmax; ratio r>Cmax covers the asymptotic tail" % (J+1))

# conservative rounding budgets
say("\n== conservative budgets vs exact-real margin ==")
A = F(466882940933803104804988, 10**30)  # 4.668829409338031048049880e-7
bud = [
 ("ideal rounding, half-ulp u + half-ulp v", half_u, half_v),
 ("one extra full ULP u, one extra full ULP v", u_ulp, v_ulp),
 ("half-ideal + one extra full ULP each", half_u+u_ulp, half_v+v_ulp),
]
from math import isqrt
for name, eu, ev in bud:
    n = eu*eu+ev*ev; num, den = n.numerator, n.denominator
    s = F(isqrt(num*den)+1, den)  # rational upper bound on sqrt(n)
    lamstar = s / A
    say(f"{name}: eps_u={p31.dec(eu,10)}, eps_v={p31.dec(ev,10)}, |eps|<=~{p31.dec(s,18)}, lambda* > {p31.dec(lamstar,18)}")
say(f"margin lower bound A*lambda, A=4.668829409338031e-7 ; at lambda_u_half margin={p31.dec(A*lam_u_half,16)} "
    f"= {p31.dec(A*lam_u_half/half_v,10)} * 2^-54")

(OUT / "rounding.json").write_text(json.dumps(dict(rows=rows, min_margin_ulp=str(minmar) if minmar is not None else None)) + "\n")
(OUT / "rounding.log").write_text("\n".join(log) + "\n")
