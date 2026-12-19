#!/usr/bin/env python3
"""Resolve every conflict in a file by keeping HEAD's side minus lines matching a literal.

The incoming commit only removed manual cleanups (`remove_dir_all`) that an owning guard now
performs; HEAD added tests in the same region that still carry such lines.

Usage: resolve_keep_head_drop.py <file> <literal-to-drop>
"""
import re
import sys

path, drop = sys.argv[1], sys.argv[2]
text = open(path).read()


def keep(m):
    lines = [l for l in m.group(1).split("\n") if l.strip() != drop]
    return "\n".join(lines)


out, n = re.subn(r"<<<<<<< [^\n]*\n(.*?)=======\n(.*?)>>>>>>> [^\n]*\n", keep, text, flags=re.S)
assert n and "<<<<<<<" not in out
open(path, "w").write(out)
print(f"{path}: kept HEAD in {n} conflict(s), dropped lines equal to {drop!r}")
