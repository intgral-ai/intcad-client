#!/usr/bin/env python3
"""Emit certified crossing details for the critical near-boundary samples."""
import pathlib
from fractions import Fraction as F
import importlib.util
spec = importlib.util.spec_from_file_location("p31", pathlib.Path(__file__).with_name("p31exact.py"))
p31 = importlib.util.module_from_spec(spec); spec.loader.exec_module(p31)
ROOT = pathlib.Path(__file__).resolve().parent.parent
tr12, tr13, nets, eus = p31.build(ROOT / "input" / "uv.raw")
log=[]
def say(s=""): print(s); log.append(s)
for ph in p31.PHASES:
    loop = p31.loop_with_connectors(ph, tr12)
    for lab,P in [("exact-real 1e-11", p31.X(F(1,10**11))),
                  ("stored-rounded 1e-11", (p31.ALO, F(1)-F(2)**-53)),
                  ("exact-real 1", p31.X(F(1)))]:
        say(f"### {ph} {lab} P=({p31.dec(P[0],26)},{p31.dec(P[1],26)})")
        tot=0
        for t in loop:
            w, det, oc = p31.crossing_count(t, P[0], P[1], True)
            tot += w
            for d in det:
                if d[3] in ("cross","endpoint-cross","net-cross","ON-CURVE"):
                    say(f"  {t.edge}: {d[3]} dir={d[4]} bracket={d[1] if isinstance(d[1],str) else ('['+p31.dec(d[1],10)+','+p31.dec(d[2],10)+']' if not isinstance(d[2],str) else d[2])}")
            if not det:
                say(f"  {t.edge}: no crossings")
        say(f"  TOTAL certified +u winding = {tot} ; on_curve={oc}")
(ROOT/"out"/"crossing_detail.txt").write_text("\n".join(log)+"\n")
