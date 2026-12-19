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


def seed_volume_parent(scratch):
    return scratch / "volume" / "seeds"


def _run(*argv, timeout=30):
    return subprocess.run(argv, env=HOST_ENV, check=True, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, timeout=timeout).stdout


def _owned_mount(path, image, *, allow_absent=False):
    try:
        raw = _run("/usr/bin/findmnt", "--json", "--mountpoint", str(path),
                   "--output", "TARGET,SOURCE,FSTYPE,OPTIONS")
    except subprocess.CalledProcessError as error:
        if allow_absent and error.returncode == 1 and not error.stdout and not error.stderr:
            return None
        raise
    mounts = json.loads(raw).get("filesystems")
    require(isinstance(mounts, list) and len(mounts) == 1, "missing unique seed mount")
    mount, = mounts
    source = mount.get("source", "")
    require(mount.get("target") == str(path) and re.fullmatch(r"/dev/loop[0-9]+", source),
            "wrong seed volume mount")
    loop = json.loads(_run(*SUDO, "/usr/sbin/losetup", "--list", "--json", "--output",
                           "NAME,BACK-FILE", source)).get("loopdevices")
    require(loop == [{"name": source, "back-file": str(image)}], "wrong seed volume backing file")
    return mount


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
    try:
        _run("/usr/sbin/mkfs.ext4", "-q", "-F", "-m", "0", "-O", "verity", str(image))
        # Wait for the privileged mount command itself. A Python timeout
        # would kill only sudo and could let its child mount after cleanup.
        # The disposable workflow job provides the outer time limit.
        _run(*SUDO, "/usr/bin/mount", "-t", "ext4", "-o", "loop,nodev,nosuid,noexec", str(image), str(path),
             timeout=None)
        mount = _owned_mount(path, image)
        require(mount.get("fstype") == "ext4"
                and {"rw", "nodev", "nosuid", "noexec"} <= set(mount.get("options", "").split(",")),
                "wrong seed volume filesystem or flags")
        seeds = seed_volume_parent(scratch)
        _run(*SUDO, "/usr/bin/install", "-d", "-m", "0711", "-o", str(os.getuid()), "-g", str(os.getgid()),
             str(seeds), timeout=None)
        yield seeds
    finally:
        # A finished mount utility can fail after mounting the
        # image. Re-check identity rather than inferring it from exit status.
        if _owned_mount(path, image, allow_absent=True) is not None:
            _run(*SUDO, "/usr/bin/umount", "--", str(path), timeout=None)
        image.unlink()
        path.rmdir()
