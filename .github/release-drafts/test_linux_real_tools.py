"""The DEB, RPM and AppImage lanes with the real pinned packaging programs.

Every other test of these lanes uses stand-ins for nfpm, dpkg-deb, rpm,
rpm2cpio, appimagetool, unsquashfs and zsyncmake. These run the real chain on a small
synthetic tree, and only with the exact programs ``package_tools.lock.json``
pins: a program is looked for as ``$INTCAD_PINNED_TOOLS/<kit member>`` and
then ``/usr/bin/<kit member>``, and is used only if its SHA-256 is the lock's.
Otherwise the test is skipped and says which bytes it needs, or fails when
``INTCAD_REQUIRE_REAL_TOOLS=1`` (``real_tools.py``). Nothing is
downloaded. The programs also need their own shared libraries on the host
(for rpm, rpm2cpio and unsquashfs: the Jammy ``rpm`` and ``squashfs-tools``
packages). The Flatpak lane also needs the Jammy ``flatpak`` package's icon
validator and a host where ``bwrap`` may create a user namespace, because
``flatpak build-export`` checks every exported icon in a sandbox.
"""

from contextlib import contextmanager
import hashlib
import io
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zlib

import linux_appimage_producer as appimage
import linux_appimage_zsync as appimage_zsync
import linux_deb_producer as deb
import linux_tar_formats as formats
import package_assemble_fanout as fanout
import package_tools
import linux_format_readback as readback
import real_tools
from test_linux_appimage_producer import synthetic_appimage
from test_linux_format_readback import METAINFO, RECIPE, SCRIPT

HERE = Path(__file__).resolve().parent
LOCK = package_tools.load_tool_lock(HERE / "package_tools.lock.json")
# Kit member -> tool lock entry.
MEMBERS = {"nfpm": "nfpm", "dpkg-deb": "dpkg-deb", "rpm": "rpm",
           "rpm2cpio": "rpm2cpio", "appimagetool": "appimagetool",
           "runtime": "type2-runtime", "unsquashfs": "unsquashfs",
           "zsyncmake": "zsyncmake",
           "zstd": "zstd", "flatpak": "flatpak", "ostree": "ostree"}
APP = "ai.intgral.intcad"
# The candidate recipe's own contents: two programs and two trees.
CONTENTS = b"""contents:
  - src: ${STAGE}/usr/bin/intcad
    dst: /usr/bin/intcad
    file_info: { mode: 0755 }
  - src: ${STAGE}/usr/bin/intcad-cli
    dst: /usr/bin/intcad-cli
    file_info: { mode: 0755 }
  - src: ${STAGE}/usr/share/
    dst: /usr/share/
    type: tree
  - src: ${STAGE}/usr/lib/intcad
    dst: /usr/lib/intcad
    type: tree

"""
REAL_RECIPE = (RECIPE[:RECIPE.index(b"contents:")] + CONTENTS
               + RECIPE[RECIPE.index(b"scripts:"):])


def sha(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def png():
    """A valid 1x1 PNG."""
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(b"\0\0\0\0")) + chunk(b"IEND", b""))


TREE = {
    "bin/intcad": (b"\x7fELF fixture intcad\n", "0755"),
    "bin/intcad-cli": (b"\x7fELF fixture intcad-cli\n", "0755"),
    "lib/intcad/mastra-agent/node": (b"\x7fELF fixture node\n", "0755"),
    "lib/intcad/mastra-agent/agent/main.mjs": (b"export {}\n", "0644"),
    "lib/intcad/mastra-agent/node_modules/x/empty.js": (b"", "0644"),
    "lib/intcad/mastra-agent/node_modules/x/protocol.$.js": (b"// dollar\n", "0644"),
    "share/doc/intcad/NOTICE": (b"notice\n", "0644"),
    readback.APP_METAINFO: (METAINFO, "0644"),
    f"share/applications/{APP}.desktop": (
        b"[Desktop Entry]\nType=Application\nName=Intcad\nExec=intcad %f\n"
        b"Icon=ai.intgral.intcad\nCategories=Graphics;\n", "0644"),
    f"share/icons/hicolor/256x256/apps/{APP}.png": (png(), "0644"),
}
FILES = {name: {"size": len(raw), "mode": mode, "sha256": sha(raw)}
         for name, (raw, mode) in TREE.items()}


