#!/usr/bin/env python3
"""Both sides added a test at the same place and the conflict cut both bodies before their
three closing braces. Keep both: HEAD's body, its closing braces, then THEIRS' body (which the
common tail after the conflict closes).

Usage: resolve_both_tests.py <file>
"""
import re
import sys

path = sys.argv[1]
text = open(path).read()
m = re.search(r"<<<<<<< [^\n]*\n(.*?)=======\n(.*?)>>>>>>> [^\n]*\n", text, flags=re.S)
assert m and len(re.findall(r"^<<<<<<< ", text, flags=re.M)) == 1
tail = text[m.end():m.end() + 20]
assert tail.startswith("        }\n    }\n}\n"), repr(tail)
merged = m.group(1) + "        }\n    }\n}\n\n#[test]\n" + m.group(2)
text = text[:m.start()] + merged + text[m.end():]
assert "<<<<<<<" not in text
open(path, "w").write(text)
print("kept both tests")
