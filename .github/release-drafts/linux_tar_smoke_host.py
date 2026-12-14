"""Fail-closed host check and pinned provisioning for the tar smoke job.

The tar smoke runs on the GitHub-hosted ``ubuntu-22.04`` runner. Nothing about
that host is taken on trust: ``facts`` measures it and refuses anything that is
not the hosted Jammy x86-64 image with the pinned Bubblewrap bytes and working
unprivileged user namespaces. The smoke controller calls ``facts`` itself,
immediately before it installs or runs anything, and records the result in the
private smoke evidence. No file or step output carries these facts between
steps.

``provision`` is the only mode that changes the host. It runs before the
token-bearing intake, with no token, candidate file or artifact:

* Bubblewrap is installed only when the host has none, and only from one
  ``.deb`` whose dated snapshot URL, size and SHA-256 are pinned below. The
  bytes are verified before any privileged command. A host that already has
  a different Bubblewrap is refused: this step never downgrades, upgrades or
  replaces the image's own build, and the launcher's fixed ``/usr/bin/bwrap``
  path leaves no private location to install a second one.
* The shared libraries the installed desktop binaries load are installed from
  the Ubuntu Jammy archive through an explicit source list, as the reviewed
  build lane does. Their versions are measured afterwards and recorded; they
  are signed by the archive, not digest-pinned here.

The pins live in this file, in the same repository as the workflow. They are
protected by the protected default branch, review and the workflow revision
that the control checkout is bound to, not by a separate system.
"""

import argparse
import hashlib
import os
from pathlib import Path
import platform
import re
import stat
import subprocess
import sys
import tempfile
import urllib.request


LABEL = "ubuntu-22.04"
IMAGE_OS = "ubuntu22"
IMAGE_VERSION = re.compile(r"[0-9A-Za-z][0-9A-Za-z.+_-]{0,63}")
GLIBC = "glibc 2.35"
PYTHON = "/usr/bin/python3"
BWRAP = "/usr/bin/bwrap"
SANDBOX_UID = "65532"

# bubblewrap 0.6.1-1ubuntu0.3 for amd64, as indexed by both jammy-updates and
# jammy-security. The binary digest is of usr/bin/bwrap inside that archive.
# The URL is the dated Ubuntu snapshot, which keeps serving this file after the
# archive pool drops a superseded version.
BWRAP_PACKAGE = "bubblewrap"
BWRAP_VERSION = "0.6.1-1ubuntu0.3"
BWRAP_DEB_URL = (
    "https://snapshot.ubuntu.com/ubuntu/20261201T000000Z/pool/main/b/bubblewrap/"
    "bubblewrap_0.6.1-1ubuntu0.3_amd64.deb"
)
BWRAP_DEB_SHA256 = (
    "sha256:706763714e5d19fc7ab2572a6418506e3a4a5d5960e99309707b58117e6b40cb"
)
BWRAP_DEB_BYTES = 46314
BWRAP_SHA256 = (
    "sha256:bf6cf3d4456665f5d80c14eb79a76e0ce87b39a0883e614a161658b4ec33492c"
)
BWRAP_BYTES = 72160

# Runtime counterparts of the development libraries the reviewed build lane
# installs (desktop_build_run.APT_PACKAGES). This list is derived from that
# build list, not from the candidate's measured loader output; a library the
# binaries need and this list lacks makes the sandboxed version check fail.
RUNTIME_LIBRARIES = (
    "libasound2", "libudev1", "libxkbcommon0", "libxkbcommon-x11-0",
    "libgtk-3-0", "libwebkit2gtk-4.1-0", "libsoup-3.0-0",
    "libx11-6", "libxcursor1", "libxi6", "libxrandr2", "libxrender1",
    "libxext6", "libxcb1", "libwayland-client0", "libegl1", "libvulkan1",
    "libdbus-1-3", "libssl3", "zlib1g",
)
JAMMY_SOURCES = (
    "deb https://archive.ubuntu.com/ubuntu jammy main universe\n"
    "deb https://archive.ubuntu.com/ubuntu jammy-updates main universe\n"
    "deb https://security.ubuntu.com/ubuntu jammy-security main universe\n"
)
MAX_MEASURED_BYTES = 64 * 1024 * 1024
COMMAND_ENVIRONMENT = {"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"}


