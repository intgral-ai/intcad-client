#!/usr/bin/env python3
"""Add SOURCES.tsv rows that exist at <rev> but not in the worktree file (new indexed files),
each after the same predecessor row; then report. Run from a checkout root.

Usage: add_rows.py <rev> [<rev> ...]
"""
import pathlib
import subprocess
import sys

p = pathlib.Path("desktop/SOURCES.tsv")
lines = p.read_text().split("\n")
have = {l.split("\t")[0] for l in lines if l}
added = []
for rev in sys.argv[1:]:
    theirs = subprocess.run(["git", "show", f"{rev}:desktop/SOURCES.tsv"], capture_output=True, text=True, check=True).stdout.split("\n")
    for i, row in enumerate(theirs):
        key = row.split("\t")[0]
        if not row or key in have:
            continue
        if not (pathlib.Path("desktop") / key).is_file():
            continue
        prev = theirs[i - 1].split("\t")[0]
        at = [k for k, l in enumerate(lines) if l.split("\t")[0] == prev]
        assert len(at) == 1, (key, prev, at)
        lines.insert(at[0] + 1, row)
        have.add(key)
        added.append(key)
p.write_text("\n".join(lines))
print("added rows", added)
