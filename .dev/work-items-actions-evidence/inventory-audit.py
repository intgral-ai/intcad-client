#!/usr/bin/env python3
"""Audit desktop/SOURCES.tsv in the checkout given as argv[1] (default: cwd).

Fails when a row is malformed or duplicated, an indexed file's bytes differ from its
working hash, or a row says `verbatim` although its working hash differs from the frozen
source hash.
"""
import hashlib
import pathlib
import sys

root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ".")
desktop = root / "desktop"
seen, stale, wrong, checked = set(), [], [], 0
for line in (desktop / "SOURCES.tsv").read_text().splitlines()[1:]:
    if not line.strip():
        continue
    c = line.split("\t")
    assert len(c) == 5, f"malformed row: {line[:80]}"
    assert c[0] not in seen, f"duplicate row: {c[0]}"
    seen.add(c[0])
    if c[3] == "verbatim" and c[1] not in ("-", "") and c[1] != c[2]:
        wrong.append(c[0])
    f = desktop / c[0]
    if f.is_file():
        checked += 1
        if hashlib.sha256(f.read_bytes()).hexdigest() != c[2]:
            stale.append(c[0])
for path in stale:
    print(f"STALE {path}")
for path in wrong:
    print(f"VERBATIM_CHANGED {path}")
print(f"INVENTORY rows={len(seen)} checked={checked} stale={len(stale)} verbatim_changed={len(wrong)}")
sys.exit(1 if stale or wrong else 0)
