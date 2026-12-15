"""Producers for formats that consume the verified one-build Linux tar."""

import hashlib
import configparser
import argparse
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import tarfile
import tempfile
import time
import sys

import linux_tarball_workflow as intake
from linux_format_readback import (
    APP_METAINFO, copy_pinned_tool, release_epoch, verify_tar_members,
)
from make_linux_tarball import _measure, _regular, _snapshot
from native_package_readback import verify_installer_tree
from native_package_workflow import Reader, download


Refused = intake.Refused


def stage_for_format(kind, env, destination):
    """Recheck same-run intake and materialize exact tar bytes without execution."""
    intake._require(kind in {"arch", "flatpak"}, "invalid tar packaging format")
    intake._refuse_remote_credentials(env)
    context = intake._current_context(env)
    receipt, work = intake._load_intake(env, kind, context)
    tarball = receipt["tarball"]
    name = tarball["name"]
    intake._require(name == f"intcad-{intake.payload.PRODUCT_VERSION}-linux-x86_64.tar.gz",
                    "unexpected Linux release tar name")
    inventory = intake._install_tarball(work / "tar" / name, destination, name.removesuffix(".tar.gz"),
                                        expected_sha256=tarball["sha256"], expected_bytes=tarball["bytes"])
    return receipt, {row["path"]: {k: v for k, v in row.items() if k != "path"}
                     for row in inventory["files"]}


def verify_arch_payload(stream, expected):
    try:
        verify_tar_members(stream, expected)
    except ValueError as error:
        raise Refused(str(error)) from error


def produce_arch(stage, inventory, *, version, dependencies, zstd, zstd_digest, output):
    """Create an Arch package from the pinned tree without running makepkg or Cargo."""
    output = Path(output)
    intake._require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version)
                    and output.is_absolute() and not os.path.lexists(output),
                    "invalid Arch destination or version")
    intake._require(bool(dependencies) and len(dependencies) == len(set(dependencies)) and
                    all(re.fullmatch(r"[a-z0-9@_+.-]+(?:[<>=]{1,2}[a-zA-Z0-9:._+-]+)?", dep)
                        for dep in dependencies), "invalid Arch dependency list")
    try:
        with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
            work = Path(temporary)
            tool = copy_pinned_tool(zstd, work / "zstd", zstd_digest, executable=True)
            directories = {str(parent) for name in inventory for parent in PurePosixPath(name).parents} - {"."}
            tree = work / "verified"
            _snapshot(stage, tree, inventory, directories)
            total = sum(row["size"] for row in inventory.values())
            info = ("pkgname = intcad\npkgbase = intcad\n"
                    f"pkgver = {version}-1\npkgdesc = Intcad Desktop CAD and CLI\n"
                    f"size = {total}\narch = x86_64\n"
                    + "".join(f"depend = {dep}\n" for dep in dependencies)).encode()
            metadata = work / ".PKGINFO"
            metadata.write_bytes(info)
            metadata.chmod(0o644)
            expected = {"usr/" + name: row for name, row in inventory.items()}
            expected[".PKGINFO"] = {"size": len(info), "mode": "0644",
                                    "sha256": "sha256:" + hashlib.sha256(info).hexdigest()}
            source = work / "package.tar"
            with tarfile.open(source, mode="x", format=tarfile.PAX_FORMAT) as archive:
                for name, file in ((".PKGINFO", metadata),
                                   *((f"usr/{name}", tree / name) for name in sorted(inventory))):
                    item = archive.gettarinfo(str(file), arcname=name)
                    item.uid = item.gid = item.mtime = 0
                    item.uname = item.gname = "root"
                    with _regular(file) as raw:
                        archive.addfile(item, raw)
            packed = work / "package.pkg.tar.zst"
            decoded = work / "readback.tar"
            for args, destination in ((["-q", "-c", source], packed),
                                      (["-q", "-d", "-c", packed], decoded)):
                with destination.open("xb") as target:
                    subprocess.run([tool, *args], cwd=work, env={"LC_ALL": "C"},
                                   stdin=subprocess.DEVNULL, stdout=target, stderr=subprocess.DEVNULL,
                                   timeout=180, check=True)
            with _regular(decoded) as stream:
                verify_arch_payload(stream, expected)
            os.link(packed, output)
        return output
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        raise Refused("Arch package production or readback failed") from error


