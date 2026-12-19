#!/usr/bin/env python3
"""Audit every #145 changed path that has a SOURCES.tsv row against current bytes."""
import hashlib
import pathlib
import subprocess
import sys

repo = pathlib.Path(__file__).resolve().parents[2] / "intcad-client-work-items-actions"
desktop = repo / "desktop"
lines = (desktop / "SOURCES.tsv").read_text().splitlines()
header = lines[0].split("\t")
rows = {}
for line in lines[1:]:
    if line.strip():
        columns = line.split("\t")
        rows[columns[0]] = dict(zip(header, columns))

changed = subprocess.check_output(
    ["git", "-C", str(repo), "diff", "--name-only", "0996a1b..HEAD"], text=True
).splitlines()
checked = 0
stale = []
for path in changed:
    relative = path[len("desktop/"):] if path.startswith("desktop/") else path
    row = rows.get(relative)
    if row is None:
        continue
    file = desktop / relative
    if not file.is_file():
        continue
    digest = hashlib.sha256(file.read_bytes()).hexdigest()
    checked += 1
    if digest != row["desktop_sha256"]:
        stale.append(relative)

for path in stale:
    print(f"STALE {path}")
print(f"HASH_AUDIT={1 if stale else 0} checked={checked} stale={len(stale)}")
sys.exit(1 if stale else 0)