class Refused(RuntimeError):
    """The host is not the measured runner the tar smoke is defined for."""


def _require(condition, message):
    if not condition:
        raise Refused(message)


def _os_release():
    return platform.freedesktop_os_release()


def _machine():
    return platform.machine()


def _glibc():
    return os.confstr("CS_GNU_LIBC_VERSION")


def _kernel():
    return os.uname().release


def _installed_version(name):
    """Return the version of a fully installed dpkg package, else None."""
    try:
        result = subprocess.run(
            ["/usr/bin/dpkg-query", "-W",
             "-f=${db:Status-Abbrev}\t${Version}", name],
            cwd="/", env=COMMAND_ENVIRONMENT, stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=30,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    if result.returncode != 0:
        return None
    status, _, version = result.stdout.decode("utf-8", "replace").partition("\t")
    return version if status.strip() == "ii" and version else None


def _measure(path):
    """Hash one executable through its symlinks and report who can change it."""
    try:
        resolved = os.path.realpath(path, strict=True)
        with open(resolved, "rb") as stream:
            info = os.fstat(stream.fileno())
            _require(stat.S_ISREG(info.st_mode), f"{path} is not a regular file")
            _require(info.st_size <= MAX_MEASURED_BYTES, f"{path} is too large")
            digest = hashlib.sha256()
            size = 0
            for block in iter(lambda: stream.read(1024 * 1024), b""):
                size += len(block)
                digest.update(block)
    except OSError:
        raise Refused(f"{path} is missing") from None
    _require(size == info.st_size, f"{path} changed while it was measured")
    return {
        "sha256": "sha256:" + digest.hexdigest(), "bytes": size,
        "mode": stat.S_IMODE(info.st_mode), "uid": info.st_uid,
        "gid": info.st_gid,
    }


def _present(path):
    return os.path.lexists(path)


def _root_owned_executable(record):
    # Root-owned, not writable by anyone else and without setuid or setgid: a
    # setuid Bubblewrap would not use the unprivileged user namespace path.
    return (record["uid"] == 0 and record["gid"] == 0
            and record["mode"] & 0o111 and not record["mode"] & 0o6022)


def _user_namespace_probe():
    """Start the pinned Bubblewrap with the launcher's namespace options."""
    command = [
        BWRAP, "--unshare-all", "--unshare-user", "--unshare-cgroup",
        "--uid", SANDBOX_UID, "--gid", SANDBOX_UID, "--cap-drop", "ALL",
        "--as-pid-1", "--die-with-parent", "--new-session", "--clearenv",
        "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp",
    ]
    for path in ("/bin", "/lib", "/lib64", "/usr/bin", "/usr/lib"):
        command.extend(("--ro-bind", path, path))
    command.extend(("--chdir", "/", "--", "/usr/bin/true"))
    try:
        result = subprocess.run(
            command, cwd="/", env=COMMAND_ENVIRONMENT,
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL, timeout=30,
        )
    except (OSError, subprocess.TimeoutExpired):
        raise Refused(
            "unprivileged user namespaces are unavailable to Bubblewrap",
        ) from None
    _require(result.returncode == 0,
             "unprivileged user namespaces are unavailable to Bubblewrap")


def _runner_identity(environ):
    for name, expected in (
            ("RUNNER_OS", "Linux"), ("RUNNER_ARCH", "X64"),
            ("RUNNER_ENVIRONMENT", "github-hosted"), ("ImageOS", IMAGE_OS),
    ):
        _require(environ.get(name) == expected, f"unexpected {name}")
    version = environ.get("ImageVersion")
    _require(type(version) is str and IMAGE_VERSION.fullmatch(version),
             "missing runner image version")
    release = _os_release()
    _require(release.get("ID") == "ubuntu" and release.get("VERSION_ID") == "22.04",
             "expected Ubuntu 22.04")
    _require(_machine() == "x86_64", "expected an x86_64 userland")
    _require(_glibc() == GLIBC, "unexpected glibc")
    return {
        "label": LABEL, "environment": "github-hosted", "arch": "x86_64",
        "imageOs": IMAGE_OS, "imageVersion": version,
        "os": {"id": "ubuntu", "versionId": "22.04"},
        "kernel": _kernel(), "glibc": GLIBC,
    }


def _pinned_sandbox_present():
    if _installed_version(BWRAP_PACKAGE) != BWRAP_VERSION:
        return False
    try:
        record = _measure(BWRAP)
    except Refused:
        return False
    return (record["sha256"] == BWRAP_SHA256 and record["bytes"] == BWRAP_BYTES
            and bool(_root_owned_executable(record)))


def _sandbox_absent():
    """No Bubblewrap at all, as opposed to one that differs from the pin."""
    return (_installed_version(BWRAP_PACKAGE) is None
            and not _present(BWRAP))


def facts(environ=None):
    """Measure the host; refuse anything but the pinned hosted Jammy runner."""
    environ = os.environ if environ is None else environ
    record = _runner_identity(environ)
    python = _measure(PYTHON)
    _require(_root_owned_executable(python),
             "the system interpreter is not a root-owned executable")
    _require(_pinned_sandbox_present(),
             "Bubblewrap is not the pinned Jammy build")
    libraries = {}
    for name in RUNTIME_LIBRARIES:
        version = _installed_version(name)
        _require(version, f"runtime library is not installed: {name}")
        libraries[name] = version
    _user_namespace_probe()
    record.update({
        "python": {"path": PYTHON, "sha256": python["sha256"]},
        "bubblewrap": {
            "path": BWRAP, "version": BWRAP_VERSION, "sha256": BWRAP_SHA256,
        },
        "userNamespaces": "PASS",
        "libraries": libraries,
    })
    return record


def _fetch(url, limit):
    with urllib.request.urlopen(url, timeout=60) as response:
        return response.read(limit + 1)


def _run(argv):
    subprocess.run(
        argv, cwd="/", env=COMMAND_ENVIRONMENT, stdin=subprocess.DEVNULL,
        check=True, timeout=600,
    )


def provision(environ=None):
    """Install the pinned sandbox and runtime libraries, then measure the host."""
    environ = os.environ if environ is None else environ
    _runner_identity(environ)
    runner_temp = environ.get("RUNNER_TEMP")
    _require(type(runner_temp) is str and os.path.isabs(runner_temp)
             and os.path.isdir(runner_temp), "invalid RUNNER_TEMP")
    with tempfile.TemporaryDirectory(
            dir=runner_temp, prefix="intcad-tar-smoke-host-",
    ) as scratch:
        scratch = Path(scratch)
        try:
            if not _pinned_sandbox_present():
                _require(
                    _sandbox_absent(),
                    "the runner image already has a different Bubblewrap, "
                    "which will not be replaced: installed "
                    f"{_installed_version(BWRAP_PACKAGE) or 'none'}, "
                    f"pinned {BWRAP_VERSION}",
                )
                raw = _fetch(BWRAP_DEB_URL, BWRAP_DEB_BYTES)
                _require(
                    len(raw) == BWRAP_DEB_BYTES
                    and "sha256:" + hashlib.sha256(raw).hexdigest()
                    == BWRAP_DEB_SHA256,
                    "Bubblewrap download does not match the pinned digest",
                )
                deb = scratch / "bubblewrap.deb"
                deb.write_bytes(raw)
                _run(["sudo", "-n", "dpkg", "--install", str(deb)])
            sources = scratch / "jammy.list"
            sources.write_text(JAMMY_SOURCES, encoding="utf-8")
            apt = ["sudo", "-n", "apt-get",
                   "-o", f"Dir::Etc::sourcelist={sources}",
                   "-o", "Dir::Etc::sourceparts=-", "-o", "Acquire::Retries=3"]
            _run([*apt, "-o", "APT::Update::Error-Mode=any", "update"])
            _run([*apt, "install", "-y", "--no-install-recommends",
                  *RUNTIME_LIBRARIES])
        except Refused:
            raise
        except Exception:
            raise Refused("host provisioning failed") from None
    return facts(environ)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("provision", "check"))
    arguments = parser.parse_args(argv)
    try:
        record = provision() if arguments.mode == "provision" else facts()
    except Refused as error:
        print(f"Tar smoke host refused: {error}", file=sys.stderr)
        return 1
    except Exception:
        print("Tar smoke host refused.", file=sys.stderr)
        return 1
    print(
        "PASS: hosted Jammy runner measured: image "
        f"{record['imageOs']} {record['imageVersion']}, Bubblewrap "
        f"{record['bubblewrap']['version']}, user namespaces available."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
