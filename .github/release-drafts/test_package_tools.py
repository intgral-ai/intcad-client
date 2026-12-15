"""Offline contract for the package tool lock and the built-in agent build.

Every archive is built in the test from synthetic bytes, served by a fake
opener, and every command goes to a fake runner. No test opens a network
connection, starts Node or npm, or reads a credential.
"""

import contextlib
import dataclasses
import hashlib
import io
import json
import os
from pathlib import Path
import stat
import sys
import tarfile
import tempfile
import unittest
import warnings
from unittest.mock import patch
from zipfile import ZipFile, ZipInfo

import package_tools as tools


HERE = Path(__file__).resolve().parent
LINUX = "x86_64-unknown-linux-gnu"
WINDOWS = "x86_64-pc-windows-msvc"
MACOS = "aarch64-apple-darwin"
BASE = "https://nodejs.org/dist/fixture/"
# A minimal AMD64 PE header: "MZ", e_lfanew at 0x3c, "PE\0\0", machine 0x8664.
DLL = (b"MZ" + b"\0" * 58 + (64).to_bytes(4, "little") + b"PE\0\0"
       + (0x8664).to_bytes(2, "little") + b"runtime bytes")


def sha(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def tar_bytes(members, mode="w:xz"):
    """Build a tar from (name, kind, payload, mode) rows."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode=mode) as archive:
        for name, kind, value, bits in members:
            info = tarfile.TarInfo(name)
            info.mode = bits
            if kind == "file":
                info.size = len(value)
                archive.addfile(info, io.BytesIO(value))
                continue
            info.type = {"dir": tarfile.DIRTYPE, "link": tarfile.SYMTYPE,
                         "hard": tarfile.LNKTYPE, "device": tarfile.CHRTYPE,
                         "fifo": tarfile.FIFOTYPE}[kind]
            info.linkname = value or ""
            archive.addfile(info)
    return buffer.getvalue()


def zip_bytes(members):
    buffer = io.BytesIO()
    with ZipFile(buffer, "w") as archive:
        for name, value, bits in members:
            info = ZipInfo(name)
            info.external_attr = bits << 16
            archive.writestr(info, value)
    return buffer.getvalue()


def deb_bytes(data, suffix="xz"):
    def member(name, raw):
        header = (f"{name:<16}{0:<12}{0:<6}{0:<6}{'100644':<8}{len(raw):<10}"
                  .encode("ascii") + b"`\n")
        return header + raw + (b"\n" if len(raw) % 2 else b"")
    return (b"!<arch>\n" + member("debian-binary", b"2.0\n")
            + member(f"control.tar.{suffix}", b"control")
            + member(f"data.tar.{suffix}", data))


def entry(name, raw, fmt, *, executable=None, runner=None, url=None):
    return {
        "name": name, "version": "1.0.0",
        "url": url or f"{BASE}{name}.{fmt}", "sha256": sha(raw),
        "bytes": len(raw), "format": fmt, "runner": runner,
        "executable": executable, "measured": True,
    }


HANDOFF = {"kind": "job", "job": "windows_vc_runtime",
           "artifact": "intcad-vc-runtime-windows-2025",
           "member": "VCRUNTIME140.dll"}


def handed(name, raw, **more):
    """A tool whose bytes a named job hands over as an artifact; no address."""
    return {**entry(name, raw, "raw", runner="windows-2025"), "url": None,
            "origin": dict(HANDOFF), **more}


def system_row(name, raw, path, runner="macos-15", **more):
    """A program of the runner image itself, read from its path there."""
    return {**entry(name, raw, "raw", runner=runner), "url": None,
            "origin": {"kind": "system", "path": str(path)}, **more}


RUNNERS = {
    "ubuntu-22.04": {"imageOS": "ubuntu22", "architecture": "X64",
                     "imageVersion": None},
    "windows-2025": {"imageOS": "win25", "architecture": "X64",
                     "imageVersion": None},
    "macos-15": {"imageOS": "macos15", "architecture": "ARM64",
                 "imageVersion": None},
}
JAMMY = tools.HostImage("ubuntu-22.04", "ubuntu22", "20261207.1.0", "X64")
SEQUOIA = tools.HostImage("macos-15", "macos15", "20261201.0001", "ARM64")
JAMMY_ENV = {"ImageOS": "ubuntu22", "ImageVersion": "20261207.1.0",
             "RUNNER_ARCH": "X64"}
# Stands in for zstd: writes its last argument, a plain tar, to stdout.
FAKE_ZSTD = (f"#!{sys.executable} -I\nimport sys\n"
             "sys.stdout.buffer.write(open(sys.argv[-1], 'rb').read())\n"
             ).encode()


def lock_bytes(entries, runners=RUNNERS):
    return json.dumps({
        "schemaVersion": 1, "kind": "intcad-client-package-tools-lock",
        "runners": runners, "tools": entries,
    }).encode()


class Opener:
    def __init__(self, bodies):
        self.bodies = bodies
        self.requests = []

    def open(self, request, timeout=None):
        self.requests.append(request.full_url)
        return io.BytesIO(self.bodies[request.full_url])


class Case(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()

    def load(self, entries):
        path = self.root / f"lock-{len(list(self.root.iterdir()))}.json"
        path.write_bytes(entries if type(entries) is bytes else lock_bytes(entries))
        return tools.load_tool_lock(path)

    def one(self, raw, fmt, **more):
        """Return a lock holding one tool and an opener that serves it."""
        row = entry("tool", raw, fmt, **more)
        return self.load([row]), Opener({row["url"]: raw})


class LockTests(Case):
    def test_reviewed_lock_loads_and_marks_unmeasured_tools(self):
        lock = tools.load_tool_lock(HERE / "package_tools.lock.json")
        for name in ("node-linux-x64", "node-win-x64", "node-darwin-arm64", "npm",
                     "tar", "gzip", "dpkg-deb", "rpm", "rpm2cpio", "unsquashfs",
                     "zstd", "flatpak", "ostree", "nfpm", "appimagetool",
                     "type2-runtime", "wix", "wixtoolset.ui.wixext",
                     "wixtoolset.util.wixext"):
            tool = lock.tool(name)
            self.assertTrue(tool.url.startswith("https://"), name)
            self.assertRegex(tool.sha256, r"\Asha256:[0-9a-f]{64}\Z")
            self.assertGreater(tool.bytes, 0)
        self.assertEqual(
            {label: (row["imageOS"], row["architecture"], row["imageVersion"])
             for label, row in lock.runners.items()},
            {"ubuntu-22.04": ("ubuntu22", "X64", None),
             "windows-2025": ("win25", "X64", None),
             "macos-15": ("macos15", "ARM64", None)})
        unmeasured = sorted(name for name, tool in lock.tools.items()
                            if not tool.measured)
        self.assertEqual(unmeasured, ["codesign", "hdiutil"])
        for name in unmeasured:
            with self.assertRaisesRegex(tools.Refused, "not measured"):
                lock.tool(name)
        self.assertRegex(lock.sha256, r"\Asha256:[0-9a-f]{64}\Z")

    def test_schema_refusals(self):
        good = entry("tool", b"x", "raw")
        cases = {
            "unknown entry key": {**good, "extra": 1},
            "missing entry key": {k: v for k, v in good.items() if k != "runner"},
            "http url": {**good, "url": "http://nodejs.org/dist/x"},
            "userinfo": {**good, "url": "https://user@nodejs.org/dist/x"},
            "port": {**good, "url": "https://nodejs.org:8443/dist/x"},
            "query": {**good, "url": "https://nodejs.org/dist/x?token=1"},
            "foreign host": {**good, "url": "https://example.com/x"},
            "bare digest": {**good, "sha256": hashlib.sha256(b"x").hexdigest()},
            "upper digest": {**good, "sha256": sha(b"x").upper()},
            "zero bytes": {**good, "bytes": 0},
            "bool bytes": {**good, "bytes": True},
            "format": {**good, "format": "7z"},
            "runner": {**good, "runner": "ubuntu-latest"},
            "name": {**good, "name": "../tool"},
            "executable keys": {**good, "executable": {"path": "x"}},
            "executable path": {**good, "executable": {
                "path": "../x", "sha256": sha(b"x")}},
            "package without executable": {**good, "format": "deb"},
            "unmeasured without reason": {**good, "measured": False},
            "measured with reason": {**good, "reason": "why"},
            "measured without digest": {**good, "sha256": None},
            "measured flag type": {**good, "measured": 1},
        }
        for label, row in cases.items():
            with self.subTest(label), self.assertRaises(tools.Refused):
                self.load([row])
        with self.assertRaisesRegex(tools.Refused, "duplicate"):
            self.load([good, dict(good)])
        with self.assertRaises(tools.Refused):
            self.load(json.dumps({"schemaVersion": 1, "tools": [good]}).encode())
        with self.assertRaises(tools.Refused):
            self.load(json.dumps({
                "schemaVersion": 1, "kind": "intcad-client-package-tools-lock",
                "runners": RUNNERS, "tools": [good], "note": "x"}).encode())
        jammy = RUNNERS["ubuntu-22.04"]
        runner_cases = {
            "missing": None,
            "empty": {},
            "unknown label": {**RUNNERS, "ubuntu-latest": jammy},
            "unknown key": {"ubuntu-22.04": {**jammy, "note": 1}},
            "missing key": {"ubuntu-22.04": {"imageOS": "ubuntu22"}},
            "image": {"ubuntu-22.04": {**jammy, "imageOS": "Ubuntu 22"}},
            "architecture": {"ubuntu-22.04": {**jammy, "architecture": "x64"}},
            "version": {"ubuntu-22.04": {**jammy, "imageVersion": 20261207}},
            "same image twice": {"ubuntu-22.04": jammy, "macos-15": jammy},
        }
        for label, runners in runner_cases.items():
            with self.subTest(label), self.assertRaises(tools.Refused):
                self.load(lock_bytes([good], runners))
        with self.assertRaisesRegex(tools.Refused, "runner"):
            self.load(lock_bytes([{**good, "runner": "macos-15"}],
                                 {"ubuntu-22.04": jammy}))
        with self.assertRaises(tools.Refused):
            self.load(lock_bytes([]))
        with self.assertRaisesRegex(tools.Refused, "duplicate JSON field"):
            self.load(b'{"schemaVersion":1,"schemaVersion":1,'
                      b'"kind":"intcad-client-package-tools-lock","tools":[]}')

    def test_unmeasured_entry_may_omit_values_but_is_never_usable(self):
        row = {**entry("later", b"x", "raw"), "measured": False,
               "reason": "measure on the runner", "url": None, "sha256": None,
               "bytes": None, "version": None}
        lock = self.load([row])
        opener = Opener({})
        with self.assertRaisesRegex(tools.Refused, "not measured"):
            tools.fetch_tool(lock, "later", self.root / "work", opener)
        self.assertEqual(opener.requests, [])
        with self.assertRaisesRegex(tools.Refused, "not in the tool lock"):
            lock.tool("absent")

    def test_host_image_is_read_from_the_runner_environment(self):
        lock = self.load([entry("tool", b"x", "raw")])
        self.assertEqual(tools.host_image(lock, JAMMY_ENV), JAMMY)
        cases = {
            "not a runner": {},
            "unknown image": {**JAMMY_ENV, "ImageOS": "ubuntu24"},
            "other architecture": {**JAMMY_ENV, "RUNNER_ARCH": "ARM64"},
            "no version": {**JAMMY_ENV, "ImageVersion": ""},
        }
        for label, environ in cases.items():
            with self.subTest(label), self.assertRaises(tools.Refused):
                tools.host_image(lock, environ)
        with patch.dict(os.environ, JAMMY_ENV):
            self.assertEqual(tools.host_image(lock), JAMMY)
        pinned = {**RUNNERS, "ubuntu-22.04": {
            **RUNNERS["ubuntu-22.04"], "imageVersion": "20261207.1.0"}}
        lock = self.load(lock_bytes([entry("tool", b"x", "raw")], pinned))
        self.assertEqual(tools.host_image(lock, JAMMY_ENV), JAMMY)
        with self.assertRaisesRegex(tools.Refused, "drift"):
            tools.host_image(lock, {**JAMMY_ENV, "ImageVersion": "20261214.1.0"})

    def test_default_opener_ignores_ambient_proxies(self):
        with patch.dict(os.environ, {"https_proxy": "http://proxy.invalid:1",
                                     "HTTPS_PROXY": "http://proxy.invalid:1"}):
            opener = tools.tool_opener()
        proxies = [handler for handler in opener.handlers
                   if isinstance(handler, tools.ProxyHandler)]
        # An empty ProxyHandler registers nothing and keeps the default,
        # environment-reading one out.
        self.assertEqual(proxies, [])
        self.assertTrue(any(isinstance(handler, tools.ToolRedirect)
                            for handler in opener.handlers))


class FetchTests(Case):
    def test_verified_tar_is_extracted_and_its_executable_checked(self):
        program = b"#!node\n"
        raw = tar_bytes([
            ("pkg", "dir", None, 0o755),
            ("pkg/bin/node", "file", program, 0o755),
            ("pkg/README", "file", b"read me", 0o640),
            ("pkg/bin/alias", "link", "node", 0o777),
        ])
        lock, opener = self.one(raw, "tar.xz", executable={
            "path": "pkg/bin/node", "sha256": sha(program)})
        root = tools.fetch_tool(lock, "tool", self.root / "work", opener)
        self.assertEqual(opener.requests, [f"{BASE}tool.tar.xz"])
        self.assertEqual((root / "pkg/bin/node").read_bytes(), program)
        self.assertEqual(stat.S_IMODE((root / "pkg/bin/node").stat().st_mode), 0o755)
        self.assertEqual(stat.S_IMODE((root / "pkg/README").stat().st_mode), 0o644)
        self.assertEqual(os.readlink(root / "pkg/bin/alias"), "node")
        self.assertEqual(tools.tool_executable(lock, "tool", root),
                         root / "pkg/bin/node")
        with self.assertRaisesRegex(tools.Refused, "already exists"):
            tools.fetch_tool(lock, "tool", self.root / "work", opener)

    def test_length_and_digest_are_verified_before_extraction(self):
        raw = tar_bytes([("a", "file", b"a", 0o644)])
        row = entry("tool", raw, "tar.xz")
        for label, body, change in (
            ("digest", raw[:-1] + bytes([raw[-1] ^ 1]), {}),
            ("short", raw[:-1], {}),
            ("long", raw + b"\0", {}),
            ("pinned length", raw, {"bytes": len(raw) + 1}),
        ):
            with self.subTest(label):
                lock = self.load([{**row, **change}])
                work = self.root / f"work-{label.replace(' ', '-')}"
                with self.assertRaisesRegex(tools.Refused, "length or digest"):
                    tools.fetch_tool(lock, "tool", work,
                                     Opener({row["url"]: body}))
                self.assertFalse((work / "tool" / "root").exists())

    def test_unavailable_download_is_refused(self):
        lock, _ = self.one(tar_bytes([("a", "file", b"a", 0o644)]), "tar.xz")

        class Broken:
            def open(self, request, timeout=None):
                raise OSError("offline")

        with self.assertRaisesRegex(tools.Refused, "unavailable"):
            tools.fetch_tool(lock, "tool", self.root / "work", Broken())

    def test_unsafe_tar_members_are_refused(self):
        ok = ("pkg/a", "file", b"a", 0o644)
        cases = {
            "absolute": [("/etc/passwd", "file", b"x", 0o644)],
            "parent": [("pkg/../../x", "file", b"x", 0o644)],
            "backslash": [("pkg\\x", "file", b"x", 0o644)],
            "absolute link": [ok, ("pkg/l", "link", "/etc", 0o777)],
            "escaping link": [ok, ("pkg/l", "link", "../../x", 0o777)],
            "chained link": [ok, ("pkg/up", "link", "..", 0o777),
                             ("pkg/out", "link", "up/..", 0o777)],
            "through link": [ok, ("pkg/l", "link", ".", 0o777),
                             ("pkg/l/x", "file", b"x", 0o644)],
            "hard link": [ok, ("pkg/h", "hard", "pkg/a", 0o644)],
            "device": [("pkg/dev", "device", None, 0o644)],
            "fifo": [("pkg/fifo", "fifo", None, 0o644)],
            "duplicate": [ok, ok],
        }
        for label, members in cases.items():
            with self.subTest(label):
                lock, opener = self.one(tar_bytes(members), "tar.xz")
                work = self.root / f"tar-{label.replace(' ', '-')}"
                with self.assertRaises(tools.Refused):
                    tools.fetch_tool(lock, "tool", work, opener)
                self.assertFalse((self.root / "x").exists())

    def test_unsafe_zip_members_are_refused(self):
        cases = {
            "parent": [("../x", b"x", 0o100644)],
            "absolute": [("/x", b"x", 0o100644)],
            "link": [("l", b"/etc", 0o120777)],
            "duplicate": [("a", b"1", 0o100644), ("a", b"2", 0o100644)],
        }
        for label, members in cases.items():
            with self.subTest(label), self.assertWarnsOrNot():
                lock, opener = self.one(zip_bytes(members), "zip")
                with self.assertRaises(tools.Refused):
                    tools.fetch_tool(lock, "tool", self.root / f"zip-{label}",
                                     opener)

    def assertWarnsOrNot(self):
        # Building a ZIP with a repeated name warns; the fixture means it.
        caught = warnings.catch_warnings()
        caught.__enter__()
        warnings.simplefilter("ignore")
        self.addCleanup(caught.__exit__, None, None, None)
        return contextlib.nullcontext()

    def test_zip_deb_and_raw_formats(self):
        raw = zip_bytes([("dir/node.exe", b"exe", 0o100755),
                         ("dir/readme", b"doc", 0)])
        lock, opener = self.one(raw, "zip", executable={
            "path": "dir/node.exe", "sha256": sha(b"exe")})
        root = tools.fetch_tool(lock, "tool", self.root / "zip", opener)
        self.assertEqual((root / "dir/readme").read_bytes(), b"doc")

        # A stock package carries absolute and hard links; only the pinned
        # executable is taken out of it.
        data = tar_bytes([("./", "dir", None, 0o755),
                          ("./etc/rmt", "link", "/usr/sbin/rmt", 0o777),
                          ("./usr/bin/zstd", "file", b"elf", 0o755),
                          ("./usr/bin/unzstd", "hard", "./usr/bin/zstd", 0o755),
                          ("./usr/share/doc/zstd/copyright", "file", b"c", 0o644)])
        pin = {"path": "usr/bin/zstd", "sha256": sha(b"elf")}
        lock, opener = self.one(deb_bytes(data), "deb", executable=pin)
        root = tools.fetch_tool(lock, "tool", self.root / "deb", opener)
        self.assertEqual((root / "usr/bin/zstd").read_bytes(), b"elf")
        self.assertEqual(
            [path.relative_to(root).as_posix() for path in root.rglob("*")
             if not path.is_dir()], ["usr/bin/zstd"])
        for label, path, message in (
                ("link", "etc/rmt", "not a regular member"),
                ("hard", "usr/bin/unzstd", "not a regular member"),
                ("absent", "usr/bin/none", "differs from its pin")):
            with self.subTest(label):
                lock, opener = self.one(deb_bytes(data), "deb", executable={
                    "path": path, "sha256": sha(b"elf")})
                with self.assertRaisesRegex(tools.Refused, message):
                    tools.fetch_tool(lock, "tool", self.root / f"deb-{label}",
                                     opener)

        lock, opener = self.one(b"single", "raw", url=f"{BASE}runtime-x86_64",
                                executable={"path": "runtime-x86_64",
                                            "sha256": sha(b"single")})
        root = tools.fetch_tool(lock, "tool", self.root / "raw", opener)
        self.assertEqual(sorted(p.name for p in root.iterdir()), ["runtime-x86_64"])

        for label, body in (("not ar", b"not an archive"),
                            ("no data", b"!<arch>\n")):
            with self.subTest(label):
                lock, opener = self.one(body, "deb", executable=pin)
                with self.assertRaises(tools.Refused):
                    tools.fetch_tool(lock, "tool", self.root / f"deb-{label[:2]}",
                                     opener)

    def zstd_fixture(self, program=FAKE_ZSTD, pinned=None, with_zstd=True):
        """A lock whose packages are zstd-compressed, and a host zstd."""
        plain = tar_bytes([("./usr/bin/tool", "file", b"elf", 0o755)], "w:")
        own = tar_bytes([("./usr/bin/zstd", "file", FAKE_ZSTD, 0o755)], "w:")
        rows = [entry("tool", deb_bytes(plain, "zst"), "deb",
                      runner="ubuntu-22.04",
                      executable={"path": "usr/bin/tool", "sha256": sha(b"elf")})]
        bodies = {rows[0]["url"]: deb_bytes(plain, "zst")}
        if with_zstd:
            rows.append(entry("zstd", deb_bytes(own, "zst"), "deb",
                              runner="ubuntu-22.04", executable={
                                  "path": "usr/bin/zstd",
                                  "sha256": sha(pinned or FAKE_ZSTD)}))
            bodies[rows[1]["url"]] = deb_bytes(own, "zst")
        host = self.root / f"host-zstd-{len(list(self.root.iterdir()))}"
        host.write_bytes(program)
        host.chmod(0o755)
        return self.load(rows), Opener(bodies), host

    def test_zstd_packages_are_read_with_the_pinned_host_zstd(self):
        lock, opener, host = self.zstd_fixture()
        # No zstd support of the interpreter is used.
        with patch.dict(tarfile.TarFile.OPEN_METH):
            tarfile.TarFile.OPEN_METH.pop("zst", None)
            root = tools.fetch_tool(lock, "tool", self.root / "work", opener,
                                    image=JAMMY, zstd=host)
            # The pinned package of zstd itself yields the same program.
            own = tools.fetch_tool(lock, "zstd", self.root / "work", opener,
                                   image=JAMMY, zstd=host)
        self.assertEqual((root / "usr/bin/tool").read_bytes(), b"elf")
        self.assertEqual((own / "usr/bin/zstd").read_bytes(), FAKE_ZSTD)
        self.assertEqual(tools.ZSTD_PROGRAM, Path("/usr/bin/zstd"))

    def test_zstd_bootstrap_refusals(self):
        failing = b"#!/bin/sh\nexit 1\n"
        cases = {
            "other bytes": (dict(program=b"#!/bin/sh\nexec cat\n"), JAMMY,
                            "host zstd differs"),
            "no zstd pin": (dict(with_zstd=False), JAMMY, "not in the tool lock"),
            "wrong runner": ({}, SEQUOIA, "runner"),
            "failing zstd": (dict(program=failing, pinned=failing), JAMMY,
                             "could not be decompressed"),
            "not a runner": ({}, None, "runner"),
        }
        for index, (label, (change, image, message)) in enumerate(cases.items()):
            with self.subTest(label), patch.dict(os.environ):
                os.environ.pop("ImageOS", None)
                lock, opener, host = self.zstd_fixture(**change)
                with self.assertRaisesRegex(tools.Refused, message):
                    tools.fetch_tool(lock, "tool", self.root / f"z-{index}",
                                     opener, image=image, zstd=host)
        lock, opener, host = self.zstd_fixture()
        with self.assertRaisesRegex(tools.Refused, "host zstd"):
            tools.fetch_tool(lock, "tool", self.root / "z-absent", opener,
                             image=JAMMY, zstd=self.root / "absent")
        with patch.object(tools, "MAX_EXTRACT_BYTES", 100), \
                self.assertRaisesRegex(tools.Refused, "extraction limits"):
            tools.fetch_tool(lock, "tool", self.root / "z-large", opener,
                             image=JAMMY, zstd=host)
        # A reference host is not a runner image; the digest still binds zstd.
        root = tools.fetch_tool(lock, "tool", self.root / "z-reference", opener,
                                image=tools.REFERENCE_HOST, zstd=host)
        self.assertTrue((root / "usr/bin/tool").is_file())

    def test_extraction_budget_is_enforced(self):
        two = [("a", "file", b"aaaa", 0o644), ("b", "file", b"bbbb", 0o644)]
        archives = {"tar.xz": tar_bytes(two),
                    "zip": zip_bytes([(n, v, 0o100644) for n, _, v, _ in two])}
        for fmt, raw in archives.items():
            for limit, value in (("MAX_EXTRACT_MEMBERS", 1),
                                 ("MAX_EXTRACT_BYTES", 7)):
                with self.subTest(fmt=fmt, limit=limit), \
                        patch.object(tools, limit, value):
                    lock, opener = self.one(raw, fmt)
                    with self.assertRaisesRegex(tools.Refused,
                                                "extraction limits"):
                        tools.fetch_tool(
                            lock, "tool", self.root / f"b-{fmt}-{limit}", opener)

    def test_executable_digest_mismatch_is_refused(self):
        raw = tar_bytes([("bin/node", "file", b"other", 0o755)])
        lock, opener = self.one(raw, "tar.xz", executable={
            "path": "bin/node", "sha256": sha(b"expected")})
        with self.assertRaisesRegex(tools.Refused, "executable"):
            tools.fetch_tool(lock, "tool", self.root / "work", opener)

    def test_redirects_stay_on_https_release_hosts(self):
        handler = tools.ToolRedirect()
        request = tools.Request("https://github.com/o/r/releases/download/v/a")
        followed = handler.redirect_request(
            request, None, 302, "Found", {},
            "https://release-assets.githubusercontent.com/asset?sig=1")
        self.assertEqual(followed.get_header("Authorization"), None)
        for target in ("http://release-assets.githubusercontent.com/a",
                       "https://example.com/a",
                       "https://u@release-assets.githubusercontent.com/a",
                       "https://release-assets.githubusercontent.com:8443/a"):
            with self.subTest(target), self.assertRaises(tools.Refused):
                handler.redirect_request(request, None, 302, "Found", {}, target)


RECEIPT = {
    "schema": 1,
    "source": {"channel": "fixture channel", "installer": "https://example/vs"},
    "files": [{
        "name": "VCRUNTIME140.dll", "version": "1.0.0", "productVersion": "1.0.0",
        "machine": "AMD64", "sha256": hashlib.sha256(DLL).hexdigest(),
        "redistVersion": "14.52.37025",
        "sourcePath": "Microsoft.VC145.CRT\\VCRUNTIME140.dll",
        "signer": "CN=Microsoft Windows Software Compatibility Publisher, "
                  "O=Microsoft Corporation, L=Redmond, S=Washington, C=US",
        "usedBy": "fixture modules", "redistributable": True,
        "targets": [
            "mastra-agent/node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll",
            "mastra-agent/node_modules/@ast-grep/napi-win32-x64-msvc/"
            "VCRUNTIME140.dll",
        ],
    }],
}
NODE_PATHS = {LINUX: ("node-linux-x64", "tar.xz", "node/bin/node"),
              WINDOWS: ("node-win-x64", "zip", "node/node.exe"),
              MACOS: ("node-darwin-arm64", "tar.xz", "node/bin/node")}


NODE_RUNNERS = {LINUX: "ubuntu-22.04", WINDOWS: "windows-2025",
                MACOS: "macos-15"}


class Runner:
    """Stand in for Node: build a small agent tree, then report on it."""

    def __init__(self, *, codes=None, status="ok", extra=None, count=None,
                 summary="all passed", during_smoke=None, report_target=None,
                 host_program=False):
        self.calls = []
        self.report_target, self.host_program = report_target, host_program
        self.codes = codes or {}
        self.status, self.extra, self.count = status, extra, count
        self.summary, self.during_smoke = summary, during_smoke

    def __call__(self, argv, *, env, cwd, log, timeout):
        script = Path(argv[1]).name
        command = argv[2] if script == "agent-package.mjs" else "smoke"
        self.calls.append((command, list(argv), dict(env), Path(cwd)))
        if command == "build":
            target = argv[argv.index("--target") + 1]
            out = Path(argv[argv.index("--out") + 1])
            self.out = out
            program = "node.exe" if target == WINDOWS else "node"
            files = {
                program: Path(argv[0] if self.host_program else
                              argv[argv.index("--node") + 1]).read_bytes(),
                "agent.json": json.dumps({"target": target}).encode(),
                "agent/main.mjs": b"main",
                "licenses/THIRD-PARTY-LICENSES.txt": b"licences",
                "licenses/NODE-LICENSE.txt": b"node licence",
                "node_modules/@mastra/code-sdk/package.json": b"{}",
                "node_modules/@agentclientprotocol/sdk/package.json": b"{}",
                "node_modules/hono/dist/empty.js": b"",
                "node_modules/vscode/lib/protocol.$.js": b"x",
                "node_modules/@libsql/win32-x64-msvc/index.node": b"addon",
                "node_modules/@ast-grep/napi-win32-x64-msvc/a.node": b"addon",
            }
            for name, raw in files.items():
                path = out / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(raw)
                path.chmod(0o755 if name == program else 0o644)
            if self.extra:
                self.extra(out)
            log.write_bytes(b"added 1 package\n" + self.report(out, target))
        elif command == "check":
            log.write_bytes(self.report(Path(argv[-1]),
                                        argv[argv.index("--target") + 1]))
        else:
            if self.during_smoke:
                self.during_smoke(self.out, Path(argv[2]))
            log.write_bytes(b'{"case":"one","ok":true}\n' + json.dumps(
                {"summary": self.summary, "cases": 28}).encode() + b"\n")
        return self.codes.get(command, 0)

    def report(self, out, target):
        count = sum(len(files) for _, _, files in os.walk(out))
        return json.dumps({
            "status": self.status, "problemCount": 0, "problems": [],
            "target": self.report_target or target,
            "files": count if self.count is None else self.count,
        }).encode() + b"\n"


class BuildTests(Case):
    def setUp(self):
        super().setUp()
        self.source = self.root / "source"
        scripts = self.source / "desktop/packages/mastra-runtime/scripts"
        scripts.mkdir(parents=True)
        (scripts / "agent-package.mjs").write_text("// build\n")
        (scripts / "agent-smoke.mjs").write_text("// smoke\n")
        windows = self.source / "desktop/packaging/windows"
        windows.mkdir(parents=True)
        self.receipt = json.dumps(RECEIPT, indent=2).encode() + b"\n"
        (windows / "vc-runtime-files.json").write_bytes(self.receipt)
        (windows / "VC-RUNTIME-NOTICE.txt").write_bytes(b"notice")
        (windows / "VC-RUNTIME-TERMS.txt").write_bytes(b"terms")
        self.bodies, self.entries = {}, {}
        for target, (name, fmt, program) in NODE_PATHS.items():
            raw_program = f"node for {target}".encode()
            raw = (zip_bytes([(program, raw_program, 0o100755)]) if fmt == "zip"
                   else tar_bytes([(program, "file", raw_program, 0o755)]))
            self.add(entry(name, raw, fmt, runner=NODE_RUNNERS[target],
                           executable={"path": program,
                                       "sha256": sha(raw_program)}), raw)
        cli = b"#!/usr/bin/env node\n"
        raw = tar_bytes([("package/bin/npm-cli.js", "file", cli, 0o755)], "w:gz")
        self.add(entry("npm", raw, "tar.gz", executable={
            "path": "package/bin/npm-cli.js", "sha256": sha(cli)}), raw)
        self.add(entry("vcruntime140.dll", DLL, "raw",
                       url=f"{BASE}VCRUNTIME140.dll"), DLL)
        self.work = self.root / "work"
        patcher = patch.object(tools, "MIN_AGENT_FILES", 1)
        patcher.start()
        self.addCleanup(patcher.stop)

    def add(self, row, raw):
        self.entries[row["name"]] = row
        self.bodies[row["url"]] = raw

    def build(self, target=LINUX, runner=None, host=LINUX, image=JAMMY,
              received=None, **change):
        entries = {**self.entries, **change}
        lock = self.load([row for row in entries.values() if row])
        self.opener = Opener(self.bodies)
        self.runner = runner or Runner()
        options = {} if received is None else {"received": received}
        return tools.build_agent(target, self.source, lock, self.work,
                                 self.runner, opener=self.opener, host=host,
                                 image=image, **options)

    def build_off_runner(self):
        with patch.dict(os.environ):
            os.environ.pop("ImageOS", None)
            return self.build(image=None)

    def test_linux_build_checks_then_smokes_a_disposable_copy(self):
        ambient = {"NPM_TOKEN": "t", "NODE_OPTIONS": "--inspect",
                   "NODE_AUTH_TOKEN": "t", "GITHUB_TOKEN": "t", "GH_TOKEN": "t",
                   "npm_config_userconfig": "/ambient/npmrc",
                   "npm_config_registry": "https://example.invalid/",
                   "HTTPS_PROXY": "http://proxy.invalid", "HOME": "/ambient"}
        with patch.dict(os.environ, ambient):
            built = self.build()
        state = self.work / LINUX
        out = state / "mastra-agent"
        node = str(state / "tools/node-linux-x64/root/node/bin/node")
        scripts = self.source / "desktop/packages/mastra-runtime/scripts"
        copy = state / "smoke" / "mastra-agent"
        self.assertEqual([call[1] for call in self.runner.calls], [
            [node, str(scripts / "agent-package.mjs"), "build", "--target",
             LINUX, "--out", str(out), "--node", node],
            [node, str(scripts / "agent-package.mjs"), "check", "--target",
             LINUX, str(out)],
            [node, str(scripts / "agent-smoke.mjs"), str(copy)],
        ])
        for _, argv, env, cwd in self.runner.calls:
            self.assertFalse(any("stage-agent" in part for part in argv))
            self.assertEqual(set(env), {
                "PATH", "HOME", "TMPDIR", "LANG", "npm_config_userconfig",
                "npm_config_globalconfig", "npm_config_cache",
                "npm_config_ignore_scripts", "npm_config_registry",
                "npm_config_audit", "npm_config_fund",
                "npm_config_update_notifier"})
            self.assertEqual(env["PATH"], f"{state / 'bin'}:/usr/bin:/bin")
            self.assertEqual(env["npm_config_ignore_scripts"], "true")
            self.assertEqual(env["npm_config_registry"],
                             "https://registry.npmjs.org/")
            for name in ("HOME", "TMPDIR", "npm_config_userconfig",
                         "npm_config_globalconfig", "npm_config_cache"):
                self.assertTrue(Path(env[name]).is_relative_to(state), name)
            self.assertFalse(any(value in ("t", "--inspect")
                                 for value in env.values()))
        self.assertEqual(self.runner.calls[2][3], state / "smoke")
        self.assertEqual(os.readlink(state / "bin/node"), node)
        self.assertEqual(
            os.readlink(state / "bin/npm"),
            str(state / "tools/npm/root/package/bin/npm-cli.js"))
        self.assertEqual((Path(self.runner.calls[0][2]["npm_config_userconfig"])
                          .read_bytes()), b"")
        self.assertFalse(copy.exists())

        self.assertEqual((built.target, built.root), (LINUX, out))
        self.assertEqual(built.host_image, JAMMY)
        self.assertEqual(built.agent_json, {"target": LINUX})
        self.assertEqual(built.agent_json_sha256,
                         sha((out / "agent.json").read_bytes()))
        paths = [row["path"] for row in built.inventory]
        self.assertEqual(paths, sorted(paths))
        self.assertEqual(built.file_count, len(paths))
        self.assertEqual(built.file_count, 11)
        rows = {row["path"]: row for row in built.inventory}
        self.assertEqual(rows["node"], {
            "path": "node", "size": len(f"node for {LINUX}"),
            "mode": "0755", "sha256": sha(f"node for {LINUX}".encode())})
        self.assertEqual(rows["node_modules/hono/dist/empty.js"]["size"], 0)
        for result, name in ((built.check, "check"), (built.smoke, "smoke")):
            self.assertEqual(result["status"], "PASS")
            self.assertEqual(result["log"], state / "logs" / f"{name}.log")
            self.assertEqual(result["logSha256"],
                             sha(result["log"].read_bytes()))
        self.assertEqual(built.check["report"]["files"], 11)
        self.assertEqual(built.smoke["summary"]["cases"], 28)
        self.assertEqual(sorted(set(self.opener.requests)),
                         sorted(self.opener.requests))

    def test_cross_targets_use_the_target_node_and_record_no_smoke(self):
        for target in (WINDOWS, MACOS):
            with self.subTest(target):
                self.work = self.root / f"work-{target}"
                built = self.build(target)
                state = self.work / target
                name, _, program = NODE_PATHS[target]
                host_node = str(state / "tools/node-linux-x64/root/node/bin/node")
                target_node = str(state / "tools" / name / "root" / program)
                self.assertEqual([call[0] for call in self.runner.calls],
                                 ["build", "check"])
                build = self.runner.calls[0][1]
                self.assertEqual(build[0], host_node)
                self.assertEqual(build[build.index("--node") + 1], target_node)
                self.assertEqual(built.smoke["status"], "NOT_RUN")
                self.assertIsNone(built.smoke["log"])
                self.assertIn("host", built.smoke["reason"])
                if target == WINDOWS:
                    self.assertIn("redistributable", built.smoke["reason"])
                self.assertEqual(built.check["status"], "PASS")

    def test_macos_host_smokes_the_macos_target(self):
        built = self.build(MACOS, host=MACOS, image=SEQUOIA)
        self.assertEqual([call[0] for call in self.runner.calls],
                         ["build", "check", "smoke"])
        self.assertEqual(built.smoke["status"], "PASS")

    def test_refused_before_any_command(self):
        cases = {
            "unknown target": lambda: self.build("x86_64-apple-darwin"),
            "unknown host": lambda: self.build(host=WINDOWS),
            "relative work": lambda: tools.build_agent(
                LINUX, self.source, self.load(list(self.entries.values())),
                Path("work"), Runner(), opener=Opener({}), host=LINUX,
                image=JAMMY),
            "host Node of another runner": lambda: self.build(image=SEQUOIA),
            "not a runner": self.build_off_runner,
            "missing script": lambda: (
                (self.source / "desktop/packages/mastra-runtime/scripts"
                 / "agent-package.mjs").unlink(), self.build())[1],
        }
        for label, call in cases.items():
            with self.subTest(label), self.assertRaises(tools.Refused):
                call()

    def test_host_image_is_detected_or_declared_a_reference(self):
        with patch.dict(os.environ, JAMMY_ENV):
            self.assertEqual(self.build(image=None).host_image, JAMMY)
        self.work = self.root / "reference"
        built = self.build(image=tools.REFERENCE_HOST)
        self.assertEqual(built.host_image, tools.REFERENCE_HOST)
        self.assertIsNone(built.host_image.label)

    def test_shipped_node_is_the_pinned_node_of_the_target(self):
        with self.assertRaisesRegex(tools.Refused, "Node program differs"):
            self.build(WINDOWS, runner=Runner(host_program=True))
        self.assertEqual([call[0] for call in self.runner.calls],
                         ["build", "check"])

    def test_non_empty_output_is_refused(self):
        state = self.work / LINUX
        state.mkdir(parents=True)
        (state / "stale").write_text("x")
        with self.assertRaisesRegex(tools.Refused, "not empty"):
            self.build()
        self.assertEqual(self.runner.calls, [])
        self.assertEqual(self.opener.requests, [])

    def test_empty_existing_output_is_accepted(self):
        (self.work / LINUX).mkdir(parents=True)
        self.assertEqual(self.build().smoke["status"], "PASS")

    def test_failing_build_check_or_smoke_fails(self):
        cases = {
            "build exit": (Runner(codes={"build": 1}), "build failed", 1),
            "check exit": (Runner(codes={"check": 1}), "check failed", 2),
            "check status": (Runner(status="failed"), "check failed", 2),
            "smoke exit": (Runner(codes={"smoke": 1}), "smoke failed", 3),
            "smoke summary": (Runner(summary="2 failed"), "smoke failed", 3),
        }
        for index, (label, (runner, message, calls)) in enumerate(cases.items()):
            with self.subTest(label):
                self.work = self.root / f"fail-{index}"
                with self.assertRaisesRegex(tools.Refused, message):
                    self.build(runner=runner)
                self.assertEqual(len(runner.calls), calls)

    def test_check_for_another_target_or_count_fails(self):
        with self.assertRaisesRegex(tools.Refused, "file count"):
            self.build(runner=Runner(count=3))
        self.work = self.root / "other-target"
        with self.assertRaisesRegex(tools.Refused, "check failed"):
            self.build(runner=Runner(report_target=MACOS))
        self.assertEqual(len(self.runner.calls), 2)

    def test_total_size_limit(self):
        with patch.object(tools, "MAX_AGENT_BYTES", 40), \
                self.assertRaisesRegex(tools.Refused, "native package limit"):
            self.build()

    def test_smoke_must_not_change_the_built_tree(self):
        def touch(out, copy):
            (out / "agent" / "main.mjs").write_bytes(b"changed")
        with self.assertRaisesRegex(tools.Refused, "changed"):
            self.build(runner=Runner(during_smoke=touch))

    def test_agent_folder_rule_is_the_native_lanes_own(self):
        import native_package_workflow
        self.assertIs(tools.AGENT_NAME, native_package_workflow.AGENT_NAME)
        self.assertIs(tools.EMPTY_SHA256, native_package_workflow.EMPTY_SHA256)
        self.assertIs(tools._agent_empty, native_package_workflow._agent_empty)

    def test_inventory_preflight_refusals(self):
        def write(name, raw=b"x", mode=0o644):
            def change(out):
                path = out / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(raw)
                path.chmod(mode)
            return change

        def link(name, target):
            return lambda out: os.symlink(target, out / name)

        outside = self.root / "outside.txt"
        outside.write_text("secret")
        cases = {
            "escaping link": (link("agent/leak", str(outside)), "leaves"),
            "relative escaping link": (link("agent/up", "../../.."), "leaves"),
            "inner link": (link("agent/alias.mjs", "main.mjs"), "link"),
            "directory link": (link("agent/dir", "."), "link"),
            "empty executable": (write("node_modules/x/run", b"", 0o755),
                                 "empty"),
            "unsafe character": (write("node_modules/x/a;b.js"), "path"),
            "trailing dot": (write("node_modules/x/name."), "path"),
            "case collision": (write("AGENT.json"), "path"),
            "empty required": (lambda out: (out / "agent/main.mjs")
                               .write_bytes(b""), "required"),
            "missing required": (lambda out: (out / "licenses/NODE-LICENSE.txt")
                                 .unlink(), "required"),
            "fifo": (lambda out: os.mkfifo(out / "agent/pipe"), "regular"),
            "hard link": (lambda out: os.link(
                out / "node_modules/vscode/lib/protocol.$.js",
                out / "node_modules/vscode/lib/copy.js"), "multiply linked"),
            "private mode": (write("node_modules/x/a.js", b"x", 0o600), "mode"),
            "group writable": (write("node_modules/x/a.js", b"x", 0o664),
                               "mode"),
            "empty private": (write("node_modules/x/e.js", b"", 0o600),
                              "empty"),
            "wrong target": (lambda out: (out / "agent.json").write_bytes(
                json.dumps({"target": MACOS}).encode()), "target"),
        }
        for index, (label, (extra, message)) in enumerate(cases.items()):
            with self.subTest(label):
                self.work = self.root / f"preflight-{index}"
                with self.assertRaisesRegex(tools.Refused, message):
                    self.build(runner=Runner(extra=extra))
                self.assertNotIn("smoke",
                                 [call[0] for call in self.runner.calls])

    def test_file_count_bounds(self):
        with patch.object(tools, "MIN_AGENT_FILES", 12), \
                self.assertRaisesRegex(tools.Refused, "file count"):
            self.build()
        self.work = self.root / "many"
        with patch.object(tools, "MAX_AGENT_FILES", 10), \
                self.assertRaisesRegex(tools.Refused, "file count"):
            self.build()

    def test_windows_places_the_runtime_and_its_receipt(self):
        built = self.build(WINDOWS)
        out = built.root
        for module in ("@libsql/win32-x64-msvc", "@ast-grep/napi-win32-x64-msvc"):
            placed = out / "node_modules" / module / "VCRUNTIME140.dll"
            self.assertEqual(placed.read_bytes(), DLL)
            self.assertEqual(stat.S_IMODE(placed.stat().st_mode), 0o644)
        self.assertEqual((out / "vc-runtime-receipt.json").read_bytes(),
                         self.receipt)
        self.assertEqual((out / "VC-RUNTIME-TERMS.txt").read_bytes(), b"terms")
        self.assertEqual((out / "licenses/VC-RUNTIME-NOTICE.txt").read_bytes(),
                         b"notice")
        # The check and the inventory cover the placed files.
        self.assertEqual([call[0] for call in self.runner.calls],
                         ["build", "check"])
        self.assertEqual(built.file_count, 16)
        self.assertEqual(built.check["report"]["files"], 16)
        rows = {row["path"]: row for row in built.inventory}
        self.assertEqual(
            rows["node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll"]["sha256"],
            sha(DLL))
        # Other targets carry none of it.
        self.work = self.root / "linux"
        linux = self.build(LINUX)
        self.assertFalse((linux.root / "vc-runtime-receipt.json").exists())

    def test_windows_runtime_refusals(self):
        other = DLL + b"!"
        arm = DLL.replace((0x8664).to_bytes(2, "little"),
                          (0xAA64).to_bytes(2, "little"))
        unmeasured = {**self.entries["vcruntime140.dll"], "measured": False,
                      "reason": "measure on windows-2025"}

        def receipt(**change):
            document = json.loads(self.receipt)
            document["files"][0].update(change)
            return json.dumps(document).encode()

        def drop_module(out):
            (out / "node_modules/@libsql/win32-x64-msvc/index.node").unlink()
            (out / "node_modules/@libsql/win32-x64-msvc").rmdir()

        def empty_module(out):
            (out / "node_modules/@libsql/win32-x64-msvc/index.node").unlink()

        def link_module(out):
            drop_module(out)
            os.symlink("../@ast-grep/napi-win32-x64-msvc",
                       out / "node_modules/@libsql/win32-x64-msvc")

        def swap_fetched(out):
            fetched = out.parent / "tools/vcruntime140.dll/root/VCRUNTIME140.dll"
            fetched.write_bytes(DLL + b"tampered")

        cases = {
            "unmeasured": ({"vcruntime140.dll": unmeasured}, None, None,
                           "not measured", 0),
            "absent from lock": ({"vcruntime140.dll": None}, None, None,
                                 "not in the tool lock", 0),
            "lock differs from receipt": (
                {"vcruntime140.dll": entry("vcruntime140.dll", other, "raw",
                                           url=f"{BASE}VCRUNTIME140.dll")},
                None, None, "receipt", 0),
            "not AMD64": ({}, receipt(sha256=hashlib.sha256(arm).hexdigest()),
                          None, "AMD64", 0),
            "schema": ({}, json.dumps({**RECEIPT, "schema": 2}).encode(), None,
                       "receipt", 0),
            "not redistributable": ({}, receipt(redistributable=False), None,
                                    "receipt", 0),
            "no targets": ({}, receipt(targets=[]), None, "receipt", 0),
            "escaping target": ({}, receipt(targets=["mastra-agent/../x.dll"]),
                                None, "receipt", 0),
            "missing module": ({}, None, drop_module, "native module", 1),
            "empty module folder": ({}, None, empty_module, "native module", 1),
            "linked module folder": ({}, None, link_module, "native module", 1),
            "file changed after its check": ({}, None, swap_fetched,
                                             "changed after", 1),
        }
        path = self.source / "desktop/packaging/windows/vc-runtime-files.json"
        for index, (label, (change, raw, extra, message, calls)) in enumerate(
                cases.items()):
            with self.subTest(label):
                self.work = self.root / f"vc-{index}"
                path.write_bytes(raw or self.receipt)
                if label == "not AMD64":
                    change = {"vcruntime140.dll": entry(
                        "vcruntime140.dll", arm, "raw",
                        url=f"{BASE}VCRUNTIME140.dll")}
                    self.bodies[f"{BASE}VCRUNTIME140.dll"] = arm
                with self.assertRaisesRegex(tools.Refused, message):
                    self.build(WINDOWS, runner=Runner(extra=extra), **change)
                self.assertEqual(len(self.runner.calls), calls)
                self.bodies[f"{BASE}VCRUNTIME140.dll"] = DLL

    def handover(self, raw=DLL, name="handover"):
        """Hand the runtime over as the exporting job does: a ZIP of one file."""
        archive = self.root / f"{name}.zip"
        archive.write_bytes(zip_bytes([("VCRUNTIME140.dll", raw, 0o100644)]))
        return archive, sha(archive.read_bytes())

    def test_windows_build_takes_the_runtime_handed_over_by_digest(self):
        row = handed("vcruntime140.dll", DLL)
        lock = self.load([*(r for n, r in self.entries.items()
                            if n != "vcruntime140.dll"), row])
        archive, digest = self.handover()
        received = tools.receive_tool(lock, "vcruntime140.dll", archive, digest,
                                      self.root / "received")
        built = self.build(WINDOWS, received={"vcruntime140.dll": received},
                           **{"vcruntime140.dll": row})
        for module in ("@libsql/win32-x64-msvc", "@ast-grep/napi-win32-x64-msvc"):
            self.assertEqual(
                (built.root / "node_modules" / module / "VCRUNTIME140.dll").read_bytes(),
                DLL)
        # Nothing was downloaded for it: it has no address.
        self.assertFalse(any("VCRUNTIME" in url for url in self.opener.requests))

    def test_windows_build_refuses_a_runtime_that_was_not_handed_over(self):
        row = handed("vcruntime140.dll", DLL)
        with self.assertRaisesRegex(tools.Refused, "handed over"):
            self.build(WINDOWS, **{"vcruntime140.dll": row})
        self.assertEqual(self.runner.calls, [])
        lock = self.load([*(r for n, r in self.entries.items()
                            if n != "vcruntime140.dll"), row])
        archive, digest = self.handover()
        received = tools.receive_tool(lock, "vcruntime140.dll", archive, digest,
                                      self.root / "received")
        (received / "VCRUNTIME140.dll").write_bytes(DLL + b"swapped")
        self.work = self.root / "swapped"
        with self.assertRaisesRegex(tools.Refused, "differs from its pin"):
            self.build(WINDOWS, received={"vcruntime140.dll": received},
                       **{"vcruntime140.dll": row})
        self.assertEqual(self.runner.calls, [])

    def test_lock_and_receipt_must_name_the_same_runtime_version(self):
        path = self.source / "desktop/packaging/windows/vc-runtime-files.json"
        document = json.loads(self.receipt)
        document["files"][0]["version"] = "1.0.1"
        path.write_bytes(json.dumps(document).encode())
        with self.assertRaisesRegex(tools.Refused, "receipt"):
            self.build(WINDOWS)
        self.assertEqual(self.runner.calls, [])

    def test_subprocess_runner_writes_the_log_and_returns_the_exit_code(self):
        log = self.root / "run.log"
        code = tools.subprocess_runner(
            ["/bin/sh", "-c", "echo out; echo err >&2; exit 3"],
            env={"PATH": "/usr/bin:/bin"}, cwd=self.root, log=log, timeout=30)
        self.assertEqual(code, 3)
        self.assertEqual(log.read_bytes(), b"out\nerr\n")
        with self.assertRaisesRegex(tools.Refused, "could not run"):
            tools.subprocess_runner(
                [str(self.root / "absent")], env={}, cwd=self.root,
                log=self.root / "other.log", timeout=30)

    def test_subprocess_runner_fixes_the_umask(self):
        previous = os.umask(0o077)
        self.addCleanup(os.umask, previous)
        made = self.root / "made"
        made.mkdir(mode=0o700)
        code = tools.subprocess_runner(
            ["/bin/sh", "-c", "echo x > file; umask > mask"],
            env={"PATH": "/usr/bin:/bin"}, cwd=made, log=self.root / "u.log",
            timeout=30)
        self.assertEqual(code, 0)
        self.assertEqual(stat.S_IMODE((made / "file").stat().st_mode), 0o644)
        self.assertEqual((made / "mask").read_text().strip(), "0022")


REVIEWED_RUNTIME = ("sha256:eb1ee979bf02324712346e5bdbfc59c785388bc50d18cc2688aae4b0734915a0",
                    176488, "14.52.37029.0")


class OriginTests(Case):
    """Tools without a download address: handed over by a job, or the runner's own."""

    def test_reviewed_lock_hands_the_runtime_over_and_reads_apple_tools_on_the_runner(self):
        lock = tools.load_tool_lock(HERE / "package_tools.lock.json")
        runtime = lock.tool("vcruntime140.dll")
        self.assertIsNone(runtime.url)
        self.assertEqual(dict(runtime.origin), HANDOFF)
        # The receipt's digest and version; the size vc-runtime-compliance.md records.
        self.assertEqual((runtime.sha256, runtime.bytes, runtime.version), REVIEWED_RUNTIME)
        self.assertEqual((runtime.format, runtime.runner), ("raw", "windows-2025"))
        for name in ("hdiutil", "codesign"):
            with self.subTest(name):
                tool = lock.tools[name]
                self.assertFalse(tool.measured)
                self.assertEqual(dict(tool.origin),
                                 {"kind": "system", "path": f"/usr/bin/{name}"})
                self.assertEqual(tool.runner, "macos-15")
                self.assertIsNone(tool.url)

    def test_origin_schema(self):
        job = handed("dll", b"x")
        program = system_row("hdiutil", b"x", "/usr/bin/hdiutil")
        self.load([job])
        self.load([program])
        self.load([{**program, "measured": False, "reason": "measure on macos-15",
                    "sha256": None, "bytes": None, "version": None}])
        cases = {
            "job with an address": {**job, "url": f"{BASE}dll.raw"},
            "unknown origin": {**job, "origin": {"kind": "mirror"}},
            "origin not an object": {**job, "origin": "job"},
            "job keys": {**job, "origin": {k: v for k, v in HANDOFF.items()
                                           if k != "member"}},
            "job name": {**job, "origin": {**HANDOFF, "job": "Windows Job"}},
            "artifact name": {**job, "origin": {**HANDOFF, "artifact": "../x"}},
            "member path": {**job, "origin": {**HANDOFF, "member": "../x.dll"}},
            "job archive format": {**job, "format": "zip"},
            "job executable": {**job, "executable": {"path": "x", "sha256": sha(b"x")}},
            "measured job without bytes": {**job, "bytes": None},
            "measured job without digest": {**job, "sha256": None},
            "system relative path": {**program, "origin": {"kind": "system",
                                                           "path": "usr/bin/hdiutil"}},
            "system path with parent": {**program, "origin": {
                "kind": "system", "path": "/usr/../bin/hdiutil"}},
            "system keys": {**program, "origin": {"kind": "system",
                                                  "path": "/usr/bin/x", "job": "j"}},
            "system without runner": {**program, "runner": None},
            "system with an address": {**program, "url": f"{BASE}hdiutil"},
            "download without an address": {**entry("x", b"x", "raw"), "url": None},
        }
        for label, row in cases.items():
            with self.subTest(label), self.assertRaises(tools.Refused):
                self.load([row])

    def test_tools_without_an_address_are_never_downloaded(self):
        lock = self.load([handed("dll", b"x"),
                          system_row("hdiutil", b"x", "/usr/bin/hdiutil")])
        opener = Opener({})
        for name in ("dll", "hdiutil"):
            with self.subTest(name), \
                    self.assertRaisesRegex(tools.Refused, "no download address"):
                tools.fetch_tool(lock, name, self.root / f"work-{name}", opener)
        self.assertEqual(opener.requests, [])

    def handover(self, members, name="artifact.zip"):
        path = self.root / name
        path.write_bytes(zip_bytes(members))
        return path, sha(path.read_bytes())

    def test_receive_tool_takes_exactly_the_handed_over_bytes(self):
        lock = self.load([handed("vcruntime140.dll", DLL)])
        archive, digest = self.handover([("VCRUNTIME140.dll", DLL, 0o100644)])
        root = tools.receive_tool(lock, "vcruntime140.dll", archive, digest,
                                  self.root / "received")
        self.assertEqual(root, self.root / "received/vcruntime140.dll/root")
        self.assertEqual([path.name for path in root.iterdir()], ["VCRUNTIME140.dll"])
        self.assertEqual((root / "VCRUNTIME140.dll").read_bytes(), DLL)
        self.assertEqual(stat.S_IMODE((root / "VCRUNTIME140.dll").stat().st_mode), 0o644)

    def test_receive_tool_refusals(self):
        lock = self.load([handed("vcruntime140.dll", DLL),
                          entry("download", b"x", "raw"),
                          {**handed("later", b"y"), "measured": False, "reason": "later"}])
        good = [("VCRUNTIME140.dll", DLL, 0o100644)]
        cases = {
            "archive digest": (good, "sha256:" + "0" * 64, "vcruntime140.dll",
                               "handed-over archive"),
            "extra member": (good + [("notes.txt", b"x", 0o100644)], None,
                             "vcruntime140.dll", "exactly"),
            "other member": ([("vcruntime140.dll", DLL, 0o100644)], None,
                             "vcruntime140.dll", "exactly"),
            "other bytes": ([("VCRUNTIME140.dll", DLL + b"!", 0o100644)], None,
                            "vcruntime140.dll", "differs from its pin"),
            "a downloaded tool": (good, None, "download", "not handed over"),
            "unmeasured": (good, None, "later", "not measured"),
        }
        for index, (label, (members, digest, name, message)) in enumerate(cases.items()):
            with self.subTest(label):
                archive, actual = self.handover(members, f"case-{index}.zip")
                with self.assertRaisesRegex(tools.Refused, message):
                    tools.receive_tool(lock, name, archive, digest or actual,
                                       self.root / f"received-{index}")
        archive, digest = self.handover(good, "twice.zip")
        tools.receive_tool(lock, "vcruntime140.dll", archive, digest, self.root / "twice")
        with self.assertRaisesRegex(tools.Refused, "already exists"):
            tools.receive_tool(lock, "vcruntime140.dll", archive, digest, self.root / "twice")

    def test_take_system_tool_reads_the_runner_program(self):
        program = self.root / "bin" / "hdiutil"
        program.parent.mkdir()
        program.write_bytes(b"\xcf\xfa\xed\xfe hdiutil")
        lock = self.load([system_row("hdiutil", program.read_bytes(), program),
                          entry("download", b"x", "raw")])
        root = tools.take_system_tool(lock, "hdiutil", self.root / "taken", image=SEQUOIA)
        self.assertEqual((root / "hdiutil").read_bytes(), program.read_bytes())
        self.assertEqual(stat.S_IMODE((root / "hdiutil").stat().st_mode), 0o755)
        with self.assertRaisesRegex(tools.Refused, "runner"):
            tools.take_system_tool(lock, "hdiutil", self.root / "jammy", image=JAMMY)
        with self.assertRaisesRegex(tools.Refused, "not a program of the runner"):
            tools.take_system_tool(lock, "download", self.root / "dl", image=SEQUOIA)
        program.write_bytes(b"\xcf\xfa\xed\xfe another build")
        with self.assertRaisesRegex(tools.Refused, "differs from its pin"):
            tools.take_system_tool(lock, "hdiutil", self.root / "drift", image=SEQUOIA)
        program.unlink()
        program.symlink_to(self.root / "elsewhere")
        with self.assertRaises(tools.Refused):
            tools.take_system_tool(lock, "hdiutil", self.root / "link", image=SEQUOIA)


SIGNER = RECEIPT["files"][0]["signer"]
VSWHERE = "Microsoft Visual Studio/Installer/vswhere.exe"


class ExportTests(Case):
    """export_vc_runtime on a stand-in Windows runner: vswhere and PowerShell answer."""

    def setUp(self):
        super().setUp()
        self.source = self.root / "source"
        windows = self.source / "desktop/packaging/windows"
        windows.mkdir(parents=True)
        (windows / "vc-runtime-files.json").write_bytes(json.dumps(RECEIPT).encode())
        (windows / "VC-RUNTIME-NOTICE.txt").write_bytes(b"notice")
        (windows / "VC-RUNTIME-TERMS.txt").write_bytes(b"terms")
        self.lock = self.load([handed("vcruntime140.dll", DLL)])
        self.system = self.root / "Windows"
        shell = self.system / "System32/WindowsPowerShell/v1.0/powershell.exe"
        shell.parent.mkdir(parents=True)
        shell.write_bytes(b"MZ powershell")
        self.programs = self.root / "Program Files (x86)"
        (self.programs / VSWHERE).parent.mkdir(parents=True)
        (self.programs / VSWHERE).write_bytes(b"MZ vswhere")
        self.environ = {"SystemRoot": str(self.system),
                        "ProgramFiles(x86)": str(self.programs)}
        self.instances, self.answers, self.calls = [], {}, []
        self.vswhere_code = 0

    def install(self, name, folder, raw, *, crt="Microsoft.VC145.CRT", version="1.0.0",
                product="1.0.0", status="Valid", signer=SIGNER, under=None):
        installation = (under or self.root / "VS") / name
        if str(installation) not in self.instances:
            self.instances.append(str(installation))
        path = installation / "VC/Redist/MSVC" / folder / "x64" / crt / "VCRUNTIME140.dll"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)
        self.answers[str(path)] = {"fileVersion": version, "productVersion": product,
                                   "status": status, "signer": signer}
        return path

    def runner(self, argv, *, env, cwd, log, timeout):
        self.calls.append([str(part) for part in argv])
        if Path(argv[0]).name == "vswhere.exe":
            log.write_bytes(json.dumps([
                {"installationPath": path, "installationVersion": "18.0.0.0",
                 "displayName": "fixture"} for path in self.instances]).encode())
            return self.vswhere_code
        paths = json.loads(Path(argv[-2]).read_bytes().decode("utf-8-sig"))
        # Windows PowerShell 5.1 writes UTF-8 with a byte order mark.
        Path(argv[-1]).write_bytes(b"\xef\xbb\xbf" + json.dumps(
            [{"path": path, **self.answers[path]} for path in paths]).encode())
        log.write_bytes(b"")
        return 0

    def export(self, name="out", **options):
        return tools.export_vc_runtime(self.source, self.lock, self.root / name,
                                       runner=self.runner, environ=self.environ,
                                       host=WINDOWS, **options)

    def test_accepts_only_the_file_the_receipt_and_lock_name(self):
        match = self.install("2026", "14.52.37025", DLL)
        newer = self.install("2027", "14.60.12345", DLL + b"newer", version="14.60.0.0",
                             product="14.60.0.0")
        exported = self.export()
        self.assertEqual(exported.path, self.root / "out/handoff/VCRUNTIME140.dll")
        self.assertEqual(exported.path.read_bytes(), DLL)
        self.assertEqual([path.name for path in exported.path.parent.iterdir()],
                         ["VCRUNTIME140.dll"])
        record = exported.record
        self.assertEqual(record["source"], str(match))
        self.assertEqual(record["redistFolder"], "14.52.37025")
        self.assertEqual((record["sha256"], record["bytes"], record["version"],
                          record["signer"]), (sha(DLL), len(DLL), "1.0.0", SIGNER))
        self.assertEqual({row["path"]: row["sha256"] for row in record["candidates"]},
                         {str(match): sha(DLL), str(newer): sha(DLL + b"newer")})
        vswhere, shell = self.calls
        self.assertEqual(vswhere[1:], [
            "-all", "-products", "*", "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-format", "json",
            "-utf8"])
        self.assertEqual(shell[0], str(self.system
                                       / "System32/WindowsPowerShell/v1.0/powershell.exe"))
        self.assertEqual(shell[1:6], ["-NoProfile", "-NonInteractive", "-ExecutionPolicy",
                                      "Bypass", "-File"])
        self.assertEqual(Path(shell[6]).read_text(), tools.VC_RUNTIME_INSPECT)

    def test_refuses_and_lists_every_candidate_when_none_matches(self):
        newer = self.install("2027", "14.60.12345", DLL + b"newer", version="14.60.0.0")
        other = self.install("2026", "14.52.37025", DLL, signer="CN=Someone Else")
        with self.assertRaises(tools.Refused) as caught:
            self.export()
        message = str(caught.exception)
        for text in ("14.52.37025", "1.0.0", sha(DLL), str(newer), str(other),
                     sha(DLL + b"newer"), "14.60.0.0", "CN=Someone Else"):
            self.assertIn(text, message)
        self.assertFalse((self.root / "out/handoff").exists())

    def test_each_reviewed_field_must_match(self):
        arm = DLL.replace((0x8664).to_bytes(2, "little"), (0xAA64).to_bytes(2, "little"))
        cases = {
            "signer": {"signer": "CN=Microsoft Corporation, O=Microsoft Corporation"},
            "signature status": {"status": "NotSigned"},
            "file version": {"version": "1.0.1"},
            "product version": {"product": "1.0.1"},
        }
        for index, (label, change) in enumerate(cases.items()):
            with self.subTest(label):
                self.instances, self.answers = [], {}
                self.install(f"case-{index}", "14.52.37025", DLL, **change)
                with self.assertRaisesRegex(tools.Refused, "no Visual C\\+\\+ runtime file"):
                    self.export(f"out-{index}")
        with self.subTest("machine"):
            self.instances, self.answers = [], {}
            self.lock = self.load([handed("vcruntime140.dll", arm)])
            document = json.loads(json.dumps(RECEIPT))
            document["files"][0]["sha256"] = hashlib.sha256(arm).hexdigest()
            (self.source / "desktop/packaging/windows/vc-runtime-files.json").write_bytes(
                json.dumps(document).encode())
            self.install("arm", "14.52.37025", arm)
            with self.assertRaisesRegex(tools.Refused, "AMD64"):
                self.export("out-arm")

    def test_never_takes_a_file_from_the_windows_folder(self):
        self.install("System32", "14.52.37025", DLL, under=self.system)
        with self.assertRaisesRegex(tools.Refused, "Windows system folder"):
            self.export()

    def test_refuses_without_vswhere_or_an_installation(self):
        with self.assertRaisesRegex(tools.Refused, "found: none"):
            self.export("none")
        self.install("2026", "14.52.37025", DLL)
        self.vswhere_code = 1
        with self.assertRaisesRegex(tools.Refused, "vswhere"):
            self.export("failed")
        (self.programs / VSWHERE).unlink()
        self.vswhere_code = 0
        with self.assertRaisesRegex(tools.Refused, "vswhere"):
            self.export("missing")

    def test_refused_off_windows_and_for_a_downloaded_runtime(self):
        self.install("2026", "14.52.37025", DLL)
        with self.assertRaisesRegex(tools.Refused, "Windows"):
            tools.export_vc_runtime(self.source, self.lock, self.root / "linux",
                                    runner=self.runner, environ=self.environ, host=LINUX)
        self.lock = self.load([entry("vcruntime140.dll", DLL, "raw",
                                     url=f"{BASE}VCRUNTIME140.dll")])
        with self.assertRaisesRegex(tools.Refused, "handed over"):
            self.export("downloaded")
        self.assertEqual(self.calls, [])


