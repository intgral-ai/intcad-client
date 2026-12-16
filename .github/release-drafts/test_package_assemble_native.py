"""Offline contract for the MSI and DMG package inputs.

The fixtures are those of test_package_assemble.py plus the admitted WiX
recipe and Info.plist template of develop ee4c57f9 (``fixtures/``), a Windows
and a macOS agent folder, both native payloads and the WiX packages. What
``assemble`` writes is fed to the lanes' own code: ``native_package_workflow``
``extract_materials`` and ``stage``, which run ``produce_msi`` (with its
table, cabinet, identity and member readback) and the DMG sealing and
``produce_dmg``. Only the programs this host cannot run are stand-ins:
``wix.exe``, ``hdiutil`` and ``codesign``. No MSI or DMG is built here.
"""

import contextlib
import dataclasses
import difflib
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import plistlib
import re
import shutil
import stat
import sys
import time
import unittest
from unittest.mock import patch
from xml.etree import ElementTree
from xml.sax.saxutils import quoteattr
from zipfile import ZipFile

import agent_inputs
import linux_tarball_workflow as intake
import native_package_readback as native
import native_package_workflow as workflow
import package_assemble as assemble_module
import package_assemble_native as native_assemble
import package_inputs
import package_tools as tools
from test_native_package_readback import CodesignStandIn
from test_package_assemble import Case, SOURCE_FILES, lock_entries, tree_digest, write_tree
from test_package_tools import (
    DISPLAY, DLL, JAMMY, SEQUOIA, Codesign, Opener, apple_row, entry, lock_bytes, runtime_row, sha, system_row, tar_bytes,
    zip_bytes,
)

SCRIPTS = str(Path(__file__).resolve().parents[1] / "scripts")
if SCRIPTS not in sys.path:
    sys.path.append(SCRIPTS)
from windows_pe_fixture import pe_image  # noqa: E402
import build_info_fixture as info  # noqa: E402

HERE = Path(__file__).resolve().parent
WINDOWS = "x86_64-pc-windows-msvc"
MACOS = "aarch64-apple-darwin"
WXS = (HERE / "fixtures/client-ee4c57f-desktop-solidcraft.wxs").read_bytes()
PLIST = (HERE / "fixtures/client-ee4c57f-desktop-Info.plist.in").read_bytes()
PAGE = (HERE / "fixtures/client-9d64786-desktop-INTCAD-LICENSE.rtf").read_bytes()
HARVEST = '      <Files Include="$(var.BinDir)\\mastra-agent\\**" />'
SIGNER = ("CN=Microsoft Windows Software Compatibility Publisher, "
          "O=Microsoft Corporation, L=Redmond, S=Washington, C=US")
RECEIPT = {
    "schema": 1,
    "source": {"channel": "fixture channel", "installer": "https://example/vs"},
    "files": [{
        "name": "VCRUNTIME140.dll", "version": "1.0.0.0", "productVersion": "1.0.0.0",
        "machine": "AMD64", "sha256": hashlib.sha256(DLL).hexdigest(),
        "redistVersion": "14.52.37025",
        "sourcePath": "Microsoft.VC145.CRT\\VCRUNTIME140.dll", "signer": SIGNER,
        "usedBy": "fixture modules", "redistributable": True,
        "targets": [
            "mastra-agent/node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll",
            "mastra-agent/node_modules/@ast-grep/napi-win32-x64-msvc/VCRUNTIME140.dll",
        ],
    }],
}
RECEIPT_RAW = json.dumps(RECEIPT, indent=2).encode() + b"\n"
NATIVE_SOURCES = {
    "desktop/assets/platforms/windows/solidcraft.wxs": WXS,
    "desktop/assets/platforms/windows/solidcraft.en-us.wxl": b"<WixLocalization/>\n",
    "desktop/assets/icons/app/windows/exports/solidcraft.ico": b"\0\0\1\0 fixture ico",
    # The page PR #220 regenerated, as develop 9d647860 carries it.
    "desktop/packaging/windows/INTCAD-LICENSE.rtf": PAGE,
    "desktop/packaging/windows/vc-runtime-files.json": RECEIPT_RAW,
    "desktop/packaging/windows/VC-RUNTIME-NOTICE.txt": b"vc notice\n",
    "desktop/packaging/windows/VC-RUNTIME-TERMS.txt": b"vc terms\n",
    "desktop/assets/platforms/macos/Info.plist.in": PLIST,
    "desktop/assets/icons/app/macos/exports/icon.icns": b"icns fixture",
}
COMMON_AGENT = {
    "agent/main.mjs": (b"export {}\n", 0o755),
    "node_modules/@mastra/code-sdk/package.json": (b"{}\n", 0o644),
    "node_modules/@agentclientprotocol/sdk/package.json": (b"{}\n", 0o644),
    "node_modules/proto/lib/protocol.$.js": (b"// dollar\n", 0o644),
    "node_modules/proto/lib/empty.js": (b"", 0o644),
    "node_modules/proto/bin/run.js": (b"#!/usr/bin/env node\n", 0o755),
    "licenses/THIRD-PARTY-LICENSES.txt": (b"agent notices\n", 0o644),
    "licenses/NODE-LICENSE.txt": (b"node licence\n", 0o644),
}
LIBSQL = "node_modules/@libsql/win32-x64-msvc/"
AST_GREP = "node_modules/@ast-grep/napi-win32-x64-msvc/"
WINDOWS_AGENT = {
    **COMMON_AGENT,
    # The Windows Node comes out of its ZIP without an execute bit.
    "node.exe": (b"MZ fixture node.exe", 0o644),
    "agent.json": (json.dumps({"target": WINDOWS}).encode(), 0o644),
    LIBSQL + "index.node": (b"MZ libsql", 0o644),
    LIBSQL + "VCRUNTIME140.dll": (DLL, 0o644),
    AST_GREP + "ast-grep-napi.win32-x64-msvc.node": (b"MZ ast-grep", 0o644),
    AST_GREP + "VCRUNTIME140.dll": (DLL, 0o644),
    "licenses/VC-RUNTIME-NOTICE.txt": (b"vc notice\n", 0o644),
    "VC-RUNTIME-TERMS.txt": (b"vc terms\n", 0o644),
    "vc-runtime-receipt.json": (RECEIPT_RAW, 0o644),
}
MACHO = b"\xcf\xfa\xed\xfe"
MACOS_AGENT = {
    **COMMON_AGENT,
    "node": (MACHO + b" fixture node", 0o755),
    "agent.json": (json.dumps({"target": MACOS}).encode(), 0o644),
    "node_modules/@libsql/darwin-arm64/index.node": (MACHO + b" libsql", 0o755),
    "node_modules/bufferutil/prebuilds/darwin-arm64/bufferutil.node":
        (MACHO + b" bufferutil", 0o644),
}
AGENTS = {"msi": WINDOWS_AGENT, "dmg": MACOS_AGENT}
TARGETS = {"msi": WINDOWS, "dmg": MACOS}
# The desktop program records a release of the fixture binding (test_package_assemble).
RECORD = info.record(version="99.0.0", commit="2" * 40)
BINARIES = {
    # The MSI lane reads the executables' import tables, so they are real images.
    "msi": {"intcad.exe": info.pe(RECORD),
            "intcad-cli.exe": pe_image(marker=b"fixture cli")},
    "dmg": {"intcad": info.macho(RECORD),
            "intcad-cli": info.macho(b"fixture cli")},
}
WIX_TREE = {
    "wix.exe": b"MZ wix apphost", "wix.dll": b"MZ wix", "wix.runtimeconfig.json": b"{}",
    "DotnetToolSettings.xml": b"<DotNetCliTool/>",
    "runtimes/win-x64/native/wixnative.exe": b"MZ wixnative",
    "cubes/darice.cub": b"cube",
}
WIX_PACKAGE = zip_bytes([
    *((f"tools/net6.0/any/{name}", raw, 0o100644) for name, raw in WIX_TREE.items()),
    ("wix.nuspec", b"<package/>", 0o100644), ("[Content_Types].xml", b"<Types/>", 0o100644),
])
EXTENSIONS = {
    "wixtoolset.ui.wixext": "WixToolset.UI.wixext.dll",
    "wixtoolset.util.wixext": "WixToolset.Util.wixext.dll",
}
LICENCES = ("ATTRIBUTION.md", "NOTICE-BUNDLE.md", "THIRD-PARTY-LICENSES.txt",
            "LICENSE-MIT", "LICENSE-APACHE", "NOTICE",
            "ASSISTANT-THIRD-PARTY-NOTICES.txt", "WEB-VIEW-PLATFORM-NOTICES.txt",
            "MASTRA-AGENT-THIRD-PARTY-LICENSES.txt", "MASTRA-AGENT-NODE-LICENSE.txt")
