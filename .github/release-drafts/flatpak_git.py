"""Git inside the Flatpak: built from the official release in the pinned Sdk.

Work Items runs ``git`` found through ``PATH`` (``desktop/crates/project/src/
path.rs`` ``git_program``) and needs Git 2.26, and 2.34 for recording
definitions (``work_items/git.rs`` ``WORK_ITEMS_GIT``,
``panel_definition.rs`` ``MIN_TRANSACTION_GIT``: the ``update-ref --stdin``
transaction). The Flatpak runs on ``org.gnome.Platform/x86_64/51``, which
has no Git (Git is only in the Sdk), and it may not run host commands. So
the Flatpak carries Git under ``/app``; no sandbox permission is added.

Source: the official release archive, built here (option b)
------------------------------------------------------------
Two sources were compared.

(a) The Sdk's own Git. The pinned Sdk commit (``SDK_COMMIT``, "Build of the
GNOME Runtime from: 51.2-2-g8e34f9849") junctions freedesktop-sdk
``freedesktop-sdk-26.08.6`` (c5c56bafc5ffd18a979e91622533d0b6bc1b9406,
gnome-build-meta ``elements/freedesktop-sdk.bst`` at tag 51.2). Its
``elements/include/git.yml`` takes Git from a *git checkout*,
``github:git/git.git`` at ``v2.56.1-0-g03b41523c576f26ad34085378717a0c1b287470f``,
with no patches, and ``elements/components/git.bst`` builds it with meson,
Rust and gettext under BuildStream; the Sdk's ``/usr/manifest.json`` names
the same git source. Its corresponding source is therefore that checkout plus
the freedesktop-sdk BuildStream project, not one archive.

(b) The official release archive ``git-2.56.1.tar.xz`` from kernel.org
(tool lock entry ``SOURCE_TOOL``; signed by Junio C Hamano, key
E1F036B1FEE7221FC778ECEFB0B5E88696AFE6CB, and listed in kernel.org's signed
``sha256sums.asc``), built unmodified by ``RECIPE`` inside the pinned Sdk,
which has the same ABI as the pinned Platform. Its corresponding source is
that one archive plus ``RECIPE``. Two builds in different folders with
different ``-j`` gave the same bytes.

(b) is used. The archive is both the build input and the GPL-2.0
corresponding source that publication attaches; ``GIT-SOURCE.txt`` in the
package states the archive, the Sdk commit and the recipe.

The build (``package_assemble_fanout.build_git_tree``)
------------------------------------------------------
The Sdk commit is deployed with the pinned flatpak, and the archive is
fetched and verified from the lock. ``RECIPE`` then runs in the Sdk's sandbox
without network and with only ``BUILD_ENVIRONMENT`` (``env -i``). It is plain
``make`` with ``MAKE_FLAGS``: prefix ``/app``, no Rust (the Sdk has no
Cargo), Perl, Python, Tcl/Tk or gettext, no dashed built-ins and no bash
completion; ``all``, ``strip``, then ``install`` into a scratch ``DESTDIR``.
``SOURCE_DATE_EPOCH`` is the time of every member of the release archive
(the moment it was made; see the constant); Git embeds no build time, so it
is recorded, not relied on. ``compose_tree``
copies the shipped files out of the install, and the result must equal
``GIT_FILES`` (path, size, mode, SHA-256) or it is refused.

The release run builds it in a dedicated job, not as a step of the Flatpak
inputs job. Nothing from the candidate runs on that runner: the job runs
this control code from the workflow commit only, and its work folder,
Flatpak home and Sdk are never shared with candidate code. Its result does
not depend on the candidate, so it runs beside the desktop build. The Sdk
download (about 1 GB) and the sandbox it needs stay off the inputs job. The
inputs job downloads the job's ``extra.tar`` by artifact ID and digest,
``read_git_archive`` installs it against ``GIT_FILES``, and the assembly
checks it again (``verify_git_tree``) before it enters the kit. Any
difference fails closed. Neither job is in the release workflows yet: the
release graph is a held draft and no job calls the package assembly.

The shipped tree
----------------
Work Items' production code (project crate, test modules excluded) runs
only Git built-ins: add, branch, cat-file, check-attr, check-ref-format,
checkout, commit, commit-tree, config, diff, diff-index, diff-tree, fetch,
for-each-ref, hash-object, init, log, ls-files, ls-tree, merge, merge-base,
merge-file, notes, push, read-tree, remote, restore, rev-list, rev-parse,
revert, rm, show, show-ref, status, switch, symbolic-ref, tag, update-index,
update-ref, var, version, worktree, write-tree. Built-ins run inside ``git``.
What they start by name is shipped too. ``fetch`` and ``push``
(``work_items/transport.rs``) start ``git-upload-pack`` and
``git-receive-pack`` for a local remote, and the remote helpers
``git-remote-http``/``git-remote-https`` for HTTP(S), which load the
Platform's libcurl, expat and CA store. ``SHIPPED`` lists these files:
``git`` in ``bin`` for ``PATH``, and in Git's exec path ``git`` itself (Git
re-runs it from there) and the two dashed programs, so neither depends on
``/app/bin`` being on ``PATH``. The templates ``git init`` copies are added
(``INSTALLED_PREFIXES``). SSH remotes are not expected to work: the Platform
has ``ssh``, but the sandbox has no ``~/.ssh`` and no agent socket.

``OMITTED`` lists what ``make install`` writes that is not shipped. That is
server programs (daemon, http-backend, shell), mail (imap-send,
send-email), other-VCS bridges and scalar, and the stand-in scripts
``NO_PERL``/``NO_PYTHON`` leave. It is also commands Work Items never runs:
submodule, mergetool/difftool, filter-branch, request-pull, quiltimport,
web--browse, and the merge-octopus, merge-resolve and merge-one-file
strategies with their shell library. Also omitted are the FTP(S) aliases
and the dumb-HTTP ``git-http-fetch``/``git-http-push``: a ``push`` to a
WebDAV (dumb HTTP) remote, packfile URIs, FTP remotes and a ``merge`` that a
repository's ``pull.twohead``/``pull.octopus`` sends to a scripted strategy
fail. Any other file the build installs is refused as unexpected.

``make install`` hard-links ``libexec/git-core/git`` and the dashed
built-ins (which it puts in ``bin``) to ``git``, and ``git-remote-https`` to
``git-remote-http``. The Flatpak lane and its readback accept single-link
regular files only, so ``compose_tree`` copies each file. ostree stores
equal files once, so the copies do not grow the bundle; they grow only the
kit's ``extra.tar``.

Notices and environment
-----------------------
Git's ``COPYING`` (GPL-2.0), and the licences of code compiled into the
shipped programs: ``LGPL-2.1`` (``xdiff/``, ``compat/obstack``, ``list.h``),
``sha1dc/LICENSE.txt`` (MIT), ``reftable/LICENSE`` (BSD-3-Clause), and the
notice headers of ``xdiff/xhistogram.c`` (EDL-1.0, lines 1-41) and
``khash.h`` (MIT, lines 1-24), whose terms require the notice in a binary
distribution. A scan of every source and header the build's dependency files
name for ``git`` and ``git-remote-http`` found no other licence: kwset,
trace, ewah and the rest are GPL-2.0 or later, ``versioncmp.c`` is
relicensed by Git to GPL-2.0, and ``cbtree`` derives from public-domain code.
They go in ``share/doc/intcad/``, where the package keeps its third-party
notices, as ``GIT-*.txt``, with ``GIT-SOURCE.txt`` (``source_notice``),
which also names the version.
``prefix=/app`` compiles in Git's helper and template folders, and
``ENVIRONMENT`` states them in the Flatpak metadata (``--env=``) as well, so
they stay right if a process clears or keeps a different default.
"""

