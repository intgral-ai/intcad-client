#!/usr/bin/env python3
"""LU13 (FU13 Opposite) mirror checks from the same stored nets."""
import pathlib, re
from fractions import Fraction as F
import importlib.util
spec = importlib.util.spec_from_file_location("p31", pathlib.Path(__file__).with_name("p31exact.py"))
p31 = importlib.util.module_from_spec(spec); spec.loader.exec_module(p31)
ROOT = pathlib.Path(__file__).resolve().parent.parent
tr12, tr13, nets, eus = p31.build(ROOT / "input" / "uv.raw")
log = []
def say(s=""): print(s); log.append(s)

say("== LU13 = reverse traversal of the same stored nets ==")
for ph in p31.PHASES:
    say(f"phase {ph}")
    rev = list(reversed(p31.LOOP12_ORDER[ph]))
    # LU13 order is the reverse edge sequence; EU ids differ, match by edge label
    order13 = p31.LOOP13_ORDER[ph]
    for eu12, eu13 in zip(rev, order13):
        t12 = tr12[(ph, eu12)]; t13 = tr13[(ph, eu13)]
        say(f"  {t12.edge}: FU12 EU{eu12} orient={t12.orient} hash={t12.hash} | "
            f"FU13 EU{eu13} orient={t13.orient} hash={t13.hash} | "
            f"same net={t12.hash==t13.hash} opposite={t12.orient!=t13.orient}")
    area12 = sum(p31.area_oriented(tr12[(ph,eu)]) for eu in p31.LOOP12_ORDER[ph])
    area13 = sum(p31.area_oriented(tr13[(ph,eu)]) for eu in p31.LOOP13_ORDER[ph])
    say(f"  area12={p31.dec(area12,22)} area13={p31.dec(area13,22)} area13==-area12 ? {area13==-area12}")

say("\n== winding and side reversal at tested points ==")
lam_specs = [("1e-11",F(1,10**11)),("1e-8",F(1,10**8)),("1e-6",F(1,10**6)),("1",F(1))]
for ph in p31.PHASES:
    l12 = p31.loop_with_connectors(ph, tr12)
    l13 = p31.loop13_with_connectors(ph, tr13)
    for name, lam in lam_specs:
        P = p31.X(lam)
        w12 = p31.winding(l12,P); w13 = p31.winding(l13,P)
        say(f"{ph} lambda={name}: w12={w12} w13={w13} w13==-w12 ? {w13==-w12}")
        for lab in ("E13",):
            t12 = [tr12[(ph,e)] for e in p31.LOOP12_ORDER[ph] if tr12[(ph,e)].edge==lab][0]
            t13 = [tr13[(ph,e)] for e in p31.LOOP13_ORDER[ph] if tr13[(ph,e)].edge==lab][0]
            s12,_ = p31.point_trim_side(P,t12); s13,_ = p31.point_trim_side(P,t13)
            say(f"   {lab}: cross12={'+' if s12>0 else '-'} cross13={'+' if s13>0 else '-'} (flip={s12*s13<0})")

say("\n== what the stored native data does and does not say for FU13 ==")
say("- FU13 edgeuse rows at both phases carry the same edge hashes and opposite eu_orientation;")
say("  the nets are the same slot nets (own/mate hashes identical), so the exact-real geometry")
say("  and the geometric interior are identical; only traversal/direction flips.")
say("- Native offset controls exist for E13/EU54 and E21/EU85 at merge-before/after: sign=- ->")
say("  side=Ok(true), sign=+ -> side=Ok(false), same raw boolean convention as EU55/EU84.")
say("- At the witness phases the archived side-eu rows all carry interior=None and the side rows")
say("  are Err(within-tol); there is no native FU13 composed interior fact at pre-trim/pre-merge.")
say("- A native FU13 witness-side fact, or the composed interior_of(true/false, Opposite, Same)")
say("  result per sample, would need separate data (a side/side-eu run at those phases).")
say("- If a phase had a different mate slot or a different pcurve range on the FU13 side, separate")
say("  nets/ranges would be needed; here the hashes and edge ranges match the FU12 data.")
(ROOT/"out"/"lu13.log").write_text("\n".join(log)+"\n")