WINDOWS_AGENT = {
    "node.exe": b"MZ node",
    "agent.json": json.dumps({"target": WINDOWS}).encode(),
    "agent/main.mjs": b"main",
    "licenses/THIRD-PARTY-LICENSES.txt": b"licences",
    "licenses/NODE-LICENSE.txt": b"node licence",
    "licenses/VC-RUNTIME-NOTICE.txt": b"notice",
    "VC-RUNTIME-TERMS.txt": b"terms",
    "node_modules/@mastra/code-sdk/package.json": b"{}",
    "node_modules/@agentclientprotocol/sdk/package.json": b"{}",
    "node_modules/@libsql/win32-x64-msvc/index.node": b"MZ libsql",
    "node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll": DLL,
    "node_modules/@ast-grep/napi-win32-x64-msvc/a.node": b"MZ ast-grep",
    "node_modules/@ast-grep/napi-win32-x64-msvc/VCRUNTIME140.dll": DLL,
}
LIBSQL_RUNTIME = "node_modules/@libsql/win32-x64-msvc/VCRUNTIME140.dll"


class WindowsSmokeTests(Case):
    """The release smoke on Windows: the candidate's smoke, then the runtime probe."""

    def setUp(self):
        super().setUp()
        self.source = self.root / "source"
        scripts = self.source / "desktop/packages/mastra-runtime/scripts"
        scripts.mkdir(parents=True)
        (scripts / "agent-smoke.mjs").write_text("// smoke\n")
        windows = self.source / "desktop/packaging/windows"
        windows.mkdir(parents=True)
        self.receipt = json.dumps(RECEIPT, indent=2).encode() + b"\n"
        (windows / "vc-runtime-files.json").write_bytes(self.receipt)
        self.agent_root = self.root / "agent/mastra-agent"
        for name, raw in {**WINDOWS_AGENT, "vc-runtime-receipt.json": self.receipt}.items():
            path = self.agent_root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
            path.chmod(0o644)
        inventory = tools._inventory(self.agent_root)
        raw = (self.agent_root / "agent.json").read_bytes()
        self.agent = tools.AgentBuild(
            target=WINDOWS, root=self.agent_root, agent_json=json.loads(raw),
            agent_json_sha256=sha(raw), inventory=inventory, file_count=len(inventory),
            check={"status": "PASS", "report": {}, "log": None, "logSha256": sha(b"c")},
            smoke={"status": "NOT_RUN", "reason": tools.WINDOWS_SMOKE, "log": None,
                   "logSha256": None},
            host_image=JAMMY)
        self.calls, self.codes = [], {}
        self.shared = lambda root: [
            "C:\\Windows\\System32\\KERNEL32.DLL", str(root / "node.exe"),
            str(root / "node_modules/@libsql/win32-x64-msvc/index.node"),
            str(root / LIBSQL_RUNTIME), "C:\\Windows\\System32\\ucrtbase.dll"]
        self.report = {"node": "v22.23.4", "libsql": True, "astGrep": True}

    def runner(self, argv, *, env, cwd, log, timeout):
        script = Path(argv[1]).name
        self.calls.append((script, [str(part) for part in argv], Path(cwd)))
        if script == "agent-smoke.mjs":
            log.write_bytes(b'{"summary":"all passed","cases":28}\n')
            return self.codes.get("smoke", 0)
        root = Path(argv[2])
        log.write_bytes(json.dumps({**self.report,
                                    "sharedObjects": self.shared(root)}).encode() + b"\n")
        return self.codes.get("probe", 0)

    def smoke(self, name="work", host=WINDOWS, agent=None):
        return tools.windows_smoke(agent or self.agent, self.source, self.root / name,
                                   runner=self.runner, host=host)

    def test_smoke_passes_when_the_runtime_loads_from_the_agent_folder(self):
        smoked = self.smoke()
        self.assertEqual(smoked.inventory, self.agent.inventory)
        self.assertEqual(smoked.check, self.agent.check)
        record = smoked.smoke
        self.assertEqual(record["status"], "PASS")
        self.assertEqual(record["summary"]["cases"], 28)
        self.assertEqual(record["vcRuntime"]["status"], "PASS")
        self.assertEqual(record["vcRuntime"]["loaded"], [LIBSQL_RUNTIME])
        self.assertEqual(record["vcRuntime"]["sha256"], sha(DLL))
        self.assertEqual(record["logSha256"], sha(record["log"].read_bytes()))
        self.assertEqual(record["vcRuntime"]["logSha256"],
                         sha(record["vcRuntime"]["log"].read_bytes()))
        (smoke, smoke_argv, _), (probe, probe_argv, probe_cwd) = self.calls
        self.assertEqual((smoke, probe), ("agent-smoke.mjs", "vc-runtime-probe.cjs"))
        self.assertEqual(Path(probe_argv[1]).read_text(), tools.VC_RUNTIME_PROBE)
        # Each run has its own disposable copy; the built tree is untouched.
        self.assertNotEqual(Path(smoke_argv[2]), Path(probe_argv[2]))
        self.assertEqual(probe_cwd, Path(probe_argv[2]))
        self.assertTrue(Path(probe_argv[0]).is_relative_to(Path(probe_argv[2])))
        self.assertEqual(tools._inventory(self.agent_root), self.agent.inventory)

    def test_refuses_a_runtime_loaded_from_anywhere_else(self):
        cases = {
            "system copy": (lambda root: ["C:\\Windows\\System32\\VCRUNTIME140.dll"],
                            "outside the agent folder"),
            "system copy beside the agent copy": (
                lambda root: [str(root / LIBSQL_RUNTIME),
                              "C:\\Windows\\System32\\vcruntime140_1.dll"],
                "outside the agent folder"),
            "look-alike folder": (lambda root: [str(root) + "-other\\VCRUNTIME140.dll"],
                                  "outside the agent folder"),
            "not loaded": (lambda root: [str(root / "node.exe")], "no VCRUNTIME140.dll"),
            "beside node.exe": (lambda root: [str(root / "VCRUNTIME140.dll")],
                                "not where the receipt places it"),
        }
        for index, (label, (shared, message)) in enumerate(cases.items()):
            with self.subTest(label):
                self.shared = shared
                with self.assertRaisesRegex(tools.Refused, message):
                    self.smoke(f"case-{index}")
        self.shared = lambda root: [str(root / LIBSQL_RUNTIME)]
        self.report = {**self.report, "astGrep": False, "astGrepError": "load failed"}
        with self.assertRaisesRegex(tools.Refused, "did not load"):
            self.smoke("ast-grep")

    def test_refuses_off_windows_a_changed_agent_or_a_failed_smoke(self):
        with self.assertRaisesRegex(tools.Refused, "Windows x64 host"):
            self.smoke("linux", host=LINUX)
        with self.assertRaisesRegex(tools.Refused, "Windows"):
            self.smoke("target", agent=dataclasses.replace(self.agent, target=LINUX))
        (self.agent_root / "agent/main.mjs").write_bytes(b"changed")
        with self.assertRaisesRegex(tools.Refused, "differs from its build"):
            self.smoke("changed")
        (self.agent_root / "agent/main.mjs").write_bytes(b"main")
        (self.source / "desktop/packaging/windows/vc-runtime-files.json").write_bytes(b"{}")
        with self.assertRaisesRegex(tools.Refused, "receipt"):
            self.smoke("receipt")
        (self.source / "desktop/packaging/windows/vc-runtime-files.json").write_bytes(
            self.receipt)
        self.codes = {"smoke": 1}
        with self.assertRaisesRegex(tools.Refused, "smoke failed"):
            self.smoke("failed")
        self.assertEqual([call[0] for call in self.calls], ["agent-smoke.mjs"])

    def test_check_reads_windows_paths_case_insensitively(self):
        root = "C:\\Program Files\\Intcad\\mastra-agent"
        loaded = ("c:\\program files\\intcad\\MASTRA-AGENT\\node_modules\\@ast-grep\\"
                  "napi-win32-x64-msvc\\VCRUNTIME140.DLL")
        result = tools.check_vc_runtime_loaded(
            {"libsql": True, "astGrep": True, "sharedObjects": [
                "C:\\WINDOWS\\SYSTEM32\\ntdll.dll", loaded]}, root, RECEIPT)
        self.assertEqual(result["loaded"],
                         ["node_modules/@ast-grep/napi-win32-x64-msvc/VCRUNTIME140.dll"])
        for report in ({}, {"libsql": True, "astGrep": True, "sharedObjects": "x"},
                       {"libsql": True, "astGrep": True}):
            with self.subTest(report=report), self.assertRaises(tools.Refused):
                tools.check_vc_runtime_loaded(report, root, RECEIPT)

    def test_host_target_names_windows_x64(self):
        with patch.object(tools.sys, "platform", "win32"), \
                patch.object(tools.platform, "machine", return_value="AMD64"):
            self.assertEqual(tools.host_target(), WINDOWS)


if __name__ == "__main__":
    unittest.main()