from dataclasses import dataclass
import io
import os
from pathlib import Path, PurePosixPath
import shutil
import stat
import tarfile
import tempfile
from types import MappingProxyType
from typing import Mapping

import linux_tar_formats as formats
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import package_tools


Refused = intake.Refused

GIT_VERSION = "2.56.1"
# The tool lock entry of the official release archive, and its root folder.
SOURCE_TOOL = "git-source"
SOURCE_ROOT = f"git-{GIT_VERSION}"
# The Sdk the release is built in (package_assemble_fanout pins the same).
SDK_REF = "org.gnome.Sdk/x86_64/51"
SDK_COMMIT = "a85a0c893626c65b93e03268a8e869fc179315687d179f8d6807660f1cadc23f"
# The modification time of every member of git-2.56.1.tar.xz,
# 2026-11-10T04:17:36Z: when the release archive was made. Git's ``make dist``
# archives ``HEAD^{tree}``, and ``git archive`` stamps a tree with the current
# time, not the v2.56.1 commit time (2026-10-23T07:18:14Z); the archive's
# signature was made two minutes later (2026-11-10T04:19:40Z).
SOURCE_DATE_EPOCH = 1794284256
MAKE_FLAGS = (
    "prefix=/app", "NO_RUST=YesPlease", "NO_PERL=YesPlease", "NO_PYTHON=YesPlease",
    "NO_TCLTK=YesPlease", "NO_GETTEXT=YesPlease", "SKIP_DASHED_BUILT_INS=YesPlease",
    "NO_BASH_COMPLETION=YesPlease", "CFLAGS=-O2",
)
# The whole environment of the build (env -i), in the Sdk's sandbox.
BUILD_ENVIRONMENT = ("PATH=/usr/bin", "LC_ALL=C", "TZ=UTC",
                     f"SOURCE_DATE_EPOCH={SOURCE_DATE_EPOCH}")
