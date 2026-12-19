#!/usr/bin/env python3
"""Resolve conflicts where each side added a different `disabled={X}` to the same control:
keep HEAD's line with `disabled={ours || theirs}`. Any conflict of another shape aborts.

Usage: resolve_disabled_or.py <file>...
"""
import re
import sys

CONFLICT = re.compile(r'<<<<<<< [^\n]*\n(?P<ours>.*?)=======\n(?P<theirs>.*?)>>>>>>> [^\n]*\n', re.S)
DISABLED = re.compile(r'disabled=\{([^{}]+)\}')


def merge(match):
    ours, theirs = match.group('ours'), match.group('theirs')
    a, b = DISABLED.findall(ours), DISABLED.findall(theirs)
    assert len(a) == 1 and len(b) == 1, (ours, theirs)
    assert DISABLED.sub('disabled={}', ours) == DISABLED.sub('disabled={}', theirs), (ours, theirs)
    if a[0] == b[0]:
        return ours
    return DISABLED.sub(lambda _: 'disabled={' + a[0] + ' || ' + b[0] + '}', ours)


for path in sys.argv[1:]:
    text = open(path).read()
    out, count = CONFLICT.subn(merge, text)
    assert count and '<<<<<<<' not in out
    open(path, 'w').write(out)
    print(f'{path}: {count} disabled-or conflict(s) resolved')
