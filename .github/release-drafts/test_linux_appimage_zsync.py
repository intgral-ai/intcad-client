"""Synthetic and real-read tests for the AppImage .upd_info and .zsync path.

No AppImage is executed. The R1-era AppImage test reads the local rehearsal
file only when it is present and never copies or commits it.
"""

import datetime
from email.utils import format_datetime
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch

import linux_appimage_producer as appimage
import linux_appimage_zsync as zsync
import package_tools
from test_linux_appimage_producer import synthetic_appimage

HERE = Path(__file__).resolve().parent
LOCK = package_tools.load_tool_lock(HERE / "package_tools.lock.json")
EPOCH = 1700000000
EPOCH_RFC = "Tue, 14 Nov 2023 22:13:20 +0000"
NAME = "intcad-0.1.4-linux-x86_64.AppImage"
DATA = bytes(range(256)) * 20
SHA1 = hashlib.sha1(DATA).hexdigest()
MAX_HEADER = 4096


def rfc2822(epoch):
    stamp = datetime.datetime(1970, 1, 1, tzinfo=datetime.timezone.utc) + datetime.timedelta(
        seconds=epoch)
    return format_datetime(stamp, usegmt=False)


def zsync_bytes(*, name=NAME, length=len(DATA), sha1=SHA1, epoch=EPOCH,
                blocksize=2048, hash_lengths="2,2,4", url=None, mtime=None,
                version="0.6.2", extra=(), omit=(), body=None):
    if url is None:
        url = name
    lines = [
        f"zsync: {version}",
        f"Filename: {name}",
        f"MTime: {rfc2822(epoch) if mtime is None else mtime}",
        f"Blocksize: {blocksize}",
        f"Length: {length}",
        f"Hash-Lengths: {hash_lengths}",
        f"URL: {url}",
        f"SHA-1: {sha1}",
    ]
    fields = {line.split(": ", 1)[0]: line for line in lines}
    chosen = [line for key, line in fields.items() if key not in omit]
    chosen.extend(extra)
    header = ("\n".join(chosen) + "\n\n").encode("ascii")
    if body is None:
        _, weak, strong = (int(part) for part in hash_lengths.split(",")) if (
            hash_lengths.count(",") == 2 and all(part.isdigit() for part in hash_lengths.split(","))
        ) else (1, 2, 4)
        try:
            blocks = (int(length) + int(blocksize) - 1) // int(blocksize) \
                if int(blocksize) > 0 and int(length) >= 0 else 0
        except ValueError:
            blocks = 0
        body = bytes(blocks * (weak + strong))
    return header + body


def write_fake_zsyncmake(path, marker, *, exit_code=0):
    """A deterministic stand-in executable used only in synthetic unit tests."""
    script = f"""#!{sys.executable}
import datetime, hashlib, json, os, sys
from email.utils import format_datetime
argv = sys.argv[1:]
out = argv[argv.index("-o") + 1]
url = argv[argv.index("-u") + 1]
source = argv[-1]
with open(source, "rb") as stream:
    raw = stream.read()
blocksize = 2048
blocks = (len(raw) + blocksize - 1) // blocksize
weak, strong = 2, 3
stamp = datetime.datetime(1970, 1, 1, tzinfo=datetime.timezone.utc) + datetime.timedelta(
    seconds=int(os.stat(source).st_mtime))
mtime = format_datetime(stamp, usegmt=False)
header = (
    "zsync: 0.6.2\\n"
    "Filename: %s\\n"
    "MTime: %s\\n"
    "Blocksize: %d\\n"
    "Length: %d\\n"
    "Hash-Lengths: 1,%d,%d\\n"
    "URL: %s\\n"
    "SHA-1: %s\\n\\n"
) % (os.path.basename(source), mtime, blocksize, len(raw), weak, strong, url,
     hashlib.sha1(raw).hexdigest())
body = bytes(blocks * (weak + strong))
with open(out, "wb") as sink:
    sink.write(header.encode("ascii") + body)
with open({str(marker)!r}, "w", encoding="utf-8") as sink:
    json.dump({{
        "env": dict(os.environ),
        "argv": argv,
        "cwd": os.getcwd(),
        "mtime": int(os.stat(source).st_mtime),
        "url": url,
    }}, sink, sort_keys=True)
sys.exit({exit_code})
"""
    path.write_text(script, encoding="utf-8")
    path.chmod(0o755)
    return path


