#!/usr/bin/env python3
"""Resolve R23 commit d4e35e91 (exact refused writes, read-only subviews) on top of the
owner flag: take the incoming side and re-apply HEAD's owner conditions to it.

Usage: resolve_r23_refusals.py <assistant-web/src/tickets directory>
"""
import re
import sys
from pathlib import Path

tickets = Path(sys.argv[1])
CONFLICT = re.compile(r'<<<<<<< [^\n]*\n(?P<ours>.*?)=======\n(?P<theirs>.*?)>>>>>>> [^\n]*\n', re.S)


def resolve(path, steps):
    text = path.read_text()
    index = [0]

    def merge(match):
        ours, theirs = match.group('ours'), match.group('theirs')
        base_side, needs, swaps = steps[index[0]]
        index[0] += 1
        out = ours if base_side == 'ours' else theirs
        for needle in needs:
            assert needle in ours, (needle, ours)
        for old, new in swaps:
            assert out.count(old) == 1, (old, out)
            out = out.replace(old, new)
        return out

    out = CONFLICT.sub(merge, text)
    assert index[0] == len(steps), (path, index[0])
    assert '<<<<<<<' not in out
    path.write_text(out)
    print(f'{path}: {len(steps)} conflict(s) resolved')


resolve(tickets / 'ErrorNotice.tsx', [
    ('ours', ['signIn.required'],
     [("error.action === 'recover';", "error.action === 'recover' || error.action === 'identity';")]),
])
resolve(tickets / 'WorkItemsView.tsx', [
    ('theirs', ['canChoose={canComment && !owned}', 'reviewBusy={goalBusy || owned}'],
     [('canChoose={canComment}', 'canChoose={canComment && !owned}'),
      ('reviewBusy={goalBusy}', 'reviewBusy={goalBusy || owned}')]),
    ('theirs', ['canWrite={canWrite && !owned}'],
     [('canWrite={canWrite} writeRefusals', 'canWrite={canWrite && !owned} writeRefusals')]),
    ('theirs', ['canWrite={canWrite && !owned}'],
     [('canWrite={canWrite} writeRefusals', 'canWrite={canWrite && !owned} writeRefusals')]),
])
