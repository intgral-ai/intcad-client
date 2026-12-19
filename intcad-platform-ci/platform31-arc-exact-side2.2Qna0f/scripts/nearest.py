#!/usr/bin/env python3
"""Exact-real nearest-trim brackets for the stored samples and exact ARC points."""
import pathlib, re
from fractions import Fraction as F
import importlib.util
spec = importlib.util.spec_from_file_location("p31", pathlib.Path(__file__).with_name("p31exact.py"))
p31 = importlib.util.module_from_spec(spec); spec.loader.exec_module(p31)
ROOT = pathlib.Path(__file__).resolve().parent.parent
tr12, tr13, nets, eus = p31.build(ROOT / "input" / "uv.raw")
log = []
def say(s=""): print(s); log.append(s)

wp = {}
for ln in (ROOT/"input"/"uv.raw").read_text().splitlines():
    if ln.startswith("[uv31] scale=0.01 witness point "):
        ph = re.search(r"phase=([^\s]+)", ln).group(1)
        m = re.search(r"case=([^\s]+) lambda=", ln)
        ub = re.search(r"uv_bits=\[([0-9a-f]+),([0-9a-f]+)\]", ln)
        wp[(ph,m.group(1))] = (ub.group(1), ub.group(2))

def nearest(ph, P):
    rows = []
    for eu in p31.LOOP12_ORDER[ph]:
        t = tr12[(ph,eu)]
        up2, s, sp, lo2 = p31.point_trim_dist(P, t)
        rows.append((t.edge, lo2, up2, s))
    rows.sort(key=lambda r: r[1])
    # choose smallest certified lower bound; report its upper too
    return rows

say("== stored rounded samples: nearest trim (certified lower / exact upper) ==")
for ph in p31.PHASES:
    for case in ["lambda0-endpoint","lambda1e-11-rounded","lambda1e-8-near-band","lambda1e-6",
                 "lambda-band-v1e-12","lambda0.25","lambda0.5","lambda0.75","lambda1"]:
        if (ph,case) not in wp: continue
        ub,vb = wp[(ph,case)]; P=(p31.bf(ub),p31.bf(vb))
        rows = nearest(ph,P)
        e,lo2,up2,s = rows[0]
        say(f"{ph} {case}: nearest={e} d in [{p31.dec_sqrt(lo2)}, {p31.dec_sqrt(up2)}] foot_s={p31.dec(s,12)}")

say("\n== exact-real ARC points ==")
for ph in p31.PHASES:
    for name,lam in [("1e-11",F(1,10**11)),("1e-8",F(1,10**8)),("1e-6",F(1,10**6)),("1",F(1))]:
        P = p31.X(lam)
        rows = nearest(ph,P)
        e,lo2,up2,s = rows[0]
        say(f"{ph} lambda={name}: nearest={e} d in [{p31.dec_sqrt(lo2)}, {p31.dec_sqrt(up2)}] foot_s={p31.dec(s,12)}")
(ROOT/"out"/"nearest.log").write_text("\n".join(log)+"\n")
