"""Protect the verified seed paths of a qualification-only Linux disk cache."""

import errno
import fcntl
from pathlib import Path
import re
import struct

from desktop_build_isolation import read_regular, regular_file
from desktop_cache_transfer import MAX_COUNT, MAX_OBJECT, require, sha256

# Native x86_64 Linux UAPI (linux/fsverity.h); SHA-256 Merkle tree.
ENABLE_VERITY = 0x40806685
MEASURE_VERITY = 0xC0046686


class VerityUnsupported(ValueError):
    pass


def _measure(cache, suffix):
    args = struct.pack("<IIIIQIIQ11Q", 1, 1, 4096, 0, 0, 0, 0, 0, *([0] * 11))
    with regular_file(cache, suffix, MAX_OBJECT) as file:
        try:
            fcntl.ioctl(file, ENABLE_VERITY, args)
        except OSError as error:
            if error.errno in (errno.ENOTTY, errno.EOPNOTSUPP, errno.ENOSYS):
                raise VerityUnsupported("fs-verity unavailable on this cache filesystem") from error
            if error.errno != errno.EEXIST:
                raise
        measured = bytearray(struct.pack("<HH32s", 0, 32, b""))
        fcntl.ioctl(file, MEASURE_VERITY, measured, True)
    algorithm, size, _digest = struct.unpack("<HH32s", measured)
    require((algorithm, size) == (1, 32), "unexpected fs-verity measurement")


def protect_seed(cache, expected):
    """Return bind mounts in parent-first order for a fresh imported cache.

    `cache` stays controller-owned until admission. The complete mount plan
    must be applied inside the existing unprivileged sandbox in the returned
    order; the runner must independently prove it preserves nested mounts.
    Never fall back to mounting the cache unprotected. Verity preserves data
    while allowing the sccache LRU's timestamp changes, and mountpoints pin
    names that might otherwise be replaced by renames.
    """
    cache = Path(cache)
    require(cache.is_dir() and not cache.is_symlink(), "invalid seed root")
    require(isinstance(expected, dict) and 0 < len(expected) <= MAX_COUNT, "invalid seed inventory")
    rows = {}
    for key, digest in expected.items():
        require(isinstance(key, str) and re.fullmatch(r"[0-9a-f]{64}", key)
                and isinstance(digest, str) and re.fullmatch(r"[0-9a-f]{64}", digest), "invalid seed identity")
        rows[f"{key[0]}/{key[1]}/{key}"] = digest
    files = set()
    for index, entry in enumerate(cache.rglob("*")):
        require(index < MAX_COUNT * 3 and not entry.is_symlink()
                and (entry.is_dir() or entry.is_file()), "invalid seed entry")
        if entry.is_file():
            files.add(entry.relative_to(cache).as_posix())
    require(files == rows.keys(), "unexpected seed set")
    for suffix, digest in rows.items():
        require(sha256(read_regular(cache, suffix, limit=MAX_OBJECT)) == digest, "seed bytes mismatch")
    mounts = {cache: "/cache"}
    for suffix, digest in sorted(rows.items()):
        _measure(cache, suffix)
        require(sha256(read_regular(cache, suffix, limit=MAX_OBJECT)) == digest, "sealed seed bytes mismatch")
        for directory in reversed((cache / suffix).parents):
            if directory != cache and directory.is_relative_to(cache):
                mounts[directory] = f"/cache/{directory.relative_to(cache).as_posix()}"
        mounts[cache / suffix] = f"/cache/{suffix}"
    return mounts
