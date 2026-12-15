"""Skip a test that needs the pinned cache SDK, or fail it when the SDK is required.

The STS and copy-runner tests build their requests with the botocore that
cache-copy-requirements.txt pins. On a host without it they skip and say so.
The control-tests job installs the hash-locked SDK and sets
``INTCAD_REQUIRE_PINNED_SDK=1``. There a missing SDK, or any other version,
fails the test, so a failed install cannot pass as a run of skipped tests.
Any value other than unset, empty, ``0`` or ``1`` fails the test too.
"""

import functools
import importlib.util
import os
from pathlib import Path
import re
import sys
import unittest

FLAG = "INTCAD_REQUIRE_PINNED_SDK"
REQUIREMENTS = Path(__file__).resolve().parent / "cache-copy-requirements.txt"


def pinned_version():
    match = re.search(r"^botocore==(\S+) ", REQUIREMENTS.read_text(encoding="utf-8"), re.MULTILINE)
    if match is None:
        raise AssertionError(f"{REQUIREMENTS.name} pins no botocore")
    return match.group(1)


def required():
    """Return whether a missing or other SDK is a failure."""
    value = os.environ.get(FLAG, "")
    if value not in ("", "0", "1"):
        raise AssertionError(f"{FLAG} must be 0 or 1, not {value!r}")
    return value == "1"


def installed_version():
    """Return the importable botocore's version, or None without one."""
    if importlib.util.find_spec("botocore") is None:
        return None
    return getattr(sys.modules.get("botocore") or importlib.import_module("botocore"),
                   "__version__", None)


def needs_sdk(reason):
    """Decorate a test that needs the SDK; decided when the test runs."""
    def decorate(test):
        @functools.wraps(test)
        def run(*args, **kwargs):
            version = installed_version()
            if required():
                if version != pinned_version():
                    raise AssertionError(
                        f"{reason}: found botocore {version}, not the pinned botocore "
                        f"{pinned_version()} ({FLAG}=1)")
            elif version is None:
                raise unittest.SkipTest(reason)
            return test(*args, **kwargs)
        return run
    return decorate