APP_ID = "ai.intgral.intcad"
FLATPAK_REF = f"app/{APP_ID}/x86_64/stable"
RUNTIME_REPO = "https://dl.flathub.org/repo/flathub.flatpakrepo"
# Seconds per command of produce_flatpak. The R1 rehearsal of the real 0.1.4
# tree (about 10,600 files, a 152 MB bundle; host load 13-17 on 16 cores)
# measured build-bundle at 205.8 s, over the old common 180 s, so it gets
# 900 s. The others keep 180 s, at least five times what R1 measured:
# build-finish 0.3 s, build-export 34.3 s, build-import-bundle 34.1 s,
# ostree checkout 3.5 s, rev-parse and init 0.1 s or less.
FLATPAK_COMMAND_TIMEOUT = 180
FLATPAK_BUNDLE_TIMEOUT = 900


def verify_flatpak_metadata(approved, final):
    """Require a bundle's metadata to grant exactly what the approved bytes grant.

    ``flatpak build-finish`` rewrites the metadata it is given and reorders
    its lists, and takes further permissions on its command line, so the
    bundle's metadata is compared with the pinned ``metadata`` file itself:
    the same groups and keys, the ``[Context]`` lists as sets without
    repeats, every other value exactly.
    """
    def read(raw):
        parsed = configparser.ConfigParser(interpolation=None, delimiters=("=",),
                                           comment_prefixes=("#",))
        parsed.optionxform = str
        parsed.read_string(raw.decode("utf-8"))
        groups = {name: dict(parsed[name]) for name in parsed.sections()}
        items = {}
        for key, value in groups.get("Context", {}).items():
            listed = value.split(";")
            intake._require(listed[-1] == "" and len(set(listed)) == len(listed),
                            "Flatpak permission list is malformed")
            items[key] = frozenset(listed[:-1])
        groups["Context"] = items
        return groups

    try:
        wanted, found = read(approved), read(final)
    except (configparser.Error, UnicodeError, AttributeError) as error:
        raise Refused("Flatpak metadata is unreadable") from error
    intake._require(bool(wanted["Context"]) and wanted == found,
                    "Flatpak bundle permissions differ from the approved metadata")


def fix_delta_time(path, commit, epoch, started, finished):
    """Replace the one clock reading in a bundle with the release time.

    A bundle is a static delta. ostree 2022.2 writes the time the delta was
    made into its superblock, big-endian, directly before the 32 bytes of the
    commit it leads to (ostree-repo-static-delta-compilation.c:1558), and has
    no option or variable to set it. Exactly one such time, read between
    ``started`` and ``finished``, must stand before ``commit``; it becomes
    ``epoch``. No checksum covers the superblock, and the caller imports and
    reads back the rewritten bundle.
    """
    target = bytes.fromhex(commit)
    with _regular(path) as stream:
        raw = bytearray(stream.read())
    places, at = [], raw.find(target)
    while at != -1:
        if at >= 8 and started - 1 <= int.from_bytes(raw[at - 8:at], "big") <= finished + 1:
            places.append(at - 8)
        at = raw.find(target, at + 1)
    intake._require(len(places) == 1, "Flatpak bundle does not hold exactly one delta time")
    raw[places[0]:places[0] + 8] = epoch.to_bytes(8, "big")
    path.write_bytes(raw)


# The approved extra tree of the Flatpak (its bundled Git): one plain tar in
# the kit, and its inventory in the approval. It is installed under /app beside
# the tarball's files, in these top-level folders only. Not lib/: /app/lib is on
# the loader path, so a library there could shadow the runtime's, and the
# tarball keeps the agent there.
EXTRA_MEMBER = "extra.tar"
EXTRA_FOLDERS = frozenset({"bin", "libexec", "share"})
# The one tarball folder below which the extra tree may add folders of its own.
EXTRA_SHARED_FOLDER = "share"
MAX_EXTRA_FILES = 1000
MAX_EXTRA_BYTES = 128 * 1024 * 1024
_EXTRA_PART = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+-]*")