_FLAGS = " ".join(MAKE_FLAGS)
# Run as ``/bin/sh -euc RECIPE sh SOURCE DESTDIR JOBS`` in the unpacked
# archive; JOBS does not change the output.
RECIPE = (
    "exec 2>&1\n"
    'cd "$1"\n'
    f'make -j"$3" {_FLAGS} all\n'
    f"make {_FLAGS} strip\n"
    f'make {_FLAGS} DESTDIR="$2" install\n'
)
# What Git needs to find its helpers and templates, as Flatpak metadata.
ENVIRONMENT = (
    ("GIT_EXEC_PATH", "/app/libexec/git-core"),
    ("GIT_TEMPLATE_DIR", "/app/share/git-core/templates"),
)

# Files the package carries: package path -> installed path (below DESTDIR/app).
# make install puts the dashed built-ins in bin; they are carried in the exec path.
SHIPPED = MappingProxyType({
    "bin/git": "bin/git",
    "libexec/git-core/git": "libexec/git-core/git",
    "libexec/git-core/git-receive-pack": "bin/git-receive-pack",
    "libexec/git-core/git-upload-pack": "bin/git-upload-pack",
    "libexec/git-core/git-remote-http": "libexec/git-core/git-remote-http",
    "libexec/git-core/git-remote-https": "libexec/git-core/git-remote-https",
})
INSTALLED_PREFIXES = ("share/git-core/templates/",)
# Installed files that are not carried (see the module text).
OMITTED = (
    "bin/git-cvsserver", "bin/git-shell", "bin/git-upload-archive", "bin/scalar",
    *(f"libexec/git-core/{name}" for name in (
        "git-archimport", "git-cvsexportcommit", "git-cvsimport", "git-cvsserver",
        "git-daemon", "git-difftool--helper", "git-filter-branch", "git-http-backend",
        "git-http-fetch", "git-http-push", "git-imap-send", "git-instaweb",
        "git-merge-octopus", "git-merge-one-file", "git-merge-resolve", "git-mergetool",
        "git-mergetool--lib", "git-p4", "git-quiltimport", "git-remote-ftp",
        "git-remote-ftps", "git-request-pull", "git-send-email", "git-sh-i18n",
        "git-sh-i18n--envsubst", "git-sh-setup", "git-shell", "git-submodule", "git-svn",
        "git-web--browse", "scalar")),
)
OMITTED_PREFIXES = ("libexec/git-core/mergetools/",)
DOC = "share/doc/intcad/"
# Licence notices: package path -> (path in the release archive, None for the
# whole file or the first and last line of the notice in it).
NOTICES = MappingProxyType({
    DOC + "GIT-COPYING.txt": ("COPYING", None),
    DOC + "GIT-LGPL-2.1.txt": ("LGPL-2.1", None),
    DOC + "GIT-SHA1DC-LICENSE.txt": ("sha1dc/LICENSE.txt", None),
    DOC + "GIT-REFTABLE-LICENSE.txt": ("reftable/LICENSE", None),
    DOC + "GIT-XHISTOGRAM-LICENSE.txt": ("xdiff/xhistogram.c", (1, 41)),
    DOC + "GIT-KHASH-LICENSE.txt": ("khash.h", (1, 24)),
})
SOURCE_NOTICE = DOC + "GIT-SOURCE.txt"
MAX_FILE_BYTES = 64 * 1024 * 1024
BLOCK = 1024 * 1024

