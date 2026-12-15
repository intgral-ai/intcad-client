"""Offline contract for the Arch and Flatpak package inputs.

The two fan-out lanes consume the produced Linux tarball, so their inputs name
its digest. Here the tarball is written by the test in the shape the tar lane
produces; the documents and kits are fed to the lanes' own code
(``linux_tar_formats._approval``, the tarball install and ``produce_arch``).
The real tar producer and the real zstd, flatpak and ostree run in
``test_linux_real_tools.py`` and in the Jammy-gated test below.
"""

import configparser
import dataclasses
import io
import json
from pathlib import Path, PurePosixPath
import tarfile
import unittest
from unittest.mock import patch

import linux_tar_formats as formats
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import package_assemble as assemble_module
import package_assemble_fanout as fanout_module
from test_package_assemble import Case, TOOL_BYTES, sha, tree_digest

FANOUT = ("arch", "flatpak")
V013_FINISH_ARGS = [
    "--socket=wayland", "--socket=x11", "--share=ipc", "--device=dri",
    "--filesystem=xdg-documents",
    "--filesystem=~/.var/app/ai.storyteller.solidcraft:ro",
    "--filesystem=~/.var/app/ai.storyteller.solvecraft:ro",
]


def tar_gz(root, tree, files, *, mtime=0, extra=None):
    """A tar.gz in the tar lane's shape: one root, folders, files, owner 0."""
    names = {root} | {f"{root}/{parent}" for name in files
                      for parent in PurePosixPath(name).parents if str(parent) != "."}
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz", format=tarfile.GNU_FORMAT) as archive:
        for name in sorted(names | {f"{root}/{name}" for name in files}):
            item = tarfile.TarInfo(name)
            item.mtime = mtime
            if name in names:
                item.type, item.mode = tarfile.DIRTYPE, 0o755
                archive.addfile(item)
                continue
            row = files[name[len(root) + 1:]]
            raw = (tree / name[len(root) + 1:]).read_bytes()
            item.size, item.mode = len(raw), int(row["mode"], 8)
            archive.addfile(item, io.BytesIO(raw))
        if extra:
            item = tarfile.TarInfo(f"{root}/{extra}")
            item.size = 1
            archive.addfile(item, io.BytesIO(b"x"))
    return buffer.getvalue()


class FanoutCase(Case):
    def setUp(self):
        super().setUp()
        # The lanes take the tarball name from the build policy's version.
        version = patch.object(producer.payload, "PRODUCT_VERSION", "99.0.0")
        version.start()
        self.addCleanup(version.stop)
        self.staged = assemble_module.stage(self.release, self.agent(),
                                            self.root / "shared", source=self.source)
        self.tarball = self.write_tarball("tarball")

    def write_tarball(self, name, **options):
        root = "intcad-99.0.0-linux-x86_64"
        raw = tar_gz(root, self.staged.stage, self.staged.files, **options)
        path = self.root / name / f"{root}.tar.gz"
        path.parent.mkdir()
        path.write_bytes(raw)
        return fanout_module.Tarball(path=path, name=path.name, sha256=sha(raw),
                                       bytes=len(raw))

    def fanout(self, kind, work="fan", **changes):
        options = {"staged": self.staged, "tarball": self.tarball, "rebind": False}
        options.update(changes)
        return self.assemble(kind, work, **options)

    def refuses(self, message, kind="arch", **changes):
        work = f"refused-{len(list(self.root.iterdir()))}"
        with self.assertRaisesRegex(assemble_module.Refused, message):
            self.fanout(kind, work, **changes)

    def lane(self, artifacts):
        """Take the document and kit in as ``linux_tar_formats.prepare_format`` does."""
        kind = artifacts.kind
        members = intake._read_zip_entries(
            artifacts.kit_archive, {"approval.json": 64 * 1024} | {
                name: 64 * 1024 if name == "metadata" else 128 * 1024 * 1024
                for name in formats.TOOLS[kind]})
        work = artifacts.root / "lane"
        work.mkdir()
        approval = intake._write_input(work, "approval.json", members["approval.json"])
        pins = formats._approval(kind, approval, artifacts.approval_sha256, {
            "RELEASE_BINDING_SHA256": self.release.binding_sha256,
            "INTCAD_LINUX_TAR_TARBALL_SHA256": self.tarball.sha256})
        for name in formats.TOOLS[kind]:
            self.assertEqual(sha(members[name]), pins["tools"][name])
            intake._write_input(work, name, members[name])
        return pins, work


