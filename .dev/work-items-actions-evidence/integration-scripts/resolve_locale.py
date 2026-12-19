#!/usr/bin/env python3
"""Resolve conflicts in a locale overlay as a union: keep HEAD's lines and add THEIRS' lines,
minus the keys given as dropped on each side, and minus THEIRS' keys HEAD already has.

Usage: resolve_locale.py <file> --drop-head k1,k2 --drop-theirs k3,k4
"""
import json
import re
import sys

path = sys.argv[1]
args = dict(zip(sys.argv[2::2], sys.argv[3::2]))
drop_head = set(filter(None, args.get("--drop-head", "").split(",")))
drop_theirs = set(filter(None, args.get("--drop-theirs", "").split(",")))
text = open(path).read()


def key(line):
    m = re.match(r'\s*"([^"]+)"\s*:', line)
    return m.group(1) if m else None


def resolve(m):
    head = [l for l in m.group(1).split("\n") if l and key(l) not in drop_head]
    have = {key(l) for l in head}
    theirs = [l for l in m.group(2).split("\n") if l and key(l) not in drop_theirs and key(l) not in have]
    lines = head + theirs
    # every line but possibly the last of the object needs a trailing comma; fix after joining
    return "\n".join(lines) + "\n"


out, n = re.subn(r"<<<<<<< [^\n]*\n(.*?)=======\n(.*?)>>>>>>> [^\n]*\n", resolve, text, flags=re.S)
assert n and "<<<<<<<" not in out
# normalise commas inside each language object
def fix_commas(block):
    lines = block.split("\n")
    entries = [i for i, l in enumerate(lines) if key(l)]
    for j, i in enumerate(entries):
        stripped = lines[i].rstrip()
        last = j == len(entries) - 1
        if last and stripped.endswith(","):
            lines[i] = stripped[:-1]
        elif not last and not stripped.endswith(","):
            lines[i] = stripped + ","
    return "\n".join(lines)


out = re.sub(r'("(?:en|zh)"\s*:\s*\{\n)(.*?)(\n  \})', lambda m: m.group(1) + fix_commas(m.group(2)) + m.group(3), out, flags=re.S)
data = json.loads(out)
assert set(data["en"]) == set(data["zh"]), sorted(set(data["en"]) ^ set(data["zh"]))
open(path, "w").write(out)
print(f"{path}: resolved {n}, keys {len(data['en'])}")