# The reviewed build: two builds in the pinned Sdk, from the pinned archive,
# with RECIPE, wrote exactly these files (path -> size, mode, SHA-256).
GIT_FILES = MappingProxyType({
    "bin/git": {
        "size": 4489384, "mode": "0755",
        "sha256": "sha256:2c8a90cb859a264d4db7896a4f6f651cdca17c96a848fbba2a4980bdd79d649f"},
    "libexec/git-core/git": {
        "size": 4489384, "mode": "0755",
        "sha256": "sha256:2c8a90cb859a264d4db7896a4f6f651cdca17c96a848fbba2a4980bdd79d649f"},
    "libexec/git-core/git-receive-pack": {
        "size": 4489384, "mode": "0755",
        "sha256": "sha256:2c8a90cb859a264d4db7896a4f6f651cdca17c96a848fbba2a4980bdd79d649f"},
    "libexec/git-core/git-remote-http": {
        "size": 2645976, "mode": "0755",
        "sha256": "sha256:9b2121b1c581eb8fdacfdf13a82c4659f806b99de87592097817933453506af5"},
    "libexec/git-core/git-remote-https": {
        "size": 2645976, "mode": "0755",
        "sha256": "sha256:9b2121b1c581eb8fdacfdf13a82c4659f806b99de87592097817933453506af5"},
    "libexec/git-core/git-upload-pack": {
        "size": 4489384, "mode": "0755",
        "sha256": "sha256:2c8a90cb859a264d4db7896a4f6f651cdca17c96a848fbba2a4980bdd79d649f"},
    "share/doc/intcad/GIT-COPYING.txt": {
        "size": 18765, "mode": "0644",
        "sha256": "sha256:5b2198d1645f767585e8a88ac0499b04472164c0d2da22e75ecf97ef443ab32e"},
    "share/doc/intcad/GIT-KHASH-LICENSE.txt": {
        "size": 1175, "mode": "0644",
        "sha256": "sha256:9369ef8972427b9858425485ce59cf04631dbe25360813e060d61eb95c5d9389"},
    "share/doc/intcad/GIT-LGPL-2.1.txt": {
        "size": 26859, "mode": "0644",
        "sha256": "sha256:1922f45d2c49e390032c9c0ba6d7cac904087f7cec51af30c2b2ad022ce0e76a"},
    "share/doc/intcad/GIT-REFTABLE-LICENSE.txt": {
        "size": 1480, "mode": "0644",
        "sha256": "sha256:8aa118e56e554e9086beb82494e8044d0856d5eb0b162a9061f3553a58f04d67"},
    "share/doc/intcad/GIT-SHA1DC-LICENSE.txt": {
        "size": 1270, "mode": "0644",
        "sha256": "sha256:9daac99c665ddc38fde6d7c91b9173c112d5e6c6e7e5f7d8bb8747c630efc83d"},
    "share/doc/intcad/GIT-SOURCE.txt": {
        "size": 1912, "mode": "0644",
        "sha256": "sha256:39a8aa122b997444be1ed2256bfefcf33aa6def130f777c6bfc02732123a49bf"},
    "share/doc/intcad/GIT-XHISTOGRAM-LICENSE.txt": {
        "size": 1924, "mode": "0644",
        "sha256": "sha256:12056c5a4c133b784b10fa9b37e007346c2a1b14252da85ff5a0032753bfb4c9"},
    "share/git-core/templates/description": {
        "size": 73, "mode": "0644",
        "sha256": "sha256:85ab6c163d43a17ea9cf7788308bca1466f1b0a8d1cc92e26e9bf63da4062aee"},
    "share/git-core/templates/hooks/applypatch-msg.sample": {
        "size": 478, "mode": "0755",
        "sha256": "sha256:0223497a0b8b033aa58a3a521b8629869386cf7ab0e2f101963d328aa62193f7"},
    "share/git-core/templates/hooks/commit-msg.sample": {
        "size": 1972, "mode": "0755",
        "sha256": "sha256:efc1401b0e99d1ff51494d154d98b46c1e99059bcd8bf9f73cecde19fd3eb23b"},
    "share/git-core/templates/hooks/fsmonitor-watchman.sample": {
        "size": 4611, "mode": "0755",
        "sha256": "sha256:9159720099ad5595b8e66645cbfd47763c1e920f46e0b50ae75e642bbec57ef0"},
    "share/git-core/templates/hooks/post-update.sample": {
        "size": 189, "mode": "0755",
        "sha256": "sha256:81765af2daef323061dcbc5e61fc16481cb74b3bac9ad8a174b186523586f6c5"},
    "share/git-core/templates/hooks/pre-applypatch.sample": {
        "size": 424, "mode": "0755",
        "sha256": "sha256:e15c5b469ea3e0a695bea6f2c82bcf8e62821074939ddd85b77e0007ff165475"},
    "share/git-core/templates/hooks/pre-commit.sample": {
        "size": 1649, "mode": "0755",
        "sha256": "sha256:57185b7b9f05239d7ab52db045f5b89eb31348d7b2177eab214f5eb872e1971b"},
    "share/git-core/templates/hooks/pre-merge-commit.sample": {
        "size": 416, "mode": "0755",
        "sha256": "sha256:d3825a70337940ebbd0a5c072984e13245920cdf8898bd225c8d27a6dfc9cb53"},
    "share/git-core/templates/hooks/pre-push.sample": {
        "size": 1374, "mode": "0755",
        "sha256": "sha256:ecce9c7e04d3f5dd9d8ada81753dd1d549a9634b26770042b58dda00217d086a"},
    "share/git-core/templates/hooks/pre-rebase.sample": {
        "size": 4898, "mode": "0755",
        "sha256": "sha256:4febce867790052338076f4e66cc47efb14879d18097d1d61c8261859eaaa7b3"},
    "share/git-core/templates/hooks/pre-receive.sample": {
        "size": 544, "mode": "0755",
        "sha256": "sha256:a4c3d2b9c7bb3fd8d1441c31bd4ee71a595d66b44fcf49ddb310252320169989"},
    "share/git-core/templates/hooks/prepare-commit-msg.sample": {
        "size": 1492, "mode": "0755",
        "sha256": "sha256:e9ddcaa4189fddd25ed97fc8c789eca7b6ca16390b2392ae3276f0c8e1aa4619"},
    "share/git-core/templates/hooks/push-to-checkout.sample": {
        "size": 2783, "mode": "0755",
        "sha256": "sha256:a53d0741798b287c6dd7afa64aee473f305e65d3f49463bb9d7408ec3b12bf5f"},
    "share/git-core/templates/hooks/sendemail-validate.sample": {
        "size": 2308, "mode": "0755",
        "sha256": "sha256:44ebfc923dc5466bc009602f0ecf067b9c65459abfe8868ddc49b78e6ced7a92"},
    "share/git-core/templates/hooks/update.sample": {
        "size": 3650, "mode": "0755",
        "sha256": "sha256:8d5f2fa83e103cf08b57eaa67521df9194f45cbdbcb37da52ad586097a14d106"},
    "share/git-core/templates/info/exclude": {
        "size": 240, "mode": "0644",
        "sha256": "sha256:6671fe83b7a07c8932ee89164d1f2793b2318058eb8b98dc5c06ee0a5a3b0ec1"},
})