def check_extra_inventory(files):
    """Refuse an extra-tree inventory outside the lane's rules; return it.

    Each entry is a relative path of plain name parts below one of
    ``EXTRA_FOLDERS`` with exactly its size, mode (0644 or 0755) and SHA-256,
    and no entry may be a folder of another.
    """
    intake._require(type(files) is dict and 0 < len(files) <= MAX_EXTRA_FILES,
                    "invalid extra tree inventory")
    for name, row in files.items():
        parts = name.split("/") if type(name) is str else []
        intake._require(
            len(parts) >= 2 and parts[0] in EXTRA_FOLDERS
            and all(_EXTRA_PART.fullmatch(part) for part in parts)
            and type(row) is dict and set(row) == {"size", "mode", "sha256"}
            and type(row["size"]) is int and 0 <= row["size"] <= MAX_EXTRA_BYTES
            and row["mode"] in ("0644", "0755") and intake._matches(intake.SHA, row["sha256"]),
            f"invalid extra tree entry {name!r}")
    folders = {str(parent) for name in files for parent in PurePosixPath(name).parents}
    intake._require(not folders & files.keys(), "an extra tree file is also a folder")
    intake._require(sum(row["size"] for row in files.values()) <= MAX_EXTRA_BYTES,
                    "extra tree exceeds its size limit")
    return files


def install_extra_tree(archive, destination, files):
    """Install the approved extra tree from its plain tar into the new ``destination``.

    The archive must hold exactly the inventory's files, once each, as regular
    members with owner 0, time 0, the approved mode, size and bytes; a folder,
    link or any other member is refused. Folders are made 0755.
    """
    check_extra_inventory(files)
    seen = set()
    try:
        destination = Path(destination)
        destination.mkdir(mode=0o755)
        destination.chmod(0o755)
        with _regular(archive) as stream, tarfile.open(fileobj=stream, mode="r:") as tar:
            for member in tar:
                name, row = member.name, files.get(member.name)
                intake._require(
                    row is not None and name not in seen and member.isreg()
                    and (member.uid, member.gid, member.mtime) == (0, 0, 0)
                    and member.mode == int(row["mode"], 8) and member.size == row["size"],
                    "extra tree archive differs from its approval")
                seen.add(name)
                path = destination.joinpath(*name.split("/"))
                for parent in reversed(path.relative_to(destination).parents[:-1]):
                    folder = destination / parent
                    if not folder.is_dir():
                        folder.mkdir(mode=0o755)
                        folder.chmod(0o755)
                with tar.extractfile(member) as source, path.open("xb") as target:
                    intake._require(_measure(source, target, row["size"])
                                    == (row["size"], row["sha256"]),
                                    "extra tree file differs from its approval")
                path.chmod(int(row["mode"], 8))
    except Refused:
        raise
    except (OSError, tarfile.TarError, ValueError, EOFError) as error:
        raise Refused("extra tree archive cannot be installed") from error
    intake._require(seen == files.keys(), "extra tree archive misses approved files")


def check_extra_placement(files, inventory):
    """Keep the extra tree out of the tarball's own files and folders.

    No extra file may replace a tarball file or folder, or sit below a
    tarball file. An extra file may sit directly in a folder the tarball
    provides (``bin/git`` beside ``bin/intcad``, a notice beside the
    tarball's notices), but may not open a folder of its own inside one
    (``bin/tools/x``, ``share/doc/intcad/git/x``). The one exception is
    ``share/`` itself, where other software keeps its data
    (``share/git-core``).
    """
    staged = {str(parent) for name in inventory for parent in PurePosixPath(name).parents}
    staged.discard(".")
    folders = {str(parent) for name in files for parent in PurePosixPath(name).parents}
    folders.discard(".")
    intake._require(not files.keys() & inventory.keys() and not files.keys() & staged
                    and not inventory.keys() & folders,
                    "extra tree overlaps the tarball's files")
    for name in files:
        parents = PurePosixPath(name).parents
        deepest = next((str(parent) for parent in parents if str(parent) in staged), None)
        intake._require(
            deepest is None or deepest == EXTRA_SHARED_FOLDER
            or str(PurePosixPath(name).parent) == deepest,
            f"extra tree file {name!r} nests in the tarball's folder {deepest!r}")


