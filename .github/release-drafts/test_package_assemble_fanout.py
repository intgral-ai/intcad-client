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

import flatpak_git as git_module
import linux_tar_formats as formats
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import package_assemble as assemble_module
import package_assemble_fanout as fanout_module
import real_tools
from test_linux_format_readback import RECIPE
from test_package_assemble import Case, TOOL_BYTES, sha, tree_digest

NFPM = "desktop/packaging/linux/nfpm.yaml"
# The reviewed pin, before a test replaces it with a fixture's.
REVIEWED_GIT_FILES = git_module.GIT_FILES

FANOUT = ("arch", "flatpak")
# The DEB dependencies of the candidate's own recipe (nfpm.yaml:36-55).
DEB_DEPENDS = [
    "libc6 (>= 2.35)", "libgcc-s1", "libxkbcommon0", "libxkbcommon-x11-0",
    "libwayland-client0", "libx11-6", "libx11-xcb1", "libxcb1", "libxcursor1", "libxi6",
    "libvulkan1 | libegl1", "libgtk-3-0t64 | libgtk-3-0", "libwebkit2gtk-4.1-0"]
DEB_RECOMMENDS = ["mesa-vulkan-drivers", "libegl-mesa0", "xdg-desktop-portal"]
ARCH_DEPENDS = [
    "glibc", "gcc-libs", "glib2", "gtk3", "webkit2gtk-4.1", "libxkbcommon",
    "libxkbcommon-x11", "wayland", "libx11", "libxcb", "libxcursor", "libxi",
    "vulkan-icd-loader", "hicolor-icon-theme"]


def recipe(depends=DEB_DEPENDS, recommends=DEB_RECOMMENDS):
    """The fixture recipe with the given DEB dependency lists."""
    start, end = RECIPE.index(b"  deb:\n"), RECIPE.index(b"  rpm:\n")
    lines = ["  deb:", "    depends:", *(f"      - {item}" for item in depends)]
    if recommends:
        lines += ["    recommends:", *(f"      - {item}" for item in recommends)]
    return RECIPE[:start] + ("\n".join(lines) + "\n").encode() + RECIPE[end:]

V013_FINISH_ARGS = [
    "--socket=wayland", "--socket=x11", "--share=ipc", "--device=dri",
    "--filesystem=xdg-documents",
    "--filesystem=~/.var/app/ai.storyteller.solidcraft:ro",
    "--filesystem=~/.var/app/ai.storyteller.solvecraft:ro",
]
# Where the bundled Git finds its helpers and templates: environment only.
GIT_ENV_ARGS = ["--env=GIT_EXEC_PATH=/app/libexec/git-core",
                "--env=GIT_TEMPLATE_DIR=/app/share/git-core/templates"]