MSI_ROOT = {
    "intcad.exe": "SolidcraftExe", "intcad-cli.exe": "SolidcraftCliExe",
    "LICENSE-MIT": "LicenseMit", "LICENSE-APACHE": "LicenseApache", "NOTICE": "Notice",
    "THIRD-PARTY-LICENSES.txt": "ThirdParty",
    "ASSISTANT-THIRD-PARTY-NOTICES.txt": "AssistantNotices",
    "WEB-VIEW-PLATFORM-NOTICES.txt": "WebViewNotices",
    "vc-runtime-accepted.json": "RuntimeAssentFile",
}
APP = "Intcad.app/Contents/"
DMG_AGENT = APP + "Resources/mastra-agent/"
CONTEXT = {"run_id": 456, "attempt": 1, "workflow_sha": "1" * 40}
NS = "{http://wixtoolset.org/schemas/v4/wxs}"


def wxs_layout(raw):
    """Resolve where a recipe installs each File, as WiX does; return Id -> path.

    Every File must take its bytes from the staged path it is installed at
    (``$(var.BinDir)`` is the staged root), except the assent record.
    """
    root = ElementTree.fromstring(raw)
    folders = {"INSTALLFOLDER": ""}
    for reference in root.iter(f"{NS}DirectoryRef"):
        for directory in reference.findall(f"{NS}Directory"):
            folders[directory.get("Id")] = "/".join(
                part for part in (folders[reference.get("Id")], directory.get("Name")) if part)
    layout = {}
    for group in root.iter(f"{NS}ComponentGroup"):
        for component in group.findall(f"{NS}Component"):
            base = folders[component.get("Directory") or group.get("Directory")]
            sub = (component.get("Subdirectory") or "").replace("\\", "/")
            for item in component.findall(f"{NS}File"):
                source = item.get("Source")
                if source == "$(var.AssentPath)":
                    name = "vc-runtime-accepted.json"
                else:
                    assert source.startswith("$(var.BinDir)\\"), source
                    name = source.rsplit("\\", 1)[1]
                path = "/".join(part for part in (base, sub, name) if part)
                if source != "$(var.AssentPath)":
                    assert source[len("$(var.BinDir)\\"):].replace("\\", "/") == path, source
                assert item.get("Id") not in layout
                layout[item.get("Id")] = path
    return layout


def decompiled(layout):
    """Stand in for ``wix msi decompile``: nested Directory elements, one File each."""
    folders, children = {"": []}, {"": set()}
    for identity, path in layout.items():
        parent, _, name = path.rpartition("/")
        folders.setdefault(parent, []).append((identity, name))
        while parent:
            up = parent.rpartition("/")[0]
            folders.setdefault(parent, [])
            children.setdefault(up, set()).add(parent)
            parent = up

    def render(prefix):
        text = "".join(f'<Component Id={quoteattr("C" + identity)}>'
                       f'<File Id={quoteattr(identity)} Name={quoteattr(name)}/></Component>'
                       for identity, name in sorted(folders[prefix]))
        for child in sorted(children.get(prefix, ())):
            text += (f'<Directory Id="d{hashlib.sha1(child.encode()).hexdigest()[:16]}" '
                     f'Name={quoteattr(child.rpartition("/")[2])}>{render(child)}</Directory>')
        return text

    return (f'<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package UpgradeCode='
            f'"{native.MSI_UPGRADE_CODE}"><StandardDirectory Id="ProgramFiles64Folder">'
            f'<Directory Id="INSTALLFOLDER" Name="Intcad">{render("")}</Directory>'
            f'</StandardDirectory></Package></Wix>').encode()


def msi_tables(file_ids, inventory, version):
    """The database WiX would write for the approved layout, in File.Sequence order."""
    ids = sorted(file_ids)
    owners = {"SolidcraftExe": "SolidcraftApp", "SolidcraftCliExe": "SolidcraftCli"}
    rows = [(identity, owners.get(identity, identity),
             str(inventory[file_ids[identity]]["size"]), str(index), "0")
            for index, identity in enumerate(ids, 1)]
    tables = {
        "Upgrade": [(native.MSI_UPGRADE_CODE, "", version, "512", "WIX_UPGRADE_DETECTED")],
        "AppSearch": [("INSTALLFOLDER", "PreviousInstallFolder")],
        "RegLocator": [("PreviousInstallFolder", "2", "Software\\Intcad", "InstallDir", "18")],
        "InstallExecuteSequence": [
            ("FindRelatedProducts", "", "25"), ("AppSearch", "", "50"),
            ("CostFinalize", "", "1000"), ("InstallValidate", "", "1400"),
            ("RemoveExistingProducts", "", "1401"), ("InstallInitialize", "", "1500")],
        "Feature": [("Main", "1")],
        "FeatureComponents": [("Main", "SolidcraftApp"), ("Main", "SolidcraftCli")],
        "File": rows,
        "Media": [("1", str(len(rows)), "#cab1.cab")],
    }
    cabinet = {identity: (inventory[file_ids[identity]]["size"], 0x20) for identity in ids}
    return tables, [cabinet]


