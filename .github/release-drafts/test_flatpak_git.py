"""Git for the Flatpak: the reviewed pins, the tree and its build.

The stand-in tests build the tree from a fixture ``make install`` output, so
they test the classification, copying, archive and refusals, not the real
file lists. ``RealGitTests`` builds Git in the pinned Sdk twice, puts it in a
Flatpak twice and runs the commands Work Items runs inside the installed
bundle. It is skipped without ``INTCAD_FLATPAK_RUNTIME_HOME`` (where the
runtime and Sdk are, or will be, installed). Without the pinned flatpak and
ostree, the Jammy icon validator or a sandbox it skips too, through
``real_tools``, so ``INTCAD_REQUIRE_REAL_TOOLS=1`` turns that into a failure.
"""

import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import flatpak_git as git
import linux_tar_formats as formats
import package_assemble_fanout as fanout
import package_tools
import real_tools
from test_package_tools import Opener, entry, lock_bytes, sha, tar_bytes

HERE = Path(__file__).resolve().parent
LOCK = package_tools.load_tool_lock(HERE / "package_tools.lock.json")
SDK = "a85a0c893626c65b93e03268a8e869fc179315687d179f8d6807660f1cadc23f"
SOURCE = {
    "COPYING": b"GNU GENERAL PUBLIC LICENSE Version 2\n",
    "LGPL-2.1": b"GNU LESSER GENERAL PUBLIC LICENSE Version 2.1\n",
    "sha1dc/LICENSE.txt": b"MIT License\n",
    "reftable/LICENSE": b"BSD 3-Clause\n",
    # Notices inside sources: the licence header, then code.
    "xdiff/xhistogram.c": b"".join(b"EDL line %d\n" % n for n in range(1, 42)) + b"int code;\n",
    "khash.h": b"".join(b"MIT line %d\n" % n for n in range(1, 25)) + b"#define kh\n",
    "version": b"2.56.1\n",
}


def source_archive():
    return tar_bytes([(f"{git.SOURCE_ROOT}/{name}", "file", raw, 0o644)
                      for name, raw in SOURCE.items()], "w:xz")


def installed_tree(root, *, extra=(), linked=True):
    """Write what ``make install`` leaves below ``DESTDIR/app`` for the fixture."""
    program = b"\x7fELF fixture git\n"
    remote = b"\x7fELF fixture remote-http\n"
    names = [*set(git.SHIPPED.values()), *git.OMITTED,
             *(prefix + "fixture" for prefix in git.INSTALLED_PREFIXES + git.OMITTED_PREFIXES),
             *extra]
    for name in names:
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if path.exists():
            continue
        if name.endswith("bin/git"):
            path.write_bytes(program)
        elif name.endswith("git-remote-http"):
            path.write_bytes(remote)
        else:
            path.write_bytes(f"fixture {name}\n".encode())
        path.chmod(0o755 if "bin/" in name or "git-core/" in name else 0o644)
    # Git's install hard-links the dashed built-ins and the remote-curl aliases.
    for alias, target in (("bin/git-upload-pack", "bin/git"),
                          ("bin/git-receive-pack", "bin/git"),
                          ("libexec/git-core/git", "bin/git"),
                          ("libexec/git-core/git-remote-https",
                           "libexec/git-core/git-remote-http")):
        (root / alias).unlink()
        if linked:
            os.link(root / target, root / alias)
        else:
            shutil.copy2(root / target, root / alias)
    return root


def source_tree(root):
    for name, raw in SOURCE.items():
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_bytes(raw)
    return root