# A stand-in for the built Git tree: path -> (bytes, mode).
GIT_TREE = {
    "bin/git": (b"\x7fELF fixture git\n", "0755"),
    "libexec/git-core/git-upload-pack": (b"\x7fELF fixture git\n", "0755"),
    "libexec/git-core/git-remote-https": (b"\x7fELF fixture remote\n", "0755"),
    "share/git-core/templates/description": (b"Unnamed repository\n", "0644"),
    "share/doc/intcad/GIT-COPYING.txt": (b"GPL v2\n", "0644"),
}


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
        (self.source / NFPM).write_bytes(recipe())
        manifest_path = self.agent_root / "agent.json"
        manifest = json.loads(manifest_path.read_bytes())
        manifest["node"] = "22.23.4"
        manifest_path.write_bytes(json.dumps(manifest).encode())
        addon = self.agent_root / "node_modules/fixture/binding.node"
        addon.parent.mkdir(parents=True, exist_ok=True)
        addon.write_bytes(b"\x7fELF fixture addon")
        self.rebind()
        self.staged = assemble_module.stage(self.release, self.agent(),
                                            self.root / "shared", source=self.source)
        self.tarball = self.write_tarball("tarball")
        # A stand-in for the Git tree built in the pinned Sdk, and its pin.
        self.git_tree = self.write_git_tree("git")
        pin = patch.object(git_module, "GIT_FILES", dict(self.git_tree.files))
        pin.start()
        self.addCleanup(pin.stop)

    def runtime_record(self, staged=None, git_tree=None, **changes):
        staged = self.staged if staged is None else staged
        git_tree = self.git_tree if git_tree is None else git_tree
        agent_root = staged.stage / assemble_module.AGENT.rstrip("/")
        manifest = json.loads((agent_root / "agent.json").read_bytes())
        addons = sum(
            1 for name in staged.files
            if name.startswith(assemble_module.AGENT + "node_modules/")
            and name.endswith(".node"))
        values = {
            "subject": "staged-tree",
            "staged_identity": staged.identity,
            "runtime_commit": fanout_module.FLATPAK_RUNTIME_COMMITS["runtime"],
            "node_version": "v" + manifest["node"],
            "native_addons": addons,
            "flatpak_sha256": sha(TOOL_BYTES["flatpak"]),
            "bundle_sha256": None,
            "sdk_commit": fanout_module.FLATPAK_RUNTIME_COMMITS["sdk"],
            "git_version": git_module.GIT_VERSION,
            "git_archive_sha256": git_tree.archive_sha256,
        }
        values.update(changes)
        return fanout_module.RuntimeCheck(**values)

    def write_git_tree(self, name, files=GIT_TREE):
        root = self.root / name / "tree"
        for path, (raw, mode) in files.items():
            (root / path).parent.mkdir(parents=True, exist_ok=True)
            (root / path).write_bytes(raw)
            (root / path).chmod(int(mode, 8))
        inventory = {path: {"size": len(raw), "mode": mode, "sha256": sha(raw)}
                     for path, (raw, mode) in files.items()}
        archive = self.root / name / "extra.tar"
        git_module.write_archive(root, inventory, archive)
        return git_module.GitTree(root=root, files=inventory, archive=archive,
                                  archive_sha256=sha(archive.read_bytes()),
                                  archive_bytes=archive.stat().st_size)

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
        if kind == "flatpak":
            options["git_tree"] = self.git_tree
        options.update(changes)
        if (kind == "flatpak" and "runtime_check" not in changes
                and type(options.get("git_tree")) is git_module.GitTree
                and type(options.get("staged")) is assemble_module.Staged):
            options["runtime_check"] = self.runtime_record(
                staged=options["staged"], git_tree=options["git_tree"])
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
            "RELEASE_BINDING_SHA256": self.binding_sha256,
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
                self.assertEqual(pins["bindingSha256"], self.binding_sha256)
                self.assertEqual(pins["tarballSha256"], self.tarball.sha256)
                self.assertEqual(artifacts.tarball, self.tarball)
                self.assertEqual(dict(artifacts.files), dict(self.staged.files))
                self.assertEqual(sorted(path.name for path in artifacts.kit.iterdir()),
                                 sorted(["approval.json", *formats.TOOLS[kind]]))
                self.assertEqual(sha(artifacts.kit_archive.read_bytes()),
                                 artifacts.kit_archive_sha256)
                for name in set(formats.TOOLS[kind]) - {"metadata", formats.EXTRA_MEMBER}:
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
        self.assertEqual(pins["dependencies"], ARCH_DEPENDS)
        self.assertEqual(set(pins), {"format", "bindingSha256", "tarballSha256", "tools",
                                     "dependencies"})
        toolchain = json.loads(self.fanout("arch", "evidence").evidence["toolchain"]
                               .read_bytes())
        self.assertEqual(toolchain["dependencies"], ARCH_DEPENDS)
        # The lane writes only ``depend`` lines, so these are recorded, not declared.
        self.assertEqual(toolchain["optionalDependenciesNotDeclared"],
                         ["vulkan-driver", "mesa", "xdg-desktop-portal"])
        self.assertEqual(toolchain["dependencySource"]["path"], NFPM)

    def test_arch_dependencies_follow_the_admitted_recipe(self):
        def changed(depends=DEB_DEPENDS, recommends=DEB_RECOMMENDS):
            (self.source / NFPM).write_bytes(recipe(depends, recommends))
            self.rebind()
            staged = assemble_module.stage(
                self.release, self.agent(),
                self.root / f"staged-{len(list(self.root.iterdir()))}", source=self.source)
            raw = tar_gz("intcad-99.0.0-linux-x86_64", staged.stage, staged.files)
            path = self.root / f"tar-{len(list(self.root.iterdir()))}" \
                / "intcad-99.0.0-linux-x86_64.tar.gz"
            path.parent.mkdir()
            path.write_bytes(raw)
            return {"staged": staged, "tarball": fanout_module.Tarball(
                path=path, name=path.name, sha256=sha(raw), bytes=len(raw))}

        cases = {
            "a new DEB dependency": (
                "no Arch package", {"depends": [*DEB_DEPENDS, "libfoo1"]}),
            "a new alternative": (
                "no Arch package", {"depends": [*DEB_DEPENDS[:-1], "libwebkit2gtk-4.1-0 | x"]}),
            "a dropped DEB dependency": (
                "differ from the admitted recipe", {"depends": DEB_DEPENDS[:-4] + DEB_DEPENDS[-3:]}),
            # libx11-6 and libx11-xcb1 both map to libx11: dropping one leaves the
            # Arch set unchanged, so the DEB list itself must be compared.
            "a dropped DEB dependency that shares its Arch package": (
                "differ from the admitted recipe",
                {"depends": [entry for entry in DEB_DEPENDS if entry != "libx11-xcb1"]}),
            "a repeated DEB dependency": (
                "differ from the admitted recipe", {"depends": [*DEB_DEPENDS, "libx11-6"]}),
            "a new recommendation": (
                "no Arch package", {"recommends": [*DEB_RECOMMENDS, "fonts-foo"]}),
        }
        for index, (label, (message, options)) in enumerate(cases.items()):
            with self.subTest(label):
                self.refuses(message, **changed(**options))
                # Flatpak declares no package dependencies.
                self.fanout("flatpak", f"flatpak-case-{index}", **changed(**options))
        # The same list in another order, or without recommendations, is the same.
        self.fanout("arch", "reordered", **changed(depends=DEB_DEPENDS[::-1], recommends=[]))

    def test_flatpak_metadata_adds_only_network_and_git_environment(self):
        artifacts = self.fanout("flatpak")
        pins, work = self.lane(artifacts)
        self.assertEqual(set(pins), {"format", "bindingSha256", "tarballSha256", "tools",
                                     "runtimeAbiSha256", "extraFiles"})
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
        # Environment only: no permission is added for Git.
        self.assertEqual(dict(parsed["Environment"]), {
            "GIT_EXEC_PATH": "/app/libexec/git-core",
            "GIT_TEMPLATE_DIR": "/app/share/git-core/templates"})
        self.assertEqual(parsed.sections(), ["Application", "Context", "Environment"])
        self.assertEqual(fanout_module.FLATPAK_FINISH_ARGS,
                         (*V013_FINISH_ARGS, "--share=network", *GIT_ENV_ARGS))
        abi = json.loads(artifacts.evidence["runtimeAbi"].read_bytes())
        self.assertEqual(pins["runtimeAbiSha256"],
                         sha(artifacts.evidence["runtimeAbi"].read_bytes()))
        self.assertEqual(abi["finishArgs"], [*V013_FINISH_ARGS, "--share=network",
                                             *GIT_ENV_ARGS])
        self.assertEqual(abi["environment"], {
            "GIT_EXEC_PATH": "/app/libexec/git-core",
            "GIT_TEMPLATE_DIR": "/app/share/git-core/templates"})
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
        self.assertEqual(abi["checks"], {
            "nodeRunsInRuntime": "PASS", "nativeAddonsLoadInRuntime": "PASS",
            "agentSmokeInRuntime": "NOT_RUN", "gitRunsInRuntime": "PASS"})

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
                changed_shared = dataclasses.replace(
                    self.shared_inputs, created_at="2026-12-15T10:00:00Z")
                self.refuses(
                    "another release or agent", kind=kind,
                    release=dataclasses.replace(
                        self.release, shared=changed_shared),
                    agent=dataclasses.replace(
                        self.agent(), shared=changed_shared))
                self.refuses("unknown package kind", kind="snap")
        recipe = self.source / "desktop/packaging/linux/nfpm.yaml"
        recipe.write_bytes(recipe.read_bytes() + b"# changed\n")
        self.refuses("differs from the admitted tree")
        self.refuses("differs from the admitted tree", kind="flatpak")
        with self.assertRaisesRegex(assemble_module.Refused, "only a fan-out lane"):
            self.assemble("tar", "tar-with-tarball", tarball=self.tarball)

    def test_flatpak_carries_the_pinned_git_tree_for_the_lane(self):
        artifacts = self.fanout("flatpak")
        pins, work = self.lane(artifacts)
        tree = self.git_tree
        self.assertEqual(pins["extraFiles"], dict(tree.files))
        self.assertEqual(pins["tools"][formats.EXTRA_MEMBER], tree.archive_sha256)
        self.assertEqual((work / formats.EXTRA_MEMBER).read_bytes(), tree.archive.read_bytes())
        # The lane's own reader installs exactly the approved files from the kit.
        formats.install_extra_tree(work / formats.EXTRA_MEMBER, work / "extra",
                                   pins["extraFiles"])
        for name, (raw, _) in GIT_TREE.items():
            self.assertEqual((work / "extra" / name).read_bytes(), raw)
        toolchain = json.loads(artifacts.evidence["toolchain"].read_bytes())
        member = next(row for row in toolchain["members"]
                      if row["member"] == formats.EXTRA_MEMBER)
        source = self.lock.tool("git-source")
        self.assertEqual(member["origin"], "built")
        self.assertEqual(member["sha256"], tree.archive_sha256)
        self.assertEqual(member["build"]["git"], "2.56.1")
        self.assertEqual(member["build"]["source"]["url"], source.url)
        self.assertEqual(member["build"]["source"]["archiveSha256"], source.sha256)
        self.assertEqual(member["build"]["sdk"], {
            "ref": "runtime/org.gnome.Sdk/x86_64/51",
            "commit": fanout_module.FLATPAK_RUNTIME_COMMITS["sdk"]})
        self.assertEqual(member["build"]["recipeSha256"], sha(git_module.RECIPE.encode()))
        self.assertEqual(member["build"]["files"], len(GIT_TREE))
        abi = json.loads(artifacts.evidence["runtimeAbi"].read_bytes())
        self.assertEqual(abi["git"], {"version": "2.56.1", "installedAt": "/app",
                                      "files": len(GIT_TREE)})

    def test_flatpak_refuses_a_git_tree_that_is_not_the_pinned_build(self):
        self.refuses("Git tree", kind="flatpak", git_tree=None)
        self.refuses("Git tree", kind="flatpak", git_tree={"files": {}})
        unexpected = self.write_git_tree("unexpected", {
            **GIT_TREE, "libexec/git-core/git-new-helper": (b"x", "0755")})
        self.refuses("pinned", kind="flatpak", git_tree=unexpected)
        changed = self.write_git_tree("changed", {
            **GIT_TREE, "bin/git": (b"\x7fELF fixture gix\n", "0755")})
        self.refuses("pinned", kind="flatpak", git_tree=changed)
        (self.git_tree.root / "bin/git").write_bytes(b"\x7fELF fixture gix\n")
        self.refuses("Git tree", kind="flatpak")
        self.refuses("only the Flatpak", kind="arch", git_tree=self.git_tree)

    def test_refuses_tools_that_are_not_in_the_lock(self):
        rows = [row for row in json.loads(
            (self.root / "lock.json").read_bytes())["tools"] if row["name"] != "ostree"]
        import package_tools
        from test_package_tools import lock_bytes
        path = self.root / "short-lock.json"
        path.write_bytes(lock_bytes(rows))
        self.refuses("not in the tool lock", kind="flatpak",
                     tools=package_tools.load_tool_lock(path))
        # The Git source is the corresponding source publication attaches.
        rows = [row for row in json.loads(
            (self.root / "lock.json").read_bytes())["tools"] if row["name"] != "git-source"]
        path = self.root / "no-git-source-lock.json"
        path.write_bytes(lock_bytes(rows))
        self.refuses("not in the tool lock", kind="flatpak",
                     tools=package_tools.load_tool_lock(path))