class NativeCase(Case):
    def setUp(self):
        super().setUp()
        write_tree(self.source, NATIVE_SOURCES)
        self.agent_roots = {}
        for kind, files in AGENTS.items():
            root = self.root / "agents" / kind / "mastra-agent"
            write_tree(root, files)
            self.agent_roots[kind] = root
        programs = self.root / "runner-bin"
        programs.mkdir()
        self.programs = {}
        for name in ("hdiutil", "codesign"):
            (programs / name).write_bytes(MACHO + f" {name} of macos-15".encode())
            self.programs[name] = programs / name
        self.native_bodies = dict(self.bodies)
        rows, _ = lock_entries()
        node_win = WINDOWS_AGENT["node.exe"][0]
        node_mac = MACOS_AGENT["node"][0]
        win_zip = zip_bytes([("node-win/node.exe", node_win, 0o100755)])
        mac_tar = tar_bytes([("node-mac/bin/node", "file", node_mac, 0o755)])
        rows += [
            entry("node-win-x64", win_zip, "zip", runner="windows-2025", executable={
                "path": "node-win/node.exe", "sha256": sha(node_win)}),
            entry("node-darwin-arm64", mac_tar, "tar.xz", runner="macos-15", executable={
                "path": "node-mac/bin/node", "sha256": sha(node_mac)}),
            entry("wix", WIX_PACKAGE, "zip", runner="windows-2025"),
            runtime_row()[0],
            *(system_row(name, path.read_bytes(), path) for name, path in self.programs.items()),
        ]
        self.native_bodies[next(row["url"] for row in rows if row["name"] == "wix")] = \
            WIX_PACKAGE
        for name, dll in EXTENSIONS.items():
            raw = zip_bytes([(f"wixext5/{dll}", f"MZ {dll}".encode(), 0o100644),
                             (f"{name}.nuspec", b"<package/>", 0o100644)])
            rows.append(entry(name, raw, "zip", runner="windows-2025"))
            self.native_bodies[rows[-1]["url"]] = raw
        self.lock_rows = rows
        self.native_lock = self.lock_with()
        self.rebind()
        self.native_payloads, self.native_facts, self.native_releases = {}, {}, {}
        for kind, binaries in BINARIES.items():
            path = self.root / f"native-payload-{kind}.zip"
            path.write_bytes(zip_bytes([(name, raw, 0o100755) for name, raw in binaries.items()]))
            facts = {name: {"sha256": sha(raw), "bytes": len(raw)}
                     for name, raw in binaries.items()}
            self.native_payloads[kind] = path
            self.native_facts[kind] = facts
            label = "windows-2025" if kind == "msi" else "macos-15"
            self.native_releases[kind] = package_inputs.NativeInputs(
                shared=self.shared_inputs, kind=kind, payload=path,
                payload_artifact=package_inputs.ArtifactPin(
                    f"intcad-native-package-payload-{label}",
                    7302 if kind == "msi" else 7402,
                    sha(path.read_bytes()), path.stat().st_size),
                facts=facts, build_info=({"slice": kind},),
                receipt=package_inputs.ArtifactPin(
                    f"intcad-desktop-native-{label}",
                    7301 if kind == "msi" else 7401,
                    sha(f"receipt {kind}".encode()), 32))
        self.counter = 0
        self.lane_environment = {}

    def rebind(self):
        """Make the fixture source, as it is now, the admitted tree."""
        super().rebind()
        if hasattr(self, "native_releases"):
            self.native_releases = {
                kind: dataclasses.replace(
                    release, shared=self.shared_inputs)
                for kind, release in self.native_releases.items()}

    def native_release(self, kind, **changes):
        return dataclasses.replace(self.native_releases[kind], **changes)

    def lock_with(self, **changes):
        rows = [changes.get(row["name"], row) for row in self.lock_rows]
        path = self.root / f"native-lock-{len(list(self.root.glob('native-lock-*')))}.json"
        path.write_bytes(lock_bytes([row for row in rows if row is not None]))
        return tools.load_tool_lock(path)

    def native_agent(self, kind, **changes):
        root = self.agent_roots[kind]
        raw = (root / "agent.json").read_bytes()
        inventory = tools._inventory(root)
        smoke = {"status": "PASS", "summary": {"summary": "all passed"},
                 "log": self.root / "smoke.log", "logSha256": sha(b"smoke")}
        if kind == "msi":
            smoke["vcRuntime"] = {"status": "PASS", "loaded": [LIBSQL + "VCRUNTIME140.dll"],
                                  "sha256": sha(DLL), "log": self.root / "probe.log",
                                  "logSha256": sha(b"probe")}
        build = tools.AgentBuild(
            target=TARGETS[kind], root=root, agent_json=json.loads(raw),
            agent_json_sha256=sha(raw), inventory=inventory, file_count=len(inventory),
            check={"status": "PASS", "report": {"files": len(inventory)},
                   "log": self.root / "check.log", "logSha256": sha(b"check")},
            smoke=smoke, host_image=JAMMY if kind == "msi" else SEQUOIA)
        build = dataclasses.replace(build, **changes)
        platform, target = assemble_module.LANE_PLATFORMS[kind]
        tree_bytes = f"agent-tree-{kind}".encode()
        smoke_bytes = f"agent-smoke-{kind}".encode()
        return agent_inputs.AgentInputs(
            lane=kind, platform=platform, target=target,
            shared=self.native_releases[kind].shared, agent=build,
            tree_artifact=package_inputs.ArtifactPin(
                assemble_module.AGENT_TREE_PREFIX + platform,
                8802 if kind == "msi" else 8803,
                sha(tree_bytes), len(tree_bytes)),
            smoke_artifact=package_inputs.ArtifactPin(
                assemble_module.AGENT_SMOKE_PREFIX + platform,
                8902 if kind == "msi" else 8903,
                sha(smoke_bytes), len(smoke_bytes)),
            tree_sha256=sha(b"agent tree"), record_sha256=sha(b"record"),
            smoke_sha256=sha(b"smoke"))

    def native(self, kind, work=None, rebind=True, **changes):
        if rebind and "release" not in changes:
            self.rebind()
        self.counter += 1
        options = {"source": self.source, "opener": Opener(self.native_bodies),
                   "image": JAMMY if kind == "msi" else SEQUOIA}
        arguments = {"release": self.native_releases[kind], "agent": None,
                     "tools": self.native_lock}
        for key, value in changes.items():
            (arguments if key in arguments else options)[key] = value
        agent = arguments["agent"] or self.native_agent(kind)
        target = self.root / (work or f"native-{self.counter}")
        if kind == "dmg":
            staged = native_assemble.stage_dmg(
                arguments["release"], agent, arguments["tools"],
                target / "dmg-stage", source=options["source"])
            return native_assemble.assemble_dmg(
                staged.manifest, arguments["release"], agent, arguments["tools"],
                target, source=options["source"], opener=options["opener"],
                image=options["image"])
        return assemble_module.assemble(
            kind, arguments["release"], agent, arguments["tools"], target, **options)

    def refused(self, message, kind, **changes):
        with self.assertRaisesRegex(assemble_module.Refused, message):
            self.native(kind, **changes)

    def extract(self, artifacts):
        """Take the approval in exactly as the lane's stage step does."""
        work = artifacts.root / "lane-extract"
        stage, kit = work / "stage", work / "kit"
        stage.mkdir(parents=True)
        kit.mkdir()
        approval = workflow.extract_materials(artifacts.archive, artifacts.approval_sha256,
                                              self.binding, artifacts.kind, stage, kit)
        payload = self.native_payloads[artifacts.kind]
        native.stage_native_payload(artifacts.kind, payload, sha(payload.read_bytes()),
                                    self.native_facts[artifacts.kind], stage)
        native.verify_installer_tree(stage, approval["files"])
        native.verify_installer_tree(kit, approval["kit"])
        return approval, stage, kit

    def lane_stage(self, artifacts, run_dmg=None, context=CONTEXT):
        """Run the lane's own ``stage`` phase on the assembled approval."""
        kind = artifacts.kind
        work = self.root / f"lane-{kind}-{self.counter}"
        work.mkdir()
        binding = json.dumps(self.binding).encode()
        payload = self.native_payloads[kind]
        if kind == "dmg":
            inputs = work / "lane-inputs"
            inputs.mkdir()
            prepared = work / "dmg"
            prepared.mkdir()
            admission = inputs / "admission.zip"
            payload_path = inputs / "native-payload-dmg.zip"
            shutil.copyfile(artifacts.approval, prepared / "approval.json")
            shutil.copytree(artifacts.stage, prepared / "stage")
            shutil.copytree(artifacts.kit, prepared / "kit")
        else:
            admission = work / "admission.zip"
            payload_path = work / "payload.zip"
            shutil.copyfile(artifacts.archive, work / "approval.zip")
        with ZipFile(admission, "w") as archive:
            archive.writestr("binding.json", binding)
            archive.writestr("admission.json", b"{}")
        shutil.copyfile(payload, payload_path)
        output = self.root / f"outputs-{kind}-{self.counter}"
        output.touch()
        env = {"ADMISSION_SHA256": sha(admission.read_bytes()),
               "RELEASE_BINDING_SHA256": sha(binding),
               "NATIVE_APPROVAL_SHA256": artifacts.approval_sha256,
               "PAYLOAD_SHA256": sha(payload.read_bytes()),
               "PAYLOAD_BINARY_PINS": json.dumps(self.native_facts[kind]),
               "RELEASE_SOURCE_DATE_EPOCH": str(info.SOURCE_DATE_EPOCH),
               "INTCAD_LINUX_TAR_OUTPUT": str(output)}
        env.update(self.lane_environment)
        approval = json.loads(artifacts.approval.read_bytes())
        if kind == "msi":
            tables, directories = msi_tables(approval["fileIds"], approval["files"], "99.0.0")
            builds = []

            def wix(argv, *, work):
                argv = [str(part) for part in argv]
                if argv[1] == "build":
                    builds.append(argv)
                    Path(argv[argv.index("-o") + 1]).write_bytes(
                        bytes.fromhex("d0cf11e0a1b11ae1") + b"fixture database")
                    return
                layout = wxs_layout((Path(work) / "wix/package.wxs").read_bytes())
                extracted = Path(argv[argv.index("-x") + 1]) / "File"
                extracted.mkdir(parents=True)
                for identity, path in layout.items():
                    shutil.copyfile(work.parent / "stage" / path, extracted / identity)
                    (extracted / identity).chmod(int(approval["files"][path]["mode"], 8))
                Path(argv[argv.index("-o") + 1]).write_bytes(decompiled(layout))

            with patch.object(native, "_run_wix", side_effect=wix), \
                    patch.object(native, "read_tables", return_value=tables), \
                    patch.object(native, "read_summary_word_count",
                                 return_value=native.SUMMARY_COMPRESSED), \
                    patch.object(native, "embedded_cabinet_directories",
                                 return_value=directories):
                workflow.stage(kind, env, work, context)
            self.wix_build = builds[0]
        else:
            with patch.object(native, "_run_dmg_tool", side_effect=run_dmg):
                workflow.stage(kind, env, work, context)
        outputs = dict(line.split("=", 1) for line in output.read_text().splitlines())
        return work, outputs


