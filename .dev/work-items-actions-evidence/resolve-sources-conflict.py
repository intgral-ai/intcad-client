#!/usr/bin/env python3
"""Resolve merge conflicts in desktop/SOURCES.tsv, row by row.

Usage (run inside the checkout that is mid-merge, or as an object-only dry run):
  resolve-sources-conflict.py --base <rev> --ours <rev> --theirs <rev> [--tree <merge-tree oid>]

Rules, per conflicted path:
  - column 2 (frozen source hash) must be identical on both sides; never changed here
  - column 4 (disposition): a side that changed it from the base wins; if both changed
    it differently the script stops
  - column 5 (rights basis): same rule as the disposition
  - column 3 (working hash): recomputed from the merged file bytes
With --tree the conflicted file and merged bytes are read from that tree object and the
resolved text is only printed as a summary (nothing is written). Without it the worktree
file is rewritten and every indexed, existing file is audited afterwards.
"""
import argparse
import hashlib
import pathlib
import subprocess
import sys

p = argparse.ArgumentParser()
for name in ("--base", "--ours", "--theirs"):
    p.add_argument(name, required=True)
p.add_argument("--tree")
a = p.parse_args()


def git(*args, text=True):
    return subprocess.check_output(["git", *args], text=text)


def rows(rev):
    out = {}
    for line in git("show", f"{rev}:desktop/SOURCES.tsv").splitlines()[1:]:
        if line.strip():
            c = line.split("\t")
            assert len(c) == 5, line[:80]
            assert c[0] not in out, f"duplicate row {c[0]} at {rev}"
            out[c[0]] = c
    return out


base, ours, theirs = rows(a.base), rows(a.ours), rows(a.theirs)


def content(path):
    if a.tree:
        try:
            return subprocess.check_output(
                ["git", "show", f"{a.tree}:desktop/{path}"], stderr=subprocess.DEVNULL)
        except subprocess.CalledProcessError:
            return None
    f = pathlib.Path("desktop") / path
    return f.read_bytes() if f.is_file() else None


def pick(path, column, name):
    o, t, b = ours[path][column], theirs[path][column], base.get(path, [None] * 5)[column]
    if o == t:
        return o
    if o == b:
        return t
    if t == b:
        return o
    sys.exit(f"UNRESOLVED {path}: both sides changed {name}: {o[:60]!r} vs {t[:60]!r}")


if a.tree:
    text = git("show", f"{a.tree}:desktop/SOURCES.tsv")
else:
    text = pathlib.Path("desktop/SOURCES.tsv").read_text()
lines = text.split("\n")
out, resolved, i = [], [], 0
while i < len(lines):
    if not lines[i].startswith("<<<<<<< "):
        assert not lines[i].startswith(("=======", ">>>>>>> ")), f"stray marker at line {i + 1}"
        out.append(lines[i])
        i += 1
        continue
    mid = next(j for j in range(i, len(lines)) if lines[j] == "=======")
    end = next(j for j in range(mid, len(lines)) if lines[j].startswith(">>>>>>> "))
    left = [line.split("\t") for line in lines[i + 1:mid]]
    right = [line.split("\t") for line in lines[mid + 1:end]]
    assert [r[0] for r in left] == [r[0] for r in right], (
        f"conflict block at line {i + 1} lists different paths; resolve by hand")
    for row in left:
        path = row[0]
        assert ours[path][1] == theirs[path][1], f"{path}: frozen hash differs between sides"
        data = content(path)
        assert data is not None, f"{path}: merged file is missing"
        digest = hashlib.sha256(data).hexdigest()
        new = [path, ours[path][1], digest, pick(path, 3, "disposition"), pick(path, 4, "rights")]
        out.append("\t".join(new))
        resolved.append((path, ours[path][3], theirs[path][3], new[3], digest[:12]))
    i = end + 1

for item in resolved:
    print("RESOLVED", *item)
merged = {}
for line in out[1:]:
    if line.strip():
        c = line.split("\t")
        assert len(c) == 5 and c[0] not in merged, f"bad or duplicate row {c[0]}"
        merged[c[0]] = c
union = set(ours) | set(theirs)
removed = (set(base) - set(ours)) | (set(base) - set(theirs))
assert set(merged) == union - removed, (
    f"row set differs: missing {sorted(union - removed - set(merged))[:5]} "
    f"extra {sorted(set(merged) - (union - removed))[:5]}")
for path, c in merged.items():
    frozen = (ours.get(path) or theirs[path])[1]
    assert c[1] == frozen, f"{path}: frozen hash changed"
stale, checked = [], 0
for path, c in merged.items():
    data = content(path)
    if data is None:
        continue
    checked += 1
    if hashlib.sha256(data).hexdigest() != c[2]:
        stale.append(path)
print(f"ROWS={len(merged)} RESOLVED={len(resolved)} CHECKED={checked} STALE={len(stale)} {stale[:8]}")
if stale:
    sys.exit(1)
if not a.tree:
    pathlib.Path("desktop/SOURCES.tsv").write_text("\n".join(out))
    print("WROTE desktop/SOURCES.tsv")