def _add_extra(root, files_dir, files, inventory):
    """Copy the approved extra tree from ``root`` into the build's ``files``."""
    check_extra_inventory(files)
    folders = {str(parent) for name in files for parent in PurePosixPath(name).parents} - {"."}
    check_extra_placement(files, inventory)
    seen_files, seen_folders = set(), set()
    for current, names, entries in os.walk(root):
        current = Path(current)
        for name in names:
            intake._require(stat.S_ISDIR((current / name).lstat().st_mode),
                            "extra tree holds a link")
            seen_folders.add((current / name).relative_to(root).as_posix())
        for name in entries:
            info = (current / name).lstat()
            intake._require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                            "extra tree holds a link or special file")
            seen_files.add((current / name).relative_to(root).as_posix())
    intake._require(seen_files == files.keys() and seen_folders == folders,
                    "extra tree differs from its approval")
    for name in sorted(folders):
        folder = files_dir / name
        if not folder.is_dir():
            folder.mkdir()
            folder.chmod(0o755)
    for name, expected in sorted(files.items()):
        destination = files_dir / name
        with _regular(root / name) as source, destination.open("xb") as target:
            info = os.fstat(source.fileno())
            intake._require(info.st_nlink == 1 and info.st_size == expected["size"]
                            and stat.S_IMODE(info.st_mode) == int(expected["mode"], 8)
                            and _measure(source, target, expected["size"])
                            == (expected["size"], expected["sha256"]),
                            "extra tree file differs from its approval")
        destination.chmod(int(expected["mode"], 8))


