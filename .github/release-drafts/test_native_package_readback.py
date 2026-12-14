import hashlib
import json
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch
from urllib.request import Request
from zipfile import ZipFile

import native_package_readback as native
import native_package_workflow as workflow


EMPTY = {"sha256": "sha256:" + hashlib.sha256(b"").hexdigest(), "size": 0, "mode": "0644"}
AGENT = {"msi": "mastra-agent/",
         "dmg": "Intcad.app/Contents/Resources/mastra-agent/"}


def metadata(raw, mode="0755"):
    return {"sha256": "sha256:" + hashlib.sha256(raw).hexdigest(),
            "size": len(raw), "mode": mode}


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
            "File": [("SolidcraftExe", "SolidcraftApp", "1024"),
                     ("SolidcraftCliExe", "SolidcraftCli", "512")],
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

    def test_owner_pin_requires_same_format_and_same_attempt(self):
        context = {"run_id": 21, "attempt": 1, "workflow_sha": "a" * 40}
        digest = metadata(b"binding")["sha256"]
        pin = {"format": "msi", "runId": 21, "runAttempt": 1, "workflowSha": "a" * 40,
               "bindingSha256": digest, "artifactId": 71,
               "archiveSha256": digest, "approvalSha256": digest}
        self.assertEqual(workflow.select_approval(json.dumps(pin).encode(), "msi", context, digest), pin)
        for format_name, attempt in (("dmg", 1), ("msi", 2)):
            with self.assertRaisesRegex(workflow.intake.Refused, "protected attempt"):
                workflow.select_approval(json.dumps(pin).encode(), format_name,
                                         context | {"attempt": attempt}, digest)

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
            sizes = {"WixDesktopFile": "7", "WixCliFile": "3"}
            native.verify_msi_cabinet(root, inventory, mapping, sizes)
            (root / "WixCliFile").write_bytes(b"bad")
            with self.assertRaisesRegex(native.Refused, "digest mismatch"):
                native.verify_msi_cabinet(root, inventory, mapping, sizes)
            with self.assertRaisesRegex(native.Refused, "member mapping"):
                native.verify_msi_cabinet(root, inventory, {"WixDesktopFile": "intcad.exe"}, sizes)

    def test_msi_cabinet_readback_compares_empty_agent_members_with_the_file_table(self):
        agent = AGENT["msi"]
        dollar = f"{agent}node_modules/vscode-languageserver-protocol/lib/common/protocol.$.js"
        empty = f"{agent}node_modules/hono/dist/cjs/utils/headers.js"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "WixDesktopFile").write_bytes(b"desktop")
            (root / "WixDesktopFile").chmod(0o755)
            (root / "WixDollarFile").write_bytes(b"binding")
            (root / "WixDollarFile").chmod(0o644)
            inventory = {"intcad.exe": metadata(b"desktop"), empty: EMPTY,
                         dollar: metadata(b"binding", "0644")}
            mapping = {"WixDesktopFile": "intcad.exe", "WixEmptyFile": empty,
                       "WixDollarFile": dollar}
            sizes = {"WixDesktopFile": "7", "WixEmptyFile": "0", "WixDollarFile": "7"}
            # WiX may leave a zero-byte member out of the extracted cabinet tree;
            # the File table still proves the approved zero bytes.
            native.verify_msi_cabinet(root, inventory, mapping, sizes)
            (root / "WixEmptyFile").write_bytes(b"")
            (root / "WixEmptyFile").chmod(0o644)
            native.verify_msi_cabinet(root, inventory, mapping, sizes)
            (root / "WixEmptyFile").write_bytes(b"x")
            with self.assertRaisesRegex(native.Refused, "size, mode or link"):
                native.verify_msi_cabinet(root, inventory, mapping, sizes)
            (root / "WixEmptyFile").unlink()
            with self.assertRaisesRegex(native.Refused, "file size mismatch"):
                native.verify_msi_cabinet(root, inventory, mapping, sizes | {"WixEmptyFile": "1"})
            with self.assertRaisesRegex(native.Refused, "file size mismatch"):
                native.verify_msi_cabinet(root, inventory, mapping,
                                          {key: size for key, size in sizes.items()
                                           if key != "WixEmptyFile"})
            (root / "WixDesktopFile").unlink()
            with self.assertRaisesRegex(native.Refused, "missing installer members"):
                native.verify_msi_cabinet(root, inventory, mapping, sizes)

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
                members = {name: f"staged {name}".encode() for name in names}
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


class NativeApprovalInventoryTests(unittest.TestCase):
    """The built-in agent folder is the only place empty and '$' names may exist."""

    def extract(self, kind, files, kit=None, content=None):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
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