def pinned(member):
    """Return the host's copy of one pinned program, or skip the test."""
    tool = LOCK.tool(MEMBERS[member])
    digest = tool.executable_sha256 or tool.sha256
    places = [Path("/usr/bin") / member]
    if os.environ.get("INTCAD_PINNED_TOOLS"):
        places.insert(0, Path(os.environ["INTCAD_PINNED_TOOLS"]) / member)
    for place in places:
        if place.is_file() and sha(place.read_bytes()) == digest:
            return place
    real_tools.missing(
        f"needs the pinned {member} ({tool.name} {tool.version}, {digest}); "
        f"no such bytes at {', '.join(map(str, places))}")


class RealToolTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()

    def kit(self, members, recipes):
        """Return the lane's assets: the pinned programs and the given recipes."""
        assets = {name: pinned(name) for name in members}
        for name, raw in recipes.items():
            assets[name] = self.root / name
            assets[name].write_bytes(raw)
        return assets

    def stage(self, lane, assets, files=None):
        """Stand in for the verified stage only: the tree and its approval."""
        approval = {"binding": {"version": "0.1.4"}, "files": files or FILES,
                    "tools": {name: sha(path.read_bytes())
                              for name, path in assets.items()}}

        calls = []

        @contextmanager
        def staged(*args, **kwargs):
            calls.append(None)
            tree = Path(tempfile.mkdtemp(dir=kwargs["workspace"]))
            for name, (raw, mode) in TREE.items():
                path = tree / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(raw)
                path.chmod(int(mode, 8))
            for path in [tree, *tree.rglob("*")]:
                if path.is_dir():
                    path.chmod(0o755)
                # Each staging has other file times, as on another day.
                moment = 1_600_000_000 + 86_400 * len(calls) + len(path.name)
                os.utime(path, (moment, moment))
            yield tree, approval

        return patch.object(lane, "verified_format_stage", side_effect=staged)

    def twice(self, lane, assets, **options):
        """Build the same approved inputs twice; return the first package."""
        packages = []
        for name in ("out", "again"):
            with self.stage(lane, assets):
                packages.append(lane.produce(assets=assets, output=self.root / name,
                                             inputs={}, **options))
        self.assertEqual(packages[0].name, packages[1].name)
        self.assertEqual(
            hashlib.sha256(packages[0].read_bytes()).hexdigest(),
            hashlib.sha256(packages[1].read_bytes()).hexdigest(),
            "two builds of the same approved inputs differ")
        return packages[0]

    def changed(self):
        """An approval that differs from what the package really installs."""
        name = "lib/intcad/mastra-agent/agent/main.mjs"
        return {**FILES, name: {**FILES[name], "mode": "0755"}}

    def test_deb_through_the_pinned_nfpm_and_dpkg_deb(self):
        assets = self.kit(("nfpm", "dpkg-deb"),
                          {"nfpm.yaml": REAL_RECIPE, "postinst.sh": SCRIPT})
        package = self.twice(deb, assets)
        self.assertEqual(package.name, "intcad-0.1.4-linux-x86_64.deb")
        self.assertEqual(package.read_bytes()[:8], b"!<arch>\n")
        with self.stage(deb, assets, self.changed()), \
                self.assertRaises(deb.Refused):
            deb.produce(assets=assets, output=self.root / "changed", inputs={})
        self.assertFalse((self.root / "changed").exists())
        # The expectations come from the pinned recipe and hook file: another
        # dependency and another script are read back as what was declared.
        other = self.kit(("nfpm", "dpkg-deb"), {
            "nfpm.yaml": REAL_RECIPE.replace(b"- libc6 (>= 2.35)", b"- libc6 (>= 2.36)"),
            "postinst.sh": SCRIPT + b"# changed hook\n"})
        with self.stage(deb, other):
            deb.produce(assets=other, output=self.root / "other", inputs={})

    def test_rpm_through_the_pinned_nfpm_rpm_and_rpm2cpio(self):
        assets = self.kit(("nfpm", "rpm", "rpm2cpio"),
                          {"nfpm.yaml": REAL_RECIPE, "postinst.sh": SCRIPT})
        statuses, names = [], []
        real_status, real_verify = deb._run_status, deb.verify_rpm_data

        def status(argv, **options):
            statuses.append(real_status(argv, **options))
            return statuses[-1]

        def verify(stream, files):
            head = stream.read(256)
            stream.seek(0)
            names.append(head[110:head.index(b"\0", 110)])
            return real_verify(stream, files)

        with patch.object(deb, "_run_status", side_effect=status), \
                patch.object(deb, "verify_rpm_data", side_effect=verify):
            package = self.twice(deb, assets, format_name="rpm")
        self.assertEqual(package.name, "intcad-0.1.4-linux-x86_64.rpm")
        # The pinned pair's known behaviour, which the lane is written for:
        # rpm2cpio exits 1 on nfpm's archive size, and members are absolute.
        self.assertEqual(statuses, [1, 1])
        self.assertEqual(names, [b"/usr/bin/intcad"] * 2)
        with self.stage(deb, assets, self.changed()), \
                self.assertRaisesRegex(deb.Refused, "RPM header"):
            deb.produce(assets=assets, output=self.root / "changed", inputs={},
                        format_name="rpm")
        self.assertFalse((self.root / "changed").exists())

    def test_appimage_through_the_pinned_appimagetool_and_unsquashfs(self):
        assets = self.kit(("appimagetool", "runtime", "unsquashfs"),
                          {"AppRun": b"#!/bin/sh\nexec \"$(dirname \"$0\")/usr/bin/intcad\" \"$@\"\n"})
        package = self.twice(appimage, assets)
        self.assertEqual(package.name, "intcad-0.1.4-linux-x86_64.AppImage")
        self.assertEqual(package.read_bytes()[8:11], b"AI\x02")
        with self.stage(appimage, assets, self.changed()), \
                self.assertRaises(appimage.Refused):
            appimage.produce(assets=assets, output=self.root / "changed", inputs={})
        self.assertFalse((self.root / "changed").exists())

    def test_zsync_through_the_pinned_zsyncmake_is_deterministic(self):
        program = pinned("zsyncmake")
        name = "intcad-0.1.4-linux-x86_64.AppImage"
        source = self.root / name
        source.write_bytes(synthetic_appimage())
        lock = package_tools.load_tool_lock(HERE / "package_tools.lock.json")

        def fetched(lock_arg, tool_name, work, opener, **kwargs):
            self.assertEqual((lock_arg, tool_name), (lock, "zsyncmake"))
            self.assertTrue(Path(work).is_absolute())
            root = Path(work) / "root"
            destination = root / "usr/bin/zsyncmake"
            destination.parent.mkdir(parents=True)
            shutil.copyfile(program, destination)
            destination.chmod(0o755)
            return root

        packages = []
        with patch.object(appimage_zsync.package_tools, "fetch_tool", side_effect=fetched):
            for output in ("out", "again"):
                packages.append(appimage_zsync.produce(
                    source=source, output=self.root / output, version="0.1.4",
                    epoch=1700000000, lock=lock))
        self.assertEqual(packages[0].name, name + ".zsync")
        self.assertEqual(packages[0].read_bytes(), packages[1].read_bytes(),
                         "two zsyncmake runs on the same read-back bytes differ")
        facts = appimage_zsync.verify_zsync(
            packages[0].read_bytes(), name=name, length=source.stat().st_size,
            sha1=hashlib.sha1(source.read_bytes()).hexdigest(), epoch=1700000000)
        self.assertEqual(facts["name"], name)
        self.assertEqual(facts["epoch"], 1700000000)
        self.assertIn(b"Hash-Lengths: ", packages[0].read_bytes())

    def tree(self, name, moment):
        """Write the fixture tree, as the installed tarball, with given times."""
        root = self.root / name
        for path, (raw, mode) in TREE.items():
            target = root / path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(raw)
            target.chmod(int(mode, 8))
        for path in [root, *root.rglob("*")]:
            if path.is_dir():
                path.chmod(0o755)
            os.utime(path, (moment, moment))
        return root

    def test_arch_through_the_pinned_zstd(self):
        zstd = pinned("zstd")
        packages = []
        for index, name in enumerate(("out", "again")):
            packages.append(formats.produce_arch(
                self.tree(f"stage-{name}", 1_600_000_000 + 86_400 * index), FILES,
                version="0.1.4", dependencies=list(fanout.ARCH_DEPENDENCIES), zstd=zstd,
                zstd_digest=sha(zstd.read_bytes()),
                output=self.root / f"{name}.pkg.tar.zst"))
        self.assertEqual(packages[0].read_bytes(), packages[1].read_bytes(),
                         "two builds of the same approved inputs differ")
        decoded = subprocess.run([zstd, "-q", "-d", "-c", packages[0]], check=True,
                                 capture_output=True).stdout
        with tarfile.open(fileobj=io.BytesIO(decoded)) as archive:
            self.assertEqual(sorted(archive.getnames()),
                             sorted([".PKGINFO", *("usr/" + name for name in FILES)]))
            info = archive.extractfile(".PKGINFO").read().decode()
            self.assertEqual({(item.uid, item.gid, item.mtime) for item in archive},
                             {(0, 0, 0)})
        self.assertIn("pkgver = 0.1.4-1\n", info)
        self.assertEqual([line[9:] for line in info.splitlines()
                          if line.startswith("depend = ")], list(fanout.ARCH_DEPENDENCIES))
        changed = self.changed()
        with self.assertRaises(formats.Refused):
            formats.produce_arch(self.tree("stage-changed", 0), changed, version="0.1.4",
                                 dependencies=["glibc"], zstd=zstd,
                                 zstd_digest=sha(zstd.read_bytes()),
                                 output=self.root / "changed.pkg.tar.zst")

    def test_flatpak_through_the_pinned_flatpak_and_ostree(self):
        assets = self.kit(("flatpak", "ostree"), {"metadata": fanout._flatpak_metadata()})
        if not Path("/usr/libexec/flatpak-validate-icon").is_file():
            real_tools.missing("needs the Jammy flatpak package's icon validator")
        # The sandbox flatpak-validate-icon asks bwrap for.
        probe = subprocess.run(
            ["bwrap", "--unshare-ipc", "--unshare-net", "--unshare-pid", "--ro-bind", "/",
             "/", "--tmpfs", "/tmp", "--proc", "/proc", "--dev", "/dev", "true"],
            capture_output=True) if Path("/usr/bin/bwrap").is_file() else None
        if probe is None or probe.returncode:
            real_tools.missing("needs a host where bwrap may create a user namespace: "
                               "flatpak build-export validates icons in a sandbox")
        pins = {name: sha(path.read_bytes()) for name, path in assets.items()}
        packages = []
        for index, name in enumerate(("out", "again")):
            (self.root / name).mkdir()
            packages.append(formats.produce_flatpak(
                self.tree(f"stage-{name}", 1_600_000_000 + 86_400 * index), FILES,
                assets=assets, pins=pins, version="0.1.4",
                output=self.root / name / "intcad-0.1.4-linux-x86_64.flatpak"))
        self.assertEqual(packages[0].read_bytes(), packages[1].read_bytes(),
                         "two builds of the same approved inputs differ")
        self.assertEqual(packages[0].read_bytes()[:8], b"flatpak\0")
        with self.assertRaises(formats.Refused):
            formats.produce_flatpak(
                self.tree("stage-changed", 0), self.changed(), assets=assets, pins=pins,
                version="0.1.4", output=self.root / "changed.flatpak")
        # A permission added between the approval and the export reaches the
        # bundle's metadata, and the readback against the approved bytes sees it.
        real = subprocess.run

        def widened(argv, **options):
            if len(argv) > 1 and argv[1] == "build-finish":
                argv = [argv[0], argv[1], "--filesystem=home", *argv[2:]]
            return real(argv, **options)

        with patch.object(formats.subprocess, "run", side_effect=widened), \
                self.assertRaisesRegex(formats.Refused, "approved metadata"):
            formats.produce_flatpak(
                self.tree("stage-widened", 0), FILES, assets=assets, pins=pins,
                version="0.1.4", output=self.root / "widened.flatpak")
        self.assertFalse((self.root / "widened.flatpak").exists())


if __name__ == "__main__":
    unittest.main()