def produce_flatpak(stage, inventory, *, assets, pins, output, version, extra=None):
    """Export pinned tar content locally and reimport the bundle for byte verification.

    The bundle bytes depend on the approved inputs only. The commit time is
    the release date of the staged AppStream metadata (``release_epoch``),
    given to ``build-export``; the delta time ``build-bundle`` adds is
    replaced by it (``fix_delta_time``). The bundle's metadata must grant
    exactly what the pinned ``metadata`` grants (``verify_flatpak_metadata``).
    ``extra``, ``(folder, inventory)``, is the approved extra tree
    (``install_extra_tree``): it is added under ``/app`` beside the tarball's
    files, may not replace or nest in one of them, and is read back from the
    bundle with them, byte for byte.
    ``build-export`` checks the exported
    icons with the host's ``flatpak-validate-icon`` under ``bwrap``, so the
    host needs the Flatpak package and unprivileged user namespaces, not only
    the two pinned programs.
    """
    output = Path(output)
    intake._require(output.is_absolute() and not os.path.lexists(output) and
                    set(assets) == set(pins) == {"flatpak", "ostree", "metadata"},
                    "invalid Flatpak output or tool inventory")
    intake._require(extra is None or (type(extra) is tuple and len(extra) == 2),
                    "invalid Flatpak extra tree")
    try:
        with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
            work = Path(temporary)
            tools, build = work / "tools", work / "build"
            tools.mkdir()
            build.mkdir()
            for name, source in sorted(assets.items()):
                copy_pinned_tool(source, (build if name == "metadata" else tools) / name,
                                 pins[name], executable=name != "metadata")
            metadata = build / "metadata"
            approved = metadata.read_bytes()
            parsed = configparser.ConfigParser(interpolation=None)
            parsed.read_string(metadata.read_text(encoding="utf-8"))
            intake._require(parsed["Application"]["name"] == APP_ID and
                            parsed["Application"]["runtime"] == "org.gnome.Platform/x86_64/51" and
                            parsed["Application"]["sdk"] == "org.gnome.Sdk/x86_64/51" and
                            parsed["Application"]["command"] == "intcad",
                            "Flatpak metadata differs from the approved runtime contract")
            directories = {str(parent) for name in inventory for parent in PurePosixPath(name).parents} - {"."}
            _snapshot(stage, build / "files", inventory, directories)
            installed = dict(inventory)
            if extra is not None:
                _add_extra(Path(extra[0]), build / "files", extra[1], inventory)
                installed.update(extra[1])
            with _regular(build / "files" / APP_METAINFO) as stream:
                epoch = release_epoch(stream.read(8 * 1024 * 1024), version)
            stamp = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(epoch))
            repo, read_repo, checkout = (work / name for name in ("repo", "readback", "checkout"))
            candidate = work / output.name
            flatpak, ostree = tools / "flatpak", tools / "ostree"

            def run(*argv, stdout=subprocess.DEVNULL, timeout=FLATPAK_COMMAND_TIMEOUT):
                subprocess.run(argv, cwd=work,
                               env={"HOME": str(work), "LC_ALL": "C", "PATH": "/usr/bin:/bin"},
                               stdin=subprocess.DEVNULL, stdout=stdout, stderr=subprocess.DEVNULL,
                               timeout=timeout, check=True)

            run(flatpak, "build-finish", build)
            run(flatpak, "build-export", "--arch=x86_64", "--timestamp=" + stamp, repo, build,
                "stable")
            started = int(time.time())
            run(flatpak, "build-bundle", "--runtime-repo=" + RUNTIME_REPO, repo, candidate,
                APP_ID, "stable", timeout=FLATPAK_BUNDLE_TIMEOUT)
            finished = int(time.time())
            with tempfile.TemporaryFile(dir=work) as answer:
                run(ostree, f"--repo={repo}", "rev-parse", FLATPAK_REF, stdout=answer)
                answer.seek(0)
                commit = answer.read(128).decode("ascii", "replace").strip()
            intake._require(re.fullmatch(r"[0-9a-f]{64}", commit) is not None,
                            "Flatpak export names no commit")
            fix_delta_time(candidate, commit, epoch, started, finished)
            run(ostree, f"--repo={read_repo}", "init", "--mode=archive-z2")
            run(flatpak, "build-import-bundle", read_repo, candidate)
            run(ostree, f"--repo={read_repo}", "checkout", "--user-mode", "--force-copy",
                FLATPAK_REF, checkout)
            verify_installer_tree(checkout / "files", installed)
            with _regular(checkout / "metadata") as final:
                verify_flatpak_metadata(approved, final.read(64 * 1024))
            with _regular(checkout / "metadata") as read, _regular(metadata) as finished:
                intake._require(_measure(read, byte_limit=64 * 1024) == _measure(finished, byte_limit=64 * 1024),
                                "Flatpak readback metadata differs from the exported bytes")
            os.link(candidate, output)
        return output
    except (OSError, ValueError, KeyError, configparser.Error, subprocess.SubprocessError) as error:
        raise Refused("Flatpak production or readback failed") from error


TOOLS = {"arch": ("zstd",), "flatpak": ("flatpak", "ostree", "metadata", EXTRA_MEMBER)}
# What produce_flatpak takes as its tools; the extra tree is installed apart.
FLATPAK_ASSETS = ("flatpak", "ostree", "metadata")


def _approval(kind, path, digest, env):
    raw = intake._read_regular(path, 64 * 1024, "format approval")
    intake._require(intake._sha(raw) == digest, "format approval digest mismatch")
    approved = intake._json(raw, "format approval")
    fields = {"format", "bindingSha256", "tarballSha256", "tools"}
    fields |= {"dependencies"} if kind == "arch" else {"runtimeAbiSha256", "extraFiles"}
    intake._require(type(approved) is dict and set(approved) == fields and
                    approved["format"] == kind and
                    approved["bindingSha256"] == env["RELEASE_BINDING_SHA256"] and
                    approved["tarballSha256"] == env["INTCAD_LINUX_TAR_TARBALL_SHA256"] and
                    type(approved["tools"]) is dict and set(approved["tools"]) == set(TOOLS[kind]) and
                    all(intake._matches(intake.SHA, value) for value in approved["tools"].values()),
                    "approval is not bound to this format and tar")
    if kind == "flatpak":
        intake._require(intake._matches(intake.SHA, approved["runtimeAbiSha256"]),
                        "missing Flatpak ABI approval")
        check_extra_inventory(approved["extraFiles"])
    return approved