class MsiTests(NativeCase):
    def test_msi_inputs_are_what_the_lane_takes_in(self):
        artifacts = self.native("msi", "msi")
        self.assertEqual(artifacts.root, self.root / "msi" / "msi")
        self.assertEqual(artifacts.approval_artifact, "intcad-msi-approval")
        self.assertEqual(sha(artifacts.archive.read_bytes()), artifacts.archive_sha256)
        approval, stage, kit = self.extract(artifacts)
        self.assertEqual(set(approval), {"format", "binding", "files", "kit", "fileIds"})
        self.assertEqual((approval["format"], approval["binding"]), ("msi", self.binding))
        files = approval["files"]
        self.assertEqual(dict(artifacts.files), files)
        self.assertEqual(set(files), set(MSI_ROOT) | {
            "mastra-agent/" + name for name in WINDOWS_AGENT})
        for name, raw in BINARIES["msi"].items():
            self.assertEqual(files[name], {"sha256": sha(raw), "size": len(raw),
                                           "mode": "0755"})
        # The six notices the admitted recipe installs, from B3's sources and pins.
        for name, origin in (("THIRD-PARTY-LICENSES.txt", "desktop/THIRD-PARTY-LICENSES.txt"),
                             ("LICENSE-MIT", "desktop/assets/render/notices/LICENSE-MIT"),
                             ("NOTICE", "desktop/assets/render/notices/NOTICE"),
                             ("ASSISTANT-THIRD-PARTY-NOTICES.txt",
                              "desktop/packages/assistant-web/THIRD-PARTY-NOTICES.txt"),
                             ("WEB-VIEW-PLATFORM-NOTICES.txt",
                              "desktop/packaging/notices/WEB-VIEW-PLATFORM-NOTICES.txt")):
            self.assertEqual((files[name]["sha256"], files[name]["mode"]),
                             (sha(SOURCE_FILES[origin]), "0644"))
        # runtime_terms.rs reads the receipt's first file digest from this record.
        assent = (stage / "vc-runtime-accepted.json").read_bytes()
        self.assertEqual(assent, b'{"receipt":"%s","channel":"msi"}'
                         % hashlib.sha256(DLL).hexdigest().encode())
        agent = {name[len("mastra-agent/"):]: row for name, row in files.items()
                 if name.startswith("mastra-agent/")}
        self.assertEqual({name: row["sha256"] for name, row in agent.items()},
                         {name: sha(raw) for name, (raw, _) in WINDOWS_AGENT.items()})
        self.assertEqual(agent["node.exe"]["mode"], "0755")
        self.assertEqual(agent["agent/main.mjs"]["mode"], "0644")
        self.assertEqual(agent["node_modules/proto/bin/run.js"]["mode"], "0755")
        self.assertEqual(agent["node_modules/proto/lib/empty.js"]["size"], 0)
        # The kit is what produce_msi runs, under the names it reads.
        self.assertEqual(set(approval["kit"]), {*WIX_TREE, *EXTENSIONS.values(),
                                                "package.wxs", "solidcraft.en-us.wxl",
                                                "solidcraft.ico", "INTCAD-LICENSE.rtf"})
        self.assertTrue({"wix.exe", "package.wxs"} | native.MSI_RECIPE_INPUTS
                        <= set(approval["kit"]))
        self.assertEqual({name: row["mode"] for name, row in approval["kit"].items()
                          if row["mode"] == "0755"}, {"wix.exe": "0755"})
        for name, raw in WIX_TREE.items():
            self.assertEqual((kit / name).read_bytes(), raw)
        for origin, name in (("desktop/assets/platforms/windows/solidcraft.en-us.wxl",
                              "solidcraft.en-us.wxl"),
                             ("desktop/assets/icons/app/windows/exports/solidcraft.ico",
                              "solidcraft.ico"),
                             ("desktop/packaging/windows/INTCAD-LICENSE.rtf",
                              "INTCAD-LICENSE.rtf")):
            self.assertEqual((kit / name).read_bytes(), NATIVE_SOURCES[origin])
        self.assertEqual((kit / "WixToolset.UI.wixext.dll").read_bytes(),
                         b"MZ WixToolset.UI.wixext.dll")
        # Every WiX File ID maps to exactly one installed file.
        ids = approval["fileIds"]
        self.assertEqual(sorted(ids.values()), sorted(files))
        self.assertEqual({path: identity for identity, path in ids.items()
                          if path in MSI_ROOT}, MSI_ROOT)
        self.assertEqual(wxs_layout((kit / "package.wxs").read_bytes()), ids)
        for key, path in artifacts.evidence.items():
            with self.subTest(evidence=key):
                document = json.loads(path.read_bytes())
                self.assertEqual((document["format"], document["target"]), ("msi", WINDOWS))
        self.assertEqual(artifacts.file_count, len(files))

    def test_the_lane_builds_and_reads_the_msi_back_from_these_inputs(self):
        artifacts = self.native("msi")
        work, outputs = self.lane_stage(artifacts)
        self.assertEqual(outputs["name"], "intcad-99.0.0-windows-x64.msi")
        self.assertEqual(Path(outputs["package"]).read_bytes()[:8],
                         bytes.fromhex("d0cf11e0a1b11ae1"))
        argv = self.wix_build
        self.assertIn("HasMastraAgent=1", argv)
        self.assertIn("HasMastra=0", argv)
        self.assertEqual(Path(argv[2]).name, "package.wxs")

    def test_the_lane_refuses_a_program_without_the_admitted_release_record(self):
        for kind in ("msi", "dmg"):
            artifacts = self.native(kind)
            for label, epoch, reason in (
                ("next day", str(info.SOURCE_DATE_EPOCH + 86_400), "field date"),
                ("no date", "", "source date"),
                ("malformed date", "1.5", "source date"),
            ):
                with self.subTest(kind=kind, label=label):
                    self.lane_environment = {"RELEASE_SOURCE_DATE_EPOCH": epoch}
                    self.counter += 1
                    with patch.object(native, "_run_wix", side_effect=AssertionError("no WiX")), \
                            patch.object(native, "_run_dmg_tool", side_effect=AssertionError("no hdiutil")), \
                            self.assertRaisesRegex(Exception, reason):
                        self.lane_stage(artifacts)
        self.lane_environment = {}

    def test_generated_recipe_differs_from_the_admitted_one_only_in_the_harvest(self):
        artifacts = self.native("msi")
        original = WXS.decode().splitlines()
        generated = (artifacts.kit / "package.wxs").read_bytes().decode().splitlines()
        changes = [op for op in difflib.SequenceMatcher(
            a=original, b=generated, autojunk=False).get_opcodes() if op[0] != "equal"]
        self.assertEqual(len(changes), 1)
        tag, first, last, start, end = changes[0]
        self.assertEqual((tag, original[first:last]), ("replace", [HARVEST]))
        self.assertEqual(end - start, len(WINDOWS_AGENT))
        pattern = re.compile(
            r'      <Component Id="(MastraAgent_[0-9a-f]{32})"(?: Subdirectory="[^"]+")?>'
            r'<File Id="\1" Source="\$\(var\.BinDir\)\\mastra-agent\\[^"]+" KeyPath="yes" />'
            r'</Component>')
        for line in generated[start:end]:
            self.assertRegex(line, pattern)
        self.assertTrue((artifacts.kit / "package.wxs").read_bytes().endswith(b"</Wix>\n"))

    def test_file_ids_are_deterministic_bounded_and_collision_checked(self):
        names = sorted(WINDOWS_AGENT)
        first = native_assemble.package_wxs(WXS, names)
        self.assertEqual(native_assemble.package_wxs(WXS, list(reversed(names))), first)
        raw, ids = first
        for identity in ids:
            self.assertRegex(identity, r"\A[A-Za-z_][A-Za-z0-9_.]{0,71}\Z")
        self.assertEqual(len({identity.casefold() for identity in ids}), len(ids))
        # An ID depends on its path alone.
        _, fewer = native_assemble.package_wxs(WXS, names[:3])
        self.assertTrue(fewer.items() <= ids.items())
        with patch.object(native_assemble, "_file_id", return_value="MastraAgent_same"):
            with self.assertRaisesRegex(native_assemble.Refused, "collide"):
                native_assemble.package_wxs(WXS, names)
        with patch.object(native_assemble, "_file_id", side_effect=lambda path: (
                "NOTICE" if path == names[0] else "MastraAgent_" + path.replace("/", "_"))):
            with self.assertRaisesRegex(native_assemble.Refused, "collide"):
                native_assemble.package_wxs(WXS, names[:1])
        with self.assertRaisesRegex(native_assemble.Refused, "WiX"):
            native_assemble.package_wxs(WXS, ["node_modules/x/$(var.Version).js"])

    def test_a_full_size_agent_stays_within_the_lane_limits(self):
        # The reference agents hold 10,741 files, many deep below node_modules.
        names = [f"node_modules/@scope-{index % 97}/package-{index % 1013}/dist/esm/"
                 f"internal/module-{index}.js" for index in range(10_741)]
        began = time.monotonic()
        raw, ids = native_assemble.package_wxs(WXS, names)
        self.assertLess(time.monotonic() - began, 10)
        self.assertEqual(len(ids), 10_741 + len(MSI_ROOT))
        # produce_msi reads at most 16 MiB of decompiled metadata. WiX writes
        # more per file than this stand-in (GUID, short name, source); allow 3x.
        self.assertLess(len(decompiled(ids)) * 3, 16 * 1024 * 1024)
        self.assertLess(len(raw), 16 * 1024 * 1024)
        ElementTree.fromstring(raw)

    def test_admitted_recipe_changes_are_refused(self):
        cases = {
            "no harvest": WXS.replace(HARVEST.strip().encode(), b""),
            "second harvest": WXS.replace(b"</Wix>", b"<Fragment><ComponentGroup Id='X'>"
                                          + HARVEST.strip().encode()
                                          + b"</ComponentGroup></Fragment></Wix>"),
            "another harvest": WXS.replace(b"</Wix>", b'<Fragment><ComponentGroup Id="X">'
                                           b'<Files Include="$(var.BinDir)\\x\\**" />'
                                           b"</ComponentGroup></Fragment></Wix>"),
            "literal file moved": WXS.replace(b'Source="$(var.BinDir)\\NOTICE"',
                                              b'Source="$(var.BinDir)\\NOTICE.txt"'),
            "literal file added": WXS.replace(
                b'<File Id="Notice" Source="$(var.BinDir)\\NOTICE" />',
                b'<File Id="Notice" Source="$(var.BinDir)\\NOTICE" />'
                b'<File Id="Readme" Source="$(var.BinDir)\\README.md" />'),
            "not XML": WXS.replace(b"</Wix>", b""),
        }
        for label, raw in cases.items():
            with self.subTest(label), self.assertRaises(native_assemble.Refused):
                native_assemble.package_wxs(raw, sorted(WINDOWS_AGENT))
        (self.source / "desktop/assets/platforms/windows/solidcraft.wxs").write_bytes(
            cases["no harvest"])
        self.refused("harvest", "msi")

    def test_the_regenerated_licence_page_is_taken_and_the_old_one_refused(self):
        artifacts = self.native("msi")
        self.assertEqual((artifacts.kit / "INTCAD-LICENSE.rtf").read_bytes(), PAGE)
        page = json.loads(artifacts.evidence["noticeDisposition"].read_bytes())["licencePage"]
        self.assertEqual(page["sha256"], "sha256:29c35f6c99fdd3bf75c5b4f7dfd350571f4a1"
                                         "18cfe1b93161ba49ff0c5537b1f")
        self.assertIn("sha256:879d8aaedecdc173c64bd056982d4a959ab97c41fb1c0176ae91dc32fb4b2b69",
                      native_assemble.REFUSED_LICENCE_PAGES)
        page = NATIVE_SOURCES["desktop/packaging/windows/INTCAD-LICENSE.rtf"]
        with patch.object(native_assemble, "REFUSED_LICENCE_PAGES",
                          {sha(page): "the page before PR #220"}):
            self.refused("licence page", "msi")
        path = self.source / "desktop/packaging/windows/INTCAD-LICENSE.rtf"
        path.write_bytes(b"not rtf\n")
        self.refused("licence page", "msi")

    def write_agent(self, kind, name, raw, mode=0o644):
        path = self.agent_roots[kind] / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)
        path.chmod(mode)

    def test_windows_agent_must_carry_the_reviewed_runtime(self):
        cases = {
            "receipt differs": ("vc-runtime-receipt.json", RECEIPT_RAW + b" ", "receipt"),
            "terms differ": ("VC-RUNTIME-TERMS.txt", b"other terms\n", "terms"),
            "notice differs": ("licenses/VC-RUNTIME-NOTICE.txt", b"other\n", "notice"),
            "runtime bytes differ": (LIBSQL + "VCRUNTIME140.dll", DLL + b"!", "VCRUNTIME140"),
        }
        for label, (name, raw, message) in cases.items():
            with self.subTest(label):
                self.write_agent("msi", name, raw)
                self.refused(message, "msi")
                self.write_agent("msi", name, WINDOWS_AGENT[name][0])
        (self.agent_roots["msi"] / AST_GREP / "VCRUNTIME140.dll").unlink()
        self.refused("VCRUNTIME140", "msi")
        self.write_agent("msi", AST_GREP + "VCRUNTIME140.dll", DLL)
        self.refused("lock", "msi", tools=self.lock_with(**{
            "vcruntime140.dll": runtime_row(DLL + b"!")[0]}))

    def test_agent_refusals_hold_for_the_native_lanes(self):
        not_run = {"status": "NOT_RUN", "reason": tools.WINDOWS_SMOKE, "log": None,
                   "logSha256": None}
        self.refused("agent check", "msi", agent=self.native_agent(
            "msi", check={"status": "FAIL"}))
        self.refused("smoke did not run", "msi", agent=self.native_agent("msi", smoke=not_run))
        self.refused("local_reference", "msi",
                     agent=self.native_agent("msi", smoke=not_run),
                     local_reference=True)
        smoke = {"status": "PASS", "summary": {"summary": "all passed"}, "log": None,
                 "logSha256": sha(b"smoke")}
        self.refused("VCRUNTIME140.dll loads from the agent folder", "msi",
                     agent=self.native_agent("msi", smoke=smoke))
        self.refused("agent target|another package lane|target", "msi",
                     agent=self.native_agent("dmg"))
        self.refused("agent target|another package lane|target", "dmg",
                     agent=self.native_agent("msi"))
        build = self.native_agent("msi")
        self.write_agent("msi", "agent/main.mjs", b"changed\n")
        self.refused("differs from its build", "msi", agent=build)
        self.write_agent("msi", "agent/main.mjs", b"export {}\n", 0o755)
        self.write_agent("msi", "node.exe", b"MZ another node")
        self.refused("Node program differs", "msi")
        self.write_agent("msi", "node.exe", WINDOWS_AGENT["node.exe"][0])
        self.write_agent("msi", "NODE.exe", b"case twin")
        self.refused("collides", "msi")

    def test_release_and_source_refusals(self):
        release = self.native_release("msi")
        facts = {**release.facts,
                 "intcad.exe": {"sha256": sha(b"other"), "bytes": 5}}
        self.refused("native payload", "msi",
                     release=dataclasses.replace(release, facts=facts))
        self.rebind()
        (self.source / "desktop/assets/platforms/windows/solidcraft.en-us.wxl").write_bytes(
            b"<changed/>")
        self.refused("differs from the admitted tree", "msi", rebind=False)
        self.refused("staged", "msi", staged=object())
        self.refused("tarball", "msi", tarball=object())

    def test_an_executable_on_the_dynamic_c_runtime_is_refused(self):
        binaries = {**BINARIES["msi"], "intcad.exe": pe_image(("KERNEL32.dll", "VCRUNTIME140.dll"))}
        path = self.root / "native-payload-msi-dynamic-crt.zip"
        raw = zip_bytes([(name, data, 0o100755) for name, data in binaries.items()])
        path.write_bytes(raw)
        base_release = self.native_release("msi")
        facts = {name: {"sha256": sha(data), "bytes": len(data)}
                 for name, data in binaries.items()}
        pin = package_inputs.ArtifactPin(
            base_release.payload_artifact.name,
            base_release.payload_artifact.artifact_id, sha(raw), len(raw))
        release = dataclasses.replace(
            base_release, payload=path, payload_artifact=pin, facts=facts)
        self.refused("intcad.exe loads VCRUNTIME140.dll", "msi", release=release)


