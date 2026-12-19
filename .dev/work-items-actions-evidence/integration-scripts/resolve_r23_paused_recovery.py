#!/usr/bin/env python3
"""Resolve R23 commit bc08d1d3 in tickets/work_items_record.rs on top of the live-writer
rule: keep HEAD's two `journal_recovery_blocked` lines, then take the incoming side (the
`paused_recovery` form of the waiting-for-writer bookkeeping) in full.

Usage: resolve_r23_paused_recovery.py <path>
"""
import re
import sys

path = sys.argv[1]
text = open(path).read()
CONFLICT = re.compile(r'<<<<<<< [^\n]*\n(?P<ours>.*?)=======\n(?P<theirs>.*?)>>>>>>> [^\n]*\n', re.S)
matches = list(CONFLICT.finditer(text))
assert len(matches) == 1, len(matches)
m = matches[0]
ours, theirs = m.group('ours'), m.group('theirs')
keep = [line for line in ours.split('\n') if 'journal_recovery_blocked' in line]
assert len(keep) == 2, keep
rest = [line for line in ours.split('\n') if line and 'journal_recovery_blocked' not in line]
assert all('interrupted' in line or 'waiting_for_writer' in line for line in rest), rest
assert 'paused_recovery.insert' in theirs and 'journal_recovery_blocked' not in theirs
text = text[:m.start()] + '\n'.join(keep) + '\n' + theirs + text[m.end():]
assert '<<<<<<<' not in text
open(path, 'w').write(text)
print(f'{path}: kept the live-writer lines and took the paused-recovery form')
