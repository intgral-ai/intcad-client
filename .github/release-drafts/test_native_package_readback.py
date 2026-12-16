import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import call, patch
from urllib.request import Request
from zipfile import ZipFile

import msi_cab_directory as cabinets
import native_package_readback as native
import native_package_workflow as workflow

SCRIPTS = str(Path(__file__).resolve().parents[1] / "scripts")
if SCRIPTS not in sys.path:
    sys.path.append(SCRIPTS)
from windows_pe_fixture import pe_image  # noqa: E402
import build_info_fixture as info  # noqa: E402
import build_info_record as reader  # noqa: E402


EMPTY = {"sha256": "sha256:" + hashlib.sha256(b"").hexdigest(), "size": 0, "mode": "0644"}
AGENT = {"msi": "mastra-agent/",
         "dmg": "Intcad.app/Contents/Resources/mastra-agent/"}


def metadata(raw, mode="0755"):
    return {"sha256": "sha256:" + hashlib.sha256(raw).hexdigest(),
            "size": len(raw), "mode": mode}


def cabinet(members, name=lambda text: text.encode(), reserve=(0, 0, 0)):
    """Build one uncompressed single-folder cabinet from (name, bytes) members."""
    directory, payload, offset = b"", b"", 0
    for member, raw in members:
        directory += struct.pack("<IIHHHH", len(raw), offset, 0, 0, 0, 0x20)
        directory += name(member) + b"\0"
        payload += raw
        offset += len(raw)
    header_reserve, folder_reserve, data_reserve = reserve
    optional = struct.pack("<HBB", *reserve) + b"\0" * header_reserve if any(reserve) else b""
    coff_files = 36 + len(optional) + 8 + folder_reserve
    data = coff_files + len(directory)
    flags = 4 if any(reserve) else 0
    header = struct.pack("<4sIIIIIBBHHHHH", b"MSCF", 0,
                         data + 8 + data_reserve + len(payload), 0,
                         coff_files, 0, 3, 1, 1, len(members), flags, 0, 0)
    return header + optional + struct.pack("<IHH", data, 1, 0) + b"\0" * folder_reserve + \
        directory + struct.pack("<IHH", 0, len(payload), len(payload)) + \
        b"\0" * data_reserve + payload


def approval_archive(root, kind, files, kit=None, file_ids=None, content=None):
    """Write a native approval archive whose member bytes match their pins."""
    kit = {"hdiutil": metadata(b"xxxx")} if kit is None else kit
    content = content or {}
    binding = {"runId": 1}
    approval = {"format": kind, "binding": binding, "files": files,
                "kit": kit, "fileIds": file_ids or {}}
    raw = json.dumps(approval).encode()
    path = root / "approval.zip"
    with ZipFile(path, "w") as archive:
        archive.writestr("approval.json", raw)
        for label, inventory in (("files", files), ("kit", kit)):
            for name, fact in inventory.items():
                if name in content:
                    payload = content[name]
                elif type(fact["size"]) is not int or fact["size"] == 0:
                    payload = b""
                else:
                    payload = b"x" * fact["size"]
                archive.writestr(f"{label}/{name}", payload)
    return path, "sha256:" + hashlib.sha256(raw).hexdigest(), binding