class ZsyncParserTests(unittest.TestCase):
    def test_accepts_well_formed_zsync_and_returns_facts(self):
        raw = zsync_bytes(length=5000, hash_lengths="1,2,3")
        facts = zsync.verify_zsync(raw, name=NAME, length=5000, sha1=SHA1, epoch=EPOCH)
        self.assertEqual(facts["name"], NAME)
        self.assertEqual(facts["length"], 5000)
        self.assertEqual(facts["sha1"], SHA1)
        self.assertEqual(facts["epoch"], EPOCH)
        self.assertEqual(facts["blocksize"], 2048)
        self.assertEqual(facts["hash_lengths"], (1, 2, 3))
        self.assertEqual(facts["blocks"], 3)
        self.assertEqual(facts["payload_bytes"], 15)
        for blocksize in (1024, 2048, 4096, 1048576):
            with self.subTest(blocksize=blocksize):
                raw = zsync_bytes(length=5000, blocksize=blocksize,
                                  hash_lengths="1,2,3")
                facts = zsync.verify_zsync(raw, name=NAME, length=5000,
                                           sha1=SHA1, epoch=EPOCH)
                self.assertEqual(facts["blocksize"], blocksize)

    def test_accepts_non_default_release_file_name_with_matching_url(self):
        other = "intcad-0.4.2-linux-x86_64.AppImage"
        raw = zsync_bytes(name=other, length=len(DATA), sha1=SHA1, epoch=EPOCH)
        facts = zsync.verify_zsync(raw, name=other, length=len(DATA),
                                   sha1=SHA1, epoch=EPOCH)
        self.assertEqual(facts["name"], other)
        self.assertIn(f"Filename: {other}\n".encode("ascii"), raw)
        self.assertIn(f"URL: {other}\n".encode("ascii"), raw)

    def test_refuses_wrong_expected_facts_and_malformed_header_values(self):
        cases = {
            "wrong expected length": (dict(), dict(length=len(DATA) + 1), r"Length"),
            "wrong expected sha1": (dict(), dict(sha1="0" * 40), r"SHA-1"),
            "wrong filename": (dict(name="intcad-0.1.4-linux-x86_64-other.AppImage"), dict(), r"Filename"),
            "wrong url": (dict(url="https://example.invalid/other"), dict(), r"URL"),
            "wrong mtime epoch": (dict(epoch=EPOCH + 1), dict(), r"MTime"),
            "mtime non UTC": (dict(mtime="Tue, 14 Nov 2023 22:13:20 +0100"), dict(), r"MTime"),
            "mtime GMT spelling": (dict(mtime="Tue, 14 Nov 2023 22:13:20 GMT"), dict(), r"MTime"),
            "wrong version": (dict(version="0.6.1"), dict(), r"zsync"),
            "wrong header length": (dict(), dict(length=len(DATA) + 1), r"Length"),
            "uppercase sha1": (dict(sha1=SHA1.upper()), dict(), r"SHA-1"),
            "short sha1": (dict(sha1=SHA1[:-1]), dict(), r"SHA-1"),
            "blocksize zero": (dict(blocksize=0), dict(), r"Blocksize"),
            "blocksize non numeric": (dict(blocksize="2k"), dict(), r"Blocksize"),
            "hash lengths missing part": (dict(hash_lengths="2,2"), dict(), r"Hash-Lengths"),
            "hash lengths extra part": (dict(hash_lengths="2,2,4,4"), dict(), r"Hash-Lengths"),
            "hash lengths zero weak": (dict(hash_lengths="2,0,4"), dict(), r"Hash-Lengths"),
            "hash lengths oversized strong": (dict(hash_lengths="2,2,17"), dict(), r"Hash-Lengths"),
            "hash lengths zero seq": (dict(hash_lengths="0,2,4"), dict(), r"Hash-Lengths"),
            "hash lengths non numeric": (dict(hash_lengths="a,b,c"), dict(), r"Hash-Lengths"),
            "blocksize not power of two": (dict(blocksize=3), dict(), r"Blocksize"),
            "blocksize below range": (dict(blocksize=512), dict(), r"Blocksize"),
            "blocksize above range": (dict(blocksize=2097152), dict(), r"Blocksize"),
            "hash lengths seq 16 weak 1 checksum 1": (dict(hash_lengths="16,1,1"), dict(), r"Hash-Lengths"),
            "hash lengths seq 3": (dict(hash_lengths="3,2,4"), dict(), r"Hash-Lengths"),
            "hash lengths rsum 5": (dict(hash_lengths="2,5,4"), dict(), r"Hash-Lengths"),
            "hash lengths checksum 2": (dict(hash_lengths="2,2,2"), dict(), r"Hash-Lengths"),
        }
        for label, (header, expected, pattern) in cases.items():
            with self.subTest(label=label), self.assertRaisesRegex(zsync.Refused, pattern):
                zsync.verify_zsync(zsync_bytes(**header), name=expected.get("name", NAME),
                                   length=expected.get("length", len(DATA)),
                                   sha1=expected.get("sha1", SHA1),
                                   epoch=expected.get("epoch", EPOCH))

    def test_refuses_extra_missing_and_duplicate_header_keys(self):
        good = zsync_bytes()
        extra = zsync_bytes(extra=["X-Extra: value"])
        missing = zsync_bytes(omit=("URL",))
        duplicate = zsync_bytes(extra=[f"SHA-1: {SHA1}"])
        unknown = zsync_bytes(extra=["Hash-SHA1: " + SHA1])
        for label, raw, pattern in (
            ("extra", extra, r"header keys"),
            ("missing", missing, r"header keys"),
            ("duplicate", duplicate, r"duplicate"),
            ("unknown", unknown, r"header keys"),
        ):
            with self.subTest(label=label), self.assertRaisesRegex(zsync.Refused, pattern):
                zsync.verify_zsync(raw, name=NAME, length=len(DATA), sha1=SHA1, epoch=EPOCH)

    def test_refuses_reordered_header_keys(self):
        raw = zsync_bytes()
        header, body = raw.split(b"\n\n", 1)
        lines = header.split(b"\n")
        reordered = b"\n".join([lines[1], lines[0], *lines[2:]]) + b"\n\n" + body
        with self.assertRaisesRegex(zsync.Refused, r"order|keys"):
            zsync.verify_zsync(reordered, name=NAME, length=len(DATA),
                               sha1=SHA1, epoch=EPOCH)
        # Displacing only the last two keys is also refused.
        swapped = b"\n".join([*lines[:-2], lines[-1], lines[-2]]) + b"\n\n" + body
        with self.assertRaisesRegex(zsync.Refused, r"order|keys"):
            zsync.verify_zsync(swapped, name=NAME, length=len(DATA),
                               sha1=SHA1, epoch=EPOCH)

    def test_refuses_truncated_or_extended_checksum_payload(self):
        raw = zsync_bytes()
        with self.assertRaisesRegex(zsync.Refused, r"truncated"):
            zsync.verify_zsync(raw[:-1], name=NAME, length=len(DATA), sha1=SHA1, epoch=EPOCH)
        with self.assertRaisesRegex(zsync.Refused, r"payload"):
            zsync.verify_zsync(raw + b"\0", name=NAME, length=len(DATA), sha1=SHA1, epoch=EPOCH)
        # The block count is ceil(Length / Blocksize), not floor.
        blocks = (5000 + 2047) // 2048
        good = zsync_bytes(length=5000, hash_lengths="1,2,3",
                           body=bytes(blocks * 5))
        zsync.verify_zsync(good, name=NAME, length=5000, sha1=SHA1, epoch=EPOCH)
        short = zsync_bytes(length=5000, hash_lengths="1,2,3",
                            body=bytes((blocks - 1) * 5))
        with self.assertRaisesRegex(zsync.Refused, r"truncated"):
            zsync.verify_zsync(short, name=NAME, length=5000, sha1=SHA1, epoch=EPOCH)

    def test_refuses_header_bounds_and_line_syntax(self):
        raw = zsync_bytes()
        no_terminator = raw.split(b"\n\n", 1)[0]
        with self.assertRaisesRegex(zsync.Refused, r"header"):
            zsync.verify_zsync(no_terminator, name=NAME, length=len(DATA), sha1=SHA1, epoch=EPOCH)
        too_long = zsync_bytes(extra=["X-Extra: " + "a" * (MAX_HEADER + 10)])
        with self.assertRaisesRegex(zsync.Refused, r"header exceeds"):
            zsync.verify_zsync(too_long, name=NAME, length=len(DATA), sha1=SHA1, epoch=EPOCH)
        crlf = raw.replace(b"\n", b"\r\n")
        with self.assertRaisesRegex(zsync.Refused, r"header"):
            zsync.verify_zsync(crlf, name=NAME, length=len(DATA), sha1=SHA1, epoch=EPOCH)
        malformed = zsync_bytes().replace(b"SHA-1: ", b"SHA-1:", 1)
        with self.assertRaisesRegex(zsync.Refused, r"header"):
            zsync.verify_zsync(malformed, name=NAME, length=len(DATA), sha1=SHA1, epoch=EPOCH)
        # Type strictness for Python callers as well as header fields.
        with self.assertRaisesRegex(zsync.Refused, r"expected"):
            zsync.verify_zsync(raw, name=NAME, length=True, sha1=SHA1, epoch=EPOCH)
        with self.assertRaisesRegex(zsync.Refused, r"expected"):
            zsync.verify_zsync(raw, name=NAME, length=len(DATA), sha1=SHA1, epoch="1700000000")


class ZsyncProduceTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.source = self.root / NAME
        self.source.write_bytes(synthetic_appimage())

    def test_produce_uses_private_minimal_env_and_publishes_verified_member(self):
        marker = self.root / "marker.json"
        program = write_fake_zsyncmake(self.root / "fake-zsyncmake", marker)
        output = self.root / "published"
        with patch.object(zsync, "_prepare_tool", return_value=program) as prepare:
            package = zsync.produce(
                source=self.source, output=output, version="0.1.4", epoch=EPOCH,
                lock=LOCK, opener=object())
        self.assertEqual(package, output / (NAME + ".zsync"))
        self.assertEqual(package.parent, output)
        self.assertEqual(sorted(p.name for p in output.iterdir()), [NAME + ".zsync"])
        prepare.assert_called_once()
        facts = marker_facts = json.loads(marker.read_text(encoding="utf-8"))
        self.assertEqual(facts["env"], {
            "HOME": facts["cwd"], "LC_ALL": "C", "TZ": "UTC",
            "PATH": "/usr/bin:/bin",
        })
        self.assertEqual(facts["argv"], ["-u", NAME, "-o", NAME + ".zsync", NAME])
        self.assertEqual(facts["mtime"], EPOCH)
        self.assertNotIn("TOKEN", json.dumps(marker_facts))
        data = package.read_bytes()
        parsed = zsync.verify_zsync(
            data, name=NAME, length=self.source.stat().st_size,
            sha1=hashlib.sha1(self.source.read_bytes()).hexdigest(), epoch=EPOCH)
        self.assertEqual(parsed["name"], NAME)

    def test_produce_verifies_update_info_before_preparing_or_running_a_tool(self):
        self.source.write_bytes(synthetic_appimage(
            update_content=b"X" + appimage.UPDATE_INFO.encode("ascii")[1:] + b"\0" * 900))
        output = self.root / "published"
        with patch.object(zsync, "_prepare_tool", side_effect=AssertionError("tool reached")):
            with self.assertRaisesRegex(zsync.Refused, r"content"):
                zsync.produce(source=self.source, output=output, version="0.1.4",
                              epoch=EPOCH, lock=LOCK)
        self.assertFalse(output.exists())

    def test_produce_refuses_tool_failure_and_existing_output(self):
        marker = self.root / "marker.json"
        program = write_fake_zsyncmake(self.root / "fake-zsyncmake", marker, exit_code=3)
        with patch.object(zsync, "_prepare_tool", return_value=program):
            with self.assertRaisesRegex(zsync.Refused, r"zsync"):
                zsync.produce(source=self.source, output=self.root / "published",
                              version="0.1.4", epoch=EPOCH, lock=LOCK)
        existing = self.root / "existing"
        existing.mkdir()
        with patch.object(zsync, "_prepare_tool", side_effect=AssertionError("tool reached")):
            with self.assertRaisesRegex(zsync.Refused, r"output"):
                zsync.produce(source=self.source, output=existing, version="0.1.4",
                              epoch=EPOCH, lock=LOCK)

    def test_prepare_tool_verifies_the_fetched_executable_digest(self):
        work = self.root / "work"
        work.mkdir()

        def tampered(lock, name, fetch_work, opener, **kwargs):
            self.assertEqual((lock, name, opener), (LOCK, "zsyncmake", "opener"))
            self.assertTrue(Path(fetch_work).is_absolute())
            root = Path(fetch_work) / "root"
            program = root / "usr/bin/zsyncmake"
            program.parent.mkdir(parents=True)
            program.write_bytes(b"#!/bin/sh\nexit 0\n")
            program.chmod(0o755)
            return root

        with patch.object(zsync.package_tools, "fetch_tool", side_effect=tampered):
            with self.assertRaisesRegex(zsync.Refused, r"digest mismatch"):
                zsync._prepare_tool(LOCK, work, "opener")


