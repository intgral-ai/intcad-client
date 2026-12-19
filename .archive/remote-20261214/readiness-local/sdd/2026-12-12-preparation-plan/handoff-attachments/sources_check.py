"""Check (and optionally refresh) desktop/SOURCES.tsv working hashes.

Usage: python3 -I sources_check.py <desktop-dir> [--fix PATH ...]
Root notice rows (LICENSE-APACHE, LICENSE-MIT, NOTICE) resolve to assets/render/notices/.
With --fix, only the listed paths are refreshed; a verbatim row whose bytes now differ
from the source hash becomes derived.
"""
import hashlib
import os
import sys

desktop = sys.argv[1]
fix = set()
if "--fix" in sys.argv:
    fix = set(sys.argv[sys.argv.index("--fix") + 1:])
NOTICES = {"LICENSE-APACHE", "LICENSE-MIT", "NOTICE"}
tsv = os.path.join(desktop, "SOURCES.tsv")
with open(tsv, newline="") as handle:
    lines = handle.read().split("\n")
assert lines[-1] == "", "trailing newline"
header, rows = lines[0], lines[1:-1]
bad = []
seen = set()
out = [header]
for row in rows:
    cols = row.split("\t")
    path = cols[0]
    if path in seen:
        bad.append(f"duplicate {path}")
    seen.add(path)
    real = os.path.join(desktop, "assets/render/notices", path) if path in NOTICES else os.path.join(desktop, path)
    if not os.path.isfile(real):
        bad.append(f"missing {path}")
        out.append(row)
        continue
    digest = hashlib.sha256(open(real, "rb").read()).hexdigest()
    if path in fix and cols[2] != digest:
        print(f"refresh {path}: {cols[2]} -> {digest}")
        cols[2] = digest
        if cols[3] == "verbatim" and cols[1] != digest:
            print(f"  disposition verbatim -> derived")
            cols[3] = "derived"
        row = "\t".join(cols)
    if cols[2] != digest:
        bad.append(f"mismatch {path}: tsv {cols[2]} actual {digest}")
    if cols[3] == "verbatim" and cols[1] not in ("-", cols[2]):
        bad.append(f"verbatim but source != working: {path}")
    out.append(row)
if fix:
    unknown = fix - seen
    for path in sorted(unknown):
        print(f"no row (left alone): {path}")
    with open(tsv, "w", newline="") as handle:
        handle.write("\n".join(out) + "\n")
print(f"rows={len(rows)} problems={len(bad)}")
for line in bad:
    print(line)
sys.exit(1 if bad else 0)