@dataclass(frozen=True)
class GitTree:
    """One built Git tree, its inventory and its plain tar (``extra.tar``)."""

    root: Path
    files: Mapping[str, Mapping[str, object]]
    archive: Path
    archive_sha256: str
    archive_bytes: int


def source_notice(source: package_tools.Tool) -> bytes:
    """Return ``GIT-SOURCE.txt``: the version, the source and the recipe."""
    lines = [
        f"Git {GIT_VERSION} in the IntCAD Flatpak",
        "",
        "Git is free software under the GNU General Public License, version 2",
        "(GIT-COPYING.txt). Parts of it are under the licences in GIT-LGPL-2.1.txt,",
        "GIT-SHA1DC-LICENSE.txt, GIT-REFTABLE-LICENSE.txt, GIT-XHISTOGRAM-LICENSE.txt",
        "and GIT-KHASH-LICENSE.txt.",
        "",
        "Corresponding source: the unmodified official release archive",
        f"  {source.url}",
        f"  {source.bytes} bytes, SHA-256 {source.sha256.removeprefix('sha256:')}",
        "and this recipe. The release that carries this package publishes the",
        "archive with it.",
        "",
        f"Built in: runtime/{SDK_REF}, commit {SDK_COMMIT},",
        "without network, with only this environment:",
        "  " + " ".join(BUILD_ENVIRONMENT),
        f"Commands, as /bin/sh -euc RECIPE sh SOURCE DESTDIR JOBS in {SOURCE_ROOT}/",
        "(JOBS does not change the output):",
        *("  " + line for line in RECIPE.splitlines()),
        "",
        "This package carries these installed files, copied without links:",
        *(f"  /app/{name}" + ("" if name == origin else f" (installed as {origin})")
          for name, origin in SHIPPED.items()),
        *(f"  /app/{prefix}*" for prefix in INSTALLED_PREFIXES),
        "",
    ]
    return "\n".join(lines).encode()