class DmgTests(NativeCase):
    def test_dmg_inputs_are_what_the_lane_takes_in(self):
        artifacts = self.native("dmg", "dmg")
        self.assertEqual(artifacts.approval_artifact, "intcad-dmg-approval")
        approval, stage, kit = self.extract(artifacts)
        self.assertEqual(approval["fileIds"], {})
        files = approval["files"]
        expected = {APP + "MacOS/Intcad", APP + "MacOS/intcad-cli", APP + "Info.plist",
                    APP + "PkgInfo", APP + "Resources/Intcad.icns",
                    *(APP + "Resources/Licenses/" + name for name in LICENCES),
                    *(DMG_AGENT + name for name in MACOS_AGENT)}
        self.assertEqual(set(files), expected)
        info = plistlib.loads((stage / APP / "Info.plist").read_bytes())
        self.assertEqual((info["CFBundleShortVersionString"], info["CFBundleVersion"],
                          info["SolidCraftVersion"]), ("99.0.0",) * 3)
        self.assertEqual((info["CFBundleExecutable"], info["CFBundleIdentifier"],
                          info["CFBundleIconFile"]), ("Intcad", "ai.intgral.intcad", "Intcad"))
        self.assertNotIn(b"@", (stage / APP / "Info.plist").read_bytes().split(b"-->", 1)[1])
        self.assertEqual((stage / APP / "PkgInfo").read_bytes(), b"APPL????")
        self.assertEqual((stage / APP / "Resources/Intcad.icns").read_bytes(), b"icns fixture")
        self.assertEqual(files[APP + "Resources/Licenses/MASTRA-AGENT-NODE-LICENSE.txt"]["sha256"],
                         sha(MACOS_AGENT["licenses/NODE-LICENSE.txt"][0]))
        self.assertEqual(files[APP + "Resources/Licenses/NOTICE"]["sha256"],
                         sha(SOURCE_FILES["desktop/assets/render/notices/NOTICE"]))
        self.assertEqual(files[DMG_AGENT + "node"]["mode"], "0755")
        self.assertEqual(files[DMG_AGENT + "agent/main.mjs"]["mode"], "0644")
        self.assertEqual(set(approval["kit"]), {"hdiutil", "codesign"})
        for name, path in self.programs.items():
            self.assertEqual(approval["kit"][name], {"sha256": sha(path.read_bytes()),
                                                     "size": path.stat().st_size,
                                                     "mode": "0755"})
        agent = json.loads(artifacts.evidence["agentDisposition"].read_bytes())
        self.assertEqual(agent["nodeSha256"], sha(MACOS_AGENT["node"][0]))
        self.assertEqual(agent["sealing"]["signedInTheLane"], [
            name for name, _ in native.seal_plan(files)])

    def test_the_lane_seals_the_approved_bundle_and_reads_the_dmg_back(self):
        artifacts = self.native("dmg")
        codesign, created = CodesignStandIn(), {}

        def run(argv, *, work):
            argv = [str(part) for part in argv]
            if Path(argv[0]).name == "codesign":
                return codesign(argv, work=work)
            if argv[1] == "create":
                created["source"] = Path(argv[argv.index("-srcfolder") + 1])
                Path(argv[-1]).write_bytes(b"fixture image")
            elif argv[1] == "attach":
                shutil.copytree(created["source"], argv[argv.index("-mountpoint") + 1],
                                dirs_exist_ok=True)

        work, outputs = self.lane_stage(artifacts, run_dmg=run)
        self.assertEqual(outputs["name"], "intcad-99.0.0-macos-aarch64.dmg")
        record_path = work / "sealed-inventory.json"
        self.assertEqual(outputs["sealed_inventory_sha256"], sha(record_path.read_bytes()))
        record = json.loads(record_path.read_bytes())
        self.assertEqual(record["approvalSha256"], artifacts.approval_sha256)
        approved = artifacts.files
        changed = {name for name, row in record["files"].items()
                   if name in approved and row != approved[name]}
        self.assertEqual(changed, {
            APP + "MacOS/Intcad", APP + "MacOS/intcad-cli", DMG_AGENT + "node",
            DMG_AGENT + "node_modules/@libsql/darwin-arm64/index.node",
            DMG_AGENT + "node_modules/bufferutil/prebuilds/darwin-arm64/bufferutil.node"})
        self.assertEqual(set(record["files"]) - set(approved),
                         {APP + "_CodeSignature/CodeResources"})
        self.assertEqual(Path(outputs["package"]).read_bytes(), b"fixture image")

    def test_reviewed_lock_names_the_dmg_kit_as_apple_platform_programs(self):
        lock = tools.load_tool_lock(HERE / "package_tools.lock.json")
        members = native_assemble._kit_plan("dmg", None, lock, SEQUOIA)
        self.assertEqual(sorted(members), ["codesign", "hdiutil"])
        for name, member in members.items():
            self.assertEqual(member["tool"].origin["kind"], "apple-platform", name)
        with self.assertRaisesRegex(assemble_module.Refused, "runner"):
            native_assemble._kit_plan("dmg", None, lock, JAMMY)

    def apple_system(self):
        """A stand-in system volume holding this week's two Apple programs."""
        system = self.root / "system"
        (system / "usr/bin").mkdir(parents=True)
        for name, path in self.programs.items():
            (system / "usr/bin" / name).write_bytes(path.read_bytes())
        identifiers = {"hdiutil": "com.apple.hdiutil",
                       "codesign": "com.apple.security.codesign"}
        lock = self.lock_with(**{name: apple_row(name, identifier)
                                 for name, identifier in identifiers.items()})

        def codesign(argv):
            name = Path(str(argv[-1])).name
            if "--verify" in argv:
                return 0, ""
            return 0, DISPLAY.format(path=argv[-1], identifier=identifiers[name])

        return system, lock, codesign

    def test_dmg_kit_is_taken_by_apple_platform_signature(self):
        system, lock, codesign = self.apple_system()
        with patch.object(tools, "_APPLE_ROOT", system), \
                patch.object(tools, "_codesign", codesign):
            artifacts = self.native("dmg", tools=lock)
        approval, _, kit = self.extract(artifacts)
        toolchain = json.loads(artifacts.evidence["toolchain"].read_bytes())
        rows = {row["member"]: row for row in toolchain["members"]}
        self.assertEqual(set(rows), {"hdiutil", "codesign"})
        for name, path in self.programs.items():
            raw = path.read_bytes()
            # The lane is bound to the bytes found on this runner, by digest.
            self.assertEqual(approval["kit"][name], {"sha256": sha(raw), "size": len(raw),
                                                     "mode": "0755"})
            self.assertEqual((kit / name).read_bytes(), raw)
            row = rows[name]
            self.assertEqual(row["origin"], f"tool:{name}:/usr/bin/{name}")
            self.assertEqual((row["sha256"], row["archiveSha256"]), (sha(raw), None))
            self.assertEqual(row["trust"]["rule"], "apple-platform")
            self.assertEqual(row["trust"]["sha256"], sha(raw))
            self.assertEqual(row["trust"]["requirement"],
                             f'anchor apple and identifier "{row["trust"]["identifier"]}"')
            self.assertEqual(row["trust"]["platformIdentifier"], 15)

    def test_dmg_kit_without_apples_signature_is_refused(self):
        system, lock, shown = self.apple_system()
        unsigned = lambda argv: (1, "") if "--verify" in argv else shown(argv)
        with patch.object(tools, "_APPLE_ROOT", system), \
                patch.object(tools, "_codesign", unsigned):
            self.refused("Apple platform signature", "dmg", tools=lock)
        with patch.object(tools, "_APPLE_ROOT", system), \
                patch.object(tools, "_codesign", Codesign(identifier="com.apple.ditto")):
            self.refused("is signed as 'com.apple.ditto', expected", "dmg", tools=lock)

    def test_dmg_refusals(self):
        unmeasured = {**system_row("hdiutil", b"x", "/usr/bin/hdiutil"), "measured": False,
                      "reason": "measure on macos-15", "sha256": None, "bytes": None,
                      "version": None}
        self.refused("not measured", "dmg", tools=self.lock_with(hdiutil=unmeasured))
        self.refused("runner", "dmg", image=JAMMY)
        self.write_agent_dmg("node", MACHO + b" another node", 0o755)
        self.refused("Node program differs", "dmg")
        self.write_agent_dmg("node", MACOS_AGENT["node"][0], 0o755)
        template = self.source / "desktop/assets/platforms/macos/Info.plist.in"
        for label, raw in {
            "no short version token": PLIST.replace(b"@SHORT_VERSION@", b"1.0.0"),
            "other identifier": PLIST.replace(b"ai.intgral.intcad<", b"ai.example.app<"),
            "unknown token": PLIST.replace(b"<string>Intcad</string>",
                                           b"<string>@NAME@</string>", 1),
            "layered icon": PLIST.replace(b"<key>CFBundleIconFile</key>",
                                          b"<key>CFBundleIconName</key><string>x</string>"
                                          b"<key>CFBundleIconFile</key>"),
            "not a plist": b"<plist>",
        }.items():
            with self.subTest(label):
                template.write_bytes(raw)
                self.refused("Info.plist", "dmg")
        template.write_bytes(PLIST)

    def test_every_file_the_lane_will_sign_must_be_mach_o(self):
        for name, mode in (("node_modules/bufferutil/prebuilds/darwin-arm64/bufferutil.node",
                            0o644),
                           ("node_modules/@libsql/darwin-arm64/index.node", 0o755)):
            with self.subTest(name):
                self.write_agent_dmg(name, b"module.exports = {}\n", mode)
                self.refused("not a Mach-O file", "dmg")
                self.write_agent_dmg(name, MACOS_AGENT[name][0], mode)
        # A file the lane does not sign may be anything.
        self.write_agent_dmg("node_modules/proto/lib/data.node.txt", b"text", 0o644)
        self.native("dmg")

    def write_agent_dmg(self, name, raw, mode):
        path = self.agent_roots["dmg"] / name
        path.write_bytes(raw)
        path.chmod(mode)


