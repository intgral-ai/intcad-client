#!/usr/bin/env python3
"""Adapt R26's project-layer fixture (written before the owned-test-folder change) to the
main line: `scratch_project` returns the folder guard, so `record_item_checkout` returns it
too, its three callers keep it alive in `_parent`, and their manual removals go.

Usage: adapt_r26_fixture.py <path-to-action.rs>
"""
import sys

path = sys.argv[1]
s = open(path).read()
old_sig = 'fn record_item_checkout(label: &str) -> (PathBuf, PathBuf, super::super::WorkItems, super::super::Created) {'
new_sig = 'fn record_item_checkout(label: &str) -> (crate::work_items::test_support::Temp, PathBuf, super::super::WorkItems, super::super::Created) {'
assert s.count(old_sig) == 1
s = s.replace(old_sig, new_sig)
start = s.index(new_sig)
head, tail = s[:start], s[start:]
call = 'let (parent, design, store, item) = record_item_checkout('
assert tail.count(call) == 3
tail = tail.replace(call, 'let (_parent, design, store, item) = record_item_checkout(')
drop = '        std::fs::remove_dir_all(parent).unwrap();\n'
assert tail.count(drop) == 3, tail.count(drop)
tail = tail.replace(drop, '')
open(path, 'w').write(head + tail)
print('adapted record_item_checkout and its three callers')