def prepare_format(kind, env, work):
    pin = intake._json(env["FORMAT_RUNTIME_PIN"].encode(), "format runtime pin")
    fields = {"format", "runId", "runAttempt", "workflowSha", "bindingSha256",
              "artifactId", "archiveSha256", "approvalSha256"}
    context = intake._current_context(env)
    intake._require(type(pin) is dict and set(pin) == fields and pin["format"] == kind and
                    pin["runId"] == context["run_id"] and pin["runAttempt"] == context["attempt"] and
                    pin["workflowSha"] == context["workflow_sha"] and
                    pin["bindingSha256"] == env["RELEASE_BINDING_SHA256"] and
                    intake._positive(pin["artifactId"]) and
                    all(intake._matches(intake.SHA, pin[key]) for key in ("archiveSha256", "approvalSha256")),
                    "format runtime pin is not for this protected attempt")
    work.mkdir(mode=0o700)
    archive = work / "kit.zip"
    download(Reader(env["FORMAT_ARTIFACT_TOKEN"]), pin["artifactId"], f"intcad-{kind}-approval",
             pin["archiveSha256"], archive)
    members = intake._read_zip_entries(
        archive, {"approval.json": 64 * 1024} |
        {name: 64 * 1024 if name == "metadata" else 128 * 1024 * 1024 for name in TOOLS[kind]})
    approval = intake._write_input(work, "approval.json", members["approval.json"])
    pins = _approval(kind, approval, pin["approvalSha256"], env)
    for name in TOOLS[kind]:
        intake._require(intake._sha(members[name]) == pins["tools"][name], "format tool digest mismatch")
        intake._write_input(work, name, members[name])
    intake._write_output(env, {"approval_sha256": pin["approvalSha256"]})


def build_format(kind, env, work):
    approval = _approval(kind, work / "approval.json", env["FORMAT_APPROVAL_SHA256"], env)
    stage = work / "stage"
    _, inventory = stage_for_format(kind, env, stage)
    version = intake.payload.PRODUCT_VERSION
    suffix = "pkg.tar.zst" if kind == "arch" else "flatpak"
    package = work / f"intcad-{version}-linux-x86_64.{suffix}"
    if kind == "arch":
        produce_arch(stage, inventory, version=version, dependencies=approval["dependencies"],
                     zstd=work / "zstd", zstd_digest=approval["tools"]["zstd"], output=package)
    else:
        archive = work / EXTRA_MEMBER
        intake._require(intake._hash_path(archive)[1] == approval["tools"][EXTRA_MEMBER],
                        "extra tree archive digest mismatch")
        install_extra_tree(archive, work / "extra", approval["extraFiles"])
        produce_flatpak(stage, inventory, assets={name: work / name for name in FLATPAK_ASSETS},
                        pins={name: approval["tools"][name] for name in FLATPAK_ASSETS},
                        output=package, version=version,
                        extra=(work / "extra", approval["extraFiles"]))
    record = intake._file_record(package)
    intake._write_output(env, {"package": str(package), "name": package.name,
                              "size": record["bytes"], "sha256": record["sha256"]})


def readback(kind, env, work):
    path = work / "readback.zip"
    context = intake._current_context(env)
    download(Reader(env["FORMAT_ARTIFACT_TOKEN"]), int(env["FORMAT_PACKAGE_ID"]),
             f"intcad-private-{kind}", env["FORMAT_ARCHIVE_SHA256"], path, same_run=context)
    with _regular(path) as stream:
        intake.check_zip_members(stream, {
            env["FORMAT_PACKAGE_NAME"]: (env["FORMAT_PACKAGE_SHA256"], int(env["FORMAT_PACKAGE_BYTES"])),
        })
    intake._write_output(env, {"verified": "true"})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=TOOLS)
    parser.add_argument("phase", choices=("prepare", "build", "readback"))
    args = parser.parse_args()
    env = os.environ
    try:
        intake._load_policy(env, require_enabled=True)
        work = intake._runner_temp(env) / f"intcad-format-{args.kind}"
        {"prepare": prepare_format, "build": build_format, "readback": readback}[args.phase](
            args.kind, env, work)
    except Exception:
        print("Tar format operation refused; check approved inputs, tools and digests.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