@contextlib.contextmanager
def without_fchmod():
    """Model a Windows interpreter, where ``os.fchmod`` does not exist."""
    saved = os.fchmod
    del os.fchmod
    try:
        yield
    finally:
        os.fchmod = saved


def simulated_dmg_tools():
    """Stand-ins for ``codesign`` and ``hdiutil``; no Apple program runs."""
    codesign, created = CodesignStandIn(), {}

    def run(argv, *, work):
        argv = [str(part) for part in argv]
        if Path(argv[0]).name == "codesign":
            return codesign(argv, work=work)
        if argv[1] == "create":
            created["source"] = Path(argv[argv.index("-srcfolder") + 1])
            Path(argv[-1]).write_bytes(b"fixture image")
        elif argv[1] == "attach":
            shutil.copytree(created["source"], argv[argv.index("-mountpoint") + 1],
                            dirs_exist_ok=True)

    return run


class NativeRecordPortabilityTests(NativeCase):
    """The MSI lane runs on windows-2025: no POSIX-only call on its path."""

    def test_private_write_is_exclusive_and_needs_no_fchmod(self):
        path = self.root / "private-record.json"
        with without_fchmod():
            self.assertFalse(hasattr(os, "fchmod"))
            intake._write_private(path, b'{"record":1}\n')
            with self.assertRaises(FileExistsError):
                intake._write_private(path, b"replaced\n")
            link = self.root / "private-link.json"
            link.symlink_to(self.root / "elsewhere.json")
            with self.assertRaises(FileExistsError):
                intake._write_private(link, b"through a link\n")
            self.assertFalse((self.root / "elsewhere.json").exists())
        self.assertEqual(path.read_bytes(), b'{"record":1}\n')
        self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o600)
        # On POSIX the owner-only mode is still enforced with fchmod.
        calls = []
        real = os.fchmod
        with patch.object(os, "fchmod", side_effect=lambda fd, mode: (
                calls.append(mode), real(fd, mode))):
            intake._write_private(self.root / "posix-record.json", b"x\n")
        self.assertEqual(calls, [0o600])

    def test_native_record_writer_needs_no_fchmod(self):
        with without_fchmod():
            path = workflow._write_record(self.root / "msi-readback.json",
                                          {"schemaVersion": 1})
        self.assertEqual(path.read_bytes(), b'{"schemaVersion":1}\n')

    def test_release_stage_writes_no_rehearsal_record_and_needs_no_fchmod(self):
        for kind in ("msi", "dmg"):
            with self.subTest(kind=kind):
                artifacts = self.native(kind)
                with without_fchmod():
                    work, outputs = self.lane_stage(
                        artifacts, run_dmg=simulated_dmg_tools())
                self.assertEqual(outputs["name"],
                                 f"intcad-99.0.0-{workflow.LANES[kind][1]}.{kind}")
                self.assertNotIn("readback_record", outputs)
                self.assertFalse((work / f"{kind}-readback.json").exists())
                self.assertEqual(sorted(path.name for path in work.glob("*-readback.json")), [])

    def test_stage_refuses_a_caller_purpose_other_than_the_binding(self):
        # The release binding of this fixture under a rehearsal caller of the
        # same lane: both native lanes refuse before any tool runs.
        for kind in ("msi", "dmg"):
            with self.subTest(kind=kind):
                artifacts = self.native(kind)
                self.counter += 1
                context = CONTEXT | {"purpose": "rehearsal", "lane": kind}
                with patch.object(native, "_run_wix",
                                  side_effect=AssertionError("no WiX")), \
                        patch.object(native, "_run_dmg_tool",
                                     side_effect=AssertionError("no hdiutil")), \
                        self.assertRaisesRegex((intake.Refused, workflow.Refused), "purpose"):
                    self.lane_stage(artifacts, context=context)