class ReviewedPinTests(unittest.TestCase):
    def test_source_archive_is_a_measured_lock_entry(self):
        tool = LOCK.tool(git.SOURCE_TOOL)
        self.assertEqual(
            (tool.version, tool.url, tool.bytes, tool.sha256, tool.format, tool.runner),
            ("2.56.1", "https://www.kernel.org/pub/software/scm/git/git-2.56.1.tar.xz",
             8494608,
             "sha256:f0b0bf89264b9bd2e1c640363e7529643989da76281600473c50745cd34a607f",
             "tar.xz", None))
        self.assertTrue(tool.measured)
        self.assertEqual(git.GIT_VERSION, "2.56.1")
        self.assertEqual(git.SOURCE_ROOT, "git-2.56.1")

    def test_build_inputs_are_pinned(self):
        self.assertEqual((git.SDK_REF, git.SDK_COMMIT), ("org.gnome.Sdk/x86_64/51", SDK))
        self.assertEqual(fanout.FLATPAK_RUNTIME_COMMITS["sdk"], git.SDK_COMMIT)
        self.assertEqual(fanout.FLATPAK_SDK, git.SDK_REF)
        # Every member of the signed release archive has this time.
        self.assertEqual(git.SOURCE_DATE_EPOCH, 1794284256)
        self.assertEqual(git.MAKE_FLAGS, (
            "prefix=/app", "NO_RUST=YesPlease", "NO_PERL=YesPlease", "NO_PYTHON=YesPlease",
            "NO_TCLTK=YesPlease", "NO_GETTEXT=YesPlease", "SKIP_DASHED_BUILT_INS=YesPlease",
            "NO_BASH_COMPLETION=YesPlease", "CFLAGS=-O2"))
        self.assertEqual(git.BUILD_ENVIRONMENT, (
            "PATH=/usr/bin", "LC_ALL=C", "TZ=UTC", "SOURCE_DATE_EPOCH=1794284256"))
        flags = " ".join(git.MAKE_FLAGS)
        for line in (f'make -j"$3" {flags} all', f"make {flags} strip",
                     f'make {flags} DESTDIR="$2" install'):
            self.assertIn(line, git.RECIPE)
        self.assertEqual(git.ENVIRONMENT, (
            ("GIT_EXEC_PATH", "/app/libexec/git-core"),
            ("GIT_TEMPLATE_DIR", "/app/share/git-core/templates")))

    def test_pinned_tree_is_what_work_items_runs_and_its_notices(self):
        names = set(git.GIT_FILES)
        # git on PATH; in Git's exec path, git itself (re-exec) and the
        # dashed programs a local fetch or push starts, so neither needs /app/bin.
        copies = {"bin/git", "libexec/git-core/git", "libexec/git-core/git-upload-pack",
                  "libexec/git-core/git-receive-pack"}
        programs = copies | {"libexec/git-core/git-remote-http",
                             "libexec/git-core/git-remote-https"}
        notices = {"share/doc/intcad/" + name for name in (
            "GIT-COPYING.txt", "GIT-LGPL-2.1.txt", "GIT-SHA1DC-LICENSE.txt",
            "GIT-REFTABLE-LICENSE.txt", "GIT-XHISTOGRAM-LICENSE.txt",
            "GIT-KHASH-LICENSE.txt", "GIT-SOURCE.txt")}
        templates = {name for name in names if name.startswith("share/git-core/templates/")}
        self.assertEqual(names, programs | notices | templates)
        self.assertIn("share/git-core/templates/info/exclude", templates)
        self.assertEqual(len(templates), 16)
        for name in programs:
            self.assertEqual(git.GIT_FILES[name]["mode"], "0755", name)
        # The dashed built-ins are copies of git, https a copy of http.
        self.assertEqual({git.GIT_FILES[name]["sha256"] for name in copies},
                         {git.GIT_FILES["bin/git"]["sha256"]})
        self.assertEqual(git.GIT_FILES["libexec/git-core/git-remote-http"],
                         git.GIT_FILES["libexec/git-core/git-remote-https"])
        formats.check_extra_inventory(dict(git.GIT_FILES))
        # The lane accepts exactly the notices this module ships.
        self.assertEqual(formats.EXTRA_NOTICES, frozenset([*git.NOTICES, git.SOURCE_NOTICE]))

    def test_notices_cover_the_licences_compiled_into_the_programs(self):
        # Whole licence files, and the notice headers of two sources whose
        # licences require the notice in a binary distribution: EDL-1.0
        # (xdiff/xhistogram.c, always built) and MIT (khash.h, in git).
        doc = "share/doc/intcad/"
        self.assertEqual(dict(git.NOTICES), {
            doc + "GIT-COPYING.txt": ("COPYING", None),
            doc + "GIT-LGPL-2.1.txt": ("LGPL-2.1", None),
            doc + "GIT-SHA1DC-LICENSE.txt": ("sha1dc/LICENSE.txt", None),
            doc + "GIT-REFTABLE-LICENSE.txt": ("reftable/LICENSE", None),
            doc + "GIT-XHISTOGRAM-LICENSE.txt": ("xdiff/xhistogram.c", (1, 41)),
            doc + "GIT-KHASH-LICENSE.txt": ("khash.h", (1, 24)),
        })


class TreeTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.tool = package_tools.load_tool_lock(self.write_lock()).tool(git.SOURCE_TOOL)

    def write_lock(self):
        path = self.root / "lock.json"
        path.write_bytes(lock_bytes([entry(git.SOURCE_TOOL, source_archive(), "tar.xz")]))
        return path

    def compose(self, name="tree", **options):
        installed = installed_tree(self.root / f"{name}-install", **options)
        source = source_tree(self.root / f"{name}-source")
        return git.compose_tree(installed, source, self.root / name, self.tool)

    def test_tree_is_the_selection_copied_without_links_and_the_notices(self):
        files = self.compose()
        tree = self.root / "tree"
        expected = {*git.SHIPPED, *(prefix + "fixture" for prefix in git.INSTALLED_PREFIXES),
                    *git.NOTICES, git.SOURCE_NOTICE}
        self.assertEqual(set(files), expected)
        for name, row in files.items():
            info = (tree / name).lstat()
            self.assertEqual((info.st_nlink, info.st_size, f"{info.st_mode & 0o777:04o}"),
                             (1, row["size"], row["mode"]), name)
            self.assertEqual(sha((tree / name).read_bytes()), row["sha256"])
        self.assertEqual((tree / "share/doc/intcad/GIT-COPYING.txt").read_bytes(),
                         SOURCE["COPYING"])
        # Notice excerpts are the exact header lines of their sources.
        self.assertEqual((tree / "share/doc/intcad/GIT-XHISTOGRAM-LICENSE.txt").read_bytes(),
                         b"".join(SOURCE["xdiff/xhistogram.c"].splitlines(True)[:41]))
        self.assertEqual((tree / "share/doc/intcad/GIT-KHASH-LICENSE.txt").read_bytes(),
                         b"".join(SOURCE["khash.h"].splitlines(True)[:24]))
        for name in ("libexec/git-core/git", "libexec/git-core/git-upload-pack",
                     "libexec/git-core/git-receive-pack"):
            self.assertEqual((tree / name).read_bytes(), (tree / "bin/git").read_bytes())
        notice = (tree / git.SOURCE_NOTICE).read_text()
        for text in ("Git 2.56.1", self.tool.url, self.tool.sha256.removeprefix("sha256:"),
                     str(self.tool.bytes), git.SDK_REF, git.SDK_COMMIT,
                     "SOURCE_DATE_EPOCH=1794284256", " ".join(git.MAKE_FLAGS)):
            self.assertIn(text, notice)
        formats.check_extra_inventory(files)
        # Hard links or copies in the install give the same tree.
        self.assertEqual(self.compose("copied", linked=False), files)

    def test_refuses_an_unexpected_or_missing_git_file(self):
        with self.assertRaisesRegex(git.Refused, "unexpected Git file"):
            self.compose("new", extra=("libexec/git-core/git-new-helper",))
        installed = installed_tree(self.root / "missing-install")
        (installed / "libexec/git-core/git-remote-http").unlink()
        with self.assertRaisesRegex(git.Refused, "missing"):
            git.compose_tree(installed, source_tree(self.root / "missing-source"),
                             self.root / "missing", self.tool)
        installed = installed_tree(self.root / "link-install")
        (installed / "bin/git-upload-pack").unlink()
        (installed / "bin/git-upload-pack").symlink_to("git")
        with self.assertRaisesRegex(git.Refused, "regular file"):
            git.compose_tree(installed, source_tree(self.root / "link-source"),
                             self.root / "link", self.tool)

    def test_archive_is_deterministic_and_read_back_by_the_lane(self):
        files = self.compose()
        first, second = self.root / "first.tar", self.root / "second.tar"
        git.write_archive(self.root / "tree", files, first)
        git.write_archive(self.root / "tree", files, second)
        self.assertEqual(first.read_bytes(), second.read_bytes())
        formats.install_extra_tree(first, self.root / "lane", files)
        with tarfile.open(first) as archive:
            self.assertEqual({(item.uid, item.gid, item.mtime, item.type) for item in archive},
                             {(0, 0, 0, tarfile.REGTYPE)})

    def test_the_job_artifact_is_read_back_as_the_pinned_tree(self):
        files = self.compose()
        archive = self.root / "artifact.tar"
        git.write_archive(self.root / "tree", files, archive)
        with patch.object(git, "GIT_FILES", files):
            tree = git.read_git_archive(archive, self.root / "read")
            self.assertEqual(dict(tree.files), files)
            self.assertEqual(tree.archive_sha256, sha(archive.read_bytes()))
            self.assertEqual(git.verify_git_tree(tree), archive.read_bytes())
        changed = {**files, "bin/git": {**files["bin/git"], "sha256": sha(b"another build")}}
        with patch.object(git, "GIT_FILES", changed), self.assertRaises(git.Refused):
            git.read_git_archive(archive, self.root / "read-changed")
        self.assertFalse((self.root / "read-changed" / "tree" / "bin/git").exists())

    def test_verify_requires_the_pinned_tree(self):
        files = self.compose()
        archive = self.root / "tree.tar"
        git.write_archive(self.root / "tree", files, archive)
        tree = git.GitTree(root=self.root / "tree", files=files, archive=archive,
                           archive_sha256=sha(archive.read_bytes()),
                           archive_bytes=archive.stat().st_size)
        with patch.object(git, "GIT_FILES", files):
            self.assertEqual(git.verify_git_tree(tree), archive.read_bytes())
        changed = dict(files)
        changed["bin/git"] = {**files["bin/git"], "sha256": sha(b"another build")}
        with patch.object(git, "GIT_FILES", changed), \
                self.assertRaisesRegex(git.Refused, "pinned"):
            git.verify_git_tree(tree)
        with patch.object(git, "GIT_FILES", files):
            (self.root / "tree/bin/git").write_bytes(b"\x7fELF fixture gix\n")
            with self.assertRaises(git.Refused):
                git.verify_git_tree(tree)
            with self.assertRaises(git.Refused):
                git.verify_git_tree({"files": files})


