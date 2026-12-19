#!/usr/bin/env python3
"""Resolve the page-source conflicts of R23 commit 26e64fcd on top of the owner flag.

Rule: a control is disabled when the shared slot is owned OR the panel is read-only;
both host facts stay in the state type; the write context takes R23's value
(`!state.ticketPanelReadOnly`) inside HEAD's owner provider.

Usage: resolve_r23_page.py <assistant-web/src directory>
"""
import re
import sys
from pathlib import Path

src = Path(sys.argv[1])
CONFLICT = re.compile(r'<<<<<<< [^\n]*\n(?P<ours>.*?)=======\n(?P<theirs>.*?)>>>>>>> [^\n]*\n', re.S)


def resolve(path, chooser, expected):
    text = path.read_text()
    found = []

    def replace(match):
        found.append(match)
        return chooser(len(found) - 1, match.group('ours'), match.group('theirs'))

    out = CONFLICT.sub(replace, text)
    assert len(found) == expected, (path, len(found))
    assert '<<<<<<<' not in out and '>>>>>>>' not in out
    path.write_text(out)
    print(f'{path}: {expected} conflict(s) resolved')
    return out


resolve(src / 'host.ts', lambda i, ours, theirs: ours + theirs, 1)


def identity(i, ours, theirs):
    if i == 0:
        assert 'WorkItemsOwned' in ours and 'WorkItemsCanWrite' in theirs
        return "import { WorkItemsCanWrite, WorkItemsOwned } from './ErrorNotice';\n"
    assert 'disabled={owned}' in ours and 'disabled={!useContext(WorkItemsCanWrite)}' in theirs
    return ours.replace('disabled={owned}', 'disabled={owned || !canWrite}')


path = src / 'tickets' / 'GitIdentity.tsx'
text = resolve(path, identity, 2)
duplicate = "import { useContext } from 'react';\n"
assert text.count(duplicate) == 2
text = text.replace(duplicate, '', 1)
anchor = '  const owned = useContext(WorkItemsOwned);\n'
assert text.count(anchor) == 1
text = text.replace(anchor, anchor + '  const canWrite = useContext(WorkItemsCanWrite);\n')
path.write_text(text)


def setup_button(ours, theirs):
    assert 'disabled={state.workItemsOwned}' in ours and 'disabled={state.ticketPanelReadOnly}' in theirs
    return ours.replace('disabled={state.workItemsOwned}', 'disabled={state.workItemsOwned || state.ticketPanelReadOnly}')


def view(i, ours, theirs):
    if i == 0:
        assert 'value={state.workItemsCanComment === true}' in ours and 'value={!state.ticketPanelReadOnly}' in theirs
        return ours.replace('value={state.workItemsCanComment === true}', 'value={!state.ticketPanelReadOnly}')
    return setup_button(ours, theirs)


resolve(src / 'tickets' / 'View.tsx', view, 2)
resolve(src / 'tickets' / 'WorkItemsView.tsx', lambda i, ours, theirs: setup_button(ours, theirs), 1)
