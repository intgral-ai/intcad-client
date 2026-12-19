#!/usr/bin/env python3
import json, pathlib, re, sys
from fractions import Fraction as F
import importlib.util
spec = importlib.util.spec_from_file_location("p31", pathlib.Path(__file__).with_name("p31exact.py"))
p31 = importlib.util.module_from_spec(spec); spec.loader.exec_module(p31)

ROOT = pathlib.Path(__file__).resolve().parent.parent
IN = ROOT / "input" / "uv.raw"
OUT = ROOT / "out"; OUT.mkdir(exist_ok=True)

tr12, tr13, nets, eus = p31.build(IN)
log = []
def say(s=""):
    print(s); log.append(s)

def range_ulp(tr):
    a = int(f"{tr.edge_domain[1].numerator//tr.edge_domain[1].denominator:064b}", 2) if False else None
    # exact value difference in ULP of the pcurve upper (use bit forms)
    return tr

say("== TRIMS (LU12, FU12) ==")
for ph in p31.PHASES:
    for eu in p31.LOOP12_ORDER[ph]:
        t = tr12[(ph, eu)]
        say(f"{ph} {t.edge} EU{t.eu} role={t.role}/EU{t.owner} degree={t.degree} ctrl={len(t.ctrl)} "
            f"rational={t.is_rational} NOW={t.nonrational} "
            f"curve=[{p31.dec(t.curve_domain[0],17)},{p31.dec(t.curve_domain[1],17)}] "
            f"edge=[{p31.dec(t.edge_domain[0],17)},{p31.dec(t.edge_domain[1],17)}] "
            f"overhang={t.overhang}")
        say(f"   weights/4th bits: {sorted(set(t.wbits))} z bits: {sorted(set(t.zbits))} hash={t.hash}")

say("\n== RANGE (edge.interval vs pcurve natural), exact values ==")
for ph in p31.PHASES:
    for eu in p31.LOOP12_ORDER[ph]:
        t = tr12[(ph, eu)]
        dlo = t.edge_domain[0] - t.curve_domain[0]
        dhi = t.edge_domain[1] - t.curve_domain[1]
        ul = p31.ulp_h(t.curve_upper_bits)
        say(f"{ph} {t.edge}: edge=[{t.edge_bits[0]},{t.edge_bits[1]}] "
            f"pcurve=[{t.curve_lower_bits},{t.curve_upper_bits}] "
            f"dlo={p31.dec(dlo,22)} dhi={p31.dec(dhi,22)} dhi_ulp={p31.dec(dhi/ul,12) if dhi else '0'}")


# ---- joins
say("\n== LU12 JOINS ==")
def join_rows(order, base):
    rows = []
    for a, b in zip(order, order[1:] + order[:1]):
        ta, tb = base[(ph, a)], base[(ph, b)]
        ea = ta.ctrl[-1] if ta.orient == "Same" else ta.ctrl[0]
        eb = tb.ctrl[0] if tb.orient == "Same" else tb.ctrl[-1]
        h1 = ta.net_bits[-1 if ta.orient == "Same" else 0][0]
        h2 = tb.net_bits[0 if tb.orient == "Same" else -1][0]
        v1 = ta.net_bits[-1 if ta.orient == "Same" else 0][1]
        v2 = tb.net_bits[0 if tb.orient == "Same" else -1][1]
        g1, s1 = p31.ulp_gap_h(h1, h2); g2, s2 = p31.ulp_gap_h(v1, v2)
        rows.append(dict(a=ta.edge, b=tb.edge, ea=(p31.dec(ea[0],20), p31.dec(ea[1],20)),
                         eb=(p31.dec(eb[0],20), p31.dec(eb[1],20)), s1=s1, s2=s2,
                         g1=str(g1), g2=str(g2)))
        say(f"{ph} {ta.edge}(EU{a}) -> {tb.edge}(EU{b}): du={s1} dv={s2}")
    return rows
join12 = {}
join13 = {}
for ph in p31.PHASES:
    say(f"phase {ph} LU12")
    join12[ph] = join_rows(p31.LOOP12_ORDER[ph], tr12)
    say(f"phase {ph} LU13")
    join13[ph] = join_rows(p31.LOOP13_ORDER[ph], tr13)