class FakeSdk:
    """Stand in for the host's flatpak: deploys the Sdk and 'builds' the fixture."""

    def __init__(self, case, commit=SDK, **install):
        self.case, self.commit, self.install = case, commit, install
        self.calls, self.deployed = [], False

    def __call__(self, argv, *, env, timeout):
        self.calls.append(argv)
        self.case.assertEqual(set(env), {"HOME", "XDG_RUNTIME_DIR", "PATH", "LC_ALL"})
        if "update" in argv:
            self.deployed = True
        if "--show-commit" in argv:
            return (0, (self.commit + "\n").encode()) if self.deployed else (1, b"")
        if "run" in argv:
            source, destination = Path(argv[-3]), Path(argv[-2])
            self.case.assertTrue((source / "COPYING").is_file())
            installed_tree(destination / "app", **self.install)
            return 0, b"build log\n"
        return 0, b""


class BuildTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        raw = source_archive()
        row = entry(git.SOURCE_TOOL, raw, "tar.xz")
        flatpak = b"fixture flatpak\n"
        rows = [row, entry("flatpak", b"deb", "deb", executable={
            "path": "usr/bin/flatpak", "sha256": sha(flatpak)})]
        (self.root / "lock.json").write_bytes(lock_bytes(rows))
        self.lock = package_tools.load_tool_lock(self.root / "lock.json")
        self.opener = Opener({row["url"]: raw})
        self.flatpak = self.root / "host-flatpak"
        self.flatpak.write_bytes(flatpak)

    def build(self, runner, name="build", **options):
        return fanout.build_git_tree(self.lock, self.root / "home", self.root / name,
                                     runner=runner, opener=self.opener,
                                     flatpak=options.pop("flatpak", self.flatpak), **options)

    def pinned(self):
        """The fixture build's own tree, as the pin a review would record."""
        installed = installed_tree(self.root / "pin-install")
        source = source_tree(self.root / "pin-source")
        return git.compose_tree(installed, source, self.root / "pin",
                                self.lock.tool(git.SOURCE_TOOL))

    def test_builds_in_the_pinned_sdk_without_network_and_checks_the_pin(self):
        runner, pinned = FakeSdk(self), self.pinned()
        with patch.object(git, "GIT_FILES", pinned):
            tree = self.build(runner)
            again = self.build(FakeSdk(self), "again")
        self.assertEqual(dict(tree.files), pinned)
        self.assertEqual((tree.archive_sha256, tree.archive_bytes),
                         (again.archive_sha256, again.archive_bytes))
        self.assertEqual(sha(tree.archive.read_bytes()), tree.archive_sha256)
        joined = [" ".join(str(part) for part in argv) for argv in runner.calls]
        self.assertTrue(any(f"--commit={SDK} runtime/org.gnome.Sdk/x86_64/51" in line
                            for line in joined))
        build = next(argv for argv in runner.calls if "run" in argv)
        self.assertIn("--unshare=network", build)
        self.assertIn("--command=/usr/bin/env", build)
        self.assertIn("org.gnome.Sdk/x86_64/51", build)
        after = build[build.index("org.gnome.Sdk/x86_64/51") + 1:]
        self.assertEqual(after[:1 + len(git.BUILD_ENVIRONMENT)],
                         ["-i", *git.BUILD_ENVIRONMENT])
        self.assertEqual(after[len(git.BUILD_ENVIRONMENT) + 1:][:4],
                         ["/bin/sh", "-euc", git.RECIPE, "sh"])

    def test_refuses_a_build_that_is_not_the_pinned_tree(self):
        pinned = self.pinned()
        with patch.object(git, "GIT_FILES", pinned):
            with self.assertRaisesRegex(git.Refused, "unexpected Git file"):
                self.build(FakeSdk(self, extra=("libexec/git-core/git-new",)), "new")
            with self.assertRaisesRegex(git.Refused, "Sdk commit"):
                self.build(FakeSdk(self, commit="0" * 64), "other-sdk")
            other = self.root / "other-flatpak"
            other.write_bytes(b"another program")
            with self.assertRaisesRegex(git.Refused, "pinned flatpak"):
                self.build(FakeSdk(self), "other-flatpak-build", flatpak=other)
        changed = {**pinned, "bin/git": {**pinned["bin/git"], "sha256": sha(b"x")}}
        with patch.object(git, "GIT_FILES", changed), \
                self.assertRaisesRegex(git.Refused, "pinned"):
            self.build(FakeSdk(self), "changed")


