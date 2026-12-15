"""Skip a test that needs a real pinned program, or fail it when one is required.

On a host without the exact pinned packaging programs, the tests that run them
skip and say which bytes they need. A job that installs the locked tools sets
``INTCAD_REQUIRE_REAL_TOOLS=1``. There a missing program fails the test, so a
broken install cannot pass as a run of skipped tests. Any other value than
unset, empty, ``0`` or ``1`` fails the test too.
"""

import os
import unittest

FLAG = "INTCAD_REQUIRE_REAL_TOOLS"


def required():
    """Return whether a missing real program is a failure."""
    value = os.environ.get(FLAG, "")
    if value not in ("", "0", "1"):
        raise AssertionError(f"{FLAG} must be 0 or 1, not {value!r}")
    return value == "1"


def missing(reason):
    """Skip the running test with ``reason``, or fail it under the flag."""
    if required():
        raise AssertionError(f"{reason} ({FLAG}=1 requires the real tools)")
    raise unittest.SkipTest(reason)