class NativeInstallerReadbackTests(unittest.TestCase):
    def test_msi_tables_require_upgrade_reinstallation_and_main_feature_members(self):
        version = "0.1.4"
        tables = {
            "Upgrade": [(native.MSI_UPGRADE_CODE, "", version, "512", "WIX_UPGRADE_DETECTED")],
            "AppSearch": [("INSTALLFOLDER", "PreviousInstallFolder")],
            "RegLocator": [("PreviousInstallFolder", "2", "Software\\Intcad", "InstallDir", "18")],
            "InstallExecuteSequence": [
                ("FindRelatedProducts", "", "25"), ("AppSearch", "", "50"),
                ("CostFinalize", "", "1000"), ("InstallValidate", "", "1400"),
                ("RemoveExistingProducts", "", "1401"), ("InstallInitialize", "", "1500"),
            ],
            "Feature": [("Main", "1")],
            "FeatureComponents": [("Main", "SolidcraftApp"), ("Main", "SolidcraftCli")],
            "File": [("SolidcraftExe", "SolidcraftApp", "1024", "1", "0"),
                     ("SolidcraftCliExe", "SolidcraftCli", "512", "2", "0")],
        }
        native.verify_msi_tables(tables, version)
        for name in ("Upgrade", "RegLocator", "FeatureComponents"):
            with self.subTest(table=name), self.assertRaises(native.Refused):
                native.verify_msi_tables(tables | {name: []}, version)
        with self.assertRaisesRegex(native.Refused, "same-version"):
            native.verify_msi_tables(tables | {"Upgrade": [
                (native.MSI_UPGRADE_CODE, "", version, "514", "WIX_UPGRADE_DETECTED"),
            ]}, version)
        with self.assertRaisesRegex(native.Refused, "same-version"):
            native.verify_msi_tables(tables | {"Upgrade": [
                (native.MSI_UPGRADE_CODE, "9.0.0", version, "512", "WIX_UPGRADE_DETECTED"),
            ]}, version)
        for condition, order in (("0", "1401"), ("", "9999"), ("", "1501")):
            with self.subTest(condition=condition, order=order):
                rows = [(action, condition, order) if action == "RemoveExistingProducts"
                        else (action, guard, number)
                        for action, guard, number in tables["InstallExecuteSequence"]]
                with self.assertRaisesRegex(native.Refused, "upgrade or install-directory"):
                    native.verify_msi_tables(tables | {"InstallExecuteSequence": rows}, version)

    def test_client_artifact_storage_redirects_never_receive_the_token(self):
        request = Request("https://api.github.com/repos/intgral-ai/intcad-client/actions/artifacts/42/zip",
                          headers={"Authorization": "Bearer fixture"})
        redirects = workflow.ClientArtifactRedirect()
        for host in ("productionresultssa4.blob.core.windows.net",
                     "productionresultssa30.blob.core.windows.net"):
            follow = redirects.redirect_request(request, None, 302, "", {}, f"https://{host}/signed")
            self.assertFalse(follow.has_header("Authorization"))
        with self.assertRaises(workflow.intake.Refused):
            redirects.redirect_request(request, None, 302, "", {},
                                       "https://productionresultssa30.blob.core.windows.net.example/signed")

    def test_native_reader_enables_only_the_authorized_run_listing(self):
        class Response:
            def __enter__(self):
                return self

            def __exit__(self, *args):
                return False

            def read(self, size):
                return b""

        class Opener:
            def __init__(self):
                self.urls = []

            def open(self, request, timeout):
                self.urls.append(request.full_url)
                return Response()

        listing = ("repos/intgral-ai/intcad-client/actions/runs/17/artifacts"
                   "?per_page=100&page=1")
        run_route = "repos/intgral-ai/intcad-client/actions/runs/17"
        jobs_route = (run_route + "/attempts/1/jobs?per_page=100")
        other_run = listing.replace("/runs/17/", "/runs/18/")
        other_run_route = run_route.replace("/runs/17", "/runs/18")
        for factory in (
                lambda: workflow.Reader("fixture-token"),
                lambda: workflow.Reader("fixture-token", listing_run_id=18),
        ):
            reader = factory()
            reader.opener = Opener()
            for path, limit in (
                    (listing, 4 * 1024 * 1024),
                    (run_route, 1024 * 1024),
                    (jobs_route, 4 * 1024 * 1024)):
                with self.subTest(path=path):
                    with self.assertRaises(workflow.intake.Refused):
                        reader.fetch(path, limit)
            self.assertEqual(reader.opener.urls, [])
        for bad in (0, True, "17"):
            with self.subTest(listing_run_id=bad):
                with self.assertRaises(workflow.intake.Refused):
                    workflow.Reader("fixture-token", listing_run_id=bad)

        opener = Opener()
        reader = workflow.Reader("fixture-token", listing_run_id=17)
        reader.opener = opener
        self.assertEqual(reader.fetch(listing, 4 * 1024 * 1024), b"")
        self.assertEqual(reader.fetch(run_route, 1024 * 1024), b"")
        self.assertEqual(reader.fetch(jobs_route, 4 * 1024 * 1024), b"")
        self.assertEqual(opener.urls, [
            "https://api.github.com/" + listing,
            "https://api.github.com/" + run_route,
            "https://api.github.com/" + jobs_route,
        ])
        for path, limit in (
                (other_run, 4 * 1024 * 1024),
                (other_run_route, 1024 * 1024),
                (other_run_route + "/attempts/1/jobs?per_page=100",
                 4 * 1024 * 1024),
                (listing, 1024),
                (run_route, 4 * 1024 * 1024),
                (jobs_route, 1024 * 1024),
                ("repos/intgral-ai/intcad-client/actions/runs/17/artifacts"
                 "?per_page=100&page=6", 4 * 1024 * 1024),
                ("repos/intgral-ai/intcad-client/actions/runs/17"
                 "/attempts/2/jobs?per_page=100", 4 * 1024 * 1024),
                ("repos/intgral-ai/intcad-client/actions/artifacts/0", 1024)):
            with self.subTest(path=path, limit=limit):
                with self.assertRaises(workflow.intake.Refused):
                    reader.fetch(path, limit)
        self.assertEqual(reader.fetch(
            "repos/intgral-ai/intcad-client/actions/artifacts/17", 1024), b"")

    def test_frozen_msi_recipe_has_required_inputs_and_retains_upgrade_identity(self):
        kit, stage = Path("/kit"), Path("/stage")
        args = native.msi_recipe_arguments(kit, stage, {"mastra-agent/agent.json": {}}, "0.1.4")
        for value in (str(kit / "WixToolset.UI.wixext.dll"), str(kit / "WixToolset.Util.wixext.dll"),
                      str(kit / "solidcraft.en-us.wxl"), "HasMastra=0", "HasMastraAgent=1",
                      f"IconPath={kit / 'solidcraft.ico'}",
                      f"LicenseRtf={kit / 'INTCAD-LICENSE.rtf'}",
                      f"AssentPath={stage / 'vc-runtime-accepted.json'}"):
            self.assertIn(value, args)
        xml = f"""<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">
        <Package UpgradeCode="{native.MSI_UPGRADE_CODE}">
          <StandardDirectory Id="ProgramFiles6432Folder"><Directory Id="INSTALLFOLDER" Name="Intcad">
            <Component><File Id="SolidcraftExe" Name="intcad.exe"/>
            <File Id="SolidcraftCliExe" Name="intcad-cli.exe"/></Component>
          </Directory></StandardDirectory>
        </Package></Wix>"""
        native.verify_msi_identity(xml.encode(), {"SolidcraftExe": "intcad.exe",
                                                 "SolidcraftCliExe": "intcad-cli.exe"})
        with self.assertRaisesRegex(native.Refused, "upgrade identity"):
            native.verify_msi_identity(xml.replace(native.MSI_UPGRADE_CODE, "wrong").encode(), {})
        with self.assertRaisesRegex(native.Refused, "install mapping"):
            native.verify_msi_identity(xml.replace('Name="Intcad"', 'Name="Other"').encode(),
                                       {"SolidcraftExe": "intcad.exe", "SolidcraftCliExe": "intcad-cli.exe"})

    def test_native_artifact_download_refuses_same_size_digest_swap(self):
        class Provider:
            def download(self, route, limit, out):
                self.route = route
                out.write(b"changed")

        with tempfile.TemporaryDirectory() as temporary, patch.object(
                workflow.intake, "_artifact_record",
                return_value={"size_in_bytes": 7}) as metadata_lookup:
            expected = metadata(b"correct")["sha256"]
            context = {"run_id": 21}
            with self.assertRaisesRegex(workflow.intake.Refused, "archive digest mismatch"):
                workflow.download(Provider(), 99, "native-kit", expected,
                                  Path(temporary) / "artifact.zip", same_run=context)
            self.assertEqual(metadata_lookup.call_args.kwargs["same_run"], context)

    def test_msi_cabinet_member_ids_bind_to_the_approved_install_layout(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "WixDesktopFile").write_bytes(b"desktop")
            (root / "WixCliFile").write_bytes(b"cli")
            for path in root.iterdir():
                path.chmod(0o755)
            inventory = {"intcad.exe": metadata(b"desktop"), "intcad-cli.exe": metadata(b"cli")}
            mapping = {"WixDesktopFile": "intcad.exe", "WixCliFile": "intcad-cli.exe"}
            rows = [("WixDesktopFile", "Main", "7", "1", "0"), ("WixCliFile", "Main", "3", "2", "0")]
            media = [("1", "2", "#cab1.cab")]
            directories = [cabinets.parse(cabinet([("WixDesktopFile", b"desktop"),
                                                   ("WixCliFile", b"cli")]))]
            native.verify_msi_cabinet(root, inventory, mapping, rows,
                                      native.msi_media_plan(media, rows, True), directories)
            (root / "WixCliFile").write_bytes(b"bad")
            with self.assertRaisesRegex(native.Refused, "digest mismatch"):
                native.verify_msi_cabinet(root, inventory, mapping, rows,
                                          native.msi_media_plan(media, rows, True), directories)
            with self.assertRaisesRegex(native.Refused, "member mapping"):
                native.verify_msi_cabinet(root, inventory, {"WixDesktopFile": "intcad.exe"},
                                          rows, native.msi_media_plan(media, rows, True), directories)

    def test_msi_cabinet_readback_proves_every_member_in_its_cabinet(self):
        agent = AGENT["msi"]
        dollar = f"{agent}node_modules/vscode-languageserver-protocol/lib/common/protocol.$.js"
        empty = f"{agent}node_modules/hono/dist/cjs/utils/headers.js"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for name, raw, mode in (("WixDesktopFile", b"desktop", 0o755),
                                    ("WixDollarFile", b"binding", 0o644),
                                    ("WixEmptyFile", b"", 0o644)):
                (root / name).write_bytes(raw)
                (root / name).chmod(mode)
            inventory = {"intcad.exe": metadata(b"desktop"), empty: EMPTY,
                         dollar: metadata(b"binding", "0644")}
            mapping = {"WixDesktopFile": "intcad.exe", "WixEmptyFile": empty,
                       "WixDollarFile": dollar}
            rows = [("WixDesktopFile", "Main", "7", "1", "0"), ("WixEmptyFile", "Main", "0", "2", "0"),
                    ("WixDollarFile", "Main", "7", "3", "0")]
            media = [("1", "3", "#cab1.cab")]
            plan = native.msi_media_plan(media, rows, True)
            directories = [cabinets.parse(cabinet([
                ("WixDesktopFile", b"desktop"), ("WixEmptyFile", b""),
                ("WixDollarFile", b"binding")]))]
            native.verify_msi_cabinet(root, inventory, mapping, rows, plan, directories)
            (root / "WixEmptyFile").unlink()
            with self.assertRaisesRegex(native.Refused, "missing installer members"):
                native.verify_msi_cabinet(root, inventory, mapping, rows, plan, directories)
            (root / "WixEmptyFile").write_bytes(b"")
            (root / "WixEmptyFile").chmod(0o644)
            for members in ([("WixDesktopFile", b"desktop"), ("WixDollarFile", b"binding")],
                            [("WixDesktopFile", b"desktop"), ("WixEmptyFile", b""),
                             ("WixDollarFile", b"binding"), ("WixExtraFile", b"")],
                            [("WixDesktopFile", b"desktop"), ("WixEmptyFile", b""),
                             ("WixDollarFile", b"binding"), ("WixExtraFile", b"extra")],
                            [("WixDesktopFile", b"desktop!"), ("WixEmptyFile", b""),
                             ("WixDollarFile", b"binding")]):
                with self.subTest(members=[name for name, _ in members]), \
                        self.assertRaisesRegex(native.Refused, "cabinet members differ"):
                    native.verify_msi_cabinet(root, inventory, mapping, rows, plan, [
                        cabinets.parse(cabinet(members))])
            with self.assertRaisesRegex(native.Refused, "duplicate MSI cabinet member"):
                native.verify_msi_cabinet(root, inventory, mapping, rows, plan, [
                    cabinets.parse(cabinet([("WixDesktopFile", b"desktop"),
                                            ("wixdesktopfile", b"desktop"),
                                            ("WixEmptyFile", b""),
                                            ("WixDollarFile", b"binding")]))])
            (root / "WixDesktopFile").write_bytes(b"destkop")
            with self.assertRaisesRegex(native.Refused, "digest mismatch"):
                native.verify_msi_cabinet(root, inventory, mapping, rows, plan, directories)
            (root / "WixDesktopFile").write_bytes(b"desktop")

    def test_msi_file_table_rows_must_match_the_approved_members(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for name, raw in (("WixDesktopFile", b"desktop"), ("WixEmptyFile", b"")):
                (root / name).write_bytes(raw)
                (root / name).chmod(0o755 if raw else 0o644)
            inventory = {"intcad.exe": metadata(b"desktop"),
                         "mastra-agent/empty.js": EMPTY}
            mapping = {"WixDesktopFile": "intcad.exe", "WixEmptyFile": "mastra-agent/empty.js"}
            rows = [("WixDesktopFile", "Main", "7", "1", "0"), ("WixEmptyFile", "Main", "0", "2", "0")]
            plan = native.msi_media_plan([("1", "2", "#cab1.cab")], rows, True)
            directories = [cabinets.parse(cabinet([("WixDesktopFile", b"desktop"),
                                                   ("WixEmptyFile", b"")]))]
            native.verify_msi_cabinet(root, inventory, mapping, rows, plan, directories)
            for rejected in (rows + [("WixOther", "Main", "1", "3", "0")],
                             rows + [("WixDesktopFile", "Main", "7", "3", "0")],
                             rows[:1],
                             []):
                with self.subTest(rows=rejected), \
                        self.assertRaisesRegex(native.Refused, "file table"):
                    native.verify_msi_cabinet(root, inventory, mapping, rejected, plan, directories)
            with self.assertRaisesRegex(native.Refused, "file size mismatch"):
                native.verify_msi_cabinet(root, inventory, mapping,
                                          [("WixDesktopFile", "Main", "6", "1", "0"),
                                           ("WixEmptyFile", "Main", "0", "2", "0")],
                                          plan, directories)
            with self.assertRaisesRegex(native.Refused, "duplicate MSI cabinet member"):
                native.verify_msi_cabinet(root, inventory, mapping, rows,
                                          native.msi_media_plan(
                                              [("1", "1", "#cab1.cab"),
                                               ("2", "2", "#cab2.cab")], rows, True),
                                          directories * 2)

    def test_msi_file_placement_follows_the_media_table(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for name, raw, mode in (("WixDesktopFile", b"desktop", 0o755),
                                    ("WixCliFile", b"cli", 0o755)):
                (root / name).write_bytes(raw)
                (root / name).chmod(mode)
            inventory = {"intcad.exe": metadata(b"desktop"), "intcad-cli.exe": metadata(b"cli")}
            mapping = {"WixDesktopFile": "intcad.exe", "WixCliFile": "intcad-cli.exe"}
            rows = [("WixDesktopFile", "Main", "7", "1", "0"), ("WixCliFile", "Main", "3", "2", "0")]
            plan = native.msi_media_plan([("1", "1", "#cab1.cab"), ("2", "2", "#cab2.cab")], rows, True)
            self.assertEqual(plan[1], {"WixDesktopFile": 0, "WixCliFile": 1})
            desktop = cabinets.parse(cabinet([("WixDesktopFile", b"desktop")]))
            cli = cabinets.parse(cabinet([("WixCliFile", b"cli")]))
            native.verify_msi_cabinet(root, inventory, mapping, rows, plan, [desktop, cli])
            with self.assertRaisesRegex(native.Refused, "cabinet placement"):
                native.verify_msi_cabinet(root, inventory, mapping, rows, plan, [cli, desktop])

    def test_msi_media_must_be_embedded_and_ordered(self):
        rows = [("WixDesktopFile", "Main", "7", "3", "0")]
        for media, message in (([("1", "1", "cab1.cab")], "not an embedded cabinet"),
                               ([("2", "3", "#cab1.cab"), ("1", "1", "#cab2.cab")], "media order"),
                               ([("1", "2", "#cab1.cab"), ("2", "2", "#cab2.cab")], "media order"),
                               ([("1", "2", "#cab1.cab")], "not covered by the media table"),
                               ([("1", "one", "#cab1.cab")], "media order"),
                               ([], "media table")):
            with self.subTest(media=media), self.assertRaisesRegex(native.Refused, message):
                native.msi_media_plan(media, rows, True)

    def test_msi_members_must_end_up_compressed_in_a_cabinet(self):
        media = [("1", "1", "#cab1.cab")]

        def rows(attributes):
            return [("WixDesktopFile", "Main", "7", "1", attributes)]

        self.assertEqual(native.msi_media_plan(media, rows("0"), True)[1],
                         {"WixDesktopFile": 0})
        self.assertEqual(native.msi_media_plan(media, rows(str(0x4000)), False)[1],
                         {"WixDesktopFile": 0})
        for attributes, compressed in ((str(0x2000), True), ("0", False)):
            with self.subTest(attributes=attributes, compressed=compressed), \
                    self.assertRaisesRegex(native.Refused, "not compressed"):
                native.msi_media_plan(media, rows(attributes), compressed)
        with self.assertRaisesRegex(native.Refused, "compression attributes"):
            native.msi_media_plan(media, rows(str(0x6000)), True)

    def test_msi_file_sequences_and_cabinet_order_are_exact(self):
        with self.assertRaisesRegex(native.Refused, "duplicate MSI file sequence"):
            native.msi_media_plan([("1", "2", "#cab1.cab")], [
                ("WixDesktopFile", "Main", "7", "1", "0"),
                ("WixCliFile", "Main", "3", "1", "0")], True)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for name, raw in (("WixDesktopFile", b"desktop"), ("WixCliFile", b"cli")):
                (root / name).write_bytes(raw)
                (root / name).chmod(0o755)
            inventory = {"intcad.exe": metadata(b"desktop"), "intcad-cli.exe": metadata(b"cli")}
            mapping = {"WixDesktopFile": "intcad.exe", "WixCliFile": "intcad-cli.exe"}
            rows = [("WixDesktopFile", "Main", "7", "1", "0"),
                    ("WixCliFile", "Main", "3", "2", "0")]
            plan = native.msi_media_plan([("1", "2", "#cab1.cab")], rows, True)
            with self.assertRaisesRegex(native.Refused, "member order"):
                native.verify_msi_cabinet(root, inventory, mapping, rows, plan, [
                    cabinets.parse(cabinet([("WixCliFile", b"cli"),
                                            ("WixDesktopFile", b"desktop")]))])
            native.verify_msi_cabinet(root, inventory, mapping, rows, plan, [
                cabinets.parse(cabinet([("WixDesktopFile", b"desktop"),
                                        ("WixCliFile", b"cli")]))])

    def test_msi_media_is_validated_before_the_decompile_extraction(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            stage, kit = root / "stage", root / "kit"
            stage.mkdir()
            kit.mkdir()
            (stage / "intcad.exe").write_bytes(b"desktop")
            (stage / "intcad.exe").chmod(0o755)
            kit_files = {name: b"tool" for name in
                         native.MSI_RECIPE_INPUTS | {"wix.exe", "package.wxs"}}
            for name, raw in kit_files.items():
                (kit / name).write_bytes(raw)
                (kit / name).chmod(0o755)
            tables = {"Media": [("1", "1", "cab1.cab")],
                      "File": [("WixDesktopFile", "Main", "7", "1", "0")]}

            def build(argv, *, work):
                Path(argv[argv.index("-o") + 1]).write_bytes(
                    bytes.fromhex("d0cf11e0a1b11ae1"))

            with patch.object(native, "verify_msi_tables"), \
                    patch.object(native, "read_tables", return_value=tables), \
                    patch.object(native, "read_summary_word_count", return_value=2), \
                    patch.object(native, "_run_wix", side_effect=build) as run:
                with self.assertRaisesRegex(native.Refused, "not an embedded cabinet"):
                    native.produce_msi(stage, {"intcad.exe": metadata(b"desktop")},
                                       {"WixDesktopFile": "intcad.exe"}, kit,
                                       {name: metadata(raw) for name, raw in kit_files.items()},
                                       "0.1.4", root / "test.msi")
                self.assertEqual([call.args[0][1] for call in run.call_args_list], ["build"])

    def test_msi_refuses_a_changed_wix_kit_before_any_tool_runs(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            stage, kit = root / "stage", root / "kit"
            stage.mkdir()
            kit.mkdir()
            (kit / "wix.exe").write_bytes(b"wrong package")
            (kit / "package.wxs").write_bytes(b"recipe")
            for path in kit.iterdir():
                path.chmod(0o755)
            with patch.object(native, "_run_wix") as run:
                with self.assertRaisesRegex(native.Refused, "digest mismatch"):
                    native.produce_msi(stage, {}, {}, kit, {
                        "wix.exe": metadata(b"right package"),
                        "package.wxs": metadata(b"recipe"),
                    }, "0.1.4", root / "test.msi")
                run.assert_not_called()
                self.assertFalse((root / "test.msi").exists())

    def test_dmg_readback_is_readonly_and_detaches_on_rejected_bytes(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            stage = root / "stage"
            binary = stage / "Intcad.app/Contents/MacOS/Intcad"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b"verified")
            binary.chmod(0o755)
            header = {"Intcad.app/Contents/MacOS/Intcad": metadata(b"verified")}
            tool = root / "hdiutil"
            tool.write_bytes(b"approved tool")
            output = root / "intcad-0.1.4-macos-aarch64.dmg"

            def command(argv, **kwargs):
                if argv[1] == "create":
                    Path(argv[-1]).write_bytes(b"image")
                elif argv[1] == "attach":
                    self.assertIn("-readonly", argv)
                    mounted = Path(argv[argv.index("-mountpoint") + 1])
                    shutil.copytree(stage, mounted, dirs_exist_ok=True)
                    (mounted / next(iter(header))).write_bytes(b"modified")

            with patch.object(native, "_run_dmg_tool", side_effect=command) as run:
                with self.assertRaisesRegex(native.Refused, "digest mismatch"):
                    native.produce_dmg(stage, header, tool, metadata(b"approved tool")["sha256"], output)
                self.assertEqual([call.args[0][1] for call in run.call_args_list],
                                 ["create", "attach", "detach"])
                self.assertFalse(output.exists())

    def test_each_format_maps_its_own_verified_binaries_and_rejects_substitution(self):
        for kind, names in (
            ("msi", {"intcad.exe": "intcad.exe", "intcad-cli.exe": "intcad-cli.exe"}),
            ("dmg", {"intcad": "Intcad.app/Contents/MacOS/Intcad",
                     "intcad-cli": "Intcad.app/Contents/MacOS/intcad-cli"}),
        ):
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                payload = root / "build.zip"
                members = {name: pe_image(marker=name.encode()) if kind == "msi"
                           else f"staged {name}".encode() for name in names}
                pins = {name: {"sha256": metadata(raw)["sha256"], "bytes": len(raw)}
                        for name, raw in members.items()}
                with ZipFile(payload, "w") as archive:
                    for name, raw in members.items():
                        archive.writestr(name, raw)
                stage = root / "stage"
                stage.mkdir()
                native.stage_native_payload(kind, payload, metadata(payload.read_bytes())["sha256"],
                                            pins, stage)
                inventory = {names[name]: metadata(raw) for name, raw in members.items()}
                native.verify_installer_tree(stage, inventory)
                first = stage / next(iter(names.values()))
                raw = first.read_bytes()
                first.write_bytes(bytes([raw[0] ^ 1]) + raw[1:])
                with self.assertRaisesRegex(native.Refused, "digest mismatch"):
                    native.verify_installer_tree(stage, inventory)

                other_stage = root / "other"
                other_stage.mkdir()
                with self.assertRaisesRegex(native.Refused, "archive digest mismatch"):
                    native.stage_native_payload(kind, payload, "sha256:" + "0" * 64,
                                                pins, other_stage)
                self.assertEqual(list(other_stage.iterdir()), [])

    def test_scripts_directory_comes_after_the_drafts_on_the_import_path(self):
        # A scripts module must never shadow a release-drafts module.
        drafts = Path(native.__file__).resolve().parent
        program = (
            "import json, sys\n"
            "drafts, scripts = sys.argv[1:3]\n"
            "sys.path[:] = [drafts] + [p for p in sys.path if p not in (drafts, scripts)]\n"
            "import native_package_readback\n"
            "print(json.dumps([sys.path.count(scripts), sys.path.index(scripts) == len(sys.path) - 1,\n"
            "                  native_package_readback.crt.__file__]))\n"
        )
        result = subprocess.run([sys.executable, "-I", "-B", "-c", program, str(drafts), SCRIPTS],
                                capture_output=True, text=True, cwd=drafts, check=True)
        count, last, module = json.loads(result.stdout)
        self.assertEqual((count, last), (1, True))
        self.assertEqual(Path(module).parent, Path(SCRIPTS))

    def test_msi_payload_refuses_an_executable_that_loads_a_vc_runtime(self):
        for label, raw, refusal in (
            ("VC runtime import", pe_image(("KERNEL32.dll", "VCRUNTIME140.dll")), "VCRUNTIME140.dll"),
            ("UCRT import", pe_image(("KERNEL32.dll", "api-ms-win-crt-runtime-l1-1-0.dll")),
             "api-ms-win-crt-runtime-l1-1-0.dll"),
            ("delay-loaded C++ runtime", pe_image(delay_imports=("msvcp140.dll",)), "msvcp140.dll"),
            ("not an x64 image", b"MZ fixture cli", "intcad-cli.exe"),
        ):
            with self.subTest(label=label), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                members = {"intcad.exe": pe_image(), "intcad-cli.exe": raw}
                pins = {name: {"sha256": metadata(content)["sha256"], "bytes": len(content)}
                        for name, content in members.items()}
                payload = root / "build.zip"
                with ZipFile(payload, "w") as archive:
                    for name, content in members.items():
                        archive.writestr(name, content)
                stage = root / "stage"
                stage.mkdir()
                with self.assertRaisesRegex(native.Refused, refusal):
                    native.stage_native_payload("msi", payload, metadata(payload.read_bytes())["sha256"],
                                                pins, stage)


class NativeBuildInfoTests(unittest.TestCase):
    """The staged desktop program of each native lane carries the release record."""

    EXPECTED = reader.expected(version=info.VERSION, commit=info.COMMIT,
                               source_date_epoch=info.SOURCE_DATE_EPOCH,
                               account_values=info.PRODUCTION_ACCOUNT)

    def stage(self, kind, program):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        stage = Path(temporary.name)
        for name, relative in native.BINARY_LAYOUTS[kind].items():
            path = stage / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(program if name in ("intcad.exe", "intcad") else b"cli without a record")
        return stage

    def test_each_lane_reads_its_own_desktop_program(self):
        for kind, program, slices in (
            ("msi", info.pe(info.record()), ["pe"]),
            ("dmg", info.macho(info.record()), ["macho"]),
            ("dmg", info.fat((info.CPU_X86_64, info.macho(info.record(), cputype=info.CPU_X86_64)),
                             (info.CPU_ARM64, info.macho(info.record()))), ["x86_64", "arm64"]),
        ):
            with self.subTest(kind=kind, slices=slices):
                facts = native.check_build_info(kind, self.stage(kind, program), self.EXPECTED)
                self.assertEqual([fact["slice"] for fact in facts], slices)

    def test_a_missing_or_wrong_record_is_a_lane_refusal(self):
        for kind, program, reason in (
            ("msi", info.pe(), "no build-info record"),
            ("msi", info.pe(info.record(release="0")), "field release"),
            ("msi", info.pe(info.record() + info.record()), "2 build-info records"),
            ("msi", info.macho(info.record()), "PE"),
            ("dmg", info.macho(info.record(commit="0" * 40)), "field commit"),
            ("dmg", info.macho(info.record(date="2026-12-14")), "field date"),
            ("dmg", info.fat((info.CPU_X86_64, info.macho(cputype=info.CPU_X86_64)),
                             (info.CPU_ARM64, info.macho(info.record()))), "x86_64"),
            ("dmg", info.pe(info.record()), "Mach-O"),
        ):
            with self.subTest(kind=kind, reason=reason), self.assertRaisesRegex(native.Refused, reason):
                native.check_build_info(kind, self.stage(kind, program), self.EXPECTED)

    def test_the_program_must_be_a_regular_staged_file(self):
        stage = self.stage("dmg", info.macho(info.record()))
        program = stage / native.BINARY_LAYOUTS["dmg"]["intcad"]
        program.unlink()
        with self.assertRaises(native.Refused):
            native.check_build_info("dmg", stage, self.EXPECTED)
        program.symlink_to(stage / native.BINARY_LAYOUTS["dmg"]["intcad-cli"])
        with self.assertRaises(native.Refused):
            native.check_build_info("dmg", stage, self.EXPECTED)
        with self.assertRaises(native.Refused):
            native.check_build_info("tar", stage, self.EXPECTED)


class NativeApprovalInventoryTests(unittest.TestCase):
    """The built-in agent folder is the only place empty and '$' names may exist."""

    def extract(self, kind, files, kit=None, content=None):
        # addCleanup rather than enterContext (Python 3.11+): the release jobs run Jammy's 3.10.
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        path, digest, binding = approval_archive(root, kind, files, kit, content=content)
        stage, tools = root / "stage", root / "kit"
        stage.mkdir()
        tools.mkdir()
        workflow.extract_materials(path, digest, binding, kind, stage, tools)
        return stage

    def test_native_agent_folder_carries_empty_files_and_dollar_members(self):
        for kind, prefix in AGENT.items():
            with self.subTest(kind=kind):
                dollar = f"{prefix}node_modules/vscode-languageserver-protocol/lib/common/protocol.$.js"
                empty = f"{prefix}node_modules/hono/dist/cjs/utils/headers.js"
                files = {f"{prefix}agent.json": metadata(b"{}", "0644"), empty: EMPTY,
                         dollar: metadata(b"binding", "0644")}
                stage = self.extract(kind, files, content={f"{prefix}agent.json": b"{}",
                                                           dollar: b"binding"})
                self.assertEqual((stage / empty).read_bytes(), b"")
                self.assertEqual((stage / empty).stat().st_size, 0)
                self.assertEqual((stage / dollar).read_bytes(), b"binding")

    def test_empty_and_dollar_members_outside_the_agent_folder_are_refused(self):
        outside = {"msi": "intcad.exe", "dmg": "Intcad.app/Contents/MacOS/Intcad"}
        for kind, prefix in AGENT.items():
            with self.subTest(kind=kind):
                with self.assertRaisesRegex(workflow.intake.Refused, "invalid native member pin"):
                    self.extract(kind, {outside[kind]: EMPTY})
                with self.assertRaisesRegex(workflow.intake.Refused, "unsafe native member path"):
                    self.extract(kind, {"lib/protocol.$.js": metadata(b"x")})
                with self.assertRaisesRegex(workflow.intake.Refused, "unsafe native member path"):
                    self.extract(kind, {f"{prefix}../protocol.$.js": metadata(b"x")})
                with self.assertRaisesRegex(workflow.intake.Refused, "invalid native member pin"):
                    self.extract(kind, {f"{prefix}agent.json": metadata(b"{}")},
                                 kit={f"{prefix}empty.js": EMPTY})
                with self.assertRaisesRegex(workflow.intake.Refused, "unsafe native member path"):
                    self.extract(kind, {f"{prefix}agent.json": metadata(b"{}")},
                                 kit={"protocol.$.js": metadata(b"x")})

    def test_empty_agent_member_requires_the_empty_digest_and_readonly_mode(self):
        for kind, prefix in AGENT.items():
            with self.subTest(kind=kind):
                name = f"{prefix}node_modules/node-domexception/.history/index_20210527203842.js"
                with self.assertRaisesRegex(workflow.intake.Refused, "invalid native member pin"):
                    self.extract(kind, {name: EMPTY | {"sha256": metadata(b"x")["sha256"]}})
                with self.assertRaisesRegex(workflow.intake.Refused, "invalid native member pin"):
                    self.extract(kind, {name: EMPTY | {"mode": "0755"}})
                with self.assertRaisesRegex(workflow.intake.Refused, "invalid native member pin"):
                    self.extract(kind, {name: EMPTY | {"size": "0"}})

    def test_look_alike_and_cross_lane_prefixes_get_no_relaxation(self):
        lookalikes = {
            "msi": ("mastra-agent2", "Mastra-Agent", "./mastra-agent", "x/mastra-agent",
                    "Intcad.app/Contents/Resources/mastra-agent"),
            "dmg": ("Intcad.app/Contents/Resources/mastra-agent2",
                    "Intcad.app/Contents/Resources/Mastra-Agent",
                    "x/Intcad.app/Contents/Resources/mastra-agent",
                    "mastra-agent"),
        }
        for kind, prefixes in lookalikes.items():
            for prefix in prefixes:
                with self.subTest(kind=kind, prefix=prefix):
                    with self.assertRaises(workflow.intake.Refused):
                        self.extract(kind, {f"{prefix}/empty.js": EMPTY})
                    with self.assertRaises(workflow.intake.Refused):
                        self.extract(kind, {f"{prefix}/protocol.$.js": metadata(b"x")})


class MsiCabinetDirectoryTests(unittest.TestCase):
    def test_directory_reads_empty_and_regular_members(self):
        directory = cabinets.parse(cabinet([("EmptyFile", b""), ("DataFile", b"bytes")]))
        self.assertEqual(directory, {"EmptyFile": (0, 0x20), "DataFile": (5, 0x20)})

    def test_directory_reads_reserved_header_folder_and_data_bytes(self):
        directory = cabinets.parse(cabinet([("EmptyFile", b""), ("DataFile", b"bytes")],
                                           reserve=(4, 2, 3)))
        self.assertEqual(directory, {"EmptyFile": (0, 0x20), "DataFile": (5, 0x20)})

    def test_directory_rejects_duplicate_traversal_and_encoded_names(self):
        for members in ([("Same", b"a"), ("Same", b"b")], [("..", b"a")],
                        [("a/b", b"a")], [("a\\b", b"a")], [("", b"a")]):
            with self.subTest(members=members), self.assertRaises(cabinets.CabinetError):
                cabinets.parse(cabinet(members))
        with self.assertRaises(cabinets.CabinetError):
            cabinets.parse(cabinet([("x", b"a")], name=lambda _: b"n\xffame"))

    def test_directory_rejects_out_of_bounds_records(self):
        data = bytearray(cabinet([("DataFile", b"bytes")]))
        struct.pack_into("<I", data, 8, len(data) + 1)  # cbCabinet
        with self.assertRaises(cabinets.CabinetError):
            cabinets.parse(bytes(data))
        data = bytearray(cabinet([("DataFile", b"bytes")]))
        struct.pack_into("<I", data, 16, len(data) - 1)  # coffFiles
        with self.assertRaises(cabinets.CabinetError):
            cabinets.parse(bytes(data))
        data = bytearray(cabinet([("DataFile", b"bytes")]))
        struct.pack_into("<I", data, 44, 6)  # cbFile beyond the folder payload
        with self.assertRaises(cabinets.CabinetError):
            cabinets.parse(bytes(data))

    def test_directory_rejects_many_folders_over_the_same_range_fast(self):
        folders, count = 4096, 1
        coff_files = 36 + 8 * folders
        directory = struct.pack("<IIHHHH", 0, 0, 0, 0, 0, 0x20) + b"DataFile\0"
        start = coff_files + len(directory)
        header = struct.pack("<4sIIIIIBBHHHHH", b"MSCF", 0, start + 8, 0,
                             coff_files, 0, 3, 1, folders, count, 0, 0, 0)
        data = header + struct.pack("<IHH", start, 0xFFFF, 0) * folders + directory + \
            struct.pack("<IHH", 0, 0, 0)
        began = time.monotonic()
        with self.assertRaises(cabinets.CabinetError):
            cabinets.parse(data)
        self.assertLess(time.monotonic() - began, 0.5)


CONTENTS = "Intcad.app/Contents/"
AGENT_DIR = CONTENTS + "Resources/mastra-agent/"
MACHO = b"\xcf\xfa\xed\xfe"
BUNDLE_FILES = {
    CONTENTS + "MacOS/Intcad": (MACHO + b" intcad", "0755"),
    CONTENTS + "MacOS/intcad-cli": (MACHO + b" cli", "0755"),
    CONTENTS + "Info.plist": (b"<plist/>", "0644"),
    CONTENTS + "PkgInfo": (b"APPL????", "0644"),
    CONTENTS + "Resources/Intcad.icns": (b"icns", "0644"),
    CONTENTS + "Resources/Licenses/NOTICE": (b"notice", "0644"),
    AGENT_DIR + "node": (MACHO + b" node", "0755"),
    AGENT_DIR + "agent.json": (b"{}", "0644"),
    AGENT_DIR + "node_modules/@libsql/darwin-arm64/index.node": (MACHO + b" libsql", "0755"),
    AGENT_DIR + "node_modules/bufferutil/prebuilds/darwin-arm64/bufferutil.node":
        (MACHO + b" bufferutil", "0644"),
    AGENT_DIR + "node_modules/zlib/lib/libz.dylib": (MACHO + b" dylib", "0644"),
    AGENT_DIR + "node_modules/zlib/lib/index.js": (b"module.exports = 1\n", "0644"),
}
# What signing may change: every Mach-O file it signs, the main executable
# with the bundle, and nothing else.
SIGNED = {CONTENTS + "MacOS/Intcad", CONTENTS + "MacOS/intcad-cli", AGENT_DIR + "node",
          AGENT_DIR + "node_modules/@libsql/darwin-arm64/index.node",
          AGENT_DIR + "node_modules/bufferutil/prebuilds/darwin-arm64/bufferutil.node",
          AGENT_DIR + "node_modules/zlib/lib/libz.dylib"}


class CodesignStandIn:
    """Behaves as ad-hoc codesign does to the bytes: signatures go into the files."""

    def __init__(self, extra=None):
        self.calls, self.extra = [], extra

    def __call__(self, argv, *, work):
        argv = [str(part) for part in argv]
        self.calls.append(argv)
        if "--verify" in argv:
            return
        target = Path(argv[-1])
        if target.is_dir():
            with (target / "Contents/MacOS/Intcad").open("ab") as main:
                main.write(b" bundle signature")
            folder = target / "Contents/_CodeSignature"
            folder.mkdir()
            (folder / "CodeResources").write_bytes(b"<plist>resources</plist>")
            (folder / "CodeResources").chmod(0o644)
            if self.extra:
                self.extra(target)
        else:
            with target.open("ab") as signed:
                signed.write(b" ad-hoc signature")


class BundleSealTests(unittest.TestCase):
    """Ad-hoc sealing of the approved bundle in the DMG lane, as v0.1.3 did."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.stage = self.root / "stage"
        self.inventory = {}
        for name, (raw, mode) in BUNDLE_FILES.items():
            path = self.stage / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
            path.chmod(int(mode, 8))
            self.inventory[name] = metadata(raw, mode)
        self.tool = self.root / "codesign"
        self.tool.write_bytes(b"approved codesign")
        self.digest = metadata(b"approved codesign")["sha256"]

    def seal(self, codesign=None):
        codesign = codesign or CodesignStandIn()
        with patch.object(native, "_run_dmg_tool", side_effect=codesign):
            return native.seal_app_bundle(self.stage, self.inventory, self.tool, self.digest)

    def test_plan_signs_nested_code_first_then_the_bundle(self):
        self.assertEqual(native.seal_plan(self.inventory), [
            (CONTENTS + "MacOS/intcad-cli", "ai.intgral.intcad.cli"),
            (AGENT_DIR + "node_modules/@libsql/darwin-arm64/index.node", None),
            (AGENT_DIR + "node_modules/bufferutil/prebuilds/darwin-arm64/bufferutil.node", None),
            (AGENT_DIR + "node_modules/zlib/lib/libz.dylib", None),
            (AGENT_DIR + "node", "ai.intgral.intcad.mastra-agent-node"),
            ("Intcad.app", None),
        ])

    def test_signs_with_fixed_arguments_and_records_the_post_signing_inventory(self):
        codesign = CodesignStandIn()
        sealed, record = self.seal(codesign)
        signing, verify = codesign.calls[:-1], codesign.calls[-1]
        for argv, (name, identifier) in zip(signing, native.seal_plan(self.inventory)):
            self.assertEqual(argv[1:], ["--force", "--sign", "-", "--timestamp=none",
                                        *(["--identifier", identifier] if identifier else []),
                                        str(self.stage / name)])
        self.assertEqual(len(signing), 6)
        self.assertEqual(verify[1:], ["--verify", "--strict", "--deep", "--verbose=2",
                                      str(self.stage / "Intcad.app")])
        # Ad hoc, as v0.1.3 without an identity: no entitlements, no hardened runtime.
        for argv in codesign.calls:
            self.assertFalse({"--entitlements", "--options", "--timestamp"} & set(argv))
        # Every call ran the private copy of the pinned tool, not the kit file.
        self.assertEqual({Path(argv[0]).name for argv in codesign.calls}, {"codesign"})
        self.assertNotIn(str(self.tool), {argv[0] for argv in codesign.calls})
        changed = {name for name, row in sealed.items()
                   if name in self.inventory and row != self.inventory[name]}
        self.assertEqual(changed, SIGNED)
        added = set(sealed) - set(self.inventory)
        self.assertEqual(added, {CONTENTS + "_CodeSignature/CodeResources"})
        self.assertEqual(sealed[CONTENTS + "_CodeSignature/CodeResources"]["mode"], "0644")
        for name in SIGNED:
            self.assertEqual(sealed[name]["mode"], self.inventory[name]["mode"])
        self.assertEqual({row["path"]: (row["before"], row["after"]) for row in record["signed"]},
                         {name: (self.inventory[name]["sha256"], sealed[name]["sha256"])
                          for name in SIGNED})
        self.assertEqual(record["added"], {name: sealed[name] for name in added})
        native.verify_installer_tree(self.stage, sealed)

    def test_refuses_unapproved_bytes_or_tool_before_signing(self):
        (self.stage / CONTENTS / "Info.plist").write_bytes(b"<plist>other</plist>")
        codesign = CodesignStandIn()
        with self.assertRaisesRegex(native.Refused, "size, mode or link mismatch"):
            self.seal(codesign)
        self.assertEqual(codesign.calls, [])
        (self.stage / CONTENTS / "Info.plist").write_bytes(b"<plist/>")
        self.digest = metadata(b"another codesign")["sha256"]
        with self.assertRaisesRegex(native.Refused, "tool digest mismatch"):
            self.seal(codesign)
        self.assertEqual(codesign.calls, [])

    def test_refuses_any_change_signing_may_not_make(self):
        def rewrite_plist(bundle):
            (bundle / "Contents/Info.plist").write_bytes(b"<plist>rewritten</plist>")

        def add_resource(bundle):
            (bundle / "Contents/Resources/extra").write_bytes(b"extra")

        def add_signature_folder_elsewhere(bundle):
            (bundle / "Contents/MacOS/_CodeSignature").mkdir()

        def widen_mode(bundle):
            (bundle / "Contents/Resources/mastra-agent/node").chmod(0o775)

        def no_resources(bundle):
            (bundle / "Contents/_CodeSignature/CodeResources").unlink()

        def remove_file(bundle):
            (bundle / "Contents/PkgInfo").unlink()

        cases = {"rewritten metadata": rewrite_plist, "added resource": add_resource,
                 "stray folder": add_signature_folder_elsewhere, "mode": widen_mode,
                 "no code resources": no_resources, "removed file": remove_file}
        for label, extra in cases.items():
            with self.subTest(label):
                self.setUp()
                with self.assertRaisesRegex(native.Refused, "sealing"):
                    self.seal(CodesignStandIn(extra))

    def test_a_failed_signature_check_is_refused(self):
        def fail(argv, *, work):
            if "--verify" in [str(part) for part in argv]:
                raise subprocess.CalledProcessError(1, argv)
            CodesignStandIn()(argv, work=work)

        with self.assertRaisesRegex(native.Refused, "sealing"):
            self.seal(fail)

    def test_only_mach_o_files_are_signed(self):
        for name in (AGENT_DIR + "node_modules/bufferutil/prebuilds/darwin-arm64/bufferutil.node",
                     CONTENTS + "MacOS/Intcad", AGENT_DIR + "node"):
            with self.subTest(name):
                self.setUp()
                raw = b"// not machine code\n"
                (self.stage / name).write_bytes(raw)
                self.inventory[name] = metadata(raw, self.inventory[name]["mode"])
                codesign = CodesignStandIn()
                with self.assertRaisesRegex(native.Refused, "not a Mach-O file"):
                    self.seal(codesign)
                self.assertEqual(codesign.calls, [])
        for magic in ("feedface", "feedfacf", "cefaedfe", "cffaedfe", "cafebabe", "bebafeca"):
            with self.subTest(magic=magic):
                self.setUp()
                name = AGENT_DIR + "node_modules/zlib/lib/libz.dylib"
                raw = bytes.fromhex(magic) + b" library"
                (self.stage / name).write_bytes(raw)
                self.inventory[name] = metadata(raw, "0644")
                self.seal()

    def set_attribute(self, path):
        try:
            os.setxattr(path, "user.intcad-test", b"x", follow_symlinks=False)
        except (AttributeError, OSError):
            self.skipTest("this file system takes no user extended attributes")

    def test_an_attribute_present_before_sealing_is_refused_before_any_tool_runs(self):
        for target in ("Intcad.app/Contents/Info.plist", "Intcad.app/Contents/MacOS",
                       "Intcad.app", ""):
            with self.subTest(target or "stage"):
                self.setUp()
                self.set_attribute(self.stage / target)
                codesign = CodesignStandIn()
                shown = "stage/" + target if target else "stage"
                with self.assertRaisesRegex(
                        native.Refused, re.escape(f"extended attributes before sealing: "
                                                  f"{shown}: user.intcad-test")):
                    self.seal(codesign)
                self.assertEqual(codesign.calls, [])

    def test_no_extended_attribute_may_remain_after_sealing(self):
        for target in ("Contents/Info.plist", "Contents/_CodeSignature",
                       "Contents/Resources/mastra-agent/node", ""):
            with self.subTest(target or "bundle"):
                self.setUp()
                shown = "stage/Intcad.app" + ("/" + target if target else "")
                with self.assertRaisesRegex(
                        native.Refused, re.escape(f"extended attributes after sealing: "
                                                  f"{shown}: user.intcad-test")):
                    self.seal(CodesignStandIn(lambda bundle, target=target:
                                              self.set_attribute(bundle / target)))

    def test_a_refusal_names_a_bounded_list_of_paths_and_attributes(self):
        names = sorted(name for name in self.inventory if name.startswith(CONTENTS))
        for name in names:
            self.set_attribute(self.stage / name)
        os.setxattr(self.stage / names[0], "user.second", b"y")
        with self.assertRaises(native.Refused) as caught:
            self.seal()
        message = str(caught.exception)
        self.assertIn(f"stage/{names[0]}: user.intcad-test, user.second", message)
        self.assertEqual(message.count("user.intcad-test"), native.ATTRIBUTE_REPORT_LIMIT)
        self.assertIn(f"and {len(names) - native.ATTRIBUTE_REPORT_LIMIT} more", message)

    def test_macos_attribute_listing_asks_about_the_path_itself(self):
        calls = []

        def listing(names):
            def listxattr(path, buffer, length, options):
                calls.append((path, buffer, length, options))
                if buffer is not None:
                    ctypes.memmove(buffer, names, len(names))
                return len(names) if names is not None else -1
            return listxattr

        path = self.stage / CONTENTS / "PkgInfo"
        cases = ((b"", None), (b"com.apple.provenance\0com.apple.quarantine\0",
                               "PkgInfo: com.apple.provenance, com.apple.quarantine"),
                 (None, "cannot list"))
        with patch.object(native.sys, "platform", "darwin"):
            for names, message in cases:
                with self.subTest(names=names), \
                        patch.object(native, "_darwin_listxattr", return_value=listing(names)):
                    if message is None:
                        native.require_no_extended_attributes(path, "fixture")
                    else:
                        with self.assertRaisesRegex(native.Refused, re.escape(message)):
                            native.require_no_extended_attributes(path, "fixture")
        self.assertEqual(calls[0], (os.fsencode(path), None, 0, native.XATTR_NOFOLLOW))
        self.assertEqual((calls[2][0], calls[2][2], calls[2][3]),
                         (os.fsencode(path), 42, native.XATTR_NOFOLLOW))
        self.assertEqual(native.XATTR_NOFOLLOW, 0x0001)

    def test_a_mounted_image_with_extended_attributes_is_refused(self):
        tool = self.root / "hdiutil"
        tool.write_bytes(b"approved tool")
        output = self.root / "intcad-0.1.4-macos-aarch64.dmg"
        commands = []

        def command(argv, **kwargs):
            argv = [str(part) for part in argv]
            commands.append(argv[1])
            if argv[1] == "create":
                Path(argv[-1]).write_bytes(b"image")
            elif argv[1] == "attach":
                mounted = Path(argv[argv.index("-mountpoint") + 1])
                shutil.copytree(self.stage, mounted, dirs_exist_ok=True)
                self.set_attribute(mounted / CONTENTS / "Resources/Intcad.icns")

        with patch.object(native, "_run_dmg_tool", side_effect=command):
            with self.assertRaisesRegex(native.Refused, re.escape(
                    "extended attributes on the image: "
                    "Intcad.app/Contents/Resources/Intcad.icns: user.intcad-test")):
                native.produce_dmg(self.stage, self.inventory, tool,
                                   metadata(b"approved tool")["sha256"], output)
        self.assertEqual(commands, ["create", "attach", "detach"])
        self.assertFalse(output.exists())

    def test_tool_errors_are_kept_in_a_bounded_log(self):
        work = self.root / "tool-work"
        work.mkdir()
        log = self.root / native.TOOL_LOG
        with self.assertRaises(subprocess.CalledProcessError):
            native._run_dmg_tool([sys.executable, "-c",
                                  "import sys; sys.stderr.write('codesign: no such file'); "
                                  "sys.exit(3)"], work=work)
        text = log.read_text()
        self.assertIn("codesign: no such file", text)
        self.assertIn("exit 3", text)
        for _ in range(40):
            with self.assertRaises(subprocess.CalledProcessError):
                native._run_dmg_tool([sys.executable, "-c",
                                      "import sys; sys.stderr.write('x' * 200000); sys.exit(1)"],
                                     work=work)
        self.assertLessEqual(log.stat().st_size,
                             native.TOOL_LOG_LIMIT + native.TOOL_STDERR_LIMIT + 4096)
        native._run_dmg_tool([sys.executable, "-c", "pass"], work=work)


def _macho_raw(segments, entryoff, *, extra_commands=(), file_size=None):
    """Build a thin ARM64 Mach-O with explicit LC_SEGMENT_64 mappings."""
    commands = [
        struct.pack("<II16sQQQQiiII", 0x19, 72,
                    name.encode("ascii").ljust(16, b"\0"),
                    vmaddr, vmsize, fileoff, filesize, maxprot, initprot, 0, 0)
        for name, vmaddr, vmsize, fileoff, filesize, maxprot, initprot in segments
    ]
    commands.extend(extra_commands)
    commands.append(struct.pack("<IIQQ", 0x80000028, 24, entryoff, 0))
    command_bytes = b"".join(commands)
    sizeofcmds = len(command_bytes)
    total = max([file_size or 0, 32 + sizeofcmds + 16] + [
        fileoff + filesize for _, _, _, fileoff, filesize, _, _ in segments
    ])
    data = bytearray(total)
    data[:4] = info.MH_MAGIC_64
    struct.pack_into("<iiIIIII", data, 4, info.CPU_ARM64, 0, 2,
                     len(commands), sizeofcmds, 0, 0)
    data[32:32 + sizeofcmds] = command_bytes
    return bytes(data)


class NativeMachOFormatTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.path = Path(temporary.name) / "node"

    def accept(self, raw):
        self.path.write_bytes(raw)
        native._require_macho_arm64_executable(self.path, "node")

    def refuse(self, raw, reason):
        self.path.write_bytes(raw)
        with self.assertRaisesRegex(native.Refused, reason):
            native._require_macho_arm64_executable(self.path, "node")

    def test_valid_arm64_loadable_fixture_is_accepted(self):
        self.accept(info.macho())

    def test_64bit_load_command_size_must_be_8_byte_aligned(self):
        raw = _macho_raw(
            [("__TEXT", 0x100000000, 0x1000, 0, 0x1000, 5, 5)],
            0xD0, file_size=0x1000,
            extra_commands=(struct.pack("<II", 0x1B, 12) + bytes(4),),
        )
        self.refuse(raw, "load command")

    def test_entry_uses_header_text_vmaddr_not_segment_file_offset(self):
        raw = _macho_raw(
            [("__TEXT", 0x100000000, 0x1000, 0, 0x1000, 1, 1),
             ("__EXEC", 0x200000000, 0x1000, 0x100, 0x1000, 5, 5)],
            0x180,
        )
        self.refuse(raw, "entry|executable")

    def test_header_mapping_must_be_unique_text_segment(self):
        duplicate = _macho_raw(
            [("__TEXT", 0x100000000, 0x1000, 0, 0x1000, 5, 5),
             ("__TEXT", 0x200000000, 0x1000, 0, 0x1000, 5, 5)],
            0xD0, file_size=0x1000,
        )
        self.refuse(duplicate, "unique|header")
        not_text = _macho_raw(
            [("__CODE", 0x100000000, 0x1000, 0, 0x1000, 5, 5)],
            0xD0, file_size=0x1000,
        )
        self.refuse(not_text, "__TEXT|header")

    def test_entry_cannot_enter_zero_fill(self):
        raw = _macho_raw(
            [("__TEXT", 0x100000000, 0x2000, 0, 0x1000, 5, 5)],
            0x1200, file_size=0x1000,
        )
        self.refuse(raw, "entry|executable")

    def test_entry_address_addition_cannot_overflow(self):
        raw = _macho_raw(
            [("__TEXT", 0xFFFFFFFFFFFFFE00, 0x100, 0, 0x100, 5, 5)],
            0x200, file_size=0x100,
        )
        self.refuse(raw, "overflow|entry")
