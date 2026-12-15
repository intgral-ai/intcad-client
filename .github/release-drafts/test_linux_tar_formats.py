import hashlib
import io
from pathlib import Path
import shutil
import tarfile
import tempfile
import time
import unittest
from unittest.mock import patch

import linux_tar_formats as formats


def pin(raw, mode="0755"):
    return {"size": len(raw), "sha256": "sha256:" + hashlib.sha256(raw).hexdigest(), "mode": mode}


class ArchPackageReadbackTests(unittest.TestCase):
    def test_arch_tar_requires_exact_package_metadata_and_binary_bytes(self):
        expected = {".PKGINFO": pin(b"pkgname = intcad\n", "0644"),
                    "usr/bin/intcad": pin(b"release binary")}
        for content, success in ((b"release binary", True), (b"changed binary", False)):
            with self.subTest(success=success):
                archive = io.BytesIO()
                with tarfile.open(fileobj=archive, mode="w") as output:
                    for name, raw in ((".PKGINFO", b"pkgname = intcad\n"),
                                      ("usr/bin/intcad", content)):
                        entry = tarfile.TarInfo(name)
                        entry.size = len(raw)
                        entry.mode = int(expected[name]["mode"], 8)
                        output.addfile(entry, io.BytesIO(raw))
                archive.seek(0)
                if success:
                    formats.verify_arch_payload(archive, expected)
                else:
                    with self.assertRaisesRegex(formats.Refused, "digest mismatch"):
                        formats.verify_arch_payload(archive, expected)


APPROVED_METADATA = (
    "[Application]\nname=ai.intgral.intcad\nruntime=org.gnome.Platform/x86_64/51\n"
    "sdk=org.gnome.Sdk/x86_64/51\ncommand=intcad\n\n[Context]\nshared=network;ipc;\n"
    "sockets=x11;wayland;\ndevices=dri;\nfilesystems=xdg-documents;~/old-one:ro;~/old-two:ro;\n")
EPOCH = 1797206400  # 2026-12-14T00:00:00Z
METAINFO = b'<component><releases><release version="0.1.4" date="2026-12-14"/></releases></component>\n'
COMMIT = hashlib.sha256(b"fixture commit").hexdigest()


def bundle(*stamps, commit=COMMIT):
    """Bytes shaped like a bundle: each delta time directly before the commit id."""
    return b"head" + b"".join(
        stamp.to_bytes(8, "big") + bytes.fromhex(commit) + b"parts" for stamp in stamps)


