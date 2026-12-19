#!/usr/bin/env python3
"""Resolve the one conflict in tickets/work_items_record.rs between the live-writer rule
(main line: `journal_recovery_blocked`) and "recovery waits for a writer" (R23): both read
the same `presence`; keep HEAD's lines and append R23's lines that follow its `presence`.

Usage: resolve_r23_recovery_presence.py <path>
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
marker = '    let presence = Lock::presence(git);\n'
assert ours.count(marker) == 1 and theirs.count(marker) == 1
assert 'journal_recovery_blocked' in ours and 'journal_recovery_blocked' not in theirs
tail = theirs.split(marker, 1)[1]
assert tail.lstrip().startswith('let interrupted'), tail[:80]
text = text[:m.start()] + ours + tail + text[m.end():]
assert '<<<<<<<' not in text
open(path, 'w').write(text)
print(f'{path}: kept the live-writer lines and appended {tail.count(chr(10))} R23 line(s)')
