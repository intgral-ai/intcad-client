"""Synthetic and real-read tests for the AppImage .upd_info and .zsync path.

No AppImage is executed. The R1-era AppImage test reads the local rehearsal
file only when it is present and never copies or commits it.
"""

import datetime
from email.utils import format_datetime
import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import linux_appimage_producer as appimage
import linux_appimage_zsync as zsync
import package_tools
import real_tools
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
                blocksize=2048, hash_lengths="2,2,4", url=NAME, mtime=None,
                version="0.6.2", extra=(), omit=(), body=None):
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


class RealAppImageReadTests(unittest.TestCase):
    REAL = Path(
        "/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/"
        "9d647860361da0f3bded69f4e073897f864d9446/intcad-0.1.4-linux-x86_64.AppImage")

    def test_real_r1_appimage_update_info_and_zsync_parser(self):
        if not self.REAL.is_file():
            real_tools.missing(
                "needs the local R1-era rehearsal AppImage; it is not committed")
        raw = self.REAL.read_bytes()
        self.assertEqual(len(raw), 210557432)
        self.assertEqual(appimage.read_update_info(raw), appimage.UPDATE_INFO)
        sha1 = hashlib.sha1(raw).hexdigest()
        blocks = (len(raw) + 4095) // 4096
        payload = zsync_bytes(name=self.REAL.name, length=len(raw), sha1=sha1,
                              epoch=EPOCH, blocksize=4096, hash_lengths="2,2,5",
                              body=bytes(blocks * 7))
        facts = zsync.verify_zsync(payload, name=self.REAL.name, length=len(raw),
                                   sha1=sha1, epoch=EPOCH)
        self.assertEqual(facts["length"], 210557432)
        self.assertEqual(facts["blocks"], blocks)


if __name__ == "__main__":
    unittest.main()