class FlatpakProducerTests(unittest.TestCase):
    def produce(self, root, written, *, metainfo=METAINFO, commit=COMMIT + "\n",
                finish=None):
        stage = root / "stage"
        files = {"bin/intcad": (b"same tar bytes", "0755"),
                 formats.APP_METAINFO: (metainfo, "0644")}
        inventory = {}
        for name, (raw, mode) in files.items():
            path = stage / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
            path.chmod(int(mode, 8))
            inventory[name] = pin(raw, mode)
        assets = {name: root / name for name in ("flatpak", "ostree", "metadata")}
        assets["flatpak"].write_bytes(b"tool fixture")
        assets["ostree"].write_bytes(b"tool fixture")
        assets["metadata"].write_text(APPROVED_METADATA)
        pins = {name: pin(path.read_bytes())["sha256"] for name, path in assets.items()}
        calls = []

        def runner(argv, *, cwd, stdout, **_kwargs):
            calls.append([str(part) for part in argv])
            if argv[1] == "build-finish" and finish is not None:
                # build-finish replaces the metadata it is given.
                (cwd / "build/metadata").unlink()
                (cwd / "build/metadata").write_text(finish)
            if argv[1] == "build-bundle":
                Path(argv[-3]).write_bytes(written(int(time.time())))
            if "rev-parse" in argv:
                stdout.write(commit.encode())
                stdout.flush()
            if "checkout" in argv:
                shutil.copytree(cwd / "build", argv[-1])

        output = root / "intcad-0.1.4-linux-x86_64.flatpak"
        with patch.object(formats.subprocess, "run", side_effect=runner):
            result = formats.produce_flatpak(stage, inventory, assets=assets, pins=pins,
                                             output=output, version="0.1.4")
        return result, calls

    def test_export_import_and_exact_metadata_readback_return_a_bundle(self):
        with tempfile.TemporaryDirectory() as directory:
            result, calls = self.produce(Path(directory), bundle)
            # The delta's creation time, the one clock reading ostree leaves in
            # a bundle, is replaced by the release time.
            self.assertEqual(result.read_bytes(), bundle(EPOCH))
            self.assertEqual([argv[1] for argv in calls if Path(argv[0]).name == "flatpak"],
                             ["build-finish", "build-export", "build-bundle", "build-import-bundle"])
            self.assertTrue(any("checkout" in argv for argv in calls))
            export = next(argv for argv in calls if argv[1] == "build-export")
            self.assertIn("--timestamp=2026-12-14T00:00:00Z", export)
            # The rewritten bundle, not the first one, is what is read back.
            self.assertLess(
                next(index for index, argv in enumerate(calls) if "rev-parse" in argv),
                next(index for index, argv in enumerate(calls)
                     if argv[1] == "build-import-bundle"))

    def test_final_permissions_are_the_approved_permissions(self):
        # The pinned flatpak rewrites the metadata and reorders its lists.
        reordered = APPROVED_METADATA.replace(
            "xdg-documents;~/old-one:ro;~/old-two:ro;", "~/old-two:ro;xdg-documents;~/old-one:ro;")
        with tempfile.TemporaryDirectory() as directory:
            self.produce(Path(directory), bundle, finish=reordered)
        cases = {
            "added filesystem": APPROVED_METADATA.replace("~/old-two:ro;", "~/old-two:ro;home;"),
            "removed permission": APPROVED_METADATA.replace("network;ipc;", "ipc;"),
            "widened filesystem": APPROVED_METADATA.replace("~/old-one:ro;", "~/old-one;"),
            "repeated entry": APPROVED_METADATA.replace("devices=dri;", "devices=dri;dri;"),
            "added context key": APPROVED_METADATA + "persistent=.config;\n",
            "session bus": APPROVED_METADATA + "\n[Session Bus Policy]\norg.freedesktop.Flatpak=talk\n",
            "environment": APPROVED_METADATA + "\n[Environment]\nLD_PRELOAD=/app/lib/x.so\n",
            "another command": APPROVED_METADATA.replace("command=intcad", "command=sh"),
            "extension point": APPROVED_METADATA.replace(
                "command=intcad\n", "command=intcad\ntags=devel;\n"),
            "no context": APPROVED_METADATA[:APPROVED_METADATA.index("[Context]")],
            "not a keyfile": "permissions\n",
        }
        for label, final in cases.items():
            with self.subTest(label), tempfile.TemporaryDirectory() as directory:
                with self.assertRaisesRegex(formats.Refused, "Flatpak"):
                    self.produce(Path(directory), bundle, finish=final)
                self.assertFalse(
                    (Path(directory) / "intcad-0.1.4-linux-x86_64.flatpak").exists())
        formats.verify_flatpak_metadata(APPROVED_METADATA.encode(), reordered.encode())
        with self.assertRaisesRegex(formats.Refused, "approved metadata"):
            formats.verify_flatpak_metadata(APPROVED_METADATA.encode(),
                                            cases["added filesystem"].encode())

    def test_bundle_without_exactly_one_delta_time_is_refused(self):
        cases = {
            "no delta time": lambda now: b"head" + bytes.fromhex(COMMIT),
            "two delta times": lambda now: bundle(now, now),
            "an old time": lambda now: bundle(now - 3600),
            "another commit": lambda now: bundle(now, commit="0" * 64),
        }
        for label, written in cases.items():
            with self.subTest(label), tempfile.TemporaryDirectory() as directory:
                with self.assertRaisesRegex(formats.Refused, "Flatpak"):
                    self.produce(Path(directory), written)
                self.assertFalse(
                    (Path(directory) / "intcad-0.1.4-linux-x86_64.flatpak").exists())
        for label, options in {
            "commit id": {"commit": "not a commit\n"},
            "release date": {"metainfo": METAINFO.replace(b"0.1.4", b"0.1.5")},
        }.items():
            with self.subTest(label), tempfile.TemporaryDirectory() as directory:
                with self.assertRaises(formats.Refused):
                    self.produce(Path(directory), bundle, **options)

    def test_delta_time_is_found_only_directly_before_the_commit(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "bundle"
            now = 1_800_000_000
            # The same eight bytes elsewhere, and the commit id elsewhere, stay.
            raw = now.to_bytes(8, "big") + b"x" + bytes.fromhex(COMMIT) + bundle(now)
            path.write_bytes(raw)
            formats.fix_delta_time(path, COMMIT, EPOCH, now - 2, now + 2)
            self.assertEqual(path.read_bytes(),
                             now.to_bytes(8, "big") + b"x" + bytes.fromhex(COMMIT) + bundle(EPOCH))