# ---- areas and connectors
say("\n== AREA / ORIENTATION ==")
area_data = {}
for ph in p31.PHASES:
    base = [tr12[(ph, eu)] for eu in p31.LOOP12_ORDER[ph]]
    raw = sum(p31.area_oriented(t) for t in base)
    loop12 = p31.loop_with_connectors(ph, tr12)
    withc = sum(p31.area_oriented(t) for t in loop12)
    conn = [(t.edge, p31.area_oriented(t)) for t in loop12 if isinstance(t, p31.PseudoTrim)]
    base13 = [tr13[(ph, eu)] for eu in p31.LOOP13_ORDER[ph]]
    raw13 = sum(p31.area_oriented(t) for t in base13)
    area_data[ph] = dict(raw=str(raw), withconn=str(withc), conn={k: str(v) for k, v in conn},
                         lu13=str(raw13), delta=str(withc - raw))
    say(f"{ph}: LU12 raw={p31.dec(raw,28)} with connectors={p31.dec(withc,28)} delta={p31.dec(withc-raw,20)} "
        f"connectors={[(k,p31.dec(v,20)) for k,v in conn]}")
    say(f"{ph}: LU13 raw={p31.dec(raw13,28)} ; LU13 == -LU12 ? {raw13 == -raw}")

# ---- crossing proof
say("\n== NON-CROSSING (line vs trims) ==")
proof = {}
for ph in p31.PHASES:
    for eu in p31.LOOP12_ORDER[ph]:
        t = tr12[(ph, eu)]
        roots = []
        for sp in t.spans:
            Gu = p31.pmul(p31.psub([p31.CAND0[0]], sp.cu), [p31.DV])
            Gv = p31.pmul(p31.psub([p31.CAND0[1]], sp.cv), [p31.DU])
            G = p31.psub(Gu, Gv)
            if p31.peval(G, F(0)) == 0:
                roots.append((t.edge, F(0), F(0)))
            ra, rb, ivs = p31.isolate_roots(G, F(0), F(1))
            for lo, hi in ivs:
                umid = p31.peval(sp.cu, (lo+hi)/2)
                roots.append((t.edge, lo, hi, (umid - p31.ALO)/p31.DU))
        hull_d2 = p31.seg_hull2(p31.CAND0, p31.CAND1, p31.hull(t.ctrl))
        u_min = min(u for u,v in t.ctrl); lam_min = (u_min - p31.ALO)/p31.DU
        proof[(ph, eu)] = dict(roots=[(r[0], p31.dec(r[2],12) if len(r)>2 else "0") for r in roots],
                               nhull=str(hull_d2), lam_min=str(lam_min))
        say(f"{ph} {t.edge}: line roots={len(roots)} hull_lower_d2={p31.dec(hull_d2,20)} "
            f"lambda_min_if_far={p31.dec(lam_min,14)}")

# E21 overhang effect
say("\n== E21 SIX-ULP OVERHANG ==")
t21 = tr12[("pre-trim", 84)]
dh = t21.edge_domain[1] - t21.curve_domain[1]
ul = p31.ulp_h("3fc0cc47f5a34d13")
say(f"E21 edge upper - pcurve upper = {p31.dec(dh,25)} = {p31.dec(dh/ul,20)} ULP of pcurve upper")
end = t21.ctrl[-1]
ext = t21.eval_nat(t21.edge_domain[1])
disp = ((ext[0]-end[0])**2 + (ext[1]-end[1])**2)
sp = t21.spans[-1]; ds = dh / (sp.b - sp.a)
C1 = (p31.peval(sp.cu,1), p31.peval(sp.cv,1))
T1 = (p31.peval(p31.pder(sp.cu),1), p31.peval(p31.pder(sp.cv),1))
lin = ((T1[0]*ds)**2 + (T1[1]*ds)**2)
# conservative quadratic bound: derivative variation times ds^2
# max |C''| over last span by Bernstein/coeff sum bound
C2u = p31.pder(p31.pder(sp.cu)); C2v = p31.pder(p31.pder(sp.cv))
maxC2 = sum(abs(c) for c in C2u)
maxC2v = sum(abs(c) for c in C2v)
# C'(s)=C'(1)+integral C''; displacement <= |C'(1)|*ds + 0.5*max|C''|*ds^2
bound = ((abs(T1[0])*ds + F(1,2)*maxC2*ds*ds)**2
         + (abs(T1[1])*ds + F(1,2)*maxC2v*ds*ds)**2)