def local_real_appimage():
    """Return the configured optional AppImage path and bytes, or skip."""
    value = os.environ.get("INTCAD_REAL_APPIMAGE")
    if not value:
        raise unittest.SkipTest(
            "optional real AppImage test requires INTCAD_REAL_APPIMAGE; "
            "set it to a local read-only AppImage")
    path = Path(value)
    if not path.is_file():
        raise unittest.SkipTest(
            "optional real AppImage test requires an existing INTCAD_REAL_APPIMAGE file")
    raw = path.read_bytes()
    expected = os.environ.get("INTCAD_REAL_APPIMAGE_SHA256")
    if expected is not None:
        match = re.fullmatch(r"(?:sha256:)?([0-9a-f]{64})", expected)
        if match is None:
            raise AssertionError(
                "INTCAD_REAL_APPIMAGE_SHA256 must be sha256:<64 lowercase hex> "
                "or 64 lowercase hex")
        if hashlib.sha256(raw).hexdigest() != match.group(1):
            raise AssertionError(
                "INTCAD_REAL_APPIMAGE_SHA256 does not match the configured AppImage")
    return path, raw


def local_pinned_zsyncmake():
    """Return the configured locked zsyncmake path, or skip."""
    value = os.environ.get("INTCAD_PINNED_TOOLS")
    if not value:
        raise unittest.SkipTest(
            "optional real AppImage test requires INTCAD_PINNED_TOOLS; "
            "set it to a directory containing the locked zsyncmake")
    path = Path(value) / "zsyncmake"
    if not path.is_file():
        raise unittest.SkipTest(
            "optional real AppImage test requires INTCAD_PINNED_TOOLS to contain zsyncmake")
    return path


