#!/usr/bin/env python3
"""Resolve the single conflict in a file by taking the incoming side and re-applying one
piece of HEAD to it: replace <old> (must occur once in the incoming side) with <new> (must
occur in HEAD's side).

Usage: resolve_take_theirs_swap.py <file> <old> <new>
"""
import re
import sys

path, old, new = sys.argv[1:4]
text = open(path).read()
CONFLICT = re.compile(r'<<<<<<< [^\n]*\n(?P<ours>.*?)=======\n(?P<theirs>.*?)>>>>>>> [^\n]*\n', re.S)
matches = list(CONFLICT.finditer(text))
assert len(matches) == 1, len(matches)
m = matches[0]
ours, theirs = m.group('ours'), m.group('theirs')
assert new in ours, (new, ours)
assert theirs.count(old) == 1, (old, theirs)
text = text[:m.start()] + theirs.replace(old, new) + text[m.end():]
assert '<<<<<<<' not in text
open(path, 'w').write(text)
print(f'{path}: took the incoming side with {new!r}')
