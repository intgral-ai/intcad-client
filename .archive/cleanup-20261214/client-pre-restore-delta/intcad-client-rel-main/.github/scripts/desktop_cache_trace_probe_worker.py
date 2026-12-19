"""Trusted synthetic process mounted read-only into the capability probe."""

import errno
import hashlib
import json
import os
from pathlib import Path
import socket
import sys


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def must_fail(action, expected):
    try:
        action()
    except OSError as error:
        require(error.errno in expected, "wrong cause of seed protection failure")
    else:
        raise RuntimeError("sealed seed mutation unexpectedly succeeded")


def positive_rename(directory, is_directory):
    source, target = directory / "rename-control-before", directory / "rename-control-after"
    if is_directory:
        source.mkdir()
    else:
        source.write_bytes(b"unsealed")
    source.rename(target)
    if is_directory:
        target.rmdir()
    else:
        target.unlink()


def worker(key, digest):
    seed = Path("/cache", key[0], key[1], key)
    require(hashlib.sha256(seed.read_bytes()).hexdigest() == digest, "wrong seeded bytes")
    before = seed.stat().st_mtime_ns
    # Stock sccache passes explicit timestamps, which require ownership.
    os.utime(seed, ns=(before + 1_000_000, before + 1_000_000))
    require(seed.stat().st_mtime_ns == before + 1_000_000, "seed LRU timestamp could not change")
    try:
        os.utime(seed.parent, ns=(before + 2_000_000, before + 2_000_000))
    except OSError as error:
        require(error.errno == errno.EPERM, "wrong cause of controller-owned timestamp refusal")
    else:
        raise RuntimeError("non-owner timestamp update unexpectedly succeeded")
    for level, parent in enumerate(seed.parents[:3]):
        positive_rename(parent, is_directory=level > 0)
    for action in (lambda: seed.write_bytes(b"wrong"), lambda: os.truncate(seed, 0)):
        must_fail(action, (errno.EPERM,))
    for entry in (seed, seed.parent, seed.parent.parent):
        must_fail(lambda: entry.rename(entry.with_name("other")), (errno.EBUSY, errno.EXDEV))
    require(hashlib.sha256(seed.read_bytes()).hexdigest() == digest, "sealed seed changed")
    names = ("/tmp/cache-hit.sock", "/tmp/cache-new.sock")
    children = []
    for index, name in enumerate(names):
        payload = bytes([index])
        with socket.socket(socket.AF_UNIX) as server:
            server.settimeout(5)
            server.bind(name)
            server.listen(1)
            child = os.fork()
            if child == 0:
                server.close()
                with socket.socket(socket.AF_UNIX) as client:
                    client.settimeout(5)
                    client.connect(name)
                    client.sendall(payload)
                    require(client.recv(1) == payload, "wrong socket response")
                os._exit(0)
            children.append(child)
            stream, _ = server.accept()
            with stream:
                stream.settimeout(5)
                require(stream.recv(1) == payload, "socket reached the wrong lane")
                stream.sendall(payload)
            require(os.waitpid(child, 0) == (child, 0), "socket child failed")
    print(json.dumps({"seed": "unchanged", "negative_controls": 6, "positive_controls": 3,
                      "socket_child_pids": children}))


if __name__ == "__main__":
    worker(*sys.argv[1:])
