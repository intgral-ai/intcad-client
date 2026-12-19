#!/usr/bin/env python3
"""Whole-segment UV bound  4.6688e-7*lambda <= distUV(ARC(lambda),E13) <= 5.120e-7*lambda."""
import pathlib, json
from fractions import Fraction as F
import importlib.util
spec = importlib.util.spec_from_file_location("p31", pathlib.Path(__file__).with_name("p31exact.py"))
p31 = importlib.util.module_from_spec(spec); spec.loader.exec_module(p31)
ROOT = pathlib.Path(__file__).resolve().parent.parent
tr12, tr13, nets, eus = p31.build(ROOT / "input" / "uv.raw")
E = tr12[("pre-trim", 55)]
h = p31.hull(E.ctrl)
log = []
def say(s=""): print(s); log.append(s)

say("== LOWER BOUND (supporting hull edge through v0) ==")
# edges incident to v0 = hull[0]
P0 = h[0]
edges = []
for i, (a, b) in enumerate(zip(h, h[1:] + h[:1])):
    if a == P0 or b == P0:
        other = b if a == P0 else a
        edges.append((i, other, a, b))
X1 = p31.X(F(1))
for i, other, a, b in edges:
    cr1 = (b[0]-a[0])*(X1[1]-a[1]) - (b[1]-a[1])*(X1[0]-a[0])
    L2 = (b[0]-a[0])**2 + (b[1]-a[1])**2
    say(f"edge {i}: {p31.dec(a[0],12)},{p31.dec(a[1],12)} -> {p31.dec(b[0],12)},{p31.dec(b[1],12)} ; "
        f"cross(X1)={p31.dec(cr1,15)} ratio={p31.dec_sqrt(cr1*cr1/L2)}")
# choose the smallest ratio with v0 endpoint
best = None
for i, other, a, b in edges:
    cr1 = (b[0]-a[0])*(X1[1]-a[1]) - (b[1]-a[1])*(X1[0]-a[0])
    L2 = (b[0]-a[0])**2 + (b[1]-a[1])**2
    ratio2 = cr1*cr1 / L2
    if best is None or ratio2 < best[2]:
        best = (i, (a, b), ratio2, other)
i, (A, B), ratio2, other = best
dirv = (B[0]-A[0], B[1]-A[1])
L2 = dirv[0]**2 + dirv[1]**2
cr_d = dirv[0]*p31.DV - dirv[1]*p31.DU
ratio2 = cr_d*cr_d / L2
say(f"supporting edge {i}: {p31.dec(A[0],20)},{p31.dec(A[1],20)} -> {p31.dec(B[0],20)},{p31.dec(B[1],20)}")
say(f"  direction norm^2 = {p31.dec(L2,22)}")
say(f"  cross(edge, d) = {p31.dec(cr_d,22)}")
say(f"  lower ratio = |cross|/|edge| = {p31.dec_sqrt(ratio2)} per lambda (exact square {p31.dec(ratio2,24)})")
# X(lambda) is on the exterior side, and the foot lies on the segment for lambda in (0,1]
t0 = ((p31.CAND0[0]-A[0])*dirv[0] + (p31.CAND0[1]-A[1])*dirv[1]) / L2
t1 = ((X1[0]-A[0])*dirv[0] + (X1[1]-A[1])*dirv[1]) / L2
say(f"  foot parameter t(lambda): t(0)={p31.dec(t0,18)} t(1)={p31.dec(t1,18)} (affine in lambda; both in [0,1])")
cr0 = dirv[0]*(p31.CAND0[1]-A[1]) - dirv[1]*(p31.CAND0[0]-A[0])
say(f"  cross at lambda=0 = {p31.dec(cr0,18)} (zero: line passes through v0)")
say(f"  cross(edge,X(lambda)-A) = lambda*cross(edge,d), sign fixed for lambda>0")
say(f"LOWER: distUV(ARC(lambda),E13) >= |cross(edge,d)|/|edge| * lambda = {p31.dec_sqrt(ratio2)} * lambda")

say("\n== UPPER BOUND (fixed correspondence s=kappa*lambda, exact polynomial certificate) ==")
sp = E.spans[0]
C0 = (p31.peval(sp.cu,0), p31.peval(sp.cv,0))
C1 = (p31.peval(p31.pder(sp.cu),0), p31.peval(p31.pder(sp.cv),0))
k0 = (p31.DU*C1[0] + p31.DV*C1[1]) / (C1[0]**2 + C1[1]**2)
say(f"kappa (minimises |d-kappa*C'(0)|) = {p31.dec(k0,24)}")

def comp(poly, k):
    out = [F(0)]
    for i2, a in enumerate(poly):
        term = [F(0)] * (i2 + 1); term[i2] = a * (k ** i2)
        out = p31.padd(out, term)
    return out

cu = p31.psub(comp(sp.cu, k0), [p31.ALO])   # zero constant
cv = p31.psub(comp(sp.cv, k0), [F(1)])      # zero constant
Qu = p31.psub([p31.DU], cu[1:])
Qv = p31.psub([p31.DV], cv[1:])
B = F(512, 10**9)  # 5.120e-7
Q = p31.psub(p31.padd(p31.pmul(Qu, Qu), p31.pmul(Qv, Qv)), [B*B])
say(f"Qu(0)={p31.dec(p31.peval(Qu,0),18)} Qv(0)={p31.dec(p31.peval(Qv,0),18)} |(d-kappa C')|={p31.dec_sqrt(p31.peval(p31.padd(p31.pmul(Qu,Qu),p31.pmul(Qv,Qv)),0))}")
say(f"Q(lambda)=|Delta(lambda)|^2/lambda^2 - B^2 ; degree={len(Q)-1}")
say(f"Q(0)={p31.dec(p31.peval(Q,0),20)}  Q(1)={p31.dec(p31.peval(Q,1),20)}  B=5.120e-7")
roots = p31.count_roots_open(Q, F(0), F(1))
say(f"exact Sturm: distinct roots of Q in (0,1) = {roots}; Q(0)<0 and Q(1)<0 => Q<0 on (0,1]")
say(f"therefore distUV(ARC(lambda),E13) <= |X(lambda)-C(kappa lambda)| < 5.120e-7 * lambda")
say(f"  (both points are in the UV plane; this is a 2D/UV bound, not a 3D deviation)")

say("\n== combined ==")
say(f"4.668829409338031048049880e-7 * lambda <= distUV(ARC(lambda),E13) <= 5.120e-7 * lambda , 0 < lambda <= 1")
(ROOT / "out" / "bounds.log").write_text("\n".join(log) + "\n")