PIN = "18d6cb3c63a9e3578f1ae8607f67c8889bce00df7d7b57b60b282a9947a3bc1a"


class FakeFlatpak:
    """Stand in for the host's flatpak: answers each command of the check."""

    def __init__(self, case, **changes):
        self.case, self.calls = case, []
        self.answers = {"commit": PIN, "version": "v22.23.4",
                        "gitVersion": "git version 2.56.1",
                        "addons": {"loaded": 1, "failed": []}, "fail": None}
        self.answers.update(changes)
        self.deployed = self.answers.pop("deployed", False)

    def __call__(self, argv, *, env, timeout):
        argv = [str(part) for part in argv]
        self.calls.append(argv)
        self.case.assertEqual(set(env), {"HOME", "XDG_RUNTIME_DIR", "PATH", "LC_ALL"})
        if self.answers["fail"] and self.answers["fail"] in argv:
            return 1, b""
        if "update" in argv:
            self.deployed = True
        if "--show-commit" in argv:
            # Nothing is deployed until the runtime was installed and updated.
            return (0, (self.answers["commit"] + "\n").encode()) if self.deployed \
                else (1, b"")
        if "--version" in argv:
            command = next((part.split("=", 1)[1] for part in argv
                            if part.startswith("--command=")), "")
            if command.endswith("/bin/git"):
                return 0, (self.answers["gitVersion"] + "\n").encode()
            return 0, (self.answers["version"] + "\n").encode()
        if "-e" in argv:
            return 0, json.dumps(self.answers["addons"]).encode() + b"\n"
        return 0, b""


