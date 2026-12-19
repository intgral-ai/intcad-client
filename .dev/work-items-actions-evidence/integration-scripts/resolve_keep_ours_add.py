#!/usr/bin/env python3
"""Resolve every conflict in a file by keeping HEAD's side and appending the named lines,
each of which must occur in the incoming side (so nothing is invented).

Usage: resolve_keep_ours_add.py <file> <line>...
"""
import re
import sys

path, extra = sys.argv[1], sys.argv[2:]
CONFLICT = re.compile(r'<<<<<<< [^\n]*\n(?P<ours>.*?)=======\n(?P<theirs>.*?)>>>>>>> [^\n]*\n', re.S)


def merge(match):
    ours, theirs = match.group('ours'), match.group('theirs')
    for line in extra:
        assert line in theirs, (line, theirs)
        assert line not in ours, (line, ours)
    return ours + ''.join(line + '\n' for line in extra)


text = open(path).read()
out, count = CONFLICT.subn(merge, text)
assert count == 1 and '<<<<<<<' not in out, count
open(path, 'w').write(out)
print(f'{path}: kept HEAD and added {len(extra)} incoming line(s)')
