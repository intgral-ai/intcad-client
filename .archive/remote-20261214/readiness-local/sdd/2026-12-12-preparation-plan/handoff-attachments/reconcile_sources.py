"""Reconcile desktop/SOURCES.tsv during a merge of one fix into the joint.

Usage (from the Client root, mid-merge): python3 -I reconcile_sources.py FIX_BASE FIX
- Start from the joint's rows (index stage 2, `ours`).
- Rows the fix changed (FIX vs FIX_BASE) take the fix's disposition and rights text; the joint
  must not have changed that text itself (checked), so the fix's row is the union.
- Rows only the fix has are inserted after the row that precedes them in the fix.
- Every changed or added row's working SHA-256 is refreshed from the merged bytes; a verbatim
  row whose bytes differ from its source becomes derived. Rows nobody has are never added.
"""
import hashlib
import os
import subprocess
import sys

fix_base, fix = sys.argv[1], sys.argv[2]
NOTICES = {"LICENSE-APACHE", "LICENSE-MIT", "NOTICE"}


def rows(rev):
    text = subprocess.run(["git", "show", f"{rev}:desktop/SOURCES.tsv"], capture_output=True, text=True, check=True).stdout
    lines = text.split("\n")
    assert lines[-1] == ""
    return lines[0], [line.split("\t") for line in lines[1:-1]]


header, ours = rows(":2")
_, theirs = rows(fix)
_, base = rows(fix_base)
_, joint_at_fix_base = rows(":2")  # placeholder for symmetry
tmap = {r[0]: r for r in theirs}
bmap = {r[0]: r for r in base}
changed = [p for p in tmap if bmap.get(p) != tmap[p]]
out = []
for row in ours:
    p = row[0]
    if p in changed and p in bmap:
        b, t = bmap[p], tmap[p]
        if row[4] != b[4] and row[4] != t[4]:
            sys.exit(f"both changed the rights text of {p}; resolve by hand")
        if row[3] != b[3] and row[3] != t[3]:
            print(f"note: joint disposition {row[3]} for {p}; the fix's {t[3]} wins")
        row = [p, t[1], row[2], t[3], t[4]]
    out.append(row)
order = [r[0] for r in theirs]
present = {r[0] for r in out}
for p in [p for p in order if p not in present]:
    prev = order[order.index(p) - 1]
    at = [r[0] for r in out].index(prev)
    out.insert(at + 1, list(tmap[p]))
    present.add(p)
    print(f"inserted {p} after {prev}")
for row in out:
    p = row[0]
    if p not in changed:
        continue
    real = os.path.join("desktop/assets/render/notices", p) if p in NOTICES else os.path.join("desktop", p)
    digest = hashlib.sha256(open(real, "rb").read()).hexdigest()
    if row[2] != digest:
        print(f"refresh {p}: {row[2][:12]} -> {digest[:12]} ({'equals fix row' if digest == tmap[p][2] else 'merged bytes differ from the fix'})")
        row[2] = digest
    if row[3] == "verbatim" and row[1] not in ("-", digest):
        print(f"{p}: verbatim -> derived")
        row[3] = "derived"
open("desktop/SOURCES.tsv", "w").write("\n".join([header] + ["\t".join(r) for r in out]) + "\n")
print(f"rows changed by the fix: {changed}")
print(f"total rows: {len(out)}")
