#!/usr/bin/env python3
"""Replace each conflict block in a file, in order, with the given resolution text.

Usage: resolve.py <file> <resolutions.txt>
resolutions.txt holds the replacement blocks separated by a line containing only `%%`.
"""
import re
import sys

path, res = sys.argv[1], sys.argv[2]
text = open(path).read()
blocks = [b for b in open(res).read().split("\n%%\n")]
found = re.findall(r"<<<<<<< [^\n]*\n.*?>>>>>>> [^\n]*\n", text, flags=re.S)
if len(found) != len(blocks):
    sys.exit(f"{path}: {len(found)} conflicts, {len(blocks)} resolutions")
for old, new in zip(found, blocks):
    if not new.endswith("\n"):
        new += "\n"
    text = text.replace(old, new, 1)
assert "<<<<<<<" not in text and ">>>>>>>" not in text
open(path, "w").write(text)
print(f"{path}: resolved {len(found)}")