class MsiRuntimeEvidenceTests(NativeCase):
    """The MSI rehearsal record of the locked VC++ runtime and its placement."""

    def staged(self):
        artifacts = self.native("msi")
        approval, stage, _ = self.extract(artifacts)
        return approval, stage

    def test_runtime_comes_from_the_lock_and_is_measured_beside_both_modules(self):
        approval, stage = self.staged()
        record = workflow._msi_runtime_evidence(stage, approval, self.native_lock)
        tool = self.native_lock.tool("vcruntime140.dll")
        self.assertEqual(record["receiptSha256"], sha(RECEIPT_RAW))
        self.assertEqual(len(record["files"]), 1)
        row = record["files"][0]
        self.assertEqual(
            (row["name"], row["version"], row["sha256"], row["bytes"]),
            ("VCRUNTIME140.dll", tool.version, tool.executable_sha256,
             tool.executable_bytes))
        self.assertEqual(row["source"], {
            "package": tool.url.rsplit("/", 1)[1], "url": tool.url,
            "packageSha256": tool.sha256, "packageBytes": tool.bytes,
            "member": tool.executable_path})
        ids = {path: identity for identity, path in approval["fileIds"].items()}
        self.assertEqual(row["deployments"], [
            {"path": "mastra-agent/" + AST_GREP + "VCRUNTIME140.dll",
             "fileId": ids["mastra-agent/" + AST_GREP + "VCRUNTIME140.dll"],
             "besideNativeModules": [
                 "mastra-agent/" + AST_GREP + "ast-grep-napi.win32-x64-msvc.node"],
             "measured": {"sha256": sha(DLL), "bytes": len(DLL)},
             "result": "MATCH"},
            {"path": "mastra-agent/" + LIBSQL + "VCRUNTIME140.dll",
             "fileId": ids["mastra-agent/" + LIBSQL + "VCRUNTIME140.dll"],
             "besideNativeModules": ["mastra-agent/" + LIBSQL + "index.node"],
             "measured": {"sha256": sha(DLL), "bytes": len(DLL)},
             "result": "MATCH"},
        ])

    def test_runtime_measurement_refuses_drift_from_the_lock_or_placement(self):
        approval, stage = self.staged()
        dll = stage / "mastra-agent" / LIBSQL / "VCRUNTIME140.dll"
        original = dll.read_bytes()
        dll.write_bytes(original + b"!")
        with self.assertRaisesRegex(intake.Refused, "staged"):
            workflow._msi_runtime_evidence(stage, approval, self.native_lock)
        dll.write_bytes(original)
        module = stage / "mastra-agent" / AST_GREP / "ast-grep-napi.win32-x64-msvc.node"
        moved = {name: row for name, row in approval["files"].items()
                 if not name.endswith("ast-grep-napi.win32-x64-msvc.node")}
        with self.assertRaisesRegex(intake.Refused, "native module"):
            workflow._msi_runtime_evidence(
                stage, approval | {"files": moved}, self.native_lock)
        self.assertTrue(module.is_file())
        other = self.lock_with(**{"vcruntime140.dll": runtime_row(
            version="9.9.9.9")[0]})
        with self.assertRaisesRegex(intake.Refused, "lock"):
            workflow._msi_runtime_evidence(stage, approval, other)


class NativeDeterminismTests(NativeCase):
    def test_output_is_byte_identical_across_runs(self):
        for kind in ("msi", "dmg"):
            with self.subTest(kind):
                first = self.native(kind, f"one-{kind}")
                previous = os.umask(0o077)
                try:
                    second = self.native(kind, f"two-{kind}")
                finally:
                    os.umask(previous)
                for name in ("stage", "kit", "evidence"):
                    self.assertEqual(tree_digest(first.root / name),
                                     tree_digest(second.root / name), name)
                for name in ("archive", "approval", "inventory"):
                    self.assertEqual(getattr(first, name).read_bytes(),
                                     getattr(second, name).read_bytes(), name)
                self.assertFalse((first.root / "lane").exists())


if __name__ == "__main__":
    unittest.main()