class RealAppImageReadTests(unittest.TestCase):
    def configured_fixture(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        path = Path(temporary.name) / NAME
        raw = synthetic_appimage()
        path.write_bytes(raw)
        return path, raw, hashlib.sha256(raw).hexdigest()

    def test_real_appimage_sha256_accepts_prefixed_and_bare_values(self):
        path, raw, digest = self.configured_fixture()
        for value in (f"sha256:{digest}", digest):
            with self.subTest(value=value[:len("sha256:")]), patch.dict(
                    os.environ,
                    {"INTCAD_REAL_APPIMAGE": str(path),
                     "INTCAD_REAL_APPIMAGE_SHA256": value}):
                got, got_raw = local_real_appimage()
                self.assertEqual((got, got_raw), (path, raw))

    def test_real_appimage_sha256_rejects_other_formats_and_mismatch(self):
        path, _, digest = self.configured_fixture()
        invalid = (
            "SHA256:" + digest, "sha256:" + digest.upper(),
            "sha256:" + digest[:-1], digest + "0", " " + digest,
            "sha256: " + digest, "md5:" + digest, "",
        )
        for value in invalid:
            with self.subTest(value=value[:12]), patch.dict(
                    os.environ,
                    {"INTCAD_REAL_APPIMAGE": str(path),
                     "INTCAD_REAL_APPIMAGE_SHA256": value}):
                with self.assertRaisesRegex(
                        AssertionError,
                        r"INTCAD_REAL_APPIMAGE_SHA256 must be sha256:<64 lowercase hex> "
                        r"or 64 lowercase hex"):
                    local_real_appimage()
        with patch.dict(
                os.environ,
                {"INTCAD_REAL_APPIMAGE": str(path),
                 "INTCAD_REAL_APPIMAGE_SHA256": "sha256:" + "0" * 64}):
            with self.assertRaisesRegex(AssertionError, r"does not match"):
                local_real_appimage()

    def test_real_r1_appimage_update_info_and_zsync_parser(self):
        path, raw = local_real_appimage()
        self.assertEqual(appimage.read_update_info(raw), appimage.UPDATE_INFO)
        sha1 = hashlib.sha1(raw).hexdigest()
        blocks = (len(raw) + 4095) // 4096
        payload = zsync_bytes(name=path.name, url=path.name, length=len(raw),
                              sha1=sha1, epoch=EPOCH, blocksize=4096,
                              hash_lengths="2,2,5", body=bytes(blocks * 7))
        facts = zsync.verify_zsync(payload, name=path.name, length=len(raw),
                                   sha1=sha1, epoch=EPOCH)
        self.assertEqual(facts["length"], len(raw))
        self.assertEqual(facts["blocks"], blocks)


class RealAppImageEndToEndTests(unittest.TestCase):
    def test_real_appimage_produces_identical_verified_zsync_twice(self):
        path, raw = local_real_appimage()
        program = local_pinned_zsyncmake()
        lock = package_tools.load_tool_lock(HERE / "package_tools.lock.json")
        tool = lock.tool("zsyncmake")
        self.assertEqual(
            "sha256:" + hashlib.sha256(program.read_bytes()).hexdigest(),
            tool.executable_sha256)
        match = re.fullmatch(
            r"intcad-([0-9]+\.[0-9]+\.[0-9]+)-linux-x86_64\.AppImage", path.name)
        self.assertIsNotNone(match)
        version = match.group(1)
        name = zsync.release_name(version)
        self.assertEqual(path.name, name)
        self.assertEqual(appimage.read_update_info(raw), appimage.UPDATE_INFO)

        def fetched(lock_arg, tool_name, work, opener, **kwargs):
            self.assertEqual((lock_arg, tool_name), (lock, "zsyncmake"))
            root = Path(work) / "root"
            destination = root / "usr/bin/zsyncmake"
            destination.parent.mkdir(parents=True)
            shutil.copyfile(program, destination)
            destination.chmod(0o755)
            return root

        with tempfile.TemporaryDirectory() as temporary:
            outputs = []
            with patch.object(zsync.package_tools, "fetch_tool", side_effect=fetched):
                for label in ("out", "again"):
                    outputs.append(zsync.produce(
                        source=path, output=Path(temporary) / label,
                        version=version, epoch=EPOCH, lock=lock))
            first, second = (path.read_bytes() for path in outputs)
        self.assertEqual(first, second)
        fact_map = zsync.verify_zsync(
            first, name=name, length=len(raw),
            sha1=hashlib.sha1(raw).hexdigest(), epoch=EPOCH)
        self.assertEqual(
            (fact_map["name"], fact_map["length"], fact_map["sha1"], fact_map["epoch"]),
            (name, len(raw), hashlib.sha1(raw).hexdigest(), EPOCH))
        self.assertEqual(
            fact_map["blocks"],
            (len(raw) + fact_map["blocksize"] - 1) // fact_map["blocksize"])

if __name__ == "__main__":
    unittest.main()