# Each command Work Items runs (desktop/crates/project/src/work_items), in a
# scratch repository in the sandbox, with the app-wide options of git_program().
WORK_ITEMS_SCRIPT = r"""
set -eu
G() { git -c core.fsmonitor=false -c core.autocrlf=false -c core.eol=lf -c core.safecrlf=false "$@"; }
cd "$1"
rm -rf repo remote.git
G init -q -b main repo
cd repo
G config user.name "Fixture Person"
G config user.email fixture@example.invalid
echo one > a.txt
G add a.txt
G commit -q -m first
G log --oneline
G version
G rev-parse --show-toplevel --absolute-git-dir --git-common-dir HEAD
G config --show-scope --includes --null --get-regexp '^user\.' >/dev/null
G var GIT_AUTHOR_IDENT >/dev/null
G symbolic-ref HEAD
G check-ref-format refs/heads/work/x
echo two > b.txt
blob=$(printf 'design\n' | G hash-object -w --stdin)
G update-index --add --cacheinfo 100644,"$blob",c.txt
tree=$(G write-tree)
G ls-tree --full-tree -z "$tree" >/dev/null
commit=$(echo second | G commit-tree "$tree" -p HEAD)
printf 'start\nupdate refs/heads/defs %s\nprepare\ncommit\n' "$commit" | G update-ref --stdin >/dev/null
G show-ref refs/heads/defs
G for-each-ref --format='%(refname)' refs/heads
printf '%s\n' "$blob" | G cat-file --batch >/dev/null
printf '%s\n' "$commit" | G cat-file --batch-check='%(objecttype)'
G read-tree HEAD
G status --porcelain=v1 -z -M >/dev/null
G ls-files -s -z >/dev/null
G check-attr -a -- a.txt
G diff-index --cached HEAD >/dev/null
G diff-tree -r HEAD defs >/dev/null
G diff HEAD defs --stat >/dev/null
G rev-list --count HEAD defs
G merge-base HEAD defs
G show --stat defs >/dev/null
G add b.txt
G commit -q -m third
G switch -q -c side
echo side > a.txt
G commit -q -am side
G switch -q main
G merge --no-ff --no-commit --no-edit side >/dev/null
G commit -q -m merged
echo r > r.txt
G add r.txt
G commit -q -m added
G revert --no-edit HEAD >/dev/null
G restore --source=HEAD~2 -- a.txt
G checkout -- a.txt
G rm -q b.txt
G commit -q -m removed
printf '1\n2\n3\n4\n5\n' > base; printf 'one\n2\n3\n4\n5\n' > ours; printf '1\n2\n3\n4\nfive\n' > theirs
G merge-file -p ours base theirs >/dev/null
rm base ours theirs
G worktree add -q ../linked -b linked
G worktree list --porcelain -z >/dev/null
G worktree remove ../linked
G tag v1
G notes add -m note HEAD
G branch --list >/dev/null
G init -q --bare ../remote.git
G remote add origin ../remote.git
G push -q --porcelain --no-force origin main:refs/heads/task/main >/dev/null
G fetch -q --prune origin '+refs/heads/task/*:refs/remotes/origin/task/*'
G rev-parse origin/task/main
# Re-exec and the local transport from Git's exec path alone, without /app/bin.
env PATH=/usr/bin /app/libexec/git-core/git push -q --no-force origin main:refs/heads/task/again
env PATH=/usr/bin /app/libexec/git-core/git fetch -q origin '+refs/heads/task/*:refs/remotes/origin/task/*'
G rev-parse origin/task/again
echo WORK-ITEMS-OK
"""