say(f"overhang endpoint displacement d2={p31.dec(disp,20)} d={p31.dec_sqrt(disp)}")
say(f"overhang robust displacement bound d2={p31.dec(bound,20)} d={p31.dec_sqrt(bound)}")
over_bound = p31.seg_hull2(p31.CAND0, p31.CAND1, p31.hull(t21.ctrl))
say(f"pcurve E21 hull lower d2={p31.dec(over_bound,20)} d={p31.dec_sqrt(over_bound)}")
say(f"extrapolate lower bound d >= d_hull - bound = {p31.dec_sqrt(over_bound) } - {p31.dec_sqrt(bound)} > 0")
say(f"clamp: overhang maps to the fixed endpoint, displacement 0; same hull bound")
say(f"lambda_min (pcurve hull)={p31.dec((min(u for u,v in t21.ctrl)-p31.ALO)/p31.DU,16)}")

# ---- control polygons
with open(OUT / "control_polygons.txt", "w") as f:
    for ph in p31.PHASES:
        for eu in p31.LOOP12_ORDER[ph]:
            t = tr12[(ph, eu)]
            f.write(f"{ph} {t.edge} EU{eu} degree={t.degree} rational={t.is_rational}\n")
            for i, (u,v) in enumerate(t.ctrl):
                f.write(f"  {i:2d}: {p31.dec(u,25)}, {p31.dec(v,25)} bits=({t.net_bits[i][0]},{t.net_bits[i][1]})\n")

# ---- points
say("\n== POINT FACTS (certified winding) ==")
wp = {}
for ln in IN.read_text().splitlines():
    if ln.startswith("[uv31] scale=0.01 witness point "):
        ph = re.search(r"phase=([^\s]+)", ln).group(1)
        m = re.search(r"case=([^\s]+) lambda=", ln)
        if not m: continue
        ub = re.search(r"uv_bits=\[([0-9a-f]+),([0-9a-f]+)\]", ln)
        wp[(ph, m.group(1))] = (ub.group(1), ub.group(2))
controls = {}
for ln in IN.read_text().splitlines():
    if ln.startswith("[uv31] scale=0.01 witness control "):
        ph = re.search(r"phase=([^\s]+)", ln).group(1)
        m = re.search(r"case=([^\s]+)", ln)
        ub = re.search(r"uv_bits=\[([0-9a-f]+),([0-9a-f]+)\]", ln)
        controls[(ph, m.group(1))] = (ub.group(1), ub.group(2))

lam_specs = [
    ("lambda=0", F(0), "lambda0-endpoint"),
    ("lambda=1e-11", F(1,10**11), "lambda1e-11-rounded"),
    ("lambda=1e-8", F(1,10**8), "lambda1e-8-near-band"),
    ("lambda=1e-6", F(1,10**6), "lambda1e-6"),
    ("lambda=band", p31.bf("3e7ad7f29aa60ec0"), "lambda-band-v1e-12"),
    ("lambda=0.25", F(1,4), "lambda0.25"),
    ("lambda=0.5", F(1,2), "lambda0.5"),
    ("lambda=0.75", F(3,4), "lambda0.75"),
    ("lambda=1", F(1), "lambda1"),
]
point_rows = []
for ph in p31.PHASES:
    trs12 = p31.loop_with_connectors(ph, tr12)
    trs13 = p31.loop13_with_connectors(ph, tr13)
    for label, lam, case in lam_specs:
        Px = p31.X(lam)
        if lam == 0:
            w12, st12 = 0, "OnBoundary(v0)"
        else:
            w12 = p31.winding(trs12, Px); st12 = "Inside" if w12 > 0 else "Outside" if w12 < 0 else "?"
        w13 = p31.winding(trs13, Px)
        wv12 = p31.winding_v(trs12, Px)
        if (ph, case) not in wp: continue
        ub, vb = wp[(ph, case)]; Pr = (p31.bf(ub), p31.bf(vb))
        wr = p31.winding(trs12, Pr)
        wr13 = p31.winding(trs13, Pr)
        wvr12 = p31.winding_v(trs12, Pr)
        eu = p31.bexp(ub); ev = p31.bexp(vb)
        gu = abs(Pr[0]-Px[0]) / (F(2)**(eu-52)); gv = abs(Pr[1]-Px[1]) / (F(2)**(ev-52))
        point_rows.append(dict(phase=ph, label=label, lam=str(lam),
            exact_u=p31.dec(Px[0],28), exact_v=p31.dec(Px[1],28), w12=w12, st12=st12,
            rounded_u=p31.dec(Pr[0],28), rounded_v=p31.dec(Pr[1],28), wr12=wr, wr13=wr13,
            w13=w13, wv12=wv12, wvr12=wvr12, gu=p31.dec(gu,8), gv=p31.dec(gv,8)))
        say(f"{ph} {label}: exact w12={w12} w13={w13} wv12={wv12} {st12} | rounded w12={wr} w13={wr13} wv12={wvr12} "
            f"| delta=({p31.dec(gu,4)}U,{p31.dec(gv,4)}U)")