class FanoutTests(FanoutCase):
    def test_each_document_and_kit_is_accepted_by_the_lane(self):
        for kind in FANOUT:
            with self.subTest(kind):
                artifacts = self.fanout(kind, f"work-{kind}")
                pins, work = self.lane(artifacts)
                self.assertEqual(artifacts.root, self.root / f"work-{kind}" / kind)
                self.assertEqual(artifacts.approval_artifact, f"intcad-{kind}-approval")
                self.assertEqual(pins["bindingSha256"], self.release.binding_sha256)
                self.assertEqual(pins["tarballSha256"], self.tarball.sha256)
                self.assertEqual(artifacts.tarball, self.tarball)
                self.assertEqual(dict(artifacts.files), dict(self.staged.files))
                self.assertEqual(sorted(path.name for path in artifacts.kit.iterdir()),
                                 sorted(["approval.json", *formats.TOOLS[kind]]))
                self.assertEqual(sha(artifacts.kit_archive.read_bytes()),
                                 artifacts.kit_archive_sha256)
                for name in set(formats.TOOLS[kind]) - {"metadata"}:
                    self.assertEqual((artifacts.kit / name).read_bytes(), TOOL_BYTES[name])
                toolchain = json.loads(artifacts.evidence["toolchain"].read_bytes())
                self.assertEqual({row["member"] for row in toolchain["members"]},
                                 set(formats.TOOLS[kind]))
                self.assertEqual(toolchain["tarballSha256"], self.tarball.sha256)
                self.assertEqual(toolchain["source"]["tree"], self.binding["sourceTree"])
                # No second staged tree: the lanes install the tarball.
                self.assertFalse((artifacts.root / "stage").exists())

    def test_arch_declares_the_published_dependencies(self):
        pins, _ = self.lane(self.fanout("arch"))
        self.assertEqual(pins["dependencies"], [
            "glibc", "gcc-libs", "hicolor-icon-theme", "libxkbcommon",
            "vulkan-icd-loader", "gtk3", "webkit2gtk-4.1"])
        self.assertEqual(set(pins), {"format", "bindingSha256", "tarballSha256", "tools",
                                     "dependencies"})

    def test_flatpak_metadata_adds_only_network_to_the_published_permissions(self):
        artifacts = self.fanout("flatpak")
        pins, work = self.lane(artifacts)
        self.assertEqual(set(pins), {"format", "bindingSha256", "tarballSha256", "tools",
                                     "runtimeAbiSha256"})
        parsed = configparser.ConfigParser(interpolation=None)
        parsed.optionxform = str
        parsed.read_string((work / "metadata").read_text(encoding="utf-8"))
        self.assertEqual(dict(parsed["Application"]), {
            "name": "ai.intgral.intcad", "runtime": "org.gnome.Platform/x86_64/51",
            "sdk": "org.gnome.Sdk/x86_64/51", "command": "intcad"})
        self.assertEqual(dict(parsed["Context"]), {
            "shared": "network;ipc;", "sockets": "x11;wayland;", "devices": "dri;",
            "filesystems": "xdg-documents;~/.var/app/ai.storyteller.solidcraft:ro;"
                           "~/.var/app/ai.storyteller.solvecraft:ro;"})
        self.assertEqual(parsed.sections(), ["Application", "Context"])
        self.assertEqual(fanout_module.FLATPAK_FINISH_ARGS,
                         (*V013_FINISH_ARGS, "--share=network"))
        abi = json.loads(artifacts.evidence["runtimeAbi"].read_bytes())
        self.assertEqual(pins["runtimeAbiSha256"],
                         sha(artifacts.evidence["runtimeAbi"].read_bytes()))
        self.assertEqual(abi["finishArgs"], [*V013_FINISH_ARGS, "--share=network"])
        self.assertEqual(abi["metadataSha256"], pins["tools"]["metadata"])
        self.assertEqual(abi["runtime"], {
            "ref": "runtime/org.gnome.Platform/x86_64/51",
            "commit": "18d6cb3c63a9e3578f1ae8607f67c8889bce00df7d7b57b60b282a9947a3bc1a"})
        self.assertEqual(abi["sdk"], {
            "ref": "runtime/org.gnome.Sdk/x86_64/51",
            "commit": "a85a0c893626c65b93e03268a8e869fc179315687d179f8d6807660f1cadc23f"})
        self.assertEqual(abi["remote"], {"url": "https://dl.flathub.org/repo/",
                                         "collection": "org.flathub.Stable"})
        self.assertEqual(abi["agentInstalledAt"], "/app/lib/intcad/mastra-agent")
        self.assertEqual(set(abi["checks"].values()), {"NOT_RUN"})

    def test_output_is_byte_identical_across_runs(self):
        for kind in FANOUT:
            with self.subTest(kind):
                first, second = (self.fanout(kind, f"{name}-{kind}") for name in ("a", "b"))
                for name in ("kit", "evidence"):
                    self.assertEqual(tree_digest(first.root / name),
                                     tree_digest(second.root / name))
                self.assertEqual(first.kit_archive.read_bytes(),
                                 second.kit_archive.read_bytes())

    def test_arch_lane_installs_the_tarball_and_reads_its_package_back(self):
        artifacts = self.fanout("arch")
        pins, work = self.lane(artifacts)
        installed = intake._install_tarball(
            self.tarball.path, work / "stage", self.tarball.name.removesuffix(".tar.gz"),
            expected_sha256=self.tarball.sha256, expected_bytes=self.tarball.bytes)
        inventory = {row["path"]: {key: value for key, value in row.items() if key != "path"}
                     for row in installed["files"]}
        package = formats.produce_arch(
            work / "stage", inventory, version="99.0.0", dependencies=pins["dependencies"],
            zstd=work / "zstd", zstd_digest=pins["tools"]["zstd"],
            output=work / "intcad-99.0.0-linux-x86_64.pkg.tar.zst")
        with tarfile.open(package) as archive:
            names = archive.getnames()
            info = archive.extractfile(".PKGINFO").read().decode()
        self.assertIn("usr/lib/intcad/mastra-agent/agent.json", names)
        self.assertIn("depend = webkit2gtk-4.1\n", info)
        self.assertEqual(len(names), len(self.staged.files) + 1)

    def test_refuses_a_tarball_that_is_not_the_staged_tree(self):
        self.refuses("tarball", tarball=None)
        self.refuses("staged", staged=None)
        self.refuses("tarball", tarball=dataclasses.replace(
            self.tarball, sha256=sha(b"another")))
        self.refuses("tarball", tarball=dataclasses.replace(
            self.tarball, bytes=self.tarball.bytes + 1))
        self.refuses("tarball", tarball=self.write_tarball("extra", extra="bin/extra"))
        self.refuses("tarball", tarball=self.write_tarball("times", mtime=1))
        notice = self.staged.stage / "share/doc/intcad/NOTICE"
        raw = notice.read_bytes()
        notice.write_bytes(b"other bytes\n")
        other = self.write_tarball("other")
        notice.write_bytes(raw)
        self.refuses("tarball", tarball=other)
        renamed = self.root / "renamed" / "intcad-linux.tar.gz"
        renamed.parent.mkdir()
        renamed.write_bytes(self.tarball.path.read_bytes())
        self.refuses("tarball", tarball=dataclasses.replace(
            self.tarball, path=renamed, name=renamed.name))

    def test_refuses_a_version_the_lanes_would_not_look_for(self):
        with patch.object(producer.payload, "PRODUCT_VERSION", "99.0.1"):
            for kind in FANOUT:
                self.refuses("version", kind=kind)

    def test_keeps_the_refusals_of_the_other_lanes(self):
        for kind in FANOUT:
            with self.subTest(kind):
                self.refuses("agent check", kind=kind,
                             agent=self.agent(check={"status": "FAIL"}))
                self.refuses("smoke did not run", kind=kind, agent=self.agent(
                    smoke={"status": "NOT_RUN", "reason": "not run here"}))
                self.refuses("another release or agent", kind=kind,
                             release=dataclasses.replace(
                                 self.release, created_at="2026-12-15T10:00:00Z"))
                self.refuses("unknown package kind", kind="snap")
        recipe = self.source / "desktop/packaging/linux/nfpm.yaml"
        recipe.write_bytes(recipe.read_bytes() + b"# changed\n")
        self.refuses("differs from the admitted tree")
        self.refuses("differs from the admitted tree", kind="flatpak")
        with self.assertRaisesRegex(assemble_module.Refused, "only a fan-out lane"):
            self.assemble("tar", "tar-with-tarball", tarball=self.tarball)

    def test_refuses_tools_that_are_not_in_the_lock(self):
        rows = [row for row in json.loads(
            (self.root / "lock.json").read_bytes())["tools"] if row["name"] != "ostree"]
        import package_tools
        from test_package_tools import lock_bytes
        path = self.root / "short-lock.json"
        path.write_bytes(lock_bytes(rows))
        self.refuses("not in the tool lock", kind="flatpak",
                     tools=package_tools.load_tool_lock(path))


