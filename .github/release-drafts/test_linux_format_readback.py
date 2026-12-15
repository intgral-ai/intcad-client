import hashlib
import io
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import tarfile
import tempfile
import unittest

import linux_format_readback as readback


def pin(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def newc(name, raw, mode):
    """One newc cpio member, as rpm2cpio writes it."""
    path = name.encode() + b"\0"
    fields = [1, mode, 0, 0, 1, 0, len(raw), 0, 0, 0, 0, len(path), 0]
    header = b"070701" + "".join(f"{value:08x}" for value in fields).encode()
    return header + path + b"\0" * (-(len(header) + len(path)) % 4) + raw + b"\0" * (-len(raw) % 4)


TRAILER = newc("TRAILER!!!", b"", 0)
SCRIPT = b"#!/bin/sh\nexit 0\n"
MAINTAINER = "Intgral <https://github.com/intgral-ai/intcad>"
# Shaped like the candidate's desktop/packaging/linux/nfpm.yaml.
RECIPE = b"""# .deb and .rpm packages (nfpm).
name: intcad
arch: ${NFPM_ARCH}
platform: linux
version: ${VERSION}
version_schema: semver
release: 1
section: graphics
priority: optional
maintainer: ${SOLIDCRAFT_MAINTAINER}
vendor: Intgral
homepage: https://github.com/intgral-ai/intcad
description: |-
  Fixture description.

  release: 9 is text here, not a key.

# A comment between keys.
overrides:
  deb:
    depends:
      - libc6 (>= 2.35)
      - libvulkan1 | libegl1
      # A comment between items.
      - libgtk-3-0t64 | libgtk-3-0
    recommends:
      - xdg-desktop-portal
  rpm:
    # Soname provides.
    depends:
      - libX11.so.6()(64bit)
      - (libvulkan.so.1()(64bit) or libEGL.so.1()(64bit))
    recommends:
      - mesa-vulkan-drivers
      - xdg-desktop-portal

contents:
  - src: ${STAGE}/usr/bin/intcad
    dst: /usr/bin/intcad
    file_info: { mode: 0755 }
  - src: ${STAGE}/usr/share/
    dst: /usr/share/
    type: tree

scripts:
  postinstall: packaging/linux/postinst.sh
  postremove: packaging/linux/postinst.sh
"""
DECLARED = {
    "name": "intcad", "release": "1",
    "deb": {"depends": ["libc6 (>= 2.35)", "libvulkan1 | libegl1",
                        "libgtk-3-0t64 | libgtk-3-0"],
            "recommends": ["xdg-desktop-portal"]},
    "rpm": {"depends": ["libX11.so.6()(64bit)",
                        "(libvulkan.so.1()(64bit) or libEGL.so.1()(64bit))"],
            "recommends": ["mesa-vulkan-drivers", "xdg-desktop-portal"]},
}
FILES = {
    "bin/intcad": {"sha256": pin(b"exact"), "size": 5, "mode": "0755"},
    "lib/intcad/mastra-agent/empty.js": {"sha256": pin(b""), "size": 0, "mode": "0644"},
    "share/doc/intcad/NOTICE": {"sha256": pin(b"n"), "size": 1, "mode": "0644"},
}


def rpm_answers(files=FILES, version="0.1.4", declared=DECLARED, script=SCRIPT):
    """What the pinned rpm prints for each header query of an nfpm package."""
    listing = [f"100{row['mode'][1:]}\troot\troot\t{row['size']}\t"
               f"{row['sha256'][7:]}\t0\t\t/usr/{name}"
               for name, row in files.items()]
    listing += [f"40755\troot\troot\t4096\t\t0\t\t/{name}" for name in sorted(
        {str(parent) for name in files
         for parent in PurePosixPath("usr/" + name).parents} - {".", "usr", "usr/bin",
                                                                "usr/lib", "usr/share"})]
    relations = ([f"R\t{item}" for item in declared["rpm"]["depends"]]
                 + [f"P\t{declared['name']} = {version}-{declared['release']}"]
                 + [f"W\t{item}" for item in declared["rpm"]["recommends"]])
    summary = [declared["name"], version, declared["release"], "x86_64", "linux",
               "8", "/bin/sh", "/bin/sh",
               "".join(f"{tag}=0," for tag in readback.RPM_ABSENT)]
    return {"summary": ("\n".join(summary) + "\n").encode(),
            "relations": "".join(line + "\n" for line in relations).encode(),
            "files": "".join(line + "\n" for line in sorted(listing)).encode(),
            "postin": script, "postun": script}


def control_tar(files=FILES, version="0.1.4", declared=DECLARED, script=SCRIPT, *,
                fields=None, extra=(), owner=0, script_mode=0o755):
    """A DEB control archive as the pinned nfpm writes it."""
    control = {
        "Package": declared["name"], "Version": f"{version}-{declared['release']}",
        "Section": "graphics", "Priority": "optional", "Architecture": "amd64",
        "Maintainer": MAINTAINER, "Installed-Size": "0",
        "Depends": ", ".join(declared["deb"]["depends"]),
        "Recommends": ", ".join(declared["deb"]["recommends"]),
        "Homepage": "https://github.com/intgral-ai/intcad",
        "Description": "Fixture description.\n .\n More.",
    }
    control.update(fields or {})
    text = "".join(f"{key}: {value}\n" for key, value in control.items()
                   if value is not None).encode()
    sums = "".join(f"{'0' * 32}  usr/{name}\n" for name in files).encode()
    members = [("./control", text, 0o644), ("./md5sums", sums, 0o644),
               ("./postinst", script, script_mode), ("./postrm", script, script_mode),
               *extra]
    archive = io.BytesIO()
    with tarfile.open(fileobj=archive, mode="w") as tar:
        for name, raw, mode in members:
            item = tarfile.TarInfo(name)
            item.size, item.mode, item.uid, item.gid = len(raw), mode, owner, owner
            tar.addfile(item, io.BytesIO(raw))
    return archive.getvalue()


class LinuxFormatReadbackTests(unittest.TestCase):
    def test_rpm_cpio_accepts_the_member_names_the_pinned_nfpm_writes(self):
        # nfpm 2.47 (rpmpack 0.7.1) names each member by its absolute install
        # path and lists the directories of a tree; rpmbuild writes "./path".
        files = {"bin/intcad": {"sha256": pin(b"exact"), "size": 5, "mode": "0755"},
                 "share/doc/intcad/NOTICE": {"sha256": pin(b"n"), "size": 1, "mode": "0644"}}
        for prefix in ("/", "./"):
            with self.subTest(prefix=prefix):
                readback.verify_rpm_data(io.BytesIO(
                    newc(prefix + "usr/bin/intcad", b"exact", 0o100755)
                    + newc(prefix + "usr/share/doc/intcad", b"", 0o040755)
                    + newc(prefix + "usr/share/doc/intcad/NOTICE", b"n", 0o100644)
                    + TRAILER), files)

    def test_rpm_cpio_member_names_are_not_normalised(self):
        expected = {"bin/intcad": {"sha256": pin(b"exact"), "size": 5, "mode": "0755"}}
        good = newc("/usr/bin/intcad", b"exact", 0o100755)
        for name in ("/usr/../usr/bin/intcad", "//usr/bin/intcad", "/usr//bin/intcad",
                     "/./usr/bin/intcad", ".//usr/bin/intcad", "/usr/bin/./intcad",
                     "/usr/bin/intcad/", "../usr/bin/intcad", "/", "./", "."):
            with self.subTest(name=name), self.assertRaisesRegex(readback.Refused, "member path"):
                readback.verify_rpm_data(io.BytesIO(
                    newc(name, b"exact", 0o100755) + TRAILER), expected)
        # One file under two spellings, and two spellings in one archive.
        for second, error in (("/usr/bin/intcad", "duplicate"),
                              ("./usr/bin/intcad", "member path"),
                              ("usr/bin/intcad", "member path")):
            with self.subTest(second=second), self.assertRaisesRegex(readback.Refused, error):
                readback.verify_rpm_data(io.BytesIO(
                    good + newc(second, b"exact", 0o100755) + TRAILER), expected)

    def test_recipe_declarations_are_read_from_the_pinned_recipe(self):
        self.assertEqual(readback.recipe_declarations(RECIPE), DECLARED)
        cases = {
            "no name": RECIPE.replace(b"name: intcad\n", b""),
            "two releases": RECIPE.replace(b"vendor: Intgral", b"release: 2"),
            "release text": RECIPE.replace(b"release: 1", b"release: one"),
            "unknown key": RECIPE + b"provides:\n  - other\n",
            "top-level relation": RECIPE + b"conflicts:\n  - other\n",
            "format section": RECIPE + b"rpm:\n  compression: xz\n",
            "another format": RECIPE.replace(b"  rpm:", b"  apk:"),
            "relation kind": RECIPE.replace(b"    recommends:\n      - mesa",
                                            b"    provides:\n      - mesa"),
            "quoted item": RECIPE.replace(b"- libX11.so.6()(64bit)", b'- "libX11"'),
            "trailing comment": RECIPE.replace(b"- libX11.so.6()(64bit)",
                                               b"- libX11 # why"),
            "flow list": RECIPE.replace(b"    recommends:\n      - mesa-vulkan-drivers",
                                        b"    recommends: [a]\n      - mesa-vulkan-drivers"),
            "item outside a list": RECIPE.replace(b"  rpm:\n", b"  rpm:\n      - stray\n"),
            "other script": RECIPE.replace(b"postremove: packaging/linux/postinst.sh",
                                           b"postremove: packaging/linux/other.sh"),
            "extra script": RECIPE + b"  preinstall: packaging/linux/postinst.sh\n",
            "no scripts": RECIPE[:RECIPE.index(b"scripts:")],
            "tab": RECIPE.replace(b"  deb:", b"\tdeb:"),
            "carriage return": RECIPE.replace(b"\n", b"\r\n"),
            "not text": b"\xff" + RECIPE,
        }
        for label, raw in cases.items():
            with self.subTest(label), self.assertRaisesRegex(readback.Refused, "recipe"):
                readback.recipe_declarations(raw)

    def check_rpm(self, answers):
        readback.verify_rpm_header(answers, FILES, version="0.1.4",
                                   recipe=DECLARED, script=SCRIPT)

    def test_rpm_header_equals_the_document_and_the_recipe(self):
        good = rpm_answers()
        self.check_rpm(good)
        notice = b"/usr/share/doc/intcad/NOTICE\n"
        row = next(line for line in good["files"].split(b"\n") if line.endswith(notice[:-1]))
        fields = row.split(b"\t")

        def files(index, value):
            changed = list(fields)
            changed[index] = value
            return good["files"].replace(row, b"\t".join(changed))

        def summary(index, value):
            lines = good["summary"].split(b"\n")
            lines[index] = value
            return b"\n".join(lines)

        def flag(name):
            self.assertIn(name, readback.RPM_ABSENT)
            return summary(8, "".join(
                f"{tag}={int(tag == name)}," for tag in readback.RPM_ABSENT).encode())

        cases = {
            "name": ("summary", summary(0, b"other")),
            "version": ("summary", summary(1, b"0.1.5")),
            "release": ("summary", summary(2, b"2")),
            "arch": ("summary", summary(3, b"noarch")),
            "digest algorithm": ("summary", summary(5, b"1")),
            "script interpreter": ("summary", summary(6, b"/usr/bin/python3")),
            **{f"{name} present": ("summary", flag(name)) for name in (
                "EPOCH", "PREIN", "PREUN", "PRETRANS", "POSTTRANS", "VERIFYSCRIPT",
                "TRIGGERNAME", "FILETRIGGERNAME", "TRANSFILETRIGGERNAME",
                "FILECAPS", "CONFLICTNAME", "OBSOLETENAME", "SUGGESTNAME")},
            "extra requirement": ("relations", good["relations"] + b"R\t/bin/bash\n"),
            "missing requirement": ("relations", good["relations"].replace(
                b"R\tlibX11.so.6()(64bit)\n", b"")),
            "extra provide": ("relations", good["relations"] + b"P\tsolidcraft\n"),
            "other provide": ("relations", good["relations"].replace(
                b"intcad = 0.1.4-1", b"intcad = 0.1.4-2")),
            "extra recommendation": ("relations", good["relations"] + b"W\tother\n"),
            "unknown relation": ("relations", good["relations"] + b"X\tother\n"),
            "post-install script": ("postin", SCRIPT + b"curl example.invalid\n"),
            "post-remove script": ("postun", b""),
            "file mode": ("files", files(0, b"104755")),
            "file owner": ("files", files(1, b"daemon")),
            "file group": ("files", files(2, b"staff")),
            "file size": ("files", files(3, b"2")),
            "file digest": ("files", files(4, pin(b"other")[7:].encode())),
            "file flags": ("files", files(5, b"1")),
            "link target": ("files", files(6, b"/etc/passwd")),
            "missing file": ("files", good["files"].replace(row + b"\n", b"")),
            "duplicate file": ("files", good["files"] + row + b"\n"),
            "extra file": ("files", good["files"] + b"\t".join(
                [*fields[:7], b"/usr/bin/extra"]) + b"\n"),
            "path outside usr": ("files", good["files"] + b"\t".join(
                [*fields[:7], b"/etc/cron.d/x"]) + b"\n"),
            "unclean path": ("files", files(7, b"/usr/share/doc/../doc/intcad/NOTICE")),
            "extra directory": ("files", good["files"]
                                + b"40755\troot\troot\t4096\t\t0\t\t/usr/local\n"),
            "directory mode": ("files", good["files"].replace(
                b"40755\troot\troot\t4096\t\t0\t\t/usr/share/doc/intcad\n",
                b"40777\troot\troot\t4096\t\t0\t\t/usr/share/doc/intcad\n")),
            "malformed row": ("files", good["files"] + b"garbage\n"),
        }
        for label, (key, value) in cases.items():
            with self.subTest(label), self.assertRaisesRegex(readback.Refused, "RPM header"):
                self.check_rpm({**good, key: value})
        with self.assertRaisesRegex(readback.Refused, "RPM header"):
            self.check_rpm({key: value for key, value in good.items() if key != "postun"})
        self.assertEqual(set(readback.RPM_QUERIES), set(good))

    def check_deb(self, raw):
        readback.verify_deb_control(io.BytesIO(raw), FILES, version="0.1.4",
                                    recipe=DECLARED, script=SCRIPT, maintainer=MAINTAINER)

    def test_deb_control_equals_the_document_and_the_recipe(self):
        self.check_deb(control_tar())
        without = {key: value for key, value in FILES.items() if key != "bin/intcad"}
        cases = {
            "pre-install script": control_tar(extra=[("./preinst", SCRIPT, 0o755)]),
            "triggers": control_tar(extra=[("./triggers", b"interest x\n", 0o644)]),
            "conffiles": control_tar(extra=[("./conffiles", b"/etc/x\n", 0o644)]),
            "changed script": control_tar(script=SCRIPT + b"curl example.invalid\n"),
            "script mode": control_tar(script_mode=0o4755),
            "owner": control_tar(owner=1000),
            "package": control_tar(fields={"Package": "other"}),
            "version": control_tar(fields={"Version": "0.1.4-2"}),
            "architecture": control_tar(fields={"Architecture": "all"}),
            "maintainer": control_tar(fields={"Maintainer": "Someone <x@example.invalid>"}),
            "dependency": control_tar(fields={"Depends": "libc6 (>= 2.35), curl"}),
            "no dependencies": control_tar(fields={"Depends": None}),
            "recommendation": control_tar(fields={"Recommends": "other"}),
            "pre-dependency": control_tar(fields={"Pre-Depends": "dpkg"}),
            "provides": control_tar(fields={"Provides": "solidcraft"}),
            "conflicts": control_tar(fields={"Conflicts": "solidcraft"}),
            "replaces": control_tar(fields={"Replaces": "solidcraft"}),
            "essential": control_tar(fields={"Essential": "yes"}),
            "checksum list": control_tar(files=without),
        }
        for label, raw in cases.items():
            with self.subTest(label), self.assertRaisesRegex(readback.Refused, "DEB control"):
                self.check_deb(raw)
        with self.assertRaisesRegex(readback.Refused, "DEB control"):
            self.check_deb(b"not a tar")

    def test_deb_data_members_are_owned_by_root(self):
        expected = {"bin/intcad": {"sha256": pin(b"ELF fixture"), "size": 11, "mode": "0755"}}
        for owner, name in ((0, "root"), (0, ""), (1000, "root"), (0, "daemon")):
            archive = io.BytesIO()
            with tarfile.open(fileobj=archive, mode="w") as tar:
                item = tarfile.TarInfo("./usr/bin/intcad")
                item.size, item.mode, item.uid, item.gid = 11, 0o755, owner, owner
                item.uname = item.gname = name
                tar.addfile(item, io.BytesIO(b"ELF fixture"))
            archive.seek(0)
            with self.subTest(owner=owner, name=name):
                if (owner, name) in ((0, "root"), (0, "")):
                    readback.verify_deb_data(archive, expected)
                else:
                    with self.assertRaisesRegex(readback.Refused, "owner"):
                        readback.verify_deb_data(archive, expected)

    def test_rpm_cpio_refuses_changed_binary_and_requires_exact_member_set(self):
        expected = {"bin/intcad": {"sha256": pin(b"exact"), "size": 5, "mode": "0755"}}
        trailer = TRAILER
        readback.verify_rpm_data(io.BytesIO(newc("./usr/bin/intcad", b"exact", 0o100755) + trailer),
                                 expected)
        for data, error in ((newc("./usr/bin/intcad", b"wrong", 0o100755), "digest"),
                            (newc("./usr/bin/extra", b"exact", 0o100755), "unexpected"),
                            (b"", "missing")):
            with self.subTest(error=error), self.assertRaisesRegex(readback.Refused, error):
                readback.verify_rpm_data(io.BytesIO(data + trailer), expected)

    @unittest.skipUnless(shutil.which("dpkg-deb"), "needs the offline Jammy dpkg-deb")
    def test_real_deb_data_roundtrip_without_installing(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            stage, package = root / "stage", root / "fixture.deb"
            (stage / "DEBIAN").mkdir(parents=True)
            (stage / "DEBIAN/control").write_text(
                "Package: intcad-readback-fixture\nVersion: 0.0.1\nArchitecture: amd64\n"
                "Maintainer: Offline test <test@example.invalid>\nDescription: Test only\n")
            binary = stage / "usr/bin/intcad"
            binary.parent.mkdir(parents=True)
            raw = b"not an executable; byte-only test"
            binary.write_bytes(raw)
            binary.chmod(0o755)
            subprocess.run(["dpkg-deb", "--root-owner-group", "--build", stage, package],
                           check=True, timeout=20, capture_output=True)
            archive = subprocess.check_output(["dpkg-deb", "--fsys-tarfile", package], timeout=20)
            readback.verify_deb_data(io.BytesIO(archive), {
                "bin/intcad": {"sha256": pin(raw), "size": len(raw), "mode": "0755"},
            })

    def test_bad_tool_digest_never_creates_an_executable_copy(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source, destination = root / "tool", root / "pinned"
            source.write_bytes(b"tool fixture")
            with self.assertRaisesRegex(readback.Refused, "tool digest"):
                readback.copy_pinned_tool(source, destination, pin(b"different"), executable=True)
            self.assertFalse(destination.exists())
            readback.copy_pinned_tool(source, destination, pin(b"tool fixture"), executable=True)
            self.assertEqual(destination.read_bytes(), b"tool fixture")
            self.assertEqual(destination.stat().st_mode & 0o777, 0o500)

    def test_deb_data_readback_rejects_substituted_binary(self):
        expected = {"bin/intcad": {"sha256": pin(b"ELF fixture"), "size": 11, "mode": "0755"}}
        for raw in (b"ELF fixture", b"ELF changed"):
            with self.subTest(raw=raw):
                archive = io.BytesIO()
                with tarfile.open(fileobj=archive, mode="w") as tar:
                    item = tarfile.TarInfo("./usr/bin/intcad")
                    item.size, item.mode = len(raw), 0o755
                    tar.addfile(item, io.BytesIO(raw))
                archive.seek(0)
                if raw == b"ELF fixture":
                    readback.verify_deb_data(archive, expected)
                else:
                    with self.assertRaisesRegex(readback.Refused, "digest mismatch"):
                        readback.verify_deb_data(archive, expected)
