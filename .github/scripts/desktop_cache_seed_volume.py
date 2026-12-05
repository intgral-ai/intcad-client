"""Create the hosted runner's ephemeral, verity-capable seed filesystem."""

from contextlib import contextmanager
import json
import os
import re
import subprocess

from desktop_cache_transfer import require

VOLUME_BYTES = 64 * 1024 * 1024
HOST_ENV = {"PATH": "/usr/bin:/bin", "LC_ALL": "C"}
SUDO = ("/usr/bin/sudo", "-n", "--")


def _run(*argv):
    return subprocess.run(argv, env=HOST_ENV, check=True, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, timeout=30).stdout


def _verify_mount(path, image):
    mounts = json.loads(_run("/usr/bin/findmnt", "--json", "--mountpoint", str(path),
                             "--output", "TARGET,SOURCE,FSTYPE,OPTIONS")).get("filesystems")
    require(isinstance(mounts, list) and len(mounts) == 1, "missing unique seed mount")
    mount, = mounts
    source = mount.get("source", "")
    require(mount.get("target") == str(path) and mount.get("fstype") == "ext4"
            and re.fullmatch(r"/dev/loop[0-9]+", source)
            and {"rw", "nodev", "nosuid", "noexec"} <= set(mount.get("options", "").split(",")),
            "wrong seed volume mount or flags")
    loop = json.loads(_run(*SUDO, "/usr/sbin/losetup", "--list", "--json", "--output",
                           "NAME,BACK-FILE", source)).get("loopdevices")
    require(loop == [{"name": source, "back-file": str(image)}], "wrong seed volume backing file")


@contextmanager
def seed_volume(scratch):
    require(scratch.resolve() == scratch and scratch.is_dir() and scratch.stat().st_uid == os.getuid()
            and scratch.stat().st_mode & 0o022 == 0, "seed volume needs controller-owned scratch")
    path = scratch / "volume"
    image = scratch / "seed.ext4"
    path.mkdir(mode=0o700)
    # Exclusive regular file; mkfs never receives a device node.
    with image.open("xb") as stream:
        os.fchmod(stream.fileno(), 0o600)
        stream.truncate(VOLUME_BYTES)
    _run("/usr/sbin/mkfs.ext4", "-q", "-F", "-m", "0", "-O", "verity", str(image))
    _run(*SUDO, "/usr/bin/mount", "-t", "ext4", "-o", "loop,nodev,nosuid,noexec", str(image), str(path))
    try:
        _verify_mount(path, image)
        seeds = path / "seeds"
        _run(*SUDO, "/usr/bin/install", "-d", "-m", "0711", "-o", str(os.getuid()), "-g", str(os.getgid()),
             str(seeds))
        yield seeds
    finally:
        # A fresh private directory was mounted by this process. Never detach
        # it lazily or force removal; leave the owned image on cleanup failure.
        _run(*SUDO, "/usr/bin/umount", "--", str(path))
        image.unlink()
        path.rmdir()