class PredictTarballTests(FanoutCase):
    def test_predicted_tarball_is_the_tar_lane_s_own_output(self):
        tar = self.assemble("tar", "tar-inputs", staged=self.staged, rebind=False)
        jammy = all(
            Path(f"/usr/bin/{tool}").is_file()
            and sha(Path(f"/usr/bin/{tool}").read_bytes()) == digest
            for tool, digest in producer.JAMMY_TOOLS.items())
        if not jammy:
            with self.assertRaisesRegex(assemble_module.Refused, "Jammy"):
                fanout_module.predict_tarball(tar, self.release, self.root / "predict")
            self.skipTest("requires the previously measured Jammy image")
        tarball = fanout_module.predict_tarball(tar, self.release, self.root / "predict")
        again = fanout_module.predict_tarball(tar, self.release, self.root / "again")
        self.assertEqual((tarball.sha256, tarball.bytes), (again.sha256, again.bytes))
        self.assertEqual(tarball.name, "intcad-99.0.0-linux-x86_64.tar.gz")
        self.assertEqual(sha(tarball.path.read_bytes()), tarball.sha256)
        for kind in FANOUT:
            artifacts = self.fanout(kind, f"real-{kind}", tarball=tarball)
            self.assertEqual(json.loads(artifacts.approval.read_bytes())["tarballSha256"],
                             tarball.sha256)
        with self.assertRaisesRegex(assemble_module.Refused, "tar"):
            fanout_module.predict_tarball(
                self.fanout("arch", "not-tar"), self.release, self.root / "wrong")


if __name__ == "__main__":
    unittest.main()