def _measure_file(path, limit=MAX_FILE_BYTES):
    """Return (size, mode, sha256) of one regular single-link file."""
    with producer._regular(path) as stream:
        info = os.fstat(stream.fileno())
        intake._require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                        f"Git tree file {path.name} is not a single-link regular file")
        size, digest = producer._measure(stream, byte_limit=limit)
    return {"size": size, "mode": f"{stat.S_IMODE(info.st_mode):04o}", "sha256": digest}


def compose_tree(installed: Path, source: Path, destination: Path,
                 tool: package_tools.Tool) -> dict:
    """Copy the shipped files of one ``make install`` and the notices; return the inventory.

    ``installed`` is ``DESTDIR/app`` and ``source`` the unpacked release
    archive. Every installed file must be one ``SHIPPED`` names (or below
    ``INSTALLED_PREFIXES``) or ``OMITTED`` (or below ``OMITTED_PREFIXES``);
    anything else is refused as an unexpected Git file. A shipped file must
    be a regular file (Git's install may hard-link it) and becomes a
    single-link copy with mode 0755 or 0644 in the new folder ``destination``,
    at its ``SHIPPED`` path. The notices are whole files or exact line ranges
    of the release archive (``NOTICES``).
    """
    intake._require(type(tool) is package_tools.Tool and tool.name == SOURCE_TOOL
                    and tool.measured, "invalid Git source pin")
    sources = set(SHIPPED.values())
    shipped = []
    try:
        for current, folders, names in os.walk(installed):
            current = Path(current)
            for name in folders + names:
                path = current / name
                relative = path.relative_to(installed).as_posix()
                info = path.lstat()
                if stat.S_ISDIR(info.st_mode):
                    continue
                if relative in sources or relative.startswith(INSTALLED_PREFIXES):
                    intake._require(stat.S_ISREG(info.st_mode),
                                    f"installed Git file {relative} is not a regular file")
                    shipped.append(relative)
                    continue
                intake._require(relative in OMITTED or relative.startswith(OMITTED_PREFIXES),
                                f"unexpected Git file from the build: {relative}")
    except OSError:
        raise Refused("the Git install cannot be read") from None
    for name in sources:
        intake._require(name in shipped, f"the Git build is missing {name}")
    destination.mkdir(mode=0o755)
    plan = [(name, installed / origin, None, None) for name, origin in SHIPPED.items()]
    plan += [(name, installed / name, None, None) for name in shipped
             if name.startswith(INSTALLED_PREFIXES)]
    plan += [(name, source / origin, 0o644, lines)
             for name, (origin, lines) in NOTICES.items()]
    try:
        for name, origin, mode, lines in sorted(plan):
            target = destination / name
            for parent in reversed(PurePosixPath(name).parents[:-1]):
                folder = destination / parent
                if not folder.is_dir():
                    folder.mkdir(mode=0o755)
                    folder.chmod(0o755)
            with producer._regular(origin) as stream, target.open("xb") as output:
                info = os.fstat(stream.fileno())
                intake._require(stat.S_ISREG(info.st_mode), f"Git file {name} is not regular")
                if lines is None:
                    producer._measure(stream, output, MAX_FILE_BYTES)
                else:
                    text = stream.read(MAX_FILE_BYTES).splitlines(True)
                    intake._require(len(text) >= lines[1],
                                    f"Git notice source {origin.name} is too short")
                    output.write(b"".join(text[lines[0] - 1:lines[1]]))
            if mode is None:
                mode = 0o755 if info.st_mode & 0o111 else 0o644
            target.chmod(mode)
        notice = destination / SOURCE_NOTICE
        notice.write_bytes(source_notice(tool))
        notice.chmod(0o644)
        files = {name: _measure_file(destination / name)
                 for name in sorted([name for name, *_ in plan] + [SOURCE_NOTICE])}
    except Refused:
        raise
    except (OSError, producer.Refused):
        raise Refused("the Git tree cannot be written") from None
    formats.check_extra_inventory(files)
    return files