class RuntimeCheckTests(FanoutCase):
    def setUp(self):
        super().setUp()
        # A native add-on and the Node version the agent states, as a build has.
        self.flatpak = self.root / "host-flatpak"
        self.flatpak.write_bytes(TOOL_BYTES["flatpak"])

    def check(self, runner, **options):
        return fanout_module.check_flatpak_runtime(
            options.pop("staged", self.staged), self.lock,
            self.root / f"home-{len(list(self.root.iterdir()))}", runner=runner,
            flatpak=options.pop("flatpak", self.flatpak), **options)

    def staged_with_addon(self):
        (self.agent_root / "agent.json").write_bytes(
            json.dumps({"target": "x86_64-unknown-linux-gnu", "node": "22.23.4"}).encode())
        return assemble_module.stage(self.release, self.agent(), self.root / "with-addon",
                                     source=self.source)

    def test_check_installs_the_pinned_commit_and_runs_the_staged_node(self):
        staged = self.staged_with_addon()
        runner = FakeFlatpak(self)
        record = self.check(runner, staged=staged)
        self.assertEqual(record.subject, "staged-tree")
        self.assertEqual((record.runtime_commit, record.node_version, record.native_addons),
                         (PIN, "v22.23.4", 1))
        self.assertEqual(record.staged_identity, staged.identity)
        self.assertEqual(record.flatpak_sha256, sha(TOOL_BYTES["flatpak"]))
        joined = [" ".join(argv) for argv in runner.calls]
        self.assertTrue(any(f"update --user -y --noninteractive --no-related --commit={PIN} "
                            "runtime/org.gnome.Platform/x86_64/51" in line for line in joined))
        node = staged.stage / "lib/intcad/mastra-agent/node"
        self.assertTrue(any(f"--filesystem={staged.stage}:ro" in line
                            and f"--command={node}" in line
                            and "org.gnome.Platform/x86_64/51" in line for line in joined))
        self.assertLess(next(i for i, line in enumerate(joined) if "--show-commit" in line),
                        next(i for i, line in enumerate(joined) if "--command=" in line))

    def test_check_downloads_nothing_when_the_pinned_commit_is_deployed(self):
        staged = self.staged_with_addon()
        runner = FakeFlatpak(self, deployed=True)
        self.check(runner, staged=staged)
        self.assertFalse(any({"install", "update", "remote-add"} & set(argv)
                             for argv in runner.calls))
        # Another deployed commit is replaced, not accepted.
        runner = FakeFlatpak(self, deployed=True, commit="0" * 64)
        with self.assertRaisesRegex(assemble_module.Refused, "runtime commit"):
            self.check(runner, staged=staged)
        self.assertTrue(any("update" in argv for argv in runner.calls))

    def test_check_refuses_anything_but_the_pinned_runtime_and_a_working_node(self):
        staged = self.staged_with_addon()
        cases = {
            "runtime commit": {"commit": "0" * 64},
            "Node": {"version": "v20.0.0"},
            "native add-on": {"addons": {"loaded": 0, "failed": ["binding.node: bad ELF"]}},
            "native add-ons": {"addons": {"loaded": 2, "failed": []}},
            "flatpak": {"fail": "install"},
            "sandbox": {"fail": "run"},
        }
        for label, changes in cases.items():
            with self.subTest(label), self.assertRaisesRegex(assemble_module.Refused, label):
                self.check(FakeFlatpak(self, **changes), staged=staged)
        other = self.root / "other-flatpak"
        other.write_bytes(b"another program")
        with self.assertRaisesRegex(assemble_module.Refused, "pinned flatpak"):
            self.check(FakeFlatpak(self), staged=staged, flatpak=other)
        with self.assertRaisesRegex(assemble_module.Refused, "native add-on"):
            self.check(FakeFlatpak(self, addons={"loaded": 0, "failed": []}))

    def test_git_tree_check_runs_the_verified_git_binary_read_only(self):
        staged = self.staged_with_addon()
        runner = FakeFlatpak(self)
        record = self.check(runner, staged=staged, git_tree=self.git_tree)
        self.assertEqual(record.git_version, "2.56.1")
        self.assertEqual(record.sdk_commit,
                         fanout_module.FLATPAK_RUNTIME_COMMITS["sdk"])
        self.assertEqual(record.git_archive_sha256, self.git_tree.archive_sha256)
        joined = [" ".join(argv) for argv in runner.calls]
        git_line = next(line for line in joined
                        if f"--command={self.git_tree.root}/bin/git" in line)
        self.assertIn(f"--filesystem={self.git_tree.root}:ro", git_line)
        self.assertIn("--version", git_line)
        self.assertNotIn("/usr/bin/git", git_line)
        wrong = FakeFlatpak(self, gitVersion="git version 2.56.0")
        with self.assertRaisesRegex(assemble_module.Refused, "git version"):
            self.check(wrong, staged=staged, git_tree=self.git_tree)
        bundle = self.root / "with-git.flatpak"
        bundle.write_bytes(b"flatpak\0bundle")
        with self.assertRaisesRegex(assemble_module.Refused, "bundle"):
            self.check(FakeFlatpak(self), staged=staged, bundle=bundle,
                       git_tree=self.git_tree)
        tree = dataclasses.replace(self.git_tree, archive_sha256=sha(b"other"))
        with self.assertRaises(assemble_module.Refused):
            self.check(FakeFlatpak(self), staged=staged, git_tree=tree)

    def test_bundle_check_runs_the_installed_application(self):
        staged = self.staged_with_addon()
        bundle = self.root / "intcad.flatpak"
        bundle.write_bytes(b"flatpak\0bundle")
        runner = FakeFlatpak(self)
        record = self.check(runner, staged=staged, bundle=bundle)
        self.assertEqual(record.subject, "bundle")
        self.assertEqual(record.bundle_sha256, sha(bundle.read_bytes()))
        joined = [" ".join(argv) for argv in runner.calls]
        self.assertTrue(any(f"--bundle {bundle}" in line for line in joined))
        self.assertTrue(any("--command=/app/lib/intcad/mastra-agent/node" in line
                            and line.split("--command=")[1].split()[1] == "ai.intgral.intcad"
                            for line in joined))
        # What ran inside the produced bundle cannot go into the evidence the
        # bundle was made from.
        self.refuses("runtime check", kind="flatpak", runtime_check=record)

    def test_evidence_says_pass_only_for_a_check_of_this_staged_tree(self):
        staged = self.staged_with_addon()
        tarball_root = "intcad-99.0.0-linux-x86_64"
        raw = tar_gz(tarball_root, staged.stage, staged.files)
        path = self.root / "addon-tar" / f"{tarball_root}.tar.gz"
        path.parent.mkdir()
        path.write_bytes(raw)
        tarball = fanout_module.Tarball(path=path, name=path.name, sha256=sha(raw),
                                        bytes=len(raw))
        record = self.check(FakeFlatpak(self), staged=staged,
                            git_tree=self.git_tree)
        artifacts = self.fanout("flatpak", "checked", staged=staged, tarball=tarball,
                                runtime_check=record)
        abi = json.loads(artifacts.evidence["runtimeAbi"].read_bytes())
        self.assertEqual(abi["checks"], {
            "nodeRunsInRuntime": "PASS", "nativeAddonsLoadInRuntime": "PASS",
            "agentSmokeInRuntime": "NOT_RUN", "gitRunsInRuntime": "PASS"})
        self.assertEqual(abi["measured"], {
            "runtimeCommit": PIN, "nodeVersion": "v22.23.4", "nativeAddons": 1,
            "flatpakSha256": sha(TOOL_BYTES["flatpak"]),
            "sdkCommit": fanout_module.FLATPAK_RUNTIME_COMMITS["sdk"],
            "gitVersion": git_module.GIT_VERSION,
            "gitArchiveSha256": self.git_tree.archive_sha256})
        # The same-run path requires a matching staged-tree record; no
        # unchecked assembly is accepted.
        self.refuses("runtime check", kind="flatpak", staged=staged,
                     tarball=tarball, runtime_check=None)
        wrong = self.runtime_record(staged=self.staged, git_tree=self.git_tree,
                                    staged_identity="0" * 64)
        self.refuses("runtime check", kind="flatpak", runtime_check=wrong)
        self.refuses("runtime check", kind="flatpak", runtime_check={"checks": "PASS"})
        self.refuses("runtime check", kind="arch", staged=staged, tarball=tarball,
                     runtime_check=record)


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
            real_tools.missing("requires the previously measured Jammy image")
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