class RealGitTests(unittest.TestCase):
    def setUp(self):
        home = os.environ.get("INTCAD_FLATPAK_RUNTIME_HOME")
        if not home:
            self.skipTest("needs INTCAD_FLATPAK_RUNTIME_HOME")
        self.home = Path(home)
        for name in ("flatpak", "ostree"):
            path = Path("/usr/bin") / name
            if not path.is_file() or sha(path.read_bytes()) != LOCK.tool(name).executable_sha256:
                real_tools.missing(f"needs the pinned {name} at {path}")
        if not Path("/usr/libexec/flatpak-validate-icon").is_file() or subprocess.run(
                ["bwrap", "--unshare-ipc", "--unshare-net", "--unshare-pid", "--ro-bind", "/",
                 "/", "--tmpfs", "/tmp", "--proc", "/proc", "--dev", "/dev", "true"],
                capture_output=True).returncode:
            real_tools.missing("needs the Jammy flatpak package and a host where bwrap may "
                               "create its sandbox")
        temporary = tempfile.TemporaryDirectory(dir=os.environ.get("INTCAD_REAL_WORK"))
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def documents(self):
        """The folder ``--filesystem=xdg-documents`` shares, as flatpak finds it.

        Flatpak shares it only when the user's ``user-dirs.dirs`` names it, so
        a Flatpak home without that file gets one naming ``~/Documents``.
        """
        dirs = self.home / ".config" / "user-dirs.dirs"
        if not dirs.exists():
            dirs.parent.mkdir(parents=True, exist_ok=True)
            dirs.write_text('XDG_DOCUMENTS_DIR="$HOME/Documents"\n')
        for line in dirs.read_text().splitlines():
            if line.startswith("XDG_DOCUMENTS_DIR="):
                value = line.split("=", 1)[1].strip('"')
                return Path(value.replace("$HOME", str(self.home)))
        self.fail(f"{dirs} names no documents folder: add XDG_DOCUMENTS_DIR")

    def flatpak(self, *argv, cwd=None):
        env = {"HOME": str(self.home), "XDG_RUNTIME_DIR": str(self.home / "run"),
               "PATH": "/usr/bin:/bin", "LC_ALL": "C"}
        return subprocess.run(["/usr/bin/dbus-run-session", "--", "/usr/bin/flatpak", *argv],
                              env=env, cwd=cwd, capture_output=True, timeout=600)

    def test_pinned_git_builds_twice_and_runs_work_items_commands_in_the_bundle(self):
        trees = [fanout.build_git_tree(LOCK, self.home, self.root / name)
                 for name in ("first", "second")]
        self.assertEqual(dict(trees[0].files), dict(git.GIT_FILES))
        self.assertEqual(trees[0].archive.read_bytes(), trees[1].archive.read_bytes())
        self.assertEqual(git.verify_git_tree(trees[1]), trees[0].archive.read_bytes())
        from test_linux_real_tools import FILES, TREE
        tools = {name: Path("/usr/bin") / name for name in ("flatpak", "ostree")}
        metadata = self.root / "metadata"
        metadata.write_bytes(fanout._flatpak_metadata())
        assets = {**tools, "metadata": metadata}
        pins = {name: sha(path.read_bytes()) for name, path in assets.items()}
        packages = []
        for index, name in enumerate(("out", "again")):
            stage = self.root / f"stage-{name}"
            for path, (raw, mode) in TREE.items():
                (stage / path).parent.mkdir(parents=True, exist_ok=True)
                (stage / path).write_bytes(raw)
                (stage / path).chmod(int(mode, 8))
            for path in [stage, *stage.rglob("*")]:
                if path.is_dir():
                    path.chmod(0o755)
                # Another day's file times: the bundle must not depend on them.
                os.utime(path, (1_600_000_000 + 86_400 * index,) * 2)
            formats.install_extra_tree(trees[index].archive, self.root / f"extra-{name}",
                                       dict(trees[index].files))
            (self.root / name).mkdir()
            packages.append(formats.produce_flatpak(
                stage, FILES, assets=assets, pins=pins, version="0.1.4",
                extra=(self.root / f"extra-{name}", dict(trees[index].files)),
                output=self.root / name / "intcad-0.1.4-linux-x86_64.flatpak"))
        self.assertEqual(packages[0].read_bytes(), packages[1].read_bytes(),
                         "two builds of the same approved inputs differ")
        # Install it into the pinned runtime and run Git as the application would.
        fanout.deploy_flatpak_runtime(self.home, fanout.FLATPAK_RUNTIME,
                                      fanout.FLATPAK_RUNTIME_COMMITS["runtime"])
        # flatpak 1.12 refuses to reinstall a bundle whose commit is installed.
        self.flatpak("uninstall", "--user", "-y", "--noninteractive", formats.APP_ID)
        done = self.flatpak("install", "--user", "-y", "--noninteractive", "--reinstall",
                            "--bundle", str(packages[0]))
        self.assertEqual(done.returncode, 0, done.stderr.decode()[-2000:])
        run = ("run", "--user", "--no-a11y-bus", "--no-documents-portal", "--command=sh",
               formats.APP_ID, "-c")
        done = self.flatpak(*run, 'command -v git; git --version; printf "%s\\n" '
                            '"$GIT_EXEC_PATH" "$GIT_TEMPLATE_DIR"; git --exec-path')
        self.assertEqual(done.returncode, 0, done.stderr.decode()[-2000:])
        self.assertEqual(done.stdout.decode().splitlines(), [
            "/app/bin/git", "git version 2.56.1", "/app/libexec/git-core",
            "/app/share/git-core/templates", "/app/libexec/git-core"])
        documents = self.documents() / "intcad-git-check"
        documents.mkdir(parents=True, exist_ok=True)
        done = self.flatpak(*run, WORK_ITEMS_SCRIPT, "sh", str(documents))
        self.assertEqual(done.returncode, 0, (done.stdout + done.stderr).decode()[-3000:])
        self.assertEqual(done.stdout.decode().splitlines()[-1], "WORK-ITEMS-OK")
        # The HTTPS helper loads the Platform's libcurl and expat and its CA store.
        done = self.flatpak(*run, "ldd /app/bin/git /app/libexec/git-core/git-remote-https")
        self.assertEqual(done.returncode, 0, done.stderr.decode()[-2000:])
        libraries = done.stdout.decode()
        self.assertNotIn("not found", libraries)
        for name in ("libcurl.so.4", "libexpat.so.1", "libssl.so.3", "libz.so.1"):
            self.assertIn(f"{name} => /usr/lib/x86_64-linux-gnu/{name}", libraries)
        done = self.flatpak(*run, "git ls-remote https://github.com/git/git.git HEAD")
        self.assertEqual(done.returncode, 0, done.stderr.decode()[-2000:])
        self.assertRegex(done.stdout.decode(), r"\A[0-9a-f]{40}\tHEAD\n\Z")


if __name__ == "__main__":
    unittest.main()
