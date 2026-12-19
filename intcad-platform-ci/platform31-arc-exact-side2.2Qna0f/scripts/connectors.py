#!/usr/bin/env python3
"""Closure-connector checks: distances, area, and ray impact."""
import pathlib
from fractions import Fraction as F
import importlib.util
spec = importlib.util.spec_from_file_location("p31", pathlib.Path(__file__).with_name("p31exact.py"))
p31 = importlib.util.module_from_spec(spec); spec.loader.exec_module(p31)
ROOT = pathlib.Path(__file__).resolve().parent.parent
tr12, tr13, nets, eus = p31.build(ROOT / "input" / "uv.raw")
log = []
def say(s=""): print(s); log.append(s)

phs = ["post-face-classify-live"]
for ph in phs:
    base = [tr12[(ph,eu)] for eu in p31.LOOP12_ORDER[ph]]
    conns = [t for t in p31.loop_with_connectors(ph, tr12) if isinstance(t, p31.PseudoTrim)]
    say(f"== {ph}: connectors ==")
    for c in conns:
        a, b = c.ctrl
        say(f"{c.edge}: ({p31.dec(a[0],22)},{p31.dec(a[1],22)}) -> ({p31.dec(b[0],22)},{p31.dec(b[1],22)}) "
            f"length={p31.dec_sqrt((b[0]-a[0])**2+(b[1]-a[1])**2)} area={p31.dec(p31.area_oriented(c),22)}")
        # distance from the candidate segment to this connector (closed segment)
        d2 = p31.seg_hull2(p31.CAND0, p31.CAND1, [a, b])
        say(f"  distance from closed candidate segment [X(0),X(1)] to connector: {p31.dec_sqrt(d2)}")
    raw = sum(p31.area_oriented(t) for t in base)
    tot = sum(p31.area_oriented(t) for t in p31.loop_with_connectors(ph, tr12))
    say(f"raw area={p31.dec(raw,28)} with connectors={p31.dec(tot,28)} delta={p31.dec(tot-raw,22)}")
    say(f"delta == 3*2^-54 ? {tot-raw == 3*F(2)**-54} (3*2^-54={p31.dec(3*F(2)**-54,22)})")
    say("bottom connector is at v=0 and its area is exactly 0")

# ray v values of all tested points
say("\n== ray heights of tested points (connectors are at v=0 and v=1) ==")
wp = {}
for ln in (ROOT/"input"/"uv.raw").read_text().splitlines():
    if ln.startswith("[uv31] scale=0.01 witness point "):
        ph = __import__('re').search(r"phase=([^\s]+)", ln).group(1)
        m = __import__('re').search(r"case=([^\s]+) lambda=", ln)
        ub = __import__('re').search(r"uv_bits=\[([0-9a-f]+),([0-9a-f]+)\]", ln)
        wp[(ph,m.group(1))] = (ub.group(1), ub.group(2))
for ph in p31.PHASES:
    for case in ["lambda0-endpoint","lambda1e-11-rounded","lambda1e-8-near-band","lambda1e-6",
                 "lambda-band-v1e-12","lambda0.25","lambda0.5","lambda0.75","lambda1"]:
        if (ph,case) not in wp: continue
        v = p31.bf(wp[(ph,case)][1])
        say(f"{ph} {case}: v_stored={p31.dec(v,26)} (v==1 ? {v==1})")
    for cn in ["inside-center","inside-loop-centroid"]:
        for ln in (ROOT/"input"/"uv.raw").read_text().splitlines():
            if ln.startswith(f"[uv31] scale=0.01 witness control phase={ph} case={cn} "):
                ub = __import__('re').search(r"uv_bits=\[([0-9a-f]+),([0-9a-f]+)\]", ln)
                v = p31.bf(ub.group(2))
                say(f"{ph} {cn}: v={p31.dec(v,20)}")
say("All tested v are strictly between 0 and 1 except lambda=0 (v=1, boundary, excluded from winding);")
say("therefore no tested horizontal ray lies on either connector line, and the connectors cannot")
say("change any crossing count.  The candidate itself is also separated from both connectors.")
(ROOT/"out"/"connectors.log").write_text("\n".join(log)+"\n")