class RuntimeRealTests(FanoutCase):
    """The check, and the produced bundle, in the real pinned runtime.

    Needs ``INTCAD_REAL_AGENT`` (a built Linux agent folder),
    ``INTCAD_FLATPAK_RUNTIME_HOME`` (where the runtime is, or will be,
    installed; the first run downloads it from Flathub), the pinned flatpak
    and ostree in ``/usr/bin``, the measured Jammy tar, a system bus and a
    host where bwrap may create its sandbox.
    """

    def test_node_and_native_addons_run_in_the_pinned_runtime(self):
        import os
        import subprocess
        import package_tools
        agent, home = (os.environ.get(name) for name in (
            "INTCAD_REAL_AGENT", "INTCAD_FLATPAK_RUNTIME_HOME"))
        if not agent or not home:
            self.skipTest("needs INTCAD_REAL_AGENT and INTCAD_FLATPAK_RUNTIME_HOME")
        lock = package_tools.load_tool_lock(Path(__file__).resolve().parent
                                            / "package_tools.lock.json")
        programs = {name: Path("/usr/bin") / name for name in ("flatpak", "ostree")}
        for name, path in programs.items():
            if not path.is_file() or sha(path.read_bytes()) != lock.tool(name).executable_sha256:
                real_tools.missing(f"needs the pinned {name} at {path}")
        if not all(Path(f"/usr/bin/{tool}").is_file()
                   and sha(Path(f"/usr/bin/{tool}").read_bytes()) == digest
                   for tool, digest in producer.JAMMY_TOOLS.items()):
            real_tools.missing("requires the previously measured Jammy image")
        if subprocess.run(["bwrap", "--unshare-ipc", "--unshare-net", "--unshare-pid",
                           "--ro-bind", "/", "/", "--tmpfs", "/tmp", "--proc", "/proc",
                           "--dev", "/dev", "true"], capture_output=True).returncode:
            real_tools.missing("needs a host where bwrap may create its sandbox")
        self.agent_root = Path(agent)
        # flatpak validates what it exports: real icons and a real desktop entry.
        from test_linux_real_tools import APP, TREE, png
        for path in (self.source / "desktop/assets/icons").rglob("*.png"):
            path.write_bytes(png())
        (self.source / f"desktop/assets/platforms/linux/{APP}.desktop").write_bytes(
            TREE[f"share/applications/{APP}.desktop"][0])
        self.rebind()
        staged = assemble_module.stage(self.release, self.agent(), self.root / "real",
                                       source=self.source)
        record = fanout_module.check_flatpak_runtime(staged, lock, Path(home))
        self.assertEqual((record.subject, record.runtime_commit), ("staged-tree", PIN))
        self.assertEqual(record.node_version,
                         "v" + json.loads((self.agent_root / "agent.json").read_bytes())["node"])
        self.assertGreaterEqual(record.native_addons, 3)
        tar = self.assemble("tar", "real-tar", staged=staged, rebind=False)
        tarball = fanout_module.predict_tarball(tar, self.release, self.root / "real-predict")
        git_pin = patch.object(git_module, "GIT_FILES", REVIEWED_GIT_FILES)
        git_pin.start()  # the reviewed pin itself, not the fixture's
        self.addCleanup(git_pin.stop)
        git_tree = fanout_module.build_git_tree(lock, Path(home), self.root / "real-git")
        artifacts = self.fanout("flatpak", "real-flatpak", staged=staged, tarball=tarball,
                                runtime_check=record, git_tree=git_tree)
        abi = json.loads(artifacts.evidence["runtimeAbi"].read_bytes())
        self.assertEqual(abi["measured"]["runtimeCommit"], PIN)
        self.assertEqual(abi["checks"]["nativeAddonsLoadInRuntime"], "PASS")
        work = artifacts.root / "lane"
        work.mkdir()
        installed = intake._install_tarball(
            tarball.path, work / "stage", tarball.name.removesuffix(".tar.gz"),
            expected_sha256=tarball.sha256, expected_bytes=tarball.bytes)
        inventory = {row["path"]: {key: value for key, value in row.items() if key != "path"}
                     for row in installed["files"]}
        assets = {**programs, "metadata": artifacts.kit / "metadata"}
        formats.install_extra_tree(artifacts.kit / formats.EXTRA_MEMBER, work / "extra",
                                   dict(git_tree.files))
        bundle = formats.produce_flatpak(
            work / "stage", inventory, assets=assets, version="99.0.0",
            pins={name: sha(path.read_bytes()) for name, path in assets.items()},
            extra=(work / "extra", dict(git_tree.files)),
            output=work / "intcad-99.0.0-linux-x86_64.flatpak")
        inside = fanout_module.check_flatpak_runtime(staged, lock, Path(home), bundle=bundle)
        self.assertEqual((inside.subject, inside.runtime_commit, inside.node_version,
                          inside.native_addons),
                         ("bundle", PIN, record.node_version, record.native_addons))


if __name__ == "__main__":
    unittest.main()