# controls
say("\n== ARCHIVED CONTROLS vs exact winding ==")
ctrl_rows = []
for ph in p31.PHASES:
    trs12 = p31.loop_with_connectors(ph, tr12)
    trs13 = p31.loop13_with_connectors(ph, tr13)
    for cname in ("inside-center","inside-loop-centroid"):
        if (ph,cname) not in controls: continue
        ub,vb = controls[(ph,cname)]; P=(p31.bf(ub),p31.bf(vb))
        w12 = p31.winding(trs12,P); w13 = p31.winding(trs13,P)
        ctrl_rows.append(dict(phase=ph, name=cname, w12=w12, w13=w13))
        say(f"{ph} {cname}: w12={w12} w13={w13}")

# side signs
say("\n== ORIENTED SIDES ==")
side_rows = []
EU13 = {"post-face-classify-live": {"E13": 54}, "pre-trim": {"E13": 54}}
for ph in p31.PHASES:
    near = ["E13"] + (["E0"] if ph=="post-face-classify-live" else ["E20"])
    near13 = [eu for eu in p31.LOOP13_ORDER[ph] if tr13[(ph,eu)].edge in near]
    for lam in (F(1,10**11), F(1,10**8), F(1,10**6), F(1)):
        P = p31.X(lam)
        for eu in p31.LOOP12_ORDER[ph]:
            t = tr12[(ph,eu)]
            if t.edge not in near: continue
            s12, how = p31.point_trim_side(P,t)
            # matching LU13 trim with same edge label
            m13 = [tr13[(ph,e)] for e in p31.LOOP13_ORDER[ph] if tr13[(ph,e)].edge == t.edge][0]
            s13, how13 = p31.point_trim_side(P,m13)
            side_rows.append(dict(phase=ph, lam=str(lam), trim=t.edge,
                                  sign12=1 if s12>0 else -1 if s12<0 else 0,
                                  sign13=1 if s13>0 else -1 if s13<0 else 0, how=how))
            say(f"{ph} lambda={lam} {t.edge}: cross12={'+' if s12>0 else '-'} cross13={'+' if s13>0 else '-'} ({how})")

# distances over lambda0
say("\n== CANDIDATE SEGMENT LOWER BOUNDS ==")
dist_rows = []
for ph in p31.PHASES:
    for lam0 in (F(1,10**11), F(1,10**8), F(1,10**6)):
        A = p31.X(lam0); B = p31.CAND1
        for eu in p31.LOOP12_ORDER[ph]:
            t = tr12[(ph,eu)]
            d2 = p31.seg_hull2(A,B,p31.hull(t.ctrl))
            h0 = all(v == 1 for u,v in t.ctrl)
            exacth = None
            us = [u for u,v in t.ctrl]
            if h0 and min(us) <= p31.ALO and p31.ALO + p31.DU <= max(us):
                exacth = lam0 * p31.DVAL
            dist_rows.append(dict(phase=ph, lam0=str(lam0), trim=t.edge,
                                  hull_d=p31.dec_sqrt(d2), exact_h=p31.dec(exacth,28) if exacth is not None else None))
            say(f"{ph} lam0={lam0} {t.edge}: lower={p31.dec_sqrt(d2)}" +
                (f" exact_h={p31.dec(exacth,20)}" if exacth is not None else ""))

data = dict(area=area_data, joins12=join12, joins13=join13, proof={f"{k[0]}|{k[1]}":v for k,v in proof.items()},
            points=point_rows, controls=ctrl_rows, sides=side_rows, distances=dist_rows)
(OUT / "analysis2.json").write_text(json.dumps(data, indent=1) + "\n")
(OUT / "analysis2.log").write_text("\n".join(log) + "\n")