def write_archive(root: Path, files: Mapping, output: Path) -> None:
    """Write the tree as a plain tar of regular files only: sorted, owner 0, time 0."""
    try:
        with tarfile.open(output, "x", format=tarfile.USTAR_FORMAT) as archive:
            for name in sorted(files):
                row = files[name]
                with producer._regular(root / name) as stream:
                    raw = stream.read(row["size"] + 1)
                intake._require(len(raw) == row["size"] and intake._sha(raw) == row["sha256"],
                                f"Git tree file {name} differs from its inventory")
                item = tarfile.TarInfo(name)
                item.size, item.mode, item.mtime = len(raw), int(row["mode"], 8), 0
                item.uid = item.gid = 0
                item.uname = item.gname = ""
                archive.addfile(item, io.BytesIO(raw))
        output.chmod(0o644)
    except Refused:
        raise
    except (OSError, tarfile.TarError, producer.Refused):
        raise Refused("the Git tree archive cannot be written") from None


def read_git_archive(archive: Path, work: Path) -> GitTree:
    """Take the Git job's ``extra.tar`` back as the pinned tree, in the new folder ``work``.

    The archive is copied in, installed with the Flatpak lane's own reader
    against ``GIT_FILES`` (any other member, byte or mode is refused, and
    the partial tree is removed), and checked again with ``verify_git_tree``.
    """
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "Git work folder must be absolute")
    try:
        work.mkdir(mode=0o755)
        copy = work / formats.EXTRA_MEMBER
        with producer._regular(archive) as source, copy.open("xb") as target:
            size, digest = producer._measure(source, target, formats.MAX_EXTRA_BYTES + BLOCK)
    except (OSError, producer.Refused):
        raise Refused("the Git tree archive cannot be read") from None
    files = {name: dict(row) for name, row in GIT_FILES.items()}
    try:
        formats.install_extra_tree(copy, work / "tree", files)
    except Refused:
        shutil.rmtree(work / "tree", ignore_errors=True)
        raise
    tree = GitTree(root=work / "tree", files=MappingProxyType(files), archive=copy,
                   archive_sha256=digest, archive_bytes=size)
    verify_git_tree(tree)
    return tree


def verify_git_tree(tree: GitTree) -> bytes:
    """Require the tree and its archive to be exactly ``GIT_FILES``; return the archive.

    The tree folder is read back file by file, and the archive is installed
    with the Flatpak lane's own reader (``install_extra_tree``) into scratch.
    """
    intake._require(type(tree) is GitTree, "invalid Git tree")
    files = {name: dict(row) for name, row in tree.files.items()}
    pinned = {name: dict(row) for name, row in GIT_FILES.items()}
    differs = sorted(set(files) ^ set(pinned)
                     | {name for name in set(files) & set(pinned) if files[name] != pinned[name]})
    intake._require(not differs, f"Git tree is not the pinned build: {differs[:8]}")
    try:
        seen = set()
        for current, _, names in os.walk(tree.root):
            for name in names:
                seen.add((Path(current) / name).relative_to(tree.root).as_posix())
        intake._require(seen == files.keys(), "Git tree folder differs from its inventory")
        for name, row in files.items():
            intake._require(_measure_file(tree.root / name) == row,
                            f"Git tree file {name} differs from its inventory")
        with producer._regular(tree.archive) as stream:
            raw = stream.read(formats.MAX_EXTRA_BYTES + 1024 * 1024)
    except Refused:
        raise
    except (OSError, producer.Refused):
        raise Refused("Git tree cannot be read") from None
    intake._require(len(raw) == tree.archive_bytes and intake._sha(raw) == tree.archive_sha256,
                    "Git tree archive differs from its record")
    with tempfile.TemporaryDirectory() as scratch:
        formats.install_extra_tree(tree.archive, Path(scratch) / "tree", files)
    return raw
