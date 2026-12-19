#!/usr/bin/env python3
"""Resolve the page-state conflict between the owner flag (R17b round 2) and the
read-only flag (R23) in tickets.rs: keep both, R23's writer-derived comment rule and
account entry, and leave `workItemsRecord` to the later assignment HEAD introduced.

Usage: resolve_r23_tickets_state.py <path-to-tickets.rs>
"""
import re
import sys

path = sys.argv[1]
text = open(path).read()
merged = '''            "ticketPanelReadOnly": read_only,
            "workItemsCanComment": !read_only && app.tickets.host.enabled && work_items_record::readable_checkout(app).is_some(),
            "workItemsAccountEntry": account_entry,
            "workItemsOwned": owner_reason.is_some(),
            "workItemsOwnerReason": owner_reason,
'''
pattern = re.compile(
    r'<<<<<<< [^\n]*\n(?P<ours>.*?)=======\n(?P<theirs>.*?)>>>>>>> [^\n]*\n', re.S)
matches = list(pattern.finditer(text))
assert len(matches) == 1, len(matches)
m = matches[0]
assert '"workItemsOwned": owner_reason.is_some()' in m.group('ours')
assert '"ticketPanelReadOnly": read_only' in m.group('theirs')
text = text[:m.start()] + merged + text[m.end():]
assert '<<<<<<<' not in text
open(path, 'w').write(text)
print(f'{path}: merged owner and read-only page state')
