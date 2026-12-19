#!/usr/bin/env python3
"""Read-only inspection: ranges (edge.interval vs slot pcurve), FU13 rows,
side/offset records.  Writes out/inspect_ranges.txt."""
import re, pathlib
from fractions import Fraction
import struct

ROOT = pathlib.Path(__file__).resolve().parent.parent
IN = ROOT / "input" / "uv.raw"
OUT = ROOT / "out"
OUT.mkdir(exist_ok=True)

def fbits(u):
    return struct.unpack('>d', bytes.fromhex(f"{u:016x}"))[0]

def bits_of_float(x):
    return struct.unpack('>Q', struct.pack('>d', x))[0]

def ints(s):
    return [int(x) for x in s.split(",") if x.strip()]

lines = IN.read_text().splitlines()
log = []
def say(s=""):
    print(s); log.append(s)

say("== edgeuse rows: edge_interval_bits vs slot natural_bits (scale 0.01) ==")
want_phases = ["post-face-classify-live", "pre-trim"]
# collect edgeuse
eus = {}
for ln in lines:
    if not ln.startswith("[uv31] scale=0.01 edgeuse "): continue
    ph = re.search(r"phase=([^\s]+)", ln).group(1)
    if ph not in want_phases: continue
    eu = int(re.search(r" eu=EdgeuseId\((.+?)\)", ln).group(1))
    fu = int(re.search(r"faceuse=FaceuseId\((.+?)\)", ln).group(1))
    lu = int(re.search(r"loopuse=LoopuseId\((.+?)\)", ln).group(1))
    edge = re.search(r"edge=Some\(EdgeId\((.+?)\)\)", ln)
    edge = int(edge.group(1)) if edge else None
    eo = re.search(r"eu_orientation=Some\((.+?)\)", ln).group(1)
    fo = re.search(r"fu_orientation=Some\((.+?)\)", ln).group(1)
    lo = re.search(r"loopuse_orientation=Some\((.+?)\)", ln).group(1)
    owner = re.search(r"via_owner=Some\(EdgeuseId\((.+?)\)\)", ln)
    owner = int(owner.group(1)) if owner else None
    own = "own_slot=true" in ln
    mate = "mate_slot=true" in ln
    ei = re.search(r"edge_interval_bits=Some\(\[([^\]]*)\]\)", ln)
    eib = ints(ei.group(1)) if ei else None
    eus[(ph, eu)] = dict(ph=ph, eu=eu, fu=fu, lu=lu, edge=edge, eo=eo, fo=fo, lo=lo,
                         owner=owner, own=own, mate=mate, eib=eib)
for k in sorted(eus):
    r = eus[k]
    say(f"{r['ph']} EU{r['eu']} E{r['edge']} FU{r['fu']}/{r['fo']} LU{r['lu']}/{r['lo']} "
        f"eu_orient={r['eo']} owner={r['owner']} own={r['own']} mate={r['mate']} "
        f"edge_interval_bits=[{r['eib'][0]}, {r['eib'][1]}] hex=[{r['eib'][0]:016x}, {r['eib'][1]:016x}]")

# slots
say("\n== slot natural ranges ==")
slots = {}
for ln in lines:
    if not ln.startswith("[uv31] scale=0.01 slot "): continue
    ph = re.search(r"phase=([^\s]+)", ln).group(1)
    if ph not in want_phases: continue
    owner = int(re.search(r"owner=Some\(EdgeuseId\((.+?)\)\)", ln).group(1))
    role = re.search(r"role=([^\s]+)", ln).group(1)
    nb = re.search(r"natural_bits=\[([0-9a-f]+),\s*([0-9a-f]+)\]", ln)
    if nb is None:
        continue
    ob = re.search(r"oriented_bits=\[([0-9a-f]+),\s*([0-9a-f]+)\]", ln)
    eo = re.search(r"eu_orientation=Some\((.+?)\)", ln).group(1)
    slots[(ph, owner, role)] = (nb.group(1), nb.group(2), ob.group(1), ob.group(2), eo)
for k in sorted(slots):
    s = slots[k]
    say(f"{k[0]} owner=EU{k[1]} role={k[2]} natural=[{s[0]},{s[1]}] hexN=[{s[0]},{s[1]}] "
        f"oriented=[{s[2]},{s[3]}] eu_orient={s[4]}")

# compare slot natural with owning eu edge interval for the EU used by the loop
say("\n== range comparison for loop owners ==")
loop_owners = {
 "post-face-classify-live": [2, 55, 71, 43, 59],
 "pre-trim": [55, 71, 84, 83],
}
def ulp_from_hex(h):
    b = int(h, 16); e = (b >> 52) & 0x7FF
    return Fraction(2) ** (e - 1023 - 52)
for ph, owners in loop_owners.items():
    for owner in owners:
        # find eu with via_owner == owner (own slot) or eu==owner
        cand = None
        for k, r in eus.items():
            if k[0] == ph and r['owner'] == owner and (r['own'] or r['mate']):
                cand = r; break
        # slot role own preferred
        s = slots.get((ph, owner, "own")) or slots.get((ph, owner, "mate"))
        if cand is None or s is None: continue
        eib = cand['eib']; nb = (s[0], s[1])
        # compare lower and upper as ints
        dlo = int(nb[0],16) - eib[0]
        dhi = int(nb[1],16) - eib[1]
        # ulp of upper from pcurve hex
        u = ulp_from_hex(nb[1])
        say(f"{ph} owner EU{owner} E{cand['edge']} eu=EU{cand['eu']}: edge=[{eib[0]:016x},{eib[1]:016x}] "
            f"pcurve=[{nb[0]},{nb[1]}] delta_bits_lo={dlo} delta_bits_hi={dhi} "
            f"hi_diff={Fraction(int(nb[1],16)-eib[1])} ulp_hi={u} => {(Fraction(int(nb[1],16)-eib[1])/u)} ULP")

# FU13 rows detail
say("\n== FU13 edgeuse rows ==")
for k in sorted(eus):
    r = eus[k]
    if r['fu'] == 13:
        say(f"{r['ph']} EU{r['eu']} E{r['edge']} fu_orient={r['fo']} lu={r['lu']}/{r['lo']} "
            f"eu_orient={r['eo']} owner={r['owner']} own={r['own']} mate={r['mate']}")

# side and offset records (native)
say("\n== side / side-eu / offset rows mentioning E13,E20,E21,E0 ==")
for ln in lines:
    if ln.startswith("[uv31] scale=0.01 side ") or ln.startswith("[uv31] scale=0.01 side-eu ") or ln.startswith("[uv31] scale=0.01 offset "):
        if any(x in ln for x in ["EdgeId(13)", "EdgeId(20)", "EdgeId(21)", "EdgeId(0)", "EdgeuseId(55)", "EdgeuseId(54)", "EdgeuseId(84)", "EdgeuseId(85)"]):
            ph = re.search(r"phase=([^\s]+)", ln)
            if ph and ph.group(1) in want_phases:
                say(ln)

(OUT / "inspect_ranges.txt").write_text("\n".join(log) + "\n")
