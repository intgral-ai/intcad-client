#!/usr/bin/env python3
"""Dump scale=0.01 slot-net records for the F6/LU12 trims at the two phases.

Read-only over input/uv.raw; writes JSON+text summaries under out/nets/.
Exact binary64 bits are preserved as hex; interpretation is elsewhere.
"""
import re, json, sys, pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
IN = ROOT / "input" / "uv.raw"
OUT = ROOT / "out" / "nets"
OUT.mkdir(parents=True, exist_ok=True)

LINE = re.compile(r"^\[uv31\] scale=([0-9.eE+-]+) (\S+) ")

def parse_net_line(line):
    rec = {}
    m = LINE.match(line)
    rec["scale"] = m.group(1)
    rec["kind"] = m.group(2)
    body = line[m.end():]
    # scalar-ish fields by regex
    for f in ("phase", "role", "degree"):
        mm = re.search(rf" {f}=([^\s]+)", " "+body)
        if mm:
            rec[f] = mm.group(1)
    mm = re.search(r" owner=Some\(EdgeuseId\(([0-9]+)\)\)", body)
    if mm:
        rec["owner"] = int(mm.group(1))
    mm = re.search(r" knots=\[([^\]]*)\]", body)
    if mm:
        rec["knots_bits"] = [x.strip() for x in mm.group(1).split(",") if x.strip()]
    mm = re.search(r" net=\[((?:[^\[\]]|\[[^\]]*\])*)\]", body)
    if mm:
        rows = re.findall(r"\[([^\]]*)\]", mm.group(1))
        rec["net_bits"] = [[x.strip() for x in r.split(",") if x.strip()] for r in rows]
    mm = re.search(r" hash=Some\(([0-9]+)\)", body)
    if mm:
        rec["hash"] = int(mm.group(1))
    return rec

def main():
    recs = []
    for line in IN.read_text().splitlines():
        if line.startswith("[uv31] scale=0.01 slot-net "):
            recs.append(parse_net_line(line))
    # keep only the phase/owner pairs of interest
    wanted = {
        "post-face-classify-live": {43, 59, 2, 55, 71},
        "pre-trim": {84, 83, 55, 71},
    }
    sel = [r for r in recs if r.get("phase") in wanted and r.get("owner") in wanted[r["phase"]]]
    # also capture any role duplicates; group by (phase,owner,role)
    rows = []
    for r in sel:
        rows.append({
            "phase": r["phase"], "owner": r["owner"], "role": r["role"],
            "degree": int(r["degree"]), "hash": r.get("hash"),
            "knots_bits": r.get("knots_bits"),
            "net_bits": r.get("net_bits"),
        })
    # check weights/rationality and structural facts (as raw bits only)
    summary = []
    for r in rows:
        wbits = [p[3] for p in r["net_bits"]]
        weights = set(wbits)
        summary.append({
            "phase": r["phase"], "owner": r["owner"], "role": r["role"],
            "degree": r["degree"], "n_ctrl": len(r["net_bits"]),
            "n_knots": len(r["knots_bits"]),
            "hash": r["hash"],
            "distinct_weight_bits": sorted(weights),
            "all_weights_one": weights == {"3ff0000000000000"},
        })
    (OUT / "relevant_nets.json").write_text(json.dumps(rows, indent=1) + "\n")
    (OUT / "relevant_nets_summary.json").write_text(json.dumps(summary, indent=1) + "\n")
    for s in summary:
        print(json.dumps(s))

if __name__ == "__main__":
    sys.exit(main())
